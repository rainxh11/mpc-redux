use super::*;
use crate::decode::{Cancel,Decoder,Frame};
use std::{path::Path, process::Command};
fn micros(text:&str)->i64 {
    if text=="N/A" { return i64::MIN; }
    let neg=text.starts_with('-');let v=text.trim_start_matches('-');
    let (a,b)=v.split_once('.').unwrap_or((v,"0"));let mut b=b.to_string();while b.len()<6{b.push('0');}
    let n=a.parse::<i64>().unwrap()*1_000_000+b[..6].parse::<i64>().unwrap();if neg{-n}else{n}
}
fn crc32(bytes:&[u8])->u32 {
    let mut c=!0u32;
    for &b in bytes { c^=u32::from(b); for _ in 0..8 { c=(c>>1) ^ (0xedb8_8320 & 0u32.wrapping_sub(c&1)); } }
    !c
}
fn verify_packets(path:&Path,direct:&Direct) {
    let out=Command::new(std::env::var_os("REDUX_TEST_FFPROBE").unwrap()).args([
        "-v","error","-show_packets","-show_data_hash","crc32","-show_entries",
        "packet=stream_index,pts_time,dts_time,duration_time,size,data_hash","-of","compact=p=0:nk=0"]).arg(path).output().unwrap();
    assert!(out.status.success());
    let rows:Vec<_>=String::from_utf8(out.stdout).unwrap().lines().filter_map(|line| {
        let(mut stream,mut pts,mut dts,mut dur,mut size,mut hash)=(None,None,None,None,None,None);
        for part in line.split('|') {if let Some((k,v))=part.split_once('=') {match k {
            "stream_index"=>stream=v.parse::<i32>().ok(),"pts_time"=>pts=Some(micros(v)),
            "dts_time"=>dts=Some(micros(v)),"duration_time"=>dur=Some(micros(v)),
            "size"=>size=v.parse::<usize>().ok(),"data_hash"=>hash=u32::from_str_radix(v.strip_prefix("CRC32:").unwrap(),16).ok(),_=>{}
        }}}
        Some((stream?,pts.unwrap_or(i64::MIN),dts.unwrap_or(i64::MIN),dur.unwrap_or(i64::MIN),size?,hash?))
    }).collect();
    assert_eq!(direct.index.packets.len(),rows.len(),"packet count");
    for (i,(p,e)) in direct.index.packets.iter().zip(rows).enumerate() {
        let payload=p.payload.as_deref().expect("owned TS payload");
        assert_eq!((p.stream,p.pts,p.dts,p.duration,p.size,crc32(payload)),e,"packet {i}");
    }
}
fn verify_metadata(path:&Path,direct:&Direct) {
    let output=Command::new(std::env::var_os("REDUX_TEST_FFPROBE").unwrap()).args([
        "-v","error","-show_entries","stream=index,codec_name,width,height,r_frame_rate,sample_rate,channels,id",
        "-of","compact=p=0:nk=0"]).arg(path).output().unwrap();
    assert!(output.status.success());
    let text=String::from_utf8(output.stdout).unwrap();
    let mut seen=vec![false;direct.streams.len()];
    for line in text.lines() {
        let mut parts=std::collections::HashMap::new();
        for part in line.split('|') {if let Some((k,v))=part.split_once('=') {parts.insert(k,v);}}
        let Some(i)=parts.get("index").and_then(|x|x.parse::<usize>().ok()) else {continue};
        if i>=seen.len() || seen[i] {continue} seen[i]=true;
        let s=&direct.streams[i];
        assert_eq!(Some(&s.codec.as_str()),parts.get("codec_name"),"codec stream {i}");
        let id=parts.get("id").and_then(|v|u32::from_str_radix(v.trim_start_matches("0x"),16).ok()).unwrap();
        assert_eq!(s.id as u32,id,"pid stream {i}");
        if s.kind==1 {
            assert_eq!(s.width,parts["width"].parse::<u32>().unwrap());
            assert_eq!(s.height,parts["height"].parse::<u32>().unwrap());
            let (n,d)=parts["r_frame_rate"].split_once('/').unwrap();
            assert_eq!(s.frame_rate,(n.parse().unwrap(),d.parse().unwrap()));
        } else {
            assert_eq!(s.sample_rate,parts["sample_rate"].parse::<u32>().unwrap());
            assert_eq!(s.channels,parts["channels"].parse::<u32>().unwrap());
        }
    }
    assert!(seen.iter().all(|v|*v),"missing FFprobe stream metadata");
}
fn decoded(d:&mut Decoder)->(Vec<(i64,Vec<u8>)>,Vec<f32>,Vec<i64>) {
    let mut video=vec![];let mut audio=vec![];let mut times=vec![];
    while let Some(f)=d.next_frame().unwrap(){match f {
        Frame::Video{timestamp_ms,bgra,..}=>video.push((timestamp_ms,bgra)),
        Frame::Audio{timestamp_ms,samples}=>{times.push(timestamp_ms);audio.extend(samples);},
        _=>panic!("unexpected subtitle")
    }}
    (video,audio,times)
}
fn verify(path:&Path) {
    let _scope=crate::BloodThread::enter().unwrap();
    let bytes=std::fs::read(path).unwrap();
    let direct=direct(&bytes).expect("Blood TS direct metadata and index");
    assert_eq!(direct.streams.len(),2);
    verify_packets(path,&direct);
    verify_metadata(path,&direct);
    let mut peer=Decoder::open_options(path.to_str().unwrap(),&Cancel::default(),false).unwrap();
    let expected=decoded(&mut peer);assert_eq!(expected.0.len(),36);assert!(!expected.1.is_empty());
    let mut d=Decoder::open_media(path.to_str().unwrap(),&Cancel::default(),false).unwrap();
    assert!(d.direct_reader(),"decoder silently fell back");
    assert_eq!(d.metadata().tracks.len(),2);
    let first=decoded(&mut d);
    assert!(first==expected,"initial mismatch video {}/{} audio {}/{}",first.0.len(),expected.0.len(),first.1.len(),expected.1.len());
    for _ in 0..2 {d.seek(0).unwrap();let a=decoded(&mut d);
        assert!(a==expected,"rewind mismatch video {}/{} audio {}/{} first audio {:?} vs {:?}",a.0.len(),expected.0.len(),a.1.len(),expected.1.len(),a.2.first(),expected.2.first());
    }
}
struct Fixture { path: std::path::PathBuf, _dir: Option<tempfile::TempDir> }
fn file(name:&str)->Fixture {
    if let Some(root)=std::env::var_os("REDUX_TS_CONTROLS") { return Fixture { path:std::path::PathBuf::from(root).join(name),_dir:None }; }
    let dir=tempfile::Builder::new().prefix("ts-avc-controls-").tempdir().unwrap();
    let path=dir.path().join(name);
    let (video,audio,reorder)=match name {
        "12-avc-aac.ts"=>("avc","aac",false),"13-avc-ac3.ts"=>("avc","ac3",false),
        "14-avcb-aac.ts"=>("avc","aac",true),"16-hevc-aac.ts"=>("hevc","aac",false),
        "42-avc-ac3.m2ts"=>("avc","ac3",false),_=>panic!("unknown fixture")
    };
    let mut cmd=Command::new(std::env::var_os("REDUX_TEST_FFMPEG").unwrap());
    cmd.args(["-nostdin","-y","-hide_banner","-v","error","-f","lavfi","-i","testsrc2=size=160x96:rate=24:duration=1.5",
        "-f","lavfi","-i","anoisesrc=color=white:seed=12435:amplitude=0.1:sample_rate=48000:duration=1.5",
        "-map","0:v:0","-map","1:a:0","-threads","1"]);
    if video=="avc" {cmd.args(["-c:v","libx264","-preset","veryfast","-bf",if reorder {"3"} else {"0"},"-g","12","-x264-params","threads=1:scenecut=0"]);}
    else {cmd.args(["-c:v","libx265","-preset","ultrafast","-x265-params","log-level=error:keyint=12:frame-threads=1:pools=1:repeat-headers=1:bframes=0","-pix_fmt","yuv420p10le"]);}
    let status=cmd.args(["-ac","2","-c:a",audio,"-ar","48000"]).arg(&path).status().unwrap();assert!(status.success());
    Fixture {path,_dir:Some(dir)}
}
#[test] #[ignore="requires generated transport controls and FFprobe"]
fn ts_control_avc_zero_b_aac() {verify(&file("12-avc-aac.ts").path);}
#[test] #[ignore="requires generated transport controls and FFprobe"]
fn ts_control_avc_zero_b_ac3() {verify(&file("13-avc-ac3.ts").path);}
#[test] #[ignore="requires generated transport controls and FFprobe"]
fn ts_control_avc_b_aac_regression() {verify(&file("14-avcb-aac.ts").path);}
#[test] #[ignore="requires generated transport controls and FFprobe"]
fn ts_control_hevc_zero_b_aac_regression() {verify(&file("16-hevc-aac.ts").path);}
#[test] #[ignore="requires generated transport controls and FFprobe"]
fn ts_control_m2ts_avc_zero_b_ac3() {verify(&file("42-avc-ac3.m2ts").path);}

#[test] #[ignore="requires generated transport controls and FFmpeg"]
fn ts_avc_generated_rejects_damaged_transport() {
    let _scope=crate::BloodThread::enter().unwrap();
    let fixture=file("13-avc-ac3.ts"); let bytes=std::fs::read(&fixture.path).unwrap();
    assert!(direct(&bytes).is_some());
    let mut damaged=bytes.clone(); damaged[0]=0;
    assert!(direct(&damaged).is_none(),"bad sync must fail closed");
    assert!(direct(&bytes[..bytes.len()-1]).is_none(),"truncation must fail closed");
}
