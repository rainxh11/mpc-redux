"""Exercise GPUI path fields and their owned Windows pickers on a second display."""
import argparse
import ctypes
import ctypes.wintypes as win
import json
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile
import time

from smoke import (ROOT, USER, buttons, check_display, dimensions, display_settings,
                   secondary_display, wait_for, windows)

dialogs = runpy.run_path(str(ROOT / "scripts/check-dialogs.py"))
children, click, key = [dialogs[k] for k in ("children", "click", "key")]
USER.GetWindow.argtypes = [win.HWND, win.UINT]
USER.GetWindow.restype = win.HWND
USER.GetForegroundWindow.restype = win.HWND


def exercise(root, case):
    app = root / "MPC-REDUX.exe"
    shutil.copy2(ROOT / "target/player/MPC-REDUX.exe", app)
    dvd = root / "DVD original"
    web = root / "Web root original"
    dvd.mkdir()
    web.mkdir()
    ytdlp = root / "original yt-dlp.exe"
    ytdlp.write_bytes(b"isolated picker fixture")
    app.with_suffix(".ini").write_text(
        f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}KeepHistory=0\nOnTop=1\n"
        f"[DVD]\nDVDPath={dvd}\n[WebServer]\nWebRoot=*{web}\n"
        f"[OnlineServices]\nYDLExePath={ytdlp}\n"
        '[Commands2]\nCommandMod0=800 3 7b "" 5 0 0 0\nCommandMod1=1016 3 7a "" 5 0 0 0\n',
        encoding="utf-16")
    chosen = root / "Download 試験"
    chosen.mkdir()
    selected_dvd = root / "DVD selected"
    selected_web = root / "Web selected"
    audio_dir = root / "Audio selected"
    subtitle_dir = root / "Subtitles selected"
    for directory in (selected_dvd, selected_web, audio_dir, subtitle_dir):
        directory.mkdir()
    ffmpeg = root / "selected ffmpeg.exe"
    selected_ytdlp = root / "selected yt-dlp.exe"
    for executable in (ffmpeg, selected_ytdlp):
        executable.write_bytes(b"isolated picker fixture")
    config = root / "MPC-REDUX/downloads.json"
    config.parent.mkdir()
    config.write_text(json.dumps({"folder": str(root)}))
    env = dict(os.environ, TEMP=str(root), TMP=str(root), LOCALAPPDATA=str(root))
    proc = subprocess.Popen([app, "/new"], cwd=root, env=env)
    try:
        def find(cls, title=""):
            assert proc.poll() is None, proc.returncode
            return next((h for h, c, t in windows(proc.pid) if c == cls and
                         (not title or title == t)), None)

        def close(h):
            USER.PostMessageW(h, 16, 0, 0)
            wait_for(lambda: not USER.IsWindow(h))

        def press(view, label):
            check_display(view)
            rows = buttons(view)
            matches = [r for r in rows if r["name"].startswith(label)]
            assert len(matches) == 1, (label, [r["name"] for r in rows])
            row, = matches
            assert 0 < row["x"] < 1 and 0 < row["y"] < 1, row
            width, height = dimensions(view)
            scale = USER.GetDpiForWindow(view) / 96
            click(view, row["x"] * width / scale, row["y"] * height / scale)
            time.sleep(.4)

        def open_picker(view, label, title=""):
            # Posted clicks do not activate a window as a physical click does.
            # GPUI chooses a native picker owner using the active GPUI HWND.
            target = USER.GetWindowThreadProcessId(view, None)
            caller = ctypes.windll.kernel32.GetCurrentThreadId()
            assert target and USER.AttachThreadInput(caller, target, True)
            try:
                USER.SetActiveWindow(view)
                assert USER.GetActiveWindow() == view, "could not activate test window"
            finally:
                assert USER.AttachThreadInput(caller, target, False)
            press(view, label)
            picker = wait_for(lambda: find("#32770", title), 6)
            check_display(ui, view, picker)
            owner = USER.GetWindow(picker, 4)
            assert owner == view, ("wrong owner", label, owner, view, USER.GetForegroundWindow())
            wait_for(lambda: not USER.IsWindowEnabled(view), 5)
            return picker

        def cancel(picker):
            USER.PostMessageW(picker, 0x111, 2, 0)
            wait_for(lambda: not USER.IsWindow(picker))
            wait_for(lambda: USER.IsWindowEnabled(view), 5)
            time.sleep(.4)

        def select_path(picker, path):
            def ready_controls():
                items = children(picker)
                return items if any(c == "Edit" and i in (1152, 1001, 1148)
                                    for _, c, _, i in items) else None
            controls = wait_for(ready_controls, 5)
            edit = next((h for h, c, _, i in controls if c == "Edit" and i in (1152, 1001, 1148)), None)
            ok = next((h for h, c, _, i in controls if c == "Button" and i == 1), None)
            assert edit and ok, [(c, i) for _, c, _, i in controls]
            USER.SendMessageW(edit, 0xb1, 0, -1)
            for char in str(path):
                USER.PostMessageW(edit, 0x102, ord(char), 1)
            time.sleep(.3)
            USER.PostMessageW(ok, 0xf5, 0, 0)
            wait_for(lambda: not USER.IsWindow(picker), 10)
            wait_for(lambda: USER.IsWindowEnabled(view), 5)
            time.sleep(.5)

        def search(label):
            key(ui, ord("O"))
            view = wait_for(lambda: find("Zed::Window", "Settings"))
            check_display(view)
            time.sleep(.6)
            click(view, 475, 24)
            time.sleep(.2)
            for char in label:
                USER.PostMessageW(view, 0x102, ord(char), 1)
            time.sleep(.7)
            return view

        def setting_label(view, label):
            matches = [r["name"] for r in buttons(view) if r["name"].startswith(label + " · ")]
            assert len(matches) == 1, (label, matches)
            return matches[0]

        ui = wait_for(lambda: find("Zed::Window", "MPC-REDUX"), 20)
        check_display(ui)
        time.sleep(.6)
        if case in (None, "open"):
            for vk, title, prompts in [
                (0x7b, "Open media", ["Choose media files", "Choose audio files", "Choose subtitles"]),
                (0x7a, "Open folder", ["Choose a folder"]),
            ]:
                key(ui, vk)
                view = wait_for(lambda: find("Zed::Window", title))
                time.sleep(.5)
                for prompt in prompts:
                    cancel(open_picker(view, prompt, prompt))
                    print(prompt, "owned picker and cancellation passed")
                close(view)

        expected = {}
        if case in (None, "settings", "download"):
            fields = [("FFmpeg executable", ffmpeg, False),
                      ("External audio search paths", audio_dir, True),
                      ("External subtitle search paths", subtitle_dir, True)]
            for label, destination, append in fields if case != "download" else []:
                view = search(label)
                initial = setting_label(view, label)
                press(view, label + " · ")
                browse = "Browse for " + label
                cancel(open_picker(view, browse))
                # Cancel the editor too, then inspect this setting rather than an unrelated file.
                key(view, 0x1b)
                time.sleep(.3)
                assert setting_label(view, label) == initial, (label, "cancel changed value")
                press(view, label + " · ")
                select_path(open_picker(view, browse), destination)
                # Picker selection must remain a draft until Save.
                close(view)
                view = search(label)
                assert setting_label(view, label) == initial, (label, "draft was saved")
                press(view, label + " · ")
                select_path(open_picker(view, browse), destination)
                press(view, "Save")
                old = initial.split(" · ", 1)[1]
                value = (old + ("" if old.endswith(";") else ";") if append and old != "Empty" else "") + str(destination)
                expected[label] = f"{label} · {value}"
                wait_for(lambda: setting_label(view, label) == expected[label])
                close(view)
                print(label, "cancel, discarded draft and selected value passed")
            view = search("Download folder")
            initial = setting_label(view, "Download folder")
            press(view, "Download folder · ")
            cancel(open_picker(view, "Browse for Download folder"))
            key(view, 0x1b)
            time.sleep(.3)
            assert setting_label(view, "Download folder") == initial
            press(view, "Download folder · ")
            # Replace the focused draft with a relative path, which the store rejects.
            key(view, 0x23)  # End
            for _ in str(root):
                key(view, 0x08)
            for char in "relative-folder":
                USER.PostMessageW(view, 0x102, ord(char), 1)
            press(view, "Save")
            assert Path(json.loads(config.read_text())["folder"]) == root
            assert any(r["name"] == "Save" for r in buttons(view)), "invalid value left editor"
            key(view, 0x1b)
            time.sleep(.3)
            assert setting_label(view, "Download folder") == initial
            press(view, "Download folder · ")
            select_path(open_picker(view, "Browse for Download folder"), chosen)
            assert Path(json.loads(config.read_text())["folder"]) == root
            press(view, "Save")
            wait_for(lambda: Path(json.loads(config.read_text())["folder"]) == chosen)
            expected["Download folder"] = f"Download folder · {chosen}"
            close(view)
            view = search("Download folder")
            assert any(r["name"] == f"Download folder · {chosen}" for r in buttons(view))
            print("Selected a Unicode download folder, saved it and verified it on reopen")
            close(view)

        if case in (None, "native-pickers"):
            for label, browse, title, original, destination in [
                ("DVD path", "Browse for DVD path", "Choose DVD folder", dvd, selected_dvd),
                ("Web root", "Browse for web root", "Choose web root", web, selected_web),
                ("yt-dlp executable", "Browse for yt-dlp executable", "Choose yt-dlp executable", ytdlp, selected_ytdlp),
            ]:
                view = search(label)
                initial = setting_label(view, label)
                assert str(original).casefold() in initial.casefold(), (label, initial)
                # Test both the dialog's Cancel button and its close button.
                cancel(open_picker(view, browse, title))
                assert setting_label(view, label) == initial, (label, "cancel changed value")
                picker = open_picker(view, browse, title)
                close(picker)
                wait_for(lambda: USER.IsWindowEnabled(view), 5)
                time.sleep(.4)
                assert setting_label(view, label) == initial, (label, "close changed value")
                close(view)
                view = search(label)
                assert setting_label(view, label) == initial, (label, "value changed after reopening")
                select_path(open_picker(view, browse, title), destination)
                # Web roots may be stored relative to the player directory.
                expected[label] = setting_label(view, label)
                assert expected[label] != initial, (label, "selection did not change value")
                stored = Path(expected[label].split(" · ", 1)[1])
                if not stored.is_absolute():
                    stored = root / stored
                assert stored.resolve() == destination.resolve(), (label, stored, destination)
                close(view)
                print(title, "owner, cancel, close and selection passed")

            view = search("Add filters from file")
            before = sorted(r["name"] for r in buttons(view))
            cancel(open_picker(view, "Add filters from file", "Add DirectShow filters"))
            assert sorted(r["name"] for r in buttons(view)) == before, "Cancel changed external filters"
            close(open_picker(view, "Add filters from file", "Add DirectShow filters"))
            time.sleep(.4)
            assert sorted(r["name"] for r in buttons(view)) == before, "Closing changed external filters"
            close(view)
            view = search("Add filters from file")
            assert sorted(r["name"] for r in buttons(view)) == before, "External filters changed after reopening"
            close(view)
            print("Add DirectShow filters Settings owner, cancel and close preserved filters")
        close(ui)
        assert proc.wait(15) == 0
        if expected:
            # INI-backed settings are flushed on clean shutdown; verify actual next launch.
            proc = subprocess.Popen([app, "/new"], cwd=root, env=env)
            ui = wait_for(lambda: find("Zed::Window", "MPC-REDUX"), 20)
            check_display(ui)
            time.sleep(.6)
            for label, value in expected.items():
                view = search(label)
                assert setting_label(view, label) == value, (label, value, setting_label(view, label))
                close(view)
            close(ui)
            assert proc.wait(15) == 0
            print("Selected path values persisted after a clean player restart")
    except Exception:
        print(windows(proc.pid))
        raise
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--case", choices=("open", "settings", "download", "native-pickers"))
    os.environ["MPC_TEST_SECONDARY"] = "1"
    secondary_display()  # Never start the player without a non-primary display.
    with tempfile.TemporaryDirectory(prefix="redux-paths-") as temp:
        exercise(Path(temp), parser.parse_args().case)
