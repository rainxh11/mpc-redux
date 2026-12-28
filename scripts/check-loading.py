"""Exercise a stalled HTTP open and a stalled torrent metadata request on display two."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import threading
import time

from smoke import (ROOT, USER, buttons, check_display, dimensions, display_settings,
                   secondary_display, wait_for, windows)


class Pending(BaseHTTPRequestHandler):
    def do_GET(self):
        self.server.requested.set()
        self.server.finish.wait(45)

    do_HEAD = do_GET

    def log_message(self, *args):
        pass


def exercise(name, escape):
    with tempfile.TemporaryDirectory(prefix="redux-opening-") as tmp, \
            ThreadingHTTPServer(("127.0.0.1", 0), Pending) as server:
        server.requested = threading.Event()
        server.finish = threading.Event()
        threading.Thread(target=server.serve_forever, daemon=True).start()
        root = Path(tmp)
        exe = root / "MPC-REDUX.exe"
        shutil.copy2(ROOT / "target/player/MPC-REDUX.exe", exe)
        exe.with_suffix(".ini").write_text(
            f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}KeepHistory=0\n"
            "ShowOSD=0\nWindowModeStartup=2\nSpecifiedWindowSize=1280;720\n"
            "[Settings\\Updater]\nUpdaterAutoCheck=0\n", encoding="utf-16")
        env = dict(os.environ, TEMP=tmp, TMP=tmp, LOCALAPPDATA=tmp, APPDATA=tmp)
        env.pop("MPC_REDUX_CONFIG_DIR", None)
        url = f"http://127.0.0.1:{server.server_port}/{name}?token=private-example"
        proc = subprocess.Popen([exe, "/new", url], cwd=root, env=env)
        ui = None
        try:
            assert server.requested.wait(20), "Player never requested the test URL"
            ui = wait_for(lambda: next((h for h, c, _ in windows(proc.pid) if c == "Zed::Window"), None))
            check_display(ui)
            rows = wait_for(lambda: buttons(ui))
            names = {row["name"] for row in rows}
            assert any(name in text for text in names), names
            assert not names.intersection({"Play", "Pause", "Open file", "Magnet or URL"}), names
            assert not any("private-example" in text for text in names), names
            assert "Close" in names, names
            cancel = next(r for r in rows if "cancel" in r["name"].lower())
            if escape:
                USER.PostMessageW(ui, 0x100, 27, 1)
                USER.PostMessageW(ui, 0x101, 27, 0xc0000001)
            else:
                width, height = dimensions(ui)
                point = round(width * cancel["x"]) | (round(height * cancel["y"]) << 16)
                for message in (0x200, 0x201, 0x202):
                    USER.PostMessageW(ui, message, int(message == 0x201), point)
                    time.sleep(.08)
            wait_for(lambda: any(row["name"] == "Open file" for row in buttons(ui)))
            print(name, "returned to home with", "Escape" if escape else "Cancel")
        finally:
            server.finish.set()
            if ui:
                USER.PostMessageW(ui, 16, 0, 0)
            try:
                proc.wait(10)
            except subprocess.TimeoutExpired:
                proc.terminate()
                proc.wait()
            server.shutdown()


if __name__ == "__main__":
    os.environ["MPC_TEST_SECONDARY"] = "1"
    secondary_display()
    exercise("Footage.mp4", False)
    exercise("Collection.torrent", True)
