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

#[tokio::test]
async fn cancelling_http_closes_waiting_reader_and_removes_partial_file() -> anyhow::Result<()> {
    use futures_util::StreamExt;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let source = format!("http://{}/slow.mp4", listener.local_addr()?);
    let app = Router::new().route(
        "/slow.mp4",
        get(|| async {
            let stream = futures_util::stream::once(async {
                Ok::<_, std::io::Error>(axum::body::Bytes::from_static(b"a"))
            })
            .chain(futures_util::stream::pending());
            Response::builder()
                .header(header::CONTENT_LENGTH, "10")
                .body(Body::from_stream(stream))
                .unwrap()
        }),
    );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let temp = tempfile::tempdir()?;
    let service = StreamService::new();
    service.send(Request::Http {
        source,
        folder: temp.path().into(),
        connections: 8,
    });
    let url = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match service.poll() {
                Some(Event::HttpReady { url, ranged, .. }) => {
                    assert!(!ranged);
                    break url;
                }
                Some(Event::Error { message }) => panic!("{message}"),
                _ => tokio::time::sleep(Duration::from_millis(5)).await,
            }
        }
    })
    .await?;
    let client = reqwest::Client::new();
    let mut private = reqwest::Url::parse(&url)?;
    assert_eq!(private.host_str(), Some("127.0.0.1"));
    private.set_path("/wrong-token");
    assert_eq!(client.get(private).send().await?.status(), 404);
    let mut response = client.get(&url).send().await?;
    assert_eq!(response.status(), 200);
    service.send(Request::Cancel);
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if matches!(service.poll(), Some(Event::Cancelled)) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await?;
    assert!(
        tokio::time::timeout(Duration::from_secs(5), response.chunk())
            .await?
            .is_err()
    );
    assert!(std::fs::read_dir(temp.path())?.next().is_none());
    assert!(
        tokio::time::timeout(Duration::from_secs(5), client.get(url).send())
            .await?
            .is_err()
    );
    service.shutdown();
    server.abort();
    Ok(())
}

#[derive(Clone, Copy)]
enum Fault {
    ChangedEtag,
    Once503,
    Always503,
    ShortBlock,
    EncodedBlock,
}
struct FaultOrigin {
    data: Vec<u8>,
    fault: Fault,
    requests: std::sync::Mutex<std::collections::BTreeMap<u64, usize>>,
}
async fn fault_origin(State(s): State<Arc<FaultOrigin>>, headers: HeaderMap) -> Response<Body> {
    let len = s.data.len() as u64;
    let (a, b) = parse_range(headers[header::RANGE].to_str().unwrap(), len).unwrap();
    assert_eq!(headers[header::ACCEPT_ENCODING], "identity");
    let probe = a == 0 && b == 0;
    let attempt = {
        let mut requests = s.requests.lock().unwrap();
        let count = requests.entry(a).or_default();
        *count += 1;
        *count
    };
    if !probe {
        assert_eq!(headers.get(header::IF_RANGE).unwrap(), "\"original\"");
    }
    if a == 1024 * 1024
        && (matches!(s.fault, Fault::Always503)
            || (matches!(s.fault, Fault::Once503) && attempt == 1))
    {
        return Response::builder().status(503).body(Body::empty()).unwrap();
    }
    let etag = if !probe && matches!(s.fault, Fault::ChangedEtag) {
        "\"changed\""
    } else {
        "\"original\""
    };
    let mut response = Response::builder()
        .status(206)
        .header(header::CONTENT_TYPE, "video/mp4")
        .header(header::ETAG, etag)
        .header(header::CONTENT_RANGE, format!("bytes {a}-{b}/{len}"));
    if !probe && matches!(s.fault, Fault::EncodedBlock) {
        response = response.header(header::CONTENT_ENCODING, "gzip");
    }
    let data = if a == 1024 * 1024 && attempt == 1 && matches!(s.fault, Fault::ShortBlock) {
        vec![0xff; 16384]
    } else {
        s.data[a as usize..=b as usize].to_vec()
    };
    response.body(Body::from(data)).unwrap()
}
async fn fault_transfer(fault: Fault) -> anyhow::Result<()> {
    let s = Arc::new(FaultOrigin {
        data: (0..3 * 1024 * 1024 + 123)
            .map(|n| (n % 251) as u8)
            .collect(),
        fault,
        requests: Default::default(),
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let source = format!("http://{}/fault.mp4?token=private", listener.local_addr()?);
    let app = Router::new()
        .route("/fault.mp4", get(fault_origin))
        .with_state(s.clone());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let temp = tempfile::tempdir()?;
    let service = StreamService::new();
    service.send(Request::Http {
        source,
        folder: temp.path().into(),
        connections: 1,
    });
    let outcome = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            match service.poll() {
                Some(Event::Saved { path }) => break Ok(path),
                Some(Event::Error { message }) => break Err(message),
                _ => tokio::time::sleep(Duration::from_millis(10)).await,
            }
        }
    })
    .await?;
    match fault {
        Fault::ChangedEtag | Fault::EncodedBlock | Fault::Always503 => {
            let message = outcome.expect_err("invalid download must not be saved");
            assert!(!message.contains("token=private"));
            {
                let requests = s.requests.lock().unwrap();
                if matches!(fault, Fault::Always503) {
                    assert!(message.contains("503"));
                    assert_eq!(requests.get(&(1024 * 1024)), Some(&3));
                } else {
                    assert_eq!(requests.get(&0), Some(&2));
                    assert_eq!(requests.len(), 1);
                }
            }
            // The terminal event may arrive just before the worker drops its temp file.
            tokio::time::timeout(Duration::from_secs(5), async {
                while std::fs::read_dir(temp.path()).unwrap().next().is_some() {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await?;
            assert!(!temp.path().join("fault.mp4").exists());
        }
        Fault::Once503 | Fault::ShortBlock => {
            let path =
                outcome.map_err(|e| anyhow::anyhow!("transient failure was not retried: {e}"))?;
            assert_eq!(std::fs::read(path)?, s.data);
            let requests = s.requests.lock().unwrap();
            // Probe and block zero both start at zero; every other successful block is fetched once.
            assert_eq!(requests.get(&0), Some(&2));
            assert_eq!(requests.get(&(1024 * 1024)), Some(&2));
            assert_eq!(requests.get(&(2 * 1024 * 1024)), Some(&1));
            assert_eq!(requests.get(&(3 * 1024 * 1024)), Some(&1));
        }
    }
    service.shutdown();
    server.abort();
    Ok(())
}
#[tokio::test]
async fn http_changed_etag_fails_closed_and_cleans_up() -> anyhow::Result<()> {
    fault_transfer(Fault::ChangedEtag).await
}
#[tokio::test]
async fn http_transient_block_failure_retries_only_that_block() -> anyhow::Result<()> {
    fault_transfer(Fault::Once503).await
}

#[tokio::test]
async fn short_block_is_overwritten_before_it_becomes_readable() -> anyhow::Result<()> {
    fault_transfer(Fault::ShortBlock).await
}

#[tokio::test]
async fn persistent_failure_stops_after_two_retries_and_hides_signed_url() -> anyhow::Result<()> {
    fault_transfer(Fault::Always503).await
}

#[tokio::test]
async fn encoded_block_is_rejected_without_retry() -> anyhow::Result<()> {
    fault_transfer(Fault::EncodedBlock).await
}

#[tokio::test]
async fn completed_chunked_download_serves_ranges_and_length() -> anyhow::Result<()> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let source = format!("http://{}/mp4", listener.local_addr()?);
    let app = Router::new().route(
        "/mp4",
        get(|| async {
            Body::from_stream(futures_util::stream::iter([
                Ok::<_, std::io::Error>("01234"),
                Ok("56789"),
            ]))
        }),
    );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let temp = tempfile::tempdir()?;
    let service = StreamService::new();
    service.send(Request::Http {
        source,
        folder: temp.path().into(),
        connections: 8,
    });
    let mut url = None;
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match service.poll() {
                Some(Event::HttpReady {
                    url: endpoint,
                    ranged,
                    total,
                    ..
                }) => {
                    assert!(!ranged && total.is_none());
                    url = Some(endpoint);
                }
                Some(Event::Saved { path }) => {
                    assert_eq!(path, temp.path().join("video.media"));
                    break;
                }
                Some(Event::Error { message }) => panic!("{message}"),
                _ => tokio::time::sleep(Duration::from_millis(5)).await,
            }
        }
    })
    .await?;
    let client = reqwest::Client::new();
    let url = url.unwrap();
    let part = client
        .get(&url)
        .header(header::RANGE, "bytes=3-6")
        .send()
        .await?;
    assert_eq!(part.status(), 206);
    assert_eq!(part.headers()[header::CONTENT_RANGE], "bytes 3-6/10");
    assert_eq!(&part.bytes().await?[..], b"3456");
    let head = client.head(&url).send().await?;
    assert_eq!(head.headers()[header::CONTENT_LENGTH], "10");
    assert_eq!(head.headers()[header::ACCEPT_RANGES], "bytes");
    service.shutdown();
    server.abort();
    Ok(())
}
