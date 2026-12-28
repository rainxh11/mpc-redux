"""Exercise the idle player on a secondary monitor with an isolated history."""
import ctypes
import ctypes.wintypes as wt
import json
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile
import time
import zipfile

from smoke import (ROOT, USER, buttons, check_display, dimensions, display_settings,
                   secondary_display, wait_for, windows)

entries = runpy.run_path(str(ROOT / "scripts/check-quick-library.py"))["entries"]
click = runpy.run_path(str(ROOT / "scripts/check-context-menu.py"))["click"]


def exercise(root, screenshots):
    exe = root / "MPC-REDUX.exe"
    shutil.copy2(ROOT / "target/player/MPC-REDUX.exe", exe)
    config = root / "MPC-REDUX"
    config.mkdir()
    (config / "appearance.json").write_text(json.dumps({"appearance": {
        "palette": "canopy", "color_mode": "dark", "reduce_motion": True}}))
    env = dict(os.environ, APPDATA=str(root), LOCALAPPDATA=str(root), TEMP=str(root), TMP=str(root))
    env.pop("MPC_REDUX_CONFIG_DIR", None)
    clip = root / "Night sky.mp4"
    subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i",
                    "testsrc2=size=640x360:rate=24:duration=15", "-an", "-c:v", "libx264",
                    "-preset", "ultrafast", "-movflags", "+faststart", clip], check=True)
    bundle = root / "Short films.zip"
    with zipfile.ZipFile(bundle, "w") as videos:
        videos.writestr("Films/Water.mp4", b"Invalid if selected")
        videos.write(clip, "Films/Night sky.mp4")
    records = [("Films/Night sky.mp4", bundle, ""),
               ("Big Buck Bunny", "https://example.org/Big%20Buck%20Bunny.mp4", ""),
               ("Sintel.mkv", root / "Sintel.torrent", ""),
               ("Elephants Dream.mkv", root / "Movies.rar", ""),
               ("The mountains", r"D:\Videos\The mountains.mkv", "Position=00:02:36\n")]
    records += [("Wildlife", rf"D:\Videos\Wildlife - Episode {i:02d}.mkv", "") for i in range(1, 12)]
    history = root / "history.mpc_lst"
    history.write_text(entries(records), encoding="utf-8-sig")
    for enabled in (True, False):
        exe.with_suffix(".ini").write_text(
            f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}"
            f"KeepHistory={int(enabled)}\nRecentFilesNumber=20\nShowOSD=0\nOnTop=1\n"
            "WindowModeStartup=2\nSpecifiedWindowSize=2160;1530\n"
            "[Settings\\Updater]\nUpdaterAutoCheck=0\n[Video]\nVideoRenderer=5\n", encoding="utf-16")
        proc = subprocess.Popen([exe, "/new"], env=env, cwd=root)
        ui = None
        try:
            def find():
                assert proc.poll() is None, proc.returncode
                return next((h for h, c, t in windows(proc.pid)
                             if c == "Zed::Window" and t == "MPC-REDUX"), None)
            ui = wait_for(find, 20)
            check_display(ui)
            time.sleep(.7)
            rows = buttons(ui)
            assert {"Open file", "Magnet or URL", "Settings"} <= {r["name"] for r in rows}
            recent = [r for r in rows if r["name"].startswith("Play ")]
            if not enabled:
                assert not recent
                print("Disabled history keeps the original start screen")
                continue
            assert len(recent) == len(records)
            assert recent[0]["name"] == "Play Night sky.mp4 · Short films.zip"
            assert "Big Buck Bunny.mp4" in recent[1]["name"]
            assert recent[-1]["y"] > 1
            if screenshots:
                screenshots.mkdir(parents=True, exist_ok=True)
                shoot = runpy.run_path(str(ROOT / "scripts/check-torrent-controls.py"))["shoot"]
                shoot(proc, ui, screenshots / "welcome.png")
            width, height = dimensions(ui)
            x, y = width // 2, int(height * recent[1]["y"])
            point = wt.POINT(x, y)
            USER.ClientToScreen(ui, ctypes.byref(point))
            USER.SendMessageW(ui, 0x200, 0, x | (y << 16))
            for _ in range(12):
                USER.SendMessageW(ui, 0x20A, (-120 & 0xffff) << 16,
                                  (point.x & 0xffff) | ((point.y & 0xffff) << 16))
                time.sleep(.05)
            time.sleep(.4)
            after = {r["name"]: r for r in buttons(ui)}
            assert 0 < after[recent[-1]["name"]]["y"] < 1
            assert abs(after[recent[0]["name"]]["y"] - recent[0]["y"]) < .01
            print("List scrolled to the last entry with the play action pinned")
            click(ui, recent[0])
            wait_for(lambda: any("Night sky.mp4" in t for _, _, t in windows(proc.pid)), 15)
            wait_for(lambda: any(r["name"].startswith("Playback time") and "00:15" in r["name"]
                                 for r in buttons(ui)))
            print("Play reopened the selected video in a two-member ZIP")
        finally:
            if ui:
                USER.PostMessageW(ui, 16, 0, 0)
            try:
                proc.wait(12)
            except subprocess.TimeoutExpired:
                proc.terminate()
                proc.wait()
        assert "127.0.0.1" not in history.read_text(encoding="utf-8-sig")


if __name__ == "__main__":
    import argparse
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    os.environ["MPC_TEST_SECONDARY"] = "1"
    secondary_display()
    with tempfile.TemporaryDirectory(prefix="redux-welcome-") as work:
        exercise(Path(work), args.output)
