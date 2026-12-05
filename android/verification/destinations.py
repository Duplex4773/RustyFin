"""Verify the phone's browsing destinations on the pinned two-account fixture."""

import argparse
from contextlib import contextmanager
from http.server import ThreadingHTTPServer
import json
from pathlib import Path
import re
from threading import Thread
from time import sleep
from urllib.parse import parse_qs, urlsplit
from uuid import uuid4

from phone_flow import PACKAGE, Phone, wait_for
import shared_playback as shared


class DestinationRoute(shared.FixtureRoute):
    def reply(self, body, status=200):
        data = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        request = urlsplit(self.path)
        if request.path == "/seerr/api/v1/auth/me":
            valid = self.headers.get("X-Api-Key") == "fixture-service-key"
            return self.reply({"displayName": "Fixture"}, 200 if valid else 401)
        parts = request.path.strip("/").split("/")
        if len(parts) < 2 or parts[0] not in ("east", "west"):
            return super().do_GET()
        account = parts[0]
        route = "/".join(parts[1:])
        query = {k.lower(): v[0] for k, v in parse_qs(request.query).items()}
        kind = query.get("includeitemtypes")
        collection = {"Id": "fixture-box", "Type": "BoxSet", "Name": f"{account.title()} fixture collection"}
        member = {"Id": "film", "Type": "Movie", "Name": f"{account.title()} fixture film",
                  "ImageTags": {"Primary": "fixture-art"}, "BackdropImageTags": ["fixture-art"]}
        items = None
        if route == "Items" and "searchterm" in query:
            if query["searchterm"].lower() == "fixture":
                if kind == "Movie":
                    items = [member]
                elif account == "west" and kind == "Episode" and self.server.fail_search:
                    return self.reply({}, 503)
            items = items or []
        elif route == "Items" and kind == "BoxSet":
            items = [collection] if query.get("isfavorite") != "true" else []
        elif route == "Items" and query.get("parentid") == collection["Id"]:
            items = [member]
        elif route == "Items/fixture-box":
            return self.reply(collection)
        elif route == "Persons" and "searchterm" in query:
            items = []
        if items is not None:
            assert f'Token="secret-{account}"' in self.headers.get("Authorization", "")
            return self.reply({"Items": items, "TotalRecordCount": len(items)})
        return super().do_GET()


class Fixture(shared.FixtureProxy):
    def __init__(self, backend, *, port=48096, route=DestinationRoute):
        ThreadingHTTPServer.__init__(self, ("127.0.0.1", port), route)
        self.backend = backend
        self.hold_download = True
        self.resumes = []
        self.reconciled = []
        self.fail_search = True


def tap_desc(phone, label):
    def tap():
        node = next((n for n in phone.ui() if n.get("content-desc") == label), None)
        if node is None:
            return False
        phone.tap(node)
        return True

    wait_for(tap, f"Missing accessibility description {label!r}")


def back(phone):
    phone.shell("input", "keyevent", "4")


def swipe_up(phone):
    w, h = phone.screen().size
    phone.shell("input", "swipe", str(w // 2), str(3 * h // 4), str(w // 2), str(h // 3), "350")


def visible(phone, label):
    for _ in range(5):
        node = next((n for n in phone.ui() if n.get("text") == label), None)
        if node is not None:
            return node
        swipe_up(phone)
    raise AssertionError(f"Missing scrollable item {label!r}")


def switch(phone, label):
    def bounds(node):
        return tuple(map(int, re.findall(r"\d+", node.get("bounds"))))

    nodes = phone.ui()
    child = next((node for node in nodes if node.get("text") == label), None)
    if child is None:
        return None
    left, top, right, bottom = bounds(child)
    for node in nodes:
        if node.get("checkable") == "true":
            x1, y1, x2, y2 = bounds(node)
            if x1 <= left and y1 <= top and x2 >= right and y2 >= bottom:
                return node
    return None


def checked(phone, label):
    return wait_for_switch(phone, label).get("checked") == "true"


def wait_for_switch(phone, label):
    node = None

    def found():
        nonlocal node
        node = switch(phone, label)
        return node is not None

    wait_for(found, f"Missing switch {label!r}")
    return node


def toggle(phone, label):
    node = wait_for_switch(phone, label)
    before = node.get("checked")
    phone.tap(node)
    wait_for(lambda: checked(phone, label) != (before == "true"), f"{label} did not change")
    return before == "true"


def ensure_accounts(phone):
    phone.shell("am", "force-stop", PACKAGE)
    phone.open()
    pages = ("Connect to Jellyfin", "Active account · east")
    wait_for(lambda: any(label in pages for label in shared.labels(phone)), "RustyFin did not open")
    if pages[0] in shared.labels(phone):
        shared.sign_in(phone, "east")
        phone.click("Library · east")
        phone.click("Add account")
        shared.sign_in(phone, "west")
        phone.click("Library · west")
        phone.click("Browse east")
    phone.wait("Active account · east")
    phone.click("Library · east")
    phone.wait("Browse west")
    back(phone)


def discover(phone, fixture, images):
    phone.click("Discover")
    phone.wait("Continue Watching", contains=True)
    phone.screen().save(images / "discover.png")
    phone.click("See all")
    phone.wait("Fixture series")
    phone.wait("S1 · E1 · Fixture episode 1")
    start = len(fixture.reports())
    phone.click("Fixture episode 1", contains=True)
    phone.wait("Pause")
    shared.assert_decoded(phone, images / "discover-playback.png")
    wait_for(lambda: phone.position() >= 42, "Discover did not resume at the checkpoint")
    back(phone)
    phone.wait("Continue Watching", contains=True)
    back(phone)
    phone.wait("Library · east")
    wait_for(lambda: any(route == shared.STOP for _, route, _ in fixture.reports()[start:]),
             "Back did not flush the stop report")
    reports = [(owner, route) for owner, route, _ in fixture.reports()[start:] if route != shared.PROGRESS]
    assert reports == [("east", shared.START), ("east", shared.STOP)], reports
    print("Discover shelf, decoded libmpv resume, Back and owning-server reports passed", flush=True)


def search(phone, fixture, images):
    tap_desc(phone, "Search")
    phone.type("Search titles", "fixture")
    back(phone)  # Close the keyboard while keeping the query.
    phone.wait("East fixture film")
    if "Connected libraries" not in shared.labels(phone):
        phone.click("All servers")
    phone.wait("West fixture film")
    phone.wait("Some search results are unavailable")
    fixture.fail_search = False
    phone.click("Retry search")
    phone.wait("West fixture film")
    phone.screen().save(images / "search.png")
    phone.click("West fixture film")
    phone.wait("west")
    back(phone)
    phone.wait("West fixture film")
    tap_desc(phone, "Clear search")
    phone.wait("Recent searches")
    phone.click("fixture")
    phone.wait("East fixture film")
    phone.click("All servers")
    phone.wait("east")
    back(phone)
    phone.wait("Library · east")
    print("Search scope, collision routing, partial failure, retry and recent query passed", flush=True)


def collections(phone, images):
    phone.click("Collections")
    phone.wait("East fixture collection")
    phone.screen().save(images / "collections.png")
    phone.click("East fixture collection")
    phone.click("East fixture film")
    phone.wait("east")
    back(phone)
    phone.wait("East fixture film")
    back(phone)
    phone.wait("East fixture collection")
    phone.click("Sort")
    phone.click("Recently added")
    phone.wait("East fixture collection")
    phone.click("Library · east")
    phone.click("Browse west")
    phone.wait("West fixture collection")
    phone.click("West fixture collection")
    phone.wait("West fixture film")
    back(phone)
    print("Collections grid, sort, membership, Back and west origin with east active passed", flush=True)


def settings(phone, images):
    tap_desc(phone, "Settings")
    phone.wait("Settings for west")
    phone.screen().save(images / "settings.png")
    phone.click("Customize Home")
    rotate = toggle(phone, "Rotate featured titles")
    shelf = toggle(phone, "Continue Watching")
    back(phone)
    phone.wait("Settings for west")
    phone.click("External services")
    phone.click("Seerr")
    phone.type("Server URL", "http://127.0.0.1:48096/seerr")
    phone.type("API key", "fixture-service-key")
    back(phone)
    phone.click("Test and connect")
    phone.wait("Disconnect")
    record = phone.shell("run-as", PACKAGE, "find", "no_backup/service-credentials", "-type", "f")
    assert record
    storage = phone.run("exec-out", "run-as", PACKAGE, "cat", record.splitlines()[0])
    assert storage[0] == 1 and b"fixture-service-key" not in storage
    phone.shell("am", "force-stop", PACKAGE)
    phone.open()
    phone.wait("Active account · east")
    tap_desc(phone, "Settings")
    phone.click("Profiles")
    phone.click("Browse west")
    back(phone)
    phone.wait("Settings for west")
    phone.click("External services")
    phone.click("Seerr")
    phone.wait("Disconnect")
    phone.click("Disconnect")
    phone.wait("Test and connect")
    back(phone)
    back(phone)
    phone.click("Customize Home")
    assert checked(phone, "Rotate featured titles") != rotate
    assert checked(phone, "Continue Watching") != shelf
    toggle(phone, "Rotate featured titles")
    toggle(phone, "Continue Watching")
    back(phone)
    phone.wait("Settings for west")
    phone.click("Profiles")
    phone.click("Make west active")
    phone.wait("Active account · Current library")
    phone.shell("am", "force-stop", PACKAGE)
    phone.open()
    phone.wait("Active account · west")
    tap_desc(phone, "Settings")
    phone.click("Profiles")
    phone.click("Make east active")
    back(phone)
    phone.wait("Settings for east")
    print("Profile-scoped Settings, layered Back, Home switches and Keystore restore passed", flush=True)


def backup(phone):
    initial = toggle(phone, "Search all servers")
    saved_search_all = not initial
    filename = f"RustyFin-fixture-{uuid4().hex[:8]}.json"
    device_path = f"/sdcard/Documents/{filename}"
    storage_name = phone.shell("getprop", "ro.product.model")

    def documents():
        for _ in range(3):
            tap_desc(phone, "Show roots")
            sleep(1.5)  # Let the system picker's drawer finish opening before the tap.
            phone.click(storage_name)
            try:
                phone.click("Documents", timeout=5)
                return
            except AssertionError:
                pass
        raise AssertionError("The document picker did not open internal storage")

    try:
        phone.tap(visible(phone, "Export settings"))
        field = phone.wait("RustyFin-settings.json")
        phone.tap(field)
        phone.shell("input", "keyevent", "KEYCODE_MOVE_END")
        phone.shell("input", "keyevent", *(["KEYCODE_DEL"] * len(field.get("text", ""))))
        phone.shell("input", "text", filename)
        back(phone)
        documents()
        def save_document():
            button = next((node for node in phone.ui() if node.get("text", "").casefold() == "save"
                           and node.get("enabled") == "true"), None)
            if button is None:
                return False
            phone.tap(button)
            return True

        wait_for(save_document, "The document picker did not offer Save")
        phone.wait("Settings exported.")
        saved = json.loads(phone.run("exec-out", "cat", device_path))
        assert saved["version"] == 1
        assert saved["preferences"]["all_servers"] is saved_search_all
        assert not any(value in json.dumps(saved) for value in ("secret-east", "secret-west", "fixture-service-key"))
        toggle(phone, "Search all servers")
        phone.tap(visible(phone, "Import settings"))
        try:
            phone.click(filename, timeout=8)
        except AssertionError:
            documents()
            phone.click(filename)
        phone.wait("Settings imported.")
        assert checked(phone, "Search all servers") is saved_search_all
        toggle(phone, "Search all servers")
        print("Storage Access Framework export and import restored the selected profile's versioned settings", flush=True)
    finally:
        phone.shell("rm", "-f", device_path)


@contextmanager
def connected_fixture(phone, backend):
    with Fixture(backend) as fixture:
        worker = Thread(target=fixture.serve_forever, daemon=True)
        worker.start()
        try:
            phone.run("reverse", "tcp:48096", "tcp:48096")
            yield fixture
        finally:
            phone.run("reverse", "--remove", "tcp:48096")
            fixture.shutdown()
            worker.join()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--adb", default="adb")
    parser.add_argument("--serial")
    parser.add_argument("--backend", type=int, default=48097)
    parser.add_argument("--images", type=Path, required=True)
    parser.add_argument("--section", choices=("discover", "search", "collections", "settings", "backup"))
    args = parser.parse_args()
    args.images.mkdir(parents=True, exist_ok=True)
    phone = Phone(args.adb, args.serial)
    with connected_fixture(phone, args.backend) as fixture:
        ensure_accounts(phone)
        if args.section in (None, "discover"):
            discover(phone, fixture, args.images)
        if args.section in (None, "search"):
            search(phone, fixture, args.images)
        if args.section in (None, "collections"):
            collections(phone, args.images)
        if args.section in (None, "settings"):
            if args.section == "settings":
                phone.click("Library · east")
                phone.click("Browse west")
            settings(phone, args.images)
        if args.section in (None, "settings", "backup"):
            if args.section == "backup":
                tap_desc(phone, "Settings")
            backup(phone)


if __name__ == "__main__":
    main()
