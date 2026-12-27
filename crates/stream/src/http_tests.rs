use crate::{Event, Request, StreamService, parse_range};
use axum::{
    Router,
    body::Body,
    extract::State,
    http::{HeaderMap, Response, header},
    routing::get,
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering::*},
    },
    time::Duration,
};

struct Origin {
    data: Vec<u8>,
    range: bool,
    requests: AtomicUsize,
    active: AtomicUsize,
    peak: AtomicUsize,
}
async fn origin(State(s): State<Arc<Origin>>, headers: HeaderMap) -> Response<Body> {
    s.requests.fetch_add(1, SeqCst);
    let count = s.active.fetch_add(1, SeqCst) + 1;
    s.peak.fetch_max(count, SeqCst);
    tokio::time::sleep(Duration::from_millis(45)).await;
    s.active.fetch_sub(1, SeqCst);
    let len = s.data.len() as u64;
    let r = Response::builder()
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_TYPE, "video/mp4");
    if s.range {
        let (a, b) = parse_range(headers[header::RANGE].to_str().unwrap(), len).unwrap();
        r.status(206)
            .header(header::CONTENT_RANGE, format!("bytes {a}-{b}/{len}"))
            .body(Body::from(s.data[a as usize..=b as usize].to_vec()))
            .unwrap()
    } else {
        r.body(Body::from(s.data.clone())).unwrap()
    }
}
async fn check(ranged: bool, connections: usize) -> anyhow::Result<()> {
    let s = Arc::new(Origin {
        data: (0..10 * 1024 * 1024 + 176)
            .map(|n| (n % 251) as u8)
            .collect(),
        range: ranged,
        requests: 0.into(),
        active: 0.into(),
        peak: 0.into(),
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let source = format!("http://{}/demo.mp4?token=secret", listener.local_addr()?);
    let app = Router::new()
        .route("/demo.mp4", get(origin))
        .with_state(s.clone());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let temp = tempfile::tempdir()?;
    std::fs::write(temp.path().join("demo.mp4"), b"existing")?;
    let service = StreamService::new();
    service.send(Request::Http {
        source,
        folder: temp.path().into(),
        connections,
    });
    let mut playback = None;
    let mut completed = false;
    let mut progress = false;
    tokio::time::timeout(Duration::from_secs(15), async {
        loop {
            match service.poll() {
                Some(Event::HttpReady {
                    url,
                    name,
                    total,
                    ranged: actual,
                }) => {
                    assert_eq!(name, "demo.mp4");
                    assert_eq!(actual, ranged);
                    assert_eq!(total, Some(s.data.len() as u64));
                    let res = reqwest::Client::new()
                        .get(&url)
                        .header(header::RANGE, "bytes=9612345-9678901")
                        .send()
                        .await
                        .unwrap();
                    assert_eq!(res.status(), 206);
                    assert_eq!(
                        res.bytes().await.unwrap().as_ref(),
                        &s.data[9612345..=9678901]
                    );
                    playback = Some(url);
                }
                Some(Event::Progress {
                    downloaded, total, ..
                }) if Some(downloaded) == total => progress = true,
                Some(Event::Saved { path }) => {
                    assert_eq!(std::fs::read(path).unwrap(), s.data);
                    completed = true;
                    break;
                }
                Some(Event::Error { message }) => panic!("{message}"),
                _ => tokio::time::sleep(Duration::from_millis(10)).await,
            }
        }
    })
    .await?;
    assert!(completed && progress);
    assert_eq!(std::fs::read(temp.path().join("demo.mp4"))?, b"existing");
    assert_eq!(
        reqwest::get(playback.unwrap())
            .await?
            .bytes()
            .await?
            .as_ref(),
        s.data
    );
    if ranged {
        assert_eq!(s.peak.load(SeqCst), connections);
        assert_eq!(s.requests.load(SeqCst), 12);
    } else {
        assert_eq!(s.requests.load(SeqCst), 1);
    }
    service.shutdown();
    server.abort();
    Ok(())
}
#[tokio::test]
async fn playback_http_default_parallelism_and_seek() -> anyhow::Result<()> {
    check(true, 8).await
}
#[tokio::test]
async fn playback_http_configured_parallelism() -> anyhow::Result<()> {
    check(true, 3).await
}
#[tokio::test]
async fn playback_http_ignored_range_reuses_original_response() -> anyhow::Result<()> {
    check(false, 8).await
}
