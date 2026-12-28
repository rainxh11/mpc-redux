"""Exercise recent files and favorites on a connected secondary display.

The temporary profile contains only synthetic local media and library records.
Messages target the test player's own windows; the desktop pointer and clipboard
are not changed. Set MPC_TEST_SECONDARY=1 before running.
"""
import ctypes
import ctypes.wintypes as win
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

from smoke import ROOT, USER, buttons, check_display, dimensions, display_settings, secondary_display, wait_for, windows

USER.GetWindow.argtypes = [win.HWND, win.UINT]
USER.GetWindow.restype = win.HWND


def entries(records):
    # Native HistoryFile.cpp consumes numbered UTF-8 sections.
    return "; MPC-BE session fixture\n" + "".join(
        f"\n[{i:03}]\nPath={path}\nTitle={title}\n" + extra
        for i, (title, path, extra) in enumerate(records, 1)
    )


def exercise(root, media, populated):
    app = root / ("populated" if populated else "empty")
    app.mkdir()
    exe = app / "MPC-REDUX.exe"
    shutil.copy2(ROOT / "target/player/MPC-REDUX.exe", exe)
    exe.with_suffix(".ini").write_text(
        f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}"
        f"KeepHistory={int(populated)}\nRecentFilesNumber=20\nRecentFilesMenuEllipsis=0\nShowOSD=0\n"
        "WindowModeStartup=2\nSpecifiedWindowSize=1152;864\n[Video]\nVideoRenderer=5\n",
        encoding="utf-16")
    if populated:
        (app / "history.mpc_lst").write_text(entries([
            ("Recent Alpha", media["recent"], "Position=00:00:03\n"),
            ("Recent Beta", media["second"], ""),
        ]), encoding="utf-8-sig")
        (app / "favorites.mpc_lst").write_text(entries([
            ("Favorite Alpha", media["favorite"], "Position=00:00:04\n"),
            ("Favorite DVD", media["dvd"], "DVDId=0000000000000001\nDVDPosition=01,00:00:02\n"),
        ]), encoding="utf-8-sig")
    env = dict(os.environ, TEMP=str(app), TMP=str(app), LOCALAPPDATA=str(app))
    proc = subprocess.Popen([str(exe), "/new", str(media["current"])], cwd=app, env=env)
    try:
        def find(cls, title=""):
            assert proc.poll() is None, f"Player exited: {proc.returncode}"
            return next((h for h, c, t in windows(proc.pid) if c == cls and title in t), None)

        frame = wait_for(lambda: find("MPC-BE"), 25)
        ui = wait_for(lambda: find("Zed::Window", media["current"].name), 25)
        check_display(frame, ui)
        time.sleep(.8)

        def names(window=ui):
            check_display(window)
            return [r["name"] for r in buttons(window)]

        def shown(label, window=ui):
            return wait_for(lambda: next((r for r in buttons(window)
                            if r["name"] == label or r["name"].startswith(label + " · ")), None), 12)

        def press(label, window=ui):
            check_display(window)
            item = shown(label, window)
            width, height = dimensions(window)
            x, y = round(width * item["x"]), round(height * item["y"])
            assert 0 <= x < width and 0 <= y < height, (label, item)
            point = x | (y << 16)
            for msg in (0x200, 0x201, 0x202):
                USER.PostMessageW(window, msg, int(msg == 0x201), point)
            time.sleep(.4)

        def key(vk):
            check_display(ui)
            scan = USER.MapVirtualKeyW(vk, 0) << 16
            USER.PostMessageW(ui, 0x100, vk, 1 | scan)
            USER.PostMessageW(ui, 0x101, vk, 0xc0000001 | scan)

        def command(value):
            check_display(frame, ui)
            USER.PostMessageW(frame, 0x111, value, 0)

        def quick(value, title):
            command(value)
            shown(title)
            assert not find("Zed::Window", "Playback library"), (value, windows(proc.pid))

        def close_menu(title):
            key(27)
            wait_for(lambda: title not in names())

        def library(tab):
            child = wait_for(lambda: find("Zed::Window", "Playback library"), 8)
            check_display(ui, child)
            assert USER.GetWindow(child, 4) == ui, ("library owner", child, ui)
            def selected():
                return any(r["name"] == tab and r["selected"] is True for r in buttons(child))
            wait_for(selected, 8)
            return child

        def close_library(child):
            USER.PostMessageW(child, 0x10, 0, 0)
            wait_for(lambda: not USER.IsWindow(child))

        quick(1006, "Recent files")
        shown("History")
        if populated:
            shown(str(media["recent"]))
            shown(str(media["second"]))
            shown("Clear history")
            before = names()
            assert before.index(str(media["recent"])) < before.index(str(media["second"])), before
            press("Clear history")
            shown("Clear history?")
            press("Cancel")
            shown("Recent files")
            shown(str(media["recent"]))
            shown(str(media["second"]))
        else:
            shown("No playback history yet.")
            assert not any(n == "Clear history" or n.startswith("Clear history · ") for n in names())
        press("History")
        close_library(library("History"))
        command(1018)
        close_library(library("History"))

        quick(936, "Favorites")
        shown("Add favorite")  # Loaded fixture enables this action.
        shown("Organize favorites")
        if populated:
            shown("Favorite files")
            shown("Favorite DVDs")
            shown("Favorite Alpha")
            shown("Favorite DVD")
            before = names()
            assert before.index("Favorite files") < before.index("Favorite DVDs"), before
        else:
            shown("No favorites yet.")
        press("Organize favorites")
        close_library(library("Favorite files"))
        command(937)
        close_library(library("Favorite files"))

        if populated:
            quick(936, "Favorites")
            press("Favorite Alpha")
            wait_for(lambda: find("Zed::Window", media["favorite"].name), 20)
            quick(1006, "Recent files")
            shown(str(media["recent"]))
            press(str(media["recent"]))
            wait_for(lambda: find("Zed::Window", media["recent"].name), 20)
            quick(1006, "Recent files")
            close_menu("Recent files")
            assert not find("Zed::Window", "Playback library")
        USER.PostMessageW(ui, 0x10, 0, 0)
        assert proc.wait(15) == 0
        print("Populated" if populated else "Empty", "quick menus and full library checks passed")
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait()


def main():
    if os.environ.get("MPC_TEST_SECONDARY") != "1":
        raise SystemExit("MPC_TEST_SECONDARY=1 and a connected secondary display are required")
    secondary_display()  # Fail before generating media or launching a player.
    with tempfile.TemporaryDirectory(prefix="redux-quick-library-") as temp:
        root = Path(temp)
        media = {name: root / f"{name}.mkv" for name in ("current", "recent", "second", "favorite", "dvd")}
        subprocess.run(["ffmpeg", "-y", "-v", "error", "-f", "lavfi", "-i",
                        "color=c=0x203040:size=640x360:rate=24:duration=60", "-an",
                        "-c:v", "libx264", "-preset", "ultrafast", str(media["current"])], check=True)
        for name in ("recent", "second", "favorite", "dvd"):
            shutil.copyfile(media["current"], media[name])
        exercise(root, media, True)
        exercise(root, media, False)


if __name__ == "__main__":
    main()
