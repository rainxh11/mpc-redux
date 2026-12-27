"""Compare MPC-BE and MPC-REDUX keyboard and media-command behavior on Windows.

The test copies each player into a temporary profile. Input messages only go
to that process. A silent fixture and localhost status page expose playback
state without changing system keyboard state or using the clipboard.
"""
import argparse
import os
from pathlib import Path
import re
import shutil
import socket
import subprocess
import tempfile
import time
import urllib.request

from smoke import ROOT, USER, dimensions, wait_for, windows


def check(folder, binary, clip, redux, custom):
    folder.mkdir()
    exe = folder / binary.name
    shutil.copy2(binary, exe)
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    # An Escape variant reserves the key in MPC-BE even without the modifier.
    # Two commands share the Help media button. Explicit VK_PROCESSKEY wins
    # over the fallback alias that MPC-BE appends for the first Space binding.
    commands = ('[Commands2]\nCommandMod0=815 b 1b "" 5 0 0 0\n'
                'CommandMod1=888 3 0 "" 5 0 27 0\n'
                'CommandMod2=909 3 0 "" 5 0 27 0\n'
                'CommandMod3=890 3 e5 "" 5 0 0 0\n') if custom else ""
    exe.with_suffix(".ini").write_text(
        "; MPC-BE\n[Audio]\nMute=1\n[Settings]\nKeepHistory=0\nShowOSD=0\n"
        "WindowModeStartup=2\nSpecifiedWindowSize=900;560\n"
        f"[WebServer]\nEnableWebServer=1\nPort={port}\nLocalhostOnly=1\n"
        "[Video]\nVideoRenderer=5\n" + commands, encoding="utf-16")
    env = dict(os.environ, TEMP=str(folder), TMP=str(folder), LOCALAPPDATA=str(folder))
    proc = subprocess.Popen([str(exe), "/new", str(clip)], cwd=folder, env=env)
    try:
        def find(cls):
            assert proc.poll() is None, f"{exe.name} exited with {proc.returncode}"
            return next((h for h, c, title in windows(proc.pid) if c == cls and clip.name in title), None)

        def state():
            try:
                with urllib.request.urlopen(f"http://127.0.0.1:{port}/variables.html", timeout=1) as r:
                    page = r.read()
                return tuple(int(re.search(rb'<p id="' + key + rb'">(-?\d+)</p>', page)[1])
                             for key in (b"state", b"muted"))
            except OSError:
                return None

        frame = wait_for(lambda: find("MPC-BE"), 20)
        ui = wait_for(lambda: find("Zed::Window")) if redux else frame
        wait_for(lambda: state() == (2, 1))
        time.sleep(.5)
        normal = dimensions(ui)

        def key(vk, held=False):
            scan = USER.MapVirtualKeyW(vk, 0) << 16
            USER.PostMessageW(ui, 0x100, vk, 1 | scan | (int(held) << 30))
            USER.PostMessageW(ui, 0x101, vk, 0xc0000001 | scan)

        def media(command, oem=False):
            USER.PostMessageW(ui, 0x319, ui, (command | (0x1000 if oem else 0)) << 16)

        def fullscreen():
            if redux:
                key(13)
            else:
                USER.PostMessageW(frame, 0x111, 830, 0)
            wait_for(lambda: dimensions(ui)[0] > normal[0])
            time.sleep(.4)

        fullscreen()
        if redux:
            key(13, held=True)
            time.sleep(.3)
            assert dimensions(ui)[0] > normal[0], "Held Enter toggled fullscreen twice"
        key(27)
        time.sleep(.6)
        if custom:
            assert dimensions(ui)[0] > normal[0] and state() == (2, 1), "Ctrl+Escape lost its reservation"
            if redux:
                key(13)
            else:
                USER.PostMessageW(frame, 0x111, 830, 0)
            wait_for(lambda: dimensions(ui) == normal)
            media(27, oem=True)
            time.sleep(.4)
            assert state() == (2, 1), "Unhandled OEM notification triggered an action"
            media(27)
            wait_for(lambda: state() == (1, 0))
            media(46, oem=True)
            wait_for(lambda: state() == (2, 0))
            key(0xe5)
            wait_for(lambda: state() == (0, 0))
            print(exe.name, "reserved Escape, duplicate media actions, OEM filtering and explicit IME key passed")
        else:
            wait_for(lambda: dimensions(ui) == normal and state() == (1, 1))
            fullscreen()
            key(27)
            wait_for(lambda: dimensions(ui) == normal and state() == (1, 1))
            # Stock MPC-BE posts Pause after restoring the window. When
            # already paused, the state predicate can precede that message.
            time.sleep(.5)
            assert state() == (1, 1)
            key(32)
            wait_for(lambda: state() == (2, 1))
            media(14)
            wait_for(lambda: state() == (1, 1))
            print(exe.name, "Escape exits and pauses, paused exit, Space and media toggle passed")
        USER.PostMessageW(ui, 16, 0, 0)
        assert proc.wait(15) == 0
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--reference", type=Path, help="Also run against a stock MPC-BE 1.9.3 executable")
    parser.add_argument("--player", type=Path, default=ROOT / "target/player/MPC-REDUX.exe")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="redux-hotkeys-") as temp:
        root = Path(temp)
        clip = root / "hotkeys.mkv"
        subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i",
                        "color=c=black:size=640x360:rate=24:duration=90", "-an", "-c:v", "libx264",
                        "-preset", "ultrafast", str(clip)], check=True)
        for player, redux in [(args.reference, False), (args.player, True)]:
            if player:
                for custom in (False, True):
                    check(root / f"test-{redux}-{custom}", player, clip, redux, custom)


if __name__ == "__main__":
    main()
