use super::*;

/// Supply the resource that belongs to the operation, as the editor does.
fn paired(c: &Value) -> Value {
    let mut c = c.clone();
    if let Some(op) = c["operation"].as_str().and_then(fields::find) {
        c["resource"] = json!(op.resource);
    }
    c
}

/// Run a write. Tests that omit the operation append to the daily note.
fn run(
    c: &Value,
    items: &[Value],
    offset: u32,
    collect: bool,
    render: impl Fn(&str, &Source) -> Result<Value, String>,
    send: impl FnMut(HttpRequest) -> Result<HttpResponse, String>,
) -> Result<Vec<Outcome>, NodeError> {
    Window {
        offset,
        total: 0,
        collect,
    }
    .run(
        &daily_note(c),
        items,
        &Cell::new(OUTPUT_LIMIT),
        render,
        send,
    )
}
fn daily_note(c: &Value) -> Value {
    let mut c = c.clone();
    if c.get("operation").is_none() {
        c["operation"] = json!("appendDailyNote");
    }
    paired(&c)
}
fn prepare(
    c: &Value,
    item: &Value,
    name: &str,
    render: impl Fn(&str) -> Result<Value, String>,
) -> Result<HttpRequest, String> {
    let op = fields::find(name).ok_or("Unknown operation")?;
    Ok(request::prepare(c, item, op, render)?.request)
}
const SPACE: &str = "ac7abb59-b1fd-4102-b549-78e5443610ac";
const OBJECT: &str = "7d2e7f8a-4c3b-4e1d-9f0a-123456789abc";

#[test]
fn manifest_and_complete_schemas_match_sdk() {
    use wormation_plugin_sdk::forms;
    let m: Value = toml::from_str(include_str!("../manifest.toml")).unwrap();
    assert_eq!(m["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(m["hosts"], json!(["api.capacities.io"]));
    assert_eq!(m["kinds"], json!([KIND]));
    let generated = forms::connection(&json!({"kind":"bearer","id":"account","label":"Capacities",
        "kinds":[KIND],"origin":BASE,"fields":{"token":{"label":"API token"}}}))
    .unwrap();
    for k in ["credential_types", "credential_bindings"] {
        assert_eq!(m[k], generated[k]);
    }
    let d = fields::descriptor();
    assert_eq!(d.kind, KIND);
    assert_eq!(d.category, "Integrations");
    assert!(!d.automatic_retry);
    assert!(d.config_schema.len() <= 32768);
    let schema = forms::schema(serde_json::from_str(&d.config_schema).unwrap()).unwrap();
    let mut checked = json!({"fields": schema["fields"]});
    let mut requires = vec!["expressions", "batch", "http", "dependent-choices"]
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>();
    for (name, route) in schema["lookups"].as_object().unwrap() {
        checked = forms::with_lookup(checked, name, route.clone()).unwrap();
        requires.push(format!("choices:{name}"));
    }
    assert_eq!(checked, schema);
    let mut declared: Vec<String> =
        serde_json::from_value(m["execution"][KIND]["requires"].clone()).unwrap();
    declared.sort();
    requires.sort();
    assert_eq!(declared, requires);
    assert_eq!(m["execution"][KIND]["automatic_retry"], false);
    let fields = schema["fields"].as_array().unwrap();
    for (field, name) in fields.iter().zip(["resource", "operation", "spaceId"]) {
        assert_eq!(field["name"], name);
        assert_eq!(field["runtimeExpression"], false);
        assert_eq!(field["required"] == true, name != "spaceId");
    }
    for field in fields {
        if field["type"] == "boolean" {
            assert_eq!(field["default"], false);
            assert_eq!(field["runtimeExpression"], false);
        }
        if field["type"] == "code" {
            assert_eq!(field["jsonTemplate"], true);
            assert_eq!(field["expression"], true);
        }
    }
    for (name, reset) in [
        ("confirmDeleteObject", "operation"),
        ("confirmDeleteBlock", "operation"),
        ("hardDelete", "operation"),
        ("confirmPermanent", "hardDelete"),
    ] {
        let field = fields.iter().find(|f| f["name"] == name).unwrap();
        assert_eq!(field["confirmationFor"], reset);
    }
}

#[test]
fn nested_lookups_use_an_optional_literal_without_changing_execution_inputs() {
    let form = fields::schema();
    let fields = form["fields"].as_array().unwrap();
    let index = |name: &str| fields.iter().position(|f| f["name"] == name).unwrap();
    let parent = &fields[index("lookupStructure")];
    assert_eq!(parent["runtimeExpression"], false);
    assert_ne!(parent["required"], true);
    assert!(parent.get("default").is_none());
    assert_eq!(
        parent["showIf"]["operation"],
        json!(["listByCollection", "appendBlocks", "updateBlock"])
    );
    for child in ["propertyId", "collectionId"] {
        assert!(index("lookupStructure") < index(child));
        assert_eq!(form["lookups"][child]["within"]["field"], "lookupStructure");
    }
    for name in [
        "structureId",
        "updateStructure",
        "browseStructure",
        "tagId",
        "collectionId",
        "propertyId",
    ] {
        assert_eq!(fields[index(name)]["expression"], true);
    }
}

#[test]
fn merged_form_keeps_every_operation_and_input_of_the_two_old_nodes() {
    let old: Value = serde_json::from_str(include_str!("../fixtures/forms-1.0.0.json")).unwrap();
    let new = fields::schema();
    let new = new["fields"].as_array().unwrap();
    let named = |name: &Value| new.iter().find(|f| f["name"] == *name).unwrap();
    let mut operations = Vec::new();
    let mut inputs = std::collections::BTreeMap::<String, (Value, Vec<String>)>::new();
    for (kind, form) in old.as_object().unwrap() {
        for field in form["fields"].as_array().unwrap() {
            let name = field["name"].as_str().unwrap().to_owned();
            if name == "operation" {
                for choice in field["options"].as_array().unwrap() {
                    let op = fields::find(choice["value"].as_str().unwrap()).unwrap();
                    assert_eq!(op.write, kind == "capacities.write", "{}", op.name);
                    operations.push(op.name);
                }
                continue;
            }
            let shown = field["showIf"]["operation"].as_array();
            let shown = shown
                .into_iter()
                .flatten()
                .map(|v| v.as_str().unwrap().into());
            inputs
                .entry(name)
                .or_insert_with(|| (field.clone(), Vec::new()))
                .1
                .extend(shown);
        }
    }
    let listed = named(&json!("operation"))["options"].as_array().unwrap();
    let mut choices: Vec<_> = listed
        .iter()
        .map(|o| o["value"].as_str().unwrap())
        .collect();
    choices.sort_unstable();
    operations.sort_unstable();
    let added = ["createTask", "restoreObject", "updateTask"];
    choices.retain(|name| !added.contains(name));
    assert_eq!(choices, operations);
    assert_eq!(choices.len(), 21);
    assert!(
        listed
            .iter()
            .all(|o| o["parents"].as_array().unwrap().len() == 1)
    );
    let extra: Vec<_> = new
        .iter()
        .filter_map(|f| f["name"].as_str())
        .filter(|name| !inputs.contains_key(*name))
        .collect();
    assert_eq!(
        extra,
        [
            "resource",
            "operation",
            "lookupStructure",
            "simple",
            "taskTitle",
            "taskStatus",
            "taskDate",
            "updateStructure"
        ]
    );

    for (name, (mut before, mut shown)) in inputs {
        let mut after = named(&json!(name)).clone();
        if name == "spaceId" {
            shown = fields::OPERATIONS
                .iter()
                .filter(|op| op.write && !added.contains(&op.name))
                .map(|op| op.name.into())
                .collect();
            // Optional since 2.0.0. Saved values keep their meaning.
            before = after.clone();
        }
        if name == "keepPage" {
            // Since 2.0.0 these lists also expand into items.
            shown.extend(["getStructures".into(), "browse".into()]);
            before["label"] = after["label"].clone();
        }
        let mut now: Vec<String> =
            serde_json::from_value(after["showIf"]["operation"].take()).unwrap();
        now.retain(|name| !added.contains(&name.as_str()));
        now.sort_unstable();
        shown.sort_unstable();
        assert_eq!(now, shown, "{name}");
        before["showIf"]["operation"] = Value::Null;
        // Help texts and the reset rule may change; saved values may not.
        for field in [&mut before, &mut after] {
            let field = field.as_object_mut().unwrap();
            field.remove("description");
            field.remove("confirmationFor");
            field.remove("placeholder");
            if ["from", "to"].contains(&name.as_str()) {
                field.remove("label");
            }
        }
        assert_eq!(before, after, "{name}");
    }
}

#[test]
fn selectors_are_literal_matching_pairs() {
    let selected = |c: Value| fields::operation(&c).map(|op| op.name);
    assert_eq!(selected(json!({})), Ok("getSpace"));
    assert_eq!(selected(json!({"resource":"space"})), Ok("getSpace"));
    for op in fields::OPERATIONS {
        for (resource, _) in fields::RESOURCES {
            let pair = selected(json!({"resource":resource,"operation":op.name}));
            assert_eq!(
                pair.is_ok(),
                *resource == op.resource,
                "{resource} {}",
                op.name
            );
        }
    }
    for c in [
        json!({"resource":"objects"}),
        json!({"operation":"getObject"}),
        json!({"operation":"appendDailyNote","spaceId":SPACE}),
        json!({"resource":"space","operation":"unknown"}),
        json!({"resource":"unknown"}),
        json!({"resource":null}),
        json!({"resource":"objects","operation":null}),
        json!({"resource":["space"]}),
        json!({"resource":"{{ $json.resource }}"}),
        json!({"$expressions":{"operation":"{{ $json.op }}"}}),
        json!({"$expressions":{"resource":"{{ $json.resource }}"}}),
        json!([]),
        json!({"resource":"dailyNotes","operation":"appendDailyNote","spaceId":"Work"}),
        json!({"resource":"dailyNotes","operation":"appendDailyNote","spaceId":["x"]}),
    ] {
        for items in [vec![], vec![json!({"markdown":"x"})]] {
            let result = Window {
                offset: 0,
                total: 0,
                collect: true,
            }
            .run(
                &c,
                &items,
                &Cell::new(OUTPUT_LIMIT),
                |_, _| panic!(),
                |_| panic!("request sent for {c}"),
            );
            assert!(matches!(result, Err(NodeError::Config(_))), "{c}");
        }
    }
}

#[test]
fn only_writes_check_the_space_and_only_once() {
    for op in fields::OPERATIONS {
        let c = json!({"resource":op.resource,"operation":op.name,"spaceId":SPACE,
            "structureId":"RootPage","confirmDeleteObject":true,"confirmDeleteBlock":true});
        let mut calls = 0;
        let output = Window {
            offset: 0,
            total: 0,
            collect: false,
        }
        .run(
            &c,
            &[],
            &Cell::new(OUTPUT_LIMIT),
            |_, _| panic!(),
            |req| {
                assert_eq!(
                    (req.method.as_str(), req.url),
                    ("GET", format!("{BASE}/space"))
                );
                calls += 1;
                Ok(reply(json!({"id":SPACE})))
            },
        )
        .unwrap();
        assert!(output.is_empty());
        assert_eq!(calls, usize::from(op.write), "{}", op.name);
    }
}

#[test]
fn official_snapshot_covers_all_routes_when_available() {
    let path = std::path::Path::new("capacities-api.json");
    if !path.exists() {
        return;
    }
    let doc: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(doc["info"]["version"], "1.0.0");
    let mut count = 0;
    for (path, methods) in doc["paths"].as_object().unwrap() {
        if path.starts_with("/object/media/upload") {
            continue;
        }
        for (method, spec) in methods.as_object().unwrap() {
            let write = method != "get" && path != "/objects/search";
            let matched: Vec<_> = fields::OPERATIONS
                .iter()
                .filter(|o| o.method.eq_ignore_ascii_case(method) && o.path == path)
                // These share a route with a general operation.
                .filter(|o| o.resource != "tasks" && o.name != "restoreObject")
                .collect();
            assert_eq!(matched.len(), 1, "{method} {path}");
            assert_eq!(matched[0].write, write);
            let op = matched[0].name;
            let mut query = Vec::new();
            let mut key = false;
            for param in spec["parameters"].as_array().into_iter().flatten() {
                match param["in"].as_str() {
                    Some("header") if param["name"] == "Idempotency-Key" => key = true,
                    Some("query") => query.push(param["name"].as_str().unwrap()),
                    _ => panic!("unhandled parameter on {op}"),
                }
            }
            assert_eq!(key, write && method == "post");
            let expected: &[&str] = match op {
                "getObject" | "getMarkdown" => &["id"],
                "deleteObject" => &["hardDelete", "id"],
                "deleteBlock" => &["blockId", "objectId"],
                "listByTime" => &["cursor", "mode", "pageSize", "range", "structureId"],
                name if name.starts_with("list") => &["cursor", "id", "pageSize"],
                _ => &[],
            };
            query.sort_unstable();
            assert_eq!(query, expected, "{op}");
            let required = |schema: &Value| {
                let mut keys: Vec<String> = schema["required"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|v| v.as_str().unwrap().to_owned())
                    .collect();
                keys.sort_unstable();
                keys
            };
            let body = &spec["requestBody"]["content"]["application/json"]["schema"];
            let inputs: &[&str] = match op {
                "searchObjects" => &["query"],
                "createObject" => &["markdown", "structureId"],
                "createStructuredObject" => &["structureId"],
                "updateObject" | "appendBlocks" => &["id"],
                "updateFromMarkdown" => &["id", "markdown"],
                "saveWebLink" => &["url"],
                "updateBlock" => &["block", "blockId", "id"],
                _ => &[],
            };
            assert_eq!(required(body), inputs, "{op}");
            let response = &spec["responses"]["200"]["content"]["application/json"]["schema"];
            let result: &[&str] = match op {
                "getSpace" => &["id", "title"],
                "getStructures" => &["structures"],
                "getMarkdown" => &["id", "markdown", "structureId"],
                "searchObjects" => &["results"],
                name if name.starts_with("list") => &["hasMore", "nextCursor", "results"],
                "appendDailyNote" | "deleteObject" => &[],
                _ => &["collections", "id", "properties", "structureId"],
            };
            assert_eq!(required(response), result, "{op}");
            count += 1;
        }
    }
    assert_eq!(count, 20);
    // Browse has no route of its own.
    assert_eq!(fields::OPERATIONS.len(), count + 1 + 3);
}

fn build_request(c: Value) -> Result<request::Prepared, String> {
    let c = paired(&c);
    let op = fields::operation(&c)?;
    request::validate(&c, op)?;
    request::prepare(&c, &json!({}), op, |key| Ok(c[key].clone()))
}

#[test]
fn malformed_pages_and_provider_errors_fail_without_echoing_content() {
    let c = paired(&json!({"operation":"browse","browseFor":"tags"}));
    let row = json!({"id":OBJECT,"structureId":"RootPage","title":"private"});
    for (status, data, hint) in [
        (
            200,
            json!({"results":[],"nextCursor":null,"hasMore":true}),
            "cursor",
        ),
        (
            200,
            json!({"results":[row],"nextCursor":null,"hasMore":false}),
            "lookup",
        ),
        (401, json!({"message":"private"}), "401"),
        (429, json!({"message":"private"}), "rate limit"),
        (503, json!({"message":"private"}), "503"),
    ] {
        let out = Window {
            offset: 0,
            total: 0,
            collect: false,
        }
        .run(
            &c,
            &[json!({})],
            &Cell::new(OUTPUT_LIMIT),
            |_, _| panic!(),
            |_| {
                Ok(HttpResponse {
                    status,
                    ..reply(data.clone())
                })
            },
        )
        .unwrap();
        let error = failure(&out[0], 0);
        assert!(error.contains(hint) && !error.contains("private"));
    }
}

#[test]
fn writable_blocks_and_dates_follow_the_schema() {
    assert!(payload::block(&json!({"type":"EntityBlock","entityId":null})).is_ok());
    for block in [
        json!({"type":"TextBlock","tokens":[{"type":"LinkToken","text":"today","date":{}}]}),
        json!({"type":"TextBlock","toggle":{"isOpen":"false"}}),
        json!({"type":"GridBlock","columns":[[]],"dividers":[]}),
        json!({"type":"EntityBlock"}),
    ] {
        assert!(payload::block(&block).is_err());
    }
    let mut props = json!({"due":{"type":"date","date":{"start":"2026-01-02","recurrence":{
        "schedulingMode":"completionDate","interval":{"amount":1,"unit":"week"}}}}});
    assert!(payload::properties(&props).is_ok());
    props["due"]["date"]["recurrence"]["interval"]["amount"] = json!(0);
    assert!(payload::properties(&props).is_err());
    assert!(payload::parse_uuid("ffffffff-ffff-ffff-ffff-ffffffffffff").is_some());
    assert!(payload::parse_uuid("00000000-0000-0000-0000-000000000001").is_none());
}

#[test]
fn delete_requires_separate_static_confirmation_before_lookup() {
    for config in [
        json!({"operation":"deleteBlock","confirmDeleteObject":true}),
        json!({"operation":"deleteObject","confirmDeleteBlock":true}),
        json!({"operation":"deleteObject","confirmDeleteObject":"true"}),
        json!({"operation":"deleteObject","confirmDeleteObject":true,"hardDelete":true}),
        json!({"operation":"deleteObject","confirmDeleteObject":true,"hardDelete":true,"confirmPermanent":"{{ true }}"}),
        json!({"operation":"updateObject","deleteRequested":true}),
        json!({"operation":"deleteObject","$expressions":{"confirmDeleteObject":"{{ true }}"}}),
    ] {
        let mut c = config;
        c["spaceId"] = json!(SPACE);
        assert!(matches!(
            run(&c, &[json!({})], 0, true, |_, _| panic!(), |_| panic!()),
            Err(NodeError::Config(_))
        ));
    }
    for hard in [true, false] {
        let c = json!({"operation":"deleteObject","objectId":OBJECT,"spaceId":SPACE,
            "confirmDeleteObject":true,"confirmPermanent":true,"hardDelete":hard,"retryKey":"hidden"});
        let rows = run(
            &c,
            &[json!({})],
            15,
            false,
            |k, _| Ok(c[k].clone()),
            |req| {
                assert_eq!(req.method, "DELETE");
                assert_eq!(
                    req.url,
                    format!(
                        "{BASE}/object?id={OBJECT}{}",
                        if hard { "&hardDelete=true" } else { "" }
                    )
                );
                assert_eq!(req.headers.len(), 1);
                assert!(req.body.is_none());
                Ok(reply(Value::Null))
            },
        )
        .unwrap();
        assert_eq!(
            success(&rows[0], 15),
            json!({"status":if hard{"deleted"}else{"trashed"},"id":OBJECT,"spaceId":SPACE})
        );
    }
}

#[test]
fn result_items_preserve_order_duplicates_and_global_input_indices() {
    let first = json!({"id":OBJECT,"structureId":"RootPage","title":"B","other":{"results":[1,2]}});
    let second = json!({"id":SPACE,"structureId":"RootTag","title":"A"});
    let config = paired(&json!({"operation":"searchObjects","query":"demo"}));
    let budget = Cell::new(OUTPUT_LIMIT);
    let mut replies = [
        json!({"results":[]}),
        json!({"results":[first,second,first]}),
        json!({"results":[second]}),
    ]
    .into_iter();
    let mut output = Vec::new();
    for (offset, count) in [(13, 2), (15, 1)] {
        let rows = Window {
            offset,
            total: 0,
            collect: false,
        }
        .run(
            &config,
            &vec![json!({}); count],
            &budget,
            |k, _| Ok(config[k].clone()),
            |_| Ok(reply(replies.next().unwrap())),
        )
        .unwrap();
        output.extend(rows);
    }
    assert_eq!(output.len(), 4);
    assert_eq!(success(&output[0], 14), first);
    assert_eq!(success(&output[1], 14), second);
    assert_eq!(success(&output[2], 14), first);
    assert_eq!(success(&output[3], 15), second);
    assert_eq!(budget.get().items, OUTPUT_LIMIT.items - 4);
    assert_eq!(
        budget.get().bytes,
        OUTPUT_LIMIT.bytes - 2 * (first.to_string().len() + second.to_string().len())
    );
}

#[test]
fn list_and_search_expand_only_valid_results_and_allow_page_mode() {
    let item = json!({"id":OBJECT,"structureId":"RootPage","title":"Hello"});
    let window = Window {
        offset: 0,
        total: 0,
        collect: true,
    };
    for operation in [
        "searchObjects",
        "listByStructure",
        "listByTag",
        "listByCollection",
        "listBacklinks",
        "listByTime",
    ] {
        let mut config = paired(
            &json!({"operation":operation,"structureId":"RootPage","objectId":OBJECT,
            "collectionId":OBJECT,"tagId":OBJECT,"from":"2026-01-01T00:00:00Z","query":"hello"}),
        );
        let mut page = json!({"results":[item,item]});
        if operation != "searchObjects" {
            page["hasMore"] = json!(false);
            page["nextCursor"] = Value::Null;
        }
        for keep in [false, true] {
            config["keepPage"] = json!(keep);
            let mut empty = page.clone();
            empty["results"] = json!([]);
            let mut invalid = page.clone();
            invalid["results"][1] = Value::Null;
            let mut replies = [empty.clone(), invalid, page.clone()].into_iter();
            let output = window
                .run(
                    &config,
                    &[json!({}), json!({}), json!({})],
                    &Cell::new(OUTPUT_LIMIT),
                    |k, _| Ok(config[k].clone()),
                    |_| Ok(reply(replies.next().unwrap())),
                )
                .unwrap();
            assert_eq!(output.len(), 3);
            if keep {
                assert_eq!(success(&output[0], 0), empty);
                assert!(failure(&output[1], 1).contains("Invalid"));
                assert_eq!(success(&output[2], 2), page);
            } else {
                assert!(failure(&output[0], 1).contains("Invalid"));
                assert_eq!(success(&output[1], 2), item);
                assert_eq!(success(&output[2], 2), item);
            }
        }
        config["keepPage"] = json!("true");
        assert!(matches!(
            window.run(
                &config,
                &[json!({})],
                &Cell::new(OUTPUT_LIMIT),
                |_, _| panic!(),
                |_| panic!()
            ),
            Err(NodeError::Config(_))
        ));
    }
}

#[test]
fn structures_and_browse_results_become_items() {
    let page = json!({"id":"RootPage","title":"Page","propertyDefinitions":[],
        "collections":[{"id":OBJECT,"title":"Work"},{"id":SPACE,"title":"Archive"}]});
    let custom = json!({"id":OBJECT,"title":"Book","propertyDefinitions":[],"collections":[]});
    let structures = json!({"structures":[page,custom]});
    let work = json!({"id":OBJECT,"title":"Work","structureId":"RootPage"});
    let archive = json!({"id":SPACE,"title":"Archive","structureId":"RootPage"});
    let tag = json!({"id":OBJECT,"title":"Urgent","structureId":"RootTag"});
    let tags = json!({"results":[tag],"hasMore":true,"nextCursor":SPACE});
    let last = json!({"results":[],"hasMore":false,"nextCursor":null});
    let run = |config: &Value, data: &Value| {
        let config = paired(config);
        Window {
            offset: 15,
            total: 0,
            collect: true,
        }
        .run(
            &config,
            &[json!({})],
            &Cell::new(OUTPUT_LIMIT),
            |k, _| Ok(config[k].clone()),
            |_| Ok(reply(data.clone())),
        )
        .unwrap()
    };
    let get = json!({"operation":"getStructures"});
    let collections = json!({"operation":"browse","browseFor":"collections"});
    let browse_tags = json!({"operation":"browse","browseFor":"tags"});
    for (config, data, rows, kept) in [
        (&get, &structures, vec![&page, &custom], structures.clone()),
        (
            &get,
            &json!({"structures":[]}),
            vec![],
            json!({"structures":[]}),
        ),
        (
            &collections,
            &structures,
            vec![&archive, &work],
            json!({"options":[archive,work]}),
        ),
        (
            &browse_tags,
            &tags,
            vec![&tag],
            json!({"options":[tag],"hasMore":true,"nextCursor":SPACE}),
        ),
        (
            &browse_tags,
            &last,
            vec![],
            json!({"options":[],"hasMore":false,"nextCursor":null}),
        ),
    ] {
        let output = run(config, data);
        assert_eq!(output.len(), rows.len());
        for (item, row) in output.iter().zip(rows) {
            assert_eq!(success(item, 15), *row);
        }
        let mut keep = config.clone();
        keep["keepPage"] = json!(true);
        let output = run(&keep, data);
        assert_eq!(output.len(), 1);
        assert_eq!(success(&output[0], 15), kept);
    }
    // A selected match is already a single item.
    for keep in [false, true] {
        let pick =
            json!({"operation":"browse","browseFor":"collections","pick":"work","keepPage":keep});
        let output = run(&pick, &structures);
        assert_eq!(output.len(), 1);
        assert_eq!(success(&output[0], 15), work);
    }
    for data in [json!({}), json!({"structures":[page,null]})] {
        assert!(failure(&run(&get, &data)[0], 15).contains("Invalid"));
    }
}

#[test]
fn only_operations_with_a_list_offer_to_keep_it() {
    let lists: Vec<_> = fields::OPERATIONS
        .iter()
        .filter(|op| op.rows().is_some())
        .map(|op| op.name)
        .collect();
    assert_eq!(
        lists,
        [
            "getStructures",
            "browse",
            "searchObjects",
            "listByStructure",
            "listByTag",
            "listByCollection",
            "listByTime",
            "listBacklinks"
        ]
    );
    for op in lists {
        let c = paired(&json!({"operation":op,"keepPage":"true"}));
        let op = fields::operation(&c).unwrap();
        assert!(request::validate(&c, op).is_err());
    }
}

#[test]
fn expansion_respects_the_remaining_item_budget() {
    let config = paired(&json!({"operation":"searchObjects","query":"example"}));
    let item = json!({"id":SPACE,"structureId":"RootPage","title":"Hello"});
    let budget = Cell::new(Budget {
        items: 1,
        ..OUTPUT_LIMIT
    });
    let result = Window {
        offset: 15,
        total: 0,
        collect: true,
    }
    .run(
        &config,
        &[json!({})],
        &budget,
        |k, _| Ok(config[k].clone()),
        |_| Ok(reply(json!({"results":[item,item]}))),
    );
    assert!(
        matches!(result,Err(NodeError::Execution(message)) if message.contains("output limit"))
    );
}

#[test]
fn read_pages_keep_results_and_typed_filters() {
    let config = paired(
        &json!({"operation":"listByTime","mode":"lastUpdated","structureIds":["RootPage",SPACE],"keepPage":true,
        "from":"2026-01-01T00:00:00Z","cursor":OBJECT,"pageSize":1,"retryKey":"hidden"}),
    );
    let page = json!({"results":[],"nextCursor":null,"hasMore":false});
    let window = Window {
        offset: 15,
        total: 0,
        collect: false,
    };
    let rows=window.run(&config,&[json!({})],&Cell::new(OUTPUT_LIMIT), |k,source|{
        assert_eq!(source.index,15);
        Ok(config[k].clone())
    },|r|{
        assert_eq!(r.method,"GET");
        assert_eq!(r.url,format!("{BASE}/objects/time?mode=lastUpdated&range%5Bfrom%5D=2026-01-01T00%3A00%3A00Z&structureId=RootPage&structureId={SPACE}&cursor={OBJECT}&pageSize=1"));
        assert_eq!(r.headers.len(),1);
        Ok(reply(page.clone()))
    }).unwrap();
    assert_eq!(success(&rows[0], 15), page);
    for c in [
        json!({"operation":"listByTime"}),
        json!({"operation":"listByTime","from":"no"}),
        json!({"operation":"listByTime","to":"2026-01-01T00:00:00Z","from":"2026-02-01T00:00:00Z"}),
        json!({"operation":"listByTag","tagId":SPACE,"pageSize":101}),
        json!({"operation":"searchObjects","query":"x","limit":0}),
        json!({"operation":"searchObjects","query":"x","structureIds":[]}),
        json!({"operation":"searchObjects","query":"x","structureIds":vec!["RootPage";26]}),
        json!({"operation":"searchObjects","query":"q".repeat(513)}),
        json!({"operation":"listByCollection","collectionId":SPACE,"cursor":"?bad"}),
        json!({"operation":"deleteObject"}),
    ] {
        assert!(build_request(c).is_err());
    }
}

#[test]
fn browse_orders_deduplicates_and_requires_unambiguous_selection() {
    let data = json!({"results":[{"id":SPACE,"title":"zoo","structureId":"RootTag"},
        {"id":OBJECT,"title":"Alpha","structureId":"RootTag"},{"id":SPACE,"title":"zoo","structureId":"RootTag"}]});
    let browse = |pick: &str| {
        build_request(json!({"operation":"browse","browseFor":"tags","searchText":"a","pick":pick}))
            .unwrap()
    };
    let p = browse("");
    assert_eq!(p.request.url, format!("{BASE}/objects/search"));
    assert_eq!(
        serde_json::from_slice::<Value>(&p.request.body.unwrap()).unwrap(),
        json!({"query":"a","structureIds":["RootTag"],"limit":50})
    );
    let options = p.browse.unwrap().results(&data).unwrap();
    assert_eq!(options["options"].as_array().unwrap().len(), 2);
    assert_eq!(options["options"][0]["id"], OBJECT);
    assert_eq!(
        browse("ALPHA").browse.unwrap().results(&data).unwrap()["id"],
        OBJECT
    );
    assert!(browse("missing").browse.unwrap().results(&data).is_err());
    let mut duplicate = data;
    duplicate["results"][0]["title"] = json!("Alpha");
    assert!(browse("Alpha").browse.unwrap().results(&duplicate).is_err());
    assert_eq!(
        browse(SPACE).browse.unwrap().results(&duplicate).unwrap()["title"],
        "Alpha"
    );
    let props = json!({"structures":[{"id":"RootPage","propertyDefinitions":[{"id":"title","name":"","writable":true}]},
        {"id":"RootTask","propertyDefinitions":[{"id":"title","name":"Title"}]}]});
    let p=build_request(json!({"operation":"browse","browseFor":"properties","browseStructure":"RootPage","pick":"title"})).unwrap();
    assert_eq!(
        p.browse.unwrap().results(&props).unwrap(),
        json!({"title":"title","id":"title","structureId":"RootPage","writable":true})
    );
}

#[test]
fn structured_requests_preserve_types_and_ignore_inactive_fields() {
    let body = |mut c: Value| {
        c["spaceId"] = json!(SPACE);
        let p = build_request(c).unwrap();
        serde_json::from_slice::<Value>(&p.request.body.unwrap()).unwrap()
    };
    let props = json!({"a":{"type":"number","number":{"value":0}},"b":{"type":"boolean","boolean":{"value":false}}});
    assert_eq!(
        body(
            json!({"operation":"updateObject","objectId":OBJECT,"properties":props,"collections":[],"confirmDeleteObject":true})
        ),
        json!({"id":OBJECT,"properties":props,"collections":[]})
    );
    let blocks = json!([{"type":"GroupBlock","blocks":[{"type":"HorizontalLineBlock"}]}]);
    assert_eq!(
        body(
            json!({"operation":"appendDailyNote","blocks":blocks,"contentFormat":"blocks","markdown":"ignored","noTimeStamp":true})
        ),
        json!({"blocks":blocks,"noTimeStamp":true})
    );
    assert_eq!(
        body(
            json!({"operation":"appendBlocks","objectId":OBJECT,"markdown":"Hello","position":"after_block","afterBlockId":"abc","parentBlockId":"ignored"})
        ),
        json!({"id":OBJECT,"markdown":"Hello","position":{"type":"after_block","after_block":{"id":"abc"}}})
    );
    assert_eq!(
        body(
            json!({"operation":"saveWebLink","url":"https://example.test","title":"Note","description":"Example"})
        ),
        json!({"url":"https://example.test/","properties":{"title":{"type":"title","title":{"value":"Note"}},"description":{"type":"text","text":{"value":"Example"}}}})
    );
    for mut c in [
        json!({"operation":"updateObject","objectId":OBJECT}),
        json!({"operation":"updateObject","objectId":OBJECT,"collections":[false]}),
        json!({"operation":"updateObject","objectId":OBJECT,"properties":{"x":{"type":"number","number":{"value":"one"}}}}),
        json!({"operation":"appendDailyNote","contentFormat":"blocks","blocks":[]}),
        json!({"operation":"appendDailyNote","contentFormat":"blocks","blocks":[{"type":"GroupBlock","blocks":[{"type":"TextBlock","id":"nested"}]}]}),
        json!({"operation":"updateFromMarkdown","objectId":OBJECT,"markdown":"plain text"}),
        json!({"operation":"updateFromMarkdown","objectId":OBJECT,"markdown":"---\nopen: true"}),
        json!({"operation":"updateBlock","objectId":OBJECT,"blockId":"x","block":{"type":"CodeBlock","text":"missing lang"}}),
    ] {
        c["spaceId"] = json!(SPACE);
        assert!(build_request(c).is_err());
    }
}

#[test]
fn output_budget_stops_before_next_write_across_windows() {
    let budget = Cell::new(Budget {
        bytes: RESPONSE_LIMIT,
        ..OUTPUT_LIMIT
    });
    let c = daily_note(&json!({"spaceId":SPACE}));
    for offset in [15, 30] {
        let result = Window {
            offset,
            total: 0,
            collect: true,
        }
        .run(
            &c,
            &[json!({"markdown":"ok"})],
            &budget,
            |_, _| panic!(),
            |_| {
                assert_eq!(offset, 15);
                Ok(reply(Value::Null))
            },
        );
        assert_eq!(result.is_ok(), offset == 15);
    }
}
fn success(row: &Outcome, index: u32) -> Value {
    let Outcome::Item(item) = row else {
        panic!("expected a successful write")
    };
    assert_eq!(item.port, "main");
    let origin = item.origin.as_ref().unwrap();
    assert_eq!((origin.port.as_str(), origin.index), ("main", index));
    serde_json::from_str(&item.item).unwrap()
}
fn failure(row: &Outcome, index: u32) -> &str {
    let Outcome::Failure(error) = row else {
        panic!("expected an item error")
    };
    assert_eq!(
        (error.origin.port.as_str(), error.origin.index),
        ("main", index)
    );
    &error.message
}
fn reply(body: Value) -> HttpResponse {
    HttpResponse {
        status: 200,
        headers: vec![],
        body: body.to_string().into_bytes(),
    }
}
#[test]
fn append_preflights_once_and_accepts_empty_replies() {
    let mut calls = vec![];
    let output = run(
        &json!({"spaceId":SPACE,"date":"2024-02-29","retryKey":"{{ $json.key }}"}),
        &[
            json!({"markdown":"first","key":"a"}),
            json!({"markdown":"second","key":"b"}),
        ],
        0,
        false,
        |name, origin| {
            Ok(match name {
                "date" => json!("2024-02-29"),
                "retryKey" => json!(if origin.index == 0 { "a" } else { "b" }),
                _ => panic!("unexpected render"),
            })
        },
        |req| {
            calls.push(req);
            if calls.len() == 1 {
                Ok(reply(json!({"id":SPACE})))
            } else {
                Ok(HttpResponse {
                    status: 204,
                    headers: vec![],
                    body: vec![],
                })
            }
        },
    )
    .unwrap();
    assert_eq!(calls.len(), 3);
    assert_eq!(output.len(), 2);
    assert_eq!(calls[0].method, "GET");
    assert_eq!(calls[0].url, format!("{BASE}/space"));
    for (index, (md, key)) in [("first", "a"), ("second", "b")].into_iter().enumerate() {
        let r = &calls[index + 1];
        assert_eq!(r.method, "POST");
        assert_eq!(r.url, format!("{BASE}/blocks/daily-note/append"));
        assert!(r.headers.contains(&("Idempotency-Key".into(), key.into())));
        assert_eq!(
            serde_json::from_slice::<Value>(r.body.as_ref().unwrap()).unwrap(),
            json!({"markdown":md,"date":"2024-02-29T00:00:00.000Z"})
        );
        assert_eq!(r.max_response_bytes, 0);
        assert_eq!(
            success(&output[index], index as u32),
            json!({"spaceId":SPACE,"status":"accepted"})
        );
    }
}
#[test]
fn object_and_link() {
    for (op, path, body) in [
        (
            "createObject",
            "markdown",
            json!({"structureId":"RootPage","markdown":"hi"}),
        ),
        ("saveWebLink", "url", json!({"url":"https://example.org/"})),
    ] {
        let mut methods = vec![];
        let result = run(
            &json!({"spaceId":SPACE,"operation":op,"structureId":"RootPage"}),
            &[json!({"markdown":"hi","url":"https://example.org"})],
            0,
            false,
            |_, _| panic!("default"),
            |req| {
                methods.push(req.method.clone());
                assert!(
                    req.headers
                        .contains(&("X-Capacities-Api-Version".into(), "1.0.0".into()))
                );
                if req.method == "GET" {
                    return Ok(reply(json!({"id":SPACE})));
                }
                assert_eq!(req.url, format!("{BASE}/object/{path}"));
                assert_eq!(
                    serde_json::from_slice::<Value>(&req.body.unwrap()).unwrap(),
                    body
                );
                Ok(HttpResponse {
                    status: 201,
                    headers: vec![("X-Request-Id".into(), "private".into())],
                    ..reply(json!({"id":Uuid::nil(), "status":"created", "body":"private"}))
                })
            },
        )
        .unwrap();
        assert_eq!(methods, ["GET", "POST"]);
        assert_eq!(result.len(), 1);
        assert_eq!(
            success(&result[0], 0),
            json!({"spaceId":SPACE,"id":Uuid::nil()})
        );
    }
}
#[test]
fn limits_and_invalid_input() {
    for (n, key, ok) in [(100000, 255, true), (100001, 255, false), (1, 256, false)] {
        assert_eq!(
            prepare(
                &json!({"markdown":"é".repeat(n),"retryKey":"a".repeat(key)}),
                &json!({}),
                "appendDailyNote",
                |name| Ok(if name == "markdown" {
                    json!("é".repeat(n))
                } else {
                    json!("a".repeat(key))
                })
            )
            .is_ok(),
            ok
        );
    }
    for url in ["file:///etc", "https://u:p@example.org", "bad"] {
        assert!(
            prepare(&json!({"url":url}), &json!({}), "saveWebLink", |_| Ok(
                json!(url)
            ))
            .is_err()
        );
    }
}
#[test]
fn one_lookup_and_distinct_keys_and_origins_across_windows() {
    for n in [0, 1, 15, 16, 31, 1024] {
        let mut calls = (0, 0);
        for offset in (0..n.max(1)).step_by(15) {
            let items = vec![json!({"markdown":"hi"}); (n - offset).min(15)];
            let rows = run(
                &json!({"spaceId":SPACE,"retryKey":"{{ $json.key }}"}),
                &items,
                offset as u32,
                true,
                |name, origin| {
                    assert_eq!((name, origin.port.as_str()), ("retryKey", "main"));
                    Ok(json!(format!("key-{}", origin.index)))
                },
                |req| {
                    if req.method == "GET" {
                        assert_eq!(calls, (0, 0));
                        assert_eq!(req.url, format!("{BASE}/space"));
                        assert!(
                            !req.headers
                                .iter()
                                .any(|(name, _)| name == "Idempotency-Key")
                        );
                        calls.0 += 1
                    } else {
                        assert_eq!(req.method, "POST");
                        assert!(
                            req.headers
                                .contains(&("Idempotency-Key".into(), format!("key-{}", calls.1)))
                        );
                        calls.1 += 1
                    }
                    Ok(reply(json!({"id":SPACE})))
                },
            )
            .unwrap();
            assert_eq!(rows.len(), items.len());
            for (index, row) in rows.iter().enumerate() {
                assert_eq!(
                    success(row, (offset + index) as u32),
                    json!({"spaceId":SPACE,"status":"accepted"})
                );
            }
        }
        assert_eq!(calls, (1, n));
    }
}
#[test]
fn validation_failure_stops_or_collects_with_global_origins() {
    for collect in [false, true] {
        let mut writes = 0;
        let rows = run(
            &json!({"spaceId":SPACE}),
            &[
                json!({"markdown":"first"}),
                json!({}),
                json!({"markdown":"last"}),
            ],
            15,
            collect,
            |_, _| panic!(),
            |req| {
                assert_eq!(req.method, "POST");
                writes += 1;
                Ok(reply(Value::Null))
            },
        )
        .unwrap();
        assert_eq!(writes, 1 + usize::from(collect));
        assert_eq!(rows.len(), writes + 1);
        let receipt = json!({"spaceId":SPACE,"status":"accepted"});
        assert_eq!(success(&rows[0], 15), receipt);
        assert!(failure(&rows[1], 16).contains("Markdown"));
        if collect {
            assert_eq!(success(&rows[2], 17), receipt);
        }
    }
}
#[test]
fn rejected_writes_explain_the_remedy_without_echoing_provider_data() {
    for (status, hint) in [
        (403, "read/write scopes"),
        (422, "supports Markdown"),
        (429, "rate limit"),
    ] {
        let mut methods = vec![];
        let rows = run(
            &json!({"spaceId":SPACE,"operation":"createObject","structureId":"RootPage"}),
            &[json!({"markdown":"one"})],
            0,
            false,
            |_, _| panic!(),
            |req| {
                methods.push(req.method.clone());
                Ok(if req.method == "GET" {
                    reply(json!({"id":SPACE}))
                } else {
                    HttpResponse {
                        status,
                        ..reply(json!({"detail":"sentinel"}))
                    }
                })
            },
        )
        .unwrap();
        assert_eq!(methods, ["GET", "POST"]);
        assert_eq!(rows.len(), 1);
        let message = failure(&rows[0], 0);
        assert!(message.contains(hint) && message.contains(&status.to_string()));
        assert!(!message.contains("sentinel"));
    }
}

#[test]
fn failed_lookup_never_writes_even_when_collecting() {
    for lookup in [
        Err("transport sentinel".into()),
        Ok(HttpResponse {
            status: 403,
            ..reply(json!({"id":SPACE}))
        }),
        Ok(reply(json!({"id":Uuid::nil()}))),
    ] {
        let mut lookup = Some(lookup);
        let result = run(
            &json!({"spaceId":SPACE}),
            &[json!({"markdown":"one"}), json!({"markdown":"two"})],
            0,
            true,
            |_, _| panic!(),
            |req| {
                assert_eq!(req.method, "GET");
                lookup.take().expect("only one lookup")
            },
        );
        assert!(
            matches!(result, Err(NodeError::Execution(message)) if !message.contains("sentinel"))
        );
        assert!(lookup.is_none());
    }
}

#[test]
fn lost_acknowledgement_or_missing_id_never_replays_a_write() {
    use guest::exports::wormation::node::node::Guest;
    assert!(!Capacities::descriptors()[0].automatic_retry);
    let items = [
        json!({"markdown":"one","url":"https://example.org/a"}),
        json!({"markdown":"two","url":"https://example.org/b"}),
    ];
    for op in ["appendDailyNote", "createObject", "saveWebLink"] {
        let config = json!({
            "operation": op, "structureId": "RootPage",
            "spaceId": SPACE, "retryKey": "{{ $json.key }}"
        });
        for collect in [false, true] {
            let mut keys = vec![];
            let rows = run(
                &config,
                &items,
                15,
                collect,
                |_, origin| Ok(json!(format!("key-{}", origin.index))),
                |req| {
                    assert_eq!(req.method, "POST");
                    let (_, key) = req
                        .headers
                        .into_iter()
                        .find(|(k, _)| k == "Idempotency-Key")
                        .expect("key on every write");
                    keys.push(key);
                    if keys.len() == 1 {
                        if op == "appendDailyNote" {
                            return Err("timeout sentinel".into());
                        }
                        return Ok(reply(json!({"detail":"sentinel"})));
                    }
                    Ok(reply(json!({"id":Uuid::nil()})))
                },
            )
            .unwrap();
            assert_eq!(keys, &["key-15", "key-16"][..1 + usize::from(collect)]);
            assert_eq!(rows.len(), keys.len());
            assert_eq!(
                failure(&rows[0], 15),
                "Check the space before repeating the write"
            );
            if collect {
                let expected = if op == "appendDailyNote" {
                    json!({"spaceId":SPACE,"status":"accepted"})
                } else {
                    json!({"spaceId":SPACE,"id":Uuid::nil()})
                };
                assert_eq!(success(&rows[1], 16), expected);
            }
        }
    }
}

fn definitions() -> Value {
    json!({"structures":[
        {"id":"RootPage","propertyDefinitions":[{"id":"title","name":"","type":"title","writable":true}]},
        {"id":"RootTask","propertyDefinitions":[
            {"id":"title","name":"","type":"title","writable":true},
            {"id":"status","name":"Status","type":"label","writable":true,"multiple":false,
             "labelSet":[{"id":"s1","name":"Not started"},{"id":"s2","name":"Done"}]},
            {"id":"date","name":"Date","type":"date","writable":true},
            {"id":"p1","name":"Pages","type":"number","writable":true},
            {"id":"p2","name":"Urgent","type":"boolean","writable":true},
            {"id":"p3","name":"Topics","type":"label","writable":true,"multiple":true,
             "labelSet":[{"id":"a","name":"Work"},{"id":"b","name":"Home"},{"id":"c","name":"home"}]},
            {"id":"tags","name":"Tags","type":"entity","writable":true},
            {"id":"p4","name":"Summary","type":"richText","writable":true},
            {"id":"p5","name":"Twin","type":"text","writable":true},
            {"id":"p6","name":"twin","type":"text","writable":true},
            {"id":"made","name":"Created","type":"createdAt","writable":false}]}]})
}

fn task(properties: Value) -> Value {
    json!({"id":OBJECT,"structureId":"RootTask","collections":[],"properties":properties})
}

/// Answer reads and record every write as (method, path, body, key).
type Write = (String, String, Value, Option<String>);
fn exchange(c: &Value, items: &[Value]) -> (Vec<Outcome>, Vec<String>, Vec<Write>) {
    let (mut reads, mut writes, mut rows) = (vec![], vec![], vec![]);
    let (c, budget) = (paired(c), Cell::new(OUTPUT_LIMIT));
    for (n, window) in items.chunks(15).enumerate() {
        // The host allows one request per item and one more in the first window.
        let mut allowed = window.len() + usize::from(n == 0);
        rows.extend(
            Window {
                offset: n as u32 * 15,
                total: items.len() as u32,
                collect: true,
            }
            .run(
                &c,
                window,
                &budget,
                |k, origin| {
                    let v = &items[origin.index as usize][k];
                    Ok(if v.is_null() { c[k].clone() } else { v.clone() })
                },
                |req| {
                    assert!(allowed > 0, "host request limit reached");
                    allowed -= 1;
                    let path = req.url.strip_prefix(BASE).unwrap().to_owned();
                    if req.method == "GET" {
                        reads.push(path.clone());
                        return Ok(reply(match path.as_str() {
                            "/space/structures" => definitions(),
                            "/space" => json!({"id":SPACE}),
                            _ => panic!("{path}"),
                        }));
                    }
                    let body: Value = serde_json::from_slice(&req.body.unwrap()).unwrap();
                    let key = req
                        .headers
                        .into_iter()
                        .find(|(k, _)| k == "Idempotency-Key")
                        .map(|(_, v)| v);
                    writes.push((req.method, path, body, key));
                    Ok(reply(task(json!({
                        "title":{"type":"title","title":{"value":"Call"}},
                        "status":{"type":"label","label":[{"id":"s2","name":"Done"}]}}))))
                },
            )
            .unwrap(),
        );
    }
    (rows, reads, writes)
}

#[test]
fn plain_values_become_typed_properties_by_name_or_id() {
    let find = |id: &str| definitions()["structures"][if id == "RootTask" { 1 } else { 0 }].clone();
    let typed = json!({"type":"number","number":{"value":7}});
    let out = properties::resolve(
        &json!({"title":"Call","STATUS":"done","date":"2027-01-15","Pages":"320","urgent":true,
            "Topics":["Work","b"],"tags":[OBJECT,format!("capacities://{SPACE}/{OBJECT}")],"Summary":"Hi"}),
        &find("RootTask"),
    )
    .unwrap();
    assert_eq!(
        out,
        json!({"title":{"type":"title","title":{"value":"Call"}},
            "status":{"type":"label","label":[{"id":"s2","name":"Done"}]},
            "date":{"type":"date","date":{"dateResolution":"day","start":"2027-01-15"}},
            "p1":{"type":"number","number":{"value":320}},
            "p2":{"type":"boolean","boolean":{"value":true}},
            "p3":{"type":"label","label":[{"id":"a","name":"Work"},{"id":"b","name":"Home"}]},
            "tags":{"type":"entity","entity":[{"id":OBJECT},{"id":OBJECT}]},
            "p4":{"type":"richText","richText":{"value":[{"type":"TextToken","text":"Hi","style":{}}]}}})
    );
    let out = properties::resolve(
        &json!({"date":{"start":"2027-01-15T09:00:00+01:00","reminder":{"offset":"-PT15M"}},
            "Pages":typed,"status":null,"tags":null,"urgent":null}),
        &find("RootTask"),
    )
    .unwrap();
    assert_eq!(out["date"]["date"]["dateResolution"], "time");
    assert_eq!(out["date"]["date"]["reminder"]["offset"], "-PT15M");
    assert_eq!(out["p1"], typed);
    assert_eq!(out["status"], json!({"type":"label","label":[]}));
    assert_eq!(out["tags"], json!({"type":"entity","entity":[]}));
    assert_eq!(
        out["p2"],
        json!({"type":"boolean","boolean":{"value":null}})
    );
    for (values, hint) in [
        (json!({"Prio":"High"}), "Available: title, Status, Date"),
        (json!({"status":"Finished"}), "Available: Not started, Done"),
        (json!({"status":["Done","Not started"]}), "one option"),
        (json!({"Topics":"HOME"}), "single option"),
        (json!({"Twin":"x"}), "Several"),
        (json!({"Created":"2027-01-01"}), "read-only"),
        (json!({"Status":"Done","status":"Done"}), "twice"),
        (json!({"date":"15.01.2027"}), "YYYY-MM-DD"),
        (json!({"Pages":"many"}), "number"),
        (json!({"urgent":"yes"}), "true or false"),
        (json!({"tags":"Work"}), "Browse"),
        (json!({"title":""}), "not empty"),
        (json!({"title":null}), "not empty"),
        (
            json!({"Pages":{"type":"number","number":{"value":"7"}},"title":"x"}),
            "invalid typed",
        ),
    ] {
        let error = properties::resolve(&values, &find("RootTask")).unwrap_err();
        assert!(error.contains(hint), "{values}: {error}");
        // The same mistake must never reach a write.
        let c = json!({"operation":"updateObject","objectId":OBJECT,"updateStructure":"RootTask","properties":values});
        let (rows, _, writes) = exchange(&c, &[json!({})]);
        assert!(
            writes.is_empty() && failure(&rows[0], 0).contains(hint),
            "{values}"
        );
    }
}

#[test]
fn definitions_are_read_once_and_only_for_plain_values() {
    let one = [json!({})];
    let create = json!({"operation":"createStructuredObject","structureId":"RootTask","properties":{"Status":"Done"}});
    let done = json!({"status":{"type":"label","label":[{"id":"s2","name":"Done"}]}});
    for count in [1, 15, 16, 31] {
        let (rows, reads, writes) = exchange(&create, &vec![json!({}); count]);
        assert_eq!(reads, ["/space/structures"]);
        assert_eq!((rows.len(), writes.len()), (count, count));
        assert!(
            writes
                .iter()
                .all(|w| w.2 == json!({"structureId":"RootTask","properties":done}))
        );
    }
    // Plain values can first appear after the only window with a spare request.
    let template = json!({"operation":"createStructuredObject","structureId":"RootTask","properties":"{{ $json.properties }}"});
    let mut items = vec![json!({"properties":done}); 17];
    items[16] = json!({"properties":{"Status":"Done"}});
    let (rows, reads, writes) = exchange(&template, &items);
    assert_eq!((rows.len(), reads.len(), writes.len()), (17, 1, 17));
    assert_eq!(writes[16].2["properties"], done);

    let mut update = json!({"operation":"updateObject","objectId":OBJECT,"updateStructure":"RootTask","properties":{"Pages":1}});
    let (_, reads, writes) = exchange(&update, &one);
    assert_eq!(reads, ["/space/structures"]);
    assert_eq!(
        writes[0].2,
        json!({"id":OBJECT,"properties":{"p1":{"type":"number","number":{"value":1}}}})
    );
    update["updateStructure"] = json!("");
    let (rows, reads, writes) = exchange(&update, &one);
    assert!(reads.is_empty() && writes.is_empty() && failure(&rows[0], 0).contains("Structure ID"));

    // Capacities matches typed labels by ID, so the name is optional.
    let mut typed = create.clone();
    typed["properties"] = json!({"status":{"type":"label","label":[{"id":"s2"}]}});
    typed["spaceId"] = json!(SPACE);
    let (_, reads, writes) = exchange(&typed, &one);
    assert_eq!(reads, ["/space"]);
    assert_eq!(writes[0].2["properties"], typed["properties"]);

    // The space check takes the only spare request.
    let mut guarded = create.clone();
    guarded["spaceId"] = json!(SPACE);
    let (rows, reads, writes) = exchange(&guarded, &one);
    assert_eq!(reads, ["/space"]);
    assert!(writes.is_empty() && failure(&rows[0], 0).contains("Space ID"));

    let mut other = create;
    other["structureId"] = json!(SPACE);
    let (rows, _, writes) = exchange(&other, &one);
    assert!(writes.is_empty() && failure(&rows[0], 0).contains("does not exist"));
}

#[test]
fn unreadable_definitions_write_nothing_and_are_not_requested_again() {
    let c = paired(&json!({"operation":"createTask","taskTitle":"x","taskStatus":"Done"}));
    for status in [403, 429, 200] {
        let mut calls = 0;
        let rows = Window {
            offset: 0,
            total: 2,
            collect: true,
        }
        .run(
            &c,
            &[json!({}), json!({})],
            &Cell::new(OUTPUT_LIMIT),
            |k, _| Ok(c[k].clone()),
            |req| {
                assert_eq!(req.method, "GET");
                calls += 1;
                Ok(HttpResponse {
                    status,
                    headers: vec![],
                    body: b"[".to_vec(),
                })
            },
        )
        .unwrap();
        assert_eq!((calls, rows.len()), (1, 2));
        for (i, row) in rows.iter().enumerate() {
            assert!(failure(row, i as u32).contains("Nothing was written"));
        }
    }
}

#[test]
fn tasks_need_a_lookup_only_for_names() {
    let one = [json!({})];
    let c = json!({"operation":"createTask","taskTitle":" Call ","taskStatus":"Done","taskDate":"2027-01-15",
        "properties":{"Pages":2},"retryKey":"k"});
    let (rows, reads, writes) = exchange(&c, &one);
    assert_eq!(reads, ["/space/structures"]);
    assert_eq!(
        writes,
        [(
            "POST".into(),
            "/object".into(),
            json!({"structureId":"RootTask","properties":{
            "title":{"type":"title","title":{"value":"Call"}},
            "status":{"type":"label","label":[{"id":"s2","name":"Done"}]},
            "date":{"type":"date","date":{"dateResolution":"day","start":"2027-01-15"}},
            "p1":{"type":"number","number":{"value":2}}}}),
            Some("k".into())
        )]
    );
    let row = success(&rows[0], 0);
    assert_eq!(
        (&row["id"], &row["title"]),
        (&json!(OBJECT), &json!("Call"))
    );
    assert_eq!(row["properties"]["status"], "Done");

    let c = json!({"operation":"updateTask","objectId":OBJECT,"taskTitle":"New","taskDate":"2027-01-15","spaceId":SPACE});
    let (_, reads, writes) = exchange(&c, &one);
    assert_eq!(reads, ["/space"]);
    assert_eq!(
        (writes[0].0.as_str(), &writes[0].2["id"]),
        ("PATCH", &json!(OBJECT))
    );
    assert!(writes[0].2.get("structureId").is_none());

    for c in [
        json!({"operation":"createTask","taskStatus":"Done"}),
        json!({"operation":"createTask","taskTitle":"x","taskStatus":"Unknown"}),
        json!({"operation":"createTask","taskTitle":"x","taskDate":"tomorrow"}),
        json!({"operation":"createTask","taskTitle":"x","properties":{"title":"y"}}),
        json!({"operation":"updateTask","objectId":OBJECT}),
        json!({"operation":"updateTask","taskStatus":"Done"}),
    ] {
        let (rows, _, writes) = exchange(&c, &one);
        assert!(writes.is_empty(), "{c}");
        failure(&rows[0], 0);
    }
}

#[test]
fn errors_give_the_documented_reason() {
    let check = |status, body: Value| {
        response::check_status(
            &HttpResponse {
                status,
                ..reply(body)
            },
            "Objects: Update",
        )
        .unwrap_err()
    };
    let long = check(
        400,
        json!({"message":format!("✖ Invalid\n\u{1b}[31m  → at title {}", "é".repeat(400))}),
    );
    assert!(long.contains(": Invalid [31m → at title") && long.chars().count() < 400);
    assert!(!long.contains('\u{1b}') && !long.contains('\n'));
    assert!(
        check(
            403,
            json!({"code":"cap_scope_insufficient","details":{"missingScopes":["api:write"]}})
        )
        .ends_with("the token lacks api:write")
    );
    assert!(check(403, json!({"code":"objectCreationQuotaReached"})).contains("quota"));
    assert!(check(404, json!({"message":"No such object"})).contains("No such object"));
    for status in [401, 429, 500, 503] {
        assert!(!check(status, json!({"message":"internal detail"})).contains("internal"));
    }
    assert_eq!(
        check(400, json!([])),
        "Capacities rejected Objects: Update (HTTP 400)"
    );
}

#[test]
fn space_is_optional_and_copied_references_work() {
    let link = format!("capacities://{SPACE}/{OBJECT}");
    let c = json!({"operation":"restoreObject","objectId":link,"simple":true});
    let (rows, reads, writes) = exchange(&c, &[json!({})]);
    assert!(reads.is_empty());
    assert_eq!(writes[0].2, json!({"id":OBJECT,"deleteRequested":false}));
    assert_eq!(success(&rows[0], 0)["properties"]["title"], "Call");
    for space in [json!(""), json!(null)] {
        let c = json!({"operation":"appendDailyNote","markdown":"Hi","spaceId":space});
        let (rows, reads, _) = exchange(&c, &[json!({})]);
        assert!(reads.is_empty());
        assert_eq!(success(&rows[0], 0), json!({"status":"accepted"}));
    }
    for bad in [
        "capacities://x",
        &format!("https://example.org/{OBJECT}"),
        "Project",
    ] {
        assert!(payload::reference(bad).is_none());
    }
    for yaml in ["description: New", "---\ntags: Work\n---\nignored"] {
        assert!(
            build_request(
                json!({"operation":"updateFromMarkdown","objectId":OBJECT,"markdown":yaml})
            )
            .is_ok()
        );
    }
}

#[test]
fn simple_output_flattens_each_type() {
    let mut object = task(json!({
        "title":{"type":"title","title":{"value":"Call"}},
        "topics":{"type":"label","label":[{"id":"a","name":"Work"},{"id":"b","name":"Home"}]},
        "none":{"type":"label","label":[]},
        "tags":{"type":"entity","entity":[{"id":OBJECT}]},
        "day":{"type":"date","date":{"start":"2027-01-15T00:00:00.000Z","end":null}},
        "trip":{"type":"date","date":{"start":"a","end":"b"}},
        "text":{"type":"richText","richText":{"value":[{"type":"TextToken","text":"Hi "},{"type":"CodeToken","text":"x"}]}},
        "done":{"type":"boolean","boolean":{"value":false}}}));
    object["files"] = json!([{"url":"u"}]);
    properties::simplify(&mut object);
    assert_eq!(
        object,
        json!({"id":OBJECT,"structureId":"RootTask","collections":[],"title":"Call","files":[{"url":"u"}],
            "properties":{"title":"Call","topics":["Work","Home"],"none":null,"tags":[OBJECT],
                "day":"2027-01-15T00:00:00.000Z","trip":{"start":"a","end":"b"},"text":"Hi x","done":false}})
    );
}

#[test]
fn time_ranges_accept_days_and_offsets() {
    let url = |from: &str, to: &str| {
        build_request(json!({"operation":"listByTime","from":from,"to":to})).map(|r| r.request.url)
    };
    let days = url("2027-01-01", "2027-01-31").unwrap();
    assert!(
        days.contains("range%5Bfrom%5D=2027-01-01T00%3A00%3A00Z"),
        "{days}"
    );
    assert!(
        days.contains("range%5Bto%5D=2027-01-31T23%3A59%3A59.999Z"),
        "{days}"
    );
    assert!(
        url("2027-01-01T00:00:00+01:00", "")
            .unwrap()
            .contains("%2B01%3A00")
    );
    for (from, to) in [
        ("", ""),
        ("2027-02-01", "2027-01-01"),
        ("1.1.2027", ""),
        ("2027-01-01T00:00:00", ""),
    ] {
        assert!(url(from, to).is_err(), "{from} {to}");
    }
}
