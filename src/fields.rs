use super::*;
use wormation_plugin_sdk::forms::{Field, option};

pub struct Operation {
    pub name: &'static str,
    pub label: &'static str,
    pub method: &'static str,
    pub path: &'static str,
}

impl Operation {
    pub fn has_results(&self) -> bool {
        self.name == "searchObjects" || self.name.starts_with("list")
    }
}

const fn op(
    name: &'static str,
    label: &'static str,
    method: &'static str,
    path: &'static str,
) -> Operation {
    Operation {
        name,
        label,
        method,
        path,
    }
}

pub const READS: &[Operation] = &[
    op("getSpace", "Get Space", "GET", "/space"),
    op("browse", "Browse by Name or ID", "", ""),
    op(
        "getStructures",
        "Get Space Structures",
        "GET",
        "/space/structures",
    ),
    op("getObject", "Get Object", "GET", "/object"),
    op(
        "getMarkdown",
        "Get Object as Markdown",
        "GET",
        "/object/markdown",
    ),
    op("searchObjects", "Search Objects", "POST", "/objects/search"),
    op(
        "listByStructure",
        "List by Structure",
        "GET",
        "/objects/structure",
    ),
    op("listByTag", "List by Tag", "GET", "/objects/tag"),
    op(
        "listByCollection",
        "List by Collection",
        "GET",
        "/objects/collection",
    ),
    op(
        "listBacklinks",
        "List Backlinks",
        "GET",
        "/objects/backlinks",
    ),
    op("listByTime", "List by Time", "GET", "/objects/time"),
];

pub const WRITES: &[Operation] = &[
    op(
        "appendDailyNote",
        "Append to Daily Note",
        "POST",
        "/blocks/daily-note/append",
    ),
    op(
        "createObject",
        "Create Object from Markdown",
        "POST",
        "/object/markdown",
    ),
    op("saveWebLink", "Save Web Link", "POST", "/object/url"),
    op(
        "createStructuredObject",
        "Create Structured Object",
        "POST",
        "/object",
    ),
    op("updateObject", "Update Object", "PATCH", "/object"),
    op(
        "updateFromMarkdown",
        "Update Properties from Markdown",
        "PATCH",
        "/object/markdown",
    ),
    op(
        "appendBlocks",
        "Append Content to Object",
        "POST",
        "/blocks/append",
    ),
    op("updateBlock", "Replace Block", "PATCH", "/blocks/block"),
    op("deleteObject", "Delete Object", "DELETE", "/object"),
    op(
        "deleteBlock",
        "Delete Block and Children",
        "DELETE",
        "/block",
    ),
];

pub fn operation(kind: &str, config: &Value) -> Result<&'static Operation, String> {
    let ops = match kind {
        READ => READS,
        WRITE => WRITES,
        _ => return Err("Unknown Capacities node".into()),
    };
    if !config.is_object() || config.get("$expressions").is_some() {
        return Err("Expected resolved node settings and a fixed operation".into());
    }
    match config.get("operation") {
        None => Ok(&ops[0]),
        Some(value) => ops
            .iter()
            .find(|op| value == op.name)
            .ok_or_else(|| "Select a Capacities operation for this node".into()),
    }
}

fn selector(ops: &[Operation]) -> Value {
    Field::operation(ops.iter().map(|op| option(op.name, op.label)).collect())
        .default_value(ops[0].name)
        .render()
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

fn lookup_hint(target: &str) -> String {
    format!(
        "In a separate Capacities Read node, set Operation to “Browse by Name or ID” and Browse to “{target}”. Run it and copy the ID from options."
    )
}

const OBJECT_HINT: &str = "In Capacities Read, set Operation to “Browse by Name or ID”, choose Objects and search by name. Copy the ID or map {{ $json.id }} after selecting one match.";

fn reads() -> Vec<Value> {
    let pages = [
        "listByStructure",
        "listByTag",
        "listByCollection",
        "listBacklinks",
        "listByTime",
    ];
    let browse = |f: Field, targets: &[&str]| field(f.when("browseFor", targets), &["browse"]);
    let result_ops: Vec<_> = READS
        .iter()
        .filter(|op| op.has_results())
        .map(|op| op.name)
        .collect();
    let mut keep_page = switch("keepPage", "Keep full results page", &result_ops);
    keep_page["description"] = json!(
        "By default each match becomes an item. Enable to keep results together, including empty pages and any pagination fields."
    );
    vec![
        selector(READS),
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
                .description("Use nextCursor with an empty name filter."),
            &["tags", "objects"],
        ),
        field(
            Field::text("pick", "Select one result (optional)")
                .templates()
                .placeholder("Exact name or ID")
                .description("Run once to see options. Enter one exact name or ID to return just that match as $json.id."),
            &["browse"],
        ),
        field(
            Field::identifier("objectId", "Object ID")
                .templates()
                .description(OBJECT_HINT),
            &["getObject", "getMarkdown", "listBacklinks"],
        ),
        field(
            Field::identifier("structureId", "Structure ID").templates().placeholder("RootPage")
                .description(&lookup_hint("Object types (structures)")),
            &["listByStructure"],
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
    let posts: Vec<_> = WRITES
        .iter()
        .filter(|op| op.method == "POST")
        .map(|op| op.name)
        .collect();
    let mut permanent = switch(
        "confirmPermanent",
        "I understand permanent deletion cannot be undone",
        &["deleteObject"],
    );
    permanent["showIf"]["hardDelete"] = json!(["true"]);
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
        selector(WRITES),
        Field::identifier("spaceId", "Space ID")
            .runtime_expression(false)
            .description("Use Get Space on Capacities Read to find the UUID for this token.")
            .render(),
        field(
            Field::identifier("structureId", "Structure ID")
                .templates()
                .placeholder("RootPage")
                .description(&lookup_hint("Object types (structures)")),
            &["createObject", "createStructuredObject"],
        ),
        field(
            Field::identifier("objectId", "Object ID")
                .templates()
                .description(OBJECT_HINT),
            &[
                "updateObject",
                "updateFromMarkdown",
                "appendBlocks",
                "updateBlock",
                "deleteObject",
                "deleteBlock",
            ],
        ),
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
        switch(
            "confirmDeleteObject",
            "Move the selected objects to trash or delete them permanently",
            &["deleteObject"],
        ),
        switch(
            "hardDelete",
            "Permanently delete instead of moving to trash",
            &["deleteObject"],
        ),
        permanent,
        switch(
            "confirmDeleteBlock",
            "Delete each selected block and all its children",
            &["deleteBlock"],
        ),
        field(
            Field::text("retryKey", "Idempotency key (optional)")
                .templates()
                .description(
                    "Use a distinct stable key per write. Capacities retains it for 24 hours.",
                ),
            &posts,
        ),
    ]
}

pub fn descriptors() -> Vec<Descriptor> {
    [
        (
            WRITE,
            "Capacities Write",
            "Create or update objects, save links and edit blocks and daily notes.",
            writes(),
        ),
        (
            READ,
            "Capacities Read",
            "Discover a space, search or list objects and read content.",
            reads(),
        ),
    ]
    .into_iter()
    .map(|(kind, label, description, fields)| Descriptor {
        kind: kind.into(),
        display_name: label.into(),
        description: description.into(),
        automatic_retry: false,
        requires: vec![Capability::Expressions, Capability::Batch, Capability::Http],
        category: "Integrations".into(),
        icon: "notebook-pen".into(),
        inputs: vec!["main".into()],
        outputs: vec!["main".into()],
        dynamic_outputs: false,
        config_schema: json!({"fields": fields}).to_string(),
    })
    .collect()
}
