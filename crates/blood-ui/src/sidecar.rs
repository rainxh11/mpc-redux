//! Local, bounded sidecar enumeration. Blood owns classification, ranking and chapter parsing.
#![allow(unexpected_cfgs)]
use crate::decode::Chapter;
use std::{
    cmp::Ordering,
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

unsafe extern "C" {
    fn redux_sidecar_kind(
        stem: *const u8,
        sl: usize,
        ext: *const u8,
        el: usize,
        name: *const u8,
        nl: usize,
        nested: i32,
    ) -> i32;
    fn redux_sidecar_conflict(sub: *const u8, sl: usize, video: *const u8, vl: usize) -> i32;
    fn redux_sidecar_score(
        name: *const u8,
        nl: usize,
        langs: *const u8,
        ll: usize,
        forced: i32,
    ) -> i64;
    fn redux_sidecar_glob(pattern: *const u8, pl: usize, text: *const u8, tl: usize) -> i32;
    fn redux_sidecar_compare(a: *const u8, al: usize, b: *const u8, bl: usize) -> i32;
    fn redux_sidecar_audio_ext(ext: *const u8, len: usize) -> i32;
    fn redux_sidecar_cue(bytes: *const u8, len: usize, out: *mut i64, out_len: usize) -> i32;
    fn redux_sidecar_ogm(bytes: *const u8, len: usize, out: *mut i64, out_len: usize) -> i32;
}
fn kind(stem: &str, ext: &str, name: &str, nested: bool) -> i32 {
    unsafe {
        redux_sidecar_kind(
            stem.as_ptr(),
            stem.len(),
            ext.as_ptr(),
            ext.len(),
            name.as_ptr(),
            name.len(),
            nested.into(),
        )
    }
}
fn conflicts(name: &str, video: &str) -> bool {
    unsafe { redux_sidecar_conflict(name.as_ptr(), name.len(), video.as_ptr(), video.len()) != 0 }
}
fn score(name: &str, langs: &str, forced: bool) -> i64 {
    unsafe {
        redux_sidecar_score(
            name.as_ptr(),
            name.len(),
            langs.as_ptr(),
            langs.len(),
            forced.into(),
        )
    }
}
fn glob(p: &str, t: &str) -> bool {
    unsafe { redux_sidecar_glob(p.as_ptr(), p.len(), t.as_ptr(), t.len()) != 0 }
}
fn compare(a: &str, b: &str) -> Ordering {
    unsafe { redux_sidecar_compare(a.as_ptr(), a.len(), b.as_ptr(), b.len()) }
        .cmp(&0)
        .then_with(|| a.cmp(b))
}
fn audio_ext(ext: &str) -> bool {
    unsafe { redux_sidecar_audio_ext(ext.as_ptr(), ext.len()) != 0 }
}

#[derive(Default, Debug)]
pub struct Matches {
    pub subtitles: Vec<String>,
    pub audio: Vec<String>,
    pub chapters: Vec<Chapter>,
}
#[derive(Clone, Debug)]
pub struct Options {
    pub autoload_audio: bool,
    pub autoload_subtitles: bool,
    pub forced_only: bool,
    pub subtitle_languages: String,
    pub audio_languages: String,
    pub subtitle_folders: Vec<PathBuf>,
    pub audio_folders: Vec<PathBuf>,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            autoload_audio: true,
            autoload_subtitles: true,
            forced_only: false,
            subtitle_languages: String::new(),
            audio_languages: String::new(),
            subtitle_folders: [".", "subtitles", "*subs", "*sub", "sub *"]
                .into_iter()
                .map(PathBuf::from)
                .collect(),
            audio_folders: [".", "audio", "sound *"]
                .into_iter()
                .map(PathBuf::from)
                .collect(),
        }
    }
}
impl Options {
    pub fn from_settings() -> Self {
        Self {
            autoload_audio: crate::settings::get("fAutoloadAudio", 1) != 0,
            autoload_subtitles: crate::settings::get("iSubtitleRenderer", 1) == 1,
            forced_only: crate::settings::get("fForcedSubtitles", 0) != 0,
            audio_languages: crate::settings::languages(true),
            subtitle_languages: crate::settings::languages(false),
            audio_folders: crate::settings::folders(true),
            subtitle_folders: crate::settings::folders(false),
        }
    }
}

#[cfg(windows)]
fn root_is_local(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    unsafe extern "system" {
        fn GetDriveTypeW(root: *const u16) -> u32;
    }
    let Some(Component::Prefix(p)) = path.components().next() else {
        return false;
    };
    let drive = match p.kind() {
        Prefix::Disk(d) | Prefix::VerbatimDisk(d) => d,
        _ => return false,
    };
    let root: Vec<u16> = format!("{}:\\", drive as char)
        .encode_utf16()
        .chain([0])
        .collect();
    // Unknown, absent and remote drives are rejected without touching their contents.
    matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 5 | 6)
}
#[cfg(not(windows))]
fn root_is_local(path: &Path) -> bool {
    path.is_absolute()
}
pub(crate) fn valid_local(path: &Path) -> bool {
    if !path.is_absolute()
        || !root_is_local(path)
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return false;
    }
    for part in path.ancestors() {
        match fs::symlink_metadata(part) {
            Ok(m) => {
                if m.file_type().is_symlink() {
                    return false;
                }
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    if m.file_attributes() & 0x400 != 0 {
                        return false;
                    }
                }
            }
            Err(_) => return false,
        }
    }
    true
}
#[cfg(windows)]
fn identity(file: &Path) -> Option<(u32, u32, u32)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle};
    let f = fs::File::open(file).ok()?;
    let mut data = BY_HANDLE_FILE_INFORMATION::default();
    if unsafe { GetFileInformationByHandle(f.as_raw_handle(), &mut data) } == 0 {
        return None;
    }
    Some((data.dwVolumeSerialNumber, data.nFileIndexHigh, data.nFileIndexLow))
}
#[cfg(unix)]
fn identity(file: &Path) -> Option<(u32, u32, u32)> {
    use std::os::unix::fs::MetadataExt;
    let m = fs::metadata(file).ok()?;
    Some((m.dev() as u32, (m.ino() >> 32) as u32, m.ino() as u32))
}
fn clean_metadata(path: &Path) -> bool {
    let Ok(m) = fs::symlink_metadata(path) else {
        return false;
    };
    if !m.is_file() || m.file_type().is_symlink() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    true
}
fn expand(base: &Path, specs: &[PathBuf]) -> Vec<PathBuf> {
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    for spec in specs.iter().take(64) {
        let path = if spec.is_absolute() {
            spec.clone()
        } else {
            base.join(spec)
        };
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            if valid_local(&path) && path.is_dir() {
                let key = path.to_string_lossy().to_lowercase();
                if seen.insert(key) {
                    result.push(path)
                }
            }
            continue;
        };
        if name.contains('*') {
            let Some(parent) = path.parent() else {
                continue;
            };
            if !valid_local(parent) || !parent.is_dir() {
                continue;
            }
            if let Ok(entries) = fs::read_dir(parent) {
                for entry in entries.flatten().take(4096) {
                    let p = entry.path();
                    if entry.file_name().to_str().is_some_and(|s| glob(name, s))
                        && valid_local(&p)
                        && p.is_dir()
                    {
                        let key = p.to_string_lossy().to_lowercase();
                        if seen.insert(key) {
                            result.push(p)
                        }
                        if result.len() >= 64 {
                            return result;
                        }
                    }
                }
            }
        } else if valid_local(&path) && path.is_dir() {
            let key = path.to_string_lossy().to_lowercase();
            if seen.insert(key) {
                result.push(path)
            }
        }
    }
    result
}
#[derive(Debug)]
struct Candidate {
    path: String,
    score: i64,
    identity: (u32, u32, u32),
}
fn sort(items: &mut Vec<Candidate>) {
    items.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| compare(&a.path, &b.path))
    });
    let mut seen = HashSet::new();
    items.retain(|item| seen.insert(item.identity));
}
fn cue_text(path: &Path) -> Option<String> {
    if !valid_local(path) || !clean_metadata(path) {
        return None;
    }
    let meta = fs::metadata(path).ok()?;
    if meta.len() > 32768 {
        return None;
    }
    use std::io::Read;
    let mut data = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(32769)
        .read_to_end(&mut data)
        .ok()?;
    if data.len() > 32768 {
        return None;
    }
    if data.starts_with(&[0xff, 0xfe]) || data.starts_with(&[0xfe, 0xff]) {
        let be = data[0] == 0xfe;
        let x = &data[2..];
        if x.len() % 2 != 0 {
            return None;
        }
        let words: Vec<u16> = x
            .chunks_exact(2)
            .map(|b| {
                if be {
                    u16::from_be_bytes([b[0], b[1]])
                } else {
                    u16::from_le_bytes([b[0], b[1]])
                }
            })
            .collect();
        String::from_utf16(&words).ok()
    } else {
        String::from_utf8(
            data.strip_prefix(&[0xef, 0xbb, 0xbf])
                .unwrap_or(&data)
                .to_vec(),
        )
        .ok()
    }
}
fn cue_chapters(text: &str) -> Vec<Chapter> {
    let mut out = [0i64; 1536];
    let count =
        unsafe { redux_sidecar_cue(text.as_ptr(), text.len(), out.as_mut_ptr(), out.len()) };
    if count <= 0 {
        return vec![];
    }
    let mut chapters = Vec::new();
    for i in 0..count as usize {
        let row = &out[i * 6..i * 6 + 6];
        let get = |start: i64, len: i64| {
            usize::try_from(start)
                .ok()
                .zip(usize::try_from(len).ok())
                .and_then(|(s, n)| s.checked_add(n).and_then(|e| text.get(s..e)))
                .unwrap_or("")
        };
        let title = get(row[2], row[3]);
        let performer = get(row[4], row[5]);
        let label = match (performer.is_empty(), title.is_empty()) {
            (false, false) => format!("{:02}. {} - {}", row[1], performer, title),
            (false, true) => format!("{:02}. {}", row[1], performer),
            (true, false) => format!("{:02}. {}", row[1], title),
            (true, true) => format!("Track {:02}", row[1]),
        };
        chapters.push(Chapter {
            start_ms: row[0],
            end_ms: 0,
            title: Some(label),
        });
    }
    for i in 0..chapters.len().saturating_sub(1) {
        chapters[i].end_ms = chapters[i + 1].start_ms
    }
    chapters
}

fn ogm_chapters(text: &str) -> Vec<Chapter> {
    let mut out = [0i64; 1536];
    let count =
        unsafe { redux_sidecar_ogm(text.as_ptr(), text.len(), out.as_mut_ptr(), out.len()) };
    if count <= 0 {
        return vec![];
    }
    let mut chapters = Vec::new();
    for i in 0..count as usize {
        let row = &out[i * 6..i * 6 + 6];
        let label = usize::try_from(row[2])
            .ok()
            .zip(usize::try_from(row[3]).ok())
            .and_then(|(start, len)| start.checked_add(len).and_then(|end| text.get(start..end)))
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("Chapter {:02}", row[1]));
        chapters.push(Chapter {
            start_ms: row[0],
            end_ms: 0,
            title: Some(label),
        });
    }
    for i in 0..chapters.len().saturating_sub(1) {
        chapters[i].end_ms = chapters[i + 1].start_ms;
    }
    chapters
}

fn scan_directory(
    dir: &Path,
    stem: &str,
    media_ext: &str,
    source_id: (u32, u32, u32),
    nested: bool,
    wanted: i32,
    options: &Options,
    out: &mut Vec<Candidate>,
) {
    if !valid_local(dir) || !dir.is_dir() {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut rows = Vec::new();
    for entry in entries.flatten().take(4096) {
        let path = entry.path();
        if !clean_metadata(&path) {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let k = kind(stem, media_ext, &name, nested);
        if k == 0 {
            continue;
        }
        let Some(id) = identity(&path) else { continue };
        if id == source_id {
            continue;
        }
        rows.push((path, name, k, id));
    }
    let videos: Vec<_> = rows
        .iter()
        .filter(|(_, _, k, _)| *k == 3)
        .map(|(_, n, _, _)| n.clone())
        .collect();
    for (path, name, k, id) in rows {
        if k != wanted || (!nested && wanted == 1 && videos.iter().any(|v| conflicts(&name, v))) {
            continue;
        }
        let tags = if nested {
            name.as_str()
        } else {
            &name[stem.len()..]
        };
        let rating = if wanted == 1 {
            score(tags, &options.subtitle_languages, options.forced_only)
        } else {
            score(tags, &options.audio_languages, false)
        };
        if rating < 0 {
            continue;
        }
        let Some(path) = path.to_str() else { continue };
        out.push(Candidate {
            path: path.to_owned(),
            score: rating,
            identity: id,
        });
    }
}

pub fn find_with_options(path: &str, options: &Options) -> Matches {
    if path.contains("://") || path.contains('\0') {
        return Matches::default();
    }
    let raw = Path::new(path);
    let Ok(path) = std::path::absolute(raw) else {
        return Matches::default();
    };
    if !valid_local(&path) || !clean_metadata(&path) {
        return Matches::default();
    }
    let (Some(dir), Some(stem), Some(ext), Some(source_id)) = (
        path.parent(),
        path.file_stem().and_then(|s| s.to_str()),
        path.extension().and_then(|s| s.to_str()),
        identity(&path),
    ) else {
        return Matches::default();
    };
    if stem.is_empty() {
        return Matches::default();
    }
    let mut sub = Vec::new();
    let mut audio = Vec::new();
    if options.autoload_subtitles {
        for folder in expand(dir, &options.subtitle_folders) {
            scan_directory(&folder, stem, ext, source_id, false, 1, options, &mut sub)
        }
        let nested = dir.join("Subs").join(stem);
        scan_directory(&nested, stem, ext, source_id, true, 1, options, &mut sub);
    }
    if options.autoload_audio && !audio_ext(ext) {
        for folder in expand(dir, &options.audio_folders) {
            scan_directory(&folder, stem, ext, source_id, false, 2, options, &mut audio)
        }
    }
    sort(&mut sub);
    sort(&mut audio);
    let mut chapters = if audio_ext(ext) {
        cue_text(&path.with_extension("cue"))
            .map(|t| cue_chapters(&t))
            .unwrap_or_default()
    } else {
        vec![]
    };
    if chapters.is_empty() {
        for suffix in ["chapters.txt", "chapters"] {
            let chapter_path = dir.join(format!("{stem}.{suffix}"));
            if let Some(text) = cue_text(&chapter_path) {
                chapters = ogm_chapters(&text);
                if !chapters.is_empty() {
                    break;
                }
            }
        }
    }
    Matches {
        subtitles: sub.into_iter().map(|c| c.path).collect(),
        audio: audio.into_iter().map(|c| c.path).collect(),
        chapters,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    fn scratch() -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::var_os("BLOOD_SIDECAR_TEST_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let p = root.join(format!(
            "case-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        p
    }
    fn file(root: &Path, name: &str) {
        fs::write(root.join(name), b"fixture").unwrap();
    }
    fn names(paths: &[String]) -> Vec<String> {
        paths
            .iter()
            .map(|s| {
                Path::new(s)
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect()
    }
    #[test]
    fn actual_disk_filter_rank_folders_and_same_file() {
        let dir = scratch();
        let media = dir.join("Film.mkv");
        file(&dir, "Film.mkv");
        for name in [
            "Film.fr.srt",
            "Film.en.forced.srt",
            "Film.en.default.ass",
            "Film2.en.srt",
            "Film.jp.mkv",
            "Film.jp.srt",
            "Film.fr.ac3",
            "Film.en.aac",
            "Film2.ac3",
        ] {
            file(&dir, name)
        }
        let sd = dir.join("subtitles");
        let ad = dir.join("sound english");
        let nested = dir.join("Subs").join("Film");
        fs::create_dir(&sd).unwrap();
        fs::create_dir(&ad).unwrap();
        fs::create_dir(dir.join("Subs")).unwrap();
        fs::create_dir(&nested).unwrap();
        file(&sd, "Film.es.vtt");
        file(&nested, "arbitrary.srt");
        file(&ad, "Film.en.dts");
        // A second name for the media's own file must never become a track.
        fs::hard_link(&media, dir.join("Film.same.ac3")).unwrap();
        let mut opts = Options::default();
        opts.subtitle_languages = "en,fr,es".into();
        opts.audio_languages = "en,fr".into();
        let found = find_with_options(media.to_str().unwrap(), &opts);
        let subs = names(&found.subtitles);
        let aud = names(&found.audio);
        assert!(subs.contains(&"Film.en.forced.srt".to_owned()));
        assert!(subs.contains(&"Film.en.default.ass".to_owned()));
        assert!(subs.contains(&"Film.es.vtt".to_owned()));
        assert!(subs.contains(&"arbitrary.srt".to_owned()));
        assert!(!subs.contains(&"Film.jp.srt".to_owned()));
        assert!(!subs.contains(&"Film2.en.srt".to_owned()));
        assert!(!aud.contains(&"Film.same.ac3".to_owned()));
        assert!(aud.contains(&"Film.en.dts".to_owned()));
        assert_eq!(aud[0], "Film.en.aac");
        opts.forced_only = true;
        opts.autoload_audio = false;
        let forced = find_with_options(media.to_str().unwrap(), &opts);
        assert!(forced.audio.is_empty());
        assert_eq!(names(&forced.subtitles), ["Film.en.forced.srt"]);
        for name in [
            "Film.mkv",
            "Film.fr.srt",
            "Film.en.forced.srt",
            "Film.en.default.ass",
            "Film2.en.srt",
            "Film.jp.mkv",
            "Film.jp.srt",
            "Film.fr.ac3",
            "Film.en.aac",
            "Film2.ac3",
            "Film.same.ac3",
        ] {
            fs::remove_file(dir.join(name)).unwrap()
        }
        fs::remove_file(sd.join("Film.es.vtt")).unwrap();
        fs::remove_file(ad.join("Film.en.dts")).unwrap();
        fs::remove_file(nested.join("arbitrary.srt")).unwrap();
        fs::remove_dir(nested).unwrap();
        fs::remove_dir(dir.join("Subs")).unwrap();
        fs::remove_dir(sd).unwrap();
        fs::remove_dir(ad).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn actual_cue_parser_handles_unicode_and_rejects_multifile() {
        let dir = scratch();
        let media = dir.join("album.flac");
        file(&dir, "album.flac");
        let cue = "FILE \"album.flac\" WAVE\nPERFORMER \"Artiste\"\nTRACK 01 AUDIO\nTITLE \"Début\"\nINDEX 01 00:00:00\nTRACK 02 AUDIO\nTITLE \"Final\"\nINDEX 01 01:02:37\n";
        fs::write(dir.join("album.cue"), cue).unwrap();
        let result = find_with_options(media.to_str().unwrap(), &Options::default());
        assert!(result.audio.is_empty());
        assert_eq!(result.chapters.len(), 2);
        assert_eq!(result.chapters[0].start_ms, 0);
        assert_eq!(result.chapters[0].end_ms, 62493);
        assert_eq!(result.chapters[1].start_ms, 62493);
        assert_eq!(
            result.chapters[0].title.as_deref(),
            Some("01. Artiste - Début")
        );
        let invalid = "FILE \"one.flac\" WAVE\nTRACK 01 AUDIO\nINDEX 01 00:01:00\nFILE \"two.flac\" WAVE\nTRACK 02 AUDIO\nINDEX 01 00:02:00\n";
        fs::write(dir.join("album.cue"), invalid).unwrap();
        assert!(
            find_with_options(media.to_str().unwrap(), &Options::default())
                .chapters
                .is_empty()
        );
        fs::remove_file(media).unwrap();
        fs::remove_file(dir.join("album.cue")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn local_only_and_disabled_modes_fail_closed() {
        assert!(
            find_with_options(r"\\server\share\movie.mkv", &Options::default())
                .subtitles
                .is_empty()
        );
        assert!(
            find_with_options("https://example.org/movie.mkv", &Options::default())
                .audio
                .is_empty()
        );
        let dir = scratch();
        let media = dir.join("a.mp4");
        file(&dir, "a.mp4");
        file(&dir, "a.en.srt");
        file(&dir, "a.en.ac3");
        let mut o = Options::default();
        o.autoload_audio = false;
        o.autoload_subtitles = false;
        let result = find_with_options(media.to_str().unwrap(), &o);
        assert!(result.subtitles.is_empty() && result.audio.is_empty());
        for name in ["a.mp4", "a.en.srt", "a.en.ac3"] {
            fs::remove_file(dir.join(name)).unwrap()
        }
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn forced_tag_excludes_media_title_and_hardlinks_keep_best_language() {
        let dir = scratch();
        let media = dir.join("Forced.mkv");
        file(&dir, "Forced.mkv");
        file(&dir, "Forced.fr.srt");
        fs::hard_link(dir.join("Forced.fr.srt"), dir.join("Forced.en.srt")).unwrap();
        let mut options = Options::default();
        options.subtitle_languages = "en,fr".into();
        let found = find_with_options(media.to_str().unwrap(), &options);
        assert_eq!(names(&found.subtitles), ["Forced.en.srt"]);
        options.forced_only = true;
        assert!(
            find_with_options(media.to_str().unwrap(), &options)
                .subtitles
                .is_empty()
        );
        fs::remove_file(media).unwrap();
        fs::remove_file(dir.join("Forced.fr.srt")).unwrap();
        fs::remove_file(dir.join("Forced.en.srt")).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
#[cfg(test)]
mod chapter_tests {
    use super::*;
    #[test]
    fn real_ogm_file_is_discovered_and_invalid_values_rejected() {
        let root =
            std::env::var_os("BLOOD_SIDECAR_TEST_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let dir = root.join(format!("ogm-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let media = dir.join("film.mp4");
        let sidecar = dir.join("film.chapters.txt");
        fs::write(&media, b"fixture").unwrap();
        fs::write(&sidecar,"CHAPTER01=00:00:00.000\nCHAPTER01NAME=Opening\nCHAPTER02=01:02:03.45\nCHAPTER02NAME=Fin\n").unwrap();
        let result = find_with_options(media.to_str().unwrap(), &Options::default());
        assert_eq!(result.chapters.len(), 2);
        assert_eq!(result.chapters[0].title.as_deref(), Some("Opening"));
        assert_eq!(result.chapters[0].end_ms, 3_723_450);
        fs::write(&sidecar, "CHAPTER01=00:00:61.000\n").unwrap();
        assert!(
            find_with_options(media.to_str().unwrap(), &Options::default())
                .chapters
                .is_empty()
        );
        fs::remove_file(media).unwrap();
        fs::remove_file(sidecar).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
