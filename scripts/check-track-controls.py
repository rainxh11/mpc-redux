"""Exercise GPUI audio and subtitle controls in an isolated player process.

Requires Windows, ffmpeg, ffprobe and an already-built target/player binary.
Set MPC_TEST_SECONDARY=1 and connect a secondary display before running. The
script sends messages only to windows belonging to its player; it never uses
the desktop keyboard, pointer or clipboard. --fixture-only does not launch it.
"""
import argparse
import configparser
import ctypes
import ctypes.wintypes as win
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

from smoke import (ROOT, USER, buttons, check_display, dimensions, display_settings,
                   secondary_display, wait_for, windows)

USER.GetDlgCtrlID.argtypes = [win.HWND]
USER.GetDlgCtrlID.restype = ctypes.c_int


def fixture(root):
    """Create local media with actual subtitle and silent audio streams."""
    subtitle = root / "embedded.srt"
    subtitle.write_text("1\n00:00:00,000 --> 00:00:58,000\nEmbedded caption\n", encoding="utf-8")
    clip = root / "track-controls.mkv"
    subprocess.run(["ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i",
                    "color=c=0x203040:size=960x540:rate=24:duration=180",
                    "-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo:d=180",
                    "-i", str(subtitle), "-map", "0:v", "-map", "1:a", "-map", "2:s",
                    "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac",
                    "-c:s", "srt", "-metadata:s:a:0", "language=eng",
                    "-metadata:s:s:0", "language=eng", str(clip)], check=True)
    streams = json.loads(subprocess.check_output(
        ["ffprobe", "-v", "error", "-show_entries", "stream=codec_type,channels",
         "-of", "json", str(clip)], encoding="utf-8"))["streams"]
    assert [s["codec_type"] for s in streams] == ["video", "audio", "subtitle"], streams
    assert streams[1]["channels"] == 2, streams
    external_dir = root / "external"
    external_dir.mkdir()
    external = external_dir / "distinct external audio.wav"
    subprocess.run(["ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i",
                    "anullsrc=r=48000:cl=stereo:d=180", "-c:a", "pcm_s16le",
                    "-metadata", "title=Distinct external audio", str(external)], check=True)
    external_streams = json.loads(subprocess.check_output(
        ["ffprobe", "-v", "error", "-show_entries", "stream=codec_type,channels",
         "-of", "json", str(external)], encoding="utf-8"))["streams"]
    assert len(external_streams) == 1 and external_streams[0] == {"codec_type": "audio", "channels": 2}, external_streams
    return clip, external


def exercise(root, clip, external):
    app = root / "app"
    app.mkdir()
    exe = app / "MPC-REDUX.exe"
    shutil.copy2(ROOT / "target/player/MPC-REDUX.exe", exe)
    profile = exe.with_suffix(".ini")
    profile.write_text(
        f"; MPC-BE\n[Audio]\nMute=1\nGain=0.0\nAutoVolumeControl=0\n"
        "EnableTimeShift=0\nTimeShift=140\n[Settings]\n"
        f"{display_settings()}KeepHistory=0\nShowOSD=0\nEnableSubtitles=1\n"
        "ForcedSubtitles=0\nUseDefaultsubtitlesStyle=0\nSubDelayInterval=500\n"
        "WindowModeStartup=2\nSpecifiedWindowSize=1152;864\n[Video]\nVideoRenderer=5\n",
        encoding="utf-16")
    env = dict(os.environ, TEMP=str(root), TMP=str(root), LOCALAPPDATA=str(root))
    proc = subprocess.Popen([str(exe), "/new", str(clip)], cwd=app, env=env)
    try:
        def find(cls):
            assert proc.poll() is None, f"Player exited: {proc.returncode}"
            return next((h for h, c, t in windows(proc.pid) if c == cls and clip.name in t), None)

        frame = wait_for(lambda: find("MPC-BE"), 25)
        ui = wait_for(lambda: find("Zed::Window"), 25)
        check_display(frame, ui)

        def rows():
            assert proc.poll() is None, proc.returncode
            return buttons(ui)

        def row(label):
            matches = [r for r in rows() if r["name"] == label or r["name"].startswith(label + " · ")]
            assert len(matches) <= 1, (label, matches)
            return matches[0] if matches else None

        def shown(label):
            return wait_for(lambda: row(label), 15)

        def click(label):
            width, height = dimensions(ui)
            # The tool menus scroll. Send a wheel message to this player's own
            # window with screen coordinates inside the menu, never global input.
            for _ in range(14):
                item = row(label)
                if item and .10 <= item["y"] <= .92:
                    break
                anchor = item or row("Audio") or row("Subtitles")
                x = round((anchor["x"] if anchor else .5) * width)
                point = win.POINT(x, height // 2)
                assert USER.ClientToScreen(ui, ctypes.byref(point))
                delta = 120 if item and item["y"] < .10 else -120
                check_display(frame, ui)
                USER.SendMessageW(ui, 0x20A, (delta & 0xffff) << 16,
                                  (point.x & 0xffff) | ((point.y & 0xffff) << 16))
                time.sleep(.15)
            else:
                raise AssertionError(f"Could not scroll {label!r} into view")
            x, y = round(item["x"] * width), round(item["y"] * height)
            assert 0 <= x < width and 0 <= y < height, (label, item)
            check_display(frame, ui)
            point = x | (y << 16)
            for msg in (0x200, 0x201, 0x202):
                USER.SendMessageW(ui, msg, int(msg == 0x201), point)
            time.sleep(.3)

        def selected(label, expected):
            return wait_for(lambda: (r if (r := row(label)) and r["selected"] == expected else None), 10)

        def command(value):
            check_display(frame, ui)
            USER.PostMessageW(frame, 0x111, value, 0)

        # This is the same native WM_COMMAND route as Alt+A and Alt+S.
        time.sleep(1.5)
        command(1000)
        shown("Audio controls")
        before_rows = rows()
        before_selected = [r["name"] for r in before_rows if r["selected"] is True]
        assert len(before_selected) == 1, before_rows
        click("Load audio file…")
        dialog = wait_for(lambda: next((h for h, cls, title in windows(proc.pid)
                                        if cls == "#32770" and title == "Choose audio files"), None))
        check_display(dialog)
        USER.GetWindow.restype = win.HWND
        owner = USER.GetWindow(dialog, 4)  # GW_OWNER
        owner_pid = win.DWORD()
        USER.GetWindowThreadProcessId(owner, ctypes.byref(owner_pid))
        assert owner and owner_pid.value == proc.pid, "Audio picker is not owned by the player"
        controls = []

        @ctypes.WINFUNCTYPE(win.BOOL, win.HWND, win.LPARAM)
        def child(hwnd, _):
            name = ctypes.create_unicode_buffer(256)
            USER.GetClassNameW(hwnd, name, len(name))
            controls.append((hwnd, name.value, USER.GetDlgCtrlID(hwnd)))
            return True

        USER.EnumChildWindows(dialog, child, 0)
        edits = [h for h, cls, ident in controls if cls == "Edit" and ident == 1148]
        opens = [h for h, cls, ident in controls if cls == "Button" and ident == 1]
        assert len(edits) == len(opens) == 1, controls
        for char in str(external):
            USER.PostMessageW(edits[0], 0x102, ord(char), 1)  # WM_CHAR
        USER.PostMessageW(opens[0], 0x00F5, 0, 0)  # BM_CLICK
        wait_for(lambda: not USER.IsWindow(dialog))

        def loaded_audio():
            current = rows()
            names = [r["name"] for r in current]
            added = [name for name in names if name not in {r["name"] for r in before_rows}]
            return added if before_selected[0] in names and len(added) == 1 else None

        added = wait_for(loaded_audio, 20)[0]
        click(added)
        # Selecting a track closes the chooser; reopen it to inspect native state.
        command(1000)
        selected(added, True)
        selected(before_selected[0], False)
        print("Native audio picker loaded a distinct external track")
        click("Audio controls")
        shown("Audio delay 0 ms")
        click("Audio later by 10 ms")
        shown("Audio delay +10 ms")
        click("Audio earlier by 10 ms")
        shown("Audio delay 0 ms")
        selected("Use saved audio delay", False)
        click("Use saved audio delay")
        selected("Use saved audio delay", True)
        shown("Audio delay +140 ms")
        selected("Automatic volume control", False)
        click("Set gain to +10 dB")
        shown("Gain +10.0 dB")
        click("Automatic volume control")
        selected("Automatic volume control", True)

        command(1001)
        shown("Subtitle controls")
        click("Subtitle controls")
        selected("Enable subtitles", True)
        selected("Forced subtitles only", False)
        click("Forced subtitles only")
        selected("Forced subtitles only", True)
        selected("Use default style", False)
        click("Use default style")
        selected("Use default style", True)
        shown("Subtitle delay 0 ms")
        click("Subtitles later by 500 ms")
        shown("Subtitle delay +500 ms")
        click("Subtitles earlier by 500 ms")
        shown("Subtitle delay 0 ms")
        click("Side by side")
        selected("Side by side", True)
        click("Top and bottom")
        selected("Top and bottom", True)
        selected("Side by side", False)
        click("Stereo off")
        selected("Stereo off", True)

        USER.PostMessageW(ui, 0x10, 0, 0)
        assert proc.wait(15) == 0
        settings = configparser.ConfigParser(interpolation=None)
        settings.read(profile, encoding="utf-8-sig")
        assert settings.getboolean("Audio", "EnableTimeShift")
        assert settings.getint("Audio", "TimeShift") == 140
        assert settings.getboolean("Audio", "AutoVolumeControl")
        assert abs(settings.getfloat("Audio", "Gain") - 10.0) < 0.001
        assert settings.getboolean("Settings", "EnableSubtitles")
        assert settings.getboolean("Settings", "ForcedSubtitles")
        assert settings.getboolean("Settings", "UseDefaultsubtitlesStyle")
        print("Track controls, live delays, radio states and saved native settings passed")
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fixture-only", action="store_true", help="Create and verify media without opening windows")
    args = parser.parse_args()
    if not args.fixture_only:
        if os.environ.get("MPC_TEST_SECONDARY") != "1":
            parser.error("MPC_TEST_SECONDARY=1 and a secondary display are required")
        secondary_display()  # Fail before creating or launching any player.
    with tempfile.TemporaryDirectory(prefix="redux-track-controls-") as temp:
        root = Path(temp)
        clip, external = fixture(root)
        if args.fixture_only:
            print("Fixture has video, embedded subtitles and embedded and external stereo silent audio")
            return
        exercise(root, clip, external)


if __name__ == "__main__":
    main()
