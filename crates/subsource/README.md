# mpc-subsource

Async Rust client for the [SubSource v1 API](https://subsource.net/api-docs). It runs independently of GPUI and the native player. Use a Tokio runtime with I/O and time enabled.

## In MPC-REDUX

1. Create a personal key in the API tab of your SubSource account dashboard.
2. Open **Settings → Subtitles → Online subtitles → SubSource API key**. Paste your key and select **Save**. To remove it, reopen the editor and select **Remove key** with the field empty. The key is stored in Windows Credential Manager.
3. Open a video, then press **D** or choose **Subtitles → Search SubSource…**. An existing D binding takes priority. Edit the suggested title before pressing Search. For a series, a query such as `Breaking Bad S01E02` requests season 1.
4. Choose the movie or season, a language, a release, and finally one file from the ZIP. The native renderer loads that file for the current video. The temporary file is retained for the playback session. To keep a separate copy, use Save subtitles.

Only the search text or title and season, language, pagination parameters and resource IDs are needed. No local video file is uploaded. A new search can reuse a cached response even when the service is unavailable.

## Library use

```rust,no_run
use mpc_subsource::{Client, Error, Search};

async fn example(key: &str) -> Result<(), Error> {
    let client = Client::new(key)?;
    let titles = client.search(Search::from_title("Breaking Bad S01")).await?;
    // In a UI return the choices at each step and resume with the selected ID.
    if let Some(title) = titles.first() {
        let page = client.subtitles(title.movie_id, Some("english"), 1).await?;
        if let Some(release) = page.releases.first() {
            let mut zip = client.download(release.subtitle_id).await?;
            let members = zip.members();
            let bytes = zip.read(0)?;
        }
    }
    Ok(())
}
```

Use `LANGUAGES` for label and slug pairs, or pass any supported language slug. `None` requests all languages. Pages contain up to 50 releases in popular order. A release ID identifies a ZIP, and `files` can be unknown. Use the actual archive member list for selection. Member names are untrusted labels. Never use them as filesystem paths. `read` takes the displayed zero-based position, checks the size and preserves the original bytes.

The archive reader accepts stored and Deflate ZIPs up to 16 MiB and 1,024 entries. It skips encrypted, empty, unsupported, unsafe and oversized members. Each selected file is limited to 8 MiB. Multipart bitmap subtitle pairs are outside this single-file workflow.

## Quota and privacy

All requests are explicit. Typing, loading a video, showing languages, going back, and choosing a file inside an open ZIP require no requests. The key travels in the X-API-Key header and redirects are disabled. A 429 pauses cache misses for the server's numeric Retry-After interval or 60 seconds on the same client. Reuse the client or its clones.

The disk cache is under `%LOCALAPPDATA%\MPC-REDUX\SubSource\responses-v1` on Windows. Use `Client::with_cache` for a different parent directory. Opaque file names separate keys, query parameters, pages and IDs. Successful API responses and ZIPs are stored in their original form, so cached metadata may reveal viewing history. Removing the key leaves the cache in place. Delete the responses-v1 directory to clear it.

| Data | Reuse period |
| --- | --- |
| Title search | 24 hours |
| Release list | 1 hour |
| ZIP | 7 days |

The client serializes lookups across clones, checks freshness on read, replaces files atomically and removes oldest entries above 128 MiB on write. Empty successful results are cached. Invalid or expired entries trigger a new request. Failures are not stored. Disk persistence is best effort if writes fail.

## Verification

Run `cargo test --locked -p mpc-subsource` for the local HTTP and ZIP tests. The ignored `live_season_pack` test uses `SUBSOURCE_API_KEY` and can use three calls on a cold cache. Run it only when live access is intended.

The initial Obscura check of the production homepage stopped at Cloudflare verification. The [beta documentation](https://beta.subsource.net/api-docs) exposed the search form's POST request and the language filter selector. Direct form replay returned HTTP 403. The official API returned 401 without a key, then worked with a personal key for movies, seasons, language pages and a multiple-file ZIP. This crate depends only on the documented API.
