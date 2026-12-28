"""Compare MPC-BE and MPC-REDUX keyboard, mouse and media commands on Windows.

The test copies each player into a temporary profile. Input messages only go
to that process. A silent fixture and localhost status page expose playback
state without changing system keyboard state or using the clipboard.
"""
import argparse
import ctypes
from ctypes import wintypes
import os
import math
from pathlib import Path
import re
import shutil
import socket
import statistics
import subprocess
import tempfile
import time
import urllib.request

from smoke import ROOT, USER, buttons, check_display, dimensions, display_settings, wait_for, windows

FINISH = ("near-end", "end", "rewind", "stay", "close", "close-minimize")
MANUAL = ("close-key", "close-key-stay")
FOCUS = ("options", "switch", "switch-stay", "switch-pinned", "switch-playing", "switch-paused")


def check_idle(folder, binary):
    folder.mkdir()
    exe = folder / binary.name
    shutil.copy2(binary, exe)
    exe.with_suffix(".ini").write_text(
        f"; MPC-BE\n[Settings]\n{display_settings()}KeepHistory=0\nHideCaptionMenu=0\n"
        "UseFlybar=1\nUseFlybarOnTop=1\n[Mouse]\nWheelUp=827;0;0;0\nWheelDown=829;0;0;0\n"
        "WheelLeft=0;0;0;0\n", encoding="utf-16")
    env = dict(os.environ, TEMP=str(folder), TMP=str(folder), LOCALAPPDATA=str(folder))
    proc = subprocess.Popen([exe, "/new"], cwd=folder, env=env)
    try:
        ui = wait_for(lambda: next((h for h, c, t in windows(proc.pid)
                                     if c == "Zed::Window" and t == "MPC-REDUX"), None))
        for key, flybar in [("", False), ("1", True), ("3", False), ("2", True), ("3", False),
                            ("wheel-up", True), ("wheel-down", False)]:
            check_display(ui)
            if key.startswith("wheel"):
                client, screen = mouse_points(ui)
                if key == "wheel-up":
                    # An unassigned right+tilt must not leave the menu open.
                    USER.SendMessageW(ui, 0x204, 2, client)
                    USER.SendMessageW(ui, 0x20e, ((-120 & 0xffff) << 16) | 2, screen)
                    USER.SendMessageW(ui, 0x205, 0, client)
                    time.sleep(.2)
                delta = 120 if key == "wheel-up" else -120
                USER.SendMessageW(ui, 0x20a, (delta & 0xffff) << 16, screen)
            elif key:
                USER.PostMessageW(ui, 0x100, ord(key), 1)
                USER.PostMessageW(ui, 0x101, ord(key), 0xc0000001)
            time.sleep(.45)
            names = [row["name"] for row in buttons(ui)]
            assert ("Lock Flybar" in names) == flybar and names.count("Close") == 1, (key, names)
        USER.PostMessageW(ui, 16, 0, 0)
        assert proc.wait(15) == 0
        print("Idle player followed Minimal, Compact and Normal hotkeys and custom wheel bindings")
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait()


def mouse_points(ui):
    width, height = dimensions(ui)
    pt = wintypes.POINT(width // 2, height // 2)
    client = pt.x | (pt.y << 16)
    assert USER.ClientToScreen(ui, ctypes.byref(pt))
    return client, (pt.x & 0xffff) | ((pt.y & 0xffff) << 16)


def check_idle_double(folder, binary, redux):
    # Stock receives WM_LBUTTONDBLCLK; GPUI counts consecutive WM_LBUTTONDOWN
    # messages itself. Both sequences target only this test player's window.
    for name, assignment, expands in (("default", None, True),
                                       ("secondary", 831, True),
                                       ("disabled", 0, False)):
        profile = folder / name
        profile.mkdir(parents=True)
        exe = profile / binary.name
        shutil.copy2(binary, exe)
        double = "" if assignment is None else f"ButtonLeftDblClick={assignment}\n"
        exe.with_suffix(".ini").write_text(
            f"; MPC-BE\n[Settings]\n{display_settings()}KeepHistory=0\n"
            "WindowModeStartup=2\nSpecifiedWindowSize=900;560\n"
            "[Mouse]\nButtonLeft=889\nButtonLeftOpenRecent=0\nEasyMove=0\n" + double,
            encoding="utf-16")
        env = dict(os.environ, TEMP=str(profile), TMP=str(profile), LOCALAPPDATA=str(profile))
        proc = subprocess.Popen([str(exe), "/new"], cwd=profile, env=env)
        try:
            def find(cls):
                assert proc.poll() is None, f"{exe.name} exited with {proc.returncode}"
                return next((h for h, c, _ in windows(proc.pid) if c == cls), None)

            ui = wait_for(lambda: find("Zed::Window" if redux else "MPC-BE"), 20)
            time.sleep(.5)
            check_display(ui)
            normal = dimensions(ui)
            client, _ = mouse_points(ui)
            for msg, flags in ((0x200, 0), (0x201, 1), (0x202, 0)):
                USER.SendMessageW(ui, msg, flags, client)
            assert dimensions(ui) == normal, (name, "single click changed window size")
            # The second press is the double-click message for a native window.
            USER.SendMessageW(ui, 0x201 if redux else 0x203, 1, client)
            USER.SendMessageW(ui, 0x202, 0, client)
            if expands:
                wait_for(lambda: dimensions(ui)[0] > normal[0], 5)
            else:
                time.sleep(.6)
                assert dimensions(ui) == normal, (name, "disabled double click changed window size")
            check_display(ui)
            assert proc.poll() is None
            print(exe.name, name, "idle double click passed", flush=True)
            USER.PostMessageW(ui, 16, 0, 0)
            assert proc.wait(15) == 0
        finally:
            if proc.poll() is None:
                proc.terminate()
                proc.wait()


def check_mouse(ui, state):
    # MK_* in each message describes the gesture without touching the
    # desktop keyboard or moving the user's pointer.
    client, screen = mouse_points(ui)
    failures = []
    checks = 0

    def expect(label, expected):
        nonlocal checks
        checks += 1
        actual = state()
        if actual != (expected, 1):
            failures.append((label, expected, actual))

    for name, down, button, extra in (("middle", 0x207, 16, 0),
                                       ("back", 0x20b, 32, 1 << 16),
                                       ("forward", 0x20b, 64, 2 << 16)):
        for flags, expected in ((0, 1), (8, 2), (4, 1), (2, 2)):
            label = f"{name} flags={flags}"
            if flags == 2:
                USER.SendMessageW(ui, 0x204, 2, client)
            USER.SendMessageW(ui, down, extra | flags | button, client)
            expect(label + " down", 3 - expected)
            USER.SendMessageW(ui, down + 1, extra | flags, client)
            if flags == 2:
                USER.SendMessageW(ui, 0x205, 0, client)
            expect(label + " up", expected)
    for axis in (0x20a, 0x20e):
        for flags in (0, 4, 8, 12, 2):
            # Wheel left and wheel up share assignments. Shift and right
            # invert each pair. MPC-BE gives Ctrl precedence over Shift.
            first = 120 if axis == 0x20a else -120
            if flags in (4, 2):
                first = -first
            if flags == 2:
                USER.SendMessageW(ui, 0x204, 2, client)
            for delta, expected in ((first, 1), (-first, 2)):
                USER.SendMessageW(ui, axis, ((delta & 0xffff) << 16) | flags, screen)
                expect(f"wheel {axis:#x} delta={delta} flags={flags}", expected)
            if flags == 2:
                USER.SendMessageW(ui, 0x205, 0, client)
    assert not failures, failures
    print(f"{checks} mouse checks passed for middle, back, forward and both wheel axes")


def check(folder, binary, clip, redux, case):
    folder.mkdir()
    exe = folder / binary.name
    shutil.copy2(binary, exe)
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    # An Escape variant reserves the key in MPC-BE even without the modifier.
    # Two commands share the Help media button. Explicit VK_PROCESSKEY wins
    # over the fallback alias that MPC-BE appends for the first Space binding.
    commands = ('[Commands2]\nCommandMod0=815 b 1b "" 5 0 0 0\n'
                'CommandMod1=888 3 0 "" 5 0 27 0\n'
                'CommandMod2=909 3 0 "" 5 0 27 0\n'
                'CommandMod3=890 3 e5 "" 5 0 0 0\n') if case == "custom" else ""
    if case == "mouse":
        commands = ("[Mouse]\nButtonMiddle=888;887;888;887\nButtonX1=888;887;888;887\n"
                    "ButtonX2=888;887;888;887\nWheelUp=888;888;887;887\nWheelDown=887;887;888;888\n"
                    "WheelLeft=888;888;887;887\nWheelRight=887;887;888;888\n")
    if case in MANUAL:
        # Use an unmodified accelerator to exercise the Ctrl+C command
        # without sending modifiers to the desktop.
        commands = '[Commands2]\nCommandMod0=804 3 7b "" 5 0 0 0\n'
    on_top = {"switch-pinned": 1, "switch-playing": 2, "switch-paused": 2}.get(case, 0)
    exe.with_suffix(".ini").write_text(
        f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}KeepHistory=0\nShowOSD=0\n"
        "WindowModeStartup=2\nSpecifiedWindowSize=900;560\n"
        f"UseWin7TaskBar={int(case != 'taskbar-off')}\n"
        f"PauseMinimizedVideo={int(case in ('minimize', 'tray'))}\nTrayIcon={int(case == 'tray')}\n"
        f"PreventMinimize={int(case == 'minimize')}\n"
        f"ExitFullscreenAtTheEnd={int(case not in ('stay', 'close-key-stay'))}\nRewind={int(case == 'rewind')}\n"
        f"ExitFullscreenAtFocusLost={int(case in FOCUS and case != 'switch-stay')}\nOnTop={on_top}\n"
        f"CloseFileAfterPlayBack={int(case == 'close')}\n"
        f"CloseFileAfterPlayBackAndMinimize={int(case == 'close-minimize')}\n"
        f"[WebServer]\nEnableWebServer=1\nPort={port}\nLocalhostOnly=1\n"
        "[Video]\nVideoRenderer=5\n" + commands, encoding="utf-16")
    env = dict(os.environ, TEMP=str(folder), TMP=str(folder), LOCALAPPDATA=str(folder))
    args = [str(exe), "/new", str(clip)]
    if case == "startup":
        args = [str(exe), "/new", "/volume", "37", str(clip), "/startpos", "00:00:17"]
    if case == "startup-fullscreen":
        args.append("/fullscreen")
    proc = subprocess.Popen(args, cwd=folder, env=env)
    try:
        def find(cls):
            assert proc.poll() is None, f"{exe.name} exited with {proc.returncode}"
            return next((h for h, c, title in windows(proc.pid) if c == cls and clip.name in title), None)

        def state(*fields):
            try:
                with urllib.request.urlopen(f"http://127.0.0.1:{port}/variables.html", timeout=1) as r:
                    page = r.read()
                return tuple(int(re.search(rb'<p id="' + key + rb'">(-?\d+)</p>', page)[1])
                             for key in fields or (b"state", b"muted"))
            except OSError:
                return None

        frame = wait_for(lambda: find("MPC-BE"), 20)
        ui = wait_for(lambda: find("Zed::Window")) if redux else frame
        wait_for(lambda: state() == (2, 1))
        time.sleep(.5)
        check_display(ui, frame)
        normal = dimensions(ui)

        def key(vk, held=False):
            scan = USER.MapVirtualKeyW(vk, 0) << 16
            USER.PostMessageW(ui, 0x100, vk, 1 | scan | (int(held) << 30))
            USER.PostMessageW(ui, 0x101, vk, 0xc0000001 | scan)

        def media(command, oem=False):
            USER.PostMessageW(ui, 0x319, ui, (command | (0x1000 if oem else 0)) << 16)

        def immediate_playback():
            # Start paused. Check every transition before releasing the key or
            # posting another application command. Do not poll for the next tick.
            timings = []
            for _ in range(3):
                for vk, expected in ((32, 2), (0xe5, 1)):
                    scan = USER.MapVirtualKeyW(vk, 0) << 16
                    start = time.perf_counter_ns()
                    USER.SendMessageW(ui, 0x100, vk, 1 | scan)
                    timings.append((time.perf_counter_ns() - start) / 1e6)
                    actual = state()
                    USER.SendMessageW(ui, 0x101, vk, 0xc0000001 | scan)
                    assert actual == (expected, 1), ("key down", vk, actual, expected)
                for command, expected in ((14, 2), (14, 1), (46, 2), (47, 1)):
                    start = time.perf_counter_ns()
                    USER.SendMessageW(ui, 0x319, ui, command << 16)
                    timings.append((time.perf_counter_ns() - start) / 1e6)
                    actual = state()
                    assert actual == (expected, 1), ("media button", command, actual, expected)
            time.sleep(.2)
            assert state() == (1, 1), "Unexpected queued playback command"
            print(exe.name, f"{len(timings)} synchronous keyboard/media commands "
                  f"median={statistics.median(timings):.2f} ms max={max(timings):.2f} ms")

        def fullscreen():
            if redux:
                key(13)
            else:
                USER.PostMessageW(frame, 0x111, 830, 0)
            wait_for(lambda: dimensions(ui)[0] > normal[0])
            time.sleep(.4)
            check_display(ui, frame)

        def alt_enter_is_ignored():
            before = dimensions(ui), state()
            scan = USER.MapVirtualKeyW(13, 0) << 16
            # WM_SYSKEYDOWN carries the Alt context bit even when no physical
            # modifier is pressed, so this does not alter desktop input state.
            USER.PostMessageW(ui, 0x104, 13, 1 | scan | (1 << 29))
            USER.PostMessageW(ui, 0x105, 13, 0xe0000001 | scan)
            time.sleep(.4)
            assert (dimensions(ui), state()) == before, "Alt+Enter changed the player"

        def minimize_and_restore(action, minimized_state, restored_state):
            action()
            tray = case == "tray"
            wait_for(lambda: not USER.IsWindowVisible(ui) if tray else USER.IsIconic(ui), 4)
            time.sleep(.4)
            observed = state()
            assert observed == (minimized_state, 1), (case, "minimized", observed)
            if tray:
                notify = USER.RegisterWindowMessageW("MYWM_NOTIFYICON")
                assert notify
                if redux and os.environ.get("MPC_TEST_SECONDARY") == "1":
                    # The isolated tray popup is placed on the player's test
                    # display. Send messages to its windows, not the desktop
                    # pointer or the user's actual notification area.
                    check_display(ui, frame)
                    assert USER.PostMessageW(frame, notify, 128, 0x204)  # WM_RBUTTONDOWN
                    menu = wait_for(lambda: next((h for h, _, title in windows(proc.pid)
                                      if title == "MPC-REDUX tray menu"), None), 5)
                    check_display(menu)
                    time.sleep(.4)
                    assert not USER.IsWindowVisible(ui), "Tray menu restored the player"
                    assert state() == (minimized_state, 1), ("tray menu changed playback", state())
                    scan = USER.MapVirtualKeyW(27, 0) << 16
                    assert USER.PostMessageW(menu, 0x100, 27, 1 | scan)
                    assert USER.PostMessageW(menu, 0x101, 27, 0xc0000001 | scan)
                    wait_for(lambda: not USER.IsWindow(menu) or not USER.IsWindowVisible(menu), 5)
                    time.sleep(.4)
                    assert not USER.IsWindowVisible(ui), "Dismissing tray menu restored the player"
                    assert state() == (minimized_state, 1), ("tray menu dismissal changed playback", state())
                elif redux:
                    print("Tray menu check skipped: set MPC_TEST_SECONDARY=1", flush=True)
                assert USER.PostMessageW(frame, notify, 128, 0x201)
            else:
                USER.PostMessageW(ui, 0x112, 0xf120, 0)  # SC_RESTORE
            wait_for(lambda: USER.IsWindowVisible(ui) and not USER.IsIconic(ui), 5)
            time.sleep(.5)
            check_display(ui, frame)
            observed = state()
            assert observed == (restored_state, 1), (case, "restored", observed)
            assert dimensions(ui) == normal, (case, "restored bounds", dimensions(ui), normal)

        if case in MANUAL:
            fullscreen()
            expanded = dimensions(ui)
            key(0x7b)
            wait_for(lambda: not find("MPC-BE"), 5)
            time.sleep(.6)
            check_display(ui)
            expected = expanded if case == "close-key-stay" else normal
            assert dimensions(ui) == expected, (case, dimensions(ui), expected)
            print(exe.name, case, "manual close", dimensions(ui))
        elif case in FOCUS:
            if case == "switch-paused":
                key(32)
                wait_for(lambda: state() == (1, 1))
            fullscreen()
            expanded = dimensions(ui)
            if case == "options":
                key(ord("O"))
                dialog = wait_for(lambda: next((h for h, c, t in windows(proc.pid)
                                  if h != ui and (("Settings" in t and c == "Zed::Window")
                                                  if redux else (c == "#32770" and "Options" in t))), None), 6)
                check_display(dialog)
                time.sleep(.8)
                observed = dimensions(ui)
                USER.PostMessageW(dialog, 16, 0, 0)
                wait_for(lambda: not USER.IsWindow(dialog))
                assert observed == expanded, (case, observed, expanded)
            else:
                # Give the test thread its own active window, then deliver
                # WM_ACTIVATEAPP only to the player. Leave foreground input
                # with the user, even when another display has focus.
                rect = wintypes.RECT()
                assert USER.GetWindowRect(ui, ctypes.byref(rect))
                USER.CreateWindowExW.restype = wintypes.HWND
                other = USER.CreateWindowExW(0x80, "STATIC", "Focus check", 0x80000000,
                                             rect.left + 32, rect.top + 32, 160, 40, None, None, None, None)
                assert other
                try:
                    check_display(other)
                    USER.ShowWindow(other, 4)  # SW_SHOWNOACTIVATE
                    USER.SetActiveWindow(other)
                    assert USER.GetActiveWindow() == other
                    tid = USER.GetWindowThreadProcessId(other, None)
                    assert tid and USER.PostMessageW(ui, 0x1c, 0, tid)
                    time.sleep(.8)
                    expected = normal if case in ("switch", "switch-paused") else expanded
                    assert dimensions(ui) == expected, (case, dimensions(ui), expected)
                finally:
                    USER.DestroyWindow(other)
            check_display(ui, frame)
            print(exe.name, case, "fullscreen focus behavior passed")
        elif case in FINISH:
            fullscreen()
            if case == "near-end":
                # The UI used to treat a pause within 500 ms of the duration
                # as completion. Allow a poll cycle in that interval first.
                def in_final_interval():
                    current = state(b"state", b"position", b"duration")
                    return current if current and current[1] >= 4600 else None

                before = wait_for(in_final_interval, 8)
                assert before[0] == 2, ("Already at EOF before key down", before)
                key(32)
                wait_for(lambda: state() == (1, 1))
                paused = state(b"state", b"position", b"duration")
                assert paused[0] == 1 and 4500 <= paused[1] < 4990, (before, paused)
                print(exe.name, "paused near end", before, paused)
            elif case == "close-minimize":
                wait_for(lambda: USER.IsIconic(ui), 12)
                USER.PostMessageW(ui, 0x112, 0xf120, 0)
                wait_for(lambda: not USER.IsIconic(ui))
            elif case == "close":
                wait_for(lambda: not find("MPC-BE"), 12)
            else:
                expected = 0 if case == "rewind" else 1
                wait_for(lambda: state() == (expected, 1), 12)
            time.sleep(.6)
            if case in ("stay", "near-end"):
                assert dimensions(ui)[0] > normal[0], "Fullscreen setting was ignored"
            else:
                assert dimensions(ui) == normal, (case, dimensions(ui), normal)
            if case in ("close", "close-minimize") and redux:
                assert any(h == ui and t == "MPC-REDUX" for h, _, t in windows(proc.pid))
            elif case in ("end", "rewind"):
                key(32)
                wait_for(lambda: state() == (2, 1))
            print(exe.name, case, "playback completion passed")
        if case in ("default", "custom", "hover"):
            if redux and case == "default":
                alt_enter_is_ignored()
            fullscreen()
            if redux and case == "default":
                alt_enter_is_ignored()
            if redux:
                key(13, held=True)
                time.sleep(.3)
                assert dimensions(ui)[0] > normal[0], "Held Enter toggled fullscreen twice"
            if case == "hover":
                # Hover the timeline without starting a drag. Showing a time
                # or chapter preview must not take the first Escape.
                width, height = dimensions(ui)
                y = height - round(76 * USER.GetDpiForWindow(ui) / 96)
                for dx in (0, 5, 10):
                    USER.SendMessageW(ui, 0x200, 0, (width // 3 + dx) | (y << 16))
                    time.sleep(.06)
                time.sleep(.2)
            key(27)
            time.sleep(.6)
        if case == "repeat":
            def position():
                current = state(b"position")
                return current[0] if current else -1

            def wait_in(low, high):
                def inside():
                    pos = position()
                    return pos if low <= pos <= high else None
                return wait_for(inside, 6)

            # Set points with the stock [ and ] keys. While running, setting
            # B causes an immediate seek to A, then another at each pass of B.
            start = wait_in(1000, 15000)
            key(0xdb)
            end = wait_in(start + 1800, start + 3000)
            key(0xdd)
            for _ in range(2):
                wait_in(start - 300, start + 800)
                wait_in(start + 1050, end + 300)
            key(32)
            wait_for(lambda: state() == (1, 1))
            print(exe.name, "bracket loop returned twice", start, end, flush=True)

            def click_row(name):
                check_display(ui)
                entries = buttons(ui)
                matches = [b for b in entries if b["name"] == name or b["name"].startswith(name + " · ")]
                assert len(matches) == 1, (name, [b["name"] for b in entries])
                width, height = dimensions(ui)
                row = matches[0]
                for _ in range(14):
                    if math.isfinite(row["y"]) and .10 <= row["y"] <= .90:
                        break
                    point = wintypes.POINT(round((row["x"] if math.isfinite(row["x"]) else .5) * width), height // 2)
                    assert USER.ClientToScreen(ui, ctypes.byref(point))
                    delta = 120 if math.isfinite(row["y"]) and row["y"] < .10 else -120
                    USER.SendMessageW(ui, 0x20a, (delta & 65535) << 16,
                                      (point.x & 65535) | ((point.y & 65535) << 16))
                    time.sleep(.2)
                    row, = [b for b in buttons(ui) if b["name"] == name or b["name"].startswith(name + " · ")]
                else:
                    raise AssertionError(("menu row remained outside viewport", name, row))
                xy = int(row["x"] * width) | (int(row["y"] * height) << 16)
                for msg in (0x200, 0x201, 0x202):
                    USER.PostMessageW(ui, msg, int(msg == 0x201), xy)
                    time.sleep(.08)

            def repeat_menu(short=False):
                if short:
                    USER.SendMessageW(frame, 0x111, 950, 0)
                else:
                    key(0x5d)  # Apps key opens the long player menu
                time.sleep(.4)
                click_row("A–B repeat")
                def repeat_rows():
                    names = [b["name"] for b in buttons(ui)]
                    return names if any(n.startswith(("Clear A · ", "Mark A · ")) for n in names) else None
                return wait_for(repeat_rows, 10)

            if redux:
                names = repeat_menu()
                for point, vk, expected in (("A", "[", start), ("B", "]", end)):
                    matching = [n for n in names if n.startswith(f"Clear {point} · ")]
                    assert len(matching) == 1, (point, names)
                    label, = matching
                    stamp, shortcut = label.split(" · ")[1:]
                    hh, mm, ss = stamp.split(":")
                    marked = (int(hh) * 3600 + int(mm) * 60 + float(ss)) * 1000
                    assert shortcut == vk and abs(marked - expected) < 400, (label, expected)
                click_row("Reset A–B")
                names = repeat_menu(short=True)
                assert "Mark A · [" in names and "Mark B · ]" in names, names
                assert not any(n.startswith("Reset A–B") for n in names)
                click_row("Mark A")
                names = repeat_menu()
                assert any(n.startswith("Clear A · ") for n in names), names
                click_row("Clear A")
            else:
                USER.SendMessageW(frame, 0x111, 1201, 0)
            key(32)
            wait_for(lambda: state() == (2, 1))
            wait_in(end + 700, end + 3000)
            print(exe.name, "reset released the repeat range", flush=True)
        elif case == "hover":
            assert dimensions(ui) == normal and state() == (1, 1), (normal, dimensions(ui), state())
            print(exe.name, "Escape exits fullscreen and pauses while hovering")
        elif case in ("taskbar", "taskbar-off"):
            def thumbnail(button):
                # Send Explorer's THBN_CLICKED to the window that actually
                # owns the taskbar entry. Never move the desktop pointer.
                USER.SendMessageW(ui, 0x111, (0x1800 << 16) | (10370 + button), 0)

            thumbnail(2)
            if case == "taskbar-off":
                thumbnail(1)
                thumbnail(5)
                time.sleep(.45)
                assert state() == (2, 1) and dimensions(ui) == normal
                print(exe.name, "disabled taskbar ignores stale thumbnail clicks")
                key(ord("O"))
                dialog = wait_for(lambda: next((h for h, c, title in windows(proc.pid)
                                               if c == "Zed::Window" and title == "Settings"), None))
                check_display(ui, dialog)
                time.sleep(.6)

                def press(x, y):
                    xy = int(x) | (int(y) << 16)
                    for msg in (0x200, 0x201, 0x202):
                        USER.PostMessageW(dialog, msg, int(msg == 0x201), xy)

                scale = USER.GetDpiForWindow(dialog) / 96
                press(475 * scale, 24 * scale)
                time.sleep(.2)
                label = "Taskbar thumbnail controls"
                for char in label:
                    USER.PostMessageW(dialog, 0x102, ord(char), 1)
                time.sleep(.6)
                for expected in (1, 1, 2):
                    entries = buttons(dialog)
                    row, = [b for b in entries if b["name"] == label]
                    width, height = dimensions(dialog)
                    press(width * row["x"], height * row["y"])
                    time.sleep(.6)
                    thumbnail(2)
                    time.sleep(.25)
                    assert state() == (expected, 1), ("changing toolbar visibility", state(), expected)
                USER.PostMessageW(dialog, 16, 0, 0)
                wait_for(lambda: not USER.IsWindow(dialog))
                # Simulate Explorer announcing a recreated button to this
                # HWND only. Do not restart the user's Explorer process.
                message = USER.RegisterWindowMessageW("TaskbarButtonCreated")
                assert message
                USER.SendMessageW(ui, message, 0, 0)
                time.sleep(.55)
                thumbnail(2)
                wait_for(lambda: state() == (1, 1), 4)
                print(exe.name, "live Settings toggle and taskbar re-registration passed")
            else:
                time.sleep(.25)
                assert state() == (1, 1), ("taskbar pause", state())
                thumbnail(4)
                wait_for(lambda: 24000 <= state(b"position")[0] < 30000, 4)
                thumbnail(3)
                wait_for(lambda: state(b"position")[0] < 5000, 4)
                thumbnail(5)
                wait_for(lambda: dimensions(ui)[0] > normal[0], 4)
                time.sleep(.45)
                check_display(ui, frame)
                thumbnail(5)
                wait_for(lambda: dimensions(ui) == normal, 4)
                time.sleep(.45)
                check_display(ui, frame)
                thumbnail(1)
                wait_for(lambda: state() == (0, 1), 4)
                thumbnail(2)
                wait_for(lambda: state() == (2, 1), 4)
                print(exe.name, "taskbar pause, next, previous, fullscreen, stop and resume passed")
        elif case == "mouse":
            check_mouse(ui, state)
        elif case == "custom":
            assert dimensions(ui)[0] > normal[0] and state() == (2, 1), "Ctrl+Escape lost its reservation"
            if redux:
                key(13)
            else:
                USER.PostMessageW(frame, 0x111, 830, 0)
            wait_for(lambda: dimensions(ui) == normal)
            media(27, oem=True)
            time.sleep(.4)
            assert state() == (2, 1), "Unhandled OEM notification triggered an action"
            media(27)
            wait_for(lambda: state() == (1, 0))
            media(46, oem=True)
            wait_for(lambda: state() == (2, 0))
            key(0xe5)
            wait_for(lambda: state() == (0, 0))
            print(exe.name, "reserved Escape, duplicate media actions, OEM filtering and explicit IME key passed")
        elif case == "default":
            wait_for(lambda: dimensions(ui) == normal and state() == (1, 1))
            fullscreen()
            key(27)
            wait_for(lambda: dimensions(ui) == normal and state() == (1, 1))
            # Stock MPC-BE posts Pause after restoring the window. When
            # already paused, the state predicate can precede that message.
            time.sleep(.5)
            assert state() == (1, 1)
            key(32)
            wait_for(lambda: state() == (2, 1))
            media(14)
            wait_for(lambda: state() == (1, 1))
            if redux:
                immediate_playback()
            print(exe.name, "Escape exits and pauses, paused exit, Space and media toggle passed")
        elif case == "startup-fullscreen":
            if redux:
                key(13)
            else:
                USER.PostMessageW(frame, 0x111, 830, 0)
            wait_for(lambda: dimensions(ui)[0] < normal[0])
            check_display(ui, frame)
            assert state() == (2, 1)
            print(exe.name, "started fullscreen and returned to windowed playback")
        elif case == "startup":
            observed = state(b"position", b"volumelevel")
            assert 17000 <= observed[0] < 23000 and observed[1] == 37, observed
            key(32)
            wait_for(lambda: state() == (1, 1))
            print(exe.name, "startup position and volume", observed, "Space paused")
        elif case not in (*FINISH, *MANUAL, *FOCUS):
            def minimize():
                USER.PostMessageW(ui, 0x112, 0xf020, 0)  # SC_MINIMIZE

            def click_minimize():
                # GPUI's caption buttons use non-client messages and screen
                # coordinates. Leave the physical pointer where it is.
                scale = USER.GetDpiForWindow(ui) / 96
                pt = wintypes.POINT(dimensions(ui)[0] - round(115 * scale), round(24 * scale))
                assert USER.ClientToScreen(ui, ctypes.byref(pt))
                xy = (pt.x & 0xffff) | ((pt.y & 0xffff) << 16)
                for dx in (6, 4, 2, 0):
                    USER.PostMessageW(ui, 0xa0, 8, xy + dx)  # HTMINBUTTON
                    time.sleep(.08)
                USER.PostMessageW(ui, 0xa1, 8, xy)
                USER.PostMessageW(ui, 0xa2, 8, xy)

            minimize_and_restore(minimize, 2 if case == "continue" else 1, 2)
            if redux and case == "minimize":
                minimize_and_restore(click_minimize, 1, 2)
            key(32)
            wait_for(lambda: state() == (1, 1))
            minimize_and_restore(minimize, 1, 1)
            if redux:
                # Stock OnBossKey changes the Windows animation preference.
                # Exercise our replacement without touching that global setting.
                key(32)
                wait_for(lambda: state() == (2, 1))
                fullscreen()
                minimize_and_restore(lambda: key(ord("B")), 1, 1)
            print(exe.name, case, "playing and paused restore checks passed")
        USER.PostMessageW(ui, 16, 0, 0)
        assert proc.wait(15) == 0
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--reference", type=Path, help="Also run against a stock MPC-BE 1.9.3 executable")
    parser.add_argument("--player", type=Path, default=ROOT / "target/player/MPC-REDUX.exe")
    cases = ["default", "idle", "custom", "hover", "mouse", "repeat", "taskbar", "taskbar-off",
             "startup", "startup-fullscreen", "minimize", "continue", "tray",
             *FINISH, *MANUAL, *FOCUS]
    parser.add_argument("--case", choices=[*cases, "idle-double"], action="append")
    args = parser.parse_args()
    if args.case and "idle-double" in args.case and os.environ.get("MPC_TEST_SECONDARY") != "1":
        parser.error("idle-double requires MPC_TEST_SECONDARY=1 and a connected secondary display")
    with tempfile.TemporaryDirectory(prefix="redux-hotkeys-") as temp:
        root = Path(temp)
        clip = root / "hotkeys.mkv"
        subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i",
                        "color=c=black:size=640x360:rate=24:duration=90", "-an", "-c:v", "libx264",
                        "-preset", "ultrafast", str(clip)], check=True)
        short = root / "short.mkv"
        subprocess.run(["ffmpeg", "-v", "error", "-i", str(clip), "-t", "5",
                        "-c", "copy", str(short)], check=True)
        chapters = root / "chapters.mkv"
        if not args.case or "taskbar" in args.case:
            metadata = root / "chapters.txt"
            metadata.write_text(";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=25000\ntitle=One\n"
                                "[CHAPTER]\nTIMEBASE=1/1000\nSTART=25000\nEND=90000\ntitle=Two\n", encoding="ascii")
            subprocess.run(["ffmpeg", "-v", "error", "-i", str(clip), "-i", str(metadata),
                            "-map_chapters", "1", "-c", "copy", str(chapters)], check=True)
        for player, redux in [(args.reference, False), (args.player, True)]:
            if player:
                for index, case in enumerate(args.case or cases):
                    if case == "idle-double":
                        check_idle_double(root / f"test-{redux}-{index}-{case}", player, redux)
                        continue
                    if case == "idle":
                        if redux:
                            check_idle(root / "idle", player)
                        continue
                    # Stock looks up the actual desktop foreground window.
                    # Only Redux accepts the incoming activation thread ID.
                    if not redux and (case.startswith("switch") or case == "taskbar-off"):
                        continue
                    media = chapters if case == "taskbar" else short if case in FINISH else clip
                    check(root / f"test-{redux}-{index}-{case}", player, media, redux, case)


if __name__ == "__main__":
    main()
