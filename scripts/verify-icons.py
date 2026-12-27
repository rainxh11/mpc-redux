"""Compare Windows resources and shell extraction without changing associations."""
import ctypes as c
from pathlib import Path
import struct

ROOT = Path(__file__).resolve().parents[1]
PLAYER = ROOT / "target/player/MPC-REDUX.exe"
KERNEL = c.WinDLL("kernel32", use_last_error=True)
SHELL = c.windll.shell32
for name in ("LoadLibraryExW", "FindResourceW", "LoadResource", "LockResource"):
    getattr(KERNEL, name).restype = c.c_void_p


def resource(module, number, kind):
    entry = c.c_void_p(KERNEL.FindResourceW(module, number, kind))
    if not entry:
        raise c.WinError(c.get_last_error())
    size = KERNEL.SizeofResource(module, entry)
    address = KERNEL.LockResource(c.c_void_p(KERNEL.LoadResource(module, entry)))
    assert size and address
    return c.string_at(address, size)


def verify(module, number, path):
    source = path.read_bytes()
    group = resource(module, number, 14)
    assert source[:6] == group[:6], path
    count = struct.unpack_from("<H", group, 4)[0]
    for i in range(count):
        src = 6 + i * 16
        dst = 6 + i * 14
        size, start = struct.unpack_from("<II", source, src + 8)
        icon_id = struct.unpack_from("<H", group, dst + 12)[0]
        assert source[src:src + 2] == group[dst:dst + 2], path
        assert resource(module, icon_id, 3) == source[start:start + size], path
    large, small = c.c_void_p(), c.c_void_p()
    assert SHELL.ExtractIconExW(str(PLAYER), -number, c.byref(large), c.byref(small), 1), path
    for icon in large, small:
        assert icon.value, path
        c.windll.user32.DestroyIcon(icon)
    return count


def main():
    module = c.c_void_p(KERNEL.LoadLibraryExW(str(PLAYER), None, 2))
    if not module:
        raise c.WinError(c.get_last_error())
    try:
        app = ROOT / ".cache/native/MPC-BE-1.9.3/src/apps/mplayerc"
        frames = verify(module, 128, app / "res/canopy.ico")
        assert (app / "res/canopy.png").read_bytes() == (ROOT / "assets/logo.png").read_bytes()
        assert resource(module, 210, c.c_wchar_p("FILE")) == (ROOT / "assets/logo.png").read_bytes()
        table = (app / "PPageFormats.cpp").read_text(encoding="utf8")
        assert "mpciconlib" not in table
        assert '#include "file_associations.inc"' in table
        registration = (app / "file_associations.inc").read_text(encoding="utf8")
        assert "GetProgramPath().GetString(), CanopyIconId(ext, filetype)" in registration
        mappings = {}
        for line in (ROOT / "native/file-icons.txt").read_text().splitlines():
            if line and not line.startswith("#"):
                number, name = line.split()
                assert f'{{L".{name}", {number}}}' in table
                mappings[name] = int(number)
        assert len(set(mappings.values())) == len(mappings)
        for path in (ROOT / "assets/file_icons").glob("*.ico"):
            frames += verify(module, mappings.pop(path.stem), path)
        assert not mappings
        print(f"Verified {frames} frames, shell extraction and embedded association targets")
    finally:
        KERNEL.FreeLibrary(module)


if __name__ == "__main__":
    main()
