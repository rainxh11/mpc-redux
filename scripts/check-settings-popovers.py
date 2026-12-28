"""Exercise Settings in a disposable Windows profile on the secondary display.

Run after scripts/build.ps1. Requires ffmpeg for lossless client-area captures.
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

from smoke import (ROOT, USER, buttons, check_display, dimensions, display_settings, mouse_back,
                   secondary_display, wait_for, windows)

capture = runpy.run_path(str(ROOT / "scripts/check-startup.py"))["capture"]
CASES = {
    "select": ("MPC Audio Renderer", "Sound device"),
    "filter": ("Default text encoding", "Default text encoding"),
    "confirm": ("Clear history", "Clear history"),
    "color": ("Subtitle colors", "Primary color"),
    "number": ("Archive playback", "Buffer duration (seconds)"),
    "path": ("Downloads", "Download folder"),
    "font": ("Subtitle font", "Font family"),
    "slider": ("Color correction", "Hue"),
}


def row(rows, name):
    return next((r for r in rows if r["name"] == name or r["name"].startswith(name + " · ")), None)


def click(hwnd, item):
    check_display(hwnd)
    assert item and 0 < item["x"] < 1 and 0 < item["y"] < 1, item
    width, height = dimensions(hwnd)
    point = round(item["x"] * width) | (round(item["y"] * height) << 16)
    for message in (0x200, 0x201, 0x202):
        assert USER.PostMessageW(hwnd, message, int(message == 0x201), point)
    time.sleep(.18)


def key(hwnd, vk):
    check_display(hwnd)
    scan = USER.MapVirtualKeyW(vk, 0) << 16
    assert USER.PostMessageW(hwnd, 0x100, vk, 1 | scan)
    assert USER.PostMessageW(hwnd, 0x101, vk, 0xc0000001 | scan)


def screenshot(hwnd, destination):
    check_display(hwnd)
    width, height = dimensions(hwnd)
    assert USER.PostMessageW(hwnd, 0x200, 0, 4 | (height // 2 << 16))
    time.sleep(.25)
    # PrintWindow reads only the Settings client, even if it is obscured.
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-f", "rawvideo",
                    "-pixel_format", "bgr0", "-video_size", f"{width}x{height}",
                    "-i", "-", "-frames:v", "1", "-update", "1", str(destination)],
                   input=capture(hwnd, width, height), check=True, timeout=15)
    print("Captured", destination, width, height, flush=True)


def check_settings(hwnd, args):
    check_display(hwnd)
    area = secondary_display()[1].work
    scale = USER.GetDpiForWindow(hwnd) / 96
    width = min(round(args.width * scale), area.right - area.left - 32)
    height = min(round(args.height * scale), area.bottom - area.top - 32)
    assert width >= 640 * scale and height >= 500 * scale, "Secondary display too small"
    assert USER.SetWindowPos(hwnd, 0, (area.left + area.right - width) // 2,
                             (area.top + area.bottom - height) // 2, width, height, 0x14)
    time.sleep(.45)

    def read():
        check_display(hwnd)
        return buttons(hwnd)

    def find(label):
        return wait_for(lambda: row(read(), label))

    rows = wait_for(lambda: entries if row(entries := read(), "Search all settings") else None)
    if not row(rows, "Color mode"):
        click(hwnd, row(rows, "Appearance"))
        rows = read()
    assert all(row(rows, label) for label in ("Light", "Dark", "System", "Advanced"))
    if "appearance" in args.only:
        screenshot(hwnd, args.output / "appearance.png")
    if "sections" in args.only:
        click(hwnd, find("Audio"))
        click(hwnd, find("Choose section"))
        find("All sections")
        screenshot(hwnd, args.output / "sections.png")
        mouse_back(hwnd)
        wait_for(lambda: not row(read(), "All sections"))

    for name in args.only:
        if name in {"appearance", "sections"}:
            continue
        query, label = CASES[name]
        click(hwnd, find("Search all settings"))
        for char in query:
            assert USER.PostMessageW(hwnd, 0x102, ord(char), 1)
        trigger = find(label)
        if name == "select":
            selected = trigger["name"].split(" · ", 1)[1]
        click(hwnd, trigger)
        expected = {"filter": "Filter choices", "confirm": "Confirm"}.get(name, "Save")
        if name == "select":
            expected = selected
        rows = wait_for(lambda: entries if row(entries := read(), expected) else None)
        # Opening an editor should leave its result and global query in place.
        assert row(rows, "Clear global search") and row(rows, label), name
        assert not row(rows, "Back"), name
        if name == "number":
            assert row(rows, "Increase " + label) and row(rows, "Decrease " + label)
        if name == "color":
            assert row(rows, "Color wheel")
            click(hwnd, row(rows, "#0088FF"))
        if name == "font":
            assert any(r["name"].startswith("Use ") for r in rows)
        if name == "path":
            assert row(rows, "Browse for Download folder")
        if name == "slider":
            assert any(r["kind"] == "ControlType.Slider" for r in rows)
        screenshot(hwnd, args.output / f"{name}.png")
        if name in ("select", "color", "number"):
            mouse_back(hwnd)
        else:
            key(hwnd, 0x1b)
        rows = wait_for(lambda: entries if not row(entries := read(), expected) else None)
        assert row(rows, label) and row(rows, "Clear global search"), f"Closing lost the {label} result"
        assert row(rows, label)["name"] == trigger["name"], "Cancel applied an edit"
        if name == "select":
            mouse_back(hwnd)
            wait_for(lambda: not row(read(), "Clear global search"))
            mouse_back(hwnd)
            assert row(read(), "Search all settings"), "Mouse Back closed root Settings"
        else:
            click(hwnd, row(rows, "Clear global search"))


def exercise(root, args):
    exe = root / "MPC-REDUX.exe"
    shutil.copy2(args.exe, exe)
    exe.with_suffix(".ini").write_text(
        f"; MPC-BE\n[Audio]\nMute=1\n[Settings]\n{display_settings()}"
        "KeepHistory=0\nShowOSD=0\nWindowModeStartup=2\nSpecifiedWindowSize=1400;800\n"
        "[Settings\\Updater]\nUpdaterAutoCheck=0\n[WebServer]\nEnableWebServer=0\n",
        encoding="utf-16")
    prefs = root / "MPC-REDUX"
    prefs.mkdir()
    (prefs / "appearance.json").write_text(json.dumps({"appearance": {
        "palette": args.palette, "color_mode": args.mode, "reduce_motion": True,
        "reduce_transparency": True}}), encoding="utf-8")
    (prefs / "downloads.json").write_text(json.dumps({"folder": r"C:\Media\Downloads"}),
                                          encoding="utf-8")
    env = {k: v for k, v in os.environ.items() if not k.upper().startswith("MPC_REDUX_")}
    env.update(APPDATA=str(root), LOCALAPPDATA=str(root), TEMP=str(root), TMP=str(root))
    proc = subprocess.Popen([exe, "/new"], cwd=root, env=env)
    try:
        def find(title):
            assert proc.poll() is None, proc.returncode
            return next((h for h, cls, name in windows(proc.pid)
                         if cls == "Zed::Window" and name == title), None)

        player = wait_for(lambda: find("MPC-REDUX"), 25)
        check_display(player)
        click(player, wait_for(lambda: row(buttons(player), "Settings")))
        dialog = wait_for(lambda: find("Settings"))
        check_settings(dialog, args)
        assert USER.PostMessageW(dialog, 0x10, 0, 0)
        wait_for(lambda: not USER.IsWindow(dialog))
        assert USER.PostMessageW(player, 0x10, 0, 0)
        assert proc.wait(15) == 0
    finally:
        if proc.poll() is None:
            proc.terminate()
            proc.wait()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, default=ROOT / "target/player/MPC-REDUX.exe")
    parser.add_argument("--output", type=Path, default=ROOT / ".cache/settings-popovers")
    parser.add_argument("--width", type=int, default=850)
    parser.add_argument("--height", type=int, default=720)
    parser.add_argument("--palette", default="canopy")
    parser.add_argument("--mode", choices=["light", "dark", "system"], default="dark")
    cases = ["appearance", "sections", *CASES]
    parser.add_argument("--only", nargs="+", choices=cases, default=cases)
    args = parser.parse_args()
    os.environ["MPC_TEST_SECONDARY"] = "1"
    secondary_display()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="redux-settings-") as temp:
        exercise(Path(temp), args)


if __name__ == "__main__":
    main()
