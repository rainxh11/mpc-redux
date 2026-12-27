"""Measure left press to native playback state on an isolated Windows player."""
import argparse
import http.client
import os
from pathlib import Path
import re
import shutil
import socket
import statistics
import subprocess
import tempfile
import time

from smoke import ROOT, USER, check_display, dimensions, display_settings, wait_for, windows


def run(folder, binary, clip, baseline, count, bindings="", marker=None, renderer=None, fps=60,
        require_one_frame=False):
    folder.mkdir()
    exe = folder / "MPC-REDUX.exe"
    shutil.copy2(binary, exe)
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    exe.with_suffix(".ini").write_text(
        f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}KeepHistory=0\nShowOSD=1\n"
        "WindowModeStartup=2\nSpecifiedWindowSize=1200;680\n"
        f"[WebServer]\nEnableWebServer=1\nPort={port}\nLocalhostOnly=1\n"
        "[Mouse]\n" + bindings + (f"[Video]\nVideoRenderer={renderer}\n" if renderer else ""),
        encoding="utf-16")
    env = dict(os.environ, TEMP=str(folder), TMP=str(folder), LOCALAPPDATA=str(folder))
    proc = subprocess.Popen([str(exe), "/new", str(clip)], cwd=folder, env=env)
    ui = None
    try:
        def find(cls):
            assert proc.poll() is None, proc.returncode
            return next((h for h, c, title in windows(proc.pid) if c == cls and clip.name in title), None)

        def state():
            client = http.client.HTTPConnection("127.0.0.1", port, timeout=2)
            try:
                client.request("GET", "/variables.html")
                return int(re.search(rb'<p id="state">(-?\d+)</p>', client.getresponse().read())[1])
            except OSError:
                return None
            finally:
                client.close()

        frame = wait_for(lambda: find("MPC-BE"), 20)
        ui = wait_for(lambda: find("Zed::Window"))
        wait_for(lambda: state() == 2)
        time.sleep(.5)
        check_display(ui, frame)
        normal = dimensions(ui)

        def point(offset, button=False):
            width, height = dimensions(ui)
            scale = USER.GetDpiForWindow(ui) / 96
            y = height - round(36 * scale) if button else height // 2
            return (width // 2 + offset) | (y << 16)

        def send(message, xy):
            USER.SendMessageW(ui, message, int(message == 0x201), xy)

        if bindings:
            xy = point(0)
            singles = bindings.startswith("ButtonLeftDblClick=0")
            sequence = (1, 2) if singles else (2, 1)
            for expected in sequence:
                send(0x201, xy)
                assert state() == expected, (bindings, expected)
                send(0x202, xy)
            time.sleep(.6)
            assert state() == sequence[-1] and dimensions(ui) == normal
            print("Rapid presses passed with", bindings.splitlines())
            return

        def measure(label, button=False):
            handler, observed = [], []
            for i in range(count):
                # Alternate locations outside the OS double-click rectangle.
                xy = point(10 if i % 2 else -10, button)
                send(0x200, xy)
                time.sleep(.055)
                expected = 2 if i % 2 else 1
                start = time.perf_counter_ns()
                send(0x201, xy)
                handler.append((time.perf_counter_ns() - start) / 1e6)
                if baseline:
                    send(0x202, xy)
                    while state() != expected:
                        assert time.perf_counter_ns() - start < 2_000_000_000
                        time.sleep(.002)
                else:
                    actual = state()
                    assert actual == expected, (label, i, "before release", actual, expected)
                observed.append((time.perf_counter_ns() - start) / 1e6)
                if not baseline:
                    send(0x202, xy)
                    assert state() == expected, (label, i, "release changed playback")
            time.sleep(.6)
            assert state() == 2, "Unexpected delayed toggle"
            for metric, times in (("mouse-down", handler), ("verified via localhost", observed)):
                print(f"{label} n={len(times)} {metric} ms median={statistics.median(times):.2f} "
                      f"max={max(times):.2f}", flush=True)

        measure("video")
        if baseline:
            return
        measure("play button", button=True)
        # A drag takes precedence once the movement crosses the threshold.
        xy = point(-80)
        send(0x201, xy)
        assert state() == 1
        USER.SendMessageW(ui, 0x200, 1, point(-35))
        send(0x202, point(-35))
        assert state() == 2, "Drag did not restore playback"
        xy = point(0)
        for expected in (1, 2):
            send(0x201, xy)
            assert state() == expected, ("double click", expected)
            send(0x202, xy)
        wait_for(lambda: dimensions(ui)[0] > normal[0])
        time.sleep(.5)
        check_display(ui, frame)
        measure("fullscreen")
        if marker:
            test = subprocess.run([str(marker), str(ui), str(count // 2), str(proc.pid), str(frame)],
                                  text=True, stdout=subprocess.PIPE, timeout=15 + count)
            if test.returncode:
                print(test.stdout, flush=True)
                test.check_returncode()
            steady, changes, gaps = test.stdout.splitlines()[0].split()
            assert steady == "steady" and int(changes) > 0, "Could not read the frame counter"
            print(f"Continuous playback (2 s at {fps} fps) observed {changes} frame changes, "
                  f"{gaps} missing frame numbers")
            failures = []
            for path in ("GPUI", "native"):
                rows = [line.split() for line in test.stdout.splitlines() if line.startswith(path)]
                assert len(rows) == count // 2
                delay = [float(row[2]) for row in rows]
                interval = [float(row[3]) for row in rows]
                sequential = sum(row[4:] == ["1", "1"] for row in rows)
                advance = [int(row[1]) for row in rows]
                if require_one_frame and path == "GPUI":
                    for i, (frames, elapsed, row) in enumerate(zip(advance, delay, rows), 1):
                        if frames > 1 or elapsed > 1000 / fps or row[4:] != ["1", "1"]:
                            failures.append(f"pair {i}: pause +{frames}, resume {elapsed:.3f} ms, "
                                            f"frame increments {row[4:]}")
                print(f"{path} within one frame of {fps} fps (n={len(rows)}) "
                      f"pause={sum(n <= 1 for n in advance)} resume={sum(t <= 1000 / fps for t in delay)} "
                      f"max frames advanced after pause={max(advance)}")
                print(f"{path} first marker change after resume (ms) min={min(delay):.2f} "
                      f"median={statistics.median(delay):.2f} max={max(delay):.2f}")
                print(f"{path} first two frames sequential={sequential}/{len(rows)} "
                      f"interval (ms) median={statistics.median(interval):.2f} max={max(interval):.2f}")
            if failures:
                raise AssertionError("GPUI exceeded the one-frame target or skipped a frame\n"
                                     + "\n".join(failures))
    finally:
        if proc.poll() is None:
            if ui:
                USER.PostMessageW(ui, 16, 0, 0)
            else:
                proc.terminate()
            try:
                proc.wait(8)
            except subprocess.TimeoutExpired:
                proc.terminate()
                proc.wait()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--player", type=Path, default=ROOT / "target/player/MPC-REDUX.exe")
    parser.add_argument("--baseline", action="store_true", help="Release immediately and poll legacy player")
    parser.add_argument("--sample", type=Path)
    parser.add_argument("--marker", action="store_true", help="Probe visible frames on an unobstructed display")
    parser.add_argument("--require-one-frame", action="store_true",
                        help="Fail if any visible GPUI pause or resume misses one frame or skips a frame")
    parser.add_argument("--pairs", type=int, default=10)
    parser.add_argument("--renderer", choices=["evr-cp", "mpcvr"], help="Override the default renderer")
    parser.add_argument("--audio", action="store_true", help="Include a silent audio stream in the fixture")
    parser.add_argument("--fps", type=int, choices=[24, 30, 60], default=60)
    args = parser.parse_args()
    if args.require_one_frame:
        args.marker = True
    if args.pairs < 1 or (args.marker and (args.sample or args.baseline)):
        parser.error("Use positive --pairs, and use --marker only with the generated test video")
    if args.sample and (args.audio or args.fps != 60):
        parser.error("--audio and --fps require the generated test video")
    renderer = {"evr-cp": 3, "mpcvr": 5}.get(args.renderer)
    with tempfile.TemporaryDirectory(prefix="redux-click-") as tmp:
        root = Path(tmp)
        marker = None
        if args.marker:
            os.environ["MPC_TEST_SECONDARY"] = "1"
            marker = root / "measure-presentation.exe"
            subprocess.run(["g++", "-O2", str(ROOT / "scripts/measure-presentation.cpp"), "-o",
                            str(marker), "-ld3d11", "-ldxgi", "-static"], check=True)
        if args.sample:
            video = root / args.sample.name
            shutil.copy2(args.sample, video)
        else:
            video = root / "latency.mkv"
            audio = (["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo:d=60", "-c:a", "aac"]
                     if args.audio else ["-an"])
            subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i",
                            f"nullsrc=s=64x32:r={args.fps}:d=60,"
                            "geq=lum='if(lt(X,8),16,if(gte(X,56),200,"
                            "if(bitand(N,pow(2,floor(X/8)-1)),200,16)))':cb=128:cr=128,"
                            "pad=1280:720:608:344:color=black", *audio,
                            "-c:v", "libx264", "-preset", "ultrafast", str(video)], check=True)
        run(root / "default", args.player, video, args.baseline, args.pairs * 2,
            marker=marker, renderer=renderer, fps=args.fps, require_one_frame=args.require_one_frame)
        if not args.baseline:
            run(root / "custom", args.player, video, False, 2, "ButtonLeft=0\nButtonLeftDblClick=889\n")
            run(root / "singles", args.player, video, False, 2, "ButtonLeftDblClick=0\n")
