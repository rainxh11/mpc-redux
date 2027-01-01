use super::*;
use crate::decode::{Cancel, Decoder, Frame};
use std::{path::Path, process::Command};

fn fixture_matrix() -> (Option<tempfile::TempDir>, std::path::PathBuf) {
    if let Some(path)=std::env::var_os("REDUX_MKV_MATRIX") { return (None,path.into()); }
    let temp=tempfile::Builder::new().prefix("hevc-inband-matrix-").tempdir().unwrap();
    let root=temp.path().to_path_buf();
    let sub=root.join("fixture.srt");
    std::fs::write(&sub,"1\n00:00:00,120 --> 00:00:00,810\nMPC-REDUX Ω\n\n2\n00:00:01,100 --> 00:00:01,480\nlast\n").unwrap();
    for subs in [0usize,2,54] {
        let full=root.join(format!("full-{subs}.mkv"));
        let mut cmd=Command::new(std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG"));
        cmd.args(["-hide_banner","-nostdin","-v","error","-y","-f","lavfi","-i",
            "testsrc2=size=320x180:rate=24:duration=1.5","-f","lavfi","-i","anullsrc=r=48000:cl=5.1:d=1.5","-i"]).arg(&sub)
            .args(["-map","0:v:0","-map","1:a:0"]);
        for _ in 0..subs { cmd.args(["-map","2:s:0"]); }
        let status=cmd.args(["-c:v","libx265","-pix_fmt","yuv420p10le","-threads","1","-x265-params",
            "log-level=error:repeat-headers=1:keyint=24:min-keyint=24:frame-threads=1:pools=1:bframes=4:colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc:range=limited:chromaloc=2",
            "-c:a","eac3","-b:a","384k","-c:s","srt","-map_metadata","-1","-write_crc32","0"]).arg(&full).status().unwrap();
        assert!(status.success());
        let bytes=std::fs::read(&full).unwrap();
        std::fs::write(root.join(format!("inband-{subs}.mkv")),inband_copy(&bytes)).unwrap();
    }
    (Some(temp),root)
}

fn ffprobe_packets(path: &Path) -> Vec<(i32,i64,i64,i64)> {
    let output=Command::new(std::env::var_os("REDUX_TEST_FFPROBE").unwrap())
        .args(["-v","error","-show_packets","-show_entries","packet=stream_index,pts_time,dts_time,size","-of","compact=p=0:nk=0"])
        .arg(path).output().unwrap();
    assert!(output.status.success());
    fn micros(text: &str) -> i64 {
        if text == "N/A" { return i64::MIN }
        let negative=text.starts_with('-'); let value=text.trim_start_matches('-');
        let (sec,fraction)=value.split_once('.').unwrap_or((value,"0"));
        let mut f=fraction.to_owned(); while f.len()<6 { f.push('0'); }
        let total=sec.parse::<i64>().unwrap()*1_000_000+f[..6].parse::<i64>().unwrap();
        if negative {-total} else {total}
    }
    String::from_utf8(output.stdout).unwrap().lines().filter_map(|line| {
        let mut stream=None;let mut pts=None;let mut dts=None;let mut size=None;
        for part in line.split('|') { if let Some((key,value))=part.split_once('=') {
            match key { "stream_index"=>stream=value.parse::<i32>().ok(), "pts_time"=>pts=Some(micros(value)),
                "dts_time"=>dts=Some(micros(value)),"size"=>size=value.parse::<i64>().ok(),_=>{} }
        }}
        Some((stream?,pts.unwrap_or(i64::MIN),dts.unwrap_or(i64::MIN),size?))
    }).collect()
}

fn verify_index(path: &Path, expected_tracks: usize) {
    eprintln!("verify {}",path.display());
    let bytes=std::fs::read(path).unwrap();
    let direct=direct_with_fonts(&bytes).expect("Blood direct metadata").0;
    assert_eq!(direct.streams.len(),expected_tracks);
    let expected=ffprobe_packets(path);
    assert_eq!(direct.index.packets.len(),expected.len());
    for (n,(p,e)) in direct.index.packets.iter().zip(expected).enumerate() {
        assert_eq!((p.stream,p.pts,p.dts,p.size as i64),e,"packet {n} {}",path.display());
    }
    let mut decoder=Decoder::open_media(path.to_str().unwrap(),&Cancel::default(),false).unwrap();
    assert!(decoder.direct_reader(),"must use Blood packet index");
    assert_eq!(decoder.metadata().tracks.len(),expected_tracks);
    let mut peer=Decoder::open_options(path.to_str().unwrap(),&Cancel::default(),false).unwrap();
    fn collect(d:&mut Decoder, target:i64) -> (Vec<(i64,Vec<u8>)>,Vec<f32>) {
        let mut video=vec![];let mut audio=vec![];
        while let Some(frame)=d.next_frame().unwrap() { match frame {
            Frame::Video{timestamp_ms,bgra,..} if timestamp_ms>=target =>video.push((timestamp_ms,bgra)),
            Frame::Audio{timestamp_ms,samples} if timestamp_ms>=target=>audio.extend(samples),
            _=>{}
        }}
        (video,audio)
    }
    let reference=collect(&mut peer,0);
    assert_eq!(reference.0.len(),36);
    assert!(!reference.1.is_empty());
    let actual=collect(&mut decoder,0);
    assert!(actual.0==reference.0,"initial video differs {} vs {}",actual.0.len(),reference.0.len());
    assert!(actual.1==reference.1,"initial audio differs {} vs {}",actual.1.len(),reference.1.len());
    peer.seek(0).unwrap();
    let ffmpeg_rewind=collect(&mut peer,0);
    if ffmpeg_rewind.1 != reference.1 {
        eprintln!("FFmpeg rewind differs from uninterrupted audio: {} vs {}",ffmpeg_rewind.1.len(),reference.1.len());
    }
    for ms in [0,500,0] {
        decoder.seek(ms).unwrap();
        let mut continuous=Decoder::open_options(path.to_str().unwrap(),&Cancel::default(),false).unwrap();
        let a=collect(&mut decoder,ms);let b=collect(&mut continuous,ms);
        let av:Vec<_>=a.0.iter().map(|f|f.0).collect();let bv:Vec<_>=b.0.iter().map(|f|f.0).collect();
        assert!(a.0==b.0,"seek {ms}: video mismatch pts {av:?} vs {bv:?}");
        if a.1 != b.1 {
                let first=a.1.iter().zip(&b.1).position(|(x,y)|x!=y);
                let last=a.1.iter().zip(&b.1).rposition(|(x,y)|x!=y);
                let count=a.1.iter().zip(&b.1).filter(|(x,y)|x!=y).count();
                let max=a.1.iter().zip(&b.1).map(|(x,y)|(x-y).abs()).fold(0.0f32,f32::max);
                let values=first.map(|i|(a.1[i],b.1[i]));
                panic!("seek {ms}: audio mismatch lengths {} vs {}, first {first:?} {values:?}, last {last:?}, differing {count}, max_abs {max:e}",a.1.len(),b.1.len());
        }
    }
}

#[test]
#[ignore="requires generated control matrix and FFprobe"]
fn hevc_inband_control_matrix_matches_ffmpeg() {
    let _scope=crate::BloodThread::enter().unwrap();
    let (_fixture,home)=fixture_matrix();
    for subs in [0usize,2,54] { for style in ["full","inband"] {
        verify_index(&home.join(format!("{style}-{subs}.mkv")),subs+2);
    }}
}

#[test]
#[ignore="requires generated control matrix and exposes existing EAC3 midseek mismatch"]
fn hevc_inband_eac3_midseek_matches_uninterrupted() {
    let _scope=crate::BloodThread::enter().unwrap();
    let (_fixture,home)=fixture_matrix();
    for style in ["full","inband"] { verify_index(&home.join(format!("{style}-0.mkv")),2); }
}

#[test]
#[ignore="requires generated control matrix and FFprobe"]
fn hevc_inband_packet_matrix_matches_ffprobe() {
    let _scope=crate::BloodThread::enter().unwrap();
    let (_fixture,home)=fixture_matrix();
    for subs in [0usize,2,54] { for style in ["full","inband"] {
        let path=home.join(format!("{style}-{subs}.mkv"));
        let bytes=std::fs::read(&path).unwrap();
        let direct=direct_with_fonts(&bytes).expect("Blood direct index").0;
        assert_eq!(direct.streams.len(),subs+2);
        let reference=ffprobe_packets(&path);
        assert_eq!(direct.index.packets.len(),reference.len());
        for (n,(p,e)) in direct.index.packets.iter().zip(reference).enumerate() {
            assert_eq!((p.stream,p.pts,p.dts,p.size as i64),e,"{} packet {n}",path.display());
        }
    }}
}

fn sample_path() -> String {
    std::env::var("REDUX_SAMPLE_HEVC").unwrap_or_else(|_| {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../samples/the.further.mis-adventures.of.cliff.booth.2026.hdr.2160p.web.h265-ethel.sample.mkv").to_string_lossy().into_owned()
    })
}
#[test]
#[ignore="requires read-only HEVC sample and FFprobe"]
fn hevc_inband_real_sample_packet_index() {
    let _scope=crate::BloodThread::enter().unwrap();
    let path=sample_path();
    let (_,mapped)=crate::splitters::Storage::read_local(&path,||false,|_,_|2).expect("sample mapping");
    let index=parse(&mapped).expect("sample Blood index");
    let metadata=direct_with_fonts(&mapped).expect("sample metadata").0;
    assert_eq!(metadata.streams.len(),56);
    assert_eq!(index.packets.iter().filter(|p|p.stream==0).count(),1447);
    let expected=ffprobe_packets(Path::new(&path));
    assert_eq!(index.packets.len(),expected.len());
    for (n,(packet,reference)) in index.packets.iter().zip(expected).enumerate() {
        assert_eq!((packet.stream,packet.pts,packet.dts,packet.size as i64),reference,"sample packet {n}");
    }
}

#[test]
#[ignore="requires read-only HEVC sample and FFmpeg"]
fn hevc_inband_real_sample_direct_decode_and_seek() {
    let _scope=crate::BloodThread::enter().unwrap();
    let path=sample_path();
    let mut direct=Decoder::open_media(&path,&Cancel::default(),false).unwrap();
    assert!(direct.direct_reader(),"sample must use Blood packet index");
    assert_eq!(direct.metadata().tracks.len(),56,"sample track count");
    let (_,mapped)=crate::splitters::Storage::read_local(&path,||false,|_,_|2).expect("sample mapping");
    let index=parse(&mapped).expect("sample Blood index");
    let video_packets=index.packets.iter().filter(|p|p.stream==0).count();
    eprintln!("sample tracks={} video_packets={video_packets}",direct.metadata().tracks.len());
    assert_eq!(video_packets,1447,"sample video packet count");
    drop(index);drop(mapped);
    let mut peer=Decoder::open_options(&path,&Cancel::default(),false).unwrap();
    fn video(d:&mut Decoder, target:i64)->(i64,Vec<u8>) {
        loop { match d.next_frame().unwrap() {
            Some(Frame::Video{timestamp_ms,bgra,..}) if timestamp_ms>=target=>return (timestamp_ms,bgra),
            Some(_)=>{},None=>panic!("missing sample video")
        }}
    }
    for _ in 0..3 { let a=video(&mut direct,0);let b=video(&mut peer,0);assert!(a==b,"sample initial frame mismatch at {} vs {}",a.0,b.0); }
    direct.seek(5000).unwrap(); peer.seek(5000).unwrap();
    let a=video(&mut direct,5000);let b=video(&mut peer,5000);assert!(a==b,"sample seek mismatch at {} vs {}",a.0,b.0);
}

fn inband_copy(full: &[u8]) -> Vec<u8> {
    let direct=direct_with_fonts(full).expect("generated full direct").0;
    let config=&direct.streams.iter().find(|s|s.codec=="hevc").unwrap().extradata;
    assert!(config.len()>27 && config[22]>0);
    let matches:Vec<_>=full.windows(config.len()).enumerate().filter_map(|(i,b)|(b==config).then_some(i)).collect();
    assert_eq!(matches.len(),1);
    let at=matches[0];
    fn vint(data:&[u8])->Option<u64> {
        let first=*data.first()?; let width=(first.leading_zeros()+1) as usize;
        if width!=data.len() || width>8 { return None; }
        let mut v=if width==8 { 0 } else { (first & (0xff >> width)) as u64 };
        for b in &data[1..] { v=(v<<8)|u64::from(*b); }
        Some(v)
    }
    fn encode(value:usize,width:usize)->Vec<u8> {
        assert!(width<=8 && value < (1usize << (7*width))-1);
        let raw=((1usize << (7*width))|value).to_be_bytes();
        raw[8-width..].to_vec()
    }
    let width=(1..=8).find(|&w| at>=w+2 && full[at-w-2..at-w]==[0x63,0xa2] && vint(&full[at-w..at])==Some(config.len() as u64)).unwrap();
    let remaining=config.len()-23;
    let mut result=Vec::with_capacity(full.len());
    result.extend_from_slice(&full[..at-width]);
    result.extend_from_slice(&encode(23,width));
    result.extend_from_slice(&config[..22]); result.push(0);
    result.push(0xec);result.extend_from_slice(&encode(remaining-4,3));
    result.resize(result.len()+remaining-4,0);
    result.extend_from_slice(&full[at+config.len()..]);
    assert_eq!(result.len(),full.len());
    result
}
fn generated_offset_fixture() -> (tempfile::TempDir,std::path::PathBuf,Vec<u8>) {
    let dir=tempfile::Builder::new().prefix("hevc-inband-offset-").tempdir().unwrap();
    let full=dir.path().join("full.mkv");let inband=dir.path().join("inband.mkv");
    let status=Command::new(std::env::var_os("REDUX_TEST_FFMPEG").unwrap()).args([
        "-hide_banner","-nostdin","-v","error","-y", "-f","lavfi","-i","anullsrc=r=48000:cl=5.1:d=1.8",
        "-itsoffset","0.25","-f","lavfi","-i","testsrc2=size=320x180:rate=24:duration=1.5",
        "-map","0:a:0","-map","1:v:0","-c:v","libx265","-pix_fmt","yuv420p10le","-threads","1",
        "-x265-params","log-level=error:repeat-headers=1:keyint=24:min-keyint=24:frame-threads=1:pools=1:bframes=4",
        "-c:a","eac3","-b:a","384k","-map_metadata","-1","-write_crc32","0"]).arg(&full).status().unwrap();
    assert!(status.success());
    let source=std::fs::read(&full).unwrap(); let patched=inband_copy(&source);
    std::fs::write(&inband,&patched).unwrap();
    (dir,inband,patched)
}
#[test]
#[ignore="requires FFmpeg libx265 and EAC3 encoders"]
fn hevc_inband_generated_nonzero_packet_index() {
    let _scope=crate::BloodThread::enter().unwrap();
    let (_dir,inband,patched)=generated_offset_fixture();
    let meta=direct_with_fonts(&patched).unwrap().0;
    assert_eq!(meta.streams[1].codec,"hevc");
    let first=meta.index.packets.iter().find(|p|p.stream==1).unwrap();
    assert!(first.pts>0,"expected nonzero video start");
    let expected=ffprobe_packets(&inband);
    assert_eq!(meta.index.packets.len(),expected.len());
    for (n,(p,e)) in meta.index.packets.iter().zip(expected).enumerate() {
        assert_eq!((p.stream,p.pts,p.dts,p.size as i64),e,"generated packet {n}");
    }
    let mut broken=patched.clone();
    broken[first.offset..first.offset+4].copy_from_slice(&u32::MAX.to_be_bytes());
    assert!(parse(&broken).is_none(),"invalid NAL size must fail closed");
    let mut missing=patched.clone();
    missing[first.offset+4] = 0xc0;
    assert!(parse(&missing).is_none(),"invalid NAL header must fail closed");
}
#[test]
#[ignore="requires FFmpeg libx265 and EAC3 encoders"]
fn hevc_inband_generated_nonzero_offset_and_video_track() {
    let _scope=crate::BloodThread::enter().unwrap();
    let (_dir,inband,_patched)=generated_offset_fixture();
    verify_index(&inband,2);
}
