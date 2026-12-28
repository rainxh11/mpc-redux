"""Compare native appearance settings on the real GPUI window. Requires Windows and ffmpeg."""
import argparse
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile
import time

from smoke import ROOT, USER, check_display, display_settings, dimensions, wait_for, windows

capture = runpy.run_path(str(Path(__file__).with_name("check-startup.py")))["capture"]


def theme_pixels(glyph, title):
    # Windows capture provides BGR. The fixture contains only black frames.
    glyph = [p for _, _, p in glyph]
    title = [p for _, _, p in title]
    red = sum(r > 175 and r > max(b, g) + 80 for b, g, r in glyph)
    green = sum(g > 90 and g > max(b, r) + 50 for b, g, r in glyph)
    light = sum(min(p) > 200 for p in title) / len(title)
    return red, green, light


def check(exe, settings, clips=(), *, header=False, interface=False):
    app = exe.parent
    exe.with_suffix(".ini").write_text(
        f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}KeepHistory=0\nShowOSD=0\n"
        "WindowModeStartup=2\nSpecifiedWindowSize=1298;729\n"
        f"{settings}\n[Video]\nVideoRenderer=5\n"
        '[Commands2]\nCommandMod0=824 3 7b "" 5 0 0 0\n', encoding="utf-16")
    prefs = app / "MPC-REDUX" / "appearance.json"
    prefs.parent.mkdir(exist_ok=True)
    prefs.write_text('{"appearance":{"color_mode":"dark","use_interface_overrides":true}}', encoding="utf-8")
    env = dict(os.environ, TEMP=str(app), TMP=str(app), LOCALAPPDATA=str(app))
    proc = subprocess.Popen([exe, "/new", *clips], cwd=app, env=env)
    try:
        def find(cls, name=""):
            assert proc.poll() is None, proc.returncode
            return next((h for h, c, t in windows(proc.pid) if c == cls and name in t), None)

        ui = wait_for(lambda: find("Zed::Window", clips[0].name if clips else "MPC-REDUX"), 25)
        time.sleep(.8)
        check_display(ui)
        if clips:
            USER.PostMessageW(wait_for(lambda: find("MPC-BE")), 0x111, 888, 0)
            time.sleep(.5)
        width, height = dimensions(ui)
        scale = USER.GetDpiForWindow(ui) / 96
        if width / scale < 800 or height / scale < 400:
            assert USER.SetWindowPos(ui, 0, 0, 0, round(960 * scale), round(540 * scale), 0x16)
            time.sleep(.6)
            width, height = dimensions(ui)
        assert width / scale >= 800 and height / scale >= 400, (width, height, scale)
        pixels = capture(ui, width, height)

        def region(left, top, right, bottom, anchor):
            for y in range(anchor + round(top * scale), anchor + round(bottom * scale)):
                for x in range(width // 2 + round(left * scale), width // 2 + round(right * scale)):
                    i = 4 * (y * width + x)
                    yield x, y, pixels[i:i+3]

        if interface:
            # Only the central Play glyph and the empty part of the title
            # strip. Avoid time labels, the seekbar, and caption buttons.
            result = theme_pixels(region(-22, -69, 22, -8, height),
                                  region(90, 6, 155, 40, 0))
        elif header:
            # The tagged fixture has a long filename and a short season title.
            # Read the two text bands on black, clear of the window buttons.
            def band(top, bottom):
                samples = [(x, y, min(p)) for x, y, p in
                           region(-width / (2 * scale) + 20, top, 0, bottom, 0) if min(p) > 90]
                assert samples, (top, bottom)
                xs, ys, intensity = zip(*samples)
                return (round((max(xs) - min(xs)) / scale), max(intensity), min(ys), max(ys))
            result = band(3, 25), band(26, 46)
        elif not clips:
            # Stay above the heading even when the logo is disabled.
            logo = list(region(-60, -120, 60, -50, height // 2))
            result = (sum(max(p) > 80 for _, _, p in logo),
                      sum(min(b, r) > 210 and g < 40 for _, _, (b, g, r) in logo),
                      sum(g > 210 and max(r, b) < 40 for _, _, (b, g, r) in logo))
        else:
            play = [x for x, y, p in region(-30, -69, 30, -8, height) if min(p) > 190]
            assert play, "Expected a visible central play button"
            USER.PostMessageW(ui, 0x100, 0x7B, 1)  # Playlist rebound to F12
            time.sleep(.6)
            pixels = capture(ui, width, height)
            # Measure the second filename, excluding the heading and durations.
            text = [y for x, y, p in region(-250, 18, 80, 98, height // 2) if min(p) > 175]
            assert text, "Expected a visible second playlist entry"
            result = (max(play) - min(play) + 1, max(text) - min(text) + 1)
        USER.PostMessageW(ui, 16, 0, 0)
        assert proc.wait(15) == 0
        return result
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, default=ROOT / "target/player/MPC-REDUX.exe")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="redux-appearance-") as tmp:
        app = Path(tmp)
        exe = app / "MPC-REDUX.exe"
        shutil.copy2(args.exe, exe)
        builtin = check(exe, "LogoID2=210")
        blank = check(exe, "LogoID2=209")
        missing = "LogoID2=210\nLogoExt=1\nLogoFile=missing.png"
        fallback = check(exe, missing)
        custom = app / "custom logo.png"
        for name, color in [(custom, "magenta"), (app / "logo.bmp", "lime")]:
            subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i",
                            f"color=c={color}:s=960x480", "-frames:v", "1",
                            "-update", "1", str(name)], check=True)
        folder = check(exe, missing)
        external = check(exe, f"LogoExt=1\nLogoFile={custom}")
        print("Logo pixels (bright, magenta, green)", builtin, blank, fallback, folder, external)
        clips = [app / "first.mkv", app / "Second playlist entry.mkv"]
        subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i",
                        "color=black:size=1280x720:rate=24:duration=30", "-an",
                        "-c:v", "libx264", "-preset", "ultrafast", str(clips[0])], check=True)
        shutil.copyfile(*clips)
        episode = app / "Series S02E02 - Second episode (1080p).mkv"
        subprocess.run(["ffmpeg", "-v", "error", "-i", str(clips[0]), "-c", "copy",
                        "-metadata", "title=Season two", str(episode)], check=True)
        primary, detail = check(exe, "", [episode], header=True)
        print("Playback header (width, brightness, top, bottom)", primary, detail)
        assert primary[0] > 240 and 45 < detail[0] < 100
        assert primary[1] > 230 and 140 < detail[1] < 220
        assert primary[3] < detail[2]
        original = check(exe, "", clips, interface=True)
        custom_colors = check(exe, "[Theme]\nDarkTitle=0\nToolbarColorFace=0x0000FF\n"
                                   "ToolbarColorOutline=0x00FF00", clips, interface=True)
        print("Play face, outline and light header coverage", original, custom_colors)
        assert original[:2] == (0, 0) and original[2] < 0.05
        assert custom_colors[0] > 20 and custom_colors[1] > 5 and custom_colors[2] > 0.90
        base = check(exe, "ToolbarSize=24\nPlaylistFontPercent=100", clips)
        large = check(exe, "ToolbarSize=48\nPlaylistFontPercent=200", clips)
        print("Play glyph width and playlist text height in pixels", base, large)
        assert builtin[0] > 500 and blank[0] == 0 and fallback == builtin
        assert folder[2] > 1500 and external[1] > 1500 and external[2] == 0
        assert large[0] > 1.4 * base[0] and large[1] > 1.5 * base[1]


if __name__ == "__main__":
    main()
