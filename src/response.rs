use super::*;

fn parse(reply: &HttpResponse) -> Option<Value> {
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

pub fn check_status(status: u16, operation: &str) -> Result<(), String> {
    match status {
        200..=299 => Ok(()),
        401 | 403 => Err(format!(
            "Capacities denied {operation} (HTTP {status}); check the token's space and read/write scopes"
        )),
        429 => Err(format!(
            "Capacities rate limit reached during {operation} (HTTP 429); wait before trying again"
        )),
        503 => Err(format!(
            "Capacities {operation} returned HTTP 503; an earlier request may still be running. Verify before retrying."
        )),
        _ => Err(format!("Capacities {operation} returned HTTP {status}")),
    }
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
    keep_page: bool,
    space: Option<Uuid>,
    deletion: Option<(Uuid, bool)>,
    browser: Option<browse::Browser>,
    reply: &HttpResponse,
) -> Result<Vec<Value>, String> {
    if op.name == "createObject" && matches!(reply.status, 400 | 404 | 422) {
        return Err(format!(
            "Capacities rejected object creation (HTTP {}); check that the Capacities structure supports Markdown and belongs to the selected space",
            reply.status
        ));
    }
    check_status(reply.status, &op.title())?;
    if let Some(space) = space {
        if let Some((id, hard)) = deletion {
            return Ok(vec![
                json!({"spaceId":space,"id":id,"status":if hard {"deleted"}else{"trashed"}}),
            ]);
        }
        match op.name {
            "appendDailyNote" => {
                return Ok(vec![json!({"spaceId":space,"status":"accepted"})]);
            }
            "createObject" | "saveWebLink" => {
                return Ok(vec![
                    json!({"spaceId":space,"id":id(reply).ok_or(UNCERTAIN)?}),
                ]);
            }
            _ => {}
        }
    }
    let invalid = if space.is_some() {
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
        if !keep_page {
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
    Ok(vec![data])
}
