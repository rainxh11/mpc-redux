"""Exercise Window and Video frame controls on a secondary monitor with a disposable profile.

Windows only; requires ffmpeg, a built player and a connected secondary display.
All input is posted to the test player's own windows. Displayed-image captures
come from the native renderer, not the transparent GPUI overlay.
"""
import ctypes
from ctypes import wintypes
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import time

os.environ["MPC_TEST_SECONDARY"] = "1"
from smoke import (ROOT, USER, buttons, check_display, dimensions, display_settings,
                   secondary_display, wait_for, windows)


def fixture(folder):
    clip = folder / "pattern.mkv"
    subprocess.run([
        "ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i",
        "color=c=navy:s=640x360:r=1:d=180,"
        "drawgrid=w=80:h=60:t=4:c=white,"
        "drawbox=x=40:y=45:w=120:h=75:color=red:t=fill,"
        "drawbox=x=435:y=220:w=145:h=90:color=yellow:t=fill",
        "-an", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", str(clip),
    ], check=True)
    return clip


def run(folder, clip):
    exe = folder / "MPC-REDUX.exe"
    shutil.copy2(ROOT / "target/player/MPC-REDUX.exe", exe)
    ini = exe.with_suffix(".ini")
    ini.write_text(
        f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}"
        "KeepHistory=0\nShowOSD=0\nWindowModeStartup=2\nSpecifiedWindowSize=1152;864\n"
        f"SnapShotPath={folder}\\\nSnapShotExt=.png\n"
        "KeepAspectRatio=1\nAspectRatioX=0\nAspectRatioY=0\nOnTop=0\n"
        "[Video]\nVideoRenderer=5\n", encoding="utf-16")
    env = dict(os.environ, TEMP=str(folder), TMP=str(folder), LOCALAPPDATA=str(folder))
    proc = subprocess.Popen([str(exe), "/new", str(clip)], cwd=folder, env=env)
    try:
        def find(cls):
            assert proc.poll() is None, f"Player exited: {proc.returncode}"
            return next((h for h, c, title in windows(proc.pid)
                         if c == cls and clip.name in title), None)

        frame = wait_for(lambda: find("MPC-BE"), 20)
        ui = wait_for(lambda: find("Zed::Window"))
        check_display(ui, frame)

        def key(vk):
            check_display(ui, frame)
            scan = USER.MapVirtualKeyW(vk, 0) << 16
            assert USER.PostMessageW(ui, 0x100, vk, 1 | scan)
            assert USER.PostMessageW(ui, 0x101, vk, 0xc0000001 | scan)

        def lookup(name):
            entries = buttons(ui)
            matches = [b for b in entries if b["name"] == name or b["name"].startswith(name + " · ")]
            assert len(matches) <= 1, (name, entries)
            return matches[0] if matches else None

        def row(name):
            # Some rows are below the viewport. Scroll the panel using screen
            # coordinates in the panel itself, never moving the system cursor.
            for _ in range(18):
                check_display(ui, frame)
                entry = lookup(name)
                if entry and .08 <= entry["y"] <= .91 and 0 <= entry["x"] < 1:
                    width, height = dimensions(ui)
                    x, y = int(entry["x"] * width), int(entry["y"] * height)
                    for msg in (0x200, 0x201, 0x202):
                        assert USER.PostMessageW(ui, msg, int(msg == 0x201), x | (y << 16))
                        time.sleep(.08)
                    return
                entries = [b for b in buttons(ui) if .2 < b["y"] < .8 and 0 < b["x"] < 1]
                assert entries, (name, buttons(ui))
                width, height = dimensions(ui)
                point = wintypes.POINT(int(entries[-1]["x"] * width), int(height * .65))
                USER.ClientToScreen(ui, ctypes.byref(point))
                delta = 120 if entry and entry["y"] < .08 else -120
                USER.SendMessageW(ui, 0x20a, (delta & 0xffff) << 16,
                                  (point.x & 0xffff) | ((point.y & 0xffff) << 16))
                time.sleep(.15)
            raise AssertionError(f"Could not bring {name!r} into view")

        def open_menu(name):
            key(0x5d)  # Apps key opens Player / More.
            wait_for(lambda: lookup(name))
            row(name)

        def window_command(group, command):
            open_menu("Window")
            wait_for(lambda: lookup(group))
            row(group)
            wait_for(lambda: lookup(command))
            row(command)

        def panel():
            open_menu("Video frame")
            wait_for(lambda: lookup("Aspect ratio"))

        def capture(name):
            check_display(ui, frame)
            # ID_FILE_AUTOSAVE_DISPLAY uses GetDisplayedImage, unlike F5's
            # source-frame snapshot, and does not capture GPUI's overlay.
            assert USER.PostMessageW(frame, 0x111, 996, 0)
            path = wait_for(lambda: next(folder.glob("*_snapshot_*.png"), None), 20)
            def complete():
                try:
                    return path.read_bytes().endswith(b"IEND\xaeB\x60\x82")
                except PermissionError:
                    return False  # The renderer is still writing this file.

            wait_for(complete, 20)
            dest = path.rename(folder / (name + ".png"))
            return subprocess.check_output(["ffmpeg", "-v", "error", "-i", str(dest),
                                            "-vf", "scale=160:90", "-pix_fmt", "rgb24",
                                            "-f", "rawvideo", "-"])

        # Allow the graph to start before opening the framing controls.
        time.sleep(2)
        window_command("Always on top", "Always")
        wait_for(lambda: USER.GetWindowLongW(ui, -20) & 8)
        window_command("Always on top", "Never")
        wait_for(lambda: not (USER.GetWindowLongW(ui, -20) & 8))
        window_command("Window size", "200%")
        wait_for(lambda: dimensions(ui) == (1280, 720))
        check_display(ui, frame)
        panel()
        row("Aspect ratio")
        wait_for(lambda: lookup("4:3"))
        row("4:3")  # Native ID_ASPECTRATIO_4_3 = 851.
        panel()
        row("Aspect ratio")
        selected = wait_for(lambda: lookup("4:3"))
        assert selected["selected"] is True, selected
        row("Video frame")
        row("Pan and scan")
        wait_for(lambda: lookup("Increase size"))
        row("Reset pan and scan")  # ID_VIEW_RESET = 861.
        before = capture("before")
        for _ in range(8):
            row("Increase size")  # ID_VIEW_INCSIZE = 862.
        after = capture("after")
        assert len(before) == len(after) == 160 * 90 * 3
        changed = sum(abs(a - b) for a, b in zip(before, after)) / len(before)
        assert changed > 3, f"Pan-and-scan size did not change displayed image: {changed:.2f}"
        row("Reset pan and scan")
        reset = capture("reset")
        restored = sum(abs(a - b) for a, b in zip(before, reset)) / len(before)
        assert restored < changed * .5, (changed, restored)
        key(0x1b)
        wait_for(lambda: not lookup("Reset pan and scan"))
        open_menu("Window")
        wait_for(lambda: lookup("Always on top"))
        row("Compact")
        time.sleep(.5)
        USER.PostMessageW(ui, 16, 0, 0)
        assert proc.wait(15) == 0
        settings = ini.read_text(encoding="utf-8-sig")
        for setting in ("AspectRatioX=4", "AspectRatioY=3", "ControlState=3", "HideCaptionMenu=2"):
            assert re.search(rf"(?m)^{setting}\s*$", settings), setting
        print(f"4:3 persisted; displayed pan/scan changed {changed:.2f}, reset difference {restored:.2f}")
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait()


def main():
    secondary_display()  # Guard before creating media or starting the player.
    with tempfile.TemporaryDirectory(prefix="video-frame-") as temp:
        folder = Path(temp)
        run(folder, fixture(folder))


if __name__ == "__main__":
    main()
