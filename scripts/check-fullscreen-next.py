"""Check actual desktop pixels after replacing a graph without leaving fullscreen."""
import argparse
import ctypes as c
from ctypes import wintypes as w
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

from smoke import ROOT, USER, buttons, check_display, dimensions, display_settings, wait_for, windows

USER.GetDC.restype = w.HDC
USER.ReleaseDC.argtypes = (w.HWND, w.HDC)
GDI = c.windll.gdi32
GDI.GetPixel.argtypes = (w.HDC, c.c_int, c.c_int)


def click_next(ui):
    width, height = dimensions(ui)
    def next_button():
        USER.PostMessageW(ui, 0x200, 0, int(time.monotonic() * 70) % 140 | (height // 2 << 16))
        time.sleep(.2)
        return next((row for row in buttons(ui)
                     if row["name"].startswith(("Next playlist item", "Next chapter"))), None)
    row = wait_for(next_button, 20)
    point = round(row["x"] * width) | (round(row["y"] * height) << 16)
    for message in (0x200, 0x201, 0x202):
        assert USER.PostMessageW(ui, message, int(message == 0x201), point)
        time.sleep(.1)


def run(root, player, renderer, episodes, windowed):
    exe = root / "MPC-REDUX.exe"
    shutil.copyfile(player, exe)
    exe.with_suffix(".ini").write_text(
        f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}KeepHistory=0\nShowOSD=0\n"
        f"WindowModeStartup=2\nSpecifiedWindowSize=960;540\n[Video]\nVideoRenderer={renderer}\n",
        encoding="utf-16")
    files = episodes or []
    fixtures = [("red", "640x360"), ("lime", "800x600"), ("blue", "800x600")]
    for color, size in [] if episodes else fixtures:
        files.append(root / (color + ".mkv"))
        subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i", f"color={color}:s={size}:d=40",
                        "-an", "-c:v", "libx264", "-preset", "ultrafast", str(files[-1])], check=True)
    env = dict(os.environ, LOCALAPPDATA=str(root), APPDATA=str(root), TEMP=str(root), TMP=str(root))
    env.pop("MPC_REDUX_CONFIG_DIR", None)
    proc = subprocess.Popen([exe, "/new", *files], cwd=root, env=env)
    try:
        def find(cls, index):
            assert proc.poll() is None
            return next((h for h, k, title in windows(proc.pid)
                         if cls == k and files[index].name in title), None)

        ui = wait_for(lambda: find("Zed::Window", 0), 20)
        frame = wait_for(lambda: find("MPC-BE", 0))
        normal = dimensions(ui)
        if windowed:
            assert USER.SetWindowPos(ui, 0, 50, 50, 2200, 1280, 0x14)
        else:
            assert USER.PostMessageW(frame, 0x111, 830, 0)
        wait_for(lambda: dimensions(ui)[0] > normal[0])
        time.sleep(.6)
        full = dimensions(ui)
        for command, index in [(0, 0), (922, 1), (922, 2), (919, 1)]:
            if episodes and command == 922:
                for _ in range(3):
                    assert USER.PostMessageW(frame, 0x111, command, 0)
                    time.sleep(1)
                click_next(ui)
            elif command:
                assert USER.PostMessageW(frame, 0x111, command, 0)
            wait_for(lambda: find("Zed::Window", index))
            wait_for(lambda: find("MPC-BE", index))
            check_display(ui, frame)
            time.sleep(5 if episodes else 1)
            assert dimensions(ui) == full, "Player changed size"
            p = w.POINT(full[0] // 2, full[1] // 2)
            assert USER.ClientToScreen(ui, c.byref(p))
            assert USER.WindowFromPoint(p) == ui, "Player is obscured"
            dc = USER.GetDC(None)
            try:
                if episodes:
                    for attempt in range(3):
                        samples = [GDI.GetPixel(dc, p.x + x*full[0]//14, p.y + y*full[1]//10)
                                   for x in range(-4, 5) for y in range(-3, 4)]
                        print(renderer, files[index].name, full, len(set(samples)), "colors", hex(samples[0]), USER.IsWindowVisible(frame), flush=True)
                        if len(set(samples)) > 3:
                            break
                        time.sleep(2)
                    assert len(set(samples)) > 3, "Blank frame"
                    continue
                color = GDI.GetPixel(dc, p.x, p.y)
            finally:
                USER.ReleaseDC(None, dc)
            rgb = [(color >> shift) & 255 for shift in (0, 8, 16)]
            print(renderer, files[index].name, full, rgb, flush=True)
            assert rgb[index] > 140 and sum(rgb) - rgb[index] < 110, "Wrong displayed frame"
    finally:
        if proc.poll() is None:
            for hwnd, name, title in windows(proc.pid):
                if name == "Zed::Window":
                    USER.PostMessageW(hwnd, 16, 0, 0)
            try:
                proc.wait(8)
            except subprocess.TimeoutExpired:
                proc.terminate()
                proc.wait()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--player", type=Path, default=ROOT / "target/player/MPC-REDUX.exe")
    parser.add_argument("--renderer", type=int, choices=[3, 5], default=5)
    parser.add_argument("--episodes", type=Path, nargs=3, help="Three episodes with four chapters each")
    parser.add_argument("--windowed", action="store_true", help="Also exercise the same-size windowed case on a 4K desktop")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="redux-fullscreen-") as directory:
        run(Path(directory), args.player, args.renderer, args.episodes, args.windowed)
