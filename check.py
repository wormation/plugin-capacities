"""Verify the bundled guest with no credentials and no vendor traffic."""
import json
import os
from pathlib import Path
import subprocess
import tempfile

cli = [os.getenv("WORMATION_SERVER", "wormation-server"), "plugin"]
with tempfile.TemporaryDirectory() as folder:
    bundle = Path(folder) / "capacities-0.1.0.wormation-plugin"
    subprocess.run(cli + ["pack", "--manifest", "manifest.toml", "--component",
                          "plugin.wasm", "--output", bundle], check=True)
    config = Path(folder) / "config.json"
    items = Path(folder) / "items.json"
    config.write_text(json.dumps({"spaceId": "ac7abb59-b1fd-4102-b549-78e5443610ac"}))
    command = cli + ["test", bundle, "--items", items, "--config", config]
    items.write_text("[]")
    result = subprocess.check_output(command, text=True)
    if json.loads(result[result.index("{\n"):]) != {"main": []}:
        raise SystemExit(result)
    items.write_text(json.dumps([{"markdown": "test"}] * 16))
    failure = subprocess.run(command, capture_output=True, text=True)
    if not failure.returncode or "at most 15 items" not in failure.stderr:
        raise SystemExit(f"Unexpected batch validation: {failure}")
    print("PASS: empty batch and oversized batch")
