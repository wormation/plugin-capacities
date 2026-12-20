# Capacities for Wormation

`capacities.write` appends daily notes, creates Markdown objects or saves web
links. Requires Wormation server and workers v0.28.0 or later with protocol 0.3.0 enabled
and builds with `wormation-plugin-sdk = "=0.3.0"` from crates.io (`guest-v3`).

Install the bundle in a test tenant. Approve `api.capacities.io` and the
Capacities credential type. Save a bearer token with space read and write
access under Credentials, select it on the node and enter its space UUID.
The host supplies authentication. Do not paste the token into node fields.

The host processes up to 1,024 items in windows of 15. The guest verifies
the space once, even for empty input. The default append reads `markdown` from each item. For creation,
select `RootPage` or a custom structure UUID. For links, supply `url` per
item. The host renders expressions against the original item and global index.
Set **Idempotency key** to `{{ $json.key }}` and supply a stable, distinct
key for each write (up to 255 visible ASCII characters).

## Write receipts and upgrading to 0.1.1

Each successful write still emits one `main` item in input order. The space
lookup emits none. With no input items the lookup runs once and no writes
or receipts follow.

| Operation | Receipt | Downstream expression |
| --- | --- | --- |
| Append to Daily Note | `{"spaceId":"<space UUID>","status":"accepted"}` | `{{ $json.status }}` returns `accepted`, including after HTTP 204 |
| Create Object from Markdown or Save Web Link | `{"spaceId":"<space UUID>","id":"<object UUID>"}` | `{{ $json.id }}` returns the created object's UUID |

Use `{{ $json.spaceId }}` for either receipt. No mapping changes are required
from 0.1.0. Install, approve and enable 0.1.1 separately. Keep 0.1.0, its
credentials and grants available for pinned workflows and queued runs. Upgrade
a draft, select an approved account, then check receipt values and downstream
write counts before publishing. To roll back, restore the previous revision
without rerunning completed writes.

Automatic retries are disabled. Failed space checks stop all writes. An item
error stops execution unless the node is configured to collect errors.
Check Capacities before repeating a write after a lost reply or missing object
ID. The write might already have succeeded. The native replacement catalog
still targets the published 0.1.0 package.

## Local checks

Install the Rust `wasm32-unknown-unknown` target and `wasm-tools`. Run:

```sh
cargo test --locked
sh build.sh
wasm-tools component wit plugin.wasm
export WORMATION_SERVER="$PWD/../../wormation/target/debug/wormation-server"
python3 check.py
"$WORMATION_SERVER" plugin pack --manifest manifest.toml --component plugin.wasm \
  --output capacities-0.1.1.wormation-plugin
```

Expect `wormation:node/node@0.3.0` as the export. Use a fresh output path
for each pack. The offline CLI check exercises empty and oversized batches
without an account or a write.

For native parity, build the debug server and run
`python3 crates/plugin-host/fixtures/mock_worker.py` in the Wormation checkout.
From this directory run the following with the freshly packed candidate
and the [published 0.1.0 bundle](https://github.com/wormation/plugin-capacities/releases/tag/v0.1.0):

```sh
python3 -B parity.py --bundle capacities-0.1.1.wormation-plugin \
  --previous-bundle PATH_TO_RELEASED_0.1.0 --export-smoke smoke.json
python3 -B parity.py --bundle capacities-0.1.1.wormation-plugin
```

The fixture uses a disposable PostgreSQL container, test credentials and
a worker that redirects requests to loopback. It imports the draft, binds
an account, saves and reopens it, then checks downstream expressions for all
three operations. `--previous-bundle` also exercises an upgrade and rollback.
The second command verifies the saved smoke pin. Regenerate `smoke.json`
against the distributed artifact if its component digest differs.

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
