"""Check a disposable muted player's active audio session moves between endpoints.

Windows only. Requires ffmpeg, ffprobe, PowerShell, and MPC_TEST_SECONDARY=1.
No Windows audio settings are changed. The two endpoint names must be unique.
"""
import ctypes
import ctypes.wintypes as win
import hashlib
import json
import math
import os
from pathlib import Path
import re
import socket
import subprocess
import tempfile
import time
import urllib.request
import zipfile
from smoke import ROOT, USER, buttons, check_display, dimensions, display_settings, secondary_display, wait_for, windows
USER.SendMessageW.argtypes = [win.HWND, win.UINT, win.WPARAM, win.LPARAM]

ARCHIVE = ROOT / 'target/releases/v0.1.23/MPC-REDUX-0.1.23-portable.zip'
CS1 = ROOT / 'tests/audio-endpoint-inventory.cs'
CS2 = ROOT / 'tests/audio-endpoint-sessions.cs'

def ps(expression):
    script = "$ErrorActionPreference='Stop'; [Console]::OutputEncoding=[Text.UTF8Encoding]::new($false); "
    script += "Add-Type -Path '" + str(CS1).replace("'", "''") + "','" + str(CS2).replace("'", "''") + "'; "
    script += 'ConvertTo-Json -Compress -InputObject @(' + expression + ')'
    return json.loads(subprocess.check_output(['pwsh.exe','-NoProfile','-NonInteractive','-Command',script], encoding='utf-8', timeout=15))

def records():
    raw = ps('[EndpointRecords]::Read()')
    assert len(raw) >= 4 and len(raw) % 2 == 0, 'Need at least two active endpoints'
    pairs = list(zip(raw[::2], raw[1::2]))
    assert len(set(n for n, _ in pairs)) == len(pairs), 'Ambiguous endpoint names'
    assert len(set(i.lower() for _, i in pairs)) == len(pairs), 'Duplicate endpoint IDs'
    return pairs

def sessions(pid):
    return ps(f'[EndpointSessions]::ActiveForProcess({pid})')

def main():
    if os.environ.get('MPC_TEST_SECONDARY') != '1' or not secondary_display():
        raise SystemExit('MPC_TEST_SECONDARY=1 and secondary display required')
    pairs = records()
    first, second = pairs[0], pairs[1]
    print('Two unique active endpoints:', first[0], 'and', second[0], flush=True)
    expected = ARCHIVE.with_suffix('.zip.sha256').read_text('ascii').strip().split()
    assert len(expected) == 2 and expected[1] == ARCHIVE.name
    with ARCHIVE.open('rb') as stream:
        digest = hashlib.file_digest(stream, 'sha256').hexdigest()
    assert digest.lower() == expected[0].lower(), 'Published archive checksum mismatch'
    print('Published archive SHA256:', digest, flush=True)
    with tempfile.TemporaryDirectory(prefix='redux-endpoints-') as temp:
        root = Path(temp)
        with zipfile.ZipFile(ARCHIVE) as z:
            for item in z.infolist():
                assert (root / item.filename).resolve().is_relative_to(root.resolve())
            z.extractall(root)
        exe = root / 'MPC-REDUX.exe'
        clip = root / 'silent.mkv'
        subprocess.run(['ffmpeg','-v','error','-y','-f','lavfi','-i','color=c=black:s=640x360:r=24:d=180',
                        '-f','lavfi','-i','anullsrc=r=48000:cl=stereo:d=180', '-c:v','libx264',
                        '-preset','ultrafast','-c:a','aac','-shortest',str(clip)], check=True)
        with socket.socket() as sock:
            sock.bind(('127.0.0.1',0)); port = sock.getsockname()[1]
        exe.with_suffix('.ini').write_text(
            f'; MPC-BE\n[Audio]\nMute=1\nAudioRenderer=MPC Audio Renderer\n[Settings]\n{display_settings()}'
            'KeepHistory=0\nShowOSD=0\nWindowModeStartup=2\nSpecifiedWindowSize=1152;864\n'
            f'[WebServer]\nEnableWebServer=1\nPort={port}\nLocalhostOnly=1\n'
            f'[Filters\\MPC Audio Renderer]\nDeviceMode=0\nSoundDeviceId={first[1]}\nSoundDeviceName={first[0]}\n'
            '[Video]\nVideoRenderer=5\n', encoding='utf-16')
        env = dict(os.environ, TEMP=temp, TMP=temp, LOCALAPPDATA=temp)
        proc = subprocess.Popen([str(exe),'/new',str(clip)], cwd=root, env=env)
        ui = frame = settings = None
        try:
            def find(cls, title):
                assert proc.poll() is None, f'player exited {proc.returncode}'
                return next((h for h,c,t in windows(proc.pid) if c == cls and title in t), None)
            frame = wait_for(lambda: find('MPC-BE',clip.name),25)
            ui = wait_for(lambda: find('Zed::Window',clip.name),25)
            check_display(frame,ui)
            def status():
                try:
                    with urllib.request.urlopen(f'http://127.0.0.1:{port}/variables.html',timeout=1) as response:
                        data=response.read()
                    return tuple(int(re.search(rb'<p id="'+k+rb'">(-?\d+)</p>',data)[1]) for k in (b'state',b'muted'))
                except (OSError,TypeError): return None
            wait_for(lambda: status()==(2,1),25)
            print('Player running and app muted',flush=True)
            def connected(name):
                found=sessions(proc.pid)
                if found == [name]: return found
                return None
            wait_for(lambda: connected(first[0]),20)
            print('Initial active process session:', first[0], flush=True)
            USER.PostMessageW(frame,0x111,815,0)
            settings=wait_for(lambda: find('Zed::Window','Settings'),15)
            check_display(ui,frame,settings)
            def entries(): return buttons(settings)
            def click(name):
                for attempt in range(30):
                    current=entries()
                    matches=[r for r in current if r['name']==name or r['name'].startswith(name+' · ')]
                    assert len(matches)==1, ('Expected one setting',name,current)
                    item=matches[0]; w,h=dimensions(settings)
                    if math.isfinite(item['y']) and .08 < item['y'] < .92:
                        break
                    assert math.isfinite(item['y']), item
                    point=win.POINT(round(w*.7),round(h*.65))
                    assert USER.ClientToScreen(settings,ctypes.byref(point))
                    check_display(ui,frame,settings)
                    delta=120 if item['y']<.08 else -120
                    USER.SendMessageW(settings,0x20A,(delta & 0xffff)<<16,
                                      (point.x & 0xffff)|((point.y & 0xffff)<<16))
                    previous=item['y']
                    wait_for(lambda: any(r['name']==item['name'] and r['y']!=previous for r in entries()),5)
                else:
                    raise AssertionError(('Setting did not scroll into view',name,item))
                assert math.isfinite(item['x']) and math.isfinite(item['y']), item
                x,y=round(item['x']*w),round(item['y']*h)
                assert 0<=x<w and 0<=y<h, item
                check_display(ui,frame,settings)
                point=x|(y<<16)
                for message in (0x200,0x201,0x202):
                    assert USER.PostMessageW(settings,message,int(message==0x201),point)
            click('Audio')
            wait_for(lambda: any('Sound device' in r['name'] for r in entries()),10)
            print('Located Sound device; current WASAPI mode:',
                  [r['name'] for r in entries() if r['name'].startswith('WASAPI mode')],flush=True)
            assert any(r['name']=='WASAPI mode · Shared' for r in entries()), 'Expected shared WASAPI mode'
            # Require identifiable controls; never guess coordinates or switch system defaults.
            current = dict(records())
            assert current.get(first[0]) == first[1] and current.get(second[0]) == second[1], 'Endpoints changed'
            click('Sound device')
            wait_for(lambda: any(r['name']==second[0] for r in entries()),10)
            click(second[0])
            wait_for(lambda: connected(second[0]),20)
            assert status()==(2,1), status()
            print('Live graph moved to:',second[0],flush=True)
            current = dict(records())
            assert current.get(first[0]) == first[1] and current.get(second[0]) == second[1], 'Endpoints changed'
            click('Sound device')
            wait_for(lambda: any(r['name']==first[0] for r in entries()),10)
            click(first[0])
            wait_for(lambda: connected(first[0]),20)
            assert status()==(2,1), status()
            print('Live graph restored to:',first[0],flush=True)
            USER.PostMessageW(settings,0x10,0,0)
            wait_for(lambda: not USER.IsWindow(settings),10)
            USER.PostMessageW(frame,0x111,815,0)
            settings=wait_for(lambda: find('Zed::Window','Settings'),15)
            check_display(ui,frame,settings)
            click('Audio')
            wait_for(lambda: any(r['name']=='Sound device · '+first[0] for r in entries()),10)
            assert status()==(2,1) and connected(first[0]), 'Restored output did not persist on reopening settings'
            print('Reopened settings retained initial endpoint; player remains muted and playing',flush=True)
            USER.PostMessageW(settings,0x10,0,0)
            wait_for(lambda: not USER.IsWindow(settings),10)
            USER.PostMessageW(ui,0x10,0,0)
            assert proc.wait(15)==0
            print('PASS: distinct active endpoint sessions, live switch and restoration',flush=True)
        finally:
            if proc.poll() is None:
                if settings and USER.IsWindow(settings): USER.PostMessageW(settings,0x10,0,0)
                if ui and USER.IsWindow(ui): USER.PostMessageW(ui,0x10,0,0)
                elif frame and USER.IsWindow(frame): USER.PostMessageW(frame,0x10,0,0)
                try: proc.wait(15)
                except subprocess.TimeoutExpired:
                    proc.terminate(); proc.wait(10)

if __name__=='__main__': main()
