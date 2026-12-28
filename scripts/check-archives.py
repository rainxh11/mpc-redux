"""Check ZIP and optional old split RAR playback without extracting media.

Requires Windows, ffmpeg and the already-built target/player/MPC-REDUX.exe.
Set MPC_TEST_SECONDARY=1 with a second display for interactive checks.
Use --fixture-only to check the ZIP without launching a player.
Use --rar with a first .rar volume or its containing directory. The archive is
only read in place; the test uses an isolated profile and temporary directory.
Playback position is read from the player's localhost-only status page, so no
frames or screenshots of the optional user-provided video are saved.
"""
import argparse
import ctypes
import json
import os
from pathlib import Path
import re
import shutil
import socket
import subprocess
import tempfile
import threading
import time
import urllib.error
import urllib.request
import zipfile

from smoke import (ROOT, USER, buttons, check_display, dimensions, display_settings,
                   secondary_display, wait_for, windows)


def make_zip(root):
    archive = root / "fixture.zip"
    with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as output:
        output.writestr("broken/movie.mkv", bytes(8192), compress_type=zipfile.ZIP_STORED)
        for index in range(2):
            video = root / f"generated-{index}.mkv"
            subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-f", "lavfi", "-i",
                            "testsrc2=size=640x360:rate=24:duration=60", "-an", "-c:v", "libx264",
                            "-preset", "ultrafast", "-crf", "15", str(video)], check=True)
            assert video.stat().st_size > 4 * 1024 * 1024, "Fixture must exceed the 1 MiB buffer"
            output.write(video, f"{'first' if index == 0 else 'second'}/movie.mkv")
            video.unlink()
    # Flip one stored byte, leaving the index, CRC and healthy movies intact.
    with archive.open("r+b") as file:
        file.seek(30 + len("broken/movie.mkv"))
        assert file.read(1) == bytes(1)
        file.seek(-1, os.SEEK_CUR)
        file.write(bytes([1]))
    with zipfile.ZipFile(archive) as check:
        assert check.testzip() == "broken/movie.mkv"
        for name in ["first/movie.mkv", "second/movie.mkv"]:
            with check.open(name) as movie:
                while movie.read(65536):
                    pass
    return archive


def first_rar(path):
    path = path.resolve(strict=True)
    if path.is_dir():
        candidates = sorted(path.glob("*.rar"))
        if len(candidates) != 1:
            raise ValueError(f"Expected exactly one first .rar volume in {path}, found {len(candidates)}")
        path = candidates[0]
    if path.suffix.lower() != ".rar" or not path.is_file():
        raise ValueError("--rar must identify the first .rar volume or its directory")
    return path


def volume_metadata(path):
    # These records only identify accidental writes; archive contents are not copied.
    return {p.name: (p.stat().st_size, p.stat().st_mtime_ns)
            for p in path.parent.iterdir() if p.is_file()}


def buffer_strip(ui):
    """Read only the GPUI seek rail on the generated ZIP fixture."""
    width, height = dimensions(ui)
    scale = USER.GetDpiForWindow(ui) / 96
    inset = round((16 if width / scale < 800 else 24) * scale)
    track = 54 if height / scale < 320 else 76
    y = round(height - (track + 9.5) * scale)
    gdi = ctypes.windll.gdi32
    dc = USER.GetDC(ui)
    mem = gdi.CreateCompatibleDC(dc)
    bitmap = gdi.CreateCompatibleBitmap(dc, width, height)
    old = gdi.SelectObject(mem, bitmap)
    try:
        assert USER.PrintWindow(ui, mem, 3)
        # A newly created profile uses Canopy. Look for the accent pixels above
        # the main rail, which remain visible on either side of the playhead.
        def accent(color):
            r, g, b = color & 255, (color >> 8) & 255, (color >> 16) & 255
            return g > 100 and g > r + 32 and g > b + 15 and b > r + 10

        rows = [[x for x in range(inset, width - inset) if accent(gdi.GetPixel(mem, x, line))]
                for line in range(y - 2, y + 3)]
        pixels = max(rows, key=len)
        # One second at the average bitrate spans 1/60 of this generated video.
        expected = (width - inset * 2) / 60
        if len(pixels) >= max(2, expected - 4) and len(pixels) <= expected + 4:
            return pixels[0], pixels[-1]
    finally:
        gdi.SelectObject(mem, old)
        gdi.DeleteObject(bitmap)
        gdi.DeleteDC(mem)
        USER.ReleaseDC(ui, dc)


def check(root, archive, selected, label, defaults=False):
    app = root / label
    app.mkdir()
    exe = app / "MPC-REDUX.exe"
    shutil.copy2(ROOT / "target/player/MPC-REDUX.exe", exe)
    if not defaults:
        (app / "MPC-REDUX").mkdir()
        (app / "MPC-REDUX" / "downloads.json").write_text(json.dumps({
            "connections": 3, "folder": str(app / "downloads"),
            "archive_seconds": 1, "archive_cap_mib": 1,
        }), encoding="utf-8")
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        port = probe.getsockname()[1]
    (app / "MPC-REDUX.ini").write_text(
        "; MPC-BE\n[Audio]\nMute=1\n[Settings]\nKeepHistory=0\nShowOSD=0\n"
        f"{display_settings()}[WebServer]\nEnableWebServer=1\nPort={port}\nLocalhostOnly=1\n"
        "[Video]\nVideoRenderer=5\n", encoding="utf-16")
    env = dict(os.environ, TEMP=str(app), TMP=str(app), LOCALAPPDATA=str(app))
    unexpected = []
    stop = threading.Event()

    def monitor():
        while not stop.is_set():
            for path in app.rglob("*"):
                try:
                    if path.is_file() and path != exe and (
                            path.suffix.lower() in {".mkv", ".mp4", ".avi", ".webm", ".ts"}
                            or path.stat().st_size > 1024 * 1024):
                        unexpected.append(str(path.relative_to(app)))
                except FileNotFoundError:
                    pass
            stop.wait(.1)

    watcher = threading.Thread(target=monitor, daemon=True)
    watcher.start()
    proc = subprocess.Popen([str(exe), "/new", str(archive)], cwd=app, env=env)
    try:
        def find(cls, title=""):
            assert proc.poll() is None, f"Player exited with status {proc.returncode}"
            return next((h for h, c, t in windows(proc.pid) if c == cls and title in t), None)

        def status():
            assert proc.poll() is None, f"Player exited with status {proc.returncode}"
            try:
                with urllib.request.urlopen(f"http://127.0.0.1:{port}/variables.html", timeout=2) as response:
                    text = response.read().decode("utf-8")
                def field(name):
                    match = re.search(fr'<p id="{name}">(-?\d+)</p>', text)
                    return int(match.group(1)) if match else 0
                return field("position"), field("duration"), field("state"), field("muted")
            except (OSError, urllib.error.URLError):
                return 0, 0, 0, 0

        ui = wait_for(lambda: find("Zed::Window"), 30)
        check_display(ui)
        if selected:
            def click(label):
                row = wait_for(lambda: next((r for r in buttons(ui)
                    if r["name"].split(" · ")[0] == label), None), 20)
                check_display(ui)
                width, height = dimensions(ui)
                point = round(width * row["x"]) | (round(height * row["y"]) << 16)
                for msg in (0x200, 0x201, 0x202):
                    USER.PostMessageW(ui, msg, int(msg == 0x201), point)
                    time.sleep(.1)

            click("broken/movie.mkv")
            wait_for(lambda: any("Could not read the video from the archive" in r["name"]
                                 for r in buttons(ui)), 20)
            click("Archive videos")
            click(selected)
            wait_for(lambda: find("Zed::Window", selected), 120)
            check_display(ui)
        frame = wait_for(lambda: find("MPC-BE"), 120)
        duration = wait_for(lambda: status()[1], 180)
        assert duration > 20000, f"Unexpected duration: {duration} ms"
        assert status()[3] == 1, "Player is not muted"
        initial = wait_for(lambda: (p if (p := status()[0]) >= 500 else None), 120)

        def jump(target):
            USER.PostMessageW(frame, 0x111, 893, 0)
            time.sleep(.7)
            seconds = target // 1000
            entry = f"{seconds // 3600:02}:{seconds // 60 % 60:02}:{seconds % 60:02}.000"
            for char in entry:
                USER.PostMessageW(ui, 0x102, ord(char), 1)
            USER.PostMessageW(ui, 0x100, 13, 1)
            USER.PostMessageW(ui, 0x101, 13, 0xc0000001)
            at = wait_for(lambda: (p if abs((p := status()[0]) - target) < 4000 else None), 180)
            progressed = wait_for(lambda: (p if (p := status()[0]) >= at + 500 else None), 120)
            return at, progressed

        forward = min(duration - 10000, 90000) if not selected else 40000
        assert forward > 10000
        def visible_range():
            USER.PostMessageW(frame, 0x111, 888, 0)  # Pause leaves transport visible.
            time.sleep(.5)
            span = wait_for(lambda: buffer_strip(ui), 5)
            USER.PostMessageW(frame, 0x111, 887, 0)
            time.sleep(.5)
            return span

        later = jump(forward)
        if selected:
            ahead = visible_range()
        earlier = jump(3000)
        if selected:
            behind = visible_range()
            assert ahead[0] > behind[1], (ahead, behind)
            print(f"ZIP buffer strip followed forward and backward seeks at {ahead} and {behind}")
        assert earlier[1] < later[0], (later, earlier)
        assert not unexpected, f"Possible disk extraction in temporary profile: {unexpected}"
        USER.PostMessageW(ui, 0x10, 0, 0)
        assert proc.wait(20) == 0
        print(f"{label}: playback advanced from {initial} ms, seeked to {later[0]} and back to {earlier[0]} ms; no extracted media detected")
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait()
        stop.set()
        watcher.join()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rar", type=Path, help="first .rar volume or its containing directory")
    parser.add_argument("--fixture-only", action="store_true")
    args = parser.parse_args()
    if not args.fixture_only:
        if os.environ.get("MPC_TEST_SECONDARY") != "1":
            parser.error("MPC_TEST_SECONDARY=1 and a second monitor are required")
        secondary_display()
    rar = first_rar(args.rar) if args.rar else None
    before = volume_metadata(rar) if rar else None
    with tempfile.TemporaryDirectory(prefix="redux-archives-") as temp:
        root = Path(temp)
        archive = make_zip(root)
        if args.fixture_only:
            print("Verified damaged member and two intact ZIP videos without launching the player")
            return
        check(root, archive, "second/movie.mkv", "zip")
        if rar:
            check(root, rar, None, "rar")
            check(root, rar, None, "rar-defaults", defaults=True)
    if rar:
        assert volume_metadata(rar) == before, "Files in the RAR source folder changed"


if __name__ == "__main__":
    main()
