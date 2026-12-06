"""Exercise the dual-Surface MediaCodec route on a selected Android device."""
import argparse
import io
import json
from pathlib import Path
import re
import struct
import subprocess
import tempfile
import threading
import time

from PIL import Image

import phone_flow as flow

PACKAGE = "org.rustyfin.app.hdr"
TITLE = "RustyFin HDR10+ Probe"
SECONDS = 120
FPS = 24
WIDTH, HEIGHT = 640, 360


def pgs(path):
    """Write recurring amber bitmap cues and a final clear in Blu-ray SUP format."""
    x, y, w, h = 380, 238, 154, 52

    def segment(kind, payload, seconds):
        pts = seconds * 90_000
        return b"PG" + struct.pack(">IIBH", pts, pts, kind, len(payload)) + payload

    def composition(number, state, count):
        return struct.pack(">HHBHBBBB", WIDTH, HEIGHT, 0x10, number, state, 0, 0, count)

    pixels = bytearray()
    for j in range(h):
        for i in range(w):
            # A white cross distinguishes the bitmap from the solid ASS marker.
            pixels.append(2 if 70 <= i < 84 or 20 <= j < 32 else 1)
        pixels += b"\x00\x00"
    obj = b"\x00\x00\x00\xc0" + (len(pixels) + 4).to_bytes(3, "big")
    obj += struct.pack(">HH", w, h) + pixels
    placement = struct.pack(">HBBHH", 0, 0, 0, x, y)
    window = struct.pack(">BBHHHH", 1, 0, x, y, w, h)
    palette = bytes([0, 0, 1, 182, 172, 60, 255, 2, 235, 128, 128, 255])
    with path.open("wb") as output:
        for number, start in enumerate(range(1, SECONDS - 2, 3)):
            segments = [(0x16, composition(number, 0x80, 1) + placement), (0x17, window),
                        (0x14, palette), (0x15, obj), (0x80, b"")]
            for kind, payload in segments:
                output.write(segment(kind, payload, start))
        output.write(segment(0x16, composition(number + 1, 0, 0), SECONDS - 2))
        output.write(segment(0x80, b"", SECONDS - 2))


def metadata(path):
    scenes = []
    frames_per_scene = FPS * 6
    for frame in range(FPS * SECONDS):
        scene, scene_frame = divmod(frame, frames_per_scene)
        target = 400 if scene % 2 == 0 else 800
        scenes.append({
            "SceneId": scene,
            "SceneFrameIndex": scene_frame,
            "SequenceFrameIndex": frame,
            "NumberOfWindows": 1,
            "TargetedSystemDisplayMaximumLuminance": target,
            "LuminanceParameters": {
                "AverageRGB": 1200, "MaxScl": [10000, 10000, 10000],
                "LuminanceDistributions": {
                    "DistributionIndex": [1, 5, 10, 25, 50, 75, 90, 95, 99],
                    "DistributionValues": [100, 200, 400, 600, 1000, 2000, 4000, 6500, 9500],
                },
            },
            "BezierCurveData": {
                "KneePointX": 512 if target == 400 else 1024,
                "KneePointY": 1024 if target == 400 else 1600,
                "Anchors": [192, 384, 560, 704, 836, 950, 992, 1016, 1023],
            },
        })
    path.write_text(json.dumps({
        "JSONInfo": {"HDR10plusProfile": "B", "Version": "1.0"},
        "SceneInfo": scenes,
        "SceneInfoSummary": {
            "SceneFirstFrameIndex": list(range(0, FPS * SECONDS, frames_per_scene)),
            "SceneFrameNumbers": [frames_per_scene] * (SECONDS // 6),
        },
    }), encoding="utf-8")


def create_media(folder, ffmpeg):
    metadata(folder / "dynamic.json")
    pgs(folder / "caption.sup")
    header = r"""
[Script Info]
ScriptType: v4.00+
PlayResX: 640
PlayResY: 360

[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: Default,sans-serif,27,&H0000FF00,&H0000FF00,&H00000000,&H00000000,-1,0,0,0,100,100,0,0,1,2,0,7,10,10,10,1

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
""".lstrip()
    def stamp(seconds):
        return f"0:{seconds // 60:02d}:{seconds % 60:02d}.00"

    with (folder / "caption.ass").open("w", encoding="ascii") as ass:
        ass.write(header)
        for start in range(0, SECONDS, 3):
            times = f"{stamp(start)},{stamp(min(start + 3, SECONDS))},Default,,0,0,0,,"
            ass.write("Dialogue: 0," + times + r"{\an7\pos(60,95)\p1\bord0}m 0 0 l 130 0 130 28 0 28{\p0}" + "\n")
            ass.write("Dialogue: 1," + times + r"{\move(62,137,170,137,0,2500)\c&HFFFFFF&}Styled ASS" + "\n")
    options = ":".join([
        "pools=4", "frame-threads=2", "log-level=error", "hdr10=1", "repeat-headers=1",
        "colorprim=bt2020", "transfer=smpte2084", "colormatrix=bt2020nc",
        "master-display=G(8500,39850)B(6550,2300)R(35400,14600)WP(15635,16450)L(10000000,1)",
        "max-cll=1000,400", "dhdr10-info=dynamic.json",
    ])
    subprocess.run([
        ffmpeg, "-nostdin", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i",
        f"color=c=gray:size={WIDTH}x{HEIGHT}:rate={FPS},"
        "drawbox=x=250:y=0:w=140:h=ih:color=white:t=fill,"
        "drawbox=x=480:y=0:w=160:h=ih:color=dimgray:t=fill",
        "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000",
        "-i", "caption.ass", "-i", "caption.sup", "-map", "0:v", "-map", "1:a",
        "-map", "2:s", "-map", "3:s", "-t", str(SECONDS),
        "-pix_fmt", "yuv420p10le", "-color_primaries", "bt2020", "-color_trc", "smpte2084",
        "-colorspace", "bt2020nc", "-c:v", "libx265", "-preset", "ultrafast",
        "-x265-params", options,
        "-bsf:v", "hevc_metadata=colour_primaries=9:transfer_characteristics=16:matrix_coefficients=9",
        # Wait for packets from each synthetic input so bitmap and ASS cues reach the
        # demuxer alongside the video they describe, including on a bounded network cache.
        "-c:a", "aac", "-c:s", "copy", "-max_interleave_delta", "0", "-y", "hdr10plus.mkv",
    ], cwd=folder, check=True)
    diagnostics = subprocess.run([
        ffmpeg, "-hide_banner", "-i", "hdr10plus.mkv", "-t", "8", "-map", "0:v", "-c:v", "copy",
        "-bsf:v", "trace_headers", "-f", "null", "-",
    ], cwd=folder, check=True, capture_output=True, text=True).stderr
    # Require the complete HDR10+ registration and changing payloads in the encoded stream.
    messages = re.findall(r"itu_t_t35_country_code[^\n]*=\s*181\r?\n((?:[^\n]*itu_t_t35_payload_byte\[\d+\][^\n]*\n)+)", diagnostics)
    payloads = {
        tuple(map(int, re.findall(r"=\s*(\d+)\s*$", item, re.M))) for item in messages
    }
    if len({payload for payload in payloads if payload[:5] == (0, 60, 0, 1, 4)}) < 2:
        raise AssertionError("The clip must contain at least two distinct registered HDR10+ payloads")
    for keyword, code in (("colour_primaries", 9), ("transfer_characteristics", 16), ("matrix_coefficients", 9)):
        if set(re.findall(rf"{keyword}[^\n]*=\s*(\d+)", diagnostics)) != {str(code)}:
            raise AssertionError(f"The encoded stream must signal {keyword}={code}")
    return (folder / "hdr10plus.mkv").read_bytes(), diagnostics


def screenshot(phone):
    return Image.open(io.BytesIO(phone.run("exec-out", "screencap", "-p"))).convert("RGB")


def palette_counts(image):
    image = image.resize((512, 228))
    w, h = image.size
    pixels = image.crop((w // 6, h // 5, w * 5 // 6, h * 4 // 5)).tobytes()
    r, g, b = pixels[::3], pixels[1::3], pixels[2::3]
    green = sum(g > 100 and g > 1.45 * r and g > 1.45 * b for r, g, b in zip(r, g, b))
    amber = sum(r > 105 and g > 65 and r > 1.13 * g and g > 1.25 * b for r, g, b in zip(r, g, b))
    return green, amber


def pixel_hdr_output(surface, display, package):
    """Correlate the app's scanout rectangle with the internal Pixel display's current state."""
    surface = surface.replace("\r\n", "\n")
    display = display.replace("\r\n", "\n")
    frames = {}
    display_sections = re.split(r"(?m)^Display (?=\d+ \((?:physical|virtual)\b)", surface)[1:]
    for section in display_sections:
        header, *layers = re.split(r"(?m)^\s*- Output Layer ", section)
        if "(physical," not in header.splitlines()[0] or "layerStack=0 toInternalDisplay=true" not in header:
            continue
        for layer in layers:
            if f"SurfaceView[{package}/" not in layer.splitlines()[0]:
                continue
            state = re.search(
                r"(?m)^\s*forceClientComposition=false .*?displayFrame=\[([\d -]+)\].*?\bdataspace=(\w+)",
                layer,
            )
            if not state or state[2] not in ("BT2020_ITU_PQ", "BT2020_PQ", "BT2020_ITU_HLG", "BT2020_HLG"):
                continue
            if not re.search(r"hwc: layer=\S+ composition=DEVICE\b", layer):
                continue
            rect = tuple(map(int, state[1].split()))
            visible = re.search(r"Region output visibleRegion[^\n]*\n\s*\[\s*(-?\d+),\s*(-?\d+),\s*(-?\d+),\s*(-?\d+)\]", layer)
            if visible and len(rect) == 4:
                left, top, right, bottom = map(int, visible.groups())
                if right > left and bottom > top and rect[2] > rect[0] and rect[3] > rect[1]:
                    frames.setdefault(rect, set()).add("HLG" if state[2].endswith("HLG") else "ST2084")
    by_transfer = {"HLG": [], "ST2084": []}
    # Exynos labels the display immediately *after* its mini-dump table.
    table = re.search(
        r"(?m)^=+\s*Mini dump\s*=+[ \t]*\n((?:[ \t]*\|[^\n]*\n|[ \t]*\n)+)"
        r"[ \t]*\[PrimaryDisplay\] display information", surface,
    )
    primary_rows = table[1].splitlines() if table else []
    for line in primary_rows:
        fields = [part.strip() for part in line.strip().strip("|").split("|")]
        if len(fields) <= 11 or "P010" not in fields[2]:
            continue
        components = [part.strip() for part in fields[3].split(",")]
        rect = tuple(map(int, re.findall(r"-?\d+", fields[9])))
        composition = {value.strip() for value in fields[10].split(",")}
        if (len(components) >= 2 and components[0] == "BT2020" and
                components[1] in frames.get(rect, ()) and composition == {"DEV"}):
            by_transfer[components[1]].append(line.strip())

    # Ignore other displays, old brightness events, supported modes, and desired HDR ratios.
    controller = next((part for part in re.split(r"(?m)^Display Power Controller:\s*$", display)[1:]
                       if re.search(r"(?m)^\s*mDisplayId=0\s*$", part.partition("Display Power Controller Locked State:")[0])), "")
    state = re.search(r"(?m)^HighBrightnessModeState:[^\S\n]*\n((?:[ \t][^\n]*\n|\n)*)", controller)

    def field(name):
        value = re.search(rf"(?m)^\s*{name}=(\S+)", state[1]) if state else None
        return value[1] if value else None

    return {"hardware_composer_pq": by_transfer["ST2084"], "hardware_composer_hlg": by_transfer["HLG"], "hdr_layer_present": field("mIsHdrLayerPresent"),
            "brightness_mode": field("mHbmMode")}


def pixel_hdr_active(evidence, transfer="pq"):
    return (
        bool(evidence[{"pq": "hardware_composer_pq", "hlg": "hardware_composer_hlg"}[transfer]])
        and evidence["hdr_layer_present"] == "true"
        and evidence["brightness_mode"] == "hdr"
    )


def capture(phone, folder, label, require_hdr_evidence):
    target = {"off": (False, False), "ass": (True, False), "pgs": (False, True),
              "off-again": (False, False)}[label]
    deadline = time.monotonic() + 15
    while True:
        image = screenshot(phone)
        green, amber = palette_counts(image)
        if (green > 140, amber > 140) == target:
            break
        if time.monotonic() > deadline:
            image.save(folder / f"{label}-failed.png")
            raise AssertionError(f"{label}: expected subtitle colors {target}, saw green={green}, amber={amber}")
        time.sleep(0.3)
    image.save(folder / f"{label}.png")
    surface = phone.shell("dumpsys", "-t", "5", "SurfaceFlinger")
    display = phone.shell("dumpsys", "-t", "5", "display")
    evidence = pixel_hdr_output(surface, display, PACKAGE)
    # Keep legacy diagnostics available to readers of earlier probe receipts.
    evidence["display_hdr_sdr_ratios"] = [float(r) for r in re.findall(r"\bhdrSdrRatio ([0-9.]+)", display)]
    evidence["app_layers"] = [line.strip() for line in surface.splitlines()
                              if PACKAGE in line and "SurfaceView" in line and "(BLAST)" in line]
    evidence["recent_hdr_events"] = [line for line in surface.splitlines() if "numHdrLayers(" in line][-4:]
    (folder / f"{label}-device.json").write_text(json.dumps(evidence, indent=2), encoding="utf-8")
    active = pixel_hdr_active(evidence)
    if require_hdr_evidence and not active:
        raise AssertionError(f"{label}: missing app-owned P010/PQ scanout or active HDR on the internal Pixel display")
    print(f"{label}: green={green}, amber={amber}, active Pixel HDR={active}", flush=True)


def codec_metrics(phone):
    return {line for line in phone.shell("dumpsys", "media.metrics").splitlines()
            if PACKAGE in line and "video/hevc" in line}


def exercise(phone, fixture, folder, require_hdr_evidence):
    previous_metrics = codec_metrics(phone)
    phone.open()
    phone.type("Server address", f"http://127.0.0.1:{fixture.server_port}/jellyfin")
    phone.type("Username", "fixture")
    phone.type("Password", "fixturepass")
    phone.shell("input", "keyevent", "4")
    phone.click("Sign in")
    phone.click("Movies")
    phone.wait("28 titles")
    width, height = screenshot(phone).size
    for _ in range(4):
        if any(node.attrib.get("text") == TITLE for node in phone.ui()):
            break
        phone.shell("input", "swipe", str(width // 2), str(height * 4 // 5),
                    str(width // 2), str(height // 3), "470")
    phone.click(flow.TITLE)
    phone.wait("Native MediaCodec")
    switches = [n for n in phone.ui() if n.attrib.get("checkable") == "true"]
    assert len(switches) == 1
    assert switches[0].attrib.get("checked") == "true", "Eligible HDR10+ should start with native output selected"
    phone.click("Subtitles")
    phone.click("Off")
    phone.click("Resume at 0:12")
    phone.wait("Pause")
    route = phone.wait("mediacodec_embed", contains=True).attrib["text"]
    assert "· mediacodec ·" in route and "Source pq" in route, route
    print(route, flush=True)
    (folder / "renderer.txt").write_text(route, encoding="utf-8")
    flow.wait_for(lambda: bool(fixture.events), "Playback did not report Started")
    capture(phone, folder, "off", require_hdr_evidence)
    for current, next_label, sample in [
        ("Off", "Styled ASS", "ass"), ("Styled ASS", "Bitmap PGS", "pgs"),
        ("Bitmap PGS", "Off", "off-again"),
    ]:
        phone.click(f"Captions: {current}")
        phone.click(next_label)
        phone.wait(f"Captions: {next_label}")
        capture(phone, folder, sample, require_hdr_evidence)
    phone.shell("input", "keyevent", "4")
    flow.wait_for(lambda: any(s.endswith("/Stopped") for s, _ in fixture.events), "Playback did not report Stopped")
    assert sum(s == "Sessions/Playing" for s, _ in fixture.events) == 1, fixture.events
    assert sum(s.endswith("/Stopped") for s, _ in fixture.events) == 1, fixture.events
    assert len({row["PlaySessionId"] for _, row in fixture.events}) == 1
    fields = r"android\.media\.mediacodec\.(?:codec|mime|hdr-format|hdr10-plus-info|hdr-static-info|parsed-color-transfer|parsed-color-standard)=[^,; )]+"
    if require_hdr_evidence:
        flow.wait_for(lambda: any("android.media.mediacodec.hdr10-plus-info=1" in line
                                  for line in codec_metrics(phone) - previous_metrics),
                      "No HDR10+ decoder metadata event arrived for this playback", timeout=10)
    codec_records = [re.findall(fields, line) for line in sorted(codec_metrics(phone) - previous_metrics)]
    (folder / "decoder-metrics.json").write_text(json.dumps(codec_records, indent=2), encoding="utf-8")
    if require_hdr_evidence and not any("android.media.mediacodec.hdr10-plus-info=1" in row for row in codec_records):
        raise AssertionError("The phone did not report HDR10+ metadata on this playback's HEVC decoder")
    print(f"Decoder metrics: {codec_records}", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--adb", default="adb")
    parser.add_argument("--serial", required=True)
    parser.add_argument("--apk", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--ffmpeg", default="ffmpeg")
    parser.add_argument("--reset-prototype", action="store_true", help="Clear only the separate prototype app")
    parser.add_argument("--require-hdr-evidence", action="store_true",
                        help="Require Pixel hardware-composer PQ rows, active HDR and decoder HDR10+ metadata")
    args = parser.parse_args()
    flow.PACKAGE = PACKAGE
    flow.TITLE = TITLE
    flow.EDITIONS = [{
        "Id": "hdr", "Name": "HDR10+ probe", "Container": "mkv", "SupportsDirectPlay": True,
        "DefaultAudioStreamIndex": 1, "MediaStreams": [
            {"Type": "Video", "Index": 0, "Codec": "hevc", "Width": WIDTH, "Height": HEIGHT,
             "VideoRange": "HDR", "VideoRangeType": "HDR10Plus"},
            {"Type": "Audio", "Index": 1, "Codec": "aac", "DisplayTitle": "Test tone"},
            {"Type": "Subtitle", "Index": 2, "Codec": "ass", "DisplayTitle": "Styled ASS"},
            {"Type": "Subtitle", "Index": 3, "Codec": "pgssub", "DisplayTitle": "Bitmap PGS"},
        ],
    }]
    phone = flow.Phone(args.adb, args.serial)
    device = {key: phone.shell("getprop", key) for key in
              ("ro.product.model", "ro.build.version.sdk", "ro.product.cpu.abi")}
    print(device, flush=True)
    args.output.mkdir(parents=True, exist_ok=True)
    (args.output / "device.json").write_text(json.dumps(device, indent=2), encoding="utf-8")
    existing = f"package:{PACKAGE}" in phone.shell("pm", "list", "packages", PACKAGE).splitlines()
    if existing and not args.reset_prototype:
        parser.error("The prototype is already installed. Use --reset-prototype to clear its fixture account.")
    phone.run("install", "-r", str(args.apk))
    if existing:
        phone.shell("pm", "clear", PACKAGE)
    with tempfile.TemporaryDirectory() as temp:
        original, diagnostics = create_media(Path(temp), args.ffmpeg)
        (args.output / "hdr10plus-probe.mkv").write_bytes(original)
        (args.output / "source-trace.txt").write_text(diagnostics, encoding="utf-8")
        with flow.Jellyfin({"hdr": original}, phone.version()) as fixture:
            film = fixture.film
            fixture.film = lambda: {**film(), "RunTimeTicks": SECONDS * 10_000_000}
            port = fixture.server_port
            phone.run("reverse", f"tcp:{port}", f"tcp:{port}")
            worker = threading.Thread(target=fixture.serve_forever, daemon=True)
            worker.start()
            try:
                exercise(phone, fixture, args.output, args.require_hdr_evidence)
            finally:
                phone.run("reverse", "--remove", f"tcp:{port}")
                fixture.shutdown()
                worker.join()
                (args.output / "reports.json").write_text(json.dumps(fixture.events, indent=2), encoding="utf-8")


if __name__ == "__main__":
    main()
