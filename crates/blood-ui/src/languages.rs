//! Language selection policy is implemented by the Blood backend.
use crate::decode::{Track, TrackKind};

unsafe extern "C" {
    fn redux_languages_rank(preferred: *const u8, preferred_len: usize, language: *const u8, language_len: usize, title: *const u8, title_len: usize, flags: i32, kind: i32) -> i64;
    fn redux_languages_off(preferred: *const u8, preferred_len: usize, kind: i32) -> i32;
}

/// Optional container disposition bits, keyed by FFmpeg stream index.
#[derive(Clone, Copy, Debug, Default)]
pub struct Disposition { pub stream_index: i32, pub forced: bool, pub default: bool }

pub fn choose(tracks: &[Track], kind: TrackKind, preferred: &str, current: Option<i32>) -> Option<i32> {
    choose_with_dispositions(tracks, kind, preferred, current, &[])
}

pub fn choose_with_dispositions(tracks: &[Track], kind: TrackKind, preferred: &str, current: Option<i32>, dispositions: &[Disposition]) -> Option<i32> {
    let code = match kind { TrackKind::Video => 1, TrackKind::Audio => 2, TrackKind::Subtitle => 3 };
    let mut best: Option<(i64, i32)> = None;
    for track in tracks.iter().filter(|t| t.kind == kind) {
        let d = dispositions.iter().find(|d| d.stream_index == track.stream_index);
        let flags = d.map_or(0, |d| i32::from(d.forced) | (i32::from(d.default) << 1));
        let language = track.language.as_deref().unwrap_or("");
        let title = track.title.as_deref().unwrap_or("");
        let rank = unsafe { redux_languages_rank(preferred.as_ptr(), preferred.len(), language.as_ptr(), language.len(), title.as_ptr(), title.len(), flags, code) };
        if rank >= 0 && best.is_none_or(|(previous, _)| rank < previous) { best = Some((rank, track.stream_index)); }
    }
    if let Some((_, index)) = best { return Some(index); }
    if unsafe { redux_languages_off(preferred.as_ptr(), preferred.len(), code) } != 0 { return None; }
    current.filter(|id| tracks.iter().any(|t| t.kind == kind && t.stream_index == *id))
        .or_else(|| tracks.iter().find(|t| t.kind == kind).map(|t| t.stream_index))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn t(id: i32, kind: TrackKind, lang: &str, title: &str) -> Track { Track { format: [0; 7], stream_index: id, kind, codec: String::new(), language: Some(lang.into()), title: Some(title.into()) } }
    #[test] fn order_alias_exclusions_and_fallback() {
        let ts = [t(4,TrackKind::Audio,"fra","Commentary"),t(9,TrackKind::Audio,"fre","Main"),t(3,TrackKind::Audio,"eng","Main")];
        assert_eq!(choose(&ts,TrackKind::Audio,"fr+!commentary en",Some(3)),Some(9));
        assert_eq!(choose(&ts,TrackKind::Audio,"de",Some(3)),Some(3));
        assert_eq!(choose(&ts,TrackKind::Audio,"",None),Some(4));
    }
    #[test] fn flags_quotes_and_off() {
        let ts = [t(5,TrackKind::Subtitle,"eng","Hearing impaired"), t(8,TrackKind::Subtitle,"fra","Main")];
        let ds = [Disposition { stream_index: 8, forced: true, default: false }];
        assert_eq!(choose_with_dispositions(&ts,TrackKind::Subtitle,"\"hearing impaired\"",None,&ds),Some(5));
        assert_eq!(choose_with_dispositions(&ts,TrackKind::Subtitle,"de",None,&ds),Some(8));
        assert_eq!(choose_with_dispositions(&ts,TrackKind::Subtitle,"de [off]",Some(5),&ds),None);
        assert_eq!(choose_with_dispositions(&ts,TrackKind::Subtitle,"en[off]",Some(8),&ds),Some(5));
    }
}


