# mpc-stream API

`StreamService::new()` starts background work. `send(&self, request: Request)` queues a request without waiting; `poll(&self) -> Option<Event>` retrieves one pending event without waiting. Dropping the service cancels active work. Requests and events are owned values and can be passed across threads.

- `Request::Archive { path, seconds, cap_mib }` lists local videos through `Event::Opened`. Select one with `Request::SelectVideo` and open the returned `Event::PlaybackReady` endpoint. Members stay in memory.
- `Request::ReleaseArchiveVideo` retires the current member, its buffered bytes and loopback URL while keeping the archive listing available. Use it after a native graph rejection. A decompression error also retires the failed member. The next selection can reuse the original entry IDs.
- `Request::ArchiveDuration { id, ms }` supplies the graph duration once available. The buffer targets the requested seconds at the member’s total average bitrate, subject to the hard cap.
- `Event::Buffered { id, span, capacity }` reports the current archive window as a half-open byte range and the target byte count. Replace the previous range on each update.
- `Event::SubtitleFailed { id, message }` reports a recoverable torrent subtitle failure. The active video stays open.
- `Request::Http { source, folder, connections }` downloads into a partial file under the destination folder. The default is eight connections. The server must confirm byte ranges with HTTP 206 and the requested Content-Range. A full response is reused for sequential transfer.
- `Event::HttpReady { url, name, total, ranged }` opens the seekable local endpoint. Show the fallback warning when `ranged` is false. HTTP progress uses file ID zero. The length may be unknown until EOF.
- `Event::Saved { path }` reports the final path after a successful download. Existing files receive a numeric suffix on collision. `Event::NativeUrl` redirects web pages and adaptive playlists to the existing media engine.
- `Request::ConfigureTorrent(TorrentOptions { folder, keep_hours, limit_kib })` sets the cache root for the next torrent, retention after close (24 hours by default, 0 for immediate cleanup) and live download cap (KiB/s, 0 for unlimited). A torrent and its matching magnet reuse a locked folder keyed by info hash. rqbit verifies existing data on reopen.
- `Request::Open { source: String }` replaces the prior session with a magnet URI, HTTP(S) torrent URL, or local `.torrent` path. Each valid `x.pe` IPv4 or bracketed IPv6 socket address is passed to rqbit once as an initial peer. Tracker order is preserved. The host selects files after metadata arrives, so magnet `so` ranges do not bypass the chooser.
- `Request::SelectVideo { id: usize }`: select an entry from `Event::Opened`.
- `Request::DownloadSubtitle { id: usize }`: download a listed subtitle to a local temporary path.
- `Request::Cancel`: stop and remove the current session.
- `Event::Opened { entries: Vec<Entry> }`: entries have `id: usize`, `name: String`, `bytes: u64`, and `kind: EntryKind` (`Video` or `Subtitle`). IDs are valid only for the current session.
- `Event::PlaybackReady { id: usize, url: String, bytes: u64 }`: the loopback URL is a per-session secret and supports HTTP byte ranges. For torrents, the first 64 KiB (or the entire file if smaller) must be verified before the URL is sent. Archive playback waits for 64 KiB of decoded data or successful completion of a smaller file. The request loop remains available for reselection and cancellation during this wait.
- `Event::VerifiedSpans { id: usize, spans: Vec<Span> }`: `Span { start: u64, end: u64 }` uses file-relative byte offsets, start inclusive and end exclusive.
- `Event::Progress { id, downloaded, total, bytes_per_second, swarm }` reports verified selected-file bytes and the live session download rate. Torrents include `Some(Swarm { upload_bps, seeders, peers })`, with upload bytes per second and separate connected seeder and non-seeder counts. HTTP sends `None`.
- `Event::SubtitleReady { id: usize, path: PathBuf }` supplies the completed file. The path stays the same when reselecting a subtitle within a torrent session. The entry size includes companion bytes. Matching text styles use the full filename plus `.style`. A VobSub index uses the same stem with `.sub` or a fallback `.rar` and any available `.ifo` palette. All companions are in the same directory before delivery.
- `Event::Cancelled` and `Event::Error { message: String }`.

Events may arrive asynchronously. Cancel invalidates all previous IDs, URLs and temporary paths.
Each video selection invalidates queued playback, buffer, progress and selection-error events from earlier selections, including reselection of the same ID.
