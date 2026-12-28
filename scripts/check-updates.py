"""Check the bundled updater and optionally run the GPUI flow on display two.

The interactive test uses disposable profiles and the public GitHub API. It
never opens a release page, downloads an installer or changes Scoop.
"""
import argparse
import os
import re
import shutil
import subprocess
import tempfile
import time
from pathlib import Path

from smoke import (ROOT, USER, buttons, check_display, dimensions, display_settings,
                   secondary_display, wait_for, windows)


def check_binary(player):
    binary = player.read_bytes()
    assert b"https://api.github.com/repos/rainxh11/mpc-redux/releases/latest" in binary
    upstream = "https://api.github.com/repos/Aleksoid1978/MPC-BE/releases/latest"
    for encoding in ("ascii", "utf-16-le"):
        assert upstream.encode(encoding) not in binary, "Upstream MPC-BE updater is still linked"
    assert b"Check for updates" in binary and b"View release on GitHub" in binary
    print("Verified MPC-REDUX release endpoint and update actions in the linked player")


def exercise(folder, player, enabled, last_check, manual):
    exe = folder / "MPC-REDUX.exe"
    shutil.copy2(player, exe)
    ini = exe.with_suffix(".ini")
    ini.write_text(
        f"; MPC-BE\n[Settings]\n{display_settings()}KeepHistory=0\nWindowModeStartup=2\n"
        "SpecifiedWindowSize=960;540\n[Settings\\Updater]\nUpdaterDelay=7\n"
        f"UpdaterAutoCheck={int(enabled)}\nUpdaterLastCheck={last_check}\n",
        encoding="utf-16")
    env = dict(os.environ, TEMP=str(folder), TMP=str(folder), LOCALAPPDATA=str(folder))
    start = int(time.time())
    proc = subprocess.Popen([str(exe), "/new"], cwd=folder, env=env)
    try:
        def find(cls, title=None):
            assert proc.poll() is None, f"Player closed with {proc.returncode}"
            return next((h for h, c, t in windows(proc.pid)
                         if c == cls and (title is None or t == title)), None)

        frame = wait_for(lambda: find("MPC-BE"), 20)
        ui = wait_for(lambda: find("Zed::Window", "MPC-REDUX"), 20)
        check_display(frame, ui)
        assert USER.PostMessageW(frame, 0x111, 1032 if manual == "command" else 943, 0)
        about = wait_for(lambda: find("Zed::Window", "About MPC-REDUX"))
        check_display(frame, ui, about)
        if manual == "button":
            row = wait_for(lambda: next((b for b in buttons(about)
                                         if b["name"] == "Check for updates"), None))
            w, h = dimensions(about)
            x, y = int(row["x"] * w), int(row["y"] * h)
            assert 0 <= x < w and 0 <= y < h
            for msg in (0x200, 0x201, 0x202):
                assert USER.PostMessageW(about, msg, int(msg == 0x201), x | (y << 16))
                time.sleep(.06)

        def status():
            names = [b["name"] for b in buttons(about)]
            assert not any("Couldn’t check" in name for name in names), names
            if "MPC-REDUX is up to date." in names:
                return "View release on GitHub" not in names
            return (any(re.fullmatch(r"MPC-REDUX \d+\.\d+\.\d+ is available\.", n) for n in names)
                    and "View release on GitHub" in names)

        wait_for(status, 25)
        assert USER.PostMessageW(about, 16, 0, 0)
        wait_for(lambda: not USER.IsWindow(about))
        assert USER.PostMessageW(ui, 16, 0, 0)
        assert proc.wait(15) == 0
        match = re.search(r"(?m)^UpdaterLastCheck=(\d+)\s*$", ini.read_text(encoding="utf-8-sig"))
        assert match, "Missing last check time"
        saved = int(match[1])
        if manual:
            assert saved == last_check, (saved, last_check)
        else:
            assert start <= saved <= int(time.time()), saved
        print(f"Verified {manual or 'automatic'} check and saved schedule")
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--player", type=Path, default=ROOT / "target/player/MPC-REDUX.exe")
    parser.add_argument("--binary-only", action="store_true", help="Do not launch any player")
    args = parser.parse_args()
    check_binary(args.player)
    if args.binary_only:
        return
    if not secondary_display():
        raise RuntimeError("Set MPC_TEST_SECONDARY=1 to run the interactive check")
    for case in [(False, 1, "button"), (True, int(time.time()) - 120, "command"), (True, 1, None)]:
        with tempfile.TemporaryDirectory(prefix="mpc-updates-") as tmp:
            exercise(Path(tmp), args.player, *case)


if __name__ == "__main__":
    main()
