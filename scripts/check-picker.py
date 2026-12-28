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

from smoke import (ROOT, USER, buttons as choices, dimensions, check_display,
                   display_settings, secondary_display, wait_for, windows)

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
    if os.environ.get("MPC_TEST_SECONDARY") != "1":
        raise SystemExit("MPC_TEST_SECONDARY=1 and a secondary display are required")
    secondary_display()  # Fail before creating the player or opening a dialog.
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
        second_sub = subs / "other subtitle.srt"
        second_sub.write_text("1\n00:00:00,000 --> 00:00:58,000\nSecond picker caption\n", encoding="utf-8-sig")
        # These names are unrelated to the video, preventing native autoload.
        (subs / "supported-lrc.lrc").write_text("[00:00.00]LRC\n", encoding="utf-8")
        (subs / "unsupported-file.txt").write_text("not a subtitle\n", encoding="utf-8")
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
                dialog = wait_for(lambda: next((h for h, c, t in windows(proc.pid)
                                                if c == "#32770" and t == "Load subtitles"), None))
                check_display(dialog)
                USER.GetWindow.restype = win.HWND
                assert USER.GetWindow(dialog, 4) == ui, "Subtitle picker is not owned by the player"
                return dialog

            def picker_controls(dialog):
                def ready():
                    controls = children(dialog)
                    edits = [h for h, cls, _, ident in controls if cls == "Edit" and ident in (1001, 1148)
                             and USER.IsWindowVisible(h)]
                    opens = [h for h, cls, _, ident in controls if cls == "Button" and ident == 1
                             and USER.IsWindowVisible(h)]
                    return (edits[0], opens[0]) if len(edits) == len(opens) == 1 else None
                return wait_for(ready)

            def enter_picker_text(edit, text):
                USER.SendMessageW(edit, 0x00B1, 0, -1)  # EM_SETSEL
                for char in text:
                    USER.PostMessageW(edit, 0x102, ord(char), 1)

            def track_row(path):
                rows = [r for r in choices(ui) if path.name in r["name"] and isinstance(r["selected"], bool)]
                return rows[0] if len(rows) == 1 else None

            def select_track(path):
                row = wait_for(lambda: track_row(path))
                width, height = dimensions(ui)
                point = int(width * row["x"]) | (int(height * row["y"]) << 16)
                for msg in (0x200, 0x201, 0x202):
                    USER.PostMessageW(ui, msg, int(msg == 0x201), point)
                    time.sleep(.1)

            time.sleep(1.5)
            USER.PostMessageW(frame, 0x111, 888, 0)  # Pause for identical frames.
            time.sleep(.5)
            before = snapshot("before")
            dialog = picker()
            edit, confirm = picker_controls(dialog)
            # Navigate to the fixture directory before inspecting the actual
            # shell file list and submitting two quoted filenames together.
            enter_picker_text(edit, str(subs))
            USER.PostMessageW(confirm, 0x00F5, 0, 0)
            def filtered():
                names = [r["name"] for r in choices(dialog)]
                return names if all(any(marker in n for n in names)
                                    for marker in ("custom subtitle", "other subtitle", "supported-lrc")) else None
            names = wait_for(filtered, 10)
            assert not any("unsupported-file" in n for n in names), names
            assert any("Subtitle files" in text for _, cls, text, _ in children(dialog) if cls == "ComboBox"), children(dialog)
            edit, confirm = picker_controls(dialog)
            enter_picker_text(edit, f'"{sub.name}" "{second_sub.name}"')
            USER.PostMessageW(confirm, 0x00F5, 0, 0)  # BM_CLICK
            wait_for(lambda: not USER.IsWindow(dialog))
            time.sleep(1)
            second_pixels = snapshot("loaded-second")
            assert second_pixels != before, "Second selected subtitle produced no changed pixels"
            key(0x79)
            first_track = wait_for(lambda: track_row(sub))
            second_track = wait_for(lambda: track_row(second_sub))
            assert second_track["selected"] and not first_track["selected"], (first_track, second_track)
            select_track(sub)
            time.sleep(.6)
            loaded = snapshot("loaded")
            assert loaded != second_pixels, "The two selected subtitle files rendered identical frames"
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
            print("Native subtitle picker filtered files, loaded two SRTs in selection order, and preserved pixels on cancel")
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait()


if __name__ == "__main__":
    main()
