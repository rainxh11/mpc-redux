"""Run the headless crash IPC fixture; the player and GPUI are never started."""
import ctypes
from ctypes import wintypes
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest

EXE = Path(sys.argv.pop(1)).resolve()
kernel = ctypes.WinDLL('kernel32', use_last_error=True)
kernel.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
kernel.OpenProcess.restype = wintypes.HANDLE
kernel.WaitForSingleObject.argtypes = [wintypes.HANDLE, wintypes.DWORD]
kernel.WaitForSingleObject.restype = wintypes.DWORD
kernel.CloseHandle.argtypes = [wintypes.HANDLE]


class NativeCrashIPC(unittest.TestCase):
    def run_case(self, case, callback):
        with tempfile.TemporaryDirectory() as temp:
            env = os.environ.copy()
            env['MPC_CRASH_TEST_DIR'] = temp
            env['MPC_CRASH_TEST_DELAY'] = '1' if case == 'delayed' else '2' if case == 'delayed-timeout' else '0'
            env['MPC_CRASH_TEST_SLOW'] = '1' if case in ('claimed', 'timeout') else '0'
            env['MPC_CRASH_TEST_ANSWER'] = 'n' if case == 'no' else 'o' if case == 'ok' else 'y'
            executable = Path(temp) / 'fixture.exe'
            shutil.copy2(EXE, executable)
            result = subprocess.run([str(executable), case], env=env, timeout=12,
                                    creationflags=subprocess.CREATE_NO_WINDOW, capture_output=True)
            self.assertEqual(result.returncode, 0, result.stderr.decode(errors='replace'))
            root = Path(temp)
            if case == 'stop':
                executable.unlink()  # Fails on Windows if a helper still maps the executable.
            pid = struct.unpack('<I', (root / 'helper-pid').read_bytes())[0]
            process = kernel.OpenProcess(0x00100000, False, pid)  # SYNCHRONIZE
            if process:
                try:
                    self.assertEqual(kernel.WaitForSingleObject(process, 5000), 0, 'helper did not exit')
                finally:
                    kernel.CloseHandle(process)
            else:
                self.assertEqual(ctypes.get_last_error(), 87, 'cannot inspect helper exit')
            evidence = root / 'callback'
            self.assertEqual(evidence.exists(), callback)
            if case in ('timeout', 'claimed'):
                self.assertTrue((root / 'callback-enter').exists(), 'helper never entered the alert')
            if callback:
                data = evidence.read_bytes()
                self.assertEqual(struct.unpack('<II', data[:8]), (0, 0))
                self.assertEqual(data[8:].decode('utf-16-le'), 'x' * 799)

    def test_normal_exit(self):
        self.run_case('normal', False)

    def test_explicit_stop_waits_for_helper_and_unlocks_executable(self):
        self.run_case('stop', False)

    def test_no_window_bounded_and_one_signal(self):
        self.run_case('notify', True)

    def test_no_response(self):
        self.run_case('no', True)

    def test_ok_response_for_dump_failure(self):
        self.run_case('ok', True)

    def test_timeout_returns_no(self):
        self.run_case('timeout', False)

    def test_delayed_helper_before_deadline(self):
        self.run_case('delayed', True)

    def test_delayed_helper_after_deadline(self):
        self.run_case('delayed-timeout', False)

    def test_stop_does_not_wait_for_claimed_crash_alert(self):
        self.run_case('claimed', False)

    def test_uninitialized_signal_and_invalid_helper(self):
        with tempfile.TemporaryDirectory() as temp:
            env = os.environ.copy()
            env['MPC_CRASH_TEST_DIR'] = temp
            for arg, expected in [('uninitialized', 0), ('/redux-crash-helper:bad', 1)]:
                result = subprocess.run([str(EXE), arg], timeout=5, env=env,
                                        creationflags=subprocess.CREATE_NO_WINDOW, capture_output=True)
                self.assertEqual(result.returncode, expected)


if __name__ == '__main__':
    unittest.main()
