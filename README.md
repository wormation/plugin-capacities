# Capacities for Wormation

**Capacities Read** finds objects, tags and collections and exports Markdown.
**Capacities Write** creates and edits objects, blocks, web links and daily notes.
Both nodes appear under **Integrations**.

## Install a local build

Use Wormation server and workers **0.29.0+** with protocol 0.3.0 active.
If **Linked directories** reports `protocol 0.3.0 requires an installed package`,
the host requires a versioned tenant installation for this protocol.

1. In **Admin settings → Plugins**, click **Upload package**. Select
   `capacities-1.0.0.wormation-plugin`. To build it locally, use the commands below.
2. In the **Enable** dialog, approve `api.capacities.io` and the **Capacities**
   credential type. To keep using a compatible account, select it under
   **Reuse existing credentials**. Click **Enable**. You can reopen this dialog
   under **Installed → Manage capabilities**.
3. Reload the editor. Existing nodes stay on their original version. Switch
   the node in a draft to the new version and test before publishing.

## Connect and browse

1. If you need a new account, save your API token under **Credentials → Capacities**.
   Choose the account on each node. The worker supplies the bearer token. Use read-only access
   for discovery and a space-scoped write account only where needed.
2. Import [browse.json](browse.json) and select the account, or add a
   **Capacities Read** node after Start. In the **Operation** dropdown,
   select **Browse by Name or ID**. A second dropdown named **Browse**
   appears. Choose what to look up and run the node with one item (`{}`).
   The sample starts with **Object types (structures)**.
3. Inspect `options` in the output. Each entry has `title` and `id`.
   To use one result, enter its ID or exact title in **Select one result** and
   test again. Map `{{ $json.id }}` into the next node. If two titles match,
   select an ID or narrow the search. Selection applies to the current result
   page. Prefer stable IDs for scheduled writes.

**Finding a collection ID:** Keep your **List by Collection** node as
configured. In a separate **Capacities Read** node with the same account,
set **Operation** to **Browse by Name or ID** and **Browse** to
**Collections**. Leave **Find by name** blank to list all collections.
Click **Test this node**. If it is disabled because there is no recorded
input, use **Load input** first. Copy the `id` next to the desired `title`
in `options` into **Collection ID** on the original node.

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
`Project Alpha`. Connect another Capacities Read node, choose **Get Object
as Markdown** and set **Object ID** to `{{ $json.id }}`. The next step can
use `{{ $json.markdown }}`. To append to the same object, choose **Append
Content to Object** instead and enter the space UUID from **Get Space**.

## Read API data

- **Get Space** returns the token's space. **Get Space Structures** includes
  full property definitions and collections. **Get Object** returns typed
  properties, content and available file metadata.
- **Search Objects** returns one item per match in relevance order. Supply
  1–512 characters, optionally 1–25 structure IDs such as `["RootPage"]`,
  and a limit of 1–50 (default 20).
- **List by Structure**, **List by Tag**, **List by Collection**, **List
  Backlinks** and **List by Time** fetch one page per input and return one
  item per object. Set page size to 1–100. For time filters,
  select created or last updated and set at least one UTC boundary, e.g.
  `2026-01-01T00:00:00Z`.

For all six operations, two entries in `results` produce two Wormation items.
Connect **Get Object as Markdown** directly and use `{{ $json.id }}` for
**Object ID**. An empty `results` array produces zero items, so the next
node skips that input. Order and duplicate matches are preserved.

Enable **Keep full results page** to return one item per request, including
empty pages. This makes `{{ $json.results }}` available, along with
`hasMore` and `nextCursor` for lists.

- **Two-page example:** Enable **Keep full results page** on the first list
  and leave Cursor blank. If
  `{{ $json.hasMore }}` is true, use the same list and filter with Cursor
  `{{ $json.nextCursor }}`. Leave the checkbox off on the second list to
  emit its objects individually. For more pages use a bounded loop with
  page mode enabled. A blank cursor starts over.

## Write to the selected space

Enter the space UUID once per write node. A mismatch stops the entire batch.
Each successful write emits one `main` item in input order.

| Operation | Receipt | Downstream expression |
| --- | --- | --- |
| Append to Daily Note | `{"spaceId":"<space UUID>","status":"accepted"}` | `{{ $json.status }}` returns `accepted`, including after HTTP 204 |
| Create Object from Markdown or Save Web Link | `{"spaceId":"<space UUID>","id":"<object UUID>"}` | `{{ $json.id }}` returns the created object's UUID |
| Delete Object | `{spaceId, id, status}` | `{{ $json.status }}` is `trashed` or `deleted` |
| Other edits, including Delete Block and Children | Updated object | `{{ $json.id }}` identifies the object |

- **Append to Daily Note** defaults to today and input `markdown`. Optional
  date `YYYY-MM-DD` uses UTC midnight. You can omit the timestamp heading.
  Use `RootPage` or a supported structure ID for **Create Object from Markdown**.
  **Save Web Link** uses `{{ $json.url }}` and optional title, description
  and notes. URLs must use HTTP(S), contain no credentials and fit in 8 KiB.
- **Create Structured Object** and **Update Object** accept JSON. Obtain
  property IDs with Browse. For example, put the following in **Properties**:

  ```json
  {"title":{"type":"title","title":{"value":"{{ $json.name }}"}}}
  ```

  Omit unchanged settings. `[]` in **Collections** resets to the default
  collection. **Update Properties from Markdown** uses YAML frontmatter
  between `---` lines. Capacities ignores the body and only updates title
  and tags on whiteboards.
- **Append Content to Object** takes Markdown or blocks. In Blocks mode,
  enter an array such as `[{"type":"HorizontalLineBlock"}]`. Omit new block
  IDs. Start and End allow a parent; After a block requires a sibling ID.
  Whiteboards create one card and disallow parent, property and sibling
  placement. For link notes and **Block properties**, use a property map
  such as `{"media_notes":[{"type":"HorizontalLineBlock"}]}`. **Replace
  Block** accepts one block object.
- **Delete Object** requires confirmation and defaults to trash. Permanent
  deletion requires a second confirmation. **Delete Block and Children**
  requires its own confirmation and removes descendants. These controls
  apply to every input item. Check IDs and item counts before testing.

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

**From 0.1.x to 1.0.0:** The operation is now fixed at design time. Replace
`$expressions.operation` with a Switch and separate nodes for each operation.
The three original operation names and receipts remain available. The API
origin is fixed. Existing `baseUrl` values must match it. Use strings for
Markdown and keys. Approve credential reuse for the new installation or
select a new account. Upgrade a draft first and verify downstream mappings
and item counts. Keep previous versions and their grants for pinned flows
and queued runs. Restore the earlier revision to roll back without replay.
The native replacement catalog still targets 0.1.0.

**Local preview users:** The early 1.0.0 test build returned whole pages.
Use **Keep full results page** for workflows that still expect `results`.
Check the installed component digest before testing. If your tenant already
has a different 1.0.0 build, use a fresh test tenant to avoid a version conflict.

The package covers 20 Capacities API 1.0.0 operations. Media uploads need
numbered raw binary parts that the current host upload interface cannot send.
The optional local `capacities-api.json` snapshot is used only by the route
inventory test. The component builds without it.

## Local checks

Install Rust's `wasm32-unknown-unknown` target, `wasm-tools` and Python 3.11+.
The plugin pins Rust SDK `=0.3.0` with `guest-v3` and `forms`. Run:

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
sh build.sh
wasm-tools component wit plugin.wasm
export WORMATION_SERVER="$PWD/../../wormation/target/debug/wormation-server"
python3 check.py
"$WORMATION_SERVER" plugin pack --manifest manifest.toml --component plugin.wasm \
  --output capacities-1.0.0.wormation-plugin
```

Expect `wormation:node/node@0.3.0` as the export. Use a fresh output path
for each pack. The offline CLI check exercises empty and oversized batches
without an account or a write.

For native parity, build the debug server and run
`python3 crates/plugin-host/fixtures/mock_worker.py` in the Wormation checkout.
From this directory run the following with the freshly packed candidate
and the [published 0.1.1 bundle](https://github.com/wormation/plugin-capacities/releases/tag/v0.1.1):

```sh
python3 -B parity.py --bundle capacities-1.0.0.wormation-plugin \
  --previous-bundle capacities-0.1.1-published.wormation-plugin --export-smoke smoke.json
python3 -B parity.py --bundle capacities-1.0.0.wormation-plugin
uv run --no-project --with playwright python -B editor_check.py capacities-1.0.0.wormation-plugin
```

The fixture uses a disposable PostgreSQL container, test credentials and
a worker that redirects requests to loopback. It imports the draft, binds
an account, saves and reopens it, then checks routes, browsing, MCP and
credential revocation. `--previous-bundle` also exercises reuse, upgrade
and rollback. `--export-smoke` regenerates both `smoke.json` and `browse.json`
beside each other. Repeat against the CI artifact if its component digest
differs. The optional editor check requires Playwright Chromium and installed
Admin UI dependencies. It runs Vite on a temporary loopback port.

For the original native replacement checks, use the matching core catalog:

```sh
python3 -B parity.py --bundle PATH_TO_RELEASED_0.1.0 --migration
```

This tests editor and MCP migration, export, reimport and rollback. Add
`--marketplace` to check a published bundle's GitHub provenance and digest.

The exported `smoke.json` pins the candidate component and credential type. Import it only
after enabling the matching package. Select a test account, replace the
fixture space UUID and pass an item with `markdown` and a unique `key`.
Running the imported draft against a real account appends a daily note.
