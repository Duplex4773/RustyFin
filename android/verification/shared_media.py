"""Exercise the Cast chooser, Details themes and distinct download renditions on Android."""

import argparse
import json
import re
import subprocess
from pathlib import Path
from threading import Thread
from urllib.parse import parse_qs, urlsplit

import phone_flow as flow


PORT = 48142
DIRECTOR = "director"


def encode(ffmpeg, folder, name, inputs, args):
    path = folder / name
    subprocess.run([ffmpeg, "-nostdin", "-loglevel", "error", "-y", *inputs, *args, str(path)], check=True)
    return path.read_bytes()


class Fixture(flow.Jellyfin):
    def __init__(self, version, folder, ffmpeg):
        movie = encode(ffmpeg, folder, "original.mkv", ["-f", "lavfi", "-i", "smptebars=size=640x360:rate=24"],
                       ["-t", "100", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"])
        converted = encode(ffmpeg, folder, "720p.mp4", ["-f", "lavfi", "-i", "smptebars=size=1280x720:rate=24"],
                           ["-t", "100", "-c:v", "libx265", "-preset", "ultrafast", "-x265-params", "pools=2:log-level=error",
                            "-pix_fmt", "yuv420p", "-tag:v", "hvc1"])
        super().__init__({DIRECTOR: movie, "theatrical": movie}, version, PORT)
        self.RequestHandlerClass = FixtureRequest
        flow.EDITIONS = [{"Id": source, "Name": name, "Container": "mkv", "SupportsDirectPlay": True,
                          "Size": len(movie), "RunTimeTicks": 1_000_000_000,
                          "MediaStreams": [{"Index": 0, "Type": "Video", "Codec": "h264", "Width": 640, "Height": 360}]}
                         for source, name in [("theatrical", "Theatrical"), (DIRECTOR, "Director's cut")]]
        self.original = movie
        self.converted = converted
        self.theme_requests = []
        self.deliveries = []
        self.themes = {
            "song": encode(ffmpeg, folder, "theme.mp3", ["-f", "lavfi", "-i", "sine=frequency=246:sample_rate=48000"],
                           ["-t", "15", "-af", "volume=0.05", "-c:a", "libmp3lame"]),
            "backdrop": encode(ffmpeg, folder, "backdrop.mkv", ["-f", "lavfi", "-i", "color=c=0x006d35:size=480x270:rate=24"],
                               ["-t", "15", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"]),
        }

    def film(self):
        return {"Id": "film", "Type": "Movie", "Name": flow.TITLE, "MediaSources": flow.EDITIONS,
                "RunTimeTicks": 1_000_000_000, "CanDownload": True, "UserData": {"PlaybackPositionTicks": self.ticks}}


class FixtureRequest(flow.JellyfinRequest):
    def send_json(self, payload, status=200):
        if self.path.split("?", 1)[0] == "/jellyfin/Items" and status == 200:
            payload = {"Items": [self.server.film()], "TotalRecordCount": 1}
        super().send_json(payload, status)

    def route(self):
        parsed = urlsplit(self.path)
        path = parsed.path.removeprefix("/jellyfin/")
        query = parse_qs(parsed.query)
        if path == "Items/film/ThemeMedia":
            if not self.authorized():
                return self.send_json(None, 401)
            assert query.get("inheritFromParent") == ["false"]
            self.server.theme_requests.append("discovery")
            return self.send_json({"ThemeSongsResult": {"Items": [{"Id": "song", "Type": "Audio", "Name": "Theme song"}]},
                                   "ThemeVideosResult": {"Items": [{"Id": "backdrop", "Type": "Video", "Name": "Backdrop"}]}})
        match = re.fullmatch(r"Items/(song|backdrop)/PlaybackInfo", path)
        if match:
            if not self.authorized():
                return self.send_json(None, 401)
            self.rfile.read(int(self.headers.get("Content-Length", "0")))
            song = match[1] == "song"
            return self.send_json({"PlaySessionId": match[1], "MediaSources": [{"Id": match[1],
                "Container": "mp3" if song else "mkv", "RunTimeTicks": 150_000_000, "SupportsDirectPlay": True,
                "MediaStreams": [{"Type": "Audio" if song else "Video", "Index": 0, "Codec": "mp3" if song else "h264"}]}]})
        if path in ("Audio/song/stream.mp3", "Videos/backdrop/stream.mkv"):
            if query.get("ApiKey", query.get("api_key")) != [flow.TOKEN]:
                return self.send_json(None, 401)
            theme = "song" if path.startswith("Audio") else "backdrop"
            self.server.theme_requests.append(theme)
            return self.send_media(self.server.themes[theme], "audio/mpeg" if theme == "song" else "video/x-matroska")
        if path == f"Items/{DIRECTOR}/Download" or (path == "Videos/film/stream.mp4" and query.get("static") == ["false"]):
            if not self.authorized():
                return self.send_json(None, 401)
            if path.startswith("Items/"):
                self.server.deliveries.append("original")
                return self.send_media(self.server.original, "video/x-matroska")
            assert query.get("maxHeight") == ["720"] and query.get("videoCodec") == ["hevc"]
            assert query.get("mediaSourceId") == [DIRECTOR]
            self.server.deliveries.append("720p")
            return self.send_media(self.server.converted, "video/mp4")
        if path == "Items/film/UserData":
            if not self.authorized():
                return self.send_json(None, 401)
            data = json.loads(self.rfile.read(int(self.headers.get("Content-Length", "0"))))
            self.server.ticks = data.get("PlaybackPositionTicks", self.server.ticks)
            return self.send_json(data)
        return super().route()

    def authorized(self):
        return f'Token="{flow.TOKEN}"' in self.headers.get("Authorization", "")


def labels(phone):
    return {value for node in phone.ui() for field in ("text", "content-desc") if (value := node.get(field, ""))}


def bounds(node):
    return tuple(map(int, re.findall(r"\d+", node.attrib["bounds"])))


def toggle(phone, label):
    text = phone.wait(label)
    x1, y1, x2, y2 = bounds(text)
    candidates = []
    for node in phone.ui():
        if node.get("checkable") == "true":
            left, top, right, bottom = bounds(node)
            if left <= x1 and top <= y1 and right >= x2 and bottom >= y2:
                candidates.append(node)
    assert len(candidates) == 1, f"Could not identify the {label} switch state"
    if candidates[0].get("checked") != "true":
        phone.tap(text)


def details(phone, fixture, output, visit):
    phone.click(flow.TITLE)
    flow.wait_for(lambda: fixture.theme_requests.count("discovery") >= visit, "Details did not fetch its theme media")
    flow.wait_for(phone.video_layers, "Details did not create a video surface")
    flow.wait_for(lambda: all(fixture.theme_requests.count(kind) >= visit for kind in ("song", "backdrop")),
                  "Both independent theme streams did not arrive")

    def backdrop_frame():
        image = phone.screen()
        width, height = image.size
        sample = image.getpixel((width // 2, height // 4))
        if sample[1] > 75 and sample[1] > 1.5 * max(sample[0], sample[2]):
            image.save(output / f"theme-backdrop-{visit}.png")
            return True
        return False

    flow.wait_for(backdrop_frame, "Theme video did not produce its decoded green frame")


def exercise(phone, fixture, output):
    phone.shell("am", "force-stop", flow.PACKAGE)
    phone.open()
    flow.wait_for(lambda: bool(labels(phone) & {"Connect to Jellyfin", "Library · Password Fixture"}), "App did not open")
    if "Connect to Jellyfin" in labels(phone):
        phone.type("Server address", f"http://127.0.0.1:{PORT}/jellyfin")
        phone.type("Username", "fixture")
        phone.type("Password", "fixturepass")
        phone.shell("input", "keyevent", "4")
        phone.click("Sign in")
    phone.wait("Library · Password Fixture")
    phone.click("Cast", contains=True)
    flow.wait_for(lambda: any("Cast to" in label or "Searching for" in label or "No devices" in label
                              for label in labels(phone)), "The Android Cast route chooser did not open")
    phone.screen().save(output / "cast-route-chooser.png")
    phone.shell("input", "keyevent", "4")
    phone.wait("Library · Password Fixture")
    print("Android Cast discovery dialog opened", flush=True)

    phone.click("Settings")
    phone.click("Video playback")
    toggle(phone, "Play theme songs")
    toggle(phone, "Show theme backdrops")
    phone.shell("input", "keyevent", "4")
    phone.wait("Video playback")
    phone.shell("input", "keyevent", "4")
    phone.click("Movies")
    details(phone, fixture, output, 1)
    assert not fixture.events
    phone.click("Edition")
    phone.click("Director's cut")
    phone.click("Resume at", contains=True)
    phone.wait("Pause")
    phone.video_sample(output / "local-direct-play.png")
    phone.click("Back")
    flow.wait_for(lambda: any(route.endswith("Stopped") for route, _ in fixture.events), "Local playback did not stop")
    assert all(event["ItemId"] == "film" for _, event in fixture.events)
    assert sum(route == "Sessions/Playing" for route, _ in fixture.events) == 1
    details(phone, fixture, output, 2)
    print("Local playback, resume and Details theme restart passed", flush=True)

    for label, delivery in [("720p", "720p"), ("Original", "original")]:
        phone.click("Save offline")
        phone.wait("Download quality")
        choice = phone.wait(f"{label} · About", contains=True)
        phone.screen().save(output / f"quality-{delivery}.png")
        phone.tap(choice)
        flow.wait_for(lambda: delivery in fixture.deliveries, f"No {delivery} transfer for the chosen edition")
        phone.wait("Resume offline at", contains=True)
        if delivery == "720p":
            phone.click("‹ Back")
            phone.wait("Library · Password Fixture")
            phone.click(flow.TITLE)
    both = lambda: len([node for node in phone.ui() if node.get("text", "").startswith("Resume offline at")]) == 2
    flow.wait_for(both, "Original and optimized renditions were not independently ready")
    phone.screen().save(output / "distinct-download-renditions.png")
    assert {"720p", "Original"}.issubset(labels(phone))
    rows = phone.ui()
    quality = next(node for node in rows if node.get("text") == "720p")

    def vertical_pos(node):
        _, top, _, bottom = bounds(node)
        return (top + bottom) / 2

    play = min((node for node in rows if node.get("text", "").startswith("Resume offline at")),
               key=lambda node: abs(vertical_pos(node) - vertical_pos(quality)))
    phone.tap(play)
    phone.wait("Pause")
    phone.video_sample(output / "optimized-offline-playback.png")
    phone.click("Back")
    phone.wait("Downloads")
    flow.wait_for(both, "Both renditions did not show the shared offline checkpoint")
    checkpoints = [node.get("text") for node in phone.ui() if node.get("text", "").startswith("Resume offline at")]
    assert len(set(checkpoints)) == 1
    pid = phone.shell("pidof", flow.PACKAGE)
    assert pid.isdecimal()
    assert flow.TOKEN.encode() not in phone.run("logcat", "-d", f"--pid={pid}")
    return {"chooser": "opened", "physical_cast": False, "theme_requests": fixture.theme_requests,
            "download_deliveries": fixture.deliveries, "shared_offline_resume": checkpoints[0]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--adb", default="adb")
    parser.add_argument("--serial", required=True)
    parser.add_argument("--package", default=flow.PACKAGE)
    parser.add_argument("--ffmpeg", default="ffmpeg")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    flow.PACKAGE = args.package
    args.output.mkdir(parents=True, exist_ok=True)
    phone = flow.Phone(args.adb, args.serial)
    port = f"tcp:{PORT}"
    assert port not in phone.run("reverse", "--list").decode().split()
    with Fixture(phone.version(), args.output, args.ffmpeg) as fixture:
        phone.run("reverse", port, port)
        worker = Thread(target=fixture.serve_forever, daemon=True)
        worker.start()
        try:
            result = exercise(phone, fixture, args.output)
            (args.output / "result.json").write_text(json.dumps(result, indent=2) + "\n", encoding="utf-8")
            print(json.dumps(result), flush=True)
        finally:
            phone.run("reverse", "--remove", port)
            fixture.shutdown()
            worker.join()


if __name__ == "__main__":
    main()
