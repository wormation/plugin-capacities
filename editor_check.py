"""Verify the installed plugin in the sibling Admin UI using a disposable tenant."""
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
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
    dialog.get_by_role("button", name="Enable", exact=True).click()
    expect(dialog).to_be_hidden()
    plugin, = call("PluginService/ListPlugins")["plugins"]
    assert plugin["enabled"] and plugin["version"] == parity.CANDIDATE
    assert plugin["approvedHosts"] == ["api.capacities.io"]
    recipe, = plugin["approvedTypes"]
    kinds = {kind.split("@")[0].split(".")[-1]: kind for kind in plugin["kinds"]}
    assert set(kinds) == {"read", "write"}
    print("Upload package, host and credential approval, and activation passed")
    return kinds, recipe


def verify(page, url, flow, label, name):
    sign_in(page, f"{url}/flows/{flow['id']}")
    page.locator(".rm-node").filter(has_text=label).locator(".node-tile").dblclick()
    picker = page.locator("#edit-credential")
    operation = page.locator("#edit-operation")
    for expanded in (False, True):
        if expanded:
            page.get_by_role("button", name="Expand node details").click()
        expect(picker).to_contain_text(name)
        expect(picker).to_have_count(1)
        picker.focus()
        for _ in range(3):
            page.keyboard.press("Tab")
        expect(operation).to_be_focused()
    operation.press("Enter")
    if label.endswith("Read"):
        page.get_by_role("option", name="List by Structure", exact=True).click()
        keep = page.locator("#edit-keepPage")
        expect(keep).not_to_be_checked()
        keep.click()
        expect(keep).to_be_checked()
        operation.press("Enter")
        page.get_by_role("option", name="List by Collection", exact=True).click()
        expect(page.locator("#edit-collectionId")).to_be_visible()
        expect(page.get_by_text("set Operation to “Browse by Name or ID” and Browse to “Collections”")).to_be_visible()
        expect(page.locator("#edit-browseFor")).to_have_count(0)
        operation.press("Enter")
        page.get_by_role("option", name="Browse by Name or ID").click()
        expect(keep).to_have_count(0)
        page.locator("#edit-browseFor").press("Enter")
        page.get_by_role("option", name="Collections", exact=True).click()
        expect(page.locator("#edit-browseStructure")).to_be_visible()
        expect(page.locator("#edit-collectionId")).to_have_count(0)
        page.locator("#edit-browseFor").press("Enter")
        page.get_by_role("option", name="Tags", exact=True).click()
        expect(page.locator("#edit-browseCursor")).to_be_visible()
        expect(page.locator("#edit-browseStructure")).to_have_count(0)
    else:
        page.get_by_role("option", name="Delete Object", exact=True).click()
        expect(page.locator("#edit-confirmPermanent")).to_have_count(0)
        page.locator("#edit-hardDelete").click()
        expect(page.locator("#edit-confirmPermanent")).to_be_visible()
        expect(page.locator("#edit-retryKey")).to_have_count(0)
    expect(picker).to_contain_text(name)
    page.get_by_role("button", name="Restore sidebar").click()
    expect(picker).to_contain_text(name)
    print(label, "picker, keyboard order, conditional fields and account retention passed")


def no_http(*_):
    raise AssertionError("Opening or editing a form triggered a provider request")


def main(bundle):
    with integration.tenant(no_http) as call, sync_playwright() as pw:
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
            kinds, recipe = upload(page, url, bundle, call)
            page.close()
            name = "Fixture space"
            account = call("CredentialService/CreateCredential", name=name, type=recipe,
                           fields={"token": parity.TOKEN})["credential"]
            for key, kind in kinds.items():
                label = "Capacities " + key.title()
                config = {"credential": account["id"]}
                if key == "write":
                    config["spaceId"] = parity.SPACE
                flow = call("FlowService/SaveFlow", flow=dict(name=label, nodes=[
                    dict(id="start", type="trigger.start", configJson="{}"),
                    dict(id="edit", type=kind, x=300, configJson=json.dumps(config))],
                    edges=[{"from": "start", "to": "edit"}]))["flow"]
                page = browser.new_page(viewport={"width": 1440, "height": 950})
                verify(page, url, flow, label, name)
                page.close()
            browser.close()
        finally:
            server.terminate()
            server.wait(timeout=10)


if __name__ == "__main__":
    main(Path(sys.argv[1]))
