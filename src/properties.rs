//! Convert plain property values with the definitions of the user's space.
use super::*;
use chrono::{DateTime, NaiveDate};
use serde_json::Map;

/// Typed API values name their type. Everything else needs a definition.
fn typed(v: &Value) -> bool {
    v["type"].is_string()
}

pub fn plain(v: &Value) -> bool {
    v.as_object().is_some_and(|m| !m.values().all(typed))
}

fn text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(_) | Value::Bool(_) => Some(v.to_string()),
        _ => None,
    }
}

/// A calendar day, or a time with a UTC offset.
pub fn date(s: &str) -> Option<Value> {
    let s = s.trim();
    if s.parse::<NaiveDate>().is_ok() {
        return Some(json!({"dateResolution":"day","start":s}));
    }
    DateTime::parse_from_rfc3339(s).ok()?;
    Some(json!({"dateResolution":"time","start":s}))
}

fn list(v: &Value) -> Vec<&Value> {
    match v {
        Value::Null => vec![],
        Value::Array(a) => a.iter().collect(),
        v => vec![v],
    }
}

/// Match an ID first, then a unique name without regard to case.
fn find<'a>(rows: &'a [Value], wanted: &str) -> Result<Option<&'a Value>, ()> {
    let wanted = wanted.trim();
    if let Some(row) = rows.iter().find(|r| r["id"] == wanted) {
        return Ok(Some(row));
    }
    let name = wanted.to_lowercase();
    let mut named = rows.iter().filter(|r| {
        !name.is_empty() && r["name"].as_str().is_some_and(|s| s.to_lowercase() == name)
    });
    match (named.next(), named.next()) {
        (_, Some(_)) => Err(()),
        (row, None) => Ok(row),
    }
}

fn names(rows: &[Value]) -> String {
    let all: Vec<_> = rows
        .iter()
        .filter(|r| r["writable"] != false)
        .filter_map(|r| {
            r["name"]
                .as_str()
                .filter(|s| !s.is_empty())
                .or(r["id"].as_str())
        })
        .collect();
    response::line(&all.join(", "), 300)
}

fn convert(def: &Value, v: &Value) -> Result<Value, String> {
    let kind = def["type"].as_str().unwrap_or_default();
    let value = match kind {
        "title" if text(v).is_none_or(|s| s.trim().is_empty()) => {
            return Err("needs a text that is not empty".into());
        }
        "title" | "text" | "url" => {
            if !v.is_null() && text(v).is_none() {
                return Err("needs text".into());
            }
            json!({"value":text(v)})
        }
        "number" => {
            let n = match v {
                Value::String(s) => serde_json::from_str(s.trim()).unwrap_or(Value::Bool(false)),
                v => v.clone(),
            };
            if !n.is_number() && !n.is_null() {
                return Err("needs a number".into());
            }
            json!({"value":n})
        }
        "boolean" => match v {
            Value::Null | Value::Bool(_) => json!({"value":v}),
            Value::String(s) if s == "true" || s == "false" => json!({"value":s == "true"}),
            _ => return Err("needs true or false".into()),
        },
        "date" => match v {
            Value::Null => json!({"start":null}),
            Value::String(s) => {
                date(s).ok_or("needs YYYY-MM-DD or a time such as 2027-01-15T09:00:00Z")?
            }
            // Ranges, reminders and repeats use the API's own fields.
            Value::Object(m) => {
                let mut m = m.clone();
                if let Some(parsed) = m.get("start").and_then(Value::as_str).and_then(date) {
                    m.entry("dateResolution")
                        .or_insert_with(|| parsed["dateResolution"].clone());
                }
                Value::Object(m)
            }
            _ => return Err("needs a date".into()),
        },
        "label" => {
            let options = def["labelSet"].as_array().map_or(&[][..], Vec::as_slice);
            let mut picked = vec![];
            for v in list(v) {
                let wanted = v
                    .as_str()
                    .or(v["id"].as_str())
                    .ok_or("needs option names")?;
                let option = find(options, wanted).ok().flatten().ok_or_else(|| {
                    format!(
                        "has no single option “{}”. Available: {}",
                        response::line(wanted, 60),
                        names(options)
                    )
                })?;
                picked.push(json!({"id":option["id"],"name":option["name"]}));
            }
            if picked.len() > 1 && def["multiple"] == false {
                return Err("accepts one option".into());
            }
            json!(picked)
        }
        "entity" => {
            let ids = list(v)
                .into_iter()
                .map(|v| {
                    payload::reference(v.as_str().or(v["id"].as_str())?).map(|id| json!({"id":id}))
                })
                .collect::<Option<Vec<_>>>()
                .ok_or("needs object IDs. Find them with Browse by Name or ID")?;
            json!(ids)
        }
        "aliases" => json!({"value":list(v)}),
        "icon" => match v {
            Value::Null => json!({"value":null}),
            Value::String(s) => json!({"value":{"type":"emoji","val":s}}),
            _ => return Err("needs an emoji".into()),
        },
        "richText" => match text(v) {
            Some(s) if !s.is_empty() => {
                json!({"value":[{"type":"TextToken","text":s,"style":{}}]})
            }
            _ if v.is_null() || v == "" => json!({"value":[]}),
            _ => return Err("needs text".into()),
        },
        _ => return Err(format!("has the type {kind}, which cannot be set")),
    };
    let value = json!({"type":kind,kind:value});
    if !payload::property(&value) {
        return Err(format!("needs a valid {kind} value"));
    }
    Ok(value)
}

/// Turn names and plain values into the typed map that the API expects.
pub fn resolve(values: &Value, structure: &Value) -> Result<Value, String> {
    let defs = structure["propertyDefinitions"]
        .as_array()
        .ok_or("This object type has no property definitions")?;
    let mut output = Map::new();
    for (key, value) in values
        .as_object()
        .ok_or("Supply properties as a JSON object")?
    {
        let shown = response::line(key, 60);
        let def = find(defs, key)
            .map_err(|()| format!("Several properties are named “{shown}”. Use the property ID"))?;
        let (id, value) = match def {
            _ if typed(value) => {
                if !payload::property(value) {
                    return Err(format!("Property “{shown}” has an invalid typed value"));
                }
                (
                    def.and_then(|d| d["id"].as_str()).unwrap_or(key),
                    value.clone(),
                )
            }
            None => {
                return Err(format!(
                    "Unknown property “{shown}”. Available: {}",
                    names(defs)
                ));
            }
            Some(def) if def["writable"] == false => {
                return Err(format!("Property “{shown}” is read-only"));
            }
            Some(def) => (
                def["id"].as_str().unwrap_or(key),
                convert(def, value).map_err(|e| format!("Property “{shown}” {e}"))?,
            ),
        };
        if output.insert(id.to_owned(), value).is_some() {
            return Err(format!("Property “{shown}” is set twice"));
        }
    }
    Ok(Value::Object(output))
}

/// One value, a list only when there are several, or null when empty.
fn collapse(mut rows: Vec<Value>) -> Value {
    match rows.len() {
        0 => Value::Null,
        1 => rows.remove(0),
        _ => Value::Array(rows),
    }
}

fn flat(v: &Value) -> Value {
    let kind = v["type"].as_str().unwrap_or_default();
    let data = &v[kind];
    let each = |key: &str| {
        data.as_array()
            .into_iter()
            .flatten()
            .map(|r| r[key].clone())
            .collect()
    };
    match kind {
        "label" => collapse(each("name")),
        "entity" => Value::Array(each("id")),
        "date" if data["end"].is_null() => data["start"].clone(),
        "date" => json!({"start":data["start"],"end":data["end"]}),
        "icon" => data["value"]["val"].clone(),
        "richText" => data["value"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| t["text"].as_str())
            .collect::<String>()
            .into(),
        _ => data.get("value").unwrap_or(data).clone(),
    }
}

/// Keep the object, but with one plain value per property.
pub fn simplify(object: &mut Value) {
    if let Some(properties) = object["properties"].as_object_mut() {
        for value in properties.values_mut() {
            *value = flat(value);
        }
    }
    object["title"] = object["properties"]["title"].clone();
}
