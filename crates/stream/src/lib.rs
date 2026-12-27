mod http;
use axum::{
    Router,
    body::Body,
    extract::{Path, State},
    http::{HeaderMap, Method, Response, StatusCode, header},
    routing::any,
};
pub use http::{DEFAULT_CONNECTIONS, MAX_CONNECTIONS};
use librqbit::{AddTorrent, AddTorrentOptions, Api, ManagedTorrent, Session};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncSeekExt},
    sync::mpsc as async_mpsc,
    task::JoinHandle,
};
use tokio_util::io::ReaderStream;

#[derive(Debug)]
pub enum Request {
    Http {
        source: String,
        folder: PathBuf,
        connections: usize,
    },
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
    VerifiedSpans {
        id: usize,
        spans: Vec<Span>,
    },
    SubtitleReady {
        id: usize,
        path: PathBuf,
    },
    Progress {
        id: usize,
        downloaded: u64,
        total: Option<u64>,
        bytes_per_second: u64,
    },
    Cancelled,
    Error {
        message: String,
    },
}

type Queued = (u64, Request);
type Worker = (
    async_mpsc::UnboundedSender<Queued>,
    std::thread::JoinHandle<()>,
);

pub struct StreamService {
    worker: Mutex<Option<Worker>>,
    generation: AtomicU64,
    rx: Mutex<mpsc::Receiver<(u64, Event)>>,
}

#[derive(Clone)]
struct Events {
    generation: u64,
    tx: mpsc::Sender<(u64, Event)>,
}
impl Events {
    fn send(&self, event: Event) {
        let _ = self.tx.send((self.generation, event));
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
                        tx: events,
                    },
                )),
                Err(e) => {
                    let _ = events.send((
                        0,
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
            rx: Mutex::new(rx),
        }
    }
    pub fn send(&self, request: Request) {
        let worker = self.worker.lock().unwrap();
        if let Some((tx, _)) = worker.as_ref() {
            let generation = if matches!(
                request,
                Request::Cancel | Request::Http { .. } | Request::Open { .. }
            ) {
                self.generation.fetch_add(1, Ordering::AcqRel) + 1
            } else {
                self.generation.load(Ordering::Acquire)
            };
            let _ = tx.send((generation, request));
        }
    }
    pub fn poll(&self) -> Option<Event> {
        let rx = self.rx.lock().ok()?;
        while let Ok((generation, event)) = rx.try_recv() {
            if generation == self.generation.load(Ordering::Acquire) {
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
    dir: tempfile::TempDir,
    entries: Vec<Entry>,
    tasks: Vec<JoinHandle<()>>,
    playback_tasks: Vec<JoinHandle<()>>,
}
impl Active {
    async fn close(mut self) {
        for task in self.tasks.drain(..).chain(self.playback_tasks.drain(..)) {
            task.abort();
            let _ = task.await;
        }
        self.session.stop().await;
        drop(self.torrent);
        drop(self.session);
        drop(self.dir);
    }
}
fn error(events: &Events, e: impl std::fmt::Display) {
    events.send(Event::Error {
        message: e.to_string(),
    });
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
        "srt" | "ass" | "ssa" | "vtt" | "sub" | "smi" | "sami" | "sup" | "usf" | "ssf" | "psb"
        | "xss" | "rt" | "s2k" | "mpl" | "mks" | "ttml" => Some(EntryKind::Subtitle),
        _ => None,
    }
}

async fn open(source: String) -> anyhow::Result<Active> {
    let dir = tempfile::Builder::new().prefix("mpc-stream-").tempdir()?;
    let session = Session::new_with_opts(
        dir.path().to_path_buf(),
        librqbit::SessionOptions {
            dht: Some(librqbit::DhtSessionConfig {
                persistence: None,
                ..Default::default()
            }),
            ..Default::default()
        },
    )
    .await?;
    let source = if let Some((scheme, tail)) = source.split_once(':')
        && matches!(
            scheme.to_ascii_lowercase().as_str(),
            "magnet" | "http" | "https"
        ) {
        format!("{}:{tail}", scheme.to_ascii_lowercase())
    } else {
        source
    };
    let input = if source.starts_with("magnet:")
        || source.starts_with("http://")
        || source.starts_with("https://")
    {
        AddTorrent::from_url(source.clone())
    } else {
        AddTorrent::from_bytes(tokio::fs::read(&source).await?)
    };
    let torrent = session
        .add_torrent(
            input,
            Some(AddTorrentOptions {
                only_files: Some(vec![]),
                ..Default::default()
            }),
        )
        .await?
        .into_handle()
        .ok_or_else(|| anyhow::anyhow!("torrent was not added"))?;
    torrent.wait_until_initialized().await?;
    let entries = torrent.with_metadata(|m| {
        m.file_infos
            .iter()
            .enumerate()
            .filter_map(|(id, f)| {
                let name = f
                    .relative_filename
                    .file_name()?
                    .to_string_lossy()
                    .chars()
                    .map(|c| {
                        if c.is_control()
                            || ['/', '\\', ':', '*', '?', '"', '<', '>', '|'].contains(&c)
                        {
                            '_'
                        } else {
                            c
                        }
                    })
                    .collect::<String>();
                let ext = name.rsplit('.').next()?.to_ascii_lowercase();
                let kind = media_kind(&ext)?;
                if f.len == 0 {
                    return None;
                }
                let name = if kind == EntryKind::Video {
                    f.relative_filename.to_string_lossy().replace('\\', "/")
                } else {
                    name
                };
                Some(Entry {
                    id,
                    name,
                    bytes: f.len,
                    kind,
                })
            })
            .collect()
    })?;
    Ok(Active {
        session,
        torrent,
        dir,
        entries,
        tasks: Vec::new(),
        playback_tasks: Vec::new(),
    })
}
impl Active {
    async fn select(&mut self, id: usize, events: &Events) -> anyhow::Result<()> {
        let entry = self
            .entries
            .iter()
            .find(|e| e.id == id && e.kind == EntryKind::Video)
            .ok_or_else(|| anyhow::anyhow!("Invalid video selection"))?;
        // Keep downloading the selected movie beyond rqbit's bounded
        // readahead even when the graph pauses. Active readers still get priority.
        self.session
            .update_only_files(&self.torrent, &[id].into())
            .await?;
        let (url, server) = start_server(self.torrent.clone(), id, entry.bytes).await?;
        for task in self.playback_tasks.drain(..) {
            task.abort();
        }
        self.playback_tasks.push(server);
        events.send(Event::PlaybackReady {
            id,
            url,
            bytes: entry.bytes,
        });
        let torrent = self.torrent.clone();
        let api = Api::new(self.session.clone(), None);
        let events = events.clone();
        self.playback_tasks.push(tokio::spawn(async move {
            let total = torrent.with_metadata(|m| m.file_infos[id].len).ok();
            let mut downloaded = 0;
            let mut previous = None;
            loop {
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
                    events.send(Event::Error { message });
                    break;
                }
                let bytes_per_second = stats.live.map_or(0, |s| s.download_speed.as_bytes());
                events.send(Event::Progress {
                    id,
                    downloaded,
                    total,
                    bytes_per_second,
                });
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        }));
        Ok(())
    }
    fn subtitle(&mut self, id: usize, events: &Events) -> anyhow::Result<()> {
        let entry = self
            .entries
            .iter()
            .find(|e| e.id == id && e.kind == EntryKind::Subtitle)
            .ok_or_else(|| anyhow::anyhow!("Invalid subtitle selection"))?;
        let torrent = self.torrent.clone();
        // Never use a torrent path as the destination. The sanitized basename
        // lets the native renderer display the actual title and language.
        let folder = self.dir.path().join(format!("caption-{id}"));
        let path = folder.join(&entry.name);
        let events = events.clone();
        self.tasks.retain(|t| !t.is_finished());
        self.tasks.push(tokio::spawn(async move {
            let result = async {
                tokio::fs::create_dir_all(folder).await?;
                let mut src = torrent.stream(id).await?;
                let mut dst = tokio::fs::File::create(&path).await?;
                tokio::io::copy(&mut src, &mut dst).await?;
                dst.sync_all().await?;
                Ok::<(), anyhow::Error>(())
            }
            .await;
            match result {
                Ok(()) => events.send(Event::SubtitleReady { id, path }),
                Err(e) => error(&events, e),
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
    let mut active: Option<Active> = None;
    let mut opening: Option<JoinHandle<anyhow::Result<Active>>> = None;
    loop {
        tokio::select! {
            request=requests.recv()=>{
                if matches!(request,None|Some((_,Request::Open{..}|Request::Http{..}|Request::Cancel))){
                    if let Some(h)=download.take(){h.abort();let _=h.await;}
                    if let Some(h)=opening.take(){h.abort();let _=h.await;}
                    if let Some(a)=active.take(){a.close().await;}
                }
                let Some((generation,request))=request else{break};
                events.generation=generation;
                match request {
                    Request::Http{source,folder,connections}=>{
                        let events=events.clone();
                        download=Some(tokio::spawn(async move{
                            if let Err(e)=http::run(source,folder,connections,events.clone()).await{
                                error(&events,e);
                            }
                        }));
                    }
                    Request::Open{source}=>opening=Some(tokio::spawn(open(source))),
                    Request::Cancel=>events.send(Event::Cancelled),
                    request=>{
                        let Some(a)=active.as_mut() else{error(&events,"No torrent is open");continue};
                        let result=match request{
                            Request::SelectVideo{id}=>a.select(id,&events).await,
                            Request::DownloadSubtitle{id}=>a.subtitle(id,&events),
                            _=>unreachable!(),
                        };
                        if let Err(e)=result{error(&events,e)}
                    }
                }
            }
            result=async{opening.as_mut().unwrap().await},if opening.is_some()=>{
                opening=None;
                match result{
                    Ok(Ok(a))=>{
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
struct HttpState {
    torrent: Arc<ManagedTorrent>,
    id: usize,
    len: u64,
    token: String,
}
async fn start_server(
    torrent: Arc<ManagedTorrent>,
    id: usize,
    len: u64,
) -> anyhow::Result<(String, JoinHandle<()>)> {
    let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
    let addr = listener.local_addr()?;
    let token: String = (0..32)
        .map(|_| format!("{:02x}", rand::random::<u8>()))
        .collect();
    let state = HttpState {
        torrent,
        id,
        len,
        token: token.clone(),
    };
    let app = Router::new()
        .route("/{token}", any(serve_file))
        .with_state(state);
    let task = tokio::spawn(async move {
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
    match s.torrent.stream(s.id).await {
        Ok(mut file) => {
            if file.seek(std::io::SeekFrom::Start(start)).await.is_ok() {
                b.body(Body::from_stream(ReaderStream::new(file.take(count))))
                    .unwrap()
            } else {
                Response::builder().status(500).body(Body::empty()).unwrap()
            }
        }
        Err(_) => Response::builder().status(500).body(Body::empty()).unwrap(),
    }
}

#[cfg(test)]
mod torrent {
    use super::*;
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
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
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
        let (url, task) = start_server(torrent.clone(), 0, data.len() as u64).await?;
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
