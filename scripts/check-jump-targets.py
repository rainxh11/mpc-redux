"""Check Alt+G's Jump to menu and chapter selection on a secondary display.

Requires Windows, ffmpeg, ffprobe and an already-built target/player binary.
Set MPC_TEST_SECONDARY=1 and connect a secondary display before running.
Only the isolated player's windows receive messages; no desktop input or
clipboard is used. --fixture-only creates and probes media without a window.
"""
import argparse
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
CHAPTERS = [(0, 30000, "Chapter Alpha"), (30000, 60000, "Chapter Beta"),
            (60000, 90000, "Chapter Gamma")]


def fixture(root):
    metadata = root / "chapters.ffmeta"
    metadata.write_text(";FFMETADATA1\n" + "".join(
        f"[CHAPTER]\nTIMEBASE=1/1000\nSTART={start}\nEND={end}\ntitle={name}\n"
        for start, end, name in CHAPTERS), encoding="utf-8")
    clip = root / "chapters.mkv"
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i",
                    "color=c=0x203040:size=640x360:rate=24:duration=90",
                    "-f", "ffmetadata", "-i", str(metadata), "-map", "0:v:0",
                    "-map_chapters", "1", "-an", "-c:v", "libx264", "-preset", "ultrafast",
                    "-g", "24", str(clip)], check=True)
    probe = json.loads(subprocess.check_output(
        ["ffprobe", "-v", "error", "-show_entries",
         "stream=codec_type:chapter=start_time,end_time:chapter_tags=title", "-of", "json", str(clip)],
        encoding="utf-8"))
    assert [s["codec_type"] for s in probe["streams"]] == ["video"], probe
    actual = [(round(float(c["start_time"]) * 1000), round(float(c["end_time"]) * 1000),
               c["tags"]["title"]) for c in probe["chapters"]]
    assert actual == CHAPTERS, actual
    return clip


def exercise(root, clip):
    app = root / "app"
    app.mkdir()
    exe = app / "MPC-REDUX.exe"
    shutil.copy2(ROOT / "target/player/MPC-REDUX.exe", exe)
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    exe.with_suffix(".ini").write_text(
        f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}"
        "KeepHistory=0\nShowOSD=0\nWindowModeStartup=2\nSpecifiedWindowSize=1152;864\n"
        f"[WebServer]\nEnableWebServer=1\nPort={port}\nLocalhostOnly=1\n"
        "[Video]\nVideoRenderer=5\n", encoding="utf-16")
    env = dict(os.environ, TEMP=str(root), TMP=str(root), LOCALAPPDATA=str(root))
    proc = subprocess.Popen([str(exe), "/new", str(clip)], cwd=app, env=env)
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

        def command(value):
            check_display(frame, ui)
            assert USER.PostMessageW(frame, 0x111, value, 0)

        def rows():
            check_display(frame, ui)
            return buttons(ui)

        def row(label):
            found = [r for r in rows() if r["name"] == label or r["name"].startswith(label + " · ")]
            assert len(found) <= 1, (label, found)
            return found[0] if found else None

        def selected(label):
            wait_for(lambda: (item if (item := row(label)) and item["selected"] is True else None), 12)
            for _, _, other in CHAPTERS:
                item = row(other)
                assert item and item["selected"] is (other == label), (label, rows())

        def click(label):
            width, height = dimensions(ui)
            for _ in range(14):
                item = row(label)
                if item and .10 <= item["y"] <= .92:
                    break
                anchor = item or row("Jump to")
                point = win.POINT(round((anchor["x"] if anchor else .5) * width), height // 2)
                assert USER.ClientToScreen(ui, ctypes.byref(point))
                delta = 120 if item and item["y"] < .10 else -120
                check_display(frame, ui)
                USER.SendMessageW(ui, 0x20a, (delta & 0xffff) << 16,
                                  (point.x & 0xffff) | ((point.y & 0xffff) << 16))
                time.sleep(.15)
            else:
                raise AssertionError(f"Could not scroll {label!r} into view")
            x, y = round(item["x"] * width), round(item["y"] * height)
            assert 0 <= x < width and 0 <= y < height, (label, item)
            check_display(frame, ui)
            point = x | (y << 16)
            for msg in (0x200, 0x201, 0x202):
                USER.SendMessageW(ui, msg, int(msg == 0x201), point)
            time.sleep(.3)

        def open_jump():
            command(1002)  # ID_MENU_JUMPTO, the native Alt+G command.
            wait_for(lambda: row("Jump to"), 12)
            assert not any(title == "Settings" for _, _, title in windows(proc.pid)), windows(proc.pid)
            for _, _, label in CHAPTERS:
                wait_for(lambda: row(label), 12)

        wait_for(lambda: (s if (s := status()) and s[0] == 2 and s[2] >= 89000 and s[3] == 1 else None), 25)
        command(888)  # Pause to make chapter selection and position stable.
        wait_for(lambda: (s if (s := status()) and s[0] == 1 else None))
        open_jump()
        selected("Chapter Alpha")
        click("Chapter Beta")
        at = wait_for(lambda: (s if (s := status()) and s[0] == 1 and abs(s[1] - 30000) < 1500 else None), 15)
        open_jump()
        selected("Chapter Beta")
        # The open Jump to menu must follow native navigation, not retain the
        # row selected by the previous click.
        command(922)  # ID_NAVIGATE_SKIPFORWARD seeks to the next chapter.
        after = wait_for(lambda: (s if (s := status()) and s[0] == 1 and abs(s[1] - 60000) < 1500 else None), 15)
        selected("Chapter Gamma")
        print("Alt+G opened Jump to; selected chapter followed UI seek and native next chapter:", at[1], after[1], "ms")
        USER.PostMessageW(ui, 0x10, 0, 0)
        assert proc.wait(15) == 0
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fixture-only", action="store_true", help="Create and verify media without opening windows")
    args = parser.parse_args()
    if not args.fixture_only:
        if os.environ.get("MPC_TEST_SECONDARY") != "1":
            parser.error("MPC_TEST_SECONDARY=1 and a secondary display are required")
        secondary_display()
    with tempfile.TemporaryDirectory(prefix="redux-jump-targets-") as temp:
        root = Path(temp)
        clip = fixture(root)
        if args.fixture_only:
            print("Fixture has one silent video and three titled chapters at 0, 30 and 60 seconds")
            return
        exercise(root, clip)


if __name__ == "__main__":
    main()
