//! Cancellable, bounded HTTP/1 range transport for ordinary finite media.
use super::{Request,Response,Transport};
use std::{io::{self,Read,Write},net::{SocketAddr,TcpStream,ToSocketAddrs},sync::{Arc,atomic::{AtomicBool,AtomicUsize,Ordering},mpsc},time::{Duration,Instant}};

const POLL:Duration=Duration::from_millis(100);
const TIMEOUT:Duration=Duration::from_secs(15);
static RESOLVERS:AtomicUsize=AtomicUsize::new(0);

unsafe extern "C" {
    fn avformat_version()->u32;
    fn redux_reader_http_url(url:*const u8,len:usize,proxy:u32,out:*mut u64,out_len:usize)->u32;
    fn redux_reader_http_header_progress(raw:*const u8,len:usize)->u32;
    fn redux_reader_http_framing(raw:*const u8,len:usize,admitted:u32,out:*mut u64,out_len:usize)->u32;
}
fn cancelled(flag:&AtomicBool)->io::Result<()> {
    if flag.load(Ordering::Acquire) {Err(io::Error::new(io::ErrorKind::Interrupted,"HTTP range cancelled"))} else {Ok(())}
}
fn invalid(s:&'static str)->io::Error {io::Error::new(io::ErrorKind::InvalidData,s)}
fn expired()->io::Error {io::Error::new(io::ErrorKind::TimedOut,"HTTP range I/O timed out")}
fn waitable(e:&io::Error)->bool {matches!(e.kind(),io::ErrorKind::WouldBlock|io::ErrorKind::TimedOut|io::ErrorKind::Interrupted)}

/// Conservative admission. TLS, userinfo, IPv6, proxies, radio and playlists
/// remain on the existing FFmpeg path. No network is touched here.
pub(crate) fn eligible(url:&str)->Option<Http> {
    let proxy=["http_proxy","HTTP_PROXY","all_proxy","ALL_PROXY"].into_iter()
        .any(|name|std::env::var_os(name).is_some_and(|v|!v.is_empty()));
    let mut out=[0u64;6];
    if unsafe{redux_reader_http_url(url.as_ptr(),url.len(),proxy.into(),out.as_mut_ptr(),out.len())}!=1 {return None}
    let host_start=usize::try_from(out[0]).ok()?;let host_len=usize::try_from(out[1]).ok()?;
    let authority_start=usize::try_from(out[3]).ok()?;let authority_len=usize::try_from(out[4]).ok()?;
    let host=url.get(host_start..host_start.checked_add(host_len)?)?;
    let authority=url.get(authority_start..authority_start.checked_add(authority_len)?)?;
    let target=url.get(usize::try_from(out[5]).ok()?..)?;
    Some(Http {host:host.to_owned(),port:u16::try_from(out[2]).ok()?,authority:authority.to_owned(),target:target.to_owned(),cancel:Arc::new(AtomicBool::new(false))})
}

pub(crate) struct Http {host:String,port:u16,authority:String,target:String,cancel:Arc<AtomicBool>}
impl Http {
    pub(crate) fn with_cancel(mut self,cancel:Arc<AtomicBool>)->Self {self.cancel=cancel;self}
    fn resolve(&self)->io::Result<Vec<SocketAddr>> {
        cancelled(&self.cancel)?;
        if let Ok(ip)=self.host.parse::<std::net::Ipv4Addr>() {return Ok(vec![SocketAddr::from((ip,self.port))])}
        RESOLVERS.fetch_update(Ordering::AcqRel,Ordering::Acquire,|n|(n<8).then_some(n+1))
            .map_err(|_|io::Error::other("HTTP resolver is busy"))?;
        let (tx,rx)=mpsc::sync_channel(1);
        let host=self.host.clone();let port=self.port;
        if let Err(e)=std::thread::Builder::new().name("HTTP range DNS".into()).spawn(move || {
            let result=(host.as_str(),port).to_socket_addrs().map(|x|x.take(16).collect::<Vec<_>>());
            RESOLVERS.fetch_sub(1,Ordering::AcqRel);let _=tx.send(result);
        }) {RESOLVERS.fetch_sub(1,Ordering::AcqRel);return Err(e)}
        let deadline=Instant::now()+TIMEOUT;
        loop {
            cancelled(&self.cancel)?;
            match rx.recv_timeout(POLL) {
                Ok(result)=>return result,
                Err(mpsc::RecvTimeoutError::Timeout) if Instant::now()<deadline=>{},
                Err(mpsc::RecvTimeoutError::Timeout)=>return Err(expired()),
                Err(_)=>return Err(io::Error::other("HTTP resolver stopped")),
            }
        }
    }
    fn connect(&self)->io::Result<TcpStream> {
        let addrs=self.resolve()?;let deadline=Instant::now()+TIMEOUT;
        if addrs.is_empty(){return Err(io::Error::other("HTTP host has no addresses"))}
        let mut last=None;
        for addr in addrs {
            loop {
                cancelled(&self.cancel)?;
                let remaining=deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero(){return Err(expired())}
                // A bounded connect allows cancellation between address attempts.
                match TcpStream::connect_timeout(&addr,remaining.min(Duration::from_secs(1))) {
                    Ok(s)=>{s.set_read_timeout(Some(POLL))?;s.set_write_timeout(Some(POLL))?;return Ok(s)},
                    Err(e) if e.kind()==io::ErrorKind::TimedOut=>last=Some(e),
                    Err(e)=>{last=Some(e);break},
                }
            }
        }
        Err(last.unwrap_or_else(expired))
    }
}

pub(crate) struct Body {stream:TcpStream,remaining:u64,cancel:Arc<AtomicBool>,deadline:Instant}
impl Read for Body {
    fn read(&mut self,out:&mut [u8])->io::Result<usize> {
        if out.is_empty() || self.remaining==0 {return Ok(0)}
        let limit=out.len().min(self.remaining as usize);
        loop {
            cancelled(&self.cancel)?;
            match self.stream.read(&mut out[..limit]) {
                Ok(n)=>{self.remaining-=n as u64;self.deadline=Instant::now()+TIMEOUT;return Ok(n)},
                Err(e) if waitable(&e) && Instant::now()<self.deadline=>{},
                Err(e) if waitable(&e)=>return Err(expired()),
                Err(e)=>return Err(io::Error::new(e.kind(),format!("HTTP response body: {e}"))),
            }
        }
    }
}
impl Transport for Http {
    type Body=Body;
    fn get(&mut self,r:Request<'_>)->io::Result<Response<Body>> {
        cancelled(&self.cancel)?;
        let mut stream=self.connect()?;
        let v=unsafe{avformat_version()};
        let mut request=format!("GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: Lavf/{}.{}.{}\r\nAccept: */*\r\nIcy-MetaData: 1\r\nAccept-Encoding: identity\r\nConnection: close\r\nRange: bytes={}-{}\r\n",self.target,self.authority,v>>16,(v>>8)&255,v&255,r.first,r.last).into_bytes();
        if let Some(tag)=r.if_range {request.extend_from_slice(b"If-Range: ");request.extend_from_slice(tag);request.extend_from_slice(b"\r\n");}
        request.extend_from_slice(b"\r\n");
        let mut written=0;let mut deadline=Instant::now()+TIMEOUT;
        while written<request.len() {
            cancelled(&self.cancel)?;
            match stream.write(&request[written..]) {
                Ok(0)=>return Err(io::Error::new(io::ErrorKind::WriteZero,"HTTP request stopped")),
                Ok(n)=>{written+=n;deadline=Instant::now()+TIMEOUT},
                Err(e) if waitable(&e) && Instant::now()<deadline=>{},
                Err(e) if waitable(&e)=>return Err(expired()),
                Err(e)=>return Err(io::Error::new(e.kind(),format!("HTTP request: {e}"))),
            }
        }
        let mut raw=Vec::with_capacity(1024);let mut byte=[0u8;1];
        loop {
            match unsafe{redux_reader_http_header_progress(raw.as_ptr(),raw.len())} {
                1=>break,
                0=>{},
                _=>return Err(invalid("HTTP headers exceed 16 KiB")),
            }
            cancelled(&self.cancel)?;
            match stream.read(&mut byte) {
                Ok(0)=>return Err(io::Error::new(io::ErrorKind::UnexpectedEof,"truncated HTTP headers")),
                Ok(_)=>{raw.push(byte[0]);deadline=Instant::now()+TIMEOUT},
                Err(e) if waitable(&e) && Instant::now()<deadline=>{},
                Err(e) if waitable(&e)=>return Err(expired()),
                Err(e)=>return Err(io::Error::new(e.kind(),format!("HTTP response headers: {e}"))),
            }
        }
        let mut framing=[0u64;3];
        match unsafe{redux_reader_http_framing(raw.as_ptr(),raw.len(),r.if_range.is_some().into(),framing.as_mut_ptr(),framing.len())} {
            1=>{},
            2=>return Err(io::Error::new(io::ErrorKind::Unsupported,"ICY stream")),
            _=>return Err(invalid("invalid HTTP response framing")),
        }
        let status=u32::try_from(framing[0]).map_err(|_|invalid("invalid HTTP status"))?;
        let offset=usize::try_from(framing[1]).map_err(|_|invalid("invalid HTTP header offset"))?;
        let headers=raw.get(offset..).ok_or_else(||invalid("invalid HTTP header offset"))?.to_vec();
        let n=framing[2];
        Ok(Response{id:r.id,status,headers,body:Body{stream,remaining:n,cancel:self.cancel.clone(),deadline:Instant::now()+TIMEOUT}})
    }
}

#[cfg(test)]
#[path="reader_http_net_tests.rs"]
mod tests;
