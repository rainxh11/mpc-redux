"""Check the Windows player silhouette over a solid test backdrop.

Only test-owned windows are moved. No global keyboard or pointer input is used.
"""
import ctypes as c
from ctypes import wintypes as w
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

from smoke import (ROOT, USER, buttons, check_display, dimensions, display_settings,
                   secondary_display, wait_for, windows)

USER.CreateWindowExW.restype = w.HWND
gdi = c.windll.gdi32


def client(hwnd):
    origin = w.POINT()
    USER.ClientToScreen(hwnd, c.byref(origin))
    return origin.x, origin.y, *dimensions(hwnd)


def settle():
    end = time.monotonic() + .5
    msg = w.MSG()
    while time.monotonic() < end:
        while USER.PeekMessageW(c.byref(msg), None, 0, 0, 1):
            USER.TranslateMessage(c.byref(msg))
            USER.DispatchMessageW(c.byref(msg))
        time.sleep(.02)


def check_region(hwnd, ui, rounded):
    x, y, width, height = client(ui)
    outer = w.RECT()
    USER.GetWindowRect(hwnd, c.byref(outer))
    region = gdi.CreateRectRgn(0, 0, 0, 0)
    try:
        kind = USER.GetWindowRgn(hwnd, region)
        if not rounded and hwnd == ui:
            assert kind == 0, "GPUI window should use the full display rectangle"
            return
        assert kind == (3 if rounded else 2), (kind, rounded)
        for dx, dy in [(0, 0), (1, 0), (1, 1), (0, 1)]:
            def contains(d):
                a = x - outer.left + (width - 1 - d if dx else d)
                b = y - outer.top + (height - 1 - d if dy else d)
                return bool(gdi.PtInRegion(region, a, b))
            assert contains(1) != rounded
            assert contains(round(8 * USER.GetDpiForWindow(ui) / 96))
    finally:
        gdi.DeleteObject(region)


def verify(ui, frame, backdrop, label, rounded):
    check_display(ui, *([frame] if frame else []))
    check_region(ui, ui, rounded)
    if frame:
        check_region(frame, ui, rounded)
    x, y, width, height = client(ui)
    scale = USER.GetDpiForWindow(ui) / 96
    # Keep this test group together even with other pinned windows on the desktop.
    if frame:
        USER.SetWindowPos(frame, -1, 0, 0, 0, 0, 0x13)
    USER.SetWindowPos(ui, -1, 0, 0, 0, 0, 0x13)
    # Place a white rectangle directly below the native video and GPUI windows.
    assert USER.SetWindowPos(backdrop, frame or ui, x - 40, y - 40, width + 80, height + 80, 0x50)
    USER.InvalidateRect(backdrop, None, True)
    USER.UpdateWindow(backdrop)
    settle()
    assert client(ui) == (x, y, width, height)
    dc = USER.GetDC(None)
    try:
        outside, inside, reference = [], [], []
        for dx, dy in [(0, 0), (1, 0), (1, 1), (0, 1)]:
            def sample(distance):
                a = x + (width - 1 - distance if dx else distance)
                b = y + (height - 1 - distance if dy else distance)
                return gdi.GetPixel(dc, a, b)
            if rounded:
                reference.append(sample(-12))
            outside.append(sample(max(1, round(scale))))
            inside.append(sample(round(7 * scale)))
        print(label, (width, height), [f"{p:06x}" for p in outside], [f"{p:06x}" for p in inside])
        def light(color):
            return all((color >> shift) & 255 > 125 for shift in [0, 8, 16])
        assert all(light(p) for p in reference), (label, reference)
        assert all(light(p) == rounded for p in outside), (label, outside)
        assert not any(light(p) for p in inside), (label, inside)
    finally:
        USER.ReleaseDC(None, dc)
    if rounded:
        check_resize(ui, x, y, width, height, scale)


def check_resize(ui, x, y, width, height, scale):
    # The original invisible resize border is outside the new window region.
    inset = round(7 * scale)
    for dx, dy, hit in [(2, height // 2, 10), (width - 3, height // 2, 11),
                        (width - 3, round(24 * scale), 11), (width - round(23 * scale), 2, 12),
                        (width // 2, 2, 12), (width // 2, height - 3, 15),
                        (inset, inset, 13), (width - inset, inset, 14),
                        (inset, height - inset, 16), (width - inset, height - inset, 17)]:
        point = ((x + dx) & 65535) | (((y + dy) & 65535) << 16)
        actual = USER.SendMessageW(ui, 0x84, 0, point)
        assert actual == hit, (dx, dy, hit, actual)


def check_close_hover(ui):
    x, y, width, height = client(ui)
    scale = USER.GetDpiForWindow(ui) / 96
    center = width - round(23 * scale), round(24 * scale)
    dc = USER.GetDC(None)
    try:
        for i in range(3):
            USER.SendMessageW(ui, 0x200, 0, (center[0] + i) | (center[1] << 16))
            time.sleep(.06)
        time.sleep(.14)
        samples = [gdi.GetPixel(dc, x + dx, y + dy) for dx, dy in
                   [(center[0], 1), (width - 2, center[1]), (width - 2, round(42 * scale))]]
        for pixel in samples:
            red, green, blue = [pixel >> shift & 255 for shift in (0, 8, 16)]
            assert red > 125 and red > 2 * max(green, blue), [hex(p) for p in samples]
        print("Close hover fills the top and right edges")
    finally:
        USER.ReleaseDC(None, dc)
        USER.SendMessageW(ui, 0x200, 0, width // 3 | ((height // 2) << 16))


def check_moves(ui, frame):
    # Send captured client coordinates, without moving the user's pointer.
    x, y, width, height = client(ui)
    pt = (width // 3) | ((height // 2) << 16)
    for down, mask, dx, dy in [(0x204, 2, 45, 32), (0x201, 1, -45, -32)]:
        check_display(ui, *([frame] if frame else []))
        USER.SendMessageW(ui, down, mask, pt)
        try:
            USER.SendMessageW(ui, 0x200, mask, pt + dx + (dy << 16))
            x, y = x + dx, y + dy
            wait_for(lambda: client(ui) == (x, y, width, height), 3)
        finally:
            USER.SendMessageW(ui, down + 1, 0, pt)
        settle()
        assert not any(r["name"].startswith("Audio tracks") for r in buttons(ui))
        if frame:
            check_region(frame, ui, True)
    print("Right and left drags moved the player without opening the menu")


def run(root, media=None):
    exe = root / "MPC-REDUX.exe"
    exe.with_suffix(".ini").write_text(f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}KeepHistory=0\nWindowModeStartup=2\nSpecifiedWindowSize=1800;1080\nShowOSD=0\nOnTop=1\n", encoding="utf-16")
    env = dict(os.environ, TMP=str(root), TEMP=str(root), LOCALAPPDATA=str(root))
    _, display = secondary_display()
    backdrop = USER.CreateWindowExW(0x08000088, "STATIC", "", 0x80000006,
                                    display.work.left + 48, display.work.top + 48, 40, 40,
                                    None, None, None, None)
    assert backdrop
    proc = subprocess.Popen([str(exe), "/new"] + ([str(media)] if media else []), cwd=root, env=env)
    try:
        def find(cls):
            return next((h for h, name, title in windows(proc.pid)
                         if name == cls and (not media or cls == "MPC-BE" or media.name in title)), None)
        ui = wait_for(lambda: find("Zed::Window"))
        frame = wait_for(lambda: find("MPC-BE")) if media else None
        settle()
        check_region(ui, ui, True)
        if frame:
            check_region(frame, ui, True)
        USER.ShowWindowAsync(ui, 3)
        wait_for(lambda: USER.IsZoomed(ui))
        settle()
        USER.ShowWindowAsync(ui, 9)
        wait_for(lambda: not USER.IsZoomed(ui))
        settle()
        verify(ui, frame, backdrop, "playing" if media else "idle", True)
        check_close_hover(ui)
        check_moves(ui, frame)
        if media:
            x, y, width, height = client(ui)
            USER.SetWindowPos(ui, None, x, y, width - 112, height - 63, 0x14)
            settle()
            verify(ui, frame, backdrop, "resized", True)
            original = dimensions(ui)
            USER.ShowWindowAsync(ui, 3)
            wait_for(lambda: USER.IsZoomed(ui))
            settle()
            verify(ui, frame, backdrop, "maximized", False)
            USER.ShowWindowAsync(ui, 9)
            wait_for(lambda: dimensions(ui) == original)
            settle()
            verify(ui, frame, backdrop, "restored", True)
            for state in [True, False]:
                USER.PostMessageW(ui, 0x100, 13, 1)
                USER.PostMessageW(ui, 0x101, 13, 0xc0000001)
                wait_for(lambda: (dimensions(ui) != original) == state)
                settle()
                verify(ui, frame, backdrop, "fullscreen" if state else "windowed", not state)
        USER.PostMessageW(ui, 16, 0, 0)
        assert proc.wait(15) == 0
    finally:
        USER.DestroyWindow(backdrop)
        if proc.poll() is None:
            proc.terminate()
            proc.wait()


def main():
    os.environ["MPC_TEST_SECONDARY"] = "1"
    secondary_display()  # Resolve before creating any visible player or backdrop.
    with tempfile.TemporaryDirectory(prefix="redux-corners-") as tmp:
        root = Path(tmp)
        shutil.copy2(ROOT / "target/player/MPC-REDUX.exe", root)
        clip = root / "fixture.mkv"
        subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i",
                        "color=c=0x203040:size=640x360:rate=24:duration=60", "-an",
                        "-c:v", "libx264", "-preset", "ultrafast", str(clip)], check=True)
        run(root)
        run(root, clip)


if __name__ == "__main__":
    main()
