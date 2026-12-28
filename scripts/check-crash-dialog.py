"""Exercise the real crash helper with a synthetic notification on monitor two.

No process is crashed and no dump is generated. The inherited handles and
message layout are the production protocol, not a mock alert invocation.
"""
import ctypes as c
from ctypes import wintypes as w
import os
from pathlib import Path
import subprocess
import time

from smoke import ROOT, USER, buttons, check_display, secondary_display, wait_for, windows

KERNEL = c.windll.kernel32
KERNEL.CreateFileMappingW.argtypes = [w.HANDLE, c.c_void_p, w.DWORD, w.DWORD, w.DWORD, w.LPCWSTR]
KERNEL.CreateFileMappingW.restype = w.HANDLE
KERNEL.MapViewOfFile.argtypes = [w.HANDLE, w.DWORD, w.DWORD, w.DWORD, c.c_size_t]
KERNEL.MapViewOfFile.restype = c.c_void_p
KERNEL.CreateEventW.argtypes = [c.c_void_p, w.BOOL, w.BOOL, w.LPCWSTR]
KERNEL.CreateEventW.restype = w.HANDLE
KERNEL.GetCurrentProcess.restype = w.HANDLE
KERNEL.DuplicateHandle.argtypes = [w.HANDLE, w.HANDLE, w.HANDLE, c.POINTER(w.HANDLE), w.DWORD, w.BOOL, w.DWORD]
KERNEL.CloseHandle.argtypes = [w.HANDLE]
KERNEL.UnmapViewOfFile.argtypes = [c.c_void_p]
KERNEL.SetEvent.argtypes = [w.HANDLE]


class CrashMessage(c.Structure):
    _fields_ = [('claimed', c.c_int32), ('x', c.c_int32), ('y', c.c_int32),
                ('has_display', c.c_int32), ('has_colors', c.c_int32),
                ('colors', c.c_int32 * 7), ('result', w.WCHAR * 800)]


def exercise(message, expected_reply):
    os.environ['MPC_TEST_SECONDARY'] = '1'
    _, display = secondary_display()
    assert c.sizeof(CrashMessage) == 1648 and CrashMessage.result.offset == 48
    handles, address, proc = [], None, None
    try:
        mapping = KERNEL.CreateFileMappingW(w.HANDLE(-1), None, 4, 0, c.sizeof(CrashMessage), None)
        assert mapping
        handles.append(mapping)
        address = KERNEL.MapViewOfFile(mapping, 2, 0, 0, c.sizeof(CrashMessage))
        assert address
        event = KERNEL.CreateEventW(None, True, False, None)
        assert event
        handles.append(event)
        current = KERNEL.GetCurrentProcess()

        def inherited(handle, access):
            result = w.HANDLE()
            assert KERNEL.DuplicateHandle(current, handle, current, c.byref(result), access, True, 0)
            handles.append(result.value)
            return result.value

        child_mapping = inherited(mapping, 4)  # FILE_MAP_READ
        child_event = inherited(event, 0x100000)  # SYNCHRONIZE
        parent = inherited(current, 0x100000)
        data = c.cast(address, c.POINTER(CrashMessage)).contents
        data.x = (display.work.left + display.work.right) // 2
        data.y = (display.work.top + display.work.bottom) // 2
        data.has_display = 1
        data.has_colors = 1
        data.colors[:] = (0x0b1710, 0x162a1e, 0x1e3a29, 0xf3faf5, 0x96f4bd, 0x0b1710, 0x5d9574)
        data.result = message
        data.claimed = 1
        startup = subprocess.STARTUPINFO()
        startup.lpAttributeList = {'handle_list': [child_mapping, child_event, parent]}
        exe = ROOT / 'target/player/MPC-REDUX.exe'
        proc = subprocess.Popen([str(exe), f'/redux-crash-helper:{child_mapping},{child_event},{parent}'],
                                close_fds=True, startupinfo=startup)
        assert KERNEL.SetEvent(event)

        def find():
            assert proc.poll() is None, ('helper exited', proc.returncode)
            return next((h for h, cls, title in windows(proc.pid)
                         if cls == 'Zed::Window' and title == 'MPC-REDUX crash report'), None)

        ui = wait_for(find, 25)
        check_display(ui)
        time.sleep(.4)
        assert not USER.GetWindow(ui, 4), 'crash report unexpectedly owns a player window'
        assert USER.GetWindowLongW(ui, -20) & 8, 'crash report must stay above an always-on-top player'
        assert not any(cls == '#32770' for _, cls, _ in windows(proc.pid))
        # aria_description is exposed through UI Automation descriptions,
        # separately from control names returned by the generic buttons helper.
        query = r'''Add-Type -AssemblyName UIAutomationClient
$r = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]HANDLE)
$a = $r.FindAll([System.Windows.Automation.TreeScope]::Subtree, [System.Windows.Automation.Condition]::TrueCondition)
foreach ($e in $a) { $e.Current.Name; $e.Current.HelpText }
'''.replace('HANDLE', str(ui))
        text = subprocess.check_output(['powershell.exe', '-NoProfile', '-Command', query],
                                       encoding='utf8', timeout=10)
        assert message in text and 'https://github.com/rainxh11/mpc-redux/issues' in text, text
        if expected_reply == 7:
            no, = [row for row in buttons(ui) if row['name'] == 'No']
            rect = w.RECT()
            USER.GetClientRect(ui, c.byref(rect))
            point = round(no['x'] * rect.right) | (round(no['y'] * rect.bottom) << 16)
            for code in (0x200, 0x201, 0x202):
                USER.SendMessageW(ui, code, int(code == 0x201), point)
        else:
            USER.PostMessageW(ui, 16, 0, 0)
        assert proc.wait(15) == expected_reply
        print('Real GPUI crash helper showed the bounded notification and Redux issue URL on monitor two')
        print('No process was crashed, no dump was written and no browser was opened')
    finally:
        if proc is not None and proc.poll() is None:
            proc.terminate()
            proc.wait(15)
        if address:
            KERNEL.UnmapViewOfFile(address)
        for handle in reversed(handles):
            KERNEL.CloseHandle(handle)


if __name__ == '__main__':
    exercise('Integration fixture only. No process crashed and no dump was generated.', 1)
    exercise('MPC-REDUX terminated unexpectedly.\nCrash dump: C:\\mpc-redux-fixture-not-created.dmp', 7)
