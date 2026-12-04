"""Check the landscape player settings on the pinned Jellyfin fixture."""

import argparse
from pathlib import Path
from threading import Thread

from phone_flow import PACKAGE, Phone, wait_for
import shared_playback as shared
from shared_playback import panel_row


def back(phone):
    phone.shell("input", "keyevent", "4")


def exercise(phone, fixture, images):
    start = len(fixture.reports())
    shared.open_episode(phone)
    phone.click("Play from beginning")
    phone.click("Pause")
    phone.wait("Play")
    shared.seek(phone, 30)
    wait_for(lambda: 27 <= phone.position() <= 33, "The paused seek did not reach the fixture cue")
    paused_at = phone.position()

    phone.click("Settings")
    phone.wait("Playback Settings")
    phone.screen().save(images / "settings.png")
    panel_row(phone, "Playback Speed")
    phone.click("1.5×")
    phone.wait("Playback Settings")
    back(phone)
    phone.wait("Fixture episode 1")
    assert abs(phone.position() - paused_at) <= 1

    phone.shell("cmd", "media_session", "dispatch", "play")
    phone.wait("Pause")
    wait_for(lambda: "speed=1.5" in phone.shell("dumpsys", "media_session"),
             "Android MediaSession did not observe the playback speed")
    phone.shell("cmd", "media_session", "dispatch", "pause")
    phone.wait("Play")
    phone.click("Settings")
    panel_row(phone, "Audio Sync")
    phone.click("+100 ms")
    phone.wait("+100 ms")
    back(phone)
    phone.wait("Playback Settings")
    panel_row(phone, "Subtitle Sync")
    phone.click("−100 ms")
    phone.wait("−100 ms")
    back(phone)
    panel_row(phone, "Performance overlay")
    phone.wait("fps", contains=True)
    panel_row(phone, "Quality")
    phone.wait("Original file")
    back(phone)
    panel_row(phone, "Sleep Timer")
    phone.click("15 minutes")
    phone.wait("15 min left")
    panel_row(phone, "Sleep Timer")
    phone.click("Off")
    back(phone)
    print("Settings Back, Android media play/pause, sync, metrics and timed sleep selection passed", flush=True)

    phone.click("Settings")
    phone.wait("Fit")
    panel_row(phone, "Picture framing")
    phone.click("Fill")
    phone.wait("Playback Settings")
    phone.wait("Fill")
    panel_row(phone, "Picture framing")
    panel_row(phone, "150%")
    phone.wait("Fill · 150%")
    panel_row(phone, "Shaders")
    phone.click("Sharpen")
    phone.wait("Sharpen")
    back(phone)
    with shared.recreate_surface(phone):
        phone.wait("Play")
        shared.assert_decoded(phone, images / "recreated.png")
        phone.click("Settings")
        phone.wait("Fill · 150%")
        panel_row(phone, "Picture framing")
        phone.click("Fit")
        phone.wait("Playback Settings")
        phone.wait("Fit")
        phone.wait("Sharpen")
        phone.wait("1.5×")
        panel_row(phone, "Audio Sync")
        phone.wait("+100 ms")
        back(phone)
        back(phone)
    phone.wait("Play")
    print("Paused playback and settings survived Surface recreation", flush=True)

    phone.shell("input", "keyevent", "3")
    phone.open()
    phone.wait("Play")
    phone.click("Settings")
    panel_row(phone, "Chapters")
    phone.click("Opening")
    wait_for(lambda: 0 <= phone.position() <= 1, "The opening chapter did not seek to the start")
    back(phone)

    phone.click("Hide controls")
    assert "Play" not in shared.labels(phone)
    w, h = phone.screen().size
    phone.shell("input", "tap", str(w // 2), str(h // 2))
    phone.wait("Play")
    phone.click("Settings")
    panel_row(phone, "Lock controls")
    assert "Play" not in shared.labels(phone)
    phone.shell("input", "tap", str(w // 2), str(h // 2))
    phone.click("Unlock controls")
    phone.wait("Play")

    phone.click("Settings")
    panel_row(phone, "Auto-Play Next")
    back(phone)
    phone.click("Episodes")
    phone.wait("Fixture episode 2")
    phone.click("Queue")
    phone.wait("Up next")
    phone.click("Remove")
    phone.click("Queue")
    phone.wait("Up next")
    back(phone)
    shared.seek(phone, 117)
    phone.click("Play")
    phone.wait("Fixture episode 2")
    phone.wait("Pause")
    shared.assert_decoded(phone, images / "queued-episode.png")
    phone.click("Settings")
    phone.wait("1.5×")
    back(phone)
    phone.shell("cmd", "media_session", "dispatch", "previous")
    phone.wait("Fixture episode 1")
    phone.wait("Pause")
    back(phone)
    phone.wait("Library · west")
    phone.wait("Active account · east")
    expected = [(shared.START, "episode-1"), (shared.STOP, "episode-1"),
                (shared.START, "episode-2"), (shared.STOP, "episode-2"),
                (shared.START, "episode-1"), (shared.STOP, "episode-1")]
    wait_for(lambda: shared.reports_since(fixture, start) == expected,
             "Settings, recreation and episode transitions produced unexpected reports")
    print("Settings, Back, MediaSession, Surface recreation, lock, chapters and queued transitions passed",
          flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--adb", required=True)
    parser.add_argument("--serial", required=True)
    parser.add_argument("--backend", type=int, default=48097)
    parser.add_argument("--images", type=Path, required=True)
    args = parser.parse_args()
    args.images.mkdir(parents=True, exist_ok=True)
    phone = Phone(args.adb, args.serial)
    with shared.FixtureProxy(args.backend) as fixture:
        worker = Thread(target=fixture.serve_forever, daemon=True)
        worker.start()
        try:
            phone.run("reverse", "tcp:48096", "tcp:48096")
            phone.shell("am", "force-stop", PACKAGE)
            phone.open()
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
