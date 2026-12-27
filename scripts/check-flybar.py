"""Check the GPUI flybar and native pin preference on an isolated Windows player."""
import argparse
import ctypes
from ctypes import wintypes
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile
import time

from smoke import ROOT, USER, dimensions, wait_for, windows

capture = runpy.run_path(str(ROOT / "scripts/check-startup.py"))["capture"]
# Logical distances of button centers from the right edge.
LOCK, SETTINGS, PROPERTIES, FULLSCREEN, MINIMIZE, MAXIMIZE, CLOSE = (266, 222, 186, 142, 106, 70, 34)


def exercise(root, mode):
    exe = root / "MPC-REDUX.exe"
    profile = exe.with_suffix(".ini")
    if mode != "restart":
        keys = '[Commands2]\nCommandMod0=815 3 9 "" 5 0 0 0\n' if mode == "rebound" else ""
        profile.write_text(
            "; MPC-BE\n[Audio]\nMute=1\n[Settings]\nKeepHistory=0\nShowOSD=0\n"
            "WindowModeStartup=2\nSpecifiedWindowSize=1298;729\n"
            f"HideCaptionMenu={0 if mode == 'normal' else 2}\n"
            f"UseFlybar={int(mode != 'disabled')}\nUseFlybarOnTop={int(mode in ('normal', 'disabled'))}\n"
            "[Video]\nVideoRenderer=5\n" + keys, encoding="utf-16")
    env = dict(os.environ, TEMP=str(root), TMP=str(root), LOCALAPPDATA=str(root))
    proc = subprocess.Popen([exe, "/new", root / "black.mkv"], cwd=root, env=env)
    try:
        def find(name):
            assert proc.poll() is None, proc.returncode
            return next((h for h, c, t in windows(proc.pid) if c == "Zed::Window" and name in t), None)

        ui = wait_for(lambda: find("black.mkv"), 25)
        # Allow the native video surface to finish its initial placement
        # before synthetic moves, which Windows coalesces during resizing.
        time.sleep(1.8)
        scale = USER.GetDpiForWindow(ui) / 96

        def key(code):
            scan = USER.MapVirtualKeyW(code, 0) << 16
            USER.PostMessageW(ui, 0x100, code, 1 | scan)
            USER.PostMessageW(ui, 0x101, code, 0xc0000001 | scan)
            time.sleep(.45)

        def mouse(right, y=26, click=False):
            # TrackMouseEvent checks the real pointer on repaint. Move only
            # our test window so that point agrees with the requested strip,
            # away from every control. Never move the user's cursor.
            if mode in ("hover", "disabled") or (mode == "restart" and right == CLOSE):
                cursor = wintypes.POINT()
                assert USER.GetCursorPos(ctypes.byref(cursor))
                top = cursor.y - round((66 if y < 88 else 128) * scale)
                left = cursor.x - round(90 * scale)
                assert USER.SetWindowPos(ui, 0, left, top, 0, 0, 0x15)
                time.sleep(.2)
            xy = dimensions(ui)[0] - round(right * scale) + (round(y * scale) << 16)
            for dx in (6, 4, 2, 0):
                USER.PostMessageW(ui, 0x200, 0, xy + dx)
                time.sleep(.08)
            if click:
                USER.PostMessageW(ui, 0x201, 1, xy)
                USER.PostMessageW(ui, 0x202, 0, xy)
                time.sleep(.4)

        def inspect(expected):
            time.sleep(.3)
            w, h = dimensions(ui)
            pixels = capture(ui, w, h)

            def bright(right):
                count = 0
                for y in range(round(12 * scale), round(40 * scale)):
                    for x in range(w - round((right+14)*scale), w - round((right-14)*scale)):
                        i = (y * w + x) * 4
                        count += max(pixels[i:i+3]) > 155
                return count

            counts = [bright(x) for x in (SETTINGS, PROPERTIES, FULLSCREEN, MINIMIZE, MAXIMIZE, CLOSE)]
            print(mode, "flybar" if expected else "hidden", counts, flush=True)
            # Normal mode has its own caption buttons on the right.
            if expected:
                assert min(counts) >= 5 * scale**2, counts
            else:
                assert max(counts[:3]) < 5 * scale**2, counts

        def dialog(button, title):
            mouse(button, click=True)
            h = wait_for(lambda: find(title), 6)
            assert USER.GetWindow(h, 4) == ui
            USER.PostMessageW(h, 16, 0, 0)
            wait_for(lambda: not USER.IsWindow(h))
            time.sleep(.3)

        if mode == "rebound":
            key(9)
            settings = wait_for(lambda: find("Settings"), 6)
            assert USER.GetWindow(settings, 4) == ui
            USER.PostMessageW(settings, 16, 0, 0)
            wait_for(lambda: not USER.IsWindow(settings))
            inspect(False)
        elif mode == "keyboard":
            # Keep physical mouse tracking separate from keyboard input. A
            # real move here legitimately switches GPUI back to pointer mode.
            assert USER.SetWindowPos(ui, 0, 0, 0, 0, 0, 0x15)
            time.sleep(.3)
            original = dimensions(ui)
            inspect(False)
            key(9)  # Tab reveals the unpinned bar and focuses the lock.
            inspect(True)
            key(13)
            assert dimensions(ui) == original, "Enter also triggered fullscreen"
            key(27)
            mouse(120, 150)
            inspect(True)
            key(ord("H"))
            inspect(False)
            mouse(210, 130)
            inspect(True)
        elif mode == "hover":
            mouse(120, 150)
            inspect(False)
            mouse(120)
            inspect(True)
            mouse(120, 150)
            inspect(False)
            mouse(LOCK, click=True)
            mouse(120, 150)
            time.sleep(2.7)
            inspect(True)
        elif mode == "disabled":
            mouse(120)
            inspect(False)
        elif mode == "normal":
            mouse(120)
            inspect(False)
            original = dimensions(ui)
            key(13)
            wait_for(lambda: dimensions(ui)[0] > original[0])
            inspect(True)
            mouse(FULLSCREEN, click=True)
            wait_for(lambda: dimensions(ui) == original)
            inspect(False)
        else:
            mouse(120, 150)
            inspect(True)
            dialog(SETTINGS, "Settings")
            dialog(PROPERTIES, "File properties")
            mouse(MAXIMIZE, click=True)
            wait_for(lambda: USER.IsZoomed(ui))
            mouse(MAXIMIZE, click=True)
            wait_for(lambda: not USER.IsZoomed(ui))
            mouse(MINIMIZE, click=True)
            wait_for(lambda: USER.IsIconic(ui))
            USER.ShowWindowAsync(ui, 9)
            wait_for(lambda: not USER.IsIconic(ui))
            time.sleep(.4)
            mouse(LOCK, click=True)
            mouse(120, 150)
            inspect(False)
            mouse(CLOSE, click=True)
        if mode != "restart":
            USER.PostMessageW(ui, 16, 0, 0)
        assert proc.wait(12) == 0
        if mode in ("hover", "restart", "keyboard"):
            saved = profile.read_text(encoding="utf-8-sig").splitlines()
            assert f"UseFlybarOnTop={int(mode != 'restart')}" in saved
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, default=ROOT / "target/player/MPC-REDUX.exe")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="redux-flybar-") as tmp:
        root = Path(tmp)
        shutil.copy2(args.exe, root / "MPC-REDUX.exe")
        subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i",
                        "color=black:size=1280x720:rate=24:duration=60", "-an",
                        "-c:v", "libx264", "-preset", "ultrafast", root / "black.mkv"], check=True)
        for mode in ("keyboard", "rebound", "hover", "restart", "disabled", "normal"):
            exercise(root, mode)


if __name__ == "__main__":
    main()
