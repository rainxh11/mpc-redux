# Embedded notices

The player embeds `catalog.json` with Rust's `include_str!`. Each entry in the sidebar refers to one or more complete texts by index. Identical texts are stored once. Reading the licenses works offline in a standalone executable.

The unmodified `mpc-filters/MpcVideoRenderer64.ax` is [MPC Video Renderer 0.11.1.2636](https://github.com/Aleksoid1978/VideoRenderer/tree/0.11.1) from MPC-BE 1.9.3's MPC_components. The linked source includes its build instructions and submodule references. When updating the renderer, update the private installation directory, COM manifest, playback test and license entry together.

## Updating the catalog

Use Python 3.10+, the pinned Rust toolchain with its standard documentation, both checked-in Cargo lockfiles and the source copy prepared by `scripts/native-build.ps1 -PrepareOnly`. Run these commands from the repository root.

```powershell
python scripts/licenses.py
python scripts/licenses.py --check
```

After rebuilding the player, check that its embedded bytes match the catalog and that MSBuild used the expected external binary libraries.

```powershell
python scripts/licenses.py --player target/player/MPC-REDUX.exe
```

The UnRAR source license is embedded separately from the Rust binding notice. The generator reads it from `vendor/unrar/license.txt` in the locked `unrar_sys` crate. The generator enumerates Windows x64 normal and build dependencies for the native player and GUI installer. It includes the upstream Rust standard library's separate dependency notices, which cover multiple targets. The native list uses the MPC-BE 1.9.3 release and its prepared submodules, including licenses in source headers, shader files and the supplied font directories. The check flags new top-level ExtLib directories, unhandled package notices, stale catalog content and changes to linked lib64 archives.

## Supplemental text sources

These files supply notices omitted from some package archives or included only by reference. Line endings and trailing whitespace are normalized.

| File | Source |
| --- | --- |
| accesskit | [AccessKit workspace](https://github.com/AccessKit/accesskit/blob/a55d3e1a18bb9ef0e4bccc9083fb13c3e0ad8969/LICENSE-MIT) |
| governor | [Governor](https://github.com/boinkor-net/governor/blob/9f3a79dd47dd32acd589c562b8d4fefe99b93372/LICENSE) |
| gpui-kit | [Longbridge GPUI Kit](https://github.com/longbridge/gpui-kit/blob/e97fe438129c5e4ccab504f2e6fafd9a4e396bba/LICENSE-APACHE) |
| lyon | [Lyon workspace](https://github.com/nical/lyon/blob/db98d26a1a90076a7a894262dcb51117eef643c8/LICENSE-MIT) |
| profiling | [Profiling](https://github.com/aclysma/profiling/blob/8271551172eb6fa4cba47369aedd93790c623df9/LICENSE-MIT) |
| rqbit | [rqbit workspace](https://github.com/ikatson/rqbit/blob/4309d38769ef93f6ee4f01a1ab147009a197fa8f/LICENSE) |
| rust_debug | [svg_fmt workspace](https://github.com/nical/rust_debug/blob/93f414cd572b5c2781df93dbdc068ed13443d05a/LICENSE) |
| taffy | [Taffy](https://github.com/DioxusLabs/taffy/blob/d0ab9cf7344d702d2d24774d31e5237bde989c14/LICENSE) |
| Zlib | [Zlib terms from zune-image](https://github.com/etemesi254/zune-image/blob/fa2c767a01d7d9373911d0bf63e0588553d67e0e/LICENSE-ZLIB) |
| MPL-2.0, BSL-1.0 | Standard texts distributed in option-ext 0.2.0 and ryu 1.0.23 |
| Win7Samples | [Microsoft Windows classic samples](https://github.com/microsoft/Windows-classic-samples/blob/main/LICENSE) |
| mingw-w64 | [MinGW-w64](https://github.com/mingw-w64/mingw-w64/blob/master/COPYING) |
| logitech | [Logitech LCD SDK agreement reproduced in the Second Life viewer's Windows notices](https://github.com/secondlife/viewer/blob/e32242ba52e6da23f987a9f7df4f42267cd5b5fb/indra/newview/licenses-win32.txt) |

The MIT, Apache, Unicode, LLVM exception and GCC runtime exception texts also come from the pinned Rust documentation. For packages such as seahash and service-builder that declare MIT without shipping a license file, the catalog includes the manifest's authors and the standard terms. GPUiKit adaptations use the MIT notices already present in the transport and preferences crates.

## Review before distribution

The checks establish inventory and embedded text coverage. They cannot determine redistribution rights. In particular, review the bundled UnRAR terms alongside the player license, the FDK AAC section of the supplied FFmpeg `LICENSE.md`, the SDK agreements applicable to the exact proprietary binaries and toolchains, and the provenance of the supplied logo and file icons. The supplied Logitech headers refer to a separate SDK agreement. The supplemental copy above should be checked against the original SDK before distribution. The catalog does not assign licenses to the artwork or to external system components.
