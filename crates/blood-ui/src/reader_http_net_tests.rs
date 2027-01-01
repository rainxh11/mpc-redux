use super::*;
use crate::{decode::{Cancel,Decoder,Frame},reader_http::RangeReader};
use std::{io::{Read,Seek,SeekFrom,Write},net::TcpListener,sync::{Mutex,atomic::AtomicUsize},thread};

struct Shared {data:Vec<u8>,etag:String,requests:Vec<String>}
struct Server {address:SocketAddr,state:Arc<Mutex<Shared>>,stop:Arc<AtomicBool>,stall:Arc<AtomicUsize>,ignore_range:Arc<AtomicBool>,worker:Option<thread::JoinHandle<()>>}
impl Server {
    fn new(data:Vec<u8>)->Self {
        let listener=TcpListener::bind("127.0.0.1:0").unwrap();
        let address=listener.local_addr().unwrap();listener.set_nonblocking(true).unwrap();
        let state=Arc::new(Mutex::new(Shared{data,etag:"\"one\"".into(),requests:Vec::new()}));
        let stop=Arc::new(AtomicBool::new(false));let stall=Arc::new(AtomicUsize::new(0));let ignore_range=Arc::new(AtomicBool::new(false));
        let (s,done,blocked,ignore)=(state.clone(),stop.clone(),stall.clone(),ignore_range.clone());
        let worker=thread::spawn(move || while !done.load(Ordering::Acquire) {
            match listener.accept() {
                Ok((mut socket,_))=>{
                    let (state,stop,stall,ignore)=(s.clone(),done.clone(),blocked.clone(),ignore.clone());
                    thread::spawn(move || {
                        socket.set_nonblocking(false).unwrap();
                        let _=socket.set_read_timeout(Some(Duration::from_secs(3)));
                        let mut raw=Vec::new();let mut byte=[0];
                        while raw.len()<8192 && !raw.ends_with(b"\r\n\r\n") {
                            if socket.read_exact(&mut byte).is_err(){return} raw.push(byte[0]);
                        }
                        let request=String::from_utf8(raw).unwrap();
                        let (number,data,etag)={let mut state=state.lock().unwrap();state.requests.push(request.clone());(state.requests.len(),state.data.clone(),state.etag.clone())};
                        if stall.load(Ordering::Acquire)==number {while !stop.load(Ordering::Acquire) {thread::sleep(Duration::from_millis(10));}return}
                        if ignore.load(Ordering::Acquire) {
                            let _=write!(socket,"HTTP/1.1 200 OK\r\nContent-Length: {}\r\nContent-Type: audio/wav\r\nETag: {}\r\nConnection: close\r\n\r\n",data.len(),etag);
                            let _=socket.write_all(&data);return;
                        }
                        let Some(range)=request.lines().find_map(|line|line.strip_prefix("Range: bytes=")) else {return};
                        let Some((first,last))=range.split_once('-') else {return};
                        let (Ok(first),Ok(last))=(first.parse::<usize>(),last.parse::<usize>()) else {return};
                        if first>=data.len() {
                            let _=write!(socket,"HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{}\r\nContent-Length: 0\r\nETag: {}\r\nConnection: close\r\n\r\n",data.len(),etag);return;
                        }
                        let last=last.min(data.len()-1);let body=&data[first..=last];
                        let _=write!(socket,"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\nETag: {}\r\nConnection: close\r\n\r\n",first,last,data.len(),body.len(),etag);
                        if let Err(e)=socket.write_all(body) {eprintln!("test server response {number} failed: {e}");}
                    });
                }
                Err(e) if e.kind()==io::ErrorKind::WouldBlock=>thread::sleep(Duration::from_millis(2)),
                Err(_)=>break,
            }
        });
        Self{address,state,stop,stall,ignore_range,worker:Some(worker)}
    }
    fn url(&self,name:&str)->String {format!("http://{}/{name}",self.address)}
    fn wait_requests(&self,count:usize) {
        let end=Instant::now()+Duration::from_secs(5);
        while self.state.lock().unwrap().requests.len()<count {assert!(Instant::now()<end,"server did not receive request {count}");thread::sleep(Duration::from_millis(5));}
    }
}
impl Drop for Server {fn drop(&mut self){self.stop.store(true,Ordering::Release);if let Some(w)=self.worker.take(){w.join().unwrap()}}}

#[test]
fn admission_excludes_streams_playlists_and_unknown_sources() {
    let _blood=crate::BloodThread::enter().unwrap();
    for path in ["http://127.0.0.1/radio", "http://127.0.0.1/radio.mp3", "http://127.0.0.1/a.m3u8", "http://127.0.0.1/a.wav", "https://127.0.0.1/a.mp4", "http://user@127.0.0.1/a.mp4"] {
        assert!(eligible(path).is_none(),"{path}");
    }
    assert!(eligible("http://127.0.0.1/video.mkv?token=x").is_some());
}

#[test]
fn blood_url_policy_matches_previous_rust_rules() {
    let _blood=crate::BloodThread::enter().unwrap();
    // Test-only copy of the former routing logic, used as a differential oracle.
    fn previous(url:&str,proxy:bool)->Option<(String,u16,String,String)> {
        if proxy{return None}
        let rest=url.strip_prefix("http://")?;
        let (authority,path)=rest.split_once('/')?;
        if authority.is_empty() || authority.contains('@') || authority.contains('[') || authority.contains(']') || path.contains('#') {return None}
        let (host,port)=match authority.rsplit_once(':') {
            Some((host,p))=>(host,p.parse::<u16>().ok().filter(|p|*p!=0)?),None=>(authority,80),
        };
        if host.is_empty() || host.len()>253 || !host.bytes().all(|b|b.is_ascii_alphanumeric() || b==b'.' || b==b'-') {return None}
        if path.len()>4096 || !path.bytes().all(|b|(33..=126).contains(&b) && b!=b'\\') {return None}
        let ext=path.split('?').next()?.rsplit_once('.')?.1;
        if !["mp4","m4v","mkv","mov","flac"].iter().any(|x|ext.eq_ignore_ascii_case(x)) {return None}
        Some((host.into(),port,authority.into(),format!("/{path}")))
    }
    fn blood(url:&str,proxy:bool)->Option<(String,u16,String,String)> {
        let mut out=[0u64;6];
        if unsafe{redux_reader_http_url(url.as_ptr(),url.len(),proxy.into(),out.as_mut_ptr(),out.len())}!=1{return None}
        let host=url.get(out[0] as usize..(out[0]+out[1]) as usize)?;
        let authority=url.get(out[3] as usize..(out[3]+out[4]) as usize)?;
        Some((host.into(),u16::try_from(out[2]).ok()?,authority.into(),url.get(out[5] as usize..)?.into()))
    }
    let schemes=["http://","HTTP://","https://"];
    let authorities=["host","host:80","host:+80","host:00080","host:0","host:65536","user@host","[::1]","a:b:c","-example","höst",""];
    let paths=["/a.mp4","/a.MKV?x=1","/.flac","/a.mov#x","/radio.mp3","/list.m3u8","/a.wav","/a.mp4/extra","/a?x=.mp4","/a.mkv?x=.","/a\\.mp4","/a .mp4",""];
    for scheme in schemes {for authority in authorities {for path in paths {for proxy in [false,true] {
        let url=format!("{scheme}{authority}{path}");assert_eq!(blood(&url,proxy),previous(&url,proxy),"{url:?}, proxy={proxy}");
    }}}}
    for n in [252usize,253,254,4095,4096,4097] {
        let host="a".repeat(n);let url=format!("http://{host}/a.mp4");assert_eq!(blood(&url,false),previous(&url,false));
        let path="a".repeat(n);let url=format!("http://host/{path}.mp4");assert_eq!(blood(&url,false),previous(&url,false));
    }
}

#[test]
fn actual_http_range_cache_detects_changed_validator_and_length() {
    let _blood=crate::BloodThread::enter().unwrap();
    for change in 0..3 {
        let original:Vec<u8>=(0..200_000).map(|n|(n%251) as u8).collect();
        let server=Server::new(original.clone());let cancel=Cancel::default();
        let http=eligible(&server.url("audio.flac")).unwrap().with_cancel(cancel.reader_flag());
        let mut reader=RangeReader::new(http,cancel.reader_flag()).unwrap();assert_eq!(reader.prime().unwrap(),original.len() as u64);
        let mut cached=crate::read_cache::Cached::with_cancel(reader,65536,cancel.reader_flag());
        let mut bytes=[0;128];cached.read_exact(&mut bytes).unwrap();assert_eq!(&bytes,&original[..128]);
        let count=server.state.lock().unwrap().requests.len();cached.seek(SeekFrom::Start(0)).unwrap();cached.read_exact(&mut bytes).unwrap();assert_eq!(server.state.lock().unwrap().requests.len(),count);
        {let mut state=server.state.lock().unwrap();if change==1 {state.data.push(0)} else if change==0 {state.etag="\"two\"".into()}}
        if change==2 {server.ignore_range.store(true,Ordering::Release);}
        cached.seek(SeekFrom::Start(150_000)).unwrap();assert!(cached.read(&mut bytes).is_err());
        let count=server.state.lock().unwrap().requests.len();assert!(cached.seek(SeekFrom::Start(0)).is_err());assert!(cached.read(&mut bytes).is_err());
        assert_eq!(server.state.lock().unwrap().requests.len(),count);
        let requests=server.state.lock().unwrap().requests.clone();assert!(requests[0].contains("Range: bytes=0-0"));assert!(requests[1].contains("Range: bytes=1-"));assert!(requests[1..].iter().all(|r|r.contains("If-Range: \"one\"")));
    }
}

#[test]
fn cancellation_interrupts_stalled_open_and_read() {
    let _blood=crate::BloodThread::enter().unwrap();
    for during_open in [true,false] {
        let server=Server::new(vec![3;100_000]);let cancel=Cancel::default();
        server.stall.store(if during_open {1}else{2},Ordering::Release);
        let url=server.url("fixture.mkv");let token=cancel.clone();
        let worker=thread::spawn(move || {
            let _blood=crate::BloodThread::enter().unwrap();
            if during_open {Decoder::open_media(&url,&token,false).err().map(|_|())}
            else {
                let http=eligible(&url).unwrap().with_cancel(token.reader_flag());
                let mut reader=RangeReader::new(http,token.reader_flag()).unwrap();reader.prime().unwrap();
                reader.seek(SeekFrom::Start(1)).unwrap();
                reader.read(&mut [0;16]).err().map(|_|())
            }
        });
        server.wait_requests(if during_open {1}else{2});let start=Instant::now();cancel.cancel();
        assert!(worker.join().unwrap().is_some());assert!(start.elapsed()<Duration::from_secs(2));
        assert_eq!(server.state.lock().unwrap().requests.len(),if during_open {1}else{2});
    }
}

#[test]
fn unsupported_initial_range_falls_back_and_extensionless_stream_is_unprobed() {
    let _blood=crate::BloodThread::enter().unwrap();
    let payload=vec![0u8;9600];let mut data=Vec::new();
    data.extend_from_slice(b"RIFF");data.extend_from_slice(&(36u32+payload.len() as u32).to_le_bytes());data.extend_from_slice(b"WAVEfmt ");
    data.extend_from_slice(&16u32.to_le_bytes());data.extend_from_slice(&1u16.to_le_bytes());data.extend_from_slice(&1u16.to_le_bytes());
    data.extend_from_slice(&48000u32.to_le_bytes());data.extend_from_slice(&96000u32.to_le_bytes());data.extend_from_slice(&2u16.to_le_bytes());data.extend_from_slice(&16u16.to_le_bytes());
    data.extend_from_slice(b"data");data.extend_from_slice(&(payload.len() as u32).to_le_bytes());data.extend_from_slice(&payload);
    for (name,expected_requests) in [("sample.mkv",2usize),("radio",1usize)] {
        let server=Server::new(data.clone());server.ignore_range.store(true,Ordering::Release);
        let mut decoder=Decoder::open_media(&server.url(name),&Cancel::default(),false).unwrap();
        assert!(!samples(&mut decoder).is_empty());
        let requests=server.state.lock().unwrap().requests.clone();assert_eq!(requests.len(),expected_requests,"{requests:?}");
        if name=="sample.mkv" {assert!(requests[0].contains("Range: bytes=0-0\r\n"));assert!(!requests[1].contains("If-Range:"));}
        else {assert!(!requests[0].contains("Range: bytes=0-0\r\n"));}
    }
}

fn samples(decoder:&mut Decoder)->Vec<f32> {
    let mut samples=Vec::new();while let Some(frame)=decoder.next_frame().unwrap(){if let Frame::Audio{samples:s,..}=frame {samples.extend(s)}} samples
}
#[test]
#[ignore="requires pinned FFmpeg with Matroska PCM encoder"]
fn decoder_opens_real_http_media_and_seeks_with_matching_pcm() {
    let _blood=crate::BloodThread::enter().unwrap();
    let path=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.cache/blood-http-policy-blood").join(format!("media-{}.mkv",std::process::id()));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let result=std::process::Command::new(std::env::var_os("REDUX_TEST_FFMPEG").unwrap())
        .args(["-nostdin","-y","-loglevel","error","-f","lavfi","-i","sine=frequency=440:sample_rate=48000:duration=10","-ac","2","-c:a","pcm_s16le","-threads","1"]).arg(&path).output().unwrap();
    assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
    let data=std::fs::read(&path).unwrap();assert!(data.len()>1_000_000);
    let server=Server::new(data);let cancel=Cancel::default();
    let mut actual=Decoder::open_media(&server.url("recording.mkv"),&cancel,false).unwrap_or_else(|e|panic!("{e}; requests={:?}",server.state.lock().unwrap().requests));
    let mut expected=Decoder::open_options(path.to_str().unwrap(),&Cancel::default(),false).unwrap();
    assert!(actual.seekable());let a=samples(&mut actual);let b=samples(&mut expected);assert!(a.iter().any(|sample|sample.abs()>0.01));assert_eq!(a,b);
    actual.seek(5000).unwrap();expected.seek(5000).unwrap();assert_eq!(samples(&mut actual),samples(&mut expected));
    let requests=server.state.lock().unwrap().requests.clone();assert!(requests.len()>2);assert!(requests[0].contains("Range: bytes=0-0"));assert!(requests[1..].iter().all(|r|r.contains("If-Range: \"one\"")));
    drop((actual,expected));
    // Exercise cancellation while the real decoder is waiting for a later
    // range, after the opening response and cached frames have been consumed.
    let stalled=Server::new(std::fs::read(&path).unwrap());let token=Cancel::default();let worker_token=token.clone();
    let url=stalled.url("stalled.mkv");let (ready_tx,ready_rx)=std::sync::mpsc::channel();let (go_tx,go_rx)=std::sync::mpsc::channel();
    let worker=thread::spawn(move || {
        let _blood=crate::BloodThread::enter().unwrap();
        let mut decoder=Decoder::open_media(&url,&worker_token,false).unwrap();decoder.seek(0).unwrap();
        ready_tx.send(()).unwrap();go_rx.recv().unwrap();
        loop {match decoder.next_frame(){Ok(Some(_))=>{},Ok(None)=>return false,Err(_)=>return true}}
    });
    ready_rx.recv_timeout(Duration::from_secs(10)).unwrap();
    let next=stalled.state.lock().unwrap().requests.len()+1;stalled.stall.store(next,Ordering::Release);go_tx.send(()).unwrap();
    stalled.wait_requests(next);let start=Instant::now();token.cancel();assert!(worker.join().unwrap());assert!(start.elapsed()<Duration::from_secs(2));
    assert_eq!(stalled.state.lock().unwrap().requests.len(),next);
    std::fs::remove_file(path).unwrap();
}
