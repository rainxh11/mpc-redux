use super::*;
use std::{fs, path::Path, process::Command};
use crate::splitters::Storage;

fn same_frame(a: &Frame, b: &Frame) -> bool {
    match (a,b) {
        (Frame::Audio{timestamp_ms:t, samples:x},Frame::Audio{timestamp_ms:u, samples:y}) =>
            t == u && x == y,
        (Frame::Video{timestamp_ms:t, width:w, height:h, bgra:x},Frame::Video{timestamp_ms:u,width:v,height:k,bgra:y}) =>
            (t,w,h,x)==(u,v,k,y),
        (Frame::Subtitle(x), Frame::Subtitle(y)) =>
            (x.stream_index,x.timestamp_ms,x.duration_ms,&x.data) == (y.stream_index,y.timestamp_ms,y.duration_ms,&y.data),
        _ => false,
    }
}

fn compare(a:&mut Decoder, b:&mut Decoder, name:&str) -> usize {
    compare_audio_edit(a, b, name, None)
}

// The encoder emits complete 1024-sample access units. A millisecond movie
// timescale cannot identify the precise end padding. Compare every sample
// (including that padding) against the unmodified libavformat decoder and
// check that neither route loses or adds an access unit after a leading edit.
fn compare_audio_edit(a:&mut Decoder, b:&mut Decoder, name:&str, frames:Option<usize>) -> usize {
    let mut remaining = frames.map(|frames| frames * 2);
    let mut n = 0;
    loop {
        match (a.next_frame().unwrap(), b.next_frame().unwrap()) {
            (None,None) => break,
            (Some(x),Some(y)) => {
                if let (Some(remaining), Frame::Audio { samples,.. }) = (&mut remaining, &x) {
                    assert!(!samples.is_empty() && samples.len() <= 2 * 1024, "{name}: unexpected AAC packet");
                    *remaining = remaining.checked_sub(samples.len()).expect("unexpected extra AAC samples");
                }
                if !same_frame(&x,&y) {
                    panic!("{name}: frame or timestamp differs at {n}: {} vs {}",details(Some(x)), details(Some(y)));
                }
                n += 1;
            }
            (a,b) => panic!("{name}: frame count differs at {n}: {} vs {}",details(a),details(b)),
        }
        fn details(f: Option<Frame>)->String {
                    match f {
                        Some(Frame::Audio {timestamp_ms,samples})=>format!("audio {timestamp_ms} ms len {} {:?}",samples.len(),&samples[..samples.len().min(6)]),
                        Some(Frame::Video{timestamp_ms,width,height,..})=>format!("video {timestamp_ms} ms {width}x{height}"),
                        Some(Frame::Subtitle(s))=>format!("subtitle {} ms",s.timestamp_ms),
                        None=>"EOF".to_string(),
                    }
                }
        assert!(n < 4096);
    }
    assert!(n > 0, "{name}: no decoded output");
    assert_eq!(remaining.unwrap_or(0),0,"{name}: source PCM was truncated");
    n
}

#[test]
fn pcm_index_and_rejected_prefix_preserve_all_samples() {
    let fixture = super::tests::wav_fixture();
    let name = fixture.to_str().unwrap();
    let data = fs::read(&fixture).unwrap();
    let mut reference = Decoder::open(name).unwrap();
    let mut indexed = Decoder::open(name).unwrap();
    assert!(indexed.install_index(name));
    assert_eq!(indexed.splitter(),Some("wav"));
    compare(&mut reference, &mut indexed, name);
    indexed.seek(0).unwrap();
    reference.seek(0).unwrap();
    compare(&mut reference, &mut indexed, name);
    let index = crate::demux_pcm::parse(&data).unwrap();
    let mut corrupt = data;
    // Fail on the last packet to exercise replay of earlier packets too.
    corrupt[index.packets.last().unwrap().offset] ^= 1;
    let storage = Storage::from_index(index, corrupt).unwrap();
    let mut fallback = Decoder::open(name).unwrap();
    assert!(!fallback.attach(storage));
    assert_eq!(fallback.splitter(),None);
    reference.seek(0).unwrap();
    compare(&mut reference,&mut fallback,name);
    fallback.seek(0).unwrap();
    reference.seek(0).unwrap();
    compare(&mut reference,&mut fallback,name);
    drop((reference,indexed,fallback));
    fs::remove_file(fixture).unwrap();
}

fn make(path: &Path, args: &str, mode:u8) {
    let mut cmd = Command::new(std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG"));
    cmd.args(["-hide_banner","-loglevel","error","-nostdin","-y","-filter_threads","1"]);
    if mode & 1 != 0 {
        cmd.args(["-f","lavfi","-i","testsrc2=size=160x112:rate=25:duration=1.2"]);
    }
    if mode & 2 != 0 {
        cmd.args(["-f","lavfi","-i","sine=frequency=440:sample_rate=48000:duration=1.2"]);
    }
    let output = cmd.args(args.split_whitespace()).args(["-threads","1"]).arg(path).output().unwrap();
    assert!(output.status.success(),"{path:?} {}",String::from_utf8_lossy(&output.stderr));
}

#[test]
#[ignore = "requires FFmpeg rawvideo and libx264 encoders"]
fn packed_frame_buffers_and_rotation_match_reference() {
    let _rt=crate::BloodThread::enter().unwrap();
    let root=tempfile::tempdir().unwrap();
    for (pixfmt,tolerance) in [("bgr24",0i16),("bgra",0),("yuyv422",3),("uyvy422",3)] {
        let path=root.path().join(format!("{pixfmt}.avi"));
        make(&path,&format!("-vframes 1 -c:v rawvideo -pix_fmt {pixfmt}"),1);
        let reference=Command::new(std::env::var_os("REDUX_TEST_FFMPEG").unwrap())
            .args(["-hide_banner","-loglevel","error","-nostdin","-i"]).arg(&path)
            .args(["-vframes","1","-filter_threads","1","-vf","scale=flags=bilinear+accurate_rnd+full_chroma_int",
                "-pix_fmt","bgra","-f","rawvideo","-threads","1","pipe:1"]).output().unwrap();
        assert!(reference.status.success(),"{}",String::from_utf8_lossy(&reference.stderr));
        let mut decoder=Decoder::open_media(path.to_str().unwrap(),&Cancel::default(),false).unwrap();
        let Some(Frame::Video{width,height,bgra,..})=decoder.next_frame().unwrap() else {panic!("missing {pixfmt} frame")};
        assert_eq!(unsafe{redux_decode_info(decoder.handle,25)},1,"{pixfmt} did not route through Blood");
        assert_eq!((width,height),(160,112));
        assert_eq!(bgra.len(),reference.stdout.len());
        let delta=bgra.iter().zip(&reference.stdout).map(|(&a,&b)|(i16::from(a)-i16::from(b)).abs()).max().unwrap();
        assert!(delta<=tolerance,"{pixfmt} largest pixel error {delta}");
    }
    let normal=root.path().join("normal.mp4");
    make(&normal,"-c:v libx264 -g 10 -bf 0",1);
    for (angle,expected) in [("90",270u32),("180",180),("270",90)] {
        let rotated=root.path().join(format!("rotated-{angle}.mp4"));
        let status=Command::new(std::env::var_os("REDUX_TEST_FFMPEG").unwrap())
            .args(["-hide_banner","-loglevel","error","-nostdin","-display_rotation",angle,"-i"])
            .arg(&normal).args(["-c","copy"]).arg(&rotated).status().unwrap();
        assert!(status.success());
        let path=rotated.to_str().unwrap();
        let reference=Decoder::open_options(path,&Cancel::default(),false).unwrap();
        let indexed=Decoder::open_media(path,&Cancel::default(),false).unwrap();
        assert_eq!(reference.rotation(0),expected);
        assert_eq!(indexed.rotation(0),reference.rotation(0));
        assert!(indexed.direct_reader(),"rotated MP4 used fallback");
    }
}

#[test]
#[ignore = "requires FFmpeg with MPEG-2 and FFV1"]
fn field_order_and_bob_timestamps() {
    let root=std::env::temp_dir();
    let file=root.join(format!("redux-fields-{}.mkv",std::process::id()));
    for top in [true,false] {
        let options=if top {
            "-vf fps=50,tinterlace=interleave_top -c:v mpeg2video -flags +ilme+ildct -top 1"
        } else {
            "-vf fps=50,tinterlace=interleave_bottom -c:v mpeg2video -flags +ilme+ildct -top 0"
        };
        make(&file,options,1);
        let mut original=Decoder::open_options(file.to_str().unwrap(),&Cancel::default(),false).unwrap();
        let mut bob=Decoder::open_options(file.to_str().unwrap(),&Cancel::default(),false).unwrap();
        let mut adaptive=Decoder::open_options(file.to_str().unwrap(),&Cancel::default(),false).unwrap();
        bob.deinterlace=2;
        adaptive.deinterlace=1;
        let mut count=0;
        while let Some(Frame::Video{timestamp_ms,width,height,bgra})=original.next_frame().unwrap() {
            assert!(!original.hardware_active());
            let Some(Frame::Video{timestamp_ms:at,bgra:filtered,..})=adaptive.next_frame().unwrap() else {panic!("no adaptive frame")};
            assert_eq!(at,timestamp_ms);
            let mut expected=bgra.clone();
            crate::video::deinterlace(&mut expected,width,height,top,0).unwrap();
            assert!(expected==filtered);
            for field in 0..2 {
                let Some(Frame::Video{timestamp_ms:at,bgra:filtered,..})=bob.next_frame().unwrap() else {panic!("no field")};
                assert_eq!(at,timestamp_ms+field*20);
                let mut expected=bgra.clone();
                crate::video::deinterlace(&mut expected,width,height,top,3+field as i32).unwrap();
                assert!(expected==filtered);
            }
            count+=1;
        }
        assert_eq!(count,30);
        assert!(adaptive.next_frame().unwrap().is_none() && bob.next_frame().unwrap().is_none());
        bob.seek(0).unwrap();
        let first=bob.next_frame().unwrap().unwrap();
        bob.seek(0).unwrap();
        assert!(same_frame(&first,&bob.next_frame().unwrap().unwrap()));
    }
    make(&file,"-c:v ffv1",1);
    let mut a=Decoder::open(file.to_str().unwrap()).unwrap();
    let mut b=Decoder::open(file.to_str().unwrap()).unwrap();
    b.deinterlace=2;
    assert_eq!(compare(&mut a,&mut b,"progressive"),30);
    drop((a,b));
    fs::remove_file(file).unwrap();
}

#[test]
#[ignore = "requires REDUX_TEST_FFMPEG with AAC encoder"]
fn aac_partial_frame_edits_keep_first_timestamp_and_exact_sample_count() {
    let source = crate::fixtures::Media::new("precut.m4a", &[
        "-f","lavfi","-i","sine=frequency=470:sample_rate=48000:duration=2","-c:a","aac"
    ]);
    let cut = crate::fixtures::Media::new("cut.m4a", &[
        "-ss","0.125","-i",source.0.to_str().unwrap(),"-c","copy"
    ]);
    let name = cut.0.to_str().unwrap();
    let index = crate::demux_mp4::direct_timed(&fs::read(&cut.0).unwrap()).unwrap();
    let skipped = index.index.packets[0].skip;
    assert_eq!(skipped % 1024, 880, "125 ms cut is deliberately not AAC-aligned");
    let mut direct = Decoder::open_media(name, &Cancel::default(), false).unwrap();
    assert!(direct.direct_reader());
    assert_eq!(direct.metadata.duration_ms, Some(1875));
    let first = direct.next_frame().unwrap().unwrap();
    assert!(matches!(first,Frame::Audio{timestamp_ms:0,ref samples} if samples.len()==144*2));
    let mut reference = Decoder::open(name).unwrap();
    let mut full = Decoder::open_media(name, &Cancel::default(), false).unwrap();
    // The 2 s source has 96,000 input samples and is cut at sample 6,000.
    let encoded = 96_000usize.next_multiple_of(1024);
    compare_audio_edit(&mut reference, &mut full, name, Some(encoded - 6_000));
    full.seek(0).unwrap();
    let restarted = full.next_frame().unwrap().unwrap();
    assert!(same_frame(&first, &restarted), "partial-skip AAC restart changed timing or samples");
}

#[test]
#[ignore = "requires full FFmpeg encoder build"]
fn blood_packet_decode_matches_libavformat() {
    let dir = std::env::temp_dir().join(format!("redux-splitters-{}",std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let mut rejected = Vec::new();
    for (file,mode,args,format) in [
        ("video.mp4",1,"-c:v libx264 -g 10 -bf 2","mp4"),
        ("mixed.mp4",3,"-c:v libx264 -g 10 -bf 2 -c:a aac","mp4"),
        ("frag.mp4",3,"-c:v libx264 -g 10 -bf 2 -c:a aac -movflags frag_keyframe+empty_moov+default_base_moof","fmp4"),
        ("ffv1.mkv",3,"-c:v ffv1 -c:a pcm_s16le","matroska"),
        ("transport.ts",1,"-c:v mpeg2video -g 12 -bf 0","mpegts"),
        ("mjpeg.avi",3,"-c:v mjpeg -c:a pcm_s16le","avi"),
        ("vp8.ivf",1,"-c:v libvpx -deadline realtime -g 10","ivf"),
        ("voice.opus",2,"-c:a libopus","ogg"),
        ("vorbis.ogg",2,"-c:a libvorbis","ogg"),
        ("gapless.mp3",2,"-c:a libmp3lame","mp3"),
        ("raw.aac",2,"-c:a aac","aac"),
        ("lossless.flac",2,"-c:a flac","flac"),
        ("lossless.wv",2,"-c:a wavpack","wv"),
        ("lossless.tta",2,"-c:a tta","tta"),
        ("pcm.wav",2,"-c:a pcm_s16le","wav"),
        ("pcm.aiff",2,"-c:a pcm_s16be","aiff"),
        ("audio.ac3",2,"-c:a ac3","ac3"),
        ("audio.eac3",2,"-c:a eac3","eac3"),
        ("audio.wma",2,"-c:a wmav2","asf"),
        ("mixed.flv",3,"-c:v libx264 -g 12 -bf 2 -c:a aac","flv"),
    ] {
        let path = dir.join(file);
        make(&path, args, mode);
        let name = path.to_str().unwrap();
        let mut reference = Decoder::open(name).unwrap();
        let mut indexed = Decoder::open(name).unwrap();
        if !indexed.install_index(name) {
            rejected.push(file);
            continue;
        }
        assert_eq!(indexed.splitter(), Some(format),"{file}");
        let edit = (format == "mp4" && mode & 2 != 0)
            .then_some((48_000usize * 12 / 10).next_multiple_of(1024));
        let n = compare_audio_edit(&mut reference,&mut indexed,file,edit);
        eprintln!("{file}: {n} decoded frames match");
        {
            let mut direct=Decoder::direct(name,&Cancel::default(),true)
                .unwrap_or_else(||panic!("{file}: no direct reader")).unwrap_or_else(|e|panic!("{file}: {e}"));
            assert_eq!(direct.splitter(),Some(format));
            assert_eq!(unsafe { redux_decode_format_name(direct.handle) },0);
            if matches!(format,"wav"|"aiff") {
                assert_eq!(unsafe {redux_decode_info(direct.handle,23)},1,"{file}: did not use native PCM");
                direct.select_track(TrackKind::Audio,None).unwrap();
                assert_eq!(unsafe {redux_decode_info(direct.handle,23)},0);
                direct.select_track(TrackKind::Audio,Some(0)).unwrap();
                assert_eq!(unsafe {redux_decode_info(direct.handle,23)},1);
            }
            let mut oracle=Decoder::open(name).unwrap();
            assert_eq!(direct.programs().0,oracle.programs().0,"{file} program map");
            assert_eq!(compare_audio_edit(&mut oracle,&mut direct,file,edit),n);
            eprintln!("{file}: direct Blood read {n} frames, {:?} vs {:?} ms",direct.metadata.duration_ms,oracle.metadata.duration_ms);
            direct.seek(0).unwrap();
            let mut fresh=Decoder::direct(name,&Cancel::default(),true).unwrap().unwrap();
            assert_eq!(compare(&mut fresh,&mut direct,file),n);
        }
        if mode & 1 != 0 {
            indexed.seek(600).unwrap();
            let mut found = false;
            while let Some(frame) = indexed.next_frame().unwrap() {
                if let Frame::Video { timestamp_ms, .. } = frame {
                    if timestamp_ms >= 600 {
                        assert!((600..=650).contains(&timestamp_ms),"{file}: restart at {timestamp_ms}");
                        found = true;
                        break;
                    }
                }
            }
            assert!(found,"{file}: no video after seek");
        }
        drop((reference,indexed));
        fs::remove_file(path).unwrap();
    }
    assert!(rejected.is_empty(),"unexpected fallback for {rejected:?}");
    fs::remove_dir(dir).unwrap();
}

#[test]
#[ignore = "requires an MPEG program stream encoder"]
fn cdxa_strided_avio_reads_and_seeks_past_4096_sectors() {
    use std::io::Write;
    let media = crate::fixtures::Media::new("sectors.mpg",&[
        "-f","lavfi","-i","testsrc2=size=640x480:rate=25:duration=5",
        "-c:v","mpeg2video","-g","12","-b:v","18M","-minrate","18M",
        "-maxrate","18M","-bufsize","6M","-muxrate","22000000","-f","vob"
    ]);
    let path=media.0.with_extension("bin");
    let source=fs::read(&media.0).unwrap();
    assert!(source.len()>4096*2324);
    let mut out=std::io::BufWriter::new(fs::File::create_new(&path).unwrap());
    for bytes in source.chunks(2324) {
        let mut sector=[0u8;2352];
        sector[1..11].fill(255); sector[15]=2; sector[18]=0x20; sector[22]=0x20;
        sector[24..24+bytes.len()].copy_from_slice(bytes);
        out.write_all(&sector).unwrap();
    }
    out.flush().unwrap();
    drop(out);
    let name=path.to_str().unwrap();
    let layout=crate::cdxa::layout(name,||false).unwrap();
    assert!(layout.sectors>4096);
    let cancel=Cancel::default();
    let mut a=Decoder::open(media.0.to_str().unwrap()).unwrap();
    let mut b=Decoder::open_xa(name,&layout,&cancel,false).unwrap();
    assert_eq!(compare(&mut a,&mut b,"sector payload"),125);
    for ms in [4100,600,0] {
        a.seek(ms).unwrap();
        b.seek(ms).unwrap();
        compare(&mut a,&mut b,"sector seek");
    }
    drop(b);
    fs::remove_file(path).unwrap();
}
#[path = "decode_seek_policy_tests.rs"]
mod seek_policy_tests;
