"""Exercise staged Windows executable entry points with isolated generated inputs."""
import argparse
import json
import os
import traceback
from pathlib import Path
import struct
import subprocess
import tempfile
import wave


ROOT = Path(__file__).resolve().parents[1]
DEFAULT_PLAYER = ROOT / "target/player-blood/MPC-REDUX-Blood.exe"
SCRATCH = ROOT / ".temp"


def run_suite(home, player):
    profile = home / "profile"
    profile.mkdir()
    env = dict(os.environ, MPC_TEST_SECONDARY="1", MPC_REDUX_CONFIG_DIR=str(profile))

    def check(command, *paths, code=0):
        proc = subprocess.run([player, command, *paths], cwd=home, env=env,
                              stdin=subprocess.DEVNULL, capture_output=True, timeout=25,
                              creationflags=subprocess.CREATE_NO_WINDOW)
        if proc.returncode != code:
            raise AssertionError((command, paths, proc.returncode, proc.stderr[:500]))

    source = home / "audio Ω 48k.wav"
    data = b"".join(struct.pack("<hh", (i * 11) % 4096, -((i * 7) % 8192))
                    for i in range(48_000))
    with wave.open(str(source), "wb") as output:
        output.setparams((2, 2, 48000, 0, "NONE", "not compressed"))
        output.writeframes(data)
    original = source.read_bytes()
    for action in ("--blood-copy", "--blood-remux"):
        check(action, source, code=2)
        check(action, source, source, code=1)
        assert source.read_bytes() == original
    duplicate = home / "copied.wav"
    check("--blood-copy", source, duplicate)
    assert duplicate.read_bytes() == original
    check("--blood-copy", source, duplicate, code=1)
    assert duplicate.read_bytes() == original
    for extension in ("mkv", "wav", "dsm"):
        target = home / ("result." + extension)
        check("--blood-remux", source, target)
        result = target.read_bytes()
        if extension == "dsm":
            # The Blood reader is the independent consumer in the Rust
            # decoder suite. Check the on-disk packet header here.
            assert result[:4] == b"DSMS" and len(result) > len(data)
        else:
            pcm = subprocess.run(["ffmpeg", "-v", "error", "-nostdin", "-i", target,
                                  "-map", "0:a:0", "-c:a", "pcm_s16le", "-f", "s16le", "-"],
                                 check=True, capture_output=True, timeout=15,
                                 creationflags=subprocess.CREATE_NO_WINDOW).stdout
            assert pcm == data, f"PCM changed during {extension} remux"
        check("--blood-remux", source, target, code=1)
        assert target.read_bytes() == result
    invalid = home / "truncated.wav"
    invalid.write_bytes(original[:28])
    for malformed, target in [(invalid, home / "bad.mkv"), (source, home / "bad.foo")]:
        check("--blood-remux", malformed, target, code=1)
        assert not target.exists()
    assert source.read_bytes() == original
    assert not list(home.glob("*.tmp"))
    print("Verified staged copy, MKV/DSM/WAVE remux, input integrity and failure cleanup.")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("player", nargs="?", type=Path, default=DEFAULT_PLAYER)
    parser.add_argument("--report", type=Path, help="write a durable JSON result report")
    args = parser.parse_args(argv)
    report = args.report.resolve() if args.report else None
    status = {"status": "failed", "player": str(args.player)}
    try:
        SCRATCH.mkdir(parents=True, exist_ok=True)
        if SCRATCH.resolve() != SCRATCH.absolute():
            raise ValueError("scratch directory must not redirect outside the checkout")
        with tempfile.TemporaryDirectory(dir=SCRATCH, prefix="blood-cli-") as directory:
            home = Path(directory)
            if report and report.is_relative_to(home.resolve()):
                raise ValueError("report must be outside the disposable run directory")
            run_suite(home, args.player)
        status["status"] = "passed"
    except BaseException as error:
        status["error"] = "".join(traceback.format_exception_only(type(error), error)).strip()
        raise
    finally:
        if report:
            report.write_text(json.dumps(status, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
