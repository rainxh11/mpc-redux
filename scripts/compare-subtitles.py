"""Compare native subtitle composition and presentation in both player builds.

Use a clean MPC-BE executable from scripts/native-build.ps1 as --reference.
Run against the same Windows monitor and renderer. No desktop capture or system
key presses are involved. Every command targets one of our own child processes.
"""
import argparse
from hashlib import sha256
import os
from pathlib import Path
import runpy
import shutil
import struct
import subprocess
import tempfile
import time

from smoke import ROOT, USER, wait_for, windows, dimensions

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


def pixels(image):
    rgb = subprocess.check_output(["ffmpeg", "-loglevel", "error", "-i", str(image),
                                   "-pix_fmt", "rgb24", "-f", "rawvideo", "-"])
    width, height = struct.unpack(">II", image.read_bytes()[16:24])
    assert len(rgb) == width * height * 3
    return width, height, sha256(rgb).hexdigest()


def capture(folder, binary, media, redux, profile="", commands=None):
    folder.mkdir()
    exe = folder / binary.name
    shutil.copyfile(binary, exe)
    ini = (f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\nSnapShotPath={folder}\\\nSnapShotExt=.png\n"
           "SnapShotSubtitles=1\nShowOSD=0\nEnableSubtitles=1\nKeepHistory=0\n"
           f"PrioritizeExternalSubtitles=1\n{profile}\n[Video]\nVideoRenderer=5\n")
    exe.with_suffix(".ini").write_text(ini, encoding="utf-16")
    env = dict(os.environ, TEMP=str(folder), TMP=str(folder), LOCALAPPDATA=str(folder))
    proc = subprocess.Popen([str(exe), "/new", str(media)], env=env, cwd=folder)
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

        def snapshot(name, displayed=False):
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
            key(ord("H"))
            wait_for(lambda: not controls_visible(ui), 3)
            time.sleep(.3)
            snapshot("window-hidden", True)
            assert pixels(folder / "window-controls.png") == pixels(folder / "window-hidden.png"), (
                "Hiding the windowed transport moved the caption")
            key(13)
        else:
            command(830)
        wait_for(lambda: dimensions(ui) != before)
        time.sleep(.65)
        if redux:
            wait_for(lambda: controls_visible(ui), 3)
        snapshot("controls", True)
        if redux:
            key(ord("H"))
            wait_for(lambda: not controls_visible(ui), 3)
            time.sleep(.3)
        fullscreen = dimensions(ui)
        for name, action, vk in commands or [("active", 0, 0), ("off", 956, ord("W")), ("restored", 956, ord("W"))]:
            if action:
                if redux and vk:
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
        USER.PostMessageW(ui, 16, 0, 0)
        assert proc.wait(12) == 0
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait()


def compare(folder, reference, player, media, profile="", commands=None):
    folder.mkdir()
    original = folder / "reference"
    port = folder / "redux"
    capture(original, reference, media, False, profile, commands)
    capture(port, player, media, True, profile, commands)
    for image in sorted(original.glob("*.png")):
        expected = pixels(image)
        actual = pixels(port / image.name)
        print(folder.name, image.stem, expected[:2], expected[2][:12], actual[:2], actual[2][:12], flush=True)
        assert expected == actual, f"{folder.name}/{image.name} differs"
    assert pixels(port / "controls.png") == pixels(port / "active.png"), (
        "Hiding the GPUI transport moved the caption")
    for suffix in ["", "-source"]:
        on = pixels(original / f"active{suffix}.png")
        off = pixels(original / f"off{suffix}.png")
        assert on != off, f"No subtitle pixels in reference {folder.name}/{suffix}"
        assert on == pixels(original / f"restored{suffix}.png"), "Toggling subtitles changed the image"


def verify_editor(root, player, media):
    sidecar = media.with_suffix(".srt")
    data = ("1\n00:00:10,000 --> 00:00:17,000\nFirst anchor\n\n"
            "2\n00:00:20,000 --> 00:00:26,000\nSecond caption\n").encode("utf-8-sig")
    sidecar.write_bytes(data)
    for frame in [False, True]:
        output = root / ("frame-entry" if frame else "time-entry")
        settings = "UseSubresync=0\n[Dialogs\\GoTo]\nLastTimeFmt=" + str(int(frame))
        capture(output, player, media, True, settings, "editor")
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
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="redux-frames-") as tmp:
        root = Path(tmp)
        if args.output:
            root = args.output.resolve()
            root.mkdir(parents=True)
        media = fixture(root)
        verify_editor(root, args.player, media)
        if args.editor_only:
            return
        placement = [("active", 0, 0), ("up", 1100, 0), ("left", 1102, 0),
                     ("reset", 1104, 0), ("larger", 1108, 0), ("smaller", 1107, 0),
                     ("off", 956, ord("W")), ("restored", 956, ord("W"))]
        compare(root / "embedded", args.reference, args.player, media, commands=placement)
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
                "SPOverridePlacement=1\nSPHorPos=42\nSPVerPos=74\nSubDelayInterval=10000", alternate)
        source = root / "sidecar/reference"
        assert pixels(source / "active.png") != pixels(source / "embedded.png")
        assert pixels(source / "sidecar.png") == pixels(source / "active.png")
        assert pixels(source / "later.png") == pixels(source / "off.png")
        assert pixels(source / "earlier.png") == pixels(source / "active.png")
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
        compare(root / "authored", args.reference, args.player, media)
        assert pixels(root / "authored/reference/active.png") != pixels(root / "embedded/reference/active.png")
        media.with_suffix(".ass").unlink()
        bitmap_fixture(media)
        compare(root / "bitmap", args.reference, args.player, media)
        assert pixels(root / "bitmap/reference/active.png") != pixels(root / "embedded/reference/active.png")
        print("All source and fullscreen pixel comparisons passed.")


if __name__ == "__main__":
    main()
