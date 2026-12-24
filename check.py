"""Verify the bundled guest with no credentials and no vendor traffic."""
import json
import os
from pathlib import Path
import subprocess
import tempfile

SPACE = "ac7abb59-b1fd-4102-b549-78e5443610ac"
APPEND = {"resource": "dailyNotes", "operation": "appendDailyNote", "spaceId": SPACE}
cli = [os.getenv("WORMATION_SERVER", "wormation-server"), "plugin"]
with tempfile.TemporaryDirectory() as folder:
    bundle = Path(folder) / "capacities.wormation-plugin"
    subprocess.run(cli + ["pack", "--manifest", "manifest.toml", "--component",
                          "plugin.wasm", "--output", bundle], check=True)
    assert json.loads(bundle.read_bytes())["manifest"]["kinds"] == ["capacities.api"]
    config = Path(folder) / "config.json"
    items = Path(folder) / "items.json"

    def run(settings, rows):
        config.write_text(json.dumps(settings))
        items.write_text(json.dumps(rows))
        return subprocess.run(cli + ["test", bundle, "--items", items, "--config", config,
                                     "--kind", "capacities.api"], capture_output=True, text=True)

    def fails(settings, rows, hint):
        result = run(settings, rows)
        if not result.returncode or hint not in result.stderr:
            raise SystemExit(f"Expected {hint!r}: {result}")

    # Only writes look up the space, even on an empty input.
    fails(APPEND, [], "Space lookup failed")
    fails(APPEND, [{"markdown": "test"}] * 1025, "at most 1024")
    result = run({}, [])
    if result.returncode or json.loads(result.stdout)["main"] != []:
        raise SystemExit(result)
    for pair in [{"operation": "deleteObject"}, {"resource": "objects"},
                 {"resource": "blocks", "operation": "appendDailyNote", "spaceId": SPACE}]:
        fails(pair, [], "")
    print("PASS: one kind, empty and oversized batches, invalid resource and operation pairs")
