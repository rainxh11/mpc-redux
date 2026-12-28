use std::{
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
};
use tokio::sync::{Mutex as AsyncMutex, Notify};

const CHUNK: usize = 64 * 1024;
type Decoder =
    dyn Fn(&Path, usize, &mut dyn FnMut(&[u8]) -> bool) -> anyhow::Result<()> + Send + Sync;

// A growing contiguous deque can hold both its old and new allocations during a
// resize. Reserve only page slots up front. The byte pages are allocated lazily,
// and never total more than the configured cap, even when the ring wraps.
struct Pages {
    slots: Vec<Option<Box<[u8]>>>,
    limit: usize,
    head: usize,
    len: usize,
}
impl Pages {
    fn new(limit: usize) -> Self {
        Self {
            slots: vec![None; limit.div_ceil(CHUNK)],
            limit,
            head: 0,
            len: 0,
        }
    }
    fn push(&mut self, mut src: &[u8]) {
        assert!(self.len + src.len() <= self.limit);
        while !src.is_empty() {
            let at = (self.head + self.len) % self.limit;
            let page = at / CHUNK;
            let size = (self.limit - page * CHUNK).min(CHUNK);
            let slot = self.slots[page].get_or_insert_with(|| vec![0; size].into_boxed_slice());
            let dst = &mut slot[at % CHUNK..];
            let n = src.len().min(dst.len());
            dst[..n].copy_from_slice(&src[..n]);
            self.len += n;
            src = &src[n..];
        }
    }
    fn copy(&self, offset: usize, count: usize) -> Vec<u8> {
        debug_assert!(offset + count <= self.len);
        let mut out = Vec::with_capacity(count);
        while out.len() < count {
            let at = (self.head + offset + out.len()) % self.limit;
            let src = &self.slots[at / CHUNK].as_ref().unwrap()[at % CHUNK..];
            out.extend_from_slice(&src[..src.len().min(count - out.len())]);
        }
        out
    }
    fn discard(&mut self, mut n: usize) {
        debug_assert!(n <= self.len);
        while n > 0 {
            let index = self.head / CHUNK;
            let size = (self.limit - index * CHUNK).min(CHUNK);
            let remaining = size - self.head % CHUNK;
            let step = remaining.min(n);
            self.head = (self.head + step) % self.limit;
            self.len -= step;
            n -= step;
            // The wrapped tail can share the first page with the outgoing head.
            if self.len == 0 || (step == remaining && self.len <= self.limit - size) {
                self.slots[index] = None;
            }
        }
    }
    fn clear(&mut self) {
        self.discard(self.len);
        self.head = 0;
    }
    #[cfg(test)]
    fn allocated(&self) -> usize {
        self.slots.iter().flatten().map(|b| b.len()).sum()
    }
}

struct State {
    data: Pages,
    start: u64,
    capacity: usize,
    demand: Option<u64>,
    restart: bool,
    cancelled: bool,
    finished: bool,
    error: Option<String>,
}
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    notify: Notify,
    reads: AsyncMutex<()>,
    bytes: u64,
}

// Only a cache miss needs to direct the sequential decoder. Keep this
// lease through all wakeups, including when the HTTP body is abandoned.
// Drop clears the old demand before unlocking the next waiting miss.
struct Demand<'a> {
    shared: &'a Shared,
    _guard: tokio::sync::MutexGuard<'a, ()>,
}

impl Drop for Demand<'_> {
    fn drop(&mut self) {
        self.shared.state.lock().unwrap().demand = None;
    }
}

pub(crate) struct ArchiveBuffer {
    shared: Arc<Shared>,
}

impl ArchiveBuffer {
    pub(crate) fn new(
        path: PathBuf,
        id: usize,
        bytes: u64,
        capacity: usize,
        cap: usize,
    ) -> anyhow::Result<Self> {
        Self::with_decoder(
            path,
            id,
            bytes,
            capacity,
            cap,
            Arc::new(|path, id, consume| crate::archive_reader::decompress(path, id, consume)),
        )
    }

    fn with_decoder(
        path: PathBuf,
        id: usize,
        bytes: u64,
        capacity: usize,
        cap: usize,
        decoder: Arc<Decoder>,
    ) -> anyhow::Result<Self> {
        anyhow::ensure!(
            capacity > 0 && cap >= capacity && cap <= 4096 * 1024 * 1024usize,
            "Invalid archive buffer limit"
        );
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                data: Pages::new(cap),
                start: 0,
                capacity: capacity.max(1),
                demand: None,
                restart: false,
                cancelled: false,
                finished: false,
                error: None,
            }),
            changed: Condvar::new(),
            notify: Notify::new(),
            reads: AsyncMutex::new(()),
            bytes,
        });
        let worker = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("archive-buffer".into())
            .spawn(move || run(worker, path, id, decoder))?;
        Ok(Self { shared })
    }

    pub(crate) async fn read(&self, offset: u64, max: usize) -> anyhow::Result<Vec<u8>> {
        if offset >= self.shared.bytes {
            return Ok(Vec::new());
        }
        anyhow::ensure!(max > 0, "archive read size must be positive");
        let mut demand = None;
        loop {
            let notified = self.shared.notify.notified();
            {
                let mut s = self.shared.state.lock().unwrap();
                anyhow::ensure!(!s.cancelled, "archive buffer cancelled");
                let end = s.start + s.data.len as u64;
                if offset >= s.start && offset < end {
                    let index = (offset - s.start) as usize;
                    let n = max
                        .min(CHUNK)
                        .min(s.data.len - index)
                        .min((self.shared.bytes - offset) as usize);
                    let result = s.data.copy(index, n);
                    // A second request can read cached bytes immediately,
                    // but must not evict the waiting reader's target.
                    if demand.is_some() || s.demand.is_none() {
                        let discard = (index + n).saturating_sub(s.capacity / 4);
                        s.data.discard(discard);
                        s.start += discard as u64;
                        s.demand = None;
                        self.shared.changed.notify_all();
                    }
                    return Ok(result);
                }
                if let Some(error) = &s.error {
                    anyhow::bail!("archive decompression failed: {error}");
                }
                if demand.is_some() {
                    if offset < s.start {
                        s.restart = true;
                        s.finished = false;
                        s.data.clear();
                        s.start = 0;
                    } else if s.finished {
                        anyhow::bail!("archive decompression ended before declared size");
                    }
                    s.demand = Some(offset);
                    self.shared.changed.notify_all();
                }
            }
            if demand.is_none() {
                demand = Some(Demand {
                    shared: &self.shared,
                    _guard: self.shared.reads.lock().await,
                });
                // Recheck the cache after waiting for another reader.
                continue;
            }
            notified.await;
        }
    }

    // The URL is private until this completes, so no HTTP reader competes
    // for notifications yet. Let small headers reach the decoder's CRC check.
    pub(crate) async fn wait_for_header(&self) {
        loop {
            let notified = self.shared.notify.notified();
            {
                let s = self.shared.state.lock().unwrap();
                if s.cancelled
                    || s.finished
                    || (self.shared.bytes > CHUNK as u64 && s.data.len >= CHUNK.min(s.capacity))
                {
                    return;
                }
            }
            notified.await;
        }
    }

    pub(crate) fn failure(&self) -> Option<String> {
        self.shared.state.lock().unwrap().error.clone()
    }

    pub(crate) fn span(&self) -> crate::Span {
        let s = self.shared.state.lock().unwrap();
        crate::Span {
            start: s.start,
            end: s.start + s.data.len as u64,
        }
    }
    pub(crate) fn resize(&self, capacity: usize) {
        let mut s = self.shared.state.lock().unwrap();
        s.capacity = capacity.clamp(1, s.data.limit);
        let discard = s.data.len.saturating_sub(s.capacity);
        s.data.discard(discard);
        s.start += discard as u64;
        self.shared.changed.notify_all();
        self.shared.notify.notify_one();
    }
    pub(crate) fn cancel(&self) {
        let mut s = self.shared.state.lock().unwrap();
        s.cancelled = true;
        s.data.clear();
        self.shared.changed.notify_all();
        self.shared.notify.notify_one();
    }
}
impl Drop for ArchiveBuffer {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn run(shared: Arc<Shared>, path: PathBuf, id: usize, decoder: Arc<Decoder>) {
    loop {
        let mut cursor = 0u64;
        let result = decoder(&path, id, &mut |chunk| {
            let mut pos = 0;
            while pos < chunk.len() {
                let mut s = shared.state.lock().unwrap();
                loop {
                    if s.cancelled || s.restart {
                        return false;
                    }
                    if cursor >= shared.bytes {
                        return false;
                    }
                    if let Some(target) = s.demand {
                        if cursor < target && s.data.len == 0 {
                            let skip = (target - cursor).min((chunk.len() - pos) as u64) as usize;
                            cursor += skip as u64;
                            pos += skip;
                            s.start = cursor;
                            if pos == chunk.len() {
                                break;
                            }
                        }
                    }
                    if s.data.len < s.capacity {
                        let n = (s.capacity - s.data.len)
                            .min(chunk.len() - pos)
                            .min((shared.bytes - cursor) as usize);
                        s.data.push(&chunk[pos..pos + n]);
                        pos += n;
                        cursor += n as u64;
                        shared.notify.notify_one();
                        break;
                    }
                    if s.demand
                        .is_some_and(|target| target >= s.start + s.data.len as u64)
                    {
                        s.data.clear();
                        s.start = cursor;
                    } else {
                        s = shared.changed.wait(s).unwrap();
                    }
                }
            }
            true
        });
        let mut s = shared.state.lock().unwrap();
        if s.cancelled {
            return;
        }
        if s.restart {
            s.restart = false;
            s.data.clear();
            s.start = 0;
            continue;
        }
        if let Err(error) = result {
            s.error = Some(format!("{error:#}"));
        } else if cursor < shared.bytes {
            s.error = Some("Archive member ended before its declared size".into());
        }
        s.finished = true;
        shared.notify.notify_one();
        while !s.cancelled && !s.restart {
            s = shared.changed.wait(s).unwrap();
        }
        if s.cancelled {
            return;
        }
        s.restart = false;
        s.finished = false;
        s.error = None;
        s.data.clear();
        s.start = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::time::{Duration, timeout};

    fn fixture(size: usize, capacity: usize) -> (ArchiveBuffer, Arc<AtomicUsize>) {
        let starts = Arc::new(AtomicUsize::new(0));
        let count = starts.clone();
        let decoder: Arc<Decoder> = Arc::new(move |_, _, consume| {
            count.fetch_add(1, Ordering::SeqCst);
            let data: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
            for chunk in data.chunks(37) {
                if !consume(chunk) {
                    break;
                }
            }
            Ok(())
        });
        (
            ArchiveBuffer::with_decoder(
                PathBuf::new(),
                0,
                size as u64,
                capacity,
                capacity,
                decoder,
            )
            .unwrap(),
            starts,
        )
    }
    async fn check(b: &ArchiveBuffer, offset: usize) {
        let data = timeout(Duration::from_secs(5), b.read(offset as u64, 100))
            .await
            .unwrap()
            .unwrap();
        assert!(!data.is_empty());
        assert!(
            data.iter()
                .enumerate()
                .all(|(i, &v)| v == ((offset + i) % 251) as u8)
        );
    }
    #[test]
    fn wrapping_and_resizing_keep_page_allocations_within_the_hard_limit() {
        use std::collections::VecDeque;
        for limit in [17, CHUNK, CHUNK + 13, CHUNK * 5] {
            let mut pages = Pages::new(limit);
            let mut expected = VecDeque::new();
            for i in 0..100 {
                let discard = (i * 13337) % (expected.len() + 1);
                expected.drain(..discard);
                pages.discard(discard);
                let n = if i % 3 == 0 {
                    limit - expected.len()
                } else {
                    (i * 7381) % (limit - expected.len() + 1)
                };
                let input: Vec<_> = (0..n).map(|k| ((k + i) % 251) as u8).collect();
                expected.extend(input.iter().copied());
                pages.push(&input);
                assert!(pages.allocated() <= limit);
                assert_eq!(pages.copy(0, expected.len()), expected.make_contiguous());
            }
            pages.clear();
            assert_eq!(pages.allocated(), 0);
        }
    }

    #[tokio::test]
    async fn seeks_and_resizes_remain_bounded() {
        let (b, starts) = fixture(10000, 80);
        check(&b, 9000).await;
        check(&b, 2).await;
        assert!(starts.load(Ordering::SeqCst) >= 2);
        b.resize(13);
        check(&b, 700).await;
        let span = b.span();
        assert!(span.end - span.start <= 13);
        assert!(b.shared.state.lock().unwrap().data.allocated() <= 80);
        assert!(b.read(10000, 1).await.unwrap().is_empty());
    }
    #[tokio::test]
    async fn concurrent_reads_and_cancel() {
        let (b, _) = fixture(10000, 32);
        let b = Arc::new(b);
        let ((), (), ()) = tokio::join!(check(&b, 9000), check(&b, 0), check(&b, 5000));
        b.cancel();
        assert!(b.read(5, 1).await.is_err());
    }

    // This deliberately allocates the full default cache. Run explicitly when
    // validating the memory limit, rather than consuming 512 MiB on every test run.
    #[tokio::test]
    #[ignore = "allocates the full 512 MiB default archive cache"]
    async fn measured_default_cap_and_resized_windows() {
        let mib = 1024 * 1024;
        let cap = 512 * mib;
        let decoder: Arc<Decoder> = Arc::new(|_, _, consume| {
            let chunk = vec![42; CHUNK];
            while consume(&chunk) {}
            Ok(())
        });
        let buffer = ArchiveBuffer::with_decoder(
            PathBuf::new(),
            0,
            (cap + 8 * mib) as u64,
            cap,
            cap,
            decoder,
        )
        .unwrap();
        async fn wait_for_len(buffer: &ArchiveBuffer, len: usize) {
            timeout(Duration::from_secs(30), async {
                loop {
                    if buffer.shared.state.lock().unwrap().data.len == len {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .expect("buffer did not fill");
        }
        wait_for_len(&buffer, cap).await;
        {
            let state = buffer.shared.state.lock().unwrap();
            eprintln!(
                "default cap: buffered={}, allocated={}",
                state.data.len,
                state.data.allocated()
            );
            assert_eq!(state.data.allocated(), cap);
        }
        // A 12 MiB member lasting 180 seconds has a 4 MiB, 60-second
        // window; a configured 2 MiB cap reduces it to 2 MiB.
        for capacity in [2 * mib, 4 * mib] {
            buffer.resize(capacity);
            wait_for_len(&buffer, capacity).await;
            let state = buffer.shared.state.lock().unwrap();
            eprintln!(
                "window: capacity={capacity}, buffered={}, allocated={}",
                state.data.len,
                state.data.allocated()
            );
            assert_eq!(state.data.len, capacity);
            assert!(state.data.allocated() <= cap);
        }
        buffer.cancel();
        assert_eq!(buffer.shared.state.lock().unwrap().data.allocated(), 0);
    }
}

#[cfg(test)]
mod cancellation_tests {
    use super::*;
    use std::time::Duration;

    // Stop the worker between chunks so an outstanding seek cannot be
    // satisfied by scheduling luck. Dropping release always unblocks it.
    fn paused_decoder() -> (ArchiveBuffer, std::sync::mpsc::Sender<()>) {
        use std::sync::mpsc;
        let (ready, started) = mpsc::channel();
        let (release, resume) = mpsc::channel();
        let resume = Mutex::new(resume);
        let decoder: Arc<Decoder> = Arc::new(move |_, _, consume| {
            if consume(&[1; 16]) {
                let _ = ready.send(());
                if resume.lock().unwrap().recv().is_ok() {
                    consume(&[2; 112]);
                }
            }
            Ok(())
        });
        let buffer = ArchiveBuffer::with_decoder(PathBuf::new(), 0, 128, 32, 32, decoder).unwrap();
        started.recv_timeout(Duration::from_secs(2)).unwrap();
        (buffer, release)
    }

    #[tokio::test]
    async fn cached_read_can_finish_while_a_seek_waits_for_decompression() {
        let (buffer, release) = paused_decoder();
        let mut seek = std::pin::pin!(buffer.read(112, 8));
        assert!(futures_util::poll!(&mut seek).is_pending());
        let mut cached = std::pin::pin!(buffer.read(8, 8));
        let std::task::Poll::Ready(Ok(bytes)) = futures_util::poll!(&mut cached) else {
            panic!("a read inside the RAM window waited for an unrelated seek")
        };
        assert_eq!(bytes, [1; 8]);
        assert_eq!(buffer.shared.state.lock().unwrap().demand, Some(112));
        release.send(()).unwrap();
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(2), seek)
                .await
                .unwrap()
                .unwrap(),
            [2; 8]
        );
    }

    #[tokio::test]
    async fn dropped_seek_does_not_evict_buffered_playback() {
        let (buffer, release) = paused_decoder();
        {
            let mut seek = std::pin::pin!(buffer.read(112, 8));
            assert!(futures_util::poll!(&mut seek).is_pending());
        }
        let demand = buffer.shared.state.lock().unwrap().demand;
        assert_eq!(
            demand, None,
            "decoder is still trying to reach the abandoned offset"
        );
        release.send(()).unwrap();
        tokio::time::timeout(Duration::from_secs(2), async {
            while buffer.span().end < 32 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert_eq!(buffer.span(), crate::Span { start: 0, end: 32 });
        assert_eq!(buffer.read(0, 8).await.unwrap(), [1; 8]);
    }

    #[tokio::test]
    async fn abandoned_tail_request_does_not_block_rewind() {
        let decoder: Arc<Decoder> = Arc::new(|_, _, consume| {
            std::thread::sleep(Duration::from_millis(50));
            for chunk in [vec![42; 64], vec![43; 64]] {
                if !consume(&chunk) {
                    break;
                }
            }
            Ok(())
        });
        let buffer = ArchiveBuffer::with_decoder(PathBuf::new(), 0, 128, 16, 16, decoder).unwrap();
        assert!(
            tokio::time::timeout(Duration::from_millis(5), buffer.read(120, 8))
                .await
                .is_err()
        );
        let data = tokio::time::timeout(Duration::from_secs(2), buffer.read(0, 8))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(data, vec![42; 8]);
    }
}
