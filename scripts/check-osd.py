"""Verify the native player's Rust OSD using a muted, isolated video fixture."""
import argparse
from collections import Counter
import ctypes
import ctypes.wintypes as win
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

from smoke import ROOT, USER, dimensions, display_settings, wait_for, windows


def overlay(frame):
    found = []

    @ctypes.WINFUNCTYPE(win.BOOL, win.HWND, win.LPARAM)
    def child(hwnd, _):
        # WS_EX_LAYERED | WS_EX_TRANSPARENT on the native video view.
        if USER.GetWindowLongW(hwnd, -20) & 0x80020 == 0x80020 and USER.IsWindowVisible(hwnd):
            found.append(hwnd)
        return True

    USER.EnumChildWindows(frame, child, 0)
    return next(iter(found), None)


def pixels(hwnd, width, height):
    gdi = ctypes.windll.gdi32
    dc = USER.GetDC(hwnd)
    copy = gdi.CreateCompatibleDC(dc)
    bitmap = gdi.CreateCompatibleBitmap(dc, width, height)
    old = gdi.SelectObject(copy, bitmap)
    try:
        assert gdi.BitBlt(copy, 0, 0, width, height, dc, 0, 0, 0xcc0020)
        data = (ctypes.c_uint32 * (width * height))()
        assert gdi.GetBitmapBits(bitmap, ctypes.sizeof(data), data) == ctypes.sizeof(data)
        return data
    finally:
        gdi.SelectObject(copy, old)
        gdi.DeleteObject(bitmap)
        gdi.DeleteDC(copy)
        USER.ReleaseDC(hwnd, dc)


def exercise(folder, clip, palette, mode, output, fullscreen=False):
    folder.mkdir()
    exe = folder / "MPC-REDUX.exe"
    shutil.copy2(ROOT / "target/player/MPC-REDUX.exe", exe)
    exe.with_suffix(".ini").write_text(
        "; MPC-BE\n[Audio]\nMute=1\n[Settings]\n" + display_settings() +
        "KeepHistory=0\nWindowModeStartup=2\nSpecifiedWindowSize=960;540\n"
        "[OSD]\nShowOSD=1\nTransparent=0\nBorder=5\n", encoding="utf-16")
    prefs = folder / "MPC-REDUX" / "appearance.json"
    prefs.parent.mkdir()
    prefs.write_text(json.dumps({"appearance": {"palette": palette, "color_mode": mode}}))
    env = dict(os.environ, TEMP=str(folder), TMP=str(folder), LOCALAPPDATA=str(folder))
    env.pop("MPC_REDUX_CONFIG_DIR", None)
    proc = subprocess.Popen([exe, "/new", clip], cwd=folder, env=env)
    try:
        def frame_window():
            assert proc.poll() is None, proc.returncode
            return next((h for h, cls, title in windows(proc.pid)
                         if cls == "MPC-BE" and clip.name in title), None)

        frame = wait_for(frame_window, 25)
        time.sleep(.6)
        if fullscreen:
            ui = wait_for(lambda: next((h for h, cls, title in windows(proc.pid)
                                       if cls == "Zed::Window" and clip.name in title), None))
            initial = dimensions(ui)
            assert USER.PostMessageW(frame, 0x111, 830, 0)  # ID_VIEW_FULLSCREEN
            wait_for(lambda: dimensions(ui)[0] > initial[0])
            time.sleep(.6)
        USER.PostMessageW(frame, 0x111, 907, 0)  # ID_VOLUME_UP
        hwnd = wait_for(lambda: overlay(frame), 5)
        time.sleep(.2)
        width, height = dimensions(hwnd)
        data = pixels(hwnd, width, height)
        counts = Counter(v & 0xffffff for v in data)
        if output:
            output.mkdir(exist_ok=True, parents=True)
            subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "rawvideo", "-pix_fmt",
                            "bgr0", "-s", f"{width}x{height}", "-i", "-", "-vf",
                            "format=rgba,colorkey=0xff00ff:0.01:0", "-frames:v", "1",
                            str(output / f"{palette}-{mode}.png")], input=bytes(data), check=True)
        themes = [json.loads((ROOT / "ui-design-system/tokens" / name).read_text())[palette]
                  for name in ("themes.json", "theme-variants.json")]
        theme = next(t for t in themes if t["light"] == (mode == "light"))
        for key in ("raised", "accent", "text"):
            expected = int(theme[key][1:], 16)
            assert counts[expected] > 5, (key, theme[key], counts.most_common(8))
        # The surface extends all the way to the edge, even on legacy profiles.
        assert data[width // 2] & 0xffffff == int(theme["raised"][1:], 16)
        wait_for(lambda: not USER.IsWindowVisible(hwnd), 5)
        # Show the periodic timer, then combine it with the file name.
        assert USER.PostMessageW(frame, 0x111, 1043, 0)
        wait_for(lambda: USER.IsWindowVisible(hwnd), 4)
        one_line = dimensions(hwnd)[1]
        assert USER.PostMessageW(frame, 0x111, 1037, 0)
        wait_for(lambda: dimensions(hwnd)[1] > one_line, 4)
        # A user action must survive periodic updates and then give way to them.
        assert USER.PostMessageW(frame, 0x111, 907, 0)
        wait_for(lambda: dimensions(hwnd)[1] == height, 2)
        time.sleep(1.2)
        assert USER.IsWindowVisible(hwnd) and dimensions(hwnd)[1] == height
        wait_for(lambda: USER.IsWindowVisible(hwnd) and dimensions(hwnd)[1] > one_line, 5)
        for command in (1037, 1043):
            assert USER.PostMessageW(frame, 0x111, command, 0)
        wait_for(lambda: not USER.IsWindowVisible(hwnd), 4)
        print(palette, mode, "fullscreen" if fullscreen else "windowed", width, height,
              "palette, timeout, clock and message priority passed")
    finally:
        for h, cls, _ in windows(proc.pid):
            if cls == "Zed::Window":
                USER.PostMessageW(h, 0x10, 0, 0)
        try:
            proc.wait(8)
        except subprocess.TimeoutExpired:
            proc.terminate()
            proc.wait(10)
            raise
        assert proc.returncode == 0, proc.returncode


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="redux-osd-") as tmp:
        root = Path(tmp)
        clip = root / "sample.mkv"
        subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i",
                        "color=c=black:s=960x540:r=24:d=60", "-an", "-c:v", "libx264",
                        "-preset", "ultrafast", str(clip)], check=True)
        exercise(root / "dark", clip, "canopy", "dark", args.output)
        exercise(root / "light", clip, "ember", "light", args.output, fullscreen=True)
