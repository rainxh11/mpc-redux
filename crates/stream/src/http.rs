//! Direct HTTP transfers share the same loopback playback contract as torrents.
use super::{Event, Events, Span, parse_range};
use anyhow::{Context, Result, ensure};
use axum::{
    Router,
    body::{Body, Bytes},
    extract::State,
    http::{HeaderMap, Method, Response, StatusCode, header},
    routing::any,
};
use reqwest::{Client, Url};
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt},
    sync::watch,
    task::JoinSet,
};

const BLOCK: u64 = 1024 * 1024;
pub const DEFAULT_CONNECTIONS: usize = 8;
pub const MAX_CONNECTIONS: usize = 32;

#[derive(Default)]
struct Map {
    // Disjoint, sorted half-open ranges. Publish only after the disk write.
    ranges: BTreeMap<u64, u64>,
    downloaded: u64,
    want: Option<u64>,
    complete: bool,
}
impl Map {
    fn add(&mut self, mut start: u64, mut end: u64) {
        self.downloaded += end - start;
        if let Some((&prev, &stop)) = self.ranges.range(..start).next_back()
            && stop == start
        {
            self.ranges.remove(&prev);
            start = prev;
        }
        if let Some(next) = self.ranges.remove(&end) {
            end = next;
        }
        self.ranges.insert(start, end);
    }
    fn available(&self, at: u64) -> u64 {
        self.ranges
            .range(..=at)
            .next_back()
            .map_or(0, |(_, end)| end.saturating_sub(at))
    }
}
struct Cache {
    map: Mutex<Map>,
    path: Mutex<PathBuf>,
    total: Option<u64>,
    changed: watch::Sender<()>,
    mime: String,
}
// Aborting an Axum listener does not terminate established connections.
// Wake any decoder blocked on a missing chunk when a transfer is replaced.
struct TransferGuard(Arc<Cache>);
impl Drop for TransferGuard {
    fn drop(&mut self) {
        self.0.map.lock().unwrap().complete = true;
        self.0.changed.send_replace(());
    }
}
impl Cache {
    fn commit(&self, start: u64, end: u64) {
        self.map.lock().unwrap().add(start, end);
        self.changed.send_replace(());
    }
    fn report(&self, events: &Events, rate: u64) {
        let map = self.map.lock().unwrap();
        let spans = map
            .ranges
            .iter()
            .map(|(&start, &end)| Span { start, end })
            .collect();
        events.send(Event::Progress {
            id: 0,
            downloaded: map.downloaded,
            total: self
                .total
                .or_else(|| map.complete.then_some(map.downloaded)),
            swarm: None,
            bytes_per_second: if map.complete { 0 } else { rate },
        });
        events.send(Event::VerifiedSpans { id: 0, spans });
    }
}
async fn playback(
    State(cache): State<Arc<Cache>>,
    method: Method,
    headers: HeaderMap,
) -> Response<Body> {
    if method != Method::GET && method != Method::HEAD {
        return Response::builder().status(405).body(Body::empty()).unwrap();
    }
    let mut response = Response::builder()
        .header(header::CONTENT_TYPE, &cache.mime)
        .header(header::CACHE_CONTROL, "no-store");
    // A sequential, chunked origin has no length until EOF. New decoder
    // requests can seek as soon as the download is complete.
    let total = cache.total.or_else(|| {
        let map = cache.map.lock().unwrap();
        map.complete.then_some(map.downloaded)
    });
    let (mut at, end) = if let Some(total) = total {
        response = response.header(header::ACCEPT_RANGES, "bytes");
        if let Some(field) = headers.get(header::RANGE) {
            let Some((a, z)) = field.to_str().ok().and_then(|r| parse_range(r, total)) else {
                return response
                    .status(416)
                    .header(header::CONTENT_RANGE, format!("bytes */{total}"))
                    .body(Body::empty())
                    .unwrap();
            };
            response = response
                .status(206)
                .header(header::CONTENT_RANGE, format!("bytes {a}-{z}/{total}"))
                .header(header::CONTENT_LENGTH, z - a + 1);
            (a, z + 1)
        } else {
            response = response.header(header::CONTENT_LENGTH, total);
            (0, total)
        }
    } else {
        (0, u64::MAX)
    };
    if method == Method::HEAD {
        return response.body(Body::empty()).unwrap();
    }
    let Ok(file) = std::fs::File::open(&*cache.path.lock().unwrap()) else {
        return Response::builder().status(503).body(Body::empty()).unwrap();
    };
    let mut changed = cache.changed.subscribe();
    let body = async_stream::try_stream! {
        let mut file=tokio::fs::File::from_std(file);
        file.seek(std::io::SeekFrom::Start(at)).await?;
        while at<end{
            changed.borrow_and_update();
            let (n,done)={
                let mut map=cache.map.lock().unwrap();
                let n=map.available(at).min(end-at).min(128*1024);
                if n==0{map.want=Some(at/BLOCK);}
                (n,map.complete)
            };
            if n==0{
                if done || changed.changed().await.is_err(){break}
                continue
            }
            let mut buf=vec![0;n as usize];
            file.read_exact(&mut buf).await?;
            at+=n;
            yield Bytes::from(buf);
        }
    };
    fn stream(
        s: impl futures_util::Stream<Item = std::io::Result<Bytes>> + Send + 'static,
    ) -> Body {
        Body::from_stream(s)
    }
    response.body(stream(body)).unwrap()
}

fn filename(url: &Url) -> String {
    let name = url
        .path_segments()
        .and_then(|mut s| s.next_back())
        .unwrap_or("video");
    let clean = name
        .chars()
        .filter(|c| !c.is_control() && !"/\\:*?\"<>|".contains(*c))
        .take(150)
        .collect::<String>();
    let clean = clean.trim_matches([' ', '.']);
    let ext = Path::new(clean)
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !matches!(
        ext.as_str(),
        "mp4"
            | "mkv"
            | "m4v"
            | "webm"
            | "avi"
            | "mov"
            | "ts"
            | "m2ts"
            | "flv"
            | "mpg"
            | "mpeg"
            | "wmv"
            | "ogm"
            | "ogv"
            | "mxf"
            | "vob"
            | "mp3"
            | "flac"
            | "wav"
            | "m4a"
            | "aac"
            | "ogg"
    ) {
        return "video.media".into();
    }
    let base = clean.split('.').next().unwrap_or("").to_ascii_uppercase();
    if matches!(base.as_str(), "AUX" | "CON" | "PRN" | "NUL")
        || base.starts_with("COM")
        || base.starts_with("LPT")
    {
        format!("_{clean}")
    } else {
        clean.into()
    }
}

fn finish(file: tempfile::NamedTempFile, folder: &Path, name: &str) -> Result<PathBuf> {
    let path = Path::new(name);
    let stem = path.file_stem().unwrap().to_string_lossy();
    let ext = path
        .extension()
        .context("Missing media file extension")?
        .to_string_lossy();
    let mut file = file;
    for i in 0..10000 {
        let dest = folder.join(if i == 0 {
            name.to_string()
        } else {
            format!("{stem} ({i}).{ext}")
        });
        match file.persist_noclobber(&dest) {
            Ok(_) => return Ok(dest),
            Err(err) if err.error.kind() == std::io::ErrorKind::AlreadyExists => file = err.file,
            Err(err) => return Err(err.error.into()),
        }
    }
    anyhow::bail!("Too many files with this name")
}

fn check_encoding(res: &reqwest::Response) -> Result<()> {
    ensure!(
        res.headers()
            .get_all(header::CONTENT_ENCODING)
            .iter()
            .all(|v| v.as_bytes().eq_ignore_ascii_case(b"identity")),
        "The server sent encoded data instead of the requested media bytes"
    );
    Ok(())
}

type Validator = (header::HeaderName, header::HeaderValue);

async fn download_piece(
    client: Client,
    url: Url,
    validator: Option<Validator>,
    cache: Arc<Cache>,
    piece: u64,
) -> Result<u64> {
    let total = cache.total.unwrap();
    let start = piece * BLOCK;
    let end = (start + BLOCK).min(total);
    let expected = format!("bytes {start}-{}/{total}", end - 1);
    let path = cache.path.lock().unwrap().clone();
    let mut file = tokio::fs::OpenOptions::new().write(true).open(path).await?;
    // A block becomes readable only after one complete, validated response.
    // Retry in the same worker slot and overwrite any unpublished prefix.
    let mut delays = [Duration::from_millis(250), Duration::from_secs(1)].into_iter();
    'attempt: loop {
        let mut req = client
            .get(url.clone())
            .header(header::RANGE, format!("bytes={start}-{}", end - 1));
        if let Some((_, value)) = &validator {
            req = req.header(header::IF_RANGE, value.clone());
        }
        let mut res = match req.send().await {
            Ok(res) => res,
            Err(e) => {
                if (e.is_connect() || e.is_timeout() || e.is_request())
                    && let Some(delay) = delays.next()
                {
                    tokio::time::sleep(delay).await;
                    continue;
                }
                return Err(e.into());
            }
        };
        if matches!(res.status().as_u16(), 408 | 500 | 502 | 503 | 504)
            && !res.headers().contains_key(header::RETRY_AFTER)
            && let Some(delay) = delays.next()
        {
            drop(res);
            tokio::time::sleep(delay).await;
            continue;
        }
        res.error_for_status_ref()?;
        check_encoding(&res)?;
        ensure!(
            res.status() == StatusCode::PARTIAL_CONTENT
                && res
                    .headers()
                    .get(header::CONTENT_RANGE)
                    .is_some_and(|v| v == expected.as_str()),
            "The server changed the file or returned an unexpected range"
        );
        if let Some((key, value)) = &validator {
            ensure!(
                res.headers().get_all(key).iter().all(|v| v == value),
                "The file changed during download. Open the link again."
            );
        }
        file.seek(std::io::SeekFrom::Start(start)).await?;
        let mut pos = start;
        loop {
            let bytes = match res.chunk().await {
                Ok(Some(bytes)) => bytes,
                Ok(None) if pos == end => break,
                result => {
                    if let Some(delay) = delays.next() {
                        drop(res);
                        tokio::time::sleep(delay).await;
                        continue 'attempt;
                    }
                    result?;
                    anyhow::bail!("Incomplete range response");
                }
            };
            pos += bytes.len() as u64;
            ensure!(pos <= end, "Range response exceeded requested size");
            file.write_all(&bytes).await?;
        }
        file.flush().await?;
        cache.commit(start, end);
        return Ok(piece);
    }
}

async fn ranges(
    client: Client,
    url: Url,
    validator: Option<Validator>,
    cache: Arc<Cache>,
    connections: usize,
) -> Result<()> {
    let total = cache.total.unwrap();
    let count = total.div_ceil(BLOCK);
    let mut next = 0;
    let mut jobs = JoinSet::new();
    let mut busy = HashSet::new();
    loop {
        while jobs.len() < connections {
            let piece = {
                let mut map = cache.map.lock().unwrap();
                let want = map
                    .want
                    .take()
                    .filter(|p| *p < count && !busy.contains(p) && map.available(*p * BLOCK) == 0);
                if let Some(p) = want {
                    p
                } else {
                    while next < count && (busy.contains(&next) || map.available(next * BLOCK) > 0)
                    {
                        next += 1;
                    }
                    if next >= count {
                        break;
                    }
                    next += 1;
                    next - 1
                }
            };
            busy.insert(piece);
            jobs.spawn(download_piece(
                client.clone(),
                url.clone(),
                validator.clone(),
                cache.clone(),
                piece,
            ));
        }
        let Some(job) = jobs.join_next().await else {
            break;
        };
        busy.remove(&job??);
    }
    Ok(())
}

async fn sequential(mut res: reqwest::Response, cache: Arc<Cache>) -> Result<()> {
    let path = cache.path.lock().unwrap().clone();
    let mut file = tokio::fs::OpenOptions::new().write(true).open(path).await?;
    let mut pos = 0;
    while let Some(bytes) = res.chunk().await? {
        file.write_all(&bytes).await?;
        file.flush().await?;
        cache.commit(pos, pos + bytes.len() as u64);
        pos += bytes.len() as u64;
    }
    ensure!(
        pos > 0 && cache.total.is_none_or(|len| len == pos),
        "Incomplete download"
    );
    Ok(())
}

pub(super) async fn run(
    source: String,
    folder: PathBuf,
    connections: usize,
    events: Events,
) -> Result<()> {
    let mut headers = HeaderMap::new();
    headers.insert(
        header::ACCEPT_ENCODING,
        header::HeaderValue::from_static("identity"),
    );
    let client = Client::builder()
        .default_headers(headers)
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(45))
        .user_agent(concat!("MPC-REDUX/", env!("CARGO_PKG_VERSION")))
        .http1_only()
        .build()?;
    // A 200 response is already the sequential transfer. Reuse it, including for
    // signed or single-use URLs. Do not trust an Accept-Ranges advertisement.
    let mut probe = client
        .get(&source)
        .header(header::RANGE, "bytes=0-0")
        .send()
        .await?;
    if matches!(probe.status().as_u16(), 400 | 405 | 416 | 501) {
        probe = client.get(&source).send().await?;
    }
    let mut probe = probe.error_for_status()?;
    let url = probe.url().clone();
    let mime = probe
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("application/octet-stream")
        .to_owned();
    if mime.starts_with("text/html") || mime.contains("mpegurl") || mime.contains("dash+xml") {
        events.send(Event::NativeUrl);
        return Ok(());
    }
    check_encoding(&probe)?;
    let ranged = probe.status() == StatusCode::PARTIAL_CONTENT;
    let total = if ranged {
        let len = probe
            .headers()
            .get(header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.strip_prefix("bytes 0-0/"))
            .and_then(|v| v.parse::<u64>().ok())
            .context("Missing or invalid Content-Range")?;
        ensure!(len > 0 && len <= i64::MAX as u64, "Invalid media length");
        Some(len)
    } else {
        ensure!(
            probe.status() == StatusCode::OK && probe.content_length() != Some(0),
            "Empty HTTP response"
        );
        probe.content_length()
    };
    let name = filename(&url);
    tokio::fs::create_dir_all(&folder).await?;
    let file = tempfile::Builder::new()
        .prefix(".canopy-")
        .suffix(".part")
        .tempfile_in(&folder)?;
    let cache = Arc::new(Cache {
        map: Default::default(),
        path: Mutex::new(file.path().into()),
        changed: watch::channel(()).0,
        total,
        mime,
    });
    let _guard = TransferGuard(cache.clone());
    let listener = tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
    let path = format!("/{:032x}", rand::random::<u128>());
    let endpoint = format!("http://{}{path}", listener.local_addr()?);
    let app = Router::new()
        .route(&path, any(playback))
        .with_state(cache.clone());
    let mut tasks = JoinSet::new();
    tasks.spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    events.send(Event::HttpReady {
        url: endpoint,
        name: name.clone(),
        total,
        ranged,
    });
    let progress = cache.clone();
    let notices = events.clone();
    tasks.spawn(async move {
        let mut previous = 0;
        let mut last = Instant::now();
        loop {
            tokio::time::sleep(Duration::from_millis(500)).await;
            let now = progress.map.lock().unwrap().downloaded;
            let speed = ((now - previous) as f64 / last.elapsed().as_secs_f64()) as u64;
            progress.report(&notices, speed);
            previous = now;
            last = Instant::now();
            if progress.map.lock().unwrap().complete {
                break;
            }
        }
    });
    if ranged {
        let validator = probe
            .headers()
            .get(header::ETAG)
            .filter(|v| !v.as_bytes().starts_with(b"W/"))
            .map(|value| (header::ETAG, value.clone()))
            .or_else(|| {
                probe
                    .headers()
                    .get(header::LAST_MODIFIED)
                    .map(|value| (header::LAST_MODIFIED, value.clone()))
            });
        ensure!(
            probe.chunk().await?.is_some_and(|c| c.len() == 1) && probe.chunk().await?.is_none(),
            "Invalid range probe"
        );
        ranges(
            client,
            url,
            validator,
            cache.clone(),
            connections.clamp(1, MAX_CONNECTIONS),
        )
        .await?;
    } else {
        sequential(probe, cache.clone()).await?;
    }
    file.as_file().sync_all()?;
    let saved = {
        let mut path = cache.path.lock().unwrap();
        *path = finish(file, &folder, &name)?;
        path.clone()
    };
    cache.map.lock().unwrap().complete = true;
    cache.changed.send_replace(());
    cache.report(&events, 0);
    events.send(Event::Saved { path: saved });
    // Keep the endpoint alive for subsequent native seeks until cancellation.
    std::future::pending().await
}
