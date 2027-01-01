//! Immutable ownership for a complete Blood packet index. Each native pointer
//! is constructed here, after checking its range against an owned allocation.
//! Never retain a pointer into a resizable vector of packet records.
use crate::splitter_api::{Index, LIMIT};
use std::{fs::{File,OpenOptions}, io::Read, path::Path, os::windows::fs::OpenOptionsExt};
use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

pub(super) enum Backing {
    Owned(Vec<u8>),
    // Drop the view before releasing the handle that denies writers.
    Mapped { view: memmap2::Mmap, _file: File },
}

impl std::ops::Deref for Backing {
    type Target = [u8];
    fn deref(&self)->&[u8] {
        match self {
            Self::Owned(data) => data,
            Self::Mapped { view, .. } => view,
        }
    }
}
impl From<Vec<u8>> for Backing {
    fn from(data:Vec<u8>)->Self { Self::Owned(data) }
}

unsafe extern "C" {
    fn redux_splitter_kind(format: *const u8, len: usize, size: u64) -> i32;
    fn redux_direct_local_storage(kind:i32, size:u64) -> i32;
    fn redux_direct_local_window(size:u64, offset:u64, length:u64) -> i32;
    fn redux_direct_packet_span(size:u64, offset:u64, length:u64) -> i32;
}

fn parse(kind: i32, data: &[u8]) -> Option<Index> {
    match kind {
        1 => crate::demux_mp4::parse(data).or_else(|| crate::demux_fmp4::parse(data)),
        2 => crate::demux_mkv::parse(data),
        3 => crate::demux_ts::parse(data),
        4 => crate::demux_avi::parse(data),
        5 => crate::demux_ogg::parse(data),
        6 => crate::demux_flv::parse(data),
        7 => crate::demux_pcm::parse(data),
        8 => crate::demux_mpa::parse(data),
        9 => crate::demux_lossless::parse(data),
        10 => crate::demux_ps::parse(data),
        11 => crate::demux_rawvideo::parse(data),
        12 => crate::demux_surround::parse(data),
        13 => crate::demux_rm::parse(data),
        14 => crate::demux_legacy::parse(data),
        15 => crate::demux_ape::parse(data),
        16 => crate::demux_dsd::parse(data),
        17 => crate::demux_asf::parse(data),
        _ => None,
    }
}

pub struct Storage {
    pub format: &'static str,
    rows: Box<[[i64; 10]]>,
    _source: Option<Backing>,
    _reconstructed: Vec<Box<[u8]>>,
}

impl Storage {
    pub fn load(path: &str, format: &str, interrupted: impl Fn() -> bool) -> Option<Self> {
        let (kind,data) = Self::read_local(path, &interrupted, |_,len| unsafe {
            redux_splitter_kind(format.as_ptr(),format.len(),len)
        })?;
        let index = parse(kind, &data)?;
        if interrupted() { return None; }
        Self::from_index(index, data)
    }

    /// Map only the specified part of a local, regular file. Keep the handle
    /// open without write/delete sharing until the borrowed view is gone.
    pub(super) fn map_range(path: &str, offset: u64, length: u64) -> Option<Backing> {
        let path = std::path::absolute(path).ok()?;
        if length == 0 || !crate::sidecar::valid_local(&path) { return None; }
        let file = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(path).ok()?;
        let meta = file.metadata().ok()?;
        if !meta.is_file() || unsafe { redux_direct_local_window(meta.len(), offset, length) } != 1 { return None; }
        // SAFETY: same sharing and lifetime guarantees as read_local below.
        let view = unsafe {
            memmap2::MmapOptions::new().offset(offset).len(usize::try_from(length).ok()?).map(&file)
        }.ok()?;
        Some(Backing::Mapped { view, _file: file })
    }

    pub(super) fn read_local(path: &str, interrupted: impl Fn() -> bool,
            sniff: impl FnOnce(&[u8],u64)->i32) -> Option<(i32,Backing)> {
        let path = std::path::absolute(Path::new(path)).ok()?;
        if !crate::sidecar::valid_local(&path) || interrupted() { return None; }
        let mut file = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ)
            .open(&path).ok()?;
        let meta = file.metadata().ok()?;
        if !meta.is_file() || meta.len()==0 { return None; }
        let len = usize::try_from(meta.len()).ok()?;
        let mut data = vec![0;len.min(512)];
        file.read_exact(&mut data).ok()?;
        let kind = sniff(&data,meta.len());
        match unsafe { redux_direct_local_storage(kind,meta.len()) } {
            1 => {},
            2 if !interrupted() => {
                // SAFETY: The input is a regular local file opened without
                // write or delete sharing. Keep that handle until after unmap.
                let view = unsafe { memmap2::MmapOptions::new().len(len).map(&file) }.ok()?;
                if interrupted() { return None; }
                return Some((kind, Backing::Mapped { view, _file: file }));
            }
            _ => return None
        }
        data.try_reserve_exact(len-data.len()).ok()?;
        while data.len() < len {
            if interrupted() { return None; }
            let start = data.len();
            data.resize(len.min(start + 1024 * 1024), 0);
            file.read_exact(&mut data[start..]).ok()?;
        }
        let after = file.metadata().ok()?;
        if after.len() != meta.len() || after.modified().ok() != meta.modified().ok() || interrupted() { return None; }
        Some((kind,Backing::Owned(data)))
    }

    pub(super) fn from_index(index: Index, data: impl Into<Backing>) -> Option<Self> {
        let data = data.into();
        if index.packets.is_empty() || index.packets.len() > LIMIT { return None; }
        let mut rows = Vec::new();
        rows.try_reserve_exact(index.packets.len()).ok()?;
        let mut reconstructed = Vec::new();
        let mut uses_source = false;
        let mut owned_bytes = 0usize;
        if index.cue_packets.len() > index.packets.len() || index.cue_packets.windows(2).any(|w| w[0] >= w[1]) { return None; }
        let mut cues = index.cue_packets.into_iter().peekable();
        for (ordinal, packet) in index.packets.into_iter().enumerate() {
            let cue = cues.peek() == Some(&ordinal);
            if cue { cues.next(); if !packet.key || packet.restart_audio { return None; } }
            if !(1..=64 * 1024 * 1024).contains(&packet.size) {
                return None;
            }
            let (address, offset) = if let Some(bytes) = packet.payload {
                owned_bytes = owned_bytes.checked_add(packet.size)?;
                if owned_bytes > 512 * 1024 * 1024 || bytes.len() != packet.size { return None; }
                let address = bytes.as_ptr() as i64;
                reconstructed.push(bytes);
                (address, -1)
            } else {
                uses_source = true;
                if unsafe { redux_direct_packet_span(data.len() as u64, packet.offset as u64, packet.size as u64) } != 1 { return None; }
                let bytes = data.get(packet.offset..packet.offset.checked_add(packet.size)?)?;
                (bytes.as_ptr() as i64, i64::try_from(packet.offset).ok()?)
            };
            rows.push([i64::from(packet.stream), address, packet.size as i64,
                packet.pts, packet.dts, packet.duration, i64::from(packet.key) | (i64::from(packet.restart_audio) << 1) | (i64::from(cue) << 2),
                i64::from(packet.skip), i64::from(packet.discard), offset]);
        }
        if cues.peek().is_some() { return None; }
        Some(Self { format: index.format, rows: rows.into_boxed_slice(),
                    _source: uses_source.then_some(data),
                    _reconstructed: reconstructed })
    }

    pub fn table(&self) -> (u64,u64) { (self.rows.as_ptr() as u64, self.rows.len() as u64) }

    /// The amplitudes sent to an encoded endpoint must come from the same
    /// checked input packets as the decoded PCM used for fallback. Only
    /// expose the bytes while their immutable storage is still borrowed.
    pub fn audio_packet(&self, row:usize)->Option<&[u8]> {
        let entry=self.rows.get(row)?;
        // SAFETY: from_index checks the complete range of every row before
        // storing its address. Mappings and boxed data outlive this slice.
        Some(unsafe{ std::slice::from_raw_parts(entry[1] as *const u8,entry[2] as usize) })
    }
    pub fn audio_rows(&self,stream:i32)->impl Iterator<Item=(usize,i64,bool)>+'_ {
        self.rows.iter().enumerate().filter(move |(_,row)|row[0]==i64::from(stream))
            .map(|(index,row)|(index,row[3],row[7]==0 && row[8]==0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_in_bounds_owned_buffers_can_reach_the_codec() {
        let mut index = Index::new("bad");
        index.push(0, 12, 4, 0, 0, 0, true).unwrap();
        assert!(Storage::from_index(index, vec![0; 15]).is_none());
        let mut index = Index::new("bad");
        index.owned(0,vec![0; 4],0,0,0,true).unwrap();
        index.packets[0].size = 5;
        assert!(Storage::from_index(index, Vec::new()).is_none());
    }
    #[test]
    fn verified_cues_are_encoded_only_for_key_packets() {
        let mut index = Index::new("matroska");
        index.push(0, 0, 2, 0, 0, 1, true).unwrap();
        index.push(0, 2, 2, 1, 1, 1, true).unwrap();
        index.cue_packets.push(1);
        let storage = Storage::from_index(index, vec![0; 4]).unwrap();
        assert_eq!(storage.rows[0][6], 1);
        assert_eq!(storage.rows[1][6], 5);
        let mut bad = Index::new("matroska");
        bad.push(0, 0, 2, 0, 0, 1, false).unwrap();
        bad.cue_packets.push(0);
        assert!(Storage::from_index(bad, vec![0; 2]).is_none());
    }
}

#[cfg(test)]
#[path = "reader_local_tests.rs"]
mod reader_local_tests;
