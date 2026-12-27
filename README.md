<p align="center">
  <img src="assets/logo.png" alt="MPC-REDUX logo" width="112">
</p>
<h1 align="center">MPC-REDUX</h1>
<p align="center">
  A Windows x64 media player with a new Rust and GPUI interface built around MPC-BE 1.9.3.
</p>
<p align="center">
  <a href="https://github.com/rainxh11/mpc-redux/releases">Releases</a> ·
  <a href="docs/releases/v0.1.1.md">What's new in 0.1.1</a> ·
  <a href="docs/guide.md">Player and build guide</a> ·
  <a href="#screenshots">Screenshots</a>
</p>

![Canopy theme with the playback controls over a forest scene in Princess Mononoke](docs/screenshots/canopy-play.jpg)

Open a local movie, paste a link, or drop an archive onto the player. MPC-REDUX keeps MPC-BE’s native playback engine, decoders, filters and subtitle renderer in the same executable. The English interface includes ten themes, searchable settings and a timeline that shows which parts of a video are ready to play.

## Get started

Choose a Windows x64 package from [Releases](https://github.com/rainxh11/mpc-redux/releases).

| Package | How to use it |
| --- | --- |
| `MPC-REDUX-0.1.1-portable.zip` | Extract the whole ZIP and run `MPC-REDUX.exe`. Preferences can still be saved in your Windows profile. |
| `MPC-REDUX-0.1.1-setup.exe` | Run the per-user installer and choose an empty folder. You can add a desktop shortcut during setup. |

The builds are unsigned. To check a download, run the following in PowerShell from your download folder and compare the hash with the matching entry in `SHA256SUMS.txt`.

```powershell
Get-ChildItem MPC-REDUX-0.1.1-*.zip, MPC-REDUX-0.1.1-*.exe |
    Get-FileHash -Algorithm SHA256 | Format-List Path, Hash
```

Press **Ctrl+Q** to open a file, **Space** to pause, **Enter** to toggle fullscreen and **Ctrl+G** to jump to a time or frame. Right-click the video for playback tools. **Alt+Enter** is disabled.

### Install with Scoop

Add the project bucket once, then install MPC-REDUX on Windows x64.

```powershell
scoop bucket add mpc-redux https://github.com/rainxh11/mpc-redux
scoop install mpc-redux/mpc-redux
```

The [Scoop manifest](bucket/mpc-redux.json) downloads the portable ZIP from GitHub Releases and verifies its SHA-256 checksum. Launch **MPC-REDUX** from the Start menu or run `mpc-redux "C:\Videos\movie.mkv"`. Use `scoop update mpc-redux` to upgrade and `scoop uninstall mpc-redux` to remove the player.

## Added features

- **Torrent streaming.** Drop a `.torrent` or paste a magnet with **Ctrl+V**. A single video starts automatically. For a collection, choose a file by name and size. The player shows transfer speed, verified bytes, total size and available ranges. [rqbit](https://github.com/ikatson/rqbit) shares pieces with peers while the session is active.
- **HTTP downloads during playback.** Paste a direct video URL to save it under `Downloads\MPC-REDUX`. Servers with byte-range support use up to eight connections by default. Choose 1–32 in Playback settings. If ranges are unavailable, a warning explains that the download will start at the beginning over one connection.
- **ZIP and RAR playback.** Play a video without extracting it to disk. The seekbar shows the current RAM buffer. Its default target is 60 seconds at the total bitrate, capped at 512 MiB. Both limits are adjustable. Seeking outside the buffer may take time while the archive decompresses.
- **Subtitles in one place.** Press **Alt+S** to switch between embedded tracks, torrent subtitles and nearby files, or **Ctrl+L** to browse the disk. Adjust encoding, typeface, weight, size, colors, outline and shadow. **Ctrl+6** opens subtitle timing.
- **Searchable settings.** Press **O**, then **Ctrl+F** to find options across every category. Edit a result directly or click anywhere on a switch row. Under Appearance, choose a theme and set the control background to windowed only, always or never. Fullscreen starts without the gradient.
- **Playback tools.** Inspect MediaInfo reports, build shader chains, edit playlists and export stills or thumbnail sheets. Open **About → Licenses** with **Ctrl+F1** to read the bundled notices offline.

![Tide theme streaming Project Hail Mary with download rate, file progress and available ranges on the seekbar](docs/screenshots/tide-streaming.jpg)

*Project Hail Mary* during live torrent playback in Tide. The highlighted ranges represent verified bytes. Their time positions are approximate for variable-bitrate video.

## Screenshots

These screenshots from MPC-REDUX 0.1.0 show *Princess Mononoke* at different points in the film. Select any screenshot for the full 1600 × 900 view.

| Canopy · Seek preview | Signal · Playlist |
| --- | --- |
| ![Thumbnail preview above the timeline](docs/screenshots/canopy-preview.jpg) | ![Playlist beside the current video](docs/screenshots/signal-playlist.jpg) |
| **Slate · Subtitles** | **Fjord · Audio** |
| ![Available subtitle languages](docs/screenshots/slate-subs.jpg) | ![Audio track selection](docs/screenshots/fjord-audio.jpg) |
| **Canopy · Appearance** | **Fjord · Settings search** |
| ![Ten theme swatches in Appearance](docs/screenshots/canopy-settings.jpg) | ![Global results for the small jump setting](docs/screenshots/fjord-search.jpg) |
| **Porcelain · Shortcuts** | **Mist · Subtitle style** |
| ![Keyboard command bindings](docs/screenshots/porcelain-keys.jpg) | ![Subtitle font controls and preview](docs/screenshots/mist-substyle.jpg) |
| **Ember · Shaders** | **Orbit · Go to position** |
| ![Shader selector and playback chain](docs/screenshots/ember-shader.jpg) | ![Go to a time or frame](docs/screenshots/orbit-jump.jpg) |
| **Iris · Player menu** | **Iris · About** |
| ![Player menu over the film](docs/screenshots/iris-menu.jpg) | ![MPC-REDUX logo and version in the About window](docs/screenshots/iris-about.jpg) |
| **Ember · Playback** | **Fjord · Playback** |
| ![Warm playback controls in Ember](docs/screenshots/ember-play.jpg) | ![Fjord controls over a green landscape](docs/screenshots/fjord-play.jpg) |

The films pictured belong to their respective rights holders. No video files are bundled with the player.

## Build and licensing

The [build guide](docs/guide.md#build) covers the Windows toolchain, native build, packaging and playback tests. See the [MPC-BE license](MPC-BE-1.9.3/LICENSE.txt) and [third-party notices](licenses/README.md) for license details.

## Acknowledgements

Thank you to Gabest and the original Media Player Classic contributors, the **MPC-BE** and **MPC-HC** teams, and everyone who maintains **FFmpeg**, **VideoLAN** (VLC, libVLC and dav1d), **MediaArea** (MediaInfo) and the DirectShow ecosystem.

Thanks also to the developers of **rqbit**, **GPUI** at Zed, **GPUiKit** and **service-builder**, the creators of Geist and JetBrains Mono, and the maintainers of the libraries and tools that make MPC-REDUX possible.
