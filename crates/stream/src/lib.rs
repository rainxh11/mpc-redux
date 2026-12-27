use axum::{
    Router,
    body::Body,
    extract::{Path, State},
    http::{HeaderMap, Method, Response, StatusCode, header},
    routing::any,
};
use librqbit::{AddTorrent, AddTorrentOptions, Api, ManagedTorrent, Session};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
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
    Open { source: String },
    SelectVideo { id: usize },
    DownloadSubtitle { id: usize },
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
    Opened { entries: Vec<Entry> },
    PlaybackReady { id: usize, url: String, bytes: u64 },
    VerifiedSpans { id: usize, spans: Vec<Span> },
    SubtitleReady { id: usize, path: PathBuf },
    Cancelled,
    Error { message: String },
}

pub struct StreamService {
    tx: async_mpsc::UnboundedSender<Request>,
    rx: Mutex<mpsc::Receiver<Event>>,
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
        std::thread::spawn(move || {
            match tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .worker_threads(2)
                .build()
            {
                Ok(runtime) => runtime.block_on(run(requests, events)),
                Err(e) => {
                    let _ = events.send(Event::Error {
                        message: e.to_string(),
                    });
                }
            }
        });
        Self {
            tx,
            rx: Mutex::new(rx),
        }
    }
    pub fn send(&self, request: Request) {
        let _ = self.tx.send(request);
    }
    pub fn poll(&self) -> Option<Event> {
        self.rx.lock().ok()?.try_recv().ok()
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
fn error(events: &mpsc::Sender<Event>, e: impl std::fmt::Display) {
    let _ = events.send(Event::Error {
        message: e.to_string(),
    });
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
                let kind = match ext.as_str() {
                    "mkv" | "mp4" | "avi" | "mov" | "webm" | "m4v" | "ts" | "mpg" | "mpeg"
                    | "wmv" => EntryKind::Video,
                    "srt" | "ass" | "ssa" | "vtt" | "sub" => EntryKind::Subtitle,
                    _ => return None,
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
async fn run(mut requests: async_mpsc::UnboundedReceiver<Request>, events: mpsc::Sender<Event>) {
    let mut active: Option<Active> = None;
    let mut opening: Option<JoinHandle<anyhow::Result<Active>>> = None;
    loop {
        tokio::select! {
            req = requests.recv() => match req {
                Some(Request::Open { source }) => {
                    if let Some(h) = opening.take() { h.abort(); let _ = h.await; }
                    if let Some(a) = active.take() { a.close().await; }
                    opening = Some(tokio::spawn(open(source)));
                }
                Some(Request::Cancel) | None => {
                    if let Some(h) = opening.take() { h.abort(); let _ = h.await; }
                    if let Some(a) = active.take() { a.close().await; }
                    if req.is_none() { break; }
                    let _ = events.send(Event::Cancelled);
                }
                Some(Request::SelectVideo { id }) => if let Some(a) = active.as_mut() {
                    match a.entries.iter().find(|e| e.id == id && e.kind == EntryKind::Video).cloned() {
                        Some(entry) => match start_server(a.torrent.clone(), id, entry.bytes).await {
                            Ok((url, task)) => { for t in a.playback_tasks.drain(..) { t.abort(); } a.playback_tasks.push(task); let _ = events.send(Event::PlaybackReady { id, url, bytes: entry.bytes });
                                let torrent = a.torrent.clone(); let api = Api::new(a.session.clone(), None); let ev = events.clone();
                                a.playback_tasks.push(tokio::spawn(async move { let mut previous: Option<Vec<Span>> = None; loop { if let Ok((bits, _)) = api.api_dump_haves(torrent.id().into()) { if let Ok(spans) = torrent.with_metadata(|m| { let f = &m.file_infos[id]; let plen = m.lengths().default_piece_length() as u64; let mut spans: Vec<Span> = Vec::new(); for p in f.piece_range.clone() { if bits.get(p as usize).is_some_and(|b| *b) { let start = (p as u64 * plen).saturating_sub(f.offset_in_torrent).min(f.len); let end = ((p as u64 + 1) * plen).saturating_sub(f.offset_in_torrent).min(f.len); if let Some(last) = spans.last_mut() { if last.end == start { last.end = end; continue; } } if start < end { spans.push(Span { start, end }); } } } spans }) { if previous.as_ref() != Some(&spans) { previous = Some(spans.clone()); let _ = ev.send(Event::VerifiedSpans { id, spans }); } } } tokio::time::sleep(Duration::from_secs(1)).await; } }));
                            }, Err(e) => error(&events, e)
                        }, None => error(&events, "invalid video id")
                    }
                } else { error(&events, "no torrent is open"); },
                Some(Request::DownloadSubtitle { id }) => if let Some(a) = active.as_mut() {
                    if let Some(entry) = a.entries.iter().find(|e| e.id == id && e.kind == EntryKind::Subtitle).cloned() {
                        let torrent = a.torrent.clone(); let extension = entry.name.rsplit('.').next().unwrap_or("sub"); let path = a.dir.path().join(format!("subtitle-{id}.{extension}")); let ev = events.clone();
                        a.tasks.push(tokio::spawn(async move { let result = async { let mut src = torrent.stream(id).await?; let mut dst = tokio::fs::File::create(&path).await?; tokio::io::copy(&mut src, &mut dst).await?; Ok::<(), anyhow::Error>(()) }.await; match result { Ok(()) => { let _ = ev.send(Event::SubtitleReady { id, path }); }, Err(e) => error(&ev, e) } }));
                    } else { error(&events, "invalid subtitle id"); }
                } else { error(&events, "no torrent is open"); },
            },
            result = async { opening.as_mut().unwrap().await }, if opening.is_some() => {
                opening = None;
                match result { Ok(Ok(a)) => { let _ = events.send(Event::Opened { entries: a.entries.clone() }); active = Some(a); }, Ok(Err(e)) => error(&events, format!("{e:#}")), Err(e) => error(&events, e) }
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
        let (url, task) = start_server(torrent.clone(), 0, data.len() as u64).await?;
        let addr_and_path = url.strip_prefix("http://").unwrap();
        let (addr, path) = addr_and_path.split_once('/').unwrap();
        let mut socket = tokio::net::TcpStream::connect(addr).await?;
        socket.write_all(format!("GET /{path} HTTP/1.1\r\nHost: {addr}\r\nRange: bytes=22222-33333\r\nConnection: close\r\n\r\n").as_bytes()).await?;
        let mut response = Vec::new();
        tokio::time::timeout(Duration::from_secs(15), socket.read_to_end(&mut response)).await??;
        let split = response.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
        assert!(String::from_utf8_lossy(&response[..split]).contains("206 Partial Content"));
        assert_eq!(&response[split..], &data[22222..=33333]);
        task.abort();
        downloader.stop().await;
        session.stop().await;
        Ok(())
    }
}
