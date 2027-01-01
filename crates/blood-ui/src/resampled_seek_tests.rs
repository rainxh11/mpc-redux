//! Headless end-to-end FLAC seek regression; generates nonmusical PCM locally.
use crate::decode::{Cancel,Decoder,Frame};
use std::{fs,path::{Path,PathBuf},process::Command};
fn fixture(rate:usize,channels:usize,frames:usize,block:Option<usize>)->(tempfile::TempDir,PathBuf) {
    let root=option_env!("CARGO_MANIFEST_DIR").and_then(|p|Path::new(p).parent()?.parent()).map(Path::to_path_buf).unwrap_or_else(||std::env::current_dir().unwrap());
    let dir=root.join(".cache/blood-flac-resample-grid");fs::create_dir_all(&dir).unwrap();
    let temp=tempfile::Builder::new().prefix("integration-").tempdir_in(dir).unwrap();
    let raw=temp.path().join("source.raw");let output=temp.path().join("source.flac");let mut pcm=Vec::with_capacity(frames*channels*2);let mut seed=0x8723d495u32;
    for i in 0..frames {for channel in 0..channels {seed=seed.wrapping_mul(1664525).wrapping_add(1013904223);let v=if i%8191==0 {if channel==0{30000}else{-30000}}else{(seed>>16) as i16};pcm.extend(v.to_le_bytes());}}
    fs::write(&raw,pcm).unwrap();let exe=std::env::var_os("REDUX_TEST_FFMPEG").unwrap_or_else(||"ffmpeg".into());let mut cmd=Command::new(exe);cmd.args(["-nostdin","-v","error","-y","-f","s16le","-ar",&rate.to_string(),"-ac",&channels.to_string(),"-i"]).arg(&raw).args(["-c:a","flac","-compression_level","8"]);if let Some(n)=block {cmd.args(["-frame_size",&n.to_string()]);}let out=cmd.arg(&output).output().unwrap();assert!(out.status.success(),"{}",String::from_utf8_lossy(&out.stderr));(temp,output)
}
fn audio(d:&mut Decoder)->(Vec<f32>,Option<i64>){let mut all=Vec::new();let mut first=None;while let Some(frame)=d.next_frame().unwrap(){if let Frame::Audio{timestamp_ms,samples}=frame{if samples.is_empty(){continue}if first.is_none(){first=Some(timestamp_ms)}all.extend(samples);assert!(all.len()<2_000_000);}}(all,first)}
fn exercise(rate:usize,channels:usize,frames:usize,block:Option<usize>){
 let (_temp,file)=fixture(rate,channels,frames,block);let path=file.to_str().unwrap();let (expected,_)=audio(&mut Decoder::open(path).unwrap());
 let exe=std::env::var_os("REDUX_TEST_FFMPEG").unwrap_or_else(||"ffmpeg".into());let reference=Command::new(exe).args(["-nostdin","-v","error","-i",path,"-af","aformat=sample_fmts=flt,aresample=48000:osf=flt","-ac","2","-f","f32le","-c:a","pcm_f32le","pipe:1"]).output().unwrap();assert!(reference.status.success(),"{}",String::from_utf8_lossy(&reference.stderr));let reference:Vec<f32>=reference.stdout.chunks_exact(4).map(|b|f32::from_le_bytes(b.try_into().unwrap())).collect();assert_eq!(expected.len(),reference.len(),"FFmpeg reference count at {rate} Hz");assert!(expected.iter().zip(&reference).all(|(a,b)|a.to_bits()==b.to_bits()),"FFmpeg reference at {rate} Hz");let mut direct=Decoder::open_media(path,&Cancel::default(),false).unwrap();assert!(direct.direct_reader());assert_eq!(direct.native_audio(),Some("Blood FLAC"));let (initial,_)=audio(&mut direct);assert_eq!(initial,expected);
 let end=(frames*1000/rate) as i64;for ms in [0,1,2,17,46,47,48,95,97,511,1001,end-1,end,end+1,17,0]{if ms<0 {continue}direct.seek(ms).unwrap();let (actual,first)=audio(&mut direct);let start=(ms as usize*48).min(expected.len()/2);let want=&expected[start*2..];assert_eq!(actual.len(),want.len(),"rate {rate}, seek {ms}");if !actual.is_empty(){assert_eq!(first,Some(ms));}assert!(actual.iter().zip(want).all(|(a,b)|a.to_bits()==b.to_bits()),"rate {rate}, seek {ms}");}
}
#[test]
#[ignore="requires FFmpeg and the patched experimental Blood adapter"]
fn resampled_flac_seek_matches_reference_and_restarts(){exercise(32000,2,32000*3+17,None);exercise(44100,2,44100*8,None);exercise(44100,1,44100*4+17,None);exercise(88200,2,88200*3+17,None);exercise(96000,2,96000*3+17,None);exercise(48000,2,48000*2,None);}
#[test]
#[ignore="requires FFmpeg and the patched experimental Blood adapter"]
fn resampled_flac_seek_consumes_short_preroll_packets(){for rate in [32000,44100,88200,96000]{exercise(rate,2,rate*2,Some(64));}}
