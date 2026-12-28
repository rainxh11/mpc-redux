//! During rqbit's startup scan, answer local probes from independently
//! verified pieces. A file can be preallocated, sparse or only partly valid.
//! Never infer availability from its length, or reopen data after checking it.
use axum::body::Bytes;
use futures_util::{Stream, StreamExt};
use librqbit::{ManagedTorrent, ManagedTorrentState, TorrentMetadata};
use sha1w::{ISha1, Sha1};
use std::{
    collections::VecDeque,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
    sync::Arc,
};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

pub(super) fn checking(torrent: &ManagedTorrent) -> bool {
    torrent.with_state(|state| matches!(state, ManagedTorrentState::Initializing(_)))
}

#[derive(Clone)]
pub(super) struct TorrentReader {
    torrent: Arc<ManagedTorrent>,
    // Share the header and most recent seek across MPC-BE's small HTTP
    // requests. Serialize cache misses to bound memory and disk contention.
    pieces: Arc<tokio::sync::Mutex<VecDeque<(u32, Bytes)>>>,
}

impl TorrentReader {
    pub fn new(torrent: Arc<ManagedTorrent>) -> Self {
        Self {
            torrent,
            pieces: Default::default(),
        }
    }

    pub fn range(
        &self,
        id: usize,
        start: u64,
        count: u64,
    ) -> impl Stream<Item = io::Result<Bytes>> + Send + 'static {
        let reader = self.clone();
        async_stream::try_stream! {
            let mut pos = start;
            let end = start + count;
            while pos < end && checking(&reader.torrent) {
                let Some(chunk) = reader.cached(id, pos, end-pos).await else { break };
                pos += chunk.len() as u64;
                yield chunk;
            }
            if pos < end {
                // A missing or corrupt piece must go through rqbit, which
                // waits for initialization and fetches it from peers if needed.
                let mut file = reader.torrent.clone().stream(id).await.map_err(io::Error::other)?;
                file.seek(SeekFrom::Start(pos)).await?;
                let mut stream = ReaderStream::new(file.take(end-pos));
                while let Some(chunk) = stream.next().await {
                    yield chunk?;
                }
            }
        }
    }

    async fn cached(&self, id: usize, pos: u64, remaining: u64) -> Option<Bytes> {
        let (index, within) = self
            .torrent
            .with_metadata(|m| {
                let file = m.file_infos.get(id)?;
                if pos >= file.len {
                    return None;
                }
                let absolute = file.offset_in_torrent + pos;
                let size = u64::from(m.lengths().default_piece_length());
                Some((
                    u32::try_from(absolute / size).ok()?,
                    (absolute % size) as usize,
                ))
            })
            .ok()??;
        let mut pieces = self.pieces.lock().await;
        let data = if let Some((_, data)) = pieces.iter().find(|(i, _)| *i == index) {
            data.clone()
        } else {
            let torrent = self.torrent.clone();
            let data = tokio::task::spawn_blocking(move || {
                torrent
                    .with_metadata(|m| read_piece(torrent.output_folder(), m, index))
                    .ok()
                    .flatten()
            })
            .await
            .ok()??;
            if pieces.len() == 2 {
                pieces.pop_front();
            }
            pieces.push_back((index, data.clone()));
            data
        };
        let n = remaining.min((data.len() - within) as u64) as usize;
        Some(data.slice(within..within + n))
    }
}

fn read_piece(root: &Path, m: &TorrentMetadata, index: u32) -> Option<Bytes> {
    let size = u64::from(m.lengths().default_piece_length());
    let start = size * u64::from(index);
    let end = (start + size).min(m.lengths().total_length());
    // Fall back to rqbit for unusual, very large pieces.
    if start >= end || end - start > 16 * 1024 * 1024 {
        return None;
    }
    let mut data = vec![0; (end - start) as usize];
    // A boundary piece may span several files, including virtual padding.
    let first = m
        .file_infos
        .partition_point(|f| f.offset_in_torrent + f.len <= start);
    for file in &m.file_infos[first..] {
        let offset = file.offset_in_torrent;
        if offset >= end {
            break;
        }
        if file.attrs.padding || file.len == 0 {
            continue;
        }
        let a = start.max(offset);
        let b = end.min(offset + file.len);
        let mut src = std::fs::File::open(root.join(&file.relative_filename)).ok()?;
        src.seek(SeekFrom::Start(a - offset)).ok()?;
        src.read_exact(&mut data[(a - start) as usize..(b - start) as usize])
            .ok()?;
    }
    let mut hash = Sha1::new();
    hash.update(&data);
    m.info
        .info()
        .compare_hash(index, hash.finish())?
        .then(|| Bytes::from(data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use librqbit::{
        AddTorrent, AddTorrentOptions, CreateTorrentOptions, Session, SessionOptions,
        create_torrent, spawn_utils::BlockingSpawner,
    };

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn verifies_shared_pieces_and_never_trusts_file_size() -> anyhow::Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("movie");
        std::fs::create_dir(&root)?;
        for (name, value) in [("a.mkv", 23), ("b.mkv", 42)] {
            std::fs::write(root.join(name), vec![value; 20_000])?;
        }
        let meta = create_torrent(
            &root,
            CreateTorrentOptions {
                piece_length: Some(16384),
                ..Default::default()
            },
            &BlockingSpawner::new(2),
        )
        .await?
        .as_bytes()?;
        let session = Session::new_with_opts(
            temp.path().to_owned(),
            SessionOptions {
                dht: None,
                disable_trackers: true,
                disable_local_service_discovery: true,
                listen: None,
                ..Default::default()
            },
        )
        .await?;
        let torrent = session
            .add_torrent(
                AddTorrent::from_bytes(meta),
                Some(AddTorrentOptions {
                    overwrite: true,
                    ..Default::default()
                }),
            )
            .await?
            .into_handle()
            .unwrap();
        torrent.wait_until_initialized().await?;
        let scratch = tempfile::tempdir()?;
        let (first, second) = torrent.with_metadata(|m| {
            (
                m.file_infos[0].relative_filename.clone(),
                m.file_infos[1].relative_filename.clone(),
            )
        })?;
        let a = scratch.path().join(&first);
        let b = scratch.path().join(&second);
        std::fs::copy(root.join(&first), &a)?;
        let piece = |i| {
            torrent
                .with_metadata(|m| read_piece(scratch.path(), m, i))
                .unwrap()
        };
        assert_eq!(piece(0).unwrap().len(), 16384);
        assert!(piece(1).is_none(), "missing neighboring file");
        std::fs::write(&b, vec![0; 20_000])?;
        assert!(piece(1).is_none(), "preallocated neighboring file");
        std::fs::copy(root.join(&second), &b)?;
        let verified = piece(1).unwrap();
        assert_eq!(verified.len(), 16384);
        assert_eq!(piece(2).unwrap().len(), 40000 - 2 * 16384);
        let reader = TorrentReader::new(torrent.clone());
        assert_eq!(
            reader.cached(1, 0, 300).await.unwrap(),
            verified.slice(3616..3916)
        );
        let mut changed = std::fs::read(&a)?;
        changed[19_999] ^= 1;
        std::fs::write(a, changed)?;
        assert!(
            piece(1).is_none(),
            "single byte corruption in the other file"
        );
        assert!(piece(2).is_some());
        session.stop().await;
        Ok(())
    }
}
