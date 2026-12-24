# Capacities for Wormation

The **Capacities** node finds, reads and edits objects, blocks, daily notes and
web links in a [Capacities](https://capacities.io) space. Choose a **Resource**,
then search its actions under **Operation**. The node appears under **Integrations**.

| Resource | Read | Write |
|---|---|---|
| Space | Get Space, Get Structures, Browse by Name or ID | |
| Objects | Search, Get, Get as Markdown, List by Structure, Tag, Collection or Time, List Backlinks | Create from Markdown, Create with Properties, Update, Update Properties from Markdown, Delete |
| Blocks | | Append to Object, Replace, Delete with Children |
| Daily notes | | Append to Daily Note |
| Web links | | Save Web Link |

Version 2.0.0 replaces the **Capacities Read** and **Capacities Write** nodes.
See [Upgrading](#upgrading) before you change existing flows.

## Install a local build

Use Wormation server, workers and Admin UI **0.53.0 or later** with protocol
0.3.0 active. Older versions reject the package.

1. In **Admin settings → Plugins**, click **Upload package**. Select
   `capacities-2.0.0.wormation-plugin`. To build it locally, use the commands below.
2. In the **Enable** dialog, approve `api.capacities.io` and the **Capacities**
   credential type. To keep using a compatible account, select it under
   **Reuse existing credentials**. Click **Enable**. You can reopen this dialog
   under **Installed → Manage capabilities**.
3. Reload the editor. Existing 1.0.0 nodes stay on their version.

## Connect and browse

1. If you need a new account, save your API token under **Credentials → Capacities**.
   Choose the account on each node. The worker supplies the bearer token. Use read-only access
   for discovery and a space-scoped write account only where needed.
2. Import [browse.json](browse.json) and select the account, or add a
   **Capacities** node after Start. Leave **Resource** on **Space** and set
   **Operation** to **Browse by Name or ID**. A dropdown named **Browse**
   appears. Choose what to look up and run the node with one item (`{}`).
   The sample starts with **Object types (structures)**.
3. Each result is an item with `title` and `id`.
   To use one result, enter its ID or exact title in **Select one result** and
   test again. Map `{{ $json.id }}` into the next node. If two titles match,
   select an ID or narrow the search. Selection applies to the current result
   page. Prefer stable IDs for scheduled writes.

**Finding a collection ID:** Keep your **List by Collection** node as
configured. In a separate **Capacities** node with the same account, set
**Resource** to **Space**, **Operation** to **Browse by Name or ID** and
**Browse** to **Collections**. Leave **Find by name** blank to list all
collections. Click **Test this node**. If it is disabled because there is no
recorded input, use **Load input** first. Copy the `id` of the item with
the desired `title` into **Collection ID** on the original node.

| Browse | Find by name | What comes back |
|---|---|---|
| Objects | Enter a name, an object type ID, or both | Up to 50 search matches, or a page of up to 100 objects of the selected type when the name is blank |
| Tags | Search by name, or leave blank to page through tags | `RootTag` matches; blank searches return up to 100 tags and a cursor |
| Object types (structures) | Optional substring or ID | Built-in and custom structure IDs |
| Collections | Optional substring; optionally restrict by object type | Collection IDs with `structureId` |
| Properties | Optional substring; use an object type to disambiguate common names | Property IDs, `structureId`, type, writability and available label options or allowed object types |

Browse sorts the current results by name and removes duplicate IDs within
their scope. Each test makes one request per input item. Wormation's plugin
forms support fixed choices; account-specific options load when you run
the node. Opening a form doesn't contact Capacities.

**Example:** Browse → Objects → search for `Project Alpha` → select
`Project Alpha`. Connect another Capacities node, choose **Objects → Get as
Markdown** and set **Object ID** to `{{ $json.id }}`. The next step can use
`{{ $json.markdown }}`. To append to the same object, choose **Blocks → Append
to Object** instead and enter the space UUID from **Space → Get Space**.

## Read API data

- **Get Space** returns the token's space. **Get Structures** returns one
  item per object type with its property definitions and collections. **Objects → Get** returns typed
  properties, content and available file metadata.
- **Objects → Search** returns one item per match in relevance order. Supply
  1–512 characters, optionally 1–25 structure IDs such as `["RootPage"]`,
  and a limit of 1–50 (default 20).
- **List by Structure**, **List by Tag**, **List by Collection**, **List
  Backlinks** and **List by Time** fetch one page per input and return one
  item per object. Set page size to 1–100. For time filters,
  select created or last updated and set at least one UTC boundary, e.g.
  `2026-01-01T00:00:00Z`.

**Every operation that returns a list emits one item per entry.** This covers
Search, the five List operations, **Get Structures** and **Browse by Name or ID**.
Two results produce two Wormation items, so `{{ $json.id }}` and
`{{ $json.title }}` work directly. All other operations emit one item per input.
Connect **Get as Markdown** directly and use `{{ $json.id }}` for
**Object ID**. An empty list produces zero items, so the next
node skips that input. Order and duplicate matches are preserved.

Enable **Raw result** to get the original JSON in one item per request, including
empty lists. The entries are then in `{{ $json.results }}`, or in `structures`
for Get Structures. Browse prepares its own list, `options`, from the API
response. Paged lists add `hasMore` and `nextCursor`.

- **Two-page example:** Enable **Raw result** on the first list
  and leave Cursor blank. If
  `{{ $json.hasMore }}` is true, use the same list and filter with Cursor
  `{{ $json.nextCursor }}`. Leave the checkbox off on the second list to
  emit its objects individually. For more pages use a bounded loop with
  the checkbox enabled. A blank cursor starts over.

## Write to the selected space

Writes show a required **Space ID**. Enter the space UUID once per node. A mismatch stops the entire batch.
Each successful write emits one `main` item in input order.

| Operation | Receipt | Downstream expression |
| --- | --- | --- |
| Append to Daily Note | `{"spaceId":"<space UUID>","status":"accepted"}` | `{{ $json.status }}` returns `accepted`, including after HTTP 204 |
| Create from Markdown or Save Web Link | `{"spaceId":"<space UUID>","id":"<object UUID>"}` | `{{ $json.id }}` returns the created object's UUID |
| Objects → Delete | `{spaceId, id, status}` | `{{ $json.status }}` is `trashed` or `deleted` |
| Other edits, including Delete with Children | Updated object | `{{ $json.id }}` identifies the object |

- **Append to Daily Note** defaults to today and input `markdown`. Optional
  date `YYYY-MM-DD` uses UTC midnight. You can omit the timestamp heading.
  Use `RootPage` or a supported structure ID for **Create from Markdown**.
  **Save Web Link** uses `{{ $json.url }}` and optional title, description
  and notes. URLs must use HTTP(S), contain no credentials and fit in 8 KiB.
- **Create with Properties** and **Update** accept JSON. Obtain
  property IDs with Browse. For example, put the following in **Properties**:

  ```json
  {"title":{"type":"title","title":{"value":"{{ $json.name }}"}}}
  ```

  Omit unchanged settings. `[]` in **Collections** resets to the default
  collection. **Update Properties from Markdown** uses YAML frontmatter
  between `---` lines. Capacities ignores the body and only updates title
  and tags on whiteboards.
- **Append to Object** takes Markdown or blocks. In Blocks mode,
  enter an array such as `[{"type":"HorizontalLineBlock"}]`. Omit new block
  IDs. Start and End allow a parent; After a block requires a sibling ID.
  Whiteboards create one card and disallow parent, property and sibling
  placement. For link notes and **Block properties**, use a property map
  such as `{"media_notes":[{"type":"HorizontalLineBlock"}]}`. **Blocks →
  Replace** accepts one block object.
- **Objects → Delete** requires confirmation and defaults to trash. Permanent
  deletion requires a second confirmation. **Delete with Children** requires
  its own confirmation and removes descendants. Changing the operation in the
  editor clears these switches. They apply to every input item. Check IDs and item counts before testing.

## Limits and retries

Up to 1,024 inputs run in windows of 15. Reads make one request per item.
Writes check the space once across all windows, including on an empty input.
An item failure stops processing unless error collection is enabled. The
plugin caps Markdown at 200,000 UTF-8 bytes, request JSON at 2 MiB, API
responses at 512 KiB and combined output at 100,000 items or 16 MiB, reserving room for
another response before dispatch. Smaller host limits take precedence.
Use smaller batches or page sizes on overflow. Requests time out after
30 seconds at most. Space, structures and web link creation allow 10
requests per minute each; the other supported routes allow 30 each.
Pace runs upstream and wait after HTTP 429.

Automatic retries are off. For creates, link saves and appends use
`{{ $json.key }}` with a distinct stable **Idempotency key** per write
(up to 255 visible ASCII characters). Capacities remembers a key for 24
hours. A 503 may mean the first write is still running. Check the space
before repeating an interrupted batch, a lost reply or a write missing its
result ID. Earlier writes may already have succeeded.

## Upgrading

### From 1.0.0 to 2.0.0

One **Capacities** node (`capacities.api`) replaces **Capacities Read**
(`capacities.read`) and **Capacities Write** (`capacities.write`). Saved nodes
keep running on 1.0.0 while that version and its grants stay enabled. The editor
offers no upgrade for them, because the node type changed. Replace them by hand:

1. Install 2.0.0 beside 1.0.0. Approve the host and credential type, and select
   your account under **Reuse existing credentials**.
2. In a draft, note the settings of the old node. Right-click it, choose
   **Replace node…** and select **Capacities**. The node ID and connections stay.
   Settings, credential, name and pinned output are reset. **Replace node…**
   needs Wormation 0.61.0. On older versions, add a node and reconnect it.
3. Select the account, the resource from the table below and the operation.
   Enter the other settings again. Their names and values have not changed.
4. Confirm deletions again. Test reads first, then publish.

| Old node | Stored `operation` | New `resource` |
|---|---|---|
| Read | `getSpace` (old default), `getStructures`, `browse` | `space` |
| Read | `searchObjects`, `getObject`, `getMarkdown`, `listByStructure`, `listByTag`, `listByCollection`, `listByTime`, `listBacklinks` | `objects` |
| Write | `createObject`, `createStructuredObject`, `updateObject`, `updateFromMarkdown`, `deleteObject` | `objects` |
| Write | `appendBlocks`, `updateBlock`, `deleteBlock` | `blocks` |
| Write | `appendDailyNote` (old default) | `dailyNotes` |
| Write | `saveWebLink` | `webLinks` |

For MCP or imported flows, set both values and keep the other settings:

```json
{"resource":"dailyNotes","operation":"appendDailyNote","spaceId":"<space UUID>","markdown":"{{ $json.markdown }}"}
```

A write node without a stored operation appended to the daily note. In 2.0.0 a
missing resource and operation mean **Get Space**, so always set both.

**Changed output:** Get Structures and Browse now emit one item per result. Change
`{{ $json.structures[0].id }}` or `{{ $json.options[0].id }}` to `{{ $json.id }}`
and check how often the next node runs. Enable **Raw result**
(`"keepPage":true`) to keep the old output. Other requests, receipts and items
have not changed.

To roll back, restore and publish the previous flow version. Check the space
before repeating a write with an unknown result. Disable 1.0.0 only when no
draft, published version or queued run uses it.

For read-only flows, use a token without write access. The node offers all
operations and Capacities enforces the token's scopes.

### From 0.1.x

Follow the steps above. Replace `$expressions.operation` with a Switch and
separate nodes for each operation. Remove `baseUrl`; the API origin is fixed. Use strings
for Markdown and keys. The native replacement catalog in Wormation still
targets 0.1.0.

## API coverage

The package covers 20 Capacities API 1.0.0 operations. Media uploads need
numbered raw binary parts that the current host upload interface cannot send.
The optional local `capacities-api.json` snapshot is used only by the route
inventory test. The component builds without it.

## Local checks

Install Rust's `wasm32-unknown-unknown` target, `wasm-tools` and Python 3.11+.
The plugin pins Rust SDK `=0.5.0` with `guest-v3` and `forms`. Run:

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
sh build.sh
wasm-tools component wit plugin.wasm
export WORMATION_SERVER="$PWD/../../wormation/target/debug/wormation-server"
python3 check.py
"$WORMATION_SERVER" plugin pack --manifest manifest.toml --component plugin.wasm \
  --output capacities-2.0.0.wormation-plugin
```

Expect `wormation:node/node@0.3.0` as the export. Use a fresh output path
for each pack. The offline CLI check exercises empty and oversized batches and
invalid operation pairs without an account or a write.

For the installed checks, build the debug server and run
`python3 crates/plugin-host/fixtures/mock_worker.py` in the Wormation checkout.
From this directory run the following with the freshly packed candidate and the
[published 1.0.0 bundle](https://github.com/wormation/plugin-capacities/releases/tag/v1.0.0):

```sh
new=capacities-2.0.0.wormation-plugin
old=capacities-1.0.0.wormation-plugin
python3 -B parity.py --bundle $new --previous-bundle $old
uv run --no-project --with playwright python -B editor_check.py $new
uv run --no-project --with playwright python -B editor_check.py $new $old
```

`parity.py` uses disposable PostgreSQL containers, test credentials and a worker
that redirects requests to loopback. Each part has its own tenant. To save time,
run the parts in separate processes with `--part api`, `--part operations`,
`--part failures` and `--part migrate`. They cover the example flows, all routes,
MCP and rejected settings, compare every operation with 1.0.0, and check
credential reuse, node replacement and rollback. The editor check requires
Playwright Chromium and installed Admin UI dependencies. With both bundles it
checks **Replace node…** instead of the form.

After changing the component or manifest, regenerate `smoke.json` and
`browse.json` with `--part api --export-smoke smoke.json`. Repeat the checks
against the CI artifact if its component digest differs. Add `--marketplace`
to `--part api` to check a published bundle's GitHub provenance and digest.

`fixtures/forms-1.0.0.json` holds the two released forms. A native test uses it
to check that no operation, field name, default or option value has changed.

The exported `smoke.json` pins the candidate component and credential type. Import it only
after enabling the matching package. Select a test account, replace the
fixture space UUID and pass an item with `markdown` and a unique `key`.
Running the imported draft against a real account appends a daily note.
