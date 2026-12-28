"""Compare paused track-menu keyboard input routes on a secondary display.

Requires Windows, ffmpeg and ffprobe. Set MPC_TEST_SECONDARY=1 for live runs.
The default player is extracted from the SHA-256-verified published portable ZIP;
--player selects an explicit executable copied into a temporary portable profile.
--fixture-only and --verify-player-only do not open windows.
"""
import argparse
import ctypes
import ctypes.wintypes as win
from contextlib import contextmanager, nullcontext
from concurrent.futures import ThreadPoolExecutor
import threading
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import re
import shutil
import socket
import subprocess
import tempfile
import time
import urllib.request
import zipfile

from smoke import ROOT, USER, buttons, check_display, dimensions, display_settings, secondary_display, wait_for, windows

spec = importlib.util.spec_from_file_location('track_fixture', Path(__file__).with_name('check-track-controls.py'))
track_fixture = importlib.util.module_from_spec(spec)
spec.loader.exec_module(track_fixture)
ARCHIVE = ROOT / 'target/releases/v0.1.22/MPC-REDUX-0.1.22-portable.zip'
USER.GetForegroundWindow.restype = win.HWND
USER.GetWindowThreadProcessId.argtypes = [win.HWND, ctypes.POINTER(win.DWORD)]
USER.GetAsyncKeyState.argtypes = [ctypes.c_int]
USER.GetAsyncKeyState.restype = ctypes.c_short
USER.MapVirtualKeyW.argtypes = [win.UINT, win.UINT]
USER.PostMessageW.argtypes = [win.HWND, win.UINT, win.WPARAM, win.LPARAM]
USER.ClientToScreen.argtypes = [win.HWND, ctypes.POINTER(win.POINT)]
USER.WindowFromPoint.argtypes = [win.POINT]
USER.WindowFromPoint.restype = win.HWND
USER.GetCursorPos.argtypes = [ctypes.POINTER(win.POINT)]
USER.GetDpiForWindow.argtypes = [win.HWND]
USER.GetDpiForWindow.restype = win.UINT

def scan_key(vk):
    scan = USER.MapVirtualKeyW(vk, 4)
    if not scan:
        raise SafetyAbort(f'No scan code for key {vk:#x}')
    # Some active layouts return only the legacy keypad scan code even for
    # MAPVK_VK_TO_VSC_EX. Navigation-cluster keys require E0 regardless; without
    # it SendInput generates a keypad key instead of the requested arrow/Home.
    extended = (scan & 0xff00 == 0xe000) or vk in (*range(0x21, 0x29), 0x2d, 0x2e)
    return scan & 255, int(extended)

class SafetyAbort(RuntimeError):
    pass

# INPUT includes the largest union member (MOUSEINPUT), including pointer-sized extra info.
class MOUSEINPUT(ctypes.Structure):
    _fields_ = [('dx', win.LONG), ('dy', win.LONG), ('mouseData', win.DWORD),
                ('dwFlags', win.DWORD), ('time', win.DWORD), ('extra', ctypes.c_size_t)]
class KEYBDINPUT(ctypes.Structure):
    _fields_ = [('vk', win.WORD), ('scan', win.WORD), ('flags', win.DWORD),
                ('time', win.DWORD), ('extra', ctypes.c_size_t)]
class HARDWAREINPUT(ctypes.Structure):
    _fields_ = [('msg', win.DWORD), ('low', win.WORD), ('high', win.WORD)]
class INPUTUNION(ctypes.Union):
    _fields_ = [('mouse', MOUSEINPUT), ('keyboard', KEYBDINPUT), ('hardware', HARDWAREINPUT)]
class INPUT(ctypes.Structure):
    _anonymous_ = ('data',)
    _fields_ = [('type', win.DWORD), ('data', INPUTUNION)]
USER.SendInput.argtypes = [win.UINT, ctypes.POINTER(INPUT), ctypes.c_int]
USER.SendInput.restype = win.UINT

class GUITHREADINFO(ctypes.Structure):
    _fields_ = [('cbSize', win.DWORD), ('flags', win.DWORD), ('hwndActive', win.HWND),
                ('hwndFocus', win.HWND), ('hwndCapture', win.HWND), ('hwndMenuOwner', win.HWND),
                ('hwndMoveSize', win.HWND), ('hwndCaret', win.HWND), ('rcCaret', win.RECT)]

USER.GetGUIThreadInfo.argtypes = [win.DWORD, ctypes.POINTER(GUITHREADINFO)]
USER.GetGUIThreadInfo.restype = win.BOOL

def prepare_player(folder, explicit):
    app = folder / 'app'
    app.mkdir()
    if explicit:
        source = Path(explicit).resolve(strict=True)
        if not source.is_file() or source.suffix.lower() != '.exe':
            raise ValueError('--player must point to an executable file')
        shutil.copy2(source, app / 'MPC-REDUX.exe')
        with (app / 'MPC-REDUX.exe').open('rb') as stream:
            print('Copied player SHA256', hashlib.file_digest(stream, 'sha256').hexdigest(), flush=True)
    else:
        sidecar = ARCHIVE.with_suffix(ARCHIVE.suffix + '.sha256').read_text(encoding='ascii').strip()
        match = re.fullmatch(r'([0-9a-fA-F]{64})\s+\*?(.+)', sidecar)
        if not match or match.group(2) != ARCHIVE.name:
            raise ValueError('Invalid archive checksum sidecar')
        with ARCHIVE.open('rb') as source:
            actual = hashlib.file_digest(source, 'sha256').hexdigest()
        if actual.lower() != match.group(1).lower():
            raise ValueError('Archive SHA-256 mismatch')
        print('Verified published ZIP SHA256', actual, flush=True)
        with zipfile.ZipFile(ARCHIVE) as archive:
            for item in archive.infolist():
                path = (app / item.filename).resolve()
                if not path.is_relative_to(app.resolve()):
                    raise ValueError('Unsafe ZIP path')
            archive.extractall(app)
    exe = app / 'MPC-REDUX.exe'
    if not exe.is_file():
        raise FileNotFoundError(exe)
    return exe

def exercise(root, clip, exe, route, interval_ms, sequence_order, uia_stress=False,
             click_to_activate=False, subtitle_shortcuts=False, shortcuts_only=False):
    with socket.socket() as sock:
        sock.bind(('127.0.0.1', 0))
        port = sock.getsockname()[1]
    exe.with_suffix('.ini').write_text(
        f'; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}'
        'KeepHistory=0\nShowOSD=0\nEnableSubtitles=1\nForcedSubtitles=0\n'
        'WindowModeStartup=2\nSpecifiedWindowSize=1152;864\n'
        f'[WebServer]\nEnableWebServer=1\nPort={port}\nLocalhostOnly=1\n'
        '[Video]\nVideoRenderer=5\n', encoding='utf-16')
    env = dict(os.environ, TEMP=str(root), TMP=str(root), LOCALAPPDATA=str(root))
    proc = subprocess.Popen([str(exe), '/new', str(clip)], cwd=exe.parent, env=env)
    ui = frame = None
    context = {'route': route}
    try:
        def find(cls):
            if proc.poll() is not None:
                raise RuntimeError(f'Player exited: {proc.returncode}')
            return next((h for h, c, title in windows(proc.pid) if c == cls and clip.name in title), None)
        frame = wait_for(lambda: find('MPC-BE'), 25)
        ui = wait_for(lambda: find('Zed::Window'), 25)
        check_display(frame, ui)
        def rows():
            check_display(frame, ui)
            if proc.poll() is not None:
                raise RuntimeError(f'Player exited: {proc.returncode}')
            return buttons(ui)
        @contextmanager
        def stress_snapshot():
            started = threading.Event()
            def capture():
                start = time.time_ns()
                started.set()
                snapshot = rows()
                return start, time.time_ns(), len(snapshot)
            with ThreadPoolExecutor(max_workers=1) as executor:
                future = executor.submit(capture)
                if not started.wait(10):
                    raise TimeoutError('UIA stress worker did not start')
                print(json.dumps({'event': 'uia_stress_started', **context,
                                  'timestamp_ns': time.time_ns()}), flush=True)
                primary = None
                try:
                    yield
                except BaseException as error:
                    primary = error
                    raise
                finally:
                    try:
                        start, end, count = future.result()
                        print(json.dumps({'event': 'uia_stress_finished', **context,
                                          'start_ns': start, 'end_ns': end, 'row_count': count}), flush=True)
                    except Exception as error:
                        print(json.dumps({'event': 'uia_stress_failed', **context,
                                          'error': repr(error), 'timestamp_ns': time.time_ns()}), flush=True)
                        if primary is not None:
                            primary.add_note(f'UIA stress snapshot also failed: {error!r}')
                        else:
                            raise
        def status():
            try:
                with urllib.request.urlopen(f'http://127.0.0.1:{port}/variables.html', timeout=1) as response:
                    match = re.search(rb'<p id="state">(-?\d+)</p>', response.read())
                return int(match[1]) if match else None
            except OSError:
                return None
        def command(value):
            check_display(frame, ui)
            if not USER.PostMessageW(frame, 0x111, value, 0):
                raise OSError('PostMessage WM_COMMAND failed')
        def gui_info():
            check_display(frame, ui)
            owner = win.DWORD()
            thread = USER.GetWindowThreadProcessId(ui, ctypes.byref(owner))
            if not thread or owner.value != proc.pid:
                raise SafetyAbort('UI ownership changed before GUI thread diagnostics')
            info = GUITHREADINFO()
            info.cbSize = ctypes.sizeof(info)
            if not USER.GetGUIThreadInfo(thread, ctypes.byref(info)):
                raise OSError('GetGUIThreadInfo failed')
            return {'timestamp_ns': time.time_ns(), 'pid': proc.pid, 'thread_id': thread,
                    'ui': ui, 'frame': frame, 'foreground': USER.GetForegroundWindow(),
                    'active': info.hwndActive or 0, 'focus': info.hwndFocus or 0,
                    'capture': info.hwndCapture or 0, 'flags': info.flags}
        def safe_foreground():
            check_display(frame, ui)
            owner = win.DWORD()
            USER.GetWindowThreadProcessId(ui, ctypes.byref(owner))
            if owner.value != proc.pid or USER.GetForegroundWindow() != ui:
                foreground = USER.GetForegroundWindow()
                foreground_pid = win.DWORD()
                USER.GetWindowThreadProcessId(foreground, ctypes.byref(foreground_pid))
                cls = ctypes.create_unicode_buffer(128)
                if foreground:
                    USER.GetClassNameW(foreground, cls, len(cls))
                raise SafetyAbort(f'Owned UI lost foreground: hwnd={foreground}, pid={foreground_pid.value}, '
                                  f'class={cls.value!r}, expected_ui={ui}, expected_frame={frame}, '
                                  f'expected_pid={proc.pid}')
            modifiers = (0x10, 0x11, 0x12, 0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0x5B, 0x5C)
            if any(USER.GetAsyncKeyState(vk) & 0x8000 for vk in modifiers):
                raise SafetyAbort('Physical modifier is down; no further input sent')
            info = gui_info()
            if info['focus'] != ui or info['active'] != ui:
                raise SafetyAbort(f'Owned foreground UI lost keyboard focus: {info}')
        def safe_stable():
            modifiers = (0x10, 0x11, 0x12, 0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0x5B, 0x5C)
            if any(USER.GetAsyncKeyState(vk) & 0x8000 for vk in modifiers):
                raise SafetyAbort('Physical modifier is down; no further input sent')
            info = gui_info()
            if info['focus'] != ui or info['active'] != ui:
                raise SafetyAbort(f'Stable posted route lost active UI/focus: {info}')
            return info
        def no_physical_input():
            # Includes left/right modifiers and every Windows mouse button.
            keys = (0x10, 0x11, 0x12, 0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0x5B, 0x5C,
                    0x01, 0x02, 0x04, 0x05, 0x06)
            if any(USER.GetAsyncKeyState(vk) & 0x8000 for vk in keys):
                raise SafetyAbort('Physical modifier or mouse button is down; no click sent')
        def click_activate():
            check_display(frame, ui)
            class LastInput(ctypes.Structure):
                _fields_ = [('size', win.UINT), ('tick', win.DWORD)]
            def idle_input():
                info = LastInput(ctypes.sizeof(LastInput), 0)
                if not USER.GetLastInputInfo(ctypes.byref(info)):
                    raise OSError('GetLastInputInfo failed')
                age = (ctypes.windll.kernel32.GetTickCount() - info.tick) & 0xffffffff
                return age >= 500 and not any(USER.GetAsyncKeyState(vk) & 0x8000
                                              for vk in range(1, 256))
            # Activation is opt-in. Wait briefly for an idle slot rather than
            # interrupting a user's drag, held key, or ongoing pointer motion.
            wait_for(idle_input, 15)
            no_physical_input()
            owner = win.DWORD()
            USER.GetWindowThreadProcessId(ui, ctypes.byref(owner))
            if owner.value != proc.pid or proc.poll() is not None or not USER.IsWindowVisible(ui):
                raise SafetyAbort('Activation target is not the visible owned UI')
            width, height = dimensions(ui)
            dpi = USER.GetDpiForWindow(ui)
            if not dpi or width <= 0 or height <= 0 or status() != 1:
                raise SafetyAbort('Activation requires a sized, paused test player')
            x, y = round(120 * dpi / 96), round(12 * dpi / 96)
            if not (0 <= x < width and 0 <= y < height):
                raise SafetyAbort('Caption point falls outside the client area')
            point = win.POINT(x, y)
            if not USER.ClientToScreen(ui, ctypes.byref(point)):
                raise OSError('ClientToScreen failed')
            if USER.WindowFromPoint(point) != ui:
                raise SafetyAbort('Caption point is occluded or not owned by the test UI')
            initial = win.POINT()
            if not USER.GetCursorPos(ctypes.byref(initial)):
                raise OSError('GetCursorPos failed')
            left, top, screen_width, screen_height = (USER.GetSystemMetrics(i) for i in (76, 77, 78, 79))
            if screen_width < 2 or screen_height < 2:
                raise SafetyAbort('Invalid virtual desktop dimensions')
            def movement(pos):
                if not (left <= pos.x < left + screen_width and top <= pos.y < top + screen_height):
                    raise SafetyAbort('Pointer point falls outside the virtual desktop')
                # Aim inside the pixel's normalized interval, including on
                # negative-coordinate monitors, so restoration is exact.
                ax = min(65535, int((pos.x - left + .5) * 65536 / screen_width))
                ay = min(65535, int((pos.y - top + .5) * 65536 / screen_height))
                return INPUT(type=0, mouse=MOUSEINPUT(ax, ay, 0, 0x0001 | 0x4000 | 0x8000, 0, 0))
            # Recheck immediately before the one atomic move/down/up sequence.
            no_physical_input()
            check_display(frame, ui)
            if USER.WindowFromPoint(point) != ui:
                raise SafetyAbort('Caption point became occluded before activation')
            current = win.POINT()
            if not USER.GetCursorPos(ctypes.byref(current)) or (current.x, current.y) != (initial.x, initial.y):
                raise SafetyAbort('Pointer moved before activation; no click sent')
            owner = win.DWORD()
            USER.GetWindowThreadProcessId(ui, ctypes.byref(owner))
            if owner.value != proc.pid or proc.poll() is not None:
                raise SafetyAbort('Activation target ownership changed')
            entries = (INPUT * 3)(movement(point),
                                  INPUT(type=0, mouse=MOUSEINPUT(0, 0, 0, 0x0002, 0, 0)),
                                  INPUT(type=0, mouse=MOUSEINPUT(0, 0, 0, 0x0004, 0, 0)))
            sent = USER.SendInput(3, entries, ctypes.sizeof(INPUT))
            try:
                if sent != 3:
                    if sent == 2:
                        # Only our left-down was inserted; send its matching up.
                        released = USER.SendInput(1, ctypes.byref(entries[2]), ctypes.sizeof(INPUT))
                        if released != 1:
                            raise SafetyAbort(f'Partial activation: left-button release failed ({released})')
                    raise SafetyAbort(f'Activation SendInput inserted {sent} of 3 events')
                time.sleep(.2)
                if dimensions(ui) != (width, height) or status() != 1:
                    raise SafetyAbort('Activation changed player dimensions or paused state')
                safe_foreground()
            finally:
                current = win.POINT()
                if sent and USER.GetCursorPos(ctypes.byref(current)) and (current.x, current.y) == (point.x, point.y):
                    # Never overwrite a subsequent user pointer movement or press.
                    try:
                        no_physical_input()
                    except SafetyAbort:
                        print('Pointer not restored: physical input is active', flush=True)
                    else:
                        if (initial.x, initial.y) != (point.x, point.y):
                            restore = movement(initial)
                            if USER.SendInput(1, ctypes.byref(restore), ctypes.sizeof(INPUT)) != 1:
                                raise SafetyAbort('Could not restore pointer after activation')
                elif sent:
                    print('Pointer not restored: cursor is not at the caption point',
                          {'actual': [current.x, current.y], 'caption': [point.x, point.y]}, flush=True)
            print(json.dumps({'event': 'titlebar_activation', 'gui': gui_info(),
                              'caption': [point.x, point.y]}), flush=True)
        @contextmanager
        def stable_attachment():
            check_display(frame, ui)
            owner = win.DWORD()
            target = USER.GetWindowThreadProcessId(ui, ctypes.byref(owner))
            if not target or owner.value != proc.pid:
                raise SafetyAbort('UI ownership changed before attachment')
            caller = ctypes.windll.kernel32.GetCurrentThreadId()
            if not USER.AttachThreadInput(caller, target, True):
                raise RuntimeError('AttachThreadInput failed')
            try:
                USER.SetActiveWindow(ui)
                USER.SetFocus(ui)
                print(json.dumps({'event': 'stable_attached', **context, 'gui': safe_stable()}), flush=True)
                yield
            finally:
                try:
                    info = gui_info()
                except Exception as error:
                    info = {'error': repr(error)}
                detached = USER.AttachThreadInput(caller, target, False)
                print(json.dumps({'event': 'stable_detached', **context, 'gui': info,
                                  'detached': bool(detached)}), flush=True)
                if not detached:
                    raise RuntimeError('AttachThreadInput detach failed')
        def key(vk):
            if route == 'foreground':
                safe_foreground()
                scan, extended = scan_key(vk)
                entries = (INPUT * 2)(*(INPUT(type=1, keyboard=KEYBDINPUT(
                    vk=0, scan=scan & 0xff, flags=8 | extended | flags, time=0, extra=0))
                    for flags in (0, 2)))
                sent = USER.SendInput(2, entries, ctypes.sizeof(INPUT))
                if sent != 2:
                    if sent == 1:
                        # Release only the key whose down event was injected.
                        released = USER.SendInput(1, ctypes.byref(entries[1]), ctypes.sizeof(INPUT))
                        raise SafetyAbort(f'SendInput partially inserted; key-up cleanup sent={released}')
                    raise SafetyAbort(f'SendInput failed; sent={sent}')
            elif route == 'posted-stable':
                safe_stable()
                scan, extended = scan_key(vk)
                flags = 1 | (scan << 16) | ((1 << 24) if extended else 0)
                for msg, lp in ((0x100, flags), (0x101, flags | 0xc0000000)):
                    if not USER.PostMessageW(ui, msg, vk, lp):
                        raise RuntimeError('PostMessage key failed')
            else:
                check_display(frame, ui)
                if any(USER.GetAsyncKeyState(vk) & 0x8000 for vk in
                       (0x10, 0x11, 0x12, 0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0x5B, 0x5C)):
                    raise SafetyAbort('Physical modifier is down; no queue state changed')
                caller = ctypes.windll.kernel32.GetCurrentThreadId()
                owner = win.DWORD()
                target = USER.GetWindowThreadProcessId(ui, ctypes.byref(owner))
                if not target or owner.value != proc.pid or proc.poll() is not None:
                    raise SafetyAbort('UI ownership changed before posting')
                if not USER.AttachThreadInput(caller, target, True):
                    raise RuntimeError('AttachThreadInput failed')
                try:
                    USER.SetActiveWindow(ui)
                    USER.SetFocus(ui)
                    if not USER.SetKeyboardState((ctypes.c_ubyte * 256)()):
                        raise RuntimeError('SetKeyboardState failed')
                    scan, extended = scan_key(vk)
                    flags = 1 | (scan << 16) | ((1 << 24) if extended else 0)
                    for msg, lp in ((0x100, flags), (0x101, flags | 0xc0000000)):
                        if not USER.PostMessageW(ui, msg, vk, lp):
                            raise RuntimeError('PostMessage key failed')
                finally:
                    if not USER.AttachThreadInput(caller, target, False):
                        raise RuntimeError('AttachThreadInput detach failed')
            if interval_ms:
                time.sleep(interval_ms / 1000)
        def foreground_chord(vks):
            # One SendInput call contains all downs followed by reversed ups.
            # A partial insertion releases only keys whose down was inserted.
            safe_foreground()
            scans = []
            for vk in vks:
                scans.append(scan_key(vk))
            order = [(i, False) for i in range(len(scans))] + [(i, True) for i in reversed(range(len(scans)))]
            def entry(i, up):
                scan, extended = scans[i]
                return INPUT(type=1, keyboard=KEYBDINPUT(vk=0, scan=scan,
                             flags=8 | extended | (2 if up else 0), time=0, extra=0))
            entries = (INPUT * len(order))(*(entry(i, up) for i, up in order))
            sent = USER.SendInput(len(entries), entries, ctypes.sizeof(INPUT))
            if sent != len(entries):
                pressed = []
                for i, up in order[:sent]:
                    if up:
                        pressed.remove(i)
                    else:
                        pressed.append(i)
                cleanup = (INPUT * len(pressed))(*(entry(i, True) for i in reversed(pressed)))
                released = USER.SendInput(len(cleanup), cleanup, ctypes.sizeof(INPUT)) if pressed else 0
                raise SafetyAbort(f'Partial chord inserted {sent}/{len(entries)}; cleanup released {released}/{len(pressed)}')
            if interval_ms:
                time.sleep(interval_ms / 1000)
        wait_for(lambda: status() == 2, 25)
        command(888)
        wait_for(lambda: status() == 1, 10)
        if route == 'foreground':
            check_display(frame, ui)
            owner = win.DWORD()
            USER.GetWindowThreadProcessId(ui, ctypes.byref(owner))
            if owner.value != proc.pid:
                raise SafetyAbort('UI ownership changed')
            if click_to_activate:
                click_activate()
            else:
                # Preserve the original activation behavior unless opted in.
                with stable_attachment():
                    USER.SetForegroundWindow(ui)
                safe_foreground()
        sequences = [((0x23, 0x28), 0), ((0x23, 0x28, 0x28), 1),
                     ((0x24, 0x28), 1), ((0x24, 0x26, 0x28), 0)]
        if sequence_order == 'full':
            sequences = [sequences[i] for i in (3, 0, 2, 1)]
        subtitle_tokens = ('Caption Alpha', 'Caption Beta', 'Caption Gamma') if subtitle_shortcuts else ('Caption Alpha', 'Caption Beta')
        for open_cmd, marker, tokens in ((1000, 'Audio controls', ('Audio Alpha', 'Audio Beta')),
                                          (1001, 'Subtitle controls', subtitle_tokens)):
            if shortcuts_only and open_cmd != 1001:
                continue
            command(open_cmd)
            wait_for(lambda: any(r['name'] == marker for r in rows()), 15)
            all_rows = rows()
            tracks = [r['name'] for r in all_rows if any(t in r['name'] for t in tokens)]
            assert len(tracks) == len(tokens) and len(set(tracks)) == len(tokens), all_rows
            choices = tracks if open_cmd == 1000 else ['Off', *tracks]
            names = [r['name'] for r in all_rows]
            assert all(name in names for name in choices) and [n for n in names if n in choices] == choices, all_rows
            assert names.index(choices[-1]) < names.index(marker), all_rows
            size = dimensions(ui)
            def selected():
                current = rows()
                found = [r['name'] for r in current if r['name'] in choices and r['selected'] is True]
                return found[0] if len(found) == 1 else None
            for sequence, index in (() if shortcuts_only else sequences):
                target = choices[index]
                context.update(menu=marker, sequence=[hex(v) for v in sequence], target=target)
                active = wait_for(selected, 10)
                if active == target:
                    prepare_command = 952 if open_cmd == 1000 else 956
                    command(prepare_command)
                    active = wait_for(lambda: (v if (v := selected()) and v != target else None), 10)
                    print(json.dumps({'event': 'prepared', **context, 'command': prepare_command,
                                      'previous': active, 'timestamp_ns': time.time_ns()}), flush=True)
                print(json.dumps({'event': 'sequence_start', **context, 'gui': gui_info(),
                                  'uia_stress': uia_stress}), flush=True)
                with stress_snapshot() if uia_stress else nullcontext():
                    if uia_stress:
                        print(json.dumps({'event': 'sequence_input_start', **context,
                                          'timestamp_ns': time.time_ns()}), flush=True)
                    if route == 'posted-stable':
                        context['phase'] = 'stable navigation and enter'
                        with stable_attachment():
                            for vk in (*sequence, 0x0d):
                                key(vk)
                    else:
                        for vk in sequence:
                            key(vk)
                        before = rows()
                        assert any(r['name'] == marker for r in before), 'Chooser dismissed during navigation'
                        context['phase'] = 'enter and wait for dismissal'
                        key(0x0d)
                    if uia_stress:
                        print(json.dumps({'event': 'sequence_input_finished', **context,
                                          'timestamp_ns': time.time_ns()}), flush=True)
                context['phase'] = 'enter and wait for dismissal'
                wait_for(lambda: not any(r['name'] == marker for r in rows()), 10)
                assert dimensions(ui) == size, 'Enter changed player size'
                context['phase'] = 'reopen chooser'
                command(open_cmd)
                wait_for(lambda: any(r['name'] == marker for r in rows()), 10)
                context['phase'] = 'read selected track'
                wait_for(lambda: selected() == target, 10)
                after = rows()
                assert next(r for r in after if r['name'] == active)['selected'] is False, after
                assert status() == 1, 'Player is no longer paused'
                print(json.dumps({'result': 'PASS', **context, 'previous': active}, ensure_ascii=False), flush=True)
                context.pop('phase')
            if open_cmd == 1001 and subtitle_shortcuts:
                context.update(menu=marker, phase='physical subtitle shortcut checks')
                def shortcut_readback(expected):
                    def check():
                        current = rows()
                        if not any(r['name'] == marker for r in current):
                            raise AssertionError('Subtitle chooser closed during shortcut checks')
                        selected_names = [r['name'] for r in current if r['name'] in choices and r['selected'] is True]
                        return current if selected_names == [expected] else None
                    wait_for(check, 10)
                    assert dimensions(ui) == size, 'Subtitle shortcut changed player size'
                    assert status() == 1, 'Subtitle shortcut changed paused state'
                active = wait_for(selected, 10)
                if active == 'Off':
                    command(956)
                    active = wait_for(lambda: (v if (v := selected()) and v != 'Off' else None), 10)
                assert active in tracks, (active, tracks)
                other = tracks[(tracks.index(active) + 1) % len(tracks)]
                foreground_chord([ord('S')])
                shortcut_readback(other)
                foreground_chord([0xA0, ord('S')])  # Physical left Shift + S.
                shortcut_readback(active)
                command(956)
                shortcut_readback('Off')
                for chord in ([ord('S')], [0xA0, ord('S')]):
                    foreground_chord(chord)
                    # The expected selection was already Off before input;
                    # wait for the native command and check more than once.
                    time.sleep(.5)
                    shortcut_readback('Off')
                    time.sleep(.3)
                    shortcut_readback('Off')
                command(956)
                shortcut_readback(active)
                print(json.dumps({'result': 'PASS', **context, 'selected': active,
                                  'forward': other, 'off_invariant': True}, ensure_ascii=False), flush=True)
                context.pop('phase')
            if route == 'posted-stable':
                with stable_attachment():
                    key(0x1b)
            else:
                key(0x1b)
            wait_for(lambda: not any(r['name'] == marker for r in rows()), 10)
    except Exception as exc:
        try:
            observed = buttons(ui) if ui and USER.IsWindow(ui) else []
        except Exception as snapshot_error:
            observed = [f'UIA snapshot unavailable: {snapshot_error}']
        try:
            gui = gui_info() if ui and frame and USER.IsWindow(ui) else None
        except Exception as gui_error:
            gui = {'error': repr(gui_error)}
        report = {'result': 'FAIL', **context, 'error': repr(exc), 'rows': observed,
                  'windows': windows(proc.pid), 'foreground': USER.GetForegroundWindow(), 'gui': gui}
        with tempfile.NamedTemporaryFile(mode='w', encoding='utf-8', prefix='redux-menu-failure-',
                                         suffix='.json', delete=False) as output:
            json.dump(report, output, ensure_ascii=False, indent=2)
        print(json.dumps(report, ensure_ascii=False), flush=True)
        print('Failure snapshot saved:', output.name, flush=True)
        raise
    finally:
        if proc.poll() is None:
            if ui:
                USER.PostMessageW(ui, 0x10, 0, 0)
            elif frame:
                USER.PostMessageW(frame, 0x10, 0, 0)
            try:
                proc.wait(15)
            except subprocess.TimeoutExpired:
                proc.terminate()
                proc.wait(10)

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--player', help='Explicit player executable; default is verified published ZIP')
    parser.add_argument('--fixture-only', action='store_true')
    parser.add_argument('--verify-player-only', action='store_true')
    parser.add_argument('--repeats', type=int, choices=range(1, 6), default=1)
    parser.add_argument('--route', choices=('foreground', 'posted', 'posted-stable', 'both'), default='both')
    parser.add_argument('--interval-ms', type=int, default=200,
                        help='Delay after each key pair (default: 200 ms, matching existing driver)')
    parser.add_argument('--sequence-order', choices=('short', 'full'), default='short',
                        help='Use full-driver order to exercise its subtitle toggle before End/Down/Down')
    parser.add_argument('--uia-stress', action='store_true', help='Overlap a read-only UIA snapshot with each key sequence')
    parser.add_argument('--click-to-activate', action='store_true',
                        help='Foreground route: activate once with a guarded physical titlebar click')
    parser.add_argument('--subtitle-shortcuts', action='store_true',
                        help='Foreground route: check physical S and Shift+S, including while Off')
    parser.add_argument('--only-subtitle-shortcuts', action='store_true',
                        help='Run the separate S/Shift+S check without the navigation matrix')
    args = parser.parse_args()
    args.subtitle_shortcuts = args.subtitle_shortcuts or args.only_subtitle_shortcuts
    if not 0 <= args.interval_ms <= 1000:
        parser.error('--interval-ms must be between 0 and 1000')
    if args.fixture_only and args.verify_player_only:
        parser.error('Choose only one non-UI mode')
    if (args.click_to_activate or args.subtitle_shortcuts) and args.route != 'foreground':
        parser.error('--click-to-activate and --subtitle-shortcuts require --route foreground')
    if not (args.fixture_only or args.verify_player_only):
        if os.environ.get('MPC_TEST_SECONDARY') != '1' or not secondary_display():
            parser.error('MPC_TEST_SECONDARY=1 and a secondary display are required')
    with tempfile.TemporaryDirectory(prefix='redux-menu-input-') as temp:
        root = Path(temp)
        if args.verify_player_only:
            prepare_player(root, args.player)
            return
        clip, *_ = track_fixture.fixture(root)
        if args.subtitle_shortcuts:
            # Three distinct streams are necessary: with two, forward and
            # reverse both select the same other track and cannot prove direction.
            expanded = root / 'track-shortcuts.mkv'
            subprocess.run(['ffmpeg', '-y', '-loglevel', 'error', '-i', str(clip),
                            '-map', '0', '-map', '0:s:1', '-c', 'copy',
                            '-metadata:s:s:2', 'title=Caption Gamma', str(expanded)], check=True)
            streams = json.loads(subprocess.check_output(
                ['ffprobe', '-v', 'error', '-select_streams', 's', '-show_entries',
                 'stream_tags=title', '-of', 'json', str(expanded)], encoding='utf-8'))['streams']
            assert [s.get('tags', {}).get('title') for s in streams] == ['Caption Alpha', 'Caption Beta', 'Caption Gamma'], streams
            clip = expanded
        if args.fixture_only:
            print('Silent titled track fixture verified')
            return
        failures = []
        for repeat in range(args.repeats):
            for route in (('foreground', 'posted') if args.route == 'both' else (args.route,)):
                folder = root / f'{repeat}-{route}'
                folder.mkdir()
                exe = prepare_player(folder, args.player)
                try:
                    exercise(folder, clip, exe, route, args.interval_ms, args.sequence_order, args.uia_stress,
                             args.click_to_activate, args.subtitle_shortcuts, args.only_subtitle_shortcuts)
                except SafetyAbort:
                    raise
                except Exception as exc:
                    failures.append((repeat, route, repr(exc)))
        if failures:
            raise SystemExit(f'Input comparison failures: {failures}')

if __name__ == '__main__':
    main()
