"""Install the debug APK and exercise RustyFin against a local media-serving fixture."""
import argparse
import contextlib
import http.server
import io
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import threading
import time
from urllib.parse import parse_qs, urlsplit
import uuid
import xml.etree.ElementTree as XML

from PIL import Image

PACKAGE = "org.rustyfin.app"
TOKEN = "android-fixture-token"
TITLE = "The Red Signal"
START_TICKS = 120_000_000
TRACKS = [
    {"Type": "Video", "Index": 0, "Codec": "h264", "VideoRange": "SDR"},
    {"Type": "Audio", "Index": 1, "Codec": "aac", "DisplayTitle": "English"},
    {"Type": "Audio", "Index": 2, "Codec": "aac", "DisplayTitle": "Commentary"},
    {"Type": "Subtitle", "Index": 3, "Codec": "subrip", "DisplayTitle": "English captions"},
]
EDITIONS = [
    {"Id": "theatrical", "Name": "Theatrical", "Container": "mkv", "SupportsDirectPlay": True,
     "DefaultAudioStreamIndex": 1, "MediaStreams": TRACKS},
    {"Id": "director", "Name": "Director's cut", "Container": "mkv", "SupportsDirectPlay": True,
     "DefaultAudioStreamIndex": 1, "MediaStreams": TRACKS},
]


def media_files(folder, ffmpeg):
    subtitle = folder / "caption.srt"
    subtitle.write_text("1\n00:00:00,000 --> 00:03:40,000\nRUSTYFIN FIXTURE CAPTION\n", encoding="ascii")
    result = {}
    for edition, source in [
        ("theatrical", "color=blue:size=480x270:rate=24"),
        ("director", "smptebars=size=480x270:rate=24"),
    ]:
        file = folder / f"{edition}.mkv"
        command = [
            ffmpeg, "-nostdin", "-loglevel", "error", "-f", "lavfi", "-i", source,
            "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000",
            "-f", "lavfi", "-i", "sine=frequency=880:sample_rate=48000",
            "-i", str(subtitle), "-map", "0:v", "-map", "1:a", "-map", "2:a", "-map", "3:s",
            "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-g", "48",
            "-c:a", "aac", "-c:s", "srt", "-t", "220", "-y", str(file),
        ]
        subprocess.run(command, check=True)
        result[edition] = file.read_bytes()
    return result


class Jellyfin(http.server.ThreadingHTTPServer):
    def __init__(self, media, version, port=0):
        super().__init__(("127.0.0.1", port), JellyfinRequest)
        self.media = media
        self.version = version
        self.ticks = START_TICKS
        self.events = []
        self.requests = []
        self.session_ids = set()
        self.pairing_checks = 0
        self.lock = threading.Lock()

    def film(self):
        return {
            "Id": "film", "Type": "Movie", "Name": TITLE, "ProductionYear": 2026,
            "Overview": "A playback fixture with two editions, two audio streams and embedded captions.",
            "MediaSources": EDITIONS, "RunTimeTicks": 2_200_000_000,
            "UserData": {"PlaybackPositionTicks": self.ticks},
        }


class JellyfinRequest(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        self.route()

    def do_POST(self):
        self.route()

    def send_json(self, payload, status=200):
        data = json.dumps(payload).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def route(self):
        parsed = urlsplit(self.path)
        query = parse_qs(parsed.query)
        if not parsed.path.startswith("/jellyfin/"):
            return self.send_json({"error": "proxy prefix missing"}, 404)
        path = parsed.path.removeprefix("/jellyfin/")
        auth = self.headers.get("Authorization", "")
        size = int(self.headers.get("Content-Length", "0"))
        body = json.loads(self.rfile.read(size)) if size else {}
        if path in ("Videos/film/stream.mkv", "Videos/film/stream.mp4"):
            # Accept either spelling while the Android bridge adopts the new core revision.
            if query.get("ApiKey", query.get("api_key")) != [TOKEN] or query.get("static") != ["true"]:
                return self.send_json({"error": "original authentication missing"}, 401)
            edition = query.get("mediaSourceId", [""])[0]
            key = query.get("playSessionId", [""])[0]
            if edition not in self.server.media or key not in self.server.session_ids:
                return self.send_json({"error": "unknown session or edition"}, 404)
            with self.server.lock:
                self.server.requests.append((path, edition, key))
            media_type = "video/mp4" if path.endswith(".mp4") else "video/x-matroska"
            return self.send_media(self.server.media[edition], media_type)

        if not all(field in auth for field in ('Device="Android ', 'DeviceId="', f'Version="{self.server.version}"')):
            return self.send_json({"error": "client identity missing"}, 400)
        if path.startswith(("Users/Authenticate", "QuickConnect/")):
            if path == "QuickConnect/Initiate":
                return self.send_json({"Code": "528341", "Secret": "fixture-pairing"})
            if path == "QuickConnect/Connect":
                with self.server.lock:
                    self.server.pairing_checks += 1
                    approved = self.server.pairing_checks >= 2
                return self.send_json({"Authenticated": approved})
            if path == "Users/AuthenticateWithQuickConnect" and body.get("Secret") == "fixture-pairing":
                profile = "Quick Connect Fixture"
            elif path == "Users/AuthenticateByName" and body == {"Username": "fixture", "Pw": "fixturepass"}:
                profile = "Password Fixture"
            else:
                return self.send_json({"error": "invalid login"}, 401)
            with self.server.lock:
                self.server.requests.append((path, profile))
            return self.send_json({"AccessToken": TOKEN, "User": {"Id": "fixture-user", "Name": profile}})
        if f'Token="{TOKEN}"' not in auth:
            return self.send_json({"error": "authorization missing"}, 401)

        if path == "Items":
            movies = [{"Id": f"fill-{i}", "Name": f"Catalog item {i:02d}", "Type": "Movie"}
                      for i in range(27)]
            movies.insert(21, self.server.film())
            offset, limit = (int(query.get(key, [fallback])[0])
                             for key, fallback in (("startIndex", 0), ("limit", 36)))
            return self.send_json({"Items": movies[offset:offset + limit], "TotalRecordCount": len(movies)})
        if path == "Items/film":
            return self.send_json(self.server.film())
        if path == "MediaSegments/film":
            return self.send_json({"Items": []})
        if path == "Items/film/PlaybackInfo":
            if (body.get("EnableDirectPlay"), body.get("EnableDirectStream"), body.get("EnableTranscoding")) != (True, False, False):
                return self.send_json({"error": "request must use Direct Play"}, 400)
            session = uuid.uuid4().hex
            with self.server.lock:
                self.server.session_ids.add(session)
                self.server.requests.append((path, query.get("mediaSourceId", [""])[0], session))
            return self.send_json({"PlaySessionId": session, "MediaSources": EDITIONS})
        if path in ("Sessions/Playing", "Sessions/Playing/Progress", "Sessions/Playing/Stopped"):
            with self.server.lock:
                self.server.events.append((path, body))
                if path.endswith("Stopped"):
                    self.server.ticks = body["PositionTicks"]
            return self.send_json(None)
        return self.send_json({"error": f"unexpected fixture route {path}"}, 404)

    def send_media(self, data, media_type):
        start, end = 0, len(data) - 1
        partial = self.headers.get("Range")
        if partial:
            match = re.fullmatch(r"bytes=(\d+)-(\d*)", partial)
            assert match, partial
            start = int(match[1])
            if match[2]:
                end = min(int(match[2]), end)
            if start > end:
                self.send_response(416)
                self.send_header("Content-Range", f"bytes */{len(data)}")
                self.end_headers()
                return
        self.send_response(206 if partial else 200)
        self.send_header("Content-Type", media_type)
        self.send_header("Accept-Ranges", "bytes")
        if partial:
            self.send_header("Content-Range", f"bytes {start}-{end}/{len(data)}")
        self.send_header("Content-Length", str(end - start + 1))
        self.end_headers()
        with contextlib.suppress(BrokenPipeError, ConnectionResetError):
            self.wfile.write(data[start:end + 1])


class Phone:
    def __init__(self, adb, serial):
        self.adb = [adb] + (["-s", serial] if serial else [])

    def run(self, *args):
        return subprocess.check_output([*self.adb, *args], timeout=30)

    def shell(self, *args):
        return self.run("shell", *args).decode(errors="replace").strip()

    def ui(self):
        output = self.run("exec-out", "uiautomator", "dump", "/dev/tty")
        start = output.find(b"<?xml")
        end = output.find(b"</hierarchy>")
        if start < 0 or end < 0:
            return []
        return list(XML.fromstring(output[start:end + 12]).iter("node"))

    def wait(self, label, *, contains=False, timeout=30):
        until = time.monotonic() + timeout
        nodes = []
        while time.monotonic() < until:
            nodes = self.ui()
            for node in nodes:
                text = node.attrib.get("text", "")
                if label == "Pause" and text == "Got it":
                    self.tap(node)
                    break
                description = node.attrib.get("content-desc", "")
                if any((contains and label in value) or value == label for value in (text, description)):
                    return node
        visible = [n.attrib.get("text") for n in nodes if n.attrib.get("text")]
        raise AssertionError(f"Missing {label!r}. Visible text: {visible}")

    def tap(self, node):
        x1, y1, x2, y2 = map(int, re.findall(r"\d+", node.attrib["bounds"]))
        self.shell("input", "tap", str((x1 + x2) // 2), str((y1 + y2) // 2))

    def click(self, label, **kwargs):
        self.tap(self.wait(label, **kwargs))

    def type(self, label, value):
        self.click(label)
        self.shell("input", "text", value)

    def open(self):
        self.shell("am", "start", "-n", f"{PACKAGE}/org.rustyfin.app.MainActivity")

    def version(self):
        return re.search(r"(?m)^\s*versionName=(\S+)", self.shell("dumpsys", "package", PACKAGE))[1]

    def screen(self):
        return Image.open(io.BytesIO(self.run("exec-out", "screencap", "-p"))).convert("RGB")

    def video_layers(self):
        layers = self.shell("dumpsys", "SurfaceFlinger", "--list")
        return {line for line in layers.splitlines() if "SurfaceView" in line and PACKAGE in line}

    def position(self):
        for node in self.ui():
            text = node.attrib.get("text", "")
            if re.fullmatch(r"\d+:\d{2}", text):
                minute, second = map(int, text.split(":"))
                return minute * 60 + second
        return -1

    def video_sample(self, path):
        until = time.monotonic() + 12
        while True:
            image = self.screen()
            w, h = image.size
            pixels = [image.getpixel((int(w * x), h // 2)) for x in (0.25, 0.35, 0.45, 0.55, 0.65, 0.75)]
            if w > h and len(set(pixels)) >= 4 and sum(max(p) - min(p) > 65 for p in pixels) >= 4:
                image.save(path)
                return
            if time.monotonic() >= until:
                image.save(path)
                raise AssertionError(f"Decoder output did not reach the surface: {pixels}")
            time.sleep(0.3)


def wait_for(condition, message, timeout=25):
    end = time.monotonic() + timeout
    while not condition():
        if time.monotonic() > end:
            raise AssertionError(message)
        time.sleep(0.3)


def exercise(phone, fixture, images, method):
    phone.open()
    phone.type("Server address", f"http://127.0.0.1:{fixture.server_port}/jellyfin")
    if method == "quick":
        phone.click("Quick Connect")
        phone.wait("528341")
    else:
        phone.type("Username", "fixture")
        phone.type("Password", "fixturepass")
        phone.shell("input", "keyevent", "4")
        phone.click("Sign in")
    phone.click("Movies")
    phone.wait("28 titles")
    pid = phone.shell("pidof", PACKAGE)
    saved = phone.run("exec-out", "run-as", PACKAGE, "cat", "no_backup/jellyfin-account")
    assert saved[0] == 1 and TOKEN.encode() not in saved
    phone.shell("am", "force-stop", PACKAGE)
    phone.open()
    phone.click("Movies")
    phone.wait("28 titles")
    assert phone.shell("pidof", PACKAGE) != pid
    with fixture.lock:
        assert sum(r[0].startswith("Users/Authenticate") for r in fixture.requests) == 1
    print(f"{method} sign-in and Keystore restore after process restart", flush=True)

    w, h = phone.screen().size
    for _ in range(3):
        if any(n.attrib.get("text") == TITLE for n in phone.ui()):
            break
        phone.shell("input", "swipe", str(w // 2), str(h * 4 // 5), str(w // 2), str(h // 3), "470")
    assert not any(n.attrib.get("text") == "Catalog item 00" for n in phone.ui())
    first_card = next(n.attrib["text"] for n in phone.ui()
                      if n.attrib.get("text", "").startswith("Catalog item "))
    phone.click(TITLE)
    phone.wait("Resume at 0:12")
    phone.click("Edition")
    phone.click("Director's cut")
    phone.click("Audio")
    phone.click("Commentary")
    phone.click("Subtitles")
    phone.click("English captions")
    phone.click("Resume at 0:12")
    phone.wait("Pause")
    wait_for(lambda: any(path.endswith("/Progress") for path, _ in fixture.events), "No progress report")
    phone.video_sample(images / "first-playback.png")
    print("Director's cut color bars presented by libmpv", flush=True)

    phone.click("Pause")
    phone.wait("Play")
    layers = phone.video_layers()
    assert layers, "No native video surface was present"
    phone.shell("input", "keyevent", "3")
    wait_for(lambda: any(body.get("IsPaused") for _, body in fixture.events), "No background pause report")
    phone.open()
    phone.wait("Play")
    original_mode = phone.shell("cmd", "uimode", "night").split()[-1]
    try:
        phone.shell("cmd", "uimode", "night", "no" if original_mode == "yes" else "yes")
        wait_for(lambda: bool(phone.video_layers() - layers), "The native video surface was not recreated")
        phone.wait("Play")
        phone.video_sample(images / "recreated-surface.png")
    finally:
        phone.shell("cmd", "uimode", "night", original_mode)
    phone.wait("Play")
    assert sum(path == "Sessions/Playing" for path, _ in fixture.events) == 1
    position = phone.position()
    assert position >= 0
    phone.click("Forward 10 seconds")
    wait_for(lambda: phone.position() >= position + 9, "The seek did not advance the paused frame")
    phone.shell("input", "keyevent", "4")
    wait_for(lambda: sum(path.endswith("/Stopped") for path, _ in fixture.events) == 1, "No stop report")
    phone.wait("28 titles")
    phone.wait(TITLE)
    returned_card = next(n.attrib["text"] for n in phone.ui()
                         if n.attrib.get("text", "").startswith("Catalog item "))
    assert returned_card == first_card, (first_card, returned_card)
    stopped = fixture.ticks
    assert stopped > START_TICKS + 80_000_000, stopped
    phone.click(TITLE)
    stamp = stopped // 10_000_000
    phone.wait(f"Resume at {stamp // 60}:{stamp % 60:02d}")
    print("Back restored the scrolled grid and Details showed the updated resume point", flush=True)
    phone.click(f"Resume at {stamp // 60}:{stamp % 60:02d}")
    phone.wait("Pause")
    wait_for(lambda: sum(path == "Sessions/Playing" for path, _ in fixture.events) == 2, "No second start")
    second_start = [body for path, body in fixture.events if path == "Sessions/Playing"][-1]
    assert abs(second_start["PositionTicks"] - stopped) <= 30_000_000, second_start
    phone.shell("input", "keyevent", "4")
    wait_for(lambda: sum(path.endswith("/Stopped") for path, _ in fixture.events) == 2, "No second stop")
    starts = [body for path, body in fixture.events if path == "Sessions/Playing"]
    assert abs(starts[0]["PositionTicks"] - START_TICKS) <= 30_000_000, starts
    assert all(body["MediaSourceId"] == "director" for body in starts)
    assert starts[0]["PlaySessionId"] != starts[1]["PlaySessionId"]
    prepared = [row[2] for row in fixture.requests if row[0] == "Items/film/PlaybackInfo"]
    assert prepared == [body["PlaySessionId"] for body in starts]
    for start in starts:
        session = start["PlaySessionId"]
        reports = [(kind, body) for kind, body in fixture.events if body["PlaySessionId"] == session]
        assert reports[0][0] == "Sessions/Playing" and reports[-1][0].endswith("/Stopped")
        assert all(row["ItemId"] == "film" and row["PlayMethod"] == "DirectPlay" for _, row in reports)
        assert any(r[0] == "Videos/film/stream.mkv" and r[2] == session for r in fixture.requests)
    print(f"Two independently reported Direct Play sessions. Reopened at {stamp}s.", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--adb", default="adb")
    parser.add_argument("--serial")
    parser.add_argument("--apk", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--ffmpeg", default="ffmpeg")
    parser.add_argument("--method", choices=["password", "quick"], default="password")
    parser.add_argument("--reset-fixture-app", action="store_true",
                        help="Clear existing RustyFin app data on this disposable test device")
    args = parser.parse_args()
    phone = Phone(args.adb, args.serial)
    installed = f"package:{PACKAGE}" in phone.shell("pm", "list", "packages", PACKAGE).splitlines()
    if installed and not args.reset_fixture_app:
        parser.error("RustyFin is already installed. Use a fresh test emulator or specify --reset-fixture-app.")
    print({key: phone.shell("getprop", key) for key in
           ("ro.product.model", "ro.build.version.sdk", "ro.product.cpu.abi")}, flush=True)
    args.output.mkdir(parents=True, exist_ok=True)
    phone.run("install", "-r", os.fspath(args.apk))
    if args.reset_fixture_app:
        phone.shell("pm", "clear", PACKAGE)
    with tempfile.TemporaryDirectory() as folder, Jellyfin(media_files(Path(folder), args.ffmpeg), phone.version()) as fixture:
        port = str(fixture.server_port)
        phone.run("reverse", f"tcp:{port}", f"tcp:{port}")
        worker = threading.Thread(target=fixture.serve_forever, daemon=True)
        worker.start()
        try:
            exercise(phone, fixture, args.output, args.method)
        finally:
            phone.screen().save(args.output / "last-screen.png")
            (args.output / "fixture-events.json").write_text(
                json.dumps({"reports": fixture.events, "requests": fixture.requests}, indent=2), encoding="utf-8")
            phone.run("reverse", "--remove", f"tcp:{port}")
            fixture.shutdown()
            worker.join()


if __name__ == "__main__":
    main()
