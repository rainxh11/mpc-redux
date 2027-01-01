<p align="center">
  <img src="assets/logo.png" alt="MPC-REDUX logo" width="112">
</p>
<h1 align="center">MPC-REDUX</h1>
<p align="center">
  A Windows x64 media player with a new Rust and <a href="https://gpui.rs/">GPUI</a> interface built around MPC-BE 1.9.3.
</p>
<p align="center">
  <a href="https://github.com/rainxh11/mpc-redux/releases">Releases</a> ·
  <a href="docs/releases/v0.1.33.md">What's new in 0.1.33</a> ·
  <a href="#player-context-menu">Player menu</a> ·
  <a href="#find-subtitles-with-subsource">SubSource guide</a> ·
  <a href="docs/guide.md">Player and build guide</a> ·
  <a href="#screenshots">Screenshots</a>
</p>

![Canopy theme with the playback controls over a forest scene in Princess Mononoke](docs/screenshots/canopy-play.jpg)

## Install with Scoop

With [Scoop](https://scoop.sh/) installed on Windows x64, run these commands in PowerShell to add the project bucket and install MPC-REDUX.

```powershell
scoop bucket add mpc-redux https://github.com/rainxh11/mpc-redux
scoop install mpc-redux/mpc-redux
```

Launch **MPC-REDUX** from the Start menu or run `mpc-redux`. Update with `scoop update mpc-redux`.

## Get started

Open a local movie, paste a link, or drop an archive onto the player. MPC-REDUX keeps MPC-BE’s native playback engine, decoders, filters and subtitle renderer in the same executable. The English interface includes ten themes, searchable settings and a timeline that shows which parts of a video are ready to play.

Choose a Windows x64 package from [Releases](https://github.com/rainxh11/mpc-redux/releases).

| Package | How to use it |
| --- | --- |
| [MPC-REDUX-0.1.33-portable.zip](https://github.com/rainxh11/mpc-redux/releases/download/v0.1.33/MPC-REDUX-0.1.33-portable.zip) | Extract the whole ZIP and run `MPC-REDUX.exe`. Preferences can still be saved in your Windows profile. |
| [MPC-REDUX-0.1.33-setup.exe](https://github.com/rainxh11/mpc-redux/releases/download/v0.1.33/MPC-REDUX-0.1.33-setup.exe) | Run the per-user installer and choose an empty folder. You can add a desktop shortcut during setup. |

The builds are unsigned. To check a download, run the following in PowerShell from your download folder and compare the hash with the matching entry in `SHA256SUMS.txt`.

```powershell
Get-ChildItem MPC-REDUX-0.1.33-*.zip, MPC-REDUX-0.1.33-*.exe |
    Get-FileHash -Algorithm SHA256 | Format-List Path, Hash
```

Press **Ctrl+Q** to open a file, **Space** to pause, **Enter** to toggle fullscreen and **Ctrl+G** to jump to a time or frame. Right-click the video for playback tools. **Alt+Enter** is disabled.

## Added features

- **Recent media.** Launch the player without a file to replay the last item or browse recent files. For torrents and archives, the player remembers the video you selected.
- **[Player context menu](#player-context-menu).** Right-click the video to switch tracks, adjust playback speed, open an archive or inspect the current stream.
- **[SubSource subtitles](#find-subtitles-with-subsource).** Press **D** during playback to find subtitles for a movie or TV season. Choose a language, download a release and load the right episode straight from its ZIP.
- **Torrent streaming.** Drop a `.torrent` or paste a magnet with **Ctrl+V**. A single video starts automatically. For a collection, choose a file by name and size. Click the speedometer to limit downloads. Reopening a torrent reuses verified pieces until they expire. Set the temporary folder and retention period in **Settings → Playback → Torrents**. [rqbit](https://github.com/ikatson/rqbit) shares pieces with peers while the session is active.
- **HTTP downloads during playback.** Paste a direct video URL to save it under `Downloads\MPC-REDUX`. Servers with byte-range support use up to eight connections by default. Choose 1–32 in Playback settings. If ranges are unavailable, a warning explains that the download will start at the beginning over one connection.
- **ZIP and RAR playback.** Play a video without extracting it to disk. The seekbar shows the current RAM buffer. Its default target is 60 seconds at the total bitrate, capped at 512 MiB. Both limits are adjustable. Seeking outside the buffer may take time while the archive decompresses.
- **Subtitles in one place.** Press **Alt+S** to switch between embedded tracks, torrent subtitles and nearby files, or **Ctrl+L** to browse the disk. Adjust encoding, typeface, weight, size, colors, outline and shadow. **Ctrl+6** opens subtitle timing.
- **Searchable settings.** Press **O**, then **Ctrl+F** to find options across every category. Edit a result directly or click anywhere on a switch row. Under **Appearance**, choose **Light**, **Dark** or **System** for any of the ten palettes. System follows Windows by default. You can also show the control background in windowed mode only, always or never.
- **Playback tools.** Inspect MediaInfo reports, build shader chains, edit playlists and export stills or thumbnail sheets. Open **About → Licenses** with **Ctrl+F1** to read the bundled notices offline.

![Tide theme streaming Project Hail Mary with download rate, file progress and available ranges on the seekbar](docs/screenshots/tide-streaming.jpg)

*Project Hail Mary* during live torrent playback in Tide. The highlighted ranges represent verified bytes. Their time positions are approximate for variable-bitrate video.

## Player context menu

Right-click the video or press the **Menu** key. The top row opens **Subtitles**, **Audio tracks** and **Video tracks**. The available tracks depend on the file and the active splitter. In shorter windows, hover over a file action to see its keyboard shortcut.

![The Iris player menu with track selectors, playback controls, grouped file actions and media details](docs/screenshots/iris-menu.jpg)

Use the playback strip to skip ten seconds, pause, adjust volume or toggle fullscreen. Click the volume percentage for more audio controls. To seek to a specific point, use the main timeline or press **Ctrl+G**.

**Open & Manage** brings files, links, discs and archives together. Use **Previous frame** and **Next frame** to step through the video. Drag the **Playback speed** slider in 0.05× steps or click the multiplier to reset to 1×. Under **Media Info**, select **Media information** to open the full MediaInfo report when available.

Use **↑** and **↓** to move between commands and **Enter** to activate one. Click the **Back** arrow or press **←** to go back (**Alt+←** while editing text). Press **Esc** to dismiss the menu.

## Find subtitles with SubSource

### Get and save your API key

1. Sign in to [SubSource](https://subsource.net/) or create an account. Open your account dashboard, select **API**, generate a personal key and copy it. See [SubSource’s API guide](https://subsource.net/api-docs) for account limits.
2. In MPC-REDUX, press **O** to open **Settings**. Choose **Subtitles → Online subtitles → SubSource API key**.
3. Paste your key and select **Save**. The row changes from **Add key** to **Saved**. Windows Credential Manager keeps the key for your Windows account.

| Find the key setting | Paste the key and save |
| --- | --- |
| ![Settings with the SubSource API key row under Online subtitles](docs/screenshots/subsource-settings.png) | ![The masked key field and Save button](docs/screenshots/subsource-key.png) |

To replace a key, open **Saved** and paste a new one. To remove it, leave the field empty and select **Remove key**.

### Search while a video is playing

Press **D**, or open **Alt+S → Search SubSource…** if you use **D** for another command. Check the suggested title before selecting **Search**. For a TV episode, keep the season number in the query. For example, `Breaking Bad S01E02` finds season 1.

| 1. Edit the title and select Search | 2. Choose the movie or season |
| --- | --- |
| ![Search SubSource with a TV episode title filled in](docs/screenshots/subsource-search.png) | ![Matching titles with release years and seasons](docs/screenshots/subsource-titles.png) |
| **3. Choose your subtitle language** | **4. Select a release to download its ZIP** |
| ![Language choices for the selected season](docs/screenshots/subsource-languages.png) | ![English releases with ZIP identifiers and file counts](docs/screenshots/subsource-releases.png) |
| **5. Pick the file for your episode** | **6. Press Alt+S to check the active track** |
| ![Season pack with a separate SRT file for each episode](docs/screenshots/subsource-files.png) | ![The episode two subtitle selected for playback](docs/screenshots/subsource-selected.png) |

Match the release name to your video for better timing. Selecting a file loads it immediately for the current video. Use **Save subtitles** to keep a separate copy.

**Free-tier usage.** Opening the search window and typing use no requests. MPC-REDUX sends the search terms to SubSource when you search and never uploads your video. It reuses title searches for 24 hours, release lists for one hour and ZIPs for seven days, even after restarting. The [SubSource client](crates/subsource/README.md#quota-and-privacy) limits its disk cache to 128 MiB and explains how to clear it.

## Screenshots

Explore the player in different palettes with *Princess Mononoke*. Select a screenshot for the full 1600 × 900 view. The [player menu](#player-context-menu) and About screenshots show version 0.1.25.

| Canopy · Seek preview | Signal · Playlist |
| --- | --- |
| ![Thumbnail preview above the timeline](docs/screenshots/canopy-preview.jpg) | ![Playlist beside the current video](docs/screenshots/signal-playlist.jpg) |
| **Slate · Subtitles** | **Fjord · Audio** |
| ![Available subtitle languages](docs/screenshots/slate-subs.jpg) | ![Audio track selection](docs/screenshots/fjord-audio.jpg) |
| **Canopy · Appearance** | **Fjord · Settings search** |
| ![Canopy Appearance settings with Light, Dark and System previews and the color palettes](docs/screenshots/canopy-settings.jpg) | ![Global results for the small jump setting](docs/screenshots/fjord-search.jpg) |
| **Porcelain · Shortcuts** | **Mist · Subtitle style** |
| ![Keyboard command bindings](docs/screenshots/porcelain-keys.jpg) | ![Subtitle font controls and preview](docs/screenshots/mist-substyle.jpg) |
| **Ember · Shaders** | **Orbit · Go to position** |
| ![Shader selector and playback chain](docs/screenshots/ember-shader.jpg) | ![Go to a time or frame](docs/screenshots/orbit-jump.jpg) |
| **Iris · Player menu** | **Iris · About** |
| ![Player context menu in Iris](docs/screenshots/iris-menu.jpg) | ![MPC-REDUX 0.1.25 in the About window](docs/screenshots/iris-about.jpg) |
| **Ember · Playback** | **Fjord · Playback** |
| ![Warm playback controls in Ember](docs/screenshots/ember-play.jpg) | ![Fjord controls over a green landscape](docs/screenshots/fjord-play.jpg) |

The films pictured belong to their respective rights holders. No video files are bundled with the player.

## Build and licensing

The default Windows build uses MPC-BE. To try the [experimental Blood backend](docs/guide.md#experimental-blood-backend), run `./scripts/build.ps1 -Backend Blood` in PowerShell 7. It produces a separate player and uses its own settings directory by default.

The [build guide](docs/guide.md#build) covers the Windows toolchain, native build, packaging and playback tests. See the [MPC-BE license](MPC-BE-1.9.3/LICENSE.txt) and [third-party notices](licenses/README.md) for license details.

## Acknowledgements

Thank you to Gabest and the original Media Player Classic contributors, the **MPC-BE** and **MPC-HC** teams, and everyone who maintains **FFmpeg**, **VideoLAN** (VLC, libVLC and dav1d), **MediaArea** (MediaInfo) and the DirectShow ecosystem.

Thanks also to the developers of **rqbit**, **GPUI** at Zed, **GPUiKit** and **service-builder**, the creators of Geist and JetBrains Mono, and the maintainers of the libraries and tools that make MPC-REDUX possible.
