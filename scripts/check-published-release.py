"""Headless published-package and linked-backend checks, not GUI acceptance.

Downloads release assets from GitHub. Uses a disposable portable profile and
never changes associations or launches the graphical player path.
"""
import argparse
import ctypes
import ctypes.wintypes as win
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import urllib.request
import zipfile

from smoke import ROOT, verify_bindings, verify_settings

PAYLOAD = {
    "MPC-REDUX.exe", "MPC-BE-LICENSE.txt", "fonts/Geist/OFL.txt",
    "fonts/JetBrainsMono/OFL.txt", "fonts/JetBrainsMono/Nerd-Fonts-LICENSE.txt",
}
PROFILE = ("; MPC-BE\n[Settings]\nKeepHistory=0\nTrayIcon=0\nUseGlobalMedia=0\n"
           "UpdaterAutoCheck=0\n[WebServer]\nEnableWebServer=0\n")
LIMIT = 256 * 1024 * 1024


def download(url, destination, limit):
    request = urllib.request.Request(url, headers={"User-Agent": "MPC-REDUX-release-acceptance"})
    with urllib.request.urlopen(request, timeout=60) as response, destination.open("wb") as output:
        total = 0
        while block := response.read(1024 * 1024):
            total += len(block)
            if total > limit:
                raise ValueError(f"Download too large: {destination.name}")
            output.write(block)


def sha256(path):
    with path.open("rb") as stream:
        result = hashlib.sha256()
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            result.update(block)
        return result.hexdigest()


def file_version(path):
    version = ctypes.WinDLL("version", use_last_error=True)
    version.GetFileVersionInfoSizeW.argtypes = [win.LPCWSTR, ctypes.POINTER(win.DWORD)]
    version.GetFileVersionInfoSizeW.restype = win.DWORD
    version.GetFileVersionInfoW.argtypes = [win.LPCWSTR, win.DWORD, win.DWORD, win.LPVOID]
    version.GetFileVersionInfoW.restype = win.BOOL
    version.VerQueryValueW.argtypes = [win.LPCVOID, win.LPCWSTR, ctypes.POINTER(win.LPVOID), ctypes.POINTER(win.UINT)]
    version.VerQueryValueW.restype = win.BOOL
    size = version.GetFileVersionInfoSizeW(str(path), None)
    if not size:
        raise ctypes.WinError(ctypes.get_last_error())
    data = ctypes.create_string_buffer(size)
    if not version.GetFileVersionInfoW(str(path), 0, size, data):
        raise ctypes.WinError(ctypes.get_last_error())
    pointer, length = win.LPVOID(), win.UINT()
    if not version.VerQueryValueW(data, "\\", ctypes.byref(pointer), ctypes.byref(length)) or length.value < 52:
        raise ValueError(f"Invalid version resource: {path.name}")
    words = ctypes.cast(pointer, ctypes.POINTER(win.DWORD))
    if words[0] != 0xFEEF04BD:
        raise ValueError(f"Invalid version signature: {path.name}")
    return (words[2] >> 16, words[2] & 0xffff, words[3] >> 16, words[3] & 0xffff)


def parse_sums(path, names):
    lines = path.read_text(encoding="ascii").splitlines()
    result = {}
    for line in lines:
        if not line.strip():
            continue
        match = re.fullmatch(r"([0-9a-fA-F]{64})  ([^\r\n]+)", line)
        if not match or match[2] not in names or match[2] in result:
            raise ValueError(f"Invalid checksum list: {path.name}")
        result[match[2]] = match[1].lower()
    if set(result) != set(names):
        raise ValueError(f"Missing checksum entries: {path.name}")
    return result


def run(version, work, output):
    prefix = f"MPC-REDUX-{version}"
    portable, setup = f"{prefix}-portable.zip", f"{prefix}-setup.exe"
    assets = [portable, setup, portable + ".sha256", setup + ".sha256", "SHA256SUMS.txt"]
    base = f"https://github.com/rainxh11/mpc-redux/releases/download/v{version}/"
    for name in assets:
        download(base + name, work / name, LIMIT if name in (portable, setup) else 16384)
    sums = parse_sums(work / "SHA256SUMS.txt", [portable, setup])
    for name in (portable, setup):
        sidecar = parse_sums(work / (name + ".sha256"), [name])
        actual = sha256(work / name)
        if actual != sums[name] or actual != sidecar[name]:
            raise ValueError(f"Checksum mismatch: {name}")
    bucket = json.loads((ROOT / "bucket/mpc-redux.json").read_text(encoding="utf-8"))
    bucket_match = bucket["version"] == version
    if bucket_match:
        entry = bucket["architecture"]["64bit"]
        if entry["url"] != base + portable or entry["hash"].lower() != sums[portable]:
            raise ValueError("Portable release differs from the matching Scoop bucket pin")
    print("Verified published downloads and checksum files; bucket pin:", "matched" if bucket_match else "not available for this version", flush=True)

    app = work / "app"
    app.mkdir()
    with zipfile.ZipFile(work / portable) as archive:
        entries = archive.infolist()
        if len(entries) != len(PAYLOAD) or {entry.filename for entry in entries} != PAYLOAD:
            raise ValueError("Unexpected portable ZIP entries")
        if sum(entry.file_size for entry in entries) > LIMIT or any(entry.is_dir() for entry in entries):
            raise ValueError("Invalid portable ZIP payload size")
        archive.extractall(app)
    expected_version = tuple(map(int, version.split(".")))
    for binary in (work / setup, app / "MPC-REDUX.exe"):
        if file_version(binary) != (*expected_version, 0):
            raise ValueError(f"Unexpected version resource: {binary.name}")
    env = {key: value for key, value in os.environ.items() if not key.upper().startswith("MPC_REDUX_")}
    env.update(LOCALAPPDATA=str(app), APPDATA=str(app), TEMP=str(work), TMP=str(work))
    setup_result = subprocess.run([str(work / setup), "--verify"], cwd=work, env=env,
                                  timeout=120, check=False, creationflags=subprocess.CREATE_NO_WINDOW)
    if setup_result.returncode:
        raise RuntimeError(f"Setup --verify failed: exit {setup_result.returncode}")
    print("Published setup verified its embedded manifest and payload", flush=True)

    exe = app / "MPC-REDUX.exe"
    exe.with_suffix(".ini").write_text(PROFILE, encoding="utf-16")
    settings, bindings = work / "settings.tsv", work / "bindings.tsv"
    env.update(MPC_REDUX_REPORT_ONLY="1", MPC_REDUX_SETTINGS_REPORT=str(settings),
               MPC_REDUX_BINDINGS_REPORT=str(bindings))
    startup = subprocess.STARTUPINFO()
    startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
    startup.wShowWindow = subprocess.SW_HIDE
    player = subprocess.run([str(exe), "/new"], cwd=app, env=env, timeout=90,
                            startupinfo=startup, check=False)
    if player.returncode:
        raise RuntimeError(f"Published backend report failed: exit {player.returncode}")
    if not settings.is_file() or not bindings.is_file():
        raise RuntimeError("Published backend did not produce both reports")
    if settings.stat().st_size > 2_000_000 or bindings.stat().st_size > 2_000_000:
        raise ValueError("Report exceeds size limit")
    count = verify_settings(settings)
    verify_bindings(bindings)
    shutil.copyfile(settings, output / "settings.tsv")
    shutil.copyfile(bindings, output / "bindings.tsv")
    (output / "summary.json").write_text(json.dumps({
        "version": version, "checksums": sums, "bucket_pin_matched": bucket_match,
        "settings_rows": count, "setup_verify": "passed", "backend_report": "passed",
        "gui_acceptance": "not performed",
    }, indent=2) + "\n", encoding="utf-8")
    print(f"Verified {count} linked settings rows and native default bindings; GPUI was not opened", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", required=True, help="Published numeric release version")
    parser.add_argument("--output", type=Path, required=True, help="New directory for bounded reports")
    args = parser.parse_args()
    if not re.fullmatch(r"\d+\.\d+\.\d+", args.version):
        parser.error("Version must be numeric, for example 0.1.23")
    if os.name != "nt":
        parser.error("Windows is required")
    if not __debug__:
        parser.error("Python assertions must be enabled for the reused acceptance checks")
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=False)
    with tempfile.TemporaryDirectory(prefix="release-acceptance-", dir=output.parent) as temp:
        run(args.version, Path(temp), output)


if __name__ == "__main__":
    main()
