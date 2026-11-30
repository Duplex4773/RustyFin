"""Exercise Direct Play with a local Dolby Vision Profile 5 MP4 fixture."""

import argparse
import json
from pathlib import Path
from threading import Thread

from PIL import ImageStat
import phone_flow as flow
from destinations import tap_desc
from shared_playback import recreate_surface

TITLE = "Dolby Vision Profile 5 fixture"


class Fixture(flow.Jellyfin):
    def __init__(self, media, version, port, seconds):
        super().__init__({"profile5": media}, version, port)
        self.ticks = 0
        self.runtime = round(seconds * 10_000_000)
        flow.EDITIONS = [{
            "Id": "profile5", "Name": "Profile 5", "Container": "mp4",
            "RunTimeTicks": self.runtime, "SupportsDirectPlay": True,
            "MediaStreams": [{
                "Type": "Video", "Codec": "hevc", "Index": 0, "BitDepth": 10,
                "VideoRangeType": "DOVI", "DvProfile": 5,
                "DvBlSignalCompatibilityId": 0, "RpuPresentFlag": 1,
            }],
        }]

    def film(self):
        return {
            "Id": "film", "Name": TITLE, "Type": "Movie", "MediaSources": flow.EDITIONS,
            "RunTimeTicks": self.runtime, "UserData": {"PlaybackPositionTicks": self.ticks},
        }


def open_title(phone, port, name=TITLE):
    phone.shell("am", "force-stop", flow.PACKAGE)
    phone.open()

    def login_or_library():
        return any(label == "Connect to Jellyfin" or label.startswith("Library ·")
                   for label in (node.get("text", "") for node in phone.ui()))

    flow.wait_for(login_or_library, "RustyFin did not open to sign-in or its library")
    needs_login = not any(node.get("text", "").startswith("Library ·") for node in phone.ui())
    if not needs_login:
        phone.click("Library ·", contains=True)
        if any(node.get("text") == "Browse Password Fixture" for node in phone.ui()):
            phone.click("Browse Password Fixture")
        else:
            phone.click("Add account")
            needs_login = True
    if needs_login:
        phone.wait("Connect to Jellyfin")
        phone.type("Server address", f"http://127.0.0.1:{port}/jellyfin")
        phone.type("Username", "fixture")
        phone.type("Password", "fixturepass")
        phone.shell("input", "keyevent", "4")
        phone.click("Sign in")
    phone.wait("Library · Password Fixture")
    phone.click("Movies")
    phone.wait("28 titles")
    w, h = phone.screen().size
    for _ in range(5):
        title = next((node for node in phone.ui() if node.get("text") == name), None)
        if title is not None:
            phone.tap(title)
            return
        phone.shell("input", "swipe", str(w // 2), str(4 * h // 5), str(w // 2), str(h // 3), "430")
    raise AssertionError("Fixture movie was missing")


def decoded_picture(phone):
    frame = phone.screen()
    w, h = frame.size
    picture = frame.crop((w // 3, h // 4, 2 * w // 3, 2 * h // 3))
    stats = ImageStat.Stat(picture)
    return frame, stats, w > h and max(stats.mean) > 25 and max(stats.stddev) > 8


def capture_picture(phone, path):
    phone.click("Hide controls")
    stats = None

    def frame_ready():
        nonlocal stats
        frame, stats, visible = decoded_picture(phone)
        frame.save(path)
        return visible

    flow.wait_for(frame_ready, "The video Surface did not show a decoded Profile 5 frame", timeout=12)
    tap_desc(phone, "Show controls")
    return {"mean_rgb": stats.mean, "rgb_stddev": stats.stddev}


def exercise(phone, fixture, args):
    open_title(phone, args.port)
    if args.native:
        phone.wait("Native MediaCodec")
        switch = next(node for node in phone.ui() if node.get("checkable") == "true")
        if switch.get("checked") == "false":
            phone.tap(switch)
        flow.wait_for(lambda: any(node.get("checkable") == "true" and node.get("checked") == "true"
                                  for node in phone.ui()), "Native MediaCodec was not selected")
    phone.click("Play")
    if not args.baseline:
        phone.wait("Dolby Vision → SDR")
    flow.wait_for(lambda: decoded_picture(phone)[2], "The player did not draw an initial Profile 5 frame", timeout=12)

    def pause_when_ready():
        button = next((node for node in phone.ui()
                       if "Pause" in (node.get("text"), node.get("content-desc"))
                       and node.get("enabled") == "true"), None)
        if button is None:
            return False
        phone.tap(button)
        return True

    flow.wait_for(pause_when_ready, "The player's Pause button did not become available")
    phone.wait("Play")
    if not args.baseline:
        phone.wait("Dolby Vision → SDR")
    result = {"first_frame": capture_picture(phone, args.output / "profile5.png")}
    if not args.baseline:
        with recreate_surface(phone):
            phone.wait("Play")
            phone.wait("Dolby Vision → SDR")
            result["after_recreation"] = capture_picture(phone, args.output / "profile5-recreated.png")
            recreated_layers = phone.video_layers()
        flow.wait_for(lambda: bool(phone.video_layers() - recreated_layers),
                      "Restoring the theme did not replace the Surface")
        phone.wait("Play")
        phone.wait("Dolby Vision → SDR")
        phone.click("Back")
    else:
        phone.shell("input", "keyevent", "4")
    flow.wait_for(lambda: any(route.endswith("Stopped") for route, _ in fixture.events),
                  "Profile 5 playback did not report Stopped")
    assert sum(route == "Sessions/Playing" for route, _ in fixture.events) == 1
    assert sum(route.endswith("Stopped") for route, _ in fixture.events) == 1
    assert all(body["PlayMethod"] == "DirectPlay" for _, body in fixture.events)
    (args.output / "profile5.json").write_text(json.dumps(result, indent=2), encoding="utf-8")
    print(json.dumps(result), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--adb", default="adb")
    parser.add_argument("--serial", required=True)
    parser.add_argument("--media", type=Path, required=True)
    parser.add_argument("--seconds", type=float, required=True, help="Runtime of the supplied Profile 5 sample")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--port", type=int, default=48113)
    parser.add_argument("--prototype", action="store_true")
    parser.add_argument("--native", action="store_true", help="Request the prototype's native output before Play")
    parser.add_argument("--baseline", action="store_true", help="Capture a pre-fix APK for color comparison")
    args = parser.parse_args()
    if args.native and not args.prototype:
        parser.error("--native requires --prototype")
    if args.prototype:
        flow.PACKAGE = "org.rustyfin.app.hdr"
    args.output.mkdir(parents=True, exist_ok=True)
    phone = flow.Phone(args.adb, args.serial)
    port = f"tcp:{args.port}"
    if port in phone.run("reverse", "--list").decode().split():
        raise RuntimeError(f"ADB reverse port {args.port} is already in use")
    with Fixture(args.media.read_bytes(), phone.version(), args.port, args.seconds) as fixture:
        phone.run("reverse", port, port)
        worker = Thread(target=fixture.serve_forever, daemon=True)
        worker.start()
        try:
            exercise(phone, fixture, args)
        finally:
            phone.run("reverse", "--remove", port)
            fixture.shutdown()
            worker.join()


if __name__ == "__main__":
    main()
