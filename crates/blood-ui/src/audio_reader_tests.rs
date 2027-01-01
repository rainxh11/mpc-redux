use super::*;
use std::{fs,io::{Seek,SeekFrom,Write},path::Path};

fn audio(decoder:&mut Decoder)->Vec<f32> {
    let mut pcm=Vec::new();
    while let Some(frame)=decoder.next_frame().unwrap() {
        if let Frame::Audio {samples,..}=frame {pcm.extend(samples);}
        assert!(pcm.len()<=2_000_000);
    }
    pcm
}

#[test]
#[ignore="requires FFmpeg encoders"]
fn native_m2ts_lpcm_preserves_channel_order_and_pcm() {
    let _rt=crate::BloodThread::enter().unwrap();
    for (layout,channels,rate,format) in [
        ("mono",1,48000,"s16"), ("stereo",2,48000,"s16"), ("3.0",3,96000,"s32"),
        ("5.1(side)",6,48000,"s32"), ("7.1",8,192000,"s16")
    ] {
        let signal=(0..channels).map(|ch|format!("{}*cos({}*2*PI*t)/64", ch+1, 177+31*ch))
            .collect::<Vec<_>>().join("|");
        let input=format!("aevalsrc={signal}:s={rate}:d=0.24:c={layout}");
        let media=crate::fixtures::Media::new("native-lpcm.m2ts", &[
            "-f","lavfi","-i",&input,"-c:a","pcm_bluray","-sample_fmt",format,
            "-mpegts_m2ts_mode","1",
        ]);
        let path=media.0.to_str().unwrap();
        let mut baseline=Decoder::open_options(path,&Cancel::default(),false).unwrap();
        let mut decoder=Decoder::open_media(path,&Cancel::default(),false).unwrap();
        assert!(decoder.direct_reader(),"{layout} {rate} {format}");
        assert_eq!(decoder.native_audio(),Some("Blood Blu-ray LPCM"));
        let reference=audio(&mut baseline);
        assert!(!reference.is_empty());
        let decoded=audio(&mut decoder);
        assert_eq!(decoded.len(),reference.len(),"{layout}");
        assert!(decoded==reference,"{layout} differs at {:?}",
            decoded.iter().zip(&reference).position(|(x,y)|x!=y));
        decoder.seek(0).unwrap();
        assert!(audio(&mut decoder)==reference,"{layout} changed on rewind");
    }
}

#[test]
#[ignore="requires FFmpeg encoders"]
fn native_audio_decode_matches_reference_and_restarts() {
    for (codec,extension,route) in [
        ("pcm_u8","wav","Blood PCM"), ("pcm_f32le","wav","Blood PCM"),
        ("pcm_s24le","wav","Blood PCM"),("pcm_f64le","wav","Blood PCM"),
        ("pcm_s32be","aiff","Blood PCM"),("pcm_alaw","wav","Blood PCM"),
        ("pcm_mulaw","wav","Blood PCM"),("adpcm_ima_wav","wav","Blood ADPCM"),
        ("adpcm_ima_qt","aiff","Blood IMA4"),
        ("adpcm_ms","wav","Blood ADPCM"), ("flac","flac","Blood FLAC"),("tta","tta","Blood TTA"),
    ] {
        let media=crate::fixtures::Media::new(&format!("native-{codec}.{extension}"),&[
            "-f","lavfi","-i","aevalsrc=sin(440*2*PI*t)|cos(880*2*PI*t):s=48000:d=1.1",
            "-c:a",codec,
        ]);
        let path=media.0.to_str().unwrap();
        let mut baseline=Decoder::open(path).unwrap();
        let mut direct=Decoder::open_media(path,&Cancel::default(),false).unwrap();
        assert!(direct.direct_reader(),"{codec} did not use the direct reader");
        assert_eq!(direct.native_audio(),Some(route),"{codec}");
        let mut expected=audio(&mut baseline);
        if matches!(codec,"adpcm_ima_wav"|"adpcm_ms") {
            // libavcodec decodes whole ADPCM blocks. WAVE's fact count specifies
            // exactly how many of those decoded samples belong to the recording.
            let wav=fs::read(path).unwrap();
            let fact=wav.windows(8).position(|w|w==b"fact\x04\0\0\0").unwrap()+8;
            let frames=u32::from_le_bytes(wav[fact..fact+4].try_into().unwrap()) as usize;
            assert_eq!(frames,52_800);
            assert!(expected.len() >= 2*frames);
            expected.truncate(2*frames);
        }
        let output=audio(&mut direct);
        assert!(!expected.is_empty());
        assert_eq!(output.len(),expected.len(),"{codec}");
        assert!(output==expected,"{codec} differs at {:?}",output.iter().zip(&expected).position(|(x,y)|x!=y));
        direct.select_track(TrackKind::Audio,None).unwrap();
        assert_eq!(direct.native_audio(),None);
        direct.select_track(TrackKind::Audio,Some(0)).unwrap();
        assert_eq!(direct.native_audio(),Some(route));
        direct.seek(0).unwrap();
        assert!(audio(&mut direct)==expected,"{codec} changed on restart");
        if matches!(codec,"adpcm_ima_wav"|"adpcm_ms") {
            drop((direct,baseline));
            trim_adpcm(&media.0,&expected);
        }
    }
}

#[test]
#[ignore="requires FFmpeg encoders"]
fn flac_seeks_start_on_exact_samples_in_both_directions() {
    let media=crate::fixtures::Media::new("sample-accurate.flac",&[
        "-f","lavfi","-i","aevalsrc=sin(557*2*PI*t)|cos(941*2*PI*t):s=48000:d=1.1",
        "-c:a","flac",
    ]);
    let path=media.0.to_str().unwrap();
    let expected=audio(&mut Decoder::open(path).unwrap());
    assert_eq!(expected.len(),1100*96);
    let mut reader=Decoder::open_media(path,&Cancel::default(),false).unwrap();
    assert_eq!(reader.native_audio(),Some("Blood FLAC"));
    for ms in [95,96,97,1008,17,1099,1100,0,867,1] {
        reader.seek(ms).unwrap();
        let Some(Frame::Audio {timestamp_ms, mut samples}) = reader.next_frame().unwrap() else {
            assert_eq!(ms,1100);
            continue;
        };
        assert_ne!(ms,1100);
        assert_eq!(timestamp_ms,ms);
        samples.extend(audio(&mut reader));
        let tail=&expected[ms as usize*96..];
        assert_eq!(samples.len(),tail.len(),"sample count at {ms} ms");
        assert!(samples==tail,"samples differ after seek to {ms} ms");
    }
}

#[test]
#[ignore="requires FFmpeg encoders"]
fn flac_with_large_id3_prefix_and_legacy_footer_stays_native() {
    let media=crate::fixtures::Media::new("large-tags.flac",&[
        "-f","lavfi","-i","aevalsrc=sin(499*2*PI*t)|cos(863*2*PI*t):s=44100:d=0.41",
        "-c:a","flac"
    ]);
    let path=media.0.to_str().unwrap();
    let expected=audio(&mut Decoder::open(path).unwrap());
    let mut tagged=b"ID3\x04\0\0\0\x01\0\0".to_vec(); // 16 KiB of padding
    tagged.resize(10+16384,0);
    tagged.extend(fs::read(path).unwrap());
    tagged.extend_from_slice(b"TAG");
    tagged.resize(tagged.len()+125,0);
    fs::write(path,tagged).unwrap();
    let mut direct=Decoder::open_media(path,&Cancel::default(),false).unwrap();
    assert!(direct.direct_reader());
    assert_eq!(direct.native_audio(),Some("Blood FLAC"));
    assert!(audio(&mut direct)==expected);
    direct.seek(0).unwrap();
    assert!(audio(&mut direct)==expected);
}

// FFmpeg can decode these IMA widths, but its WAV encoder writes 4-bit blocks.
// Generate real RIFF headers and channel-interleaved groups, including extreme
// predictor states and a fact count which cuts the last block short.
fn variable_ima(bits: u16, channels: u16, groups: u16) -> (Vec<u8>, usize) {
    let (bytes, samples) = match bits {
        2 => (4, 16),
        3 => (12, 32),
        5 => (20, 32),
        _ => unreachable!(),
    };
    let align = (4 + bytes * groups) * channels;
    let spb = 1 + groups * samples;
    let data_len = u32::from(align) * 20;
    let frames = u32::from(spb) * 20 - 7;
    let mut wav = b"RIFF".to_vec();
    wav.extend((52 + data_len).to_le_bytes());
    wav.extend(b"WAVEfmt \x14\0\0\0\x11\0");
    wav.extend(channels.to_le_bytes());
    wav.extend(48_000u32.to_le_bytes());
    wav.extend((48_000 * u32::from(align) / u32::from(spb)).to_le_bytes());
    for field in [align, bits, 2, spb] { wav.extend(field.to_le_bytes()); }
    wav.extend(b"fact\x04\0\0\0");
    wav.extend(frames.to_le_bytes());
    wav.extend(b"data");
    wav.extend(data_len.to_le_bytes());
    let mut seed = 0x941d_ca03u32;
    for n in 0..20usize {
        for channel in 0..usize::from(channels) {
            let i = n + channel;
            wav.extend([i16::MIN, -200, 0, i16::MAX][i % 4].to_le_bytes());
            wav.extend([[0, 1, 44, 87, 88][i % 5], 0]);
        }
        for _ in 0..align - 4 * channels {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            wav.push((seed >> 24) as u8);
        }
    }
    (wav, frames as usize)
}

#[test]
fn variable_width_ima_matches_reference_through_fact_and_restart() {
    for bits in [2, 3, 5] {
        for channels in [1, 2] {
            for groups in [1, 2, 3, 5] {
                let label = format!("ima{bits}-{channels}-{groups}.wav");
                let media = crate::fixtures::Media::path(&label);
                let (bytes, frames) = variable_ima(bits, channels, groups);
                fs::write(&media.0, &bytes).unwrap();
                let path = media.0.to_str().unwrap();
                let mut reference = Decoder::open(path).unwrap();
                let mut direct = Decoder::open_media(path, &Cancel::default(), false).unwrap();
                assert!(direct.direct_reader(), "{label}");
                assert_eq!(direct.native_audio(), Some("Blood ADPCM"), "{label}");
                let expected = audio(&mut reference);
                assert!(expected.len() >= frames * 2, "{label}");
                let expected = &expected[..frames * 2];
                assert!(audio(&mut direct) == expected, "{label} differs");
                direct.seek(0).unwrap();
                assert!(audio(&mut direct) == expected, "{label} differs on restart");
                let mut malformed = bytes;
                malformed[34] = 4;
                assert!(crate::demux_adpcm::direct(&malformed).is_none(), "{label}");
            }
        }
    }
}

fn trim_adpcm(path:&Path,expected:&[f32]) {
    // A WAVE fact count excludes encoder padding even when the last block
    // cannot be split. Keep all but 11 stereo frames and verify both channels.
    let mut bytes = fs::read(path).unwrap();
    let fact=bytes.windows(8).position(|w|w==b"fact\x04\0\0\0").unwrap()+8;
    let frames=expected.len()/2-11;
    bytes[fact..fact+4].copy_from_slice(&(frames as u32).to_le_bytes());
    fs::write(path,bytes).unwrap();
    let mut d=Decoder::open_media(path.to_str().unwrap(),&Cancel::default(),false).unwrap();
    assert_eq!(d.native_audio(),Some("Blood ADPCM"));
    assert!(audio(&mut d)==expected[..frames*2]);
    for ms in [1, 17, 111, 0, (frames/48) as i64, (frames/48+5) as i64, 3] {
        d.seek(ms).unwrap();
        let begin=(ms as usize * 48).min(frames);
        let actual=audio(&mut d);
        assert_eq!(actual.len(), (frames-begin)*2, "ADPCM after seek to {ms} ms");
        assert!(actual==expected[begin*2..frames*2], "ADPCM seek samples differ at {ms} ms");
    }
}

#[test]
fn sparse_rf64_seek_reaches_samples_above_four_gib() {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::{IO::DeviceIoControl,Ioctl::FSCTL_SET_SPARSE};
    let dir=crate::profile_dir();
    fs::create_dir_all(&dir).unwrap();
    let path=dir.join(format!("sparse-{}.wav",std::process::id()));
    let mut f=fs::File::create_new(&path).unwrap();
    let mut returned=0;
    let marked=unsafe{DeviceIoControl(f.as_raw_handle(),FSCTL_SET_SPARSE,
        std::ptr::null(),0,std::ptr::null_mut(),0,&mut returned,std::ptr::null_mut())};
    assert_ne!(marked,0,"sparse support required: {}",std::io::Error::last_os_error());
    let size=5_u64*1024*1024*1024;
    let mut header=b"RF64\xff\xff\xff\xffWAVEds64\x1c\0\0\0".to_vec();
    for n in [size+72,size,size/4] { header.extend(n.to_le_bytes()) }
    header.extend(b"\0\0\0\0fmt \x10\0\0\0\x01\0\x02\0");
    header.extend(48_000u32.to_le_bytes());
    header.extend(192_000u32.to_le_bytes());
    header.extend(b"\x04\0\x10\0data\xff\xff\xff\xff");
    assert_eq!(header.len(),80);
    f.write_all(&header).unwrap();
    f.seek(SeekFrom::Start(size+80-4)).unwrap();
    f.write_all(&[0,64,0,192]).unwrap();
    drop(f);
    let mut d=Decoder::open_media(path.to_str().unwrap(),&Cancel::default(),false).unwrap();
    assert!(d.direct_reader());
    assert_eq!(d.native_audio(),Some("Blood PCM"));
    assert!(fs::OpenOptions::new().write(true).open(&path).is_err());
    let duration=d.metadata.duration_ms.unwrap();
    assert_eq!(duration,size as i64/192);
    d.seek(duration-200).unwrap();
    let samples=audio(&mut d);
    assert!(samples.ends_with(&[0.5,-0.5]));
    drop(d);
    fs::remove_file(&path).unwrap();
}

#[test]
fn indexed_bluray_lpcm_route_rejects_bad_headers_and_channel_masks() {
    unsafe extern "C" { fn redux_decode_open_indexed(params:u64,cancel:u64,hardware:i32)->u64; }
    let _rt=crate::BloodThread::enter().unwrap();
    let original=[0u8,12,0x91,0x40,0,1,0,2,0,3,0,5,0,6,0,4];
    for (case,mask,corrupt,skip,expected) in [
        ("native 5.1",1551i64,false,0i64,true),
        ("non-native channel mask",63,false,0,false),
        ("short payload header",1551,true,0,false),
        ("unsupported leading skip",1551,false,1,false),
    ] {
        let mut packet=original;
        if corrupt {packet[1]=13;}
        let name=b"pcm_bluray\0";
        let mut stream=[0i64;25];stream[0]=2;stream[1]=name.as_ptr() as i64;
        stream[10]=48000;stream[11]=6;stream[12]=mask;stream[13]=16;stream[18]=1;stream[19]=48000;
        let rows=[[0,packet.as_ptr() as i64,packet.len() as i64,0,0,21,1,skip,0,0]];
        let params=[stream.as_ptr() as i64,1,rows.as_ptr() as i64,1,0,21,0];
        let cancel=Cancel::default();
        let handle=unsafe{redux_decode_open_indexed(params.as_ptr() as u64,cancel.0.raw,0)};
        if handle==0 {assert!(!expected,"{case} unexpectedly rejected");continue}
        let mut decoder=Decoder::from_handle(handle,cancel).unwrap();
        assert_eq!(decoder.native_audio()==Some("Blood Blu-ray LPCM"),expected,"{case}");
        if expected {assert!(!audio(&mut decoder).is_empty(),"{case}");}
    }
}

#[test]
#[ignore="requires FFmpeg encoders"]
fn native_resampled_flac_seek_preroll_is_exact() {
    let _rt=crate::BloodThread::enter().unwrap();
    for rate in [32000,44100,96000] {
        let input=format!("aevalsrc=0.2*sin(2*PI*313*t)|0.3*cos(2*PI*709*t):s={rate}:d=1.1");
        let media=crate::fixtures::Media::new(&format!("resample-{rate}.flac"),&["-f","lavfi","-i",&input,"-c:a","flac"]);
        let path=media.0.to_str().unwrap();
        let expected=audio(&mut Decoder::open_options(path,&Cancel::default(),false).unwrap());
        let mut decoder=Decoder::open_media(path,&Cancel::default(),false).unwrap();
        assert_eq!(decoder.native_audio(),Some("Blood FLAC"));
        assert_eq!(audio(&mut decoder),expected,"initial {rate}");
        for ms in [1,17,95,511,1001,0] {
            decoder.seek(ms).unwrap();let got=audio(&mut decoder);
            let start=(ms as usize*96).min(expected.len());
            assert_eq!(got,&expected[start..],"rate {rate}, seek {ms}");
        }
    }
}

#[test]
#[ignore="requires FFmpeg DVD LPCM encoder"]
fn native_dvd_lpcm_matches_full_reference_and_rewind() {
    let _rt=crate::BloodThread::enter().unwrap();
    for format in ["s16","s32"] {
        let name=format!("dvd-lpcm-{format}.vob");
        let media=crate::fixtures::Media::new(&name,&[
            "-f","lavfi","-i","aevalsrc=0.2*sin(2*PI*317*t)|0.3*cos(2*PI*733*t):s=48000:d=1.1",
            "-c:a","pcm_dvd","-sample_fmt",format,"-f","vob",
        ]);
        let path=media.0.to_str().unwrap();
        let expected=audio(&mut Decoder::open_options(path,&Cancel::default(),false).unwrap());
        let mut native=Decoder::open_media(path,&Cancel::default(),false).unwrap();
        assert!(native.direct_reader());
        assert_eq!(native.native_audio(),Some("Blood DVD LPCM"),"{format}");
        assert!(!expected.is_empty());
        assert_eq!(audio(&mut native),expected,"{format} full samples");
        native.seek(0).unwrap();
        assert_eq!(audio(&mut native),expected,"{format} rewind");
        for ms in [17,250,777] {
            native.seek(ms).unwrap();
            let tail=audio(&mut native);
            assert!(!tail.is_empty(),"{format} seek {ms}");
            assert!(expected.ends_with(&tail),"{format} seek {ms} changed decoded samples");
        }
    }
}



#[test]
#[ignore="requires the pinned FFmpeg fixture encoder"]
fn native_pcm_direct_seek_matches_independent_pcm_at_multiple_rates() {
    let _rt=crate::BloodThread::enter().unwrap();
    let ff=std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG");
    let dir=tempfile::tempdir().unwrap();
    for rate in [8000,44100,48000,96000] {
        for (codec,ext) in [("pcm_s16le","wav"),("pcm_s24be","aiff"),("pcm_f32le","wav")] {
            let path=dir.path().join(format!("{codec}-{rate}.{ext}"));
            let source=format!("anoisesrc=sample_rate={rate}:duration=2.013:seed=314159");
            let made=std::process::Command::new(&ff).args(["-v","error","-nostdin","-y","-f","lavfi","-i",&source,"-ac","2","-c:a",codec]).arg(&path).output().unwrap();
            assert!(made.status.success(),"{}",String::from_utf8_lossy(&made.stderr));
            let output=std::process::Command::new(&ff).args(["-v","error","-nostdin","-i"]).arg(&path).args(["-ac","2","-ar","48000","-c:a","pcm_f32le","-f","f32le","pipe:1"]).output().unwrap();
            assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
            let expected:Vec<f32>=output.stdout.chunks_exact(4).map(|b|f32::from_le_bytes(b.try_into().unwrap())).collect();
            let mut direct=Decoder::open_media(path.to_str().unwrap(),&Cancel::default(),false).unwrap();
            assert!(direct.direct_reader(),"{codec} {rate} fell back");
            assert_eq!(direct.native_audio(),Some("Blood PCM"));
            let first=audio(&mut direct);
            assert_eq!(first.len(),expected.len(),"{codec} {rate} linear length");
            assert!(first.iter().zip(&expected).all(|(a,b)|a.to_bits()==b.to_bits()),"{codec} {rate} linear samples");
            for ms in [0,1,17,777,1000,1999,2013,2014,5000,777,1,0] {
                direct.seek(ms).unwrap_or_else(|e|panic!("{codec} {rate} seek {ms}: {e}"));
                let mut got=Vec::new();let mut ts=None;
                while let Some(frame)=direct.next_frame().unwrap() {
                    if let Frame::Audio{samples,timestamp_ms}=frame {
                        if !samples.is_empty() && ts.is_none(){ts=Some(timestamp_ms)}
                        got.extend(samples);
                    }
                }
                let first=(ms as usize*96).min(expected.len());let want=&expected[first..];
                assert_eq!(got.len(),want.len(),"{codec} {rate} seek {ms} length");
                if !got.is_empty(){
                assert_eq!(ts,Some(ms),"{codec} {rate} seek {ms} timestamp");
                unsafe extern "C" { fn redux_graph_audio_limit(pts:i64,position:i64,target:i64,frames:i64,buffered:i64,rate:i64,limit:i64)->i64; }
                assert_eq!(unsafe{redux_graph_audio_limit(ms,ms,ms,(got.len()/2) as i64,0,100,7200)},0,"presentation re-trim");
            }
                assert!(got.iter().zip(want).all(|(a,b)|a.to_bits()==b.to_bits()),"{codec} {rate} seek {ms} sample {:?}",got.iter().zip(want).position(|(a,b)|a.to_bits()!=b.to_bits()));
            }
        }
    }
}

#[test]
#[ignore="requires the pinned FFmpeg TTA encoder"]
fn native_tta_direct_seek_matches_independent_pcm_at_multiple_rates() {
    let _rt=crate::BloodThread::enter().unwrap();
    let ff=std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG");
    let dir=tempfile::tempdir().unwrap();
    for rate in [8000,44100,48000,96000] {
        let path=dir.path().join(format!("tta-{rate}.tta"));
        let source=format!("anoisesrc=sample_rate={rate}:duration=2.013:seed=314159");
        let made=std::process::Command::new(&ff).args(["-v","error","-nostdin","-y","-f","lavfi","-i",&source,"-ac","2","-c:a","tta","-sample_fmt","s16"]).arg(&path).output().unwrap();
        assert!(made.status.success(),"{}",String::from_utf8_lossy(&made.stderr));
        let output=std::process::Command::new(&ff).args(["-v","error","-nostdin","-i"]).arg(&path).args(["-ac","2","-ar","48000","-c:a","pcm_f32le","-f","f32le","pipe:1"]).output().unwrap();
        assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
        let expected:Vec<f32>=output.stdout.chunks_exact(4).map(|b|f32::from_le_bytes(b.try_into().unwrap())).collect();
        let mut direct=Decoder::open_media(path.to_str().unwrap(),&Cancel::default(),false).unwrap();
        assert!(direct.direct_reader(),"TTA {rate} fell back");assert_eq!(direct.native_audio(),Some("Blood TTA"));
        let first=audio(&mut direct);assert_eq!(first,expected,"TTA {rate} linear");
        for ms in [0,1,17,777,1000,1999,2013,2014,5000,777,1,0] {
            direct.seek(ms).unwrap_or_else(|e|panic!("TTA {rate} seek {ms}: {e}"));
            let mut got=Vec::new();let mut ts=None;
            while let Some(frame)=direct.next_frame().unwrap(){if let Frame::Audio{samples,timestamp_ms}=frame {if !samples.is_empty() && ts.is_none(){ts=Some(timestamp_ms)}got.extend(samples);}}
            let begin=(ms as usize*96).min(expected.len());let want=&expected[begin..];
            assert_eq!(got.len(),want.len(),"TTA {rate} seek {ms} length");
            if !got.is_empty(){
                assert_eq!(ts,Some(ms),"TTA {rate} seek {ms} timestamp");
                unsafe extern "C" { fn redux_graph_audio_limit(pts:i64,position:i64,target:i64,frames:i64,buffered:i64,rate:i64,limit:i64)->i64; }
                assert_eq!(unsafe{redux_graph_audio_limit(ms,ms,ms,(got.len()/2) as i64,0,100,7200)},0,"presentation re-trim");
            }
            assert!(got.iter().zip(want).all(|(a,b)|a.to_bits()==b.to_bits()),"TTA {rate} seek {ms} sample {:?}",got.iter().zip(want).position(|(a,b)|a.to_bits()!=b.to_bits()));
        }
    }
}

#[test]
#[ignore="requires the pinned FFmpeg WavPack encoder"]
fn indexed_wavpack_resampled_seek_matches_independent_pcm() {
    let _rt=crate::BloodThread::enter().unwrap();
    let ff=std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG");
    let dir=tempfile::tempdir().unwrap();
    for rate in [8000,44100,48000,96000] {
        let path=dir.path().join(format!("wv-{rate}.wv"));
        let source=format!("anoisesrc=sample_rate={rate}:duration=2.013:seed=314159");
        let made=std::process::Command::new(&ff).args(["-v","error","-nostdin","-y","-f","lavfi","-i",&source,"-ac","2","-c:a","wavpack","-sample_fmt","s16p"]).arg(&path).output().unwrap();
        assert!(made.status.success(),"{}",String::from_utf8_lossy(&made.stderr));
        let output=std::process::Command::new(&ff).args(["-v","error","-nostdin","-i"]).arg(&path).args(["-ac","2","-ar","48000","-c:a","pcm_f32le","-f","f32le","pipe:1"]).output().unwrap();
        assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
        let expected:Vec<f32>=output.stdout.chunks_exact(4).map(|b|f32::from_le_bytes(b.try_into().unwrap())).collect();
        let mut direct=Decoder::open_media(path.to_str().unwrap(),&Cancel::default(),false).unwrap();
        assert!(direct.direct_reader(),"WavPack {rate} fell back");
        let first=audio(&mut direct);assert_eq!(first,expected,"WavPack {rate} linear");
        for ms in [0,1,17,777,1000,1999,2013,2014,5000,777,1,0] {
            direct.seek(ms).unwrap_or_else(|e|panic!("WavPack {rate} seek {ms}: {e}"));
            let mut got=Vec::new();let mut ts=None;
            while let Some(frame)=direct.next_frame().unwrap(){if let Frame::Audio{samples,timestamp_ms}=frame {if !samples.is_empty() && ts.is_none(){ts=Some(timestamp_ms)}got.extend(samples);}}
            let begin=(ms as usize*96).min(expected.len());let want=&expected[begin..];
            assert_eq!(got.len(),want.len(),"WavPack {rate} seek {ms} length");
            if !got.is_empty(){
                assert_eq!(ts,Some(ms),"WavPack {rate} seek {ms} timestamp");
                unsafe extern "C" { fn redux_graph_audio_limit(pts:i64,position:i64,target:i64,frames:i64,buffered:i64,rate:i64,limit:i64)->i64; }
                assert_eq!(unsafe{redux_graph_audio_limit(ms,ms,ms,(got.len()/2) as i64,0,100,7200)},0,"presentation re-trim");
            }
            assert!(got.iter().zip(want).all(|(a,b)|a.to_bits()==b.to_bits()),"WavPack {rate} seek {ms} sample {:?}",got.iter().zip(want).position(|(a,b)|a.to_bits()!=b.to_bits()));
        }
    }
}


#[test]
#[ignore="requires the pinned FFmpeg fixture encoder"]
fn native_mkv_pcm_seek_keeps_existing_noncontiguous_index() {
    let _rt=crate::BloodThread::enter().unwrap();
    let ff=std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG");
    let dir=tempfile::tempdir().unwrap();let path=dir.path().join("pcm.mkv");
    let made=std::process::Command::new(ff).args(["-v","error","-nostdin","-y","-f","lavfi","-i","anoisesrc=sample_rate=44100:duration=2:seed=9","-ac","2","-c:a","pcm_s16le"]).arg(&path).output().unwrap();
    assert!(made.status.success(),"{}",String::from_utf8_lossy(&made.stderr));
    let mut d=Decoder::open_media(path.to_str().unwrap(),&Cancel::default(),false).unwrap();
    assert!(d.direct_reader());assert_eq!(d.native_audio(),Some("Blood PCM"));
    d.seek(777).unwrap();assert!(!audio(&mut d).is_empty());
    d.seek(0).unwrap();assert!(!audio(&mut d).is_empty());
}


#[test]
#[ignore="requires pinned FFmpeg E-AC3/FFV1 encoders"]
fn compressed_eac3_multitrack_seek_matches_uninterrupted_noise() {
    let _rt=crate::BloodThread::enter().unwrap();
    let dir=tempfile::tempdir().unwrap();
    let ff=std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG");
    for offset in [false,true] {
        let path=dir.path().join(format!("eac3-{offset}.mkv"));
        let mut cmd=std::process::Command::new(&ff);
        cmd.args(["-v","error","-nostdin","-y","-f","lavfi","-i","testsrc2=size=64x48:rate=10:duration=2.5"]);
        if offset {cmd.args(["-itsoffset","0.25"]);}
        let made=cmd.args(["-f","lavfi","-i","anoisesrc=sample_rate=48000:duration=2.5:seed=691", "-map","0:v:0","-map","1:a:0","-c:v","ffv1","-c:a","eac3","-ac","6","-b:a","384k","-map_metadata","-1"]).arg(&path).output().unwrap();
        assert!(made.status.success(),"{}",String::from_utf8_lossy(&made.stderr));
        fn collect(d:&mut Decoder,target:i64)->(Vec<(i64,Vec<u8>)>,Vec<f32>) {
            let mut video=Vec::new();let mut audio=Vec::new();
            while let Some(frame)=d.next_frame().unwrap(){match frame {
                Frame::Video{timestamp_ms,bgra,..} if timestamp_ms>=target=>video.push((timestamp_ms,bgra)),
                Frame::Audio{timestamp_ms,samples} if timestamp_ms>=target=>audio.extend(samples),_=>(),
            }}
            (video,audio)
        }
        let name=path.to_str().unwrap();
        let mut initial=Decoder::open_options(name,&Cancel::default(),false).unwrap();
        let linear=collect(&mut initial,0);assert!(!linear.1.is_empty() && linear.1.iter().any(|v|v.abs()>0.01));
        let mut direct=Decoder::open_media(name,&Cancel::default(),false).unwrap();assert!(direct.direct_reader());
        let direct_initial=collect(&mut direct,0);assert_eq!(direct_initial,linear,"initial {offset}");
        for target in [500,1,1234,0,500] {
            direct.seek(target).unwrap();
            let got=collect(&mut direct,target);
            let mut fresh=Decoder::open_options(name,&Cancel::default(),false).unwrap();
            let want=collect(&mut fresh,target);
            assert_eq!(got.0,want.0,"video offset={offset} seek={target}");
            assert_eq!(got.1.len(),want.1.len(),"audio length offset={offset} seek={target}");
            assert!(got.1.iter().zip(&want.1).all(|(a,b)|a.to_bits()==b.to_bits()),"audio sample offset={offset} seek={target}: {:?}",got.1.iter().zip(&want.1).position(|(a,b)|a.to_bits()!=b.to_bits()));
        }
    }
}


#[test]
#[ignore="requires pinned FFmpeg AC-3 and E-AC3 encoders"]
fn compressed_ac3_eac3_single_track_exact_seek() {
    let _rt=crate::BloodThread::enter().unwrap();
    let dir=tempfile::tempdir().unwrap();let ff=std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG");
    for (codec,ext) in [("ac3","ac3"),("eac3","eac3")] {for rate in [44100,48000] {
        let path=dir.path().join(format!("{codec}-{rate}.{ext}"));
        let source=format!("anoisesrc=sample_rate={rate}:duration=2.013:seed=731");
        let made=std::process::Command::new(&ff).args(["-v","error","-nostdin","-y","-f","lavfi","-i",&source,"-ac","2","-c:a",codec]).arg(&path).output().unwrap();
        assert!(made.status.success(),"{}",String::from_utf8_lossy(&made.stderr));
        let output=std::process::Command::new(&ff).args(["-v","error","-nostdin","-i"]).arg(&path).args(["-ac","2","-ar","48000","-c:a","pcm_f32le","-f","f32le","pipe:1"]).output().unwrap();
        assert!(output.status.success());
        let reference:Vec<f32>=output.stdout.chunks_exact(4).map(|b|f32::from_le_bytes(b.try_into().unwrap())).collect();
        let name=path.to_str().unwrap();let mut d=Decoder::open_media(name,&Cancel::default(),false).unwrap();
        assert!(d.direct_reader(),"{codec} {rate} used fallback");let linear=audio(&mut d);
        assert_eq!(linear,reference,"{codec} {rate} initial");
        for ms in [0,1,17,777,1000,1999,2013,2014,5000,777,1,0] {
            d.seek(ms).unwrap_or_else(|e|panic!("{codec} {rate} {ms}: {e}"));
            let mut got=Vec::new();let mut time=None;
            while let Some(frame)=d.next_frame().unwrap(){if let Frame::Audio{timestamp_ms,samples}=frame{if !samples.is_empty() && time.is_none(){time=Some(timestamp_ms)}got.extend(samples)}}
            let start=(ms as usize*96).min(reference.len());let expected=&reference[start..];
            assert_eq!(got.len(),expected.len(),"{codec} {rate} seek={ms} length");
            if !got.is_empty() {assert_eq!(time,Some(ms),"{codec} {rate} seek timestamp");}
            assert!(got.iter().zip(expected).all(|(a,b)|a.to_bits()==b.to_bits()),"{codec} {rate} seek={ms} sample {:?}",got.iter().zip(expected).position(|(a,b)|a.to_bits()!=b.to_bits()));
        }
    }}
}


#[test]
#[ignore="requires pinned FFmpeg MP3 encoder"]
fn compressed_mp3_far_seek_matches_independent_pcm() {
    let _rt=crate::BloodThread::enter().unwrap();
    let dir=tempfile::tempdir().unwrap();let ff=std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG");
    for (codec,ext) in [("libmp3lame","mp3")] {for rate in [44100,48000] {
        let path=dir.path().join(format!("{codec}-{rate}.{ext}"));
        let source=format!("anoisesrc=sample_rate={rate}:duration=2.013:seed=731");
        let made=std::process::Command::new(&ff).args(["-v","error","-nostdin","-y","-f","lavfi","-i",&source,"-ac","2","-c:a",codec]).arg(&path).output().unwrap();
        assert!(made.status.success(),"{}",String::from_utf8_lossy(&made.stderr));
        let output=std::process::Command::new(&ff).args(["-v","error","-nostdin","-i"]).arg(&path).args(["-ac","2","-ar","48000","-c:a","pcm_f32le","-f","f32le","pipe:1"]).output().unwrap();
        assert!(output.status.success());
        let reference:Vec<f32>=output.stdout.chunks_exact(4).map(|b|f32::from_le_bytes(b.try_into().unwrap())).collect();
        let name=path.to_str().unwrap();let mut d=Decoder::open_media(name,&Cancel::default(),false).unwrap();
        assert!(d.direct_reader(),"{codec} {rate} used fallback");let linear=audio(&mut d);
        assert_eq!(linear,reference,"{codec} {rate} initial");
        for ms in [0,251,777,1000,1999,2013,2014,5000,777,251,0] {
            d.seek(ms).unwrap_or_else(|e|panic!("{codec} {rate} {ms}: {e}"));
            let mut got=Vec::new();let mut time=None;
            while let Some(frame)=d.next_frame().unwrap(){if let Frame::Audio{timestamp_ms,samples}=frame{if !samples.is_empty() && time.is_none(){time=Some(timestamp_ms)}got.extend(samples)}}
            let start=(ms as usize*96).min(reference.len());let expected=&reference[start..];
            assert_eq!(got.len(),expected.len(),"{codec} {rate} seek={ms} length");
            if !got.is_empty() {assert_eq!(time,Some(ms),"{codec} {rate} seek timestamp");}
            assert!(got.iter().zip(expected).all(|(a,b)|a.to_bits()==b.to_bits()),"{codec} {rate} seek={ms} sample {:?}",got.iter().zip(expected).position(|(a,b)|a.to_bits()!=b.to_bits()));
        }
    }}
}


#[test]
#[ignore="requires pinned FFmpeg Vorbis and Opus encoders"]
fn compressed_ogg_single_track_exact_seek() {
    let _rt=crate::BloodThread::enter().unwrap();
    let dir=tempfile::tempdir().unwrap();let ff=std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG");
    for (codec,ext) in [("libvorbis","ogg"),("libopus","opus")] {for rate in [44100,48000,96000] {
        if codec=="libopus" && rate!=48000 {continue;}
        let path=dir.path().join(format!("{codec}-{rate}.{ext}"));
        let source=format!("anoisesrc=sample_rate={rate}:duration=2.013:seed=731");
        let made=std::process::Command::new(&ff).args(["-v","error","-nostdin","-y","-f","lavfi","-i",&source,"-ac","2","-c:a",codec]).arg(&path).output().unwrap();
        assert!(made.status.success(),"{}",String::from_utf8_lossy(&made.stderr));
        let output=std::process::Command::new(&ff).args(["-v","error","-nostdin","-i"]).arg(&path).args(["-ac","2","-ar","48000","-c:a","pcm_f32le","-f","f32le","pipe:1"]).output().unwrap();
        assert!(output.status.success());
        let reference:Vec<f32>=output.stdout.chunks_exact(4).map(|b|f32::from_le_bytes(b.try_into().unwrap())).collect();
        let name=path.to_str().unwrap();let mut d=Decoder::open_media(name,&Cancel::default(),false).unwrap();
        assert!(d.direct_reader(),"{codec} {rate} used fallback");let linear=audio(&mut d);
        assert_eq!(linear,reference,"{codec} {rate} initial");
        for ms in [0,1,17,777,1000,1999,2013,2014,5000,777,1,0] {
            d.seek(ms).unwrap_or_else(|e|panic!("{codec} {rate} {ms}: {e}"));
            let mut got=Vec::new();let mut time=None;
            while let Some(frame)=d.next_frame().unwrap(){if let Frame::Audio{timestamp_ms,samples}=frame{if !samples.is_empty() && time.is_none(){time=Some(timestamp_ms)}got.extend(samples)}}
            let start=(ms as usize*96).min(reference.len());let expected=&reference[start..];
            assert_eq!(got.len(),expected.len(),"{codec} {rate} seek={ms} length");
            if !got.is_empty() {assert_eq!(time,Some(ms),"{codec} {rate} seek timestamp");}
            assert!(got.iter().zip(expected).all(|(a,b)|a.to_bits()==b.to_bits()),"{codec} {rate} seek={ms} sample {:?}",got.iter().zip(expected).position(|(a,b)|a.to_bits()!=b.to_bits()));
        }
    }}
}


#[test]
#[ignore="requires pinned FFmpeg AC-3/FFV1 encoders"]
fn compressed_ac3_multitrack_seek_matches_uninterrupted_noise() {
    let _rt=crate::BloodThread::enter().unwrap();
    let dir=tempfile::tempdir().unwrap();
    let ff=std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG");
    for offset in [false,true] {
        let path=dir.path().join(format!("ac3-{offset}.mkv"));
        let mut cmd=std::process::Command::new(&ff);
        cmd.args(["-v","error","-nostdin","-y","-f","lavfi","-i","testsrc2=size=64x48:rate=10:duration=2.5"]);
        if offset {cmd.args(["-itsoffset","0.25"]);}
        let made=cmd.args(["-f","lavfi","-i","anoisesrc=sample_rate=48000:duration=2.5:seed=691", "-map","0:v:0","-map","1:a:0","-c:v","ffv1","-c:a","ac3","-ac","6","-b:a","384k","-map_metadata","-1"]).arg(&path).output().unwrap();
        assert!(made.status.success(),"{}",String::from_utf8_lossy(&made.stderr));
        fn collect(d:&mut Decoder,target:i64)->(Vec<(i64,Vec<u8>)>,Vec<f32>) {
            let mut video=Vec::new();let mut audio=Vec::new();
            while let Some(frame)=d.next_frame().unwrap(){match frame {
                Frame::Video{timestamp_ms,bgra,..} if timestamp_ms>=target=>video.push((timestamp_ms,bgra)),
                Frame::Audio{timestamp_ms,samples} if timestamp_ms>=target=>audio.extend(samples),_=>(),
            }}
            (video,audio)
        }
        let name=path.to_str().unwrap();
        let mut initial=Decoder::open_options(name,&Cancel::default(),false).unwrap();
        let linear=collect(&mut initial,0);assert!(!linear.1.is_empty() && linear.1.iter().any(|v|v.abs()>0.01));
        let mut direct=Decoder::open_media(name,&Cancel::default(),false).unwrap();assert!(direct.direct_reader());
        let direct_initial=collect(&mut direct,0);assert_eq!(direct_initial,linear,"initial {offset}");
        for target in [500,1,1234,0,500] {
            direct.seek(target).unwrap();
            let got=collect(&mut direct,target);
            let mut fresh=Decoder::open_options(name,&Cancel::default(),false).unwrap();
            let want=collect(&mut fresh,target);
            assert_eq!(got.0,want.0,"video offset={offset} seek={target}");
            assert_eq!(got.1.len(),want.1.len(),"audio length offset={offset} seek={target}");
            assert!(got.1.iter().zip(&want.1).all(|(a,b)|a.to_bits()==b.to_bits()),"audio sample offset={offset} seek={target}: {:?}",got.1.iter().zip(&want.1).position(|(a,b)|a.to_bits()!=b.to_bits()));
        }
    }
}


#[test]
#[ignore="requires the pinned FFmpeg MP3 encoder"]
fn compressed_mp3_preroll_presents_exact_samples_and_flushes_short_streams() {
    unsafe extern "C" {fn redux_graph_audio_limit(pts:i64,position:i64,target:i64,frames:i64,buffered:i64,rate:i64,limit:i64)->i64;}
    let _rt=crate::BloodThread::enter().unwrap();let dir=tempfile::tempdir().unwrap();
    let ff=std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG");
    for rate in [44100,48000] {for duration in ["0.12","2.013"] {
        let path=dir.path().join(format!("mp3-{rate}-{duration}.mp3"));
        let source=format!("anoisesrc=sample_rate={rate}:duration={duration}:seed=712");
        let made=std::process::Command::new(&ff).args(["-v","error","-nostdin","-y","-f","lavfi","-i",&source,"-ac","2","-c:a","libmp3lame"]).arg(&path).output().unwrap();
        assert!(made.status.success(),"{}",String::from_utf8_lossy(&made.stderr));
        let output=std::process::Command::new(&ff).args(["-v","error","-nostdin","-i"]).arg(&path).args(["-ac","2","-ar","48000","-c:a","pcm_f32le","-f","f32le","pipe:1"]).output().unwrap();assert!(output.status.success());
        let expected:Vec<f32>=output.stdout.chunks_exact(4).map(|b|f32::from_le_bytes(b.try_into().unwrap())).collect();
        let mut d=Decoder::open_media(path.to_str().unwrap(),&Cancel::default(),false).unwrap();assert!(d.direct_reader());assert_eq!(audio(&mut d),expected);
        for ms in [1i64,17,100,250,1,0] {
            d.seek(ms).unwrap();let mut decoded=Vec::new();let mut presented=Vec::new();
            while let Some(frame)=d.next_frame().unwrap(){if let Frame::Audio{samples,timestamp_ms}=frame {
                let skip=if timestamp_ms<ms {unsafe{redux_graph_audio_limit(timestamp_ms,ms,ms,(samples.len()/2) as i64,0,20,12000)}} else {0};
                assert!(skip>=0 && skip<=samples.len() as i64/2);
                decoded.extend_from_slice(&samples);presented.extend_from_slice(&samples[skip as usize*2..]);
            }}
            assert_eq!(decoded,expected,"near-start preroll {rate} {duration} {ms}");
            let target=(ms as usize*96).min(expected.len());
            assert_eq!(presented,expected[target..],"presentation {rate} {duration} {ms}");
        }
    }}
}
