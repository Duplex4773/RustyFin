"""Exercise the pinned Jellyfin fixture using the installed Android debug APK.

Start rustyfin-jellyfin-fixture on loopback port 48097. The proxy on 48096
records Range and progress requests and can hold the download until a partial
file has been seeded. Use an emulator with accounts dedicated to this fixture.
"""

import argparse
from base64 import b64encode
from contextlib import contextmanager
from hashlib import sha256
from http.client import HTTPConnection
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import re
from threading import Thread
from urllib.request import urlopen

from phone_flow import PACKAGE, Phone, wait_for

START = "Sessions/Playing"
PROGRESS = f"{START}/Progress"
STOP = f"{START}/Stopped"
DOWNLOAD = "/west/Items/ep-cut-1/Download"


class FixtureProxy(ThreadingHTTPServer):
    def __init__(self, backend):
        super().__init__(("127.0.0.1", 48096), FixtureRoute)
        self.backend = backend
        self.hold_download = True
        self.resumes = []
        self.reconciled = []

    def reports(self):
        with urlopen(f"http://127.0.0.1:{self.backend}/__fixture/reports", timeout=5) as response:
            return json.load(response)


class FixtureRoute(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        self.forward()

    def do_POST(self):
        self.forward()

    def forward(self):
        route = self.path.split("?")[0]
        is_download = route == DOWNLOAD
        if self.server.hold_download and is_download:
            self.send_error(503)
            return
        request = self.rfile.read(int(self.headers.get("Content-Length", "0")))
        headers = {key: value for key, value in self.headers.items() if key.lower() != "host"}
        upstream = HTTPConnection("127.0.0.1", self.server.backend, timeout=10)
        try:
            upstream.request(self.command, self.path, request, headers)
            reply = upstream.getresponse()
            content = reply.read()
            if is_download:
                self.server.resumes.append((reply.status, self.headers.get("Range")))
            if route.endswith("/UserData") and reply.status == 200:
                self.server.reconciled.append((route, json.loads(request)))
            self.send_response(reply.status)
            for key in ("Content-Type", "Content-Range", "Accept-Ranges", "ETag"):
                if reply.getheader(key) is not None:
                    self.send_header(key, reply.getheader(key))
            self.send_header("Content-Length", str(len(content)))
            self.end_headers()
            self.wfile.write(content)
        except (BrokenPipeError, ConnectionResetError):
            pass
        finally:
            upstream.close()


def sign_in(phone, account):
    phone.type("Server address", f"http://127.0.0.1:48096/{account}")
    phone.type("Username", account)
    phone.type("Password", "fixture-password")
    phone.shell("input", "keyevent", "4")
    phone.click("Sign in")
    phone.wait(f"Library · {account}")


def labels(phone):
    return [node.get(field) for node in phone.ui() for field in ("text", "content-desc") if node.get(field)]


def open_episode(phone):
    phone.click("Shows")
    phone.click("Fixture series")
    phone.click("Season 1")
    phone.click("Fixture episode 1")


def seek(phone, seconds):
    slider = next(node for node in phone.ui() if node.get("class") == "android.widget.SeekBar")
    x1, y1, x2, y2 = map(int, re.findall(r"\d+", slider.attrib["bounds"]))
    y = (y1 + y2) // 2
    x = round(x1 + (x2 - x1) * seconds / 120)
    phone.shell("input", "tap", str(x), str(y))


def panel_row(phone, label):
    w, h = phone.screen().size
    for attempt in range(8):
        node = next((node for node in phone.ui() if label in node.get("text", "").splitlines()), None)
        if node is not None:
            phone.tap(node)
            return
        x = str(w * 85 // 100)
        top, bottom = str(h * 24 // 100), str(h * 65 // 100)
        start, end = (top, bottom) if attempt < 2 else (bottom, top)
        phone.shell("input", "swipe", x, start, x, end, "250" if attempt < 2 else "350")
    raise AssertionError(f"Settings row {label!r} was unavailable")


def assert_decoded(phone, output):
    def sample():
        image = phone.screen()
        w, h = image.size
        if w <= h:
            return False
        # The pinned fixture encodes a solid blue frame. Sample away from the
        # player's controls and allow for conversion and display differences.
        sample = image.getpixel((w // 2, h // 2))
        if any(abs(actual - expected) > 12 for actual, expected in zip(sample, (37, 64, 96))):
            return False
        image.save(output)
        return True

    wait_for(sample, "No decoded clip reached the SurfaceView", timeout=12)


def reports_since(fixture, start):
    events = fixture.reports()[start:]
    assert all(account == "west" for account, _, _ in events), events
    return [(route, body["ItemId"]) for _, route, body in events if route != PROGRESS]


@contextmanager
def recreate_surface(phone):
    layers = phone.video_layers()
    assert layers, "No original SurfaceView layers"
    original_mode = phone.shell("cmd", "uimode", "night").split()[-1]
    try:
        phone.shell("cmd", "uimode", "night", "no" if original_mode == "yes" else "yes")
        wait_for(lambda: bool(phone.video_layers() - layers), "SurfaceView was not recreated")
        yield
    finally:
        phone.shell("cmd", "uimode", "night", original_mode)


def track_switches(phone, fixture, images):
    def bright_caption_pixels(image):
        w, h = image.size
        picture = image.crop((w // 5, h // 2, 4 * w // 5, 5 * h // 6))
        return sum(min(rgb) > 205 for rgb in picture.getdata())

    start = len(fixture.reports())
    open_episode(phone)
    phone.click("Play from beginning")
    phone.click("Pause")
    phone.wait("Play")
    seek(phone, 29)
    wait_for(lambda: 27 <= phone.position() <= 33, "Seek did not reach the embedded cue")
    phone.click("Audio:", contains=True)
    phone.click("English AAC")
    phone.click("Audio: English AAC")
    phone.click("Spanish AAC")
    phone.wait("Audio: Spanish AAC")
    phone.click("Captions:", contains=True)
    phone.click("Off")
    phone.wait("Captions: Off")
    assert_decoded(phone, images / "captions-off.png")
    baseline = bright_caption_pixels(phone.screen())
    phone.click("Captions: Off")
    phone.click("Embedded (SRT)")
    phone.wait("Captions: Embedded (SRT)")
    wait_for(lambda: bright_caption_pixels(phone.screen()) > baseline + 100,
             "The embedded cue did not render")
    assert_decoded(phone, images / "embedded-caption.png")

    def paused_positions():
        return [
            body["PositionTicks"]
            for _, route, body in fixture.reports()[start:]
            if route == PROGRESS and body["IsPaused"]
            and 27 * 10_000_000 <= body["PositionTicks"] <= 33 * 10_000_000
        ]

    wait_for(paused_positions, "Fixture did not receive the paused position before Surface recreation")
    before_ticks = paused_positions()[-1]
    before = phone.position()
    with recreate_surface(phone):
        phone.wait("Play")
        phone.wait("Audio: Spanish AAC")
        phone.wait("Captions: Embedded (SRT)")
        assert_decoded(phone, images / "tracks-recreated.png")
        wait_for(lambda: bright_caption_pixels(phone.screen()) > baseline + 100,
                 "The embedded cue was missing after Surface recreation")
        assert abs(phone.position() - before) <= 1, "Paused position changed on Surface recreation"
    phone.wait("Play")
    wait_for(lambda: bright_caption_pixels(phone.screen()) > baseline + 100,
             "The embedded cue was missing after restoring the original Surface configuration")
    phone.click("Captions: Embedded (SRT)")
    phone.click("Off")
    phone.wait("Captions: Off")
    wait_for(lambda: bright_caption_pixels(phone.screen()) <= baseline + 50,
             "The embedded cue remained visible after turning captions off")
    phone.shell("input", "keyevent", "4")
    phone.wait("Library · west")
    phone.wait("Active account · east")
    phone.wait("Fixture series")
    expected = [(START, "episode-1"), (STOP, "episode-1")]
    wait_for(lambda: reports_since(fixture, start) == expected,
             "Track switches, Surface recreation and Back must keep one west session")
    events = fixture.reports()[start:]
    assert len({body["PlaySessionId"] for _, _, body in events}) == 1
    stopped_ticks = events[-1][2]["PositionTicks"]
    # The UI clock rounds to seconds. Use Jellyfin ticks and allow one frame at the fixture's 30 fps.
    assert abs(stopped_ticks - before_ticks) <= 333_334, (before_ticks, stopped_ticks)
    print("Switched audio and embedded SRT, recreated the paused Surface, and returned with Back", flush=True)


def credits(phone, fixture, images, *, recreate=False, sleep=False):
    start = len(fixture.reports())
    open_episode(phone)
    phone.click("Play from beginning")
    assert_decoded(phone, images / "ep1.png")
    phone.click("Pause")
    phone.wait("Play")
    if sleep:
        phone.click("Settings")
        panel_row(phone, "Sleep Timer")
        phone.click("End of title")
        phone.wait("End of title")
        phone.shell("input", "keyevent", "4")
    seek(phone, 103)
    if sleep:
        assert "Watch credits" not in labels(phone)
    else:
        phone.click("Watch credits")
        wait_for(lambda: "Watch credits" not in labels(phone), "Credits offer did not close")
    if recreate:
        with recreate_surface(phone):
            phone.wait("Play")
            assert "Watch credits" not in labels(phone)
            assert phone.position() >= 100
            assert_decoded(phone, images / "recreated.png")
        phone.wait("Play")
    seek(phone, 117)
    phone.click("Play")
    expected = [(START, "episode-1"), (STOP, "episode-1")]
    if sleep:
        phone.wait("Active account · east")
    else:
        expected.append((START, "episode-2"))
        phone.wait("Fixture episode 2")
        phone.wait("Pause")
        assert_decoded(phone, images / ("ep2-recreated.png" if recreate else "ep2.png"))
    wait_for(lambda: reports_since(fixture, start) == expected, f"Playback transition did not match {expected}")
    assert any(route == PROGRESS for _, route, _ in fixture.reports()[start:])
    if not sleep:
        phone.shell("input", "keyevent", "4")
        phone.wait("Active account · east")
        expected.append((STOP, "episode-2"))
        wait_for(lambda: reports_since(fixture, start) == expected, "Back did not stop episode 2 once")
    print(f"West report order verified with east active (Surface recreation={recreate}, sleep={sleep})", flush=True)


def downloads(phone, fixture, media, images):
    open_episode(phone)
    phone.click("Save offline")
    phone.click("Original", contains=True)
    controls = ("Pause download", "Resume download")
    wait_for(lambda: any(label in controls for label in labels(phone)), "Download controls did not appear")
    control = next(node for node in phone.ui() if node.get("text") in controls)
    if control.get("text") == "Pause download":
        phone.tap(control)
    phone.wait("Resume download")
    source = sha256(b"ep-cut-1").hexdigest()
    marker = f"{source}/paused"
    files = phone.shell("run-as", PACKAGE, "find", "no_backup/jellyfin", "-name", "paused")
    folder = next(path.rsplit("/", 1)[0] for path in files.splitlines() if path.endswith(marker))
    with media.open("rb") as clip:
        prefix = clip.read(128)
    validator = json.dumps({"validator": '"fixture-v1"'}).encode()
    for name, content in (("partial", prefix), ("partial.json", validator)):
        encoded = b64encode(content).decode("ascii")
        phone.shell(f"run-as {PACKAGE} sh -c 'echo {encoded} | base64 -d > {folder}/{name}'")
        saved = phone.run("exec-out", "run-as", PACKAGE, "cat", f"{folder}/{name}")
        assert saved == content, f"Fixture prefix setup changed {name}: {len(saved)} of {len(content)} bytes"
    fixture.hold_download = False
    phone.click("Resume download")
    wait_for(lambda: any(label.startswith(("Play offline", "Resume offline at")) for label in labels(phone)),
             "Completed download did not appear in the library")
    assert (206, "bytes=128-") in fixture.resumes, f"Download responses and ranges: {fixture.resumes}"
    original = phone.run("exec-out", "run-as", PACKAGE, "cat", f"{folder}/original")
    assert original == media.read_bytes()
    print("West download resumed from byte 128 and matched the shared fixture", flush=True)
    report_count = len(fixture.reports())
    phone.run("reverse", "--remove", "tcp:48096")
    try:
        resume = next(label for label in labels(phone) if label.startswith(("Play offline", "Resume offline at")))
        phone.click(resume)
        assert_decoded(phone, images / "offline.png")
        phone.click("Pause")
        seek(phone, 62)
        assert_decoded(phone, images / "offline.png")
        assert 58 <= phone.position() <= 66
        phone.shell("input", "keyevent", "4")
        phone.click("Resume offline at 1:", contains=True)
        assert_decoded(phone, images / "offline-resumed.png")
        phone.click("Pause")
        assert 60 <= phone.position() <= 80
        phone.shell("input", "keyevent", "4")
        phone.wait("Resume offline at 1:", contains=True)
        pending = json.loads(phone.run("exec-out", "run-as", PACKAGE, "cat", f"{folder}/pending.json"))
        assert pending["ticks"] >= 580_000_000
        assert len(fixture.reports()) == report_count
    finally:
        phone.run("reverse", "tcp:48096", "tcp:48096")
    phone.click("Sync offline progress")
    wait_for(lambda: bool(fixture.reconciled), "No server reconciliation after reconnect")
    assert all(path == "/west/UserItems/episode-1/UserData" for path, _ in fixture.reconciled)
    assert fixture.reconciled[-1][1]["PlaybackPositionTicks"] == pending["ticks"]
    wait_for(lambda: not phone.shell("run-as", PACKAGE, "find", folder, "-name", "pending.json"),
             "Pending checkpoint was not cleared after acknowledgement")
    print("Offline video decoded, persisted a checkpoint, and reconciled matching ticks to west", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--adb", required=True)
    parser.add_argument("--serial", required=True)
    parser.add_argument("--media", type=Path, required=True, help="Pinned fixture assets/episode.mkv")
    parser.add_argument("--images", type=Path, required=True)
    parser.add_argument("--backend", type=int, default=48097)
    checks = parser.add_mutually_exclusive_group()
    checks.add_argument("--downloads-only", action="store_true")
    checks.add_argument("--tracks-only", action="store_true")
    checks.add_argument("--transitions-only", action="store_true")
    args = parser.parse_args()
    args.images.mkdir(parents=True, exist_ok=True)
    phone = Phone(args.adb, args.serial)
    with FixtureProxy(args.backend) as fixture:
        worker = Thread(target=fixture.serve_forever, daemon=True)
        worker.start()
        try:
            phone.run("reverse", "tcp:48096", "tcp:48096")
            phone.shell("am", "force-stop", PACKAGE)
            phone.open()
            if "Connect to Jellyfin" in labels(phone):
                sign_in(phone, "east")
            phone.wait("Active account · east")
            phone.click("Library ·", contains=True)
            if "Browse west" in labels(phone):
                phone.click("Browse west")
            else:
                phone.click("Add account")
                sign_in(phone, "west")
            phone.shell("am", "force-stop", PACKAGE)
            phone.open()
            phone.wait("Active account · east")
            phone.click("Library · east")
            phone.click("Browse west")
            phone.wait("Library · west")
            print("East active and west independently browsable after process restart", flush=True)
            if not args.downloads_only and not args.transitions_only:
                track_switches(phone, fixture, args.images)
            if not args.downloads_only and not args.tracks_only:
                credits(phone, fixture, args.images)
                credits(phone, fixture, args.images, recreate=True)
                credits(phone, fixture, args.images, sleep=True)
            if not args.tracks_only and not args.transitions_only:
                downloads(phone, fixture, args.media, args.images)
        finally:
            try:
                phone.run("reverse", "--remove", "tcp:48096")
            finally:
                fixture.shutdown()
                worker.join()


if __name__ == "__main__":
    main()
