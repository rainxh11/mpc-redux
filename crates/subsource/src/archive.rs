use std::io::{Cursor, Read};
use zip::{CompressionMethod, ZipArchive};

use crate::Error;

pub(crate) const ZIP_LIMIT: usize = 16 * 1024 * 1024;
const FILE_LIMIT: u64 = 8 * 1024 * 1024;
const ENTRY_LIMIT: usize = 1024;

/// A selectable member. The name is untrusted display text, never an output path.
#[derive(Debug)]
pub struct Member {
    pub name: String,
    pub size: u64,
    index: usize,
}

/// One downloaded package. Only the chosen member is inflated.
pub struct Archive {
    zip: ZipArchive<Cursor<Vec<u8>>>,
    members: Vec<Member>,
}

impl Archive {
    /// Inspect an existing or cached SubSource ZIP, without writing any files.
    pub fn open(bytes: Vec<u8>) -> Result<Self, Error> {
        if bytes.len() > ZIP_LIMIT {
            return Err(Error::Limit("ZIP bytes"));
        }
        let zip = ZipArchive::new(Cursor::new(bytes))?;
        if zip.len() > ENTRY_LIMIT {
            return Err(Error::Limit("ZIP entries"));
        }
        let mut members = Vec::new();
        for index in 0..zip.len() {
            let file = zip.by_index_data(index)?;
            if !file.is_file()
                || file.encrypted()
                || !(1..=FILE_LIMIT).contains(&file.size())
                || !matches!(
                    file.compression(),
                    CompressionMethod::Stored | CompressionMethod::Deflated
                )
            {
                continue;
            }
            let Ok(name) = file.name() else { continue };
            let name = name.replace('\\', "/");
            if is_subtitle(&name) {
                members.push(Member {
                    name,
                    size: file.size(),
                    index,
                });
            }
        }
        if members.is_empty() {
            return Err(Error::NoSubtitles);
        }
        Ok(Self { zip, members })
    }

    pub fn members(&self) -> &[Member] {
        &self.members
    }

    /// Read a zero-based position from `members()`, preserving encoding and BOM.
    pub fn read(&mut self, position: usize) -> Result<Vec<u8>, Error> {
        let member = self.members.get(position).ok_or(Error::InvalidSelection)?;
        let file = self.zip.by_index(member.index)?;
        let mut bytes = Vec::new();
        file.take(member.size + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 != member.size {
            return Err(Error::SizeMismatch);
        }
        Ok(bytes)
    }
}

fn is_subtitle(name: &str) -> bool {
    if name.contains(':')
        || name.chars().any(char::is_control)
        || name
            .split('/')
            .any(|part| part.is_empty() || part.starts_with('.') || part == "__MACOSX")
    {
        return false;
    }
    let Some((_, ext)) = name.rsplit_once('.') else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "srt" | "ass" | "ssa" | "vtt" | "sub" | "smi" | "sami" | "mpl" | "ttml"
    )
}
