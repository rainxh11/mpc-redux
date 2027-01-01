//! Synthetic FLIC integration fixtures for the native decoder path.
use super::*;
use std::{fs, path::Path, process::Command};

fn chunk(kind:u16, payload:&[u8])->Vec<u8> {
    let mut out=((payload.len()+6) as u32).to_le_bytes().to_vec();
    out.extend(kind.to_le_bytes());out.extend(payload);out
}
fn frame(chunks:Vec<Vec<u8>>)->Vec<u8> {
    let count=chunks.len();let data=chunks.concat();let mut out=((data.len()+16) as u32).to_le_bytes().to_vec();
    out.extend(0xf1fau16.to_le_bytes());out.extend((count as u16).to_le_bytes());out.extend([0;8]);out.extend(data);out
}
fn fixture(depth:u16,width:u16,malformed:bool)->Vec<u8> {
    let mini=chunk(18,&[3,1,4,1,5,9]);let height=2usize;
    let mut frames=Vec::new();
    if depth==8 {
        let palette=chunk(4,&[1,0,0,2,0,0,0,255,0,0]);
        let stride=((width as usize+3)/4)*4;
        frames.push(frame(vec![mini.clone(),palette,chunk(16,&vec![0;stride*height])]));
        frames.push(frame(vec![mini.clone(),chunk(7,&[2,0,1,128,0,0,1,128,0,0])]));
    } else {
        let stride=((width as usize+1)/2)*2;let mut pixels=Vec::new();
        for y in 0..height {for x in 0..stride {let value=if x<width as usize {[0x7c00u16,0x03e0,0x001f,0x1234][(x+y)%4]}else{0};pixels.extend(value.to_le_bytes())}}
        frames.push(frame(vec![mini.clone(),chunk(26,&pixels)]));
        frames.push(frame(vec![mini.clone(),chunk(27,&[1,0,1,0,1,2,31,0,0,124])]));
    }
    frames.push(frame(vec![mini]));
    if malformed {frames.push(frame(vec![chunk(if depth==8{16}else{26},&[0,0])]));}
    let len=128+frames.iter().map(Vec::len).sum::<usize>();let mut header=vec![0u8;128];
    header[0..4].copy_from_slice(&(len as u32).to_le_bytes());header[4..6].copy_from_slice(&0xaf12u16.to_le_bytes());
    header[6..8].copy_from_slice(&(frames.len() as u16).to_le_bytes());header[8..10].copy_from_slice(&width.to_le_bytes());
    header[10..12].copy_from_slice(&(height as u16).to_le_bytes());header[12..14].copy_from_slice(&depth.to_le_bytes());header[16..20].copy_from_slice(&40u32.to_le_bytes());
    for frame in frames {header.extend(frame)}header
}
fn reference(path:&Path, out:&Path)->Vec<u8> {
    let result=Command::new(std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG"))
        .args(["-nostdin","-loglevel","error","-i"]).arg(path).args(["-f","rawvideo","-pix_fmt","bgra","-vsync","0","-threads","1","-y"]).arg(out).output().unwrap();
    assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));fs::read(out).unwrap()
}
fn read_video(decoder:&mut Decoder)->(Vec<i64>,Vec<u8>) {
    let mut times=Vec::new();let mut pixels=Vec::new();while let Some(frame)=decoder.next_frame().unwrap() {
        if let Frame::Video{timestamp_ms,bgra,..}=frame {times.push(timestamp_ms);pixels.extend(bgra)}
    }(times,pixels)
}
#[test] #[ignore = "requires REDUX_TEST_FFMPEG"]
fn flic_mini_and_aligned_last_pixel_match_ffmpeg_through_real_open_seek() {
    let _blood=crate::BloodThread::enter().unwrap();let dir=tempfile::tempdir().unwrap();
    for (depth,width,native) in [(8,64,true),(8,128,true),(8,65,false),(15,5,true),(16,5,true)] {
        let path=dir.path().join(format!("sample-{depth}-{width}.flc"));let output=dir.path().join("reference.raw");fs::write(&path,fixture(depth,width,false)).unwrap();
        let expected=reference(&path,&output);let frame_size=width as usize*2*4;assert_eq!(expected.len(),3*frame_size);
        let cancel=Cancel::default();let mut decoder=Decoder::open_media(path.to_str().unwrap(),&cancel,false).unwrap();assert!(decoder.direct_reader());assert_eq!(decoder.native_video(),native.then_some("Blood FLIC"));
        let (times,pixels)=read_video(&mut decoder);assert_eq!(times,[0,40,80]);assert_eq!(pixels,expected,"depth={depth} width={width}");
        if depth==8 && native {for row in 0..2 {let at=frame_size+(row*width as usize+width as usize-1)*4;assert_eq!(&pixels[at..at+4],&[0,0,255,255]);}}
        if native {assert_eq!(decoder.keyframes(),vec![0]);}
        decoder.seek(40).unwrap();let (replay_times,replay)=read_video(&mut decoder);let start=usize::from(native);assert_eq!(replay_times,&times[start..]);assert_eq!(replay,&pixels[start*frame_size..]);
        decoder.seek(0).unwrap();assert!(decoder.next_frame().unwrap().is_some());cancel.cancel();assert!(decoder.next_frame().is_err());
    }
}
#[test] #[ignore = "requires REDUX_TEST_FFMPEG"]
fn malformed_flic_frames_fall_back_before_any_native_output() {
    let _blood=crate::BloodThread::enter().unwrap();let dir=tempfile::tempdir().unwrap();
    for depth in [8,15,16] {
        let width=if depth==8{64}else{5};let source=dir.path().join(format!("broken-{depth}.flc"));let good=dir.path().join(format!("good-{depth}.flc"));let output=dir.path().join("first.raw");fs::write(&source,fixture(depth,width,true)).unwrap();fs::write(&good,fixture(depth,width,false)).unwrap();
        let expected=reference(&good,&output);let cancel=Cancel::default();let mut decoder=Decoder::open_media(source.to_str().unwrap(),&cancel,false).unwrap();assert_eq!(decoder.direct_reader(),depth!=15);assert_eq!(decoder.native_video(),None);
        if let Some(Frame::Video{bgra,..})=decoder.next_frame().unwrap(){assert_eq!(bgra,&expected[..width as usize*2*4]);}else{panic!("missing initial FFmpeg fallback frame")}
    }
}


#[test] #[ignore = "requires REDUX_TEST_FFMPEG"]
fn native_seek_returns_containing_frame_with_reconstructed_delta_state() {
    let _blood=crate::BloodThread::enter().unwrap();let dir=tempfile::tempdir().unwrap();
    for (depth,width) in [(8,64),(15,5),(16,5)] {
        let path=dir.path().join(format!("seek-{depth}.flc"));let out=dir.path().join("seek-reference.bgra");fs::write(&path,fixture(depth,width,false)).unwrap();let expected=reference(&path,&out);let size=width as usize*2*4;
        let cancel=Cancel::default();let mut d=Decoder::open_media(path.to_str().unwrap(),&cancel,false).unwrap();assert_eq!(d.native_video(),Some("Blood FLIC"));
        for (ms,index) in [(80,2),(0,0),(39,0),(40,1),(41,1),(79,1),(81,2),(1,0),(120,2),(1000,2)] {
            d.seek(ms).unwrap();match d.next_frame().unwrap(){Some(Frame::Video{timestamp_ms,bgra,..})=>{assert_eq!(timestamp_ms,index as i64*40,"depth={depth} seek={ms}");assert_eq!(bgra,&expected[index*size..(index+1)*size],"depth={depth} seek={ms}");},_=>panic!("missing requested frame at {ms}ms")}
        }
        d.seek(80).unwrap();let (times,last)=read_video(&mut d);assert_eq!(times,[80]);assert_eq!(last,&expected[2*size..]);
        d.seek(0).unwrap();cancel.cancel();assert!(d.seek(80).is_err());
    }
}

#[test] #[ignore = "requires REDUX_TEST_FFMPEG"]
fn native_indexed_flic_seek_handles_nonuniform_packet_timestamps() {
    unsafe extern "C" {fn redux_decode_open_indexed(params:u64,cancel:u64,hardware:i32)->u64;}
    let _blood=crate::BloodThread::enter().unwrap();let dir=tempfile::tempdir().unwrap();let media=fixture(8,64,false);let path=dir.path().join("nonuniform.flc");let out=dir.path().join("nonuniform.raw");fs::write(&path,&media).unwrap();let expected=reference(&path,&out);let index=crate::demux_legacy::direct(&media).unwrap();assert_eq!(index.index.packets.len(),3);
    let times=[0i64,40_000,200_000];let durations=[40_000i64,160_000,80_000];let mut rows=Vec::new();for (i,p) in index.index.packets.iter().enumerate(){rows.push([0,(media.as_ptr() as usize+p.offset) as i64,p.size as i64,times[i],times[i],durations[i],i64::from(i==0),0,0,p.offset as i64]);}
    let name=b"flic\0";let mut stream=[0i64;25];stream[0]=1;stream[1]=name.as_ptr() as i64;stream[2]=media.as_ptr() as i64;stream[3]=128;stream[4]=64;stream[5]=2;stream[6]=25;stream[7]=1;stream[18]=1;stream[19]=1_000_000;
    let mut params=[stream.as_ptr() as i64,1,rows.as_ptr() as i64,rows.len() as i64,0,280_000,0];let cancel=Cancel::default();let handle=unsafe{redux_decode_open_indexed(params.as_ptr() as u64,cancel.0.raw,0)};assert_ne!(handle,0);struct Guard(u64);impl Drop for Guard{fn drop(&mut self){unsafe{redux_decode_close(self.0)}}}let _guard=Guard(handle);assert_eq!(unsafe{redux_decode_info(handle,27)},1);
    let size=64*2*4;for (ms,index) in [(0,0usize),(39,0),(40,1),(100,1),(199,1),(200,2),(279,2),(280,2),(999,2),(1,0)] {assert_eq!(unsafe{redux_decode_seek(handle,ms)},0,"seek {ms}");assert_eq!(unsafe{redux_decode_next(handle)},1,"decode {ms}");assert_eq!(unsafe{redux_decode_info(handle,3)},times[index]/1000);assert_eq!(unsafe{redux_decode_info(handle,22)},durations[index]/1000);assert_eq!(unsafe{redux_decode_info(handle,16)},i64::from(index==0));let length=unsafe{redux_decode_size(handle)} as usize;assert_eq!(length,size);let ptr=unsafe{redux_decode_data(handle)} as *const u8;assert!(!ptr.is_null());let pixels=unsafe{std::slice::from_raw_parts(ptr,length)};assert_eq!(pixels,&expected[index*size..(index+1)*size],"seek {ms}");}
    drop(_guard);
    rows[2][3]=40_000;rows[2][4]=40_000;
    let duplicate=unsafe{redux_decode_open_indexed(params.as_ptr() as u64,cancel.0.raw,0)};assert_ne!(duplicate,0);assert_eq!(unsafe{redux_decode_info(duplicate,27)},1);
    assert_eq!(unsafe{redux_decode_seek(duplicate,40)},0);assert_eq!(unsafe{redux_decode_next(duplicate)},1);assert_eq!(unsafe{redux_decode_info(duplicate,22)},80);
    let ptr=unsafe{redux_decode_data(duplicate)} as *const u8;assert!(!ptr.is_null());assert_eq!(unsafe{std::slice::from_raw_parts(ptr,size)},&expected[2*size..3*size]);unsafe{redux_decode_close(duplicate)};
    rows[1][3]=i64::MIN;rows[1][4]=i64::MIN;
    let missing=unsafe{redux_decode_open_indexed(params.as_ptr() as u64,cancel.0.raw,0)};assert_ne!(missing,0);assert_eq!(unsafe{redux_decode_info(missing,27)},0);unsafe{redux_decode_close(missing)};
    rows[1][3]=40_000;rows[1][4]=40_000;params[4]=50_000;
    let origin=unsafe{redux_decode_open_indexed(params.as_ptr() as u64,cancel.0.raw,0)};assert_ne!(origin,0);assert_eq!(unsafe{redux_decode_info(origin,27)},0);unsafe{redux_decode_close(origin)};
    params[4]=0;stream[19]=1000;let fallback=unsafe{redux_decode_open_indexed(params.as_ptr() as u64,cancel.0.raw,0)};assert_ne!(fallback,0);assert_eq!(unsafe{redux_decode_info(fallback,27)},0);unsafe{redux_decode_close(fallback)};
}
