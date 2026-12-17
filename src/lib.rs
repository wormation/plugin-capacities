use chrono::NaiveDate;
use guest::host::{self, HttpRequest, HttpResponse};
use serde_json::{Value, json};
use url::Url;
use uuid::Uuid;
use wormation_plugin_sdk::guest_v3::{
    self as guest, Capability, Context, Descriptor, ItemError, NodeError, NodeResult, Outcome,
    OutputItem, Source,
};

const BASE: &str = "https://api.capacities.io";
const KIND: &str = "capacities.write";
struct Capacities;

impl guest::exports::wormation::node::node::Guest for Capacities {
    fn descriptors() -> Vec<Descriptor> {
        vec![Descriptor {
            automatic_retry:false,
            requires:vec![Capability::Expressions, Capability::Batch, Capability::Http],
            kind:KIND.into(),display_name:"Capacities".into(),category:"Integrations".into(),
            description:"Append daily notes, create Markdown objects and save web links.".into(),
            icon:"notebook-pen".into(),inputs:vec!["main".into()],outputs:vec!["main".into()],dynamic_outputs:false,
            config_schema:json!({"fields":[
                {"name":"operation","label":"Operation","type":"select","default":"appendDailyNote","options":[
                    {"value":"appendDailyNote","label":"Append to Daily Note"},
                    {"value":"createObject","label":"Create Object from Markdown"},
                    {"value":"saveWebLink","label":"Save Web Link"}
                ]},
                {"name":"baseUrl","label":"API base URL","type":"string","default":BASE,"runtimeExpression":false,"description":"Only https://api.capacities.io is supported."},
                {"name":"spaceId","label":"Space ID","type":"string","required":true,"runtimeExpression":false},
                {"name":"structureId","label":"Structure ID","type":"string","required":true,"runtimeExpression":false,"showIf":{"operation":["createObject"]}},
                {"name":"date","label":"Date (YYYY-MM-DD)","type":"string","expression":true,"showIf":{"operation":["appendDailyNote"]}},
                {"name":"url","label":"Web link URL","type":"string","required":true,"expression":true,"default":"{{ $json.url }}","showIf":{"operation":["saveWebLink"]}},
                {"name":"markdown","label":"Markdown","type":"text","expression":true},
                {"name":"retryKey","label":"Idempotency key (optional)","type":"string","expression":true}
            ]}).to_string(),
        }]
    }
    fn output_ports(_: String, _: String) -> Vec<String> {
        vec!["main".into()]
    }
    fn execute(kind: String, ctx: Context) -> Result<NodeResult, NodeError> {
        if kind != KIND || ctx.resumed {
            return Err(NodeError::Config(
                "Expected a fresh Capacities write".into(),
            ));
        }
        let config: Value = serde_json::from_str(&ctx.config)
            .map_err(|_| NodeError::Config("Invalid config".into()))?;
        let mut items = Vec::new();
        for port in ctx.inputs.into_iter().filter(|p| p.port == "main") {
            items.extend(
                serde_json::from_str::<Vec<Value>>(&port.items)
                    .map_err(|_| NodeError::Config("Invalid items".into()))?,
            );
        }
        let batch = ctx
            .batch
            .ok_or_else(|| NodeError::Config("Expected batch context".into()))?;
        run(
            &config,
            &items,
            batch.offset,
            ctx.collect_item_errors,
            |name, origin| {
                let value = host::render(name, origin)?;
                serde_json::from_str(&value).map_err(|_| "Invalid rendered field".into())
            },
            |req| host::http_fetch(&req),
        )
        .map(NodeResult::Output)
    }
}
guest::export_v3!(Capacities with_types_in guest);

fn text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn request(path: &str, body: Option<Value>, key: &str) -> HttpRequest {
    let mut headers = vec![("X-Capacities-Api-Version".into(), "1.0.0".into())];
    if body.is_some() {
        headers.push(("Content-Type".into(), "application/json".into()))
    }
    if !key.is_empty() {
        headers.push(("Idempotency-Key".into(), key.into()))
    }
    HttpRequest {
        timeout_ms: 30_000,
        max_response_bytes: if path == "blocks/daily-note/append" {
            0
        } else {
            512 * 1024
        },
        method: if body.is_some() { "POST" } else { "GET" }.into(),
        url: format!("{BASE}/{path}"),
        headers,
        body: body.map(|b| b.to_string().into_bytes()),
    }
}

fn prepare(
    c: &Value,
    item: &Value,
    op: &str,
    render: impl Fn(&str) -> Result<Value, String>,
) -> Result<HttpRequest, String> {
    let field = |name: &str, default: &Value| {
        if c[name].is_string() {
            render(name).map(|v| text(&v))
        } else {
            Ok(text(default))
        }
    };
    let md = field(
        "markdown",
        if op == "saveWebLink" {
            &Value::Null
        } else {
            &item["markdown"]
        },
    )?;
    if md.len() > 200_000 {
        return Err("Capacities Markdown must be at most 200,000 bytes".into());
    }
    if op != "saveWebLink" && md.trim().is_empty() {
        return Err("enter the Markdown to write to Capacities".into());
    }
    let (path, body) = match op {
        "appendDailyNote" => {
            let mut body = json!({"markdown":md});
            let date = field("date", &Value::Null)?;
            if !date.trim().is_empty() {
                let date = date
                    .trim()
                    .parse::<NaiveDate>()
                    .map_err(|_| "enter a daily note date in YYYY-MM-DD form")?;
                body["date"] = json!(format!("{date}T00:00:00.000Z"));
            }
            ("blocks/daily-note/append", body)
        }
        "createObject" => {
            let structure = c["structureId"].as_str().unwrap_or_default().trim();
            if structure != "RootPage" && Uuid::parse_str(structure).is_err() {
                return Err("Select a structure UUID or RootPage".into());
            }
            (
                "object/markdown",
                json!({"structureId":structure,"markdown":md}),
            )
        }
        "saveWebLink" => {
            let raw = field("url", &item["url"])?;
            let url = Url::parse(raw.trim()).map_err(|_| "enter an HTTP(S) web link")?;
            if raw.len() > 8192
                || !matches!(url.scheme(), "http" | "https")
                || !url.has_host()
                || !url.username().is_empty()
                || url.password().is_some()
            {
                return Err("enter an HTTP(S) web link without credentials (at most 8 KiB)".into());
            }
            let mut body = json!({"url":url.as_str()});
            if !md.is_empty() {
                body["markdown"] = json!(md)
            }
            ("object/url", body)
        }
        _ => return Err("Select a Capacities operation".into()),
    };
    let key = field("retryKey", &Value::Null)?;
    if key.len() > 255 || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("use at most 255 visible ASCII characters for the idempotency key".into());
    }
    Ok(request(path, Some(body), &key))
}

fn response_id(response: &HttpResponse) -> Option<Uuid> {
    if response.body.len() > 512 * 1024 {
        return None;
    }
    serde_json::from_slice::<Value>(&response.body).ok()?["id"]
        .as_str()?
        .parse()
        .ok()
}

fn check_status(status: u16, operation: &str) -> Result<(), String> {
    match status {
        200..=299 => Ok(()),
        401 | 403 => Err(format!(
            "Capacities denied {operation} (HTTP {status}); check the token's space and read/write scopes"
        )),
        429 => Err(format!(
            "Capacities rate limit reached during {operation} (HTTP 429); wait before retrying"
        )),
        _ => Err(format!("Capacities {operation} returned HTTP {status}")),
    }
}

fn run(
    c: &Value,
    items: &[Value],
    offset: u32,
    collect: bool,
    render: impl Fn(&str, &Source) -> Result<Value, String>,
    mut send: impl FnMut(HttpRequest) -> Result<HttpResponse, String>,
) -> Result<Vec<Outcome>, NodeError> {
    if c["baseUrl"].as_str().unwrap_or(BASE).trim_end_matches('/') != BASE {
        return Err(NodeError::Config("Use https://api.capacities.io".into()));
    }
    let space = c["spaceId"]
        .as_str()
        .unwrap_or_default()
        .trim()
        .parse::<Uuid>()
        .map_err(|_| NodeError::Config("Enter the Capacities space UUID".into()))?;
    let op = c["operation"].as_str().unwrap_or("appendDailyNote");
    if !matches!(op, "appendDailyNote" | "createObject" | "saveWebLink") {
        return Err(NodeError::Config("Select a Capacities operation".into()));
    }
    let structure = c["structureId"].as_str().unwrap_or_default().trim();
    if op == "createObject" && structure != "RootPage" && Uuid::parse_str(structure).is_err() {
        return Err(NodeError::Config(
            "Select a structure UUID or RootPage".into(),
        ));
    }
    if offset == 0 {
        let lookup = send(request("space", None, "")).map_err(|_| {
            NodeError::Execution(
                "Space lookup failed; check the credential and destination grant".into(),
            )
        })?;
        check_status(lookup.status, "space lookup").map_err(NodeError::Execution)?;
        if response_id(&lookup) != Some(space) {
            return Err(NodeError::Execution(
                "The Capacities token does not have access to the selected space".into(),
            ));
        }
    }
    let mut output = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let origin = Source {
            port: "main".into(),
            index: offset + index as u32,
        };
        let result = prepare(c, item, op, |name| render(name, &origin)).and_then(|write| {
            let uncertain = || String::from("Check the space before repeating the write");
            let reply = send(write).map_err(|_| uncertain())?;
            if op == "createObject" && matches!(reply.status, 400 | 404 | 422) {
                return Err(format!(
                    "Capacities rejected object creation (HTTP {}); check that the Capacities structure supports Markdown and belongs to the selected space",
                    reply.status
                ));
            }
            check_status(reply.status, if op == "appendDailyNote" { "daily note append" } else { "creation" })?;
            Ok(if op == "appendDailyNote" {
                json!({"spaceId":space,"status":"accepted"})
            } else {
                json!({"spaceId":space,"id":response_id(&reply).ok_or_else(uncertain)?})
            })
        });
        match result {
            Ok(value) => output.push(Outcome::Item(OutputItem {
                port: "main".into(),
                item: value.to_string(),
                origin: Some(origin),
            })),
            Err(message) => {
                output.push(Outcome::Failure(ItemError { origin, message }));
                if !collect {
                    break;
                }
            }
        }
    }
    Ok(output)
}

#[cfg(test)]
mod tests;
