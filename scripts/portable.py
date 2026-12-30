"""Bundle both Windows downloads and their checksums from one verified build."""
from hashlib import sha256
from pathlib import Path
from shutil import copyfile
from tempfile import TemporaryDirectory
from zipfile import ZipFile, ZIP_DEFLATED
import json
import re
import subprocess
import tomllib

TARGET = Path(__file__).resolve().parents[1] / "target"
PAYLOAD = {
    "MPC-REDUX.exe",
    "MPC-BE-LICENSE.txt",
    "fonts/Geist/OFL.txt",
    "fonts/JetBrainsMono/OFL.txt",
    "fonts/JetBrainsMono/Nerd-Fonts-LICENSE.txt",
}


def digest(path):
    with path.open("rb") as stream:
        result = sha256()
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            result.update(block)
        return result.hexdigest()


def package():
    version = tomllib.loads((TARGET.parent / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
    manifest = json.loads((TARGET / "setup/release-manifest.json").read_text(encoding="utf-8"))
    if (manifest["product"] != "MPC-REDUX" or manifest["version"] != version
            or not re.fullmatch(r"\d+\.\d+\.\d+(-[A-Za-z0-9.-]+)?", version)):
        raise ValueError("Player and installer release versions must agree.")
    items = {entry["path"]: entry for entry in manifest["items"]}
    if set(items) != PAYLOAD or len(items) != len(manifest["items"]):
        raise ValueError("Unexpected setup payload. Check the manifest and portable file list.")
    tag = f"v{version}"
    prefix = f"MPC-REDUX-{version}"
    output = TARGET / "releases" / tag
    notes = TARGET.parent / "docs/releases" / f"{tag}.md"
    description = notes.read_text(encoding="utf-8").rstrip()
    setup = TARGET / "setup" / f"{prefix}-setup.exe"
    expected = setup.with_suffix(".exe.sha256").read_text(encoding="ascii").split()
    output.parent.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=output.parent) as work:
        staging = Path(work)
        installer = staging / setup.name
        copyfile(setup, installer)
        if expected != [digest(installer), installer.name]:
            raise ValueError("Installer does not match its SHA-256 sidecar. Rebuild setup.")
        portable = staging / f"{prefix}-portable.zip"
        with ZipFile(portable, "w", compression=ZIP_DEFLATED) as archive:
            for name in sorted(items):
                archive.write(TARGET / "player" / name, name)
        with ZipFile(portable) as archive:
            for name, item in items.items():
                data = archive.read(name)
                if len(data) != item["size"] or sha256(data).hexdigest() != item["sha256"]:
                    raise ValueError(f"Setup differs from {name}. Rebuild setup before packaging.")
                if name == "MPC-REDUX.exe":
                    for suffix in ("ax", "manifest"):
                        renderer = TARGET.parent / "mpc-filters" / f"MpcVideoRenderer64.{suffix}"
                        if renderer.read_bytes() not in data:
                            raise ValueError(f"Missing or stale embedded {renderer.name}. Rebuild the player.")
        checksums = ""
        for asset in (portable, installer):
            line = f"{digest(asset)}  {asset.name}\n"
            (staging / (asset.name + ".sha256")).write_text(line, encoding="ascii", newline="\n")
            checksums += line
        (staging / "SHA256SUMS.txt").write_text(checksums, encoding="ascii", newline="\n")
        (staging / "release.md").write_text(
            f"{description}\n\n## SHA-256\n\n```text\n{checksums}```\n", encoding="utf-8", newline="\n")
        subprocess.run([
            "pwsh", "-NoProfile", "-File", str(TARGET.parent / "scripts/check-release.ps1"),
            "-ReleaseDir", str(staging), "-Version", version,
            "-Manifest", str(TARGET / "setup/release-manifest.json"),
        ], check=True)
        output.mkdir(exist_ok=True)
        for file in staging.iterdir():
            file.replace(output / file.name)
    print(f"Verified all {len(items)} payload files and prepared {tag} in {output}.")
    print(checksums, end="")


if __name__ == "__main__":
    package()
