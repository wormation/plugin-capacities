"""Verify the installed plugin with an isolated, loopback-only worker.

Each part uses its own disposable tenant, so parts can run at the same time:
  api         example flows, all routes, MCP, rejected settings and revocation
  lookups     picker requests, approvals, paging and MCP
  upgrade     compare a 2.0.0 draft before and after the reviewed upgrade
  operations  all operations send the same requests and items as 1.0.0
  failures    limits, partial failures and lost replies match 1.0.0
  examples    import and run every workflow in docs/workflows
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
import urllib.request
from urllib.parse import urlsplit, parse_qs


ORIGIN = "https://api.capacities.io"
SPACE = "ac7abb59-b1fd-4102-b549-78e5443610ac"
OBJECT = "7d2e7f8a-4c3b-4e1d-9f0a-123456789abc"
BOOK = "4ba6e5c6-3f31-45f2-93a0-27a8b2d91551"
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
# Added in 2.0.0, so there is no 1.0.0 behavior to compare.
ADDED = {"restoreObject": "objects", "createTask": "tasks", "updateTask": "tasks"}
RESOURCE = {name: resource for name, (resource, _) in (READS | WRITES).items()} | ADDED
MATCHES = [{"id": OBJECT, "title": "Note", "structureId": "RootPage"},
           {"id": "efc97474-d438-47fb-99ab-5ed3a56e2b89", "title": "Another", "structureId": "RootPage"}]
CANDIDATE = tomllib.loads(Path("manifest.toml").read_text())["version"]
PICKERS = {"structureId", "browseStructure", "updateStructure", "lookupStructure",
           "collectionId", "propertyId", "tagId"}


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


def picker_provider(calls, state):
    """Only explicit picker GETs may reach this fixture. Runtime requests use provider()."""
    def respond(method, path, headers, raw):
        assert headers["x-fixture-origin"] == ORIGIN and headers["Authorization"] == "Bearer " + TOKEN
        assert method == "GET" and not raw
        calls.append(path)
        if path == "/space/structures":
            mode = state.get("mode")
            if mode in (403, 429):
                return mode, {"message": TOKEN}
            if mode == "invalid":
                return 200, {"structures": {}}
            if mode == "many":
                return 200, {"structures": [dict(id=str(n), title=f"Type {n}") for n in range(101)]}
            return 200, {"structures": [
                dict(id="RootPage", title="Page", collections=[dict(title="Favorites", id=SPACE)],
                     propertyDefinitions=[]),
                dict(id=BOOK, title="Book", collections=[dict(title="Favorites", id=OBJECT)],
                     propertyDefinitions=[dict(id="notes", name="Notes", type="blocks"),
                                          dict(id="title", name="", type="title")])]}
        url = urlsplit(path)
        assert url.path == "/objects/structure"
        params = parse_qs(url.query)
        more = "cursor" not in params
        assert params == dict(id=["RootTag"], pageSize=["25"], **({} if more else {"cursor": [SPACE]}))
        return 200, dict(results=[dict(title="Work" if more else "Home", id=OBJECT if more else BOOK,
                                       structureId="RootTag")], hasMore=more, nextCursor=SPACE if more else None)
    return respond


def check_lookups(api, bundle, output, marketplace, previous):
    calls, state = [], {}
    with api.tenant(picker_provider(calls, state)) as call:
        kinds, recipe, activation = install(api, call, bundle, CANDIDATE, marketplace)
        kind = kinds["api"]
        credential = create_account(call, recipe)
        flow = call("FlowService/CreateFlow", name="Picker checks")["flow"]["id"]
        plugin, = call("PluginService/ListPlugins")["plugins"]
        assert {o["operation"] for o in plugin["operations"]} == {"choices:" + f for f in PICKERS}
        grants = [dict(o, approved=True) for o in plugin["operations"]]
        parent = {"lookupStructure": BOOK}

        def lookup(field, *, denied=None, requests=1, **options):
            before = len(calls)
            try:
                page = call("PluginService/LookupPluginChoices", kind=kind, credentialId=credential,
                            flowId=flow, field=field, **options)
            except RuntimeError as error:
                assert denied and denied in str(error) and TOKEN not in str(error), error
                page = None
            else:
                assert not denied and TOKEN not in json.dumps(page)
            assert len(calls) == before + requests
            return page

        lookup("structureId", denied="approval", requests=0)
        call("PluginService/SetPluginActivation", **activation, operations=grants)
        for field in ("structureId", "browseStructure", "updateStructure", "lookupStructure"):
            assert lookup(field, search="boo")["choices"] == [dict(label="Book", value=BOOK)]
        assert lookup("collectionId", parents=parent)["choices"] == [dict(label="Favorites", value=OBJECT)]
        assert not lookup("propertyId", parents={"lookupStructure": "RootPage"}).get("choices")
        properties = lookup("propertyId", parents=parent)["choices"]
        assert properties == [dict(label="Notes", value="notes", detail="blocks"),
                              dict(label="title", value="title", detail="title")]
        assert calls == ["/space/structures"] * 7
        first = lookup("tagId", search="home")
        assert not first.get("choices") and SPACE not in json.dumps(first)
        second = lookup("tagId", search="home", continuation=first["continuation"])
        assert second["choices"] == [dict(label="Home", value=BOOK)] and not second.get("continuation")
        state["mode"] = "many"
        page = lookup("structureId")
        assert len(page["choices"]) == 100 and page["truncated"]
        for mode, message in [(403, "permission"), (429, "Retry"), ("invalid", "Unexpected")]:
            state["mode"] = mode
            lookup("structureId", denied=message)
        state.clear()
        token = call("AuthService/IssueApiToken", name="Picker test",
                     scopes=["flows:write", "credentials:read"])["token"]
        args = dict(kind=kind, field="propertyId", flow_id=flow, credential_id=credential, parents=parent)
        body = dict(jsonrpc="2.0", id=1, method="tools/call",
                    params=dict(name="lookup_plugin_choices", arguments=args))
        request = urllib.request.Request(call.url + "/mcp", json.dumps(body).encode(), {
            "Authorization": "Bearer " + token, "Content-Type": "application/json",
            "Accept": "application/json, text/event-stream", "MCP-Protocol-Version": "2025-06-18"})
        with urllib.request.urlopen(request, timeout=15) as response:
            text = response.read().decode()
        assert TOKEN not in text
        if not text.startswith("{"):
            text = next(line[5:] for line in text.splitlines() if line.startswith("data:") and "result" in line)
        assert json.loads(text)["result"]["structuredContent"]["choices"] == properties
        call("PluginService/SetPluginActivation", **activation,
             operations=[o for o in grants if o["operation"] != "choices:propertyId"])
        lookup("propertyId", parents=parent, denied="approval", requests=0)
        assert lookup("collectionId", parents=parent)["choices"][0]["value"] == OBJECT
        print("Seven declared lookups, nested results, tag paging, errors, MCP and per-field grants passed")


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
            return 429, {"message": TOKEN}, {"RateLimit": "limit=30, remaining=0, reset=43"}
        if mode == "invalid":  # The worker removes the account's secret from replies.
            return 400, {"code": "cap_invalid_input", "message": f"✖ Too long\n  → at title {TOKEN}"}
        if mode == "scope":
            return 403, {"code": "cap_scope_insufficient", "details": {"missingScopes": ["api:write"]}}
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


def check_additions(api, call, calls, state, kind, credential):
    """Settings that 1.0.0 did not have. They work without a space ID."""
    def run(operation, items=({},), **settings):
        calls.clear()
        config = dict(resource=RESOURCE[operation], operation=operation, credential=credential, **settings)
        out = api.run(call, kind, config, list(items))
        assert TOKEN not in json.dumps(out)
        return out, json.loads(out.get("itemsJson") or "[]"), [(m, path) for m, path, *_ in calls]

    out, rows, sent = run("appendDailyNote", markdown="Hi")
    assert rows == [{"status": "accepted"}] and sent == [("POST", "/blocks/daily-note/append")]
    link = f"capacities://{SPACE}/{OBJECT}"
    out, rows, sent = run("restoreObject", objectId=link)
    assert sent == [("PATCH", "/object")] and calls[0][3] == {"id": OBJECT, "deleteRequested": False}
    out, rows, sent = run("createStructuredObject", [{}] * 16, structureId="RootPage",
                          properties='{"Title": "Plain"}')
    assert len(rows) == 16 and sent == [("GET", "/space/structures")] + [("POST", "/object")] * 16
    assert calls[1][3]["properties"] == {"title": {"type": "title", "title": {"value": "Plain"}}}
    out, rows, sent = run("createStructuredObject", structureId="RootPage", properties='{"Titel": "Plain"}')
    assert out["status"] == "failed" and "Available: Title" in out["error"] and len(sent) == 1
    out, rows, sent = run("updateTask", [{}] * 17, objectId=link, taskTitle="Plain", spaceId=SPACE)
    assert len(rows) == 17 and sent == [("GET", "/space")] + [("PATCH", "/object")] * 17
    out, rows, sent = run("updateObject", objectId=OBJECT, updateStructure="RootPage", spaceId=SPACE,
                          properties='{"Title": "Plain"}')
    assert "Leave Space ID empty" in out["error"] and sent == [("GET", "/space")]
    for mode, hint in {"invalid": "Too long → at title", "rate": "wait 43 seconds", "scope": "lacks api:write"}.items():
        state["mode"] = mode
        out, rows, sent = run("saveWebLink", url="https://example.test")
        assert out["status"] == "failed" and hint in out["error"], out
    state["mode"] = "ok"
    print("Optional space, references, plain properties, tasks and error reasons passed")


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
        "invalid space": dict(append, spaceId="Work", credential=credential),
        "task without title": dict(resource="tasks", operation="createTask", credential=credential),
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
        pickers = {f["name"]: f for f in desc["configSchema"]["fields"] if f.get("lookup") == "declared"}
        assert pickers.keys() == PICKERS
        for child in ("propertyId", "collectionId"):
            parent, = pickers[child]["lookupParents"]
            assert parent["name"] == "lookupStructure" and not parent["optional"]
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
        check_additions(api, call, calls, state, kind, account)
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


def check_upgrade(api, bundle, output, marketplace, previous):
    assert hashlib.sha256(previous.read_bytes()).hexdigest() == (
        "48f8f3c39d7968b755344db4f0654a4c23ee769538c590579b4102a37ad04f83")
    calls = []
    with api.tenant(provider(calls, {"mode": "ok"})) as call:
        old, recipe, _ = install(api, call, previous, "2.0.0")
        credential = create_account(call, recipe)
        config = dict(resource="objects", operation="listByCollection", credential=credential, collectionId=OBJECT)
        flow = call("FlowService/CreateFlow", name="Upgrade Capacities")["flow"]
        start, = flow["nodes"]
        flow.update(nodes=[start, dict(id="list", type=old["api"], configJson=json.dumps(config))],
                    edges=[{"from": start["id"], "to": "list"}])
        call("FlowService/SaveFlow", flow=flow, expectedDraftVersion=flow["draftVersion"])
        flow = call("FlowService/GetFlow", id=flow["id"])["flow"]
        call("VersionService/PublishFlow", flowId=flow["id"], expectedDraftVersion=flow["draftVersion"],
             expectedPublishedVersion=flow.get("publishedVersion", "0"))
        new, recipe, activation = install(api, call, bundle, CANDIDATE)
        # Compare the installed schemas, including all 24 operations and their conditions.
        types = {t["type"]: t for t in call("FlowService/ListNodeTypes")["types"]}

        def inputs(kind):
            fields = json.loads(types[kind]["configSchemaJson"])["fields"]
            return [{k: v for k, v in field.items() if k not in ("description", "lookup", "lookupParents")}
                    for field in fields if field["name"] not in ("credential", "lookupStructure")]

        assert inputs(old["api"]) == inputs(new["api"])
        match, = call("PluginService/ListPluginCredentials", package="capacities", version=CANDIDATE)["candidates"]
        assert match["id"] == credential and match["targetType"] == recipe
        change = dict(id=credential, targetType=recipe, revision=match["revision"], grant=True)
        call("PluginService/SetPluginActivation", **activation, changes=[change])
        selection = [dict(nodeId="list", source=old["api"], target=new["api"])]
        review = call("FlowService/ReviewPluginUpgrade", flow=flow, selection=selection, savedDraft=True)
        assert review.get("review") and review.get("patch"), review
        call("FlowService/ApplyPluginUpgrade", flowId=flow["id"], draftVersion=flow["draftVersion"],
             selection=selection, review=review["review"])
        upgraded = call("FlowService/GetFlow", id=flow["id"])["flow"]
        node = next(n for n in upgraded["nodes"] if n["id"] == "list")
        assert node["type"] == new["api"] and json.loads(node["configJson"]) == config
        assert not calls
        expected = receipts(call, upgraded, "list", [{}], draft=False)
        assert expected and len(calls) == 1
        request, = calls
        for settings in (config, dict(config, lookupStructure=BOOK),
                         dict(config, collectionId="{{ $json.collection }}")):
            calls.clear()
            node["configJson"] = json.dumps(settings)
            assert receipts(call, upgraded, "list", [{"collection": OBJECT}]) == expected
            assert calls == [request]
        for operation in ("appendBlocks", "updateBlock"):
            results = []
            for kind, extra in [(old["api"], {}), (new["api"], {}), (new["api"], {"lookupStructure": BOOK})]:
                calls.clear()
                settings = dict(WRITES[operation][1], resource="blocks", operation=operation,
                                credential=credential, propertyId="notes", **extra)
                result = api.run(call, kind, settings, [{}])
                assert result["status"] == "succeeded" and len(calls) == 1
                results.append((list(calls), result["itemsJson"]))
            assert results[0] == results[1] == results[2]
        print("2.0.0 upgrade preserved settings, published read, templates and block request bodies")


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


TASK, PAGE = "0b1f7a52-6d3c-4c8e-8a51-2f0e9d4c7b10", "5e9c2d14-7a8b-4f36-9c02-b3d1e6f5a720"
LIBRARY = [
    {"id": TASK, "title": 'Prepare the "beta" notes', "structureId": "RootTask"},
    {"id": PAGE, "title": "Project Alpha", "structureId": "RootPage"},
    {"id": OBJECT, "title": "Project Alpha kickoff", "structureId": "RootPage"},
]
STATUS = {"id": "status", "name": "Status", "type": "label", "writable": True, "multiple": False,
          "labelSet": [{"id": "not-started", "name": "Not started"}, {"id": "done", "name": "Done"}]}
TITLE = {"id": "title", "name": "", "type": "title", "writable": True}
DATE = {"id": "date", "name": "Date", "type": "date", "writable": True}


def library(calls):
    """Answer lookups from LIBRARY and leave the other routes to provider()."""
    default = provider(calls, {"mode": "ok"})

    def respond(method, path, headers, raw):
        status, reply = default(method, path, headers, raw)
        url, body = urlsplit(path), calls[-1][3]
        params = parse_qs(url.query)
        if url.path == "/objects/search":
            kinds = body.get("structureIds")
            # Like Capacities, also return near matches, not only exact titles.
            return 200, {"results": [row for row in LIBRARY if not kinds or row["structureId"] in kinds]}
        if url.path == "/objects/structure":
            rows = [row for row in LIBRARY if [row["structureId"]] == params["id"]]
            return 200, {"results": rows, "hasMore": False, "nextCursor": None}
        if url.path == "/space/structures":
            return 200, {"structures": [
                {"id": "RootPage", "title": "Page", "propertyDefinitions": [], "collections": []},
                {"id": "RootTask", "title": "Task", "propertyDefinitions": [TITLE, STATUS, DATE], "collections": []}]}
        if url.path == "/object/markdown" and method == "GET":
            return 200, {"id": params["id"][0], "structureId": "RootPage", "markdown": "Text of " + params["id"][0]}
        if url.path in ("/object", "/object/markdown", "/blocks/append") and body:
            return status, dict(reply, id=body.get("id", TASK), structureId="RootTask")
        return status, reply
    return respond


def check_examples(api, bundle, output, marketplace, previous):
    """Values in the first Edit Fields node -> requests after the space check, and items."""
    label = {"status": {"type": "label", "label": [{"id": "done", "name": "Done"}]}}
    title, pages = LIBRARY[0]["title"], [row for row in LIBRARY if row["structureId"] == "RootPage"]
    text = [{"title": row["title"], "markdown": "Text of " + row["id"]} for row in LIBRARY]
    search = ("POST", "/objects/search")
    cases = {
        "append-to-daily-note": ({}, [("POST", "/blocks/daily-note/append", {
            "markdown": "**Idea:** Collect feedback before the next release."})],
            [{"status": "accepted"}]),
        "create-task": ({"title": title}, [("GET", "/space/structures", None),
            ("POST", "/object", {"structureId": "RootTask", "properties": {
                "title": {"type": "title", "title": {"value": title}},
                "status": {"type": "label", "label": [{"id": "not-started", "name": "Not started"}]},
                "date": {"type": "date", "date": {"dateResolution": "day", "start": "2027-01-15"}}}}),
            ("POST", "/blocks/append", {"id": TASK, "position": {"type": "end"}, "markdown":
                "- Collect the changes\n- Write a summary\n- Ask for a review"})], TASK),
        "update-task": ({"title": title}, [
            (*search, {"query": title, "limit": 50, "structureIds": ["RootTask"]}),
            ("GET", "/space/structures", None),
            ("PATCH", "/object", {"id": TASK, "properties": label}),
            ("POST", "/blocks/append", {"id": TASK, "markdown": "Published on the website.",
                                        "position": {"type": "end"}})], TASK),
        "read-object": ({}, [(*search, {"query": "Project Alpha", "limit": 50}),
            ("GET", f"/object/markdown?id={PAGE}", None)],
            [{"id": PAGE, "structureId": "RootPage", "markdown": "Text of " + PAGE}]),
        "list-objects": ({}, [("GET", "/objects/structure?id=RootPage&pageSize=100", None)],
            [{"id": row["id"], "title": row["title"]} for row in pages]),
        "find-information": ({}, [(*search, {"query": "How do we onboard new customers?", "limit": 5})] + [
            ("GET", f"/object/markdown?id={row['id']}", None) for row in LIBRARY], text),
        "search": ({}, [(*search, {"query": "project", "limit": 20,
                                  "structureIds": ["RootPage", "RootTask"]})], LIBRARY),
    }
    files = {path.stem: path for path in Path("docs/workflows").glob("*.json")}
    assert files.keys() == cases.keys(), files.keys() ^ cases.keys()
    guide = Path("docs/workflows/README.md").read_text()
    calls = []
    with api.tenant(library(calls)) as call:
        kinds, recipe, _ = install(api, call, bundle, CANDIDATE, marketplace)
        kind = kinds["api"]
        account = create_account(call, recipe)
        for name, (values, requests, items) in cases.items():
            assert f"({name}.json)" in guide, name
            draft = json.loads(files[name].read_text())
            flow, = draft["flows"]
            own = [n for n in flow["definition"]["nodes"] if n["type"].startswith("tenantpkg.capacities.")]
            if output:
                flow["credentials"][0]["type"] = recipe
                for node in own:
                    node["type"] = kind
                files[name].write_text(json.dumps(draft, indent=2, ensure_ascii=False) + "\n")
            assert {n["type"] for n in own} == {kind} and flow["credentials"][0]["type"] == recipe, (
                f"{files[name]} pins another build. Regenerate it with --part examples --export-smoke")
            assert not any("spaceId" in n["config"] for n in own)
            flow_id, = call("VersionService/ImportBundle", bundleJson=json.dumps(draft))["flowIds"]
            saved = call("FlowService/GetFlow", id=flow_id)["flow"]
            for node in saved["nodes"]:
                config = json.loads(node.get("configJson") or "{}")
                if node["type"] == kind:
                    assert "unresolved credential" in config["credential"]
                    config["credential"] = account
                for field in config.get("assignments", []):
                    field["value"] = values.get(field["name"], field["value"]) if node["id"] in (
                        "task", "change") else field["value"]
                node["configJson"] = json.dumps(config)
            call("FlowService/SaveFlow", flow=saved, expectedDraftVersion=saved["draftVersion"])
            saved = call("FlowService/GetFlow", id=flow_id)["flow"]
            calls.clear()
            rows = receipts(call, saved, own[-1]["id"] if name not in ("list-objects", "find-information")
                            else saved["nodes"][-1]["id"], [{}])
            sent = [(m, path, body) for m, path, _, body in calls]
            assert sent == requests, (name, sent)
            assert [r["id"] for r in rows] == [items] if isinstance(items, str) else rows == items, (name, rows)
    print(len(cases), "example workflows imported and ran with the documented requests and items")


PARTS = {"api": check_api, "examples": check_examples, "lookups": check_lookups,
         "operations": check_operations, "failures": check_failures, "migrate": check_migrate,
         "upgrade": check_upgrade}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--wormation", type=Path, default=Path("../../wormation"))
    parser.add_argument("--bundle", type=Path)
    parser.add_argument("--previous-bundle", type=Path, help="Published 1.0.0 bundle, needed for operations, failures and migrate")
    parser.add_argument("--upgrade-from", type=Path, help="Published 2.0.0 bundle for upgrade review")
    parser.add_argument("--part", choices=PARTS, action="append", help="Run only this part. Repeat for several")
    parser.add_argument("--export-smoke", type=Path, help="Write the example flows instead of comparing them")
    parser.add_argument("--marketplace", action="store_true", help="Install the published release from GitHub")
    args = parser.parse_args()
    enabled = ["api", "examples", "lookups"]
    if args.previous_bundle:
        enabled.extend(["operations", "failures", "migrate"])
    if args.upgrade_from:
        enabled.append("upgrade")
    parts = args.part or enabled
    if not set(enabled).issuperset(parts):
        parser.error("upgrade needs --upgrade-from; operations, failures and migrate need --previous-bundle")
    sys.path.insert(0, str(args.wormation.resolve() / "crates/plugin-host/fixtures"))
    import integration
    with tempfile.TemporaryDirectory() as tmp:
        bundle = args.bundle or Path(tmp) / "capacities.wormation-plugin"
        if not args.bundle:
            subprocess.run([integration.SERVER, "plugin", "pack", "--manifest", "manifest.toml",
                            "--component", "plugin.wasm", "--output", bundle], check=True)
        for part in parts:
            previous = args.upgrade_from if part == "upgrade" else args.previous_bundle
            PARTS[part](integration, bundle, args.export_smoke, args.marketplace, previous)
