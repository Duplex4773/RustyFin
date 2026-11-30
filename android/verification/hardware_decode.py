"""Verify the active libmpv decoder for a color-bar MKV before and after Surface recreation."""

import argparse
from pathlib import Path
from threading import Thread

import phone_flow as flow
from dolby_vision_probe import open_title
from shared_playback import panel_row, recreate_surface


class Fixture(flow.Jellyfin):
    def __init__(self, args, version):
        super().__init__({"decoder": args.media.read_bytes()}, version, args.port)
        self.ticks = 0
        self.title = f"Android {args.codec} decoder fixture"
        self.runtime = round(args.seconds * 10_000_000)
        flow.EDITIONS = [{
            "Id": "decoder", "Name": args.codec, "Container": "mkv",
            "RunTimeTicks": self.runtime, "SupportsDirectPlay": True,
            "MediaStreams": [{"Type": "Video", "Codec": args.codec, "Index": 0,
                              "VideoRangeType": "SDR"}],
        }]

    def film(self):
        return {"Id": "film", "Name": self.title, "Type": "Movie", "MediaSources": flow.EDITIONS,
                "RunTimeTicks": self.runtime, "UserData": {"PlaybackPositionTicks": self.ticks}}


def check_decoder(phone, expected, path):
    phone.click("Settings")
    panel_row(phone, "Quality")
    phone.wait("Video decoder")
    actual = next(node.get("text") for node in phone.ui()
                  if node.get("text") in ("MediaCodec", "MediaCodec (copy-back)", "Software"))
    phone.screen().save(path)
    assert actual in expected, f"Expected {expected}, got {actual}"
    phone.shell("input", "keyevent", "4")
    phone.wait("Playback Settings")
    phone.shell("input", "keyevent", "4")
    phone.wait("Play")
    return actual


def exercise(phone, fixture, args):
    expected = ("Software",) if args.software else ("MediaCodec", "MediaCodec (copy-back)")
    open_title(phone, args.port, fixture.title)
    phone.click("Play")
    phone.video_sample(args.output / "playing.png")
    phone.click("Pause")
    phone.wait("Play")
    before = phone.position()
    assert before >= 0
    first = check_decoder(phone, expected, args.output / "decoder.png")
    with recreate_surface(phone):
        phone.wait("Play")
        phone.video_sample(args.output / "recreated.png")
        second = check_decoder(phone, expected, args.output / "decoder-recreated.png")
        assert abs(phone.position() - before) <= 1, "The paused playhead moved during Surface recreation"
        recreated = phone.video_layers()
    flow.wait_for(lambda: bool(phone.video_layers() - recreated), "Restoring the theme did not replace the Surface")
    phone.wait("Play")
    phone.video_sample(args.output / "theme-restored.png")
    phone.click("Back")
    flow.wait_for(lambda: any(route.endswith("Stopped") for route, _ in fixture.events), "No Stopped report")
    assert sum(route == "Sessions/Playing" for route, _ in fixture.events) == 1
    assert sum(route.endswith("Stopped") for route, _ in fixture.events) == 1
    assert len({body["PlaySessionId"] for _, body in fixture.events}) == 1
    assert all(body["PlayMethod"] == "DirectPlay" for _, body in fixture.events)
    print(f"{args.codec} decoded via {first}, then {second}. One Direct Play session across Surface recreation.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--adb", default="adb")
    parser.add_argument("--serial", required=True)
    parser.add_argument("--package", default=flow.PACKAGE)
    parser.add_argument("--media", type=Path, required=True)
    parser.add_argument("--codec", required=True, help="Jellyfin codec name, e.g. h264 or ffv1")
    parser.add_argument("--seconds", required=True, type=float)
    parser.add_argument("--software", action="store_true", help="Expect software decoding")
    parser.add_argument("--port", type=int, default=48113)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    flow.PACKAGE = args.package
    args.output.mkdir(parents=True, exist_ok=True)
    phone = flow.Phone(args.adb, args.serial)
    port = f"tcp:{args.port}"
    if port in phone.run("reverse", "--list").decode().split():
        raise RuntimeError(f"ADB reverse port {args.port} is already in use")
    with Fixture(args, phone.version()) as fixture:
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
