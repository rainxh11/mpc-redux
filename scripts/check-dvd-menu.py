"""Compare a two-button DVD menu with MPC-BE on a secondary display.

Uses the local DVD authoring tools described in check-dvd.py. All mouse and
keyboard messages go only to the test players, with no system input.
"""
import argparse
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile
import time

from smoke import ROOT, USER, check_display, dimensions, display_settings, wait_for, windows

dvd = runpy.run_path(str(Path(__file__).with_name("check-dvd.py")))
tool, pixels = dvd["tool"], dvd["pixels"]


def author_menu(root):
    boxes = ",drawbox=130:158:460:76:white:t=fill,drawbox=130:342:460:76:white:t=fill"
    for name, color in [("menu", "0x304050"), ("first", "0x802020"), ("second", "0x208020")]:
        source = f"color=c={color}:s=720x576:r=25:d=40"
        if name == "menu":
            source += boxes.replace("white", "0x506070")
        subprocess.run(["ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i", source,
                        "-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo:d=40",
                        "-target", "pal-dvd", "-aspect", "4:3", root / f"{name}.mpg"], check=True)
    subprocess.run(["ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i",
                    "color=black:s=720x576,format=rgb24" + boxes,
                    "-frames:v", "1", root / "highlight.png"], check=True)
    (root / "menu.xml").write_text(
        '<subpictures><stream><spu start="00:00:00.00" force="yes" transparent="black" '
        'highlight="highlight.png" select="highlight.png">'
        '<button name="first" x0="130" x1="590" y0="158" y1="234" down="second"/>'
        '<button name="second" x0="130" x1="590" y0="342" y1="418" up="first"/>'
        '</spu></stream></subpictures>')
    with (root / "menu.mpg").open("rb") as src, (root / "buttons.mpg").open("wb") as out:
        tool(root, "spumux", "menu.xml", stdin=src, stdout=out)
    (root / "disc.xml").write_text(
        '<dvdauthor dest="disc"><vmgm><fpc>jump titleset 1 menu;</fpc></vmgm>'
        '<titleset><menus><video format="pal" aspect="4:3"/><pgc entry="root">'
        '<pre>button=1024;</pre><vob file="buttons.mpg" pause="inf"/>'
        '<button name="first">jump title 1;</button><button name="second">jump title 2;</button>'
        '</pgc></menus><titles><video format="pal" aspect="4:3"/>'
        '<pgc><vob file="first.mpg"/></pgc><pgc><vob file="second.mpg"/></pgc>'
        '</titles></titleset></dvdauthor>')
    tool(root, "dvdauthor", "-x", "disc.xml")
    return root / "disc/VIDEO_TS/VIDEO_TS.IFO"


def exercise(folder, source, binary, redux):
    folder.mkdir()
    exe = folder / binary.name
    shutil.copy2(binary, exe)
    exe.with_suffix(".ini").write_text(
        f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}KeepHistory=0\nShowOSD=0\n"
        f"SnapShotPath={folder}\\\nSnapShotExt=.png\nSnapShotSubtitles=1\n"
        "WindowModeStartup=2\nSpecifiedWindowSize=1152;864\n"
        "[Video]\nVideoRenderer=3\n[DVD]\nStartMainTitle=0\n"
        '[Commands2]\nCommandMod0=933 3 7b "" 5 0 0 0\n', encoding="utf-16")
    env = dict(os.environ, TEMP=str(folder), TMP=str(folder), LOCALAPPDATA=str(folder))
    proc = subprocess.Popen([exe, "/new", source], env=env, cwd=folder)
    try:
        def find(cls):
            assert proc.poll() is None, proc.returncode
            return next((h for h, c, t in windows(proc.pid) if c == cls and "disc" in t), None)

        frame = wait_for(lambda: find("MPC-BE"), 15)
        ui = wait_for(lambda: find("Zed::Window")) if redux else frame
        check_display(ui, frame)
        time.sleep(2)

        def command(cmd):
            USER.PostMessageW(frame, 0x111, cmd, 0)
            time.sleep(.6)

        def key(vk, alt=False):
            msg = 0x104 if alt else 0x100
            flags = 1 | (USER.MapVirtualKeyW(vk, 0) << 16) | (int(alt) << 29)
            USER.PostMessageW(ui, msg, vk, flags)
            USER.PostMessageW(ui, msg + 1, vk, flags | 0xc0000000)
            time.sleep(.5)

        def snapshot(name, expected):
            check_display(ui, frame)
            command(996)
            path = wait_for(lambda: next(folder.glob("snapshot_dvd_*.png"), None), 4)

            def complete():
                try:
                    return path.read_bytes().endswith(b"IEND\xaeB`\x82")
                except PermissionError:
                    return False

            wait_for(complete)
            dest = folder / (name + ".png")
            path.rename(dest)
            # The MPEG-2 background can vary slightly between frames. Check
            # both button centers as well as the title's identifying color.
            data = subprocess.check_output(["ffmpeg", "-loglevel", "error", "-i", dest,
                                            "-vf", "scale=160:90", "-pix_fmt", "rgb24",
                                            "-f", "rawvideo", "-"])
            top, middle, bottom = [data[(160*y+80)*3:(160*y+81)*3] for y in (30, 45, 60)]
            red, green, blue = middle
            match = {
                "upper": min(top) > 185 and max(bottom) < 150,
                "lower": min(bottom) > 185 and max(top) < 150,
                "first": red > max(green, blue) + 55,
                "second": green > max(red, blue) + 55,
            }
            width, height, digest = pixels(dest)
            print(folder.name, name, (width, height), expected, digest[:16], flush=True)
            assert match[expected], (name, tuple(top), tuple(middle), tuple(bottom))

        def mouse(x, y, click=True):
            check_display(ui, frame)
            width, height = dimensions(ui)
            xy = round(width * x) | (round(height * y) << 16)
            for msg in ((0x200, 0x201, 0x202) if click else (0x200,)):
                USER.SendMessageW(ui, msg, int(msg == 0x201), xy)
            time.sleep(.9)

        def pointer(y, click=False):
            mouse(.5, y / 576, click)

        def choose(label):
            rows = dvd["buttons"](ui)
            row = next((r for r in rows if r["name"].startswith(label)), None)
            assert row, (label, [r["name"] for r in rows])
            assert 0 < row["x"] < 1 and 0 < row["y"] < 1, row
            mouse(row["x"], row["y"])

        initial = dimensions(ui)
        if redux:
            key(13)
        else:
            command(830)
        wait_for(lambda: dimensions(ui) != initial)
        time.sleep(.7)
        snapshot("menu", "upper")
        pointer(380)
        snapshot("hover", "lower")
        pointer(380, True)
        snapshot("second", "second")
        if redux:
            key(ord("R"), alt=True)
        else:
            command(924)
        time.sleep(.7)
        snapshot("root", "upper")
        if redux:
            key(0x28, alt=True)
        else:
            command(932)
        snapshot("down", "lower")
        if redux:
            key(0x26, alt=True)
        else:
            # Stock MPC-BE compares the Up command with a string resource.
            # Use its actual first button for the expected highlight.
            pointer(196)
        snapshot("up", "upper")
        if redux:
            key(0x7b)  # F12 mapped to Activate in this temporary profile.
        else:
            command(933)
        time.sleep(.7)
        snapshot("activated", "first")
        if redux:
            command(949)
            choose("DVD navigation")
            choose("Root menu")
            snapshot("panel-root", "upper")
            key(13)
            wait_for(lambda: dimensions(ui) == initial)
            time.sleep(.7)
            pointer(380)
            snapshot("window-hover", "lower")
            pointer(380, True)
            snapshot("window-play", "second")
            # Outside a DVD button the ordinary mouse-down path must still
            # toggle playback before release, including on the second title.
            for expected in ("Play", "Pause"):
                check_display(ui, frame)
                width, height = dimensions(ui)
                xy = width // 2 | ((height // 2) << 16)
                USER.SendMessageW(ui, 0x200, 0, xy)
                USER.SendMessageW(ui, 0x201, 1, xy)
                try:
                    time.sleep(.15)
                    labels = [r["name"] for r in dvd["buttons"](ui)]
                    assert expected in labels, (expected, labels)
                finally:
                    USER.SendMessageW(ui, 0x202, 0, xy)
                time.sleep(.6)
            print("DVD title playback toggled on both presses before release.")
        USER.PostMessageW(ui, 16, 0, 0)
        assert proc.wait(12) == 0
    finally:
        if proc.poll() is None:
            print(windows(proc.pid))
            proc.terminate()
            proc.wait()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--reference", type=Path, default=ROOT / ".cache/baseline.exe")
    args = parser.parse_args()
    os.environ["MPC_TEST_SECONDARY"] = "1"
    with tempfile.TemporaryDirectory(prefix="redux-disc-menu-") as tmp:
        root = Path(tmp)
        source = author_menu(root)
        exercise(root / "reference", source, args.reference.resolve(), False)
        exercise(root / "redux", source, ROOT / "target/player/MPC-REDUX.exe", True)
        for name in ("second.png", "activated.png"):
            assert pixels(root / "reference" / name) == pixels(root / "redux" / name), name
        print("Both fullscreen titles match MPC-BE. DVD menu input passed.")


if __name__ == "__main__":
    main()
