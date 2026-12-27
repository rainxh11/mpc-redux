"""Package only the verified setup payload as a portable Windows player."""
from hashlib import sha256
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED
import json

TARGET = Path(__file__).resolve().parents[1] / "target"
PAYLOAD = {
    "MPC-REDUX.exe",
    "MPC-BE-LICENSE.txt",
    "fonts/Geist/OFL.txt",
    "fonts/JetBrainsMono/OFL.txt",
    "fonts/JetBrainsMono/Nerd-Fonts-LICENSE.txt",
}


def package():
    manifest = json.loads((TARGET / "setup/release-manifest.json").read_text(encoding="utf-8"))
    items = {entry["path"]: entry for entry in manifest["items"]}
    if set(items) != PAYLOAD or len(items) != len(manifest["items"]):
        raise ValueError("Unexpected setup payload. Check the manifest and portable file list.")
    output = TARGET / "MPC-REDUX-Windows-x64.zip"
    pending = output.with_suffix(".zip.tmp")
    try:
        with ZipFile(pending, "w", compression=ZIP_DEFLATED) as archive:
            for name in sorted(items):
                archive.write(TARGET / "player" / name, name)
        with ZipFile(pending) as archive:
            for name, item in items.items():
                data = archive.read(name)
                if len(data) != item["size"] or sha256(data).hexdigest() != item["sha256"]:
                    raise ValueError(f"Setup differs from {name}. Rebuild setup before packaging.")
        pending.replace(output)
    finally:
        pending.unlink(missing_ok=True)
    digest = sha256(output.read_bytes()).hexdigest()
    output.with_suffix(".zip.sha256").write_text(f"{digest}  {output.name}\n", encoding="ascii")
    print(f"Verified {len(items)} files in {output} against the setup manifest.")


if __name__ == "__main__":
    package()
