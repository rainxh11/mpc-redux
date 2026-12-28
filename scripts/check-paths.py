"""Exercise GPUI path fields and their owned Windows pickers on a second display."""
import argparse
import json
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile
import time

from smoke import ROOT, USER, buttons, check_display, dimensions, display_settings, wait_for, windows

dialogs = runpy.run_path(str(ROOT / "scripts/check-dialogs.py"))
children, click, key = [dialogs[k] for k in ("children", "click", "key")]


def exercise(root, case):
    app = root / "MPC-REDUX.exe"
    shutil.copy2(ROOT / "target/player/MPC-REDUX.exe", app)
    app.with_suffix(".ini").write_text(
        f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}KeepHistory=0\nOnTop=1\n"
        '[Commands2]\nCommandMod0=800 3 7b "" 5 0 0 0\nCommandMod1=1016 3 7a "" 5 0 0 0\n',
        encoding="utf-16")
    chosen = root / "Download 試験"
    chosen.mkdir()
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
            press(view, label)
            picker = wait_for(lambda: find("#32770", title), 6)
            check_display(ui, view, picker)
            assert USER.GetWindow(picker, 4) == view, ("wrong owner", label)
            return picker

        def cancel(picker):
            USER.PostMessageW(picker, 0x111, 2, 0)
            wait_for(lambda: not USER.IsWindow(picker))
            time.sleep(.4)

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

        if case in (None, "settings", "download"):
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

            labels = ["Download folder", "FFmpeg executable",
                      "External audio search paths", "External subtitle search paths"]
            for label in labels if case != "download" else []:
                view = search(label)
                press(view, label + " · ")
                browse = "Browse for " + label
                cancel(open_picker(view, browse))
                assert Path(json.loads(config.read_text())["folder"]) == root
                print(label, "cancelled without writing the download destination")
                close(view)
            view = search("Download folder")
            press(view, "Download folder · ")
            picker = open_picker(view, "Browse for Download folder")
            time.sleep(.4)
            controls = children(picker)
            edit = next((h for h, c, _, i in controls if c == "Edit" and i in (1152, 1001, 1148)), None)
            assert edit, [(c, i) for _, c, _, i in controls]
            ok = next(h for h, c, _, i in controls if c == "Button" and i == 1)
            USER.SendMessageW(edit, 0xb1, 0, -1)
            for ch in str(chosen):
                USER.PostMessageW(edit, 0x102, ord(ch), 1)
            time.sleep(.3)
            USER.PostMessageW(ok, 0xf5, 0, 0)
            wait_for(lambda: not USER.IsWindow(picker))
            time.sleep(.5)
            assert Path(json.loads(config.read_text())["folder"]) == root
            press(view, "Save")
            wait_for(lambda: Path(json.loads(config.read_text())["folder"]) == chosen)
            close(view)
            view = search("Download folder")
            assert any(r["name"] == f"Download folder · {chosen}" for r in buttons(view))
            print("Selected a Unicode download folder, saved it and verified it on reopen")
            close(view)
        close(ui)
        assert proc.wait(15) == 0
    except Exception:
        print(windows(proc.pid))
        raise
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--case", choices=("open", "settings", "download"))
    os.environ["MPC_TEST_SECONDARY"] = "1"
    with tempfile.TemporaryDirectory(prefix="redux-paths-") as temp:
        exercise(Path(temp), parser.parse_args().case)
