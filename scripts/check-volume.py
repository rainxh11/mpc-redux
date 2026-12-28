"""Check GPUI volume wheel, menu and live step setting on an isolated player.

Windows only; requires ffmpeg, ffprobe, an already-built player and a
non-primary monitor. Set MPC_TEST_SECONDARY=1 before the interactive run.
Only the test player's windows receive messages. --fixture-only opens none.
"""
import argparse
import configparser
import ctypes
import ctypes.wintypes as win
import json
import os
from pathlib import Path
import re
import shutil
import socket
import subprocess
import tempfile
import time
import urllib.request

from smoke import (ROOT, USER, buttons, check_display, dimensions, display_settings,
                   secondary_display, wait_for, windows)

USER.SendMessageW.argtypes = [win.HWND, win.UINT, win.WPARAM, win.LPARAM]


def fixture(folder):
    clip = folder / "silent.mkv"
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i",
                    "color=c=black:size=640x360:rate=24:duration=180", "-an",
                    "-c:v", "libx264", "-preset", "ultrafast", str(clip)], check=True)
    probe = json.loads(subprocess.check_output(
        ["ffprobe", "-v", "error", "-show_entries", "stream=codec_type", "-of", "json", str(clip)],
        encoding="utf-8"))
    assert [s["codec_type"] for s in probe["streams"]] == ["video"], probe
    return clip


def exercise(folder, clip):
    exe = folder / "MPC-REDUX.exe"
    shutil.copy2(ROOT / "target/player/MPC-REDUX.exe", exe)
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    exe.with_suffix(".ini").write_text(
        f"; MPC-BE\n[Audio]\nMute=1\nVolume=37\n[Settings]\n{display_settings()}"
        "KeepHistory=0\nShowOSD=0\nVolumeStep=7\nWindowModeStartup=2\n"
        # Keep the rail visible at 225% scaling. Windows may dismiss a hover
        # flyout while the real pointer stays on the primary monitor.
        "SpecifiedWindowSize=2080;1350\n"
        f"[WebServer]\nEnableWebServer=1\nPort={port}\nLocalhostOnly=1\n"
        "[Video]\nVideoRenderer=5\n", encoding="utf-16")
    env = dict(os.environ, TEMP=str(folder), TMP=str(folder), LOCALAPPDATA=str(folder))
    proc = subprocess.Popen([str(exe), "/new", str(clip)], cwd=folder, env=env)
    try:
        def find(cls):
            assert proc.poll() is None, f"Player exited: {proc.returncode}"
            return next((h for h, c, title in windows(proc.pid) if c == cls and clip.name in title), None)

        frame = wait_for(lambda: find("MPC-BE"), 25)
        ui = wait_for(lambda: find("Zed::Window"), 25)
        check_display(frame, ui)

        def status():
            assert proc.poll() is None, proc.returncode
            try:
                with urllib.request.urlopen(f"http://127.0.0.1:{port}/variables.html", timeout=1) as response:
                    page = response.read()
                return tuple(int(re.search(rb'<p id="' + key + rb'">(-?\d+)</p>', page)[1])
                             for key in (b"volumelevel", b"muted", b"state"))
            except (OSError, TypeError):
                return None

        def matches(hwnd, label):
            check_display(frame, ui, hwnd)
            return [r for r in buttons(hwnd) if r["name"] == label or r["name"].startswith(label + " · ")]

        def lookup(hwnd, label):
            found = matches(hwnd, label)
            assert len(found) <= 1, (label, found)
            return found[0] if found else None

        def click(hwnd, label, nested=False):
            # A settings field and its text input may share the same label.
            item = (wait_for(lambda: matches(hwnd, label), 12)[0] if nested else
                    wait_for(lambda: lookup(hwnd, label), 12))
            width, height = dimensions(hwnd)
            x, y = round(item["x"] * width), round(item["y"] * height)
            assert 0 <= x < width and 0 <= y < height, (label, item)
            check_display(frame, ui, hwnd)
            point = x | (y << 16)
            for msg in (0x200, 0x201, 0x202):
                USER.SendMessageW(hwnd, msg, int(msg == 0x201), point)
            time.sleep(.2)

        def key(hwnd, vk):
            check_display(frame, ui, hwnd)
            assert USER.PostMessageW(hwnd, 0x100, vk, 1)
            assert USER.PostMessageW(hwnd, 0x101, vk, 0xc0000001)

        def wheel(delta, count=1):
            # Locate the actual GPUI volume slider, not the video surface.
            # Narrow layouts reveal the rail when the mute control is hovered.
            check_display(frame, ui)
            width, height = dimensions(ui)
            # Wake the auto-hidden transport after returning from Settings.
            # A single move to the previous position can be coalesced.
            for step in range(6):
                assert USER.PostMessageW(ui, 0x200, 0, (width // 2 + 8 * step) | ((height - 60) << 16))
                time.sleep(.05)
            volume = lookup(ui, "Volume")
            if not volume:
                mute = wait_for(lambda: lookup(ui, "Mute") or lookup(ui, "Unmute"))
                width, height = dimensions(ui)
                x, y = round(mute["x"] * width), round(mute["y"] * height)
                USER.SendMessageW(ui, 0x200, 0, x | (y << 16))
                volume = wait_for(lambda: lookup(ui, "Volume"), 8)
            width, height = dimensions(ui)
            x, y = round(volume["x"] * width), round(volume["y"] * height)
            assert 0 <= x < width and 0 <= y < height, volume
            point = win.POINT(x, y)
            assert USER.ClientToScreen(ui, ctypes.byref(point))
            check_display(frame, ui)
            USER.SendMessageW(ui, 0x200, 0, x | (y << 16))
            packed = (point.x & 0xffff) | ((point.y & 0xffff) << 16)
            # Send without waiting for status, UI refresh, or another frame.
            for _ in range(count):
                USER.SendMessageW(ui, 0x20a, (delta & 0xffff) << 16, packed)

        def expect(volume, muted):
            return wait_for(lambda: (s if (s := status()) and s[:2] == (volume, muted) else None), 12)

        expect(37, 1)
        wheel(120)
        expect(42, 1)  # Off-grid 37 rounds up to the next multiple of 7.
        wheel(-120, 3)
        expect(21, 1)
        print("Volume rail honored step 7 and all three consecutive wheel messages")

        key(ui, 0x5d)  # Apps key opens Player.
        wait_for(lambda: lookup(ui, "Volume · 21%"), 12)
        click(ui, "Volume · 21%")
        wait_for(lambda: lookup(ui, "Volume up"), 12)
        click(ui, "Volume up")
        expect(28, 1)
        click(ui, "Volume down")
        expect(21, 1)
        assert not matches(ui, "Unmute · Ctrl+M")
        click(ui, "Back")
        click(ui, "Unmute · Ctrl+M")
        expect(21, 0)
        click(ui, "Mute · Ctrl+M")
        expect(21, 1)
        key(ui, 0x1b)
        wait_for(lambda: not lookup(ui, "Volume up"), 12)
        print("Volume step commands and the player menu speaker followed native state")

        # Edit the native step through the same GPUI settings used by users.
        key(ui, ord("O"))
        dialog = wait_for(lambda: next((h for h, cls, title in windows(proc.pid)
                                        if cls == "Zed::Window" and title == "Settings"), None), 12)
        check_display(frame, ui, dialog)
        click(dialog, "Search all settings", nested=True)
        for ch in "Volume step":
            assert USER.PostMessageW(dialog, 0x102, ord(ch), 1)
        wait_for(lambda: lookup(dialog, "Volume step · 7"), 12)
        click(dialog, "Volume step · 7")
        wait_for(lambda: lookup(dialog, "Save"), 12)
        assert USER.PostMessageW(dialog, 0x102, ord("4"), 1)  # Initial value is selected.
        click(dialog, "Save")
        wait_for(lambda: any(r["name"] == "Volume step · 4" for r in buttons(dialog)), 12)
        USER.PostMessageW(dialog, 0x10, 0, 0)
        wait_for(lambda: not USER.IsWindow(dialog), 12)
        time.sleep(.6)
        wheel(120)
        expect(24, 1)  # Next multiple of the live step 4, without restart.
        wheel(-120, 3)
        expect(12, 1)
        print("Changed Volume step to 4 in Settings; rail immediately used the new step")
        USER.PostMessageW(ui, 0x10, 0, 0)
        assert proc.wait(15) == 0
        ini = configparser.ConfigParser(interpolation=None)
        ini.read(exe.with_suffix(".ini"), encoding="utf-8-sig")
        assert ini.getint("Settings", "VolumeStep") == 4
    finally:
        if proc.poll() is None:
            for hwnd, cls, _ in windows(proc.pid):
                if cls == "Zed::Window":
                    USER.PostMessageW(hwnd, 16, 0, 0)
            try:
                proc.wait(10)
            except subprocess.TimeoutExpired:
                proc.terminate()
                proc.wait()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fixture-only", action="store_true", help="Generate and probe media without opening windows")
    args = parser.parse_args()
    if not args.fixture_only:
        if os.environ.get("MPC_TEST_SECONDARY") != "1":
            parser.error("MPC_TEST_SECONDARY=1 and a secondary display are required")
        secondary_display()
    with tempfile.TemporaryDirectory(prefix="redux-volume-") as temp:
        folder = Path(temp)
        clip = fixture(folder)
        if args.fixture_only:
            print("Fixture has one silent video stream and no audio")
            return
        exercise(folder, clip)


if __name__ == "__main__":
    main()
