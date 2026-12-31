"""Run the linked Windows player against an isolated profile and local servers.

Usage: python scripts/smoke.py [--sample PATH] [--torrent PATH_OR_MAGNET]
Requires ffmpeg on PATH. Only messages to this process's own windows are sent.
"""
import argparse
import ctypes
import ctypes.wintypes as win
from functools import cache
import json
import shutil
import socket
import os
import re
from pathlib import Path
import subprocess
import tempfile
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from threading import Thread
import time

ROOT = Path(__file__).resolve().parents[1]
# Actual-size zoom must clear the 360 by 216 DIP minimum on high-DPI displays.
CLIP_SIZE = (960, 540)
USER = ctypes.windll.user32
USER.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))


@cache
def secondary_display():
    """Resolve the non-primary display in physical pixels for isolated tests."""
    if os.environ.get("MPC_TEST_SECONDARY") != "1":
        return None

    class MonitorInfo(ctypes.Structure):
        _fields_ = [("size", win.DWORD), ("bounds", win.RECT), ("work", win.RECT),
                    ("flags", win.DWORD), ("device", win.WCHAR * 32)]

    displays = []
    ordinal = 0

    @ctypes.WINFUNCTYPE(win.BOOL, win.HANDLE, win.HDC, ctypes.POINTER(win.RECT), win.LPARAM)
    def collect(handle, dc, rect, data):
        nonlocal ordinal
        ordinal += 1  # MPC-BE's /monitor counts every EnumDisplayMonitors entry.
        info = MonitorInfo()
        info.size = ctypes.sizeof(info)
        if USER.GetMonitorInfoW(win.HANDLE(handle), ctypes.byref(info)) and not info.flags & 1:
            info.ordinal = ordinal
            displays.append((handle, info))
        return True

    USER.EnumDisplayMonitors(None, None, collect, 0)
    if not displays:
        raise RuntimeError("MPC_TEST_SECONDARY requires a connected non-primary monitor")
    handle, info = displays[0]
    b = info.bounds
    print("Secondary display", info.device, (b.left, b.top, b.right, b.bottom), flush=True)
    return handle, info


def display_settings():
    target = secondary_display()
    if not target:
        return ""
    _, info = target
    return (f"RememberWindowPos=1\nLastWindowPos={info.work.left + 48};{info.work.top + 48}\n"
            f"FullScreenMonitor={info.device}\n")


def check_display(*handles):
    target = secondary_display()
    if not target:
        return
    expected, info = target
    USER.MonitorFromWindow.restype = win.HANDLE
    for hwnd in handles:
        if USER.MonitorFromWindow(win.HWND(hwnd), 0) != expected:
            raise AssertionError(f"Window {hwnd} is outside secondary display {info.device}")


def mouse_back(hwnd):
    """Send a complete XBUTTON1 press to this client, away from its Back control."""
    check_display(hwnd)
    width, height = dimensions(hwnd)
    point = width // 2 | ((height // 2) << 16)
    for message, flags in ((0x20B, 0x20), (0x20C, 0)):
        assert USER.PostMessageW(hwnd, message, (1 << 16) | flags, point)


def snapshot(app, ui, name):
    check_display(ui)
    USER.PostMessageW(ui, 0x100, 0x74, 1)  # F5, source frame including subtitles
    USER.PostMessageW(ui, 0x101, 0x74, 0xc0000001)
    path = wait_for(lambda: next(app.glob("*_snapshot_*.png"), None), 20)

    def complete():
        try:
            return path.read_bytes().endswith(b"IEND\xaeB\x60\x82")
        except PermissionError:
            return False

    wait_for(complete)
    dest = path.rename(app / (name + ".png"))
    return subprocess.check_output(["ffmpeg", "-loglevel", "error", "-i", str(dest),
                                    "-pix_fmt", "rgb24", "-f", "rawvideo", "-"])


def buttons(hwnd):
    script = r"""
    $ErrorActionPreference = "Stop"
    [Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
    Add-Type -AssemblyName UIAutomationClient
    $root = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]HWND)
    $items = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants,
        [System.Windows.Automation.Condition]::TrueCondition)
    $bounds = $root.Current.BoundingRectangle
    $rows = foreach ($item in $items) {
        $row = $item.Current
        $r = $row.BoundingRectangle
        if ($row.Name -and !$r.IsEmpty) {
            [pscustomobject]@{
                name = $row.Name
                kind = $row.ControlType.ProgrammaticName
                focused = $row.HasKeyboardFocus
                x = ($r.X+$r.Width/2-$bounds.X)/$bounds.Width
                y = ($r.Y+$r.Height/2-$bounds.Y)/$bounds.Height
                selected = if ($row.ControlType -eq [System.Windows.Automation.ControlType]::CheckBox) {
                    $item.GetCurrentPropertyValue([System.Windows.Automation.TogglePattern]::ToggleStateProperty) -eq [System.Windows.Automation.ToggleState]::On
                } else {
                    # Non-selection controls otherwise return the default False,
                    # which makes clocks and action buttons look like track rows.
                    $value = $item.GetCurrentPropertyValue([System.Windows.Automation.SelectionItemPattern]::IsSelectedProperty, $true)
                    if ($value -is [bool]) { $value } else { $null }
                }
            }
        }
    }
    ConvertTo-Json -InputObject @($rows) -Compress
    """
    return json.loads(subprocess.check_output(
        ["powershell.exe", "-NoProfile", "-NonInteractive", "-Command",
         script.replace("HWND", str(hwnd))], encoding="utf-8", timeout=10))


def wait_for(query, seconds=12):
    until = time.monotonic() + seconds
    while time.monotonic() < until:
        found = query()
        if found:
            return found
        time.sleep(0.1)
    raise TimeoutError(f"Timed out waiting for {query}")


def windows(pid):
    result = []

    @ctypes.WINFUNCTYPE(win.BOOL, win.HWND, win.LPARAM)
    def collect(hwnd, _):
        owner = win.DWORD()
        USER.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
        if owner.value == pid and USER.IsWindowVisible(hwnd):
            title = ctypes.create_unicode_buffer(512)
            name = ctypes.create_unicode_buffer(128)
            USER.GetWindowTextW(hwnd, title, len(title))
            USER.GetClassNameW(hwnd, name, len(name))
            result.append((hwnd, name.value, title.value))
        return True

    USER.EnumWindows(collect, 0)
    return result


def dimensions(hwnd):
    rect = win.RECT()
    USER.GetClientRect(hwnd, ctypes.byref(rect))
    return rect.right, rect.bottom


def check_dialog_order(folder, clip):
    """Exercise the Windows owner chain in both topmost and normal modes."""
    profile = folder / "MPC-REDUX.ini"
    env = dict(os.environ, TEMP=str(folder), TMP=str(folder), LOCALAPPDATA=str(folder))
    for pinned in [1, 0]:
        profile.write_text(f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}OnTop={pinned}\n", encoding="utf-16")
        proc = subprocess.Popen([str(folder / "MPC-REDUX.exe"), "/new", str(clip)], cwd=folder, env=env)
        try:
            def find(query):
                return next((h for h, cls, title in windows(proc.pid) if query(cls, title)), None)
            frame = wait_for(lambda: find(lambda cls, _: cls == "MPC-BE"))
            player = wait_for(lambda: find(lambda cls, title: cls == "Zed::Window" and title.endswith(" · MPC-REDUX")))
            topmost = lambda h: bool(USER.GetWindowLongW(h, -20) & 8)
            time.sleep(.4)
            assert topmost(player) == bool(pinned), (pinned, windows(proc.pid))
            check_display(player, frame)
            for cmd, name in [(815, "Settings"), (943, "About MPC-REDUX")]:
                for repeat in range(2):
                    USER.PostMessageW(frame, 0x111, cmd, 0)
                    dialog = wait_for(lambda: find(lambda cls, title: cls == "Zed::Window" and title == name))
                    time.sleep(.5)
                    check_display(dialog)
                    assert USER.GetWindow(dialog, 4) == player, f"{name} has the wrong owner"
                    assert topmost(dialog) == bool(pinned), f"{name} has the wrong z-order band"
                    ordered = [h for h, cls, title in windows(proc.pid)]
                    assert ordered.index(dialog) < ordered.index(player), (name, pinned, windows(proc.pid))
                    assert topmost(player) == bool(pinned)
                    if repeat == 0:
                        USER.SetWindowPos(player, -1 if pinned else 0, 0, 0, 0, 0, 3 | 16)
                # Change always-on-top through MPC-BE while the dialog is open.
                for mode in [1 - pinned, pinned]:
                    USER.PostMessageW(frame, 0x111, 883 + mode, 0)
                    wait_for(lambda: topmost(player) == bool(mode) and topmost(dialog) == bool(mode))
                    order = [h for h, _, _ in windows(proc.pid)]
                    assert order.index(dialog) < order.index(player)
                USER.PostMessageW(dialog, 16, 0, 0)
                wait_for(lambda: not USER.IsWindow(dialog))
                assert topmost(player) == bool(pinned)
            # Reopening either dialog must also bring it above its sibling.
            dialogs = {}
            for cmd, name in [(815, "Settings"), (943, "About MPC-REDUX"), (815, "Settings")]:
                USER.PostMessageW(frame, 0x111, cmd, 0)
                handle = wait_for(lambda: find(lambda cls, title: cls == "Zed::Window" and title == name))
                assert dialogs.setdefault(name, handle) == handle
                check_display(handle)
                wait_for(lambda: windows(proc.pid)[0][0] == handle)
                assert topmost(handle) == bool(pinned)
            for mode in [1 - pinned, pinned]:
                USER.PostMessageW(frame, 0x111, 883 + mode, 0)
                wait_for(lambda: all(topmost(h) == bool(mode) for h in [player, *dialogs.values()]))
                ordered = [h for h, _, _ in windows(proc.pid)]
                for h in dialogs.values():
                    assert USER.GetWindow(h, 4) == player and ordered.index(h) < ordered.index(player)
            for dialog in dialogs.values():
                USER.PostMessageW(dialog, 16, 0, 0)
                wait_for(lambda: not USER.IsWindow(dialog))
            if pinned:
                before = dimensions(player)
                USER.PostMessageW(player, 0x100, 13, 1)
                wait_for(lambda: dimensions(player) != before)
                time.sleep(.5)
                monitor = lambda handle: USER.MonitorFromWindow(handle, 2)
                check_display(player)
                for cmd, name in [(815, "Settings"), (943, "About MPC-REDUX")]:
                    USER.PostMessageW(frame, 0x111, cmd, 0)
                    dialog = wait_for(lambda: find(lambda cls, title: cls == "Zed::Window" and title == name))
                    wait_for(lambda: windows(proc.pid)[0][0] == dialog)
                    assert monitor(dialog) == monitor(player)
                    assert USER.GetWindow(dialog, 4) == player and topmost(dialog)
                    USER.ShowWindowAsync(dialog, 6)  # SW_MINIMIZE
                    wait_for(lambda: USER.IsIconic(dialog))
                    USER.PostMessageW(frame, 0x111, cmd, 0)
                    wait_for(lambda: not USER.IsIconic(dialog) and windows(proc.pid)[0][0] == dialog)
                    USER.PostMessageW(dialog, 16, 0, 0)
                    wait_for(lambda: not USER.IsWindow(dialog))
                USER.PostMessageW(player, 0x100, 13, 1)
                wait_for(lambda: dimensions(player) == before)
                print("Pinned fullscreen dialog ownership, display and restore passed")
            USER.PostMessageW(player, 16, 0, 0)
            assert proc.wait(15) == 0
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait()
    print("About and Settings open and reopen above pinned and unpinned playback")


def check_tool_windows(folder, clip, initial):
    """Open the ported modeless tools without requesting any hardware."""
    profile = folder / "MPC-REDUX.ini"
    commands = [(823, "Subtitle resync"), (825, "Capture"), (826, "Shader editor")]
    bindings = "".join(f'CommandMod{i}={cmd} 3 {0x79+i:x} "" 5 0 0 0\n'
                       for i, (cmd, _) in enumerate(commands))
    profile.write_text(initial + "OnTop=1\n[Commands2]\n" + bindings, encoding="utf-16")
    env = dict(os.environ, TEMP=str(folder), TMP=str(folder), LOCALAPPDATA=str(folder))
    proc = subprocess.Popen([str(folder / "MPC-REDUX.exe"), "/new", str(clip)], cwd=folder, env=env)
    try:
        def find(name):
            assert proc.poll() is None, f"Player exited while opening {name}"
            return next((h for h, cls, title in windows(proc.pid)
                         if cls == "Zed::Window" and title.endswith(name)), None)
        player = wait_for(lambda: find(" · MPC-REDUX"))
        frame = wait_for(lambda: next((h for h, cls, _ in windows(proc.pid) if cls == "MPC-BE"), None))
        time.sleep(.5)
        for i, (cmd, name) in enumerate(commands):
            USER.PostMessageW(player, 0x100, 0x79 + i, 1)
            dialog = wait_for(lambda: find(name))
            check_display(player, frame, dialog)
            wait_for(lambda: windows(proc.pid)[0][0] == dialog)
            assert USER.GetWindow(dialog, 4) == player, name
            assert USER.GetWindowLongW(dialog, -20) & 8, name
            if name == "Capture":
                time.sleep(.5)
                width, height = dimensions(dialog)
                scale = USER.GetDpiForWindow(dialog) / 96
                point = width // 2 - round(55 * scale) + ((height // 2 + round(97 * scale)) << 16)
                for msg in (0x200, 0x201, 0x202):
                    USER.PostMessageW(dialog, msg, int(msg == 0x201), point)
                settings = wait_for(lambda: find("Settings"))
                check_display(settings)
                wait_for(lambda: windows(proc.pid)[0][0] == settings)
                assert USER.GetWindow(settings, 4) == player, "Settings was owned by Capture"
            USER.PostMessageW(frame, 0x111, cmd, 0)
            wait_for(lambda: not USER.IsWindow(dialog))
            if name == "Capture":
                assert USER.IsWindowVisible(settings) and USER.GetWindowLongW(settings, -20) & 8
                assert USER.GetWindow(settings, 4) == player
                USER.PostMessageW(settings, 16, 0, 0)
                wait_for(lambda: not USER.IsWindow(settings))
                print("Device settings remained open above pinned playback after closing Capture")
            print(f"{name} toggle passed")
        USER.PostMessageW(player, 16, 0, 0)
        assert proc.wait(15) == 0
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait()
        profile.write_text(initial, encoding="utf-16")
    print("Pinned GPUI subtitle timing, capture and shader windows opened and toggled closed")


def check_playlist(folder, clip, initial):
    """Drive a rebound Playlist command, choose a row, then skip back natively."""
    profile = folder / "MPC-REDUX.ini"
    profile.write_text(initial + '[Commands2]\nCommandMod0=824 3 7b "" 5 0 0 0\n', encoding="utf-16")
    second = folder / "second video.mkv"
    shutil.copyfile(clip, second)
    env = dict(os.environ, TEMP=str(folder), TMP=str(folder), LOCALAPPDATA=str(folder))
    proc = subprocess.Popen([str(folder / "MPC-REDUX.exe"), "/new", str(clip), str(second)], cwd=folder, env=env)
    try:
        def player(name):
            assert proc.poll() is None
            return next((h for h, cls, title in windows(proc.pid)
                         if cls == "Zed::Window" and name in title and title.endswith("MPC-REDUX")), None)
        hwnd = wait_for(lambda: player(clip.name))
        check_display(hwnd)
        time.sleep(.5)
        caller = ctypes.windll.kernel32.GetCurrentThreadId()
        target = USER.GetWindowThreadProcessId(hwnd, None)
        assert USER.AttachThreadInput(caller, target, True)
        try:
            assert USER.SetKeyboardState((ctypes.c_ubyte * 256)())
            USER.SendMessageW(hwnd, 0x100, 0x7B, 1)
            USER.SendMessageW(hwnd, 0x101, 0x7B, 0xc0000001)
        finally:
            assert USER.AttachThreadInput(caller, target, False)
        def second_row():
            matches = [row for row in buttons(hwnd)
                       if (row["name"] in (second.name, str(second))
                           or row["name"].startswith(second.name + " · "))
                       and row.get("kind") in ("ControlType.RadioButton", "ControlType.ListItem", "ControlType.Button")]
            assert len(matches) <= 1, matches
            return matches[0] if matches else None
        row = wait_for(second_row)
        assert 0 < row["x"] < 1 and 0 < row["y"] < 1, row
        width, height = dimensions(hwnd)
        point = round(row["x"] * width) | (round(row["y"] * height) << 16)
        for msg in (0x200, 0x201, 0x202):
            USER.PostMessageW(hwnd, msg, int(msg == 0x201), point)
            time.sleep(.1)
        wait_for(lambda: player(second.name))
        frame = next(h for h, cls, _ in windows(proc.pid) if cls == "MPC-BE")
        USER.PostMessageW(frame, 0x111, 919, 0)
        wait_for(lambda: player(clip.name))
        USER.PostMessageW(hwnd, 16, 0, 0)
        assert proc.wait(15) == 0
    finally:
        if proc.poll() is None:
            if (window := locals().get("hwnd")):
                USER.PostMessageW(window, 16, 0, 0)
            try:
                proc.wait(10)
            except subprocess.TimeoutExpired:
                proc.terminate()
                proc.wait()
        profile.write_text(initial, encoding="utf-16")
    print("Multi-file playlist, GPUI row selection and native skip back passed")


def verify_bindings(path):
    """Compare all linked default keys and media buttons to the shipped source table."""
    app = ROOT / "MPC-BE-1.9.3/src/apps/mplayerc"
    symbols = dict(re.findall(r"^#define\s+(ID_\w+)\s+(\d+)", (app / "resource.h").read_text(encoding="utf-8-sig"), re.M))
    source = (app / "AppSettings.cpp").read_text(encoding="utf-8-sig")
    keys = {"0": 0, "VK_RETURN": 13, "VK_SPACE": 32, "VK_PRIOR": 33, "VK_NEXT": 34, "VK_HOME": 36,
            "VK_LEFT": 37, "VK_UP": 38, "VK_RIGHT": 39, "VK_DOWN": 40, "VK_DELETE": 46, "VK_APPS": 93,
            "VK_ADD": 107, "VK_SUBTRACT": 109, "VK_OEM_PERIOD": 190, "VK_OEM_4": 219, "VK_OEM_6": 221,
            **{f"VK_F{i}": 111+i for i in range(1, 25)}, **{f"VK_NUMPAD{i}": 96+i for i in range(10)}}
    mods = {"0": 0, "FCONTROL": 8, "FSHIFT": 4, "FALT": 16}
    media = {"0": 0, "APPCOMMAND_BROWSER_BACKWARD": 1, "APPCOMMAND_BROWSER_FORWARD": 2,
             "APPCOMMAND_MEDIA_NEXTTRACK": 11, "APPCOMMAND_MEDIA_PREVIOUSTRACK": 12,
             "APPCOMMAND_MEDIA_STOP": 13, "APPCOMMAND_MEDIA_PLAY_PAUSE": 14,
             "APPCOMMAND_MEDIA_PLAY": 46, "APPCOMMAND_MEDIA_PAUSE": 47}
    expected = {}
    for args in re.findall(r"^\s*addcmd\(([^)]+)\)", source, re.M):
        name, _, key, flags, button, *_ = [s.strip() for s in args.split(",")] + ["0"]*3
        code = ord(key[1]) if key.startswith("'") else keys[key]
        mask = sum(mods[m] for m in flags.split("|"))
        if name == "ID_VIEW_FULLSCREEN_2":
            assert (code, mask) == (13, 16)
            mask = 0
        command = int(symbols[name])
        assert command not in expected
        expected[command] = (code | (mask << 16), media[button])
    actual = {}
    for line in path.read_text().splitlines():
        command, key, original, button, default_button = map(int, line.split())
        assert command not in actual
        assert (key, button) == (original, default_button), (command, key, original, button, default_button)
        actual[command] = (key, button)
    assert len(expected) == 192
    assert actual == expected, (expected.items() - actual.items(), actual.items() - expected.items())
    print(f"Verified {len(actual)} default keyboard and media command assignments")


def verify_settings(path):
    # Read actual descriptors from the statically linked Windows app, so source
    # encoding and native-side enumeration are covered as well as the UI.
    rows = [line.split("\t") for line in path.read_text(encoding="utf-8").splitlines()]
    assert all(len(row) == 5 for row in rows)
    assert len({row[1] for row in rows}) == len(rows), "Duplicate setting IDs"
    assert all(row[1] != "catalog.retry" for row in rows)
    entries = {row[1].removeprefix("catalog."): row[3] for row in rows if row[2] == "Formats"}
    for extension in ("torrent", "zip", "rar"):
        assert f".{extension}" in entries[f"formats.open_with.{extension}"]
    assert "formats.default_apps" in entries and "formats.icons" in entries
    assert any(key.endswith(".association") and value == "Show in Open with" for key, value in entries.items())
    pages = {
        "Player": ["Player", "Formats", "Mouse", "Logo", "Interface", "On-screen display", "Window size", "History"],
        "Playback": ["Playback", "DVD", "Downloads", "Archive playback"],
        "Network": ["Network", "Web server", "Online video"],
        "Video": ["Video", "Fullscreen", "Frame synchronization", "Color correction"],
        "Audio": ["Audio", "Processing"],
        "Subtitles": ["Subtitles", "Rendering", "Subtitle font", "Subtitle colors", "Subtitle outline", "Subtitle position"],
        "Devices": ["Capture"],
        "Filters": ["Source filters", "Video decoders", "Audio decoders", "Internal filters", "External filters", "Filter priority"],
        "Hotkeys": ["WinLIRC", "Media keys"],
        "Advanced": ["Advanced"],
    }
    for page, groups in pages.items():
        actual = {group for p, _, group, _, _ in rows if p == page}
        assert set(groups) <= actual, (page, set(groups) - actual)
    assert all(group == "Advanced" for page, _, group, _, _ in rows if page == "Advanced")
    assert len([r for r in rows if r[2]=="Mouse" and int(r[4])>100]) == 28
    builtins = [r for r in rows if r[2]=="Internal filters"]
    assert len(builtins) > 30 and all(" properties" not in r[3] for r in builtins)
    osd = {r[3] for r in rows if r[2] == "On-screen display"}
    assert {"Show messages", "Show file name", "Show seek time", "Monospace font", "Font size",
            "Shadow", "Antialiasing", "OSD transparency", "OSD font color",
            "OSD gradient start", "OSD gradient end"} <= osd, osd
    assert "OSD border width" not in osd
    assert {"Font family", "Font weight", "Font size", "Font character set", "Primary color",
            "Outline color", "Default text encoding"} <= {r[3] for r in rows if r[0]=="Subtitles"}
    return len(rows)


def run_player(folder, source, timeout=20, remote=None, mouse=False, link_field=False):
    env = dict(os.environ, TEMP=str(folder), TMP=str(folder), LOCALAPPDATA=str(folder))
    report = folder / "settings.tsv"
    report.unlink(missing_ok=True)
    env["MPC_REDUX_SETTINGS_REPORT"] = str(report)
    if mouse:
        env["MPC_REDUX_BINDINGS_REPORT"] = str(folder / "bindings.tsv")
    args = [str(folder / "MPC-REDUX.exe"), "/new"]
    if link_field:
        profile = folder / "MPC-REDUX.ini"
        backup = profile.read_bytes()
        profile.write_text(f'; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}KeepHistory=0\n[Commands2]\nCommandMod0=800 3 7b "" 5 0 0 0\n',
                           encoding="utf-16")
    else:
        args.append(str(source))
    proc = subprocess.Popen(args, cwd=folder, env=env)
    try:
        if link_field:
            # Type into the real GPUI field without changing the system clipboard.
            ui = wait_for(lambda: next((h for h, cls, title in windows(proc.pid)
                                       if cls == "Zed::Window" and title == "MPC-REDUX"), None))
            time.sleep(.4)
            before = dimensions(ui)
            USER.PostMessageW(ui, 0x100, 0x7B, 1)
            dialog = wait_for(lambda: next((h for h, cls, title in windows(proc.pid)
                                            if cls == "Zed::Window" and title == "Open media"), None))
            assert USER.GetWindow(dialog, 4) == ui
            check_display(ui, dialog)
            time.sleep(.4)
            for ch in source:
                USER.PostMessageW(dialog, 0x102, ord(ch), 1)
            time.sleep(.2)
            USER.PostMessageW(dialog, 0x100, 13, 1)
            USER.PostMessageW(dialog, 0x101, 13, 0xc0000001)
            wait_for(lambda: not USER.IsWindow(dialog))
        def playing():
            assert proc.poll() is None, f"Player exited with {proc.returncode}"
            found = windows(proc.pid)
            if any(name == "MPC-BE" for _, name, _ in found):
                return next((h for h, name, title in found if name == "Zed::Window" and title.endswith("MPC-REDUX") and title != "MPC-REDUX"), None)
        hwnd = wait_for(playing, timeout)
        check_display(hwnd)
        if link_field:
            assert dimensions(hwnd) == before, "Submitting a link toggled fullscreen"
            print("HTTP link entered through the GPUI field started playback")
        for size in (0, 1):
            assert USER.SendMessageW(hwnd, 0x7F, size, 0), "Missing window icon"
        original = dimensions(hwnd)
        if remote:
            # A WinLIRC name and a Windows application command bound to
            # GUI actions should affect GPUI, never the hidden video owner.
            with remote.accept()[0] as client:
                client.sendall(b"0000000000000000 00 REDUX_FULLSCREEN fixture\n")
                wait_for(lambda: dimensions(hwnd)[0] > original[0])
                time.sleep(0.35)
                client.sendall(b"0000000000000000 01 REDUX_FULLSCREEN fixture\n")
                time.sleep(0.35)
                assert dimensions(hwnd)[0] > original[0], "Repeat should be skipped"
                client.sendall(b"0000000000000000 02 REDUX_FULLSCREEN fixture\n")
                wait_for(lambda: dimensions(hwnd) == original)
            USER.PostMessageW(hwnd, 0x319, hwnd, 27 << 16)  # WM_APPCOMMAND, Help
            options = wait_for(lambda: next((h for h, _, title in windows(proc.pid) if title == "Settings"), None))
            check_display(options)
            USER.PostMessageW(options, 16, 0, 0)
            wait_for(lambda: not USER.IsWindow(options))
            USER.PostMessageW(hwnd, 0x104, 13, (1 << 29) | 1)  # Alt+Enter
            time.sleep(0.4)
            assert dimensions(hwnd) == original, "Alt+Enter must stay disabled"
        USER.PostMessageW(hwnd, 0x100, 32, 1)  # Space
        time.sleep(0.4)
        USER.PostMessageW(hwnd, 0x100, 13, 1)
        wait_for(lambda: dimensions(hwnd)[0] > original[0])
        check_display(hwnd)
        time.sleep(0.4)
        USER.PostMessageW(hwnd, 0x100, 13, 1)
        wait_for(lambda: dimensions(hwnd) == original)
        if mouse:
            rect = win.RECT()
            USER.GetWindowRect(hwnd, ctypes.byref(rect))
            assert (rect.right-rect.left, rect.bottom-rect.top)==(900,560), rect
            center = original[0]//2 + ((original[1]//2)<<16)
            USER.PostMessageW(hwnd, 0x207, 16, center)
            USER.PostMessageW(hwnd, 0x208, 0, center)
        else:
            USER.PostMessageW(hwnd, 0x100, 0x60 if remote else 79, 1)  # Keypad 0 or O
        settings = wait_for(lambda: next((h for h, _, title in windows(proc.pid) if title == "Settings"), None))
        check_display(hwnd, settings)
        assert not any(title=="Options" for _,_,title in windows(proc.pid))
        verify_settings(report)
        USER.PostMessageW(settings, 16, 0, 0)
        wait_for(lambda: not USER.IsWindow(settings))
        if mouse:
            USER.PostMessageW(hwnd, 0x104, ord("2"), (1 << 29) | 1)  # Alt+2, actual size
            wait_for(lambda: dimensions(hwnd) == CLIP_SIZE)
            USER.PostMessageW(hwnd, 0x100, ord("2"), 1)  # Compact view
            time.sleep(0.4)
        USER.PostMessageW(hwnd, 16, 0, 0)
        assert proc.wait(15) == 0
        assert not list(folder.glob("mpc-stream-*")), "Leftover torrent session"
        assert not (folder / "MPC-REDUX.panic.log").exists()
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait()
        if link_field:
            profile.write_bytes(backup)


def http_origin(data, ranged, requests, content_type="video/x-matroska"):
    class Origin(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_GET(self):
            first, last = 0, len(data) - 1
            requests.append(self.headers.get("Range"))
            if ranged and self.headers.get("Range"):
                first, last = map(int, self.headers["Range"][6:].split("-"))
                self.send_response(206)
                self.send_header("Content-Range", f"bytes {first}-{last}/{len(data)}")
            else:
                self.send_response(200)
            self.send_header("Content-Type", content_type)
            self.send_header("Content-Length", str(last - first + 1))
            self.end_headers()
            self.wfile.write(data[first:last + 1])

    return Origin


def check_http(folder, clip, ranged):
    data = clip.read_bytes()
    requests = []
    with ThreadingHTTPServer(("127.0.0.1", 0), http_origin(data, ranged, requests)) as server:
        Thread(target=server.serve_forever, daemon=True).start()
        name = "parallel.mkv" if ranged else "sequential.mkv"
        try:
            run_player(folder, f"http://127.0.0.1:{server.server_port}/{name}", link_field=ranged)
        finally:
            server.shutdown()
        assert (folder / "downloads" / name).read_bytes() == data
        assert len(requests) > 1 if ranged else len(requests) == 1
        print(name, len(requests), "requests, saved bytes matched")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--sample", type=Path)
    parser.add_argument("--torrent")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="canopy-check-") as temp:
        folder = Path(temp)
        shutil.copy2(ROOT / "target/player/MPC-REDUX.exe", folder)
        (folder / "MPC-REDUX.ini").write_text(
            f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}", encoding="utf-16")
        (folder / "MPC-REDUX").mkdir()
        (folder / "MPC-REDUX/downloads.json").write_text(json.dumps({"connections": 3, "folder": str(folder / "downloads"), "torrent_keep_hours": 0}))
        clip = folder / "clip.mkv"
        subtitle = "1\n00:00:00,000 --> 00:00:29,000\nEmbedded\n"
        (folder / "embedded.srt").write_text(subtitle)
        video = f"testsrc2={CLIP_SIZE[0]}x{CLIP_SIZE[1]}:rate=24:duration=30"
        subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i", video,
                        "-i", "embedded.srt", "-c:v", "libx264", "-preset", "ultrafast", "-c:s", "srt", clip.name],
                       cwd=folder, check=True)
        (folder / "clip.en.srt").write_text(subtitle.replace("Embedded", "Sidecar"))
        profile = folder / "MPC-REDUX.ini"
        initial = profile.read_text(encoding="utf-16")
        with socket.socket() as remote:
            remote.bind(("127.0.0.1", 0))
            remote.listen()
            remote.settimeout(8)
            profile.write_text(initial + "UseWinLirc=1\n"
                f"WinLircAddr=127.0.0.1:{remote.getsockname()[1]}\n"
                '[Commands2]\nCommandMod0=830 b d "REDUX_FULLSCREEN" 2 3 0 3\n'
                'CommandMod1=815 3 60 "" 5 0 27 0\n'
                'CommandMod2=831 13 d "" 5 0 0 0\n', encoding="utf-16")
            run_player(folder, clip, remote=remote)
            saved = profile.read_text(encoding="utf-8-sig")
            assert "REDUX_FULLSCREEN" in saved and '815 3 60 "" 5 0 27 0' in saved
            assert '831 13 d' not in saved
            run_player(folder, clip, remote=remote)
            print("WinLIRC, repeat, media key, keypad and accelerator profile restart passed")
        profile.write_text(initial, encoding="utf-16")
        profile.write_text(initial + "WindowModeStartup=2\nSpecifiedWindowSize=900;560\n"
                           "[Mouse]\nButtonMiddle=815;0;0;0\n", encoding="utf-16")
        run_player(folder, clip, mouse=True)
        saved = profile.read_text(encoding="utf-8-sig").splitlines()
        assert "ControlState=3" in saved and "HideCaptionMenu=2" in saved
        print("Actual-size zoom and compact view passed")
        verify_bindings(folder / "bindings.tsv")
        print(f"Local video, Enter fullscreen and restore, mouse, {verify_settings(folder / 'settings.tsv')} settings and clean exit passed")
        profile.write_text(initial, encoding="utf-16")
        check_tool_windows(folder, clip, initial)
        check_playlist(folder, clip, initial)
        check_dialog_order(folder, clip)
        profile.write_text(initial, encoding='utf-16')
        for ranged in (True, False):
            check_http(folder, clip, ranged)
        if args.sample:
            run_player(folder, args.sample.resolve())
            print("Sample opened")
        if args.torrent:
            source = args.torrent
            if not source.startswith(("magnet:", "http://", "https://")):
                source = str(Path(source).resolve())
            run_player(folder, source, 90)
            print("Torrent opened and cleaned up")


if __name__ == "__main__":
    main()
