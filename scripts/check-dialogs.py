"""Exercise GPUI tool windows and properties exports using an isolated Windows player."""
import ctypes
from ctypes import wintypes
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile
import time

from smoke import (ROOT, USER, check_display, dimensions, display_settings,
                   secondary_display, wait_for, windows)

children = runpy.run_path(str(ROOT / "scripts/check-picker.py"))["children"]
capture_client = runpy.run_path(str(ROOT / "scripts/check-startup.py"))["capture"]


def check_layout(h, width, height):
    check_display(h)
    target = secondary_display()
    if not target:
        return
    work = target[1].work
    scale = USER.GetDpiForWindow(h) / 96
    if width * scale + 64 > work.right - work.left or height * scale + 64 > work.bottom - work.top:
        return  # GPUI clamps the requested size on smaller work areas.
    actual = dimensions(h)
    expected = round(width * scale), round(height * scale)
    assert all(abs(a - b) <= 2 for a, b in zip(actual, expected)), (actual, expected)
    rect = wintypes.RECT()
    assert USER.GetWindowRect(h, ctypes.byref(rect))
    assert abs(rect.left + rect.right - work.left - work.right) <= 20, (rect.left, rect.right)
    assert abs(rect.top + rect.bottom - work.top - work.bottom) <= 20, (rect.top, rect.bottom)


def key(h, code):
    USER.PostMessageW(h, 0x100, code, 1)
    USER.PostMessageW(h, 0x101, code, 0xc0000001)


def activate(h, focus=None):
    # A posted click does not perform the activation of a physical click.
    caller = ctypes.windll.kernel32.GetCurrentThreadId()
    target = USER.GetWindowThreadProcessId(h, None)
    assert target and USER.AttachThreadInput(caller, target, True)
    try:
        USER.SetActiveWindow(h)
        if focus:
            USER.SetFocus(focus)
    finally:
        assert USER.AttachThreadInput(caller, target, False)


def click(h, x, y):
    activate(h)
    scale = USER.GetDpiForWindow(h) / 96
    xy = int(x * scale) | (int(y * scale) << 16)
    USER.PostMessageW(h, 0x200, 0, xy)
    USER.PostMessageW(h, 0x201, 1, xy)
    USER.PostMessageW(h, 0x202, 0, xy)


def capture(h, name):
    directory = os.getenv("MPC_DIALOG_CAPTURES")
    if not directory:
        return
    width, height = dimensions(h)
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "bgra",
                    "-s", f"{width}x{height}", "-i", "-", "-frames:v", "1", "-pix_fmt", "rgb24",
                    "-update", "1", str(Path(directory) / (name + ".png"))],
                   input=capture_client(h, width, height), check=True)


def export(h, pid, destination):
    w, height = dimensions(h)
    scale = USER.GetDpiForWindow(h) / 96
    click(h, w / scale - 69, height / scale - 27)
    return save_as(pid, destination)


def save_as(pid, destination):
    dialog = wait_for(lambda: next((child for child, cls, _ in windows(pid) if cls == "#32770"), None), 5)
    check_display(dialog)
    controls = wait_for(lambda: children(dialog) if any(c == "Edit" and i in (1001, 1148) for _, c, _, i in children(dialog)) else None)
    edit = next(child for child, cls, _, i in controls if cls == "Edit" and i in (1001, 1148))
    ok = next(child for child, cls, _, i in controls if cls == "Button" and i == 1)
    time.sleep(.3)
    activate(dialog, edit)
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
        check_display(main, report)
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
    profile = player.with_suffix(".ini")
    original = profile.read_bytes()
    cases = [("/help", []), ("/invalid-redux-test", [])]
    if target := secondary_display():
        cases.append(("/?", ["/monitor", str(target[1].ordinal)]))
    for switch, extra in cases:
        if extra:
            # An unplugged display must not mask a valid /monitor choice.
            profile.write_text("; MPC-BE\n[Settings]\nRememberWindowPos=1\n"
                               "LastWindowPos=-200000;-200000\n", encoding="utf-16")
        proc = subprocess.Popen([str(player), "/new", *extra, switch], cwd=root, env=env)
        try:
            def help_window():
                assert proc.poll() is None, (switch, proc.returncode)
                return next((h for h, cls, title in windows(proc.pid)
                             if cls == "Zed::Window" and "Command line switches" in title), None)
            h = wait_for(help_window, 6)
            time.sleep(.55)
            check_layout(h, 864, 614)
            assert not any(cls == "#32770" for _, cls, _ in windows(proc.pid))
            capture(h, "startup-monitor" if extra else "startup-" + switch[1:])
            USER.PostMessageW(h, 16, 0, 0)
            assert proc.wait(10) == 0, (switch, proc.returncode)
            print(*extra, switch, "GPUI help passed")
        finally:
            if proc.poll() is None:
                if (window := locals().get("h")):
                    USER.PostMessageW(window, 16, 0, 0)
                else:
                    proc.terminate()
                try:
                    proc.wait(10)
                except subprocess.TimeoutExpired:
                    proc.terminate()
                    proc.wait()
            profile.write_bytes(original)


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
    check_display(dialog)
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
            f'; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}KeepHistory=0\nShowZeroHours=0\nSnapShotExt=.png\nOnTop=1\n'
            'EnableSubtitles=1\nPrioritizeExternalSubtitles=1\n'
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
            check_display(ui, frame)
            wait_for(lambda: all(USER.GetWindowLongW(h, -20) & 8 for h in (ui, frame)), 5)
            USER.PostMessageW(frame, 0x111, 888, 0)

            def show(command, title):
                if command == 814:
                    key(ui, 0x7c)
                else:
                    USER.PostMessageW(frame, 0x111, command, 0)
                child = wait_for(lambda: find("Zed::Window", title), 5)
                time.sleep(.55)
                check_display(ui, frame, child)
                expected = {814: (820, 590), 941: (864, 614), 50443: (640, 428), 815: (660, 680)}
                if command in expected:
                    check_layout(child, *expected[command])
                assert USER.GetWindow(child, 4) == ui, (title, "owner")
                assert USER.GetWindowLongW(child, -20) & 8, (
                    title, "not pinned", "player/frame/child styles",
                    *(hex(USER.GetWindowLongW(h, -20)) for h in (ui, frame, child)))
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
                if (window := locals().get("ui")):
                    USER.PostMessageW(window, 16, 0, 0)
                else:
                    proc.terminate()
                try:
                    proc.wait(10)
                except subprocess.TimeoutExpired:
                    proc.terminate()
                    proc.wait()


if __name__ == "__main__":
    main()
