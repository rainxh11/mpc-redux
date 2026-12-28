"""Test slow startup, seeking, video selection and subtitles with a local seed.

Requires Windows, ffmpeg, and the already-built target/player/MPC-REDUX.exe.
The fixture, tracker, seed, profile and downloads are temporary. All desktop
messages target windows owned by the child player; no global input is used.
"""
import ctypes
import ctypes.wintypes as wt
import hashlib
import json
import math
import os
from pathlib import Path
import re
import shutil
import socket
import socketserver
import struct
import subprocess
import tempfile
import threading
import time
import urllib.parse
import urllib.request
import zipfile
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from smoke import ROOT, USER, buttons, snapshot, check_display, display_settings, dimensions, http_origin, wait_for, windows


def bencode(value):
    if isinstance(value, int):
        return b"i" + str(value).encode() + b"e"
    if isinstance(value, str):
        value = value.encode()
    if isinstance(value, bytes):
        return str(len(value)).encode() + b":" + value
    if isinstance(value, list):
        return b"l" + b"".join(map(bencode, value)) + b"e"
    return b"d" + b"".join(bencode(k) + bencode(value[k]) for k in sorted(value)) + b"e"


def receive(sock, size):
    data = bytearray()
    while len(data) < size:
        part = sock.recv(size - len(data))
        if not part:
            raise EOFError
        data.extend(part)
    return bytes(data)


class Seed(socketserver.ThreadingTCPServer):
    allow_reuse_address = True
    daemon_threads = True

    def __init__(self, data, piece_length, info_hash, metadata=None):
        self.data = data
        self.piece_length = piece_length
        self.info_hash = info_hash
        self.metadata = metadata
        self.metadata_requests = []
        self.requests = []
        self.first_delay = 0
        self.block_delay = 0
        super().__init__(("127.0.0.1", 0), Peer)


class Peer(socketserver.BaseRequestHandler):
    def handle(self):
        sock = self.request
        sock.settimeout(30)
        try:
            hello = receive(sock, 68)
            assert hello[:20] == b"\x13BitTorrent protocol" and hello[28:48] == self.server.info_hash
            metadata = self.server.metadata
            flags = bytearray(8)
            if metadata:
                flags[5] = 0x10  # BEP 10 extension protocol
            sock.sendall(b"\x13BitTorrent protocol" + flags + self.server.info_hash + b"-TEST00-012345678901")

            def extended(code, body):
                sock.sendall(struct.pack(">IBB", len(body) + 2, 20, code) + body)

            response_id = None
            if metadata:
                extended(0, bencode({b"m": {b"ut_metadata": 7}, b"metadata_size": len(metadata)}))
            count = math.ceil(len(self.server.data) / self.server.piece_length)
            bits = bytearray([255] * math.ceil(count / 8))
            if count % 8:
                bits[-1] &= 0xff << (8 - count % 8)
            sock.sendall(struct.pack(">I", len(bits) + 1) + b"\x05" + bits)
            sock.sendall(b"\x00\x00\x00\x01\x01")  # unchoke
            while True:
                size = struct.unpack(">I", receive(sock, 4))[0]
                if not size:
                    continue
                assert size <= 1024 * 1024
                message = receive(sock, size)
                if metadata and message[:2] == b"\x14\x00":
                    # The client specifies its own extension ID for responses.
                    match = re.search(rb"11:ut_metadatai(\d+)e", message)
                    assert match, message
                    response_id = int(match[1])
                if metadata and message[:2] == b"\x14\x07":
                    assert response_id and b"8:msg_typei0e" in message
                    piece = int(re.search(rb"5:piecei(\d+)e", message)[1])
                    block = metadata[piece * 16384:(piece + 1) * 16384]
                    assert block
                    self.server.metadata_requests.append(piece)
                    extended(response_id, bencode({b"msg_type": 1, b"piece": piece,
                                                   b"total_size": len(metadata)}) + block)
                if message[0] == 6:
                    index, begin, length = struct.unpack(">III", message[1:])
                    assert length <= 128 * 1024 and begin + length <= self.server.piece_length
                    offset = index * self.server.piece_length + begin
                    block = self.server.data[offset:offset + length]
                    assert len(block) == length
                    if not self.server.requests:
                        time.sleep(self.server.first_delay)
                    if self.server.block_delay:
                        time.sleep(self.server.block_delay)
                    self.server.requests.append((index, begin, length))
                    sock.sendall(struct.pack(">IBII", len(block) + 9, 7, index, begin) + block)
        except (EOFError, ConnectionError, TimeoutError, OSError):
            pass


class Tracker(BaseHTTPRequestHandler):
    def do_GET(self):
        self.server.announces += 1
        peer = socket.inet_aton("127.0.0.1") + struct.pack(">H", self.server.peer_port)
        body = bencode({b"interval": 60, b"peers": peer})
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass


def fixture(root):
    videos = []
    for color in ("0x503020", "0x203040"):
        path = root / (str(len(videos)) + ".mkv")
        subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-f", "lavfi", "-i",
                        f"color=c={color}:size=640x360:rate=24:duration=60", "-an",
                        "-c:v", "libx264", "-preset", "ultrafast", str(path)], check=True)
        videos.append(path.read_bytes())
    piece_length = 16384
    padding = bytes((-sum(map(len, videos))) % piece_length)
    subtitle = b"1\n00:00:00,000 --> 00:00:58,000\nTorrent subtitle caption\n"
    # Match MPC-BE's external style export format. PrimaryColour is opaque red
    # in ASS's AABBGGRR order, allowing the native rendered pixels to prove use.
    style = (b"ScriptType: v4.00+\nPlayResX: 640\nPlayResY: 360\n\n"
             b"[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, "
             b"OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, "
             b"Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n"
             b"Style: Default,Arial,32,&H000000ff,&H0000ffff,&H00000000,&H80000000,"
             b"-1,0,0,0,100.00,100.00,0.00,0.00,1,2.00,3.00,2,20,20,20,1\n")
    lyrics = b"[00:00.00]Torrent lyric caption\n[00:58.00]End\n"
    data = b"".join(videos) + padding
    sub_piece = len(data) // piece_length
    data += subtitle + style + subtitle + lyrics
    files = [(videos[0], ["first", "movie.mkv"]), (videos[1], ["second", "movie.mkv"])]
    if padding:
        files.append((padding, ["padding.dat"]))
    files.append((subtitle, ["subtitles", "movie.en.hi.srt"]))
    files.append((style, ["subtitles", "movie.en.hi.srt.style"]))
    files.append((subtitle, ["alternate", "movie.en.hi.srt"]))
    files.append((lyrics, ["subtitles", "movie.en.hi.LRC"]))
    info = {b"name": b"fixture", b"private": 1, b"piece length": piece_length,
            b"pieces": b"".join(hashlib.sha1(data[i:i + piece_length]).digest()
                                 for i in range(0, len(data), piece_length)),
            b"files": [{b"length": len(content), b"path": path} for content, path in files]}
    return (*serve(root, data, info), sub_piece, style)


def serve(root, data, info):
    info_hash = hashlib.sha1(bencode(info)).digest()
    seed = Seed(data, info[b"piece length"], info_hash)
    tracker = ThreadingHTTPServer(("127.0.0.1", 0), Tracker)
    tracker.peer_port = seed.server_address[1]
    tracker.announces = 0
    torrent = root / "fixture.torrent"
    torrent.write_bytes(bencode({b"announce": f"http://127.0.0.1:{tracker.server_port}/announce", b"info": info}))
    for server in (seed, tracker):
        threading.Thread(target=server.serve_forever, daemon=True).start()
    return torrent, seed, tracker


def drop_files(ui, proc, paths):
    """Send the same Unicode DROPFILES payload as a Windows file drop."""
    owner = wt.DWORD()
    USER.GetWindowThreadProcessId(wt.HWND(ui), ctypes.byref(owner))
    if owner.value != proc.pid or owner.value == os.getpid():
        raise RuntimeError("Expected a window owned by the test player")
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.GlobalAlloc.argtypes = [wt.UINT, ctypes.c_size_t]
    kernel.GlobalAlloc.restype = wt.HGLOBAL
    kernel.GlobalLock.argtypes = [wt.HGLOBAL]
    kernel.GlobalLock.restype = wt.LPVOID
    kernel.GlobalUnlock.argtypes = [wt.HGLOBAL]
    kernel.GlobalFree.argtypes = [wt.HGLOBAL]
    payload = struct.pack("<IiiII", 20, 80, 80, 0, 1)
    payload += ("\0".join(map(str, paths)) + "\0\0").encode("utf-16-le")
    handle = kernel.GlobalAlloc(0x42, len(payload))
    if not handle:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        addr = kernel.GlobalLock(handle)
        if not addr:
            raise ctypes.WinError(ctypes.get_last_error())
        ctypes.memmove(addr, payload, len(payload))
        kernel.GlobalUnlock(handle)
        post = ctypes.WinDLL("user32", use_last_error=True).PostMessageW
        post.argtypes = [wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM]
        if not post(ui, 0x233, handle, 0):  # WM_DROPFILES
            raise ctypes.WinError(ctypes.get_last_error())
    finally:
        # Windows marshals a separate copy for the receiving process.
        kernel.GlobalFree(handle)


def forward_launch(frame, proc, args):
    """Exercise MPC's single-instance command line without finding other players."""
    owner = wt.DWORD()
    USER.GetWindowThreadProcessId(wt.HWND(frame), ctypes.byref(owner))
    assert proc.poll() is None and owner.value == proc.pid
    check_display(frame)

    class CopyData(ctypes.Structure):
        _fields_ = [("code", ctypes.c_size_t), ("size", wt.DWORD), ("data", wt.LPVOID)]

    payload = struct.pack("<I", len(args)) + ("\0".join(map(str, args)) + "\0").encode("utf-16-le")
    buf = ctypes.create_string_buffer(payload)
    data = CopyData(0x6ABE51, len(payload), ctypes.addressof(buf))
    send = ctypes.WinDLL("user32", use_last_error=True).SendMessageTimeoutW
    send.argtypes = [wt.HWND, wt.UINT, wt.WPARAM, ctypes.POINTER(CopyData),
                     wt.UINT, wt.UINT, ctypes.POINTER(ctypes.c_size_t)]
    result = ctypes.c_size_t()
    assert send(frame, 0x4A, 0, ctypes.byref(data), 2, 5000, ctypes.byref(result)) and result.value


def check_magnet(player, direct, forward=False, paste=None):
    """Resolve a fresh info hash over BEP 9 before requesting any movie pieces."""
    with tempfile.TemporaryDirectory(prefix="redux-magnet-") as temp:
        root = Path(temp)
        movie = root / "local.mp4"
        subprocess.run(["ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i",
                        "testsrc2=size=640x360:rate=24:duration=40", "-an", "-c:v",
                        "libx264", "-preset", "ultrafast", "-movflags", "+faststart", movie], check=True)
        data = movie.read_bytes()
        config = root / "MPC-REDUX"
        config.mkdir()
        (config / "downloads.json").write_text(json.dumps({
            "folder": str(root / "downloads"), "torrent_keep_hours": 0,
        }))
        if not forward:
            movie.unlink()
        piece = 16384
        info = {b"name": b"Magnet video.mp4", b"private": 1,
                b"piece length": piece, b"source": os.urandom(16)}
        if direct:
            info[b"length"] = len(data)
        else:
            info[b"name"] = b"Season"
            info[b"files"] = [{b"length": len(data), b"path": [name]}
                              for name in (b"Trailer.mp4", b"Magnet video.mp4")]
            data += data
        info[b"pieces"] = b"".join(hashlib.sha1(data[i:i + piece]).digest()
                                   for i in range(0, len(data), piece))
        info = bencode(info)
        seed = Seed(data, piece, hashlib.sha1(info).digest(), info)
        tracker = ThreadingHTTPServer(("127.0.0.1", 0), Tracker)
        tracker.peer_port = seed.server_address[1]
        tracker.announces = 0
        for server in (seed, tracker):
            threading.Thread(target=server.serve_forever, daemon=True).start()
        display_name = "Magnet%20video" if direct else "Magnet video (2026)"
        magnet = f"magnet:?xt=urn:btih:{seed.info_hash.hex()}&dn={display_name}"
        magnet += ("&x.pe=" + urllib.parse.quote(f"127.0.0.1:{tracker.peer_port}") if direct
                   else "&so=0&tr=" + urllib.parse.quote(f"http://127.0.0.1:{tracker.server_port}/announce"))
        with socket.socket() as probe:
            probe.bind(("127.0.0.1", 0))
            port = probe.getsockname()[1]
        exe = root / "MPC-REDUX.exe"
        shutil.copy2(player, exe)
        exe.with_suffix(".ini").write_text(
            f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}KeepHistory=0\nShowOSD=0\n"
            f"[WebServer]\nEnableWebServer=1\nPort={port}\nLocalhostOnly=1\n"
            "[Video]\nVideoRenderer=5\n"
            '[Commands2]\nCommandMod0=800 3 7b "" 5 0 0 0\n', encoding="utf-16")
        env = dict(os.environ, TEMP=temp, TMP=temp, LOCALAPPDATA=temp)
        proc = None
        try:
            # The start offset belongs to the selected stream. Its numeric
            # argument must never be classified as a second input video.
            args = [magnet, "/start", "12000"] if direct and not paste else []
            proc = subprocess.Popen([exe, "/new", *([movie] if forward else args)], cwd=temp, env=env)

            def gpui(name):
                assert proc.poll() is None, proc.returncode
                return next((h for h, cls, t in windows(proc.pid)
                             if cls == "Zed::Window" and name in t), None)

            if forward:
                ui = wait_for(lambda: gpui(movie.name), 20)
                frame = wait_for(lambda: next((h for h, cls, _ in windows(proc.pid) if cls == "MPC-BE"), None))
                check_display(ui, frame)
                time.sleep(.6)
                original = dimensions(ui)
                forward_launch(frame, proc, [*args, "/fullscreen"])
            elif paste:
                ui = wait_for(lambda: gpui("MPC-REDUX"), 20)
                time.sleep(.5)
                paste(ui, proc, magnet)
            elif not direct:
                ui = wait_for(lambda: gpui("MPC-REDUX"), 20)
                time.sleep(.5)
                USER.PostMessageW(ui, 0x100, 0x7b, 1)
                dialog = wait_for(lambda: gpui("Open media"))
                check_display(ui, dialog)
                time.sleep(.5)
                for ch in magnet:
                    USER.PostMessageW(dialog, 0x102, ord(ch), 1)
                USER.PostMessageW(dialog, 0x100, 13, 1)
                USER.PostMessageW(dialog, 0x101, 13, 0xc0000001)
                wait_for(lambda: not USER.IsWindow(dialog))

            def position():
                assert proc.poll() is None, proc.returncode
                try:
                    with urllib.request.urlopen(f"http://127.0.0.1:{port}/variables.html", timeout=1) as r:
                        match = re.search(rb'<p id="position">(\d+)</p>', r.read())
                        return int(match[1]) if match else 0
                except OSError:
                    return 0

            try:
                wait_for(lambda: seed.metadata_requests, 12)
            except TimeoutError as e:
                raise AssertionError(f"Magnet never requested metadata, announces={tracker.announces}") from e
            assert bool(tracker.announces) != direct
            if not direct:
                wait_for(lambda: len(set(seed.metadata_requests)) == math.ceil(len(info) / 16384))
                time.sleep(1)
                assert not seed.requests, "Received movie bytes before the user chose a file"
                width, height = dimensions(ui)
                point = width // 2 | ((height // 2 + round(40 * USER.GetDpiForWindow(ui) / 96)) << 16)
                for msg in (0x200, 0x201, 0x202):
                    USER.PostMessageW(ui, msg, int(msg == 0x201), point)
                    time.sleep(.1)
            wait_for(lambda: seed.requests, 12)
            ui = wait_for(lambda: gpui("Magnet video.mp4"), 20)
            check_display(ui)
            first = wait_for(lambda: position() or None)
            if direct and not paste:
                assert 12000 <= first < 18000, first
            last = wait_for(lambda: (p if (p := position()) >= first + 750 else None))
            if forward:
                wait_for(lambda: dimensions(ui)[0] > original[0])
                check_display(ui, frame)
                USER.PostMessageW(ui, 0x100, 13, 1)
                USER.PostMessageW(ui, 0x101, 13, 0xc0000001)
                wait_for(lambda: dimensions(ui) == original)
                forward_launch(frame, proc, [movie, "/start", "5000"])
                wait_for(lambda: gpui(movie.name))
                wait_for(lambda: 5000 <= position() < 10000)
                wait_for(lambda: not list(root.glob("mpc-stream-*")))
                check_display(ui, frame)
                print("Same player opened a forwarded magnet in fullscreen and returned to local playback")
                archive = root / "試験 #1.zip"
                with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as out:
                    out.write(movie, "archived.mp4")
                time.sleep(.6)  # MPC adds /add to commands received within 500 ms.
                forward_launch(frame, proc, [archive, "/start", "15000"])
                wait_for(lambda: gpui("archived.mp4"))
                wait_for(lambda: 15000 <= position() < 20000)
                assert not (root / "archived.mp4").exists()
                requests = []
                handler = http_origin(data, True, requests, "video/mp4")
                with ThreadingHTTPServer(("127.0.0.1", 0), handler) as server:
                    threading.Thread(target=server.serve_forever, daemon=True).start()
                    try:
                        time.sleep(.6)
                        url = f"http://127.0.0.1:{server.server_port}/range.mp4?token=%2F&n=2"
                        forward_launch(frame, proc, [url, "/start", "9000"])
                        wait_for(lambda: gpui("range.mp4"))
                        wait_for(lambda: 9000 <= position() < 14000)
                        saved = root / "downloads" / "range.mp4"
                        wait_for(saved.is_file)
                        assert saved.read_bytes() == data and len(requests) > 1, requests
                        check_display(ui, frame)
                        print("Forwarded ZIP and HTTP offsets passed,", len(requests), "requests, saved bytes matched")
                    finally:
                        server.shutdown()
            USER.PostMessageW(ui, 16, 0, 0)
            assert proc.wait(15) == 0 and not list(root.glob("mpc-stream-*"))
            if not direct:
                assert min(i for i, _, _ in seed.requests) >= len(data) // 2 // piece
            print("Magnet", "x.pe" if direct else "tracker", "metadata", seed.metadata_requests,
                  "movie blocks", len(seed.requests), "playback", first, "to", last, "ms")
        finally:
            if proc and proc.poll() is None:
                proc.terminate()
                proc.wait()
            for server in (tracker, seed):
                server.shutdown()
                server.server_close()


def check_delayed_seek(player, drop=drop_files):
    with tempfile.TemporaryDirectory(prefix="redux-slow-peer-") as temp:
        root = Path(temp)
        video = root / "slow.mp4"
        subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-f", "lavfi", "-i",
                        "testsrc2=size=960x540:rate=24:duration=180", "-an", "-c:v",
                        "libx264", "-preset", "ultrafast", "-movflags", "+faststart",
                        str(video)], check=True)
        data = video.read_bytes()
        video.unlink()
        piece = 256 * 1024
        info = {b"name": b"slow.mp4", b"private": 1, b"length": len(data), b"piece length": piece,
                b"pieces": b"".join(hashlib.sha1(data[i:i + piece]).digest()
                                     for i in range(0, len(data), piece))}
        with socket.socket() as probe:
            probe.bind(("127.0.0.1", 0))
            port = probe.getsockname()[1]
        exe = root / "MPC-REDUX.exe"
        shutil.copy2(player, exe)
        exe.with_suffix(".ini").write_text(
            f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}KeepHistory=0\nNetworkReceiveTimeout=2\n"
            f"SnapShotPath={root}\\\nSnapShotExt=.png\nSnapShotSubtitles=1\nShowOSD=0\nEnableSubtitles=1\n"
            f"[WebServer]\nEnableWebServer=1\nPort={port}\nLocalhostOnly=1\n"
            "[Video]\nVideoRenderer=5\n", encoding="utf-16")
        torrent, seed, tracker = serve(root, data, info)
        # Make the first piece arrive after the native HTTP format probe would
        # have timed out. Keep the file incomplete during the subsequent jump.
        seed.first_delay = 6
        seed.block_delay = .005
        proc = None
        try:
            env = dict(os.environ, TEMP=temp, TMP=temp, LOCALAPPDATA=temp)
            torrent = torrent.rename(root / "\u8a66\u9a13 #1.TORRENT")
            proc = subprocess.Popen([str(exe), "/new"], cwd=temp, env=env)

            def position():
                assert proc.poll() is None, f"Player exited with {proc.returncode}"
                try:
                    with urllib.request.urlopen(f"http://127.0.0.1:{port}/variables.html", timeout=1) as r:
                        match = re.search(rb'<p id="position">(\d+)</p>', r.read())
                        return int(match[1]) if match else 0
                except OSError:
                    return 0

            def window(cls):
                return next((h for h, c, _ in windows(proc.pid) if c == cls), None)

            ui = wait_for(lambda: window("Zed::Window"), 30)
            check_display(ui)
            time.sleep(.5)
            drop(ui, proc, [torrent])
            try:
                wait_for(lambda: tracker.announces, 12)
            except TimeoutError as e:
                raise AssertionError("Dropped torrent never reached the local tracker") from e
            # Use a separate directory and unrelated name to rule out automatic sibling loading.
            sub = root / "external" / "delayed caption.srt"
            sub.parent.mkdir()
            sub.write_text("1\n00:00:00,000 --> 00:02:58,000\nDropped while connecting\n", encoding="utf-8-sig")
            drop(ui, proc, [sub])
            time.sleep(.4)
            assert not seed.requests, "Test subtitle arrived after the first video bytes"
            frame = wait_for(lambda: window("MPC-BE"), 60)
            start = wait_for(lambda: (p if (p := position()) > 500 else None), 30)
            assert start < 10000
            assert seed.requests and sum(block[2] for block in seed.requests) < len(data) // 2
            USER.PostMessageW(frame, 0x111, 893, 0)  # Go to position
            time.sleep(.7)
            for char in "00:01:40.000":
                USER.PostMessageW(ui, 0x102, ord(char), 1)
            USER.PostMessageW(ui, 0x100, 13, 1)
            USER.PostMessageW(ui, 0x101, 13, 0xc0000001)
            try:
                at = wait_for(lambda: (p if 99000 <= (p := position()) < 104000 else None), 15)
                advanced = wait_for(lambda: (p if (p := position()) > at + 500 else None), 20)
            except TimeoutError as e:
                raise AssertionError(f"Seek to 100000 ms failed at {position()} ms") from e
            assert advanced < 110000
            assert sum(block[2] for block in seed.requests) < len(data)
            USER.PostMessageW(frame, 0x111, 888, 0)  # Pause on the same frame for each comparison.
            time.sleep(.6)
            visible = snapshot(root, ui, "delayed")
            USER.PostMessageW(frame, 0x111, 956, 0)
            time.sleep(.4)
            hidden = snapshot(root, ui, "hidden")
            assert visible != hidden, "Subtitle dropped during startup was missing from the video"
            USER.PostMessageW(frame, 0x111, 956, 0)
            time.sleep(.4)
            assert snapshot(root, ui, "restored") == visible, "Subtitle did not toggle back on"
            USER.PostMessageW(ui, 0x10, 0, 0)
            assert proc.wait(15) == 0
            print(f"Delayed peer: jumped from {start} to {at} ms and advanced to {advanced} ms during download")
            print("The caption dropped before the first piece was visible after the seek and toggled correctly")
        finally:
            if proc and proc.poll() is None:
                proc.terminate()
                proc.wait()
            for server in (tracker, seed):
                server.shutdown()
                server.server_close()


def main():
    with tempfile.TemporaryDirectory(prefix="redux-torrent-") as temp:
        root = Path(temp)
        torrent, seed, tracker, sub_piece, style = fixture(root)
        app = root / "app"
        app.mkdir()
        exe = app / "MPC-REDUX.exe"
        shutil.copy2(ROOT / "target/player/MPC-REDUX.exe", exe)
        (app / "MPC-REDUX.ini").write_text(
            f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}"
            f"SnapShotPath={app}\\\nSnapShotExt=.png\nSnapShotSubtitles=1\nShowOSD=0\n"
            "EnableSubtitles=1\nKeepHistory=0\n[Video]\nVideoRenderer=5\n"
            '[Commands2]\nCommandMod0=1001 3 7b "" 5 0 0 0\n'
            'CommandMod1=956 3 7a "" 5 0 0 0\n'
            'CommandMod2=804 3 79 "" 5 0 0 0\n', encoding="utf-16")
        env = dict(os.environ, TEMP=str(root), TMP=str(root), LOCALAPPDATA=str(root))
        proc = subprocess.Popen([str(exe), "/new", str(torrent)], cwd=app, env=env)
        try:
            def find(cls, title=""):
                assert proc.poll() is None, f"Player exited: {proc.returncode}"
                return next((h for h, c, t in windows(proc.pid) if c == cls and title in t), None)

            ui = wait_for(lambda: find("Zed::Window"), 30)
            check_display(ui)
            time.sleep(3)  # Metadata populates the two-row video chooser.
            def click(dx, dy):
                width, height = dimensions(ui)
                scale = USER.GetDpiForWindow(ui) / 96
                point = int(width / 2 + dx * scale) | (int(height / 2 + dy * scale) << 16)
                for msg in (0x200, 0x201, 0x202):
                    USER.PostMessageW(ui, msg, int(msg == 0x201), point)
                    time.sleep(.1)

            def key(code):
                USER.PostMessageW(ui, 0x100, code, 1)
                USER.PostMessageW(ui, 0x101, code, 0xc0000001)

            def caption_rows(loaded=False, selected=None, alternate=False, lyrics=False):
                key(0x7b)
                time.sleep(.7)
                rows = buttons(ui)
                names = [b["name"] for b in rows]
                directory = "alternate" if alternate else "subtitles"
                leaf = "movie.en.hi.LRC" if lyrics else "movie.en.hi.srt"
                source = f"{directory}/{leaf}"
                assert not any(".srt.style" in name for name in names), names
                assert all("mpc-stream-" not in name and "caption-" not in name for name in names), names
                if loaded:
                    matches = [b for b in rows if b["name"].endswith(" · " + source)]
                    assert len(matches) == 1, ("Loaded torrent subtitle name", names)
                    title = f"{leaf} [English] [hearing impaired]"
                    if not lyrics:
                        title += f"  ·  {directory}"
                    assert matches[0]["name"] == f"{title} · {source}", names
                    assert not any(name.startswith(source + " · ") for name in names), names
                    if selected is not None:
                        assert matches[0]["selected"] is selected, matches
                else:
                    matches = [b for b in rows if b["name"].startswith(source + " · ")]
                    assert len(matches) == 1, names
                return matches[0]

            def choose_caption(loaded=False, selected=None, alternate=False, lyrics=False):
                row = caption_rows(loaded, selected, alternate, lyrics)
                width, height = dimensions(ui)
                scale = USER.GetDpiForWindow(ui) / 96
                click((row["x"] - .5) * width / scale, (row["y"] - .5) * height / scale)

            click(0, 40)  # second video in the centered chooser
            wait_for(lambda: find("Zed::Window", "second/movie.mkv"), 60)
            frame = wait_for(lambda: find("MPC-BE"), 30)
            time.sleep(2)
            USER.PostMessageW(frame, 0x111, 888, 0)
            time.sleep(.5)
            before = snapshot(app, ui, "before")
            assert not any(index == sub_piece for index, _, _ in seed.requests), (
                "Subtitle piece was downloaded before it was selected")
            choose_caption()
            wait_for(lambda: any(index == sub_piece for index, _, _ in seed.requests), 30)
            time.sleep(1)
            loaded = snapshot(app, ui, "loaded")
            assert loaded != before, "Torrent subtitle did not change the frame"
            caption_rows(loaded=True, selected=True)
            key(0x1b)  # Dismiss chooser before toggling subtitles.
            key(0x7a)
            time.sleep(.5)
            assert snapshot(app, ui, "off") == before, "Disabling subtitles did not restore the original frame"
            cached = list(root.glob("mpc-stream-*/caption-*/subtitle.srt"))
            assert len(cached) == 1, cached
            companion = Path(str(cached[0]) + ".style")
            assert companion.read_bytes() == style, "Cached companion does not match torrent bytes"
            # Compare to the same paused frame, and count saturated red pixels
            # absent from that frame. This verifies renderer output, not just IO.
            def red_pixels(frame):
                return sum(r > 180 and g < 80 and b < 80
                           for r, g, b in zip(frame[0::3], frame[1::3], frame[2::3]))

            assert red_pixels(loaded) > red_pixels(before) + 50, (
                "Styled caption did not produce red renderer pixels", red_pixels(before), red_pixels(loaded))
            choose_caption(loaded=True, selected=False)
            time.sleep(.8)
            assert snapshot(app, ui, "reselected") == loaded, "Reselecting the torrent caption changed its pixels"
            assert list(root.glob("mpc-stream-*/caption-*/subtitle.srt")) == cached
            caption_rows(loaded=True, selected=True)
            key(0x1b)
            assert tracker.announces and seed.requests
            # Select the same leaf name in another torrent directory. Its
            # identical text must not inherit the first caption's companion.
            choose_caption(alternate=True)
            time.sleep(.8)
            alternate_frame = snapshot(app, ui, "alternate")
            assert alternate_frame != before, "Unstyled caption was not rendered"
            assert red_pixels(alternate_frame) <= red_pixels(before) + 10, (
                "Unstyled caption inherited red style", red_pixels(before), red_pixels(alternate_frame))
            cached_all = list(root.glob("mpc-stream-*/caption-*/subtitle.srt"))
            assert len(cached_all) == 2 and cached[0] in cached_all, cached_all
            unstyled = next(path for path in cached_all if path != cached[0])
            assert not Path(str(unstyled) + ".style").exists(), "Unexpected alternate companion"
            caption_rows(loaded=True, selected=True, alternate=True)
            key(0x1b)
            print("Local torrent: styled SRT produced red pixels; same-leaf unstyled SRT did not")
            choose_caption(lyrics=True)
            time.sleep(.8)
            lyric_frame = snapshot(app, ui, "lyrics")
            assert lyric_frame not in (before, loaded, alternate_frame), "LRC track did not render"
            assert len(list(root.glob("mpc-stream-*/caption-*/subtitle.lrc"))) == 1
            caption_rows(loaded=True, selected=True, lyrics=True)
            key(0x1b)

            # While a new torrent awaits a choice, the current local graph can
            # still be open. A dropped caption must belong to the next video.
            sub = app / "choose.srt"
            sub.write_text("1\n00:00:00,000 --> 00:00:58,000\nFor the next film\n", encoding="utf-8-sig")
            local = root / "0.mkv"

            def open_local(label):
                drop_files(ui, proc, [local])
                wait_for(lambda: find("Zed::Window", local.name), 15)
                time.sleep(.5)
                USER.PostMessageW(frame, 0x111, 888, 0)
                time.sleep(.5)
                return snapshot(app, ui, label)

            def queue_for_choice(forward=False):
                send, destination = (forward_launch, frame) if forward else (drop_files, ui)
                send(destination, proc, [torrent])
                time.sleep(3)
                send(destination, proc, [sub])
                time.sleep(.5)

            for method in ("drop", "forward"):
                previous = open_local(method + "-previous")
                queue_for_choice(forward=method == "forward")
                assert snapshot(app, ui, method + "-waiting") == previous, "Queued caption leaked onto the previous graph"
                click(0, 40)
                wait_for(lambda: find("Zed::Window", "second/movie.mkv"), 20)
                time.sleep(1)
                USER.PostMessageW(frame, 0x111, 888, 0)
                time.sleep(.5)
                queued = snapshot(app, ui, method + "-queued")
                assert queued != before and queued != loaded, "Expected the separately supplied subtitle"
                key(0x7a)
                time.sleep(.5)
                assert snapshot(app, ui, method + "-queued-off") == before, "Caption attached to the wrong video"
                key(0x7a)
                time.sleep(.3)
                print(method, "retained caption until choice and protected the old graph")
            queue_for_choice()
            key(0x79)  # Close the pending source before picking a video.
            wait_for(lambda: any(h == ui and t == "MPC-REDUX" for h, _, t in windows(proc.pid)), 8)
            assert open_local("after-cancel") == previous, "Cancelled request leaked onto the next graph"
            print("Video chooser retained the caption, protected the old graph and cleared it on cancellation")
            USER.PostMessageW(ui, 0x10, 0, 0)
            assert proc.wait(15) == 0
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait()
            for server in (tracker, seed):
                server.shutdown()
                server.server_close()


if __name__ == "__main__":
    check_magnet(ROOT / "target/player/MPC-REDUX.exe", direct=False)
    check_magnet(ROOT / "target/player/MPC-REDUX.exe", direct=True)
    check_magnet(ROOT / "target/player/MPC-REDUX.exe", direct=True, forward=True)
    check_delayed_seek(ROOT / "target/player/MPC-REDUX.exe")
    main()
