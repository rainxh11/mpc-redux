//! WinLIRC session and Blood framing; settings owns its single instance.
use std::{
    cell::{Cell, RefCell},
    io::{self, Read},
    net::{TcpStream, ToSocketAddrs},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    time::{Duration, Instant},
};
unsafe extern "C" {
    fn redux_input_remote_frame(data: *const u8, len: usize, out: *mut i32, out_len: usize) -> i32;
    fn redux_input_remote_line(data: *const u8, len: usize, out: *mut i32, out_len: usize) -> i32;
    fn redux_input_remote_match(
        command: *const u8,
        command_len: usize,
        name: *const u8,
        name_len: usize,
        alias: *const u8,
        alias_len: usize,
        id: i32,
        repeat: i32,
        every: i32,
    ) -> i32;
    fn redux_input_remote_retry(enabled: i32, status: i32, scheduled: i32, due: i32) -> i32;
}
#[derive(Debug, PartialEq, Eq)]
pub struct RemoteLine<'a> {
    pub command: &'a [u8],
    pub repeat: i32,
}
/// Returns (consumed bytes including LF, line length excluding CR/LF).
/// Err means the caller must discard the overlong/invalid stream buffer.
pub fn frame(data: &[u8]) -> Result<Option<(usize, usize)>, ()> {
    let mut out = [0; 2];
    match unsafe {
        redux_input_remote_frame(data.as_ptr(), data.len(), out.as_mut_ptr(), out.len())
    } {
        0 => Ok(None),
        1 => Ok(Some((out[0] as usize, out[1] as usize))),
        _ => Err(()),
    }
}
/// Parse one framed line without its CR/LF; bytes remain borrowed from caller.
pub fn parse_line(line: &[u8]) -> Option<RemoteLine<'_>> {
    let mut out = [0; 3];
    if unsafe { redux_input_remote_line(line.as_ptr(), line.len(), out.as_mut_ptr(), out.len()) }
        != 1
    {
        return None;
    }
    let start = usize::try_from(out[0]).ok()?;
    let len = usize::try_from(out[1]).ok()?;
    Some(RemoteLine {
        command: line.get(start..start.checked_add(len)?)?,
        repeat: out[2],
    })
}
fn text(buffer: &[u16]) -> String {
    let n = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..n])
}
fn binding_matches(event: &RemoteLine<'_>, name: &str, alias: &str, id: i32, every: i32) -> bool {
    unsafe {
        redux_input_remote_match(
            event.command.as_ptr(),
            event.command.len(),
            name.as_ptr(),
            name.len(),
            alias.as_ptr(),
            alias.len(),
            id,
            event.repeat,
            every,
        ) != 0
    }
}
/// Match current settings in original table order. Names/aliases are snapshotted
/// from the existing settings ABI; the first matching command wins.
pub fn resolve(event: &RemoteLine<'_>) -> i32 {
    for index in 0..4096 {
        let (mut active, mut factory) = (0, 0);
        let mut name = [0u16; 512];
        let id = unsafe {
            crate::settings::mpc_key(
                index,
                &mut active,
                &mut factory,
                name.as_mut_ptr(),
                name.len(),
            )
        };
        if id == 0 {
            break;
        }
        let (mut media, mut original, mut repeat) = (0, 0, 0);
        let mut alias = [0u16; 126];
        if unsafe {
            crate::settings::mpc_remote(
                index,
                &mut media,
                &mut original,
                &mut repeat,
                alias.as_mut_ptr(),
                alias.len(),
            )
        } == 0
        {
            break;
        }
        let name = text(&name);
        let alias = text(&alias);
        if binding_matches(event, &name, &alias, id, repeat) {
            return id;
        }
    }
    0
}
/// One settings-owned connection. Connect/DNS work happens off the UI thread;
/// reads are nonblocking, and dropping a pending receiver closes a late result.
#[derive(Default)]
pub struct Session {
    stream: Option<TcpStream>,
    pending: Option<Receiver<Option<TcpStream>>>,
    cancel: Option<Arc<AtomicBool>>,
    buffer: Vec<u8>,
    started: bool,
}
impl Session {
    pub fn started(&self) -> bool {
        self.started
    }
    fn adopt(&mut self) {
        let result = self.pending.as_ref().map(|r| r.try_recv());
        match result {
            Some(Ok(stream)) => {
                self.stream = stream;
                self.pending = None;
                self.cancel = None;
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.pending = None;
                self.cancel = None;
            }
            _ => {}
        }
    }
    pub fn status(&mut self, enabled: bool) -> i32 {
        if !enabled {
            return -1;
        }
        self.adopt();
        if self.stream.is_some() {
            1
        } else if self.pending.is_some() {
            2
        } else {
            0
        }
    }
    /// Disabled calls only release resources; they never resolve or connect.
    pub fn reconnect(&mut self, enabled: bool, address: String) {
        self.stop();
        if !enabled {
            return;
        }
        let (send, recv) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let spawned = std::thread::Builder::new()
            .name("WinLIRC connect".into())
            .spawn(move || {
                let addresses = if worker_cancel.load(Ordering::Acquire) {
                    None
                } else {
                    address.to_socket_addrs().ok()
                };
                let stream = addresses.and_then(|mut addresses| {
                    addresses.find_map(|addr| {
                        if worker_cancel.load(Ordering::Acquire) {
                            return None;
                        }
                        let stream =
                            TcpStream::connect_timeout(&addr, Duration::from_secs(2)).ok()?;
                        if worker_cancel.load(Ordering::Acquire)
                            || stream.set_nonblocking(true).is_err()
                        {
                            None
                        } else {
                            Some(stream)
                        }
                    })
                });
                if !worker_cancel.load(Ordering::Acquire) {
                    let _ = send.send(stream);
                }
            });
        if spawned.is_ok() {
            self.pending = Some(recv);
            self.cancel = Some(cancel);
        }
    }
    /// Close/drop the live stream and invalidate any in-flight result.
    pub fn stop(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            cancel.store(true, Ordering::Release);
        }
        self.stream = None;
        self.pending = None;
        self.buffer.clear();
        self.started = true;
    }
    /// Extract one bounded complete line without CR/LF. Invalid oversized input
    /// closes the stream. A partial line is held until more bytes arrive.
    pub fn take_line(&mut self) -> Result<Option<Vec<u8>>, ()> {
        self.adopt();
        for _ in 0..16 {
            match frame(&self.buffer) {
                Ok(Some((used, len))) => {
                    let mut line: Vec<u8> = self.buffer.drain(..used).collect();
                    line.truncate(len);
                    return Ok(Some(line));
                }
                Err(()) => {
                    self.stop();
                    return Err(());
                }
                Ok(None) => {}
            }
            let Some(stream) = self.stream.as_mut() else {
                self.buffer.clear();
                return Ok(None);
            };
            let mut chunk = [0u8; 4096];
            let remaining = 65536usize.saturating_sub(self.buffer.len());
            if remaining == 0 {
                self.stop();
                return Err(());
            }
            let cap = remaining.min(chunk.len());
            match stream.read(&mut chunk[..cap]) {
                Ok(0) => {
                    self.stream = None;
                }
                Ok(n) => self.buffer.extend_from_slice(&chunk[..n]),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(None),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => {
                    self.stream = None;
                }
            }
        }
        Ok(None)
    }
}
const RETRY_INTERVAL: Duration = Duration::from_secs(5);
#[derive(Default)]
struct RetryState {
    was_enabled: bool,
    deadline: Option<Instant>,
}
impl RetryState {
    // true asks the existing settings owner to reconfigure (or close when off).
    fn plan(&mut self, enabled: bool, status: i32, now: Instant) -> bool {
        let was = std::mem::replace(&mut self.was_enabled, enabled);
        if !enabled {
            self.deadline = None;
            return was;
        }

        let action = unsafe {
            redux_input_remote_retry(
                1,
                status,
                self.deadline.is_some() as i32,
                self.deadline.is_some_and(|t| now >= t) as i32,
            )
        };
        match action {
            1 => {
                self.deadline = Some(now + RETRY_INTERVAL);
                false
            }
            2 => {
                self.deadline = Some(now + RETRY_INTERVAL);
                true
            }
            _ => {
                if status != 0 {
                    self.deadline = None;
                }
                false
            }
        }
    }
}
thread_local! {static RETRY:RefCell<RetryState>=RefCell::new(RetryState::default()); static STOPPED:Cell<bool>=const {Cell::new(false)};}
/// Reconfigure the settings-owned client; no second client is created.
pub fn reconfigure() {
    resume();
    crate::settings::mpc_winlirc_reconnect();
}
/// Called by explicit settings reconnection to resume a stopped service.
pub fn resume() {
    STOPPED.set(false);
    RETRY.with_borrow_mut(|s| s.deadline = None);
}
pub fn suspend() {
    STOPPED.set(true);
    RETRY.with_borrow_mut(|s| *s = RetryState::default());
}
pub fn stopped() -> bool {
    STOPPED.get()
}

/// Called after polling on the player thread. The client's disabled reconnect
/// path closes its resources and does not open a connection.
pub fn tick(enabled: bool) {
    if stopped() {
        return;
    }
    let status = if enabled {
        crate::settings::mpc_winlirc_status()
    } else {
        -1
    };
    let action = RETRY.with_borrow_mut(|s| s.plan(enabled, status, Instant::now()));
    if action {
        crate::settings::mpc_winlirc_reconnect();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn synthetic_remote_retry_lifecycle_without_network() {
        let t = Instant::now();
        let mut s = RetryState::default();
        assert!(!s.plan(false, -1, t));
        assert!(!s.plan(true, 2, t));
        assert!(!s.plan(true, 0, t));
        assert!(!s.plan(true, 0, t + Duration::from_secs(4)));
        assert!(s.plan(true, 0, t + Duration::from_secs(5)));
        assert!(!s.plan(true, 2, t + Duration::from_secs(6)));
        assert!(!s.plan(true, 1, t + Duration::from_secs(7)));
        assert!(s.plan(false, -1, t + Duration::from_secs(8)));
        assert!(!s.plan(false, -1, t + Duration::from_secs(9)));
        assert!(!s.plan(true, 0, t + Duration::from_secs(10)));
        assert!(s.plan(true, 0, t + Duration::from_secs(15)));
    }
    #[test]
    fn synthetic_remote_conflicts_preserve_native_alias_and_repeat_rules() {
        let event = RemoteLine {
            command: b"go_to",
            repeat: 5,
        };
        assert!(!binding_matches(&event, "Other", "go to", 923, 5));
        assert!(binding_matches(&event, "Go To", "", 924, 5));
        assert!(!binding_matches(&event, "Other", "go_to", 925, 0));
        assert!(binding_matches(&event, "Other", "GO_TO", 926, 5));
    }
    #[test]
    fn synthetic_remote_binding_table_obeys_first_match_and_repeat() {
        let event = RemoteLine {
            command: b"go",
            repeat: 5,
        };
        let rows = [
            (100, "One", "go", 10),
            (200, "Two", "GO", 5),
            (300, "Three", "go", 5),
        ];
        let found = rows
            .iter()
            .find(|(id, name, alias, every)| binding_matches(&event, name, alias, *id, *every))
            .map(|r| r.0);
        assert_eq!(found, Some(200));
        let initial = RemoteLine {
            command: b"go",
            repeat: 0,
        };
        let found = rows
            .iter()
            .find(|(id, name, alias, every)| binding_matches(&initial, name, alias, *id, *every))
            .map(|r| r.0);
        assert_eq!(found, Some(100));
    }
    #[test]
    fn local_loopback_session_is_opt_in_nonblocking_and_closes() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
            thread,
        };
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let mut session = Session::default();
        session.reconnect(false, address.clone());
        assert_eq!(session.status(false), -1);
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        session.reconnect(true, address);
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut peer = loop {
            match listener.accept() {
                Ok((peer, _)) => break peer,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(2))
                }
                Err(e) => panic!("loopback accept: {e}"),
            }
        };
        peer.write_all(b"0000 0").unwrap();
        assert!(session.take_line().unwrap().is_none());
        peer.write_all(b"0 Play_Pause remote\r\n0001 05 Next remote\n")
            .unwrap();
        let mut lines = Vec::new();
        while lines.len() < 2 && Instant::now() < deadline {
            if let Some(line) = session.take_line().unwrap() {
                lines.push(line);
            } else {
                thread::sleep(Duration::from_millis(2));
            }
        }
        assert_eq!(lines.len(), 2);
        assert_eq!(
            parse_line(&lines[0]),
            Some(RemoteLine {
                command: b"Play_Pause",
                repeat: 0
            })
        );
        assert_eq!(
            parse_line(&lines[1]),
            Some(RemoteLine {
                command: b"Next",
                repeat: 5
            })
        );
        session.stop();
        assert_eq!(session.status(true), 0);
        peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut byte = [0u8; 1];
        assert_eq!(peer.read(&mut byte).unwrap(), 0);
        assert!(session.take_line().unwrap().is_none());
    }
    #[test]
    fn local_loopback_overlong_frame_disconnects_without_dispatch() {
        use std::{io::Write, net::TcpListener, thread};
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let mut session = Session::default();
        session.reconnect(true, listener.local_addr().unwrap().to_string());
        let deadline = Instant::now() + Duration::from_secs(4);
        let mut peer = loop {
            match listener.accept() {
                Ok((p, _)) => break p,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(2))
                }
                Err(e) => panic!("loopback accept: {e}"),
            }
        };
        peer.write_all(&vec![b'a'; 65536]).unwrap();
        loop {
            match session.take_line() {
                Err(()) => break,
                Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(2)),
                Ok(other) => panic!("unexpected line: {other:?}"),
            }
        }
        assert_eq!(session.status(true), 0);
    }
    #[test]
    fn synthetic_remote_stop_cancels_pending_attempts() {
        let mut session = Session::default();
        let token = Arc::new(AtomicBool::new(false));
        session.cancel = Some(token.clone());
        session.stop();
        assert!(token.load(Ordering::Acquire));
        assert_eq!(session.status(true), 0);
    }
    #[test]
    fn synthetic_remote_fragmented_and_batched_lines() {
        let mut bytes = Vec::new();
        for chunk in [
            b"0000 0".as_slice(),
            b"0 Play_".as_slice(),
            b"Pause remote\r\n0001 05 Next remote\n".as_slice(),
        ] {
            bytes.extend_from_slice(chunk);
            if let Some((used, len)) = frame(&bytes).unwrap() {
                let parsed = parse_line(&bytes[..len]).unwrap();
                assert_eq!(
                    parsed,
                    RemoteLine {
                        command: b"Play_Pause",
                        repeat: 0
                    }
                );
                bytes.drain(..used);
            }
        }
        let (used, len) = frame(&bytes).unwrap().unwrap();
        assert_eq!(
            parse_line(&bytes[..len]),
            Some(RemoteLine {
                command: b"Next",
                repeat: 5
            })
        );
        bytes.drain(..used);
        assert!(bytes.is_empty());
    }
    #[test]
    fn synthetic_remote_rejects_bad_and_oversized_lines() {
        assert!(parse_line(b"00 ZZ Play").is_none());
        assert!(parse_line(b"00 ffffffff Play").is_none());
        assert!(parse_line(b"00 0").is_none());
        assert!(parse_line(b"00 0 \xff").is_none());
        assert!(frame(&vec![b'a'; 65536]).is_err());
    }
    #[test]
    fn synthetic_remote_match_repeat_alias_and_numeric_ids() {
        unsafe {
            fn matches(
                cmd: &[u8],
                name: &[u8],
                alias: &[u8],
                id: i32,
                repeat: i32,
                every: i32,
            ) -> bool {
                unsafe {
                    redux_input_remote_match(
                        cmd.as_ptr(),
                        cmd.len(),
                        name.as_ptr(),
                        name.len(),
                        alias.as_ptr(),
                        alias.len(),
                        id,
                        repeat,
                        every,
                    ) != 0
                }
            }
            assert!(matches(b"play_pause", b"Play Pause", b"", 889, 5, 5));
            assert!(matches(b"JUMP", b"", b"jump", 889, 0, 0));
            assert!(!matches(b"JUMP", b"", b"jump", 889, 1, 0));
            assert!(matches(b"889trailing", b"", b"", 889, 10, 5));
            assert!(!matches(b"889", b"", b"", 889, 3, 5));
            assert_eq!(redux_input_remote_retry(0, 0, 1, 1), 0);
            assert_eq!(redux_input_remote_retry(1, 0, 0, 0), 1);
            assert_eq!(redux_input_remote_retry(1, 0, 1, 1), 2);
            assert_eq!(redux_input_remote_retry(1, 2, 1, 1), 0);
        }
    }
}
