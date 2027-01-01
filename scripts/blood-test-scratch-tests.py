"""Headless checks for the disposable scratch lifecycle; never starts a player."""
import importlib.util
import json
from pathlib import Path
import tempfile
import unittest
from unittest import mock

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent


def load(name):
    spec = importlib.util.spec_from_file_location(name, HERE / (name + ".py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


class ScratchTests(unittest.TestCase):
    def test_lifecycle_and_reports(self):
        root = ROOT / ".temp"
        root.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(dir=root, prefix="scratch-tests-") as directory:
            area = Path(directory)
            for name in ("blood-cli-test", "blood-remux-matrix"):
                module = load(name)
                scratch = area / name
                scratch.mkdir()
                sentinel = scratch / "keep.txt"
                sentinel.write_text("keep", encoding="utf-8")
                homes = []
                def suite(home, player):
                    self.assertEqual(home.parent, scratch)
                    self.assertEqual(player, Path("override.exe"))
                    homes.append(home)
                    (home / "generated").write_text("fixture", encoding="utf-8")
                report = area / (name + ".json")
                with mock.patch.object(module, "SCRATCH", scratch), mock.patch.object(module, "run_suite", side_effect=suite), mock.patch.object(module.subprocess, "run", side_effect=AssertionError("player launched")):
                    module.main(["override.exe", "--report", str(report)])
                    self.assertEqual(json.loads(report.read_text())["status"], "passed")
                    module.main(["override.exe"])
                    self.assertNotEqual(homes[0], homes[1])
                    def fail(home, player):
                        suite(home, player)
                        raise RuntimeError("synthetic failure")
                    with mock.patch.object(module, "run_suite", side_effect=fail):
                        with self.assertRaisesRegex(RuntimeError, "synthetic failure"):
                            module.main(["override.exe", "--report", str(report)])
                    result = json.loads(report.read_text())
                    self.assertEqual(result["status"], "failed")
                    self.assertIn("synthetic failure", result["error"])
                self.assertEqual(list(scratch.iterdir()), [sentinel])
                self.assertTrue(all(not home.exists() for home in homes))
                self.assertEqual(sentinel.read_text(encoding="utf-8"), "keep")
                self.assertEqual(module.DEFAULT_PLAYER, ROOT / "target/player-blood/MPC-REDUX-Blood.exe")

    def test_real_suite_failure_cleans_up(self):
        root = ROOT / ".temp"
        root.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(dir=root, prefix="scratch-tests-") as directory:
            area = Path(directory)
            dummy = area / "dummy.exe"
            dummy.write_bytes(b"not executable")
            for name in ("blood-cli-test", "blood-remux-matrix"):
                module = load(name)
                scratch = area / name
                report = area / (name + ".json")
                with mock.patch.object(module, "SCRATCH", scratch), mock.patch.dict(module.os.environ, {"REDUX_TEST_FFMPEG": str(dummy), "REDUX_TEST_FFPROBE": str(dummy)}), mock.patch.object(module.subprocess, "run", side_effect=RuntimeError("blocked player or fixture")):
                    with self.assertRaisesRegex(RuntimeError, "blocked player or fixture"):
                        module.main([str(dummy), "--report", str(report)])
                self.assertEqual(list(scratch.iterdir()), [])
                self.assertEqual(json.loads(report.read_text())["status"], "failed")


if __name__ == "__main__":
    unittest.main()
