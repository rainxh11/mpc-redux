"""Headless staged-player copy/remux regression using generated media only.

Set REDUX_TEST_FFMPEG and REDUX_TEST_FFPROBE to absolute pinned executable
paths; pass the staged player path as the sole optional argument. Scratch and
the isolated application profile use a disposable directory under .temp.
"""

import hashlib
import json
import argparse
import os
import traceback
from pathlib import Path
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parents[1]
SCRATCH = ROOT / ".temp"
DEFAULT_PLAYER = ROOT / "target/player-blood/MPC-REDUX-Blood.exe"


def executable(path, name):
    path = Path(path)
    if not path.is_absolute() or not path.is_file():
        raise ValueError(f"{name} must be an absolute path to an existing executable: {path}")
    return path


def run_suite(home, player):
    if os.name != "nt":
        raise RuntimeError("The staged Windows player regression requires Windows")
    player = executable(player, "player")
    ffmpeg = executable(os.environ["REDUX_TEST_FFMPEG"], "REDUX_TEST_FFMPEG")
    ffprobe = executable(os.environ["REDUX_TEST_FFPROBE"], "REDUX_TEST_FFPROBE")
    profile = home / "profile"
    profile.mkdir()
    env = dict(os.environ, MPC_TEST_SECONDARY="1", MPC_REDUX_CONFIG_DIR=str(profile))
    env["PATH"] = str(ffmpeg.parent) + os.pathsep + env.get("PATH", "")
    checks = 0

    def run(args, success=True):
        proc = subprocess.run([str(arg) for arg in args], cwd=home, env=env,
                              stdin=subprocess.DEVNULL, capture_output=True,
                              creationflags=subprocess.CREATE_NO_WINDOW, timeout=45)
        if (proc.returncode == 0) != success:
            raise AssertionError(f"{args}: exit {proc.returncode}: "
                                 f"{proc.stderr.decode(errors='replace')[-1500:]}")
        return proc.stdout

    def digest(path):
        return hashlib.sha256(path.read_bytes()).digest()

    def verify_remux(source, target):
        before = digest(source)
        run([player, "--blood-remux", source, target])
        assert target.is_file() and target.stat().st_size > 0, target
        assert digest(source) == before, f"input changed: {source}"
        result = digest(target)
        run([player, "--blood-remux", source, target], success=False)
        assert digest(source) == before and digest(target) == result, "existing destination changed"

    def decoded(path, video=False):
        options = (["-map", "0:v:0", "-pix_fmt", "yuv420p", "-f", "rawvideo", "-"]
                   if video else ["-map", "0:a:0", "-c:a", "pcm_f64le", "-f", "f64le", "-"])
        data = run([ffmpeg, "-v", "error", "-nostdin", "-threads", "1", "-i", path, *options])
        assert data, f"empty decoded stream: {path}"
        return len(data), hashlib.sha256(data).digest()

    def probe(path, entries, *selection):
        return json.loads(run([ffprobe, "-v", "error", *selection, "-show_entries", entries,
                               "-of", "json", path]))

    def packets(path, stream):
        result = probe(path, "packet=pts_time,dts_time,duration_time,flags",
                       "-select_streams", stream, "-show_packets")["packets"]
        assert result and any("K" in packet.get("flags", "") for packet in result)
        if stream == "v:0":
            assert any("K" not in packet.get("flags", "") for packet in result)
        return [(p.get("pts_time"), p.get("dts_time"), p.get("duration_time"), p.get("flags"))
                for p in result]

    def audio_properties(path):
        streams = probe(path, "stream=channels,channel_layout,sample_rate", "-select_streams", "a:0")
        assert len(streams["streams"]) == 1
        return streams["streams"][0]

    for video_codec, audio_codec in (("libx264", "pcm_s16le"), ("libx264", "aac"),
                                     ("ffv1", "pcm_s16le")):
        label = f"{video_codec}-{audio_codec}"
        source = home / f"{label} Ω.mkv"
        args = [ffmpeg, "-nostdin", "-v", "error", "-f", "lavfi", "-i",
                "testsrc2=size=96x64:rate=25:duration=1.6", "-f", "lavfi", "-i",
                "sine=frequency=733:sample_rate=48000:duration=1.6", "-map", "0:v", "-map", "1:a",
                "-map_metadata", "-1", "-c:v", video_codec, "-threads", "1", "-c:a", audio_codec,
                "-metadata", "title=Media Ω", "-metadata:s:a:0", "language=fra"]
        if video_codec == "libx264":
            args += ["-bf", "0", "-g", "10", "-x264-params", "threads=1"]
        run([*args, source])
        reference = decoded(source, True), decoded(source)
        target = home / f"{label}-out.mkv"
        verify_remux(source, target)
        assert (decoded(target, True), decoded(target)) == reference, label
        checks += 1
        if label == "libx264-pcm_s16le":
            video_packets = packets(source, "v:0")
            audio_packets = packets(source, "a:0")
            assert packets(target, "v:0") == video_packets, "direct MKV video packet flags/timestamps differ"
            assert packets(target, "a:0") == audio_packets, "direct MKV audio packet flags/timestamps differ"
            dsm = home / "roundtrip.dsm"
            verify_remux(source, dsm)
            assert dsm.read_bytes()[:4] == b"DSMS"
            restored = home / "roundtrip.mkv"
            verify_remux(dsm, restored)
            assert (decoded(restored, True), decoded(restored)) == reference, "DSM decoded content differs"
            assert packets(restored, "v:0") == video_packets, "DSM video packet flags/timestamps differ"
            assert packets(restored, "a:0") == audio_packets, "DSM audio packet flags/timestamps differ"
            checks += 1
        print(f"PASS video {label}", flush=True)

    # Diverse lossless PCM input containers and channel layouts, including RF64.
    audio_cases = [("wav", "s16le", 2, False), ("wav", "s24le", 6, False),
                   ("wav", "f32le", 6, False), ("wav", "s16le", 6, True),
                   ("aiff", "s16be", 2, False), ("aiff", "s24be", 2, False),
                   ("au", "s16be", 2, False), ("au", "f32be", 2, False)]
    for index, (extension, fmt, channels, rf64) in enumerate(audio_cases):
        source = home / f"audio-{index} Ω.{extension}"
        target = home / f"audio-{index}-out.wav"
        signal = "|".join(f"0.3*sin({380 + ch * 120}*2*PI*t)" for ch in range(channels))
        args = [ffmpeg, "-nostdin", "-v", "error", "-f", "lavfi", "-i",
                f"aevalsrc={signal}:s=48000:d=0.239", "-map_metadata", "-1", "-c:a", f"pcm_{fmt}"]
        if rf64:
            args += ["-rf64", "always"]
        run([*args, source])
        if rf64:
            assert source.read_bytes()[:4] == b"RF64"
        reference, properties = decoded(source), audio_properties(source)
        verify_remux(source, target)
        assert decoded(target) == reference, f"PCM changed: {source}"
        assert audio_properties(target) == properties, f"audio properties changed: {source}"
        checks += 1
        print(f"PASS audio {extension} {fmt} channels={channels} rf64={rf64}", flush=True)

    original = digest(source)
    copied = home / "copied Ω.wav"
    run([player, "--blood-copy", source, copied])
    assert digest(copied) == original and digest(source) == original
    run([player, "--blood-copy", source, copied], success=False)
    assert digest(copied) == original and digest(source) == original
    checks += 1
    invalid = home / "invalid.wav"
    invalid.write_bytes(source.read_bytes()[:28])
    before = digest(invalid)
    missing = home / "invalid.mkv"
    run([player, "--blood-remux", invalid, missing], success=False)
    assert not missing.exists() and digest(invalid) == before
    protected = home / "protected.mkv"
    protected.write_bytes(b"existing destination sentinel")
    sentinel = digest(protected)
    run([player, "--blood-remux", invalid, protected], success=False)
    assert digest(protected) == sentinel and digest(invalid) == before
    run([player, "--blood-copy", invalid, protected], success=False)
    assert digest(protected) == sentinel and digest(invalid) == before
    checks += 1
    print(f"PASS {checks} matrix cases", flush=True)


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
        with tempfile.TemporaryDirectory(dir=SCRATCH, prefix="matrix-") as directory:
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
