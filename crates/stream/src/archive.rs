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
    let input = path.clone();
    let members = tokio::task::spawn_blocking(move || archive_reader::list(&input)).await??;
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
            _ = clock.tick(), if selected.is_some() => {
                if let Some(s) = &mut selected {
                    if let Some(message) = s.buffer.failure() {
                        s.events.selection_error(format!("Could not read the video from the archive. {message}"));
                        return Ok(());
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
                selection_events.send(Event::PlaybackReady { id, url, bytes });
                selected = Some(Selection {
                    id,
                    bytes,
                    capacity,
                    buffer,
                    server,
                    last: None,
                    events: selection_events,
                });
            }
            Some((Request::ArchiveDuration { id, ms }, _)) => {
                if let Some(s) = selected.as_mut().filter(|s| s.id == id && ms > 0) {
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
        let url = new_url;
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
}
