"""Check the GPUI cue list against an isolated MPC-BE text subtitle track.

Use --fixture-only without a display. The interactive run needs an enabled
secondary display and targets only the disposable player's own windows.
"""
import argparse
import ctypes
from ctypes import wintypes
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import time

from smoke import (ROOT, USER, buttons, check_display, dimensions, display_settings,
                   secondary_display, wait_for, windows)


NAMES = ("First", "Second", "Third")
TIMES = [(2, 4), (6, 8), (10, 12)]


def fixture(root):
    clip = root / "timing.mkv"
    captions = clip.with_suffix(".srt")
    captions.write_text("".join(
        f"{index}\n00:00:{start:02},000 --> 00:00:{end:02},000\n{name}\n\n"
        for index, (name, (start, end)) in enumerate(zip(NAMES, TIMES), 1)), encoding="utf-8")
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i",
                    "color=c=navy:size=640x360:rate=24:duration=120", "-an",
                    "-c:v", "libx264", "-preset", "ultrafast", str(clip)], check=True)
    for source, fields, key in ((clip, "stream=codec_type", "streams"),
                                (captions, "packet=pts_time,duration_time", "packets")):
        data = json.loads(subprocess.check_output(
            ["ffprobe", "-v", "error", "-show_entries", fields, "-of", "json", str(source)]))[key]
        if source == clip:
            assert data == [{"codec_type": "video"}], data
        else:
            assert [(float(p["pts_time"]), float(p["duration_time"])) for p in data] == [
                (start, end - start) for start, end in TIMES], data
    styled = root / "styled.mkv"
    shutil.copyfile(clip, styled)
    ass = styled.with_suffix(".ass")
    ass.write_text("""[Script Info]
ScriptType: v4.00+
PlayResX: 640
PlayResY: 360

[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: Default,Arial,18,&H00FFFFFF,&H0000FFFF,&H00000000,&H80000000,-1,0,0,0,100,100,0,0,1,2,3,2,20,20,20,1
Style: Aside,Tahoma,24,&H00FFFFFF,&H0000FFFF,&H00000000,&H80000000,0,-1,0,0,110,90,1,3,1,2,3,2,20,20,20,178
Style: Unused,Calibri,26,&H00FFFFFF,&H0000FFFF,&H00000000,&H80000000,0,0,0,0,100,100,0,0,1,2,3,2,20,20,20,161

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
Dialogue: 0,0:00:02.00,0:00:04.00,Default,Speaker,0,0,0,,First
Dialogue: 1,0:00:06.00,0:00:08.00,Aside,Narrator,0,0,0,,Second
Dialogue: 0,0:00:10.00,0:00:12.00,Default,Speaker,0,0,0,,Third
""", encoding="utf-8-sig")
    events = json.loads(subprocess.check_output([
        "ffprobe", "-v", "error", "-show_entries", "packet=pts_time,duration_time",
        "-of", "json", str(ass)]))["packets"]
    assert [(float(e["pts_time"]), float(e["duration_time"])) for e in events] == [
        (start, end - start) for start, end in TIMES], events
    decoded = subprocess.check_output([
        "ffmpeg", "-v", "error", "-i", str(ass), "-map", "0:s", "-c:s", "ass", "-f", "ass", "-"
    ], encoding="utf-8-sig").splitlines()
    styles = [line.removeprefix("Style: ").split(",") for line in decoded if line.startswith("Style: ")]
    assert [(s[0], s[1], int(s[-1])) for s in styles] == [
        ("Default", "Arial", 1), ("Aside", "Tahoma", 178), ("Unused", "Calibri", 161)], styles
    assignments = [line.split(",")[3:5] for line in decoded if line.startswith("Dialogue: ")]
    assert assignments == [["Default", "Speaker"], ["Aside", "Narrator"], ["Default", "Speaker"]], assignments
    return [(clip, captions), (styled, ass)]


def check_styles(editor, find):
    def item(window, name):
        check_display(window)
        return next((b for b in buttons(window) if b["name"] == name), None)

    def click(window, name):
        # Scroll within the inspector without moving the desktop pointer.
        for _ in range(12):
            target = wait_for(lambda: item(window, name))
            w, h = dimensions(window)
            x, y = int(target["x"] * w), int(target["y"] * h)
            if 0 < x < w and 0 < y < h:
                for msg in (0x200, 0x201, 0x202):
                    assert USER.PostMessageW(window, msg, int(msg == 0x201), x | (y << 16))
                    time.sleep(.06)
                return
            pt = wintypes.POINT(int(w * .78), int(h * .65))
            USER.ClientToScreen(window, ctypes.byref(pt))
            delta = 120 if y < 0 else -120
            assert USER.PostMessageW(window, 0x20a, (delta & 0xffff) << 16,
                                     (pt.x & 0xffff) | ((pt.y & 0xffff) << 16))
            time.sleep(.15)
        raise AssertionError(f"Could not bring {name} into view")

    def selected(window, name):
        entry = item(window, name)
        return entry and entry["selected"] is True

    # The single-cue F6 check leaves the second cue selected.
    click(editor, "Edit style")
    styles = wait_for(lambda: find("Zed::Window", "Subtitle styles"))
    wait_for(lambda: selected(styles, "Aside"))
    click(styles, "Restore defaults for the selected style")
    click(styles, "Restore defaults for this style")
    wait_for(lambda: item(styles, "Choose font"))
    click(styles, "Cancel")
    wait_for(lambda: not find("Zed::Window", "Subtitle styles"))
    click(editor, "Style")
    wait_for(lambda: selected(editor, "Aside"))
    click(editor, "Unused")
    wait_for(lambda: selected(editor, "Unused"))
    click(editor, "Apply")
    click(editor, "Edit style")
    styles = wait_for(lambda: find("Zed::Window", "Subtitle styles"))
    wait_for(lambda: selected(styles, "Unused"))
    click(styles, "Cancel")
    wait_for(lambda: not find("Zed::Window", "Subtitle styles"))
    print("Verified named style navigation, reset confirmation and unused style assignment")


def exercise(root, clip, captions):
    original = captions.read_bytes()
    exe = root / "MPC-REDUX.exe"
    shutil.copy2(ROOT / "target/player/MPC-REDUX.exe", exe)
    exe.with_suffix(".ini").write_text(
        f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}KeepHistory=0\n"
        "EnableSubtitles=1\nShowOSD=0\nWindowModeStartup=2\nSpecifiedWindowSize=960;540\n"
        "[Video]\nVideoRenderer=5\n", encoding="utf-16")
    env = dict(os.environ, TEMP=str(root), TMP=str(root), LOCALAPPDATA=str(root))
    proc = subprocess.Popen([str(exe), "/new", str(clip), "/startpos", "00:00:20",
                             "/sub", str(captions)], cwd=root, env=env)
    try:
        def find(cls, name):
            assert proc.poll() is None, proc.returncode
            return next((h for h, c, title in windows(proc.pid) if c == cls and name in title), None)

        frame = wait_for(lambda: find("MPC-BE", clip.name), 25)
        ui = wait_for(lambda: find("Zed::Window", clip.name), 25)
        check_display(frame, ui)
        wait_for(lambda: any(b["name"].split(" · ")[0] == "Pause" for b in buttons(ui)), 20)
        assert USER.PostMessageW(frame, 0x111, 888, 0)  # Pause
        assert USER.PostMessageW(frame, 0x111, 823, 0)  # Subtitle resync
        editor = wait_for(lambda: find("Zed::Window", "Subtitle resync"))

        def rows():
            check_display(frame, ui, editor)
            return buttons(editor)

        def key(code):
            check_display(frame, ui, editor)
            scan = USER.MapVirtualKeyW(code, 0) << 16
            assert USER.PostMessageW(editor, 0x100, code, scan | 1)
            assert USER.PostMessageW(editor, 0x101, code, scan | 0xc0000001)

        def matches(selected, pinned=False):
            entries = rows()
            cues = {}
            for row in entries:
                match = re.fullmatch(r"Cue (\d+) · (\S+) – (\S+) · (.+)", row["name"])
                if match:
                    i, start, end, text = match.groups()
                    cues[int(i)] = (start, end, text, row["selected"] is True)
            if sorted(cues) != [1, 2, 3] or not any(b["name"] == "Play" for b in entries):
                return False
            if [cues[i][2] for i in sorted(cues)] != list(NAMES):
                return False
            if {i for i, cue in cues.items() if cue[3]} != selected:
                return False
            if pinned:
                # All three equally long captions now end at the same paused position.
                return len({c[1] for c in cues.values()}) == 1 and cues[1][1] >= "00:00:19.000"
            return [(cues[i][0], cues[i][1]) for i in sorted(cues)] == [
                (f"00:00:{start:02}.000", f"00:00:{end:02}.000") for start, end in TIMES]

        item = wait_for(lambda: next((b for b in rows() if b["name"] == "Select all visible cues"), None))
        w, h = dimensions(editor)
        x, y = int(item["x"] * w), int(item["y"] * h)
        assert 0 < x < w and 0 < y < h, item
        for msg in (0x200, 0x201, 0x202):
            assert USER.PostMessageW(editor, msg, int(msg == 0x201), x | (y << 16))
            time.sleep(.06)
        wait_for(lambda: matches({1, 2, 3}))
        key(0x75)  # F6 on a batch keeps the selection.
        wait_for(lambda: matches({1, 2, 3}, pinned=True))
        key(0x71)  # F2 releases all end anchors.
        wait_for(lambda: matches({1, 2, 3}))
        key(0x24)  # Home
        wait_for(lambda: matches({1}))
        key(0x75)  # F6 on a single cue advances.
        wait_for(lambda: any(b["name"].startswith("Cue 2 · ") and b["selected"] is True
                             for b in rows()))
        if captions.suffix == ".ass":
            check_styles(editor, find)
        key(0x1b)
        wait_for(lambda: not find("Zed::Window", "Subtitle resync"))
        assert USER.PostMessageW(ui, 0x10, 0, 0)
        assert proc.wait(timeout=20) == 0
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait()
    assert captions.read_bytes() == original
    print("Verified selection, multi-cue F6/F2, single-cue advance and unchanged source captions")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--fixture-only", action="store_true")
    args = parser.parse_args()
    if not args.fixture_only and not secondary_display():
        parser.error("Set MPC_TEST_SECONDARY=1 and connect a secondary display")
    with tempfile.TemporaryDirectory(prefix="mpc-resync-") as temp:
        folder = Path(temp)
        tracks = fixture(folder)
        print("Verified silent video and three timed cues in both SRT and ASS")
        if not args.fixture_only:
            for video, subtitle in tracks:
                exercise(folder, video, subtitle)
