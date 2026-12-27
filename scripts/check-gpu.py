"""Exercise the real GPU chip with hardware and software decoder profiles.

Requires Windows, ffmpeg and H.264 hardware decode support. Optional --sample
adds a hardware-decodable HEVC video. Uses isolated profiles and captures
only the GPUI window, never the desktop around it.
"""
import argparse
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile
import time

from smoke import ROOT, USER, check_display, dimensions, display_settings, wait_for, windows

capture = runpy.run_path(str(Path(__file__).with_name("check-startup.py")))["capture"]


def inspect(ui, label, expected, output):
    width, height = dimensions(ui)
    scale = USER.GetDpiForWindow(ui) / 96
    assert width / scale >= 640 and height / scale >= 320
    inset = 24 if width / scale >= 800 else 16
    pixels = capture(ui, width, height)

    def region(left, right, radius):
        for y in range(round((36 - radius) * scale), round((36 + radius) * scale)):
            for x in range(round((inset + left) * scale), round((inset + right) * scale)):
                i = ((height - y) * width + width - x) * 4
                yield pixels[i:i+3]

    # The white CC glyph prevents a hidden transport from passing a negative
    # check. The adjacent Canopy chip has a solid mint background.
    cc = sum(min(rgb) > 200 for rgb in region(94, 118, 12))
    fill = sum(g > 200 and g > r + 48 and b > r + 20
               for b, g, r in region(130, 192, 14))
    print(label, "CC pixels", cc, "GPU fill pixels", fill, flush=True)
    if output:
        subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "bgra",
                        "-s", f"{width}x{height}", "-i", "-", "-frames:v", "1",
                        "-update", "1", str(output / f"{label}.png")], input=pixels, check=True)
    assert cc > 10 * scale ** 2, f"{label}: missing CC button"
    if expected:
        assert fill > 300 * scale ** 2, f"{label}: no GPU chip. Check hardware decode support"
    else:
        assert fill < 10 * scale ** 2, f"{label}: stale GPU chip during software playback"


def check(root, files, hardware, output, renderer):
    app = root / ("accelerated" if hardware else "software")
    app.mkdir()
    exe = app / "MPC-REDUX.exe"
    shutil.copy2(ROOT / "target/player/MPC-REDUX.exe", exe)
    exe.with_suffix(".ini").write_text(
        f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}KeepHistory=0\nShowOSD=0\n"
        "WindowModeStartup=2\nSpecifiedWindowSize=1298;729\n"
        f"[Filters\\MPC Video Decoder]\nHw_H264={int(hardware)}\nHw_HEVC={int(hardware)}\n"
        + (f"[Video]\nVideoRenderer={renderer}\n" if renderer else ""), encoding="utf-16")
    env = dict(os.environ, TEMP=str(app), TMP=str(app), LOCALAPPDATA=str(app))
    proc = subprocess.Popen([exe, "/new", *files], cwd=app, env=env)
    try:
        def find(cls, name=""):
            assert proc.poll() is None, proc.returncode
            return next((h for h, c, title in windows(proc.pid) if cls == c and name in title), None)

        ui = wait_for(lambda: find("Zed::Window", files[0].name), 25)
        frame = wait_for(lambda: find("MPC-BE"), 15)

        def verify(label, accelerated):
            time.sleep(1)
            USER.PostMessageW(frame, 0x111, 888, 0)  # pause to keep the controls visible
            # A fixed physical startup size can select the compact toolbar at
            # high DPI. Measure the GPU chip only where CC is also visible.
            scale = USER.GetDpiForWindow(ui) / 96
            width, height = dimensions(ui)
            if width / scale < 640 or height / scale < 320:
                assert USER.SetWindowPos(ui, 0, 0, 0, round(720 * scale), round(405 * scale), 0x16)
            time.sleep(.6)
            check_display(ui, frame)
            inspect(ui, label, accelerated, output)

        verify(app.name, hardware)
        for index in range(1, len(files)):
            USER.PostMessageW(frame, 0x111, 920, 0)
            wait_for(lambda: find("Zed::Window", files[index].name), 25)
            verify("fallback" if index == 1 else "hevc", index != 1)
        for index in reversed(range(len(files) - 1)):
            USER.PostMessageW(frame, 0x111, 919, 0)
            wait_for(lambda: find("Zed::Window", files[index].name), 25)
            verify("restored" if index == 0 else "fallback-back", index == 0)
        USER.PostMessageW(ui, 16, 0, 0)
        assert proc.wait(15) == 0
        saved = exe.with_suffix(".ini").read_text(encoding="utf-8-sig").splitlines()
        assert f"VideoRenderer={renderer or 3}" in saved, "Unexpected saved renderer"
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sample", type=Path)
    parser.add_argument("--renderer", choices=["evr-cp", "mpcvr"],
                        help="Override the default renderer and verify that the choice is preserved")
    parser.add_argument("--output", type=Path, help="Optional new directory for control captures")
    args = parser.parse_args()
    renderer = {"evr-cp": 3, "mpcvr": 5}.get(args.renderer)
    if args.output:
        args.output.mkdir()
    with tempfile.TemporaryDirectory(prefix="redux-decoder-") as tmp:
        root = Path(tmp)
        h264, ffv1 = root / "a-h264.mkv", root / "b-ffv1.mkv"
        for file, encoder in [(h264, ["libx264", "-preset", "ultrafast"]), (ffv1, ["ffv1"])]:
            subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i",
                            "color=black:size=1280x720:rate=24:duration=20",
                            "-an", "-c:v", *encoder, str(file)], check=True)
        check(root, [h264], False, args.output, renderer)
        files = [h264, ffv1]
        if args.sample:
            files.append(args.sample.resolve(strict=True))
        check(root, files, True, args.output, renderer)


if __name__ == "__main__":
    main()
