"""Run the test-only OLE and Ctrl+V driver built by tests/input-overlay.ps1."""
import argparse
import ctypes
from ctypes import wintypes as wt
from http.server import ThreadingHTTPServer
import json
import os
from pathlib import Path
import re
import runpy
import shutil
import socket
import subprocess
import tempfile
from threading import Thread
import time
import urllib.request

from smoke import ROOT, USER, buttons, check_display, display_settings, http_origin, wait_for, windows


def dispatch(ui, proc, action, text):
    check_display(ui)
    owner = wt.DWORD()
    USER.GetWindowThreadProcessId(wt.HWND(ui), ctypes.byref(owner))
    assert proc.poll() is None and owner.value == proc.pid and proc.pid != os.getpid()
    Path(os.environ["REDUX_TEST_INPUT"]).write_bytes(str(text).encode("utf-16-le"))
    msg = USER.RegisterWindowMessageW("MPC-REDUX.TestInput")
    assert msg
    result = ctypes.c_size_t()
    send = ctypes.WinDLL("user32", use_last_error=True).SendMessageTimeoutW
    send.argtypes = [wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM,
                     wt.UINT, wt.UINT, ctypes.POINTER(ctypes.c_size_t)]
    assert send(ui, msg, action, 0, 2, 5000, ctypes.byref(result)), proc.poll()
    assert result.value == 1, ("test input failed", result.value)
    print("Ctrl+V" if action == 1 else "OLE drop", str(text).split("?")[0])


def paste(ui, proc, link):
    dispatch(ui, proc, 1, link)


def drop(ui, proc, paths):
    (file,) = paths
    dispatch(ui, proc, 2, file)


def check_paste(player, root, local):
    """Use a private clipboard for the local queue or two HTTP sources."""
    exe = root / "MPC-REDUX.exe"
    shutil.copy2(player, exe)
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        port = probe.getsockname()[1]
    exe.with_suffix(".ini").write_text(
        f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}KeepHistory=0\nShowOSD=0\n"
        f"[WebServer]\nEnableWebServer=1\nPort={port}\nLocalhostOnly=1\n", encoding="utf-16")
    config = root / "MPC-REDUX"
    config.mkdir()
    (config / "downloads.json").write_text(json.dumps({"folder": str(root / "downloads")}))
    data = subprocess.check_output([
        "ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i",
        "testsrc2=size=640x360:rate=24:duration=45", "-an", "-c:v",
        "libx264", "-preset", "ultrafast", "-f", "matroska", "-"])
    env = dict(os.environ, TEMP=str(root), TMP=str(root), LOCALAPPDATA=str(root))
    proc = subprocess.Popen([exe, "/new"], cwd=root, env=env)
    try:
        def window(name):
            assert proc.poll() is None, proc.returncode
            return next((h for h, cls, title in windows(proc.pid)
                         if cls == "Zed::Window" and name in title), None)

        def position():
            assert proc.poll() is None, proc.returncode
            try:
                with urllib.request.urlopen(f"http://127.0.0.1:{port}/variables.html", timeout=1) as r:
                    match = re.search(rb'<p id="position">(\d+)</p>', r.read())
                    return int(match[1]) if match else 0
            except OSError:
                return 0

        ui = wait_for(lambda: window("MPC-REDUX"), 20)
        time.sleep(.5)
        if local:
            paths = [root / name for name in ("Current.mkv", "Part 2.mkv", "Part 1.mkv", "Last.mkv")]
            for path in paths:
                path.write_bytes(data)
            paste(ui, proc, f'"{paths[0]}"')
            wait_for(lambda: window(paths[0].name), 15)
            wait_for(position)

            def order():
                check_display(ui)
                return [b["name"].removeprefix("Item options · ") for b in buttons(ui)
                        if b["name"].startswith("Item options · ")]

            for first, end in [(1, 2), (2, 4)]:
                start = position()
                paste(ui, proc, "\r\n".join(f'"{path}"' for path in paths[first:end]))
                wait_for(lambda: order() == [p.name for p in paths[:end]], 12)
                wait_for(lambda: position() > start + 500)
                assert window(paths[0].name) == ui, "Pasting files replaced the playing item"
                if end == 2:
                    USER.PostMessageW(ui, 0x100, 0x1b, 1)
                    USER.PostMessageW(ui, 0x101, 0x1b, 0xc0000001)
                    wait_for(lambda: not order())
            print("Ctrl+V preserved playback and appended files in clipboard order")
        for ranged, name in ([] if local else [(True, "parallel.mkv"), (False, "sequential.mkv")]):
            requests = []
            origin = http_origin(data, ranged, requests)
            with ThreadingHTTPServer(("127.0.0.1", 0), origin) as server:
                Thread(target=server.serve_forever, daemon=True).start()
                try:
                    paste(ui, proc, f' "http://127.0.0.1:{server.server_port}/{name}?key=%2F&n=2"\r\n')
                    wait_for(lambda: window(name), 15)
                    check_display(ui)
                    start = wait_for(position)
                    end = wait_for(lambda: p if (p := position()) > start + 750 else None)
                    saved = root / "downloads" / name
                    wait_for(saved.is_file)
                    assert saved.read_bytes() == data
                    assert len(requests) > 1 if ranged else len(requests) == 1
                    print(name, len(requests), "requests, exact bytes, playback", start, "to", end, "ms")
                finally:
                    server.shutdown()
        USER.PostMessageW(ui, 16, 0, 0)
        assert proc.wait(15) == 0
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--case", choices=("ole", "magnet", "http", "files"))
    case = parser.parse_args().case
    os.environ["MPC_TEST_SECONDARY"] = "1"
    player = ROOT / ".cache/input-test.exe"
    torrent = runpy.run_path(str(Path(__file__).with_name("check-torrent.py")))
    with tempfile.TemporaryDirectory(prefix="redux-input-") as tmp:
        root = Path(tmp)
        os.environ["REDUX_TEST_INPUT"] = str(root / "input.txt")
        if case in (None, "ole"):
            torrent["check_delayed_seek"](player, drop)
        for name in ("files", "http"):
            if case in (None, name):
                folder = root / name
                folder.mkdir()
                check_paste(player, folder, name == "files")
        if case in (None, "magnet"):
            for direct in (True, False):
                torrent["check_magnet"](player, direct, paste=paste)
