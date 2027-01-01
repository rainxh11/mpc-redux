use super::*;
use crate::decode::{Cancel, Decoder, Frame};
use std::process::Command;

fn decoded(decoder: &mut Decoder) -> Vec<f32> {
    let mut out = Vec::new();
    while let Some(frame) = decoder.next_frame().expect("decode AAC") {
        let Frame::Audio { samples, .. } = frame else { panic!("unexpected non-audio output") };
        out.extend(samples);
        assert!(out.len() < 1_000_000);
    }
    out
}

fn assert_seek_audio(expected:&[f32],got:&[f32],target:usize) {
    assert!(!got.is_empty() && got.len()<=expected.len(),"seek {target} returned no audio");
    let base=(expected.len()-got.len())/2;
    let target_sample=target*48;
    assert!(base<=target_sample && target_sample-base<18000,"wrong seek origin");
    let offset=(target_sample-base+1024)*2;
    assert!(offset+2048<=got.len());
    let x=&got[offset..offset+2048];
    let y=&expected[base*2+offset..base*2+offset+2048];
    let dot:f64=x.iter().zip(y).map(|(a,b)|f64::from(*a)*f64::from(*b)).sum();
    let energy_x:f64=x.iter().map(|v|f64::from(*v)*f64::from(*v)).sum();
    let energy_y:f64=y.iter().map(|v|f64::from(*v)*f64::from(*v)).sum();
    // AAC perceptual-noise synthesis can differ after a decoder reset.
    assert!(energy_x>0.01 && dot/(energy_x*energy_y).sqrt()>0.68,"wrong audio after seek {target}");
}

#[test]
#[ignore = "requires FFmpeg AAC encoder and LATM muxer"]
fn latm_rare_config_fresh_seeks_keep_audio() {
    let _runtime = crate::BloodThread::enter().unwrap();
    let ffmpeg = std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rare-config.latm");
    let made = Command::new(&ffmpeg).args(["-v","error","-nostdin","-f","lavfi","-i",
        "anoisesrc=r=48000:seed=263:d=3.1","-ac","2","-threads","1","-c:a","aac",
        "-f","latm","-smc-interval","1000","-y"]).arg(&path).output().unwrap();
    assert!(made.status.success(),"{}",String::from_utf8_lossy(&made.stderr));
    let input = std::fs::read(&path).unwrap();
    let index = parse(&input).expect("LATM index");
    let fmt = format_from_index(&input, &index).expect("LATM parameters");
    assert_eq!((fmt.codec,fmt.sample_rate,fmt.channels,fmt.extradata.as_slice()),("aac_latm",48000,2,&[0x11,0x90][..]));
    assert_eq!(input[index.packets[0].offset+3] & 0x80, 0);
    assert!(index.packets.iter().skip(1).all(|p| input[p.offset+3] & 0x80 != 0),"fixture repeats StreamMuxConfig");
    let reference = Command::new(&ffmpeg).args(["-v","error","-nostdin","-i"]).arg(&path)
        .args(["-ar","48000","-ac","2","-c:a","pcm_f32le","-f","f32le","pipe:1"]).output().unwrap();
    assert!(reference.status.success(),"{}",String::from_utf8_lossy(&reference.stderr));
    let expected:Vec<f32> = reference.stdout.chunks_exact(4).map(|b|f32::from_le_bytes([b[0],b[1],b[2],b[3]])).collect();
    assert!(expected.len()>200_000);
    let cancel=Cancel::default();
    for target in [500usize,1500,2600] {
        let mut d=Decoder::open_media(path.to_str().unwrap(),&cancel,false).expect("open LATM");
        assert!(d.direct_reader(),"LATM used fallback");
        assert_eq!(d.splitter(),Some("loas"));
        // No packets have been decoded before this seek.
        d.seek(target as i64).expect("fresh LATM seek");
        let got=decoded(&mut d);
        assert_seek_audio(&expected, &got, target);
        d.seek(0).expect("rewind LATM");
        assert_eq!(decoded(&mut d),expected,"rewind changed decoded PCM");
    }
}

#[test]
#[ignore = "requires FFmpeg libmp3lame and AAC encoders"]
fn vbr_mp3_and_adts_duration_and_seeks_match_decode() {
    let _runtime=crate::BloodThread::enter().unwrap();
    let ffmpeg=std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG");
    let dir=tempfile::tempdir().unwrap();
    for (name,codec,muxer) in [("vbr.mp3","libmp3lame","mp3"),("adts.aac","aac","adts")] {
        let path=dir.path().join(name);
        let mut cmd=Command::new(&ffmpeg);
        cmd.args(["-v","error","-nostdin","-f","lavfi","-i","anoisesrc=r=48000:seed=263:d=3.1","-ac","2","-threads","1","-c:a",codec]);
        if codec=="libmp3lame" {cmd.args(["-q:a","3"]);}
        let made=cmd.args(["-f",muxer,"-y"]).arg(&path).output().unwrap();
        assert!(made.status.success(),"{}",String::from_utf8_lossy(&made.stderr));
        let data=std::fs::read(&path).unwrap();let index=parse(&data).unwrap();let fmt=format_from_index(&data,&index).unwrap();
        if codec=="libmp3lame" {assert_eq!((fmt.codec,fmt.frames,fmt.initial_padding),("mp3",148800,1105));}
        else {assert_eq!((fmt.codec,fmt.sample_rate,fmt.channels),("aac",48000,2));}
        let reference=Command::new(&ffmpeg).args(["-v","error","-nostdin","-i"]).arg(&path).args(["-ar","48000","-ac","2","-c:a","pcm_f32le","-f","f32le","pipe:1"]).output().unwrap();
        assert!(reference.status.success(),"{}",String::from_utf8_lossy(&reference.stderr));
        let expected:Vec<f32>=reference.stdout.chunks_exact(4).map(|b|f32::from_le_bytes([b[0],b[1],b[2],b[3]])).collect();
        assert_eq!(expected.len()/2,fmt.frames as usize);
        let cancel=Cancel::default();let mut d=Decoder::open_media(path.to_str().unwrap(),&cancel,false).unwrap();
        assert!(d.direct_reader(),"{name} fell back");assert_eq!(d.splitter(),Some(if codec=="aac" {"aac"} else {"mp3"}));
        assert_eq!(d.metadata().duration_ms,Some((fmt.frames*1000/fmt.sample_rate as u64) as i64));
        assert_eq!(decoded(&mut d),expected,"{name} full decode");
        for target in [500usize,1500,2600] {d.seek(target as i64).unwrap();assert_seek_audio(&expected,&decoded(&mut d),target);}
        d.seek(0).unwrap();assert_eq!(decoded(&mut d),expected,"{name} rewind");
        let mut fresh=Decoder::open_media(path.to_str().unwrap(),&cancel,false).unwrap();assert!(fresh.direct_reader());fresh.seek(1500).unwrap();assert_seek_audio(&expected,&decoded(&mut fresh),1500);
    }
}

#[test]
#[ignore = "requires FFmpeg libmp3lame encoder"]
fn gapless_mp3_fresh_seek_matches_warmed_preroll() {
    let _runtime=crate::BloodThread::enter().unwrap();
    let ffmpeg=std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG");
    let dir=tempfile::tempdir().unwrap();
    for (name,quality) in [("vbr.mp3",["-q:a","3"]),("cbr.mp3",["-b:a","128k"])] {
        let path=dir.path().join(name);
        let made=Command::new(&ffmpeg).args(["-v","error","-nostdin","-f","lavfi","-i",
            "anoisesrc=r=48000:seed=291:d=3.1","-ac","2","-threads","1","-c:a","libmp3lame"])
            .args(quality).args(["-f","mp3","-y"]).arg(&path).output().unwrap();
        assert!(made.status.success(),"{}",String::from_utf8_lossy(&made.stderr));
        let data=std::fs::read(&path).unwrap();let fmt=format(&data).unwrap();assert_eq!(fmt.initial_padding,1105);
        let reference=Command::new(&ffmpeg).args(["-v","error","-nostdin","-i"]).arg(&path)
            .args(["-ar","48000","-ac","2","-c:a","pcm_f32le","-f","f32le","pipe:1"]).output().unwrap();
        assert!(reference.status.success());
        let expected:Vec<f32>=reference.stdout.chunks_exact(4).map(|b|f32::from_le_bytes([b[0],b[1],b[2],b[3]])).collect();
        let cancel=Cancel::default();let mut warm=Decoder::open_media(path.to_str().unwrap(),&cancel,false).unwrap();
        assert!(warm.direct_reader());assert_eq!(warm.splitter(),Some("mp3"));assert_eq!(decoded(&mut warm),expected);
        for target in [0i64,100,250,251,500,1500,2600,3100,5000] {
            warm.seek(target).unwrap();let later=decoded(&mut warm);
            let mut fresh=Decoder::open_media(path.to_str().unwrap(),&cancel,false).unwrap();assert!(fresh.direct_reader());
            fresh.seek(target).unwrap();let first=decoded(&mut fresh);
            assert_eq!(first,later,"{name}: fresh/warm differ at {target} ms");
            if target<=100 {assert_eq!(first,expected,"{name}: priming leaked near start");}
            if target==5000 {assert!(first.len()<=4608,"{name}: priming leaked at EOF");}
        }
    }
}

#[test]
#[ignore = "requires FFmpeg AAC encoder"]
fn joined_adts_with_inband_id3_decodes_and_seeks() {
    let _runtime=crate::BloodThread::enter().unwrap();
    let ffmpeg=std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG");
    let dir=tempfile::tempdir().unwrap();
    let mut different_configs=Vec::new();
    for (rate,channels) in [(11025u32,1u32),(48000,2)] {
        let mut parts=Vec::new();
        for seed in [380,381] {
            let path=dir.path().join(format!("{rate}-{seed}.aac"));
            let source=format!("anoisesrc=r={rate}:seed={seed}:d=1.3");
            let made=Command::new(&ffmpeg).args(["-v","error","-nostdin","-f","lavfi","-i",&source,
                "-ac",&channels.to_string(),"-threads","1","-c:a","aac","-f","adts","-y"]).arg(&path).output().unwrap();
            assert!(made.status.success(),"{}",String::from_utf8_lossy(&made.stderr));
            parts.push(std::fs::read(path).unwrap());
        }
        different_configs.push(parts[0].clone());
        let mut joined=parts[0].clone();
        joined.extend_from_slice(b"ID3\x04\0\0\0\0\0\0");
        joined.extend_from_slice(&parts[1]);
        let path=dir.path().join(format!("joined-{rate}.aac"));
        std::fs::write(&path,&joined).unwrap();
        let index=parse(&joined).expect("joined ADTS index");
        let fmt=format_from_index(&joined,&index).unwrap();
        assert_eq!((fmt.codec,fmt.sample_rate,fmt.channels),("aac",rate,channels));
        let total=parse(&parts[0]).unwrap().packets.len()+parse(&parts[1]).unwrap().packets.len();
        assert_eq!(index.packets.len(),total);
        for (i,p) in index.packets.iter().enumerate() {
            assert_eq!(p.pts,((i as u64*1024*1_000_000+u64::from(rate)/2)/u64::from(rate)) as i64);
        }
        let reference=Command::new(&ffmpeg).args(["-v","error","-nostdin","-i"]).arg(&path)
            .args(["-ar","48000","-ac","2","-c:a","pcm_f32le","-f","f32le","pipe:1"]).output().unwrap();
        assert!(reference.status.success(),"{}",String::from_utf8_lossy(&reference.stderr));
        let expected:Vec<f32>=reference.stdout.chunks_exact(4).map(|b|f32::from_le_bytes(b.try_into().unwrap())).collect();
        let cancel=Cancel::default();let mut warm=Decoder::open_media(path.to_str().unwrap(),&cancel,false).unwrap();
        assert!(warm.direct_reader());assert!(decoded(&mut warm)==expected,"full PCM differs at {rate} Hz");
        for target in [500usize,1500,2200] {
            warm.seek(target as i64).unwrap();let a=decoded(&mut warm);
            let mut fresh=Decoder::open_media(path.to_str().unwrap(),&cancel,false).unwrap();
            fresh.seek(target as i64).unwrap();let b=decoded(&mut fresh);
            assert_seek_audio(&expected,&a,target);assert_seek_audio(&expected,&b,target);
        }
        let mut invalid=parts[0].clone();invalid.extend_from_slice(b"ID3\x04\0\0\x80\0\0\0");invalid.extend_from_slice(&parts[1]);
        assert!(parse(&invalid).is_none());
    }
    let mut changed=different_configs.remove(0);
    changed.extend_from_slice(b"ID3\x04\0\0\0\0\0\0");
    changed.extend_from_slice(&different_configs[0]);
    assert!(parse(&changed).is_none(),"changed ADTS configuration must fall back");
}
