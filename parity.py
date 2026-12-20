"""Compare installed and native writes with an isolated, loopback-only worker."""
import argparse
import base64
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
PREVIOUS_SHA = "d87b0d4aab3c75ed32b574f273e73e3bc8fe7f4ec3eeff4b94684ae56ab73d95"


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


def install(api, call, bundle, version, marketplace=False):
    if version == "0.1.0":
        assert hashlib.sha256(bundle.read_bytes()).hexdigest() == PREVIOUS_SHA
    data = json.loads(bundle.read_bytes())
    component = base64.b64decode(data["component"], validate=True)
    assert data["manifest"]["version"] == version
    assert data["manifest"]["execution"]["capacities.write"]["automatic_retry"] is False
    plugin = api.install(call, bundle, "wormation/plugin-capacities" if marketplace else None)
    assert plugin["package"] == "capacities" and plugin["version"] == version
    kind, = plugin["kinds"]
    assert kind == f"tenantpkg.capacities.capacities.write@{version}:" + hashlib.sha256(component).hexdigest()
    request, = plugin["credentialRequests"]
    recipe = request["id"]
    assert request["origin"] == ORIGIN and plugin["requestedHosts"] == ["api.capacities.io"]
    activation = dict(package="capacities", version=version,
                      enabled=True, hosts=["api.capacities.io"], approvedTypes=[recipe],
                      installation=plugin["installation"], acknowledgeUnsigned=True)
    call("PluginService/SetPluginActivation", **activation)
    return kind, recipe, activation


def check_draft(call, calls, flow, account, previous):
    """Rebind the imported smoke, then read the receipts in a downstream node."""
    write = next(n for n in flow["nodes"] if n["id"] == "append")
    config = json.loads(write["configJson"])
    assert config["operation"] == "appendDailyNote" and config["retryKey"] == "{{ $json.key }}"
    flow["nodes"].append(dict(id="out", type="core.set"))
    flow["edges"].append({"from": "append", "to": "out"})

    def run(selected, operation, count):
        nonlocal flow
        kind, credential = selected
        field, value = ("status", "accepted") if operation == "appendDailyNote" else ("id", OBJECT)
        settings = dict(config, operation=operation, credential=credential)
        if operation == "createObject":
            settings["structureId"] = "RootPage"
        step = next(n for n in flow["nodes"] if n["id"] == "append")
        step.update(type=kind, configJson=json.dumps(settings))
        downstream = next(n for n in flow["nodes"] if n["id"] == "out")
        downstream["configJson"] = json.dumps(dict(keepOnlySet=True, assignments=[
            dict(name="space", value="{{ $json.spaceId }}"),
            dict(name="receipt", value="{{ $json." + field + " }}")]))
        calls.clear()
        saved = call("FlowService/SaveFlow", flow=flow, expectedDraftVersion=flow["draftVersion"])["flow"]
        flow = call("FlowService/GetFlow", id=flow["id"])["flow"]
        assert flow["nodes"] == saved["nodes"] and not calls
        step = next(n for n in flow["nodes"] if n["id"] == "append")
        assert step["type"] == kind and json.loads(step["configJson"]) == settings
        prefix = "previous" if selected == previous else "candidate"
        items = [dict(key=f"{prefix}-{operation}-{i}", markdown=f"Note {i}",
                      url=f"https://example.test/{i}") for i in range(count)]
        run_id = call("RunService/StartRun", flowId=flow["id"], draft=flow,
                      inputJson=json.dumps(items))["runId"]
        call("RunService/WatchRun", runId=run_id)
        result = call("RunService/GetNodeData", runId=run_id, nodeId="out", side="DATA_SIDE_OUTPUT")
        assert result["status"] == "succeeded" and TOKEN not in json.dumps(result)
        assert json.loads(result["itemsJson"]) == [{"space": SPACE, "receipt": value}] * count
        assert calls[0] == ("GET", "/space", None, None)
        assert [(method, key) for method, _, key, _ in calls[1:]] == [("POST", i["key"]) for i in items]
        print(operation, count, f"downstream $json.{field} receipts")

    if previous:
        run(previous, "appendDailyNote", 1)
        version = flow["draftVersion"]
        original = flow["nodes"]
        call("VersionService/PublishFlow", flowId=flow["id"], expectedDraftVersion=version,
             expectedPublishedVersion=flow.get("publishedVersion", "0"))
        flow = call("FlowService/GetFlow", id=flow["id"])["flow"]
        assert len(calls) == 2
    run(account, "appendDailyNote", 16)
    run(account, "createObject", 1)
    run(account, "saveWebLink", 1)
    if previous:
        assert flow["publishedVersion"] == version
        calls.clear()
        restored = call("VersionService/RestoreVersion", flowId=flow["id"], version=version,
                        expectedDraftVersion=flow["draftVersion"])["flow"]
        assert restored["nodes"] == original and not calls
        print("0.1.0 → 0.1.1 draft upgrade and rollback without replay passed")


def compare(api, bundle, output, migration, marketplace, previous_bundle):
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
        if mode == "missing":
            return 201, {"properties": {"echo": TOKEN}}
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
        previous = None
        if previous_bundle:
            old_kind, old_recipe, _ = install(api, call, previous_bundle, "0.1.0")
            old = call("CredentialService/CreateCredential", name="Previous Capacities",
                       type=old_recipe, fields={"token": TOKEN})["credential"]
            previous = old_kind, old["id"]
        kind, recipe, activation = install(api, call, bundle, "0.1.0" if migration else "0.1.1", marketplace)
        draft = smoke(kind, recipe)
        if not migration and not output:
            assert json.loads(Path("smoke.json").read_text()) == draft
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
        if not migration:
            check_draft(call, calls, imported, accounts[1], previous)
        item = {"markdown": "# Über Café\n\n- 東京", "url": "https://example.test/guide?q=notes#examples",
                "key": "k" * 255}
        window = [dict(key=f"note-{i}", markdown="" if i == 15 else f"Note {i}") for i in range(17)]
        for mode, extra, items, writes in [
            ("ok", {"date": "2024-02-29", "retryKey": "{{ $json.key }}"}, [item], 1),
            ("ok", {"operation": "createObject", "structureId": "RootPage"}, [item], 1),
            ("ok", {"operation": "saveWebLink"}, [item], 1),
            ("ok", {"operation": "saveWebLink", "markdown": "An **Überblick**."}, [item], 1),
            ("ok", {}, [{"markdown": "é" * 100000}], 1),
            ("mixed", {}, [item, {"markdown": ""}, item], 2),
            ("mixed", {"retryKey": "{{ $json.key }}"}, window, 16),
            ("wrong", {}, [item], 0),
            ("oversize", {}, [item], 0),
            ("lost", {}, [item, item], 1),
            ("missing", {"operation": "createObject", "structureId": "RootPage"}, [item, item], 1),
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
                    receipt = ({"id": OBJECT} if extra.get("operation") in ("createObject", "saveWebLink")
                               else {"status": "accepted"})
                    assert json.loads(result["itemsJson"]) == [dict(spaceId=SPACE, **receipt)] * writes
                else:
                    assert result["status"] == "failed", result["status"]
                observations.append((list(calls), result["status"], json.loads(result.get("itemsJson") or "[]"), result.get("failures")))
                if mode == "mixed":
                    index = next(i for i, row in enumerate(items) if not row["markdown"])
                    failure, = result["failures"]
                    assert failure["item"] == items[index] and failure["error"].startswith(f"item {index}:")
                    if "retryKey" in extra:
                        assert [c[2] for c in calls[1:]] == [row["key"] for row in items if row["markdown"]]
            assert observations[0] == observations[1], (mode, extra, "different requests or output")
            print(mode, extra.get("operation", "appendDailyNote"), writes, "writes per implementation")
        if output:
            output.write_text(json.dumps(draft, indent=2) + "\n")
        print(kind, "bundle sha256:", hashlib.sha256(bundle.read_bytes()).hexdigest())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--wormation", type=Path, default=Path("../../wormation"))
    parser.add_argument("--bundle", type=Path)
    parser.add_argument("--previous-bundle", type=Path, help="Published 0.1.0 for draft upgrade and rollback")
    parser.add_argument("--export-smoke", type=Path)
    parser.add_argument("--migration", action="store_true")
    parser.add_argument("--marketplace", action="store_true")
    args = parser.parse_args()
    if args.migration and (not args.bundle or args.previous_bundle or args.export_smoke):
        parser.error("--migration requires the approved 0.1.0 --bundle alone")
    sys.path.insert(0, str(args.wormation.resolve() / "crates/plugin-host/fixtures"))
    import integration
    with tempfile.TemporaryDirectory() as tmp:
        bundle = args.bundle or Path(tmp) / "capacities.wormation-plugin"
        if not args.bundle:
            subprocess.run([integration.SERVER, "plugin", "pack", "--manifest", "manifest.toml",
                            "--component", "plugin.wasm", "--output", bundle], check=True)
        compare(integration, bundle, args.export_smoke, args.migration, args.marketplace, args.previous_bundle)
