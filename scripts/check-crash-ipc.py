"""Focused source and mock protocol checks; does not start the player or GPUI."""
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]


class MockChannel:
    def __init__(self, setup_ok=True):
        self.ready = setup_ok
        self.claimed = False
        self.signaled = False
        self.result = ''

    def signal(self, result):
        if not self.ready or self.claimed:
            return
        self.claimed = True
        self.result = result[:799]
        self.signaled = True

    def helper(self, parent_exited=False):
        if self.signaled:
            return self.result
        return 'exit' if parent_exited else 'waiting'


class CrashProtocol(unittest.TestCase):
    def test_normal_exit_and_delayed_helper(self):
        channel = MockChannel()
        self.assertEqual(channel.helper(), 'waiting')
        self.assertEqual(channel.helper(parent_exited=True), 'exit')
        channel.signal('dump saved')
        self.assertEqual(channel.helper(parent_exited=True), 'dump saved')

    def test_failure_no_window_and_bounded_single_signal(self):
        failed = MockChannel(False)
        failed.signal('ignored')
        self.assertEqual(failed.helper(parent_exited=True), 'exit')
        channel = MockChannel()
        channel.signal('x' * 900)
        channel.signal('second crash')
        self.assertEqual(channel.helper(), 'x' * 799)

    def test_actual_source_contract(self):
        native = (ROOT / 'native/crash_report.cpp').read_text(encoding='utf-8')
        handler = native.split('int canopy_crash_signal(', 1)[1].split('\n}', 1)[0]
        self.assertIn('InterlockedCompareExchange', handler)
        self.assertIn('SetEvent(notify_event)', handler)
        self.assertIn('WaitForSingleObject(helper_process, CANOPY_CRASH_WAIT_MS)', handler)
        self.assertIn('TerminateProcess(helper_process, IDNO)', handler)
        self.assertIn('#define CANOPY_CRASH_WAIT_MS 120000', native)
        for forbidden in ('MsgWait', 'PeekMessage', 'CreateProcess', 'canopy_alert', 'GetWindow', 'mutex', 'new '):
            self.assertNotIn(forbidden, handler)
        self.assertIn('WaitForMultipleObjects(2, handles, FALSE, INFINITE)', native)
        self.assertIn('WaitForSingleObject(e, 0)', native)
        self.assertIn('PROC_THREAD_ATTRIBUTE_HANDLE_LIST', native)
        self.assertIn('CreateFileMappingW(INVALID_HANDLE_VALUE, nullptr,', native)
        self.assertIn('CreateEventW(nullptr, TRUE, FALSE, nullptr)', native)
        rust = (ROOT / 'src/alerts.rs').read_text(encoding='utf-8')
        self.assertIn('https://github.com/rainxh11/mpc-redux/issues', rust)
        self.assertTrue('show(0,(has_display!=0)' in ''.join(rust.split()), 'crash alert must be ownerless')

    def test_generated_minidump_preserves_dump_and_removes_legacy_dialog(self):
        upstream = ROOT / 'MPC-BE-1.9.3/src/apps/mplayerc'
        original = (upstream / 'MiniDump.cpp').read_text(encoding='utf-8')
        with tempfile.TemporaryDirectory() as temp:
            script = ROOT / 'scripts/overlay-crash.ps1'
            subprocess.run(['pwsh', '-NoProfile', '-File', str(script), '-Original', str(upstream),
                            '-App', temp, '-Root', str(ROOT)], check=True, capture_output=True)
            generated = (Path(temp) / 'MiniDump.cpp').read_text(encoding='utf-8-sig')
        for text in ('MiniDumpNormal, &ExInfo', 'GetAppSavePath(strDumpPath)',
                     'DumpStackTrace(hDll, strStackTraceDumpPath', 'if (!m_bMiniDumpEnabled)'):
            self.assertIn(text, original)
            self.assertIn(text, generated)
        self.assertIn('canopy_crash_signal(szResult)', generated)
        self.assertNotIn('MessageBoxW(', generated)
        self.assertNotIn('sourceforge.net/p/mpcbe/tickets', generated)


if __name__ == '__main__':
    unittest.main()
