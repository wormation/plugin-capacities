"""Compare installed and native writes with an isolated, loopback-only worker."""
import argparse
import base64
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
PREVIOUS_SHA = "d87b0d4aab3c75ed32b574f273e73e3bc8fe7f4ec3eeff4b94684ae56ab73d95"
BASELINE_SHA = "e4173fe95f3ef493bb3c5e83f2324205547cc747fb0469b8e8ef7b06aff5dec8"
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
                 "config": {"operation": "appendDailyNote", "baseUrl": ORIGIN,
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
                 "config": {"operation": "browse", "browseFor": "structures",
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
        dict(credential=account, operation="getMarkdown", objectId="{{ $json.id }}"))))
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
    listing = dict(credential=account, operation="listByStructure", structureId="RootPage", keepPage=True)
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
    nodes["browse"]["configJson"] = json.dumps(dict(credential=account, operation="searchObjects", query="two"))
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
    if version == "0.1.0":
        assert hashlib.sha256(bundle.read_bytes()).hexdigest() == PREVIOUS_SHA
    elif version == "0.1.1":
        assert hashlib.sha256(bundle.read_bytes()).hexdigest() == BASELINE_SHA
    data = json.loads(bundle.read_bytes())
    component = base64.b64decode(data["component"], validate=True)
    assert data["manifest"]["version"] == version
    assert data["manifest"]["execution"]["capacities.write"]["automatic_retry"] is False
    plugin = api.install(call, bundle, "wormation/plugin-capacities" if marketplace else None)
    assert plugin["package"] == "capacities" and plugin["version"] == version
    names = ["write"] if version in ("0.1.0", "0.1.1") else ["write", "read"]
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
        print(previous[0].split("@")[1].split(":")[0], "→", CANDIDATE, "draft upgrade and rollback without replay passed")


def check_routes(api, call, calls, kinds, credential, activation):
    import forms
    token = call("AuthService/IssueApiToken", name="Capacities forms",
                 scopes=["flows:read", "credentials:read"])["token"]
    listed = {t["type"]: t for t in call("FlowService/ListNodeTypes")["types"]}
    for kind in kinds.values():
        desc = forms.describe(call, token, kind)
        assert desc["configSchema"] == json.loads(listed[kind]["configSchemaJson"])
        assert desc["credentials"] == listed[kind]["credentials"]
        assert TOKEN not in json.dumps(desc)
    print("Both installed descriptors match MCP")

    def run(node, operation, method, path, **settings):
        calls.clear()
        config = dict(operation=operation, credential=credential, **settings)
        if node == "write":
            config["spaceId"] = SPACE
        out = api.run(call, kinds[node], config, [{"id": OBJECT, "count": 0}])
        assert TOKEN not in json.dumps(out)
        assert out["status"] == "succeeded", (operation, out.get("error"))
        assert len(calls) == (2 if node == "write" else 1)
        assert calls[-1][0] == method and urlsplit(calls[-1][1]).path == path, calls
        assert (calls[-1][3] is not None) == (method in ("POST", "PATCH"))
        if node == "write":
            assert calls[0] == ("GET", "/space", None, None)
        row, = json.loads(out["itemsJson"])
        return row

    def read(operation, path, method="GET", **settings):
        return run("read", operation, method, path, **settings)

    assert read("getSpace", "/space")["id"] == SPACE
    assert read("getStructures", "/space/structures")["structures"][0]["id"] == "RootPage"
    hit = read("browse", "/objects/search", "POST", browseFor="objects", searchText="note", pick="Note")
    assert hit["id"] == OBJECT
    assert read("getObject", "/object", objectId=hit["id"])["id"] == OBJECT
    assert read("getMarkdown", "/object/markdown", objectId="{{ $json.id }}")["markdown"] == "# Note"
    assert read("searchObjects", "/objects/search", "POST", query="note") == MATCHES[0]
    assert read("searchObjects", "/objects/search", "POST", query="two", keepPage=True) == {"results": MATCHES}
    collection, = read("browse", "/space/structures", browseFor="collections")["options"]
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
        assert read("browse", "/space/structures", browseFor=target)["options"][0]["title"]
    assert read("browse", "/objects/structure", browseFor="tags")["nextCursor"] == OBJECT
    assert read("browse", "/objects/structure", browseFor="tags", browseCursor=OBJECT) == {
        "options": [], "hasMore": False, "nextCursor": None}
    assert read("browse", "/objects/structure", browseFor="objects", browseStructure="RootPage")["options"][0]["id"] == OBJECT
    assert read("browse", "/objects/search", "POST", browseFor="tags", searchText="note")["options"]
    assert calls[-1][3]["structureIds"] == ["RootTag"]
    obj = {"objectId": OBJECT}
    block = '{"type":"HorizontalLineBlock"}'
    assert run("write", "createStructuredObject", "POST", "/object", structureId="RootPage",
               properties='{"count":{"type":"number","number":{"value":"{{ $json.count }}"}}}')["id"] == OBJECT
    assert calls[-1][3]["properties"]["count"]["number"]["value"] == 0
    for op, method, path, extra in [
        ("updateObject", "PATCH", "/object", dict(collections="[]")),
        ("updateFromMarkdown", "PATCH", "/object/markdown", dict(markdown="---\ntitle: Note\n---")),
        ("appendBlocks", "POST", "/blocks/append", dict(markdown="New note")),
        ("updateBlock", "PATCH", "/blocks/block", dict(block=block, blockId=OBJECT)),
        ("deleteBlock", "DELETE", "/block", dict(blockId=OBJECT, confirmDeleteBlock=True)),
        ("deleteObject", "DELETE", "/object", dict(confirmDeleteObject=True)),
    ]:
        assert run("write", op, method, path, **obj, **extra)["id"] == OBJECT
    assert "hardDelete" not in calls[-1][1]
    print("All routes and five Browse targets passed with one request per item")
    calls.clear()
    try:
        api.run(call, kinds["read"], {}, [{}])
    except RuntimeError as err:
        assert "credential" in str(err).lower()
    else:
        raise AssertionError("Missing credential accepted")
    def revoke():
        call("PluginService/SetPluginActivation", **dict(activation, approvedTypes=[]))
    result = api.resume_snapshot(call, kinds["write"], dict(credential=credential, spaceId=SPACE),
                                 [{"markdown": "Must not run"}], before_resume=revoke)
    assert result["status"] == "failed" and not calls
    call("PluginService/SetPluginActivation", **activation)
    print("Missing credentials and post-admission grant revocation blocked HTTP")


def compare(api, bundle, output, migration, marketplace, previous_bundle):
    calls = []
    mode = "ok"

    def respond(method, path, headers, raw):
        assert headers["x-fixture-origin"] == ORIGIN
        assert headers["Authorization"] == "Bearer " + TOKEN
        assert headers["X-Capacities-Api-Version"] == "1.0.0"
        calls.append((method, path, headers.get("Idempotency-Key"), json.loads(raw) if raw else None))
        if mode == "routes":
            route = urlsplit(path).path
            if route == "/space":
                return 200, {"id": SPACE, "title": "Test"}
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
            if method == "DELETE" and route == "/object":
                return 200, b""
            if method == "GET" and route == "/object/markdown":
                return 200, {"id": OBJECT, "structureId": "RootPage", "markdown": "# Note"}
            return 200, {"id": OBJECT, "structureId": "RootPage", "collections": [], "properties": {}}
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
            old_kinds, old_recipe, _ = install(api, call, previous_bundle, "0.1.1")
            old = call("CredentialService/CreateCredential", name="Previous Capacities",
                       type=old_recipe, fields={"token": TOKEN})["credential"]
            previous = old_kinds["write"], old["id"]
        kinds, recipe, activation = install(api, call, bundle, "0.1.0" if migration else CANDIDATE, marketplace)
        kind = kinds["write"]
        if previous:
            candidates = call("PluginService/ListPluginCredentials", package="capacities", version=CANDIDATE)
            match, = [c for c in candidates["candidates"] if c["id"] == previous[1]]
            assert match["targetType"] == recipe
            change = dict(id=match["id"], targetType=recipe, revision=match["revision"], grant=True)
            call("PluginService/SetPluginActivation", **activation, changes=[change])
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
            check_draft(call, calls, imported, (kind, previous[1]) if previous else accounts[1], previous)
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
        if not migration:
            mode = "routes"
            listing = dict(operation="listByStructure", structureId="RootPage", cursor=OBJECT)
            calls.clear()
            empty = api.run(call, kinds["read"], dict(listing, credential=accounts[1][1]), [{}])
            assert empty["status"] == "succeeded" and json.loads(empty["itemsJson"]) == [] and len(calls) == 1
            page = api.run(call, kinds["read"], dict(listing, credential=accounts[1][1], keepPage=True), [{}])
            assert json.loads(page["itemsJson"]) == [{"results": [], "hasMore": False, "nextCursor": None}]
            assert len(calls) == 2 and calls[0] == calls[1]
            print("Empty results: zero items by default, one page with keepPage")
            browser = browser_flow(kinds["read"], recipe)
            if not output:
                assert json.loads(Path("browse.json").read_text()) == browser
            check_browser(call, browser, accounts[1][1])
            check_routes(api, call, calls, kinds, accounts[1][1], activation)
        if output:
            output.write_text(json.dumps(draft, indent=2) + "\n")
            output.with_name("browse.json").write_text(json.dumps(browser, indent=2) + "\n")
        print(kind, "bundle sha256:", hashlib.sha256(bundle.read_bytes()).hexdigest())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--wormation", type=Path, default=Path("../../wormation"))
    parser.add_argument("--bundle", type=Path)
    parser.add_argument("--previous-bundle", type=Path, help="Published 0.1.1 bundle for draft upgrade and rollback")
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
