use super::*;
use chrono::{DateTime, NaiveDate};
use fields::Operation;
use url::Url;

pub struct Prepared {
    pub request: HttpRequest,
    pub deletion: Option<(Uuid, bool)>,
    pub browse: Option<browse::Browser>,
}

fn request(op: &Operation) -> HttpRequest {
    HttpRequest {
        method: op.method.into(),
        url: format!("{BASE}{}", op.path),
        headers: vec![("X-Capacities-Api-Version".into(), "1.0.0".into())],
        timeout_ms: 30_000,
        max_response_bytes: if matches!(op.name, "appendDailyNote" | "deleteObject") {
            0
        } else {
            RESPONSE_LIMIT as u32
        },
        body: None,
    }
}

pub fn lookup() -> HttpRequest {
    request(&fields::READS[0])
}

fn flag(config: &Value, name: &str) -> Result<bool, String> {
    config.get(name).map_or(Ok(false), |v| {
        v.as_bool()
            .ok_or_else(|| format!("{name} must be a fixed boolean"))
    })
}

fn choice<'a>(config: &'a Value, name: &str, values: &[&'a str]) -> Result<&'a str, String> {
    match config.get(name) {
        None => Ok(values[0]),
        Some(v) => v
            .as_str()
            .filter(|v| values.contains(v))
            .ok_or_else(|| format!("Select a valid {name}")),
    }
}

fn number(c: &Value, name: &str, default: u64, max: u64) -> Result<u64, String> {
    match c.get(name) {
        None => Ok(default),
        Some(v) => v
            .as_u64()
            .filter(|v| (1..=max).contains(v))
            .ok_or_else(|| format!("{name} must be an integer from 1 to {max}")),
    }
}

pub fn validate(c: &Value, op: &Operation) -> Result<Option<Uuid>, String> {
    if let Some(base) = c.get("baseUrl")
        && base.as_str().map(|s| s.trim_end_matches('/')) != Some(BASE)
    {
        return Err(format!("Use {BASE}"));
    }
    if op.method == "GET" || matches!(op.name, "searchObjects" | "browse") {
        if op.has_results() {
            flag(c, "keepPage")?;
        }
        if op.name == "browse" {
            choice(
                c,
                "browseFor",
                &["objects", "tags", "structures", "collections", "properties"],
            )?;
        }
        if op.name.starts_with("list") {
            number(c, "pageSize", 100, 100)?;
        }
        if op.name == "searchObjects" {
            number(c, "limit", 20, 50)?;
        }
        if op.name == "listByTime" {
            choice(c, "mode", &["createdAt", "lastUpdated"])?;
        }
        return Ok(None);
    }
    let space = payload::parse_uuid(c["spaceId"].as_str().unwrap_or_default().trim())
        .ok_or("Enter the Capacities space UUID")?;
    if matches!(op.name, "createObject" | "createStructuredObject")
        && !c["structureId"]
            .as_str()
            .is_some_and(|s| s.contains("{{") || payload::structure(s.trim()))
    {
        return Err("Select a built-in structure ID or a structure UUID".into());
    }
    if matches!(op.name, "appendDailyNote" | "appendBlocks" | "saveWebLink") {
        choice(c, "contentFormat", &["markdown", "blocks"])?;
    }
    match op.name {
        "appendDailyNote" => {
            flag(c, "noTimeStamp")?;
        }
        "appendBlocks" => {
            choice(c, "position", &["end", "start", "after_block"])?;
        }
        "deleteObject" => {
            if !flag(c, "confirmDeleteObject")? {
                return Err("Confirm object deletion".into());
            }
            if flag(c, "hardDelete")? && !flag(c, "confirmPermanent")? {
                return Err("Confirm permanent deletion separately".into());
            }
        }
        "deleteBlock" if !flag(c, "confirmDeleteBlock")? => {
            return Err("Confirm deletion of the block and its children".into());
        }
        "updateObject" if c.get("deleteRequested").is_some() => {
            return Err("Use Delete Object to move an object to trash".into());
        }
        _ => {}
    }
    Ok(Some(space))
}

struct Inputs<'a> {
    config: &'a Value,
    item: &'a Value,
    render: &'a dyn Fn(&str) -> Result<Value, String>,
}

impl Inputs<'_> {
    fn structure(&self) -> Result<String, String> {
        let s = if self.config["structureId"]
            .as_str()
            .is_some_and(|s| s.contains("{{"))
        {
            self.required("structureId")?
        } else {
            self.config["structureId"]
                .as_str()
                .unwrap_or_default()
                .to_owned()
        };
        if !payload::structure(s.trim()) {
            return Err("Invalid structure ID".into());
        }
        Ok(s.trim().to_owned())
    }

    fn value(&self, name: &str) -> Result<Option<Value>, String> {
        if self.config.get(name).is_none() {
            return Ok(None);
        }
        (self.render)(name)
            .map(Some)
            .map_err(|_| format!("Could not render {name}"))
    }

    fn data(&self, name: &str) -> Result<Option<Value>, String> {
        if self.config[name].is_null()
            || self.config[name]
                .as_str()
                .is_some_and(|s| s.trim().is_empty())
        {
            return Ok(None);
        }
        self.value(name)
    }

    fn text(&self, name: &str) -> Result<String, String> {
        match self.value(name)? {
            None | Some(Value::Null) => Ok(String::new()),
            Some(Value::String(s)) => Ok(s),
            _ => Err(format!("{name} must be text")),
        }
    }

    fn required(&self, name: &str) -> Result<String, String> {
        let value = self.text(name)?;
        if value.trim().is_empty() {
            return Err(format!("Enter {name}"));
        }
        Ok(value)
    }

    fn uuid(&self, name: &str) -> Result<Uuid, String> {
        payload::parse_uuid(self.required(name)?.trim())
            .ok_or_else(|| format!("Enter a UUID for {name}"))
    }

    fn copy_text(&self, body: &mut Value, key: &str) -> Result<(), String> {
        let s = self.text(key)?;
        if !s.trim().is_empty() {
            body[key] = json!(s);
        }
        Ok(())
    }

    fn filters(&self) -> Result<Option<Value>, String> {
        let ids = self.data("structureIds")?;
        if let Some(value) = &ids
            && !value.as_array().is_some_and(|a| {
                (1..=25).contains(&a.len())
                    && a.iter().all(|v| v.as_str().is_some_and(payload::structure))
            })
        {
            return Err("Supply an array of 1–25 structure IDs".into());
        }
        Ok(ids)
    }

    fn list(&self, op: &str, url: &mut Url) -> Result<(), String> {
        let mut query = url.query_pairs_mut();
        if op == "listByTime" {
            query.append_pair(
                "mode",
                choice(self.config, "mode", &["createdAt", "lastUpdated"])?,
            );
            let from = self.text("from")?;
            let to = self.text("to")?;
            if from.is_empty() && to.is_empty() {
                return Err("Specify a UTC time range".into());
            }
            let mut start = None;
            for (key, s) in [("range[from]", from), ("range[to]", to)] {
                if s.is_empty() {
                    continue;
                }
                let time = DateTime::parse_from_rfc3339(&s)
                    .ok()
                    .filter(|_| s.ends_with('Z'))
                    .ok_or("Use a UTC timestamp ending in Z")?;
                if start.is_some_and(|t| t > time) {
                    return Err("From must not be later than To".into());
                }
                start = Some(time);
                query.append_pair(key, &s);
            }
            if let Some(Value::Array(ids)) = self.filters()? {
                for id in ids {
                    query.append_pair("structureId", id.as_str().unwrap_or_default());
                }
            }
        } else {
            let id = match op {
                "listByStructure" => self.structure()?,
                "listByTag" => self.uuid("tagId")?.to_string(),
                "listByCollection" => self.uuid("collectionId")?.to_string(),
                "listBacklinks" => self.uuid("objectId")?.to_string(),
                _ => return Err("Invalid list operation".into()),
            };
            query.append_pair("id", &id);
        }
        let cursor = self.text("cursor")?;
        if !cursor.is_empty() {
            payload::parse_uuid(&cursor).ok_or("Invalid cursor UUID")?;
            query.append_pair("cursor", &cursor);
        }
        query.append_pair(
            "pageSize",
            &number(self.config, "pageSize", 100, 100)?.to_string(),
        );
        Ok(())
    }

    fn markdown(&self, body: &mut Value, optional: bool) -> Result<(), String> {
        let md = if !optional && self.config.get("markdown").is_none() {
            self.item["markdown"]
                .as_str()
                .unwrap_or_default()
                .to_owned()
        } else {
            self.text("markdown")?
        };
        if md.len() > 200_000 {
            return Err("Capacities Markdown must be at most 200,000 bytes".into());
        }
        if !optional && md.trim().is_empty() {
            return Err("enter the Markdown to write to Capacities".into());
        }
        if !md.is_empty() {
            body["markdown"] = json!(md);
        }
        Ok(())
    }

    fn content(&self, body: &mut Value, link: bool) -> Result<(), String> {
        if self.config["contentFormat"] == "blocks" {
            let blocks = self.data("blocks")?.ok_or("Enter blocks")?;
            if link {
                payload::block_map(&blocks)?;
            } else {
                payload::blocks(&blocks, true)?;
            }
            body["blocks"] = blocks;
            Ok(())
        } else {
            self.markdown(body, link)
        }
    }

    fn link(&self, body: &mut Value) -> Result<(), String> {
        let raw = if self.config.get("url").is_none() {
            self.item["url"].as_str().unwrap_or_default().to_owned()
        } else {
            self.text("url")?
        };
        let url = Url::parse(raw.trim()).map_err(|_| "Enter an HTTP(S) web link")?;
        if raw.len() > 8192
            || url.as_str().len() > 8192
            || !matches!(url.scheme(), "http" | "https")
            || !url.has_host()
            || !url.username().is_empty()
            || url.password().is_some()
        {
            return Err("Enter an HTTP(S) web link without credentials (at most 8 KiB)".into());
        }
        body["url"] = json!(url.as_str());
        for (name, kind) in [("title", "title"), ("description", "text")] {
            let value = self.text(name)?;
            if !value.is_empty() {
                body["properties"][name] = json!({"type":kind,(kind):{"value":value}});
            }
        }
        self.content(body, true)
    }

    fn structured(&self, body: &mut Value, update: bool) -> Result<(), String> {
        if let Some(ids) = self.data("collections")? {
            if !ids.as_array().is_some_and(|a| a.iter().all(payload::uuid)) {
                return Err("Collections must be an array of UUIDs".into());
            }
            body["collections"] = ids;
        }
        if let Some(props) = self.data("properties")? {
            payload::properties(&props)?;
            body["properties"] = props;
        }
        if let Some(blocks) = self.data("propertyBlocks")? {
            payload::block_map(&blocks)?;
            body["blocks"] = blocks;
        }
        if update {
            if body == &json!({}) {
                return Err("Supply properties, collections or block properties".into());
            }
            body["id"] = json!(self.uuid("objectId")?);
        } else {
            body["structureId"] = json!(self.structure()?);
        }
        Ok(())
    }

    fn body(&self, op: &str) -> Result<Value, String> {
        let c = self.config;
        let mut body = json!({});
        match op {
            "searchObjects" => {
                let query = self.required("query")?;
                if query.chars().count() > 512 {
                    return Err("Search query exceeds 512 characters".into());
                }
                body = json!({"query":query,"limit":number(c,"limit",20,50)?});
                if let Some(ids) = self.filters()? {
                    body["structureIds"] = ids;
                }
            }
            "appendDailyNote" => {
                self.content(&mut body, false)?;
                let date = self.text("date")?;
                if !date.trim().is_empty() {
                    let date = date
                        .trim()
                        .parse::<NaiveDate>()
                        .map_err(|_| "Enter a daily note date in YYYY-MM-DD form")?;
                    body["date"] = json!(format!("{date}T00:00:00.000Z"));
                }
                if flag(c, "noTimeStamp")? {
                    body["noTimeStamp"] = json!(true);
                }
            }
            "createObject" => {
                body["structureId"] = json!(self.structure()?);
                self.markdown(&mut body, false)?;
            }
            "saveWebLink" => self.link(&mut body)?,
            "createStructuredObject" | "updateObject" => {
                self.structured(&mut body, op == "updateObject")?
            }
            "updateFromMarkdown" => {
                body["id"] = json!(self.required("objectId")?);
                self.markdown(&mut body, false)?;
                let mut lines = body["markdown"].as_str().unwrap_or_default().lines();
                if lines.next() != Some("---") || !lines.any(|s| s.trim() == "---") {
                    return Err("Include YAML frontmatter between --- lines".into());
                }
            }
            "appendBlocks" => {
                body["id"] = json!(self.uuid("objectId")?);
                self.content(&mut body, false)?;
                self.copy_text(&mut body, "propertyId")?;
                let position = choice(c, "position", &["end", "start", "after_block"])?;
                body["position"] = json!({"type":position});
                if position == "after_block" {
                    body["position"]["after_block"] = json!({"id":self.required("afterBlockId")?});
                } else {
                    self.copy_text(&mut body, "parentBlockId")?;
                }
            }
            "updateBlock" => {
                body["id"] = json!(self.uuid("objectId")?);
                body["blockId"] = json!(self.required("blockId")?);
                self.copy_text(&mut body, "propertyId")?;
                let block = self.data("block")?.ok_or("Enter a replacement block")?;
                payload::block(&block)?;
                body["block"] = block;
            }
            _ => return Err("Invalid Capacities request".into()),
        }
        Ok(body)
    }
}

pub fn prepare(
    c: &Value,
    item: &Value,
    op: &Operation,
    render: impl Fn(&str) -> Result<Value, String>,
) -> Result<Prepared, String> {
    let inputs = Inputs {
        config: c,
        item,
        render: &render,
    };
    if op.name == "browse" {
        let target = c["browseFor"].as_str().unwrap_or("objects");
        let browser = browse::Browser::new(
            target,
            inputs.text("searchText")?,
            inputs.text("pick")?,
            if matches!(target, "objects" | "collections" | "properties") {
                inputs.text("browseStructure")?
            } else {
                String::new()
            },
        )?;
        let cursor = if browser.paged() {
            inputs.text("browseCursor")?
        } else {
            String::new()
        };
        let (route, config) = browser.query(&cursor)?;
        let route = fields::operation(READ, &json!({"operation":route}))?;
        let mut prepared = build(
            route,
            Inputs {
                config: &config,
                item,
                render: &|name| Ok(config[name].clone()),
            },
        )?;
        prepared.browse = Some(browser);
        return Ok(prepared);
    }
    build(op, inputs)
}

fn build(op: &Operation, inputs: Inputs<'_>) -> Result<Prepared, String> {
    let c = inputs.config;
    let mut req = request(op);
    let mut url = Url::parse(&req.url).map_err(|_| "Invalid Capacities route")?;
    let mut deletion = None;
    match op.name {
        "getSpace" | "getStructures" => {}
        "getObject" | "getMarkdown" => {
            url.query_pairs_mut()
                .append_pair("id", &inputs.uuid("objectId")?.to_string());
        }
        "deleteObject" => {
            let id = inputs.uuid("objectId")?;
            let hard = flag(c, "hardDelete")?;
            url.query_pairs_mut().append_pair("id", &id.to_string());
            if hard {
                url.query_pairs_mut().append_pair("hardDelete", "true");
            }
            deletion = Some((id, hard));
        }
        "deleteBlock" => {
            url.query_pairs_mut()
                .append_pair("objectId", &inputs.uuid("objectId")?.to_string())
                .append_pair("blockId", &inputs.uuid("blockId")?.to_string());
        }
        name if name.starts_with("list") => inputs.list(name, &mut url)?,
        name => {
            let body = serde_json::to_vec(&inputs.body(name)?).map_err(|_| "Invalid JSON body")?;
            if body.len() > 2 * 1024 * 1024 {
                return Err("Capacities JSON exceeds 2 MiB".into());
            }
            req.headers
                .push(("Content-Type".into(), "application/json".into()));
            req.body = Some(body);
        }
    }
    if op.method == "POST" && op.name != "searchObjects" {
        let key = inputs.text("retryKey")?;
        if key.len() > 255 || !key.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("use at most 255 visible ASCII characters for the idempotency key".into());
        }
        if !key.is_empty() {
            req.headers.push(("Idempotency-Key".into(), key));
        }
    }
    req.url = url.into();
    Ok(Prepared {
        request: req,
        deletion,
        browse: None,
    })
}
