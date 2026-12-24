"""Verify the installed plugin with an isolated, loopback-only worker.

Each part uses its own disposable tenant, so parts can run at the same time:
  api         example flows, all routes, MCP, rejected settings and revocation
  operations  all operations send the same requests and items as 1.0.0
  failures    limits, partial failures and lost replies match 1.0.0
  migrate     credential reuse, replaced 1.0.0 nodes and rollback without replay
"""
import argparse
import base64
from contextlib import contextmanager
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import tomllib
from urllib.parse import urlsplit, parse_qs


ORIGIN = "https://api.capacities.io"
SPACE = "ac7abb59-b1fd-4102-b549-78e5443610ac"
OBJECT = "7d2e7f8a-4c3b-4e1d-9f0a-123456789abc"
TOKEN = "fixture-capacities-sentinel"
BASELINE = "1.0.0"
BASELINE_SHA = "1946bc96315e38f1d754e5ef4887a7bdddad0b8160505e438fd059a178df52a1"
BLOCK = '{"type":"HorizontalLineBlock"}'
# Operation -> resource and settings for one request. Writes also need a space.
READS = {
    "getSpace": ("space", {}),
    "getStructures": ("space", {"keepPage": True}),  # 1.0.0 always kept its list
    "browse": ("space", {"browseFor": "objects", "searchText": "note", "pick": "Note"}),
    "searchObjects": ("objects", {"query": "two"}),
    "getObject": ("objects", {"objectId": "{{ $json.id }}"}),
    "getMarkdown": ("objects", {"objectId": OBJECT}),
    "listByStructure": ("objects", {"structureId": "RootPage"}),
    "listByTag": ("objects", {"tagId": OBJECT}),
    "listByCollection": ("objects", {"collectionId": OBJECT, "keepPage": True}),
    "listByTime": ("objects", {"from": "2026-01-01T00:00:00Z", "structureIds": '["RootPage"]'}),
    "listBacklinks": ("objects", {"objectId": OBJECT, "pageSize": 5}),
}
WRITES = {
    "createObject": ("objects", {"structureId": "RootPage", "markdown": "New"}),
    "createStructuredObject": ("objects", {"structureId": "RootPage", "properties":
                               '{"count":{"type":"number","number":{"value":"{{ $json.count }}"}}}'}),
    "updateObject": ("objects", {"objectId": OBJECT, "collections": "[]"}),
    "updateFromMarkdown": ("objects", {"objectId": OBJECT, "markdown": "---\ntitle: Note\n---"}),
    "deleteObject": ("objects", {"objectId": OBJECT, "confirmDeleteObject": True}),
    "appendBlocks": ("blocks", {"objectId": OBJECT, "markdown": "New note"}),
    "updateBlock": ("blocks", {"objectId": OBJECT, "blockId": OBJECT, "block": BLOCK}),
    "deleteBlock": ("blocks", {"objectId": OBJECT, "blockId": OBJECT, "confirmDeleteBlock": True}),
    "appendDailyNote": ("dailyNotes", {"markdown": "Today", "retryKey": "daily"}),
    "saveWebLink": ("webLinks", {"url": "https://example.test/", "title": "Example"}),
}
RESOURCE = {name: resource for name, (resource, _) in (READS | WRITES).items()}
MATCHES = [{"id": OBJECT, "title": "Note", "structureId": "RootPage"},
           {"id": "efc97474-d438-47fb-99ab-5ed3a56e2b89", "title": "Another", "structureId": "RootPage"}]
CANDIDATE = tomllib.loads(Path("manifest.toml").read_text())["version"]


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
                 "config": {"resource": "dailyNotes", "operation": "appendDailyNote",
                            "credential": "rustmation:credential:0", "spaceId": SPACE,
                            "markdown": "{{ $json.markdown }}", "retryKey": "{{ $json.key }}"}},
            ],
        },
    }]}


def browser_flow(kind, recipe):
    return {"format": 1, "variables": {}, "flows": [{
        "key": "3221545e-2c2d-4c26-961e-12d3859b624c", "name": "Capacities · browse your space",
        "credentials": [{"type": recipe, "name": "Capacities read account"}],
        "settings": {"tags": ["node-smoke-test"]},
        "definition": {
            "edges": [{"from": "start", "to": "browse"}],
            "nodes": [
                {"id": "start", "type": "trigger.start", "position": {"x": 0, "y": 0},
                 "config": {}},
                {"id": "browse", "type": kind, "position": {"x": 270, "y": 0},
                 "config": {"resource": "space", "operation": "browse", "browseFor": "structures",
                            "credential": "rustmation:credential:0"}},
            ],
        },
    }]}


def check_browser(call, draft, account):
    flow_id, = call("VersionService/ImportBundle", bundleJson=json.dumps(draft))["flowIds"]
    flow = call("FlowService/GetFlow", id=flow_id)["flow"]
    node = next(n for n in flow["nodes"] if n["id"] == "browse")
    config = json.loads(node["configJson"])
    assert config["browseFor"] == "structures" and "unresolved credential" in config["credential"]
    config.update(credential=account, browseFor="objects", searchText="note", pick="Note")
    node["configJson"] = json.dumps(config)
    flow["nodes"].append(dict(id="read", type=node["type"], configJson=json.dumps(
        dict(credential=account, resource="objects", operation="getMarkdown", objectId="{{ $json.id }}"))))
    flow["nodes"].append(dict(id="mapped", type="core.set", configJson=json.dumps(
        dict(keepOnlySet=True, assignments=[dict(name="content", value="{{ $json.markdown }}")]))))
    flow["edges"].extend([{"from": "browse", "to": "read"}, {"from": "read", "to": "mapped"}])
    call("FlowService/SaveFlow", flow=flow, expectedDraftVersion=flow["draftVersion"])
    flow = call("FlowService/GetFlow", id=flow_id)["flow"]
    run_id = call("RunService/StartRun", flowId=flow_id, draft=flow, inputJson="[{}]")["runId"]
    call("RunService/WatchRun", runId=run_id)
    data = call("RunService/GetNodeData", runId=run_id, nodeId="mapped", side="DATA_SIDE_OUTPUT")
    assert json.loads(data["itemsJson"]) == [{"content": "# Note"}]
    print("Imported Browse → Get Object as Markdown via $json.id and $json.markdown")

    nodes = {n["id"]: n for n in flow["nodes"]}
    listing = dict(credential=account, resource="objects", operation="listByStructure", structureId="RootPage", keepPage=True)
    nodes["browse"]["configJson"] = json.dumps(listing)
    nodes["read"]["configJson"] = json.dumps(dict(listing, cursor="{{ $json.nextCursor }}"))
    nodes["mapped"]["configJson"] = json.dumps(dict(keepOnlySet=True, assignments=[
        dict(name="rows", value="{{ $json.results }}")]))
    call("FlowService/SaveFlow", flow=flow, expectedDraftVersion=flow["draftVersion"])
    flow = call("FlowService/GetFlow", id=flow_id)["flow"]
    run_id = call("RunService/StartRun", flowId=flow_id, draft=flow, inputJson="[{}]")["runId"]
    call("RunService/WatchRun", runId=run_id)
    data = call("RunService/GetNodeData", runId=run_id, nodeId="mapped", side="DATA_SIDE_OUTPUT")
    assert json.loads(data["itemsJson"]) == [{"rows": []}], data
    print("Saved two-page list via $json.nextCursor and $json.results")

    nodes = {n["id"]: n for n in flow["nodes"]}
    nodes["browse"]["configJson"] = json.dumps(
        dict(credential=account, resource="objects", operation="searchObjects", query="two"))
    nodes["read"]["configJson"] = json.dumps(dict(keepOnlySet=True, assignments=[
        dict(name="id", value="{{ $json.id }}"), dict(name="title", value="{{ $json.title }}")]))
    nodes["read"]["type"] = "core.set"
    flow["nodes"].remove(nodes["mapped"])
    flow["edges"] = [edge for edge in flow["edges"] if edge["to"] != "mapped"]
    call("FlowService/SaveFlow", flow=flow, expectedDraftVersion=flow["draftVersion"])
    flow = call("FlowService/GetFlow", id=flow_id)["flow"]
    run_id = call("RunService/StartRun", flowId=flow_id, draft=flow, inputJson="[{}]")["runId"]
    call("RunService/WatchRun", runId=run_id)
    data = call("RunService/GetNodeData", runId=run_id, nodeId="read", side="DATA_SIDE_OUTPUT")
    assert json.loads(data["itemsJson"]) == [dict(id=m["id"], title=m["title"]) for m in MATCHES]
    print("Two search matches mapped directly via $json.id and $json.title")


def install(api, call, bundle, version, marketplace=False):
    if version == BASELINE:
        assert hashlib.sha256(bundle.read_bytes()).hexdigest() == BASELINE_SHA
    data = json.loads(bundle.read_bytes())
    component = base64.b64decode(data["component"], validate=True)
    assert data["manifest"]["version"] == version
    plugin = api.install(call, bundle, "wormation/plugin-capacities" if marketplace else None)
    assert plugin["package"] == "capacities" and plugin["version"] == version
    names = ["write", "read"] if version == BASELINE else ["api"]
    assert all(not data["manifest"]["execution"][f"capacities.{name}"]["automatic_retry"] for name in names)
    kinds = {name: f"tenantpkg.capacities.capacities.{name}@{version}:" + hashlib.sha256(component).hexdigest()
             for name in names}
    assert set(plugin["kinds"]) == set(kinds.values())
    request, = plugin["credentialRequests"]
    recipe = request["id"]
    assert request["origin"] == ORIGIN and plugin["requestedHosts"] == ["api.capacities.io"]
    activation = dict(package="capacities", version=version,
                      enabled=True, hosts=["api.capacities.io"], approvedTypes=[recipe],
                      installation=plugin["installation"], acknowledgeUnsigned=True)
    call("PluginService/SetPluginActivation", **activation)
    return kinds, recipe, activation


def provider(calls, state):
    """Answer like Capacities. state["mode"] selects a failure for writes."""
    def respond(method, path, headers, raw):
        assert headers["x-fixture-origin"] == ORIGIN
        assert headers["Authorization"] == "Bearer " + TOKEN
        assert headers["X-Capacities-Api-Version"] == "1.0.0"
        calls.append((method, path, headers.get("Idempotency-Key"), json.loads(raw) if raw else None))
        mode, route = state["mode"], urlsplit(path).path
        if route == "/space":
            if mode == "oversize":
                return 200, b"x" * 524289
            return 200, {"id": OBJECT if mode == "wrong" else SPACE, "title": "Test"}
        if mode == "lost":
            return None, None
        if mode == "rate":
            return 429, {"message": TOKEN}
        if mode == "missing":
            return 201, {"properties": {"echo": TOKEN}}
        if route == "/space/structures":
            return 200, {"structures": [{"id": "RootPage", "title": "Page",
                         "pluralName": "Pages", "labelColor": "blue",
                         "propertyDefinitions": [{"id": "title", "name": "Title", "type": "title", "writable": True}],
                         "collections": [{"id": OBJECT, "title": "Test"}]}]}
        if route.startswith("/objects/"):
            params = parse_qs(urlsplit(path).query)
            if method == "POST" and calls[-1][3].get("query") == "two":
                return 200, {"results": MATCHES}
            tags = (route == "/objects/structure" and params.get("id") == ["RootTag"]) or (
                method == "POST" and calls[-1][3].get("structureIds") == ["RootTag"])
            page = {"results": [{"id": OBJECT, "title": "Note", "structureId": "RootTag" if tags else "RootPage"}]}
            if method == "GET":
                more = "cursor" not in params
                if not more:
                    assert params["cursor"] == [OBJECT]
                    page["results"] = []
                page.update(hasMore=more, nextCursor=OBJECT if more else None)
            return 200, page
        if route == "/blocks/daily-note/append":
            return 204, b""
        if method == "DELETE" and route == "/object":
            return 200, b""
        if method == "GET" and route == "/object/markdown":
            return 200, {"id": OBJECT, "structureId": "RootPage", "markdown": "# Note"}
        return 200, {"id": OBJECT, "structureId": "RootPage", "collections": [], "properties": {}}
    return respond


def create_account(call, recipe):
    saved = call("CredentialService/CreateCredential", name="Fixture space", type=recipe,
                 fields={"token": TOKEN})["credential"]
    assert TOKEN not in json.dumps(saved)
    return saved["id"]


def check_routes(api, call, calls, kind, credential):
    def run(operation, method, path, **settings):
        calls.clear()
        resource, _ = (READS | WRITES)[operation]
        config = dict(resource=resource, operation=operation, credential=credential, **settings)
        write = operation in WRITES
        if write:
            config["spaceId"] = SPACE
        out = api.run(call, kind, config, [{"id": OBJECT, "count": 0}])
        assert TOKEN not in json.dumps(out)
        assert out["status"] == "succeeded", (operation, out.get("error"))
        assert len(calls) == (2 if write else 1)
        assert calls[-1][0] == method and urlsplit(calls[-1][1]).path == path, calls
        assert (calls[-1][3] is not None) == (method in ("POST", "PATCH"))
        if write:
            assert calls[0] == ("GET", "/space", None, None)
        row, = json.loads(out["itemsJson"])
        return row

    def read(operation, path, method="GET", **settings):
        return run(operation, method, path, **settings)

    assert read("getSpace", "/space")["id"] == SPACE
    assert read("getStructures", "/space/structures")["id"] == "RootPage"
    kept = read("getStructures", "/space/structures", keepPage=True)
    assert [s["id"] for s in kept["structures"]] == ["RootPage"]
    hit = read("browse", "/objects/search", "POST", browseFor="objects", searchText="note", pick="Note")
    assert hit["id"] == OBJECT
    assert read("getObject", "/object", objectId=hit["id"])["id"] == OBJECT
    assert read("getMarkdown", "/object/markdown", objectId="{{ $json.id }}")["markdown"] == "# Note"
    assert read("searchObjects", "/objects/search", "POST", query="note") == MATCHES[0]
    assert read("searchObjects", "/objects/search", "POST", query="two", keepPage=True) == {"results": MATCHES}
    collection = read("browse", "/space/structures", browseFor="collections")
    assert collection == {"id": OBJECT, "title": "Test", "structureId": "RootPage"}
    for suffix, op, key in [("structure", "listByStructure", "structureId"), ("tag", "listByTag", "tagId"),
                            ("collection", "listByCollection", "collectionId"), ("backlinks", "listBacklinks", "objectId")]:
        target = collection["id"] if key == "collectionId" else OBJECT
        assert read(op, "/objects/" + suffix, **{key: target}) == MATCHES[0]
        assert parse_qs(urlsplit(calls[-1][1]).query)["id"] == [target]
        page = read(op, "/objects/" + suffix, keepPage=True, **{key: target})
        assert page["nextCursor"] == OBJECT and page["hasMore"]
    assert read("listByTime", "/objects/time", **{"from": "2026-01-01T00:00:00Z"}) == MATCHES[0]
    assert not read("listByTime", "/objects/time", cursor=OBJECT, mode="lastUpdated", keepPage=True,
                    structureIds='["RootPage","RootTag"]', **{"from": "2026-01-01T00:00:00Z"})["hasMore"]
    params = parse_qs(urlsplit(calls[-1][1]).query)
    assert params["range[from]"] == ["2026-01-01T00:00:00Z"] and params["structureId"] == ["RootPage", "RootTag"]
    for target in ["structures", "properties"]:
        assert read("browse", "/space/structures", browseFor=target)["title"]
    assert read("browse", "/objects/structure", browseFor="tags", keepPage=True)["nextCursor"] == OBJECT
    assert read("browse", "/objects/structure", browseFor="tags", browseCursor=OBJECT, keepPage=True) == {
        "options": [], "hasMore": False, "nextCursor": None}
    assert read("browse", "/objects/structure", browseFor="objects", browseStructure="RootPage")["id"] == OBJECT
    assert read("browse", "/objects/search", "POST", browseFor="tags", searchText="note")["id"] == OBJECT
    assert calls[-1][3]["structureIds"] == ["RootTag"]
    for op, method, path in [
        ("createStructuredObject", "POST", "/object"),
        ("createObject", "POST", "/object/markdown"),
        ("saveWebLink", "POST", "/object/url"),
        ("updateObject", "PATCH", "/object"),
        ("updateFromMarkdown", "PATCH", "/object/markdown"),
        ("appendBlocks", "POST", "/blocks/append"),
        ("updateBlock", "PATCH", "/blocks/block"),
        ("deleteBlock", "DELETE", "/block"),
        ("deleteObject", "DELETE", "/object"),
    ]:
        assert run(op, method, path, **WRITES[op][1])["id"] == OBJECT
        if op == "createStructuredObject":
            assert calls[-1][3]["properties"]["count"]["number"]["value"] == 0
    assert "hardDelete" not in calls[-1][1]
    assert run("appendDailyNote", "POST", "/blocks/daily-note/append", markdown="Hi")["status"] == "accepted"
    print("All 20 routes and five Browse targets passed with one request per item")


def check_rejections(api, call, calls, kind, credential, activation):
    """Direct API submissions bypass the editor. None may reach Capacities."""
    append = dict(resource="dailyNotes", operation="appendDailyNote", spaceId=SPACE)
    calls.clear()
    for name, config in {
        "missing credential": {},
        "mismatched pair": dict(append, resource="blocks", credential=credential),
        "missing resource": dict(operation="getObject", objectId=OBJECT, credential=credential),
        "unknown resource": dict(resource="media", credential=credential),
        "non-string resource": dict(resource=["space"], credential=credential),
        "selector expression": {"credential": credential, "$expressions": {"operation": "{{ $json.op }}"}},
        "missing space": dict(resource="dailyNotes", operation="appendDailyNote", credential=credential),
        "unconfirmed deletion": dict(resource="objects", operation="deleteObject", spaceId=SPACE,
                                     objectId=OBJECT, credential=credential),
    }.items():
        try:
            result = api.run(call, kind, config, [{"markdown": "Must not run", "op": "getSpace"}])
        except RuntimeError as err:
            assert TOKEN not in str(err)
        else:
            assert result["status"] == "failed", (name, result)
        assert not calls, name
    print("Invalid pairs, selector expressions, missing settings and unconfirmed deletion sent no request")

    def revoke():
        call("PluginService/SetPluginActivation", **dict(activation, approvedTypes=[]))
    result = api.resume_snapshot(call, kind, dict(append, credential=credential),
                                 [{"markdown": "Must not run"}], before_resume=revoke)
    assert result["status"] == "failed" and not calls
    call("PluginService/SetPluginActivation", **activation)
    print("Post-admission grant revocation blocked HTTP")


def check_discovery(call, kind):
    import forms
    token = call("AuthService/IssueApiToken", name="Capacities forms",
                 scopes=["flows:read", "credentials:read"])["token"]
    listed, = [t for t in call("FlowService/ListNodeTypes")["types"] if ".capacities." in t["type"]]
    assert listed["type"] == kind
    schema = json.loads(listed["configSchemaJson"])
    choices = next(f for f in schema["fields"] if f["name"] == "operation")["options"]
    assert {o["value"]: o["parents"] for o in choices} == {k: [v] for k, v in RESOURCE.items()}
    for resource in dict.fromkeys(RESOURCE.values()):
        desc = forms.describe(call, token, kind, resource=resource)
        assert desc["credentials"] == listed["credentials"] and TOKEN not in json.dumps(desc)
        field = next(f for f in desc["configSchema"]["fields"] if f["name"] == "operation")
        found = {o["value"] for o in field["options"] if resource in o["parents"]}
        assert found == {k for k, v in RESOURCE.items() if v == resource}
    print("One installed node; MCP describes the operations of every resource")


def check_api(api, bundle, output, marketplace, _):
    calls, state = [], {"mode": "ok"}
    with api.tenant(provider(calls, state)) as call:
        kinds, recipe, activation = install(api, call, bundle, CANDIDATE, marketplace)
        kind = kinds["api"]
        account = create_account(call, recipe)
        draft, browser = smoke(kind, recipe), browser_flow(kind, recipe)
        if not output:
            assert json.loads(Path("smoke.json").read_text()) == draft
            assert json.loads(Path("browse.json").read_text()) == browser
        flow_id, = call("VersionService/ImportBundle", bundleJson=json.dumps(draft))["flowIds"]
        flow = call("FlowService/GetFlow", id=flow_id)["flow"]
        append = next(node for node in flow["nodes"] if node["id"] == "append")
        assert append["type"] == kind and "unresolved credential" in append["configJson"]
        check_discovery(call, kind)
        api.check_second_version(call, bundle, activation, flow_id)
        assert not calls
        append["configJson"] = json.dumps(dict(json.loads(append["configJson"]), credential=account))
        saved = call("FlowService/SaveFlow", flow=flow, expectedDraftVersion=flow["draftVersion"])["flow"]
        flow = call("FlowService/GetFlow", id=flow_id)["flow"]
        assert flow["nodes"] == saved["nodes"] and not calls
        items = [dict(key=f"note-{i}", markdown=f"Note {i}") for i in range(16)]
        assert receipts(call, flow, "append", items) == [{"spaceId": SPACE, "status": "accepted"}] * 16
        assert [c[2] for c in calls] == [None] + [i["key"] for i in items]
        print("Imported, saved and reopened daily note flow wrote 16 items after one space check")
        check_browser(call, browser, account)
        check_routes(api, call, calls, kind, account)
        check_rejections(api, call, calls, kind, account, activation)
        if output:
            output.write_text(json.dumps(draft, indent=2) + "\n")
            output.with_name("browse.json").write_text(json.dumps(browser, indent=2) + "\n")
        print(kind, "bundle sha256:", hashlib.sha256(bundle.read_bytes()).hexdigest())


def receipts(call, flow, node, items, draft=True):
    request = dict(flowId=flow["id"], inputJson=json.dumps(items))
    if draft:
        request["draft"] = flow
    run_id = call("RunService/StartRun", **request)["runId"]
    call("RunService/WatchRun", runId=run_id)
    data = call("RunService/GetNodeData", runId=run_id, nodeId=node, side="DATA_SIDE_OUTPUT")
    assert data["status"] == "succeeded" and TOKEN not in json.dumps(data), data
    return json.loads(data["itemsJson"])


@contextmanager
def both_versions(api, bundle, previous):
    """Run a case on both versions and compare requests, items and failures."""
    calls, state = [], {"mode": "ok"}
    with api.tenant(provider(calls, state)) as call:
        old, recipe, _ = install(api, call, previous, BASELINE)
        old_account = create_account(call, recipe)
        new, recipe, _ = install(api, call, bundle, CANDIDATE)
        account = create_account(call, recipe)

        def both(operation, settings, items, mode="ok"):
            state["mode"] = mode
            config = dict(settings, operation=operation)
            if operation in WRITES:
                config["spaceId"] = SPACE
            results = []
            for kind, extra in [
                (old["write" if operation in WRITES else "read"], dict(credential=old_account)),
                (new["api"], dict(credential=account, resource=RESOURCE[operation])),
            ]:
                calls.clear()
                result = api.run(call, kind, dict(config, **extra), items, collect=mode == "mixed")
                assert TOKEN not in json.dumps(result)
                results.append((list(calls), result["status"], json.loads(result.get("itemsJson") or "[]"),
                                result.get("failures")))
            assert results[0] == results[1], (operation, mode, results)
            return results[1]

        yield both


def check_operations(api, bundle, output, marketplace, previous):
    with both_versions(api, bundle, previous) as both:
        for operation, (_, settings) in (READS | WRITES).items():
            sent, status, rows, _ = both(operation, settings, [{"id": OBJECT, "count": 0}])
            assert status == "succeeded" and rows and len(sent) == (2 if operation in WRITES else 1)
        # Without a selected match, 1.0.0 returned what keepPage returns now.
        for target in ("objects", "tags", "structures", "collections", "properties"):
            _, status, rows, _ = both("browse", {"browseFor": target, "searchText": "t", "keepPage": True}, [{}])
            assert status == "succeeded" and len(rows) == 1 and "options" in rows[0]
        print("All 21 operations and five Browse targets match", BASELINE)


def check_failures(api, bundle, output, marketplace, previous):
    with both_versions(api, bundle, previous) as both:
        item = {"markdown": "# Über Café\n\n- 東京", "url": "https://example.test/guide?q=notes#examples",
                "key": "k" * 255}
        window = [dict(key=f"note-{i}", markdown="" if i == 15 else f"Note {i}") for i in range(17)]
        page = {"structureId": "RootPage"}
        for mode, operation, settings, items, writes in [
            ("ok", "appendDailyNote", {"date": "2024-02-29", "retryKey": "{{ $json.key }}"}, [item], 1),
            ("ok", "createObject", page, [item], 1),
            ("ok", "saveWebLink", {}, [item], 1),
            ("ok", "saveWebLink", {"markdown": "An **Überblick**."}, [item], 1),
            ("ok", "appendDailyNote", {}, [{"markdown": "é" * 100000}], 1),
            ("mixed", "appendDailyNote", {}, [item, {"markdown": ""}, item], 2),
            ("mixed", "appendDailyNote", {"retryKey": "{{ $json.key }}"}, window, 16),
            ("wrong", "appendDailyNote", {}, [item], 0),
            ("oversize", "appendDailyNote", {}, [item], 0),
            ("lost", "appendDailyNote", {}, [item, item], 1),
            ("missing", "createObject", page, [item, item], 1),
            ("rate", "appendDailyNote", {}, [item], 1),
        ]:
            sent, status, rows, failures = both(operation, settings, items, mode)
            assert sent[0][:2] == ("GET", "/space") and len(sent) == writes + 1
            assert status == ("succeeded" if mode in ("ok", "mixed") else "failed")
            if mode in ("ok", "mixed"):
                assert len(rows) == writes
            if mode == "mixed":
                index = next(i for i, row in enumerate(items) if not row["markdown"])
                failure, = failures
                assert failure["item"] == items[index] and failure["error"].startswith(f"item {index}:")
        print("Unicode, size, partial failure, lost reply and rate limit cases match", BASELINE)


def check_migrate(api, bundle, output, marketplace, previous):
    calls, state = [], {"mode": "ok"}
    with api.tenant(provider(calls, state)) as call:
        old, recipe, _ = install(api, call, previous, BASELINE)
        account = create_account(call, recipe)
        # Both old nodes rely on their implicit default operation.
        flow = call("FlowService/CreateFlow", name="Two old nodes")["flow"]
        start, = flow["nodes"]
        flow.update(nodes=[start,
            dict(id="read", type=old["read"], configJson=json.dumps(dict(credential=account))),
            dict(id="write", type=old["write"], configJson=json.dumps(dict(
                credential=account, spaceId=SPACE, markdown="Space {{ $json.title }}", retryKey="once")))],
            edges=[{"from": start["id"], "to": "read"}, {"from": "read", "to": "write"}])
        call("FlowService/SaveFlow", flow=flow, expectedDraftVersion=flow["draftVersion"])
        flow = call("FlowService/GetFlow", id=flow["id"])["flow"]
        version, original = flow["draftVersion"], flow["nodes"]
        receipt = [{"spaceId": SPACE, "status": "accepted"}]
        assert receipts(call, flow, "write", [{}]) == receipt
        before = list(calls)
        call("VersionService/PublishFlow", flowId=flow["id"], expectedDraftVersion=version,
             expectedPublishedVersion=flow.get("publishedVersion", "0"))

        new, recipe, activation = install(api, call, bundle, CANDIDATE)
        rows = call("PluginService/ListPluginCredentials", package="capacities", version=CANDIDATE)["candidates"]
        match, = [c for c in rows if c["id"] == account]
        assert match["targetType"] == recipe and not match.get("reason")
        change = dict(id=account, targetType=recipe, revision=match["revision"], grant=True)
        call("PluginService/SetPluginActivation", **activation, changes=[change])
        flow = call("FlowService/GetFlow", id=flow["id"])["flow"]
        assert flow["nodes"] == original and flow["publishedVersion"] == version
        review = call("FlowService/ReviewPluginUpgrade", flow=flow)
        assert not review.get("candidates"), review
        print("1.0.0 account reused; no automatic upgrade offered")

        edges = flow["edges"]
        for node in flow["nodes"]:
            if node["id"] in ("read", "write"):
                operation = "getSpace" if node["id"] == "read" else "appendDailyNote"
                node.update(type=new["api"], configJson=json.dumps(dict(
                    json.loads(node["configJson"]), resource=RESOURCE[operation], operation=operation)))
        call("FlowService/SaveFlow", flow=flow, expectedDraftVersion=version)
        flow = call("FlowService/GetFlow", id=flow["id"])["flow"]
        assert flow["edges"] == edges
        calls.clear()
        assert receipts(call, flow, "write", [{}]) == receipt and calls == before
        calls.clear()
        assert receipts(call, flow, "write", [{}], draft=False) == receipt and calls == before
        print("Replaced nodes send the same requests; the published 1.0.0 flow still runs")

        calls.clear()
        restored = call("VersionService/RestoreVersion", flowId=flow["id"], version=version,
                        expectedDraftVersion=flow["draftVersion"])["flow"]
        assert restored["nodes"] == original and not calls
        print("Rollback to 1.0.0 restored the draft without a request")


PARTS = {"api": check_api, "operations": check_operations, "failures": check_failures, "migrate": check_migrate}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--wormation", type=Path, default=Path("../../wormation"))
    parser.add_argument("--bundle", type=Path)
    parser.add_argument("--previous-bundle", type=Path, help="Published 1.0.0 bundle, needed for every part except api")
    parser.add_argument("--part", choices=PARTS, action="append", help="Run only this part. Repeat for several")
    parser.add_argument("--export-smoke", type=Path, help="Write the example flows instead of comparing them")
    parser.add_argument("--marketplace", action="store_true", help="Install the published release from GitHub")
    args = parser.parse_args()
    parts = args.part or (list(PARTS) if args.previous_bundle else ["api"])
    if parts != ["api"] and not args.previous_bundle:
        parser.error("only the api part runs without --previous-bundle")
    sys.path.insert(0, str(args.wormation.resolve() / "crates/plugin-host/fixtures"))
    import integration
    with tempfile.TemporaryDirectory() as tmp:
        bundle = args.bundle or Path(tmp) / "capacities.wormation-plugin"
        if not args.bundle:
            subprocess.run([integration.SERVER, "plugin", "pack", "--manifest", "manifest.toml",
                            "--component", "plugin.wasm", "--output", bundle], check=True)
        for part in parts:
            PARTS[part](integration, bundle, args.export_smoke, args.marketplace, args.previous_bundle)
