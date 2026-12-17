# Capacities for Wormation

`capacities.write` appends daily notes, creates Markdown objects or saves web
links. Requires Wormation server and workers v0.28.0 or later with protocol 0.3.0 enabled
and builds with SDK 0.2.0 from crates.io.

Install the bundle in a test tenant. Approve `api.capacities.io` and the
Capacities credential type. Save a bearer token with space read and write
access under Credentials, select it on the node and enter its space UUID.
The host supplies authentication. Do not paste the token into node fields.

The host processes up to 1,024 items in windows of 15. The guest verifies
the space once, even for empty input. The default append reads `markdown` from each item. For creation,
select `RootPage` or a custom structure UUID. For links, supply `url` per
item. The host renders expressions against the original item and global index.
Provide a stable, distinct idempotency
key per write where possible.

Automatic retries are disabled. Failed space checks stop all writes. An item
error stops execution unless the node is configured to collect errors.
Check Capacities before repeating an uncertain write. Keep existing workflows
on their native node until migration checks pass.

## Local checks

Install the Rust `wasm32-unknown-unknown` target and `wasm-tools`. Run:

```sh
cargo test --locked
sh build.sh
WORMATION_SERVER="$PWD/../../wormation/target/debug/wormation-server" python3 check.py
```

Tests simulate HTTP locally. The CLI smoke check packs the release component
and exercises validation without an account or a write.

For native parity, build the debug server and run
`python3 crates/plugin-host/fixtures/mock_worker.py` in the Wormation checkout.
From this directory run `python3 parity.py --bundle PATH --export-smoke smoke.json`
with the downloaded bundle. This uses a disposable PostgreSQL container,
fixture credentials and a separate worker that routes requests to loopback.
Use `--migration` with the matching core replacement catalog to check the
committed `smoke.json`, editor and MCP migration, export, reimport and
rollback. Add `--marketplace` to fetch the published version from GitHub
and check its provenance and SHA-256 against the supplied bundle.
The exported draft pins that component and credential type. Import it only
after enabling the matching package. Select a test account, replace the
fixture space UUID and pass an item with `markdown` and a unique `key`.
Running the imported draft against a real account appends a daily note.
