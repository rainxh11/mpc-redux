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

def exercise(root, clip, exe, route, interval_ms, sequence_order, uia_stress=False):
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
                scan = USER.MapVirtualKeyW(vk, 4)
                if not scan:
                    raise SafetyAbort(f'No scan code for key {vk:#x}')
                extended = 1 if scan & 0xff00 == 0xe000 else 0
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
                scan = USER.MapVirtualKeyW(vk, 4)
                flags = 1 | ((scan & 255) << 16) | ((1 << 24) if scan & 0xff00 else 0)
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
                    scan = USER.MapVirtualKeyW(vk, 4)
                    flags = 1 | ((scan & 255) << 16) | ((1 << 24) if scan & 0xff00 else 0)
                    for msg, lp in ((0x100, flags), (0x101, flags | 0xc0000000)):
                        if not USER.PostMessageW(ui, msg, vk, lp):
                            raise RuntimeError('PostMessage key failed')
                finally:
                    if not USER.AttachThreadInput(caller, target, False):
                        raise RuntimeError('AttachThreadInput detach failed')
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
            # Establish this test window's keyboard focus once. Foreground
            # activation alone can leave focus on a different owned window.
            # Never attach to another application's input queue or reacquire
            # foreground during a key sequence.
            with stable_attachment():
                USER.SetForegroundWindow(ui)
            safe_foreground()
        sequences = [((0x23, 0x28), 0), ((0x23, 0x28, 0x28), 1),
                     ((0x24, 0x28), 1), ((0x24, 0x26, 0x28), 0)]
        if sequence_order == 'full':
            sequences = [sequences[i] for i in (3, 0, 2, 1)]
        for open_cmd, marker, tokens in ((1000, 'Audio controls', ('Audio Alpha', 'Audio Beta')),
                                          (1001, 'Subtitle controls', ('Caption Alpha', 'Caption Beta'))):
            command(open_cmd)
            wait_for(lambda: any(r['name'] == marker for r in rows()), 15)
            all_rows = rows()
            tracks = [r['name'] for r in all_rows if any(t in r['name'] for t in tokens)]
            assert len(tracks) == 2 and len(set(tracks)) == 2, all_rows
            choices = tracks if open_cmd == 1000 else ['Off', *tracks]
            names = [r['name'] for r in all_rows]
            assert all(name in names for name in choices) and [n for n in names if n in choices] == choices, all_rows
            assert names.index(choices[-1]) < names.index(marker), all_rows
            size = dimensions(ui)
            for sequence, index in sequences:
                target = choices[index]
                context.update(menu=marker, sequence=[hex(v) for v in sequence], target=target)
                def selected():
                    current = rows()
                    found = [r['name'] for r in current if r['name'] in choices and r['selected'] is True]
                    return found[0] if len(found) == 1 else None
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
    args = parser.parse_args()
    if not 0 <= args.interval_ms <= 1000:
        parser.error('--interval-ms must be between 0 and 1000')
    if args.fixture_only and args.verify_player_only:
        parser.error('Choose only one non-UI mode')
    if not (args.fixture_only or args.verify_player_only):
        if os.environ.get('MPC_TEST_SECONDARY') != '1' or not secondary_display():
            parser.error('MPC_TEST_SECONDARY=1 and a secondary display are required')
    with tempfile.TemporaryDirectory(prefix='redux-menu-input-') as temp:
        root = Path(temp)
        if args.verify_player_only:
            prepare_player(root, args.player)
            return
        clip, *_ = track_fixture.fixture(root)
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
                    exercise(folder, clip, exe, route, args.interval_ms, args.sequence_order, args.uia_stress)
                except SafetyAbort:
                    raise
                except Exception as exc:
                    failures.append((repeat, route, repr(exc)))
        if failures:
            raise SystemExit(f'Input comparison failures: {failures}')

if __name__ == '__main__':
    main()
