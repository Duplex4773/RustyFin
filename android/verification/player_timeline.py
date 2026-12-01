"""Exercise seeking and chapter navigation against the pinned Jellyfin fixture."""

import argparse
from contextlib import closing
from http.client import HTTPConnection
import json
from pathlib import Path
import re
from subprocess import DEVNULL, Popen
from threading import Thread
from time import sleep

from phone_flow import PACKAGE, Phone, wait_for
import shared_playback as shared


TICKS_PER_SECOND = 10_000_000


class TimelineRoute(shared.FixtureRoute):
    def do_GET(self):
        if self.path.split("?", 1)[0] != "/west/Items/episode-1":
            return super().do_GET()
        with closing(HTTPConnection("127.0.0.1", self.server.backend, timeout=5)) as upstream:
            upstream.request("GET", self.path, headers={"Authorization": self.headers["Authorization"]})
            response = upstream.getresponse()
            status, content = response.status, response.read()
        if status == 200:
            item = json.loads(content)
            item["Chapters"] = [
                {"Name": name, "StartPositionTicks": seconds * TICKS_PER_SECOND}
                for name, seconds in (("Opening", 0), ("Second act", 40), ("Finale", 80))
            ]
            if self.server.resume_ticks is not None:
                item["UserData"]["PlaybackPositionTicks"] = self.server.resume_ticks
            content = json.dumps(item).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(content)))
        self.end_headers()
        self.wfile.write(content)


def bounds(node):
    return tuple(map(int, re.findall(r"\d+", node.attrib["bounds"])))


def player_position(phone):
    playback = phone.shell("dumpsys", "media_session")
    state = re.search(
        rf"(?ms)^[ \t]+package={re.escape(PACKAGE)}\r?\n(?:(?!^[ \t]+package=).)*?"
        r"state=PlaybackState \{state=(?:\w+\()?[23]\)?, position=(\d+)", playback,
    )
    return int(state[1]) / 1000 if state else -1


def at_position(phone, seconds):
    wait_for(lambda: abs(player_position(phone) - seconds) <= 1.1, f"Playback did not seek to {seconds}s")


def test_scrub(phone, images):
    slider = phone.wait("Playback position")
    assert slider.get("class") == "android.widget.SeekBar"
    left, top, right, bottom = bounds(slider)
    dpi = int(phone.shell("wm", "density").splitlines()[-1].split()[-1])
    assert bottom - top >= round(48 * dpi / 160) - 1
    inset = round(9 * dpi / 160)
    rail = right - left - 2 * inset
    y = (top + bottom) // 2
    start_x = left + inset + round(rail * 25 / 120)
    end_x = left + inset + round(rail * 85 / 120)
    phone.shell("input", "tap", str(start_x), str(y))
    at_position(phone, 25)
    shared.assert_decoded(phone, images / "timeline.png")
    with Popen([*phone.adb, "shell", "input", "swipe", str(start_x), str(y), str(end_x), str(y), "3500"],
               stdout=DEVNULL) as gesture:
        sleep(1.65)
        assert gesture.poll() is None, "The drag ended before the preview could be tested"
        assert abs(player_position(phone) - 25) <= 1.1, "Playback moved before the finger lifted"
        phone.screen().save(images / "scrubbing.png")
        assert gesture.wait(timeout=8) == 0
    at_position(phone, 85)
    phone.wait("Play")
    print("Tap and drag committed the intended paused seek. The renderer stayed put during the preview.", flush=True)


def test_shortcuts(phone, images):
    phone.click("Chapters")
    phone.wait("Finale")
    phone.screen().save(images / "chapter-list.png")
    phone.click("Second act")
    at_position(phone, 40)
    left, top, right, bottom = bounds(phone.wait("Forward 10 seconds"))
    tap = f"input tap {(left + right) // 2} {(top + bottom) // 2}"
    phone.shell(f"{tap} && {tap}")
    at_position(phone, 60)
    for _ in range(10):
        phone.shell("input", "keyevent", "KEYCODE_TAB")
        if any(node.get("focused") == "true" and node.get("content-desc") == "Playback position"
               for node in phone.ui()):
            break
    else:
        raise AssertionError("The playback timeline did not receive keyboard focus")
    phone.shell("input", "keyevent", "KEYCODE_DPAD_RIGHT")
    at_position(phone, 70)
    phone.shell("input", "keyevent", "KEYCODE_DPAD_LEFT")
    at_position(phone, 60)
    print("Chapter jump, repeated skip taps, and D-pad seeking passed.", flush=True)


def exercise(phone, fixture, images):
    start = len(fixture.reports())
    shared.open_episode(phone)
    phone.click("Play from beginning")
    phone.click("Pause")
    phone.wait("Play")
    test_scrub(phone, images)
    test_shortcuts(phone, images)
    with shared.recreate_surface(phone):
        phone.wait("Play")
        at_position(phone, 60)
        shared.assert_decoded(phone, images / "recreated.png")
        recreated = phone.video_layers()
    wait_for(lambda: bool(phone.video_layers() - recreated), "Restoring the theme did not replace the Surface")
    phone.wait("Play")
    phone.click("Back")
    phone.wait("Library · west")
    first = [(shared.START, "episode-1"), (shared.STOP, "episode-1")]
    wait_for(lambda: shared.reports_since(fixture, start) == first, "The first playback produced unexpected reports")
    fixture.resume_ticks = fixture.reports()[-1][2]["PositionTicks"]
    resume = fixture.resume_ticks // TICKS_PER_SECOND
    assert 59 <= resume <= 61
    phone.wait("Fixture series")
    shared.open_episode(phone)
    phone.click(f"Resume at {resume // 60}:{resume % 60:02}")
    phone.wait("Pause")
    wait_for(lambda: shared.reports_since(fixture, start) == first + first[:1], "No resumed playback was reported")
    starts = [body for _, route, body in fixture.reports()[start:] if route == shared.START]
    assert abs(starts[-1]["PositionTicks"] - fixture.resume_ticks) <= 3 * TICKS_PER_SECOND
    phone.click("Back")
    wait_for(lambda: shared.reports_since(fixture, start) == first + first, "The resumed session did not stop once")
    assert all(body["PlayMethod"] == "DirectPlay" for _, _, body in fixture.reports()[start:])
    print("The paused frame survived Surface recreation and Back. Resume used the reported checkpoint.", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--adb", default="adb")
    parser.add_argument("--serial", required=True)
    parser.add_argument("--backend", type=int, default=48097)
    parser.add_argument("--images", type=Path, required=True)
    args = parser.parse_args()
    args.images.mkdir(parents=True, exist_ok=True)
    phone = Phone(args.adb, args.serial)
    with shared.FixtureProxy(args.backend) as fixture:
        fixture.RequestHandlerClass = TimelineRoute
        fixture.resume_ticks = None
        worker = Thread(target=fixture.serve_forever, daemon=True)
        worker.start()
        try:
            phone.run("reverse", "tcp:48096", "tcp:48096")
            phone.shell("am", "force-stop", PACKAGE)
            phone.open()
            wait_for(lambda: any(label.startswith(("Connect to Jellyfin", "Library ·"))
                                 for label in shared.labels(phone)), "Unable to reach the fixture app")
            if "Connect to Jellyfin" in shared.labels(phone):
                shared.sign_in(phone, "east")
            phone.wait("Active account · east")
            phone.click("Library ·", contains=True)
            if "Browse west" not in shared.labels(phone):
                phone.click("Add account")
                shared.sign_in(phone, "west")
                phone.click("Library ·", contains=True)
            phone.click("Browse west")
            phone.wait("Library · west")
            exercise(phone, fixture, args.images)
        finally:
            try:
                phone.run("reverse", "--remove", "tcp:48096")
            finally:
                fixture.shutdown()
                worker.join()


if __name__ == "__main__":
    main()
