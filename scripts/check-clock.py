"""Check the GPUI playback clock, menu and saved native settings on Windows.

Requires ffmpeg, ffprobe, a built target/player binary and a connected
non-primary display. Set MPC_TEST_SECONDARY=1 before the interactive run.
Only the isolated player's own windows receive messages. --fixture-only opens
no player or window and generates a video with no audio stream.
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


def fixture(root):
    clip = root / "clock.mkv"
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i",
                    "color=c=black:size=640x360:rate=24:duration=180", "-an",
                    "-c:v", "libx264", "-preset", "ultrafast", str(clip)], check=True)
    probe = json.loads(subprocess.check_output(
        ["ffprobe", "-v", "error", "-show_entries", "stream=codec_type", "-of", "json", str(clip)],
        encoding="utf-8"))
    assert [s["codec_type"] for s in probe["streams"]] == ["video"], probe
    return clip


def persisted(profile, remaining, milliseconds):
    config = configparser.ConfigParser(interpolation=None)
    config.read(profile, encoding="utf-8-sig")
    actual = (config.getboolean("Settings", "RemainingTime"),
              config.getboolean("Settings", "ShowMilliseconds"))
    assert actual == (remaining, milliseconds), ("saved profile", actual)


def exercise(root, clip, restart):
    exe = root / "MPC-REDUX.exe"
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    profile = exe.with_suffix(".ini")
    if not restart:
        shutil.copy2(ROOT / "target/player/MPC-REDUX.exe", exe)
        profile.write_text(
            f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}"
            "KeepHistory=0\nShowOSD=0\nRemainingTime=0\nShowMilliseconds=0\n"
            "WindowModeStartup=2\nSpecifiedWindowSize=1152;864\n"
            f"[WebServer]\nEnableWebServer=1\nPort={port}\nLocalhostOnly=1\n"
            "[Video]\nVideoRenderer=5\n", encoding="utf-16")
    else:
        # The previous player saved its full profile. Reuse that port rather
        # than rewriting the INI and accidentally changing the tested settings.
        config = configparser.ConfigParser(interpolation=None)
        config.read(profile, encoding="utf-8-sig")
        port = config.getint("WebServer", "Port")
    env = dict(os.environ, TEMP=str(root), TMP=str(root), LOCALAPPDATA=str(root))
    proc = subprocess.Popen([str(exe), "/new", str(clip), "/startpos", "00:00:17"], cwd=root, env=env)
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
                             for key in (b"state", b"position", b"duration", b"muted"))
            except (OSError, TypeError):
                return None

        def rows():
            check_display(frame, ui)
            return buttons(ui)

        def lookup(label):
            found = [r for r in rows() if r["name"] == label or r["name"].startswith(label + " · ")]
            assert len(found) <= 1, (label, found)
            return found[0] if found else None

        def clock():
            found = [r for r in rows() if r["name"].startswith("Playback time ")]
            assert len(found) <= 1, found
            return found[0] if found else None

        def click(item, right=False):
            width, height = dimensions(ui)
            x, y = round(item["x"] * width), round(item["y"] * height)
            assert 0 <= x < width and 0 <= y < height, item
            check_display(frame, ui)
            point = x | (y << 16)
            messages = (0x200, 0x204, 0x205) if right else (0x200, 0x201, 0x202)
            for msg in messages:
                USER.SendMessageW(ui, msg, 2 if msg == 0x204 else 1 if msg == 0x201 else 0, point)
            time.sleep(.2)

        def toggle_state(label, expected):
            script = r'''
            Add-Type -AssemblyName UIAutomationClient
            $root = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]::new([long]__HWND__))
            $label = '__LABEL__'
            $all = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants,
                [System.Windows.Automation.Condition]::TrueCondition)
            $match = @($all | Where-Object { $_.Current.Name -eq $label -or $_.Current.Name.StartsWith($label + ' · ') })
            if ($match.Count -eq 1) {
                $pattern = $null
                if ($match[0].TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$pattern)) {
                    [int]$pattern.Current.ToggleState
                }
            }
            '''
            def state():
                check_display(frame, ui)
                value = subprocess.check_output(["powershell.exe", "-NoProfile", "-NonInteractive", "-Command",
                    script.replace("__HWND__", str(ui)).replace("__LABEL__", label.replace("'", "''"))],
                    encoding="utf-8", timeout=10).strip()
                return value == ("1" if expected else "0")
            wait_for(state, 12)

        def expect_clock(remaining, milliseconds):
            # Compare the actual accessible readout against native position and
            # duration, with the graph paused to avoid sampling races.
            pattern = re.compile(r"^Playback time (- )?(\d+:\d{2}(?::\d{2})?(?:\.\d{3})?) / "
                                 r"(\d+:\d{2}(?::\d{2})?(?:\.\d{3})?)$")
            def millis(stamp):
                parts = stamp.split(":")
                seconds = float(parts.pop())
                for power, value in enumerate(reversed(parts), start=1):
                    seconds += int(value) * 60 ** power
                return round(seconds * 1000)
            def matched():
                item, native = clock(), status()
                if not item or not native or native[0] != 1:
                    return None
                text = item["name"].replace("\u2066", "").replace("\u2069", "")
                match = pattern.fullmatch(text)
                if not match or bool(match[1]) != remaining:
                    return None
                position, duration = match[2], match[3]
                if ("." in position) != milliseconds or ("." in duration) != milliseconds:
                    return None
                tolerance = 300 if milliseconds else 1200
                target = native[2] - native[1] if remaining else native[1]
                return item if (abs(millis(position) - target) <= tolerance and
                                abs(millis(duration) - native[2]) <= tolerance) else None
            return wait_for(matched, 15)

        def open_menu():
            click(wait_for(clock), right=True)
            wait_for(lambda: lookup("Show milliseconds"), 12)
            wait_for(lambda: lookup("Show remaining time"), 12)

        def dismiss():
            check_display(frame, ui)
            USER.PostMessageW(ui, 0x100, 0x1b, 1)
            USER.PostMessageW(ui, 0x101, 0x1b, 0xc0000001)
            wait_for(lambda: not lookup("Show milliseconds"), 12)

        wait_for(lambda: (s if (s := status()) and s[0] == 2 and s[1] >= 17000 and
                          s[2] >= 179000 and s[3] == 1 else None), 25)
        USER.PostMessageW(frame, 0x111, 888, 0)  # Pause for deterministic readouts.
        wait_for(lambda: (s if (s := status()) and s[0] == 1 else None), 12)
        if not restart:
            expect_clock(False, False)
            click(wait_for(clock))  # Left press toggles the native remaining-time setting.
            expect_clock(True, False)
            open_menu()
            toggle_state("Show remaining time", True)
            toggle_state("Show milliseconds", False)
            click(wait_for(lambda: lookup("Show milliseconds")))
            toggle_state("Show milliseconds", True)
            click(wait_for(lambda: lookup("Show remaining time")))
            toggle_state("Show remaining time", False)
            dismiss()
            expect_clock(False, True)
            open_menu()
            click(wait_for(lambda: lookup("Show remaining time")))
            toggle_state("Show remaining time", True)
            dismiss()
            expect_clock(True, True)
        else:
            expect_clock(True, True)
            open_menu()
            toggle_state("Show remaining time", True)
            toggle_state("Show milliseconds", True)
            click(wait_for(lambda: lookup("Show remaining time")))
            toggle_state("Show remaining time", False)
            click(wait_for(lambda: lookup("Show milliseconds")))
            toggle_state("Show milliseconds", False)
            dismiss()
            expect_clock(False, False)
        USER.PostMessageW(ui, 0x10, 0, 0)
        assert proc.wait(15) == 0
        persisted(profile, not restart, not restart)
    finally:
        if proc.poll() is None:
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
    with tempfile.TemporaryDirectory(prefix="redux-clock-") as temp:
        root = Path(temp)
        clip = fixture(root)
        if args.fixture_only:
            print("Fixture has one silent video stream and no audio")
            return
        exercise(root, clip, restart=False)
        exercise(root, clip, restart=True)
        print("Playback clock left/right click, menu toggles and saved settings across restart passed")


if __name__ == "__main__":
    main()
