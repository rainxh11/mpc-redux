"""Exercise the linked native and Rust profile stores on the secondary screen."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time
import tomllib

from smoke import (ROOT, USER, buttons, check_display, dimensions, display_settings,
                   secondary_display, wait_for, windows)


def exercise(root, first):
    exe = root / "MPC-REDUX.exe"
    env = dict(os.environ, USERPROFILE=str(root), LOCALAPPDATA=str(root),
               APPDATA=str(root), TEMP=str(root), TMP=str(root))
    if first:
        env["MPC_REDUX_CONFIG_DIR"] = str(root / ".mpc-redux")
    else:
        env.pop("MPC_REDUX_CONFIG_DIR", None)
    proc = subprocess.Popen([str(exe), "/new"], cwd=root, env=env)
    player = None
    try:
        def find(cls, title=None):
            assert proc.poll() is None, proc.returncode
            return next((h for h, c, t in windows(proc.pid)
                         if c == cls and (title is None or t == title)), None)

        player = wait_for(lambda: find("Zed::Window", "MPC-REDUX"))
        check_display(player)
        frame = wait_for(lambda: USER.GetWindow(player, 4))  # GW_OWNER, hidden when idle
        assert USER.PostMessageW(frame, 0x111, 815, 0)
        settings = wait_for(lambda: find("Zed::Window", "Settings"))
        check_display(settings)

        def palette(name):
            return next((r for r in buttons(settings) if r["name"] == name), None)

        target = wait_for(lambda: palette("Iris"))
        if first:
            assert not target["selected"]
            width, height = dimensions(settings)
            pt = round(width * target["x"]) | (round(height * target["y"]) << 16)
            for msg in (0x200, 0x201, 0x202):
                USER.SendMessageW(settings, msg, int(msg == 0x201), pt)
                time.sleep(.08)
            wait_for(lambda: palette("Iris")["selected"])
        else:
            assert target["selected"], target
        assert USER.PostMessageW(settings, 16, 0, 0)
        wait_for(lambda: not USER.IsWindow(settings))
        assert USER.PostMessageW(player, 16, 0, 0)
        assert proc.wait(15) == 0
    finally:
        if proc.poll() is None:
            if player:
                USER.PostMessageW(player, 16, 0, 0)
            try:
                proc.wait(5)
            except subprocess.TimeoutExpired:
                proc.terminate()
                proc.wait()
        time.sleep(.4)  # Give the crash helper time to release the executable.


def main():
    os.environ["MPC_TEST_SECONDARY"] = "1"
    secondary_display()
    with tempfile.TemporaryDirectory(prefix="redux-config-") as tmp:
        root = Path(tmp)
        shutil.copy2(ROOT / "target/player/MPC-REDUX.exe", root)
        profile = root / ".mpc-redux" / "config.toml"
        profile.parent.mkdir()
        native = dict(line.split("=", 1) for line in display_settings().splitlines())
        native.update(KeepHistory="0", WindowModeStartup="2", SpecifiedWindowSize="1800;1200")
        profile.write_text('version = 1\nother = "preserve"\n[native.Settings]\n'
                           + ''.join(f'{k} = {json.dumps(v)}\n' for k, v in native.items())
                           + r'''[native.'Settings\Updater']
UpdaterAutoCheck = "0"
UpdaterDelay = "3"
InstallOnExit = "0"
''', encoding="utf-8")
        appearance = profile.parent / "appearance.json"
        appearance.write_text('{"appearance":{"palette":"canopy","color_mode":"dark"}}')
        downloads = profile.parent / "downloads.json"
        downloads.write_text(json.dumps({"connections": 5, "folder": str(root / "File cache")}))
        for first in (True, False):
            exercise(root, first)
            doc = tomllib.loads(profile.read_text(encoding="utf-8"))
            assert doc["other"] == "preserve" and doc["version"] == 1
            assert doc["preferences"]["appearance"]["palette"] == "iris"
            assert doc["downloads"]["connections"] == 5
            assert len(doc["native"]) > 10
            assert doc["native"]["__mpc_redux_internal__"]["migrated"] == "1"
            schedule = doc["native"][r"Settings\Updater"]
            assert schedule["UpdaterDelay"] == "3" and schedule["UpdaterAutoCheck"] == "0"
            assert schedule["InstallOnExit"] == "0"
            assert "canopy" in appearance.read_text()
            assert not (root / "MPC-REDUX.ini").exists()
            print("Verified", "initial import and save" if first else "restart", len(doc["native"]), "native sections")


if __name__ == "__main__":
    main()
