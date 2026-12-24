"""Verify the installed plugin in the sibling Admin UI using a disposable tenant.

Pass the candidate bundle to check the form. Add the published 1.0.0 bundle to
check Replace node instead. The two runs are independent.
"""
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import threading
import urllib.request

from playwright.sync_api import expect, sync_playwright

import parity

ROOT = Path("../../wormation").resolve()
sys.path.insert(0, str(ROOT / "crates/plugin-host/fixtures"))
import integration
import cutover


def sign_in(page, url):
    page.goto(url)
    page.wait_for_load_state("networkidle")
    page.get_by_label("Email", exact=True).fill(cutover.EMAIL)
    page.get_by_label("Password", exact=True).fill(cutover.PASSWORD)
    page.get_by_role("button", name="Sign in", exact=True).click()


def upload(page, url, bundle, call):
    sign_in(page, f"{url}/admin/settings/plugins")
    with page.expect_file_chooser() as chooser:
        page.get_by_role("button", name="Upload package", exact=True).click()
    chooser.value.set_files(bundle.resolve())
    dialog = page.get_by_role("dialog", name=f"Enable capacities {parity.CANDIDATE}?")
    host = dialog.get_by_role("checkbox", name="api.capacities.io", exact=True)
    expect(host).to_be_visible(timeout=30000)
    account = dialog.get_by_role("group", name="Credential types").get_by_role("checkbox")
    expect(account).to_be_disabled()
    host.check()
    account.check()
    permissions = dialog.get_by_role("group", name="Node permissions")
    for field in parity.PICKERS:
        permissions.get_by_role("checkbox", name=f"choices:{field} ").check()
    dialog.get_by_role("button", name="Enable", exact=True).click()
    expect(dialog).to_be_hidden()
    plugin, = call("PluginService/ListPlugins")["plugins"]
    assert plugin["enabled"] and plugin["version"] == parity.CANDIDATE
    assert plugin["approvedHosts"] == ["api.capacities.io"]
    recipe, = plugin["approvedTypes"]
    kind, = plugin["kinds"]
    assert ".capacities.api@" in kind
    print("Upload package, host and credential approval, and activation passed")
    return kind, recipe


def choose(page, name, query, label):
    """Search a select by keyboard and check the result."""
    field = page.locator("#edit-" + name.lower())
    search = page.get_by_label(f"Search {name}", exact=True)
    option = page.get_by_role("option")
    # A layout transition can dismiss the list or clear its search.
    for _ in range(3):
        if not search.is_visible():
            field.press("Enter")
        expect(search).to_be_focused()
        search.fill(query)
        page.wait_for_timeout(100)
        if search.is_visible() and search.input_value() == query:
            break
    expect(option).to_have_count(1)
    expect(option).to_have_text(label)
    search.press("ArrowDown")
    # The highlight follows the filter a moment later. Enter picks what is highlighted.
    expect(option).to_have_attribute("data-highlighted", "")
    search.press("Enter")
    expect(field).to_have_text(label)
    # A closing list still holds options. Wait before the next search.
    expect(search).to_have_count(0)


def verify(page, url, flow, name):
    sign_in(page, f"{url}/flows/{flow['id']}")
    page.locator(".rm-node").filter(has_text="Capacities").locator(".node-tile").dblclick()
    picker = page.locator("#edit-credential")
    resource = page.locator("#edit-resource")
    operation = page.locator("#edit-operation")
    space = page.locator("#edit-spaceId")
    for expanded in (False, True):
        if expanded:
            page.get_by_role("button", name="Expand node details").click()
        expect(picker).to_contain_text(name)
        expect(picker).to_have_count(1)
        expect(resource).to_have_text("Space")
        expect(operation).to_have_text("Get Space")
        expect(space).to_have_count(0)
        picker.focus()
        for _ in range(3):
            page.keyboard.press("Tab")
        expect(resource).to_be_focused()
        page.keyboard.press("Tab")
        expect(operation).to_be_focused()

    choose(page, "Resource", "web", "Web links")
    expect(operation).to_have_text("Select…")
    choose(page, "Operation", "bookmark", "Save Web Link")
    expect(space).to_be_visible()
    space.fill(parity.SPACE)
    expect(page.locator("#edit-url")).to_be_visible()
    choose(page, "Resource", "objects", "Objects")
    expect(operation).to_have_text("Select…")
    expect(picker).to_contain_text(name)

    keep = page.locator("#edit-keepPage")
    choose(page, "Operation", "by structure", "List by Structure")
    expect(space).to_have_count(0)
    expect(keep).not_to_be_checked()
    keep.click()
    expect(keep).to_be_checked()
    choose(page, "Operation", "by collection", "List by Collection")
    expect(page.locator("#edit-collectionId")).to_be_visible()
    expect(page.get_by_text("Choose Object type for lookup (optional) first.")).to_be_visible()

    hard, permanent = page.locator("#edit-hardDelete"), page.locator("#edit-confirmPermanent")
    confirm = page.locator("#edit-confirmDeleteObject")
    choose(page, "Operation", "remove", "Delete")
    expect(space).to_have_value(parity.SPACE)
    expect(permanent).to_have_count(0)
    for box in (confirm, hard, permanent):
        expect(box).not_to_be_checked()
        box.click()
        expect(box).to_be_checked()
    choose(page, "Operation", "backlinks", "List Backlinks")
    expect(confirm).to_have_count(0)
    choose(page, "Operation", "remove", "Delete")
    expect(confirm).not_to_be_checked()
    expect(hard).not_to_be_checked()
    expect(permanent).to_have_count(0)
    hard.click()
    expect(permanent).not_to_be_checked()

    choose(page, "Resource", "tasks", "Tasks")
    choose(page, "Operation", "complete", "Update Task")
    for key in ("objectId", "taskTitle", "taskStatus", "taskDate"):
        expect(page.locator("#edit-" + key)).to_be_visible()
    choose(page, "Resource", "space", "Space")
    choose(page, "Operation", "space ID", "Get Space")
    expect(keep).to_have_count(0)
    for query, label in (("object types", "Get Structures"), ("find ID", "Browse by Name or ID")):
        choose(page, "Operation", query, label)
        expect(keep).to_be_visible()
        expect(page.get_by_text("Raw result", exact=True)).to_be_visible()
    browse = page.locator("#edit-browseFor")
    browse.press("Enter")
    page.get_by_role("option", name="Collections", exact=True).click()
    expect(page.locator("#edit-browseStructure")).to_be_visible()
    expect(page.locator("#edit-collectionId")).to_have_count(0)
    browse.press("Enter")
    page.get_by_role("option", name="Tags", exact=True).click()
    expect(page.locator("#edit-browseCursor")).to_be_visible()
    expect(page.locator("#edit-browseStructure")).to_have_count(0)
    page.get_by_role("button", name="Restore sidebar").click()
    expect(picker).to_contain_text(name)
    expect(operation).to_have_text("Browse by Name or ID")
    print("Picker, keyboard order, search, dependent operations and confirmation resets passed")


def replace(page, url, flow, call, name, account):
    """Swap a 1.0.0 node. Its settings reset; its ID and connections stay."""
    sign_in(page, f"{url}/flows/{flow['id']}")
    page.locator('.vue-flow__node[data-id="edit"]').click(button="right")
    page.get_by_role("menuitem", name="Replace node…").click()
    page.get_by_role("combobox", name="Search nodes").fill("capacities")
    options = page.locator("#quick-add-list").get_by_role("option")
    options.filter(has_text="Find, read and edit objects").first.click()
    expect(page.locator("#edit-resource")).to_have_text("Space")
    picker = page.locator("#edit-credential")
    expect(picker).not_to_contain_text("space")
    picker.click()
    page.get_by_role("option", name=name).click()
    page.keyboard.press("ControlOrMeta+s")

    def saved():
        nodes = call("FlowService/GetFlow", id=flow["id"])["flow"]
        return nodes if any(".capacities.api@" in n["type"] for n in nodes["nodes"]) else None
    cutover.ready(saved)
    after = saved()
    node = next(n for n in after["nodes"] if n["id"] == "edit")
    config = json.loads(node["configJson"])
    assert after["edges"] == flow["edges"]
    assert config["credential"] == account and "spaceId" not in config
    print("Replace node kept the ID and both connections")


def verify_lookups(page, call, flow, calls, pending, release):
    choose(page, "Resource", "objects", "Objects")
    expect(page.locator("#edit-operation")).to_have_text("Select…")
    choose(page, "Operation", "by collection", "List by Collection")
    parent = page.locator("#edit-lookupStructure")
    child = page.locator("#edit-collectionId")
    lookup = page.get_by_role("button", name="Look up Collection ID", exact=True)
    assert not calls
    for expanded in (False, True):
        if expanded:
            page.get_by_role("button", name="Expand node details").click()
        parent.fill("")
        expect(lookup).to_have_count(0)
        child.fill(parity.SPACE)
        page.get_by_role("button", name="Look up Object type for lookup (optional)").press("Enter")
        page.get_by_role("button", name=f"Book · {parity.BOOK}").press("Enter")
        expect(parent).to_have_value(parity.BOOK)
        lookup.press("Enter")
        page.get_by_role("button", name=f"Favorites · {parity.OBJECT}").press("Enter")
        expect(child).to_have_value(parity.OBJECT)

    # Hold a real response until the parent changes.
    release.clear()
    try:
        lookup.click()
        assert pending.wait(timeout=5)
        parent.fill("RootPage")
        expect(page.get_by_text("Check this value against the new selection.").first).to_be_visible()
    finally:
        release.set()
    lookup.click()
    page.get_by_role("button", name=f"Favorites · {parity.SPACE}").click()
    expect(child).to_have_value(parity.SPACE)
    expect(page.get_by_role("button", name=f"Favorites · {parity.OBJECT}")).to_have_count(0)
    page.locator("#edit-credential").click()
    page.get_by_role("option", name="Other space").click()
    expect(page.get_by_text("Check this value against the new selection.").first).to_be_visible()
    expect(child).to_have_value(parity.SPACE)
    page.get_by_role("button", name="Restore sidebar").click()
    page.keyboard.press("ControlOrMeta+s")

    def saved():
        nodes = call("FlowService/GetFlow", id=flow["id"])["flow"]["nodes"]
        config = json.loads(next(n for n in nodes if n["id"] == "edit")["configJson"])
        return (config.get("collectionId") == parity.SPACE and config.get("lookupStructure") == "RootPage"
                and "Favorites" not in json.dumps(config))

    cutover.ready(saved)
    # The editor maintains a stream while a flow is open. Wait for the node itself.
    page.reload(wait_until="domcontentloaded")
    page.locator(".rm-node").filter(has_text="Capacities").locator(".node-tile").dblclick()
    expect(child).to_have_value(parity.SPACE)
    expect(parent).to_have_value("RootPage")
    assert calls == ["/space/structures"] * 6
    print("Both inspectors: nested picks, changed parent and connection, save and reopen passed")


def main(bundle, previous=None):
    calls = []
    provider = parity.picker_provider(calls, {})
    pending, release = threading.Event(), threading.Event()
    release.set()

    def respond(*args):
        if not release.is_set():
            pending.set()
            assert release.wait(timeout=8)
        return provider(*args)

    with integration.tenant(respond) as call, sync_playwright() as pw:
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        url = f"http://127.0.0.1:{port}"
        ui = ROOT / "admin-ui"
        server = subprocess.Popen([ui / "node_modules/.bin/vite", "--bypass-lock", "--host", "127.0.0.1",
                                   "--strictPort", "--port", str(port)], cwd=ui,
                                  env=dict(os.environ, WORMATION_API=call.url))
        try:
            cutover.ready(lambda: urllib.request.urlopen(url, timeout=1).status == 200, server)
            browser = pw.chromium.launch(headless=True, executable_path=pw.chromium.executable_path)
            page = browser.new_page()
            config = {}
            if previous:
                kinds, recipe, _ = parity.install(integration, call, previous, parity.BASELINE)
                kind = kinds["write"]
                config = dict(credential=parity.create_account(call, recipe), spaceId=parity.SPACE)
                _, recipe, _ = parity.install(integration, call, bundle, parity.CANDIDATE)
            else:
                kind, recipe = upload(page, url, bundle, call)
            page.close()
            name = "New space"
            account = call("CredentialService/CreateCredential", name=name, type=recipe,
                           fields={"token": parity.TOKEN})["credential"]["id"]
            if not previous:
                config["credential"] = account
                call("CredentialService/CreateCredential", name="Other space", type=recipe,
                     fields={"token": parity.TOKEN})
            flow = call("FlowService/SaveFlow", flow=dict(name="Capacities form", nodes=[
                dict(id="start", type="trigger.start", configJson="{}"),
                dict(id="edit", type=kind, x=300, configJson=json.dumps(config)),
                dict(id="out", type="core.set", x=600, configJson="{}")],
                edges=[{"from": "start", "to": "edit"}, {"from": "edit", "to": "out"}]))["flow"]
            flow = call("FlowService/GetFlow", id=flow["id"])["flow"]
            page = browser.new_page(viewport={"width": 1440, "height": 950})
            if previous:
                replace(page, url, flow, call, name, account)
                assert not calls
            else:
                verify(page, url, flow, name)
                verify_lookups(page, call, flow, calls, pending, release)
            page.close()
            browser.close()
        finally:
            server.terminate()
            server.wait(timeout=10)


if __name__ == "__main__":
    main(*map(Path, sys.argv[1:]))
