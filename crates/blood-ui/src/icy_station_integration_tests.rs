//! Local PLS and radio endpoints exercise the real HTTP and decoder path.
use super::*;
use crate::decode::{Cancel,Decoder,Frame};
use std::{collections::HashMap,io::{Read,Write},net::{SocketAddr,TcpListener},sync::{Arc,Mutex,atomic::{AtomicBool,Ordering}},thread,time::{Duration,Instant}};

#[derive(Clone)] struct Reply {status:u16,headers:String,body:Vec<u8>,stall:bool}
struct Server {addr:SocketAddr,routes:Arc<Mutex<HashMap<String,Reply>>>,requests:Arc<Mutex<Vec<String>>>,raw_requests:Arc<Mutex<Vec<String>>>,stop:Arc<AtomicBool>,worker:Option<thread::JoinHandle<()>>}
impl Server {
    fn new()->Self {
        let listener=TcpListener::bind("127.0.0.1:0").unwrap();listener.set_nonblocking(true).unwrap();
        let addr=listener.local_addr().unwrap();let routes=Arc::new(Mutex::new(HashMap::<String,Reply>::new()));
        let requests=Arc::new(Mutex::new(Vec::new()));let raw_requests=Arc::new(Mutex::new(Vec::new()));let stop=Arc::new(AtomicBool::new(false));
        let (rs,log,raw_log,done)=(routes.clone(),requests.clone(),raw_requests.clone(),stop.clone());
        let worker=thread::spawn(move || while !done.load(Ordering::Acquire) {
            match listener.accept() {
                Ok((mut socket,_))=>{
                    let (routes,requests,raw_requests,stop)=(rs.clone(),log.clone(),raw_log.clone(),done.clone());
                    thread::spawn(move || {
                        socket.set_nonblocking(false).unwrap();let _=socket.set_read_timeout(Some(Duration::from_secs(5)));
                        let mut raw=Vec::new();let mut byte=[0];
                        while raw.len()<16384 && !raw.ends_with(b"\r\n\r\n") {if socket.read_exact(&mut byte).is_err(){return}raw.push(byte[0]);}
                        let request=String::from_utf8_lossy(&raw);let path=request.lines().next().and_then(|l|l.split_whitespace().nth(1)).unwrap_or("").to_owned();
                        raw_requests.lock().unwrap().push(request.into_owned());
                        requests.lock().unwrap().push(path.clone());
                        let Some(reply)=routes.lock().unwrap().get(&path).cloned() else {let _=socket.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");return};
                        if reply.stall {while !stop.load(Ordering::Acquire){thread::sleep(Duration::from_millis(10));}return}
                        let _=write!(socket,"HTTP/1.1 {} Test\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n",reply.status,reply.headers,reply.body.len());
                        let _=socket.write_all(&reply.body);
                    });
                },
                Err(e) if e.kind()==std::io::ErrorKind::WouldBlock=>thread::sleep(Duration::from_millis(2)),
                Err(_)=>break,
            }
        });
        Self{addr,routes,requests,raw_requests,stop,worker:Some(worker)}
    }
    fn url(&self,path:&str)->String {format!("http://{}{path}",self.addr)}
    fn set(&self,path:&str,status:u16,headers:&str,body:Vec<u8>) {self.routes.lock().unwrap().insert(path.into(),Reply{status,headers:headers.into(),body,stall:false});}
    fn stall(&self,path:&str) {self.routes.lock().unwrap().insert(path.into(),Reply{status:200,headers:String::new(),body:Vec::new(),stall:true});}
    fn requests(&self)->Vec<String> {self.requests.lock().unwrap().clone()}
    fn wait(&self,path:&str) {let end=Instant::now()+Duration::from_secs(8);while !self.requests().iter().any(|p|p==path){assert!(Instant::now()<end,"no request for {path}");thread::sleep(Duration::from_millis(5));}}
}
impl Drop for Server {fn drop(&mut self){self.stop.store(true,Ordering::Release);if let Some(w)=self.worker.take(){w.join().unwrap();}}}

fn mp3()->Vec<u8> {
    let root=std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.cache/blood-typed-station-title");std::fs::create_dir_all(&root).unwrap();
    let path=root.join(format!("station-{}.mp3",std::process::id()));
    let output=std::process::Command::new(std::env::var_os("REDUX_TEST_FFMPEG").expect("pinned FFmpeg"))
        .args(["-nostdin","-y","-loglevel","error","-f","lavfi","-i","sine=frequency=440:sample_rate=48000:duration=16","-ac","2","-c:a","libmp3lame","-b:a","128k","-write_xing","0","-id3v2_version","0","-threads","1"])
        .arg(&path).output().unwrap();
    assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
    let bytes=std::fs::read(&path).unwrap();std::fs::remove_file(path).unwrap();bytes
}
fn icy(bytes:&[u8])->Vec<u8> {
    icy_with_change(bytes,50)
}
fn icy_with_change(bytes:&[u8],change:usize)->Vec<u8> {
    let mut wire=Vec::new();
    for (index,part) in bytes.chunks(4096).enumerate() {
        wire.extend_from_slice(part);
        if part.len()==4096 {let mut meta=[0u8;33];meta[0]=2;let title=if index<change {b"StreamTitle='First';"} else {b"StreamTitle='Later';"};meta[1..1+title.len()].copy_from_slice(title);wire.extend_from_slice(&meta);}
    }
    wire
}
fn title(tags:&[(String,String)],key:&str)->Option<String> {tags.iter().find(|(k,_)|k==key).map(|(_,v)|v.clone())}

#[test]
#[ignore="requires the pinned FFmpeg MP3 encoder"]
fn explicit_pls_opens_first_station_and_preserves_timed_icy_and_names() {
    let _blood=crate::BloodThread::enter().unwrap();let bytes=mp3();
    for real_name in [false,true] {
        let server=Server::new();
        let playlist=format!("[playlist]\r\nFile2={}\r\nTitle2=Playlist Name\r\nFile1={}\r\nTitle1=Wrong\r\nNumberOfEntries=2\r\n",server.url("/live"),server.url("/wrong"));
        server.set("/radio.pls",200,"Content-Type: audio/x-scpls\r\n",playlist.into_bytes());
        let header=if real_name {"Content-Type: audio/mpeg\r\nicy-name: Real Station\r\nicy-metaint: 4096\r\nAccept-Ranges: none\r\n"} else {"Content-Type: audio/mpeg\r\nicy-metaint: 4096\r\nAccept-Ranges: none\r\n"};
        server.set("/live",200,header,icy(&bytes));
        let mut decoder=Decoder::open_media(&server.url("/radio.pls"),&Cancel::default(),false).unwrap();
        let headers=decoder.radio_data(false);let tags=crate::icy::metadata(&headers,b"");
        assert_eq!(title(&tags,"name").as_deref(),if real_name {Some("Real Station")}else{None});
        assert_eq!(decoder.station_fallback().as_ref().map(|v|v.as_str()),Some("Playlist Name"));
        assert!(decoder.radio_data(true).is_empty(),"probe exposed buffered title");
        let mut count=0usize;let mut first=false;let mut later=false;let mut nonzero=false;
        while let Some(frame)=decoder.next_frame().unwrap() {
            let Frame::Audio{samples,..}=frame else {panic!("expected audio")};
            let byte_pos=(count/1152)*384;
            let tags=crate::icy::metadata(&headers,&decoder.radio_data(true));
            let actual=title(&tags,"title");let expected=if byte_pos<4096 {None}else if byte_pos<51*4096 {Some("First")}else{Some("Later")};
            assert_eq!(actual.as_deref(),expected,"byte={byte_pos} sample={count}");
            first|=actual.as_deref()==Some("First");later|=actual.as_deref()==Some("Later");
            nonzero|=samples.iter().any(|s|s.abs()>0.01);count+=samples.len()/2;
        }
        assert!(first && later && nonzero);assert_eq!(server.requests(),["/radio.pls","/live"]);
        let requests=server.raw_requests.lock().unwrap();
        assert!(requests[0].to_ascii_lowercase().contains("user-agent: lavf/"));
        assert!(requests[0].to_ascii_lowercase().contains("icy-metadata: 1"));
        assert!(requests.iter().all(|r|!r.to_ascii_lowercase().contains("\r\nauthorization:")));
    }
}

#[test]
fn explicit_pls_rejects_unsafe_or_nested_targets_without_requesting_them() {
    let _blood=crate::BloodThread::enter().unwrap();
    for scenario in 0..3 {
        let server=Server::new();let target=match scenario {0=>format!("http://u:p@{}/trap",server.addr),1=>server.url("/nested"),_=>server.url("/redirect")};
        let playlist=format!("[playlist]\nFile1={target}\nFile2={}\nNumberOfEntries=2\n",server.url("/wrong"));
        server.set("/radio.pls",200,"Content-Type: audio/x-scpls\r\n",playlist.into_bytes());
        server.set("/nested",200,"Content-Type: audio/x-scpls\r\n",format!("[playlist]\nFile1={}\n",server.url("/trap")).into_bytes());
        server.set("/redirect",302,"Location: /trap\r\n",Vec::new());
        assert!(Decoder::open_media(&server.url("/radio.pls"),&Cancel::default(),false).is_err());
        let requests=server.requests();assert!(!requests.iter().any(|p|p=="/trap" || p=="/wrong"),"{requests:?}");
        assert_eq!(requests.len(),if scenario==0 {1}else{2});
    }
}

#[test]
#[ignore="requires the pinned FFmpeg MP3 encoder"]
fn worker_pipeline_retains_original_playlist_uri_and_timestamps() {
    let _blood=crate::BloodThread::enter().unwrap();let server=Server::new();let bytes=mp3();
    let url=server.url("/radio.pls");
    let long_title="é".repeat(700);
    let mut playlist_body=format!("[playlist]\nFile1={}\nTitle1=",server.url("/live")).into_bytes();
    playlist_body.extend(std::iter::repeat_n(0xe9,700));playlist_body.push(b'\n');
    server.set("/radio.pls",200,"Content-Type: audio/x-scpls\r\n",playlist_body);
    server.set("/live",200,"Content-Type: audio/mpeg\r\nicy-metaint: 4096\r\nAccept-Ranges: none\r\n",icy(&bytes));
    let mut playlist=crate::playlist::Playlist::default();assert!(playlist.open(&[url.clone()]));assert_eq!(playlist.entries()[0].path,url);
    let pipe=crate::pipeline::Pipeline::open(url,7,false,None,false).unwrap();
    let until=Instant::now()+Duration::from_secs(15);let mut ready=false;let mut audio=false;let mut first=false;
    while !(ready && audio && first) {
        assert!(Instant::now()<until,"pipeline stalled: {ready} {audio} {first}");
        match pipe.poll() {
            Some(crate::pipeline::Event::Ready(opened))=>{
                assert_eq!(title(&opened.details.tags,"name").as_deref(),Some(long_title.as_str()));ready=true;
            }
            Some(crate::pipeline::Event::Decoded(7,Frame::Audio{samples,..},_,_))=>audio|=samples.iter().any(|x|x.abs()>0.01),
            Some(crate::pipeline::Event::Radio(7,due,headers,packet,fallback))=>{
                assert_eq!(fallback.as_ref().map(|v|v.as_str()),Some(long_title.as_str()));
                let tags=crate::icy::metadata(&headers,&packet);
                if title(&tags,"title").as_deref()==Some("First") {assert!((264..500).contains(&due),"metadata due at {due}");first=true;}
            }
            Some(crate::pipeline::Event::Failed(_,error))=>panic!("pipeline failed: {error}"),
            Some(_)=>{},
            None=>thread::sleep(Duration::from_millis(5)),
        }
    }
    drop(pipe);assert_eq!(server.requests(),["/radio.pls","/live"]);
}

#[test]
fn playlist_redirects_are_bounded_and_cancellation_stops_open() {
    let _blood=crate::BloodThread::enter().unwrap();let server=Server::new();
    server.set("/radio.pls",302,"Location: /next\r\n",Vec::new());
    server.set("/next",200,"Content-Type: audio/x-scpls\r\n",format!("[playlist]\nFile1={}\n",server.url("/unopened")).into_bytes());
    let station=fetch(&server.url("/radio.pls"),Cancel::default().reader_flag()).unwrap();assert_eq!(station.url,server.url("/unopened"));assert_eq!(server.requests(),["/radio.pls","/next"]);
    let server=Server::new();server.set("/bad.pls",302,&format!("Location: http://u:p@{}/trap\r\n",server.addr),Vec::new());
    assert!(fetch(&server.url("/bad.pls"),Cancel::default().reader_flag()).is_err());assert_eq!(server.requests(),["/bad.pls"]);
    let server=Server::new();
    server.set("/loop.pls",302,"Location: /r0\r\n",Vec::new());
    for n in 0..6 {server.set(&format!("/r{n}"),302,&format!("Location: /r{}\r\n",n+1),Vec::new());}
    assert!(fetch(&server.url("/loop.pls"),Cancel::default().reader_flag()).is_err());
    let requests=server.requests();assert_eq!(requests.len(),6);assert!(!requests.iter().any(|p|p=="/r5"));
    let server=Server::new();server.set("/large.pls",200,"Content-Type: audio/x-scpls\r\n",vec![b'x';262145]);
    assert!(fetch(&server.url("/large.pls"),Cancel::default().reader_flag()).is_err());assert_eq!(server.requests(),["/large.pls"]);
    let server=Server::new();let bad=format!("[playlist]\nFile1={}\nFile1={}\n",server.url("/trap"),server.url("/wrong"));
    server.set("/malformed.pls",200,"Content-Type: audio/x-scpls\r\n",bad.into_bytes());
    assert!(fetch(&server.url("/malformed.pls"),Cancel::default().reader_flag()).is_err());assert_eq!(server.requests(),["/malformed.pls"]);
    let server=Server::new();server.stall("/stall.pls");let cancel=Cancel::default();let token=cancel.clone();let url=server.url("/stall.pls");
    let worker=thread::spawn(move || {let _blood=crate::BloodThread::enter().unwrap();Decoder::open_media(&url,&token,false).is_err()});
    server.wait("/stall.pls");let start=Instant::now();cancel.cancel();assert!(worker.join().unwrap());assert!(start.elapsed()<Duration::from_secs(2));assert_eq!(server.requests(),["/stall.pls"]);
}

#[test]
fn user_open_keeps_playlist_uri_and_fetches_off_the_caller_thread() {
    crate::initialize().unwrap();let server=Server::new();server.stall("/slow.pls");
    let url=server.url("/slow.pls");let wide=crate::wide(&url);let start=Instant::now();
    assert_eq!(unsafe{crate::playlist::mpc_open(wide.as_ptr())},1);
    assert!(start.elapsed()<Duration::from_secs(2),"open waited for the stalled response");
    crate::with_player(|p|assert_eq!(p.source,url));
    server.wait("/slow.pls");let start=Instant::now();crate::with_player(|p|p.close());
    assert!(start.elapsed()<Duration::from_secs(2),"closing did not cancel the fetch");
    assert_eq!(server.requests(),["/slow.pls"]);
}

#[test]
#[ignore="requires pinned FFmpeg MP3 encoder and a Windows render endpoint"]
fn player_keeps_long_pls_fallback_through_pause_updates_and_reopen() {
    const CHILD:&str="BLOOD_TYPED_PLS_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let home=std::env::temp_dir().join(format!("typed-pls-player-{}",std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let status=std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact","icy_station::integration_tests::player_keeps_long_pls_fallback_through_pause_updates_and_reopen","--ignored","--nocapture"])
            .env(CHILD,"1").env("MPC_REDUX_CONFIG_DIR",&home).env("BLOOD_SETTINGS_TEST",&home).env("BLOOD_DEVICES_TEST",&home)
            .current_dir(&home).status().unwrap();
        assert!(status.success(),"isolated player test failed in {home:?}");return;
    }
    crate::initialize().unwrap();assert_eq!(crate::commands::mpc_set_volume(0),1);
    let server=Server::new();let bytes=mp3();let long="é".repeat(700);
    let mut playlist=format!("[playlist]\nFile1={}\nTitle1=",server.url("/first")).into_bytes();
    playlist.extend(std::iter::repeat_n(0xe9,700));playlist.push(b'\n');
    server.set("/first.pls",200,"Content-Type: audio/x-scpls\r\n",playlist);
    server.set("/first",200,"Content-Type: audio/mpeg\r\nicy-metaint: 4096\r\nAccept-Ranges: none\r\n",icy_with_change(&bytes,4));
    server.set("/second.pls",200,"Content-Type: audio/x-scpls\r\n",format!("[playlist]\nFile1={}\nTitle1=New Playlist\n",server.url("/second")).into_bytes());
    server.set("/second",200,"Content-Type: audio/mpeg\r\nicy-name: Real Station\r\nicy-metaint: 4096\r\nAccept-Ranges: none\r\n",icy_with_change(&bytes,4));
    let open=|url:&str| {let name=crate::wide(url);assert_eq!(unsafe{crate::playlist::mpc_open(name.as_ptr())},1);};
    let drive=|wanted:&str| {
        let until=Instant::now()+Duration::from_secs(12);
        loop {
            crate::host::service();
            if crate::with_player(|p|title(&p.details.tags,"title").as_deref()==Some(wanted)) {break}
            assert!(Instant::now()<until && !crate::with_player(|p|p.transport.state().load==3),"waiting for {wanted}: {}",crate::ERROR.with_borrow(Clone::clone));
            thread::sleep(Duration::from_millis(5));
        }
    };
    let first_url=server.url("/first.pls");open(&first_url);drive("First");
    crate::with_player(|p| {assert_eq!(p.source,first_url);assert_eq!(title(&p.details.tags,"name").as_deref(),Some(long.as_str()));assert!(p.transport.state().position>=264);});
    assert_eq!(crate::commands::mpc_toggle_playback(),2);
    let paused=crate::with_player(|p|p.transport.state().position);let until=Instant::now()+Duration::from_millis(1500);
    while Instant::now()<until {crate::host::service();thread::sleep(Duration::from_millis(10));}
    crate::with_player(|p|{assert_eq!(p.transport.state().position,paused);assert_eq!(title(&p.details.tags,"title").as_deref(),Some("First"));assert_eq!(title(&p.details.tags,"name").as_deref(),Some(long.as_str()));});
    crate::commands::mpc_toggle_playback();drive("Later");
    let generation=crate::with_player(|p|{assert!(p.transport.state().position>=1296);assert_eq!(title(&p.details.tags,"name").as_deref(),Some(long.as_str()));p.transport.state().generation});
    let second_url=server.url("/second.pls");open(&second_url);drive("First");
    crate::with_player(|p|{assert_eq!(p.source,second_url);assert_ne!(p.transport.state().generation,generation);assert_eq!(title(&p.details.tags,"name").as_deref(),Some("Real Station"));});
    drive("Later");crate::with_player(|p|{assert_eq!(title(&p.details.tags,"name").as_deref(),Some("Real Station"));p.close();});
    assert_eq!(server.requests(),["/first.pls","/first","/second.pls","/second"]);
}
