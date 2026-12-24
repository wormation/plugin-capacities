# Development

## Build

Install Rust's `wasm32-unknown-unknown` target, `wasm-tools` and Python 3.11 or later. The
plugin uses Rust SDK `=0.6.0` with `guest-v3` and `forms`. Use a Wormation 0.62.0+
packer. The native tests validate the exported schema with `forms::with_lookup`.
The host sends picker GETs without custom headers, so [Capacities defaults to the
latest API version](https://developers.capacities.io/api/overview/versioning).
Runtime requests still specify `X-Capacities-Api-Version: 1.0.0`.

```sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
sh build.sh
wasm-tools component wit plugin.wasm
export WORMATION_SERVER="$PWD/../../wormation/target/debug/wormation-server"
python3 check.py
"$WORMATION_SERVER" plugin pack --manifest manifest.toml --component plugin.wasm \
  --output capacities-2.1.0.wormation-plugin
```

Expect `wormation:node/node@0.3.0` as the export. Use a new output path for each pack.
`check.py` tests batches and invalid operation pairs without an account.

## Test the installed plugin

Build the debug server and run `python3 crates/plugin-host/fixtures/mock_worker.py` in the
Wormation checkout. You also need the
[published 1.0.0](https://github.com/wormation/plugin-capacities/releases/tag/v1.0.0)
and [2.0.0](https://github.com/wormation/plugin-capacities/releases/tag/v2.0.0) bundles.

```sh
new=capacities-2.1.0.wormation-plugin
old=capacities-1.0.0.wormation-plugin
python3 -B parity.py --bundle $new --previous-bundle $old --upgrade-from capacities-2.0.0.wormation-plugin
uv run --no-project --with playwright python -B editor_check.py $new
uv run --no-project --with playwright python -B editor_check.py $new $old
```

`parity.py` uses disposable PostgreSQL containers and test credentials. Its worker sends
all requests to a local stand-in, never to Capacities. The parts are independent, so you
can run them in parallel with `--part`:

| Part | Checks | Needs 1.0.0 |
|---|---|---|
| `api` | All routes, MCP, rejected settings, `smoke.json` and `browse.json` | No |
| `examples` | Imports and runs every file in `docs/workflows` | No |
| `lookups` | Seven fields, grants, nested results, tag paging, errors and MCP | No |
| `upgrade` | Review and apply a 2.0.0 upgrade, compare requests and results | No, needs 2.0.0 |
| `operations` | Every operation matches 1.0.0 | Yes |
| `failures` | Limits, partial failures and lost replies match 1.0.0 | Yes |
| `migrate` | Credential reuse, replaced nodes and rollback | Yes |

`editor_check.py` tests the form in Chromium. With both bundles it tests **Replace node…**.
It needs Playwright Chromium and installed Admin UI dependencies.

## Update the example flows

Flow files name the exact component build and credential type. After changing the component
or manifest, regenerate them:

```sh
python3 -B parity.py --bundle $new --part api --part examples --export-smoke smoke.json
```

If the CI artifact has a different component digest, regenerate and repeat the checks with
that artifact. To check a published release with its GitHub provenance, add `--marketplace`
to `--part api`.

When you add a workflow to `docs/workflows`, describe it in the README there and add its
expected requests and items to `check_examples` in `parity.py`.

`smoke.json` appends an input item with `markdown` and `key` to the daily note.
`browse.json` lists object types. Replace the space UUID in `smoke.json` before you run it
against a real account.

## Fixtures

- `fixtures/forms-1.0.0.json` holds the two released 1.0.0 forms. A native test uses it to
  detect changed operations, field names, defaults or option values.
- The optional `capacities-api.json` snapshot is used only by the route inventory test. The
  component builds without it.
