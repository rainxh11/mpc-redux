"""Roundtrip authored subtitles through the linked player's GPUI export.

Requires Windows, ffmpeg, an already-built player, and MPC_TEST_SECONDARY=1.
Only messages to this test process's windows are sent. Temporary profiles,
media and exports are removed after the run. --fixtures-only is headless.
"""
import argparse
import codecs
import ctypes
import ctypes.wintypes as win
from decimal import Decimal
from hashlib import sha256
import html
import math
import os
from pathlib import Path
import re
import shutil
import socket
import struct
import subprocess
import tempfile
import time
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
FIXTURES = ROOT / 'tests/subtitle-roundtrip'
TIMES = [(1230, 4560), (5000, 6700)]
ASS_TEXT = ['A quiet test line\nSecond line', 'Café arrives at noon.']
LEGACY_TEXT = ['Café et déjà.\nUne ligne originale.', 'À bientôt, Zoë.']


def read_encoded(path, encoding):
    data = path.read_bytes()
    if encoding == 'utf-16-le':
        assert data.startswith(codecs.BOM_UTF16_LE), (path, 'missing UTF-16LE BOM')
        return data[2:].decode('utf-16-le')
    if encoding == 'utf-16-be':
        assert data.startswith(codecs.BOM_UTF16_BE), (path, 'missing UTF-16BE BOM')
        return data[2:].decode('utf-16-be')
    return data.decode('utf-8-sig' if encoding == 'utf-8' else encoding)


def milliseconds(value):
    match = re.fullmatch(r'(\d+):(\d{2}):(\d{2})[.,](\d{2,3})', value.strip())
    assert match, value
    h, m, s, frac = match.groups()
    return (int(h) * 3600 + int(m) * 60 + int(s)) * 1000 + int(frac.ljust(3, '0'))


def plain(value):
    value = re.sub(r'\{[^}]*\}', '', value)
    value = re.sub(r'</?[^>]+>', '', value)
    return html.unescape(value.replace('\\N', '\n').replace('\\n', '\n')).strip()


def parse_srt(text):
    text = text.replace('\r\n', '\n').replace('\r', '\n').strip('\ufeff\n ')
    result = []
    for block in re.split(r'\n\s*\n', text):
        lines = block.split('\n')
        assert len(lines) >= 3 and lines[0].strip().isdigit(), block
        fields = lines[1].split(' --> ')
        assert len(fields) == 2, block
        result.append((milliseconds(fields[0]), milliseconds(fields[1]), plain('\n'.join(lines[2:]))))
    return result


def parse_ass(text):
    section = ''
    formats = {}
    info, styles, events = {}, {}, []
    for raw in text.replace('\r', '').split('\n'):
        line = raw.strip()
        if line.startswith('[') and line.endswith(']'):
            section = line.lower()
        elif ':' in line and not line.startswith(';'):
            key, value = line.split(':', 1)
            key, value = key.strip().lower(), value.strip()
            if section == '[script info]':
                info[key] = value
            elif section in ('[v4+ styles]', '[events]'):
                if key == 'format':
                    formats[section] = [x.strip().lower() for x in value.split(',')]
                elif key in ('style', 'dialogue'):
                    fields = formats[section]
                    parts = value.split(',', len(fields) - 1)
                    assert len(parts) == len(fields), line
                    item = dict(zip(fields, (part.strip() for part in parts)))
                    if key == 'style':
                        styles[item['name'].lower()] = item
                    else:
                        events.append(item)
    return info, styles, events


def cue_values(kind, text):
    if kind == 'srt':
        return parse_srt(text)
    _, _, events = parse_ass(text)
    return [(milliseconds(e['start']), milliseconds(e['end']), plain(e['text'])) for e in events]


def validate_cues(kind, text, expected):
    actual = cue_values(kind, text)
    assert len(actual) == 2, actual
    assert [(a, b) for a, b, _ in actual] == TIMES, actual
    assert [value for _, _, value in actual] == expected, actual


def validate_styled_ass(text):
    info, styles, events = parse_ass(text)
    assert info.get('playresx') == '1280' and info.get('playresy') == '720', info
    assert info.get('collisions', '').lower() == 'reverse', info
    assert info.get('scaledborderandshadow', '').lower() in ('yes', '1'), info
    assert {'default', 'accent'} <= styles.keys(), styles.keys()
    for name, size, color, bold, italic, align, outline, shadow in [
        ('default', 32, 0x0038220C, -1, 0, 2, 2, 1),
        ('accent', 28, 0x0000CCFF, 0, -1, 8, 3, 2),
    ]:
        style = styles[name]
        assert style['fontname'].lower() == 'tahoma', style
        assert Decimal(style['fontsize']) == size, style
        assert int(style['primarycolour'].replace('&H', '').replace('&h', '').rstrip('&'), 16) == color, style
        for field, value in [('bold', bold), ('italic', italic), ('alignment', align),
                             ('outline', outline), ('shadow', shadow)]:
            assert float(style[field]) == value, (field, style)
    assert len(events) == 2
    assert events[0]['style'].lower() == 'accent' and int(events[0]['layer']) == 2, events[0]
    assert events[0].get('name', events[0].get('actor')) == 'Guide', events[0]
    assert [int(events[0][x]) for x in ('marginl', 'marginr', 'marginv')] == [10, 20, 30], events[0]
    assert events[1]['style'].lower() == 'default', events[1]
    # Compare every authored field, not the writer's numeric formatting or
    # capitalization. The fixture uses integral font sizes, since this native
    # ASS writer intentionally writes font size as an integer.
    _, authored, authored_events = parse_ass(read_encoded(FIXTURES / 'styled.ass', 'utf-8'))
    numeric = ('fontsize', 'bold', 'italic', 'underline', 'strikeout', 'scalex', 'scaley',
               'spacing', 'angle', 'borderstyle', 'outline', 'shadow', 'alignment',
               'marginl', 'marginr', 'marginv', 'encoding')
    colors = ('primarycolour', 'secondarycolour', 'outlinecolour', 'backcolour')
    def color(value):
        return int(value.lower().removeprefix('&h').rstrip('&'), 16)
    for name, expected in authored.items():
        actual = styles[name]
        assert actual['fontname'].casefold() == expected['fontname'].casefold(), (name, 'fontname', actual)
        for field in numeric:
            assert Decimal(actual[field]) == Decimal(expected[field]), (name, field, actual[field], expected[field])
        for field in colors:
            assert color(actual[field]) == color(expected[field]), (name, field, actual[field], expected[field])
    for actual, expected in zip(events, authored_events):
        assert actual['style'].casefold() == expected['style'].casefold(), (actual, expected)
        for field in ('layer', 'marginl', 'marginr', 'marginv'):
            assert int(actual[field]) == int(expected[field]), (field, actual, expected)
        assert actual.get('name', actual.get('actor')) == expected.get('name', expected.get('actor')), (actual, expected)
        assert actual['effect'] == expected['effect'], (actual, expected)
        assert milliseconds(actual['start']) == milliseconds(expected['start'])
        assert milliseconds(actual['end']) == milliseconds(expected['end'])
        assert plain(actual['text']) == plain(expected['text'])


def validate_fixtures():
    ass = read_encoded(FIXTURES / 'styled.ass', 'utf-8')
    legacy_path = FIXTURES / 'legacy-cp1252.srt'
    legacy = read_encoded(legacy_path, 'cp1252')
    assert b'\xe9' in legacy_path.read_bytes() and not legacy_path.read_bytes().startswith(codecs.BOM_UTF8)
    validate_cues('ass', ass, ASS_TEXT)
    validate_styled_ass(ass)
    validate_cues('srt', legacy, LEGACY_TEXT)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--fixtures-only', action='store_true', help='Validate authored fixtures without opening a player')
    parser.add_argument('--player', type=Path, default=ROOT / 'target/player/MPC-REDUX.exe')
    args = parser.parse_args()
    validate_fixtures()
    if args.fixtures_only:
        print('Authored ASS and CP1252 fixtures validated')
        return
    if os.environ.get('MPC_TEST_SECONDARY') != '1':
        raise SystemExit('MPC_TEST_SECONDARY=1 and a connected secondary display are required')
    from smoke import USER, buttons, check_display, dimensions, display_settings, secondary_display, wait_for, windows
    secondary_display()
    player = args.player.resolve(strict=True)
    if not player.is_file() or player.suffix.lower() != '.exe':
        raise ValueError('--player must point to the linked Windows player executable')
    USER.GetDlgCtrlID.argtypes = [win.HWND]
    USER.GetDlgCtrlID.restype = ctypes.c_int
    USER.SendMessageW.argtypes = [win.HWND, win.UINT, win.WPARAM, win.LPARAM]

    def children(hwnd):
        result = []
        @ctypes.WINFUNCTYPE(win.BOOL, win.HWND, win.LPARAM)
        def visit(child, _):
            cls = ctypes.create_unicode_buffer(128)
            USER.GetClassNameW(child, cls, len(cls))
            result.append((child, cls.value, USER.GetDlgCtrlID(child)))
            return True
        USER.EnumChildWindows(hwnd, visit, 0)
        return result

    def click(hwnd, label):
        check_display(hwnd)
        matches = [r for r in buttons(hwnd) if r['name'] == label and r['kind'] == 'ControlType.Button']
        assert len(matches) == 1, (label, matches)
        item = matches[0]
        assert math.isfinite(item['x']) and math.isfinite(item['y']) and 0 <= item['x'] <= 1 and 0 <= item['y'] <= 1, item
        width, height = dimensions(hwnd)
        x, y = round(item['x'] * width), round(item['y'] * height)
        pos = x | (y << 16)
        for msg in (0x200, 0x201, 0x202):
            USER.SendMessageW(hwnd, msg, int(msg == 0x201), pos)

    def save_picker(pid, destination):
        dialog = wait_for(lambda: next((h for h, cls, _ in windows(pid) if cls == '#32770'), None), 10)
        check_display(dialog)
        def find_controls():
            items = children(dialog)
            return items if any(c == 'Edit' and i in (1001, 1148) for _, c, i in items) else None
        controls = wait_for(find_controls)
        edit = next(h for h, c, i in controls if c == 'Edit' and i in (1001, 1148))
        ok = next(h for h, c, i in controls if c == 'Button' and i == 1)
        USER.SendMessageW(edit, 0xB1, 0, -1)
        for char in str(destination):
            USER.PostMessageW(edit, 0x102, ord(char), 1)
        USER.PostMessageW(ok, 0xF5, 0, 0)
        wait_for(lambda: not USER.IsWindow(dialog), 15)

    with tempfile.TemporaryDirectory(prefix='redux-subtitle-roundtrip-') as temp:
        root = Path(temp)
        proof = Path(tempfile.mkdtemp(prefix='subtitle-roundtrip-proof-', dir=ROOT / '.cache'))
        print(f'Native snapshot proof directory: {proof}', flush=True)
        app = root / 'app'
        app.mkdir()
        exe = app / 'MPC-REDUX.exe'
        shutil.copy2(player, exe)
        video = root / 'blank.mkv'
        subprocess.run(['ffmpeg', '-y', '-loglevel', 'error', '-f', 'lavfi', '-i',
                        'color=c=0x203040:size=640x360:rate=24:duration=12', '-an',
                        '-c:v', 'libx264', '-preset', 'ultrafast', str(video)], check=True)

        def export(input_path, source_encoding, output_format, output_encoding, case, render=False):
            folder = root / case
            folder.mkdir()
            media = folder / 'clip.mkv'
            shutil.copy2(video, media)
            shutil.copy2(input_path, media.with_suffix(input_path.suffix))
            with socket.socket() as sock:
                sock.bind(('127.0.0.1', 0))
                port = sock.getsockname()[1]
            exe.with_suffix('.ini').write_text(
                f'; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}'
                'KeepHistory=0\nShowOSD=0\nEnableSubtitles=1\nPrioritizeExternalSubtitles=1\n'
                f'SubtitleDefaultCodePage={1252 if source_encoding == "cp1252" else 65001}\n'
                'SubtitleAutoDetectCodePage=0\nUseDefaultsubtitlesStyle=0\n'
                f'SnapShotPath={folder}\\\nSnapShotExt=.png\nSnapShotSubtitles=1\n'
                'WindowModeStartup=2\nSpecifiedWindowSize=960;720\n[Video]\nVideoRenderer=5\n'
                f'[WebServer]\nEnableWebServer=1\nPort={port}\nLocalhostOnly=1\n', encoding='utf-16')
            env = dict(os.environ, TEMP=str(root), TMP=str(root), LOCALAPPDATA=str(root))
            proc = subprocess.Popen([str(exe), '/new', str(media)], cwd=app, env=env)
            ui = None
            try:
                def owned(cls, title=''):
                    assert proc.poll() is None, ('player exited', proc.returncode)
                    return next((h for h, c, t in windows(proc.pid) if c == cls and title in t), None)
                frame = wait_for(lambda: owned('MPC-BE'), 25)
                ui = wait_for(lambda: owned('Zed::Window', media.name), 25)
                check_display(frame, ui)
                # Retry the real GPUI export until the asynchronously loaded sidecar is ready.
                def open_ready():
                    USER.PostMessageW(frame, 0x111, 810, 0)
                    child = wait_for(lambda: owned('Zed::Window', 'Save subtitles'), 10)
                    check_display(child)
                    if any(r['name'] == 'Save as…' for r in buttons(child)):
                        return child
                    USER.PostMessageW(child, 0x10, 0, 0)
                    wait_for(lambda: not USER.IsWindow(child))
                    return None
                child = wait_for(open_ready, 25)
                formats = {'ass': 'Advanced SubStation Alpha', 'srt': 'SubRip'}
                encodings = {'utf-8': 'UTF-8', 'utf-16-le': 'UTF-16 LE', 'utf-16-be': 'UTF-16 BE'}
                click(child, formats[output_format])
                click(child, encodings[output_encoding])
                destination = root / (case + '.' + output_format)
                click(child, 'Save as…')
                save_picker(proc.pid, destination)
                wait_for(lambda: destination.is_file() and not USER.IsWindow(child), 20)
                assert destination.stat().st_size > 0
                captured = None
                if render:
                    def status():
                        try:
                            with urllib.request.urlopen(f'http://127.0.0.1:{port}/variables.html', timeout=1) as response:
                                page = response.read()
                            state = re.search(rb'<p id="state">(-?\d+)</p>', page)
                            position = re.search(rb'<p id="position">(\d+)</p>', page)
                            return (int(state[1]), int(position[1])) if state and position else None
                        except OSError:
                            return None

                    wait_for(lambda: (s if (s := status()) and s[0] == 2 else None), 20)
                    USER.PostMessageW(frame, 0x111, 888, 0)  # Pause native playback once.
                    wait_for(lambda: (s if (s := status()) and s[0] == 1 else None), 10)
                    def key(vk):
                        USER.PostMessageW(ui, 0x100, vk, 1)
                        USER.PostMessageW(ui, 0x101, vk, 0xc0000001)
                    def seek(ms):
                        check_display(frame, ui)
                        USER.PostMessageW(frame, 0x111, 893, 0)  # Native Go To.
                        time.sleep(.55)
                        for ch in f'00:{ms // 1000:02}.{ms % 1000:03}':
                            USER.PostMessageW(ui, 0x102, ord(ch), 1)
                        key(13)
                        wait_for(lambda: (s if (s := status()) and s[0] == 1 and abs(s[1] - ms) <= 100 else None), 10)
                        time.sleep(.65)  # Let the paused renderer present the seek.
                    def snapshot(name):
                        check_display(frame, ui)
                        key(0x74)  # F5: native source-frame snapshot with subtitles.
                        path = wait_for(lambda: next(folder.glob('*_snapshot_*.png'), None), 10)
                        def complete():
                            try:
                                return path.read_bytes().endswith(b'IEND\xaeB\x60\x82')
                            except PermissionError:
                                return False
                        wait_for(complete, 10)
                        dest = proof / f'{case}-{name}.png'
                        shutil.move(str(path), dest)
                        raw = subprocess.check_output(['ffmpeg', '-v', 'error', '-i', str(dest),
                                                       '-pix_fmt', 'rgb24', '-f', 'rawvideo', '-'])
                        width, height = struct.unpack('>II', dest.read_bytes()[16:24])
                        assert len(raw) == width * height * 3
                        return width, height, sha256(raw).hexdigest()
                    captured = []
                    for ms in (2000, 5500):
                        seek(ms)
                        captured.append(snapshot(f'active-{ms}'))
                    USER.PostMessageW(frame, 0x111, 956, 0)  # Disable subtitles for a visibility control.
                    time.sleep(.4)
                    for index, ms in enumerate((2000, 5500)):
                        seek(ms)
                        blank = snapshot(f'off-{ms}')
                        assert captured[index] != blank, (case, ms, 'active snapshot lacks visible subtitles')
                return destination, captured
            finally:
                if proc.poll() is None and ui and USER.IsWindow(ui):
                    USER.PostMessageW(ui, 0x10, 0, 0)
                if proc.poll() is None:
                    try:
                        proc.wait(10)
                    except subprocess.TimeoutExpired:
                        proc.terminate()
                        proc.wait(10)

        cases = [
            ('styled-ass', FIXTURES / 'styled.ass', 'utf-8', 'ass', 'utf-16-le', ASS_TEXT),
            ('styled-to-srt', FIXTURES / 'styled.ass', 'utf-8', 'srt', 'utf-8', ASS_TEXT),
            ('legacy-srt', FIXTURES / 'legacy-cp1252.srt', 'cp1252', 'srt', 'utf-16-be', LEGACY_TEXT),
        ]
        for name, source, source_encoding, fmt, encoding, expected in cases:
            render = name in ('styled-ass', 'legacy-srt')
            first, original_images = export(source, source_encoding, fmt, encoding, name + '-first', render)
            first_text = read_encoded(first, encoding)
            validate_cues(fmt, first_text, expected)
            if fmt == 'ass':
                validate_styled_ass(first_text)
            second, reopened_images = export(first, encoding, fmt, 'utf-8', name + '-reopened', render)
            second_text = read_encoded(second, 'utf-8')
            validate_cues(fmt, second_text, expected)
            if fmt == 'ass':
                validate_styled_ass(second_text)
            if render:
                assert original_images == reopened_images, (name, 'native source-frame mismatch', original_images, reopened_images, str(proof))
                print(f'PASS {name}: native source pixels at 2.000s and 5.500s {original_images}', flush=True)
            print(f'PASS {name}: {encoding} export, player reopen, UTF-8 re-export', flush=True)
        print('SubRip comparison covers cue text and timing; it does not claim ASS style preservation.')


if __name__ == '__main__':
    main()
