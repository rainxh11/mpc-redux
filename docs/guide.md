# MPC-REDUX player and build guide

MPC-REDUX is an English Windows x64 GPUI frontend for the supplied MPC-BE 1.9.3 source tree. The build links a Rust static library into the existing player executable. MPC-BE owns DirectShow, the renderer, audio, subtitle timing, track selection and media commands. Windows and installed optional filters still provide their normal system components.

## Launch

Run `target/player/MPC-REDUX.exe` after building. Use Ctrl+Q for a file, Ctrl+O for **Open media** with optional audio and subtitle files, or drop a video, ZIP, RAR or torrent onto the player. Ctrl+V opens a copied HTTP link or magnet URI immediately. Pasting ordinary local files from Explorer or a quoted path list starts playback when the queue is empty. Otherwise it appends them in clipboard order to the current regular playlist without interrupting playback. Drop a subtitle onto an open video to switch tracks, or select a video and its subtitles together. You can also drop a subtitle while a torrent, archive or link is opening. It follows the first video you choose. Cancelling or switching to a different video clears the pending subtitles. Command-line media arguments also work.

Launch without a file to see **Last opened** and a scrollable **Recent files** list below the open buttons. Press Play beside the filename to reopen it. For torrents and archives, MPC-REDUX remembers the selected video and prompts again if it cannot uniquely match that video. The start screen follows the history switch and the recent file count. It omits temporary playback addresses, URLs with credentials, and most URLs with query parameters. Magnet history keeps the info hash and public discovery details.

To start a new player with a copied link, run `MPC-REDUX.exe /new /clipboard`. Add `/start 12000` to begin 12 seconds in, or use `/startpos 00:00:12`. These offsets also apply after a torrent resolves. Use `/volume 37` for 37% volume, `/dub "audio.flac"` for external audio and `/sub "captions.srt"` for a subtitle file.

With **Multiple instances** set to **Use same process for every file**, opening a torrent, magnet link, archive or HTTP video goes through the running player's chooser and download controls. Use `/fullscreen` to enter fullscreen once the video opens. Press Enter to return to windowed playback. Opening a local video in the same player releases the previous stream.

- Enter toggles fullscreen. Alt+Enter is disabled. Ctrl+Enter retains the original fullscreen command. Space toggles playback. Playback shortcuts and media buttons go straight to MPC-BE unless an earlier queued command must run first. Escape dismisses the active panel or cancels a seek first. In fullscreen, an unassigned Escape returns to the window and pauses playback. An existing Escape binding, even with a modifier, disables that fallback. Subtitle positions stay fixed when the controls appear. If the controls cover a caption, press H to hide them and move the pointer to restore them. An existing H binding takes priority.
- Press the left mouse button on the video or the play button to pause or resume immediately. The hand pointer marks the video and active controls. If the press becomes a window drag or a fullscreen double-click, the player restores the previous playback state. To use two rapid clicks in the same spot as independent presses, set **Mouse → Double click** to **None**. Drag the video or empty player with either mouse button to move the window. A right-click without a drag opens the menu. The outer edges and corners resize the window, including the edges over Close.
- In **Settings → Mouse**, assign the middle, back and forward buttons and each wheel direction separately. These three buttons run their commands on release. For example, bind **Shift + Wheel up** to the previous subtitle track while keeping ordinary scrolling for volume. Holding the right button while scrolling suppresses the context menu.
- In **Settings → Audio**, choose **Dual audio output** for two distinct renderers. Reopen the media after changing outputs. To use compression, enable **Audio filters**, choose **compand** and enter the arguments, or use **Compand filter preset**. Gain and processing changes apply during playback.
- For audio-only playback, choose **Settings → Playback → Audio window → Hide video area**. The title and controls stay visible. Menus get extra height, and switching back to video restores the regular window height.
- Use **Player → Volume** to change the level or mute audio. Scrolling over the speaker or volume slider uses **Settings → Audio → Volume step**. Each tick moves to the next multiple of the step. With a step of 7, scrolling up from 37% goes to 42%. Drag the slider to set an exact level.
- Click the playback time to switch between elapsed and remaining time. Right-click it to show milliseconds. You can also find both switches under **Settings → Advanced → Playback time**. The clock always shows milliseconds while **Subtitle resync** is open and returns to your preference when you close it. Ctrl+I controls the separate on-screen timer.
- Playback messages and the on-screen timer use the player palette and bundled JetBrains Mono. Under **Settings → Player → On-screen display**, choose Consolas or adjust the font size, shadow, and transparency. Reset the text and gradient colors to follow the player palette again. When madVR handles its own text overlay, it controls the appearance.
- Middle-click the seekbar to hide or restore preview images for the current video. This leaves your middle-button shortcut over the video unchanged. For a lasting choice, use **Settings → Appearance → Timeline**. If you enable **Seek previews** during playback, reopen the video to load its preview graph. **Chapter markers** is independent. Each option uses the saved MPC-BE profile value until you save a choice in MPC-REDUX.
- New profiles use **EVR Custom Presenter** for quicker visible resumes. To switch an existing profile, choose **Settings → Video → Video renderer → EVR Custom Presenter** and reopen the video. With external vsync, it can submit the first queued frame early. That frame may stay on screen longer while the next frame follows the playback clock. Other renderers control their own presentation timing.
- Double-click the empty player background to toggle fullscreen. Change **Double click** in the mouse settings to choose another action. **Open recent file when idle** controls the single click.
- The filled **GPU** indicator beside **CC** appears when MPC-BE reports hardware video decoding. Software decoding leaves it hidden even with GPU rendering enabled. In compact windows below 640 logical pixels the player replaces that control group with **More**.
- The playback header shows the filename first and the media title beneath it when the two differ. Search Settings for **Playback header** to show only the filename, show the full path or hide both lines. **Title bar text** controls the Windows taskbar title separately.
- Hover over the player in the Windows taskbar to use Previous, Stop, Play or Pause, Next and Fullscreen. Search Settings for **Taskbar thumbnail controls** to hide the buttons, playback status icon and progress indicator. The change takes effect during playback.
- **Pause minimized video** pauses playback when you minimize the player and resumes it when you restore the window. If you paused it yourself, it stays paused. Enable **Show tray icon** to minimize to the notification area. Click the tray icon to restore the player. Right-click it to open the player menu without restoring the window. You can play, pause, stop, mute or skip tracks from the menu. Escape closes the menu without changing playback.
- Open **Window** in the player menu to toggle individual controls, choose a layout preset or set when the player stays on top. During video playback, **Window size** resizes the player to 50%, 100%, 200% or Auto fit. These actions use the same shortcuts and settings as MPC-BE.
- Choose **Video frame** to change the current picture size, override the aspect ratio or rotate and flip the picture on supported renderers. **Pan and scan** stays open while you move or resize the picture. **Reset pan and scan** also restores the original rotation and clears flipping. Use **Settings → Video** for the default frame size of newly opened files.
- **Video renderer** shows the controls supported by the active presenter. Ctrl+J cycles through three statistics levels and off on EVR Custom Presenter and Sync, or toggles statistics on MPC Video Renderer. Ctrl+T toggles the tearing test on EVR Custom Presenter and Sync. **Stereo 3D** selects the video output mode and can swap left and right views. **Reset renderer settings** also resets synchronization and subtitle rendering options. Review the confirmation before restoring defaults.
- Right-click a playing video and use **Previous frame** or **Next frame** to step through it. **Stop** is in **Playback Tools**. Drag **Playback speed** above Media Info or click **−** and **+** to change the rate in steps of 0.05×. Click the multiplier to restore 1×. Use **Repeat** to loop the whole item or **Video tracks** to choose a video stream or DVD angle.
- **Search SubSource** stays above the track list in **Subtitles**. Press **D** during playback to search directly.
- In a player menu, move the focus outline with Up and Down or Tab and Shift+Tab. Home and End jump to the first and last choices. Page Up and Page Down move by a screen. Right opens a submenu, Left goes back and Escape closes the menu. Press Enter to activate the outlined choice. During playback with the menu closed, Enter toggles fullscreen.
- Press `[` at the start of a passage and `]` at the end to repeat it. The seekbar shows both marks. Press either key again to clear that point. Right-click and choose **A–B repeat** to see the precise times, mark or clear either point, or select **Reset A–B** to resume normal playback.
- In **Settings → Video → Fullscreen**, choose **Automatic display mode → In fullscreen** to match the display to the video's frame rate. Ctrl+Enter and the fullscreen button use the first enabled matching rule. Enter skips rate matching on entry. **Apply default display mode** can still change the mode on exit. **Before playback starts** also applies when opening a video in a window.
- Keep **Restore display mode on exit** enabled to return each changed display to its original mode when you quit. Turning it off allows MPC-BE to save the new Windows display mode. **Display mode change delay** accepts 0–9 seconds.
- Press **B** to pause, leave fullscreen and minimize. Restoring the player keeps playback paused. **Prevent minimize** applies when fullscreen moves the player to another monitor.
- Ctrl+C closes the current file. **Exit fullscreen at end** also applies when you close a file manually. With **Exit fullscreen on focus loss** enabled, switching to another app on the same monitor leaves fullscreen unless the current **Always on top** mode keeps the player pinned. Opening Settings or working on a different monitor keeps the video fullscreen.
- Ctrl+G opens **Go to position** for a loaded file or DVD title. It is unavailable during capture or in DVD menus. Enter a time such as `01:23.500` or choose **Frame** and enter a frame number. A comma followed by a rate such as `240, 24` overrides the detected frame rate. Enter submits the field and Escape cancels.
- Alt+G opens **Jump to**. Depending on the source, choose a chapter, Blu-ray playlist, online video format, DVD title or digital channel. Chapter times show where each chapter starts. Blu-ray times show playlist lengths. The check mark follows the active chapter. A DVD may temporarily prevent title or chapter changes.
- Ctrl+6 opens **Subtitle resync**. Double-click a cue to seek. Ctrl+click toggles individual cues and Shift+click selects a range. Search with Ctrl+F, press Enter to focus the results, then press Ctrl+A to select all matching cues. You can also extend a selection with Shift+Arrow or move with Ctrl+Arrow and toggle a cue with Ctrl+Space.
- F1 and F2 release start and end anchors, F3 and F4 pin each selected cue’s original times, and F5 and F6 pin the current playback time. F6 advances only when one cue is selected. **Reset all timings** affects the entire track, including cues hidden by search.
- For text subtitles, you can change the style, layer, actor or effect of several cues together. Duplicating cues selects the copies. Text and exact time fields are edited individually. VobSub supports timing shortcuts, separators and deletion. Changes apply to the live track. Choose **Save a copy** to write a file.
- Select **Style**, **Actor** or **Effect** to type a value or reuse one from the track. The list includes names outside your search results and styles that no cue uses yet. Use the arrow keys or click a choice, then press Enter or choose **Apply**.
- Select one text cue to see its font and character set. **Edit style** opens that named style in **Subtitle styles**. Changes preview on every cue using it. **Restore defaults** resets just that style, including its ASS transforms. **Cancel** reverses previews since the last **Apply**. To change the default style for the player, use **Settings → Subtitles**.
- Choose **Save a copy** in **Subtitle resync** and select ASS to keep named styles and layers. For SRT, enable **Save external style file** to keep a custom default style in a separate `.srt.style` file. Keep that file next to the subtitles. VobSub saves an `.idx` index and a `.sub` file together. The player asks before replacing an existing companion.
- Ctrl+7 opens the playlist. Select several local videos in the file picker, drop them together, or pass them on the command line. Use **Add files** to extend the current playlist. For archives and torrents this shortcut opens the video chooser.
- In the playlist, press F3 to focus search if that key is unassigned. Typing highlights the first match. Enter or F3 moves to the next match and wraps at the end. Escape clears search and returns focus to the selected item. Press Enter in the list to play it.
- Use the arrow keys, Home, End, Page Up or Page Down to navigate. Ctrl+click toggles individual entries and Shift extends a selection. Ctrl+A selects all and Ctrl+I inverts the selection. Ctrl+C copies the selected paths in playlist order. Ctrl+V appends files from the clipboard. F2 changes a playlist label and Delete removes selected entries from the list. Neither changes files on disk.
- Right-click an item or use its **…** button to copy its path, inspect file properties, move it or remove it. Removing an entry leaves the file on disk. **Shuffle** is on the main player menu. **Playlist options** lets you sort, restore the original order or clear the list after confirmation. Explorer tabs can sort by name, date or size and refresh the current folder.
- Use **Show in folder** on a local file to select it in Windows Explorer. In an Explorer tab, Backspace goes to the parent folder.
- Shift+Delete opens **Delete from disk** for entries on local fixed drives. Review the full paths, including any attached audio and subtitle files. **Cancel** or Escape leaves the selection intact. **Delete files** uses the Windows shell and may permanently delete files if recycling is unavailable. Use plain Delete to remove entries from the playlist only.
- Ctrl+8 opens **Capture**. Opening a device and recording are separate actions. Ctrl+9 opens the **Shader editor**. Choose a DX9 or DX11 source, use Ctrl+Enter to compile and preview, and Ctrl+S to save. Closing the editor restores the configured shader chain.
- Right-click for the player menu. Alt+S opens the subtitle chooser, Alt+A opens audio tracks, and Ctrl+L opens the Windows subtitle file picker. The chooser lists files beside the video and in the active torrent, including timed LRC captions. When opening multiple local videos together, explicitly selected subtitles apply to the first video.
- **CC → Subtitle search paths** lists matching files from **Settings → Subtitles → External subtitle search paths**. Separate folders with semicolons. A wildcard in the last folder name can match several directories. For `Show.mkv`, the player also lists every supported caption in `Subs\Show\`. On fixed drives the chooser checks the video folder for changes every two seconds. Use **Refresh subtitle files** to rescan configured paths or network shares. The folder under each filename distinguishes tracks with the same name.
- With the internal renderer, a loaded file in **In the video folder** or **Beside the archive** becomes a selectable track in that same group. If the file contains several languages, each stream gets its own row. Repeated track names include their track number. Other loaded files appear under **External tracks**.
- **Ctrl+L** starts in the current video folder for local videos. Choose **All files** for an unlisted extension. With the internal renderer, the last successfully loaded file in a selection becomes active. DirectVobSub uses the first file. The player discards the selection if you switch to another video while the dialog is open.
- Keep either chooser open to see track changes made with keyboard shortcuts. Embedded tracks appear as the video opens. The subtitle chooser looks for files in the video folder in the background, so you can select an embedded track while the folder is still being read.
- Open **Alt+S → Controls** to enable subtitles, force the default style, show only forced subtitles, choose a stereo layout or adjust timing. The menu uses the delay step from Settings. Position, text size, track styles and reload appear when supported by the active renderer and track.
- When saving a VobSub track, keep the exported `.idx` and `.sub` files together. You can continue viewing and seeking through the original track after export.
- Choose **Settings → Audio → Audio renderer properties** to reach the built-in MPC Audio Renderer controls, including WASAPI mode and sound device. External renderers can provide their own property pages. DirectSound system default and null outputs have no property page.
- When you load multiple subtitle files, the player reports how many failed and names the first one. If the playlist advances during loading, the remaining files are skipped.
- If a track switch fails, the chooser stays open and shows the current selection. Choose another track or retry. A rejected subtitle switch leaves any pending torrent subtitle download in progress.
- If playback advances while you are choosing audio files, the player discards the pending choices for the previous video.
- **Alt+A** groups attached files under **External audio**. Check the folder under each filename to distinguish copies. You can also search for the folder name in **Settings → Audio**.
- Open **Alt+A → Load audio file…** to attach one or more external audio files to the playing video. The player selects the last track in each newly attached file. Reopening an attached file keeps the current selection. If automatic selection fails, the chooser keeps the attached tracks available. **Audio controls** adjusts delay in 10 ms steps and switches the saved delay on or off. It also shows the gain and center level in dB. Automatic volume control hides the manual gain commands.
- Right-click and choose **Open disc**. Ctrl+D opens the DVD or Blu-ray folder picker directly. Select the disc root, `VIDEO_TS` or `BDMV`. The image picker lists formats supported by your active disc image driver. Choose **Refresh drives** after inserting a disc. Hidden optical drives stay hidden.
- During DVD title playback, Alt+S lists the disc’s subtitle languages and Alt+A lists its audio streams. Choosing a subtitle enables it. **Off** disables DVD subtitles without changing your file playback preference. A disc can restrict changes during menus or specific scenes.
- Hover over a DVD menu button to highlight it and click to activate it. Right-click and choose **DVD navigation** to open disc menus, move the selection or resume a title. The available actions depend on the disc. Alt+R opens the root menu, Alt+T opens the title menu and Alt+arrow keys move between buttons. Enter still toggles fullscreen.
- O opens **Settings**. Press Ctrl+F or click **Search all settings** in the title bar. Type part of a name, such as `zero hour`, to find **Show zero hours** in Advanced. Edit results directly. Escape clears the global search and returns to your page.
- Use **All sections** to narrow a page to one group, or search within that page. Click anywhere on a switch row to toggle it. Changes apply immediately. Filters and renderer changes may take effect when media is reopened.
- Open a dropdown to pick a value without leaving the page. Long lists include a filter. Use **↑** and **↓**, then **Enter** to select or **Esc** to dismiss.
- Click a number’s arrows to change it immediately. Click its value to type a number or use a slider where available. **Save** applies the draft and **Cancel** discards it.
- Click a color swatch to set the hue on the ring and adjust saturation and brightness inside the square. You can also select a preset or enter a six-digit hex color, then choose **Save**.
- To change where HTTP downloads are saved, search for **Download folder**, click the current path, then use the folder icon or type a path. Choose **Save** to apply it. In the external audio and subtitle search path editors, you can add several folders at once while keeping your existing entries.
- **Appearance → Control background** offers **Windowed only** (default), **Always**, and **Never**. This controls the gradients behind the title and playback controls independently of auto-hide.
- In **Appearance → Color mode**, choose **Light**, **Dark** or **System**. System is the default and follows Windows while the player is running. Each of the ten palettes has both variants. The split preview shows the dark and light versions side by side. Changing the palette keeps the selected mode.
- For separate light menus, dialogs or title bars in dark mode, enable **Use MPC-BE theme overrides** in **Appearance → Window and motion**. The switches in **Player → Interface** then use the light variant of your chosen palette. Choosing a color mode again turns overrides off. When the control background is hidden, the video header keeps its white lettering.
- Adjust **Theme brightness** and the red, green and blue channels to tint dark surfaces. **Theme face color** and **Theme outline color** customize playback icons. Edits preview while you type or move a slider. Choose **Save** to keep them or press Escape to discard them. **Reset theme colors** restores the palette's original colors without changing your dark theme switches.
- To reuse the current player dimensions at startup, resize the player in windowed mode. In **Settings → Player → Window size**, choose **Specified size** for **Startup window size**, then click **Use current window size**. The width and height use physical pixels.
- In fullscreen or compact view, move the pointer to the top edge to show the **Flybar**. It has shortcuts for Settings, File properties, fullscreen and the window controls. Click the lock to keep it visible across restarts. An unassigned Tab focuses the lock, Enter activates the focused button and Escape returns focus to playback. Turn off **Show flybar** in Settings to disable it.
- Search for **Toolbar size** to enlarge the playback buttons from 24 to 48. On narrower windows, some commands move into **More** to keep Play centered. **Playlist font size** scales filenames, durations and row heights from 100% to 200%.
- To change the **Open media** screen, search for **External logo file**, choose an image or enter its path, preview it, save it and turn on **Use external logo**. If the file is missing or disabled, the player looks for a supported `logo.*` image beside the executable before using **Built-in logo**. Choose **None** there to hide the built-in image. This leaves the application icon and About dialog unchanged.
- **Player** includes always-on-top modes, mouse assignments, window sizing, history, OSD styling and file associations. **Playback** includes HTTP connection count and destination. **Subtitles → Subtitle style** includes typeface, size, weight, character set, colors, opacity, placement, outlines and shadows. Set default text encoding in the Subtitles group.
- **Filters** includes built-in readers, splitters and decoders, external filter ordering and media type preferences. Third-party COM filters and renderers can provide their own property windows. The application options pages are rendered in GPUI.
- Ctrl+F1 or **About MPC-REDUX** in the player menu opens version information and a searchable offline license collection. See the [catalog notes](../licenses/README.md) before redistribution.
- **About → Check for updates** compares your version with the latest stable MPC-REDUX release on GitHub. Choose **View release on GitHub** to see the notes or **Update on exit** to apply it after closing the player.
- Under **Settings → Advanced → Updates and diagnostics**, new profiles check at every launch, including when opening media or starting fullscreen. Set the interval to 0 for every launch or 1–365 for a delay in days. Existing check preferences are preserved. Automatic installation is off by default. Enable **Install updates automatically on exit** to schedule new versions when a startup check finds one.
- For Scoop installs the updater runs `scoop update` followed by `scoop update mpc-redux` after exit. Other installs need a writable player folder. The updater checks the portable ZIP against its published SHA-256 checksum before replacing the program files. If an update fails, see `%TEMP%\MPC-REDUX-update-error.log`.
- **Settings → Player → Export settings** saves a TOML backup of native player preferences, appearance and download settings. The live file is `%USERPROFILE%\.mpc-redux\config.toml`. Close the player before replacing it with a backup. Keep backups private because they can include personal paths.
- An existing `MPC-REDUX.ini` beside the executable keeps the legacy portable profile. In that mode, export saves the native profile separately. Back up the JSON settings under `%LOCALAPPDATA%\MPC-REDUX` too.

### Download subtitles from SubSource

Press **O** and save your personal key under **Subtitles → Online subtitles → SubSource API key**. With a video open, press **D** or choose **Alt+S → Search SubSource…**. Review the title, select **Search**, then choose the movie or season, language, release and file inside the ZIP. See the [illustrated SubSource guide](../README.md#find-subtitles-with-subsource) for key setup and an episode example.

### Change a shortcut

Open **Settings → Hotkeys → Keyboard**, select a command and press a key combination. The number row and numeric keypad have separate bindings. Enter stays assigned to fullscreen and Alt+Enter stays disabled.

An imported character shortcut such as **Char 'a'** follows the typed character, including case and keyboard layout. **Numpad 1** remains a separate shortcut. Recording a replacement assigns the physical Windows key combination.

During capture, Escape cancels and Delete or Backspace clears the binding. To use one of those keys on its own, click **Assign Escape**, **Assign Delete** or **Assign Backspace**. Switching away from Settings cancels capture.

**Reassign shortcut** removes the key from the other commands listed in the warning. **Reset bindings** restores the selected commands' defaults, including mouse, media and remote assignments. A reset can leave two commands with the same key. The first matching command in MPC-BE's table wins. Select the command you want, enter the shared shortcut again and confirm reassignment to resolve the conflict.

See [configuration storage](config-storage-rust.md) for migration, backup and test details.

### Use a WinLIRC remote

Open **Settings → Hotkeys → WinLIRC**, enter the server address and port (for example `127.0.0.1:8765`) and enable WinLIRC. Check **Connection** for the current state. While this page is visible, the player retries a disconnected server once a second. Choose **Reconnect** to restart the connection manually.

Assign the remote button name to a command, or send the numeric MPC-BE command ID. Spaces in names become underscores. A repeat interval of 0 acts only on the initial press. An interval of 2 acts on the initial press and every second repeat.

### Open files from Explorer

In **Settings → Player → Formats**, choose **Open Formats as administrator** if needed. A separate window opens on the same display. Use Ctrl+F there to find an extension. The original player keeps playing and refreshes the file associations when the window closes. Enable **Show in Open with** for the formats you want. BitTorrent, ZIP and RAR each have a separate switch and are excluded from bulk media registration. Choose **Open Windows default app settings** to make MPC-REDUX the default for a file type.

After changing file icons or context menu actions, select **Apply shell integration settings**. **Remove all associations** also removes the three optional handlers. These actions affect machine-wide registration. The player leaves your Windows default app choices alone.

## Media and playback tools

Hover over the taskbar icon to preview the current video. The preview uses the displayed image from compatible video renderers. For audio, it uses embedded cover art when available. Search Settings for **Taskbar thumbnail controls** to turn the playback buttons and progress indicator on or off.

- Shift+F10 opens **File properties** for the current video. The tabs show file details, clip metadata, embedded resources when available, and a MediaInfo report for a file on disk. Choose **File properties** from a playlist item's menu to inspect it without starting playback. **Save as** exports attachment bytes or a UTF-16LE report.
- Choose **Recent files** to reopen a video. Search Settings for **Recent files in menu** to set the list length. **History** opens the full list. Confirming **Clear history** removes the entire playback history and keeps the media files.
- Choose **Favorites** to play a saved file or DVD at its saved position. Use **Add favorite** to save the current item or **Organize favorites** to edit the list. Only local playlist items and stable media addresses can be saved for later. The temporary addresses used by the streaming server expire with the session.
- You can assign separate shortcuts for **Recent files**, **History** and **Favorites**. In a menu, use the arrow keys to move and Enter to select. The Back arrow stays in the header while you scroll and returns to the menu you came from. Press Left to go back, or Alt+Left while editing text. Escape closes the menu. Panels opened directly from a shortcut have no previous menu.
- Opening a digital capture device also opens **Channels** when the navigation window was enabled. Close **Channels** to keep it hidden on subsequent device opens.
- **Playback tools** includes **Select shaders**, **Shader editor**, **Active filters**, **Pan and scan**, capture and tuner controls. Open **Subtitles → Timing** to adjust cues or **Subtitles → Controls → Subtitle styles** to edit styles. A shader draft previews on the active renderer. Cancel restores the previous chain. Subtitle styles edit the playing text track. Use Settings for global subtitle defaults.
- **Save media** offers a copy of the media, a still image, a sheet of thumbnails or the current subtitle track. Choose **Playlist → Save** to export the playlist. The destination picker belongs to Windows. Use **Tabs** in the playlist to create or rename playlists and Explorer tabs.
- Run `MPC-REDUX.exe /help` to browse command-line switches without opening a video. The same reference is available under **Playback tools**.

For implementation and coverage details see the [dialog inventory](dialog-audit.md).

## ZIP and RAR playback

Open a local ZIP or RAR to play from memory. For a split RAR, keep all volumes together and open the first file, usually `movie.rar` or `movie.part01.rar`. You can also open a continuation such as `movie.r00`. One video starts automatically. If there are several, select one by folder, filename and size. Embedded tracks, external files beside the archive and the subtitle picker remain available.

If an archive contains several videos and one fails to open, choose **Archive videos** to try another member. **Retry** reopens the entire archive. Closing a failed member releases its RAM buffer.

**Settings → Playback → Archive playback** controls the buffer duration and RAM limit for the next archive. The defaults are 60 seconds and 512 MiB. The player starts with at most 4 MiB while reading the media headers. Once the duration is known, the target is the member’s uncompressed byte length multiplied by the requested seconds and divided by the duration in seconds. This includes every muxed stream. The target is bounded by the member size and the configured cap. The cap covers cached video data. The archive decoder, playback graph and network stack also use memory.

The seekbar shows the current RAM window. Position on the timeline is approximate for variable-bitrate video. A forward seek beyond the window decompresses through the missing bytes. Seeking before it restarts decompression from the beginning. Reading metadata at the end of a large member can delay startup. Video data goes through a private loopback endpoint without extracting a media file. ZIP supports stored and Deflate entries. Encrypted archives are unsupported.

## Streaming

rqbit resolves magnets and local or remote torrent metadata. If a magnet includes direct peer addresses (`x.pe`), the player can also contact those peers to find the video. A single movie starts automatically. Multiple movies open a chooser with sizes, even if the magnet suggests a particular file.

The player waits for the first verified 64 KiB before opening the video so that a slow peer cannot cause MPC-BE’s format probe to time out. Seeking to an undownloaded section can take time while peers send the requested pieces. Colored intervals show verified byte ranges in the selected movie and approximate playback time for variable-bitrate media.

The toolbar shows verified bytes, total size, connected seeders (**S**), other connected peers (**P**), and download and upload speeds. MPC-REDUX shares pieces while the torrent is open. Click the speedometer to choose a download limit or **Unlimited**. A limit appears beside the gauge and applies to this and future torrents. In **Settings → Playback → Torrents**, you can also enter a custom rate from 16 to 1,048,576 KiB/s or use 0 for unlimited.

Choose **Torrent temporary folder** in the same section to set where new sessions store data. The default is the Windows temporary folder. A torrent and its matching magnet share a stable folder named `mpc-stream-<info hash>`. Reopening either rechecks the saved pieces and resumes the download. Close the torrent in any other player instance first.

**Keep temporary files (hours)** defaults to 24 hours after close. Choose 0 to delete on close or set a retention period of up to 8,760 hours. The player checks for expired inactive downloads at startup and once per minute while running. Changing the folder does not move previous downloads.

Open **CC → From this torrent** to download a subtitle. The internal renderer reads language and hearing-impaired tags from the original filename. The loaded track replaces its download row and keeps the original torrent path visible, so you can distinguish files with the same name in different folders. Choosing that track again switches directly to the loaded stream.

You can also request subtitles after the video finishes downloading. If the last seed disconnects during the switch, MPC-REDUX tries to reconnect automatically. Missing files still require an available peer.

The subtitle size includes its matching companion files. For example, selecting `movie.en.srt` also loads `movie.en.srt.style` from the same torrent folder. A VobSub index uses its matching `.sub` or, if absent, a `.rar` containing subtitle packets. Older indexes read their palette from the matching `.ifo`. The player reads packed VobSub data in memory using its built-in RAR reader. Keep these files together for local playback too.

A temporarily unavailable or incomplete HTTP range gets up to two retries. If the server reports that the file changed, reopen the link to download the new version. When a server omits the file size, the player can serve byte ranges to the decoder after the download finishes.

Direct HTTP files are saved under Downloads/MPC-REDUX by default. The downloader probes a single byte, validates Content-Range and opens up to eight simultaneous range requests by default. Choose 1–32 connections under Playback. An origin that sends a whole response gets one sequential transfer and an on-screen warning. Seeking beyond available data then waits for the intervening bytes. Some files need metadata near the end before playback can start. Existing files are preserved. Closing or replacing unfinished media cancels the transfer. Adaptive playlists and web pages use the native player.

## Build

Use PowerShell 7, Git, 7-Zip, rustup with the MSVC target, and Visual Studio 2022 Build Tools with MSVC 14.44.35207 and Windows SDK. Keep the supplied `MPC-BE-1.9.3` source directory beside Cargo.toml. Local samples are excluded from Git. Run from the repository root.

```powershell
./scripts/build.ps1 -Jobs 6
```

Rust 1.100.0 is pinned. The first build prepares pinned upstream submodules, MSYS and matching MFC/ATL packages under .cache/native. The overlay edits that build copy only. The release folder includes font and player licenses. GPUI uses the supplied Geist and JetBrains Mono fonts, custom GPUiKit controls and the monochrome SVG set. Windows extracts the main and file association icons directly from the player. Stable icon IDs are listed in [native/file-icons.txt](../native/file-icons.txt). Building does not register file associations.

The [Rust OSD crate](../crates/osd/src/lib.rs) renders playback messages and fullscreen controls. The [native adapter](../native/osd.inc) connects it to the video window and mixer. Run `cargo test --locked -p mpc-osd` on Windows to check font selection, sizing, message priority, and drawing. After a native build, run `python scripts/check-osd.py` to check the overlays in a running player with isolated profiles and a generated silent clip. Add `--output .cache/osd` to save the two message captures.

### Experimental Blood backend

The Windows x64 build offers two backends. Omitting `-Backend` selects the original MPC-BE player. Both builds can coexist.

| PowerShell command | Staged executable |
| --- | --- |
| `./scripts/build.ps1 -Backend Native` | `target/player/MPC-REDUX.exe` |
| `./scripts/build.ps1 -Backend Blood` | `target/player-blood/MPC-REDUX-Blood.exe` |

For the experimental build, also put [Blood](https://github.com/anomalyco/blood) and LLVM on `PATH`. This port has been tested with Blood 0.0.25, Clang, `llvm-lib`, `llvm-nm` and `llvm-readobj`. The build script downloads and checks a pinned FFmpeg 8.1.2 shared development bundle. For an existing copy, set `REDUX_FFMPEG` to the directory containing its `bin`, `include` and `lib` folders.

The Rust UI links the Blood code statically. The build checks the executable's imports before staging it. FFmpeg still supplies codec and device services through the C adapter. Keep the adjacent runtime DLLs with the executable. The experimental player uses `%LOCALAPPDATA%\MPC-REDUX-Blood` by default. Set `MPC_REDUX_CONFIG_DIR` to a fresh directory for an isolated profile.

The port is still in progress. Format support, device controls, disc navigation and subtitle export vary by input. Keep the native build available for files and devices that require the original filters. The experimental build has no automatic installer updates.

To check the static library, run `./scripts/blood-static.ps1 -Verify`. Run a focused check in its own PowerShell process with `pwsh -NoProfile -File scripts/test-blood.ps1 -Area decode`. The `player` area additionally requires Python, a second display and a working playback device. It opens the experimental player on that secondary display and checks video motion, pause, resume and DVD menu selection with generated fixtures.

## Windows packages

Run the following in PowerShell 7 after building the player. The packaging script needs Python 3.11 or later.

```powershell
./installer/Build-Setup.ps1 -CheckUI
python -B scripts/portable.py
```

The [setup project](../installer/README.md) produces an unsigned per-user installer and verifies a temporary extraction. Set `$env:MPC_TEST_SECONDARY = "1"` before running `-CheckUI` to run the installer checks on a secondary display. The packaging script uses PowerShell 7 and `llvm-readobj` to check the Windows x64 imports and version resources. It also compares every file in the ZIP against the installer's payload manifest. It writes the downloads, individual SHA-256 files, `SHA256SUMS.txt` and a copy of the release description with the hashes to `target/releases/v<version>/`.

For a new release, use matching versions in the player and installer Cargo manifests and add `docs/releases/v<version>.md`. The Git tag is `v<version>`. No build step pushes tags or publishes binaries.

## Checks

To run the startup, dialog, smoke, appearance, picker, torrent, hotkey, GPU, click latency and subtitle comparison checks on a secondary monitor, set `$env:MPC_TEST_SECONDARY = "1"` in PowerShell before running them. Each uses a temporary player profile and verifies the selected display. The checks stop if no secondary monitor is available. Use `Remove-Item Env:MPC_TEST_SECONDARY` to restore default placement.

```powershell
cargo test --workspace --locked --lib --tests
cargo test --locked -p canopy --features native --lib
cargo check --locked -p canopy --features native
python -B scripts/check-linked-settings.py
python scripts/verify-icons.py
python scripts/check-taskbar.py --renderer evr-cp
python scripts/check-taskbar.py --renderer mpcvr
./scripts/check-audio-processing.ps1
./scripts/check-audio-tracks.ps1
./scripts/check-winlirc.ps1
./scripts/check-audio-load.ps1
./scripts/check-audio-switcher.ps1
./scripts/check-compact-audio.ps1
./scripts/check-tray.ps1
./scripts/check-profile-export.ps1
./scripts/check-settings-dialogs.ps1
./scripts/check-formats.ps1
./scripts/check-folder-actions.ps1
./scripts/check-subtitle-tracks.ps1
./scripts/check-subtitle-export.ps1
./scripts/check-vobsub.ps1
./scripts/check-subtitle-resync.ps1
./scripts/check-track-styles.ps1
./scripts/check-jump-targets.ps1
python -B scripts/check-jump-targets.py --fixture-only
python -B scripts/check-track-controls.py --fixture-only
python -B scripts/check-volume.py --fixture-only
python -B scripts/check-clock.py --fixture-only
python -B scripts/check-resync.py --fixture-only
python scripts/smoke.py
python -B scripts/check-dialogs.py
python -B scripts/check-paths.py
python -B scripts/check-startup.py
python -B scripts/check-appearance.py
python -B scripts/check-flybar.py
python -B scripts/check-hotkeys.py
python -B scripts/check-playback-menu.py
python -B scripts/check-jump-targets.py
python -B scripts/check-video-frame.py
python -B scripts/check-renderer-menu.py
python -B scripts/check-playlist-edit.py
python -B scripts/check-track-controls.py
python -B scripts/check-crash-ipc.py
./scripts/test-crash-ipc.ps1
python -B scripts/check-crash-dialog.py
python -B scripts/check-resync.py
python -B scripts/check-click-latency.py
```

Use `./scripts/check-formats.ps1` to check how the player merges file associations after the separate editor closes. The test simulates both registry and INI profiles. `python -B scripts/check-linked-settings.py` also exercises the standalone editor with an isolated INI and no Windows association changes.

Use `./scripts/check-settings-dialogs.ps1` to test native dialog routing with hidden owner windows and simulated providers. On a secondary display, `python -B scripts/check-paths.py --case native-pickers` checks the DVD, web root, yt-dlp and DirectShow filter pickers, including closing and cancelling without changing saved values.

Use `./scripts/check-tray.ps1` for simulated notification area clicks and placement. With a secondary monitor connected and `$env:MPC_TEST_SECONDARY = "1"`, run `python -B scripts/check-hotkeys.py --case tray` to verify that opening and dismissing the tray menu leaves a minimized video paused before left-click restores it.

Run `./scripts/check-display-modes.ps1` with MSVC to test fullscreen transitions, frame rate selection, playback delay and per-monitor restoration. It compiles the overlaid native functions with simulated Windows display calls and leaves the desktop unchanged.

The linked settings check runs a temporary copy of the built player with an isolated INI profile. It reads the native settings and shortcut tables before GPUI opens a window. It compares the default keyboard and media bindings, Advanced fields, subtitle style controls and encoding choices with MPC-BE 1.9.3. It imports and edits bindings, checks command precedence after a reset and verifies the table again after the player saves and reopens the profile.

The linked check also exercises rapid volume changes, mute and the volume limits with five step sizes. With a secondary display connected, set `$env:MPC_TEST_SECONDARY='1'` and run `python -B scripts/check-volume.py` to check the slider, menu and live settings changes during silent playback.

The clock check opens temporary native subtitle timing sessions with each combination of the two clock settings. With the secondary display enabled as above, run `python -B scripts/check-clock.py` to compare the displayed clock with the paused playback position, toggle both switches and check that they survive a restart.

The resync PowerShell check compiles the bridge against MPC-BE’s timing and interpolation methods with an in-memory cue list. The style check uses the original style defaults and equality methods to test preview, cancel, apply and refresh. The interactive Python check selects three cues, pins and releases their ends with F6 and F2, verifies single-cue advance and compares the original files byte for byte. Its ASS case also opens the assigned style, exercises the reset confirmation and assigns a previously unused style.

The folder action check compiles the player's Explorer command and icon helpers after a native build. It registers and removes every built-in extension under a temporary registry key, leaving Windows file associations unchanged. Set `$env:MPC_TEST_SECONDARY='1'` before running `smoke.py` to launch and verify the test windows on the secondary monitor.

The subtitle track check compares the current collector with MPC-BE’s original file selection method using simulated stream providers. The fixture-only track check generates and inspects a video with two audio tracks, two subtitle tracks and separate audio and subtitle files. Neither check opens a player window.

The Jump to PowerShell check runs the native adapter with simulated file, disc and tuner providers. The Python fixture creates three named chapters. Omit `--fixture-only` with the secondary monitor connected to check the open menu, seek position and chapter changes in the player.

Run `python -B scripts/check-updates.py --binary-only` to verify the linked release endpoint. Run `cargo test --locked -p canopy --features native --lib player::updates:: -- --include-ignored` to include the live GitHub API check. With a secondary display and `$env:MPC_TEST_SECONDARY = "1"`, `python -B scripts/check-updates.py` tests the About button, native check command and automatic schedule with isolated profiles.

Run `python -B scripts/check-dvd.py --reference .cache/baseline.exe` with an unmodified MPC-BE 1.9.3 build, a secondary display, Windows FFmpeg and WSL Ubuntu with the `dvdauthor` package. The check authors a temporary PAL DVD with two silent AC3 streams and two distinct subtitle bitmaps. It compares fullscreen frames with MPC-BE, then checks the selected audio streams using Windows UI Automation. No optical drive is needed.

With the same prerequisites, set `$env:MPC_TEST_SECONDARY = "1"` and run `python -B scripts/check-disc-picker.py` to check the Open disc menu, dialog ownership and cancellation, and playback of the generated DVD folder. The script skips the image picker if no driver is available. It never mounts an image.

With the same prerequisites, run `python -B scripts/check-dvd-menu.py --reference .cache/baseline.exe` to test a two-button disc. The check compares both titles with MPC-BE and exercises hover, click, keyboard shortcuts, the DVD navigation panel and playback outside the menu.

The click check times synchronous mouse-down handling and independently reads playback state through MPC-BE’s localhost status page before releasing the button. Use `--sample PATH` for a local video or `--baseline --player PATH` to measure an older build that waits for release.

For visible response, run `python -B scripts/check-click-latency.py --marker --audio --fps 60 --renderer mpcvr` with MinGW-w64 g++ and an unobstructed secondary display. Use `--renderer evr-cp` to test the built-in EVR custom presenter. The test clip encodes a frame number in six bars between black and white reference bars. DXGI presentation timestamps show how many frames advanced after pause, when the first new frame appeared after resume and how long it remained visible. The test also checks whether the first two frames followed the paused frame in sequence. A two-second uninterrupted sample reports any missing numbers, including frames the capture process missed. These timings include compositor latency and exclude physical mouse and monitor response. Omit `--audio` to remove the silent audio track. Use `--fps 24` or `--fps 30` for other frame rates.

The click, GPU and subtitle comparison checks accept `--renderer evr-cp` for the built-in EVR custom presenter or `--renderer mpcvr` for MPC Video Renderer. MPC-REDUX uses a working registered 64-bit renderer when available. Otherwise it installs the embedded filter and its COM manifest under `%LOCALAPPDATA%\MPC-REDUX\Filters\0.11.1.2636` on first use. This private copy needs no administrator rights or system registration. The click and GPU checks use the player's default renderer when unspecified. The GPU check verifies the saved choice after closing the player. The subtitle comparison defaults to MPC Video Renderer and records the hashes of its two test executables.

Run `python -B scripts/check-mpcvr.py` to check the active renderer window and a displayed frame with an isolated profile. On a machine without a registered filter, add `--expect-private` to verify the loaded module and extracted files against the bundled originals. Use `--sample PATH` for a local clip with visible content at 16 seconds. During HDR playback, Ctrl+J shows the renderer's input format, display mode and HDR processing.

For the final integration regression, run `python -B scripts/check-click-latency.py --audio --renderer evr-cp --pairs 32` on the secondary display. The user ended further play/pause optimization on 2026-12-28. Keep its implementation unchanged. The optional marker and strict timing modes above describe measurement tools, not authorization for more optimization.

Run `python scripts/compare-subtitles.py --reference PATH_TO_ORIGINAL_EXE` with an unmodified MPC-BE 1.9.3 executable to compare captured frames from both players. It generates a silent clip with embedded SRT, then tests a CP1256 sidecar, positioned ASS, VobSub, Blu-ray PGS, Matroska subtitles and timed LRC captions. For the two bitmap formats and Matroska it cycles twice between the embedded and external tracks to catch duplicate entries. It compares source and fullscreen frames, checks visibility, track selection, timing, size and position commands, and verifies that showing or hiding the controls leaves subtitle placement unchanged in both windowed and fullscreen playback. The timing test edits two cues on a disposable sidecar, verifies interpolation and undo from captured pixels, and checks both time and frame entry. Run just that test with `--editor-only`. Use `--output NEW_DIRECTORY` to retain the comparison images.

Use `python -B scripts/check-archives.py` for a two-video Deflate ZIP and forward and backward playback checks. Add `--rar PATH` for a local RAR file or a directory containing one first volume. The test checks the seekbar on synthetic footage, exercises a 1 MiB limit, and checks the temporary player profile for extracted video files. It repeats the optional RAR check with the default settings.

With a secondary display connected and `$env:MPC_TEST_SECONDARY = "1"`, run `python -B scripts/check-picker.py` to check the subtitle picker’s owner, filters, multi-file selection, cancellation and rendered captions. The script uses an isolated profile and generated video. Run `./scripts/check-subtitle-tracks.ps1` for the native track and error handling checks without displaying the player.

Run `python -B scripts/check-start-screen.py` on a secondary display to check scrolling, reopening a ZIP member and disabling history.

Run `python -B scripts/check-torrent-controls.py` to verify the live speed limit, custom cache folder and partial download resume through a matching magnet on the secondary display. Add `--output PATH` to save toolbar screenshots.

Run `python -B scripts/check-torrent.py` to stream generated movies from a local seed. It tests magnet metadata exchange through a local tracker and a direct peer, checks that the chooser waits for a selection and measures playback progress. It also sends MPC-BE's single-instance command-line messages directly to the test player's window, checks offsets across magnet, local, ZIP and HTTP sources and compares the downloaded bytes. The player uses its normal peer discovery settings.

The same script sends a Unicode torrent filename containing `#` to the empty player through Windows `WM_DROPFILES`. It delays a private seed beyond the native receive timeout, checks automatic playback and jumps to 1:40 while the download continues. It checks caption pixels after a separate subtitle drop during buffering. It also checks two identically named movies, subtitle names shared by different folders, language labels, reselecting an on-demand LRC file after disabling subtitles, and a subtitle dropped into the chooser while an earlier video is still open. Cancelling the chooser must leave the next video without the queued caption.

Run `cargo test --locked --test windows_clipboard` from an interactive Windows session to check GPUI’s handling of HTTPS links, magnets and Explorer file lists. It uses the noninteractive window station for the logon session and checks that its clipboard is empty before writing any test data. The desktop clipboard stays untouched.

Run `./scripts/check-input.ps1` to exercise Ctrl+V and OLE drops through the linked player. The check builds a separate test executable, uses a secondary monitor and requires the native build tools, Python and FFmpeg. It sends Ctrl+V on the test window’s UI thread with a private Windows clipboard and passes shell file objects to the window’s registered drop target. It verifies both HTTP modes, single and multiple video magnets, and dropping subtitles while waiting for a torrent. Use `-Case files` for playlist order and uninterrupted playback, or `-Case http`, `-Case magnet` or `-Case ole` for a streaming scenario. The driver stays out of the distributed player.

Run `python -B scripts/check-hotkeys.py --reference PATH_TO_ORIGINAL_EXE` to compare fullscreen Escape, media buttons, shared assignments, the IME process key, minimize and restore, tray activation, Settings, manual close and playback completion against MPC-BE 1.9.3. The default case also verifies that Space, its IME alias and media keys change playback before the next command. Repeat `--case near-end` to check that pausing in the final half-second leaves fullscreen active. The test uses temporary profiles and sends messages only to its own windows. It exercises B on MPC-REDUX alone because stock MPC-BE temporarily changes the Windows animation setting for that shortcut. The `switch` cases send MPC-REDUX an app activation notification using a separate test window on the same display, leaving desktop input alone.

Run `python -B scripts/check-gpu.py` on a Windows desktop with H.264 hardware decoding. It compares the same clip with acceleration disabled and enabled, then switches to a software codec and back. Add `--sample PATH` for an HEVC file your hardware can decode.

The startup check measures the rendered seekbar and transport controls at a specified window size, after zoom, after a restart and in fit-to-screen mode. Run `python -B scripts/check-corners.py` on an unlocked Windows desktop to check the four transparent corners against a white backdrop, resize hit testing, and edge-to-edge maximized and fullscreen playback. The test uses a temporary profile and a generated silent video.

The smoke runner needs FFmpeg on PATH for silent test footage. It launches isolated player copies with temporary profiles, checks fullscreen, command bindings, dialog order and the live settings catalog, and compares completed downloads against a local fixture. Add `--sample PATH` to exercise a local file and `--torrent PATH_OR_MAGNET` to exercise a single-video torrent. These optional inputs may use the network. Set `CANOPY_FONT_REPORT` to a writable file path before launching to record the resolved GPUI faces and advances.

The experiment record in [autoresearch](../autoresearch/MEMORY.md) separates automated results from Windows checks and remaining parity work.


For a secondary-display check of all ten palettes in Light, Dark and System, run `python -B scripts/check-color-modes.py`. Add `--output .cache/color-mode-captures` to save Settings images. It checks the current Windows app mode without changing it. The script requires `MPC_TEST_SECONDARY=1`. Run it separately from other visible tests.

`python -B scripts/check-paths.py` checks actual file/folder selections, discarded drafts, cancellation, invalid download paths and clean-restart persistence using a disposable profile. It targets the secondary display and leaves the user's associations intact. The corner check now requires a connected non-primary display even when the environment variable was omitted.


`python -B scripts/check-subtitle-cycle.py` isolates file-subtitle cycling with two embedded tracks and two OS-picked sidecars. It checks forward/reverse native commands, posted S, Off, restoration and reopening. It requires `MPC_TEST_SECONDARY=1`. The native fixture compares both cycling directions against MPC-BE's original ordering, including no enabled splitter stream. Physical Shift+S and third-party provider acceptance remain separate checks.
