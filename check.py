"""Verify the bundled guest with no credentials and no vendor traffic."""
import json
import os
from pathlib import Path
import subprocess
import tempfile

cli = [os.getenv("WORMATION_SERVER", "wormation-server"), "plugin"]
with tempfile.TemporaryDirectory() as folder:
    bundle = Path(folder) / "capacities.wormation-plugin"
    subprocess.run(cli + ["pack", "--manifest", "manifest.toml", "--component",
                          "plugin.wasm", "--output", bundle], check=True)
    config = Path(folder) / "config.json"
    items = Path(folder) / "items.json"
    config.write_text(json.dumps({"spaceId": "ac7abb59-b1fd-4102-b549-78e5443610ac"}))
    command = cli + ["test", bundle, "--items", items, "--config", config, "--kind", "capacities.write"]
    items.write_text("[]")
    result = subprocess.run(command, capture_output=True, text=True)
    if not result.returncode or "Space lookup failed" not in result.stderr:
        raise SystemExit(result)
    items.write_text(json.dumps([{"markdown": "test"}] * 1025))
    failure = subprocess.run(command, capture_output=True, text=True)
    if not failure.returncode or "at most 1024" not in failure.stderr:
        raise SystemExit(f"Unexpected batch validation: {failure}")
    items.write_text("[]")
    command[-1] = "capacities.read"
    config.write_text("{}")
    result = subprocess.run(command, capture_output=True, text=True, check=True)
    if json.loads(result.stdout)["main"] != []:
        raise SystemExit(result)
    config.write_text(json.dumps({"operation": "deleteObject"}))
    result = subprocess.run(command, capture_output=True, text=True)
    if not result.returncode or "Select a Capacities operation" not in result.stderr:
        raise SystemExit(result)
    print("PASS: both kinds, empty and oversized batches, invalid operation")
