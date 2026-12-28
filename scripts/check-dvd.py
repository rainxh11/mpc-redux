"""Check DVD audio and subpicture selection with an authored local DVD.

Requires ffmpeg and WSL Ubuntu with dvdauthor and spumux on PATH, or their
unpacked Ubuntu package in .cache/dvd-tools/root. No physical drive is used.
"""
import argparse
import json
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile
import time

from smoke import ROOT, USER, check_display, dimensions, display_settings, wait_for, windows

pixels = runpy.run_path(str(Path(__file__).with_name("compare-subtitles.py")))["pixels"]
CHOICES = ("English", "French", "Off", "English-again")
SHORTCUTS = {"Next": ("S", "French"), "Hide": ("W", "Off"), "Restore": ("W", "French")}


def author(root):
    def tool(name, *args, **io):
        binary = ROOT / ".cache/dvd-tools/root/usr/bin" / name
        if binary.exists():
            binary = subprocess.check_output(
                ["wsl", "-d", "Ubuntu", "--exec", "wslpath", "-u", str(binary)], text=True).strip()
        else:
            binary = name
        subprocess.run(["wsl", "-d", "Ubuntu", "--cd", str(root), "--exec", "env",
                        "VIDEO_FORMAT=PAL", binary, *args], check=True, **io)

    subprocess.run(["ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i",
                    "color=c=0x203040:s=720x576:r=25:d=100", "-f", "lavfi", "-i",
                    "anullsrc=r=48000:cl=stereo:d=100", "-map", "0:v", "-map", "1:a", "-map",
                    "1:a", "-target", "pal-dvd", "-aspect", "4:3", "-c:a", "ac3",
                    "-ac:a:1", "1", "-b:a", "192k", root / "blank.mpg"], check=True)
    source = root / "blank.mpg"
    for i, color in enumerate(["yellow", "cyan"]):
        subprocess.run(["ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i",
                        f"color=c={color}:size=96x32,format=rgb24", "-frames:v", "1",
                        root / f"{i}.png"], check=True)
        # Repeat the bitmap so the decoder receives a new packet after each
        # stream switch. A single long cue may have passed before selection.
        cues = "".join(
            f'<spu start="00:{s//60:02}:{s%60:02}.00" end="00:{s//60:02}:{s%60:02}.99" '
            f'image="{i}.png" xoffset="{166+i*232}" yoffset="450" />' for s in range(96))
        (root / "sub.xml").write_text(f"<subpictures><stream>{cues}</stream></subpictures>")
        dest = root / f"sub{i}.mpg"
        with source.open("rb") as src, dest.open("wb") as out:
            tool("spumux", "-s", str(i), "sub.xml", stdin=src, stdout=out)
        source = dest
    (root / "disc.xml").write_text(
        '<dvdauthor dest="disc"><vmgm/><titleset><titles><video format="pal" aspect="4:3"/>'
        '<audio format="ac3" lang="en"/><audio format="ac3" lang="fr"/>'
        '<subpicture lang="en"/><subpicture lang="fr"/>'
        '<pgc><vob file="sub1.mpg" chapters="0,50"/></pgc></titles></titleset></dvdauthor>')
    tool("dvdauthor", "-x", "disc.xml")
    return root / "disc/VIDEO_TS/VIDEO_TS.IFO"


def buttons(hwnd):
    script = r"""
    $ErrorActionPreference = "Stop"
    [Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false)
    Add-Type -AssemblyName UIAutomationClient
    $root = [System.Windows.Automation.AutomationElement]::FromHandle([IntPtr]HWND)
    $items = $root.FindAll([System.Windows.Automation.TreeScope]::Descendants,
        [System.Windows.Automation.Condition]::TrueCondition)
    $bounds = $root.Current.BoundingRectangle
    $rows = foreach ($item in $items) {
        $row = $item.Current
        $r = $row.BoundingRectangle
        if ($row.Name -and !$r.IsEmpty) {
            [pscustomobject]@{
                name = $row.Name
                x = ($r.X+$r.Width/2-$bounds.X)/$bounds.Width
                y = ($r.Y+$r.Height/2-$bounds.Y)/$bounds.Height
                selected = $item.GetCurrentPropertyValue([System.Windows.Automation.SelectionItemPattern]::IsSelectedProperty)
            }
        }
    }
    ConvertTo-Json -InputObject @($rows) -Compress
    """
    return json.loads(subprocess.check_output(
        ["powershell.exe", "-NoProfile", "-NonInteractive", "-Command",
         script.replace("HWND", str(hwnd))], encoding="utf-8", timeout=10))


def exercise(folder, source, binary, redux):
    folder.mkdir()
    exe = folder / binary.name
    shutil.copy2(binary, exe)
    exe.with_suffix(".ini").write_text(
        f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}KeepHistory=0\nShowOSD=0\n"
        f"SnapShotPath={folder}\\\nSnapShotExt=.png\nSnapShotSubtitles=1\n"
        "WindowModeStartup=2\nSpecifiedWindowSize=1152;864\n"
        "[Video]\nVideoRenderer=3\n[DVD]\nStartMainTitle=1\n", encoding="utf-16")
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

        def key(vk):
            USER.PostMessageW(ui, 0x100, vk, 1)
            USER.PostMessageW(ui, 0x101, vk, 0xc0000001)
            time.sleep(.5)

        def choose(audio, target, expected):
            command(1000 if audio else 1001)
            tracks = [row for row in buttons(ui) if row["name"].startswith(("Off", "English", "French"))]
            names = [row["name"] for row in tracks]
            if audio:
                assert len(names) == 2 and "2 ch" in names[0] and "1 ch" in names[1], names
            else:
                assert names == ["Off", "English", "French"], names
            selected = [row["name"].split()[0] for row in tracks if row["selected"]]
            assert selected == [expected], (expected, tracks)
            print("Audio" if audio else "Subtitles", expected, "->", target)
            row = next(row for row in tracks if row["name"].startswith(target))
            # UIA reports screen coordinates at a different DPI on mixed-DPI
            # systems. Map normalized bounds back to the test window only.
            width, height = dimensions(ui)
            xy = round(row["x"] * width) | (round(row["y"] * height) << 16)
            check_display(ui, frame)
            for msg in (0x200, 0x201, 0x202):
                USER.SendMessageW(ui, msg, int(msg == 0x201), xy)

        initial = dimensions(ui)
        if redux:
            key(13)
        else:
            command(830)
        wait_for(lambda: dimensions(ui) != initial)
        previous = "Off"
        for name in (*CHOICES, *(SHORTCUTS if redux else ())):
            check_display(ui, frame)
            if name in SHORTCUTS:
                key(ord(SHORTCUTS[name][0]))
            elif redux:
                target = name.split("-")[0]
                choose(False, target, previous)
                previous = target
            else:
                # MPC-BE cycles from disabled to the two languages, then Off.
                command(954)
            # Flush video and subpicture samples queued before selection.
            command(900)
            time.sleep(1.7)
            command(996)
            path = wait_for(lambda: next(folder.glob("snapshot_dvd_*.png"), None))
            def complete():
                try:
                    return path.read_bytes().endswith(b"IEND\xaeB`\x82")
                except PermissionError:
                    return False
            wait_for(complete)
            dest = folder / (name + ".png")
            path.rename(dest)
            print(name, pixels(dest)[2][:16])
        if redux:
            for target, expected in [("French", "English"), ("English", "French"), ("English", "English")]:
                choose(True, target, expected)
                time.sleep(.7)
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
    with tempfile.TemporaryDirectory(prefix="redux-dvd-") as tmp:
        root = Path(tmp)
        source = author(root)
        exercise(root / "reference", source, args.reference.resolve(), False)
        reference = [pixels(root / f"reference/{name}.png") for name in CHOICES]
        assert len(set(reference[:3])) == 3 and reference[0] == reference[3], reference
        exercise(root / "redux", source.parent.parent, ROOT / "target/player/MPC-REDUX.exe", True)
        for name in (*CHOICES, *SHORTCUTS):
            expected = SHORTCUTS[name][1] if name in SHORTCUTS else name
            assert pixels(root / f"reference/{expected}.png") == pixels(root / f"redux/{name}.png"), name
        print("All seven fullscreen DVD frames matched MPC-BE. Audio and subtitle selections passed.")


if __name__ == "__main__":
    main()
