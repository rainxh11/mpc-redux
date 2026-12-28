"""Exercise the native subtitle picker using only an isolated player process.

Requires Windows, ffmpeg and the already-built target/player/MPC-REDUX.exe.
No global input, clipboard, registry edits or user media are used.
"""
import ctypes
import ctypes.wintypes as win
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

from smoke import ROOT, USER, buttons as choices, dimensions, check_display, display_settings, wait_for, windows

USER.GetDlgCtrlID.argtypes = [win.HWND]
USER.GetDlgCtrlID.restype = ctypes.c_int


def children(parent):
    result = []

    @ctypes.WINFUNCTYPE(win.BOOL, win.HWND, win.LPARAM)
    def collect(hwnd, _):
        name = ctypes.create_unicode_buffer(256)
        title = ctypes.create_unicode_buffer(512)
        USER.GetClassNameW(hwnd, name, len(name))
        USER.GetWindowTextW(hwnd, title, len(title))
        result.append((hwnd, name.value, title.value, USER.GetDlgCtrlID(hwnd)))
        return True

    USER.EnumChildWindows(parent, collect, 0)
    return result


def main():
    with tempfile.TemporaryDirectory(prefix="redux-picker-") as temp:
        root = Path(temp)
        app, media_dir, subs = (root / n for n in ("app", "media", "external"))
        for directory in (app, media_dir, subs):
            directory.mkdir()
        exe = app / "MPC-REDUX.exe"
        shutil.copy2(ROOT / "target/player/MPC-REDUX.exe", exe)
        media = media_dir / "blank.mkv"
        sub = subs / "custom subtitle.srt"
        sub.write_text("1\n00:00:00,000 --> 00:00:58,000\nCustom picker caption\n", encoding="utf-8-sig")
        subprocess.run(["ffmpeg", "-y", "-loglevel", "error", "-f", "lavfi", "-i",
                        "color=c=0x203040:size=640x360:rate=24:duration=60", "-an",
                        "-c:v", "libx264", "-preset", "ultrafast", str(media)], check=True)
        (app / "MPC-REDUX.ini").write_text(
            f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}"
            f"SnapShotPath={app}\\\nSnapShotExt=.png\nSnapShotSubtitles=1\nShowOSD=0\n"
            f"SubtitlePaths={subs}\n"
            "EnableSubtitles=1\nKeepHistory=0\n[Video]\nVideoRenderer=5\n"
            '[Commands2]\nCommandMod0=809 3 7b "" 5 0 0 0\n'
            'CommandMod2=1001 3 79 "" 5 0 0 0\n'
            'CommandMod1=956 3 7a "" 5 0 0 0\n', encoding="utf-16")
        env = dict(os.environ, TEMP=str(root), TMP=str(root), LOCALAPPDATA=str(root))
        proc = subprocess.Popen([str(exe), "/new", str(media)], cwd=app, env=env)
        try:
            def owned(cls):
                assert proc.poll() is None, f"Player exited: {proc.returncode}"
                return next((h for h, c, t in windows(proc.pid) if c == cls and media.name in t), None)

            frame = wait_for(lambda: owned("MPC-BE"))
            ui = wait_for(lambda: owned("Zed::Window"))

            def key(code):
                USER.PostMessageW(ui, 0x100, code, 1)
                USER.PostMessageW(ui, 0x101, code, 0xc0000001)

            def snapshot(name):
                check_display(ui, frame)
                key(0x74)
                path = wait_for(lambda: next(app.glob("*_snapshot_*.png"), None))
                def completed():
                    try:
                        return path.read_bytes().endswith(b"IEND\xaeB\x60\x82")
                    except PermissionError:
                        return False
                wait_for(completed)
                path.rename(app / (name + ".png"))
                return subprocess.check_output(["ffmpeg", "-loglevel", "error", "-i", str(app / (name + ".png")),
                                                "-pix_fmt", "rgb24", "-f", "rawvideo", "-"])

            def picker():
                key(0x7b)
                return wait_for(lambda: next((h for h, c, t in windows(proc.pid)
                                              if c == "#32770" and h != frame), None))

            time.sleep(1.5)
            USER.PostMessageW(frame, 0x111, 888, 0)  # Pause for identical frames.
            time.sleep(.5)
            before = snapshot("before")
            dialog = picker()
            check_display(dialog)
            all_children = children(dialog)
            edits = [h for h, cls, _, ident in all_children if cls == "Edit" and ident == 1148]
            assert len(edits) == 1, all_children
            for char in str(sub):
                USER.PostMessageW(edits[0], 0x102, ord(char), 1)  # WM_CHAR
            buttons = [h for h, cls, _, ident in all_children if cls == "Button" and ident == 1]
            assert len(buttons) == 1, all_children
            USER.PostMessageW(buttons[0], 0x00F5, 0, 0)  # BM_CLICK
            wait_for(lambda: not USER.IsWindow(dialog))
            time.sleep(1)
            loaded = snapshot("loaded")
            assert loaded != before, "Selected subtitle produced no changed pixels"
            dialog = picker()
            USER.PostMessageW(dialog, 0x111, 2, 0)  # IDCANCEL
            wait_for(lambda: not USER.IsWindow(dialog))
            time.sleep(.5)
            assert snapshot("cancelled") == loaded, "Cancel changed the loaded subtitle"
            key(0x7a)  # Toggle subtitle visibility.
            time.sleep(.5)
            assert snapshot("off") == before, "Turning subtitles off did not restore the original frame"
            key(0x7a)
            time.sleep(.5)
            assert snapshot("restored") == loaded, "Turning subtitles back on changed the caption"
            USER.PostMessageW(ui, 0x10, 0, 0)
            assert proc.wait(15) == 0
            # CLI arguments, Explorer paste and GPUI drops share the file list handler.
            proc = subprocess.Popen([str(exe), "/new", str(sub), str(media)], cwd=app, env=env)
            frame = wait_for(lambda: owned("MPC-BE"))
            ui = wait_for(lambda: owned("Zed::Window"))
            time.sleep(1.5)
            USER.PostMessageW(frame, 0x111, 888, 0)
            time.sleep(.5)
            assert snapshot("mixed") == loaded, "Mixed file list lost the explicit subtitle"
            USER.PostMessageW(ui, 0x10, 0, 0)
            assert proc.wait(15) == 0
            print("Mixed file list selected the video and rendered the external subtitle")
            # An explicitly selected caption in another directory must also
            # reach the first graph when opening a playlist of local files.
            timed = subs / "timed.LRC"
            timed.write_text("[00:00.00]Custom picker caption\n[00:58.00]End\n", encoding="utf-8-sig")
            second = media_dir / "second.mkv"
            shutil.copyfile(media, second)
            proc = subprocess.Popen([str(exe), "/new", str(timed), str(media), str(second)], cwd=app, env=env)
            frame = wait_for(lambda: owned("MPC-BE"))
            ui = wait_for(lambda: owned("Zed::Window"))
            time.sleep(1.5)
            USER.PostMessageW(frame, 0x111, 888, 0)
            time.sleep(.5)
            assert snapshot("playlist") == loaded, "Opening multiple videos lost the explicit LRC caption"

            # Add matching captions after graph creation to exclude native autoload.
            # Both filenames have to remain visible with their own source context.
            dedicated = media_dir / "Subs" / media.stem
            dedicated.mkdir(parents=True)
            first, other = subs / "blank.en.srt", dedicated / "blank.en.srt"
            first.write_text(sub.read_text(encoding="utf-8-sig").replace("Custom picker", "Search path"),
                             encoding="utf-8-sig")
            shutil.copyfile(sub, other)
            key(0x79)
            def found():
                rows = {b["name"]: b for b in choices(ui)}
                if str(first) in rows and str(other) in rows:
                    return rows[str(first)]
            row = wait_for(found)
            check_display(ui, frame)
            width, height = dimensions(ui)
            point = int(width * row["x"]) | (int(height * row["y"]) << 16)
            for msg in (0x200, 0x201, 0x202):
                USER.PostMessageW(ui, msg, int(msg == 0x201), point)
                time.sleep(.1)
            time.sleep(.6)
            assert snapshot("search") not in (before, loaded), "Search result did not render its own cue"
            key(0x79)
            def selected():
                rows = choices(ui)
                return any(b["selected"] and b["name"].endswith(" · " + str(first)) for b in rows)
            wait_for(selected)
            key(0x1b)
            print("Late subtitle search results kept their folder, rendered and stayed selected")
            USER.PostMessageW(ui, 0x10, 0, 0)
            assert proc.wait(15) == 0
            print("The first playlist item rendered the LRC text identically to the SRT")
            print("Native subtitle picker loaded an external SRT; cancel and visibility toggle preserved pixels")
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait()


if __name__ == "__main__":
    main()
