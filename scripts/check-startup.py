"""Measure the rendered transport on first open. Requires Windows and ffmpeg."""
import ctypes as c
from ctypes import wintypes as w
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

from smoke import (ROOT, USER, check_display, dimensions, display_settings,
                   secondary_display, wait_for, windows)

GDI = c.windll.gdi32


def capture(ui, width, height):
    # Capture only the GPUI client, even if another window covers the player.
    screen = USER.GetDC(ui)
    dc = GDI.CreateCompatibleDC(screen)
    bitmap = GDI.CreateCompatibleBitmap(screen, width, height)
    previous = GDI.SelectObject(dc, bitmap)
    try:
        assert USER.PrintWindow(ui, dc, 3)
        pixels = bytearray(width * height * 4)
        buffer = (c.c_ubyte * len(pixels)).from_buffer(pixels)
        assert GDI.GetBitmapBits(bitmap, len(pixels), buffer) == len(pixels)
        return pixels
    finally:
        GDI.SelectObject(dc, previous)
        GDI.DeleteDC(dc)
        GDI.DeleteObject(bitmap)
        USER.ReleaseDC(ui, screen)


def measure(label, pixels, width, height, scale):
    # The test movie is black. The seekbar is the only long bright line.
    def green(x, y):
        return pixels[(y * width + x) * 4 + 1]

    rows = [y for y in range(height // 3, height - 4)
            if all(green(width * n // 16, y) > 70 for n in range(2, 13))]
    assert rows, (label, "no seekbar", width, height)
    rail_y = rows[len(rows) // 2]
    line = [x for x in range(4, width - 4) if green(x, rail_y) > 70]
    inset = (16 if width / scale < 800 else 24) * scale
    compact = height / scale < 320
    print(label, (width, height), "DPI", scale * 96, "seekbar", (line[0], rail_y, line[-1]))
    assert abs(height - rail_y - (54 if compact else 76) * scale) <= 3, label
    assert abs(line[0] - inset) <= 9 * scale, label  # Thumb can extend left.
    assert abs(width - line[-1] - inset) <= 3 * scale, label
    assert len(line) >= .95 * (width - 2 * inset), label

    # Locate the white play/pause glyph in the middle button.
    x0, y0 = width // 2, height - round((22 if compact else 36) * scale)
    radius = round(19 * scale)
    icon = [(x, y) for y in range(y0 - radius, y0 + radius)
            for x in range(x0 - radius, x0 + radius) if green(x, y) > 190]
    assert icon, (label, "no play/pause glyph", x0, y0)
    xs, ys = zip(*icon)
    print(label, "play/pause", (min(xs), min(ys), max(xs), max(ys)))
    assert abs((min(xs) + max(xs)) / 2 - x0) <= 3 * scale, label
    assert abs((min(ys) + max(ys)) / 2 - y0) <= 3 * scale, label


def verify(ui, label):
    time.sleep(.4)
    check_display(ui)
    width, height = dimensions(ui)
    measure(label, capture(ui, width, height), width, height, USER.GetDpiForWindow(ui) / 96)


def run(root, label, settings, expected):
    exe = root / "MPC-REDUX.exe"
    profile = exe.with_suffix(".ini")
    profile.write_text(f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}KeepHistory=0\n"
                       "ShowOSD=0\nOnTop=1\nControlState=19\n" + settings, encoding="utf-16")
    env = dict(os.environ, TEMP=str(root), TMP=str(root), LOCALAPPDATA=str(root))
    proc = subprocess.Popen([exe, "/new", root / "fixture.mkv"], cwd=root, env=env)
    try:
        def playing():
            assert proc.poll() is None, f"Player exited with {proc.returncode}"
            visible = windows(proc.pid)
            if any(cls == "MPC-BE" for _, cls, _ in visible):
                return next((h for h, cls, title in visible
                             if cls == "Zed::Window" and "fixture.mkv" in title), None)

        ui = wait_for(playing)
        # No input, maximize, or resize before measuring the initial layout.
        verify(ui, label)
        rect = w.RECT()
        USER.GetWindowRect(ui, c.byref(rect))
        outer = rect.right - rect.left, rect.bottom - rect.top
        if label == "fit":
            assert all(abs(a - b) <= 1 for a, b in zip(dimensions(ui), expected)), dimensions(ui)
        else:
            assert outer == expected, (label, outer, expected)
        if label == "specified":
            USER.PostMessageW(ui, 0x104, ord("2"), (1 << 29) | 1)  # Alt+2, actual size
            wait_for(lambda: dimensions(ui) == (960, 540))
            verify(ui, "zoom")
            USER.GetWindowRect(ui, c.byref(rect))
            outer = rect.right - rect.left, rect.bottom - rect.top
        USER.PostMessageW(ui, 16, 0, 0)
        assert proc.wait(15) == 0
        assert f"LastWindowSize={outer[0]};{outer[1]}" in profile.read_text(encoding="utf-8-sig").splitlines()
        return outer
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait()


def main():
    with tempfile.TemporaryDirectory(prefix="redux-startup-") as tmp:
        root = Path(tmp)
        shutil.copy2(ROOT / "target/player/MPC-REDUX.exe", root)
        subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i",
                        "color=c=black:size=960x540:rate=24:duration=60", "-an",
                        "-c:v", "libx264", "-preset", "ultrafast", root / "fixture.mkv"], check=True)
        if target := secondary_display():
            work = target[1].work
        else:
            work = w.RECT()
            assert USER.SystemParametersInfoW(0x30, 0, c.byref(work), 0)  # SPI_GETWORKAREA
        width, height = work.right - work.left, work.bottom - work.top
        saved = run(root, "specified", "WindowModeStartup=2\nSpecifiedWindowSize=1618;909\n",
                    (min(1618, width), min(909, height)))
        run(root, "restored", f"WindowModeStartup=1\nLastWindowSize={saved[0]};{saved[1]}\n", saved)
        scale = .5 * min(width / 960, height / 540)
        run(root, "fit", "WindowModePlayback=2\nAutoFitFactor=50\n",
            (int(960 * scale), int(540 * scale)))


if __name__ == "__main__":
    main()
