"""Real-player palette and color-mode acceptance (Windows, secondary display only).

Run serially: python scripts/check-color-modes.py [--exe PATH] [--output DIR]
The player, INI and LOCALAPPDATA are copied into a temporary directory.
"""
import argparse
import ctypes
from ctypes import wintypes as win
import json
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile
import time
import winreg

from smoke import (ROOT, USER, check_display, dimensions, display_settings,
                   secondary_display, wait_for, windows)

capture = runpy.run_path(str(ROOT / 'scripts/check-startup.py'))['capture']
TOKENS = ROOT / 'ui-design-system' / 'tokens'
MODES = ('Light', 'Dark', 'System')


def palettes():
    primary = json.loads((TOKENS / 'themes.json').read_text(encoding='utf-8'))
    variants = json.loads((TOKENS / 'theme-variants.json').read_text(encoding='utf-8'))
    assert len(primary) == 10 and primary.keys() == variants.keys()
    result = {}
    # serde_json::Map is ordered by key in this build; interaction uses names, not indices.
    for ident, first in primary.items():
        second = variants[ident]
        assert first['name'] == second['name'] and first['light'] != second['light']
        result[ident] = {first['light']: first, second['light']: second}
    return result


def system_light():
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER,
                        r'Software\Microsoft\Windows\CurrentVersion\Themes\Personalize') as key:
        return bool(winreg.QueryValueEx(key, 'AppsUseLightTheme')[0])


def rows(hwnd):
    check_display(hwnd)
    script = r'''
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
Add-Type -AssemblyName UIAutomationClient
$root = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]HWND)
$items = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants, [System.Windows.Automation.Condition]::TrueCondition)
$b = $root.Current.BoundingRectangle
$rows = foreach ($item in $items) {
  $v = $item.Current; $r = $v.BoundingRectangle
  if ($v.Name -and !$r.IsEmpty) {
    [pscustomobject]@{name=$v.Name; x=($r.X-$b.X)/$b.Width; y=($r.Y-$b.Y)/$b.Height; width=$r.Width/$b.Width; height=$r.Height/$b.Height;
      selected=$item.GetCurrentPropertyValue([System.Windows.Automation.SelectionItemPattern]::IsSelectedProperty)}
  }
}
ConvertTo-Json -InputObject @($rows) -Compress
'''
    result = json.loads(subprocess.check_output(
        ['powershell.exe', '-NoProfile', '-NonInteractive', '-Command',
         script.replace('HWND', str(hwnd))], encoding='utf-8', timeout=10))
    # PowerShell UI Automation uses its process DPI context. Normalize bounds
    # before converting to this process's physical client coordinates.
    width, height = dimensions(hwnd)
    for row in result:
        row['x'] *= width
        row['width'] *= width
        row['y'] *= height
        row['height'] *= height
    return result


def unique(items, name):
    found = [r for r in items if r['name'] == name]
    assert len(found) == 1, (name, found)
    return found[0]


def click(hwnd, row):
    width, height = dimensions(hwnd)
    x, y = round(row['x'] + row['width'] / 2), round(row['y'] + row['height'] / 2)
    assert 0 <= x < width and 0 <= y < height, (row, width, height)
    check_display(hwnd)
    for message, value in ((0x200, 0), (0x201, 1), (0x202, 0)):
        assert USER.PostMessageW(hwnd, message, value, x | (y << 16))


def key(hwnd, vk):
    USER.PostMessageW(hwnd, 0x100, vk, 1)
    USER.PostMessageW(hwnd, 0x101, vk, 0xc0000001)


def scroll(hwnd, direction):
    check_display(hwnd)
    width, height = dimensions(hwnd)
    point = win.POINT(round(width * .75), round(height * .55))
    assert USER.ClientToScreen(hwnd, ctypes.byref(point))
    for _ in range(12):
        USER.SendMessageW(hwnd, 0x20a, (direction * 120 & 0xffff) << 16,
                          (point.x & 0xffff) | ((point.y & 0xffff) << 16))
    time.sleep(.3)


def rgb(value):
    return tuple(bytes.fromhex(value.removeprefix('#')))


def pixel(pixels, width, height, x, y):
    x, y = round(x), round(y)
    assert 0 <= x < width and 0 <= y < height, (x, y, width, height)
    offset = 4 * (y * width + x)
    return tuple(reversed(pixels[offset:offset + 3]))


def near(actual, expected, tolerance=3):
    return all(abs(a - b) <= tolerance for a, b in zip(actual, expected))


def verify(hwnd, items, variants, mode, light, label, output):
    scale = USER.GetDpiForWindow(hwnd) / 96
    width, height = dimensions(hwnd)
    pixels = capture(hwnd, width, height)
    for name in MODES:
        row = unique(items, name)
        assert row['selected'] is (name == mode), (label, name, row)
    for name, x_fraction, variant in (('Light', .60, True), ('Dark', .60, False),
                                      ('System', .30, False), ('System', .75, True)):
        row = unique(items, name)
        x, y = row['x'] + row['width'] * x_fraction, row['y'] + 55 * scale
        actual = pixel(pixels, width, height, x, y)
        expected = rgb(variants[variant]['panel'])
        assert near(actual, expected), (label, name, x_fraction, (x, y), actual, expected)
    # The heading/body background is the opaque Theme.panel, excluding previews.
    expected = rgb(variants[light]['panel'])
    mode_top = min(unique(items, name)['y'] for name in MODES)
    region = [pixel(pixels, width, height, x, y)
              for y in range(max(0, round(mode_top - 35 * scale)), max(1, round(mode_top - 10 * scale)), max(1, round(3 * scale)))
              for x in range(round(width * .65), round(width * .95), max(1, round(3 * scale)))]
    matches = sum(near(p, expected) for p in region)
    assert matches >= 10, (label, 'settings background', expected, matches, len(region))
    if output:
        output.mkdir(parents=True, exist_ok=True)
        target = (output / (label + '.png')).resolve()
        subprocess.run(['ffmpeg', '-v', 'error', '-y', '-f', 'rawvideo', '-pix_fmt', 'bgra',
                        '-s', f'{width}x{height}', '-i', '-', '-frames:v', '1', str(target)],
                       input=pixels, check=True)
        print('Capture:', target, flush=True)
    print(label, 'mode selected; preview panels and settings background match', expected, flush=True)


def saved(path, palette, mode):
    try:
        a = json.loads(path.read_text(encoding='utf-8'))['appearance']
        return a.get('palette') == palette and a.get('color_mode') == mode.lower()
    except (OSError, ValueError, KeyError):
        return False


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--exe', type=Path, default=ROOT / 'target/player/MPC-REDUX.exe')
    parser.add_argument('--output', type=Path, help='Optional directory for full Settings captures')
    args = parser.parse_args()
    if os.environ.get('MPC_TEST_SECONDARY') != '1':
        raise SystemExit('Set MPC_TEST_SECONDARY=1; this test only runs on a secondary display')
    secondary_display()  # Fail before copying or launching when no secondary is available.
    themes = palettes()
    initial_system = system_light()
    print('Windows app mode:', 'Light' if initial_system else 'Dark', flush=True)
    with tempfile.TemporaryDirectory(prefix='redux-color-modes-') as tmp:
        app = Path(tmp)
        exe = app / 'MPC-REDUX.exe'
        shutil.copy2(args.exe, exe)
        exe.with_suffix('.ini').write_text(
            '; MPC-BE\n[Audio]\nMute=1\n[Settings]\n' + display_settings() +
            'KeepHistory=0\nShowOSD=0\nOnTop=1\n', encoding='utf-16')
        prefs = app / 'MPC-REDUX' / 'appearance.json'
        prefs.parent.mkdir()
        prefs.write_text(json.dumps({'page': 'appearance', 'appearance': {
            'palette': 'canopy', 'color_mode': 'system', 'reduce_transparency': True,
            'reduce_motion': True, 'use_interface_overrides': False}}), encoding='utf-8')
        env = dict(os.environ, TEMP=str(app), TMP=str(app), LOCALAPPDATA=str(app))
        proc = None
        try:
            def launch():
                p = subprocess.Popen([str(exe), '/new'], cwd=app, env=env)
                def find(cls, title=''):
                    assert p.poll() is None, ('player exited', p.returncode)
                    return next ( (h for h, c, t in windows(p.pid) if c == cls and (not title or t == title)), None)
                try:
                    player = wait_for(lambda: find('Zed::Window', 'MPC-REDUX'), 25)
                    check_display(player)
                    USER.PostMessageW(player, 0x100, ord('O'), 1)
                    USER.PostMessageW(player, 0x101, ord('O'), 0xc0000001)
                    view = wait_for(lambda: find('Zed::Window', 'Settings'), 25)
                    check_display(view)
                    time.sleep(.7)
                    return p, player, view
                except BaseException:
                    if p.poll() is None:
                        p.terminate()
                        p.wait(15)
                    raise

            proc, player, view = launch()
            for ident, variants in themes.items():
                scroll(view, 1)
                items = rows(view)
                # The first palette is visible at the top; keyboard navigation keeps
                # each target tile visible, including the final off-screen rows.
                first = unique(items, 'Canopy')
                click(view, first)
                # Rust's serde_json map order is source order with preserve_order;
                # discover UI ordering from accessibility, not the JSON file.
                items = rows(view)
                names = [v[True]['name'] for v in themes.values()]
                target = variants[True]['name']
                for _ in range(10):
                    items = rows(view)
                    selected = [r['name'] for r in items if r['name'] in names and r['selected'] is True]
                    assert len(selected) == 1, ('palette selected', selected)
                    if selected[0] == target:
                        break
                    key(view, 0x27)  # Right
                    time.sleep(.12)
                else:
                    raise AssertionError(('palette not reachable', target))
                scroll(view, 1)
                for mode in MODES:
                    items = rows(view)
                    click(view, unique(items, mode))
                    try:
                        wait_for(lambda: saved(prefs, ident, mode), 12)
                    except TimeoutError:
                        print('Unpersisted mode', ident, mode, prefs.read_text(encoding='utf8'), rows(view), flush=True)
                        if args.output:
                            args.output.mkdir(parents=True, exist_ok=True)
                            width, height = dimensions(view)
                            subprocess.run(['ffmpeg', '-v', 'error', '-y', '-f', 'rawvideo', '-pix_fmt', 'bgra',
                                            '-s', f'{width}x{height}', '-i', '-', '-frames:v', '1',
                                            str(args.output / 'failure.png')], input=capture(view, width, height), check=True)
                        raise
                    time.sleep(.35)
                    items = rows(view)
                    assert system_light() == initial_system, 'Windows app mode changed during test'
                    light = initial_system if mode == 'System' else mode == 'Light'
                    verify(view, items, variants, mode, light, f'{ident}-{mode.lower()}', args.output)
            final_id = ident
            USER.PostMessageW(player, 0x10, 0, 0)
            assert proc.wait(15) == 0
            assert saved(prefs, final_id, 'System')
            proc, player, view = launch()
            scroll(view, 1)
            scroll(view, -1)
            items = rows(view)
            assert unique(items, themes[final_id][True]['name'])['selected'] is True
            scroll(view, 1)
            items = rows(view)
            assert saved(prefs, final_id, 'System')
            verify(view, items, themes[final_id], 'System', initial_system, 'restart', args.output)
            USER.PostMessageW(player, 0x10, 0, 0)
            assert proc.wait(15) == 0
        finally:
            if proc is not None and proc.poll() is None:
                proc.terminate()
                proc.wait(15)
    print('All 30 palette/mode combinations and restart passed', flush=True)


if __name__ == '__main__':
    main()
