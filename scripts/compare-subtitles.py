"""Compare native subtitle composition and presentation in both player builds.

Use a clean MPC-BE executable from scripts/native-build.ps1 as --reference.
Run against the same Windows monitor and renderer. No desktop capture or system
key presses are involved. Every command targets one of our own child processes.
"""
import argparse
import ctypes
from ctypes import wintypes
from concurrent.futures import ThreadPoolExecutor
from functools import cache
from hashlib import sha256
import os
from pathlib import Path
import runpy
import shutil
import struct
import subprocess
import tempfile
import time

from smoke import ROOT, USER, check_display, display_settings, wait_for, windows, dimensions

capture_client = runpy.run_path(str(Path(__file__).with_name("check-startup.py")))["capture"]


def controls_visible(ui):
    """Check the white play glyph in the paused GPUI layer, separate from the renderer."""
    width, height = dimensions(ui)
    scale = USER.GetDpiForWindow(ui) / 96
    pixels = capture_client(ui, width, height)
    center = width // 2, height - round((22 if height / scale < 320 else 36) * scale)
    radius = round(16 * scale)
    bright = 0
    for y in range(center[1] - radius, center[1] + radius):
        for x in range(center[0] - radius, center[0] + radius):
            offset = (y * width + x) * 4
            bright += min(pixels[offset:offset + 3]) > 190
    return bright > 40 * scale ** 2


STYLE = ("20;20;20;28;2;0;2.000000;2.000000;3.000000;3.000000;0x00ffff;0x00ffff;"
         "0x000000;0x000000;0x00;0x00;0x00;0x80;1;Arial;22.000000;100.000000;"
         "100.000000;0.000000;700;0;0;0;0;0.000000;0.000000;0.000000;0.000000;1")


def fixture(directory):
    sub = directory / "embedded.srt"
    sub.write_text("1\n00:00:00,000 --> 00:00:58,000\nEmbedded caption\nSecond line\n", encoding="utf-8-sig")
    media = directory / "fixture.mkv"
    subprocess.run(["ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i",
                    "color=c=0x203040:size=960x540:rate=24:duration=60", "-i", str(sub),
                    "-c:v", "libx264", "-preset", "ultrafast", "-c:s", "srt", str(media)], check=True)
    return media


def bitmap_fixture(media):
    """A DVD subpicture with two cyan C glyphs in a single VobSub sector."""
    palette = ["000000", "00ffff"] + ["000000"] * 14
    media.with_suffix(".idx").write_text(
        "# VobSub index file, v7 (do not modify this line!)\n"
        "size: 960x540\norg: 0, 0\nscale: 100%, 100%\nalpha: 100%\n"
        f"palette: {', '.join(palette)}\nlangidx: 0\nid: en, index: 0\n"
        "timestamp: 00:00:00:000, filepos: 000000000\n", encoding="ascii")
    # Each run here is 4 to 15 pixels, encoded as one byte (length, palette index).
    # 30x40 glyphs, 12px apart. DVD stores even and odd scanlines separately.
    def row(y):
        glyph = [15*4+1, 15*4+1] if y < 6 or y >= 34 else [6*4+1, 12*4, 12*4]
        return bytes(glyph + [12*4] + glyph)

    fields = [b"".join(row(y) for y in range(parity, 40, 2)) for parity in (0, 1)]
    data = b"".join(fields)
    control = 4 + len(data)
    # Display from 0 to 58 seconds with opaque index 1 at (444, 420).
    commands = bytes.fromhex("01 03 3210 04 00f0 05")
    commands += ((444 << 12) | 515).to_bytes(3, "big") + ((420 << 12) | 459).to_bytes(3, "big")
    commands += struct.pack(">BHHB", 6, 4, 4 + len(fields[0]), 255)
    end = control + 4 + len(commands)
    spu = struct.pack(">HH", end + 6, control) + data
    spu += struct.pack(">HH", 0, end) + commands + struct.pack(">HHBB", 58*90000//1024, end, 2, 255)
    # MPEG-2 pack, private stream 1 (substream 0x20), then a padding packet.
    pack = bytes.fromhex("000001ba 440004000401 0189c3 f8")
    payload = bytes.fromhex("808005 2100010001 20") + spu
    sector = pack + struct.pack(">IH", 0x1bd, len(payload)) + payload
    padding = 2048 - len(sector) - 6
    media.with_suffix(".sub").write_bytes(sector + struct.pack(">IH", 0x1be, padding) + b"\xff"*padding)


def pgs_fixture(media):
    """Draw a cyan C using a Blu-ray presentation, palette and run-length bitmap."""
    def segment(kind, data=b"", seconds=0):
        return struct.pack(">2sIIBH", b"PG", 90000 * seconds, 0, kind, len(data)) + data

    video = struct.pack(">HHB", 960, 540, 0x20)
    position = struct.pack(">HBBHH", 0, 0, 0, 456, 410)
    window = struct.pack(">BBHHHH", 1, 0, 456, 410, 48, 32)
    palette = bytes([0, 0, 0, 16, 128, 128, 0, 1, 170, 16, 166, 255])
    bitmap = b"".join((b"\x01" * 48 if y < 6 or y >= 26 else b"\x01" * 6 + b"\x00\x2a")
                      + b"\x00\x00" for y in range(32))
    obj = struct.pack(">HBB", 0, 0, 0xc0) + (len(bitmap) + 4).to_bytes(3, "big")
    obj += struct.pack(">HH", 48, 32) + bitmap
    media.with_suffix(".sup").write_bytes(
        segment(0x16, video + bytes([0, 0, 0x80, 0, 0, 1]) + position)
        + segment(0x17, window) + segment(0x14, palette) + segment(0x15, obj) + segment(0x80)
        + segment(0x16, video + bytes([0, 1, 0, 0, 0, 0]), 58) + segment(0x80, seconds=58))


@cache
def pixels(image):
    # Each completed snapshot has its own immutable path in a new directory.
    rgb = subprocess.check_output(["ffmpeg", "-loglevel", "error", "-i", str(image),
                                   "-pix_fmt", "rgb24", "-f", "rawvideo", "-"])
    width, height = struct.unpack(">II", image.read_bytes()[16:24])
    assert len(rgb) == width * height * 3
    return width, height, sha256(rgb).hexdigest()


def capture(folder, binary, media, redux, profile="", commands=None, extra=(), *, renderer):
    folder.mkdir()
    exe = folder / binary.name
    shutil.copyfile(binary, exe)
    ini = (f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}SnapShotPath={folder}\\\nSnapShotExt=.png\n"
           "SnapShotSubtitles=1\nShowOSD=0\nEnableSubtitles=1\nKeepHistory=0\n"
           f"PrioritizeExternalSubtitles=1\n{profile}\n[Video]\nVideoRenderer={renderer}\n")
    exe.with_suffix(".ini").write_text(ini, encoding="utf-16")
    env = dict(os.environ, TEMP=str(folder), TMP=str(folder), LOCALAPPDATA=str(folder))
    proc = subprocess.Popen([str(exe), "/new", str(media), *map(str, extra)], env=env, cwd=folder)
    try:
        def owned(cls):
            assert proc.poll() is None, f"{exe.name} exited with status {proc.returncode}"
            return next((h for h, name, title in windows(proc.pid) if name == cls and media.name in title), None)

        frame = wait_for(lambda: owned("MPC-BE"))
        ui = wait_for(lambda: owned("Zed::Window")) if redux else frame

        def command(cmd):
            USER.PostMessageW(frame, 0x111, cmd, 0)

        def key(vk):
            USER.PostMessageW(ui, 0x100, vk, 1)
            USER.PostMessageW(ui, 0x101, vk, 0xc0000001)

        def hide_controls():
            # Pointer movement during capture can wake the controls again.
            # H only hides them. Require a hidden transport before proceeding.
            for attempt in range(2):
                key(ord("H"))
                try:
                    wait_for(lambda: not controls_visible(ui), 3)
                    time.sleep(.3)
                    if not controls_visible(ui):
                        return
                except TimeoutError:
                    if attempt:
                        raise
            raise AssertionError("Transport became visible again after H")

        def snapshot(name, displayed=False):
            check_display(ui, frame)
            if displayed:
                command(996)
            elif redux:
                key(0x74)  # F5
            else:
                command(807)
            path = wait_for(lambda: next(folder.glob("*_snapshot_*.png"), None), 5)
            def complete():
                try:
                    return path.read_bytes().endswith(b"IEND\xaeB\x60\x82")
                except PermissionError:
                    return False  # renderer still owns the output file
            wait_for(complete)
            path.rename(folder / f"{name}.png")

        time.sleep(1.2)
        check_display(ui, frame)
        command(888)
        time.sleep(.3)
        before = dimensions(ui)
        if commands == "editor":
            # Only foreground our own isolated modeless tool. Leave user input alone.
            def dialog():
                return next((h for h, cls, title in windows(proc.pid)
                             if cls == "Zed::Window" and title == "Subtitle resync"), None)

            def jump(value):
                command(893)
                time.sleep(.55)
                if "LastTimeFmt=1" in profile:
                    # 24 fps is the real fixture rate. Use an override to
                    # check that frame entry honors a user-supplied rate.
                    value = f"{int(value[3:5]) * 25}, 25"
                for ch in value:
                    USER.PostMessageW(ui, 0x102, ord(ch), 1)
                time.sleep(.2)
                key(13)
                time.sleep(.65)
                assert dimensions(ui) == before, "Submitting Go To also toggled fullscreen"

            def editor_key(vk):
                USER.PostMessageW(tool, 0x100, vk, 1)
                USER.PostMessageW(tool, 0x101, vk, 0xc0000001)
                time.sleep(.45)

            # First cue starts at 10s. A timing anchor at 2s also shifts
            # the second cue from 20s to 12s until F1 removes the anchor.
            jump("00:02.000")
            snapshot("before")
            command(823)
            tool = wait_for(dialog)
            check_display(tool)
            time.sleep(.6)
            editor_key(0x74)
            snapshot("anchored")
            jump("00:13.000")
            snapshot("interpolated")
            editor_key(0x70)
            snapshot("reset")
            command(823)
            wait_for(lambda: not USER.IsWindow(tool))
            jump("00:21.000")
            snapshot("second")
            jump("00:02.000")
            snapshot("undo")
            USER.PostMessageW(ui, 16, 0, 0)
            assert proc.wait(12) == 0
            return
        if redux:
            wait_for(lambda: controls_visible(ui), 3)
            snapshot("window-controls", True)
            hide_controls()
            snapshot("window-hidden", True)
            assert pixels(folder / "window-controls.png") == pixels(folder / "window-hidden.png"), (
                "Hiding the windowed transport moved the caption")
            key(13)
        else:
            command(830)
        wait_for(lambda: dimensions(ui) != before)
        time.sleep(.65)
        check_display(ui, frame)
        if redux:
            wait_for(lambda: controls_visible(ui), 3)
        snapshot("controls", True)
        if redux:
            hide_controls()
        fullscreen = dimensions(ui)
        for name, action, vk in commands or [("active", 0, 0), ("off", 956, ord("W")), ("restored", 956, ord("W"))]:
            if action:
                if vk == "shift-wheel-up":
                    center = wintypes.POINT(fullscreen[0] // 2, fullscreen[1] // 2)
                    assert USER.ClientToScreen(ui, ctypes.byref(center))
                    point = (center.x & 0xffff) | ((center.y & 0xffff) << 16)
                    USER.SendMessageW(ui, 0x20a, (120 << 16) | 4, point)
                elif redux and vk:
                    key(vk)
                else:
                    command(action)
                time.sleep(.45)
                if redux:
                    key(ord("H"))
                    time.sleep(.3)
            assert dimensions(ui) == fullscreen, (
                f"{exe.name} left fullscreen before {name}. "
                f"Expected {fullscreen}, got {dimensions(ui)}")
            snapshot(name, True)
            snapshot(name + "-source")
            if renderer == 3 and action in (24000, 24001):
                # EVR repaints the paused frame at its old subtitle timestamp.
                # Compare that repaint above, then let the next samples pick up
                # the changed delay. The generated video is visually constant.
                command(887)
                time.sleep(.5)
                command(888)
                time.sleep(.35)
                if redux:
                    hide_controls()
                snapshot(name + "-resumed", True)
                snapshot(name + "-resumed-source")
        USER.PostMessageW(ui, 16, 0, 0)
        assert proc.wait(12) == 0
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait()


def compare(folder, reference, player, media, profile="", commands=None, extra=(), *, renderer):
    folder.mkdir()
    original = folder / "reference"
    port = folder / "redux"
    capture(original, reference, media, False, profile, commands, renderer=renderer)
    capture(port, player, media, True, profile, commands, extra, renderer=renderer)
    images = sorted(original.glob("*.png"))
    assert images, f"No reference frames for {folder.name}"
    with ThreadPoolExecutor(max_workers=1) as pool:
        for image in images:
            reference_frame = pool.submit(pixels, image)
            actual = pixels(port / image.name)
            expected = reference_frame.result()
            print(folder.name, image.stem, expected[:2], expected[2][:12], actual[:2], actual[2][:12], flush=True)
            assert expected == actual, f"{folder.name}/{image.name} differs"
    assert pixels(port / "controls.png") == pixels(port / "active.png"), (
        "Hiding the GPUI transport moved the caption")
    for suffix in ["", "-source"]:
        on = pixels(original / f"active{suffix}.png")
        off = pixels(original / f"off{suffix}.png")
        assert on != off, f"No subtitle pixels in reference {folder.name}/{suffix}"
        assert on == pixels(original / f"restored{suffix}.png"), "Toggling subtitles changed the image"


def check_selection(root, reference, player, media, renderer):
    # Stock auto-loads each sidecar. Select it explicitly as well in Redux.
    # A duplicate would add a third stop when cycling with S.
    cycle = [("active", 0, 0), ("embedded", 954, ord("S")), ("sidecar", 954, ord("S")),
             ("embedded-again", 954, ord("S")), ("sidecar-again", 954, ord("S")),
             ("reloaded", 1173, 0),
             ("off", 956, ord("W")), ("restored", 956, ord("W"))]
    def cycle_file(name, ext):
        caption = media.with_suffix(ext)
        compare(root / name, reference, player, media, commands=cycle, extra=[caption], renderer=renderer)
        source = root / name / "reference"
        assert pixels(source / "active.png") != pixels(source / "embedded.png")
        assert pixels(source / "embedded.png") == pixels(source / "embedded-again.png")
        assert pixels(source / "active.png") == pixels(source / "sidecar-again.png")
        assert pixels(source / "sidecar-again.png") == pixels(source / "reloaded.png")
        caption.unlink()

    bitmap_fixture(media)
    cycle_file("bitmap", ".sub")
    media.with_suffix(".idx").unlink()
    pgs_fixture(media)
    cycle_file("pgs", ".sup")
    text = root / "source.srt"
    text.write_text("1\n00:00:00,000 --> 00:00:58,000\nMatroska captions\n", encoding="ascii")
    subprocess.run(["ffmpeg", "-loglevel", "error", "-i", str(text), "-c:s", "copy",
                    "-f", "matroska", str(media.with_suffix(".mks"))], check=True)
    cycle_file("matroska", ".mks")
    timed = media.with_suffix(".lrc")
    timed.write_text("[00:00.00]Timed caption\n[00:58.00]End\n", encoding="utf-8-sig")
    compare(root / "timed", reference, player, media, extra=[timed], renderer=renderer)
    assert pixels(root / "timed/reference/active.png") != pixels(root / "bitmap/reference/embedded.png")


def check_mouse_selection(root, reference, player, media, renderer):
    # With three distinct captions, going forward instead of backward cannot
    # accidentally return the same image. Check both wraparound and reversal.
    tracks = root / "tracks.mkv"
    additional = []
    for label in ("Second", "Third"):
        text = root / f"{label}.srt"
        text.write_text(f"1\n00:00:00,000 --> 00:00:58,000\n{label} track\n", encoding="ascii")
        additional.extend(["-i", str(text)])
    subprocess.run(["ffmpeg", "-loglevel", "error", "-i", str(media), *additional, "-map", "0",
                    "-map", "1:s", "-map", "2:s", "-c", "copy", str(tracks)], check=True)
    compare(root / "mouse", reference, player, tracks, "[Mouse]\nWheelUp=0;0;955;0",
            [("active", 0, 0), ("previous", 955, "shift-wheel-up"), ("back", 954, ord("S")),
             ("next", 954, ord("S")), ("reversed", 955, "shift-wheel-up"),
             ("off", 956, ord("W")), ("restored", 956, ord("W"))], renderer=renderer)
    source = root / "mouse/reference"
    for suffix in ("", "-source"):
        def image(name):
            return pixels(source / f"{name}{suffix}.png")
        assert len({image(key) for key in ("active", "previous", "next", "off")}) == 4
        assert image("active") == image("back") == image("reversed")


def verify_editor(root, player, media, renderer):
    sidecar = media.with_suffix(".srt")
    data = ("1\n00:00:10,000 --> 00:00:17,000\nFirst anchor\n\n"
            "2\n00:00:20,000 --> 00:00:26,000\nSecond caption\n").encode("utf-8-sig")
    sidecar.write_bytes(data)
    for frame in [False, True]:
        output = root / ("frame-entry" if frame else "time-entry")
        settings = "UseSubresync=0\n[Dialogs\\GoTo]\nLastTimeFmt=" + str(int(frame))
        capture(output, player, media, True, settings, "editor", renderer=renderer)
        assert sidecar.read_bytes() == data, "Editing changed the original subtitle file"
        images = {f.stem: pixels(f) for f in output.glob("*.png")}
        assert images["before"] == images["undo"]
        assert images["anchored"] == images["reset"]
        assert images["interpolated"] == images["second"]
        assert len(set(images.values())) == 3, images
        print(output.name, "cue anchor, interpolation, undo and unchanged sidecar passed")
    sidecar.unlink()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--reference", type=Path, default=ROOT / ".cache/baseline.exe")
    parser.add_argument("--player", type=Path, default=ROOT / "target/player/MPC-REDUX.exe")
    parser.add_argument("--output", type=Path)
    parser.add_argument("--editor-only", action="store_true")
    parser.add_argument("--renderer", choices=["mpcvr", "evr-cp"], default="mpcvr")
    args = parser.parse_args()
    renderer = {"mpcvr": 5, "evr-cp": 3}[args.renderer]
    with tempfile.TemporaryDirectory(prefix="redux-frames-") as tmp:
        # Each case launches a separate player copy. Pin both executables at
        # the start so a concurrent build cannot change the comparison.
        for name in ("player", "reference"):
            if name == "reference" and args.editor_only:
                continue
            source = getattr(args, name)
            pinned = Path(tmp) / name / source.name
            pinned.parent.mkdir()
            shutil.copyfile(source, pinned)
            print(name, sha256(pinned.read_bytes()).hexdigest(), flush=True)
            setattr(args, name, pinned)
        root = Path(tmp)
        if args.output:
            root = args.output.resolve()
            root.mkdir(parents=True)
        media = fixture(root)
        verify_editor(root, args.player, media, renderer)
        if args.editor_only:
            return
        check_mouse_selection(root, args.reference, args.player, media, renderer)
        placement = [("active", 0, 0), ("up", 1100, 0), ("left", 1102, 0),
                     ("reset", 1104, 0), ("larger", 1108, 0), ("smaller", 1107, 0),
                     ("off", 956, ord("W")), ("restored", 956, ord("W"))]
        compare(root / "embedded", args.reference, args.player, media, commands=placement, renderer=renderer)
        source = root / "embedded/reference"
        original = pixels(source / "active.png")
        assert len({original, pixels(source / "up.png"), pixels(source / "left.png")}) == 3
        assert pixels(source / "reset.png") == original
        assert pixels(source / "larger.png") != original
        assert pixels(source / "smaller.png") == original
        alternate = [("active", 0, 0), ("embedded", 954, ord("S")), ("sidecar", 954, ord("S")),
                     ("off", 956, ord("W")), ("restored", 956, ord("W")),
                     ("later", 24001, 0x71), ("earlier", 24000, 0x70)]
        srt = media.with_suffix(".srt")
        srt.write_bytes("1\n00:00:00,000 --> 00:00:58,000\nرحلة إلى الجزائر\nCafé à Alger\n".encode("cp1256"))
        compare(root / "sidecar", args.reference, args.player, media,
                f"SPDefaultStyle={STYLE}\nSubtitleDefaultCodePage=1256\nSubtitleAutoDetectCodePage=0\n"
                "SPOverridePlacement=1\nSPHorPos=42\nSPVerPos=74\nSubDelayInterval=10000", alternate,
                renderer=renderer)
        source = root / "sidecar/reference"
        assert pixels(source / "active.png") != pixels(source / "embedded.png")
        assert pixels(source / "sidecar.png") == pixels(source / "active.png")
        suffix = "-resumed" if renderer == 3 else ""
        # Check timing on the displayed image. The source snapshot has its own
        # composition path and is compared pixel for pixel with stock above.
        assert pixels(source / f"later{suffix}.png") == pixels(source / "off.png")
        assert pixels(source / f"earlier{suffix}.png") == pixels(source / "active.png")
        srt.unlink()
        media.with_suffix(".ass").write_text(
            "[Script Info]\nScriptType: v4.00+\nPlayResX: 960\nPlayResY: 540\n"
            "[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, "
            "OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, "
            "Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n"
            "Style: Default,Arial,40,&H00FFEE88,&H000000FF,&H00000000,&H60000000,-1,0,0,0,100,100,0,0,"
            "1,2,3,2,10,10,10,1\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, "
            "MarginV, Effect, Text\nDialogue: 0,0:00:00.00,0:00:58.00,Default,,0,0,0,,"
            "{\\pos(420,155)\\frz-7}Caption test\\N{\\i1}Café à Alger\n", encoding="utf-8-sig")
        compare(root / "authored", args.reference, args.player, media, renderer=renderer)
        assert pixels(root / "authored/reference/active.png") != pixels(root / "embedded/reference/active.png")
        media.with_suffix(".ass").unlink()
        check_selection(root, args.reference, args.player, media, renderer)
        print("All source and fullscreen pixel comparisons passed.")


if __name__ == "__main__":
    main()
