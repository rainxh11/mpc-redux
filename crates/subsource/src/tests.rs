use super::*;
use std::io::{Cursor, Write};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[test]
fn season_search_retains_non_episode_titles() {
    let search = Search::from_title("Breaking Bad S01E02 1080p");
    assert_eq!(search.text, "Breaking Bad");
    assert_eq!(search.season, Some(1));
    assert!(matches!(search.kind, Some(Kind::Series)));
    assert_eq!(Search::from_title("Dark s03").season, Some(3));
    assert_eq!(Search::from_title("Star Wars").text, "Star Wars");
    assert_eq!(Search::from_title("US01").season, None);
}

fn pack(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, bytes) in files {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

#[test]
fn safe_selection_preserves_bytes_and_order() {
    let raw = b"\xff\xfeA\0";
    let mut zip = Archive::open(pack(&[
        ("ad.exe", b"bad"),
        ("../escape.srt", b"bad"),
        ("D:\\bad.srt", b"bad"),
        ("empty.srt", b""),
        ("a/01.SRT", b"first"),
        ("b/01.SRT", raw),
    ]))
    .unwrap();
    assert_eq!(zip.members().len(), 2);
    assert_eq!(zip.members()[1].name, "b/01.SRT");
    assert_eq!(zip.read(1).unwrap(), raw);
    assert_eq!(zip.read(0).unwrap(), b"first");
    assert!(matches!(zip.read(2), Err(Error::InvalidSelection)));
    assert!(matches!(
        Archive::open(pack(&[("foo.zip", b"x")])),
        Err(Error::NoSubtitles)
    ));
    assert!(Archive::open(b"HTML".to_vec()).is_err());
}

#[test]
fn reject_invalid_key_and_oversize() {
    assert!(matches!(Client::new(" "), Err(Error::Key)));
    assert!(matches!(Client::new("a\nb"), Err(Error::Key)));
    assert!(matches!(
        Archive::open(vec![0; archive::ZIP_LIMIT + 1]),
        Err(Error::Limit(_))
    ));
    assert!(matches!(
        Archive::open(pack(&[("huge.srt", &vec![1; 8 * 1024 * 1024 + 1])])),
        Err(Error::NoSubtitles)
    ));
}

const SEARCH_DATA: &[u8] = br#"{"success":true,"data":[{"movieId":8,"title":"A & B","type":"tvseries","season":2},{"movieId":8,"title":"B","type":"tvseries"}]}"#;
const PAGE_DATA: &[u8] = br#"{"success":true,"data":[{"subtitleId":55,"movieId":8,"language":"arabic","files":null,"releaseInfo":["HD"]}],"pagination":{"page":2,"pages":2,"total":51,"limit":50}}"#;

async fn server(replies: Vec<(u16, Vec<u8>)>) -> (String, tokio::task::JoinHandle<Vec<String>>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        let mut requests = Vec::new();
        for (code, body) in replies {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut buf = Vec::new();
            while !buf.ends_with(b"\r\n\r\n") {
                buf.push(stream.read_u8().await.unwrap());
            }
            requests.push(String::from_utf8(buf).unwrap());
            let header = format!(
                "HTTP/1.1 {code} Result\r\nRetry-After: 31\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
                body.len()
            );
            stream.write_all(header.as_bytes()).await.unwrap();
            stream.write_all(&body).await.unwrap();
        }
        requests
    });
    (url, task)
}

fn local(base: &str, dir: &tempfile::TempDir) -> Client {
    let mut c = Client::with_cache("test-only", dir.path().into()).unwrap();
    c.base = base.into();
    c
}

#[tokio::test]
async fn full_flow_survives_restart_without_network() {
    let dir = tempfile::tempdir().unwrap();
    let (url, task) = server(vec![
        (200, SEARCH_DATA.into()),
        (200, PAGE_DATA.into()),
        (200, pack(&[("a.srt", b"first"), ("z.ass", b"second")])),
    ])
    .await;
    let query = Search {
        text: " A & B ",
        kind: Some(Kind::Series),
        season: Some(2),
        year: None,
    };
    for _ in 0..2 {
        let c = local(&url, &dir);
        let (first, second) = tokio::join!(c.search(query), c.search(query));
        assert_eq!(first.unwrap().len(), 1);
        let id = second.unwrap()[0].movie_id;
        let page = c.subtitles(id, Some("Arabic"), 2).await.unwrap();
        assert_eq!(page.pagination.total, 51);
        let mut archive = c.download(page.releases[0].subtitle_id).await.unwrap();
        assert_eq!(archive.read(1).unwrap(), b"second");
    }
    let requests = task.await.unwrap();
    assert!(requests[0].contains("searchType=text&q=A+%26+B&type=series&season=2"));
    assert!(
        requests[1].contains("/subtitles?movieId=8&page=2&limit=50&sort=popular&language=arabic")
    );
    assert!(requests[2].starts_with("GET /subtitles/55/download "));
    for r in requests {
        assert!(r.to_lowercase().contains("x-api-key: test-only"));
        assert!(!r.lines().next().unwrap().contains("test-only"));
    }
}

#[tokio::test]
async fn failures_are_not_cached_and_rate_limit_blocks_new_requests() {
    let dir = tempfile::tempdir().unwrap();
    let (url, task) = server(vec![
        (401, vec![]),
        (200, br#"{"success":false}"#.to_vec()),
        (200, b"invalid".to_vec()),
        (429, vec![]),
    ])
    .await;
    let c = local(&url, &dir);
    let q = Search {
        text: "test",
        ..Default::default()
    };
    assert!(matches!(c.search(q).await, Err(Error::Key)));
    assert!(matches!(c.search(q).await, Err(Error::Rejected)));
    assert!(matches!(c.search(q).await, Err(Error::Json(_))));
    assert!(
        matches!(c.search(q).await,Err(Error::RateLimited{retry_after:Some(t)}) if t.as_secs()==31)
    );
    assert!(matches!(
        c.download(4).await,
        Err(Error::RateLimited { .. })
    ));
    assert_eq!(task.await.unwrap().len(), 4);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[tokio::test]
async fn bad_cache_entry_is_repaired_and_empty_results_are_cached() {
    let dir = tempfile::tempdir().unwrap();
    let empty = br#"{"success":true,"data":[]}"#;
    let (url, task) = server(vec![(200, SEARCH_DATA.into()), (200, empty.to_vec())]).await;
    let c = local(&url, &dir);
    let query = Search {
        text: "A",
        ..Default::default()
    };
    assert_eq!(c.search(query).await.unwrap().len(), 1);
    let file = std::fs::read_dir(dir.path().join("responses-v1"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    std::fs::write(&file, b"incomplete").unwrap();
    assert!(c.search(query).await.unwrap().is_empty());
    assert_eq!(task.await.unwrap().len(), 2);
    assert!(local(&url, &dir).search(query).await.unwrap().is_empty());
    assert_eq!(std::fs::read(file).unwrap(), empty);
}

#[tokio::test]
#[ignore = "Uses the caller's SubSource API quota"]
async fn live_season_pack() {
    let c = Client::with_cache(
        &std::env::var("SUBSOURCE_API_KEY").unwrap(),
        std::env::var_os("SUBSOURCE_TEST_CACHE")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("mpc-subsource-tests")),
    )
    .unwrap();
    let titles = c
        .search(Search {
            text: "Breaking Bad",
            kind: Some(Kind::Series),
            season: Some(1),
            year: None,
        })
        .await
        .unwrap();
    let t = titles
        .iter()
        .find(|t| t.title == "Breaking Bad" && t.season == Some(1))
        .unwrap();
    let page = c.subtitles(t.movie_id, Some("english"), 1).await.unwrap();
    assert!(page.releases.iter().all(|r| r.language == "english"));
    let r = page
        .releases
        .iter()
        .find(|r| r.files.unwrap_or(0) > 1)
        .unwrap();
    let mut zip = c.download(r.subtitle_id).await.unwrap();
    let chosen = zip.read(1).unwrap();
    assert!(!chosen.is_empty());
    println!(
        "{} titles, {} releases, ZIP {} has {} members, second member {} bytes",
        titles.len(),
        page.pagination.total,
        r.subtitle_id,
        zip.members().len(),
        chosen.len()
    );
}
