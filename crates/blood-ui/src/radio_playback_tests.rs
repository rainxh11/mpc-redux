//! Isolated player integration against an ICY loopback server.
use super::*;
use std::io::{Read,Write};
use std::net::TcpListener;

fn server(bytes:Vec<u8>, first:&'static str, later:&'static str)->String {
    let listener=TcpListener::bind("127.0.0.1:0").unwrap();
    let url=format!("http://{}/radio",listener.local_addr().unwrap());
    thread::spawn(move || {
        let Ok((mut client,_))=listener.accept() else {return};
        let _=client.set_read_timeout(Some(Duration::from_secs(5)));
        let _=client.set_write_timeout(Some(Duration::from_secs(5)));
        let mut request=Vec::new();
        while !request.ends_with(b"\r\n\r\n") && request.len()<8192 {
            let mut byte=[0]; if client.read_exact(&mut byte).is_err(){return} request.push(byte[0]);
        }
        assert!(String::from_utf8_lossy(&request).to_ascii_lowercase().contains("icy-metadata: 1"));
        let length=bytes.len()+(bytes.len()/4096)*33;
        if write!(client,"HTTP/1.1 200 OK\r\nContent-Type: audio/mpeg\r\nContent-Length: {length}\r\nAccept-Ranges: none\r\nicy-name: Station\r\nicy-metaint: 4096\r\nConnection: close\r\n\r\n").is_err(){return}
        for (i,data) in bytes.chunks(4096).enumerate() {
            if client.write_all(data).is_err(){return}
            if data.len()==4096 {
                let mut tag=[0u8;33]; tag[0]=2;
                let value=format!("StreamTitle='{}';",if i<5 {first}else{later});
                tag[1..1+value.len()].copy_from_slice(value.as_bytes());
                if client.write_all(&tag).is_err(){return}
            }
        }
    });
    url
}

fn title(p:&Player)->Option<&str> {p.details.tags.iter().find(|(k,_)|k=="title").map(|(_,v)|v.as_str())}
fn open_url(url:&str) {let name=crate::wide(url);assert_eq!(unsafe{crate::playlist::mpc_open(name.as_ptr())},1);}

#[test]
#[ignore = "requires FFmpeg MP3 encoder and a Windows render endpoint"]
fn radio_titles_follow_playback_pause_and_reopen() {
    const CHILD:&str="BLOOD_RADIO_CLOCK_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let home=std::env::temp_dir().join(format!("redux-radio-clock-{}",std::process::id()));
        fs::create_dir(&home).unwrap();
        let status=Command::new(std::env::current_exe().unwrap())
            .args(["--exact","engine::tests::radio_playback::radio_titles_follow_playback_pause_and_reopen","--ignored","--nocapture"])
            .env(CHILD,"1").env("MPC_REDUX_CONFIG_DIR",&home)
            .env("BLOOD_SETTINGS_TEST",&home).env("BLOOD_DEVICES_TEST",&home)
            .current_dir(&home).status().unwrap();
        assert!(status.success(),"isolated radio player test failed in {home:?}");
        fs::remove_dir_all(home).unwrap();
        return;
    }
    crate::initialize().unwrap();
    let media=crate::fixtures::Media::new("clock.mp3",&[
        "-f","lavfi","-i","anullsrc=r=48000:cl=stereo:d=12","-c:a","libmp3lame",
        "-b:a","128k","-write_xing","0","-id3v2_version","0",
    ]);
    let bytes=fs::read(&media.0).unwrap();
    open_url(&server(bytes.clone(),"First","Later"));
    drive("first title",|p|title(p)==Some("First"));
    with_player(|p| {
        let pos=p.transport.state().position;
        // A 4096-byte boundary falls within MP3 frame 10; frame 11
        // starts at 4224 bytes / 264 ms. The overlapping frame is old.
        assert!(pos>=264 && pos<1300,"first title at {pos}");
        assert!(p.details.tags.iter().any(|x|x.0=="name" && x.1=="Station"));
    });
    assert_eq!(commands::mpc_toggle_playback(),2);
    let paused=with_player(|p|p.transport.state().position);
    let end=Instant::now()+Duration::from_millis(1800);
    while Instant::now()<end {host::service();thread::sleep(Duration::from_millis(10));}
    with_player(|p|{assert_eq!(p.transport.state().position,paused);assert_eq!(title(p),Some("First"));});
    commands::mpc_toggle_playback();
    drive("later title",|p|title(p)==Some("Later"));
    // The sixth 4096-byte boundary is exactly frame 64 (1536 ms).
    with_player(|p|assert!(p.transport.state().position>=1536));
    open_url(&server(bytes,"Fresh","Next"));
    drive("reopened title",|p|title(p)==Some("Fresh"));
    with_player(|p|{assert_ne!(title(p),Some("Later"));assert!(p.transport.state().position<1300);});
}
