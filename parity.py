"""Compare installed and native writes with an isolated, loopback-only worker."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile


ORIGIN = "https://api.capacities.io"
SPACE = "ac7abb59-b1fd-4102-b549-78e5443610ac"
OBJECT = "7d2e7f8a-4c3b-4e1d-9f0a-123456789abc"
TOKEN = "fixture-capacities-sentinel"


def smoke(kind, recipe):
    return {"format": 1, "variables": {}, "flows": [{
        "key": "036c650d-2f95-488f-abbf-05272d05e852", "name": "Capacities · daily note",
        "credentials": [{"type": recipe, "name": "Capacities smoke account"}],
        "settings": {"tags": ["node-smoke-test"]},
        "definition": {
            "edges": [{"from": "start", "to": "append"}],
            "nodes": [
                {"id": "start", "type": "trigger.start", "position": {"x": 0, "y": 0}, "config": {}},
                {"id": "append", "type": kind, "position": {"x": 270, "y": 0},
                 "config": {"operation": "appendDailyNote", "baseUrl": ORIGIN,
                            "credential": "rustmation:credential:0", "spaceId": SPACE,
                            "markdown": "{{ $json.markdown }}", "retryKey": "{{ $json.key }}"}},
            ],
        },
    }]}


def compare(api, bundle, output, migration, marketplace):
    calls = []
    mode = "ok"

    def respond(method, path, headers, raw):
        assert headers["x-fixture-origin"] == ORIGIN
        assert headers["Authorization"] == "Bearer " + TOKEN
        assert headers["X-Capacities-Api-Version"] == "1.0.0"
        calls.append((method, path, headers.get("Idempotency-Key"), json.loads(raw) if raw else None))
        if method == "GET":
            assert path == "/space"
            if mode == "oversize":
                return 200, b"x" * 524289
            return 200, {"id": OBJECT if mode == "wrong" else SPACE}
        assert method == "POST"
        if mode == "lost":
            return None, None
        if mode == "rate":
            return 429, {"message": TOKEN}
        if path == "/blocks/daily-note/append":
            return 204, b""
        assert path in ("/object/markdown", "/object/url")
        return 200, {"id": OBJECT, "properties": {"echo": TOKEN}}

    if migration:
        with api.tenant(respond) as other:
            account = other("CredentialService/CreateCredential", name="Native only", type="httpBearer",
                            fields={"origin": ORIGIN, "token": TOKEN})["credential"]
            rows = api.native_resume(other, "integration.capacities",
                                     dict(spaceId=SPACE, credential=account["id"]),
                                     [{"markdown": "Resume the original item"}])
            assert rows == [{"spaceId": SPACE, "status": "accepted"}] and len(calls) == 2
            calls.clear()
    with api.tenant(respond) as call:
        plugin = api.install(call, bundle, "wormation/plugin-capacities" if marketplace else None)
        assert plugin["package"] == "capacities" and plugin["version"] == "0.1.0"
        kind, = plugin["kinds"]
        request, = plugin["credentialRequests"]
        recipe = request["id"]
        assert request["origin"] == ORIGIN and plugin["requestedHosts"] == ["api.capacities.io"]
        activation = dict(package="capacities", version=plugin["version"],
                          enabled=True, hosts=["api.capacities.io"], approvedTypes=[recipe],
                          installation=plugin["installation"], acknowledgeUnsigned=True)
        call("PluginService/SetPluginActivation", **activation)
        draft = smoke(kind, recipe)
        flow_id, = call("VersionService/ImportBundle", bundleJson=json.dumps(draft))["flowIds"]
        imported = call("FlowService/GetFlow", id=flow_id)["flow"]
        append = next(node for node in imported["nodes"] if node["id"] == "append")
        assert append["type"] == kind and "unresolved credential" in append["configJson"]
        assert not calls
        accounts = []
        for node, credential, fields in [
            ("integration.capacities", "httpBearer", {"origin": ORIGIN, "token": TOKEN}),
            (kind, recipe, {"token": TOKEN}),
        ]:
            saved = call("CredentialService/CreateCredential", name="Fixture " + node[:10],
                         type=credential, fields=fields)["credential"]
            assert TOKEN not in json.dumps(saved)
            accounts.append((node, saved["id"]))
        if migration:
            assert json.loads(Path("smoke.json").read_text()) == draft
            blocked = call("FlowService/CreateFlow", name="Unapproved endpoint")["flow"]
            start, = blocked["nodes"]
            blocked.update(nodes=[start, dict(id="step", type=accounts[0][0],
                configJson=json.dumps(dict(baseUrl="http://example.test", spaceId=SPACE, credential=accounts[0][1])))],
                edges=[{"from": start["id"], "to": "step"}])
            saved = call("FlowService/SaveFlow", flow=blocked, expectedDraftVersion=blocked["draftVersion"])["flow"]
            selection = dict(flowId=saved["id"], draftVersion=saved["draftVersion"], nodeId="step", credentialId=accounts[1][1])
            assert call("FlowService/ReviewPluginReplacement", **selection)["blockers"]
            api.migration(call, accounts, dict(spaceId=SPACE, markdown="{{ $json.markdown }}"), activation)
            api.check_second_version(call, bundle, activation, flow_id)
            assert not calls
        item = {"markdown": "# Über Café\n\n- 東京", "url": "https://example.test/guide?q=notes#examples",
                "key": "k" * 255}
        for mode, extra, items, writes in [
            ("ok", {"date": "2024-02-29", "retryKey": "{{ $json.key }}"}, [item], 1),
            ("ok", {"operation": "createObject", "structureId": "RootPage"}, [item], 1),
            ("ok", {"operation": "saveWebLink"}, [item], 1),
            ("ok", {"operation": "saveWebLink", "markdown": "An **Überblick**."}, [item], 1),
            ("ok", {}, [{"markdown": "é" * 100000}], 1),
            ("mixed", {}, [item, {"markdown": ""}, item], 2),
            ("wrong", {}, [item], 0),
            ("oversize", {}, [item], 0),
            ("lost", {}, [item], 1),
            ("rate", {}, [item], 1),
        ]:
            observations = []
            for node, account in accounts:
                calls.clear()
                config = dict(spaceId=SPACE, baseUrl=ORIGIN, credential=account, **extra)
                result = api.run(call, node, config, items, collect=mode == "mixed")
                assert TOKEN not in json.dumps(result)
                assert len(calls) == writes + 1 and calls[0][0] == "GET", (node, mode, result.get("error"), len(calls))
                if mode in ("ok", "mixed"):
                    assert result["status"] == "succeeded", result["status"]
                else:
                    assert result["status"] == "failed", result["status"]
                observations.append((list(calls), result["status"], json.loads(result.get("itemsJson") or "[]"), result.get("failures")))
                if mode == "mixed":
                    assert len(observations[-1][2]) == 2 and len(result["failures"]) == 1
                    assert result["failures"][0]["error"].startswith("item 1:")
            assert observations[0] == observations[1], (mode, extra, "different requests or output")
            print(mode, extra.get("operation", "appendDailyNote"), writes, "writes per implementation")
        if output:
            output.write_text(json.dumps(draft, indent=2) + "\n")
        print(kind, "bundle sha256:", hashlib.sha256(bundle.read_bytes()).hexdigest())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--wormation", type=Path, default=Path("../../wormation"))
    parser.add_argument("--bundle", type=Path)
    parser.add_argument("--export-smoke", type=Path)
    parser.add_argument("--migration", action="store_true")
    parser.add_argument("--marketplace", action="store_true")
    args = parser.parse_args()
    sys.path.insert(0, str(args.wormation.resolve() / "crates/plugin-host/fixtures"))
    import integration
    with tempfile.TemporaryDirectory() as tmp:
        bundle = args.bundle or Path(tmp) / "capacities.wormation-plugin"
        if not args.bundle:
            subprocess.run([integration.SERVER, "plugin", "pack", "--manifest", "manifest.toml",
                            "--component", "plugin.wasm", "--output", bundle], check=True)
        compare(integration, bundle, args.export_smoke, args.migration, args.marketplace)
