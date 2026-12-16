use chrono::NaiveDate;
use guest::wormation::node::host::{self, HttpRequest, HttpResponse};
use serde_json::{Value, json};
use url::Url;
use uuid::Uuid;
use wormation_plugin_sdk::guest::{self, Context, Descriptor, NodeError, NodeResult, PortItems};

const BASE: &str = "https://api.capacities.io";
const KIND: &str = "capacities.write";
struct Capacities;

impl guest::exports::wormation::node::node::Guest for Capacities {
    fn descriptors() -> Vec<Descriptor> {
        vec![Descriptor {
            kind:KIND.into(),display_name:"Capacities".into(),category:"Integrations".into(),
            description:"Append daily notes, create Markdown objects and save web links.".into(),
            icon:"notebook-pen".into(),inputs:vec!["main".into()],outputs:vec!["main".into()],dynamic_outputs:false,
            config_schema:json!({"fields":[
                {"name":"operation","label":"Operation","type":"select","default":"appendDailyNote","options":[
                    {"value":"appendDailyNote","label":"Append to Daily Note"},
                    {"value":"createObject","label":"Create Object from Markdown"},
                    {"value":"saveWebLink","label":"Save Web Link"}
                ]},
                {"name":"spaceId","label":"Space ID","type":"string","required":true,"runtimeExpression":false},
                {"name":"structureId","label":"Structure ID","type":"string","required":true,"showIf":{"operation":["createObject"]}},
                {"name":"date","label":"Date (YYYY-MM-DD)","type":"string","expression":true,"showIf":{"operation":["appendDailyNote"]}},
                {"name":"url","label":"Web link URL","type":"string","expression":true,"default":"{{ $json.url }}","showIf":{"operation":["saveWebLink"]}},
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
        let output = run(&config, &items, |req| host::http_fetch(&req))?;
        Ok(NodeResult::Output(vec![PortItems {
            port: "main".into(),
            items: json!(output).to_string(),
        }]))
    }
}
guest::export!(Capacities with_types_in guest);

fn render(template: &str, item: &Value) -> Result<String, String> {
    let mut rest = template;
    let mut out = String::new();
    while let Some((prefix, tail)) = rest.split_once("{{") {
        out.push_str(prefix);
        let (expr, next) = tail.split_once("}}").ok_or("Unclosed expression")?;
        let path = expr
            .trim()
            .strip_prefix("$json.")
            .ok_or("Use a $json field or map the value upstream")?;
        let value = path
            .split('.')
            .try_fold(item, |v, k| v.get(k))
            .ok_or("Missing input field")?;
        match value {
            Value::String(s) => out.push_str(s),
            Value::Number(_) | Value::Bool(_) => out.push_str(&value.to_string()),
            _ => return Err("Expected a scalar input field".into()),
        }
        if out.len() > 200_000 {
            return Err("Rendered field exceeds 200,000 bytes".into());
        }
        rest = next;
    }
    out.push_str(rest);
    Ok(out)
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
        method: if body.is_some() { "POST" } else { "GET" }.into(),
        url: format!("{BASE}/{path}"),
        headers,
        body: body.map(|b| b.to_string().into_bytes()),
    }
}

fn prepare(c: &Value, item: &Value, op: &str) -> Result<HttpRequest, String> {
    let field = |name: &str, default: &str| render(c[name].as_str().unwrap_or(default), item);
    let md = field(
        "markdown",
        if op == "saveWebLink" {
            ""
        } else {
            "{{ $json.markdown }}"
        },
    )?;
    if md.len() > 200_000 || (op != "saveWebLink" && md.trim().is_empty()) {
        return Err("Enter Markdown up to 200,000 bytes".into());
    }
    let key = field("retryKey", "")?;
    if key.len() > 255 || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("Use at most 255 visible ASCII characters for the idempotency key".into());
    }
    let (path, body) = match op {
        "appendDailyNote" => {
            let mut body = json!({"markdown":md});
            let date = field("date", "")?;
            if !date.trim().is_empty() {
                let date = date
                    .trim()
                    .parse::<NaiveDate>()
                    .map_err(|_| "Expected YYYY-MM-DD")?;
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
            let raw = field("url", "{{ $json.url }}")?;
            let url = Url::parse(raw.trim()).map_err(|_| "Invalid web link")?;
            if raw.len() > 8192
                || !matches!(url.scheme(), "http" | "https")
                || !url.has_host()
                || !url.username().is_empty()
                || url.password().is_some()
            {
                return Err("Use an HTTP(S) URL without credentials up to 8 KiB".into());
            }
            let mut body = json!({"url":url.as_str()});
            if !md.is_empty() {
                body["markdown"] = json!(md)
            }
            ("object/url", body)
        }
        _ => return Err("Select a Capacities operation".into()),
    };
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

fn run(
    c: &Value,
    items: &[Value],
    mut send: impl FnMut(HttpRequest) -> Result<HttpResponse, String>,
) -> Result<Vec<Value>, NodeError> {
    if c["baseUrl"].as_str().unwrap_or(BASE).trim_end_matches('/') != BASE {
        return Err(NodeError::Config("Use https://api.capacities.io".into()));
    }
    let space = c["spaceId"]
        .as_str()
        .unwrap_or_default()
        .trim()
        .parse::<Uuid>()
        .map_err(|_| NodeError::Config("Enter the Capacities space UUID".into()))?;
    if items.len() > 15 {
        return Err(NodeError::Config(
            "Split into batches of at most 15 items".into(),
        ));
    }
    if items.is_empty() {
        return Ok(vec![]);
    }
    let op = c["operation"].as_str().unwrap_or("appendDailyNote");
    let writes = items
        .iter()
        .map(|item| prepare(c, item, op))
        .collect::<Result<Vec<_>, _>>()
        .map_err(NodeError::Config)?;
    let lookup = send(request("space", None, "")).map_err(|_| {
        NodeError::Execution(
            "Space lookup failed; check the credential and destination grant".into(),
        )
    })?;
    if !(200..300).contains(&lookup.status) || response_id(&lookup) != Some(space) {
        return Err(NodeError::Execution(format!(
            "Cannot verify selected Capacities space (HTTP {})",
            lookup.status
        )));
    }
    let mut output = Vec::new();
    for (index, write) in writes.into_iter().enumerate() {
        let uncertain = || {
            NodeError::Execution(format!(
                "Item {}: check the space before repeating the write",
                index + 1
            ))
        };
        let reply = send(write).map_err(|_| uncertain())?;
        if !(200..300).contains(&reply.status) {
            return Err(NodeError::Execution(format!(
                "Item {}: Capacities returned HTTP {}; check the space before retrying",
                index + 1,
                reply.status
            )));
        }
        output.push(if op == "appendDailyNote" {
            json!({"spaceId":space,"status":"accepted"})
        } else {
            json!({"spaceId":space,"id":response_id(&reply).ok_or_else(uncertain)?})
        });
    }
    Ok(output)
}

#[cfg(test)]
mod tests;
