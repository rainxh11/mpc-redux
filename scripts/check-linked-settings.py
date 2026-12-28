"""Read real MPC-REDUX settings and accelerator tables without opening GPUI."""
import configparser
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

from smoke import ROOT, verify_bindings, verify_settings

NATIVE = ROOT / "MPC-BE-1.9.3/src/apps/mplayerc"
PROFILE = ("; MPC-BE\n[Settings]\nKeepHistory=0\nTrayIcon=0\nUseGlobalMedia=0\n"
           "UpdaterAutoCheck=0\n[WebServer]\nEnableWebServer=0\n")


def report(exe, custom=""):
    folder = exe.parent
    settings, bindings = folder / "settings.tsv", folder / "bindings.tsv"
    for path in (settings, bindings):
        path.unlink(missing_ok=True)
    if custom is not None:
        exe.with_suffix(".ini").write_text(PROFILE + custom, encoding="utf-16")
    env = dict(os.environ, LOCALAPPDATA=str(folder), APPDATA=str(folder),
               TEMP=str(folder), TMP=str(folder), MPC_REDUX_REPORT_ONLY="1",
               MPC_REDUX_SETTINGS_REPORT=str(settings), MPC_REDUX_BINDINGS_REPORT=str(bindings))
    startup = subprocess.STARTUPINFO()
    startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
    startup.wShowWindow = subprocess.SW_HIDE
    subprocess.run([exe, "/new"], cwd=folder, env=env, timeout=60,
                   startupinfo=startup, check=True)
    assert settings.is_file() and bindings.is_file(), "Missing linked reports"
    return settings, bindings


def advanced(settings):
    # Compare field names from the native Advanced page with actual descriptors.
    # Look up labels in the overlay so this also checks the new UI group mapping.
    source = (NATIVE / "PPageMisc.cpp").read_text(encoding="utf-8-sig")
    apply = source.split("BOOL CPPageMisc::OnApply()", 1)[1].split("return __super::OnApply()", 1)[0]
    fields = set(re.findall(r"\bs\.(\w+)", apply))
    descriptors = (ROOT / "native/options.cpp").read_text(encoding="utf-8")
    labels = {key: name for name, key in re.findall(
        r'\w+_OPT\("Advanced",\s*"([^"]+)",\s*(\w+)', descriptors)}
    assert fields and fields <= labels.keys(), fields - labels.keys()
    available = {row[3] for line in settings.read_text(encoding="utf-8").splitlines()
                 if (row := line.split("\t"))[0] == "Advanced"}
    required = set(labels.values()) | {"Reset seek distances", "Reset settings and playlists on exit"}
    assert required <= available, required - available
    print(f"Verified all {len(fields)} native Advanced fields and {len(available)} linked Advanced rows")


def subtitles(settings):
    original = (NATIVE / "PPageSubtitles.cpp").read_text(encoding="utf-8-sig")
    render = (NATIVE / "PPageSubRend.cpp").read_text(encoding="utf-8-sig")
    style = (NATIVE / "PPageSubStyle.cpp").read_text(encoding="utf-8-sig")
    descriptors = (ROOT / "native/options.cpp").read_text(encoding="utf-8")
    linked = {(group, name): int(count)
              for page, _, group, name, count in (line.split("\t") for line in
                  settings.read_text(encoding="utf-8").splitlines()) if page == "Subtitles"}
    options = {key: (group, name) for group, name, key in re.findall(
        r'\w+_OPT\("(Subtitles|Rendering)",\s*"([^"]+)",\s*([\w.]+)', descriptors)}
    for page, group in [(original, "Subtitles"), (render, "Rendering")]:
        apply = page.split("::OnApply()", 1)[1].split("return __super::OnApply()", 1)[0]
        fields = set(re.findall(r"\bs\.([\w.]+)\s*=(?!=)", apply))
        assert len(fields) == 8, fields
        for field in fields:
            assert options[field][0] == group and options[field] in linked, field
    codepages = [0] + [int(v) for v in re.findall(r"\d+", original.split(
        "codepages[] = {", 1)[1].split("};", 1)[0])]
    values = [int(v) for v in re.findall(r"\{(\d+),", descriptors.split(
        "codepages[] = ", 1)[1].split(";", 1)[0])]
    assert values == codepages and linked[options["iSubtitleDefaultCodePage"]] == len(values)
    styles = {key: (group, name) for group, name, key in re.findall(
        r'STYLE_\w+\("(Subtitle [^"]+)",\s*"([^"]+)",\s*"?([\w.]+)', descriptors)}
    for name, index in re.findall(r'STYLE_ALPHA\("([^"]+)",\s*(\d)\)', descriptors):
        styles[f"alpha{index}"] = ("Subtitle colors", name)
    # The native font dialog writes LOGFONT into the style. The original
    # editor also sets both axes at once for outline width and shadow depth.
    expected = {"fontName", "fontSize", "fontWeight", "charSet", "fItalic", "fUnderline", "fStrikeOut"}
    for key in set(re.findall(r"m_stss->(\w+(?:\.\w+)?)", style)):
        if key in ("colors", "alpha"):
            expected.update(f"{key.rstrip('s')}{i}" for i in range(4))
        elif key not in ("marginRect", "SetDefault"):
            expected.add(re.sub(r"(outlineWidth|shadowDepth)[XY]$", r"\1", key))
    assert expected <= styles.keys(), expected - styles.keys()
    assert set(styles.values()) <= linked.keys(), set(styles.values()) - linked.keys()
    print(f"Verified 16 subtitle and rendering fields, {len(expected)} style controls and {len(values)} encoding choices")


def imported(bindings):
    commands = {}
    for line in bindings.read_text().splitlines():
        command, key, original, button, default_button = map(int, line.split())
        commands[command] = key, original, button, default_button
    assert len(commands) == 192
    assert commands[831][:2] == (13, 13), commands[831]
    assert commands[830][:2] == (13 | (8 << 16),) * 2, commands[830]
    assert commands[800][0] == commands[969][0] == 0
    assert commands[1002] == (0x6b | (12 << 16), ord("G") | (16 << 16), 11, 0), commands[1002]
    assert [cmd for cmd, row in commands.items() if row[0] == 13] == [831]
    assert all(row[0] != (13 | (16 << 16)) for row in commands.values())


def seek_settings(player, root):
    # Each case starts with an isolated local profile and optional appearance
    # file. Missing keys are significant: they must not be mistaken for false.
    cases = [
        ("fresh", {}, {}, (True, True)),
        ("native-off", {"UseSmartSeek": 0, "ChapterMarker": 0}, {}, (False, False)),
        ("native-on", {"UseSmartSeek": 1, "ChapterMarker": 1}, {}, (True, True)),
        ("native-mixed-a", {"UseSmartSeek": 0, "ChapterMarker": 1}, {}, (False, True)),
        ("native-mixed-b", {"UseSmartSeek": 1, "ChapterMarker": 0}, {}, (True, False)),
        ("native-preview-only", {"UseSmartSeek": 0}, {}, (False, True)),
        ("native-markers-only", {"ChapterMarker": 0}, {}, (True, False)),
        ("appearance-preview-only", {}, {"seek_previews": False}, (False, True)),
        ("appearance-markers-only", {}, {"chapter_markers": False}, (True, False)),
        ("preview-true", {"UseSmartSeek": 0, "ChapterMarker": 0}, {"seek_previews": True}, (True, False)),
        ("preview-false", {"UseSmartSeek": 1, "ChapterMarker": 1}, {"seek_previews": False}, (False, True)),
        ("markers-true", {"UseSmartSeek": 0, "ChapterMarker": 0}, {"chapter_markers": True}, (False, True)),
        ("markers-false", {"UseSmartSeek": 1, "ChapterMarker": 1}, {"chapter_markers": False}, (True, False)),
        ("both-a", {"UseSmartSeek": 1, "ChapterMarker": 0},
         {"seek_previews": False, "chapter_markers": True}, (False, True)),
        ("both-b", {"UseSmartSeek": 0, "ChapterMarker": 1},
         {"seek_previews": True, "chapter_markers": False}, (True, False)),
    ]
    for name, native, appearance, expected in cases:
        folder = root / name
        folder.mkdir()
        exe = folder / player.name
        # Reuse the isolated copy without duplicating the player per case.
        exe.hardlink_to(player)
        additions = "".join(f"{key}={value}\n" for key, value in native.items())
        exe.with_suffix(".ini").write_text(PROFILE.replace("[WebServer]\n", additions + "[WebServer]\n"),
                                           encoding="utf-16")
        if appearance:
            path = folder / "MPC-REDUX" / "appearance.json"
            path.parent.mkdir()
            path.write_text(json.dumps({"appearance": appearance}), encoding="utf-8")
        for run in ("initial", "restart"):
            report(exe, None)
            ini = configparser.ConfigParser(interpolation=None)
            ini.read(exe.with_suffix(".ini"), encoding="utf-8-sig")
            actual = (ini.getboolean("Settings", "UseSmartSeek"),
                      ini.getboolean("Settings", "ChapterMarker"))
            assert actual == expected, (name, run, expected, actual)
    print(f"Verified seek preview and chapter marker precedence across {len(cases)} profiles and restarts")


def main():
    player = ROOT / "target/player/MPC-REDUX.exe"
    if b"MPC_REDUX_REPORT_ONLY" not in player.read_bytes():
        raise RuntimeError("Build the report-capable player first. No player was launched.")
    with tempfile.TemporaryDirectory(prefix="redux-linked-") as temp:
        exe = Path(temp) / player.name
        shutil.copyfile(player, exe)
        seek_settings(exe, Path(temp))
        settings, bindings = report(exe)
        verify_bindings(bindings)
        print(f"Verified {verify_settings(settings)} linked settings rows")
        advanced(settings)
        subtitles(settings)
        # Native CommandMod records encode flags and virtual keys in hexadecimal.
        _, bindings = report(exe, '[Commands2]\n'
            'CommandMod0=831 13 d "" 5 0 0 0\n'
            'CommandMod1=800 3 d "" 5 0 0 0\n'
            'CommandMod2=969 13 d "" 5 0 0 0\n'
            'CommandMod3=1002 f 6b "Jump" 5 0 11 0\n')
        imported(bindings)
        saved = bindings.read_bytes()
        _, bindings = report(exe, None)
        imported(bindings)
        assert bindings.read_bytes() == saved, "Command table changed after reopening saved profile"
        print("Verified imported keypad, media and fullscreen assignments across a profile restart")


if __name__ == "__main__":
    main()
