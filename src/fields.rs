use super::*;
use wormation_plugin_sdk::forms::{Field, dependent_option, option};

pub struct Operation {
    pub resource: &'static str,
    pub name: &'static str,
    label: &'static str,
    aliases: &'static [&'static str],
    pub method: &'static str,
    pub path: &'static str,
    pub write: bool,
}

impl Operation {
    /// The key of a returned list. Each entry becomes an item.
    pub fn rows(&self) -> Option<&'static str> {
        match self.name {
            "getStructures" => Some("structures"),
            "browse" => Some("options"),
            "searchObjects" => Some("results"),
            name if name.starts_with("list") => Some("results"),
            _ => None,
        }
    }

    pub fn title(&self) -> String {
        let resource = RESOURCES.iter().find(|(id, _)| *id == self.resource);
        format!(
            "{}: {}",
            resource.map_or("", |(_, label)| label),
            self.label
        )
    }
}

pub const RESOURCES: &[(&str, &str)] = &[
    ("space", "Space"),
    ("objects", "Objects"),
    ("blocks", "Blocks"),
    ("dailyNotes", "Daily notes"),
    ("webLinks", "Web links"),
];

// The first resource and its first operation are the defaults. Keep them reads.
macro_rules! operations {
    ($($access:ident $resource:ident $name:ident $label:literal $method:literal $path:literal $aliases:expr;)*) => {
        &[$(Operation {
            resource: stringify!($resource), name: stringify!($name), label: $label,
            aliases: &$aliases, method: $method, path: $path,
            write: operations!(@$access),
        }),*]
    };
    (@READ) => { false };
    (@WRITE) => { true };
}

pub const OPERATIONS: &[Operation] = operations! {
    READ space getSpace "Get Space" "GET" "/space" ["space ID"];
    READ space getStructures "Get Structures" "GET" "/space/structures" ["object types"];
    READ space browse "Browse by Name or ID" "" "" ["find ID", "lookup"];
    READ objects searchObjects "Search" "POST" "/objects/search" ["find"];
    READ objects getObject "Get" "GET" "/object" ["read"];
    READ objects getMarkdown "Get as Markdown" "GET" "/object/markdown" ["export", "content"];
    READ objects listByStructure "List by Structure" "GET" "/objects/structure" ["object type"];
    READ objects listByTag "List by Tag" "GET" "/objects/tag" [];
    READ objects listByCollection "List by Collection" "GET" "/objects/collection" [];
    READ objects listByTime "List by Time" "GET" "/objects/time" ["created", "updated", "date"];
    READ objects listBacklinks "List Backlinks" "GET" "/objects/backlinks" ["references"];
    WRITE objects createObject "Create from Markdown" "POST" "/object/markdown" ["add", "new page"];
    WRITE objects createStructuredObject "Create with Properties" "POST" "/object" ["add", "structured"];
    WRITE objects updateObject "Update" "PATCH" "/object" ["edit", "structured"];
    WRITE objects updateFromMarkdown "Update Properties from Markdown" "PATCH" "/object/markdown" ["edit", "frontmatter"];
    WRITE objects deleteObject "Delete" "DELETE" "/object" ["trash", "remove"];
    WRITE blocks appendBlocks "Append to Object" "POST" "/blocks/append" ["add", "content", "insert"];
    WRITE blocks updateBlock "Replace" "PATCH" "/blocks/block" ["edit", "update"];
    WRITE blocks deleteBlock "Delete with Children" "DELETE" "/block" ["remove"];
    WRITE dailyNotes appendDailyNote "Append to Daily Note" "POST" "/blocks/daily-note/append" ["journal", "add"];
    WRITE webLinks saveWebLink "Save Web Link" "POST" "/object/url" ["bookmark", "URL"];
};

pub fn find(name: &str) -> Option<&'static Operation> {
    OPERATIONS.iter().find(|op| op.name == name)
}

fn selector<'a>(config: &'a Value, key: &str, default: &'a str) -> Result<&'a str, String> {
    config.get(key).map_or(Ok(default), |value| {
        value
            .as_str()
            .ok_or_else(|| format!("Select a fixed Capacities {key}"))
    })
}

pub fn operation(config: &Value) -> Result<&'static Operation, String> {
    if !config.is_object() || config.get("$expressions").is_some() {
        return Err("Expected resolved node settings and a fixed operation".into());
    }
    let resource = selector(config, "resource", OPERATIONS[0].resource)?;
    let name = selector(config, "operation", OPERATIONS[0].name)?;
    find(name)
        .filter(|op| op.resource == resource)
        .ok_or_else(|| "Select a Capacities operation that belongs to the resource".into())
}

fn selectors() -> [Value; 2] {
    let resources = RESOURCES.iter().map(|(id, label)| option(id, label));
    let operations = OPERATIONS
        .iter()
        .map(|op| dependent_option(op.name, op.label, &[op.resource], op.aliases));
    [
        Field::resource(resources.collect()).default_value(OPERATIONS[0].resource),
        Field::operation(operations.collect())
            .depends_on("resource")
            .default_value(OPERATIONS[0].name),
    ]
    .map(|field| field.required(true).searchable().render())
}

fn names(filter: impl Fn(&Operation) -> bool) -> Vec<&'static str> {
    OPERATIONS
        .iter()
        .filter(|op| filter(op))
        .map(|op| op.name)
        .collect()
}

fn field(field: Field, ops: &[&str]) -> Value {
    field.when("operation", ops).render()
}

fn data(name: &str, label: &str, ops: &[&str], help: &str) -> Value {
    let mut f = field(
        Field::payload(name)
            .label(label)
            .templates()
            .description(help),
        ops,
    );
    f["jsonTemplate"] = json!(true);
    f
}

fn switch(name: &str, label: &str, ops: &[&str]) -> Value {
    let mut f = field(
        Field::switch(name, label)
            .runtime_expression(false)
            .default_value(false),
        ops,
    );
    f["widget"] = json!("checkbox");
    f
}

/// The editor clears this switch when the operation changes.
fn confirmation(name: &str, label: &str, op: &str) -> Value {
    let mut f = switch(name, label, &[op]);
    f["confirmationFor"] = json!("operation");
    f
}

fn lookup_hint(target: &str) -> String {
    format!(
        "In a separate Capacities node, set Resource to “Space”, Operation to “Browse by Name or ID” and Browse to “{target}”. Run it and copy the ID from the output."
    )
}

const OBJECT_HINT: &str = "In a separate Capacities node, set Resource to “Space” and Operation to “Browse by Name or ID”, choose Objects and search by name. Copy the ID or map {{ $json.id }} after selecting one match.";

/// Inputs that several resources share.
fn identifiers() -> [Value; 3] {
    [
        field(
            Field::identifier("spaceId", "Space ID")
                .runtime_expression(false)
                .description("Run Space → Get Space in a separate Capacities node to find the UUID for this token."),
            &names(|op| op.write),
        ),
        field(
            Field::identifier("structureId", "Structure ID")
                .templates()
                .placeholder("RootPage")
                .description(&lookup_hint("Object types (structures)")),
            &["listByStructure", "createObject", "createStructuredObject"],
        ),
        field(
            Field::identifier("objectId", "Object ID")
                .templates()
                .description(OBJECT_HINT),
            &[
                "getObject",
                "getMarkdown",
                "listBacklinks",
                "updateObject",
                "updateFromMarkdown",
                "appendBlocks",
                "updateBlock",
                "deleteObject",
                "deleteBlock",
            ],
        ),
    ]
}

fn reads() -> Vec<Value> {
    let pages = [
        "listByStructure",
        "listByTag",
        "listByCollection",
        "listBacklinks",
        "listByTime",
    ];
    let browse = |f: Field, targets: &[&str]| field(f.when("browseFor", targets), &["browse"]);
    let mut keep_page = switch("keepPage", "Raw result", &names(|op| op.rows().is_some()));
    keep_page["description"] = json!(
        "By default each result becomes its own item. Enable to get the original JSON in one item, including empty lists, nextCursor and hasMore."
    );
    vec![
        field(
            Field::select(
                "browseFor",
                "Browse",
                vec![
                    option("objects", "Objects"),
                    option("tags", "Tags"),
                    option("structures", "Object types (structures)"),
                    option("collections", "Collections"),
                    option("properties", "Properties"),
                ],
            )
            .default_value("objects")
            .runtime_expression(false),
            &["browse"],
        ),
        field(
            Field::text("searchText", "Find by name")
                .templates()
                .placeholder("Project Alpha")
                .description("Enter a name, or leave blank to list tags, objects of one type, or space metadata."),
            &["browse"],
        ),
        browse(
            Field::text("browseStructure", "Object type ID")
                .templates()
                .placeholder("RootPage")
                .description("Required for objects without a name filter. To find an ID, select “Object types (structures)” in the Browse dropdown above and run the node."),
            &["objects", "collections", "properties"],
        ),
        browse(
            Field::text("browseCursor", "Next page cursor")
                .templates()
                .description("Use nextCursor with an empty name filter. Enable “Raw result” on the previous page to get it."),
            &["tags", "objects"],
        ),
        field(
            Field::text("pick", "Select one result (optional)")
                .templates()
                .placeholder("Exact name or ID")
                .description("Run once to see the available results. Enter one exact name or ID to return just that match as $json.id."),
            &["browse"],
        ),
        field(
            Field::identifier("tagId", "Tag ID").templates().description(&lookup_hint("Tags")),
            &["listByTag"],
        ),
        field(
            Field::identifier("collectionId", "Collection ID").templates().description(&lookup_hint("Collections")),
            &["listByCollection"],
        ),
        field(
            Field::text("query", "Search query").required(true).templates(),
            &["searchObjects"],
        ),
        field(
            Field::select("mode", "Time field", vec![
                option("createdAt", "Created"),
                option("lastUpdated", "Last updated"),
            ])
            .runtime_expression(false)
            .default_value("createdAt"),
            &["listByTime"],
        ),
        field(
            Field::text("from", "From (UTC)").templates().placeholder("2026-01-01T00:00:00Z")
                .description("Supply at least one UTC time boundary."),
            &["listByTime"],
        ),
        field(
            Field::text("to", "To (UTC)").templates().placeholder("2026-02-01T00:00:00Z"),
            &["listByTime"],
        ),
        data(
            "structureIds",
            "Structure IDs",
            &["searchObjects", "listByTime"],
            "JSON array of 1–25 built-in names or structure UUIDs.",
        ),
        field(
            Field::number("limit", "Result limit (1–50)").default_value(20),
            &["searchObjects"],
        ),
        field(Field::number("pageSize", "Page size (1–100)").default_value(100), &pages),
        field(
            Field::text("cursor", "Cursor")
                .templates()
                .description("Leave empty for page one. Pass nextCursor while hasMore is true."),
            &pages,
        ),
        keep_page,
    ]
}

fn writes() -> Vec<Value> {
    let append = ["appendDailyNote", "saveWebLink", "appendBlocks"];
    let structured = ["createStructuredObject", "updateObject"];
    let mut permanent = switch(
        "confirmPermanent",
        "I understand permanent deletion cannot be undone",
        &["deleteObject"],
    );
    permanent["showIf"]["hardDelete"] = json!(["true"]);
    permanent["confirmationFor"] = json!("hardDelete");
    let mut after = field(
        Field::identifier("afterBlockId", "Insert after block ID").templates(),
        &["appendBlocks"],
    );
    after["showIf"]["position"] = json!(["after_block"]);
    let mut parent = field(
        Field::text("parentBlockId", "Parent block ID").templates(),
        &["appendBlocks"],
    );
    parent["showIf"]["position"] = json!(["start", "end"]);
    let mut blocks = data(
        "blocks",
        "Blocks",
        &append,
        "Nonempty array of writable blocks. For links, use a map keyed by property ID.",
    );
    blocks["showIf"]["contentFormat"] = json!(["blocks"]);
    let markdown = field(Field::multiline("markdown","Markdown").templates()
        .description("Defaults to the input markdown except for links. Ignored in Blocks mode. Property updates only use YAML frontmatter."),
        &["appendDailyNote","createObject","saveWebLink","appendBlocks","updateFromMarkdown"]);
    vec![
        field(
            Field::identifier("blockId", "Block ID").templates(),
            &["updateBlock", "deleteBlock"],
        ),
        field(
            Field::text("date", "Date (YYYY-MM-DD)").templates(),
            &["appendDailyNote"],
        ),
        switch(
            "noTimeStamp",
            "Omit timestamp heading",
            &["appendDailyNote"],
        ),
        field(
            Field::identifier("url", "Web link URL")
                .default_value("{{ $json.url }}")
                .templates(),
            &["saveWebLink"],
        ),
        field(
            Field::text("title", "Title override").templates(),
            &["saveWebLink"],
        ),
        field(
            Field::multiline("description", "Description override").templates(),
            &["saveWebLink"],
        ),
        field(
            Field::text("propertyId", "Property ID")
                .templates()
                .description("Omit for whiteboards."),
            &["appendBlocks", "updateBlock"],
        ),
        field(
            Field::select(
                "position",
                "Position",
                vec![
                    option("end", "End"),
                    option("start", "Start"),
                    option("after_block", "After a block"),
                ],
            )
            .description("Whiteboards create one card. Omit parent and use start or end.")
            .default_value("end")
            .runtime_expression(false),
            &["appendBlocks"],
        ),
        parent,
        after,
        field(
            Field::select(
                "contentFormat",
                "Content format",
                vec![option("markdown", "Markdown"), option("blocks", "Blocks")],
            )
            .default_value("markdown")
            .runtime_expression(false),
            &append,
        ),
        markdown,
        blocks,
        data(
            "collections",
            "Collections",
            &structured,
            "Array of collection UUIDs. An empty array resets to the default collection.",
        ),
        data(
            "properties",
            "Properties",
            &structured,
            "Writable property values keyed by property definition ID.",
        ),
        data(
            "propertyBlocks",
            "Block properties",
            &structured,
            "Map each property definition ID to an array of writable blocks.",
        ),
        data(
            "block",
            "Replacement block",
            &["updateBlock"],
            "One writable block object.",
        ),
        confirmation(
            "confirmDeleteObject",
            "Move the selected objects to trash or delete them permanently",
            "deleteObject",
        ),
        confirmation(
            "hardDelete",
            "Permanently delete instead of moving to trash",
            "deleteObject",
        ),
        permanent,
        confirmation(
            "confirmDeleteBlock",
            "Delete each selected block and all its children",
            "deleteBlock",
        ),
        field(
            Field::text("retryKey", "Idempotency key (optional)")
                .templates()
                .description(
                    "Use a distinct stable key per write. Capacities retains it for 24 hours.",
                ),
            &names(|op| op.write && op.method == "POST"),
        ),
    ]
}

pub fn schema() -> Value {
    let mut fields = Vec::from(selectors());
    fields.extend(identifiers());
    fields.extend(reads());
    fields.extend(writes());
    json!({"fields": fields})
}

pub fn descriptor() -> Descriptor {
    Descriptor {
        kind: KIND.into(),
        display_name: "Capacities".into(),
        description: "Find, read and edit objects, blocks, daily notes and web links in a space."
            .into(),
        automatic_retry: false,
        requires: vec![Capability::Expressions, Capability::Batch, Capability::Http],
        category: "Integrations".into(),
        icon: "notebook-pen".into(),
        inputs: vec!["main".into()],
        outputs: vec!["main".into()],
        dynamic_outputs: false,
        config_schema: schema().to_string(),
    }
}
