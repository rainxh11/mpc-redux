"""Exercise the real torrent toolbar and cache against a private loopback seed."""
import argparse
import ctypes
import ctypes.wintypes as wt
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

from smoke import (ROOT, USER, buttons, check_display, dimensions, display_settings,
                   secondary_display, wait_for, windows)

spec = importlib.util.spec_from_file_location("torrent_fixture", Path(__file__).with_name("check-torrent.py"))
fixture = importlib.util.module_from_spec(spec)
spec.loader.exec_module(fixture)


def point(ui, x, y):
    width, height = dimensions(ui)
    return round(width * x) | (round(height * y) << 16)


def reveal(ui):
    for i in range(3):
        USER.SendMessageW(ui, 0x200, 0, point(ui, .4 + i * .02, .72))
        time.sleep(.05)


def click(ui, row):
    pos = point(ui, row["x"], row["y"])
    for msg in (0x200, 0x201, 0x202):
        USER.SendMessageW(ui, msg, int(msg == 0x201), pos)
        time.sleep(.08)


def shoot(proc, ui, destination):
    check_display(ui)
    origin = wt.POINT()
    USER.ClientToScreen(ui, ctypes.byref(origin))
    width, height = dimensions(ui)
    x, y = origin.x, origin.y
    bounds = secondary_display()[1].bounds
    assert bounds.left <= x and bounds.top <= y and x + width <= bounds.right and y + height <= bounds.bottom
    for iy in range(y + 24, y + height - 16, 72):
        for ix in range(x + 24, x + width - 16, 72):
            pid = wt.DWORD()
            USER.GetWindowThreadProcessId(USER.WindowFromPoint(wt.POINT(ix, iy)), ctypes.byref(pid))
            assert pid.value == proc.pid, (ix, iy, "obscured")
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "gdigrab", "-draw_mouse", "0",
                    "-framerate", "10", "-offset_x", str(x), "-offset_y", str(y),
                    "-video_size", f"{width}x{height}", "-i", "desktop", "-frames:v", "1",
                    "-update", "1", str(destination)], check=True, timeout=15)
    print("Captured", destination, width, height)


def exercise(root, sample, output):
    if not sample:
        sample = root / "Loopback.mp4"
        subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i",
                        "testsrc2=size=1280x720:rate=24:duration=60", "-an", "-c:v",
                        "libx264", "-preset", "ultrafast", "-movflags", "+faststart", sample], check=True)
    data = sample.read_bytes()
    piece = 128 * 1024
    info = {b"name": sample.name, b"private": 1, b"piece length": piece, b"length": len(data),
            b"pieces": b"".join(hashlib.sha1(data[i:i + piece]).digest() for i in range(0, len(data), piece))}
    torrent, seed, tracker = fixture.serve(root, data, info)
    seed.block_delay = .012
    magnet = f"magnet:?xt=urn:btih:{seed.info_hash.hex()}&dn=Loopback&x.pe=127.0.0.1%3A{seed.server_address[1]}"
    exe = root / "MPC-REDUX.exe"
    shutil.copy2(ROOT / "target/player/MPC-REDUX.exe", exe)
    cache = root / "Custom torrent folder"
    config = root / "MPC-REDUX"
    config.mkdir()
    settings = config / "downloads.json"
    settings.write_text(json.dumps({"torrent_folder": str(cache), "torrent_keep_hours": 48}))
    (config / "appearance.json").write_text(json.dumps({"appearance": {
        "palette": "canopy", "color_mode": "dark", "reduce_motion": True, "overlay": "always"}}))
    exe.with_suffix(".ini").write_text(
        f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}KeepHistory=1\nShowOSD=0\nOnTop=1\n"
        "WindowModeStartup=2\nSpecifiedWindowSize=2268;1274\n[Settings\\Updater]\nUpdaterAutoCheck=0\n"
        "[OSD]\nShowOSD=0\n[Video]\nVideoRenderer=5\n", encoding="utf-16")
    profile = exe.with_suffix(".ini").read_bytes()
    env = dict(os.environ, APPDATA=str(root), LOCALAPPDATA=str(root), TEMP=str(root), TMP=str(root))
    env.pop("MPC_REDUX_CONFIG_DIR", None)
    expected = cache / ("mpc-stream-" + seed.info_hash.hex())
    try:
        for source in (str(torrent), magnet, None):
            first = source == str(torrent)
            exe.with_suffix(".ini").write_bytes(profile)
            seed.requests.clear()
            proc = subprocess.Popen([exe, "/new"] + ([source] if source else []), env=env, cwd=root)
            ui = None
            try:
                def find(cls):
                    assert proc.poll() is None, proc.returncode
                    return next((h for h, c, _ in windows(proc.pid) if c == cls), None)
                ui = wait_for(lambda: find("Zed::Window"), 25)
                check_display(ui)
                def row(name):
                    reveal(ui)
                    return next((r for r in buttons(ui) if r["name"] == name), None)
                def require(name):
                    try:
                        return wait_for(lambda: row(name), 9)
                    except TimeoutError:
                        print("Blocks", len(seed.requests), "first", seed.requests[:1], "sample title", any(sample.name in title for _, _, title in windows(proc.pid)))
                        print("Expected", name, "found", [r["name"] for r in buttons(ui)])
                        raise
                if source is None:
                    play = require(f"Play {sample.name} · Magnet link")
                    assert play["y"] < require(f"Play {sample.name} · {torrent.name}")["y"]
                    click(ui, play)
                frame = wait_for(lambda: find("MPC-BE"), 35)
                check_display(frame)
                button = require("Download limit: 512 KiB/s" if source == magnet else "Download limit: Unlimited")
                assert expected.is_dir() and list(cache.iterdir()) == [expected], list(cache.iterdir())
                if first:
                    time.sleep(2)
                    reveal(ui)
                    if output:
                        shoot(proc, ui, output / "unlimited.png")
                    click(ui, button)
                    selected = require("512 KiB/s")
                    if output:
                        shoot(proc, ui, output / "limit-menu.png")
                    click(ui, selected)
                    require("Download limit: 512 KiB/s")
                    # rqbit throttles new block requests. Let queued requests and
                    # the token bucket's initial burst drain before timing.
                    time.sleep(7)
                    start = len(seed.requests)
                    before = time.monotonic()
                    time.sleep(7)
                    speed = sum(n for _, _, n in seed.requests[start:]) / (1024 * (time.monotonic() - before))
                    print(f"Received {speed:.1f} KiB/s with a 512 KiB/s limit")
                    if not speed:
                        print("Block count at start and end", start, len(seed.requests), "file size", len(data))
                        print("Toolbar", [r["name"] for r in buttons(ui)][:9])
                    assert 0 < speed < 620
                    reveal(ui)
                    if output:
                        shoot(proc, ui, output / "limited.png")
                    assert json.loads(settings.read_text())["torrent_limit_kib"] == 512
                elif source == magnet:
                    wait_for(lambda: seed.requests, 15)
                    assert not any(i == 0 for i, _, _ in seed.requests), "Re-downloaded the verified header"
                    print("Reopened as a magnet without requesting metadata or piece zero")
                    click(ui, button)
                    click(ui, require("Unlimited"))
                    require("Download limit: Unlimited")
                    assert json.loads(settings.read_text())["torrent_limit_kib"] == 0
                else:
                    assert not any(i == 0 for i, _, _ in seed.requests)
                    print("Reopened the last magnet from the start screen using the same cache")
                    USER.PostMessageW(ui, 0x100, 0x5d, 1)
                    USER.PostMessageW(ui, 0x101, 0x5d, 0xc0000001)
                    def choices():
                        return {r["name"].split(" · ")[0] for r in buttons(ui)}
                    wait_for(lambda: "Torrent files" in choices())
                    assert "Playlist" not in choices()
                    print("Torrent files is the only video chooser")
                assert USER.PostMessageW(ui, 16, 0, 0)
                assert proc.wait(20) == 0
            finally:
                if proc.poll() is None:
                    if ui:
                        USER.PostMessageW(ui, 16, 0, 0)
                    try:
                        proc.wait(10)
                    except subprocess.TimeoutExpired:
                        proc.terminate()
                        proc.wait()
                time.sleep(.5)
            assert expected.exists() and (expected / "metadata.torrent").is_file()
    finally:
        for server in (tracker, seed):
            server.shutdown()
            server.server_close()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sample", type=Path, help="Optional fast-start MP4 of at least 40 MiB")
    parser.add_argument("--output", type=Path, help="Save toolbar screenshots in this directory")
    args = parser.parse_args()
    os.environ["MPC_TEST_SECONDARY"] = "1"
    secondary_display()
    if args.output:
        args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="redux-speed-") as tmp:
        exercise(Path(tmp), args.sample, args.output)
