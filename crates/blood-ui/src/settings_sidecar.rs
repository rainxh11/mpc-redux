//! Validation and normalization for local sidecar preferences.
use std::path::PathBuf;
unsafe extern "C" {
    fn redux_settings_migration_list(
        kind: i32,
        input: *const u8,
        len: usize,
        output: *mut u8,
        cap: usize,
    ) -> i64;
    fn redux_settings_execution_folders(
        input: *const u8,
        len: usize,
        output: *mut u8,
        output_len: usize,
        temp: *mut u8,
        temp_len: usize,
    ) -> i64;
}
pub const AUDIO_FOLDERS: &str = ".;audio;sound *";
pub const SUBTITLE_FOLDERS: &str = ".;subtitles;*subs;*sub;sub *";
pub const DEFAULTS: [&str; 4] = ["", "", AUDIO_FOLDERS, SUBTITLE_FOLDERS];
pub fn languages(input: &str) -> Result<String, String> {
    // Unicode control detection remains here; Blood accepts only ASCII tags.
    if input.len() > 1024 || input.chars().any(char::is_control) {
        return Err("Language list is too long or contains control characters".into());
    }
    let mut output = vec![0u8; input.len()];
    let n = unsafe {
        redux_settings_migration_list(
            1,
            input.as_ptr(),
            input.len(),
            output.as_mut_ptr(),
            output.len(),
        )
    };
    match n {
        -1 => Err("Language list is too long or contains control characters".into()),
        -2 => Err("Use language tags such as en, fr or pt-BR".into()),
        -3 => Err("At most 64 language tags are supported".into()),
        n if n >= 0 && (n as usize) <= output.len() => {
            output.truncate(n as usize);
            String::from_utf8(output).map_err(|_| "Invalid normalized language list".into())
        }
        _ => Err("Could not normalize language list".into()),
    }
}

pub fn folders(input: &str) -> Result<String, String> {
    if input.len() > 4096 || input.chars().any(char::is_control) {
        return Err("Folder list is too long or contains control characters".into());
    }
    // Unicode trimming uses Rust's string support; Blood owns path policy,
    // component normalization, case-insensitive deduplication and limits.
    let trimmed = input
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(";");
    let mut output = vec![0u8; trimmed.len()];
    let mut temp = vec![0u8; trimmed.len()];
    let n = unsafe {
        redux_settings_execution_folders(
            trimmed.as_ptr(),
            trimmed.len(),
            output.as_mut_ptr(),
            output.len(),
            temp.as_mut_ptr(),
            temp.len(),
        )
    };
    match n {
        -1 => Err("Folder list is too long or contains control characters".into()),
        -2 => Err("Use relative local folder patterns only".into()),
        -3 => Err("Folder patterns cannot contain parent paths, absolute paths or wildcards in parent folders".into()),
        -4 => Err("At most 64 folder patterns are supported".into()),
        n if n >= 0 && (n as usize) <= output.len() => {
            output.truncate(n as usize);
            String::from_utf8(output).map_err(|_| "Invalid normalized folder list".into())
        },
        _ => Err("Could not normalize folder list".into()),
    }
}

pub fn paths(value: &str) -> Vec<PathBuf> {
    value
        .split(';')
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .collect()
}

pub fn index(key: &str) -> Option<usize> {
    match key {
        "strAudiosLanguageOrder" => Some(0),
        "strSubtitlesLanguageOrder" => Some(1),
        "strAudioPaths" => Some(2),
        "strSubtitlePaths" => Some(3),
        _ => None,
    }
}
pub fn normalize(index: usize, value: &str) -> Result<String, String> {
    if index < 2 {
        languages(value)
    } else if index < 4 {
        folders(value)
    } else {
        Err("Unknown sidecar setting".into())
    }
}
