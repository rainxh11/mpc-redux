"""Exercise GPUI tool windows and properties exports using an isolated Windows player."""
import ctypes
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile
import time

from smoke import ROOT, USER, wait_for, windows, dimensions

children = runpy.run_path(str(ROOT / "scripts/check-picker.py"))["children"]


def key(h, code):
    USER.PostMessageW(h, 0x100, code, 1)
    USER.PostMessageW(h, 0x101, code, 0xc0000001)


def click(h, x, y):
    scale = USER.GetDpiForWindow(h) / 96
    xy = int(x * scale) | (int(y * scale) << 16)
    USER.PostMessageW(h, 0x200, 0, xy)
    USER.PostMessageW(h, 0x201, 1, xy)
    USER.PostMessageW(h, 0x202, 0, xy)


def capture(h, name):
    directory = os.getenv("MPC_DIALOG_CAPTURES")
    if not directory:
        return
    from PIL import Image
    g = ctypes.windll.gdi32
    width, height = dimensions(h)
    dc = USER.GetDC(h)
    mem = g.CreateCompatibleDC(dc)
    bmp = g.CreateCompatibleBitmap(dc, width, height)
    old = g.SelectObject(mem, bmp)
    try:
        assert USER.PrintWindow(h, mem, 3)
        buf = ctypes.create_string_buffer(width * height * 4)
        g.GetBitmapBits(bmp, len(buf), buf)
        image = Image.frombytes("RGB", (width, height), buf.raw, "raw", "BGRX")
        image.save(Path(directory) / (name + ".png"))
    finally:
        g.SelectObject(mem, old)
        g.DeleteObject(bmp)
        g.DeleteDC(mem)
        USER.ReleaseDC(h, dc)


def export(h, pid, destination):
    w, height = dimensions(h)
    scale = USER.GetDpiForWindow(h) / 96
    click(h, w / scale - 69, height / scale - 27)
    return save_as(pid, destination)


def save_as(pid, destination):
    dialog = wait_for(lambda: next((child for child, cls, _ in windows(pid) if cls == "#32770"), None), 5)
    controls = wait_for(lambda: children(dialog) if any(c == "Edit" and i in (1001, 1148) for _, c, _, i in children(dialog)) else None)
    edit = next(child for child, cls, _, i in controls if cls == "Edit" and i in (1001, 1148))
    ok = next(child for child, cls, _, i in controls if cls == "Button" and i == 1)
    time.sleep(.3)
    USER.SendMessageW(edit, 0xB1, 0, -1)
    for char in str(destination):
        USER.PostMessageW(edit, 0x102, ord(char), 1)
    time.sleep(.15)
    USER.PostMessageW(ok, 0xF5, 0, 0)
    wait_for(lambda: not USER.IsWindow(dialog) and destination.exists())
    time.sleep(.3)
    return destination.read_bytes()


def main():
    with tempfile.TemporaryDirectory(prefix="redux-tools-") as temp:
        root = Path(temp)
        player = root / "MPC-REDUX.exe"
        shutil.copy2(ROOT / "target/player/MPC-REDUX.exe", player)
        media = root / "inspection.mkv"
        attachment = root / "notes.txt"
        attachment.write_text("A byte-exact resource.\n", encoding="utf-8")
        (root / "inspection.srt").write_text("1\n00:00:00,000 --> 00:01:40,000\nA test caption.\n", encoding="utf-8-sig")
        subprocess.run(["ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i",
                        "color=0x203040:size=640x360:rate=24:duration=120", "-an", "-c:v", "libx264",
                        "-preset", "ultrafast", "-metadata", "title=GPUI inspection",
                        "-metadata", "artist=MPC-REDUX", "-attach", str(attachment),
                        "-metadata:s:t:0", "mimetype=text/plain", str(media)], check=True)
        player.with_suffix(".ini").write_text(
            '; MPC-BE\n[Audio]\nMute=1\n[Settings]\nKeepHistory=0\nSnapShotExt=.png\nOnTop=1\n'
            'EnableSubtitles=1\nPrioritizeExternalSubtitles=1\n[Video]\nVideoRenderer=5\n'
            '[Commands2]\nCommandMod0=814 3 7c "" 5 0 0 0\n', encoding="utf-16")
        env = dict(os.environ, TEMP=temp, TMP=temp, LOCALAPPDATA=temp)
        proc = subprocess.Popen([str(player), "/new", str(media)], cwd=root, env=env)
        try:
            def find(cls, title=""):
                assert proc.poll() is None, proc.returncode
                return next((h for h, c, t in windows(proc.pid) if c == cls and title in t), None)

            ui = wait_for(lambda: find("Zed::Window", media.name))
            frame = wait_for(lambda: find("MPC-BE"))
            time.sleep(1.1)
            USER.PostMessageW(frame, 0x111, 888, 0)

            def show(command, title):
                if command == 814:
                    key(ui, 0x7c)
                else:
                    USER.PostMessageW(frame, 0x111, command, 0)
                child = wait_for(lambda: find("Zed::Window", title), 5)
                time.sleep(.55)
                assert USER.GetWindow(child, 4) == ui, (title, "owner")
                assert USER.GetWindowLongW(child, -20) & 8, (title, "not pinned")
                assert not find("#32770"), (title, windows(proc.pid))
                print(command, title, dimensions(child))
                capture(child, "dialog-" + str(command))
                return child

            def close(h):
                USER.PostMessageW(h, 16, 0, 0)
                wait_for(lambda: not USER.IsWindow(h), 4)

            props = show(814, "File properties")
            click(props, 116, 66)
            time.sleep(.35)
            capture(props, "dialog-clip")
            click(props, 197, 66)
            time.sleep(.35)
            capture(props, "dialog-resource")
            assert export(props, proc.pid, root / "resource.txt") == attachment.read_bytes()
            click(props, 298, 66)
            time.sleep(.9)
            capture(props, "dialog-report")
            report = export(props, proc.pid, root / "report.txt")
            assert report.startswith(b"\xff\xfe") and "Matroska" in report.decode("utf-16")
            print("Attachment bytes and UTF-16LE MediaInfo report matched")
            close(props)
            for command, title in [(1018, "Playback library"), (937, "Playback library"),
                                   (938, "Playback library"), (1039, "Select shaders"),
                                   (951, "Active filters"), (1172, "Subtitle styles"),
                                   (974, "Tuner scan"), (800, "Open media"), (941, "Command line switches")]:
                child = show(command, title)
                if command == 1039:
                    click(child, 266, 159)
                    time.sleep(.4)
                    capture(child, "shader-draft")
                close(child)
            shader = show(1039, "Select shaders")
            capture(shader, "shader-cancel")
            close(shader)
            for command, title, filename in [(805, "Save a copy", "duplicate.mkv"),
                                              (810, "Save subtitles", "exported.srt"),
                                              (806, "Save image", "still.png"),
                                              (808, "Save thumbnails", "index.png")]:
                child = show(command, title)
                destination = root / filename
                w, height = dimensions(child)
                scale = USER.GetDpiForWindow(child) / 96
                click(child, w / scale - 64, height / scale - 28)
                data = save_as(proc.pid, destination)
                if command == 805:
                    assert data == media.read_bytes(), "Incorrect video copy"
                elif command == 810:
                    assert b"A test caption" in data.replace(b"\0", b""), data[:90]
                else:
                    assert data.startswith(b"\x89PNG")
                print("Exported", filename, len(data), "bytes")
                if USER.IsWindow(child):
                    close(child)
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
    main()
