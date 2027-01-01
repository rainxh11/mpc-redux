//! Full Open media dialog. The player resolves sources before MPC receives
//! a playlist item, so companion tracks follow even asynchronous opens.
use mpc_preferences::WindowBack as _;
use super::{Input, Panel, Player, Store, Theme, media, panels::icon, properties::button};
use gpui::{prelude::*, *};
use mpc_preferences::switch_row;
use mpc_typography::{Type, Typeset};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    ffi::c_void,
    path::{Path, PathBuf},
    time::Duration,
};

const SOURCE: usize = 0;
const AUDIO: usize = 1;
const SUBS: usize = 2;
const LABELS: [&str; 3] = ["Media file or link", "External audio", "Subtitles"];
const PROMPTS: [&str; 3] = [
    "Choose media files",
    "Choose audio files",
    "Choose subtitles",
];
const HINTS: [&str; 3] = [
    "File, URL, magnet link, torrent or archive",
    "Optional audio files",
    "Optional subtitle files",
];

type TextVisitor = extern "C" fn(*mut c_void, *const u16, usize);

// COMDLG_FILTERSPEC. Both strings are owned by the picker thread.
#[repr(C)]
struct FileType {
    label: *const u16,
    pattern: *const u16,
}

unsafe extern "C" {
    fn mpc_take_launch(
        queued: i32,
        context: *mut c_void,
        visit: extern "C" fn(*mut c_void, i32, *const u16, usize),
        start: *mut i64,
    ) -> i32;
    fn mpc_last_folder(context: *mut c_void, visit: TextVisitor);
    fn mpc_picker_options(field: i32, context: *mut c_void, visit: TextVisitor) -> i32;
    fn mpc_disc_options(folder: *mut c_void, masks: *mut c_void, visit: TextVisitor) -> i32;
    fn mpc_optical_drives(
        context: *mut c_void,
        visit: extern "C" fn(*mut c_void, u16, *const u16, usize),
    ) -> i32;
    fn mpc_open_disc(source: *const u16, image: i32, drive: u16) -> i32;
    fn mpc_pick_paths(
        owner: isize,
        title: *const u16,
        initial: *const u16,
        history: i32,
        multiple: i32,
        types: *const FileType,
        count: u32,
        context: *mut c_void,
        visit: TextVisitor,
    ) -> i32;
    fn mpc_open_folder(source: *const u16, recursive: i32) -> i32;
    fn mpc_open_options(
        context: *mut c_void,
        visit: extern "C" fn(*mut c_void, i32, *const u16, usize),
    ) -> i32;
    fn mpc_open_clipboard(enabled: i32);
    fn mpc_open_supports_tracks(path: *const u16) -> i32;
    fn mpc_open_group(
        source: *const u16,
        tracks: *const *const u16,
        audio: usize,
        subtitles: usize,
        append: i32,
        start: i64,
    ) -> i32;
}

type History = [Vec<String>; 3];

fn options() -> (History, bool) {
    extern "C" fn visit(context: *mut c_void, field: i32, path: *const u16, len: usize) {
        // SAFETY: The callback is synchronous. MPC owns the string and
        // the caller uniquely borrows the result until the visit ends.
        let history = unsafe { &mut *context.cast::<History>() };
        let value = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(path, len) });
        if let Some(list) = history.get_mut(field as usize)
            && crate::recent::allowed(&value)
            && !list.contains(&value)
        {
            list.push(value);
        }
    }
    let mut history = History::default();
    let paste = unsafe { mpc_open_options((&mut history as *mut History).cast(), visit) };
    (history, paste != 0)
}

fn clipboard_link(text: &str) -> Option<String> {
    let text = text.trim();
    if text.chars().any(char::is_control) {
        return None;
    }
    let (scheme, body) = text.split_once(':')?;
    // Magnets copied from release pages can contain an unescaped display
    // name. Keep it intact for the same URL parser used by player paste.
    if scheme.eq_ignore_ascii_case("magnet") && body.starts_with('?') {
        return Some(text.to_owned());
    }
    if text.chars().any(char::is_whitespace) {
        return None;
    }
    let url = scheme.len() > 1
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
        && body.strip_prefix("//").is_some_and(|rest| !rest.is_empty());
    url.then(|| text.to_string())
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

pub(super) struct Tracks {
    audio: Vec<PathBuf>,
    subtitles: Vec<PathBuf>,
    /// DirectShow reference time in 100 ns units, or -1 for normal resume.
    pub(super) start: i64,
}

pub(super) fn launch(player: &mut Player, queued: bool, cx: &App) {
    type Paths = [Vec<PathBuf>; 4];
    extern "C" fn visit(ctx: *mut c_void, field: i32, value: *const u16, len: usize) {
        use std::{ffi::OsString, os::windows::ffi::OsStringExt};
        // SAFETY: MPC borrows the paths and supplies a live UTF-16 string
        // for the duration of this synchronous callback.
        let paths = unsafe { &mut *ctx.cast::<Paths>() };
        if let Some(list) = paths.get_mut(field as usize) {
            let path = OsString::from_wide(unsafe { std::slice::from_raw_parts(value, len) });
            list.push(path.into());
        }
    }
    let mut paths = Paths::default();
    let mut start = -1;
    let flags = unsafe {
        mpc_take_launch(
            queued.into(),
            std::ptr::from_mut(&mut paths).cast(),
            visit,
            &mut start,
        )
    };
    #[cfg(feature = "blood-backend")]
    {
        // A duplicate wake-up must not cancel a pending open or reuse its flags.
        if flags < 0 { return; }
        player.supersede_blood_launch();
    }
    let [mut sources, audio, subtitles, member] = paths;
    if flags & 1 != 0 {
        sources = media::read_clipboard(cx).unwrap_or_default();
    }
    let append = flags & 2 != 0;
    let fullscreen = flags & 4 != 0 && !append;
    let tracks = Tracks {
        audio,
        subtitles,
        start,
    };
    let generation = player.session.generation;
    #[cfg(not(feature = "blood-backend"))]
    player.open_selection(
        &sources,
        append,
        (!tracks.is_empty() || start >= 0).then_some(tracks),
    );
    #[cfg(feature = "blood-backend")]
    player.open_blood_launch(&sources, append, tracks);
    // Subtitle-only launches and failed appends leave the current session intact.
    if generation != player.session.generation && player.error.is_empty() {
        player.session.fullscreen = fullscreen;
        if media::is_torrent(&player.source) || media::is_archive(&player.source) {
            player.session.recent_member = member.first().map(|p| p.to_string_lossy().into_owned());
        }
    }
}

impl Tracks {
    pub(super) fn open(self, source: &str) -> bool {
        self.submit(source, false)
    }

    fn submit(&self, source: &str, append: bool) -> bool {
        let names: Vec<_> = self
            .audio
            .iter()
            .chain(&self.subtitles)
            .map(|p| wide(&p.to_string_lossy()))
            .collect();
        let ptrs: Vec<_> = names.iter().map(|name| name.as_ptr()).collect();
        // SAFETY: MPC copies the source and all track paths during this call.
        unsafe {
            mpc_open_group(
                wide(source).as_ptr(),
                ptrs.as_ptr(),
                self.audio.len(),
                self.subtitles.len(),
                append.into(),
                self.start,
            ) != 0
        }
    }

    fn is_empty(&self) -> bool {
        self.audio.is_empty() && self.subtitles.is_empty()
    }

    #[cfg(feature = "blood-backend")]
    pub(super) fn has_companions(&self) -> bool { !self.is_empty() }

    #[cfg(feature = "blood-backend")]
    pub(super) fn append_to_playlist(&self, source: &str) -> bool { self.submit(source, true) }

    #[cfg(feature = "blood-backend")]
    pub(super) fn companion_counts(&self) -> (usize, usize) {
        (self.audio.len(), self.subtitles.len())
    }

    #[cfg(feature = "blood-backend")]
    pub(super) fn add_subtitles(&mut self, subtitles: Vec<PathBuf>) {
        let mut combined = std::mem::take(&mut self.subtitles);
        combined.extend(subtitles);
        for subtitle in combined {
            let subtitle = media::subtitle_path(&subtitle);
            let key = media::subtitle_key(&subtitle);
            if !self.subtitles.iter().any(|p| media::subtitle_key(p) == key) {
                self.subtitles.push(subtitle);
            }
        }
    }

    #[cfg(feature = "blood-backend")]
    pub(super) fn into_subtitles(self) -> Vec<PathBuf> {
        self.subtitles
    }
}

struct Selection {
    sources: Vec<PathBuf>,
    tracks: Tracks,
}

fn paths(value: &str) -> Vec<PathBuf> {
    value
        .split(['|', '\r', '\n'])
        .map(|p| p.trim().trim_matches('"'))
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .collect()
}

fn managed(source: &str) -> bool {
    media::is_archive(source) || media::is_torrent(source) || media::direct_download(source)
}

#[cfg_attr(not(test), unsafe(no_mangle))]
unsafe extern "C" fn canopy_managed_path(path: *const u16, len: usize) -> i32 {
    // SAFETY: HandleCmdLine keeps its CString alive for this synchronous query.
    let path = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(path, len) });
    (managed(&path) || media::is_subtitle(Path::new(&path))).into()
}

impl Selection {
    fn parse(fields: [&str; 3], append: bool) -> Result<Self, &'static str> {
        if fields.iter().any(|s| s.contains('\0')) {
            return Err("A path contains an invalid character.");
        }
        let (sources, mut subtitles) = media::split_selection(&paths(fields[SOURCE]));
        let audio = paths(fields[AUDIO]);
        for path in paths(fields[SUBS]) {
            let path = media::subtitle_path(&path);
            if !subtitles
                .iter()
                .any(|p| p.as_os_str().eq_ignore_ascii_case(path.as_os_str()))
            {
                subtitles.push(path);
            }
        }
        let tracks = Tracks {
            audio,
            subtitles,
            start: -1,
        };
        if sources.is_empty() {
            return Err("Enter a file or link to open.");
        }
        if sources.len() > 1 && !tracks.is_empty() {
            return Err("Choose one media file for external audio or subtitles.");
        }
        if sources.len() > 1
            && sources.iter().any(|p| {
                let s = p.to_string_lossy();
                managed(&s) || media::http(&s)
            })
        {
            return Err("Open a link, torrent or archive separately.");
        }
        if append && managed(&sources[0].to_string_lossy()) {
            return Err("Turn off Append to open a download, archive or torrent.");
        }
        Ok(Self { sources, tracks })
    }

    fn play(self, player: &mut Player, append: bool) -> Result<(), &'static str> {
        if matches!(player.state.load, 1 | 3) {
            return Err("Wait until the player finishes opening or closing media.");
        }
        if append && (player.selected.is_some() || !player.entries.is_empty()) {
            return Err("Turn off Append while playing a temporary stream.");
        }
        let source = self.sources[0].to_string_lossy().into_owned();
        if !self.tracks.is_empty()
            && unsafe { mpc_open_supports_tracks(wide(&source).as_ptr()) == 0 }
        {
            return Err("This format does not support external tracks.");
        }
        if append {
            // Explicit Append must also preserve an idle playlist.
            let added = if self.sources.len() > 1 {
                player.services.engine.files(&self.sources, true, -1)
            } else {
                self.tracks.submit(&source, true)
            };
            if !added {
                return Err("Could not add these files to the playlist.");
            }
            player.read_playlist();
            player.panel = Panel::Playlist;
        } else if self.sources.len() > 1 {
            player.open_paths(&self.sources, false);
        } else {
            player.open_with_tracks(source, Some(self.tracks));
        }
        Ok(())
    }
}

pub(super) fn open(store: Entity<Store>, player: &Window, cx: &mut App) -> anyhow::Result<()> {
    dialog(store, player, cx, false)
}

pub(super) fn folder(store: Entity<Store>, player: &Window, cx: &mut App) -> anyhow::Result<()> {
    dialog(store, player, cx, true)
}

fn dialog(store: Entity<Store>, player: &Window, cx: &mut App, folder: bool) -> anyhow::Result<()> {
    let owner = Store::dialog_owner(player).capture(cx);
    if let Some(handle) = cx
        .windows()
        .iter()
        .filter_map(|w| w.downcast::<OpenMedia>())
        .find(|h| h.read(cx).is_ok_and(|view| view.folder.is_some() == folder))
    {
        handle.update(cx, |_, w, cx| {
            owner.attach(w, cx);
            w.activate_window();
        })?;
        return Ok(());
    }
    let target = player
        .window_handle()
        .downcast::<Player>()
        .ok_or_else(|| anyhow::anyhow!("The player window is unavailable."))?;
    let (title, min, mut initial) = if folder {
        (
            "Open folder",
            size(px(460.), px(262.)),
            size(px(600.), px(276.)),
        )
    } else {
        (
            "Open media",
            size(px(548.), px(408.)),
            size(px(680.), px(440.)),
        )
    };
    if let Some(display) = player.display(cx).or_else(|| cx.primary_display()) {
        let area = display.visible_bounds().size;
        initial.width = initial.width.min((area.width - px(32.)).max(min.width));
        initial.height = initial.height.min((area.height - px(32.)).max(min.height));
    }
    let window = WindowOptions {
        display_id: owner.display_id,
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            owner.display_id,
            initial,
            cx,
        ))),
        window_min_size: Some(min),
        titlebar: Some(TitlebarOptions {
            title: Some(title.into()),
            appears_transparent: true,
            ..Default::default()
        }),
        ..Default::default()
    };
    mpc_preferences::open_dialog(cx, window, move |w, cx| {
        owner.attach(w, cx);
        cx.new(|cx| OpenMedia::new(store, target, folder, w, cx))
    })
    .detach_and_log_err(cx);
    Ok(())
}

struct Folder {
    initial: String,
    recursive: bool,
}

extern "C" fn copy_text(context: *mut c_void, path: *const u16, len: usize) {
    // SAFETY: The adapter only calls back synchronously with a borrowed
    // UTF-16 path and the calling thread's uniquely borrowed output.
    let output = unsafe { &mut *context.cast::<String>() };
    *output = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(path, len) });
}

fn folder_path(value: &str) -> Result<String, &'static str> {
    let value = value.trim().trim_matches('"');
    if value.is_empty() || value.contains(['|', '\r', '\n', '\0', '"']) || value.contains("://") {
        return Err("Choose a single folder.");
    }
    Ok(value.replace('/', "\\"))
}

fn file_directory(value: &str) -> Option<String> {
    let first = paths(value).into_iter().next()?;
    if !first.is_absolute() {
        return None;
    }
    let path = first.to_str()?;
    if path.ends_with(['\\', '/']) {
        return Some(path.to_owned());
    }
    first.parent()?.to_str().map(str::to_owned)
}

fn file_types(field: usize, native: &str) -> Vec<(String, String)> {
    // MPC uses alternating label|pattern| pairs. Preserve custom format
    // extensions and ignore empty categories in the user's profile.
    let mut types = Vec::new();
    let mut parts = native.split('|');
    while let (Some(label), Some(pattern)) = (parts.next(), parts.next()) {
        let pattern = pattern
            .split(';')
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join(";");
        if !label.is_empty() && !pattern.is_empty() && pattern != "*.*" {
            types.push((label.trim().to_owned(), pattern));
        }
    }
    let captions = || {
        mpc_stream::SUBTITLE_EXTENSIONS
            .iter()
            .map(|ext| format!("*.{ext}"))
            .collect::<Vec<_>>()
            .join(";")
    };
    if field == SOURCE {
        // The first native group is All media. Include files that the
        // frontend resolves or splits into companion subtitles itself.
        let mut downloads = String::from("*.torrent;*.zip;*.rar");
        // A wildcard like *.r?? would also match unrelated files such as RTF.
        for part in 0..100 {
            use std::fmt::Write;
            write!(downloads, ";*.r{part:02}").unwrap();
        }
        let mut all = format!("{downloads};{}", captions());
        if let Some((_, pattern)) = types.first() {
            all = format!("{pattern};{all}");
        }
        types.insert(0, ("All supported files".into(), all));
        types.insert(1, ("Torrents and archives".into(), downloads));
    }
    if field == SOURCE || field == SUBS {
        types.push(("Subtitle files".into(), captions()));
    }
    types.push(("All files".into(), "*.*".into()));
    types
}

#[derive(Default)]
pub(super) struct DiscSources {
    pub images: bool,
    pub optical: bool,
    pub scanning: bool,
    pub drives: Vec<(u16, String)>,
}

fn disc_options() -> (String, String, bool) {
    let (mut folder, mut masks) = (String::new(), String::new());
    // SAFETY: The native owner thread copies settings into the two local strings.
    let optical = unsafe {
        mpc_disc_options(
            std::ptr::from_mut(&mut folder).cast(),
            std::ptr::from_mut(&mut masks).cast(),
            copy_text,
        )
    };
    (folder, masks, optical != 0)
}

impl DiscSources {
    pub fn current() -> Self {
        let (_, masks, optical) = disc_options();
        Self {
            images: !masks.is_empty(),
            optical,
            ..Self::default()
        }
    }

    pub fn scan() -> Result<Vec<(u16, String)>, &'static str> {
        extern "C" fn drive(ctx: *mut c_void, letter: u16, name: *const u16, len: usize) {
            // SAFETY: The worker supplies a temporary UTF-16 string and calls us synchronously.
            let drives = unsafe { &mut *ctx.cast::<Vec<(u16, String)>>() };
            let name = unsafe { std::slice::from_raw_parts(name, len) };
            drives.push((letter, String::from_utf16_lossy(name)));
        }
        let mut drives = Vec::new();
        // SAFETY: The worker reads drive metadata only. No MFC frame or COM graph is used.
        let ok = unsafe { mpc_optical_drives(std::ptr::from_mut(&mut drives).cast(), drive) };
        (ok != 0)
            .then_some(drives)
            .ok_or("Could not scan optical drives.")
    }
}

fn disc_result(result: i32) -> Result<(), &'static str> {
    match result {
        1 => Ok(()),
        -1 => Err("Wait until the player finishes opening or closing media."),
        -2 => Err("Choose a DVD or Blu-ray folder containing VIDEO_TS.IFO or index.bdmv."),
        -3 => Err("Select an image supported by the active disc image driver."),
        -4 => Err("The selected drive no longer contains a playable disc."),
        _ => Err("Could not open the disc."),
    }
}

pub(super) fn open_drive(letter: u16) -> Result<(), &'static str> {
    if !(u16::from(b'C')..=u16::from(b'Z')).contains(&letter) {
        return disc_result(-4);
    }
    disc_result(unsafe { mpc_open_disc(std::ptr::null(), 0, letter) })
}

pub(super) fn open_disc(source: &Path, image: bool) -> Result<(), &'static str> {
    use std::os::windows::ffi::OsStrExt;
    let path: Vec<_> = source.as_os_str().encode_wide().chain([0]).collect();
    disc_result(unsafe { mpc_open_disc(path.as_ptr(), image.into(), 0) })
}

type Picker = Result<std::thread::JoinHandle<(i32, Vec<PathBuf>)>, &'static str>;

fn image_filter(masks: &str) -> Result<Vec<(String, String)>, &'static str> {
    if masks.is_empty() {
        return Err("No supported disc image driver is available.");
    }
    Ok(vec![(format!("Disc images ({masks})"), masks.to_owned())])
}

pub(super) fn pick_archive(w: &Window) -> Picker {
    start_picker(
        w,
        "Open archive",
        String::new(),
        vec![("Video archives (*.zip, *.rar)".into(), "*.zip;*.rar".into())],
        0,
        false,
    )
}

pub(super) fn pick_disc(w: &Window, image: bool) -> Picker {
    let (folder, masks, _) = disc_options();
    if image {
        start_picker(
            w,
            "Choose a disc image",
            String::new(),
            image_filter(&masks)?,
            0,
            false,
        )
    } else {
        start_picker(
            w,
            "Choose a DVD or Blu-ray folder",
            folder,
            Vec::new(),
            0,
            false,
        )
    }
}

pub(super) fn pick_tracks(kind: super::TrackKind, source: &str, w: &Window) -> Picker {
    let initial = file_directory(source).unwrap_or_default();
    // MPC-BE always excludes companion files from Windows Recent Items.
    let (title, types) = match kind {
        super::TrackKind::Subtitle => ("Load subtitles", file_types(SUBS, "")),
        super::TrackKind::Audio => (PROMPTS[AUDIO], picker_options(Some(AUDIO)).0),
    };
    start_picker(w, title, initial, types, 0, true)
}

fn picker_options(field: Option<usize>) -> (Vec<(String, String)>, i32) {
    let mut filter = String::new();
    // Read MPC settings on the player thread before launching the shell STA.
    let history = unsafe {
        mpc_picker_options(
            field.map_or(-1, |i| i as i32),
            std::ptr::from_mut(&mut filter).cast(),
            copy_text,
        )
    };
    (
        field.map_or_else(Vec::new, |i| file_types(i, &filter)),
        history,
    )
}

fn pick_paths(w: &Window, field: Option<usize>, initial: String) -> Picker {
    let (types, history) = picker_options(field);
    let title = field.map_or("Choose a folder", |i| PROMPTS[i]);
    start_picker(w, title, initial, types, history, field.is_some())
}

fn start_picker(
    w: &Window,
    title: &'static str,
    initial: String,
    types: Vec<(String, String)>,
    history: i32,
    multiple: bool,
) -> Picker {
    let Ok(RawWindowHandle::Win32(hwnd)) = HasWindowHandle::window_handle(w).map(|h| h.as_raw())
    else {
        return Err("Could not open the picker.");
    };
    let owner = hwnd.hwnd.get();
    std::thread::Builder::new()
        .spawn(move || {
            extern "C" fn collect(ctx: *mut c_void, path: *const u16, len: usize) {
                // SAFETY: Each path is borrowed for one synchronous callback.
                let files = unsafe { &mut *ctx.cast::<Vec<PathBuf>>() };
                let path = unsafe { std::slice::from_raw_parts(path, len) };
                files.push(String::from_utf16_lossy(path).into());
            }
            let strings: Vec<_> = types.iter().map(|(l, p)| (wide(l), wide(p))).collect();
            let specs: Vec<_> = strings
                .iter()
                .map(|(label, pattern)| FileType {
                    label: label.as_ptr(),
                    pattern: pattern.as_ptr(),
                })
                .collect();
            let mut files = Vec::<PathBuf>::new();
            // SAFETY: The shell consumes the pointers before this thread returns.
            let result = unsafe {
                mpc_pick_paths(
                    owner,
                    wide(title).as_ptr(),
                    wide(&initial).as_ptr(),
                    history,
                    multiple.into(),
                    specs.as_ptr(),
                    specs.len() as u32,
                    std::ptr::from_mut(&mut files).cast(),
                    collect,
                )
            };
            (result, files)
        })
        .map_err(|_| "Could not start the picker.")
}

impl Folder {
    fn new() -> Self {
        let mut initial = String::new();
        unsafe { mpc_last_folder((&mut initial as *mut String).cast(), copy_text) };
        Self {
            initial,
            recursive: true,
        }
    }

    fn submit(&self, value: &str) -> Result<(), &'static str> {
        let source = wide(&folder_path(value)?);
        // The native adapter queues a graph refresh only after a successful open.
        match unsafe { mpc_open_folder(source.as_ptr(), self.recursive.into()) } {
            1 => Ok(()),
            -1 => Err("Wait until the player finishes opening or closing media."),
            -2 => Err("Choose an existing folder."),
            _ => Err("No playable media found in this folder."),
        }
    }
}

struct OpenMedia {
    store: Entity<Store>,
    target: WindowHandle<Player>,
    folder: Option<Folder>,
    focus: FocusHandle,
    fields: [Entity<Input>; 3],
    history: History,
    recent: Option<(usize, usize)>,
    scroll: ScrollHandle,
    paste: bool,
    append: bool,
    picking: bool,
    error: &'static str,
}

impl OpenMedia {
    fn new(
        store: Entity<Store>,
        target: WindowHandle<Player>,
        folder: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (history, paste) = if folder {
            (History::default(), false)
        } else {
            options()
        };
        let folder = folder.then(Folder::new);
        let theme = store.read(cx).theme().clone();
        let mut hints = HINTS;
        if folder.is_some() {
            hints[SOURCE] = "Enter a folder path or drop a folder here";
        }
        let fields = hints.map(|placeholder| {
            let field = cx.new(Input::new);
            field.update(cx, |i, cx| {
                i.set_theme(&theme, cx);
                i.set_placeholder(placeholder, cx);
            });
            field
        });
        let link = if paste {
            cx.read_from_clipboard()
                .and_then(|item| item.text())
                .and_then(|text| clipboard_link(&text))
        } else {
            None
        };
        // A drive root is the factory default. Seed Browse with it but avoid
        // launching a recursive scan of the whole drive with one Enter press.
        let last = folder
            .as_ref()
            .filter(|f| Path::new(&f.initial).parent().is_some())
            .map(|f| f.initial.clone());
        if let Some(source) = last.or(link).or_else(|| history[SOURCE].first().cloned()) {
            fields[SOURCE].update(cx, |i, cx| i.reset(source, cx));
        }
        w.focus(&fields[SOURCE].read(cx).focus.clone(), cx);
        cx.observe(&store, |this, store, cx| {
            let theme = store.read(cx).theme().clone();
            for field in &this.fields {
                field.update(cx, |i, cx| i.set_theme(&theme, cx));
            }
            cx.notify();
        })
        .detach();
        Self {
            store,
            target,
            folder,
            focus: cx.focus_handle(),
            fields,
            history,
            recent: None,
            scroll: ScrollHandle::new(),
            paste,
            append: false,
            picking: false,
            error: "",
        }
    }

    fn put(&mut self, field: usize, text: String, w: &mut Window, cx: &mut Context<Self>) {
        self.fields[field].update(cx, |input, cx| input.reset(text, cx));
        w.focus(&self.fields[field].read(cx).focus.clone(), cx);
        self.error = "";
        self.recent = None;
        cx.notify();
    }

    fn receive(&mut self, field: usize, files: &[PathBuf], w: &mut Window, cx: &mut Context<Self>) {
        if files.is_empty() {
            return;
        }
        if self.folder.is_some() {
            if let [path] = files
                && path.is_dir()
            {
                self.put(SOURCE, path.to_string_lossy().into_owned(), w, cx);
            } else {
                self.error = "Drop a single folder.";
                cx.notify();
            }
            return;
        }
        let join = |paths: &[PathBuf]| {
            paths
                .iter()
                .map(|p| p.to_string_lossy())
                .collect::<Vec<_>>()
                .join(" | ")
        };
        if field == SOURCE {
            let (media, subs) = media::split_selection(files);
            if !subs.is_empty() {
                self.put(SUBS, join(&subs), w, cx);
                if media.is_empty() {
                    return;
                }
            }
            self.put(SOURCE, join(&media), w, cx);
        } else {
            self.put(field, join(files), w, cx);
        }
    }

    fn pick(&mut self, field: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.picking {
            return;
        }
        let source = &self.fields[SOURCE].read(cx).content;
        let dialog = if let Some(folder) = &self.folder {
            let initial = folder_path(source).unwrap_or_else(|_| folder.initial.clone());
            pick_paths(w, None, initial)
        } else {
            let initial = file_directory(&self.fields[field].read(cx).content)
                .or_else(|| file_directory(source))
                .unwrap_or_default();
            pick_paths(w, Some(field), initial)
        };
        let dialog = match dialog {
            Ok(dialog) => dialog,
            Err(message) => {
                self.error = message;
                cx.notify();
                return;
            }
        };
        self.picking = true;
        self.error = "";
        cx.notify();
        cx.spawn_in(w, async move |weak, cx| {
            while !dialog.is_finished() {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
            }
            let result = dialog.join();
            let _ = cx.update(|w, cx| {
                weak.update(cx, |this, cx| {
                    this.picking = false;
                    match result {
                        Ok((1, files)) => this.receive(field, &files, w, cx),
                        Ok((0, _)) => (),
                        _ => this.error = "Could not open the picker.",
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }

    fn submit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.picking {
            return;
        }
        if let Some(folder) = &self.folder {
            match folder.submit(&self.fields[SOURCE].read(cx).content) {
                Ok(()) => w.remove_window(),
                Err(message) => {
                    self.error = message;
                    cx.notify();
                }
            }
            return;
        }
        let values = self
            .fields
            .each_ref()
            .map(|field| field.read(cx).content.as_str());
        let result = Selection::parse(values, self.append).and_then(|selection| {
            self.target
                .update(cx, |player, window, cx| {
                    selection.play(player, self.append)?;
                    player.wake();
                    window.focus(&player.focus, cx);
                    window.activate_window();
                    cx.notify();
                    Ok(())
                })
                .map_err(|_| "The player window is unavailable.")?
        });
        match result {
            Ok(()) => {
                unsafe { mpc_open_clipboard(self.paste.into()) };
                w.remove_window();
            }
            Err(message) => {
                self.error = message;
                cx.notify();
            }
        }
    }

    fn show_recent(&mut self, field: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.history[field].is_empty() {
            return;
        }
        self.recent = Some((field, 0));
        self.scroll = ScrollHandle::new();
        w.focus(&self.focus, cx);
        cx.notify();
    }

    fn back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some((field, _)) = self.recent.take() {
            w.focus(&self.fields[field].read(cx).focus.clone(), cx);
            cx.notify();
        } else {
            w.remove_window();
        }
    }

    fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let mods = event.keystroke.modifiers;
        let field = self
            .fields
            .iter()
            .position(|f| f.read(cx).focus.is_focused(w));
        match key {
            "escape" => self.back(w, cx),
            "tab" if mods.shift => w.focus_prev(cx),
            "tab" => w.focus_next(cx),
            _ if self.recent.is_some() => {
                let (field, current) = self.recent.unwrap();
                let last = self.history[field].len() - 1;
                let next = match key {
                    "up" => current.saturating_sub(1),
                    "down" => (current + 1).min(last),
                    "home" => 0,
                    "end" => last,
                    "enter" if self.focus.is_focused(w) && !event.is_held => {
                        self.put(field, self.history[field][current].clone(), w, cx);
                        w.prevent_default();
                        cx.stop_propagation();
                        return;
                    }
                    _ => return,
                };
                self.recent = Some((field, next));
                self.scroll.scroll_to_item(next);
                w.focus(&self.focus, cx);
                cx.notify();
            }
            "enter" if !event.is_held && (field.is_some() || self.focus.is_focused(w)) => {
                self.submit(w, cx)
            }
            "o" if mods.control && !event.is_held => self.pick(field.unwrap_or(SOURCE), w, cx),
            "down" if mods.alt => self.show_recent(field.unwrap_or(SOURCE), w, cx),
            "v" if mods.control && field.is_some() => {
                // Leave normal text paste and partial URL edits to Input.
                let Some(item) = cx.read_from_clipboard() else {
                    return;
                };
                if self.folder.is_some()
                    && let Some(files) = item.entries.iter().find_map(|entry| match entry {
                        ClipboardEntry::ExternalPaths(files) => Some(files.paths()),
                        _ => None,
                    })
                {
                    self.receive(SOURCE, files, w, cx);
                    w.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                if !item
                    .entries
                    .iter()
                    .any(|entry| matches!(entry, ClipboardEntry::ExternalPaths(_)))
                    && !item.text().is_some_and(|s| s.lines().count() > 1)
                {
                    return;
                }
                let Some(files) = media::clipboard_paths(&item) else {
                    return;
                };
                self.receive(field.unwrap(), &files, w, cx);
            }
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
    }
}

fn row() -> Div {
    div().flex().flex_none().items_center()
}

impl OpenMedia {
    fn field(&self, i: usize, t: &Theme, w: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let field = &self.fields[i];
        let focus = field.read(cx).focus.clone();
        let focused = focus.is_focused(w);
        let label = if self.folder.is_some() {
            "Folder"
        } else {
            LABELS[i]
        };
        let glyph = if self.folder.is_some() {
            "folder"
        } else {
            ["video", "volume", "subtitles"][i]
        };
        let prompt = if self.folder.is_some() {
            "Choose a folder"
        } else {
            PROMPTS[i]
        };
        let accent = t.accent;
        let history = ["recent-media", "recent-audio", "recent-subs"][i];
        let recent_label = ["Recent media", "Recent audio", "Recent subtitles"][i];
        let browse = ["browse-media", "browse-audio", "browse-subs"][i];
        let input = row()
            .id(("media-input", i))
            .flex_1()
            .min_w_0()
            .h(px(36.))
            .bg(rgb(t.raised))
            .border_1()
            .border_color(rgb(if focused { t.accent } else { t.edge }))
            .rounded(px(8.))
            .pl(px(10.))
            .pr(px(3.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h(px(20.))
                    .cursor_text()
                    .on_mouse_down(MouseButton::Left, move |_, w, cx| w.focus(&focus, cx))
                    .child(field.clone()),
            )
            .when(!self.history[i].is_empty(), |s| {
                s.child(
                    button(history, recent_label, t)
                        .size(px(28.))
                        .px(px(0.))
                        .child(icon("history", t.muted, 16.))
                        .on_click(cx.listener(move |this, _, w, cx| this.show_recent(i, w, cx))),
                )
            });
        div()
            .id(("media-row", i))
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(5.))
            .rounded(px(8.))
            .drag_over::<ExternalPaths>(move |s, _, _, _| s.bg(rgb(accent).opacity(0.16)))
            .on_drop(cx.listener(move |this, files: &ExternalPaths, w, cx| {
                this.receive(i, &files.0, w, cx);
                cx.stop_propagation();
            }))
            .child(
                row()
                    .gap(px(7.))
                    .typeset(Type::Label)
                    .child(icon(glyph, t.muted, 15.))
                    .child(label),
            )
            .child(
                row().gap(px(8.)).child(input).child(
                    button(browse, prompt, t)
                        .bg(rgb(t.raised))
                        .child(icon("folder", t.text, 16.))
                        .child("Browse…")
                        .on_click(cx.listener(move |this, _, w, cx| this.pick(i, w, cx))),
                ),
            )
    }

    fn form(&self, t: &Theme, w: &Window, cx: &Context<Self>) -> Div {
        let toggles = if let Some(folder) = &self.folder {
            let reduce = self.store.read(cx).appearance().reduce_motion || cx.reduce_motion();
            let label = "Include subfolders";
            div().flex_none().child(
                switch_row(
                    "include-subfolders",
                    label.into(),
                    div().typeset(Type::Label).child(label),
                    folder.recursive,
                    false,
                    reduce,
                    t,
                )
                .w_full()
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(folder) = &mut this.folder {
                        folder.recursive = !folder.recursive;
                        this.error = "";
                        cx.notify();
                    }
                })),
            )
        } else {
            row().gap(px(14.)).children(
                [
                    ("append", "Append to playlist", self.append),
                    ("paste", "Paste link from clipboard on open", self.paste),
                ]
                .into_iter()
                .map(|(id, label, checked)| {
                    button(id, label, t)
                        .px(px(3.))
                        .aria_selected(checked)
                        .child(
                            div()
                                .size(px(17.))
                                .rounded(px(4.))
                                .border_1()
                                .border_color(rgb(if checked { t.accent } else { t.muted }))
                                .when(checked, |s| {
                                    s.bg(rgb(t.accent)).child(icon("check", t.on_accent, 15.))
                                }),
                        )
                        .child(label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if id == "append" {
                                this.append = !this.append;
                            } else {
                                this.paste = !this.paste;
                            }
                            this.error = "";
                            cx.notify();
                        }))
                }),
            )
        };
        let action = if self.append { "Append" } else { "Open" };
        let footer = row()
            .px(px(18.))
            .py(px(12.))
            .gap(px(8.))
            .border_t_1()
            .border_color(rgb(t.edge))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .typeset(Type::Help)
                    .text_color(rgb(if self.error.is_empty() {
                        t.muted
                    } else {
                        t.accent
                    }))
                    .child(if !self.error.is_empty() {
                        self.error
                    } else if self.folder.is_some() {
                        "Open the folder as a playlist."
                    } else {
                        "Drop files onto a field or use Browse."
                    }),
            )
            .child(
                button("cancel", "Cancel", t)
                    .child("Cancel")
                    .on_click(|_, w, _| w.remove_window()),
            )
            .child(
                button("submit", action, t)
                    .min_w(px(88.))
                    .bg(rgb(t.accent))
                    .text_color(rgb(t.on_accent))
                    .hover(|s| s.bg(rgb(t.accent).opacity(0.88)))
                    .child(action)
                    .on_click(cx.listener(|this, _, w, cx| this.submit(w, cx))),
            );
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .id("open-form")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .gap(px(14.))
                    .px(px(18.))
                    .pt(px(16.))
                    .pb(px(8.))
                    .children(
                        (0..if self.folder.is_some() { 1 } else { 3 })
                            .map(|i| self.field(i, t, w, cx)),
                    )
                    .child(toggles),
            )
            .child(footer)
    }

    fn recents(&self, field: usize, selected: usize, t: &Theme, cx: &Context<Self>) -> Div {
        let list = &self.history[field];
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                row()
                    .px(px(12.))
                    .py(px(8.))
                    .gap(px(12.))
                    .child(
                        button("back", "Back", t)
                            .child(icon("chevron-left", t.text, 16.))
                            .child("Back")
                            .on_click(cx.listener(|this, _, w, cx| this.back(w, cx))),
                    )
                    .child(
                        div()
                            .typeset(Type::Help)
                            .text_color(rgb(t.muted))
                            .child(["Recent media", "Recent audio", "Recent subtitles"][field]),
                    ),
            )
            .child(
                div()
                    .id("recent-items")
                    .track_scroll(&self.scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .bg(rgb(t.base))
                    .children(list.iter().enumerate().map(|(i, path)| {
                        row()
                            .id(("recent", i))
                            .role(Role::Button)
                            .aria_label(path.clone())
                            .aria_selected(i == selected)
                            .cursor_pointer()
                            .h(px(38.))
                            .gap(px(8.))
                            .px(px(18.))
                            .when(i == selected, |s| s.bg(rgb(t.accent).opacity(0.15)))
                            .hover(|s| s.bg(rgb(t.text).opacity(0.08)))
                            .child(icon(
                                "history",
                                if i == selected { t.accent } else { t.muted },
                                15.,
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_ellipsis_middle()
                                    .child(path.clone()),
                            )
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.put(field, this.history[field][i].clone(), w, cx)
                            }))
                    })),
            )
    }
}

impl Render for OpenMedia {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.store.read(cx).theme();
        let header = row()
            .h(px(48.))
            .pl(px(18.))
            .pr(px(8.))
            .gap(px(10.))
            .border_b_1()
            .border_color(rgb(t.edge))
            .child(icon("folder", t.accent, 19.))
            .child(
                row()
                    .flex_1()
                    .h_full()
                    .window_control_area(WindowControlArea::Drag)
                    .typeset(Type::WindowTitle)
                    .child(if self.folder.is_some() {
                        "Open folder"
                    } else {
                        "Open media"
                    }),
            )
            .child(
                button("close", "Close", t)
                    .hover(|s| s.bg(rgb(0xb42336)))
                    .child(icon("close", t.text, 17.))
                    .on_click(|_, w, _| w.remove_window()),
            );
        div()
            .id(if self.folder.is_some() {
                "open-folder"
            } else {
                "open-media"
            })
            .track_focus(&self.focus)
            .on_window_back(
                cx.listener(|this, _, w, cx| {
                    if this.recent.is_some() {
                        cx.stop_propagation();
                        this.back(w, cx);
                    }
                }),
            )
            .capture_key_down(cx.listener(Self::key))
            .on_drop(cx.listener(|this, files: &ExternalPaths, w, cx| {
                this.receive(SOURCE, &files.0, w, cx)
            }))
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .typeset(Type::Label)
            .bg(rgb(t.panel))
            .text_color(rgb(t.text))
            .child(header)
            .child(match self.recent {
                Some((field, selected)) => self.recents(field, selected, t, cx),
                None => self.form(t, w, cx),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn disc_image_filter_is_limited_to_the_active_driver() {
        assert!(image_filter("").is_err());
        let masks = "*.iso;*.ccd";
        assert_eq!(
            image_filter(masks).unwrap(),
            [("Disc images (*.iso;*.ccd)".into(), masks.into())]
        );
    }

    #[test]
    fn stale_disc_and_bad_folder_have_distinct_errors() {
        assert!(disc_result(1).is_ok());
        assert!(disc_result(-4).unwrap_err().contains("drive"));
        assert!(disc_result(-2).unwrap_err().contains("VIDEO_TS.IFO"));
        assert!(disc_result(0).is_err());
    }

    #[test]
    fn browse_uses_the_first_local_path_and_skips_links() {
        assert_eq!(
            file_directory(r#""D:\Music videos\映画.mkv"|E:\b.mkv"#).as_deref(),
            Some(r"D:\Music videos")
        );
        assert_eq!(
            file_directory(r"\\host\media\captions\").as_deref(),
            Some(r"\\host\media\captions\")
        );
        for text in [
            "",
            "movie.mp4",
            "https://example.org/path/movie.mp4",
            "magnet:?xt=urn:test",
        ] {
            assert_eq!(file_directory(text), None);
        }
    }

    #[test]
    fn subtitle_filter_covers_every_native_extension_in_native_order() {
        let header = include_str!("../MPC-BE-1.9.3/src/Subtitles/SubtitleHelpers.h");
        let extensions = header
            .split_once("s_SubFileExts[] = {")
            .unwrap()
            .1
            .split_once("};")
            .unwrap()
            .0
            .split('"')
            .skip(1)
            .step_by(2)
            .map(|ext| format!("*.{ext}"))
            .collect::<Vec<_>>();
        let filters = file_types(SUBS, "");
        assert_eq!(extensions.len(), 15);
        assert!(
            filters[0]
                .1
                .split(';')
                .take(extensions.len())
                .eq(extensions.iter())
        );
        assert_eq!(filters[0].0, "Subtitle files");
        assert_eq!(filters[1].1, "*.*");
    }

    #[test]
    fn browse_filters_keep_profile_formats_and_companion_files() {
        let source = file_types(
            SOURCE,
            "Media|*.mp4;;*.custom|Video|*.mp4|Disabled||All files|*.*||",
        );
        let supported: Vec<_> = source[0].1.split(';').collect();
        for ext in [
            "*.mp4",
            "*.custom",
            "*.rar",
            "*.r00",
            "*.r99",
            "*.zip",
            "*.torrent",
            "*.srt",
            "*.idx",
        ] {
            assert!(supported.contains(&ext), "{ext}");
        }
        assert!(!supported.contains(&""));
        assert!(!source.iter().any(|(name, _)| name == "Disabled"));
        assert_eq!(source.iter().filter(|(_, p)| p == "*.*").count(), 1);
        let audio = file_types(AUDIO, "Audio|*.flac;*.custom|All files|*.*||");
        assert_eq!(audio[0].1, "*.flac;*.custom");
        assert_eq!(audio.len(), 2);
        let subs = file_types(SUBS, "");
        assert_eq!(subs.len(), 2);
        assert!(
            subs[0]
                .1
                .split(';')
                .all(|p| media::is_subtitle(Path::new(p)))
        );
        assert_eq!(subs[1].1, "*.*");
    }

    #[test]
    fn folder_accepts_one_quoted_directory_and_rejects_multiple_paths_or_links() {
        assert_eq!(
            folder_path(r#"  "D:/Music videos/"  "#).unwrap(),
            r"D:\Music videos\"
        );
        assert_eq!(folder_path(r"\\server\Films").unwrap(), r"\\server\Films");
        for invalid in ["", "https://host/folder", "A|B", "A\nB", "A\0B"] {
            assert!(folder_path(invalid).is_err());
        }
    }

    #[test]
    fn selection_keeps_tracks_grouped_and_deduplicates_subtitles() {
        let item = Selection::parse(
            [
                r#""Movie 1.mkv" | "Movie 1.srt""#,
                "a.flac|b.ac3",
                "movie 1.srt|other.ass",
            ],
            false,
        )
        .unwrap();
        assert_eq!(item.sources, [PathBuf::from("Movie 1.mkv")]);
        assert_eq!(
            item.tracks.audio,
            [PathBuf::from("a.flac"), PathBuf::from("b.ac3")]
        );
        assert_eq!(
            item.tracks.subtitles,
            [PathBuf::from("Movie 1.srt"), PathBuf::from("other.ass")]
        );
        assert!(Selection::parse(["a.mkv|b.mkv", "c.ac3", ""], false).is_err());
    }

    #[cfg(feature = "blood-backend")]
    #[test]
    fn launch_tracks_merge_caption_paths_without_duplicates() {
        let mut tracks = Tracks { audio: vec![PathBuf::from("audio.ac3")], subtitles: vec![PathBuf::from("caption.srt"), PathBuf::from("caption.srt")], start: 17_000_000 };
        tracks.add_subtitles(vec![PathBuf::from("caption.srt"), PathBuf::from("other.ass")]);
        assert_eq!(tracks.companion_counts(), (1, 2));
        assert_eq!(tracks.start, 17_000_000);
        assert_eq!(tracks.into_subtitles(), [PathBuf::from("caption.srt"), PathBuf::from("other.ass")]);
    }

    #[test]
    fn forwarded_sources_use_the_same_stream_and_caption_rules() {
        for (path, managed) in [
            ("https://host/clip.mp4?token=%2F&x=2", true),
            ("https://host/live.m3u8", false),
            ("MAGNET:?xt=urn:btih:abc", true),
            (r"C:\試験 #1.TORRENT", true),
            (r"C:\movies\parts.r01", true),
            (r"C:\film.zip", true),
            (r"C:\captions\test.ASS", true),
            (r"C:\movies\normal.mkv", false),
            (r"C:\videos\queue.mpcpl", false),
        ] {
            let units: Vec<u16> = path.encode_utf16().collect();
            let routed = unsafe { canopy_managed_path(units.as_ptr(), units.len()) };
            assert_eq!(routed != 0, managed, "{path}");
        }
    }

    #[test]
    fn managed_sources_go_through_the_player_individually() {
        for source in [
            "https://host/video.mp4",
            "magnet:?xt=test",
            "video.torrent",
            "video.r00",
            "video.zip",
        ] {
            assert!(Selection::parse([source, "audio.mka", "movie.srt"], false).is_ok());
            assert!(Selection::parse([source, "", ""], true).is_err());
        }
        assert!(Selection::parse(["a.mkv|b.mkv", "", ""], true).is_ok());
    }

    #[test]
    fn clipboard_requires_a_link_and_history_omits_loopback() {
        assert_eq!(
            clipboard_link("  magnet:?xt=urn:btih:abc  ").as_deref(),
            Some("magnet:?xt=urn:btih:abc")
        );
        assert!(clipboard_link(r"C:\film.mkv").is_none());
        let magnet = "MAGNET:?xt=urn:btih:abc&dn=Video title (2026)&tr=udp://localhost";
        assert_eq!(clipboard_link(magnet).as_deref(), Some(magnet));
        assert!(clipboard_link("magnet:?xt=urn:btih:abc\r\nextra text").is_none());
        assert!(clipboard_link("https://site/video extra text").is_none());
        assert!(clipboard_link("https://site/video\nextra text").is_none());
        assert!(!crate::recent::allowed("http://127.0.0.1:4444/media"));
        assert!(crate::recent::allowed("https://localhost.example/video"));
    }
}
