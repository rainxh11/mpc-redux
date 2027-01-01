mod archive;
mod archive_buffer;
mod archive_reader;
mod http;
mod torrent_cache;
mod torrent_reader;
mod torrent_subtitles;
pub use torrent_cache::{DEFAULT_KEEP_HOURS, TorrentOptions};
mod vobsub_rar;
#[cfg(windows)]
pub use vobsub_rar::canopy_vobsub_rar;
use axum::{
    Router,
    body::Body,
    extract::{Path, State},
    http::{HeaderMap, Method, Response, StatusCode, header},
    routing::any,
};
use futures_util::StreamExt;
pub use http::{DEFAULT_CONNECTIONS, MAX_CONNECTIONS};
use librqbit::{AddTorrent, AddTorrentOptions, Api, ManagedTorrent, Session};
use std::{
    collections::HashSet,
    net::SocketAddr,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::Duration,
};
use tokio::{sync::mpsc as async_mpsc, task::JoinHandle};
use torrent_reader::TorrentReader;

#[derive(Debug)]
pub enum Request {
    Archive {
        path: PathBuf,
        seconds: usize,
        cap_mib: usize,
    },
    /// The native graph rejected a member. Keep the file list for another choice.
    ReleaseArchiveVideo,
    ArchiveDuration {
        id: usize,
        ms: u64,
    },
    Http {
        source: String,
        folder: PathBuf,
        connections: usize,
    },
    ConfigureTorrent(TorrentOptions),
    Open {
        source: String,
    },
    SelectVideo {
        id: usize,
    },
    DownloadSubtitle {
        id: usize,
    },
    Cancel,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryKind {
    Video,
    Subtitle,
}
#[derive(Debug, Clone)]
pub struct Entry {
    pub id: usize,
    pub name: String,
    pub bytes: u64,
    pub kind: EntryKind,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub start: u64,
    pub end: u64,
}
#[derive(Debug, Clone, Copy, Default)]
pub struct Swarm {
    pub upload_bps: u64,
    pub seeders: u32,
    pub peers: u32,
}

#[derive(Debug)]
pub enum Event {
    HttpReady {
        url: String,
        name: String,
        total: Option<u64>,
        ranged: bool,
    },
    NativeUrl,
    Saved {
        path: PathBuf,
    },
    Opened {
        entries: Vec<Entry>,
    },
    PlaybackReady {
        id: usize,
        url: String,
        bytes: u64,
    },
    Buffered {
        id: usize,
        span: Span,
        capacity: usize,
    },
    VerifiedSpans {
        id: usize,
        spans: Vec<Span>,
    },
    CheckingCache {
        id: usize,
        checked: u64,
        total: u64,
    },
    SubtitleReady {
        id: usize,
        path: PathBuf,
    },
    SubtitleFailed {
        id: usize,
        message: String,
    },
    Progress {
        id: usize,
        downloaded: u64,
        total: Option<u64>,
        bytes_per_second: u64,
        swarm: Option<Swarm>,
    },
    Cancelled,
    Error {
        message: String,
    },
}

type Queued = (u64, u64, u64, Request);
#[derive(Clone, Copy)]
enum Revision {
    Subtitle(u64),
    Playback(u64),
}
type Worker = (
    async_mpsc::UnboundedSender<Queued>,
    std::thread::JoinHandle<()>,
);

pub struct StreamService {
    worker: Mutex<Option<Worker>>,
    generation: AtomicU64,
    subtitle_revision: Arc<AtomicU64>,
    playback_revision: AtomicU64,
    rx: Mutex<mpsc::Receiver<(u64, Option<Revision>, Event)>>,
}

#[derive(Clone)]
struct Events {
    generation: u64,
    subtitle_revision: u64,
    playback_revision: u64,
    tx: mpsc::Sender<(u64, Option<Revision>, Event)>,
}
impl Events {
    fn send(&self, event: Event) {
        let revision = match event {
            Event::SubtitleReady { .. } | Event::SubtitleFailed { .. } => {
                Some(Revision::Subtitle(self.subtitle_revision))
            }
            Event::PlaybackReady { .. }
            | Event::Buffered { .. }
            | Event::VerifiedSpans { .. }
            | Event::CheckingCache { .. }
            | Event::Progress { .. } => Some(Revision::Playback(self.playback_revision)),
            _ => None,
        };
        let _ = self.tx.send((self.generation, revision, event));
    }
    fn selection_error(&self, message: impl std::fmt::Display) {
        let _ = self.tx.send((
            self.generation,
            Some(Revision::Playback(self.playback_revision)),
            Event::Error {
                message: message.to_string(),
            },
        ));
    }
}

impl Default for StreamService {
    fn default() -> Self {
        Self::new()
    }
}
impl StreamService {
    pub fn new() -> Self {
        let (tx, requests) = async_mpsc::unbounded_channel();
        let (events, rx) = mpsc::channel();
        let subtitle_revision = Arc::new(AtomicU64::new(0));
        let join = std::thread::spawn(move || {
            match tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .worker_threads(2)
                .build()
            {
                Ok(runtime) => runtime.block_on(run(
                    requests,
                    Events {
                        generation: 0,
                        subtitle_revision: 0,
                        playback_revision: 0,
                        tx: events,
                    },
                )),
                Err(e) => {
                    let _ = events.send((
                        0,
                        None,
                        Event::Error {
                            message: e.to_string(),
                        },
                    ));
                }
            }
        });
        Self {
            worker: Mutex::new(Some((tx, join))),
            generation: AtomicU64::new(0),
            subtitle_revision,
            playback_revision: AtomicU64::new(0),
            rx: Mutex::new(rx),
        }
    }
    pub fn send(&self, request: Request) {
        let worker = self.worker.lock().unwrap();
        if let Some((tx, _)) = worker.as_ref() {
            let generation = if matches!(
                request,
                Request::Cancel
                    | Request::Http { .. }
                    | Request::Archive { .. }
                    | Request::Open { .. }
            ) {
                self.generation.fetch_add(1, Ordering::AcqRel) + 1
            } else {
                self.generation.load(Ordering::Acquire)
            };
            let revision = if matches!(
                request,
                Request::SelectVideo { .. }
                    | Request::DownloadSubtitle { .. }
                    | Request::Cancel
                    | Request::Archive { .. }
                    | Request::Open { .. }
                    | Request::Http { .. }
            ) {
                self.subtitle_revision.fetch_add(1, Ordering::AcqRel) + 1
            } else {
                self.subtitle_revision.load(Ordering::Acquire)
            };
            let playback = if matches!(
                request,
                Request::SelectVideo { .. } | Request::ReleaseArchiveVideo
            ) {
                self.playback_revision.fetch_add(1, Ordering::AcqRel) + 1
            } else {
                self.playback_revision.load(Ordering::Acquire)
            };
            let _ = tx.send((generation, revision, playback, request));
        }
    }
    pub fn poll(&self) -> Option<Event> {
        let rx = self.rx.lock().ok()?;
        while let Ok((generation, revision, event)) = rx.try_recv() {
            if generation == self.generation.load(Ordering::Acquire)
                && match revision {
                    None => true,
                    Some(Revision::Subtitle(r)) => {
                        r == self.subtitle_revision.load(Ordering::Acquire)
                    }
                    Some(Revision::Playback(r)) => {
                        r == self.playback_revision.load(Ordering::Acquire)
                    }
                }
            {
                return Some(event);
            }
        }
        None
    }
    pub fn shutdown(&self) {
        if let Some((tx, join)) = self.worker.lock().unwrap().take() {
            drop(tx);
            let _ = join.join();
        }
    }
}
impl Drop for StreamService {
    fn drop(&mut self) {
        self.shutdown()
    }
}

struct Active {
    session: Arc<Session>,
    torrent: Arc<ManagedTorrent>,
    dir: torrent_cache::CacheDir,
    entries: Vec<Entry>,
    subtitle_task: Option<JoinHandle<()>>,
    peer_check: Option<(tokio::sync::oneshot::Sender<()>, JoinHandle<()>)>,
    subtitle_companions: torrent_subtitles::Companions,
    selected_video: Option<usize>,
    playback_tasks: Vec<JoinHandle<()>>,
}
impl Active {
    async fn close(mut self, hours: u32) {
        self.cancel_peer_check().await;
        self.cancel_subtitle().await;
        for task in self.playback_tasks.drain(..) {
            task.abort();
            let _ = task.await;
        }
        self.session.stop().await;
        drop(self.torrent);
        drop(self.session);
        self.dir.keep_hours = hours;
    }
}
fn error(events: &Events, e: impl std::fmt::Display) {
    events.send(Event::Error {
        message: e.to_string(),
    });
}
/// MPC-BE's chooser formats, followed by additional supported sidecar aliases.
/// Use the same list for native file filters, folder discovery and torrents.
pub const SUBTITLE_EXTENSIONS: &[&str] = &[
    "srt", "ass", "ssa", "sub", "idx", "smi", "sup", "usf", "vtt", "psb", "xss", "rt", "mks",
    "lrc", "ttml", "sami", "ssf", "s2k", "mpl",
];

pub fn is_subtitle_extension(ext: &str) -> bool {
    SUBTITLE_EXTENSIONS
        .iter()
        .any(|suffix| ext.eq_ignore_ascii_case(suffix))
}

// Keep video formats aligned with MediaFormats.cpp. Script sources, disc
// navigation files and playlists must never be executed from a torrent.
fn media_kind(ext: &str) -> Option<EntryKind> {
    match ext {
        "avi" | "divx" | "mpg" | "mpeg" | "mpe" | "m1v" | "m2v" | "mpv2" | "mp2v" | "pva"
        | "evo" | "m2p" | "sfd" | "ts" | "tp" | "trp" | "m2t" | "m2ts" | "mts" | "rec" | "ssif"
        | "vob" | "mkv" | "mk3d" | "webm" | "mp4" | "m4v" | "mp4v" | "mpv4" | "hdmov" | "ismv"
        | "mov" | "3gp" | "3gpp" | "3ga" | "3g2" | "3gp2" | "flv" | "f4v" | "ogm" | "ogv"
        | "rm" | "rmm" | "rmvb" | "wmv" | "wmp" | "wm" | "asf" | "smk" | "bik" | "fli" | "flc"
        | "flic" | "roq" | "dsm" | "dsv" | "dsa" | "dss" | "y4m" | "h264" | "264" | "vc1"
        | "h265" | "265" | "hm10" | "hevc" | "obu" | "amv" | "wtv" | "dvr-ms" | "mxf" | "ivf"
        | "nut" | "dav" => Some(EntryKind::Video),
        _ if is_subtitle_extension(ext) => Some(EntryKind::Subtitle),
        _ => None,
    }
}

// rqbit accepts initial peers separately from its magnet parser. Decode each
// hint once, without looking up hostnames or changing the order of trackers.
fn magnet_input(source: &str) -> anyhow::Result<(String, Vec<SocketAddr>)> {
    let url = reqwest::Url::parse(source)?;
    let mut magnet = reqwest::Url::parse("magnet:")?;
    let mut peers = Vec::new();
    let mut seen = HashSet::new();
    {
        let mut query = magnet.query_pairs_mut();
        for (key, value) in url.query_pairs() {
            match key.as_ref() {
                "x.pe" => {
                    if let Ok(addr) = value.parse::<SocketAddr>()
                        && addr.port() != 0
                        && !addr.ip().is_unspecified()
                        && !addr.ip().is_multicast()
                        && seen.insert(addr)
                    {
                        peers.push(addr);
                    }
                }
                // Start with no files selected. The player presents the whole
                // video list, so do not expand ranges from the URI in rqbit.
                "so" => {}
                _ => {
                    query.append_pair(&key, &value);
                }
            }
        }
    }
    Ok((magnet.into(), peers))
}

async fn open(source: String, options: TorrentOptions) -> anyhow::Result<Active> {
    open_with_session(
        source,
        options,
        librqbit::SessionOptions {
            dht: Some(librqbit::DhtSessionConfig {
                persistence: None,
                ..Default::default()
            }),
            ..Default::default()
        },
    )
    .await
}

async fn open_with_session(
    source: String,
    options: TorrentOptions,
    session_options: librqbit::SessionOptions,
) -> anyhow::Result<Active> {
    let source = if let Some((scheme, tail)) = source.split_once(':')
        && matches!(
            scheme.to_ascii_lowercase().as_str(),
            "magnet" | "http" | "https"
        ) {
        format!("{}:{tail}", scheme.to_ascii_lowercase())
    } else {
        source
    };
    let mut opts = AddTorrentOptions {
        only_files: Some(vec![]),
        // Resume only after obtaining the exclusive, hash-specific cache lock.
        // rqbit rechecks the bytes on disk before advertising or serving them.
        overwrite: true,
        ..Default::default()
    };
    let (dir, input) = if source.starts_with("magnet:") {
        let (magnet, peers) = magnet_input(&source)?;
        if !peers.is_empty() {
            opts.initial_peers = Some(peers);
        }
        let parsed = librqbit::Magnet::parse(&magnet)?;
        let hash = parsed
            .as_id20()
            .ok_or_else(|| anyhow::anyhow!("Missing torrent info hash"))?;
        let dir = torrent_cache::CacheDir::open(&options, &hash.as_string())?;
        let input = match tokio::fs::read(dir.path().join("metadata.torrent")).await {
            Ok(data) if librqbit::torrent_from_bytes(&data).is_ok_and(|m| m.info_hash == hash) => {
                opts.trackers = Some(parsed.trackers);
                AddTorrent::from_bytes(data)
            }
            _ => AddTorrent::from_url(magnet),
        };
        (dir, input)
    } else {
        let bytes = if source.starts_with("http://") || source.starts_with("https://") {
            let mut response = reqwest::get(source)
                .await
                .map_err(|e| e.without_url())?
                .error_for_status()
                .map_err(|e| e.without_url())?;
            let mut data = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(|e| e.without_url())? {
                anyhow::ensure!(
                    data.len() + chunk.len() <= 64 * 1024 * 1024,
                    "Torrent metadata too large"
                );
                data.extend_from_slice(&chunk);
            }
            data
        } else {
            tokio::fs::read(&source).await?
        };
        let hash = librqbit::torrent_from_bytes(&bytes)?.info_hash;
        (
            torrent_cache::CacheDir::open(&options, &hash.as_string())?,
            AddTorrent::from_bytes(bytes),
        )
    };
    let session = Session::new_with_opts(
        // Keep peer-provided filenames outside the completed caption cache.
        dir.path().join("data"),
        session_options,
    )
    .await?;
    session.ratelimits.set_download_bps(options.rate());
    let torrent = session
        .add_torrent(input, Some(opts))
        .await?
        .into_handle()
        .ok_or_else(|| anyhow::anyhow!("torrent was not added"))?;
    // Metadata is ready before rqbit finishes scanning the cache. Let the
    // chooser and the verified range reader work during that scan.
    // Retain only the raw info dictionary. Never persist private tracker URLs.
    // A matching magnet can now reuse local pieces without fetching metadata.
    let info = torrent.with_metadata(|m| m.info_bytes.clone())?;
    let meta_path = dir.path().join("metadata.torrent");
    let mut metadata = b"d4:info".to_vec();
    metadata.extend_from_slice(&info);
    metadata.push(b'e');
    let _ = tokio::fs::write(meta_path, metadata).await;
    let (entries, subtitle_companions) = torrent.with_metadata(|m| {
        torrent_subtitles::index(m.file_infos.iter().enumerate().map(|(id, f)| {
            (
                id,
                f.relative_filename.to_string_lossy().into_owned(),
                f.len,
            )
        }))
    })?;
    Ok(Active {
        session,
        torrent,
        dir,
        entries,
        subtitle_task: None,
        peer_check: None,
        subtitle_companions,
        selected_video: None,
        playback_tasks: Vec::new(),
    })
}
// MPC-BE probes the first KiB to choose its source filter, then reads in
// 64 KiB blocks. If the first peer is slower than its HTTP receive timeout,
// the probe can select a sequential source for the entire playback session.
async fn prime_video(reader: &TorrentReader, id: usize, bytes: u64) -> anyhow::Result<()> {
    let len = bytes.min(64 * 1024);
    let prefix = reader.range(id, 0, len);
    tokio::pin!(prefix);
    let mut read = 0;
    while let Some(chunk) = prefix.next().await {
        read += chunk?.len() as u64;
    }
    anyhow::ensure!(read == len, "Incomplete video header");
    Ok(())
}

#[derive(Debug, PartialEq)]
enum PeerAction {
    Done,
    Wait,
    Requeue,
    Restart,
}

#[derive(Default)]
struct PeerSample {
    finished: bool,
    seen: u32,
    live: u32,
    queued: u32,
    connecting: u32,
    idle: u32,
    dead: u32,
}

impl PeerSample {
    fn action(&self, requeued: bool) -> PeerAction {
        if self.finished {
            return PeerAction::Done;
        }
        // A peer can still be live when the old completion handler starts
        // disconnecting it. Let active peers and rqbit's backoff run normally.
        if self.seen == 0 || self.live != 0 || self.queued != 0 || self.connecting != 0 {
            return PeerAction::Wait;
        }
        if self.idle > 0 && !requeued {
            return PeerAction::Requeue;
        }
        if self.idle == 0 && self.dead == 0 {
            return PeerAction::Restart;
        }
        PeerAction::Wait
    }
}

// On completion rqbit disconnects seeds. A simultaneous file change
// can miss that disconnect or lose the last seed as it gets requeued.
async fn recover_peers(
    session: Arc<Session>,
    torrent: Arc<ManagedTorrent>,
    files: HashSet<usize>,
    mut cancel: tokio::sync::oneshot::Receiver<()>,
) -> anyhow::Result<()> {
    let mut requeued = false;
    let mut confirm_loss = false;
    loop {
        let delay = if confirm_loss {
            Duration::from_millis(100)
        } else {
            Duration::from_secs(1)
        };
        tokio::select! {
            biased;
            _ = &mut cancel => break,
            _ = tokio::time::sleep(delay) => {}
        }
        let Some(live) = torrent.live() else { break };
        let Some(hns) = live.get_hns() else { break };
        let peers = live.stats_snapshot().peer_stats;
        let sample = PeerSample {
            finished: hns.finished(),
            seen: peers.seen,
            live: peers.live,
            queued: peers.queued,
            connecting: peers.connecting,
            idle: peers.not_needed,
            dead: peers.dead,
        };
        drop(live);
        match sample.action(requeued) {
            PeerAction::Done => break,
            PeerAction::Wait => confirm_loss = false,
            PeerAction::Requeue => {
                // Try the retained addresses only once per selection.
                session.update_only_files(&torrent, &files).await?;
                requeued = true;
                confirm_loss = false;
            }
            // The counters change separately during a peer state transition.
            // Confirm a completely empty table before disturbing discovery.
            PeerAction::Restart if !confirm_loss => confirm_loss = true,
            PeerAction::Restart => {
                // Rebuild discovery once, including explicit magnet peers.
                // rqbit preserves verified pieces and open streams on pause.
                session.pause(&torrent).await?;
                session.unpause(&torrent).await?;
                break;
            }
        }
    }
    Ok(())
}

impl Active {
    async fn cancel_peer_check(&mut self) {
        if let Some((cancel, task)) = self.peer_check.take() {
            // Never abort between pause and unpause or let an old check
            // restore a previous selection after the next update.
            drop(cancel);
            let _ = task.await;
        }
    }

    async fn choose_files(
        &mut self,
        files: HashSet<usize>,
        subtitle: Option<usize>,
        events: &Events,
    ) -> anyhow::Result<()> {
        self.cancel_peer_check().await;
        let (cancel, mut rx) = tokio::sync::oneshot::channel();
        let session = self.session.clone();
        let torrent = self.torrent.clone();
        // rqbit rejects changes to the selected files during its initial
        // scan. Keep the request loop responsive and cancel stale selections.
        let defer = torrent_reader::checking(&torrent);
        if !defer {
            session.update_only_files(&torrent, &files).await?;
        }
        let check = async move {
            if defer {
                tokio::select! {
                    biased;
                    _ = &mut rx => return Ok(()),
                    ready = torrent.wait_until_initialized() => ready?,
                }
                session.update_only_files(&torrent, &files).await?;
            }
            recover_peers(session, torrent, files, rx).await
        };
        let events = events.clone();
        let task = tokio::spawn(async move {
            if let Err(e) = check.await {
                match subtitle {
                    Some(id) => events.send(Event::SubtitleFailed {
                        id,
                        message: format!("{e:#}"),
                    }),
                    None => events.selection_error(e),
                }
            }
        });
        self.peer_check = Some((cancel, task));
        Ok(())
    }

    async fn select(&mut self, id: usize, events: &Events) -> anyhow::Result<()> {
        self.cancel_subtitle().await;
        let entry = self
            .entries
            .iter()
            .find(|e| e.id == id && e.kind == EntryKind::Video)
            .ok_or_else(|| anyhow::anyhow!("Invalid video selection"))?;
        // Keep downloading the selected movie beyond rqbit's bounded
        // readahead even when the graph pauses. Active readers still get priority.
        let bytes = entry.bytes;
        self.choose_files([id].into(), None, events).await?;
        self.selected_video = Some(id);
        let reader = TorrentReader::new(self.torrent.clone());
        let (url, server) = start_server(reader.clone(), id, bytes).await?;
        for task in self.playback_tasks.drain(..) {
            task.abort();
            let _ = task.await;
        }
        self.playback_tasks.push(server);
        let torrent = self.torrent.clone();
        let api = Api::new(self.session.clone(), None);
        let events = events.clone();
        self.playback_tasks.push(tokio::spawn(async move {
            // Keep peer discovery off the request loop so a new selection or
            // cancellation can abort a blocked read, even with no peers.
            let prefix = prime_video(&reader, id, bytes);
            tokio::pin!(prefix);
            loop {
                tokio::select! {
                    result = &mut prefix => {
                        if let Err(e) = result {
                            events.selection_error(format!("Could not buffer the video header. {e:#}"));
                            return;
                        }
                        break;
                    }
                    _ = tokio::time::sleep(Duration::from_millis(500)) => {
                        if let Some(message) = torrent.stats().error {
                            events.selection_error(message);
                            return;
                        }
                    }
                }
            }
            events.send(Event::PlaybackReady { id, url, bytes });
            let total = Some(bytes);
            let mut downloaded = 0;
            let mut previous = None;
            loop {
                if torrent_reader::checking(&torrent) {
                    // Bytes checked are not necessarily bytes downloaded.
                    let stats = torrent.stats();
                    events.send(Event::CheckingCache {
                        id,
                        checked: stats.progress_bytes,
                        total: stats.total_bytes,
                    });
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    continue;
                }
                if let Ok((bits, _)) = api.api_dump_haves(torrent.id().into())
                    && let Ok(spans) = torrent.with_metadata(|m| {
                        let f = &m.file_infos[id];
                        let plen = m.lengths().default_piece_length() as u64;
                        let have = f
                            .piece_range
                            .clone()
                            .filter(|&p| bits.get(p as usize).is_some_and(|b| *b));
                        verified_spans(have.map(u64::from), plen, f.offset_in_torrent, f.len)
                    })
                    && previous.as_ref() != Some(&spans)
                {
                    downloaded = spans.iter().map(|s| s.end - s.start).sum();
                    previous = Some(spans.clone());
                    events.send(Event::VerifiedSpans { id, spans });
                }
                let stats = torrent.stats();
                if let Some(message) = stats.error {
                    events.selection_error(message);
                    break;
                }
                let live = stats.live.unwrap_or_default();
                let connected = live.snapshot.peer_stats;
                events.send(Event::Progress {
                    swarm: Some(Swarm {
                        upload_bps: live.upload_speed.as_bytes(),
                        seeders: connected.live_seeders,
                        peers: connected.live.saturating_sub(connected.live_seeders),
                    }),
                    id,
                    downloaded,
                    total,
                    bytes_per_second: live.download_speed.as_bytes(),
                });
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        }));
        Ok(())
    }
    async fn cancel_subtitle(&mut self) {
        if let Some(task) = self.subtitle_task.take() {
            task.abort();
            let _ = task.await;
        }
    }

    async fn subtitle(&mut self, id: usize, events: &Events) -> anyhow::Result<()> {
        self.cancel_subtitle().await;
        let entry = self
            .entries
            .iter()
            .find(|e| e.id == id && e.kind == EntryKind::Subtitle)
            .ok_or_else(|| anyhow::anyhow!("Invalid subtitle selection"))?;
        let extension = entry.name.rsplit('.').next().unwrap().to_ascii_lowercase();
        let companions = self
            .subtitle_companions
            .get(&id)
            .cloned()
            .unwrap_or_default();
        let mut selected = Vec::new();
        if let Some(video) = self.selected_video {
            selected.push(video);
        }
        selected.push(id);
        selected.extend(companions.iter().map(|file| file.id()));
        self.choose_files(selected.into_iter().collect(), Some(id), events)
            .await?;
        let torrent = self.torrent.clone();
        let folder = self.dir.path().join(format!("caption-{id}"));
        let path = folder.join(format!("subtitle.{extension}"));
        if folder.is_dir() {
            events.send(Event::SubtitleReady { id, path });
            return Ok(());
        }
        // Publish only complete files, including both halves of a VobSub pair.
        // Reusing this path lets the native renderer recognize an existing track.
        // A crashed player can leave an unfinished copy. The cache lock and
        // cancel_subtitle above guarantee that no other task still owns it.
        let partial = format!(".caption-{id}-partial");
        let old = self.dir.path().join(&partial);
        if old.is_dir() {
            std::fs::remove_dir_all(old)?;
        }
        let staging = tempfile::Builder::new()
            .prefix(&partial)
            .rand_bytes(0)
            .tempdir_in(self.dir.path())?;
        let events = events.clone();
        self.subtitle_task = Some(tokio::spawn(async move {
            let result = async {
                let mut files = vec![(id, staging.path().join(format!("subtitle.{extension}")))];
                for file in companions {
                    files.push((file.id(), staging.path().join(file.cache_name(&extension))));
                }
                for (file_id, destination) in files {
                    let mut src = torrent.clone().stream(file_id).await?;
                    let mut dst = tokio::fs::File::create(destination).await?;
                    let expected = torrent.with_metadata(|m| m.file_infos[file_id].len)?;
                    let written = tokio::io::copy(&mut src, &mut dst).await?;
                    anyhow::ensure!(written == expected, "Incomplete subtitle download");
                    dst.sync_all().await?;
                }
                std::fs::rename(staging.path(), &folder)?;
                Ok::<(), anyhow::Error>(())
            }
            .await;
            match result {
                Ok(()) => events.send(Event::SubtitleReady { id, path }),
                Err(e) => events.send(Event::SubtitleFailed {
                    id,
                    message: format!("{e:#}"),
                }),
            }
        }));
        Ok(())
    }
}

fn verified_spans(
    pieces: impl Iterator<Item = u64>,
    plen: u64,
    offset: u64,
    len: u64,
) -> Vec<Span> {
    let mut spans: Vec<Span> = Vec::new();
    let relative = |piece: u64| piece.saturating_mul(plen).saturating_sub(offset).min(len);
    for piece in pieces {
        let (start, end) = (relative(piece), relative(piece + 1));
        if start >= end {
            continue;
        }
        if let Some(last) = spans.last_mut()
            && last.end == start
        {
            last.end = end;
        } else {
            spans.push(Span { start, end });
        }
    }
    spans
}

async fn run(mut requests: async_mpsc::UnboundedReceiver<Queued>, mut events: Events) {
    let mut download: Option<JoinHandle<()>> = None;
    let mut archive: Option<async_mpsc::UnboundedSender<(Request, u64)>> = None;
    let mut active: Option<Active> = None;
    let mut options = TorrentOptions::default();
    let mut roots = HashSet::<PathBuf>::new();
    let mut cleanup = tokio::time::interval(Duration::from_secs(60));
    cleanup.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut opening: Option<JoinHandle<anyhow::Result<Active>>> = None;
    loop {
        tokio::select! {
            _ = cleanup.tick() => {
                for path in &roots {
                    torrent_cache::sweep(path, options.keep_hours);
                }
            }
            request=requests.recv()=>{
                if matches!(request,None|Some((_,_,_,Request::Open{..}|Request::Http{..}|Request::Archive{..}|Request::Cancel))){
                    archive = None;
                    if let Some(h)=download.take(){h.abort();let _=h.await;}
                    if let Some(h)=opening.take(){h.abort();let _=h.await;}
                    if let Some(a)=active.take(){a.close(options.keep_hours).await;}
                }
                let Some((generation,revision,playback,request))=request else{break};
                events.generation=generation;
                events.subtitle_revision=revision;
                events.playback_revision=playback;
                match request {
                    Request::Archive {path,seconds,cap_mib} => {
                        let (tx,rx) = async_mpsc::unbounded_channel();
                        archive = Some(tx);
                        let events = events.clone();
                        download=Some(tokio::spawn(async move {
                            if let Err(e) = archive::run(path, seconds, cap_mib, rx, &events).await {
                                error(&events,format!("{e:#}"));
                            }
                        }));
                    }
                    request @ (Request::SelectVideo{..}|Request::ArchiveDuration{..}|Request::ReleaseArchiveVideo) if archive.is_some() => {
                        if let Some(tx) = &archive { let _ = tx.send((request, playback)); }
                    }
                    Request::ArchiveDuration {..} | Request::ReleaseArchiveVideo => {}
                    Request::Http{source,folder,connections}=>{
                        let events=events.clone();
                        download=Some(tokio::spawn(async move{
                            if let Err(e)=http::run(source,folder,connections,events.clone()).await{
                                // Signed download URLs can include access tokens.
                                match e.downcast::<reqwest::Error>() {
                                    Ok(e) => error(&events, e.without_url()),
                                    Err(e) => error(&events, e),
                                }
                            }
                        }));
                    }
                    Request::ConfigureTorrent(next) => {
                        if roots.insert(next.folder.clone()) || next.keep_hours != options.keep_hours {
                            torrent_cache::sweep(&next.folder, next.keep_hours);
                        }
                        if let Some(a) = &active && options.limit_kib != next.limit_kib {
                            a.session.ratelimits.set_download_bps(next.rate());
                        }
                        options = next;
                    }
                    Request::Open{source}=>opening=Some(tokio::spawn(open(source, options.clone()))),
                    Request::Cancel=>events.send(Event::Cancelled),
                    request=>{
                        let Some(a)=active.as_mut() else{
                            if let Request::DownloadSubtitle{id} = request {
                                events.send(Event::SubtitleFailed{id, message:"No torrent is open".into()});
                            } else { events.selection_error("No torrent is open"); }
                            continue
                        };
                        let result=match request{
                            Request::SelectVideo{id}=>a.select(id,&events).await,
                            Request::DownloadSubtitle{id}=>{
                                if let Err(e) = a.subtitle(id,&events).await {
                                    events.send(Event::SubtitleFailed{id, message:format!("{e:#}")});
                                }
                                Ok(())
                            },
                            _=>unreachable!(),
                        };
                        if let Err(e)=result{events.selection_error(e)}
                    }
                }
            }
            result=async{opening.as_mut().unwrap().await},if opening.is_some()=>{
                opening=None;
                match result{
                    Ok(Ok(a))=>{
                        a.session.ratelimits.set_download_bps(options.rate());
                        events.send(Event::Opened{entries:a.entries.clone()});
                        active=Some(a);
                    }
                    Ok(Err(e))=>error(&events,format!("{e:#}")),
                    Err(e)=>error(&events,e),
                }
            }
        }
    }
}

#[derive(Clone)]
enum HttpSource {
    Torrent(TorrentReader),
    Archive(Arc<archive_buffer::ArchiveBuffer>),
}
#[derive(Clone)]
struct HttpState {
    source: HttpSource,
    id: usize,
    len: u64,
    token: String,
    stopped: tokio::sync::watch::Receiver<()>,
}
async fn start_server(
    torrent: TorrentReader,
    id: usize,
    len: u64,
) -> anyhow::Result<(String, JoinHandle<()>)> {
    start_source(HttpSource::Torrent(torrent), id, len).await
}
async fn start_source(
    source: HttpSource,
    id: usize,
    len: u64,
) -> anyhow::Result<(String, JoinHandle<()>)> {
    let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
    let addr = listener.local_addr()?;
    let token: String = (0..32)
        .map(|_| format!("{:02x}", rand::random::<u8>()))
        .collect();
    let (stop, stopped) = tokio::sync::watch::channel(());
    let state = HttpState {
        source,
        id,
        len,
        token: token.clone(),
        stopped,
    };
    let app = Router::new()
        .route("/{token}", any(serve_file))
        .with_state(state);
    let task = tokio::spawn(async move {
        // Dropping this sender also terminates responses on established sockets.
        let _stop = stop;
        let _ = axum::serve(listener, app).await;
    });
    Ok((format!("http://{addr}/{token}"), task))
}
fn parse_range(value: &str, len: u64) -> Option<(u64, u64)> {
    let r = value.strip_prefix("bytes=")?;
    if r.contains(',') || len == 0 {
        return None;
    }
    let (a, b) = r.split_once('-')?;
    if a.is_empty() {
        let n: u64 = b.parse().ok()?;
        if n == 0 {
            return None;
        }
        return Some((len.saturating_sub(n), len - 1));
    }
    let start: u64 = a.parse().ok()?;
    if start >= len {
        return None;
    }
    let end = if b.is_empty() {
        len - 1
    } else {
        b.parse::<u64>().ok()?.min(len - 1)
    };
    if end < start {
        return None;
    }
    Some((start, end))
}
async fn serve_file(
    State(s): State<HttpState>,
    Path(token): Path<String>,
    method: Method,
    headers: HeaderMap,
) -> Response<Body> {
    if token != s.token {
        return Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(Body::empty())
            .unwrap();
    }
    if method != Method::GET && method != Method::HEAD {
        return Response::builder()
            .status(StatusCode::METHOD_NOT_ALLOWED)
            .body(Body::empty())
            .unwrap();
    }
    let range = match headers.get(header::RANGE) {
        Some(v) => match v.to_str().ok().and_then(|v| parse_range(v, s.len)) {
            Some(r) => Some(r),
            None => {
                return Response::builder()
                    .status(StatusCode::RANGE_NOT_SATISFIABLE)
                    .header(header::CONTENT_RANGE, format!("bytes */{}", s.len))
                    .body(Body::empty())
                    .unwrap();
            }
        },
        None => None,
    };
    let (start, count) = range.map(|(a, b)| (a, b - a + 1)).unwrap_or((0, s.len));
    let mut b = Response::builder()
        .status(if range.is_some() {
            StatusCode::PARTIAL_CONTENT
        } else {
            StatusCode::OK
        })
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::CONTENT_LENGTH, count.to_string())
        .header(header::CACHE_CONTROL, "no-store");
    if let Some((a, z)) = range {
        b = b.header(header::CONTENT_RANGE, format!("bytes {a}-{z}/{}", s.len));
    }
    if method == Method::HEAD || count == 0 {
        return b.body(Body::empty()).unwrap();
    }
    let mut stopped = s.stopped;
    let torrent = match s.source {
        HttpSource::Torrent(torrent) => torrent,
        HttpSource::Archive(buffer) => {
            let stream = futures_util::stream::try_unfold(
                (buffer, start),
                move |(buffer, pos)| async move {
                    let remaining = start + count - pos;
                    if remaining == 0 {
                        return Ok::<_, std::io::Error>(None);
                    }
                    let bytes = buffer
                        .read(pos, remaining.min(65536) as usize)
                        .await
                        .map_err(std::io::Error::other)?;
                    if bytes.is_empty() {
                        return Err(std::io::ErrorKind::UnexpectedEof.into());
                    }
                    let next = pos + bytes.len() as u64;
                    Ok(Some((bytes, (buffer, next))))
                },
            );
            return b
                .body(Body::from_stream(stream.take_until(async move {
                    let _ = stopped.changed().await;
                })))
                .unwrap();
        }
    };
    b.body(Body::from_stream(
        torrent.range(s.id, start, count).take_until(async move {
            let _ = stopped.changed().await;
        }),
    ))
    .unwrap()
}

#[cfg(test)]
mod torrent {
    use super::*;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    #[ignore = "requires a disposable, complete MPC_TEST_TORRENT_CACHE copy"]
    async fn offline_reopen_timing() -> anyhow::Result<()> {
        let root = PathBuf::from(std::env::var("MPC_TEST_TORRENT_CACHE")?);
        let metadata = root.join("metadata.torrent");
        let hash = librqbit::torrent_from_bytes(&std::fs::read(&metadata)?)?.info_hash;
        assert_eq!(
            root.file_name().unwrap(),
            format!("mpc-stream-{}", hash.as_string()).as_str()
        );
        assert!(root.join(".mpc-redux-expiry").is_file());
        let options = TorrentOptions {
            folder: root.parent().unwrap().into(),
            keep_hours: u32::MAX,
            limit_kib: 0,
        };
        let source = if std::env::var_os("MPC_TEST_TORRENT_FILE").is_some() {
            metadata.to_string_lossy().into_owned()
        } else {
            format!("magnet:?xt=urn:btih:{}", hash.as_string())
        };
        let start = std::time::Instant::now();
        let mut active = open_with_session(
            source,
            options,
            librqbit::SessionOptions {
                dht: None,
                disable_trackers: true,
                disable_local_service_discovery: true,
                listen: None,
                ..Default::default()
            },
        )
        .await?;
        eprintln!("Opened after {:?}", start.elapsed());
        let id = active
            .entries
            .iter()
            .find(|e| e.kind == EntryKind::Video)
            .unwrap()
            .id;
        let (tx, rx) = mpsc::channel();
        active
            .select(
                id,
                &Events {
                    generation: 0,
                    subtitle_revision: 0,
                    playback_revision: 0,
                    tx,
                },
            )
            .await?;
        let (_, _, event) =
            tokio::task::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(300)))
                .await??;
        let Event::PlaybackReady { url, bytes, .. } = event else {
            panic!("{event:?}")
        };
        eprintln!("PlaybackReady after {:?}", start.elapsed());
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(300))
            .build()?;
        for offset in [0, bytes - 65536, bytes / 2] {
            let response = client
                .get(&url)
                .header("Range", format!("bytes={offset}-{}", offset + 65535))
                .send()
                .await?;
            assert_eq!(response.status(), 206);
            let data = response.bytes().await?;
            eprintln!("Read at {offset} after {:?}", start.elapsed());
            let path = active.torrent.with_metadata(|m| {
                active
                    .torrent
                    .output_folder()
                    .join(&m.file_infos[id].relative_filename)
            })?;
            let mut file = tokio::fs::File::open(path).await?;
            file.seek(std::io::SeekFrom::Start(offset)).await?;
            let mut expected = vec![0; 65536];
            file.read_exact(&mut expected).await?;
            assert_eq!(&data[..], expected.as_slice());
        }
        active.torrent.wait_until_initialized().await?;
        eprintln!("Full verification finished after {:?}", start.elapsed());
        let bits = Api::new(active.session.clone(), None)
            .api_dump_haves(active.torrent.id().into())?
            .0;
        let pieces = active
            .torrent
            .with_metadata(|m| m.file_infos[id].piece_range.clone())?;
        assert!(pieces.into_iter().all(|i| bits[i as usize]));
        active.close(24).await;
        Ok(())
    }
    #[test]
    fn includes_every_native_sidecar_format() {
        let header = include_str!("../../../MPC-BE-1.9.3/src/Subtitles/SubtitleHelpers.h");
        let list = header
            .split_once("s_SubFileExts[] = {")
            .unwrap()
            .1
            .split_once("};")
            .unwrap()
            .0;
        let formats: Vec<_> = list.split('"').skip(1).step_by(2).collect();
        assert!(formats.len() >= 15);
        for ext in formats {
            assert_eq!(media_kind(ext), Some(EntryKind::Subtitle), "{ext}");
        }
    }

    #[test]
    fn magnet_hints_decode_once_and_preserve_trackers_and_names() {
        let (magnet, peers) = magnet_input(concat!(
            "MAGNET:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567",
            "&dn=Movie%20%231+%2B+subtitles&x.pe=127.0.0.1%3A5000",
            "&tr=http%3A%2F%2Ftracker.test%2Fa%3Fk%3D%252B%26v%3D7",
            "&x.pe=%5B2001%3Adb8%3A%3A1%5D%3A6000&x.pe=127.0.0.1:5000",
            "&so=0-10&tr=udp://other.test:1234/announce"
        ))
        .unwrap();
        assert_eq!(
            peers,
            ["127.0.0.1:5000", "[2001:db8::1]:6000"].map(|s| s.parse::<SocketAddr>().unwrap())
        );
        let url = reqwest::Url::parse(&magnet).unwrap();
        assert_eq!(
            url.query_pairs().collect::<Vec<_>>(),
            [
                (
                    "xt".into(),
                    "urn:btih:0123456789abcdef0123456789abcdef01234567".into()
                ),
                ("dn".into(), "Movie #1 + subtitles".into()),
                ("tr".into(), "http://tracker.test/a?k=%2B&v=7".into()),
                ("tr".into(), "udp://other.test:1234/announce".into()),
            ]
        );
    }

    #[test]
    fn unusable_peer_hints_do_not_break_magnet_discovery() {
        let (_, peers) = magnet_input(concat!(
            "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567",
            "&x.pe=&x.pe=invalid&x.pe=hostname:3000&x.pe=127.0.0.1:0",
            "&x.pe=0.0.0.0:1234&x.pe=[ff02::1]:1234&x.pe=[::1]:65536"
        ))
        .unwrap();
        assert!(peers.is_empty());
    }

    #[test]
    fn playable_formats_exclude_scripts_and_disc_launchers() {
        for ext in ["mkv", "m2ts", "hevc", "webm", "mp4", "mov"] {
            assert_eq!(media_kind(ext), Some(EntryKind::Video));
        }
        for ext in ["ass", "sup", "srt", "vtt"] {
            assert_eq!(media_kind(ext), Some(EntryKind::Subtitle));
        }
        for ext in ["vpy", "avs", "exe", "ifo", "lnk", "m3u8"] {
            assert_eq!(media_kind(ext), None);
        }
    }

    #[test]
    fn selected_file_boundaries_and_holes() {
        assert_eq!(
            verified_spans([1, 2, 4, 5].into_iter(), 100, 140, 312),
            [
                Span { start: 0, end: 160 },
                Span {
                    start: 260,
                    end: 312
                }
            ]
        );
    }
    #[test]
    fn cancel_discards_queued_results_and_joins_worker() {
        let service = StreamService::new();
        service.send(Request::SelectVideo { id: 1 });
        service.send(Request::Cancel);
        service.shutdown();
        assert!(matches!(service.poll(), Some(Event::Cancelled)));
        assert!(service.poll().is_none());
    }
    #[test]
    fn newer_subtitle_or_movie_selection_discards_queued_subtitle_events() {
        let service = StreamService::new();
        let (tx, rx) = mpsc::channel();
        let old = Events {
            generation: 0,
            subtitle_revision: 0,
            playback_revision: 0,
            tx,
        };
        old.send(Event::SubtitleReady {
            id: 2,
            path: PathBuf::from("old.srt"),
        });
        let queued = rx.try_recv().unwrap();
        let (sender, replacement_rx) = mpsc::channel();
        sender.send(queued).unwrap();
        *service.rx.lock().unwrap() = replacement_rx;
        service.send(Request::SelectVideo { id: 1 });
        assert!(service.poll().is_none());
        service.shutdown();
    }

    #[test]
    fn same_video_reselection_discards_queued_playback_events_and_errors() {
        let service = StreamService::new();
        service.send(Request::SelectVideo { id: 7 });
        let (tx, rx) = mpsc::channel();
        let events = Events {
            generation: 0,
            subtitle_revision: 0,
            playback_revision: 1,
            tx,
        };
        events.send(Event::PlaybackReady {
            id: 7,
            url: "old".into(),
            bytes: 100,
        });
        events.send(Event::Buffered {
            id: 7,
            span: Span { start: 0, end: 10 },
            capacity: 10,
        });
        events.send(Event::VerifiedSpans {
            id: 7,
            spans: vec![],
        });
        events.send(Event::Progress {
            id: 7,
            downloaded: 10,
            total: Some(100),
            bytes_per_second: 1,
            swarm: None,
        });
        events.selection_error("old failure");
        *service.rx.lock().unwrap() = rx;
        service.send(Request::SelectVideo { id: 7 });
        assert!(service.poll().is_none());
        service.shutdown();
    }

    #[test]
    fn range_parsing() {
        assert_eq!(parse_range("bytes=2-4", 10), Some((2, 4)));
        assert_eq!(parse_range("bytes=-3", 10), Some((7, 9)));
        assert_eq!(parse_range("bytes=9-", 10), Some((9, 9)));
        assert_eq!(parse_range("bytes=10-", 10), None);
        assert_eq!(parse_range("bytes=0-1,3-4", 10), None);
    }

    use librqbit::{
        CreateTorrentOptions, SessionOptions, create_torrent, spawn_utils::BlockingSpawner,
    };
    use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn private_multifile_subtitles_download_during_playback() -> anyhow::Result<()> {
        private_subtitles(false).await
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn private_subtitles_after_completed_video() -> anyhow::Result<()> {
        private_subtitles(true).await
    }

    #[test]
    fn peer_check_survives_delayed_disconnect_and_requeue() {
        use PeerAction::*;
        let mut sample = PeerSample {
            seen: 1,
            live: 1,
            ..Default::default()
        };
        assert_eq!(sample.action(false), Wait);
        sample.live = 0;
        sample.idle = 1;
        assert_eq!(sample.action(false), Requeue);
        sample.idle = 0;
        sample.queued = 1;
        assert_eq!(sample.action(true), Wait);
        sample.queued = 0;
        sample.connecting = 1;
        assert_eq!(sample.action(true), Wait);
        sample.connecting = 0;
        sample.dead = 1;
        assert_eq!(sample.action(true), Wait);
        sample.dead = 0;
        assert_eq!(sample.action(true), Restart);
        sample.finished = true;
        assert_eq!(sample.action(true), Done);
        assert_eq!(PeerSample::default().action(false), Wait);
    }

    async fn private_subtitles(after_completion: bool) -> anyhow::Result<()> {
        use anyhow::Context;
        let seed_dir = tempfile::tempdir()?;
        let root = seed_dir.path().join("fixture");
        tokio::fs::create_dir_all(root.join("captions")).await?;
        tokio::fs::create_dir_all(root.join("alternate")).await?;
        let translations = [
            (
                "captions/movie.en.srt",
                "1\n00:00:00,000 --> 00:00:01,000\nOriginal\n",
            ),
            (
                "alternate/movie.en.srt",
                "1\n00:00:00,000 --> 00:00:01,000\nAlternate\n",
            ),
        ];
        for (name, contents) in translations {
            tokio::fs::write(root.join(name), contents).await?;
        }
        let movie = vec![42u8; 500_000];
        // The Windows integration check supplies a real pre-v6 index, IFO
        // and packed SPU, and opens the delivered paths with Subtitles.lib.
        let probe = std::env::var_os("MPC_TEST_VOBSUB").map(PathBuf::from);
        let (idx, palette, sub, suffix) = if let Some(dir) = &probe {
            (
                std::fs::read(dir.join("legacy.idx"))?,
                std::fs::read(dir.join("legacy.ifo"))?,
                std::fs::read(dir.join("packed.part2.rar"))?,
                "rar",
            )
        } else {
            (
                b"# VobSub index file, v5\n".to_vec(),
                vec![61u8; 32768],
                vec![73u8; 100_000],
                "sub",
            )
        };
        let style = b"ScriptType: v4.00+\n[V4+ Styles]\nStyle: Default,Tahoma,32,&H000000FF,&H000000FF,&H00000000,&H00000000,-1,0,0,0,100,100,0,0,1,2,2,2,10,10,10,1\n";
        // The seeder holds its files open for writing. Give the native
        // reader an independent local reference outside the shared tree.
        let local = seed_dir.path().join("local");
        if probe.is_some() {
            for (name, contents) in translations {
                let file = local.join(name);
                std::fs::create_dir_all(file.parent().unwrap())?;
                std::fs::write(file, contents)?;
            }
            std::fs::write(local.join("captions/movie.en.srt.style"), style)?;
        }
        let check_native =
            |path: &std::path::Path, mode: &str, reference: Option<&str>| -> anyhow::Result<()> {
                if let Some(dir) = &probe {
                    let status = std::process::Command::new(dir.join("vobsub.exe"))
                        .arg(path)
                        .arg(mode)
                        .args(reference.map(|name| local.join(name)))
                        .status()?;
                    anyhow::ensure!(status.success(), "Native subtitle check failed for {mode}");
                }
                Ok(())
            };
        tokio::fs::write(root.join("captions/movie.en.srt.STYLE"), style).await?;
        tokio::fs::write(root.join("captions/English.IFO"), &palette).await?;
        tokio::fs::write(root.join("movie.mkv"), &movie).await?;
        tokio::fs::write(root.join("captions/English.IDX"), &idx).await?;
        tokio::fs::write(root.join(format!("captions/english.{suffix}")), &sub).await?;
        let mut meta = create_torrent(
            &root,
            CreateTorrentOptions {
                piece_length: Some(16384),
                ..Default::default()
            },
            &BlockingSpawner::new(2),
        )
        .await?
        .as_bytes()?
        .to_vec();
        // create_torrent has no private option; insert the private flag in the
        // bencoded info dictionary after its piece hashes.
        let pieces = meta.windows(8).position(|w| w == b"6:pieces").unwrap() + 8;
        let colon = pieces + meta[pieces..].iter().position(|b| *b == b':').unwrap();
        let count: usize = std::str::from_utf8(&meta[pieces..colon])?.parse()?;
        let end = colon + 1 + count;
        assert_eq!(meta[end], b'e');
        meta.splice(end..end, b"7:privatei1e".iter().copied());
        let seed_session = Session::new_with_opts(
            seed_dir.path().to_path_buf(),
            SessionOptions {
                dht: None,
                disable_trackers: true,
                disable_local_service_discovery: true,
                listen: Some(librqbit::ListenerOptions {
                    listen_addr: ([127, 0, 0, 1], 0).into(),
                    ipv4_only: true,
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await?;
        let seed = seed_session
            .add_torrent(
                AddTorrent::from_bytes(meta.clone()),
                Some(AddTorrentOptions {
                    overwrite: true,
                    ..Default::default()
                }),
            )
            .await?
            .into_handle()
            .unwrap();
        seed.wait_until_initialized().await?;
        let dir = tempfile::tempdir()?;
        let session = Session::new_with_opts(
            dir.path().join("data"),
            SessionOptions {
                dht: None,
                disable_trackers: true,
                disable_local_service_discovery: true,
                ..Default::default()
            },
        )
        .await?;
        let torrent = session
            .add_torrent(
                AddTorrent::from_bytes(meta),
                Some(AddTorrentOptions {
                    only_files: Some(vec![]),
                    initial_peers: Some(vec![seed_session.listen_addr().unwrap()]),
                    ..Default::default()
                }),
            )
            .await?
            .into_handle()
            .unwrap();
        torrent.wait_until_initialized().await?;
        let (entries, subtitle_companions) = torrent.with_metadata(|m| {
            torrent_subtitles::index(m.file_infos.iter().enumerate().map(|(id, f)| {
                (
                    id,
                    f.relative_filename.to_string_lossy().into_owned(),
                    f.len,
                )
            }))
        })?;
        let video = entries
            .iter()
            .find(|e| e.kind == EntryKind::Video)
            .unwrap()
            .id;
        let subtitle = entries
            .iter()
            .find(|e| e.name.ends_with("English.IDX"))
            .unwrap()
            .id;
        assert_eq!(subtitle_companions.len(), 2);
        assert_eq!(entries.len(), 4);
        let (tx, rx) = mpsc::channel();
        let events = Events {
            generation: 0,
            subtitle_revision: 0,
            playback_revision: 0,
            tx,
        };
        let cache = torrent_cache::CacheDir::open(
            &TorrentOptions {
                folder: dir.path().to_owned(),
                ..Default::default()
            },
            &torrent.info_hash().as_string(),
        )?;
        let mut active = Active {
            session: session.clone(),
            torrent: torrent.clone(),
            dir: cache,
            entries,
            subtitle_companions,
            selected_video: None,
            subtitle_task: None,
            peer_check: None,
            playback_tasks: Vec::new(),
        };
        active.select(video, &events).await?;
        if after_completion {
            tokio::time::timeout(Duration::from_secs(20), torrent.wait_until_completed())
                .await
                .context("waiting for the selected video to finish")??;
            active.subtitle(subtitle, &events).await?;
        }
        let mut url = None;
        let mut response = None;
        tokio::time::timeout(Duration::from_secs(20), async {
            while url.is_none() || response.is_none() {
                match rx.try_recv() {
                    Ok((_, _, Event::PlaybackReady { url: ready, .. })) => {
                        url = Some(ready);
                        if !after_completion {
                            active.subtitle(subtitle, &events).await?;
                        }
                    }
                    Ok((_, _, Event::SubtitleReady { id, path })) => {
                        assert_eq!(id, subtitle);
                        response = Some(path);
                    }
                    Ok((
                        _,
                        _,
                        Event::Error { message } | Event::SubtitleFailed { message, .. },
                    )) => {
                        anyhow::bail!(message);
                    }
                    _ => tokio::time::sleep(Duration::from_millis(20)).await,
                }
            }
            anyhow::Ok(())
        })
        .await
        .with_context(|| {
            format!(
                "waiting for video and VobSub (video={}, subtitles={}): {:?}",
                url.is_some(),
                response.is_some(),
                torrent.stats()
            )
        })??;
        let url = url.unwrap();
        let response = response.unwrap();
        assert_eq!(tokio::fs::read(&response).await?, idx);
        assert_eq!(tokio::fs::read(response.with_extension(suffix)).await?, sub);
        assert_eq!(
            tokio::fs::read(response.with_extension("ifo")).await?,
            palette
        );
        check_native(&response, "torrent-v5", None)?;
        let again = Events {
            subtitle_revision: 1,
            ..events.clone()
        };
        active.subtitle(subtitle, &again).await?;
        assert!(rx.try_iter().any(|(_, revision, event)| {
            matches!(revision, Some(Revision::Subtitle(1))) && matches!(event, Event::SubtitleReady { id, path } if id == subtitle && path == response)
        }), "a complete pair should be reselected under its original path");
        // Both SRT files have the same leaf and cache filename. Their entry IDs
        // must still identify separate providers, including after a reselect.
        let mut paths = Vec::new();
        for (i, (name, expected)) in translations
            .into_iter()
            .chain([translations[0]])
            .enumerate()
        {
            let id = active
                .entries
                .iter()
                .find(|e| e.name.ends_with(name))
                .unwrap()
                .id;
            let revision = i as u64 + 2;
            active
                .subtitle(
                    id,
                    &Events {
                        subtitle_revision: revision,
                        ..events.clone()
                    },
                )
                .await?;
            let path = tokio::time::timeout(Duration::from_secs(20), async {
                loop {
                    match rx.try_recv() {
                        Ok((
                            _,
                            Some(Revision::Subtitle(r)),
                            Event::SubtitleReady { id: actual, path },
                        )) => {
                            assert_eq!((r, actual), (revision, id));
                            break path;
                        }
                        Ok((_, _, Event::SubtitleFailed { message, .. })) => panic!("{message}"),
                        _ => tokio::time::sleep(Duration::from_millis(20)).await,
                    }
                }
            })
            .await
            .with_context(|| format!("waiting for {name} at revision {revision}"))?;
            assert_eq!(tokio::fs::read_to_string(&path).await?, expected);
            let sidecar = path.with_extension("srt.style");
            if name.starts_with("captions/") {
                assert_eq!(tokio::fs::read(sidecar).await?, style);
                check_native(&path, "styled", Some(name))?;
            } else {
                assert!(!sidecar.try_exists()?);
                check_native(&path, "plain", Some(name))?;
            }
            paths.push(path);
        }
        assert_ne!(paths[0], paths[1]);
        assert_eq!(paths[0], paths[2]);
        let response = reqwest::Client::new()
            .get(&url)
            .header("Range", "bytes=100-199")
            .send()
            .await?;
        assert_eq!(response.status(), 206);
        assert_eq!(response.bytes().await?.as_ref(), &movie[100..200]);
        let reselected = Events {
            playback_revision: 1,
            ..events.clone()
        };
        active.select(video, &reselected).await?;
        let new_url = tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                match rx.try_recv() {
                    Ok((_, Some(Revision::Playback(1)), Event::PlaybackReady { id, url, .. }))
                        if id == video =>
                    {
                        break url;
                    }
                    Ok((_, Some(Revision::Playback(1)), Event::Error { message })) => {
                        panic!("{message}")
                    }
                    _ => tokio::time::sleep(Duration::from_millis(20)).await,
                }
            }
        })
        .await
        .context("waiting for the reselected video's header")?;
        assert_ne!(url, new_url);
        assert_eq!(torrent.only_files(), Some(vec![video]));
        assert_eq!(
            reqwest::Client::new()
                .get(new_url)
                .header("Range", "bytes=200-299")
                .send()
                .await?
                .bytes()
                .await?
                .as_ref(),
            &movie[200..300]
        );
        active.close(0).await;
        seed_session.stop().await;
        Ok(())
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn unavailable_prefix_never_opens_the_graph_or_blocks_shutdown() -> anyhow::Result<()> {
        let source = tempfile::tempdir()?;
        let file = source.path().join("missing.mp4");
        tokio::fs::write(&file, vec![42; 100_000]).await?;
        let meta = create_torrent(
            &file,
            CreateTorrentOptions::default(),
            &BlockingSpawner::new(2),
        )
        .await?
        .as_bytes()?;
        let dir = tempfile::tempdir()?;
        let session = Session::new_with_opts(
            dir.path().to_path_buf(),
            SessionOptions {
                dht: None,
                disable_trackers: true,
                disable_local_service_discovery: true,
                ..Default::default()
            },
        )
        .await?;
        let torrent = session
            .add_torrent(AddTorrent::from_bytes(meta), None)
            .await?
            .into_handle()
            .unwrap();
        torrent.wait_until_initialized().await?;
        let (url, server) = start_server(TorrentReader::new(torrent.clone()), 0, 100_000).await?;
        let response = tokio::time::timeout(Duration::from_secs(3), reqwest::get(url)).await??;
        assert_eq!(response.status(), StatusCode::OK);
        server.abort();
        let _ = server.await;
        assert!(
            tokio::time::timeout(Duration::from_secs(3), response.bytes())
                .await?
                .is_err(),
            "an established response must end when its server is stopped"
        );
        let cache = torrent_cache::CacheDir::open(
            &TorrentOptions {
                folder: dir.path().to_owned(),
                ..Default::default()
            },
            &torrent.info_hash().as_string(),
        )?;
        let mut active = Active {
            session,
            torrent,
            dir: cache,
            entries: vec![Entry {
                id: 0,
                name: "missing.mp4".into(),
                kind: EntryKind::Video,
                bytes: 100_000,
            }],
            subtitle_companions: Default::default(),
            selected_video: None,
            playback_tasks: Vec::new(),
            subtitle_task: None,
            peer_check: None,
        };
        let (tx, rx) = mpsc::channel();
        let events = Events {
            generation: 1,
            subtitle_revision: 0,
            playback_revision: 0,
            tx,
        };
        tokio::time::timeout(Duration::from_secs(3), async {
            active.select(0, &events).await?;
            tokio::time::sleep(Duration::from_millis(600)).await;
            active.select(0, &events).await?;
            let check = active.peer_check.as_ref().unwrap().1.abort_handle();
            active.close(0).await;
            assert!(check.is_finished());
            anyhow::Ok(())
        })
        .await??;
        assert!(rx.try_iter().all(|(_, _, event)| !matches!(
            event,
            Event::PlaybackReady { .. } | Event::Error { .. }
        )));
        Ok(())
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn torrent_local_verified_range_and_seek() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let data: Vec<u8> = (0..100_000).map(|i| (i % 251) as u8).collect();
        let file = dir.path().join("video.mkv");
        tokio::fs::write(&file, &data).await?;
        let meta = create_torrent(
            &file,
            CreateTorrentOptions {
                piece_length: Some(16384),
                ..Default::default()
            },
            &BlockingSpawner::new(2),
        )
        .await?
        .as_bytes()?;
        let session = Session::new_with_opts(
            dir.path().to_path_buf(),
            SessionOptions {
                dht: None,
                disable_trackers: true,
                disable_local_service_discovery: true,
                listen: Some(librqbit::ListenerOptions {
                    listen_addr: ([127, 0, 0, 1], 0).into(),
                    ipv4_only: true,
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await?;
        let seed = session
            .add_torrent(
                AddTorrent::from_bytes(meta.clone()),
                Some(AddTorrentOptions {
                    overwrite: true,
                    ..Default::default()
                }),
            )
            .await?
            .into_handle()
            .unwrap();
        seed.wait_until_initialized().await?;
        let download_dir = tempfile::tempdir()?;
        let downloader = Session::new_with_opts(
            download_dir.path().to_path_buf(),
            SessionOptions {
                dht: None,
                disable_trackers: true,
                disable_local_service_discovery: true,
                ..Default::default()
            },
        )
        .await?;
        let torrent = downloader
            .add_torrent(
                AddTorrent::from_bytes(meta),
                Some(AddTorrentOptions {
                    only_files: Some(vec![]),
                    initial_peers: Some(vec![session.listen_addr().unwrap()]),
                    ..Default::default()
                }),
            )
            .await?
            .into_handle()
            .unwrap();
        torrent.wait_until_initialized().await?;
        // Follow Active::select ordering. Waiting until the reader has disconnected
        // can let an idle, trackerless session drop its only peer.
        downloader.update_only_files(&torrent, &[0].into()).await?;
        let (url, task) =
            start_server(TorrentReader::new(torrent.clone()), 0, data.len() as u64).await?;
        let addr_and_path = url.strip_prefix("http://").unwrap();
        let (addr, path) = addr_and_path.split_once('/').unwrap();
        let mut socket = tokio::net::TcpStream::connect(addr).await?;
        socket.write_all(format!("GET /{path} HTTP/1.1\r\nHost: {addr}\r\nRange: bytes=22222-33333\r\nConnection: close\r\n\r\n").as_bytes()).await?;
        let mut response = Vec::new();
        tokio::time::timeout(Duration::from_secs(15), socket.read_to_end(&mut response))
            .await
            .map_err(|_| {
                anyhow::anyhow!("local peer did not satisfy the requested HTTP range")
            })??;
        let split = response.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
        assert!(String::from_utf8_lossy(&response[..split]).contains("206 Partial Content"));
        assert_eq!(&response[split..], &data[22222..=33333]);
        task.abort();
        // No HTTP reader remains. The selected movie must still complete.
        tokio::time::timeout(Duration::from_secs(15), torrent.wait_until_completed())
            .await
            .map_err(|_| anyhow::anyhow!("selected movie did not finish after disconnection"))??;
        assert_eq!(torrent.stats().file_progress, vec![data.len() as u64]);
        assert_eq!(
            tokio::fs::read(download_dir.path().join("video.mkv")).await?,
            data
        );
        downloader.stop().await;
        session.stop().await;
        Ok(())
    }
}

#[cfg(test)]
mod http_tests;
