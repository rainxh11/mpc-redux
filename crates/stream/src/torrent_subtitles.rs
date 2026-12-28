//! Collect the files MPC-BE opens implicitly beside a selected subtitle.
//! Torrent filenames are used only for matching and display. The cache uses
//! fixed basenames and one private directory per track.
use super::{Entry, EntryKind, media_kind};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Companion {
    Style(usize),
    Packets(usize),
    Archive(usize),
    Palette(usize),
}

impl Companion {
    pub fn id(self) -> usize {
        match self {
            Self::Style(id) | Self::Packets(id) | Self::Archive(id) | Self::Palette(id) => id,
        }
    }

    pub fn cache_name(self, extension: &str) -> String {
        match self {
            Self::Style(_) => format!("subtitle.{extension}.style"),
            Self::Packets(_) => "subtitle.sub".into(),
            Self::Archive(_) => "subtitle.rar".into(),
            Self::Palette(_) => "subtitle.ifo".into(),
        }
    }
}

pub(super) type Companions = HashMap<usize, Vec<Companion>>;

pub(super) fn index(
    files: impl IntoIterator<Item = (usize, String, u64)>,
) -> (Vec<Entry>, Companions) {
    let mut lookup = HashMap::new();
    let mut entries = Vec::new();
    for (id, name, bytes) in files {
        if bytes == 0 {
            continue;
        }
        let name = name.replace('\\', "/");
        let Some((_, ext)) = name.rsplit_once('.') else {
            continue;
        };
        let ext = ext.to_ascii_lowercase();
        // Neither the style nor the DVD palette is a playable entry.
        if matches!(ext.as_str(), "sub" | "rar" | "ifo" | "style") {
            lookup.entry(name.to_lowercase()).or_insert((id, bytes));
        }
        if let Some(kind) = media_kind(&ext) {
            entries.push(Entry {
                id,
                name,
                bytes,
                kind,
            });
        }
    }

    let mut companions = Companions::new();
    let mut hidden = HashSet::new();
    for entry in &mut entries {
        if entry.kind != EntryKind::Subtitle {
            continue;
        }
        let key = entry.name.to_lowercase();
        let Some((stem, ext)) = key.rsplit_once('.') else {
            continue;
        };
        let mut add = |file, bytes| {
            companions.entry(entry.id).or_default().push(file);
            entry.bytes = entry.bytes.saturating_add(bytes);
        };
        if ext == "idx" {
            // CVobSubFile prefers raw packets. Pre-v6 indexes also need the
            // palette in their IFO. Leave version parsing to the native reader.
            if let Some(&(id, bytes)) = lookup.get(&format!("{stem}.sub")) {
                add(Companion::Packets(id), bytes);
                hidden.insert(id);
            } else if let Some(&(id, bytes)) = lookup.get(&format!("{stem}.rar")) {
                add(Companion::Archive(id), bytes);
            } else {
                hidden.insert(entry.id);
                continue;
            }
            if let Some(&(id, bytes)) = lookup.get(&format!("{stem}.ifo")) {
                add(Companion::Palette(id), bytes);
            }
        } else if !matches!(ext, "sup" | "mks")
            && let Some(&(id, bytes)) = lookup.get(&format!("{key}.style"))
        {
            add(Companion::Style(id), bytes);
        }
    }
    entries.retain(|entry| !hidden.contains(&entry.id));
    companions.retain(|id, _| !hidden.contains(id));
    (entries, companions)
}

#[cfg(test)]
mod tests {
    use super::{Companion::*, *};

    #[test]
    fn pair_by_directory_and_full_name_and_prefer_uncompressed_packets() {
        let (entries, companions) = index([
            (0, "one/English.IDX".into(), 5),
            (1, "one/english.SUB".into(), 7),
            (2, "two/english.sub".into(), 11),
            (3, "two/missing.idx".into(), 13),
            (4, "two/english.srt".into(), 17),
            (5, "one/english.ifo".into(), 19),
            (6, "one/english.rar".into(), 23),
            (7, "two/English.sub.STYLE".into(), 29),
            (8, "two/english.style".into(), 31),
            (9, "one/english.srt.style".into(), 37),
            (10, "two/english.srt.style".into(), 0),
            (11, "one/English.sub.style".into(), 41),
        ]);
        assert_eq!(companions.len(), 2);
        assert_eq!(companions[&0], [Packets(1), Palette(5)]);
        assert_eq!(companions[&2], [Style(7)]);
        assert_eq!(
            entries
                .iter()
                .map(|e| (e.name.as_str(), e.bytes))
                .collect::<Vec<_>>(),
            [
                ("one/English.IDX", 31),
                ("two/english.sub", 40),
                ("two/english.srt", 17)
            ]
        );
    }

    #[test]
    fn packed_packets_and_text_styles_do_not_become_playable_files() {
        let (entries, companions) = index([
            (0, "A/Épisode.1.idx".into(), 2),
            (1, "A/épisode.1.RAR".into(), 3),
            (2, "A/épisode.1.srt".into(), 5),
            (3, "A\\épisode.1.SRT.style".into(), 7),
            (4, "A/épisode.1.mkv".into(), 11),
            (5, "A/épisode.1.mkv.style".into(), 13),
            (6, "A/épisode.1.sub".into(), 0),
            (7, "A/other.rar".into(), 17),
            (8, "A/orphan.ifo".into(), 19),
        ]);
        assert_eq!(companions.len(), 2);
        assert_eq!(companions[&0], [Archive(1)]);
        assert_eq!(companions[&2], [Style(3)]);
        assert_eq!(entries.iter().map(|e| e.id).collect::<Vec<_>>(), [0, 2, 4]);
        assert_eq!(entries[2].bytes, 11);
    }
}
