//! Main/Main10 raw Annex-B decode and seek checks using synthetic streams.
use crate::{decode::{Cancel, Decoder, Frame}, BloodThread};
use std::{fs, process::Command};

fn pictures(d:&mut Decoder)->Vec<(i64,Vec<u8>)> {
    let mut out=Vec::new();
    while let Some(frame)=d.next_frame().unwrap() {
        let Frame::Video{timestamp_ms,width:_,height:_,bgra}=frame else {panic!("unexpected frame type")};
        assert!(!d.video_timestamp_known(),"raw Annex-B packet timestamp should remain unknown");
        out.push((timestamp_ms,bgra));
    }
    out
}
#[test]
#[ignore="requires pinned FFmpeg, ffprobe and libx265"]
fn main_and_main10_raw_repeat_headers_reorder_and_seek() {
    let _runtime=BloodThread::enter().unwrap();
    for (name,pix,dim,rate,w,h,n,den,num) in [
        ("raw-main.hevc","yuv420p","96x64","25",96usize,64usize,25usize,1i64,25i64),
        ("raw-main10.hevc","yuv420p10le","96x64","25",96,64,25,1,25),
        ("raw-main10-fraction.hevc","yuv420p10le","98x66","30000/1001",98,66,30,1001,30000),
    ] {
        let source=format!("testsrc2=size={dim}:rate={rate}:duration=1");
        let filter=format!("format={pix}");
        let media=crate::fixtures::Media::new(name,&["-f","lavfi","-i",&source,"-vf",&filter,
            "-c:v","libx265","-preset","ultrafast","-x265-params",
            "pools=1:frame-threads=1:log-level=error:keyint=10:min-keyint=10:scenecut=0:bframes=2:repeat-headers=1:open-gop=0","-f","hevc"]);
        let data=fs::read(&media.0).unwrap();let direct=crate::demux_rawvideo::direct(&data).expect("HEVC direct metadata");
        assert_eq!((direct.streams[0].width,direct.streams[0].height),(w as u32,h as u32));
        assert_eq!(direct.streams[0].frame_rate,(num as u32,den as u32));assert_eq!(direct.index.packets.len(),n);
        assert!(direct.index.packets.iter().all(|p|p.pts==crate::splitter_api::UNKNOWN&&p.dts==crate::splitter_api::UNKNOWN));
        assert!(direct.index.packets.iter().filter(|p|p.key).count()>=3);
        let raw=Command::new(std::env::var_os("REDUX_TEST_FFMPEG").expect("REDUX_TEST_FFMPEG"))
            .args(["-nostdin","-hide_banner","-loglevel","error","-threads","1","-i"]).arg(&media.0)
            .args(["-map","0:v:0","-fps_mode","passthrough","-sws_flags","bilinear","-pix_fmt","bgra","-f","rawvideo","-threads","1","pipe:1"]).output().unwrap();
        assert!(raw.status.success(),"{}",String::from_utf8_lossy(&raw.stderr));
        let mut decoder=Decoder::open_media(media.0.to_str().unwrap(),&Cancel::default(),false).unwrap();
        assert!(decoder.direct_reader(),"{name} fell back to FFmpeg demux");assert_eq!(decoder.splitter(),Some("hevc"));
        let baseline=pictures(&mut decoder);assert_eq!(baseline.len(),n);assert_eq!(raw.stdout.len(),n*w*h*4);
        for (i,((time,pixels),expected)) in baseline.iter().zip(raw.stdout.chunks_exact(w*h*4)).enumerate() {
            assert_eq!(*time,((i as i64)*1000*den+num/2)/num,"{name} frame {i}");assert_eq!(pixels,expected,"{name} frame {i}");
        }
        // Unknown packet times require safe rewind and decoder preroll.
        for target in [0,410,800] {decoder.seek(target).unwrap();assert!(decoder.direct_reader());assert_eq!(pictures(&mut decoder),baseline,"{name} seek {target}");}
    }
}
