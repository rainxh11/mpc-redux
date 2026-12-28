"""Compare a DWM thumbnail of the player's taskbar window with its video.

No desktop input. Only a temporary player and a test-owned DWM destination
are displayed on the secondary monitor. The visual sample is a synthetic clip.
"""
import argparse
import ctypes as c
from ctypes import wintypes as w
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

from smoke import ROOT, USER, check_display, display_settings, secondary_display, wait_for, windows

DWM = c.windll.dwmapi
GDI = c.windll.gdi32
USER.CreateWindowExW.restype = w.HWND
USER.GetDC.restype = w.HDC
USER.ReleaseDC.argtypes = (w.HWND, w.HDC)
GDI.GetPixel.argtypes = (w.HDC, c.c_int, c.c_int)
DWM.DwmRegisterThumbnail.argtypes = (w.HWND, w.HWND, c.POINTER(w.HANDLE))
DWM.DwmUnregisterThumbnail.argtypes = (w.HANDLE,)


class ThumbnailProperties(c.Structure):
    _fields_ = [("flags", w.DWORD), ("destination", w.RECT), ("source", w.RECT),
                ("opacity", w.BYTE), ("visible", w.BOOL), ("client_only", w.BOOL)]


def settle(seconds=.6):
    end = time.monotonic() + seconds
    msg = w.MSG()
    while time.monotonic() < end:
        while USER.PeekMessageW(c.byref(msg), None, 0, 0, 1):
            USER.TranslateMessage(c.byref(msg))
            USER.DispatchMessageW(c.byref(msg))
        time.sleep(.02)
    DWM.DwmFlush()


def sample(window, width, height):
    check_display(window)
    origin = w.POINT()
    assert USER.ClientToScreen(window, c.byref(origin))
    dc = USER.GetDC(None)
    try:
        result = []
        for y in (height // 3, 2 * height // 3):
            for x in (width // 3, 2 * width // 3):
                assert USER.WindowFromPoint(w.POINT(origin.x + x, origin.y + y)) == window
                pixel = GDI.GetPixel(dc, origin.x + x, origin.y + y)
                assert pixel != -1
                result.append(tuple((pixel >> offset) & 255 for offset in (0, 8, 16)))
        return result
    finally:
        USER.ReleaseDC(None, dc)


def thumbnail(dest, source):
    handle = w.HANDLE()
    assert DWM.DwmRegisterThumbnail(dest, source, c.byref(handle)) == 0
    try:
        props = ThumbnailProperties(1 | 4 | 8 | 16, w.RECT(0, 0, 320, 180), w.RECT(), 255, True, True)
        assert DWM.DwmUpdateThumbnailProperties(handle, c.byref(props)) == 0
        settle()
        return sample(dest, 320, 180)
    finally:
        DWM.DwmUnregisterThumbnail(handle)


def run(root, player, renderer):
    _, monitor = secondary_display()
    exe = root / player.name
    shutil.copyfile(player, exe)
    exe.with_suffix(".ini").write_text(
        f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}KeepHistory=0\nShowOSD=0\n"
        "WindowModeStartup=2\nSpecifiedWindowSize=960;540\nUseWin7TaskBar=1\nEnableSubtitles=1\n"
        f"[Video]\nVideoRenderer={renderer}\n", encoding="utf-16")
    movie = root / "quadrants.mkv"
    # A cyan ASS drawing covers only the first sample, even at different DPI.
    movie.with_suffix(".ass").write_text(
        "[Script Info]\nScriptType: v4.00+\nPlayResX: 640\nPlayResY: 360\n"
        "[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, "
        "OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, "
        "Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n"
        "Style: Default,Arial,40,&H00FFFF00,&H000000FF,&H00000000,&H60000000,0,0,0,0,100,100,0,0,"
        "1,0,0,7,10,10,10,1\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, "
        "MarginV, Effect, Text\nDialogue: 0,0:00:00.00,0:00:58.00,Default,,0,0,0,,"
        r"{\an7\pos(130,50)\p1}m 0 0 l 160 0 160 120 0 120" "\n", encoding="utf-8-sig")
    subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i",
                    "color=c=red:s=640x360:r=24:d=60,drawbox=320:0:320:180:lime:t=fill,"
                    "drawbox=0:180:320:180:blue:t=fill,drawbox=320:180:320:180:yellow:t=fill",
                    "-an", "-c:v", "libx264", "-preset", "ultrafast", str(movie)], check=True)
    env = dict(os.environ, TEMP=str(root), TMP=str(root), LOCALAPPDATA=str(root))
    proc = subprocess.Popen([exe, "/new", movie], cwd=root, env=env)
    dest = None
    try:
        def find(name):
            assert proc.poll() is None
            return next((h for h, cls, title in windows(proc.pid)
                         if cls == name and movie.name in title), None)

        frame = wait_for(lambda: find("MPC-BE"), 20)
        ui = wait_for(lambda: find("Zed::Window"))
        check_display(ui, frame)
        settle(1.2)
        dest = USER.CreateWindowExW(0x08000088, "STATIC", "Thumbnail check", 0x80000100,
                                    monitor.work.right - 380, monitor.work.top + 60, 320, 180,
                                    None, None, None, None)
        assert dest
        check_display(dest)
        USER.ShowWindow(dest, 4)
        USER.UpdateWindow(dest)
        video = thumbnail(dest, frame)
        controls = thumbnail(dest, ui)
        print("Native video", video, "taskbar source", controls, flush=True)
        expected = [(255, 0, 0), (0, 255, 0), (0, 0, 255), (255, 255, 0)]

        def matches(pixels, colors=expected):
            return all(abs(a - b) < 60 for p, q in zip(pixels, colors)
                       for a, b in zip(p, q))
        captioned = [(0, 255, 255)] + expected[1:]
        assert matches(video, captioned), "DWM could not see the subtitled video"
        assert matches(controls, captioned), "The thumbnail is missing the video or subtitle"
        USER.SendMessageW(frame, 0x111, 888, 0)  # ID_PLAY_PAUSE
        USER.SendMessageW(frame, 0x111, 956, 0)  # ID_STREAM_SUB_ONOFF
        settle(1.2)
        assert matches(thumbnail(dest, ui)), "Paused thumbnail lost video"
        USER.PostMessageW(ui, 0x112, 0xf020, 0)  # SC_MINIMIZE
        wait_for(lambda: USER.IsIconic(ui))
        settle(1.2)
        minimized = thumbnail(dest, ui)
        print("Minimized", minimized, flush=True)
        assert matches(minimized), "Minimized thumbnail lost video"
        USER.PostMessageW(ui, 0x112, 0xf120, 0)  # SC_RESTORE
        wait_for(lambda: not USER.IsIconic(ui))
        settle()
        check_display(ui, frame)
        assert matches(thumbnail(dest, ui)), "Restored thumbnail lost video"
        USER.PostMessageW(ui, 16, 0, 0)
        assert proc.wait(15) == 0
    finally:
        if dest:
            USER.DestroyWindow(dest)
        if proc.poll() is None:
            proc.terminate()
            proc.wait()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--player", type=Path, default=ROOT / "target/player/MPC-REDUX.exe")
    parser.add_argument("--renderer", choices=["evr-cp", "mpcvr"], default="evr-cp")
    args = parser.parse_args()
    os.environ["MPC_TEST_SECONDARY"] = "1"
    with tempfile.TemporaryDirectory(prefix="redux-taskbar-") as folder:
        run(Path(folder), args.player, {"evr-cp": 3, "mpcvr": 5}[args.renderer])
