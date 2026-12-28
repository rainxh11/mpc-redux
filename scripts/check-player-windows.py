"""Exercise the shell window and renderer lifetime on the secondary display."""
import argparse
import ctypes as c
from ctypes import wintypes as w
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

from smoke import ROOT, USER, buttons, check_display, dimensions, display_settings, secondary_display, windows, wait_for

USER.GetWindow.restype = w.HWND
USER.GetDC.restype = w.HDC
USER.ReleaseDC.argtypes = (w.HWND, w.HDC)
GDI = c.windll.gdi32
GDI.GetPixel.argtypes = (w.HDC, c.c_int, c.c_int)


def red_frame(ui):
    check_display(ui)
    width, height = dimensions(ui)
    point = w.POINT(width // 4, height // 2)
    assert USER.ClientToScreen(ui, c.byref(point))
    c.windll.dwmapi.DwmFlush()
    assert USER.WindowFromPoint(point) == ui, "Test window is obscured"
    dc = USER.GetDC(None)
    try:
        color = GDI.GetPixel(dc, point.x, point.y)
        assert color != -1
        return color & 255 > 180 and (color >> 8) & 255 < 60 and color >> 16 < 60
    finally:
        USER.ReleaseDC(None, dc)


def check_button():
    bar = USER.FindWindowW("Shell_SecondaryTrayWnd", None)
    assert bar, "Enable the taskbar on the second monitor"
    check_display(bar)
    matches = [row["name"] for row in buttons(bar) if "mpc-redux" in row["name"].lower()
               or "window-test.mkv" in row["name"].lower()]
    print("Explorer", matches, flush=True)
    assert matches, "Missing player button on the secondary taskbar"


def run(root, player, movie, action, explorer):
    exe = root / "MPC-REDUX.exe"
    shutil.copyfile(player, exe)
    exe.with_suffix(".ini").write_text(
        f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}KeepHistory=0\nShowOSD=0\n"
        "WindowModeStartup=2\nSpecifiedWindowSize=1280;720\nUseWin7TaskBar=1\nTrayIcon=0\n"
        "[Video]\nVideoRenderer=5\n", encoding="utf-16")
    env = dict(os.environ, TEMP=str(root), TMP=str(root), LOCALAPPDATA=str(root), APPDATA=str(root))
    env.pop("MPC_REDUX_CONFIG_DIR", None)
    proc = subprocess.Popen([exe, "/new", movie], cwd=root, env=env)
    try:
        def find(name):
            assert proc.poll() is None
            return next((h for h, cls, title in windows(proc.pid) if cls == name), None)

        start = time.monotonic()
        while not (ui := find("Zed::Window")):
            assert time.monotonic() - start < 15
            time.sleep(.002)
        first = USER.GetWindow(ui, 4)
        frame = wait_for(lambda: find("MPC-BE"))
        check_display(ui, frame)
        time.sleep(.55)
        print("First owner", first, "renderer", frame, "shell styles",
              hex(USER.GetWindowLongW(ui, -20)), hex(USER.GetWindowLongW(frame, -20)), flush=True)
        assert first == frame, "Player was already visible before its owner was set"

        def check_shell():
            assert USER.IsWindowVisible(ui)
            assert USER.GetWindow(ui, 4) == frame
            assert USER.GetWindowLongW(ui, -20) & 0x40080 == 0x40000
            assert USER.GetWindowLongW(frame, -20) & 0x40080 == 0x80
            if explorer:
                check_button()

        check_shell()
        if action == "file":
            USER.PostMessageW(ui, 0x112, 0xf020, 0)  # SC_MINIMIZE
            wait_for(lambda: USER.IsIconic(ui) and not USER.IsWindowVisible(frame))
            check_shell()
            USER.PostMessageW(ui, 0x112, 0xf120, 0)  # SC_RESTORE
            wait_for(lambda: not USER.IsIconic(ui) and USER.IsWindowVisible(frame))
            check_display(ui, frame)
            check_shell()
        wait_for(lambda: red_frame(ui))
        if action == "caption":
            inset = round(22 * USER.GetDpiForWindow(ui) / 96)
            point = w.POINT(dimensions(ui)[0] - inset, inset)
            assert USER.ClientToScreen(ui, c.byref(point))
            xy = (point.x & 0xffff) | ((point.y & 0xffff) << 16)
            for dx in (6, 4, 2, 0):
                USER.PostMessageW(ui, 0xa0, 20, xy + dx)  # HTCLOSE
                time.sleep(.08)
        start = time.monotonic()
        if action == "file":
            USER.PostMessageW(frame, 0x111, 804, 0)  # ID_FILE_CLOSEMEDIA
        elif action == "caption":
            USER.PostMessageW(ui, 0xa1, 20, xy)
            USER.PostMessageW(ui, 0xa2, 20, xy)
        else:
            USER.PostMessageW(ui, 16, 0, 0)  # WM_CLOSE
        previous = None
        while time.monotonic() - start < 4:
            state = (bool(USER.IsWindowVisible(ui)), bool(USER.IsWindowVisible(frame)))
            assert state != (False, True), "Video was left visible after the player disappeared"
            if state != previous:
                print(action, round((time.monotonic() - start) * 1000, 1), "ms, controls/video", state, flush=True)
                previous = state
            if state == (action == "file", False):
                break
            time.sleep(.002)
        else:
            raise AssertionError(f"{action} did not retire the expected windows")
        if action == "file":
            wait_for(lambda: not red_frame(ui))
            check_shell()
            assert not USER.IsWindowVisible(frame)
            USER.PostMessageW(ui, 16, 0, 0)
        assert proc.wait(15) == 0
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--player", type=Path, default=ROOT / "target/player/MPC-REDUX.exe")
    parser.add_argument("--explorer", action="store_true", help="Inspect the secondary taskbar via UI Automation")
    args = parser.parse_args()
    os.environ["MPC_TEST_SECONDARY"] = "1"
    secondary_display()
    with tempfile.TemporaryDirectory(prefix="redux-window-") as folder:
        path = Path(folder)
        clip = path / "window-test.mkv"
        subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i", "color=red:s=960x540:r=24:d=60",
                        "-an", "-c:v", "libx264", "-preset", "ultrafast", str(clip)], check=True)
        for close in ["file", "quit", "caption"]:
            run(path, args.player, clip, close, args.explorer)
