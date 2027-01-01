//! Socket and file I/O for the Blood UDP recording state machine.
use std::{fs::{self, File, OpenOptions}, io::{self, Write}, net::{Ipv4Addr, UdpSocket}, path::{Path, PathBuf}, sync::atomic::{AtomicU32, AtomicU64, Ordering}, time::Duration};

unsafe extern "C" {
    fn redux_copy_udp_parse(data:*const u8, len:usize, out:*mut u64, out_len:usize)->u32;
    fn redux_copy_udp_policy(data:*const u8, len:usize, exists:i32, overwrite:i32, merge:i32)->i32;
    fn redux_copy_udp_phase(event:u32)->i32;
    fn redux_copy_udp_step(state:*mut u64, len:usize, command:u32, event:u32, bytes:u64)->u32;
}
pub(super) fn phase(event:u32)->i32 { unsafe { redux_copy_udp_phase(event) } }

pub(crate) fn parse(source:&str)->Option<(Ipv4Addr,u16)> {
    let mut out=[0u64;5];
    if unsafe { redux_copy_udp_parse(source.as_ptr(),source.len(),out.as_mut_ptr(),out.len()) } != 1 { return None; }
    Some((Ipv4Addr::new(out[0] as u8,out[1] as u8,out[2] as u8,out[3] as u8),out[4] as u16))
}
pub(super) fn policy(destination:&str, exists:bool, overwrite:i32, merge:i32)->i32 {
    unsafe { redux_copy_udp_policy(destination.as_ptr(),destination.len(),exists.into(),overwrite,merge) }
}

#[cfg(windows)]
fn bind(port:u16)->io::Result<UdpSocket> {
    use std::os::windows::io::{FromRawSocket, AsRawSocket};
    #[repr(C)] struct SockAddr { family:u16, port:u16, addr:u32, zero:[u8;8] }
    #[link(name="ws2_32")]
    unsafe extern "system" {
        fn socket(af:i32, kind:i32, protocol:i32)->usize;
        fn setsockopt(s:usize,level:i32,name:i32,value:*const u8,len:i32)->i32;
        fn bind(s:usize,name:*const SockAddr,len:i32)->i32;
        fn WSAGetLastError()->i32;
    }
    // std initializes Winsock; the second socket gets SO_REUSEADDR before bind.
    let init=UdpSocket::bind((Ipv4Addr::LOCALHOST,0))?;
    let raw=unsafe { socket(2,2,17) };
    if raw == usize::MAX { return Err(io::Error::from_raw_os_error(unsafe { WSAGetLastError() })); }
    let sock=unsafe { UdpSocket::from_raw_socket(raw as _) };
    let one:i32=1;
    let addr=SockAddr { family:2,port:port.to_be(),addr:0,zero:[0;8] };
    if unsafe { setsockopt(sock.as_raw_socket() as usize,0xffff,4,(&one as *const i32).cast(),4) } != 0 ||
        unsafe { bind(sock.as_raw_socket() as usize,&addr,std::mem::size_of::<SockAddr>() as i32) } != 0 {
        return Err(io::Error::from_raw_os_error(unsafe { WSAGetLastError() }));
    }
    drop(init);
    Ok(sock)
}
#[cfg(not(windows))]
fn bind(port:u16)->io::Result<UdpSocket> { UdpSocket::bind((Ipv4Addr::UNSPECIFIED,port)) }

static NEXT:AtomicU64=AtomicU64::new(0);
struct Stage { path:PathBuf, file:Option<File> }
impl Drop for Stage { fn drop(&mut self) { self.file.take(); let _=fs::remove_file(&self.path); } }
fn stage(destination:&Path)->io::Result<Stage> {
    let parent=destination.parent().filter(|p|!p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    for _ in 0..64 {
        let path=parent.join(format!(".blood-udp-{}-{}.tmp",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file)=>return Ok(Stage {path,file:Some(file)}),
            Err(e) if e.kind()==io::ErrorKind::AlreadyExists=>continue,
            Err(e)=>return Err(e),
        }
    }
    Err(io::Error::new(io::ErrorKind::AlreadyExists,"could not create recording stage"))
}

#[cfg(windows)]
fn publish(source:&Path,destination:&Path,overwrite:bool)->io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    unsafe extern "system" { fn MoveFileExW(a:*const u16,b:*const u16,flags:u32)->i32; }
    let a:Vec<u16>=source.as_os_str().encode_wide().chain([0]).collect();
    let b:Vec<u16>=destination.as_os_str().encode_wide().chain([0]).collect();
    if unsafe { MoveFileExW(a.as_ptr(),b.as_ptr(),if overwrite {9} else {8}) } == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}
#[cfg(not(windows))]
fn publish(source:&Path,destination:&Path,overwrite:bool)->io::Result<()> {
    if overwrite { fs::rename(source,destination) } else { fs::hard_link(source,destination) }
}

pub(super) fn record(source:(Ipv4Addr,u16),destination:&Path,overwrite:bool,command:&AtomicU32,mut progress:impl FnMut(u64),mut finishing:impl FnMut())->io::Result<bool> {
    let socket=bind(source.1)?;
    if source.0.is_multicast() { socket.join_multicast_v4(&source.0,&Ipv4Addr::UNSPECIFIED)?; }
    socket.set_read_timeout(Some(Duration::from_millis(200)))?;
    let mut stage=stage(destination)?;
    let mut state=[0u64;3];
    let mut buf=[0u8;65536];
    let mut event=0;
    let mut bytes=0;
    loop {
        let action=unsafe { redux_copy_udp_step(state.as_mut_ptr(),state.len(),command.load(Ordering::Acquire),event,bytes) };
        match action {
            1=>{
                match socket.recv(&mut buf) {
                    Ok(0)=>{event=1;bytes=0;},
                    Ok(n)=>{
                        if command.load(Ordering::Acquire)==2 { event=0; bytes=0; continue; }
                        stage.file.as_mut().unwrap().write_all(&buf[..n])?;
                        event=2;bytes=n as u64;
                        progress(bytes);
                    },
                    Err(e) if matches!(e.kind(),io::ErrorKind::TimedOut|io::ErrorKind::WouldBlock|io::ErrorKind::Interrupted)=>{event=1;bytes=0;},
                    Err(e)=>return Err(e),
                }
            },
            2=>{
                finishing();
                stage.file.as_ref().unwrap().sync_all()?;
                stage.file.take();
                if command.load(Ordering::Acquire)==2 { return Ok(false); }
                publish(&stage.path,destination,overwrite)?;
                return Ok(true);
            },
            3=>return Ok(false),
            _=>return Err(io::Error::new(io::ErrorKind::UnexpectedEof,"UDP stream produced no data")),
        }
    }
}
