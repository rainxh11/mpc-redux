"""Exercise playlist editing with disposable local files on a secondary display.

Windows only. Set MPC_TEST_SECONDARY=1 explicitly, connect a secondary display,
and provide ffmpeg and a built player. Input targets only this player's windows.
"""
import ctypes
from ctypes import wintypes
import hashlib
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


NAMES = ("Charlie.mkv", "Alpha.mkv", "Bravo.mkv", "Delta.mkv")


def fixture(folder):
    first = folder / NAMES[0]
    subprocess.run([
        "ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i",
        "color=c=navy:s=320x180:r=1:d=30,drawgrid=w=40:h=30:t=2:c=white",
        "-an", "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p", str(first),
    ], check=True)
    paths = [first]
    for name in NAMES[1:]:
        paths.append(folder / name)
        shutil.copyfile(first, paths[-1])
    return paths


def digest(paths):
    return {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in paths}


def run(folder, paths):
    exe = folder / "MPC-REDUX.exe"
    shutil.copy2(ROOT / "target/player/MPC-REDUX.exe", exe)
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    exe.with_suffix(".ini").write_text(
        f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}"
        "KeepHistory=0\nShowOSD=0\nWindowModeStartup=2\nSpecifiedWindowSize=1152;864\n"
        "[Video]\nVideoRenderer=3\n"
        f"[WebServer]\nEnableWebServer=1\nPort={port}\nLocalhostOnly=1\n"
        '[Commands2]\nCommandMod0=824 3 7b "" 5 0 0 0\n', encoding="utf-16")
    original_files = digest(paths)
    env = dict(os.environ, TEMP=str(folder), TMP=str(folder), LOCALAPPDATA=str(folder))
    proc = subprocess.Popen([str(exe), "/new", *map(str, paths)], cwd=folder, env=env)
    try:
        def find(cls):
            assert proc.poll() is None, f"Player exited: {proc.returncode}"
            return next((h for h, c, title in windows(proc.pid)
                         if c == cls and paths[0].name in title), None)

        frame = wait_for(lambda: find("MPC-BE"), 20)
        ui = wait_for(lambda: find("Zed::Window"))
        check_display(ui, frame)

        def status():
            try:
                with urllib.request.urlopen(f"http://127.0.0.1:{port}/variables.html", timeout=1) as response:
                    page = response.read()
                match = re.search(rb'<p id="state">(-?\d+)</p>', page)
                return int(match[1]) if match else None
            except OSError:
                return None

        def key(vk):
            check_display(ui, frame)
            scan = USER.MapVirtualKeyW(vk, 0) << 16
            assert USER.PostMessageW(ui, 0x100, vk, 1 | scan)
            assert USER.PostMessageW(ui, 0x101, vk, 0xc0000001 | scan)

        def lookup(name):
            found = [b for b in buttons(ui) if b["name"] == name or b["name"].startswith(name + " · ")]
            assert len(found) <= 1, (name, found)
            return found[0] if found else None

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

        def order():
            names = [entry["name"] for entry in buttons(ui)
                     if entry["name"].startswith("Item options · ")]
            return [name.removeprefix("Item options · ") for name in names]

        def expect(expected):
            wait_for(lambda: order() == list(expected), 15)

        def selected(expected):
            def matches():
                entries = buttons(ui)
                names = [entry["name"].removeprefix("Item options · ") for entry in entries
                         if entry["name"].startswith("Item options · ")]
                rows = [entry for entry in entries if entry["name"].split(" · ")[0] in names]
                actual = {entry["name"].split(" · ")[0] for entry in rows if entry["selected"] is True}
                return len(rows) == len(names) and actual == set(expected)
            wait_for(matches, 15)

        def options():
            row("Playlist options")
            wait_for(lambda: lookup("Sort by name"))

        def command(name):
            options()
            row(name)
            wait_for(lambda: lookup("Playlist options"))

        def item(name, action):
            row("Item options · " + name)
            wait_for(lambda: lookup(action))
            row(action)
            wait_for(lambda: lookup("Playlist options"))

        wait_for(lambda: status() == 2, 20)
        # Keep the first item active while exercising the other entries.
        assert USER.PostMessageW(frame, 0x111, 888, 0)  # ID_PLAY_PAUSE
        wait_for(lambda: status() == 1)
        key(0x7b)  # Playlist command 824, rebound to F12 in this profile.
        wait_for(lambda: lookup("Playlist options"))
        expect(NAMES)
        item("Alpha.mkv", "Move down")
        expect(("Charlie.mkv", "Bravo.mkv", "Alpha.mkv", "Delta.mkv"))
        item("Alpha.mkv", "Move up")
        expect(NAMES)
        command("Sort by name")
        expect(("Alpha.mkv", "Bravo.mkv", "Charlie.mkv", "Delta.mkv"))
        command("Reverse order")
        expect(("Delta.mkv", "Charlie.mkv", "Bravo.mkv", "Alpha.mkv"))
        command("Randomize order")
        wait_for(lambda: len(order()) == len(NAMES) and set(order()) == set(NAMES))

        options()
        shuffle = wait_for(lambda: lookup("Shuffle"))
        before = shuffle["selected"]
        assert isinstance(before, bool), shuffle
        row("Shuffle")
        wait_for(lambda: (entry if (entry := lookup("Shuffle")) and entry["selected"] is not before else None))
        row("Shuffle")
        wait_for(lambda: (entry if (entry := lookup("Shuffle")) and entry["selected"] is before else None))
        row("Playlist")
        wait_for(lambda: lookup("Playlist options"))

        item("Bravo.mkv", "Remove from playlist")
        wait_for(lambda: len(order()) == 3 and set(order()) == set(NAMES) - {"Bravo.mkv"})
        assert find("Zed::Window") and status() == 1, "Removing a non-playing item changed playback"

        command("Sort by name")
        expect(("Alpha.mkv", "Charlie.mkv", "Delta.mkv"))

        # Search highlights matches while retaining the complete playlist.
        key(0x72)
        wait_for(lambda: lookup("Search playlist"))
        assert USER.PostMessageW(ui, 0x102, ord("a"), 1)
        expect(("Alpha.mkv", "Charlie.mkv", "Delta.mkv"))
        selected(("Alpha.mkv",))
        key(0x72)  # Next search result, without starting playback.
        selected(("Charlie.mkv",))
        key(0x0d)  # Enter in search advances, rather than playing.
        selected(("Delta.mkv",))
        assert find("Zed::Window") and status() == 1, "Search changed playback"
        key(0x1b)  # Clear search and retain the list selection.
        selected(("Delta.mkv",))
        expect(("Alpha.mkv", "Charlie.mkv", "Delta.mkv"))

        # Navigate the focused list and play a different item with Enter.
        key(0x24)  # Home
        selected(("Alpha.mkv",))
        key(0x28)  # Down
        selected(("Charlie.mkv",))
        key(0x23)  # End
        selected(("Delta.mkv",))
        key(0x26)  # Up
        selected(("Charlie.mkv",))
        key(0x23)
        selected(("Delta.mkv",))
        key(0x0d)
        wait_for(lambda: any(c == "Zed::Window" and "Delta.mkv" in title
                             for _, c, title in windows(proc.pid)), 20)
        wait_for(lambda: status() == 2, 20)
        assert USER.PostMessageW(frame, 0x111, 888, 0)
        wait_for(lambda: status() == 1)
        key(0x7b)
        wait_for(lambda: lookup("Playlist options"))
        key(0x24)
        selected(("Alpha.mkv",))

        # Rename the playlist label only; the media file must remain untouched.
        key(0x71)  # F2
        wait_for(lambda: lookup("Playlist entry name"))
        key(0x24)  # Start of the existing label.
        for _ in "Alpha.mkv":
            key(0x2e)
        for ch in "Renamed Alpha":
            assert USER.PostMessageW(ui, 0x102, ord(ch), 1)
        key(0x0d)
        expect(("Renamed Alpha", "Charlie.mkv", "Delta.mkv"))
        assert digest(paths) == original_files

        # Exercise both cancellation paths. Never click the destructive button.
        for cancel in ("button", "escape"):
            row("Item options · Renamed Alpha")
            wait_for(lambda: lookup("Delete files from disk…"))
            row("Delete files from disk…")
            wait_for(lambda: lookup("Delete 1 file from disk?"))
            assert lookup(str(folder / "Alpha.mkv")) and lookup("Delete files")
            if cancel == "button":
                row("Cancel")
            else:
                key(0x1b)
            expect(("Renamed Alpha", "Charlie.mkv", "Delta.mkv"))
            assert digest(paths) == original_files

        command("Select all")
        selected(("Renamed Alpha", "Charlie.mkv", "Delta.mkv"))
        command("Invert selection")
        selected(())
        key(0x23)  # Select the playing item, then invert to select only the others.
        selected(("Delta.mkv",))
        command("Invert selection")
        selected(("Renamed Alpha", "Charlie.mkv"))
        key(0x2e)  # Delete selected entries, leaving the playing item.
        expect(("Delta.mkv",))
        assert status() == 1 and any(c == "Zed::Window" and "Delta.mkv" in title
                                    for _, c, title in windows(proc.pid))

        options()
        row("Clear playlist")
        wait_for(lambda: lookup("Playlist options"))
        row("Playlist options")  # Cancel confirmation through its back action.
        wait_for(lambda: lookup("Sort by name"))
        row("Playlist")
        expect(("Delta.mkv",))
        options()
        row("Clear playlist")
        wait_for(lambda: lookup("Playlist options"))
        row("Clear playlist")  # Confirm; only playlist entries should disappear.
        wait_for(lambda: lookup("Playlist options") and not order())
        assert digest(paths) == original_files, "Playlist editing changed source files"

        USER.PostMessageW(ui, 16, 0, 0)
        assert proc.wait(15) == 0
        assert digest(paths) == original_files
        print("Playlist editing, keyboard navigation, search, rename and clear passed; files unchanged")
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait()


def main():
    if os.environ.get("MPC_TEST_SECONDARY") != "1":
        raise RuntimeError("Set MPC_TEST_SECONDARY=1 to run this secondary-display-only test")
    secondary_display()  # Fail before creating media or launching the player.
    with tempfile.TemporaryDirectory(prefix="playlist-edit-") as temp:
        folder = Path(temp)
        run(folder, fixture(folder))


if __name__ == "__main__":
    main()
