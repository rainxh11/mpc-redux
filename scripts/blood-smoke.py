"""Exercise the experimental player on a real secondary display with silent video."""
import ctypes as c
import ctypes.wintypes as w
from contextlib import contextmanager
import os
from pathlib import Path
import subprocess
import tempfile
import time
import zlib

import smoke

root = Path(__file__).resolve().parents[1]
user = smoke.USER
gdi = c.windll.gdi32
user.GetDC.restype = w.HDC
user.WindowFromPoint.restype = w.HWND
gdi.GetPixel.argtypes = [w.HDC, c.c_int, c.c_int]
gdi.GetPixel.restype = w.DWORD
user.ReleaseDC.argtypes = [w.HWND, w.HDC]


def owned_windows(process):
    if process.poll() is not None:
        raise RuntimeError(f"Player exited with {process.returncode:#x}")
    visible = smoke.windows(process.pid)
    for hwnd, _, _ in visible:
        smoke.check_display(hwnd)
        rect = w.RECT()
        assert user.GetWindowRect(w.HWND(hwnd), c.byref(rect))
        _, info = smoke.secondary_display()
        b = info.bounds
        assert b.left <= rect.left < rect.right <= b.right
        assert b.top <= rect.top < rect.bottom <= b.bottom
    return visible


def sample(process, hwnd):
    assert hwnd in [h for h, _, _ in owned_windows(process)]
    origin = w.POINT()
    assert user.ClientToScreen(w.HWND(hwnd), c.byref(origin))
    width, height = smoke.dimensions(hwnd)
    scale = min(width / 640, height / 360)
    screen = user.GetDC(None)
    try:
        def pixel(x, y):
            point = w.POINT(round(origin.x + width / 2 + (x - 320) * scale),
                            round(origin.y + height / 2 + (y - 180) * scale))
            if user.WindowFromPoint(point) != hwnd:
                raise AssertionError("Test video is obscured by another window")
            value = gdi.GetPixel(screen, point.x, point.y)
            if value == 0xffffffff:
                raise OSError("GetPixel failed")
            return (value & 255, (value >> 8) & 255, (value >> 16) & 255)

        red, blue = pixel(48, 136), pixel(592, 136)
        if not (red[0] > 180 and red[2] < 70 and blue[0] < 70 and blue[2] > 180):
            return None
        return [pixel(x, y) for x in range(96, 560, 24) for y in (85, 120, 160, 190, 225, 245)]
    finally:
        user.ReleaseDC(None, screen)


def key(process, hwnd, vk):
    assert hwnd in [h for h, _, _ in owned_windows(process)]
    scan = user.MapVirtualKeyW(vk, 0)
    for message, flags in ((0x100, 1), (0x101, 0xc0000001)):
        assert user.PostMessageW(w.HWND(hwnd), message, vk, flags | (scan << 16))


@contextmanager
def player_window(exe, folder, source, monitor):
    profile = folder / "profile"
    profile.mkdir(exist_ok=True)
    env = dict(os.environ, MPC_REDUX_CONFIG_DIR=str(profile))
    process = subprocess.Popen([exe, "/monitor", str(monitor.ordinal), source], env=env, cwd=folder)
    try:
        def player():
            return next((h for h, _, name in owned_windows(process)
                         if "MPC-REDUX" in name or source.name in name), None)
        hwnd = smoke.wait_for(player, 25)

        def surface_ready():
            # DWM can list a just-shown window before it is hit-testable.
            # Wait without sampling other applications or moving focus.
            if hwnd not in [h for h, _, _ in owned_windows(process)]:
                return False
            width, height = smoke.dimensions(hwnd)
            if width < 360 or height < 216:
                return False
            for col in (0.07, 0.5, 0.93):
                point = w.POINT(round(col * width), height // 2)
                assert user.ClientToScreen(w.HWND(hwnd), c.byref(point))
                if user.WindowFromPoint(point) != hwnd:
                    return False
            return True

        smoke.wait_for(surface_ready, 8)
        print("Player window", owned_windows(process), smoke.dimensions(hwnd), flush=True)
        yield process, hwnd
    finally:
        if process.poll() is None:
            for h, _, _ in smoke.windows(process.pid):
                user.PostMessageW(w.HWND(h), 0x10, 0, 0)
            try:
                process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
    assert process.returncode == 0, f"Exit status {process.returncode:#x}"


def dvd_fixture(folder):
    disc = folder / "VIDEO_TS"
    disc.mkdir()
    data = zlib.decompress((root / "crates/blood-ui/tests/fixtures/dvd-menu.zlib").read_bytes())
    for name in ("VIDEO_TS.IFO", "VIDEO_TS.VOB", "VTS_01_0.IFO", "VTS_01_0.VOB", "VTS_01_1.VOB"):
        size = int.from_bytes(data[:4], "little")
        assert 0 < size <= len(data) - 4
        (disc / name).write_bytes(data[4:4+size])
        data = data[4+size:]
    assert not data
    return disc / "VIDEO_TS.IFO"


def dvd_screen(process, hwnd, menu):
    """Find the highlight in the presented surface, then verify the resulting title."""
    assert hwnd in [h for h, _, _ in owned_windows(process)]
    origin = w.POINT()
    assert user.ClientToScreen(w.HWND(hwnd), c.byref(origin))
    width, height = smoke.dimensions(hwnd)
    screen = user.GetDC(None)
    try:
        def pixel(x, y):
            point = w.POINT(origin.x+x, origin.y+y)
            if user.WindowFromPoint(point) != hwnd:
                raise AssertionError("The DVD test window is covered")
            value = gdi.GetPixel(screen, point.x, point.y)
            if value == 0xffffffff:
                raise OSError("GetPixel failed")
            return value & 255, (value >> 8) & 255, (value >> 16) & 255

        red, green, blue = pixel(width//2, height//2)
        if not menu:
            return red > 175 and green < 85 and blue < 85
        if blue < 175 or red > 85 or green > 85:
            return None
        # The first button spans authored pixels x=80..260, y=90..150.
        # Locate its painted interior even with letterboxing and UI chrome.
        x = width//2 - min(width, height*4//3)//4
        marked = []
        for y in range(height//10, height//2, max(2,height//48)):
            r, g, b = pixel(x, y)
            if r > 180 and g > 180 and b < 85:
                marked.append(y)
        return (x, marked[len(marked)//2]) if len(marked) >= 2 else None
    finally:
        user.ReleaseDC(None, screen)


def check_dvd(exe, folder, monitor):
    folder.mkdir()
    disc = dvd_fixture(folder)
    profile = folder / "profile"
    profile.mkdir()
    (profile / "blood-settings-v1.txt").write_text("o\tbStartMainTitle\t1\n", encoding="utf-8")
    with player_window(exe, folder, disc, monitor) as (process, hwnd):
        x, y = smoke.wait_for(lambda: dvd_screen(process, hwnd, True), 15)
        assert hwnd in [h for h, _, _ in owned_windows(process)]
        for msg, buttons in [(0x200, 0), (0x201, 1), (0x202, 0)]:
            assert user.PostMessageW(w.HWND(hwnd), msg, buttons, x | (y << 16))
        smoke.wait_for(lambda: dvd_screen(process, hwnd, False), 10)
        print("Verified DVD menu highlight, pointer activation and title playback.", flush=True)


def run():
    os.environ["MPC_TEST_SECONDARY"] = "1"
    _, info = smoke.secondary_display()
    exe = root / "target/player-blood/MPC-REDUX-Blood.exe"
    with tempfile.TemporaryDirectory(prefix="blood-ui-", dir=root / ".cache") as temp:
        folder = Path(temp)
        movie = folder / "blood-motion.mp4"
        subprocess.run(["ffmpeg", "-hide_banner", "-loglevel", "error", "-f", "lavfi",
                        "-i", "testsrc2=size=640x360:rate=24:duration=20", "-f", "lavfi",
                        "-i", "anullsrc=r=48000:cl=stereo:d=20", "-filter:v",
                        "drawbox=x=16:y=104:w=64:h=64:c=red:t=fill,drawbox=x=560:y=104:w=64:h=64:c=blue:t=fill",
                        "-c:v", "libx264", "-preset", "ultrafast", "-g", "24", "-bf", "0",
                        "-threads", "2", "-c:a", "aac", "-movflags", "+faststart", str(movie)],
                       check=True, timeout=60)
        with player_window(exe, folder, movie, info) as (process, hwnd):
            first = smoke.wait_for(lambda: sample(process, hwnd), 12)
            time.sleep(0.55)
            second = sample(process, hwnd)
            assert second and first != second, "No moving video"
            key(process, hwnd, 0x20)
            time.sleep(0.65)
            paused = sample(process, hwnd)
            time.sleep(0.5)
            assert paused and sample(process, hwnd) == paused, "Playback did not pause"
            key(process, hwnd, 0x20)
            time.sleep(0.5)
            resumed = sample(process, hwnd)
            assert resumed and resumed != paused, "Playback did not resume"
            print("Verified red and blue markers, video motion, pause and resume.", flush=True)
        check_dvd(exe, folder / "authored-dvd", info)


if __name__ == "__main__":
    run()
