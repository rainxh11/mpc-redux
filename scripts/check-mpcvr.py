"""Exercise the selected renderer with an isolated player and no registry changes."""
import argparse
import ctypes as c
from ctypes import wintypes as w
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

from smoke import ROOT, USER, check_display, display_settings, wait_for, windows


def renderer_module(process, frame):
    # VRWindow belongs to the active MPC renderer. Merely finding the AX in
    # the module list could also mean that the settings availability probe ran.
    modules = []

    @c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    def visit(hwnd, _):
        name = c.create_unicode_buffer(128)
        USER.GetClassNameW(hwnd, name, len(name))
        if name.value == "VRWindow":
            USER.GetClassLongPtrW.restype = w.HMODULE
            module = USER.GetClassLongPtrW(hwnd, -16)  # GCLP_HMODULE
            path = c.create_unicode_buffer(32768)
            if module and c.windll.psapi.GetModuleFileNameExW(
                    w.HANDLE(int(process._handle)), w.HMODULE(module), path, len(path)):
                modules.append(Path(path.value))
        return True

    USER.EnumChildWindows(frame, visit, 0)
    return next(iter(modules), None)


def run(folder, player, expect_private, sample):
    exe = folder / "MPC-REDUX.exe"
    shutil.copyfile(player, exe)
    movie = sample.resolve(strict=True) if sample else folder / "pattern.mkv"
    if not sample:
        subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i",
                        "color=c=lime:size=640x360:rate=24:duration=45",
                        "-an", "-c:v", "libx264", "-preset", "ultrafast", str(movie)], check=True)
    exe.with_suffix(".ini").write_text(
        f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}KeepHistory=0\nShowOSD=0\n"
        f"SnapShotPath={folder}\\\nSnapShotExt=.png\nUpdaterAutoCheck=0\n"
        "WindowModeStartup=2\nSpecifiedWindowSize=800;450\n[Video]\nVideoRenderer=5\n",
        encoding="utf-16")
    env = dict(os.environ, LOCALAPPDATA=str(folder), APPDATA=str(folder), TEMP=str(folder), TMP=str(folder))
    env.pop("MPC_REDUX_CONFIG_DIR", None)  # The adjacent INI selects renderer 5.
    start = ["/start", "15000"] if sample else []
    proc = subprocess.Popen([exe, "/new", *start, movie], cwd=folder, env=env)
    try:
        def find(cls):
            assert proc.poll() is None, proc.returncode
            return next((h for h, name, title in windows(proc.pid)
                         if name == cls and movie.name in title), None)

        frame = wait_for(lambda: find("MPC-BE"), 20)
        ui = wait_for(lambda: find("Zed::Window"))
        check_display(ui, frame)
        module = wait_for(lambda: renderer_module(proc, frame))
        print("Active renderer:", module, flush=True)
        private = folder / "MPC-REDUX/Filters/0.11.1.2636/MpcVideoRenderer64.ax"
        if private.exists() or expect_private:
            assert private.samefile(module)
            for path in (private, private.with_suffix(".manifest")):
                assert path.read_bytes() == (ROOT / "mpc-filters" / path.name).read_bytes()

        time.sleep(1)
        assert USER.PostMessageW(frame, 0x111, 996, 0)  # ID_FILE_AUTOSAVE_DISPLAY
        image = wait_for(lambda: next(folder.glob("*_snapshot_*.png"), None))

        def complete():
            try:
                return image.read_bytes().endswith(b"IEND\xaeB\x60\x82")
            except PermissionError:
                return False

        wait_for(complete)
        rgb = subprocess.check_output(["ffmpeg", "-v", "error", "-i", str(image),
                                       "-vf", "scale=64:36", "-pix_fmt", "rgb24",
                                       "-f", "rawvideo", "-"])
        if sample:
            assert max(rgb) - min(rgb) > 20, "Blank displayed frame"
        else:
            # Sample across the picture so a statistics overlay cannot hide
            # the only pixel checked. Letterbox bars are outside this region.
            pixels = rgb[9 * 64 * 3:27 * 64 * 3]
            green = sum(g > 120 and g > max(r, b) + 80
                        for r, g, b in zip(pixels[::3], pixels[1::3], pixels[2::3]))
            assert green > 64 * 9, f"Expected a green picture, got {green} green pixels"
        USER.PostMessageW(ui, 16, 0, 0)
        assert proc.wait(15) == 0
        assert "VideoRenderer=5" in exe.with_suffix(".ini").read_text(encoding="utf-8-sig").splitlines()
        print("Verified displayed frame and saved renderer for", movie.name)
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait()
            time.sleep(.5)  # Windows may still be releasing the executable mapping.


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--player", type=Path, default=ROOT / "target/player/MPC-REDUX.exe")
    parser.add_argument("--sample", type=Path, help="Check a sample with visible content at 16 seconds")
    parser.add_argument("--expect-private", action="store_true",
                        help="Require the embedded copy on a PC without a registered renderer")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="redux-mpcvr-") as temp:
        run(Path(temp), args.player, args.expect_private, args.sample)
