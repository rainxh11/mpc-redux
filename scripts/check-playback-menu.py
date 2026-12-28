"""Exercise the GPUI player menu with a disposable two-video-stream file.

Windows only. Requires ffmpeg on PATH and a connected secondary monitor. The
player and its profile are copied to a temporary directory; input is posted
only to its own window. The localhost status page and source frame snapshots provide
independent checks of the menu commands and selected video stream.
"""
import os
from pathlib import Path
import re
import shutil
import socket
import subprocess
import tempfile
import time
import urllib.request

# Force the secondary-display guard before smoke resolves and caches its target.
os.environ["MPC_TEST_SECONDARY"] = "1"
from smoke import ROOT, USER, buttons, check_display, dimensions, display_settings, secondary_display, snapshot, wait_for, windows

def fixture(folder):
    # MPC-BE's internal Matroska splitter deliberately ignores extra video
    # tracks. Its MPEG splitter exposes both PIDs through IAMStreamSelect.
    # A white square advances through four positions, identifying adjacent
    # decoded frames even when the graph clock stays still during frame steps.
    marker = ",".join(f"drawbox=x={128 + 96 * i}:y=120:w=96:h=120:"
                      f"color=white:t=fill:enable='eq(mod(n,4),{i})'" for i in range(4))
    clip = folder / "streams.ts"
    subprocess.run([
        "ffmpeg", "-v", "error", "-y",
        "-f", "lavfi", "-i", f"color=c=red:s=640x360:r=24:d=180,{marker}",
        "-f", "lavfi", "-i", "color=c=blue:s=640x360:r=24:d=180",
        "-map", "0:v:0", "-map", "1:v:0", "-an", "-c:v", "libx264",
        "-preset", "ultrafast", "-g", "24", "-f", "mpegts", str(clip),
    ], check=True)
    return clip


def run(folder, clip):
    exe = folder / "MPC-REDUX.exe"
    shutil.copy2(ROOT / "target/player/MPC-REDUX.exe", exe)
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    exe.with_suffix(".ini").write_text(
        f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}"
        "KeepHistory=0\nShowOSD=0\nWindowModeStartup=2\nSpecifiedWindowSize=1920;1512\n"
        f"SnapShotPath={folder}\\\nSnapShotExt=.png\nSnapShotSubtitles=1\nLoop=0\n"
        f"[WebServer]\nEnableWebServer=1\nPort={port}\nLocalhostOnly=1\n"
        "[Video]\nVideoRenderer=5\n", encoding="utf-16")
    env = dict(os.environ, TEMP=str(folder), TMP=str(folder), LOCALAPPDATA=str(folder))
    proc = subprocess.Popen([str(exe), "/new", str(clip)], cwd=folder, env=env)
    try:
        def find(cls):
            assert proc.poll() is None, f"Player exited: {proc.returncode}"
            return next((h for h, c, title in windows(proc.pid) if c == cls and clip.name in title), None)

        frame = wait_for(lambda: find("MPC-BE"), 20)
        ui = wait_for(lambda: find("Zed::Window"))
        check_display(ui, frame)

        def status():
            try:
                with urllib.request.urlopen(f"http://127.0.0.1:{port}/variables.html", timeout=1) as response:
                    page = response.read()
                return tuple(int(re.search(rb'<p id="' + key + rb'">(-?\d+)</p>', page)[1])
                             for key in (b"state", b"position", b"duration", b"muted"))
            except (OSError, TypeError):
                return None

        def key(vk):
            check_display(ui, frame)
            scan = USER.MapVirtualKeyW(vk, 0) << 16
            assert USER.PostMessageW(ui, 0x100, vk, 1 | scan)
            assert USER.PostMessageW(ui, 0x101, vk, 0xc0000001 | scan)

        def row(name, drag=0):
            check_display(ui, frame)
            entries = buttons(ui)
            matches = [b for b in entries if b["name"] == name or b["name"].startswith(name + " · ")]
            if len(matches) > 1:
                matches = [b for b in matches if b["name"].startswith(name + " · ")]
            assert len(matches) == 1, (name, [b["name"] for b in entries])
            width, height = dimensions(ui)
            x, y = int(matches[0]["x"] * width), int(matches[0]["y"] * height)
            assert 0 <= x < width and 0 <= y < height, (name, x, y)
            xy = x | (y << 16)
            for msg, pressed, point in [(0x200, 0, xy), (0x201, 1, xy),
                                        (0x200, 1, xy + drag), (0x202, 0, xy + drag)]:
                assert USER.PostMessageW(ui, msg, pressed, point)
                time.sleep(.08)

        def phase():
            rgb = snapshot(folder, ui, str(time.monotonic_ns()))
            green = [rgb[(180 * 640 + 176 + i * 96) * 3 + 1] for i in range(4)]
            white = [i for i, value in enumerate(green) if value > 160]
            assert len(white) == 1, green
            return white[0]

        def captured_color():
            # GPUI's transparent window and the renderer have separate HWNDs.
            # Use the renderer's own decoded frame to verify the stream switch.
            rgb = snapshot(folder, ui, str(time.monotonic_ns()))
            red, _, blue = rgb[:3]
            if red > 120 and red > blue * 2:
                return "red"
            if blue > 120 and blue > red * 2:
                return "blue"
            return None

        def menu(section=None):
            key(0x5d)  # Apps key opens the player menu.
            wait_for(lambda: any(b["name"].startswith("Open file") for b in buttons(ui)))
            if section:
                row(section)
            time.sleep(.3)

        def switch_video():
            menu("Video tracks")
            streams = [b for b in buttons(ui) if b["kind"] == "ControlType.RadioButton"]
            assert len(streams) == 2 and sum(bool(b["selected"]) for b in streams) == 1, streams
            row(next(b["name"] for b in streams if not b["selected"]))
            # Let the splitter reconnect and present frames before requesting
            # a snapshot. F5 during reconnection can be discarded.
            time.sleep(.6)

        wait_for(lambda: (s if (s := status()) and s[0] == 2 and s[2] > 50000 and s[3] == 1 else None), 20)
        wait_for(lambda: captured_color() == "red", 15)
        switch_video()
        wait_for(lambda: captured_color() == "blue", 15)
        switch_video()
        wait_for(lambda: captured_color() == "red", 15)
        print("Video tracks switched red to blue and back in captured video")

        menu()
        row("Pause")
        wait_for(lambda: (s if (s := status()) and s[0] == 1 else None))
        paused = status()[1]
        time.sleep(1)
        assert abs(status()[1] - paused) < 250, (paused, status())
        # The native graph uses queued renderer samples going forward but
        # seeks from the graph clock going back. Compare adjacent frames in
        # each direction once the graph has switched modes.
        for direction, step in (("Next frame", 1), ("Previous frame", -1)):
            row(direction)
            first = phase()
            row(direction)
            second = phase()
            print(direction, "decoded markers", first, second)
            assert second == (first + step) % 4, (direction, first, second)
        assert status()[0] == 1
        print("Next frame and Previous frame stepped the decoded image forward and back")
        row("Play")
        wait_for(lambda: (s if (s := status()) and s[0] == 2 else None))
        row("Stop")
        wait_for(lambda: (s if (s := status()) and s[0] == 0 else None))
        print("Player menu pause, play and stop passed")

        if not any(b["name"].startswith("Open file") for b in buttons(ui)):
            menu()
        row("Play")
        wait_for(lambda: (s if (s := status()) and s[0] == 2 else None))

        def displayed_speed():
            names = [b["name"] for b in buttons(ui)]
            reset = next((name for name in names if name.startswith("Normal speed")), "")
            value = re.search(r"(\d+(?:\.\d+)?)×", reset)
            assert value, names
            return float(value[1])

        def rate(label, low, high):
            start = status()
            before = time.monotonic()
            time.sleep(2.5)
            elapsed = time.monotonic() - before
            end = status()
            assert start and end and start[0] == end[0] == 2, (label, start, end)
            measured = (end[1] - start[1]) / (elapsed * 1000)
            assert low <= measured <= high, (label, measured, start, end)
            print(f"{label}: observed {measured:.2f}x")

        assert displayed_speed() == 1
        for action, expected in (("Slower", .95), ("Faster", 1), ("Faster", 1.05)):
            row(action)
            actual = displayed_speed()
            assert actual == expected, (action, expected, actual)
        print("Inline speed adjustments passed at 0.95×, 1× and 1.05×")
        row("Playback speed", drag=24)
        value = displayed_speed()
        assert value > 1.05 and abs(value * 20 - round(value * 20)) < 1e-6, value
        rate("Speed slider", value - .25, value + .25)
        row("Normal speed")
        assert displayed_speed() == 1
        rate("Normal speed", .8, 1.2)
        row("Repeat forever")
        USER.PostMessageW(ui, 16, 0, 0)
        assert proc.wait(15) == 0
        settings = exe.with_suffix(".ini").read_text(encoding="utf-8-sig")
        assert re.search(r"(?m)^Loop=1$", settings), "Repeat forever did not persist"
    finally:
        if proc.poll() is None:
            for hwnd, cls, _ in windows(proc.pid):
                if cls == "Zed::Window":
                    USER.PostMessageW(hwnd, 16, 0, 0)
            try:
                proc.wait(10)
            except subprocess.TimeoutExpired:
                proc.terminate()
                proc.wait()


def main():
    # Fail before creating media or launching a player when no safe display exists.
    secondary_display()
    with tempfile.TemporaryDirectory(prefix="playback-menu-") as temp:
        folder = Path(temp)
        run(folder, fixture(folder))


if __name__ == "__main__":
    main()
