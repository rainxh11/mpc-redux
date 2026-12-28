"""Check the player context menu on a secondary monitor.

Usage: python scripts/check-context-menu.py
Requires a built target/player/MPC-REDUX.exe, ffmpeg and a secondary display.
Only the launched player's windows receive messages. Screenshots are saved to
.cache/context-menu-test.png and .cache/context-menu-subtitles.png.
"""
import argparse
import json
import os
from pathlib import Path
import re
import runpy
import shutil
import subprocess
import tempfile
import time

import smoke


LABELS = (
    "Subtitles", "Audio tracks", "Video tracks", "Previous frame", "Next frame",
    "Open file", "Settings", "About MPC-REDUX", "Shuffle", "Media information",
    "Slower", "Playback speed", "Faster", "Normal speed",
)


def named(row, label):
    # Older builds append shortcut hints to accessible names.
    return bool(re.match(r"^" + re.escape(label) + r"(?:$|\s|\t|[·(])", row["name"], re.I))


def row_for(rows, label):
    return (next((row for row in rows if row["name"].casefold() == label.casefold()), None)
            or next((row for row in rows if named(row, label)), None))


def click(hwnd, row):
    smoke.check_display(hwnd)
    assert 0 < row["x"] < 1 and 0 < row["y"] < 1, row
    width, height = smoke.dimensions(hwnd)
    point = round(row["x"] * width) | (round(row["y"] * height) << 16)
    for message in (0x200, 0x201, 0x202):
        assert smoke.USER.PostMessageW(hwnd, message, int(message == 0x201), point)
        time.sleep(.1)


def key(hwnd, vk):
    smoke.check_display(hwnd)
    scan = smoke.USER.MapVirtualKeyW(vk, 0) << 16
    assert smoke.USER.PostMessageW(hwnd, 0x100, vk, 1 | scan)
    assert smoke.USER.PostMessageW(hwnd, 0x101, vk, 0xc0000001 | scan)


def screenshot(hwnd, name):
    smoke.check_display(hwnd)
    capture = runpy.run_path(str(smoke.ROOT / "scripts/check-startup.py"))["capture"]
    size = smoke.dimensions(hwnd)
    destination = smoke.ROOT / ".cache" / name
    destination.parent.mkdir(parents=True, exist_ok=True)
    # Keep hover styling and delayed tooltips off the controls being captured.
    assert smoke.USER.PostMessageW(hwnd, 0x200, 0, 4 | (size[1] // 2 << 16))
    time.sleep(.2)
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "rawvideo",
                    "-pixel_format", "bgr0", "-video_size", f"{size[0]}x{size[1]}",
                    "-i", "-", "-frames:v", "1", str(destination)],
                   input=capture(hwnd, *size), check=True)
    print("Screenshot:", destination, flush=True)


def check_subsource(player, rows):
    def search_button(entries):
        matches = [r for r in entries if r["name"].startswith("Search SubSource")]
        assert len(matches) == 1 and 0 < matches[0]["y"] < 1, matches
        return matches[0]

    search = search_button(rows)
    tracks = [r for r in rows if r["kind"] == "ControlType.RadioButton"]
    assert len(tracks) >= 20, tracks
    screenshot(player, "context-menu-subtitles.png")
    # Move past the four footer actions and the header's fixed Search and
    # Refresh controls to a track near the end.
    key(player, 0x23)
    for _ in range(7):
        key(player, 0x26)

    def scrolled():
        entries = smoke.buttons(player)
        moved = row_for(entries, tracks[0]["name"])
        return entries if moved and moved["y"] < tracks[0]["y"] - .1 else None

    pinned = search_button(smoke.wait_for(scrolled))
    assert abs(search["y"] - pinned["y"]) < .005, (search, pinned)
    click(player, pinned)
    # Open the query editor without submitting a search or using a real key.
    smoke.wait_for(lambda: any(r["name"] == "Search" for r in smoke.buttons(player)))
    click(player, row_for(smoke.buttons(player), "Back"))
    smoke.wait_for(lambda: row_for(smoke.buttons(player), "Subtitle controls"))
    print("Search SubSource stayed pinned while scrolling and opened its editor", flush=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--palette", default="canopy")
    parser.add_argument("--mode", choices=["dark", "light", "system"], default="dark")
    parser.add_argument("--size", default="2080x1630")
    args = parser.parse_args()
    width, height = map(int, args.size.split("x"))
    os.environ["MPC_TEST_SECONDARY"] = "1"
    smoke.secondary_display()  # Fail before launch if unavailable.
    with tempfile.TemporaryDirectory(prefix="context-menu-check-") as temp:
        folder = Path(temp)
        shutil.copy2(smoke.ROOT / "target/player/MPC-REDUX.exe", folder)
        (folder / "MPC-REDUX.ini").write_text(
            "; MPC-BE\n[Audio]\nMute=1\n[Settings]\n" + smoke.display_settings() +
            "KeepHistory=0\nShowOSD=0\nWindowModeStartup=2\n" +
            f"SpecifiedWindowSize={width};{height}\n[Video]\nVideoRenderer=5\n",
            encoding="utf-16",
        )
        prefs = folder / "MPC-REDUX" / "appearance.json"
        prefs.parent.mkdir()
        prefs.write_text(json.dumps({"appearance": {
            "palette": args.palette, "color_mode": args.mode, "reduce_motion": True,
        }}), encoding="utf-8")
        clip = folder / "clip.mkv"
        # A single cue multiplexed in several languages forces the list to
        # overflow even on a large display without relying on local media.
        cue = folder / "cue.srt"
        cue.write_text("1\n00:00:00,000 --> 00:01:30,000\nSubtitle sample\n", encoding="utf-8")
        subtitles = []
        for i, language in enumerate("eng ara fra spa ita deu zho jpn por nld dan swe nor tur pol ron hun kor ell rus".split()):
            subtitles += ["-map", "2:s", f"-metadata:s:s:{i}", f"language={language}"]
        subprocess.run([
            "ffmpeg", "-v", "error", "-f", "lavfi", "-i",
            "testsrc2=960x540:rate=24:duration=90", "-f", "lavfi", "-i",
            "anullsrc=channel_layout=stereo:sample_rate=48000:duration=90", "-i", str(cue),
            "-map", "0:v", "-map", "1:a", *subtitles, "-c:s", "copy", "-c:a", "aac", "-c:v", "libx264",
            "-preset", "ultrafast", str(clip),
        ], check=True)
        cue.unlink()
        env = dict(os.environ, TEMP=str(folder), TMP=str(folder), LOCALAPPDATA=str(folder))
        proc = subprocess.Popen([str(folder / "MPC-REDUX.exe"), "/new", str(clip)],
                                cwd=folder, env=env)
        player = None
        try:
            def find(cls, suffix=None):
                assert proc.poll() is None, f"Player exited: {proc.returncode}"
                return next((h for h, name, title in smoke.windows(proc.pid)
                             if name == cls and (suffix is None or title.endswith(suffix))), None)

            frame = smoke.wait_for(lambda: find("MPC-BE"))
            player = smoke.wait_for(lambda: find("Zed::Window", " · MPC-REDUX"))
            smoke.check_display(frame, player)
            time.sleep(.5)
            width, height = smoke.dimensions(player)
            point = width // 2 | ((height // 2) << 16)
            for message in (0x200, 0x204, 0x205):
                assert smoke.USER.PostMessageW(player, message, 2 if message == 0x204 else 0, point)
                time.sleep(.08)

            def root_rows():
                rows = smoke.buttons(player)
                return rows if all(row_for(rows, name) for name in LABELS) else None

            # Capture even if a requested entry is missing, to aid diagnosis.
            smoke.wait_for(lambda: row_for(smoke.buttons(player), "Open file"))
            screenshot(player, "context-menu-test.png")
            try:
                rows = smoke.wait_for(root_rows)
            except TimeoutError as error:
                current = smoke.buttons(player)
                missing = [name for name in LABELS if not row_for(current, name)]
                raise AssertionError(f"Missing menu labels: {missing}; UIA: {current}") from error
            print("Context menu labels passed", flush=True)
            sliders = [r for r in rows if r["kind"] == "ControlType.Slider"]
            assert sorted(r["name"] for r in sliders) == ["Playback speed", "Volume"], sliders
            assert not {"Playback", "Speed"}.intersection(r["name"].split(" · ")[0] for r in rows)
            speed = row_for(sliders, "Playback speed")
            assert row_for(rows, "Shuffle")["y"] < speed["y"] < row_for(rows, "File properties")["y"]
            click(player, row_for(sliders, "Volume"))
            # UIA normalizes the outer HWND, while WM_LBUTTONDOWN uses client
            # pixels. The difference matters on short, high-DPI sliders.
            smoke.wait_for(lambda: any(re.match(r"Volume · [3456]\d%", r["name"])
                                       for r in smoke.buttons(player)))
            print("Inline playback speed and volume sliders present, volume updated", flush=True)

            key(player, 0x23)  # End scrolls to About.
            smoke.wait_for(lambda: 0 < row_for(smoke.buttons(player), "About MPC-REDUX")["y"] < 1)
            key(player, 0x24)
            smoke.wait_for(lambda: 0 < row_for(smoke.buttons(player), "Subtitles")["y"] < 1)
            print("Keyboard navigation passed", flush=True)

            def submenu():
                rows = smoke.buttons(player)
                back = next((r for r in rows if r["kind"] == "ControlType.Button" and
                             r["name"] == "Back" and 0 < r["x"] < 1 and 0 < r["y"] < 1), None)
                return (rows, back) if back and not row_for(rows, "Open file") else None

            for name in ("Subtitles", "Audio tracks", "Video tracks",
                         "Magnet or URL", "Go to position", "Playlist", "Recent files",
                         "Favorites", "Window", "Save media", "Playback tools"):
                target = row_for(rows, name)
                assert target, name
                if not 0 < target["y"] < 1:
                    continue  # Off screen on compact windows.
                click(player, target)
                submenu_rows, back = smoke.wait_for(submenu)
                omitted = {
                    "Recent files": {"History"},
                    "Favorites": {"Add favorite"},
                    "Save media": {"Save playlist"},
                    "Playback tools": {"Playlist tabs", "Subtitle timing", "Subtitle styles"},
                }
                # UIA also enumerates the player transport behind the menu.
                # The fixed Back button is the first control of this panel.
                names = {r["name"].split(" · ")[0] for r in submenu_rows[submenu_rows.index(back):]}
                assert not names.intersection(omitted.get(name, set())), (name, names)
                if name == "Subtitles":
                    check_subsource(player, submenu_rows)
                    submenu_rows, back = smoke.wait_for(submenu)
                if name == "Playlist":
                    assert {"Save playlist", "Playlist tabs"} <= names
                    click(player, row_for(submenu_rows, "Playlist options"))
                    smoke.wait_for(lambda: row_for(smoke.buttons(player), "Play next on error"))
                    options = smoke.buttons(player)
                    assert not row_for(options, "Shuffle")
                    key(player, 0x25)
                    smoke.wait_for(lambda: row_for(smoke.buttons(player), "Playlist options"))
                    submenu_rows, back = smoke.wait_for(submenu)
                if name == "Video tracks":
                    assert any(r["kind"] == "ControlType.RadioButton" and r["selected"]
                               for r in submenu_rows), submenu_rows
                if name == "Magnet or URL":
                    key(player, 0x25)  # Left in an editor must stay in the text field.
                    assert submenu(), "Caret navigation dismissed the editor"
                if name == "Window":
                    click(player, row_for(submenu_rows, "Always on top"))
                    smoke.wait_for(lambda: row_for(smoke.buttons(player), "While playing video"))
                    smoke.mouse_back(player)
                    submenu_rows, back = smoke.wait_for(submenu)
                    assert row_for(submenu_rows, "Always on top"), submenu_rows
                if name in ("Subtitles", "Audio tracks", "Window", "Magnet or URL"):
                    smoke.mouse_back(player)
                else:
                    click(player, back)
                rows = smoke.wait_for(root_rows)
                print(name, "submenu and return passed", flush=True)
            for name in ("Shuffle", "Repeat forever"):
                target = row_for(rows, name)
                if not 0 < target["y"] < 1:
                    continue
                click(player, target)
                rows = smoke.wait_for(root_rows)
                assert row_for(rows, name)["selected"] != target["selected"], (name, target)
                print(name, "toggled", flush=True)
            key(player, 0x1b)
            smoke.wait_for(lambda: not row_for(smoke.buttons(player), "Open file"))
            key(player, 0x5d)
            info = row_for(smoke.wait_for(root_rows), "Media information")
            if 0 < info["y"] < 1:
                click(player, info)
                properties = smoke.wait_for(lambda: find("Zed::Window", "File properties"))
                smoke.check_display(properties)
                # GPUI tab buttons don't expose SelectionItem on all Windows
                # versions. Only the report tab can copy and save this clip.
                smoke.wait_for(lambda: {"MediaInfo", "Copy to clipboard", "Save as"} <=
                               {r["name"] for r in smoke.buttons(properties)})
                assert smoke.USER.PostMessageW(properties, 0x10, 0, 0)
                print("Direct MediaInfo tab passed", flush=True)
            assert smoke.USER.PostMessageW(player, 0x10, 0, 0)
            assert proc.wait(15) == 0
        finally:
            if proc.poll() is None:
                if player:
                    smoke.USER.PostMessageW(player, 0x10, 0, 0)
                try:
                    proc.wait(10)
                except subprocess.TimeoutExpired:
                    proc.terminate()
                    proc.wait()


if __name__ == "__main__":
    main()
