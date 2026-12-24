use guest::host::{self, HttpRequest, HttpResponse};
use serde_json::{Value, json};
use std::cell::Cell;
use uuid::Uuid;
use wormation_plugin_sdk::guest_v3::{
    self as guest, Capability, Context, Descriptor, ItemError, NodeError, NodeResult, Outcome,
    OutputItem, Source,
};

mod browse;
mod definitions;
mod fields;
mod payload;
mod properties;
mod request;
mod response;
#[cfg(test)]
mod tests;

const BASE: &str = "https://api.capacities.io";
const KIND: &str = "capacities.api";
const RESPONSE_LIMIT: usize = 512 * 1024;
#[derive(Clone, Copy)]
struct Budget {
    bytes: usize,
    items: usize,
}

const OUTPUT_LIMIT: Budget = Budget {
    bytes: 16 * 1024 * 1024,
    items: 100_000,
};

fn exhausted() -> NodeError {
    NodeError::Execution(
        "Capacities output limit reached. Use smaller batches; check earlier writes before restarting".into(),
    )
}
const ONE_CHECK: &str = "Property names, option names and plain values can't be combined with the Space ID check. Leave Space ID empty or use typed values";
const UNCERTAIN: &str = "Check the space before repeating the write";

// Protocol 0.3 reuses a single guest instance across windows of one execution.
thread_local! {
    static REMAINING: Cell<Budget> = const { Cell::new(OUTPUT_LIMIT) };
}

struct Capacities;
impl guest::exports::wormation::node::node::Guest for Capacities {
    fn descriptors() -> Vec<Descriptor> {
        vec![fields::descriptor()]
    }

    fn output_ports(_: String, _: String) -> Vec<String> {
        vec!["main".into()]
    }

    fn execute(kind: String, ctx: Context) -> Result<NodeResult, NodeError> {
        if kind != KIND {
            return Err(NodeError::Config("Unknown Capacities node".into()));
        }
        let batch = ctx
            .batch
            .ok_or_else(|| NodeError::Config("Expected batch context".into()))?;
        if ctx.resumed || batch.total > 1024 {
            return Err(NodeError::Config(
                "Expected a fresh batch of at most 1024 items".into(),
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
        let window = Window {
            offset: batch.offset,
            total: batch.total,
            collect: ctx.collect_item_errors,
        };
        REMAINING
            .with(|budget| {
                window.run(
                    &config,
                    &items,
                    budget,
                    |name, origin| {
                        let value = host::render(name, origin)?;
                        serde_json::from_str(&value).map_err(|_| "Invalid rendered field".into())
                    },
                    |req| host::http_fetch(&req),
                )
            })
            .map(NodeResult::Output)
    }
}
guest::export_v3!(Capacities with_types_in guest);

struct Window {
    offset: u32,
    total: u32,
    collect: bool,
}

impl Window {
    fn run(
        &self,
        config: &Value,
        items: &[Value],
        budget: &Cell<Budget>,
        render: impl Fn(&str, &Source) -> Result<Value, String>,
        mut send: impl FnMut(HttpRequest) -> Result<HttpResponse, String>,
    ) -> Result<Vec<Outcome>, NodeError> {
        let op = fields::operation(config).map_err(NodeError::Config)?;
        let space = request::validate(config, op).map_err(NodeError::Config)?;
        if self.offset == 0 {
            budget.set(OUTPUT_LIMIT);
            definitions::forget();
            if let Some(expected) = space {
                let lookup = send(request::lookup()).map_err(|_| {
                    NodeError::Execution(
                        "Space lookup failed; check the credential and destination grant".into(),
                    )
                })?;
                response::check_status(&lookup, "space lookup").map_err(NodeError::Execution)?;
                if response::id(&lookup) != Some(expected) {
                    return Err(NodeError::Execution(
                        "The Capacities token does not have access to the selected space".into(),
                    ));
                }
            }
        }
        let mut output = Vec::with_capacity(items.len());
        for (index, item) in items.iter().enumerate() {
            let origin = Source {
                port: "main".into(),
                index: self.offset + index as u32,
            };
            // Reserve a full reply before dispatch, including for non-idempotent writes.
            let mut remaining = budget.get();
            if remaining.bytes < RESPONSE_LIMIT || (op.write && remaining.items == 0) {
                return Err(exhausted());
            }
            let result =
                request::prepare(config, item, op, |name| render(name, &origin)).and_then(|p| {
                    let mut req = p.request;
                    if let Some(structure) = p.resolve {
                        if space.is_some() {
                            return Err(ONE_CHECK.into());
                        }
                        if self.offset == 0 {
                            definitions::load(&mut send);
                        }
                        definitions::apply(&mut req, &structure)?;
                    }
                    let reply = send(req).map_err(|_| {
                        if op.write {
                            UNCERTAIN.to_string()
                        } else {
                            format!(
                                "Capacities {} failed; check connection and response size",
                                op.title()
                            )
                        }
                    })?;
                    response::map(op, config, space, p.deletion, p.browse, &reply)
                });
            match result {
                Ok(rows) => {
                    remaining.items = remaining
                        .items
                        .checked_sub(rows.len())
                        .ok_or_else(exhausted)?;
                    for row in rows {
                        let item = row.to_string();
                        remaining.bytes = remaining
                            .bytes
                            .checked_sub(item.len())
                            .ok_or_else(exhausted)?;
                        output.push(Outcome::Item(OutputItem {
                            port: "main".into(),
                            item,
                            origin: Some(origin.clone()),
                        }));
                    }
                }
                Err(message) => {
                    remaining.bytes = remaining
                        .bytes
                        .checked_sub(message.len())
                        .ok_or_else(exhausted)?;
                    output.push(Outcome::Failure(ItemError { origin, message }));
                    if !self.collect {
                        break;
                    }
                }
            }
            budget.set(remaining);
        }
        // Later windows have no request to spare, so read the definitions now.
        if self.offset == 0
            && space.is_none()
            && self.total as usize > items.len()
            && definitions::expected(config, op)
        {
            definitions::load(&mut send);
        }
        Ok(output)
    }
}
