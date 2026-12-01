"""Capture the six Stitch states and check layout on an API 37 fixture emulator."""

import argparse
from contextlib import contextmanager
from pathlib import Path
import re
from threading import Thread
from urllib.parse import parse_qs, urlsplit

from PIL import Image, ImageDraw, ImageOps

from destinations import DestinationRoute, Fixture, ensure_accounts, tap_desc, visible
from phone_flow import PACKAGE, Phone, wait_for
import shared_playback as shared


SCREENS = {
    "discover": "discover_home",
    "movies": "movies_library",
    "settings": "settings",
    "player-hidden": "player_controls_hidden",
    "player-visible": "player_controls_visible",
    "player-sheet": "player_settings_sheet",
}
CORNER = "com.android.internal.display.cutout.emulation.corner"


class LayoutRoute(DestinationRoute):
    def do_GET(self):
        request = urlsplit(self.path)
        query = {key.lower(): values[0] for key, values in parse_qs(request.query).items()}
        if request.path == "/east/Items" and query.get("includeitemtypes") == "Movie" and "searchterm" not in query:
            assert 'Token="secret-east"' in self.headers.get("Authorization", "")
            items = [
                {
                    "Id": "film" if index == 0 else f"layout-{index}",
                    "Type": "Movie",
                    "Name": f"Fixture movie {index + 1:02d}",
                    "ProductionYear": 2026 - index,
                    "ImageTags": {"Primary": "fixture-art"},
                }
                for index in range(18)
            ]
            start = int(query.get("startindex", 0))
            limit = int(query.get("limit", len(items)))
            return self.reply({"Items": items[start:start + limit], "TotalRecordCount": len(items)})
        return super().do_GET()


@contextmanager
def layout_fixture(phone, backend, host_port):
    with Fixture(backend, port=host_port, route=LayoutRoute) as fixture:
        worker = Thread(target=fixture.serve_forever, daemon=True)
        worker.start()
        phone.run("reverse", "tcp:48096", f"tcp:{host_port}")
        try:
            yield
        finally:
            phone.run("reverse", "--remove", "tcp:48096")
            fixture.shutdown()
            worker.join()


@contextmanager
def display_override(phone, size, font, cutout):
    current = phone.shell("wm", "size")
    original_size = re.search(r"Override size: ([0-9]+x[0-9]+)", current)
    original_font = phone.shell("settings", "get", "system", "font_scale")
    cutouts = phone.shell("cmd", "overlay", "list").splitlines()
    active_cutout = next((line.split()[-1] for line in cutouts
                          if line.startswith("[x]") and ".display.cutout.emulation." in line), None)
    try:
        phone.shell("wm", "size", size)
        phone.shell("settings", "put", "system", "font_scale", font)
        if cutout:
            phone.shell("cmd", "overlay", "enable-exclusive", "--category", CORNER)
        elif active_cutout:
            phone.shell("cmd", "overlay", "disable", active_cutout)
        yield
    finally:
        phone.shell("wm", "size", original_size[1] if original_size else "reset")
        if original_font == "null":
            phone.shell("settings", "delete", "system", "font_scale")
        else:
            phone.shell("settings", "put", "system", "font_scale", original_font)
        if cutout:
            phone.shell("cmd", "overlay", "disable", CORNER)
        if active_cutout:
            phone.shell("cmd", "overlay", "enable-exclusive", "--category", active_cutout)


def back(phone):
    phone.shell("input", "keyevent", "4")


def rectangle(node):
    return tuple(map(int, re.findall(r"\d+", node.get("bounds", ""))))


def check_target(phone, label, by_description=False):
    field = "content-desc" if by_description else "text"
    nodes = phone.ui()
    label_node = next(node for node in nodes if node.get(field) == label)
    left, top, right, bottom = rectangle(label_node)
    density = phone.shell("wm", "density").splitlines()[-1].split()[-1]
    minimum = round(48 * int(density) / 160)
    candidates = []
    for node in nodes:
        if node.get("clickable") != "true":
            continue
        x1, y1, x2, y2 = rectangle(node)
        if x1 <= left and y1 <= top and x2 >= right and y2 >= bottom:
            candidates.append((x2 - x1, y2 - y1))
    assert candidates and any(min(target) >= minimum - 1 for target in candidates), (label, candidates, minimum)


def capture(phone, output, name):
    phone.screen().save(output / f"{name}.png")


def open_tab(phone, label):
    try:
        phone.click(label, timeout=4)
    except AssertionError:
        w, h = phone.screen().size
        y = str(9 * h // 10)
        phone.shell("input", "swipe", str(4 * w // 5), y, str(w // 4), y, "400")
        phone.click(label)


def portrait(phone, output):
    phone.shell("am", "force-stop", PACKAGE)
    phone.open()
    phone.wait("Active account · east")
    phone.click("Discover")
    wait_for(lambda: not {"View title", "View show", "Resume"}.isdisjoint(shared.labels(phone)),
             "Discover featured card did not finish loading")
    capture(phone, output, "discover")
    check_target(phone, "Settings", by_description=True)
    open_tab(phone, "Movies")
    phone.wait("18 titles")
    phone.wait("Fixture movie 01")
    capture(phone, output, "movies")
    for title in ("Filters", "Sort", "Grid"):
        phone.wait(title)
    phone.click("Fixture movie 01")
    phone.wait("Favourite")
    back(phone)
    phone.wait("Fixture movie 01")
    tap_desc(phone, "Settings")
    phone.wait("Settings for east")
    capture(phone, output, "settings")
    phone.click("Video playback")
    phone.wait("Autoplay next episode")
    back(phone)
    phone.wait("Settings for east")
    back(phone)
    phone.wait("18 titles")


def caption_pixels(image):
    w, h = image.size
    cue = image.crop((w // 5, 3 * h // 5, 4 * w // 5, 49 * h // 50))
    return sum(min(pixel) > 210 for pixel in cue.getdata())


def caption_lines(image, bottom=None):
    # The pinned clip has a plain blue frame and a two-line white SRT cue.
    w, h = image.size
    pixels = image.load()
    bands = []
    for y in range(h // 3, bottom if bottom is not None else 9 * h // 10):
        if sum(min(pixels[x, y]) > 175 for x in range(w // 5, 4 * w // 5)) < 8:
            continue
        if bands and y - bands[-1][1] <= 3:
            bands[-1][1] = y
        else:
            bands.append([y, y])
    return [band for band in bands if band[1] - band[0] >= 4]


def landscape(phone, output):
    open_tab(phone, "Shows")
    phone.wait("Fixture series")
    phone.click("Fixture series")
    phone.tap(visible(phone, "Season 1"))
    phone.tap(visible(phone, "Fixture episode 1"))
    phone.tap(visible(phone, "Subtitles"))
    phone.click("Embedded (SRT)")
    for _ in range(4):
        if "Play from beginning" in shared.labels(phone):
            break
        w, h = phone.screen().size
        phone.shell("input", "swipe", str(w // 2), str(h // 3), str(w // 2), str(3 * h // 4), "350")
    phone.click("Play from beginning")
    phone.wait("Pause")
    phone.shell("cmd", "media_session", "dispatch", "pause")
    phone.wait("Play")
    if phone.position() >= 10:
        phone.click("Back 10 seconds")
    wait_for(lambda: 0 <= phone.position() < 10, "Could not reach a position before the subtitle cue")
    phone.click("Hide controls")
    baseline = caption_pixels(phone.screen())
    tap_desc(phone, "Show controls")
    shared.seek(phone, 10)
    phone.shell("cmd", "media_session", "dispatch", "play")
    wait_for(lambda: 15 <= phone.position() <= 30, "The fixture did not play into the subtitle cue")
    phone.shell("cmd", "media_session", "dispatch", "pause")
    phone.wait("Play")
    paused_at = phone.position()
    phone.wait("Play")
    for label in ("Play", "Back 10 seconds", "Forward 10 seconds", "Episodes", "Settings"):
        check_target(phone, label, by_description=True)
    check_target(phone, phone.wait("Audio:", contains=True).get("content-desc"), by_description=True)
    check_target(phone, "Captions: Embedded (SRT)", by_description=True)
    nodes = phone.ui()
    seeker = next(node for node in nodes if node.get("class") == "android.widget.SeekBar")
    _, seek_top, _, seek_bottom = rectangle(seeker)
    assert seeker.get("content-desc") == "Playback position"
    density = int(phone.shell("wm", "density").splitlines()[-1].split()[-1])
    assert seek_bottom - seek_top >= round(48 * density / 160) - 1, rectangle(seeker)
    visible_frame = phone.screen()
    visible_frame.save(output / "player-visible.png")
    # The elapsed clock and chapter label are part of the transport above the seek target.
    elapsed = next(node for node in nodes if re.fullmatch(r"\d+:\d{2}(?::\d{2})?", node.get("text", "")))
    chrome_top = min(seek_top, rectangle(elapsed)[1])
    cue = caption_lines(visible_frame, bottom=chrome_top)
    assert len(cue) == 2 and cue[-1][1] < chrome_top, (cue, chrome_top)
    phone.click("Hide controls")
    wait_for(lambda: caption_pixels(phone.screen()) >= baseline + 100, "Captions disappeared with controls hidden")
    shared.assert_decoded(phone, output / "player-hidden.png")
    image = phone.screen()
    w, h = image.size
    edge = max(4, (w - round(h * 16 / 9)) // 4)
    assert min(w - round(h * 16 / 9), edge) > 0
    assert max(image.getpixel((edge, h // 2))) <= 12 and max(image.getpixel((w - edge - 1, h // 2))) <= 12
    tap_desc(phone, "Show controls")
    phone.click("Settings")
    phone.wait("Playback Settings")
    capture(phone, output, "player-sheet")
    check_target(phone, "Close", by_description=True)
    shared.panel_row(phone, "Playback Speed")
    back(phone)
    phone.wait("Playback Settings")
    back(phone)
    phone.wait("Play")
    assert abs(phone.position() - paused_at) <= 1
    back(phone)
    phone.wait("Library · east")
    phone.wait("Fixture series")


def reference_sheet(references, output):
    columns = ("Stitch", "compact", "medium")
    thumbnail = (420, 450)
    grid = Image.new("RGB", (len(columns) * thumbnail[0], len(SCREENS) * (thumbnail[1] + 30)), "#121820")
    painter = ImageDraw.Draw(grid)
    for row, (name, reference) in enumerate(SCREENS.items()):
        for index, column in enumerate(columns):
            path = (references / f"rustyfin_android_{reference}" / "screen.png" if column == "Stitch"
                    else output / column / f"{name}.png")
            with Image.open(path) as source:
                image = ImageOps.contain(source.convert("RGB"), thumbnail)
            x, y = index * thumbnail[0], row * (thumbnail[1] + 30)
            painter.text((x + 14, y + 9), f"{name} / {column}", fill="white")
            grid.paste(image, (x + (thumbnail[0] - image.width) // 2, y + 30))
    grid.save(output / "stitch-comparison.jpg", quality=88)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--adb", default="adb")
    parser.add_argument("--serial", required=True)
    parser.add_argument("--backend", type=int, default=48097)
    parser.add_argument("--host-port", type=int, default=48096)
    parser.add_argument("--images", type=Path, required=True)
    parser.add_argument("--references", type=Path)
    parser.add_argument("--profile", choices=("compact", "medium", "large-text"))
    args = parser.parse_args()
    phone = Phone(args.adb, args.serial)
    scenarios = (
        ("compact", "840x1792", "1.0", False),
        ("medium", "1080x2400", "1.0", False),
        ("large-text", "840x1792", "2.0", True),
    )
    failures = []
    with layout_fixture(phone, args.backend, args.host_port):
        ensure_accounts(phone)
        for name, size, font, cutout in scenarios:
            if args.profile is not None and name != args.profile:
                continue
            output = args.images / name
            output.mkdir(parents=True, exist_ok=True)
            try:
                with display_override(phone, size, font, cutout):
                    try:
                        portrait(phone, output)
                        landscape(phone, output)
                    finally:
                        capture(phone, output, "last")
                        phone.shell("am", "force-stop", PACKAGE)
            except AssertionError as error:
                failures.append(f"{name}: {error}")
                print(ascii(failures[-1]), flush=True)
                continue
            print(f"{name}: six screens, labeled controls, 48dp targets, Back, captions and letterboxing passed", flush=True)
    if failures:
        raise AssertionError("\n".join(failures))
    if args.references and args.profile is None:
        reference_sheet(args.references, args.images)


if __name__ == "__main__":
    main()
