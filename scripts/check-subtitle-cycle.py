"""Focused live subtitle cycle acceptance, using an isolated Windows player.

Run: $env:MPC_TEST_SECONDARY='1'; python scripts/check-subtitle-cycle.py
Use --fixture-only to generate and probe the clip without opening a player.
Only messages to the copied player's windows are sent; no desktop input is used.
"""
import argparse
import ctypes
import ctypes.wintypes as win
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

from smoke import (ROOT, USER, buttons, check_display, dimensions, display_settings,
                   secondary_display, wait_for, windows)

USER.GetDlgCtrlID.argtypes = [win.HWND]
USER.GetDlgCtrlID.restype = ctypes.c_int
USER.SendMessageW.argtypes = [win.HWND, win.UINT, win.WPARAM, win.LPARAM]
USER.GetWindow.restype = win.HWND


def fixture(root):
    embedded = [root / f'embedded-{name}.srt' for name in ('alpha', 'beta')]
    external_dir = root / 'attached'
    external_dir.mkdir()
    sidecars = [external_dir / f'outside-{name}.srt' for name in ('gamma', 'delta')]
    for path in embedded + sidecars:
        path.write_text(f'1\n00:00:00,000 --> 00:02:50,000\n{path.stem}\n', encoding='utf-8')
    clip = root / 'subtitle-cycle.mkv'
    subprocess.run(['ffmpeg', '-y', '-v', 'error', '-f', 'lavfi', '-i',
                    'color=c=0x203040:size=960x540:rate=24:duration=180',
                    '-i', str(embedded[0]), '-i', str(embedded[1]),
                    '-map', '0:v', '-map', '1:s', '-map', '2:s',
                    '-c:v', 'libx264', '-preset', 'ultrafast', '-c:s', 'srt',
                    '-metadata:s:s:0', 'title=Caption Alpha',
                    '-metadata:s:s:1', 'title=Caption Beta', str(clip)], check=True)
    streams = json.loads(subprocess.check_output(
        ['ffprobe', '-v', 'error', '-show_entries', 'stream=codec_type,codec_name:stream_tags=title',
         '-of', 'json', str(clip)], encoding='utf-8'))['streams']
    assert [s['codec_type'] for s in streams] == ['video', 'subtitle', 'subtitle'], streams
    assert [s['codec_name'] for s in streams[1:]] == ['subrip', 'subrip'], streams
    assert [s['tags']['title'] for s in streams[1:]] == ['Caption Alpha', 'Caption Beta'], streams
    assert len({p.read_bytes() for p in embedded + sidecars}) == 4
    return clip, sidecars


def exercise(root, clip, sidecars):
    app = root / 'app'
    app.mkdir()
    exe = app / 'MPC-REDUX.exe'
    shutil.copy2(ROOT / 'target/player/MPC-REDUX.exe', exe)
    exe.with_suffix('.ini').write_text(
        '; MPC-BE\n[Audio]\nMute=1\n[Settings]\n' + display_settings() +
        'KeepHistory=0\nShowOSD=0\nEnableSubtitles=1\nForcedSubtitles=0\n'
        'WindowModeStartup=2\nSpecifiedWindowSize=1152;864\n[Video]\nVideoRenderer=5\n',
        encoding='utf-16')
    env = dict(os.environ, TEMP=str(root), TMP=str(root), LOCALAPPDATA=str(root))
    proc = subprocess.Popen([str(exe), '/new', str(clip)], cwd=app, env=env)
    try:
        def find(cls):
            assert proc.poll() is None, f'Player exited: {proc.returncode}'
            return next((h for h, c, title in windows(proc.pid) if c == cls and clip.name in title), None)

        frame = wait_for(lambda: find('MPC-BE'), 25)
        ui = wait_for(lambda: find('Zed::Window'), 25)
        check_display(frame, ui)

        def rows():
            assert proc.poll() is None, f'Player exited: {proc.returncode}'
            return buttons(ui)

        def command(value):
            check_display(frame, ui)
            assert USER.PostMessageW(frame, 0x111, value, 0)

        def key(code):
            check_display(frame, ui)
            assert USER.PostMessageW(ui, 0x100, code, 1)
            assert USER.PostMessageW(ui, 0x101, code, 0xc0000001)

        def marker():
            return next((r for r in rows() if r['name'] == 'Subtitle controls'), None)

        def track_rows():
            return [r for r in rows() if r.get('kind') == 'ControlType.RadioButton']

        def fill_picker(path):
            dialog = wait_for(lambda: next((h for h, cls, title in windows(proc.pid)
                                           if cls == '#32770' and title == 'Load subtitles'), None))
            check_display(dialog)
            assert USER.GetWindow(dialog, 4) == ui, 'Unexpected subtitle picker owner'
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
                edits = [h for h, cls, ident in controls if cls == 'Edit' and ident in (1001, 1148)
                         and USER.IsWindowVisible(h)]
                confirms = [h for h, cls, ident in controls if cls == 'Button' and ident == 1
                            and USER.IsWindowVisible(h)]
                return (edits[0], confirms[0]) if len(edits) == len(confirms) == 1 else None

            edit, confirm = wait_for(ready)
            USER.SendMessageW(edit, 0x00B1, 0, -1)
            for char in str(path):
                assert USER.PostMessageW(edit, 0x102, ord(char), 1)
            assert USER.PostMessageW(confirm, 0x00F5, 0, 0)
            wait_for(lambda: not USER.IsWindow(dialog))

        time.sleep(1.5)
        command(1001)
        wait_for(marker, 15)
        initial = track_rows()
        initial_names = [r['name'] for r in initial]
        embedded = [name for name in initial_names if 'Caption Alpha' in name or 'Caption Beta' in name]
        assert len(embedded) == 2 and len(set(embedded)) == 2, initial
        assert initial_names.count('Off') == 1, initial
        assert len(initial_names) == 3, initial

        attached = []
        for path in sidecars:
            before = [r['name'] for r in track_rows()]
            command(809)
            fill_picker(path)
            def added():
                current = track_rows()
                names = [r['name'] for r in current]
                extra = [r for r in current if r['name'] not in before]
                return extra[0]['name'] if (len(current) == len(before) + 1 and len(extra) == 1
                                             and extra[0]['selected'] is True
                                             and all(name in names for name in before)) else None
            attached.append(wait_for(added, 20))

        original = [r['name'] for r in track_rows()]
        choices = [name for name in original if name != 'Off']
        assert len(original) == 5 and len(choices) == len(set(choices)) == 4, original
        assert set(choices) == set(embedded + attached), (choices, embedded, attached)

        def readback(target):
            def matches():
                current = track_rows()
                return (current if [r['name'] for r in current] == original
                        and [r['name'] for r in current if r['selected']] == [target] else None)
            try:
                return wait_for(matches, 15)
            except TimeoutError as exc:
                raise AssertionError(f'Expected {target!r}, rows: {rows()!r}') from exc

        index = choices.index(attached[-1])
        readback(choices[index])
        for direction, cmd in ((1, 954), (-1, 955)):
            for _ in choices:
                index = (index + direction) % len(choices)
                command(cmd)
                readback(choices[index])

        index = (index + 1) % len(choices)
        key(ord('S'))
        readback(choices[index])
        command(956)
        readback('Off')
        for cmd in (954, 955):
            command(cmd)
            time.sleep(.4)
            readback('Off')
        key(ord('S'))
        time.sleep(.4)
        readback('Off')
        command(956)
        readback(choices[index])
        key(0x1b)
        wait_for(lambda: marker() is None)
        command(1001)
        wait_for(marker, 15)
        readback(choices[index])
        USER.PostMessageW(ui, 16, 0, 0)
        assert proc.wait(15) == 0
        print('PASS: four native choices, both command directions and wrap, posted S, Off, restore and reopen', flush=True)
        print('Physical Shift+S was not tested.', flush=True)
    finally:
        if proc.poll() is None:
            if (window := locals().get('ui')):
                USER.PostMessageW(window, 16, 0, 0)
            try:
                proc.wait(10)
            except subprocess.TimeoutExpired:
                proc.terminate()
                proc.wait(15)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--fixture-only', action='store_true', help='Generate and probe media without launching the player')
    args = parser.parse_args()
    if not args.fixture_only:
        if os.environ.get('MPC_TEST_SECONDARY') != '1':
            parser.error('MPC_TEST_SECONDARY=1 and a secondary display are required')
        secondary_display()
    with tempfile.TemporaryDirectory(prefix='redux-subtitle-cycle-') as temp:
        root = Path(temp)
        clip, sidecars = fixture(root)
        if args.fixture_only:
            print('PASS: video with two titled embedded SRT streams and two distinct external SRT files')
        else:
            exercise(root, clip, sidecars)


if __name__ == '__main__':
    main()
