"""Exercise the live renderer menu on a secondary display with an isolated profile.

Windows only. Requires ffmpeg, a built player and a secondary monitor. Messages
are sent only to the test player's windows. EVR Custom Presenter is required for
the statistics, tearing test and frame-time correction commands.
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

from smoke import (ROOT, USER, buttons, check_display, dimensions, display_settings,
                   secondary_display, wait_for, windows)


def fixture(folder):
    clip = folder / "renderer-pattern.mkv"
    subprocess.run([
        "ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i",
        "color=c=navy:s=640x360:r=24:d=180,drawgrid=w=80:h=60:t=3:c=white,"
        "drawbox=x=40:y=45:w=120:h=75:color=red:t=fill",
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
        "Stereo3DMode=0\nStereo3DSwapLeftRight=0\n"
        # VIDRNDT_EVR_CP = 3 (VideoSettings.h), not MPC Video Renderer = 5.
        "[Video]\nVideoRenderer=3\nFrameTimeCorrection=0\n", encoding="utf-16")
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
            matches = [b for b in buttons(ui) if b["name"] == name or b["name"].startswith(name + " · ")]
            assert len(matches) <= 1, (name, matches)
            return matches[0] if matches else None

        def row(name):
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
                visible = [b for b in buttons(ui) if .2 < b["y"] < .8 and 0 < b["x"] < 1]
                assert visible, (name, buttons(ui))
                width, height = dimensions(ui)
                point = wintypes.POINT(int(visible[-1]["x"] * width), int(height * .65))
                USER.ClientToScreen(ui, ctypes.byref(point))
                delta = 120 if entry and entry["y"] < .08 else -120
                USER.SendMessageW(ui, 0x20a, (delta & 0xffff) << 16,
                                  (point.x & 0xffff) | ((point.y & 0xffff) << 16))
                time.sleep(.15)
            raise AssertionError(f"Could not bring {name!r} into view")

        def renderer(stereo=False):
            key(0x5d)  # Apps key opens Player / More.
            wait_for(lambda: lookup("Window"))
            row("Video renderer")
            wait_for(lambda: lookup("Display statistics"))
            if stereo:
                row("Stereo 3D")
                wait_for(lambda: lookup("Mono"))

        def state(name, expected, stereo=False):
            renderer(stereo)
            wait_for(lambda: (entry if (entry := lookup(name)) and entry["selected"] is expected else None))
            key(0x1b)
            wait_for(lambda: not lookup(name))

        def activate(name, stereo=False):
            renderer(stereo)
            row(name)
            key(0x1b)
            wait_for(lambda: not lookup(name))

        def native(command, count=1):
            check_display(ui, frame)
            for _ in range(count):
                assert USER.PostMessageW(frame, 0x111, command, 0)
                time.sleep(.15)

        # The supported renderer commands become enabled when the graph loads.
        time.sleep(2)
        renderer()
        wait_for(lambda: (entry if (entry := lookup("Display statistics")) and
                          entry["selected"] is False else None))
        row("Display statistics")  # ID_VIEW_DISPLAYSTATS = 1042.
        key(0x1b)
        wait_for(lambda: not lookup("Display statistics"))
        state("Display statistics", True)
        # EVR cycles four statistics modes; native commands independently
        # advance the remaining three modes back to off.
        native(1042, 3)
        state("Display statistics", False)

        state("Tearing test", False)
        activate("Tearing test")  # ID_VIEW_TEARING_TEST = 1041.
        state("Tearing test", True)
        native(1041)
        state("Tearing test", False)

        state("Frame time correction", False)
        activate("Frame time correction")  # ID_VIEW_ENABLEFRAMETIMECORRECTION = 1053.
        state("Frame time correction", True)
        activate("Mono", stereo=True)  # ID_STEREO3D_MONO = 1111.
        state("Mono", True, stereo=True)
        state("Swap left and right", False, stereo=True)
        activate("Swap left and right", stereo=True)  # ID_STEREO3D_SWAP_LEFTRIGHT = 1120.
        state("Swap left and right", True, stereo=True)

        USER.PostMessageW(ui, 16, 0, 0)
        assert proc.wait(15) == 0
        settings = ini.read_text(encoding="utf-8-sig")
        for setting in ("VideoRenderer=3", "FrameTimeCorrection=1", "Stereo3DMode=1",
                        "Stereo3DSwapLeftRight=1"):
            assert re.search(rf"(?m)^{setting}\s*$", settings), setting
        print("Renderer statistics, tearing test, frame timing and stereo controls passed")
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait()


def main():
    if os.environ.get("MPC_TEST_SECONDARY") != "1":
        raise RuntimeError("Set MPC_TEST_SECONDARY=1 to permit this interactive test")
    secondary_display()  # Fail before media creation or launching the player.
    with tempfile.TemporaryDirectory(prefix="renderer-menu-") as temp:
        folder = Path(temp)
        run(folder, fixture(folder))


if __name__ == "__main__":
    main()
