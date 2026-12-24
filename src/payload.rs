//! Validate the shape of writable API values. Space-specific permissions,
//! property definitions and formatting rules are checked by Capacities.
use super::*;

pub fn uuid(v: &Value) -> bool {
    v.as_str().and_then(parse_uuid).is_some()
}

// Capacities accepts canonical UUIDs (versions 1–8), nil and max.
pub fn parse_uuid(s: &str) -> Option<Uuid> {
    let id = Uuid::parse_str(s).ok()?;
    (s.len() == 36
        && (id.is_nil()
            || id.is_max()
            || (id.get_variant() == uuid::Variant::RFC4122
                && (1..=8).contains(&id.get_version_num()))))
    .then_some(id)
}

pub fn structure(s: &str) -> bool {
    parse_uuid(s).is_some()
        || matches!(
            s,
            "RootSpace"
                | "User"
                | "UserPersonal"
                | "RootDatabase"
                | "RootQuery"
                | "RootPage"
                | "RootStructure"
                | "RootEntity"
                | "RootBlocksTemplate"
                | "MediaImage"
                | "MediaPDF"
                | "MediaAudio"
                | "MediaVideo"
                | "MediaWebResource"
                | "MediaFile"
                | "MediaTweet"
                | "RootAIChat"
                | "RootSimpleTable"
                | "RootWhiteboard"
                | "RootDailyNote"
                | "RootTag"
                | "UtilDate"
                | "RootTask"
        )
}

/// An object ID, or the reference that Capacities copies: capacities://SPACE/OBJECT
pub fn reference(s: &str) -> Option<Uuid> {
    let s = s.trim();
    match s.strip_prefix("capacities://") {
        Some(path) => parse_uuid(path.split('/').nth(1)?.split(['?', '#']).next()?),
        None => parse_uuid(s),
    }
}

fn nullable_text(v: &Value) -> bool {
    v.is_null() || v.is_string()
}

fn date(v: &Value) -> bool {
    v.get("start").is_some_and(nullable_text)
        && v.get("end").is_none_or(nullable_text)
        && v.get("dateResolution")
            .is_none_or(|r| r == "day" || r == "time")
        && v.get("reminder").is_none_or(|r| {
            r.is_null()
                || (r.is_object()
                    && r.get("offset").is_none_or(Value::is_string)
                    && r.get("remindAt").is_none_or(nullable_text))
        })
        && v.get("recurrence").is_none_or(|r| {
            r.is_null()
                || (r.get("endDate").is_none_or(nullable_text)
                    && match r["schedulingMode"].as_str() {
                        Some("dueDate") => r["rrule"].is_string(),
                        Some("completionDate") => {
                            matches!(r["interval"]["amount"].as_u64(), Some(1..=999))
                                && matches!(
                                    r["interval"]["unit"].as_str(),
                                    Some("day" | "week" | "month" | "year")
                                )
                        }
                        _ => false,
                    })
        })
}

fn tokens(value: &Value) -> bool {
    value.as_array().is_some_and(|tokens| {
        tokens.iter().all(|v| {
            v["text"].is_string()
                && match v["type"].as_str() {
                    Some("TextToken") => {
                        v["style"].is_object()
                            && ["bold", "italic", "strikethrough", "underline"]
                                .iter()
                                .all(|k| v["style"].get(k).is_none_or(Value::is_boolean))
                    }
                    Some("CodeToken" | "MathToken") => true,
                    Some("LinkToken") => match (v.get("url"), v.get("entityId"), v.get("date")) {
                        (Some(s), None, None) | (None, Some(s), None) => s.is_string(),
                        (None, None, Some(d)) => date(d),
                        _ => false,
                    },
                    _ => false,
                }
        })
    })
}

pub fn property(v: &Value) -> bool {
    let Some(kind) = v["type"].as_str() else {
        return false;
    };
    let data = &v[kind];
    let value = data.get("value");
    match kind {
        "title" | "text" | "url" => value.is_some_and(nullable_text),
        "number" => value.is_some_and(|v| v.is_number() || v.is_null()),
        "boolean" => value.is_some_and(|v| v.is_boolean() || v.is_null()),
        "date" => date(data),
        // Options are matched by ID. Capacities ignores the name.
        "label" => data
            .as_array()
            .is_some_and(|a| a.iter().all(|v| v["id"].is_string())),
        "entity" => data.as_array().is_some_and(|a| {
            a.iter()
                .all(|v| v["id"].as_str().is_some_and(|s| !s.is_empty()))
        }),
        "aliases" => value
            .and_then(Value::as_array)
            .is_some_and(|a| a.len() <= 8 && a.iter().all(Value::is_string)),
        "icon" => value.is_some_and(|v| {
            v.is_null()
                || (matches!(v["type"].as_str(), Some("emoji" | "iconify")) && v["val"].is_string())
        }),
        "createdAt" => value.is_some_and(Value::is_string),
        "richText" => value.is_some_and(tokens),
        _ => false,
    }
}

pub fn properties(v: &Value) -> Result<(), String> {
    if !v.as_object().is_some_and(|map| {
        !map.is_empty()
            && map
                .iter()
                .all(|(key, value)| !key.trim().is_empty() && property(value))
    }) {
        return Err("Supply writable, typed properties keyed by property ID".into());
    }
    Ok(())
}

pub fn block(v: &Value) -> Result<(), String> {
    if v.get("id").is_some() {
        return Err("Omit IDs on writable blocks".into());
    }
    let valid = match v["type"].as_str() {
        Some("TextBlock" | "GroupBlock") => {
            if let Some(children) = v.get("blocks") {
                blocks(children, false)?;
            }
            v.get("tokens").is_none_or(tokens)
                && v.get("todo").is_none_or(|t| t["isDone"].is_boolean())
                && v.get("toggle")
                    .is_none_or(|t| t.is_null() || t["isOpen"].is_boolean())
                && v.get("hierarchy")
                    .is_none_or(|h| h["key"].is_string() && h["val"].is_number())
                && v.get("list").is_none_or(|l| {
                    l.is_null()
                        || matches!(
                            l["type"].as_str(),
                            Some("bullet" | "alphabetical" | "numerical" | "roman")
                        )
                })
                && v.get("textAlignment")
                    .is_none_or(|a| matches!(a.as_str(), Some("left" | "center" | "right")))
                && v.get("quote")
                    .is_none_or(|q| matches!(q["layout"].as_str(), Some("normal" | "standout")))
        }
        Some("GridBlock") => {
            if let Some(cols) = v.get("columns") {
                for col in cols
                    .as_array()
                    .filter(|cols| cols.len() >= 2)
                    .ok_or("Supply at least two arrays of blocks for grid columns")?
                {
                    blocks(col, false)?;
                }
            }
            v.get("gridLayout")
                .is_none_or(|g| g == "grid" || g == "columns")
                && v["dividers"]
                    .as_array()
                    .is_some_and(|a| a.iter().all(Value::is_number))
        }
        Some("CodeBlock") => v["lang"].is_string() && v["text"].is_string(),
        Some("MathBlock") => v["text"].is_string(),
        Some("EntityBlock") => {
            v.get("entityId").is_some_and(nullable_text) && v.get("date").is_none_or(date)
        }
        Some("HorizontalLineBlock") => true,
        _ => false,
    };
    if !valid {
        return Err("Invalid writable block type or content".into());
    }
    Ok(())
}

pub fn blocks(v: &Value, nonempty: bool) -> Result<(), String> {
    for b in v
        .as_array()
        .filter(|a| !nonempty || !a.is_empty())
        .ok_or("Supply an array of writable blocks")?
    {
        block(b)?;
    }
    Ok(())
}

pub fn block_map(v: &Value) -> Result<(), String> {
    for (key, values) in v
        .as_object()
        .filter(|m| !m.is_empty())
        .ok_or("Supply block arrays keyed by property ID")?
    {
        if key.trim().is_empty() {
            return Err("Missing block property ID".into());
        }
        blocks(values, false)?;
    }
    Ok(())
}
