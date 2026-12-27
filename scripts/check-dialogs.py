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


def failed_pin_report(player, root, env):
    """A synthetic AVI with an unsupported FourCC takes the graph failure path."""
    clip = root / "unhandled.avi"
    subprocess.run(["ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i",
                    "color=0x203040:size=640x360:rate=24:duration=4", "-an",
                    "-c:v", "mpeg4", "-tag:v", "FMP4", str(clip)], check=True)
    data = clip.read_bytes()
    assert data.count(b"FMP4") >= 2
    clip.write_bytes(data.replace(b"FMP4", b"XXXX"))
    proc = subprocess.Popen([str(player), "/new", str(clip)], cwd=root, env=env)
    try:
        report = wait_for(lambda: next((h for h, cls, t in windows(proc.pid)
                                        if cls == "Zed::Window" and t == "Failed pins"), None))
        main = next(h for h, cls, t in windows(proc.pid) if cls == "Zed::Window" and h != report)
        time.sleep(.4)
        assert USER.GetWindow(report, 4) == main
        assert not any(cls == "#32770" for _, cls, _ in windows(proc.pid))
        capture(report, "failed-pins")
        USER.PostMessageW(report, 16, 0, 0)
        wait_for(lambda: not USER.IsWindow(report))
        USER.PostMessageW(main, 16, 0, 0)
        assert proc.wait(15) == 0
        print("Unsupported AVI opened the owned Failed pins window")
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait()


def startup(player, root, env):
    for switch in ["/help", "/invalid-redux-test"]:
        proc = subprocess.Popen([str(player), "/new", switch], cwd=root, env=env)
        try:
            def help_window():
                assert proc.poll() is None, (switch, proc.returncode)
                return next((h for h, cls, title in windows(proc.pid)
                             if cls == "Zed::Window" and "Command line switches" in title), None)
            h = wait_for(help_window, 6)
            time.sleep(.55)
            assert not any(cls == "#32770" for _, cls, _ in windows(proc.pid))
            capture(h, "startup-" + switch[1:])
            USER.PostMessageW(h, 16, 0, 0)
            print(switch, "GPUI help", proc.wait(10))
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait()


def cancel_confirmation(frame, ui, pid):
    # Close the actual owned modal question. Do not accept history changes.
    USER.PostMessageW(frame, 0x111, 1019, 0)
    def question():
        found = []
        @ctypes.WINFUNCTYPE(ctypes.c_int, ctypes.c_void_p, ctypes.c_ssize_t)
        def visit(h, _):
            if USER.GetWindow(h, 4) == ui and USER.IsWindowVisible(h):
                dialog_pid = ctypes.c_ulong()
                USER.GetWindowThreadProcessId(h, ctypes.byref(dialog_pid))
                if dialog_pid.value != pid:
                    found.append((h, dialog_pid.value))
            return True
        USER.EnumWindows(visit, 0)
        return found and found[0]
    dialog, child = wait_for(question, 7)
    assert any(h == dialog and cls == "Zed::Window" for h, cls, _ in windows(child))
    time.sleep(.4)
    capture(dialog, "confirmation")
    USER.PostMessageW(dialog, 16, 0, 0)
    wait_for(lambda: not USER.IsWindow(dialog) and USER.IsWindowEnabled(ui))
    print("Closed owned confirmation without approving the operation")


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
            '; MPC-BE\n[Audio]\nMute=1\n[Settings]\nKeepHistory=0\nShowZeroHours=0\nSnapShotExt=.png\nOnTop=1\n'
            'EnableSubtitles=1\nPrioritizeExternalSubtitles=1\n[Video]\nVideoRenderer=5\n'
            '[Commands2]\nCommandMod0=814 3 7c "" 5 0 0 0\n', encoding="utf-16")
        env = dict(os.environ, TEMP=temp, TMP=temp, LOCALAPPDATA=temp)
        startup(player, root, env)
        failed_pin_report(player, root, env)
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
                                   (974, "Tuner scan"), (4103, "Pan & Scan presets"),
                                   (800, "Open media"), (941, "Command line switches"),
                                   (1009, "Channels")]:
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
            playlist = show(50442, "Save playlist")
            data = export(playlist, proc.pid, root / "inspection.mpcpl")
            assert b"MPCPLAYLIST" in data and b"inspection.mkv" in data, data[:100]
            print("Exported MPC playlist with selected video")
            cancel_confirmation(frame, ui, proc.pid)
            # With no media in the root, this requires the default recursive option.
            nested = root / "folder" / "nested" / "inside.mkv"
            nested.parent.mkdir(parents=True)
            shutil.copy2(media, nested)
            folder = show(1016, "Open folder")
            for ch in str(nested.parent.parent):
                USER.PostMessageW(folder, 0x102, ord(ch), 1)
            time.sleep(.2)
            key(folder, 13)
            wait_for(lambda: find("Zed::Window", "inside.mkv"))
            assert not USER.IsWindow(folder)
            tabs = show(50443, "Playlist tabs")
            click(tabs, 400, 26)
            time.sleep(.4)
            capture(tabs, "playlist-create")
            for ch in "TestCollection":
                USER.PostMessageW(tabs, 0x102, ord(ch), 1)
            time.sleep(.2)
            click(tabs, 583, 399)
            time.sleep(.5)
            capture(tabs, "playlist-created")
            close(tabs)

            # From Appearance, change an Advanced option through the global search.
            settings = show(815, "Settings")
            click(settings, 475, 24)
            time.sleep(.2)
            for ch in "ZeRo HoUr":
                USER.PostMessageW(settings, 0x102, ord(ch), 1)
            time.sleep(.8)
            capture(settings, "global-search")
            click(settings, 265, 214)
            time.sleep(.4)
            capture(settings, "global-toggle")
            key(settings, 27)
            time.sleep(.35)
            assert USER.IsWindowVisible(settings), "Escape closed Settings instead of clearing search"
            capture(settings, "global-cleared")
            close(settings)
            close(ui)
            assert proc.wait(15) == 0
            saved = player.with_suffix(".ini").read_text(encoding="utf-8-sig")
            assert "TestCollection" in saved, "New playlist did not persist"
            print("Recursive folder playback and named playlist persistence passed")
            assert "ShowZeroHours=1" in saved.splitlines(), "Global search did not change the Advanced option"
            print("Global Settings search, Escape and editing an Advanced result passed")
        except Exception:
            print(windows(proc.pid))
            raise
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait()


if __name__ == "__main__":
    main()
