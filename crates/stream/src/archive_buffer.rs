use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
};
use tokio::sync::{Mutex as AsyncMutex, Notify};

const CHUNK: usize = 64 * 1024;
type Decoder =
    dyn Fn(&Path, usize, &mut dyn FnMut(&[u8]) -> bool) -> anyhow::Result<()> + Send + Sync;

struct State {
    data: VecDeque<u8>,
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

pub(crate) struct ArchiveBuffer {
    shared: Arc<Shared>,
}

impl ArchiveBuffer {
    pub(crate) fn new(
        path: PathBuf,
        id: usize,
        bytes: u64,
        capacity: usize,
    ) -> anyhow::Result<Self> {
        Self::with_decoder(
            path,
            id,
            bytes,
            capacity,
            Arc::new(|path, id, consume| crate::archive_reader::decompress(path, id, consume)),
        )
    }

    fn with_decoder(
        path: PathBuf,
        id: usize,
        bytes: u64,
        capacity: usize,
        decoder: Arc<Decoder>,
    ) -> anyhow::Result<Self> {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                data: VecDeque::new(),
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
        let _guard = self.shared.reads.lock().await;
        loop {
            let notified = self.shared.notify.notified();
            {
                let mut s = self.shared.state.lock().unwrap();
                anyhow::ensure!(!s.cancelled, "archive buffer cancelled");
                let end = s.start + s.data.len() as u64;
                if offset >= s.start && offset < end {
                    let index = (offset - s.start) as usize;
                    let n = max
                        .min(CHUNK)
                        .min(s.data.len() - index)
                        .min((self.shared.bytes - offset) as usize);
                    let result = s.data.iter().skip(index).take(n).copied().collect();
                    let discard = (index + n).saturating_sub(s.capacity / 4);
                    s.data.drain(..discard);
                    s.start += discard as u64;
                    s.demand = None;
                    self.shared.changed.notify_all();
                    return Ok(result);
                }
                if let Some(error) = &s.error {
                    anyhow::bail!("archive decompression failed: {error}");
                }
                if offset < s.start || (s.finished && offset < end) {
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
            notified.await;
        }
    }

    pub(crate) fn span(&self) -> crate::Span {
        let s = self.shared.state.lock().unwrap();
        crate::Span {
            start: s.start,
            end: s.start + s.data.len() as u64,
        }
    }
    pub(crate) fn resize(&self, capacity: usize) {
        let mut s = self.shared.state.lock().unwrap();
        s.capacity = capacity.max(1);
        while s.data.len() > s.capacity {
            s.data.pop_front();
            s.start += 1;
        }
        s.data.shrink_to_fit();
        self.shared.changed.notify_all();
        self.shared.notify.notify_one();
    }
    pub(crate) fn cancel(&self) {
        let mut s = self.shared.state.lock().unwrap();
        s.cancelled = true;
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
                        if cursor < target && s.data.is_empty() {
                            let skip = (target - cursor).min((chunk.len() - pos) as u64) as usize;
                            cursor += skip as u64;
                            pos += skip;
                            s.start = cursor;
                            if pos == chunk.len() {
                                break;
                            }
                        }
                    }
                    if s.data.len() < s.capacity {
                        let n = (s.capacity - s.data.len())
                            .min(chunk.len() - pos)
                            .min((shared.bytes - cursor) as usize);
                        s.data.reserve_exact(n);
                        s.data.extend(&chunk[pos..pos + n]);
                        pos += n;
                        cursor += n as u64;
                        shared.notify.notify_one();
                        break;
                    }
                    if s.demand
                        .is_some_and(|target| target >= s.start + s.data.len() as u64)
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
            ArchiveBuffer::with_decoder(PathBuf::new(), 0, size as u64, capacity, decoder).unwrap(),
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
        assert!(b.shared.state.lock().unwrap().data.capacity() <= 13);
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
}

#[cfg(test)]
mod cancellation_tests {
    use super::*;
    use std::time::Duration;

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
        let buffer = ArchiveBuffer::with_decoder(PathBuf::new(), 0, 128, 16, decoder).unwrap();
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
