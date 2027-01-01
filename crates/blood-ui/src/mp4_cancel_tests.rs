//! Cancellation and recovery through the real indexed MP4 playback ABI.
use std::{ffi::{CStr,CString},fs,path::{Path,PathBuf},process::Command,sync::atomic::{AtomicBool,Ordering}};

unsafe extern "C" {
    fn blood_thread_enter()->i32;
    fn blood_thread_leave();
    fn redux_decode_open_mp4_indexed(input:u64,cancel:u64,hardware:i32)->u64;
    fn redux_decode_open_options(path:u64,cancel:u64,hardware:i32)->u64;
    fn redux_decode_cancel_new()->u64;
    fn redux_decode_cancel_set(cancel:u64);
    fn redux_decode_cancel_free(cancel:u64);
    fn redux_decode_close(handle:u64);
    fn redux_decode_seek(handle:u64,ms:i64)->i32;
    fn redux_decode_select(handle:u64,kind:i32,index:i32)->i32;
    fn redux_decode_next(handle:u64)->i32;
    fn redux_decode_size(handle:u64)->i64;
    fn redux_decode_data(handle:u64)->u64;
    fn redux_decode_error(handle:u64)->u64;
    fn redux_codec_aac_replay_progress(handle:u64)->i64;
}

struct Blood;
impl Blood { fn enter()->Self {assert_eq!(unsafe{blood_thread_enter()},0);Self} }
impl Drop for Blood {fn drop(&mut self){unsafe{blood_thread_leave()}}}

struct Indexed {handle:u64,cancel:u64,_bytes:Vec<u8>,_rows:Vec<[i64;10]>}
impl Indexed {
    fn open(path:&Path)->Self {
        let bytes=fs::read(path).unwrap();let d=super::direct_timed(&bytes).unwrap();
        let names:Vec<_>=d.streams.iter().map(|s|CString::new(s.codec.as_str()).unwrap()).collect();
        let streams:Vec<[i64;25]>=d.streams.iter().enumerate().map(|(i,s)|[
            s.kind.into(),names[i].as_ptr() as i64,s.extradata.as_ptr() as i64,s.extradata.len() as i64,
            s.width.into(),s.height.into(),s.frame_rate.0.into(),s.frame_rate.1.into(),s.aspect.0.into(),s.aspect.1.into(),
            s.sample_rate.into(),s.channels.into(),s.channel_mask as i64,s.bits.into(),s.block_align.into(),s.initial_padding.into(),
            s.bit_rate as i64,s.codec_tag.into(),s.time_base.0.into(),s.time_base.1.into(),0,0,s.default.into(),s.forced.into(),s.id.into()
        ]).collect();
        let rows:Vec<[i64;10]>=d.index.packets.iter().map(|p|[
            p.stream as i64,unsafe{bytes.as_ptr().add(p.offset)} as i64,p.size as i64,p.pts,p.dts,p.duration,
            i64::from(p.key)|(i64::from(p.restart_audio)<<1),p.skip as i64,p.discard as i64,p.offset as i64
        ]).collect();
        let params=[streams.as_ptr() as i64,streams.len() as i64,rows.as_ptr() as i64,rows.len() as i64,d.origin_us,d.duration_us,0];
        let cancel=unsafe{redux_decode_cancel_new()};assert_ne!(cancel,0);
        let handle=unsafe{redux_decode_open_mp4_indexed(params.as_ptr() as u64,cancel,0)};assert_ne!(handle,0);
        Self{handle,cancel,_bytes:bytes,_rows:rows}
    }
    fn seek(&self,ms:i64) {assert_eq!(unsafe{redux_decode_seek(self.handle,ms)},0,"seek {ms}");}
    fn prefix(&self,size:usize)->Vec<u8> {
        let mut out=Vec::new();
        while out.len()<size {
            let kind=unsafe{redux_decode_next(self.handle)};
            assert!(kind>0,"missing output, code {kind}");
            if kind!=2 {continue}
            let len=unsafe{redux_decode_size(self.handle)} as usize;
            let ptr=unsafe{redux_decode_data(self.handle)} as *const u8;
            assert!(!ptr.is_null());out.extend_from_slice(unsafe{std::slice::from_raw_parts(ptr,len)});
        }
        out.truncate(size);out
    }
}
impl Drop for Indexed {fn drop(&mut self){unsafe{redux_decode_close(self.handle);redux_decode_cancel_free(self.cancel)}}}

fn fixture(rate:u32,seconds:u32,name:&str)->PathBuf {
    let dir=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.cache/blood-aac-seek-cancellation");
    fs::create_dir_all(&dir).unwrap();let path=dir.join(format!("{}-{name}",std::process::id()));
    let ff=std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG");
    let result=Command::new(ff).args(["-v","error","-nostdin","-y","-f","lavfi","-i"])
        .arg(format!("anoisesrc=sample_rate={rate}:duration={seconds}:seed=42"))
        .args(["-c:a","aac","-ac","2","-b:a","48k"]).arg(&path).output().unwrap();
    assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));path
}

#[test]
#[ignore="requires REDUX_TEST_FFMPEG"]
fn indexed_aac_cancel_during_real_replay_and_recover() {
    let _blood=Blood::enter();let path=fixture(48000,180,"long-replay.m4a");
    let decoder=Indexed::open(&path);decoder.seek(179_000);
    let finished=AtomicBool::new(false);
    std::thread::scope(|scope| {
        let worker=scope.spawn(|| {let _blood=Blood::enter();let result=unsafe{redux_decode_next(decoder.handle)};finished.store(true,Ordering::Release);result});
        loop {
            let progress=unsafe{redux_codec_aac_replay_progress(decoder.handle)};
            if progress>=32 {break}
            assert!(!finished.load(Ordering::Acquire),"replay completed before cancellation, progress={progress}");
            std::thread::yield_now();
        }
        unsafe{redux_decode_cancel_set(decoder.cancel)};
        let at_cancel=unsafe{redux_codec_aac_replay_progress(decoder.handle)};
        assert_eq!(worker.join().unwrap(),-1);
        let at_exit=unsafe{redux_codec_aac_replay_progress(decoder.handle)};
        assert!(at_exit<=at_cancel+1,"replay advanced from {at_cancel} to {at_exit} after cancellation");
    });
    assert!(unsafe{redux_codec_aac_replay_progress(decoder.handle)}>=32);
    assert_eq!(unsafe{redux_decode_next(decoder.handle)},-1);
    assert_eq!(unsafe{redux_decode_seek(decoder.handle,0)},-1);
    assert_eq!(unsafe{redux_decode_select(decoder.handle,2,-1)},-1);
    let error=unsafe{CStr::from_ptr(redux_decode_error(decoder.handle) as *const i8)}.to_string_lossy();assert!(error.contains("cancelled"),"{error}");

    let recovered=Indexed::open(&path);recovered.seek(1000);let expected=recovered.prefix(16_384);
    assert_eq!(unsafe{redux_decode_seek(recovered.handle,-1)},-1);
    recovered.seek(0);let initial=recovered.prefix(16_384);
    recovered.seek(1000);assert_eq!(recovered.prefix(16_384),expected);
    recovered.seek(179_000);
    assert_eq!(unsafe{redux_codec_aac_replay_progress(recovered.handle)},0);
    assert_eq!(unsafe{redux_decode_select(recovered.handle,2,-1)},0);
    assert_eq!(unsafe{redux_decode_select(recovered.handle,2,0)},0);
    recovered.seek(1000);assert_eq!(recovered.prefix(16_384),expected);
    recovered.seek(0);assert_eq!(recovered.prefix(16_384),initial);
}

#[test]
#[ignore="requires REDUX_TEST_FFMPEG"]
fn unsupported_aac_rate_keeps_indexed_fallback_usable() {
    let _blood=Blood::enter();let path=fixture(32000,4,"fallback-32000.m4a");
    let first=Indexed::open(&path);first.seek(1000);let a=first.prefix(16_384);
    assert_eq!(unsafe{redux_codec_aac_replay_progress(first.handle)},0);
    let second=Indexed::open(&path);second.seek(1000);assert_eq!(second.prefix(16_384),a);
    first.seek(0);let start=first.prefix(16_384);second.seek(0);assert_eq!(second.prefix(16_384),start);
    assert_eq!(unsafe{redux_codec_aac_replay_progress(first.handle)},0);
}

#[test]
#[ignore="requires REDUX_TEST_FFMPEG"]
fn ordinary_audio_video_decode_and_buffered_cancellation() {
    let _blood=Blood::enter();
    let dir=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.cache/blood-aac-seek-cancellation");
    fs::create_dir_all(&dir).unwrap();let path=dir.join(format!("{}-ordinary.avi",std::process::id()));
    let ff=std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG");
    let result=Command::new(&ff).args(["-v","error","-nostdin","-y","-f","lavfi","-i","testsrc2=size=64x48:rate=10:duration=1",
        "-f","lavfi","-i","sine=frequency=440:sample_rate=48000:duration=1","-c:v","mpeg4","-c:a","pcm_s16le","-ac","2"])
        .arg(&path).output().unwrap();assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
    let reference=Command::new(&ff).args(["-v","error","-nostdin","-i"]).arg(&path)
        .args(["-map","0:a:0","-f","f32le","-ar","48000","-ac","2","-"]).output().unwrap();
    assert!(reference.status.success());
    let cancel=unsafe{redux_decode_cancel_new()};let name=CString::new(path.to_str().unwrap()).unwrap();
    let h=unsafe{redux_decode_open_options(name.as_ptr() as u64,cancel,0)};assert_ne!(h,0);
    let mut frames=0;let mut audio=Vec::new();
    loop {
        let kind=unsafe{redux_decode_next(h)};if kind==0 {break}assert!(kind>0);
        if kind==1 {frames+=1} else if kind==2 {
            let len=unsafe{redux_decode_size(h)} as usize;let ptr=unsafe{redux_decode_data(h)} as *const u8;
            assert!(!ptr.is_null());audio.extend_from_slice(unsafe{std::slice::from_raw_parts(ptr,len)});
        }
    }
    assert_eq!(frames,10);assert_eq!(audio,reference.stdout);
    assert_eq!(unsafe{redux_decode_seek(h,0)},0);assert!(unsafe{redux_decode_next(h)}>0);
    unsafe{redux_decode_cancel_set(cancel)};assert_eq!(unsafe{redux_decode_next(h)},-1);
    unsafe{redux_decode_close(h);redux_decode_cancel_free(cancel)};
}
