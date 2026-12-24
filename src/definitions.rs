//! Property definitions of the user's space, read at most once per execution.
//!
//! The host allows one request per item and a single extra one in the first
//! window. That extra request is either the space check or this read.
use super::*;
use std::cell::RefCell;

enum State {
    Unread,
    Failed(String),
    Ready(Value),
}

thread_local! {
    static STATE: RefCell<State> = const { RefCell::new(State::Unread) };
}

type Send<'a> = &'a mut dyn FnMut(HttpRequest) -> Result<HttpResponse, String>;

pub fn forget() {
    STATE.with(|s| s.replace(State::Unread));
}

/// Whether an item of this execution can contain names or plain values.
pub fn expected(c: &Value, op: &fields::Operation) -> bool {
    let task = op.resource == "tasks";
    if !task && !["createStructuredObject", "updateObject"].contains(&op.name) {
        return false;
    }
    let status = c["taskStatus"].as_str().unwrap_or_default();
    let plain = match &c["properties"] {
        Value::String(s) => {
            s.contains("{{") || serde_json::from_str(s).is_ok_and(|v| properties::plain(&v))
        }
        v => properties::plain(v),
    };
    (task && !status.trim().is_empty()) || plain
}

pub fn load(send: Send) {
    STATE.with(|state| {
        if matches!(*state.borrow(), State::Unread) {
            let read = send(request::structures())
                .map_err(|_| "Could not read the property definitions".to_owned())
                .and_then(|reply| {
                    response::check_status(&reply, "reading property definitions")?;
                    response::parse(&reply).ok_or("Capacities sent invalid definitions".into())
                });
            state.replace(match read {
                Ok(data) => State::Ready(data),
                Err(message) => State::Failed(format!("{message}. Nothing was written")),
            });
        }
    });
}

/// Replace names and plain values in the request with typed values.
pub fn apply(req: &mut HttpRequest, structure: &str) -> Result<(), String> {
    let mut body: Value = serde_json::from_slice(req.body.as_deref().unwrap_or_default())
        .map_err(|_| "Invalid JSON body")?;
    body["properties"] = STATE.with(|state| {
        let data = match &*state.borrow() {
            State::Ready(data) => data["structures"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|s| s["id"] == *structure)
                .cloned()
                .ok_or("This object type does not exist in the space of your token")?,
            State::Failed(message) => return Err(message.clone()),
            State::Unread => return Err("The property definitions were not read".into()),
        };
        properties::resolve(&body["properties"], &data)
    })?;
    req.body = Some(serde_json::to_vec(&body).map_err(|_| "Invalid JSON body")?);
    Ok(())
}
