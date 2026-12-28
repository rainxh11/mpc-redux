//! Stable playback identities. The native graph sees a disposable HTTP
//! endpoint for managed sources, while history needs the original input.
use crate::media;
use mpc_stream::{Entry, EntryKind};
use std::path::Path;
use url::{Host, Url};

fn public_url(url: &Url) -> bool {
    if !url.username().is_empty() || url.password().is_some() || url.fragment().is_some() {
        return false;
    }
    match url.host() {
        Some(Host::Domain(host)) => {
            let host = host.trim_end_matches('.');
            host != "localhost" && !host.ends_with(".localhost")
        }
        Some(Host::Ipv4(ip)) => !ip.is_loopback() && !ip.is_unspecified(),
        Some(Host::Ipv6(ip)) => {
            !ip.is_loopback()
                && !ip.is_unspecified()
                && !ip.to_ipv4_mapped().is_some_and(|v| v.is_loopback())
        }
        None => false,
    }
}

// Do not write signed downloads, passwords or arbitrary query data to the
// plaintext session file. Preserve public watch URLs whose ID is the source.
pub(crate) fn allowed(path: &str) -> bool {
    if path.trim().is_empty() || path.chars().any(char::is_control) {
        return false;
    }
    if path.to_ascii_lowercase().starts_with("magnet:") {
        return magnet(path).as_deref() == Some(path);
    }
    if !path.contains("://") {
        return true;
    }
    let Ok(url) = Url::parse(path) else {
        return false;
    };
    public_url(&url)
        && (url.query().is_none()
            || (matches!(
                url.domain(),
                Some("www.youtube.com" | "youtube.com" | "m.youtube.com")
            ) && url.path() == "/watch"
                && url
                    .query()
                    .and_then(|q| q.strip_prefix("v="))
                    .is_some_and(|id| {
                        id.len() == 11
                            && id
                                .bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                    })))
}

// Tracker URLs can embed private passkeys. Keep the info hash and only
// public discovery hints, never arbitrary parameters or display names.
fn magnet(path: &str) -> Option<String> {
    let url = Url::parse(path).ok()?;
    let hash = url.query_pairs().find_map(|(key, value)| {
        let hash = value.strip_prefix("urn:btih:")?;
        (key == "xt"
            && (hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit())
                || hash.len() == 32
                    && hash
                        .bytes()
                        .all(|b| b.is_ascii_alphabetic() || matches!(b, b'2'..=b'7'))))
        .then(|| hash.to_ascii_lowercase())
    })?;
    let mut result = format!("magnet:?xt=urn:btih:{hash}");
    for (key, value) in url.query_pairs() {
        if key == "tr"
            && let Ok(tracker) = Url::parse(&value)
            && matches!(tracker.scheme(), "http" | "https" | "udp")
            && public_url(&tracker)
            && tracker.query().is_none()
            && matches!(tracker.path(), "" | "/" | "/announce")
        {
            result.push_str("&tr=");
            result.extend(url::form_urlencoded::byte_serialize(value.as_bytes()));
        } else if key == "x.pe"
            && let Ok(peer) = value.parse::<std::net::SocketAddr>()
        {
            result.push_str(&format!("&x.pe={peer}"));
        }
    }
    Some(result)
}

pub(crate) fn original(source: &str) -> Option<String> {
    if source.to_ascii_lowercase().starts_with("magnet:") {
        return magnet(source);
    }
    if !allowed(source) {
        return None;
    }
    if media::http(source) {
        return Some(source.to_owned());
    }
    if media::is_archive(source) || media::is_torrent(source) {
        return std::path::absolute(Path::new(source))
            .ok()?
            .to_str()
            .map(str::to_owned);
    }
    None
}

pub(crate) fn leaf(name: &str) -> &str {
    name.rsplit(['/', '\\'])
        .find(|s| !s.is_empty())
        .unwrap_or(name)
}

// A rescan may assign different IDs. Only an exact, unambiguous member
// match can bypass the file picker, even if just one different file remains.
pub(crate) fn select(entries: &[Entry], member: Option<&str>) -> Option<usize> {
    let mut videos = entries
        .iter()
        .filter(|e| e.kind == EntryKind::Video && member.is_none_or(|name| name == e.name));
    let first = videos.next()?;
    videos.next().is_none().then_some(first.id)
}

#[cfg(feature = "native")]
#[unsafe(no_mangle)]
unsafe extern "C" fn canopy_history_allowed(path: *const u16, len: usize) -> i32 {
    // MPC borrows its CString for this synchronous check.
    let value = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(path, len) });
    allowed(&value).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_identity_and_private_inputs() {
        for source in [
            "https://host/Film.mp4",
            "https://host/movie.torrent",
            "https://www.youtube.com/watch?v=dJ-abc_1234",
        ] {
            assert_eq!(original(source).as_deref(), Some(source));
        }
        for source in [
            "http://127.0.0.1:4345/video",
            "http://127.1/movie",
            "https://LOCALHOST.:123/video",
            "http://[::1]/video",
            "http://[::ffff:127.0.0.1]/private",
            "https://name:pass@site/film",
            "https://host/a?token=secret",
            "https://host/video#secret",
            "https://host/video\nPath=bad",
        ] {
            assert!(!allowed(source), "{source}");
            assert!(original(source).is_none());
        }
        assert!(allowed(r"D:\Movies\Film #1.mkv"));
        assert_eq!(leaf(r"D:\Movies\Film #1.mkv"), "Film #1.mkv");
        for name in ["films.rar", "series.zip", "film.torrent", "part.r00"] {
            let path = original(name).unwrap();
            assert!(Path::new(&path).is_absolute());
            assert_eq!(leaf(&path), name);
        }
    }

    #[test]
    fn magnet_preserves_identity_without_tracker_credentials() {
        let hash = "0123456789abcdef0123456789abcdef01234567";
        let path = format!(
            "MAGNET:?xt=urn:btih:{hash}&dn=Example&tr=https://user:secret@host/announce&tr=https://host/secret/announce&tr=udp://tracker.test:8888/announce&x.pe=192.0.2.1:8042&token=secret"
        );
        let safe = original(&path).unwrap();
        assert_eq!(
            safe,
            format!(
                "magnet:?xt=urn:btih:{hash}&tr=udp%3A%2F%2Ftracker.test%3A8888%2Fannounce&x.pe=192.0.2.1:8042"
            )
        );
        assert!(allowed(&safe));
        assert!(!allowed(&path));
    }

    #[test]
    fn same_basename_and_changed_archive_do_not_open_the_wrong_video() {
        let entry = |id, name: &str| Entry {
            id,
            name: name.into(),
            kind: EntryKind::Video,
            bytes: 32,
        };
        let mut entries = vec![entry(7, "one/film.mkv"), entry(3, "two/film.mkv")];
        assert_eq!(select(&entries, None), None);
        assert_eq!(select(&entries, Some("two/film.mkv")), Some(3));
        entries.pop();
        assert_eq!(select(&entries, Some("two/film.mkv")), None);
        assert_eq!(select(&entries, None), Some(7));
        entries.push(entry(4, "one/film.mkv"));
        assert_eq!(select(&entries, Some("one/film.mkv")), None);
    }
}
