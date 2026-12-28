"""Exercise GPUI audio and subtitle controls in an isolated player process.

Requires Windows, ffmpeg, ffprobe and an already-built target/player binary.
Set MPC_TEST_SECONDARY=1 and connect a secondary display before running. The
script sends messages only to windows belonging to its player; it never uses
the desktop keyboard, pointer or clipboard. --fixture-only does not launch it.
"""
import argparse
import configparser
import ctypes
import ctypes.wintypes as win
import hashlib
import json
import math
import os
from pathlib import Path
import re
import shutil
import socket
import subprocess
import tempfile
import time
import urllib.request

from smoke import (ROOT, USER, buttons, check_display, dimensions, display_settings,
                   secondary_display, wait_for, windows)

USER.GetDlgCtrlID.argtypes = [win.HWND]
USER.GetDlgCtrlID.restype = ctypes.c_int
USER.SendMessageW.argtypes = [win.HWND, win.UINT, win.WPARAM, win.LPARAM]

class GuiThreadInfo(ctypes.Structure):
    _fields_ = [("size", win.DWORD), ("flags", win.DWORD), ("active", win.HWND),
                ("focus", win.HWND), ("capture", win.HWND), ("menu", win.HWND),
                ("move_size", win.HWND), ("caret", win.HWND), ("caret_rect", win.RECT)]

USER.GetGUIThreadInfo.argtypes = [win.DWORD, ctypes.POINTER(GuiThreadInfo)]
USER.GetGUIThreadInfo.restype = win.BOOL
USER.GetWindowLongPtrW.argtypes = [win.HWND, ctypes.c_int]
USER.GetWindowLongPtrW.restype = ctypes.c_ssize_t


def fixture(root):
    """Create local media with actual subtitle and silent audio streams."""
    subtitles = [root / f"embedded-{name}.srt" for name in ("alpha", "beta")]
    for path in subtitles:
        path.write_text(f"1\n00:00:00,000 --> 00:00:58,000\n{path.stem}\n", encoding="utf-8")
    clip = root / "track-controls.mkv"
    subprocess.run(["ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i",
                    "color=c=0x203040:size=960x540:rate=24:duration=180",
                    "-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo:d=180",
                    "-i", str(subtitles[0]), "-i", str(subtitles[1]),
                    "-map", "0:v", "-map", "1:a", "-map", "1:a", "-map", "2:s", "-map", "3:s",
                    "-c:v", "libx264", "-preset", "ultrafast", "-c:a", "aac",
                    "-c:s", "srt", "-metadata:s:a:0", "title=Audio Alpha",
                    "-metadata:s:a:1", "title=Audio Beta",
                    "-metadata:s:s:0", "title=Caption Alpha",
                    "-metadata:s:s:1", "title=Caption Beta", str(clip)], check=True)
    streams = json.loads(subprocess.check_output(
        ["ffprobe", "-v", "error", "-show_entries", "stream=codec_type,channels:stream_tags=title",
         "-of", "json", str(clip)], encoding="utf-8"))["streams"]
    assert [s["codec_type"] for s in streams] == ["video", "audio", "audio", "subtitle", "subtitle"], streams
    assert all(s["channels"] == 2 for s in streams[1:3]), streams
    assert [s["tags"]["title"] for s in streams[1:]] == ["Audio Alpha", "Audio Beta", "Caption Alpha", "Caption Beta"], streams
    external_dir = root / "external"
    external_dir.mkdir()
    external = external_dir / "distinct external audio.wav"
    external_sub = external_dir / "unmatched external caption.srt"
    (external_dir / "empty.srt").write_bytes(b"")
    external_sub.write_text("1\n00:00:00,000 --> 00:00:58,000\nExternal caption\n", encoding="utf-8")
    sibling = root / "unmatched sibling caption.srt"
    sibling.write_text("1\n00:00:00,000 --> 00:00:58,000\nSibling caption\n", encoding="utf-8")
    subprocess.run(["ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i",
                    "anullsrc=r=48000:cl=stereo:d=180", "-c:a", "pcm_s16le",
                    "-metadata", "title=Distinct external audio", str(external)], check=True)
    external_streams = json.loads(subprocess.check_output(
        ["ffprobe", "-v", "error", "-show_entries", "stream=codec_type,channels",
         "-of", "json", str(external)], encoding="utf-8"))["streams"]
    assert len(external_streams) == 1 and external_streams[0] == {"codec_type": "audio", "channels": 2}, external_streams
    duplicate_audio = []
    for folder in ("external one", "external two"):
        directory = root / folder
        directory.mkdir()
        path = directory / "shared audio.wav"
        shutil.copyfile(external, path)
        duplicate_audio.append(path)
    assert duplicate_audio[0].name == duplicate_audio[1].name
    assert duplicate_audio[0].parent != duplicate_audio[1].parent
    assert all(p.is_file() and p.stat().st_size == external.stat().st_size for p in duplicate_audio)
    multi_audio = external_dir / "two-stream external audio.mka"
    subprocess.run(["ffmpeg", "-y", "-v", "error", "-i", str(external),
                    "-map", "0:a", "-map", "0:a", "-c:a", "aac", "-b:a", "64k",
                    "-metadata:s:a:0", "title=External multi Alpha",
                    "-metadata:s:a:1", "title=External multi Beta", str(multi_audio)], check=True)
    multi_streams = json.loads(subprocess.check_output(
        ["ffprobe", "-v", "error", "-show_entries", "stream=codec_type:stream_tags=title",
         "-of", "json", str(multi_audio)], encoding="utf-8"))["streams"]
    assert [s["codec_type"] for s in multi_streams] == ["audio", "audio"], multi_streams
    assert [s["tags"]["title"] for s in multi_streams] == ["External multi Alpha", "External multi Beta"], multi_streams
    return clip, external, external_sub, sibling, duplicate_audio, multi_audio


def exercise(root, clip, external, external_sub, sibling, duplicate_audio, multi_audio,
             keyboard_only=False, keyboard_playing=False, player=None):
    app = root / "app"
    app.mkdir()
    exe = app / "MPC-REDUX.exe"
    shutil.copy2(player or ROOT / "target/player/MPC-REDUX.exe", exe)
    with exe.open("rb") as source:
        print("Copied player SHA256", hashlib.file_digest(source, "sha256").hexdigest(), flush=True)
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    profile = exe.with_suffix(".ini")
    profile.write_text(
        f"; MPC-BE\n[Audio]\nMute=1\nGain=0.0\nAutoVolumeControl=0\n"
        "EnableTimeShift=0\nTimeShift=140\n[Settings]\n"
        f"{display_settings()}KeepHistory=0\nShowOSD=0\nEnableSubtitles=1\n"
        "ForcedSubtitles=0\nUseDefaultsubtitlesStyle=0\nSubDelayInterval=500\n"
        "WindowModeStartup=2\nSpecifiedWindowSize=1152;864\n"
        f"[WebServer]\nEnableWebServer=1\nPort={port}\nLocalhostOnly=1\n"
        "[Video]\nVideoRenderer=5\n"
        '[Commands2]\nCommandMod0=952 3 7b "" 5 0 0 0\nCommandMod1=953 3 7a "" 5 0 0 0\n',
        encoding="utf-16")
    env = dict(os.environ, TEMP=str(root), TMP=str(root), LOCALAPPDATA=str(root))
    proc = subprocess.Popen([str(exe), "/new", str(clip)], cwd=app, env=env)
    try:
        def find(cls):
            assert proc.poll() is None, f"Player exited: {proc.returncode}"
            return next((h for h, c, t in windows(proc.pid) if c == cls and clip.name in t), None)

        frame = wait_for(lambda: find("MPC-BE"), 25)
        ui = wait_for(lambda: find("Zed::Window"), 25)
        check_display(frame, ui)

        def rows():
            assert proc.poll() is None, proc.returncode
            return buttons(ui)

        def row(label):
            matches = [r for r in rows() if r["name"] == label or r["name"].startswith(label + " · ")]
            assert len(matches) <= 1, (label, matches)
            return matches[0] if matches else None

        def shown(label):
            return wait_for(lambda: row(label), 15)

        def diagnostics():
            def state(hwnd):
                owner = win.DWORD()
                thread = USER.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
                if owner.value != proc.pid:
                    return {"hwnd": hwnd, "owner_mismatch": owner.value}
                outer, client = win.RECT(), win.RECT()
                has_outer = bool(USER.GetWindowRect(hwnd, ctypes.byref(outer)))
                has_client = bool(USER.GetClientRect(hwnd, ctypes.byref(client)))
                rect = lambda r: [r.left, r.top, r.right, r.bottom]
                info = GuiThreadInfo()
                info.size = ctypes.sizeof(info)
                has_info = bool(USER.GetGUIThreadInfo(thread, ctypes.byref(info)))
                return {"hwnd": hwnd, "pid": owner.value, "thread": thread,
                        "iconic": bool(USER.IsIconic(hwnd)), "visible": bool(USER.IsWindowVisible(hwnd)),
                        "window_rect": rect(outer) if has_outer else None,
                        "client_rect": rect(client) if has_client else None,
                        "style": USER.GetWindowLongPtrW(hwnd, -16),
                        "exstyle": USER.GetWindowLongPtrW(hwnd, -20),
                        "active": (info.active or 0) if has_info else None,
                        "focus": (info.focus or 0) if has_info else None}
            return {"ui": state(ui), "frame": state(frame)}

        def root_bounds():
            script = r'''
            Add-Type -AssemblyName UIAutomationClient
            $root = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]::new([long]__HWND__))
            $r = $root.Current.BoundingRectangle
            $culture = [Globalization.CultureInfo]::InvariantCulture
            @($r.X, $r.Y, $r.Width, $r.Height) | ForEach-Object { $_.ToString($culture) }
            '''
            output = subprocess.check_output(["powershell.exe", "-NoProfile", "-NonInteractive", "-Command",
                script.replace("__HWND__", str(ui))], encoding="utf-8", timeout=10)
            bounds = [float(v) for v in output.splitlines() if v.strip()]
            if len(bounds) != 4:
                raise RuntimeError(f"Unexpected UIA root bounds: {output!r}")
            return bounds

        def click(label, max_y=.92):
            width, height = dimensions(ui)
            # The tool menus scroll. Send a wheel message to this player's own
            # window with screen coordinates inside the menu, never global input.
            for _ in range(14):
                item = row(label)
                if item and math.isfinite(item["y"]) and .10 <= item["y"] <= max_y:
                    break
                if item and not (math.isfinite(item["x"]) and math.isfinite(item["y"])):
                    bounds = root_bounds()
                    if not all(math.isfinite(v) for v in bounds) or bounds[2] <= 0 or bounds[3] <= 0:
                        raise AssertionError(("Invalid UIA root bounds", label, bounds, diagnostics(), rows()))
                anchor = item or row("Audio") or row("Subtitles")
                x = round((anchor["x"] if anchor and math.isfinite(anchor["x"]) else .5) * width)
                point = win.POINT(x, height // 2)
                assert USER.ClientToScreen(ui, ctypes.byref(point))
                delta = 120 if item and math.isfinite(item["y"]) and item["y"] < .10 else -120
                check_display(frame, ui)
                USER.SendMessageW(ui, 0x20A, (delta & 0xffff) << 16,
                                  (point.x & 0xffff) | ((point.y & 0xffff) << 16))
                time.sleep(.15)
            else:
                raise AssertionError(("Could not scroll into view", label, max_y, root_bounds(),
                                      diagnostics(), rows(), windows(proc.pid)))
            x, y = round(item["x"] * width), round(item["y"] * height)
            assert 0 <= x < width and 0 <= y < height, (label, item)
            check_display(frame, ui)
            point = x | (y << 16)
            for msg in (0x200, 0x201, 0x202):
                USER.SendMessageW(ui, msg, int(msg == 0x201), point)
            time.sleep(.3)

        def selected(label, expected):
            try:
                return wait_for(lambda: (r if (r := row(label)) and r["selected"] == expected else None), 10)
            except TimeoutError:
                print("Selection did not match", label, expected, rows(), flush=True)
                raise

        def toggled(label, expected):
            # AccessKit exposes CheckBox state via TogglePattern, not SelectionItem.
            script = r'''
            Add-Type -AssemblyName UIAutomationClient
            $root = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]::new([long]__HWND__))
            $label = '__LABEL__'
            $all = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants,
                [System.Windows.Automation.Condition]::TrueCondition)
            $match = @($all | Where-Object { $_.Current.Name -eq $label -or $_.Current.Name.StartsWith($label + ' · ') })
            if ($match.Count -eq 1) {
                $pattern = $null
                if ($match[0].TryGetCurrentPattern([System.Windows.Automation.TogglePattern]::Pattern, [ref]$pattern)) {
                    [int]$pattern.Current.ToggleState
                }
            }
            '''
            def state():
                value = subprocess.check_output(["powershell.exe", "-NoProfile", "-NonInteractive", "-Command",
                    script.replace("__HWND__", str(ui)).replace("__LABEL__", label.replace("'", "''"))],
                    encoding="utf-8", timeout=10).strip()
                return value == ("1" if expected else "0")
            wait_for(state, 10)

        def command(value):
            check_display(frame, ui)
            USER.PostMessageW(frame, 0x111, value, 0)

        def key(code):
            check_display(frame, ui)
            # These are plain test keystrokes. A background window can retain
            # modifier state from an earlier native modal picker. Set only the
            # attached test queues to neutral state. Post through GPUI's message
            # pump, where its accelerator translator delivers menu key events.
            if any(USER.GetAsyncKeyState(vk) & 0x8000 for vk in
                   (0x10, 0x11, 0x12, 0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0x5B, 0x5C)):
                raise RuntimeError("Physical modifier is down; no queue state changed")
            caller = ctypes.windll.kernel32.GetCurrentThreadId()
            owner = win.DWORD()
            target = USER.GetWindowThreadProcessId(ui, ctypes.byref(owner))
            assert target and owner.value == proc.pid and proc.poll() is None, "UI ownership changed"
            assert USER.AttachThreadInput(caller, target, True)
            try:
                USER.SetActiveWindow(ui)
                USER.SetFocus(ui)
                assert USER.SetKeyboardState((ctypes.c_ubyte * 256)())
                scan = USER.MapVirtualKeyW(code, 4)  # MAPVK_VK_TO_VSC_EX
                # Some layouts return legacy keypad scan codes without E0.
                # Navigation-cluster packets must still identify extended keys.
                extended = (scan & 0xff00 == 0xe000) or code in (*range(0x21, 0x29), 0x2d, 0x2e)
                flags = 1 | ((scan & 255) << 16) | ((1 << 24) if extended else 0)
                USER.PostMessageW(ui, 0x100, code, flags)
                USER.PostMessageW(ui, 0x101, code, flags | 0xc0000000)
            finally:
                assert USER.AttachThreadInput(caller, target, False)
            time.sleep(.2)

        def keyboard_tracks(open_command, marker, track_names, prepare):
            # Verify actual UIA order before applying offsets: track rows precede
            # action rows in both choosers. Activation checks avoid relying on
            # UIA keyboard-focus support or an assumed initial cursor position.
            visible = [r["name"] for r in rows()]
            ordered = [name for name in visible if name in track_names]
            assert len(ordered) >= 2 and len(ordered) == len(track_names), (track_names, visible)
            assert visible.index(ordered[0]) < visible.index(ordered[1]) < visible.index(marker), visible
            size = dimensions(ui)
            for sequence, target in [
                ((0x24, 0x26, 0x28), ordered[0]),  # Home, Up wraps, Down
                ((0x23, 0x28), ordered[0]),        # End, Down wraps
                ((0x24, 0x28), ordered[1]),        # Home, Down
                ((0x23, 0x28, 0x28), ordered[1]), # End, Down wraps, Down
            ]:
                previous = prepare(target)
                assert previous != target
                for code in sequence:
                    key(code)
                    if keyboard_only:
                        current = rows()
                        print("Keyboard focus", marker, sequence, target, hex(code),
                              [r for r in current if r.get("focused")], flush=True)
                before_enter = rows()
                if keyboard_only:
                    print("Before Enter", marker, sequence, target, previous, before_enter, flush=True)
                assert any(r["name"] == marker for r in before_enter), (
                    "Chooser closed before Enter", marker, sequence, target, before_enter)
                key(0x0d)  # Enter activates the current row.
                try:
                    wait_for(lambda: row(marker) is None)
                except TimeoutError:
                    print("Keyboard activation did not dismiss chooser", marker, sequence, target,
                          rows(), windows(proc.pid), flush=True)
                    raise
                assert dimensions(ui) == size, ("Enter changed player size", marker, sequence, target,
                                                dimensions(ui), size, before_enter)
                command(open_command)
                shown(marker)
                try:
                    selected(target, True)
                    selected(previous, False)
                except TimeoutError:
                    print("Keyboard selection mismatch", marker, sequence, target, previous,
                          "before Enter:", before_enter, flush=True)
                    raise
                assert dimensions(ui) == size, "Track activation entered fullscreen"
            key(0x1b)  # Escape dismisses the chooser.
            wait_for(lambda: row(marker) is None)
            assert dimensions(ui) == size
            command(open_command)
            shown(marker)

        def fill_picker(title, path):
            dialog = wait_for(lambda: next((h for h, cls, t in windows(proc.pid)
                                            if cls == "#32770" and t == title), None))
            check_display(dialog)
            USER.GetWindow.restype = win.HWND
            owner = USER.GetWindow(dialog, 4)  # GW_OWNER
            assert owner == ui, (title, "picker owner", owner, ui)
            controls = []

            @ctypes.WINFUNCTYPE(win.BOOL, win.HWND, win.LPARAM)
            def child(hwnd, _):
                name = ctypes.create_unicode_buffer(256)
                USER.GetClassNameW(hwnd, name, len(name))
                controls.append((hwnd, name.value, USER.GetDlgCtrlID(hwnd)))
                return True

            def ready():
                controls.clear()
                USER.EnumChildWindows(dialog, child, 0)
                edits = [h for h, cls, ident in controls if cls == "Edit" and ident in (1001, 1148)
                         and USER.IsWindowVisible(h)]
                opens = [h for h, cls, ident in controls if cls == "Button" and ident == 1
                         and USER.IsWindowVisible(h)]
                if len(edits) == len(opens) == 1:
                    return edits[0], opens[0]
            edit, confirm = wait_for(ready)
            USER.SendMessageW(edit, 0x00B1, 0, -1)  # EM_SETSEL
            for char in str(path):
                USER.PostMessageW(edit, 0x102, ord(char), 1)  # WM_CHAR
            USER.PostMessageW(confirm, 0x00F5, 0, 0)  # BM_CLICK
            wait_for(lambda: not USER.IsWindow(dialog))

        def playback_state():
            try:
                with urllib.request.urlopen(f"http://127.0.0.1:{port}/variables.html", timeout=1) as response:
                    page = response.read()
                match = re.search(rb'<p id="state">(-?\d+)</p>', page)
                return int(match[1]) if match else None
            except OSError:
                return None

        # The complete UIA exercise can outlast the fixture. Freeze an open
        # graph and verify the native playback state before exercising tracks.
        wait_for(lambda: playback_state() == 2, 25)
        if not keyboard_playing:
            command(888)  # ID_PLAY_PAUSE
            wait_for(lambda: playback_state() == 1, 10)
        print("Native playback state", playback_state(), flush=True)
        # This is the same native WM_COMMAND route as Alt+A and Alt+S.
        command(1000)
        shown("Audio controls")
        before_rows = rows()
        before_selected = [r["name"] for r in before_rows if r["selected"] is True]
        assert len(before_selected) == 1, before_rows
        audio_names = [r["name"] for r in before_rows if "Audio Alpha" in r["name"] or "Audio Beta" in r["name"]]
        assert len(audio_names) == 2 and before_selected[0] in audio_names, before_rows
        def prepare_audio(target):
            active = next(name for name in audio_names if row(name)["selected"] is True)
            if active == target:
                command(952)
                active = next(name for name in audio_names if name != target)
                selected(active, True)
            return active
        keyboard_tracks(1000, "Audio controls", audio_names, prepare_audio)
        if keyboard_only:
            print("Bounded audio keyboard navigation passed", flush=True)
            return
        before_rows = rows()
        before_selected = [r["name"] for r in before_rows if r["selected"] is True]
        other_audio = next(name for name in audio_names if name != before_selected[0])
        command(952)  # ID_STREAM_AUDIO_NEXT, while the Audio chooser stays open.
        selected(other_audio, True)
        selected(before_selected[0], False)
        assert [r["name"] for r in rows() if r["name"] in audio_names] == audio_names
        before_rows = rows()
        before_selected = [other_audio]
        click("Load audio file…")
        fill_picker("Choose audio files", external)

        def loaded_audio():
            current = rows()
            names = [r["name"] for r in current]
            expected = f"{external.name} · {external.parent}"
            added = [r for r in current if r["name"] == expected and r["selected"] is True]
            # The first external file also adds an "External audio" heading.
            # Require the selected file and both embedded rows, not a count of
            # all newly exposed UIA elements (which can include status text).
            return expected if len(added) == 1 and all(name in names for name in audio_names) else None

        try:
            added = wait_for(loaded_audio, 20)
        except TimeoutError as exc:
            # Capture status/alert text and any native dialog while the process
            # is still alive; do not let a diagnostic failure mask the timeout.
            diagnostics = {"before_rows": before_rows, "before_selected": before_selected,
                           "requested_file": str(external), "process_exit": proc.poll()}
            try:
                diagnostics["after_rows"] = rows()
            except Exception as error:
                diagnostics["after_rows_error"] = repr(error)
            try:
                diagnostics["windows"] = windows(proc.pid)
                diagnostics["window_rows"] = {}
                for hwnd, cls, title in diagnostics["windows"]:
                    try:
                        diagnostics["window_rows"][str(hwnd)] = buttons(hwnd)
                    except Exception as error:
                        diagnostics["window_rows"][str(hwnd)] = {"error": repr(error)}
            except Exception as error:
                diagnostics["windows_error"] = repr(error)
            raise TimeoutError("External audio did not appear selected: "
                               + json.dumps(diagnostics, ensure_ascii=False, default=str)) from exc
        click(added)
        # Selecting a track closes the chooser; reopen it to inspect native state.
        command(1000)
        selected(added, True)
        selected(before_selected[0], False)
        print("Native audio picker loaded a distinct external track")

        # Equal leaf names remain independently selectable and expose their
        # full containing folders, while embedded stream labels stay intact.
        duplicate_names = [f"{path.name} · {path.parent}" for path in duplicate_audio]
        for path, expected in zip(duplicate_audio, duplicate_names):
            click("Load audio file…")
            fill_picker("Choose audio files", path)
            selected(expected, True)  # Native loading selects the last added stream.
        visible = [r["name"] for r in rows()]
        for expected in duplicate_names:
            assert visible.count(expected) == 1, (expected, visible)
        assert visible.index(added) < visible.index(duplicate_names[0]) < visible.index(duplicate_names[1]), visible
        assert all(name in visible for name in audio_names), visible
        assert max(visible.index(name) for name in audio_names) < visible.index(added), visible
        for target in duplicate_names:
            click(target)
            command(1000)
            shown("Audio controls")
            selected(target, True)
            selected(next(name for name in duplicate_names if name != target), False)
        # F12/F11 are isolated-profile bindings for native next/previous audio.
        # They must still resolve while the GPUI chooser is open.
        key(0x7a)  # F11: previous, from the second duplicate to the first.
        selected(duplicate_names[0], True)
        selected(duplicate_names[1], False)
        key(0x7b)  # F12: next returns to the second duplicate.
        selected(duplicate_names[1], True)
        selected(duplicate_names[0], False)
        assert row("Audio controls") is not None, "Native audio shortcuts dismissed the chooser"
        print("Duplicate external audio paths remained distinct, selectable and keyboard navigable")

        # Record the real native rows in order. Splitters can use different
        # names for the two streams, so do not infer identities from titles.
        def audio_rows():
            return [r for r in rows() if r.get("kind") == "ControlType.RadioButton"]

        before_multi = audio_rows()
        before_names = [r["name"] for r in before_multi]
        click("Load audio file…")
        fill_picker("Choose audio files", multi_audio)
        def loaded_multi():
            current = audio_rows()
            return current if len(current) == len(before_multi) + 2 else None

        multi_rows = wait_for(loaded_multi, 20)
        multi_names = [r["name"] for r in multi_rows]
        assert multi_names[:len(before_names)] == before_names, (before_names, multi_names)
        assert [r["selected"] for r in multi_rows] == [False] * (len(multi_rows) - 1) + [True], multi_rows
        first_multi = len(before_multi)
        second_multi = first_multi + 1

        def select_audio_ordinal(index):
            # The chooser keeps native audio order, followed by action rows.
            # Navigation by index also works when stream names are identical.
            key(0x24)  # Home: first audio row.
            for _ in range(index):
                key(0x28)  # Down
            key(0x0d)
            wait_for(lambda: row("Audio controls") is None)
            command(1000)
            shown("Audio controls")
            def selected_ordinal():
                current = audio_rows()
                return current if (len(current) == len(multi_names)
                    and [r["name"] for r in current] == multi_names
                    and [i for i, r in enumerate(current) if r["selected"]] == [index]) else None
            wait_for(selected_ordinal, 15)

        select_audio_ordinal(first_multi)
        key(0x7b)  # Native next advances to the second connected stream.
        wait_for(lambda: (current if len(current := audio_rows()) > second_multi
                          and current[second_multi]["selected"] is True else None))
        key(0x7a)  # Native previous returns to the first.
        wait_for(lambda: (current if len(current := audio_rows()) > first_multi
                          and current[first_multi]["selected"] is True else None))
        select_audio_ordinal(second_multi)
        select_audio_ordinal(first_multi)
        # Reattaching an already loaded file must neither add streams nor
        # silently reselect the last stream of that file.
        click("Load audio file…")
        fill_picker("Choose audio files", multi_audio)
        wait_for(lambda: any("already attached" in r["name"].lower() and multi_audio.name in r["name"]
                             for r in rows()))
        after_repeat = audio_rows()
        assert [r["name"] for r in after_repeat] == multi_names, (multi_names, after_repeat)
        assert [i for i, r in enumerate(after_repeat) if r["selected"]] == [first_multi], after_repeat
        assert playback_state() == 1, "External audio operations resumed playback"
        print("Multi-stream external audio preserved native order, selection and idempotent reattachment")

        click("Audio controls")
        shown("Audio delay 0 ms")
        click("Audio later by 10 ms")
        shown("Audio delay +10 ms")
        click("Audio earlier by 10 ms")
        shown("Audio delay 0 ms")
        toggled("Use saved audio delay", False)
        click("Use saved audio delay")
        toggled("Use saved audio delay", True)
        shown("Audio delay +140 ms")
        toggled("Automatic volume control", False)
        click("Set gain to +10 dB")
        shown("Gain +10.0 dB")
        click("Automatic volume control")
        toggled("Automatic volume control", True)

        command(1001)
        shown("Subtitle controls")
        subtitle_rows = rows()
        subtitle_names = [r["name"] for r in subtitle_rows
                          if "Caption Alpha" in r["name"] or "Caption Beta" in r["name"]]
        assert len(subtitle_names) == 2, subtitle_rows
        def prepare_subtitle(target):
            choices = ["Off", *subtitle_names]
            active = next(name for name in choices if row(name)["selected"] is True)
            if active == target:
                command(956)
                if target == "Off":
                    return wait_for(lambda: next((name for name in subtitle_names
                                                   if row(name)["selected"] is True), None))
                selected("Off", True)
                return "Off"
            return active
        keyboard_tracks(1001, "Subtitle controls", ["Off", *subtitle_names], prepare_subtitle)
        if row("Off")["selected"]:
            command(956)  # ID_STREAM_SUB_ONOFF
            wait_for(lambda: not row("Off")["selected"])
        active = [name for name in subtitle_names if row(name)["selected"] is True]
        assert len(active) == 1, rows()
        other = next(name for name in subtitle_names if name != active[0])
        command(954)  # ID_STREAM_SUB_NEXT, without closing the CC chooser.
        selected(other, True)
        selected(active[0], False)
        command(955)  # ID_STREAM_SUB_PREV returns to the original embedded stream.
        selected(active[0], True)
        selected(other, False)
        command(954)
        selected(other, True)
        assert [r["name"] for r in rows() if r["name"] in subtitle_names] == subtitle_names
        assert playback_state() == 1, "External subtitle operations resumed playback"
        command(956)
        selected("Off", True)
        command(956)
        selected(other, True)
        assert [r["name"] for r in rows() if r["name"] in subtitle_names] == subtitle_names

        # The async subtitle picker returns while the CC chooser remains open.
        # Its unrelated basename prevents implicit sidecar loading on startup.
        before_sub_names = {r["name"] for r in rows()}
        assert external_sub.name not in " ".join(before_sub_names)
        invalid = external_sub.with_name("empty.srt")
        failure = f"Could not load subtitles from {invalid.name}."
        command(809)  # ID_FILE_LOAD_SUBTITLE
        fill_picker("Load subtitles", invalid)
        # AccessKit exposes the Status and may also expose its text child.
        last_rows = []
        def failure_visible():
            nonlocal last_rows
            last_rows = rows()
            return any(item["name"] == failure for item in last_rows)
        try:
            wait_for(failure_visible)
        except TimeoutError:
            print("Subtitle failure notice missing; last visible UIA rows:", last_rows, flush=True)
            # buttons() excludes unnamed and empty-bounds nodes. Include those
            # here so an accessibility mapping or layout failure is visible.
            script = r'''
            Add-Type -AssemblyName UIAutomationClient
            [Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
            $root = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]::new([long]__HWND__))
            $items = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants,
                [System.Windows.Automation.Condition]::TrueCondition)
            $items | ForEach-Object {
                $node = $_.Current
                [pscustomobject]@{ name = $node.Name; kind = $node.ControlType.ProgrammaticName;
                    emptyBounds = $node.BoundingRectangle.IsEmpty; automationId = $node.AutomationId }
            } | ConvertTo-Json -Depth 3 -Compress
            '''
            try:
                print("Unfiltered UIA descendants:", subprocess.check_output(
                    ["powershell.exe", "-NoProfile", "-NonInteractive", "-Command",
                     script.replace("__HWND__", str(ui))], encoding="utf-8", timeout=10), flush=True)
            except (subprocess.SubprocessError, OSError) as error:
                print("Could not capture UIA diagnostics:", error, flush=True)
            raise
        shown("Subtitle controls")
        selected(other, True)
        assert not any(item["name"] == "Retry" for item in rows()), rows()
        command(809)
        fill_picker("Load subtitles", external_sub)
        def loaded_subtitle():
            current = rows()
            added_names = [r["name"] for r in current
                           if r["name"] not in before_sub_names and r["selected"] is True]
            return added_names if len(added_names) == 1 and all(name in [r["name"] for r in current]
                                                                  for name in subtitle_names) else None
        external_name = wait_for(loaded_subtitle, 20)[0]
        selected(external_name, True)
        assert not any(item["name"] == failure for item in rows()), rows()
        assert [r["name"] for r in rows() if r["name"] in subtitle_names] == subtitle_names
        print("Open Audio and CC choosers refreshed after native stream changes and external subtitle load")

        # An unrelated sibling is listed as a file until loaded, then as one
        # native track with its source filename; selecting it again must not
        # attach another copy of the same subtitle stream.
        candidates = [r for r in rows() if sibling.name in r["name"]]
        assert len(candidates) == 1 and candidates[0]["name"] == str(sibling), candidates
        sibling_source = candidates[0]["name"]
        # The fixed footer overlays scrolled file rows near the bottom.
        click(str(sibling), max_y=.72)
        command(1001)
        def sibling_track():
            candidates = [r for r in rows() if sibling.name in r["name"]]
            if len(candidates) != 1:
                return None
            item = candidates[0]
            name = item["name"]
            native = name.removesuffix(" · " + sibling_source)
            if (name in (sibling.name, sibling_source)
                    or (name.endswith(" · " + sibling_source) and native)) and item["selected"] is True:
                return item
            return None
        try:
            sibling_name = wait_for(sibling_track, 15)["name"]
        except TimeoutError:
            print("Sibling track did not become selected:", rows(), flush=True)
            raise
        original_tracks = [r["name"] for r in rows() if r.get("kind") == "ControlType.RadioButton"]
        command(956)
        selected("Off", True)
        selected(sibling_name, False)
        click(sibling_name, max_y=.72)
        command(1001)
        wait_for(sibling_track, 15)
        assert [r["name"] for r in rows() if r.get("kind") == "ControlType.RadioButton"] == original_tracks
        print("Local sibling was selected as one existing track on reload and reselect")

        # The picker reflects the native track ordering, including both loaded
        # sidecars. Check each edge in both directions, including the wrap from
        # a sidecar back to an embedded stream. Read every selection back from
        # the still-open chooser instead of assuming a successful WM_COMMAND.
        cycle_names = [name for name in original_tracks if name != "Off"]
        assert len(cycle_names) == 4 and len(set(cycle_names)) == 4, original_tracks
        assert all(name in cycle_names for name in (*subtitle_names, external_name, sibling_name)), cycle_names

        def cycle_readback(target):
            def matches():
                current = [r for r in rows() if r.get("kind") == "ControlType.RadioButton"]
                return (current if [r["name"] for r in current] == original_tracks
                        and [r["name"] for r in current if r["selected"]] == [target] else None)
            return wait_for(matches, 15)

        index = cycle_names.index(sibling_name)
        cycle_readback(sibling_name)
        for direction, cmd in ((1, 954), (-1, 955)):
            for _ in cycle_names:
                index = (index + direction) % len(cycle_names)
                command(cmd)
                cycle_readback(cycle_names[index])

        # S takes the ordinary GPUI keyboard route, distinct from WM_COMMAND.
        # A posted Shift key does not reliably set Windows keyboard state, so
        # physical Shift+S must be checked separately on the secondary screen.
        index = (index + 1) % len(cycle_names)
        key(ord("S"))
        cycle_readback(cycle_names[index])

        command(956)
        cycle_readback("Off")
        for cmd in (954, 955):
            command(cmd)
            time.sleep(.4)
            cycle_readback("Off")
        key(ord("S"))
        time.sleep(.4)
        cycle_readback("Off")
        command(956)
        cycle_readback(cycle_names[index])
        print("Subtitle commands traversed both directions and left Off unchanged; S used the keyboard route")
        click("Subtitle controls")
        toggled("Enable subtitles", True)
        toggled("Forced subtitles only", False)
        click("Forced subtitles only")
        toggled("Forced subtitles only", True)
        toggled("Use default style", False)
        click("Use default style")
        toggled("Use default style", True)
        shown("Subtitle delay 0 ms")
        click("Subtitles later by 500 ms")
        shown("Subtitle delay +500 ms")
        click("Subtitles earlier by 500 ms")
        shown("Subtitle delay 0 ms")
        click("Side by side")
        selected("Side by side", True)
        click("Top and bottom")
        selected("Top and bottom", True)
        selected("Side by side", False)
        click("Stereo off")
        selected("Stereo off", True)

        USER.PostMessageW(ui, 0x10, 0, 0)
        assert proc.wait(15) == 0
        settings = configparser.ConfigParser(interpolation=None)
        settings.read(profile, encoding="utf-8-sig")
        assert settings.getboolean("Audio", "EnableTimeShift")
        assert settings.getint("Audio", "TimeShift") == 140
        assert settings.getboolean("Audio", "AutoVolumeControl")
        assert abs(settings.getfloat("Audio", "Gain") - 10.0) < 0.001
        assert settings.getboolean("Settings", "EnableSubtitles")
        assert settings.getboolean("Settings", "ForcedSubtitles")
        assert settings.getboolean("Settings", "UseDefaultsubtitlesStyle")
        print("Track controls, live delays, radio states and saved native settings passed")
    finally:
        if proc.poll() is None:
            # Allow normal native cleanup to stop the prestarted crash helper.
            if (window := locals().get("ui")):
                USER.PostMessageW(window, 16, 0, 0)
            try:
                proc.wait(10)
            except subprocess.TimeoutExpired:
                proc.terminate()
                proc.wait()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fixture-only", action="store_true", help="Create and verify media without opening windows")
    parser.add_argument("--keyboard-only", action="store_true", help="Stop after audio keyboard navigation")
    parser.add_argument("--keyboard-playing", action="store_true", help="Keep playing during the bounded keyboard diagnostic")
    parser.add_argument("--player", type=Path, help="Player executable to copy into the temporary profile")
    args = parser.parse_args()
    if args.keyboard_playing and not args.keyboard_only:
        parser.error("--keyboard-playing requires --keyboard-only")
    if not args.fixture_only:
        if os.environ.get("MPC_TEST_SECONDARY") != "1":
            parser.error("MPC_TEST_SECONDARY=1 and a secondary display are required")
        secondary_display()  # Fail before creating or launching any player.
    with tempfile.TemporaryDirectory(prefix="redux-track-controls-") as temp:
        root = Path(temp)
        clip, external, external_sub, sibling, duplicate_audio, multi_audio = fixture(root)
        if args.fixture_only:
            print("Fixture has video, titled tracks, external SRTs, duplicate-name WAVs and two-stream MKA")
            return
        exercise(root, clip, external, external_sub, sibling, duplicate_audio, multi_audio,
                 args.keyboard_only, args.keyboard_playing, args.player)


if __name__ == "__main__":
    main()
