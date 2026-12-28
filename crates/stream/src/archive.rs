use super::{
    Entry, EntryKind, Event, Events, HttpSource, Request, Span, archive_buffer::ArchiveBuffer,
    archive_reader, media_kind, start_source,
};
use std::{path::PathBuf, sync::Arc, time::Duration};
use tokio::{sync::mpsc::UnboundedReceiver, task::JoinHandle};

struct Selection {
    id: usize,
    bytes: u64,
    capacity: usize,
    buffer: Arc<ArchiveBuffer>,
    server: JoinHandle<()>,
    pending_url: Option<String>,
    last: Option<(Span, usize)>,
    events: Events,
}

impl Drop for Selection {
    fn drop(&mut self) {
        self.server.abort();
        self.buffer.cancel();
    }
}

// The uncompressed member length includes every muxed track. Once the graph
// reports duration, this is the aggregate mean bitrate converted to bytes.
fn target(bytes: u64, ms: u64, seconds: usize, cap: usize) -> usize {
    let limit = bytes.min(cap as u64);
    if ms == 0 {
        return limit.min(4 * 1024 * 1024) as usize;
    }
    ((bytes as u128 * seconds as u128 * 1000).div_ceil(ms as u128))
        .min(limit as u128)
        .max(1) as usize
}

pub(super) async fn run(
    path: PathBuf,
    seconds: usize,
    cap_mib: usize,
    mut rx: UnboundedReceiver<(Request, u64)>,
    events: &Events,
) -> anyhow::Result<()> {
    anyhow::ensure!(
        (1..=3600).contains(&seconds) && (1..=4096).contains(&cap_mib),
        "Invalid archive buffer settings"
    );
    let cap = cap_mib * 1024 * 1024;
    let members = archive_reader::scan(path.clone()).await?;
    let entries: Vec<Entry> = members
        .into_iter()
        .filter_map(|member| {
            let ext = member.name.rsplit_once('.')?.1.to_ascii_lowercase();
            if member.bytes == 0 || media_kind(&ext)? != EntryKind::Video {
                return None;
            }
            Some(Entry {
                id: member.id,
                name: member.name,
                bytes: member.bytes,
                kind: EntryKind::Video,
            })
        })
        .collect();
    anyhow::ensure!(
        !entries.is_empty(),
        "No supported video files in this archive."
    );
    events.send(Event::Opened {
        entries: entries.clone(),
    });
    let mut selected: Option<Selection> = None;
    let mut clock = tokio::time::interval(Duration::from_millis(150));
    clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        let request = tokio::select! {
            request = rx.recv() => request,
            _ = async {
                let s = selected.as_ref().unwrap();
                if s.pending_url.is_some() {
                    s.buffer.wait_for_header().await;
                } else {
                    clock.tick().await;
                }
            }, if selected.is_some() => {
                if let Some(s) = &mut selected {
                    if let Some(message) = s.buffer.failure() {
                        s.events.selection_error(format!("Could not read the video from the archive. {message}"));
                        // A failed member must not close the chooser's command channel.
                        selected = None;
                        continue;
                    }
                    if let Some(url) = s.pending_url.take() {
                        s.events.send(Event::PlaybackReady { id: s.id, url, bytes: s.bytes });
                    }
                    let span = s.buffer.span();
                    let state = (span.clone(), s.capacity);
                    if s.last.as_ref() != Some(&state) {
                        s.events.send(Event::Buffered { id: s.id, span, capacity: s.capacity });
                        s.last = Some(state);
                    }
                }
                continue;
            }
        };
        match request {
            None => break,
            Some((Request::ReleaseArchiveVideo, _)) => selected = None,
            Some((Request::SelectVideo { id }, revision)) => {
                let mut selection_events = events.clone();
                selection_events.playback_revision = revision;
                let Some(bytes) = entries.iter().find(|e| e.id == id).map(|e| e.bytes) else {
                    selection_events.selection_error("Video not found in archive");
                    continue;
                };
                drop(selected.take());
                let capacity = target(bytes, 0, seconds, cap);
                let buffer = match ArchiveBuffer::new(path.clone(), id, bytes, capacity, cap) {
                    Ok(buffer) => Arc::new(buffer),
                    Err(e) => {
                        selection_events.selection_error(e);
                        continue;
                    }
                };
                let (url, server) =
                    match start_source(HttpSource::Archive(buffer.clone()), id, bytes).await {
                        Ok(server) => server,
                        Err(e) => {
                            buffer.cancel();
                            selection_events.selection_error(e);
                            continue;
                        }
                    };
                selected = Some(Selection {
                    pending_url: Some(url),
                    id,
                    bytes,
                    capacity,
                    buffer,
                    server,
                    last: None,
                    events: selection_events,
                });
            }
            Some((Request::ArchiveDuration { id, ms }, revision)) => {
                if let Some(s) = selected.as_mut().filter(|s| {
                    s.id == id
                        && s.events.playback_revision == revision
                        && s.pending_url.is_none()
                        && ms > 0
                }) {
                    let size = target(s.bytes, ms, seconds, cap);
                    if size != s.capacity {
                        s.buffer.resize(size);
                        s.capacity = size;
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    async fn next_event(service: &super::super::StreamService) -> anyhow::Result<Event> {
        Ok(tokio::time::timeout(Duration::from_secs(4), async {
            loop {
                if let Some(event) = service.poll() {
                    break event;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await?)
    }

    async fn recover_after_crc_failure(bad_size: usize) -> anyhow::Result<()> {
        use std::io::Write;
        use zip::write::SimpleFileOptions;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("partial.zip");
        let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        out.start_file("bad.mkv", options)?;
        out.write_all(&vec![42; bad_size])?;
        out.start_file("good.mkv", options)?;
        out.write_all(b"surviving member")?;
        let mut contents = out.finish()?.into_inner();
        let offset = zip::ZipArchive::new(std::io::Cursor::new(&contents))?
            .by_index_raw(0)?
            .data_start();
        contents[offset as usize] ^= 1;
        std::fs::write(&path, contents)?;

        let service = super::super::StreamService::new();
        service.send(Request::Archive {
            path,
            seconds: 60,
            cap_mib: 1,
        });
        let Event::Opened { entries } = next_event(&service).await? else {
            anyhow::bail!("expected two archive members");
        };
        assert_eq!(entries.len(), 2);
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()?;
        service.send(Request::SelectVideo { id: entries[0].id });
        let mut started = false;
        loop {
            match next_event(&service).await? {
                Event::PlaybackReady { url, .. } => {
                    started = true;
                    // Consume beyond the RAM limit so verification reaches EOF.
                    if let Ok(response) = client.get(url).send().await {
                        let _ = response.bytes().await;
                    }
                }
                Event::Error { message } => {
                    assert!(message.contains("archive"), "{message}");
                    break;
                }
                _ => {}
            }
        }
        service.send(Request::SelectVideo { id: entries[1].id });
        let Event::PlaybackReady { url, id, .. } = next_event(&service).await? else {
            anyhow::bail!("could not select the intact member after a CRC failure");
        };
        assert_eq!(id, entries[1].id);
        assert_eq!(
            client.get(url).send().await?.bytes().await?.as_ref(),
            b"surviving member"
        );
        assert_eq!(started, bad_size > 1024 * 1024);
        Ok(())
    }

    #[tokio::test]
    async fn recover_after_corrupt_header() -> anyhow::Result<()> {
        recover_after_crc_failure(8192).await
    }

    #[tokio::test]
    async fn recover_after_corrupt_stream() -> anyhow::Result<()> {
        recover_after_crc_failure(2 * 1024 * 1024).await
    }

    #[test]
    fn bitrate_window_includes_all_tracks_and_respects_both_limits() {
        let mib = 1024 * 1024;
        assert_eq!(
            target(1000 * mib, 1_000_000, 60, 512 * mib as usize),
            60 * mib as usize
        );
        assert_eq!(
            target(1000 * mib, 100_000, 60, 512 * mib as usize),
            512 * mib as usize
        );
        assert_eq!(target(1000 * mib, 0, 60, mib as usize), mib as usize);
        assert_eq!(target(32768, 3000, 60, 100000), 32768);
        assert_eq!(target(u64::MAX, 1, 3600, 100000), 100000);
    }
    #[tokio::test]
    async fn archive_ranges_and_buffer_events_follow_the_active_file() -> anyhow::Result<()> {
        use super::super::StreamService;
        use std::io::Write;
        use zip::write::SimpleFileOptions;
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("movie.zip");
        let data: Vec<u8> = (0..3 * 1024 * 1024).map(|i| (i % 251) as u8).collect();
        let mut out = zip::ZipWriter::new(std::fs::File::create(&path)?);
        for name in ["first/movie.mkv", "notes.txt", "last/movie.mkv"] {
            out.start_file(
                name,
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated),
            )?;
            out.write_all(&data)?;
        }
        drop(out.finish()?);
        let service = StreamService::new();
        service.send(Request::Archive {
            path,
            seconds: 1,
            cap_mib: 1,
        });
        async fn next(service: &StreamService) -> Event {
            tokio::time::timeout(Duration::from_secs(10), async {
                loop {
                    if let Some(e) = service.poll() {
                        if let Event::Error { message } = &e {
                            panic!("{message}")
                        }
                        return e;
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .unwrap()
        }
        let Event::Opened { entries } = next(&service).await else {
            panic!()
        };
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1].name, "last/movie.mkv");
        let id = entries[1].id;
        service.send(Request::SelectVideo { id });
        let Event::PlaybackReady { url, .. } = next(&service).await else {
            panic!()
        };
        service.send(Request::SelectVideo { id });
        let new_url = loop {
            if let Event::PlaybackReady {
                id: ready_id, url, ..
            } = next(&service).await
            {
                assert_eq!(ready_id, id);
                break url;
            }
        };
        assert_ne!(url, new_url);
        // A graph can reject an otherwise valid member. Its old URL must
        // retire even if the user leaves the archive chooser open.
        service.send(Request::ReleaseArchiveVideo);
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(2))
            .build()?;
        tokio::time::timeout(Duration::from_secs(4), async {
            while client
                .get(&new_url)
                .header("Range", "bytes=0-15")
                .send()
                .await
                .is_ok()
            {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await?;
        assert!(service.poll().is_none());
        service.send(Request::SelectVideo { id });
        let Event::PlaybackReady { url, .. } = next(&service).await else {
            anyhow::bail!("Expected playback after graph rejection");
        };
        service.send(Request::ArchiveDuration { id, ms: 12000 });
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(10))
            .build()?;
        for start in [0, 2_700_000, 12345] {
            let end = start + 131071;
            let resp = client
                .get(&url)
                .header("Range", format!("bytes={start}-{end}"))
                .send()
                .await?;
            assert_eq!(resp.status(), 206);
            assert_eq!(resp.bytes().await?.as_ref(), &data[start..=end]);
            loop {
                if let Event::Buffered { span, capacity, .. } = next(&service).await {
                    assert!(span.end - span.start <= capacity as u64 && capacity <= 1024 * 1024);
                    if capacity == 262144 && (span.start..span.end).contains(&(end as u64)) {
                        break;
                    }
                }
            }
        }
        service.send(Request::Cancel);
        assert!(matches!(next(&service).await, Event::Cancelled));
        assert_eq!(std::fs::read_dir(dir.path())?.count(), 1);
        Ok(())
    }
    // Opt in with MPC_TEST_RAR pointing at the first volume of a stored RAR4 set.
    // The reference pass retains only the requested slices, never the whole movie.
    #[tokio::test]
    async fn supplied_split_rar_loopback_ranges() -> anyhow::Result<()> {
        use super::super::StreamService;
        use std::io::Read;
        let Some(path) = std::env::var_os("MPC_TEST_RAR") else {
            eprintln!("MPC_TEST_RAR not set; skipping split RAR test");
            return Ok(());
        };
        let path = PathBuf::from(path);
        let mut file = std::fs::File::open(&path)?;
        let mut sig = [0; 7];
        file.read_exact(&mut sig)?;
        anyhow::ensure!(&sig == b"Rar!\x1a\x07\x00", "test requires RAR4");
        // The first split member must be stored, so packed size is also its
        // precise uncompressed offset at the first volume boundary.
        let boundary = loop {
            let mut header = [0u8; 7];
            file.read_exact(&mut header)?;
            let flags = u16::from_le_bytes([header[3], header[4]]);
            let len = u16::from_le_bytes([header[5], header[6]]) as usize;
            anyhow::ensure!(len >= 7 && len <= 65535, "invalid RAR header");
            let mut rest = vec![0; len - 7];
            file.read_exact(&mut rest)?;
            if header[2] == 0x74 {
                anyhow::ensure!(
                    rest.len() >= 25 && flags & 2 != 0 && rest[18] == 0x30,
                    "test requires the first member to be stored and split"
                );
                let low = u32::from_le_bytes(rest[0..4].try_into()?) as u64;
                let high = if flags & 0x100 != 0 {
                    anyhow::ensure!(rest.len() >= 29, "short large-file header");
                    u32::from_le_bytes(rest[25..29].try_into()?) as u64
                } else {
                    0
                };
                break low | (high << 32);
            }
            anyhow::ensure!(
                flags & 0x8000 == 0,
                "unexpected RAR data before first member"
            );
        };
        let members = archive_reader::list(&path)?;
        let member = members
            .iter()
            .find(|m| {
                m.name
                    .rsplit_once('.')
                    .and_then(|(_, ext)| media_kind(&ext.to_ascii_lowercase()))
                    == Some(EntryKind::Video)
            })
            .ok_or_else(|| anyhow::anyhow!("no video member"))?;
        anyhow::ensure!(
            member.id == 0 && boundary > 131072 && member.bytes > boundary + 131072,
            "unexpected member layout"
        );
        let id = member.id;
        let bytes = member.bytes;
        let size = 131072u64;
        let starts = [0, boundary - size / 2, bytes - size, 8 * 1024 * 1024];
        anyhow::ensure!(
            starts.iter().all(|s| *s + size <= bytes),
            "member too small"
        );
        let mut expected = vec![Vec::new(); starts.len()];
        let mut offset = 0u64;
        archive_reader::decompress(&path, id, |data| {
            let end = offset + data.len() as u64;
            for (i, start) in starts.iter().copied().enumerate() {
                let a = offset.max(start);
                let b = end.min(start + size);
                if a < b {
                    expected[i]
                        .extend_from_slice(&data[(a - offset) as usize..(b - offset) as usize]);
                }
            }
            offset = end;
            true
        })?;
        assert_eq!(offset, bytes);
        assert!(expected.iter().all(|data| data.len() == size as usize));
        eprintln!(
            "reference member={:?}, bytes={bytes}, first volume boundary={boundary}",
            member.name
        );
        let service = StreamService::new();
        service.send(Request::Archive {
            path,
            seconds: 1,
            cap_mib: 1,
        });
        async fn next(service: &StreamService) -> anyhow::Result<Event> {
            tokio::time::timeout(Duration::from_secs(120), async {
                loop {
                    if let Some(event) = service.poll() {
                        if let Event::Error { message } = &event {
                            anyhow::bail!("{message}");
                        }
                        return Ok(event);
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await?
        }
        let Event::Opened { entries } = next(&service).await? else {
            anyhow::bail!("expected Opened")
        };
        assert!(entries.iter().any(|entry| entry.id == id));
        service.send(Request::SelectVideo { id });
        let url = loop {
            if let Event::PlaybackReady {
                id: ready,
                url,
                bytes: ready_bytes,
            } = next(&service).await?
            {
                assert_eq!((ready, ready_bytes), (id, bytes));
                break url;
            }
        };
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(120))
            .build()?;
        for (i, start) in starts.into_iter().enumerate() {
            let end = start + size - 1;
            let response = client
                .get(&url)
                .header("Range", format!("bytes={start}-{end}"))
                .send()
                .await?;
            assert_eq!(response.status(), 206);
            assert_eq!(response.bytes().await?.as_ref(), expected[i]);
            loop {
                if let Event::Buffered { span, capacity, .. } = next(&service).await? {
                    eprintln!(
                        "request={start}-{end}, RAM={}..{}, capacity={capacity}, cap={}",
                        span.start,
                        span.end,
                        1024 * 1024
                    );
                    assert!(span.end - span.start <= capacity as u64 && capacity <= 1024 * 1024);
                    if span.start <= start && span.end > end {
                        break;
                    }
                }
            }
        }
        service.send(Request::Cancel);
        assert!(matches!(next(&service).await?, Event::Cancelled));
        Ok(())
    }
}
