"""Check the GPUI disc menu and native folder picker on a secondary monitor.

Set MPC_TEST_SECONDARY=1 explicitly. Requires the built player, ffmpeg, WSL
Ubuntu and dvdauthor/spumux as documented by check-dvd.py. Uses an isolated
player copy and synthetic DVD. No physical disc or image is opened.
"""
import argparse
import ctypes
import ctypes.wintypes as win
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile
import time

from smoke import (ROOT, USER, buttons, check_display, dimensions, display_settings,
                   secondary_display, wait_for, windows)

author = runpy.run_path(str(Path(__file__).with_name("check-dvd.py")))["author"]
USER.GetWindow.restype = win.HWND


def matching(rows, name):
    return [row for row in rows if row["name"] == name or row["name"].startswith(name + " · ")]


def verify_tracks(rows, audio):
    names = [r["name"] for r in rows if r["name"].startswith(("Off", "English", "French"))]
    if audio:
        assert len(names) == 2 and "2 ch" in names[0] and "1 ch" in names[1], names
    else:
        assert names == ["Off", "English", "French"], names


def self_test():
    assert len(matching([{"name": "Open disc · Ctrl+D"}], "Open disc")) == 1
    assert not matching([{"name": "Open disc image…"}], "Open disc")
    verify_tracks([{"name": "English · 2 ch"}, {"name": "French · 1 ch"}], True)
    verify_tracks([{"name": n} for n in ("Off", "English", "French")], False)
    try:
        verify_tracks([{"name": "English"}], True)
    except AssertionError:
        pass
    else:
        raise AssertionError("Incomplete track list accepted")
    print("Synthetic menu and track checks passed")


def exercise(folder, disc, binary):
    if os.environ.get("MPC_TEST_SECONDARY") != "1":
        raise RuntimeError("MPC_TEST_SECONDARY=1 is required")
    secondary_display()
    exe = folder / "MPC-REDUX.exe"
    shutil.copy2(binary, exe)
    exe.with_suffix(".ini").write_text(
        f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}"
        "KeepHistory=0\nShowOSD=0\nWindowModeStartup=2\nSpecifiedWindowSize=1152;864\n"
        f"[DVD]\nDVDPath={disc}\nStartMainTitle=1\n[Video]\nVideoRenderer=3\n", encoding="utf-16")
    env = dict(os.environ, TEMP=str(folder), TMP=str(folder), LOCALAPPDATA=str(folder))
    proc = subprocess.Popen([str(exe), "/new"], cwd=folder, env=env)
    try:
        def find(cls=None, title=None):
            assert proc.poll() is None, f"Player exited: {proc.returncode}"
            return next((h for h, c, t in windows(proc.pid)
                         if (cls is None or c == cls) and (title is None or t == title)), None)

        frame = wait_for(lambda: find("MPC-BE"), 20)
        ui = wait_for(lambda: find("Zed::Window", "MPC-REDUX"), 20)
        check_display(frame, ui)

        def key(vk):
            check_display(ui, frame)
            scan = USER.MapVirtualKeyW(vk, 0) << 16
            assert USER.PostMessageW(ui, 0x100, vk, 1 | scan)
            assert USER.PostMessageW(ui, 0x101, vk, 0xc0000001 | scan)

        def click(name):
            check_display(ui, frame)
            rows = buttons(ui)
            candidates = matching(rows, name)
            assert len(candidates) == 1, (name, [row["name"] for row in rows])
            width, height = dimensions(ui)
            x, y = int(candidates[0]["x"] * width), int(candidates[0]["y"] * height)
            assert 0 <= x < width and 0 <= y < height, (name, x, y)
            for msg in (0x200, 0x201, 0x202):
                assert USER.PostMessageW(ui, msg, int(msg == 0x201), x | (y << 16))
                time.sleep(.08)

        def menu():
            key(0x5d)
            wait_for(lambda: matching(buttons(ui), "Open disc"))
            click("Open disc")
            return wait_for(lambda: matching(buttons(ui), "Open DVD or Blu-ray folder…"))

        def dialog(title):
            hwnd = wait_for(lambda: find(title=title), 20)
            check_display(frame, ui, hwnd)
            assert USER.GetWindow(win.HWND(hwnd), 4) == ui, (title, windows(proc.pid))
            return hwnd

        def dismiss(hwnd):
            assert USER.PostMessageW(hwnd, 0x10, 0, 0)
            wait_for(lambda: not USER.IsWindow(hwnd))
            assert find("Zed::Window", "MPC-REDUX") == ui, "Cancel changed the open media"

        # The mapped Ctrl+D command must invoke the same GPUI-owned picker.
        assert USER.PostMessageW(frame, 0x111, 801, 0)
        dismiss(dialog("Choose a DVD or Blu-ray folder"))
        print("Native Ctrl+D command opened the owned folder picker; cancel passed")

        menu()
        rows = buttons(ui)
        if matching(rows, "Open disc image…"):
            click("Open disc image…")
            dismiss(dialog("Choose a disc image"))
            print("Disc image picker cancel passed; no image mounted")
            menu()
        else:
            print("Disc image picker unavailable; image cancellation skipped")
        click("Open DVD or Blu-ray folder…")
        picker = dialog("Choose a DVD or Blu-ray folder")
        # The folder dialog starts at DVDPath. Invoke its default accept button
        # with a window message, without moving the real pointer or keyboard.
        children = []
        @ctypes.WINFUNCTYPE(win.BOOL, win.HWND, win.LPARAM)
        def collect(hwnd, _):
            cls = ctypes.create_unicode_buffer(64)
            USER.GetClassNameW(hwnd, cls, len(cls))
            if cls.value == "Button" and USER.GetDlgCtrlID(hwnd) == 1 and USER.IsWindowVisible(hwnd):
                children.append(hwnd)
            return True
        USER.EnumChildWindows(picker, collect, 0)
        assert len(children) == 1, ("default accept button", children)
        assert USER.PostMessageW(children[0], 0x00f5, 0, 0)  # BM_CLICK
        wait_for(lambda: not USER.IsWindow(picker), 20)

        # DVD-specific navigation plus authored stream metadata distinguish DVD
        # playback from a generic file accidentally opened by the picker.
        def tracks(command, audio):
            assert USER.PostMessageW(frame, 0x111, command, 0)
            def ready():
                try:
                    verify_tracks(buttons(ui), audio)
                    return True
                except AssertionError:
                    return False
            wait_for(ready, 25)
            verify_tracks(buttons(ui), audio)
        tracks(1000, True)
        tracks(1001, False)
        print("Selected synthetic DVD: audio and subtitle stream rows passed")
        key(0x5d)
        wait_for(lambda: matching(buttons(ui), "DVD navigation"), 15)
        print("DVD navigation entry is available during playback")
        assert USER.PostMessageW(ui, 0x10, 0, 0)
        assert proc.wait(15) == 0
    finally:
        if proc.poll() is None:
            print("Remaining test windows:", windows(proc.pid))
            proc.terminate()
            proc.wait()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--self-test", action="store_true", help="Run headless synthetic assertion checks only")
    parser.add_argument("--player", type=Path, default=ROOT / "target/player/MPC-REDUX.exe")
    args = parser.parse_args()
    if args.self_test:
        self_test()
        return
    if os.environ.get("MPC_TEST_SECONDARY") != "1":
        raise RuntimeError("Set MPC_TEST_SECONDARY=1 to permit this interactive test")
    secondary_display()  # Guard before authoring media or launching a player.
    with tempfile.TemporaryDirectory(prefix="disc-picker-") as temp:
        root = Path(temp)
        source = author(root)
        folder = root / "player"
        folder.mkdir()
        exercise(folder, source.parent.parent, args.player.resolve())


if __name__ == "__main__":
    main()
