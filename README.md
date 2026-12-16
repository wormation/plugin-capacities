# Capacities for Wormation

`capacities.write` appends daily notes, creates Markdown objects or saves web
links. This is a development build for testing with Wormation 0.27.0.

Install the bundle in a test tenant. Approve `api.capacities.io` and the
Capacities credential type. Save a bearer token with space read and write
access under Credentials, select it on the node and enter its space UUID.
The host supplies authentication. Do not paste the token into node fields.

Use batches of at most 15 items. A space lookup consumes one of the host's
16 calls. The default append reads `markdown` from each item. For creation,
select `RootPage` or a custom structure UUID. For links, supply `url` per
item. Optional template fields support scalar `{{ $json.field }}` paths.
Map more complex expressions upstream. Provide a stable, distinct idempotency
key per write where possible.

Keep automatic retries off. Local validation rejects the whole batch before
HTTP. A remote error stops execution; earlier writes may already have succeeded.
Check Capacities before retrying. This guest cannot stop worker replays or
return native partial errors. Keep existing native workflows on their current
node until those behaviors can be verified.

## Local checks

Install the Rust `wasm32-unknown-unknown` target and `wasm-tools`. Run:

```sh
cargo test --locked
sh build.sh
WORMATION_SERVER="$PWD/../../wormation/target/debug/wormation-server" python3 check.py
```

Tests simulate HTTP locally. The CLI smoke check packs the release component
and exercises validation without an account or a write.
