//! Headless player tests with generated MPEG-TS clips and authored MPLS items.
use super::drive;
use crate::{commands,disc,with_player};
use std::{fs,path::{Path,PathBuf},process::Command};

fn be16(b:&mut [u8],p:usize,v:u16){b[p..p+2].copy_from_slice(&v.to_be_bytes())}
fn be32(b:&mut [u8],p:usize,v:u32){b[p..p+4].copy_from_slice(&v.to_be_bytes())}

fn playlist(items:&[(&[u8;5],u32,u32)])->Vec<u8> {
    let size=57usize;let mark=30+items.len()*size;let mut b=vec![0;mark+6];
    b[..8].copy_from_slice(b"MPLS0200");be32(&mut b,8,20);be32(&mut b,12,mark as u32);
    be32(&mut b,20,(mark-24) as u32);be16(&mut b,26,items.len() as u16);
    for (i,(clip,start,end)) in items.iter().enumerate() {
        let p=30+i*size;be16(&mut b,p,(size-2) as u16);b[p+2..p+7].copy_from_slice(*clip);
        b[p+7..p+11].copy_from_slice(b"M2TS");be32(&mut b,p+14,*start);be32(&mut b,p+18,*end);
        let stn=p+34;be16(&mut b,stn,21);b[stn+4]=1;
        b[stn+16..stn+23].copy_from_slice(&[3,1,0x10,0x11,2,0x02,0x40]);
    }
    be32(&mut b,mark,2);b
}

fn authored(mismatch:bool)->PathBuf {
    let root=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.cache/blood-disc-step-bd")
        .join(format!("{}-{}",std::process::id(),if mismatch{"mismatch"}else{"player"}));
    let bdmv=root.join("BDMV");let stream=bdmv.join("STREAM");let lists=bdmv.join("PLAYLIST");
    fs::create_dir_all(&stream).unwrap();fs::create_dir_all(&lists).unwrap();fs::write(bdmv.join("index.bdmv"),b"synthetic").unwrap();
    let ff=std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG");
    let probe=std::env::var_os("REDUX_TEST_FFPROBE").expect("set REDUX_TEST_FFPROBE");
    let mut starts=Vec::new();
    for (number,color) in [(1,"red"),(2,"blue")] {
        let path=stream.join(format!("{number:05}.m2ts"));let pid=if mismatch && number==2 {"0:4114"}else{"0:4113"};
        let result=Command::new(&ff).args(["-nostdin","-y","-loglevel","error","-f","lavfi","-i"])
            .arg(format!("color=c={color}:size=160x112:rate=25:duration=2"))
            .args(["-c:v","mpeg2video","-g","5","-bf","0","-threads","1","-streamid",pid,"-mpegts_m2ts_mode","1"])
            .arg(&path).output().unwrap();assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
        let result=Command::new(&probe).args(["-v","error","-select_streams","v:0","-show_entries","stream=start_time","-of","default=noprint_wrappers=1:nokey=1"])
            .arg(&path).output().unwrap();assert!(result.status.success());
        let text=String::from_utf8(result.stdout).unwrap();let mut values=text.lines().map(|s|s.parse::<f64>().unwrap());
        let seconds=values.next().unwrap();assert!(values.all(|value|value==seconds));
        let ms=(seconds*1000.0).round() as u32;starts.push((ms+200)*45);
    }
    let a=(b"00001",starts[0],starts[0]+45_000);let b=(b"00002",starts[1],starts[1]+45_000);
    fs::write(lists.join("00001.mpls"),playlist(&[a,b])).unwrap();
    fs::write(lists.join("00002.mpls"),playlist(&[b])).unwrap();
    let titles=disc::bluray::discover(&root);assert_eq!(titles.len(),2);
    assert_eq!(titles[0].segments.len(),2);assert_eq!(titles[0].duration_ticks,90_000);
    assert!(titles[0].segments.iter().all(|s|s.tracks.len()==1 && s.tracks[0].pid==0x1011));
    root
}

fn red(p:&crate::engine::Player)->bool {p.presented.as_ref().is_some_and(|f|f.bgra[2]>200 && f.bgra[0]<60)}
fn blue(p:&crate::engine::Player)->bool {p.presented.as_ref().is_some_and(|f|f.bgra[0]>200 && f.bgra[2]<60)}

#[test]
#[ignore="requires REDUX_TEST_FFMPEG and REDUX_TEST_FFPROBE"]
fn bluray_player_steps_trimmed_segments_and_rejects_stale_title() {
    crate::initialize().unwrap();let root=authored(false);let name=crate::wide(root.to_str().unwrap());
    assert_eq!(unsafe{disc::mpc_open_disc(name.as_ptr(),0,0)},1);
    drive("BD trimmed first start",|p|red(p) && p.presented.as_ref().is_some_and(|f|f.timestamp==0));
    assert_eq!(commands::mpc_toggle_playback(),2);
    assert_eq!(commands::mpc_seek(960),1);
    drive("BD trimmed first end",|p|!p.queue.priming && red(p) && p.presented.as_ref().is_some_and(|f|f.timestamp==960));
    assert_eq!(commands::mpc_command(891),1);
    drive("BD frame forward",|p|p.key_seek.is_none() && !p.queue.priming && blue(p) && p.presented.as_ref().is_some_and(|f|f.timestamp==0));
    assert_eq!(with_player(|p|p.timeline().0),1000);
    assert_eq!(commands::mpc_command(892),1);
    drive("BD frame backward",|p|p.key_seek.is_none() && !p.queue.priming && red(p) && p.presented.as_ref().is_some_and(|f|f.timestamp==960));
    assert_eq!(commands::mpc_seek(800),1);
    drive("BD last first-clip key",|p|!p.queue.priming && red(p) && p.presented.as_ref().is_some_and(|f|f.timestamp==800));
    assert_eq!(commands::mpc_command(898),1);
    drive("BD key forward",|p|p.key_seek.is_none() && !p.queue.priming && blue(p) && p.presented.as_ref().is_some_and(|f|f.timestamp==0));
    assert_eq!(commands::mpc_command(897),1);
    drive("BD key backward",|p|p.key_seek.is_none() && !p.queue.priming && red(p) && p.presented.as_ref().is_some_and(|f|f.timestamp==800));
    assert_eq!(commands::mpc_seek(1960),1);
    drive("BD final trimmed frame",|p|!p.queue.priming && blue(p) && p.presented.as_ref().is_some_and(|f|f.timestamp==960));
    assert_eq!(commands::mpc_command(891),1);drive("BD exclusive title end",|p|p.key_seek.is_none());
    assert_eq!(with_player(|p|p.timeline().0),1960);
    assert_eq!(commands::mpc_seek(960),1);drive("BD stale boundary",|p|!p.queue.priming && red(p) && p.presented.as_ref().is_some_and(|f|f.timestamp==960));
    assert_eq!(commands::mpc_command(891),1);
    assert!(with_player(|p|disc::select_bluray_playlist(p,"00002.mpls")));
    drive("BD stale title change",|p|p.key_seek.is_none() && !p.queue.priming && blue(p));
    assert_eq!(disc::current_title(),Some(1));assert!(disc::locate_title(1000).is_none());
    assert_eq!(commands::mpc_command(891),1);
    let other=root.join("standalone.m2ts");fs::copy(root.join("BDMV/STREAM/00001.m2ts"),&other).unwrap();
    let path=crate::wide(other.to_str().unwrap());assert_eq!(unsafe{crate::playlist::mpc_open(path.as_ptr())},1);
    drive("BD stale media change",|p|p.key_seek.is_none() && !p.queue.priming && red(p));
    assert!(disc::current_title().is_none());
    crate::shutdown();
}

#[test]
#[ignore="requires REDUX_TEST_FFMPEG and REDUX_TEST_FFPROBE"]
fn bluray_player_rejects_changed_video_pid_across_segments() {
    crate::initialize().unwrap();let root=authored(true);let name=crate::wide(root.to_str().unwrap());
    assert_eq!(unsafe{disc::mpc_open_disc(name.as_ptr(),0,0)},1);drive("BD mismatch open",red);
    assert_eq!(commands::mpc_toggle_playback(),2);assert_eq!(commands::mpc_seek(960),1);
    drive("BD mismatch boundary",|p|!p.queue.priming && red(p) && p.presented.as_ref().is_some_and(|f|f.timestamp==960));
    assert_eq!(commands::mpc_command(891),1);drive("BD PID rejection",|p|p.key_seek.is_none());
    assert_eq!(with_player(|p|p.timeline().0),960);
    assert!(crate::ERROR.with_borrow(Clone::clone).contains("video stream identity"));crate::shutdown();
}
