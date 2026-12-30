"""Collect redistributable notices from both Windows release graphs and the prepared native tree."""
import argparse
import html
import json
from pathlib import Path
import re
import subprocess

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "licenses"
NATIVE = ROOT / ".cache/native/MPC-BE-1.9.3"
EXT = NATIVE / "src/ExtLib"
TARGET = "x86_64-pc-windows-msvc"


def read(path):
    return path.read_text(encoding="utf-8-sig")


def extra(name):
    return read(OUT / "supplemental" / f"{name}.txt")


def plain_html(text):
    return html.unescape(re.sub(r"<[^>]*>", "", text))


def command(*args):
    return subprocess.check_output(args, cwd=ROOT).decode("utf8")


def packages(manifest, package, features):
    args = ["--locked", "--manifest-path", manifest, "--features", features]
    # cargo metadata alone includes dev, optional and non-shipping packages.
    tree = command("cargo", "tree", *args, "-p", package, "--target", TARGET,
                   "--edges", "normal,build", "--prefix", "none", "--format", "{p}")
    wanted = {tuple(line.split()[:2]) for line in tree.splitlines()}
    graph = json.loads(command("cargo", "metadata", *args, "--format-version", "1",
                               "--filter-platform", TARGET))
    for crate in graph["packages"]:
        key = (crate["name"], "v" + crate["version"])
        if key in wanted:
            wanted.remove(key)
            if crate["source"]:
                yield crate
    if wanted:
        raise ValueError(f"Missing Cargo metadata for {wanted}")


def rust_notices(crate, apache, mit):
    name = crate["name"]
    root = Path(crate["manifest_path"]).parent
    files = sorted(p for p in root.iterdir() if p.is_file() and re.match(
        r"^(licen[sc]e|copying|copyright|notice|patents|unlicense)(?:$|[._-])", p.name, re.I))
    # Include vendored libraries and Unicode tables, excluding test/example assets.
    for relative in ("aws-lc/LICENSE", "aws-lc/third_party/fiat/LICENSE", "zstd/LICENSE",
                     "zstd/COPYING", "src/unicode_tables/LICENSE-UNICODE", "src/spin/LICENSE"):
        if (root / relative).is_file():
            files.append(root / relative)
    docs = [read(path) for path in files]
    if not docs:
        # Workspace licenses missing from the .crate archive. Sources in licenses/README.md.
        source = {
            "accesskit_consumer": "accesskit", "accesskit_windows": "accesskit",
            "lyon_geom": "lyon", "lyon_path": "lyon", "svg_fmt": "rust_debug",
            "profiling-procmacros": "profiling", "assert_cfg": "Zlib",
        }.get(name, name)
        if name.startswith("librqbit"):
            source = "rqbit"
        if name.startswith("zune-"):
            source = "Zlib"
        if name in ("seahash", "unrar_sys", "service-builder", "service-builder-macro", "mac"):
            docs.append(mit)
        else:
            docs.append(extra(source))
    if "Apache-2.0" in crate["license"] and not any("END OF TERMS AND CONDITIONS" in d for d in docs):
        docs.append(apache)
    if max(map(len, docs)) < 600:
        raise ValueError(f"Missing license text for {name}")
    if crate["authors"]:
        docs.insert(0, "Authors: " + ", ".join(crate["authors"]))
    return docs


def native(add, toolkit, mit):
    gpl = read(NATIVE / "LICENSE.txt")
    add("MPC-BE 1.9.3", "GPL-3.0-or-later", gpl, read(NATIVE / "docs/Authors.txt"))
    add("MPC Video Renderer 0.11.1.2636", "GPL-3.0-or-later", gpl)
    font = ROOT / "ui-design-system/FontPlan/fonts"
    add("Geist", "SIL Open Font License 1.1", read(font / "Geist/OFL.txt"))
    add("JetBrains Mono", "SIL Open Font License 1.1", read(font / "JetBrainsMono/OFL.txt"))
    add("Nerd Fonts", "Font & glyph licenses", read(font / "JetBrainsMono/Nerd-Fonts-LICENSE.txt"))
    add("GPUiKit", "MIT", read(ROOT / "crates/transport/LICENSE-GPUIKIT-MIT"),
        read(ROOT / "crates/preferences/src/gpuikit/LICENSE-MIT"))
    add("Compact Encoding Detection", "Apache-2.0", read(NATIVE / "src/Subtitles/compact_enc_det/LICENSE"))
    add("GCC runtime", "GPL-3.0 with GCC exception", read(toolkit / "GCC-exception-3.1.txt"), gpl)
    add("MinGW-w64", "ZPL-2.1", extra("mingw-w64"))
    add("Adaptive sharpen", "BSD-style shader notice", *[
        "\n".join((NATIVE / f"distrib/{folder}/Adaptive sharpen.hlsl").read_text(encoding="cp1252").splitlines()[2:25])
        for folder in ("Shaders", "Shaders11")
    ])
    add("AMD Display Library", "SDK header notice",
        "\n".join(read(NATIVE / "include/adl/adl_sdk.h").splitlines()[:6]))
    add("libdivide 5.1.0", "BSL-1.0 OR Zlib",
        "\n".join(read(NATIVE / "include/libdivide.h").splitlines()[:9]), extra("BSL-1.0"), extra("Zlib"))
    add("HTML entities", "BSL-1.0", read(NATIVE / "src/DSUtil/entities.cpp").split("*/")[0][2:],
        extra("BSL-1.0"))
    add("WindowsUserChoice", "MPL-2.0", extra("MPL-2.0"))
    add("Windows Display Driver Model headers", "MIT", "Copyright (c) Microsoft Corporation.", mit)

    remaining = {d.name for d in EXT.iterdir() if d.is_dir()}

    def component(folder, label, terms, *paths):
        remaining.discard(folder.split("/")[0])
        add(label, terms, *(read(EXT / folder / p) for p in paths))

    def header(path, *, block=0, lines=None):
        value = read(EXT / path)
        remaining.discard(path.split("/")[0])
        if lines:
            return "\n".join(value.splitlines()[:lines])
        return re.findall(r"/\*(.*?)\*/", value, re.S)[block].strip("*- \n")

    component("Bento4", "Bento4", "GPL-2.0", "LICENSE.txt")
    component("Detours", "Microsoft Detours", "MIT", "LICENSE")
    component("ffmpeg", "FFmpeg", "GPL-3.0-or-later", "LICENSE.md", "COPYING.GPLv3")
    # Some FFmpeg files carry their own additional redistribution notices.
    notices = ["This software is based in part on the work of the Independent JPEG Group."]
    for path in (
        "libavcodec/aacsbr_fixed.c", "libavcodec/aom_film_grain_template.c",
        "libavcodec/jpeg2000htdec.c", "libavcodec/jrevdct.c", "libavcodec/nellymoser.h",
        "libavcodec/nellymoser.c", "libavcodec/nellymoserdec.c", "libavcodec/texturedsp.c",
        "libavcodec/vvc/itx_1d.c", "libavcodec/x86/vc1dsp_init.c", "libavcodec/x86/vc1dsp_mmx.c",
        "libavutil/avsscanf.c", "libavutil/fixed_dsp.c", "libavutil/fixed_dsp.h",
        "libavutil/mathematics.c", "libavutil/softfloat_tables.h",
    ):
        comments = re.findall(r"/\*(.*?)\*/", read(EXT / "ffmpeg" / path), re.S)
        notice = next(c for c in comments if re.search("permission is hereby granted|redistribution and use", c, re.I))
        notices.append(path + "\n" + notice.strip())
    add("FFmpeg source notices", "BSD, MIT, Boost and IJG", *notices)
    component("lcms2", "Little CMS", "MIT", "COPYING")
    component("libbs2b", "libbs2b", "MIT", "COPYING")
    component("libpng", "libpng", "PNG Reference Library License", "LICENSE")
    component("nanosvg", "NanoSVG", "Zlib", "LICENSE.txt")
    component("rapidjson", "RapidJSON", "MIT & bundled notices", "license.txt")
    component("soxr", "SoX Resampler", "LGPL-2.1-or-later", "LICENCE", "COPYING.LGPL")
    component("speex", "Speex", "BSD", "COPYING")
    component("ui/ResizableLib", "ResizableLib", "Artistic License", "Artistic-License.txt")
    component("vvdec/vvdec", "VVdeC", "BSD & bundled notices", "LICENSE.txt",
              "thirdparty/VTM_license.txt", "thirdparty/simde/COPYING")
    component("ZenLib", "ZenLib", "Zlib", "License.txt")
    component("zlib", "zlib", "Zlib", "LICENSE")
    add("DirectShow BaseClasses & AsyncReader", "Microsoft Windows samples",
        header("BaseClasses/amfilter.h", lines=8), header("AsyncReader/asyncio.h", lines=8), extra("Win7Samples"))
    add("dav1d", "BSD-2-Clause", header("dav1d/dav1d.h"))
    add("Fraunhofer FDK AAC", "FDK AAC Codec Library", header("fdk-aac/aacdecoder_lib.h"))
    add("libFLAC", "BSD-3-Clause", header("libflac/include/FLAC/all.h"))
    add("Intel Media SDK", "MIT", header("mfx_dispatch/include/mfxvideo.h", lines=19))
    add("NVIDIA Video Codec SDK headers", "MIT", header("nv-codec-headers/include/ffnvcodec/nvEncodeAPI.h"))
    add("PFFFT", "FFTPACK", header("soxr/pffft.c", block=1))
    add("uavs3d", "BSD", header("uavs3d/source/decore/com_def.h"))
    add("Cool Scrollbar", "Freeware", header("ui/coolsb/coolscroll.c").split("VERSION HISTORY:")[0])
    add("CSizingControlBar", "Source notice", header("ui/sizecbar/sizecbar.h", lines=24))
    add("TreePropSheet", "Source notice", header("ui/TreePropSheet/TreePropSheet.h"))
    add("Logitech LCD SDK", "SDK agreement", header("ui/LCDUI/LCDUI.h", lines=19), extra("logitech"))
    add("MediaInfo", "BSD-2-Clause", plain_html(read(EXT / "MediaInfo/License.html")))
    remaining.remove("MediaInfo")
    if remaining:
        raise ValueError(f"Review new MPC-BE components: {remaining}")


def generate():
    entries = []
    texts = {}

    def add(name, license, *docs):
        indices = []
        for doc in docs:
            clean = "\n".join(line.rstrip() for line in doc.strip().splitlines())
            clean = re.sub(r"\n{3,}", "\n\n", clean)
            if not clean or "\ufffd" in clean:
                raise ValueError(f"Bad text for {name}")
            index = texts.setdefault(clean, len(texts))
            if index not in indices:
                indices.append(index)
        entries.append({"name": name, "license": license, "docs": indices})

    rust = Path(command("rustc", "--print", "sysroot").strip()) / "share/doc/rust"
    toolkit = rust / "licenses"
    apache = read(toolkit / "Apache-2.0.txt")
    mit = read(toolkit / "MIT.txt").split("Permission is hereby", 1)[1]
    mit = "MIT License\n\nPermission is hereby" + mit
    native(add, toolkit, mit)
    std = read(rust / "COPYRIGHT-library.html")
    front, *dependencies = re.split(r"<h3>📦 ", std)
    add("Rust standard library", "Apache-2.0 OR MIT", plain_html(front), apache, mit,
        read(toolkit / "Unicode-3.0.txt"))
    crates = {}
    for manifest, package, features in (("Cargo.toml", "canopy", "native"),
                                        ("installer/Cargo.toml", "mpc-redux-setup", "gui")):
        for crate in packages(manifest, package, features):
            crates[crate["id"]] = crate
    for crate in sorted(crates.values(), key=lambda c: (c["name"], c["version"])):
        if crate["name"] == "unrar_sys":
            add("UnRAR", "UnRAR source license", read(Path(crate["manifest_path"]).parent / "vendor/unrar/license.txt"))
        add(f"{crate['name']} {crate['version']}", crate["license"], *rust_notices(crate, apache, mit))
    # Rust ships its own notices for standard-library build dependencies.
    if not dependencies:
        raise ValueError("Rust standard library notices not found")
    for dep in dependencies:
        title, body = dep.split("</h3>", 1)
        docs = [plain_html(body.split("<details>")[0]), *map(html.unescape, re.findall("<pre>(.*?)</pre>", body, re.S))]
        if len(docs) == 1:
            terms = docs[0].split("License:")[-1].strip()
            for code, text in (("MPL-2.0", extra("MPL-2.0")), ("Apache-2.0", apache),
                               ("MIT", mit), ("LLVM-exception", read(toolkit / "LLVM-exception.txt"))):
                if code in terms:
                    docs.append(text)
            if len(docs) == 1:
                raise ValueError(f"Missing Rust notice for {title}")
        add(title, "Rust standard library dependency", *docs)
    print(f"{len(crates)} external Cargo packages, {len(entries)} entries, {len(texts)} distinct texts")
    return json.dumps({"entries": entries, "texts": list(texts)}, ensure_ascii=False, indent=1) + "\n"


def verify_player(player, catalog):
    if catalog.read_bytes() not in player.read_bytes():
        raise ValueError(f"Catalog missing or stale in {player}")
    log = NATIVE / "_obj/Release_x64/mpc-be/mpc-be.tlog/link.read.1.tlog"
    binaries = {Path(p).name for p in log.read_text(encoding="utf-16").splitlines()
                if "\\LIB64\\" in p and p.endswith((".LIB", ".A"))}
    if binaries != {"FDK-AAC.LIB", "LGLCD.LIB", "LIBDAV1D.A", "LIBGCC.A", "LIBMINGWEX.A"}:
        raise ValueError(f"Review native binary notices for {sorted(binaries)}")
    print(f"Verified embedded catalog in {player} and {len(binaries)} native lib64 inputs")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--player", type=Path, help="Also verify the linked binary and MSBuild inputs")
    args = parser.parse_args()
    catalog = OUT / "catalog.json"
    data = generate()
    if args.check or args.player:
        if data != read(catalog):
            raise SystemExit("Stale license catalog. Run python scripts/licenses.py and review the changes.")
        if args.player:
            verify_player(args.player, catalog)
    else:
        catalog.write_text(data, encoding="utf8", newline="\n")
