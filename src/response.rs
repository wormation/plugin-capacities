use super::*;

pub fn parse(reply: &HttpResponse) -> Option<Value> {
    if reply.body.len() > RESPONSE_LIMIT {
        return None;
    }
    serde_json::from_slice(&reply.body).ok()
}

pub fn id(reply: &HttpResponse) -> Option<Uuid> {
    payload::parse_uuid(parse(reply)?["id"].as_str()?)
}

pub fn summary(row: &Value) -> bool {
    payload::uuid(&row["id"])
        && row["structureId"].as_str().is_some_and(payload::structure)
        && row["title"].is_string()
}

/// Provider text for people: one line, without control characters.
pub fn line(s: &str, max: usize) -> String {
    let words: Vec<_> = s
        .split(|c: char| c.is_whitespace() || c.is_control() || c == '✖')
        .filter(|w| !w.is_empty())
        .collect();
    let s = words.join(" ");
    match s.char_indices().nth(max) {
        Some((end, _)) => format!("{}…", &s[..end]),
        None => s,
    }
}

/// `RateLimit: limit=5, remaining=0, reset=43`
fn reset(reply: &HttpResponse) -> Option<u32> {
    let (_, value) = reply
        .headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("ratelimit"))?;
    value
        .split([',', ';'])
        .find_map(|part| part.trim().strip_prefix("reset="))?
        .parse()
        .ok()
}

pub fn check_status(reply: &HttpResponse, operation: &str) -> Result<(), String> {
    let status = reply.status;
    if (200..=299).contains(&status) {
        return Ok(());
    }
    let error = parse(reply).unwrap_or_default();
    // Capacities documents these messages as feedback for the user.
    let reason = error["message"]
        .as_str()
        .map(|s| line(s, 300))
        .filter(|s| !s.is_empty())
        .map(|s| format!(": {s}"))
        .unwrap_or_default();
    Err(match status {
        401 => format!(
            "Capacities denied {operation} (HTTP 401); the token is invalid or was revoked. Create one in Capacities under Settings → Capacities API"
        ),
        403 if error["code"] == "objectCreationQuotaReached" => format!(
            "Capacities denied {operation} (HTTP 403); your account reached its quota for objects created through the API"
        ),
        403 => {
            let missing: Vec<_> = error["details"]["missingScopes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            if missing.is_empty() {
                format!(
                    "Capacities denied {operation} (HTTP 403); check the token's space and read/write scopes{reason}"
                )
            } else {
                format!(
                    "Capacities denied {operation} (HTTP 403); the token lacks {}",
                    line(&missing.join(", "), 100)
                )
            }
        }
        404 => format!(
            "Capacities {operation} found nothing (HTTP 404); check the ID and that the token belongs to its space{reason}"
        ),
        400 | 413 => format!("Capacities rejected {operation} (HTTP {status}){reason}"),
        429 => format!(
            "Capacities rate limit reached during {operation} (HTTP 429); {} before trying again",
            reset(reply).map_or("wait".into(), |s| format!("wait {s} seconds"))
        ),
        503 => format!(
            "Capacities {operation} returned HTTP 503; an earlier request may still be running. Verify before retrying."
        ),
        _ => format!("Capacities {operation} returned HTTP {status}"),
    })
}

pub fn page(data: &Value) -> Result<(), String> {
    match (data["hasMore"].as_bool(), data.get("nextCursor")) {
        (Some(true), Some(cursor)) if payload::uuid(cursor) => Ok(()),
        (Some(false), Some(cursor)) if cursor.is_null() || payload::uuid(cursor) => Ok(()),
        _ => Err("Invalid Capacities page or cursor".into()),
    }
}

pub fn map(
    op: &fields::Operation,
    config: &Value,
    space: Option<Uuid>,
    deletion: Option<(Uuid, bool)>,
    browser: Option<browse::Browser>,
    reply: &HttpResponse,
) -> Result<Vec<Value>, String> {
    if op.name == "createObject" && reply.status == 422 {
        return Err(
            "Capacities rejected object creation (HTTP 422); check that the object type supports Markdown".into(),
        );
    }
    check_status(reply, &op.title())?;
    let receipt = |mut row: Value| {
        if let Some(space) = space {
            row["spaceId"] = json!(space);
        }
        Ok(vec![row])
    };
    if let Some((id, hard)) = deletion {
        return receipt(json!({"id":id,"status":if hard {"deleted"} else {"trashed"}}));
    }
    match op.name {
        "appendDailyNote" => return receipt(json!({"status":"accepted"})),
        "createObject" | "saveWebLink" => {
            return receipt(json!({"id":id(reply).ok_or(UNCERTAIN)?}));
        }
        _ => {}
    }
    let invalid = if op.write {
        UNCERTAIN
    } else {
        "Invalid or oversized Capacities response"
    };
    let mut data = parse(reply).ok_or(invalid)?;
    if op.name == "browse" {
        let browser = browser.ok_or(invalid)?;
        data = browser.results(&data)?;
        if browser.picked() {
            return Ok(vec![data]);
        }
    }
    if let Some(key) = op.rows() {
        if op.name.starts_with("list") {
            page(&data)?;
        }
        let valid = |row: &Value| match key {
            "results" => summary(row),
            _ => row["id"].is_string(),
        };
        // Validate the entire input's reply before forwarding any of its rows.
        let rows = data
            .get_mut(key)
            .and_then(Value::as_array_mut)
            .filter(|rows| rows.iter().all(valid))
            .ok_or(invalid)?;
        if config["keepPage"] != true {
            return Ok(std::mem::take(rows));
        }
        return Ok(vec![data]);
    }
    let valid = match op.name {
        "getSpace" => payload::uuid(&data["id"]) && data["title"].is_string(),
        "getMarkdown" => {
            payload::uuid(&data["id"])
                && data["markdown"].is_string()
                && data["structureId"].is_string()
        }
        _ => {
            payload::uuid(&data["id"])
                && data["structureId"].is_string()
                && data["collections"].is_array()
                && data["properties"].is_object()
        }
    };
    if !valid {
        return Err(invalid.into());
    }
    if op.resource == "tasks" || (op.simple() && config["simple"] == true) {
        properties::simplify(&mut data);
    }
    Ok(vec![data])
}
