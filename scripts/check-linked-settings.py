"""Read real MPC-REDUX settings and accelerator tables without opening GPUI."""
import configparser
import json
import os
from pathlib import Path
import re
import shutil
import socket
import subprocess
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor

from smoke import ROOT, verify_bindings, verify_settings

NATIVE = ROOT / "MPC-BE-1.9.3/src/apps/mplayerc"
PROFILE = ("; MPC-BE\n[Settings]\nKeepHistory=0\nTrayIcon=0\nUseGlobalMedia=0\n"
           "UpdaterAutoCheck=0\n[WebServer]\nEnableWebServer=0\n")


def report(exe, custom="", interface=False, volume=False, clock=False, shortcuts=None, video=None, audio=None, export=False, dialogs=False, winlirc=None, library=False):
    folder = exe.parent
    settings, bindings = folder / "settings.tsv", folder / "bindings.tsv"
    for path in (settings, bindings):
        path.unlink(missing_ok=True)
    if custom is not None:
        exe.with_suffix(".ini").write_text(PROFILE + custom, encoding="utf-16")
    env = dict(os.environ, LOCALAPPDATA=str(folder), APPDATA=str(folder),
               TEMP=str(folder), TMP=str(folder), MPC_REDUX_REPORT_ONLY="1",
               MPC_REDUX_SETTINGS_REPORT=str(settings), MPC_REDUX_BINDINGS_REPORT=str(bindings))
    if library:
        path = folder / "library.json"
        path.unlink(missing_ok=True)
        env["MPC_REDUX_LIBRARY_REPORT"] = str(path)
    if winlirc:
        path = folder / "winlirc.json"
        path.unlink(missing_ok=True)
        env["MPC_REDUX_WINLIRC_REPORT"] = str(path)
        if winlirc == "edit":
            env["MPC_REDUX_EDIT_WINLIRC"] = "1"
        else:
            env.pop("MPC_REDUX_EDIT_WINLIRC", None)
    if dialogs:
        path = folder / "dialogs.json"
        path.unlink(missing_ok=True)
        env["MPC_REDUX_DIALOG_REPORT"] = str(path)
    if interface:
        path = folder / "interface.json"
        path.unlink(missing_ok=True)
        env["MPC_REDUX_INTERFACE_REPORT"] = str(path)
    if volume:
        path = folder / "volume.json"
        path.unlink(missing_ok=True)
        env["MPC_REDUX_VOLUME_REPORT"] = str(path)
    if clock:
        path = folder / "clock.json"
        path.unlink(missing_ok=True)
        env["MPC_REDUX_CLOCK_REPORT"] = str(path)
    if video:
        path = folder / "subtitle-search.json"
        path.unlink(missing_ok=True)
        env["MPC_REDUX_SUBTITLE_SEARCH_REPORT"] = str(path)
        env["MPC_REDUX_SUBTITLE_VIDEO"] = str(video)
    if audio:
        path = folder / "audio.json"
        path.unlink(missing_ok=True)
        env["MPC_REDUX_AUDIO_REPORT"] = str(path)
        if audio == "edit":
            env["MPC_REDUX_EDIT_AUDIO"] = "1"
        else:
            env.pop("MPC_REDUX_EDIT_AUDIO", None)
    if shortcuts:
        path = folder / "shortcuts.json"
        path.unlink(missing_ok=True)
        env["MPC_REDUX_SHORTCUT_REPORT"] = str(path)
        if shortcuts == "edit":
            env["MPC_REDUX_EDIT_SHORTCUTS"] = "1"
        else:
            env.pop("MPC_REDUX_EDIT_SHORTCUTS", None)
    if export:
        env["MPC_REDUX_EXPORT_REPORT"] = str(folder / "backup.ini")
    else:
        env.pop("MPC_REDUX_EXPORT_REPORT", None)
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


def subtitle_search(exe):
    folder = exe.parent / "Video"
    video = folder / "Show.mkv"
    dedicated = folder / "Subs" / "Show"
    absolute = exe.parent / "Captions 日本語"
    english = folder / "English Subs"
    french = folder / "French Subs"
    for path in [dedicated, absolute, english, french]:
        path.mkdir(parents=True)
    video.touch()
    for name in ["Show.en.srt", "Show.commentary.ass", "Show.02.mkv", "Show.02.en.srt",
                 "Show.02.fr.ass", "Showcase.srt", "Show.en.srt.style", "Other.srt"]:
        (english / name).touch()
    (english / "Show.folder.srt").mkdir()
    (french / "Show.en.srt").touch()
    (absolute / "Show.sub").touch()
    (absolute / "Show.idx").touch()
    (dedicated / "Any name.vtt").touch()
    (dedicated / "Any name.txt").touch()
    profile = "[Settings]\nSubtitlePaths=.\\* Subs;.\\English Subs;Missing;" + str(absolute) + "\n"

    def scan(settings, source=video):
        report(exe, settings, video=source)
        paths = json.loads((exe.parent / "subtitle-search.json").read_text(encoding="utf-8"))
        assert len(set(map(Path, paths))) == len(paths), paths
        return set(map(Path, paths))

    expected = {english / "Show.en.srt", english / "Show.commentary.ass",
                french / "Show.en.srt", absolute / "Show.idx", dedicated / "Any name.vtt"}
    found = scan(profile)
    assert found == expected, (found - expected, expected - found)
    added = dedicated / "Новое.srt"
    added.touch()
    assert scan(None) == expected | {added}
    assert scan("[Settings]\nSubtitlePaths=\n") == {added, dedicated / "Any name.vtt"}
    assert not scan(profile, "https://example.invalid/Show.mkv")
    print("Verified native subtitle search paths, wildcard and episode matching, paired files and rescan")


def shortcut_edits(exe):
    # Query the resolver used by the player's key-down handler, including the
    # first Space command's alias for keyboards using an input method editor.
    original = [889, 889, 831, 0, 830, 0, 0, 0, 0, 863, 0, 0, 0, 0]
    reassigned = [800, 800, *original[2:]]
    special = [*original[:5], 800, 969, 810, 1002, *original[9:]]
    path = exe.parent / "shortcuts.json"
    _, bindings = report(exe, shortcuts="edit")
    rows = json.loads(path.read_text(encoding="utf-8"))
    # The earlier Open command still wins a duplicate after restoring Play.
    assert rows == [original, reassigned, reassigned, original, special], rows
    saved = bindings.read_bytes()
    _, bindings = report(exe, None, shortcuts="read")
    assert json.loads(path.read_text(encoding="utf-8")) == [special]
    assert saved == bindings.read_bytes(), "Edited shortcuts changed after profile reload"
    print("Verified shortcut reassignment, reset precedence, IME, special keys and restart")

    # The first three bindings share numeric key values with Windows virtual
    # keys. Their exact characters must survive a save and restart.
    profile = ('[Commands2]\n'
               'CommandMod0=800 0 61 "" 5 0 0 0\n'
               'CommandMod1=969 4 41 "" 5 0 0 0\n'
               'CommandMod2=810 10 61 "" 5 0 0 0\n'
               'CommandMod3=1002 2 3bb "" 5 0 0 0\n')
    for custom in (profile, None):
        _, bindings = report(exe, custom, shortcuts="read")
        result, = json.loads(path.read_text(encoding="utf-8"))
        assert result[9:] == [original[9], 800, 969, 810, 1002], result
        packed = {int(row[0]): int(row[1]) for row in
                  (line.split() for line in bindings.read_text().splitlines())}
        for cmd, code in [(800, 97), (969, 65), (810, 97 | (16 << 16)), (1002, 0x03bb)]:
            assert packed[cmd] == 0x20000000 | code, (cmd, packed[cmd])
    print("Verified imported character accelerators and independent Numpad 1 across restart")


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
        try:
            exe.hardlink_to(player)
        except OSError:
            shutil.copyfile(player, exe)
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


def interface_settings(player, root):
    # Pin the published surface tokens instead of deriving expected values from
    # the same implementation that produces the report.
    canopy = {"base": 0x0B1710, "panel": 0x14271B, "text": 0xF5FCF7,
              "scrim": 0x0B1710, "light": False}
    ember = {"base": 0x20130F, "panel": 0x352017, "text": 0xFFF7F0,
             "scrim": 0x20130F, "light": False}
    porcelain = {"base": 0xE9F1FA, "panel": 0xF8FBFF, "text": 0x0E1B2D,
                 "scrim": 0x10141C, "light": True}

    def adjusted(theme, brightness, gains, dialog=False):
        result = dict(theme)
        for field in ("base", "panel", "scrim"):
            value = theme[field]
            parts = [(value >> shift) & 255 for shift in (16, 8, 0)]
            channels = [min(255, (max(0, part + brightness - 15) *
                                  max(gain, 50 if dialog else 0) + 127) // 255)
                        for part, gain in zip(parts, gains)]
            result[field] = (channels[0] << 16) | (channels[1] << 8) | channels[2]
        return result

    def expected(player_surface, menu, dialog, title=None, face=None, outline=None):
        return {"player": player_surface, "menu": menu, "dialog": dialog,
                "icon_face": face, "icon_outline": outline, "light_title": title}

    canopy_light = {"base": 0xE1F1E7, "panel": 0xF6FDF8, "text": 0x0B291B,
                    "scrim": 0x0B1710, "light": True}
    ember_light = {"base": 0xFAEADD, "panel": 0xFFFAF4, "text": 0x381E11,
                   "scrim": 0x20130F, "light": True}
    porcelain_dark = {"base": 0x0D1B2E, "panel": 0x142B46, "text": 0xF5FAFF,
                      "scrim": 0x0D1B2E, "light": False}
    light_title = [canopy_light["panel"], canopy_light["text"]]
    porcelain_title = [porcelain["panel"], porcelain["text"]]
    bright = adjusted(canopy, 35, (255, 255, 255))
    gains = (192, 32, 64)
    tinted = adjusted(canopy, 15, gains)
    tinted_dialog = adjusted(canopy, 15, gains, dialog=True)
    colors = {"ToolbarColorFace": "0x563412", "ToolbarColorOutline": "0xCBA987"}
    # Color values in native profiles are COLORREF 0xBBGGRR, unlike report RGB.
    cases = [
        ("fresh", {}, None, expected(canopy, canopy, canopy)),
        ("imported", {"UseDarkTheme": 1, "DarkMenu": 1, "DarkDialogs": 1, "DarkTitle": 1},
         None, expected(canopy, canopy, canopy)),
        ("ember", {}, "ember", expected(ember, ember, ember)),
        ("disabled", {"UseDarkTheme": 0, "DarkTitle": 0}, "ember",
         expected(ember_light, ember_light, ember_light, [ember_light["panel"], ember_light["text"]])),
        ("menu-light", {"DarkMenu": 0}, None, expected(canopy, canopy_light, canopy)),
        ("dialog-light", {"DarkDialogs": 0}, None, expected(canopy, canopy, canopy_light)),
        ("ignore-imported-light", {"UseDarkTheme": 0, "DarkDialogs": 0}, "ember",
         expected(ember, ember, ember)),
        ("porcelain-dark", {}, "porcelain", expected(porcelain_dark, porcelain_dark, porcelain_dark)),
        ("title-light", {"DarkTitle": 0}, None, expected(canopy, canopy, canopy, light_title)),
        ("brightness", {"ThemeBrightness": 35}, None, expected(bright, bright, bright)),
        ("tint", {"ThemeColor": "0x4020C0"}, None, expected(tinted, tinted, tinted_dialog)),
        ("face-only", {"ToolbarColorFace": colors["ToolbarColorFace"]}, None,
         expected(canopy, canopy, canopy, face=0x123456)),
        ("outline-only", {"ToolbarColorOutline": colors["ToolbarColorOutline"]}, None,
         expected(canopy, canopy, canopy, outline=0x87A9CB)),
        ("toolbar-colors", colors, None, expected(canopy, canopy, canopy, face=0x123456, outline=0x87A9CB)),
        ("toolbar-disabled", {**colors, "UseDarkTheme": 0, "DarkTitle": 0}, None,
         expected(canopy_light, canopy_light, canopy_light, light_title)),
        ("light-palette", {}, "porcelain", expected(porcelain, porcelain, porcelain, porcelain_title)),
        ("light-title-on-light-palette", {"DarkTitle": 0}, "porcelain",
         expected(porcelain, porcelain, porcelain, porcelain_title)),
        ("disabled-title-default", {"UseDarkTheme": 0}, None,
         expected(canopy_light, canopy_light, canopy_light, light_title)),
    ]
    for name, native, palette, wanted in cases:
        folder = root / ("interface-" + name)
        folder.mkdir()
        exe = folder / player.name
        try:
            exe.hardlink_to(player)
        except OSError:
            shutil.copyfile(player, exe)
        theme = "[Theme]\n" + "".join(f"{key}={value}\n" for key, value in native.items()) if native else ""
        exe.with_suffix(".ini").write_text(PROFILE + theme, encoding="utf-16")
        if name != "fresh":
            path = folder / "MPC-REDUX" / "appearance.json"
            path.parent.mkdir()
            path.write_text(json.dumps({"appearance": {
                "palette": palette or "canopy",
                "color_mode": "light" if name.startswith("light-") else "dark",
                "use_interface_overrides": name not in ("ignore-imported-light", "porcelain-dark"),
            }}), encoding="utf-8")
        for run in ("initial", "restart"):
            report(exe, None, interface=True)
            path = folder / "interface.json"
            assert path.is_file(), (name, run, "missing interface report")
            actual = json.loads(path.read_text(encoding="utf-8-sig"))
            assert actual == wanted, (name, run, wanted, actual)
    print(f"Verified interface theme surfaces, profile colors and restarts across {len(cases)} profiles")


def display_settings(exe):
    # Only edit the isolated profile. Leave automatic switching off throughout.
    for delay, width, height in [(0, 300, 200), (4, 1280, 720), (9, 3840, 2160)]:
        profile = (f"[Settings]\nWindowModeStartup=2\nSpecifiedWindowSize={width};{height}\n"
                   f"DisplayModeChangeDelay={delay}\n")
        for source in (profile, None):
            settings, _ = report(exe, source)
            labels = {row[3] for raw in settings.read_text(encoding="utf-8").splitlines()
                      if (row := raw.split("\t"))[2] in ("Window size", "Fullscreen")}
            expected = {"Use current window size", "Display mode change delay (seconds)",
                        "Automatic display mode", "Fullscreen display", "Apply default display mode"}
            assert expected <= labels, expected - labels
            ini = configparser.ConfigParser(interpolation=None)
            ini.read(exe.with_suffix(".ini"), encoding="utf-8-sig")
            values = ini["Settings"]
            assert values.getint("WindowModeStartup") == 2
            assert values["SpecifiedWindowSize"] == f"{width};{height}"
            assert values.getint("DisplayModeChangeDelay") == delay
    print("Verified specified dimensions and display delay across three profiles and restarts")


def clock_settings(exe):
    for remaining, precise in [(0, 0), (0, 1), (1, 0), (1, 1)]:
        # OSD remaining time uses the same key in a different section.
        profile = PROFILE.replace("[WebServer]", f"RemainingTime={remaining}\n"
                                   f"ShowMilliseconds={precise}\n[WebServer]")
        exe.with_suffix(".ini").write_text(
            profile + f"[OSD]\nRemainingTime={1 - remaining}\n", encoding="utf-16")
        initial = [remaining, precise, precise]
        expected = [initial, [remaining, precise, 1], initial, [1 - remaining, precise, precise],
                    [1 - remaining, 1 - precise, 1 - precise], initial]
        for run in ("initial", "restart"):
            report(exe, None, clock=True)
            actual = json.loads((exe.parent / "clock.json").read_text(encoding="utf-8"))
            assert actual == expected, (run, expected, actual)
            saved = configparser.ConfigParser(interpolation=None)
            saved.read(exe.with_suffix(".ini"), encoding="utf-8-sig")
            assert saved.getboolean("Settings", "RemainingTime") == remaining
            assert saved.getboolean("Settings", "ShowMilliseconds") == precise
            assert saved.getboolean("OSD", "RemainingTime") != remaining
    print("Verified linked playback clock settings and temporary subtitle resync precision across four profiles and restarts")


def audio_settings(exe):
    def read():
        return json.loads((exe.parent / "audio.json").read_text(encoding="utf-8"))

    def outputs(state, primary, secondary):
        first, second = (state["catalog.av.audio_renderer" + suffix] for suffix in ("", "2"))
        assert first["choices"][first["value"]] == primary, first
        assert second["choices"][second["value"]] == secondary, second
        assert second["choices"] == [x for x in first["choices"] if x != primary], second

    mpc, direct = "MPC Audio Renderer", "DirectSound: system default"
    profile = f"[Audio]\nDualAudioOtput=1\nAudioRenderer={mpc}\nAudioRenderer2={mpc}\n"
    report(exe, profile, audio="edit")
    initial, changed, stereo, reset, enabled, selected, edited, final = read()
    outputs(initial, mpc, direct)
    outputs(changed, direct, mpc)
    assert initial["catalog.av.audio_renderer"]["value"] == 0
    assert initial["catalog.av.mar_device"]["choices"]
    assert not initial["catalog.av.audio_properties"]["disabled"]
    assert changed["catalog.av.audio_properties"]["disabled"]
    name, args = "catalog.av.filter_name", "catalog.av.filter"
    assert initial[name]["choices"] == ["None", "compand"]
    assert stereo[name]["value"] == 1 and stereo["catalog.av.filters"]["value"]
    assert stereo[args]["value"] == "0|0:1|1:-90/-900|-70/-70|-30/-9|0/-3:6:0:0:0"
    assert reset[name]["value"] == 0 and reset[args]["value"] == ""
    assert enabled[args]["disabled"] and not selected[args]["disabled"]
    assert edited[args]["value"] == "attacks=0.3:decays=0.8"
    assert final["catalog.av.gain"]["value"] == 2.5
    report(exe, None, audio="read")
    assert [final] == read(), (final, read())
    report(exe, profile.replace(f"AudioRenderer2={mpc}", "AudioRenderer2=missing-device"),
           audio="read")
    missing = read()[0]["catalog.av.audio_renderer2"]
    assert missing["choices"][missing["value"]] == "Unavailable: missing-device"
    print("Verified distinct audio outputs, unavailable devices, processing presets, compand and gain on restart")


def export_settings(exe):
    backup = exe.parent / "backup.ini"
    mismatched = backup.with_suffix(".reg")
    backup.write_bytes(b"old export")
    mismatched.write_bytes(b"keep this registry backup")
    profile = "[Audio]\nVolume=38\nDualAudioOtput=1\n"
    _, bindings = report(exe, profile, shortcuts="edit", audio="edit", export=True)
    assert mismatched.read_bytes() == b"keep this registry backup"
    assert not list(exe.parent.glob(".mpc-redux-settings-*"))
    ini = configparser.ConfigParser(interpolation=None)
    ini.read(backup, encoding="utf-8-sig")
    assert ini.getint("Audio", "Volume") == 38
    assert ini["Audio"]["Filter1"] == "compand=attacks=0.3:decays=0.8"
    expected = bindings.read_bytes()
    shutil.copyfile(backup, exe.with_suffix(".ini"))
    _, bindings = report(exe, None, audio="read")
    assert bindings.read_bytes() == expected, "Bindings changed while reopening exported settings"
    settings = json.loads((exe.parent / "audio.json").read_text(encoding="utf-8"))[0]
    assert settings["catalog.av.gain"]["value"] == 2.5
    print("Verified native settings export, rejected mismatched format and reopened edited profile")


def volume_settings(exe):
    for step, muted in [(1, 0), (4, 1), (5, 0), (7, 1), (10, 0)]:
        profile = PROFILE.replace("[WebServer]", f"ShowOSD=0\nVolumeStep={step}\n[WebServer]")
        exe.with_suffix(".ini").write_text(
            profile + f"[Audio]\nVolume=37\nMute={muted}\n", encoding="utf-16")
        report(exe, None, volume=True)
        actual = json.loads((exe.parent / "volume.json").read_text(encoding="utf-8"))
        up = (37 // step + 1) * step
        down = up - 3 * step
        expected = [[v, muted] for v in [37, up, down, down + step, down]]
        expected.append([down, 1 - muted])
        expected.extend([v, muted] for v in [down, 100, 0, 37, 37])
        assert actual == expected, (step, muted, expected, actual)
    print("Verified linked wheel, rapid steps, menu commands, mute and limits across five volume profiles")


def winlirc_settings(exe):
    # The client is the player's real CAsyncSocket. Listen only on loopback
    # and close after each burst so the report can exercise Reconnect.
    def serve(listener):
        for attempt in range(2):
            client, _ = listener.accept()
            with client:
                client.settimeout(6)
                if attempt == 0:
                    client.sendall(b"0000 00 Movie_To")
                    time.sleep(0.05)
                    client.sendall(b"ggle remote\r\n0000 01 Movie_Toggle remote\n"
                                   b"0000 02 MOVIE_TOGGLE remote\n0000 00 909 remote\n"
                                   b"0000 00 Movie_To")
                else:
                    client.sendall(b"ggle remote\n0000 00 909 remote\n"
                                   b"0000 00 Movie_Toggle remote\n")
                client.shutdown(socket.SHUT_WR)
                assert client.recv(1) == b"", "Expected the WinLIRC client to close"

    with socket.socket() as listener, ThreadPoolExecutor(max_workers=1) as worker:
        listener.settimeout(8)
        listener.bind(("127.0.0.1", 0))
        listener.listen()
        address = f"127.0.0.1:{listener.getsockname()[1]}"
        for mode in ("edit", "restart"):
            custom = f"[Settings]\nUseWinLirc=1\nWinLircAddr={address}\n" if mode == "edit" else None
            server = worker.submit(serve, listener)
            report(exe, custom, winlirc=mode)
            server.result(timeout=12)
            actual = json.loads((exe.parent / "winlirc.json").read_text(encoding="utf-8"))
            assert actual == [[889, 889, 909], [909, 889]], (mode, actual)
    print("Verified live WinLIRC events, reconnect, aliases and repeat intervals across restart")



def standalone_formats(exe):
    # This isolated profile is opened in the standalone /adminoption path. The
    # report hook never invokes registration actions or creates a player window.
    folder = exe.parent
    ini_path = exe.with_suffix(".ini")
    report_path = folder / "standalone-formats.json"
    profile = ("; MPC-BE\n[Settings]\nKeepHistory=0\nTrayIcon=0\nUseGlobalMedia=0\n"
               "UpdaterAutoCheck=0\nAssociatedWithIcon=1\nShowContextFiles=1\n"
               "ShowContextDir=0\nUnknownFutureSetting=keep-me\n"
               "[WebServer]\nEnableWebServer=0\n"
               "[FileFormats]\nmkv=mkv mk3d custommkv\n"
               "[UnknownFutureSection]\nUnknownKey=preserve this value\n")
    ini_path.write_text(profile, encoding="utf-16")

    def run(edit=False):
        report_path.unlink(missing_ok=True)
        env = {key: value for key, value in os.environ.items()
               if not key.startswith("MPC_REDUX_")}
        env.update(LOCALAPPDATA=str(folder), APPDATA=str(folder), TEMP=str(folder),
                   TMP=str(folder), MPC_REDUX_REPORT_ONLY="1",
                   MPC_REDUX_FORMATS_REPORT=str(report_path))
        if edit:
            env["MPC_REDUX_EDIT_FORMATS"] = "1"
        startup = subprocess.STARTUPINFO()
        startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        startup.wShowWindow = subprocess.SW_HIDE
        subprocess.run([exe, "/adminoption", "10102"], cwd=folder, env=env,
                       timeout=60, startupinfo=startup, check=True)
        assert report_path.is_file(), "Missing standalone Formats report"
        data = json.loads(report_path.read_text(encoding="utf-8-sig"))
        assert isinstance(data, dict) and all(isinstance(k, str) and isinstance(v, str)
                                               for k, v in data.items()), data
        return data

    def parse_ini():
        raw = ini_path.read_bytes()
        text = raw.decode("utf-16") if raw.startswith((b"\xff\xfe", b"\xfe\xff")) else raw.decode("utf-8-sig")
        parser = configparser.ConfigParser(interpolation=None)
        parser.read_string(text)
        return {section: dict(parser.items(section)) for section in parser.sections()}

    prefix = "catalog.formats."
    expected = {prefix + f"category.{i}.{suffix}" for i in range(55)
                for suffix in ("extensions", "reset", "association")}
    expected |= {prefix + item for item in (
        "default_apps", "open_with.torrent", "open_with.zip", "open_with.rar",
        "context.files", "context.directories", "icons", "apply_shell")}
    expected |= {prefix + f"{kind}.{i}" for kind, count in (("bulk", 4), ("autoplay", 4))
                 for i in range(count)}
    toggles = {prefix + f"category.{i}.association" for i in range(55)}
    toggles |= {prefix + item for item in ("open_with.torrent", "open_with.zip", "open_with.rar",
                                           "context.files", "context.directories", "icons")}
    toggles |= {prefix + f"autoplay.{i}" for i in range(4)}
    original_bytes = ini_path.read_bytes()
    original_ini = parse_ini()
    first = run()
    assert set(first) == expected, ("missing", expected - first.keys(), "unexpected", first.keys() - expected)
    assert all(first[key] in ("true", "false") for key in toggles), first
    assert first[prefix + "category.4.extensions"] == "mkv mk3d custommkv"
    assert first[prefix + "context.files"] == "true"
    assert first[prefix + "context.directories"] == "false"
    assert first[prefix + "icons"] == "true"
    assert ini_path.read_bytes() == original_bytes, "Opening Formats rewrote the INI"
    before_edit = run(edit=True)
    assert before_edit == first, "Edit-mode report should describe the pre-edit state"
    reopened = run()
    assert reopened == {**first, prefix + "icons": "false"}, (first, reopened)
    wanted_ini = {section: dict(values) for section, values in original_ini.items()}
    wanted_ini["Settings"]["associatedwithicon"] = "0"
    assert parse_ini() == wanted_ini, "Toggling icons changed unrelated profile entries"
    saved = ini_path.read_bytes()
    assert run() == reopened
    assert ini_path.read_bytes() == saved, "Reopening edited Formats rewrote the INI"
    print(f"Verified {len(expected)} standalone Formats rows, no-edit profile, icon toggle and restart")

def quick_library(exe):
    folder = exe.parent
    history = folder / "history.mpc_lst"
    favorites = folder / "favorites.mpc_lst"
    long_path = "D:\\" + "Long folder\\" * 12 + "Film & music.mkv"
    url = "https://example.org/video.mkv"
    private = "http://127.0.0.1:3456/temporary"
    history.write_text(
        f"[001]\nPath={private}\n[002]\nPath={long_path}\nTitle=Local\n"
        f"[003]\nPath={url}\nTitle=Film & music\n"
        "[004]\nPath=D:\\VIDEO_TS\\VIDEO_TS.IFO\nTitle=Disc\n"
        "[005]\nPath=D:\\Film\\BDMV\\index.bdmv\n"
        "[006]\nPath=D:\\five.mkv\n[007]\nPath=D:\\six.mkv\n"
        "[008]\nPath=https://user:secret@example.org/private.mp4\n"
        "[009]\nPath=https://example.org/private.mp4?token=secret\n", encoding="utf-8-sig")
    favorites.write_text(
        f"[001]\nPath={private}\n[002]\nPath=D:\\favorite.mkv\nTitle=Film & music\nPosition=00:12:34\n"
        "[003]\nPath=D:\\other.mkv\n"
        "[004]\nPath=D:\\VIDEO_TS\\VIDEO_TS.IFO\nTitle=DVD\nDVDId=0000000000000001\n"
        "DVDPosition=01,00:02:34\n", encoding="utf-8-sig")
    for formatted in (0, 1):
        report(exe, "[Settings]\nKeepHistory=1\nRecentFilesNumber=5\n"
               f"RecentFilesMenuEllipsis={formatted}\nRecentFilesShowUrlTitle={formatted}\n", library=True)
        data = json.loads((folder / "library.json").read_text(encoding="utf-8"))
        assert data["separate"] and private not in str(data) and "secret" not in str(data), data
        assert data["start"] == data["history"][:5], data
        assert len(data["history"]) == 6 and data["history"][0]["title"] == "Local", data
        rows = data["recent"]
        assert [r["path"] for r in rows] == [r["path"] for r in data["history"][:5]], rows
        assert (len(rows[0]["title"]) <= 100 if formatted else rows[0]["title"] == long_path), rows
        assert rows[1]["title"] == ("URL - Film & music" if formatted else url), rows
        assert rows[2]["title"] == 'DVD - D:"Disc"' and rows[3]["title"] == "Blu-ray - D:\\Film", rows
        assert [(r["title"], r["position"]) for r in data["files"]] == [
            ("Film & music", "00:12:34"), ("D:\\other.mkv", "")], data
        assert [(r["title"], r["position"]) for r in data["dvds"]] == [("DVD", "01,00:02:34")], data
    report(exe, "[Settings]\nKeepHistory=0\nRecentFilesNumber=5\n", library=True)
    data = json.loads((folder / "library.json").read_text(encoding="utf-8"))
    assert not data["start"] and not data["recent"], data
    history.unlink()
    favorites.unlink()
    print("Verified Recent files limits, URL and disc labels, favorites, resume times and private streams")


def main():
    player = ROOT / "target/player/MPC-REDUX.exe"
    if b"MPC_REDUX_REPORT_ONLY" not in player.read_bytes():
        raise RuntimeError("Build the report-capable player first. No player was launched.")
    with tempfile.TemporaryDirectory(prefix="redux-linked-") as temp:
        exe = Path(temp) / player.name
        shutil.copyfile(player, exe)
        standalone_formats(exe)
        quick_library(exe)
        seek_settings(exe, Path(temp))
        interface_settings(exe, Path(temp))
        display_settings(exe)
        clock_settings(exe)
        volume_settings(exe)
        audio_settings(exe)
        export_settings(exe)
        shortcut_edits(exe)
        winlirc_settings(exe)
        subtitle_search(exe)
        settings, bindings = report(exe, dialogs=True)
        dialogs = json.loads((exe.parent / "dialogs.json").read_text(encoding="utf-8"))
        if "catalog.formats.admin" in settings.read_text(encoding="utf-8"):
            assert dialogs.pop("catalog.formats.admin") is True
        assert dialogs == {
            "catalog.av.audio_properties": False,
            "catalog.av.video_properties": False,
            "catalog.formats.external.add_file": False,
            "catalog.network.web.browse": False,
            "catalog.network.web.deploy": True,
            "catalog.network.dvd.browse": False,
            "catalog.network.online.browse": False,
        }, dialogs
        print("Verified Settings dialogs, confirmation flags and missing-owner rejection")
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
