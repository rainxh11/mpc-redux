//! Owned state for preflighted FLI/FLC 8-bit video packets.
unsafe extern "C" {
    fn redux_flic_decode_frame(packet:*const u8,packet_len:usize,width:u32,height:u32,depth:u32,palette:*mut u8,palette_len:usize,raster:*mut u8,raster_len:usize,output:*mut u8,output_len:usize)->u32;
}

/// All indexed packets are preflighted before this decoder is returned. Frames
/// are owned so playback and replay use exactly the validated bytes.
pub struct Decoder {
    width:u32, height:u32, depth:u32, packets:Vec<Vec<u8>>, position:usize,
    palette:Vec<u8>, raster:Vec<u8>, bgra:Vec<u8>,
}
impl Decoder {
    pub fn new(width:u32,height:u32,depth:u32,packets:Vec<Vec<u8>>)->Result<Self,String>{
        if !matches!(depth,8|15|16) || width==0 || height==0 || width>8192 || height>8192 {return Err("Unsupported FLIC dimensions or bit depth".into())}
        let pixels=(width as usize).checked_mul(height as usize).filter(|n|*n<=33_554_432).ok_or("FLIC dimensions are too large")?;
        if packets.is_empty() || packets.len()>500_000 {return Err("Invalid FLIC frame count".into())}
        let bytes=packets.iter().try_fold(0usize,|n,p|n.checked_add(p.len())).filter(|n|*n<=256*1024*1024).ok_or("FLIC packet data is too large")?;
        if bytes==0{return Err("No FLIC packets".into())}
        let raster_size=pixels*if depth==8{1}else{2};
        let mut d=Self{width,height,depth,packets,position:0,palette:vec![0;768],raster:vec![0;raster_size],bgra:vec![0;pixels*4]};
        for index in 0..d.packets.len(){d.decode(index).map_err(|_|format!("Unsupported or malformed FLIC frame {index}"))?;}
        d.reset();Ok(d)
    }
    fn decode(&mut self,index:usize)->Result<(),String>{
        let p=&self.packets[index];
        let ok=unsafe{redux_flic_decode_frame(p.as_ptr(),p.len(),self.width,self.height,self.depth,self.palette.as_mut_ptr(),self.palette.len(),self.raster.as_mut_ptr(),self.raster.len(),self.bgra.as_mut_ptr(),self.bgra.len())};
        if ok==1 {Ok(())}else{Err("Unsupported or malformed FLIC frame".into())}
    }
    pub fn reset(&mut self){self.palette.fill(0);self.raster.fill(0);self.bgra.fill(0);self.position=0;}
    pub fn next_frame(&mut self)->Result<Option<&[u8]>,String>{
        if self.position==self.packets.len(){return Ok(None)}
        self.decode(self.position)?;self.position+=1;Ok(Some(&self.bgra))
    }
    /// Seek to a frame by replaying all prior deltas from the initial state.
    pub fn seek_frame(&mut self,index:usize)->Result<&[u8],String>{
        if index>=self.packets.len(){return Err("FLIC seek is out of range".into())}
        self.reset();for i in 0..=index {self.decode(i)?;}self.position=index+1;Ok(&self.bgra)
    }
    pub fn frame_count(&self)->usize{self.packets.len()}
}

#[cfg(test)] mod tests {
    use super::*;use std::{fs,process::Command};
    fn chunk(kind:u16,payload:&[u8])->Vec<u8>{let mut d=payload.to_vec();if d.len()%2!=0{d.push(0)}let mut out=((d.len()+6) as u32).to_le_bytes().to_vec();out.extend(kind.to_le_bytes());out.extend(d);out}
    fn frame(chunks:Vec<Vec<u8>>)->Vec<u8>{let n=chunks.len();let chunks=chunks.concat();let mut f=((chunks.len()+16) as u32).to_le_bytes().to_vec();f.extend(0xf1fau16.to_le_bytes());f.extend((n as u16).to_le_bytes());f.extend([0;8]);f.extend(chunks);f}
    fn samples(six_bit:bool)->Vec<Vec<u8>>{
        let max=if six_bit {63}else{255};let mid=if six_bit {31}else{130};let low=if six_bit {15}else{61};let pal=[1,0,0,4,0,0,0,max,0,0,0,mid,0,0,0,low];
        vec![frame(vec![chunk(if six_bit{11}else{4},&pal),chunk(16,&[0,1,2,3,0,1,2,3,0,1,2,3])]),
             frame(vec![chunk(if six_bit{11}else{4},&[1,0,2,1,max,max,0])]),
             frame(vec![chunk(12,&[1,0,1,0,2,0,2,3,1,0,254,2])]),
             frame(vec![chunk(15,&[1,252,1,2,3,0,1,4,2,1,4,3])]),
             frame(vec![chunk(7,&[1,0,255,255,2,0,0,1,1,2,0,255,2,3])]),
             frame(vec![chunk(13,&[])])]
    }
    fn file(frames:&[Vec<u8>],six_bit:bool)->Vec<u8>{let mut h=vec![0;128];let len=128+frames.iter().map(Vec::len).sum::<usize>();h[..4].copy_from_slice(&(len as u32).to_le_bytes());h[4..6].copy_from_slice(&(if six_bit{0xaf11u16}else{0xaf12}).to_le_bytes());h[6..8].copy_from_slice(&(frames.len() as u16).to_le_bytes());h[8..10].copy_from_slice(&4u16.to_le_bytes());h[10..12].copy_from_slice(&3u16.to_le_bytes());h[12..14].copy_from_slice(&8u16.to_le_bytes());h[16..20].copy_from_slice(&40u32.to_le_bytes());for p in frames{h.extend(p)}h}
    #[test] #[ignore = "requires REDUX_TEST_FFMPEG"]
    fn generated_fli_and_flc_match_pinned_decoder_and_replay(){
        let _blood=crate::BloodThread::enter().unwrap();let temp=tempfile::tempdir().unwrap();
        for six_bit in [false,true] {
            let packets=samples(six_bit);let media=file(&packets,six_bit);let index=crate::demux_legacy::direct(&media).expect("Blood FLIC demux");assert_eq!(index.index.packets.len(),packets.len());let indexed:Vec<Vec<u8>>=index.index.packets.iter().map(|p|media[p.offset..p.offset+p.size].to_vec()).collect();assert_eq!(indexed,packets);let source=temp.path().join(if six_bit{"fixture.fli"}else{"fixture.flc"});let out=temp.path().join("reference.bgra");fs::write(&source,media).unwrap();
            let r=Command::new(std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG")).args(["-nostdin","-loglevel","error","-i"]).arg(&source).args(["-f","rawvideo","-pix_fmt","bgra","-vsync","0","-threads","1","-y"]).arg(&out).output().unwrap();assert!(r.status.success(),"{}",String::from_utf8_lossy(&r.stderr));let expected=fs::read(out).unwrap();assert_eq!(expected.len(),packets.len()*48);
            let mut decoder=Decoder::new(4,3,8,indexed).unwrap();assert_eq!(decoder.frame_count(),6);
            for expected in expected.chunks_exact(48){assert_eq!(decoder.next_frame().unwrap().unwrap(),expected)}assert!(decoder.next_frame().unwrap().is_none());
            for i in [3,0,5,1,4,2] {assert_eq!(decoder.seek_frame(i).unwrap(),&expected[i*48..(i+1)*48]);}assert!(decoder.seek_frame(6).is_err());
        }
    }
    #[test] #[ignore = "requires REDUX_TEST_FFMPEG"]
    fn odd_width_copy_and_ss2_literal_match_pinned_decoder(){
        let _blood=crate::BloodThread::enter().unwrap();
        let palette=[1,0,0,4,0,0,0,255,0,0,0,255,0,0,0,255];
        let copy=chunk(16,&[0,1,2,3,1,0,0,0,0,1,2,3,1,0,0,0,0,1,2,3,1,0,0,0]);
        let packets=vec![frame(vec![chunk(4,&palette),copy]),
            frame(vec![chunk(7,&[1,0,255,255,1,0,0,2,1,2,3,0])])];
        let mut media=file(&packets,false);media[8..10].copy_from_slice(&5u16.to_le_bytes());let index=crate::demux_legacy::direct(&media).unwrap();let indexed:Vec<Vec<u8>>=index.index.packets.iter().map(|p|media[p.offset..p.offset+p.size].to_vec()).collect();assert_eq!(indexed,packets);
        let temp=tempfile::tempdir().unwrap();let src=temp.path().join("odd.flc");let out=temp.path().join("odd.bgra");fs::write(&src,media).unwrap();let r=Command::new(std::env::var_os("REDUX_TEST_FFMPEG").unwrap()).args(["-nostdin","-loglevel","error","-i"]).arg(src).args(["-f","rawvideo","-pix_fmt","bgra","-vsync","0","-threads","1","-y"]).arg(&out).output().unwrap();assert!(r.status.success(),"{}",String::from_utf8_lossy(&r.stderr));let reference=fs::read(out).unwrap();assert_eq!(reference.len(),120);
        let mut d=Decoder::new(5,3,8,indexed).unwrap();for expected in reference.chunks_exact(60){assert_eq!(d.next_frame().unwrap().unwrap(),expected)}
    }
    #[test] fn rejects_unsupported_and_invalid_packets_before_playback(){
        let _blood=crate::BloodThread::enter().unwrap();let frames=samples(false);assert!(Decoder::new(4,3,16,frames.clone()).is_err());assert!(Decoder::new(0,3,8,frames.clone()).is_err());let mut last_pixel=frames.clone();last_pixel.push(frame(vec![chunk(7,&[1,0,3,128,0,0])]));assert!(Decoder::new(4,3,8,last_pixel).is_err());let mut bad=frames.clone();bad.push(frame(vec![chunk(99,&[])]));assert!(Decoder::new(4,3,8,bad).is_err());let mut short=frames;short[1].pop();assert!(Decoder::new(4,3,8,short).is_err());
        let mut pal=vec![5;768];let mut raster=vec![6;12];let mut out=vec![7;48];let invalid=frame(vec![chunk(16,&[1]),chunk(13,&[])]);let r=unsafe{redux_flic_decode_frame(invalid.as_ptr(),invalid.len(),4,3,8,pal.as_mut_ptr(),pal.len(),raster.as_mut_ptr(),raster.len(),out.as_mut_ptr(),out.len())};assert_eq!(r,0);assert!(pal.iter().all(|b|*b==5));assert!(raster.iter().all(|b|*b==6));assert!(out.iter().all(|b|*b==7));
    }

    #[test] #[ignore = "requires REDUX_TEST_FFMPEG"]
    fn native_flic_open_seek_end_and_fallback_match_ffmpeg() {
        let _blood=crate::BloodThread::enter().unwrap();let temp=tempfile::tempdir().unwrap();
        for six_bit in [false,true] {
            let packets=samples(six_bit);let media=file(&packets,six_bit);let source=temp.path().join(if six_bit {"native.fli"} else {"native.flc"});let reference=temp.path().join("ref.bgra");fs::write(&source,&media).unwrap();
            let r=Command::new(std::env::var_os("REDUX_TEST_FFMPEG").unwrap()).args(["-nostdin","-loglevel","error","-i"]).arg(&source).args(["-f","rawvideo","-pix_fmt","bgra","-vsync","0","-threads","1","-y"]).arg(&reference).output().unwrap();assert!(r.status.success(),"{}",String::from_utf8_lossy(&r.stderr));let expected=fs::read(reference).unwrap();
            let cancel=crate::decode::Cancel::default();let mut d=crate::decode::Decoder::open_media(source.to_str().unwrap(),&cancel,false).unwrap();assert!(d.direct_reader());assert_eq!(d.native_video(),Some("Blood FLIC"));assert!(d.seekable());
            let mut times=Vec::new();let mut images=Vec::new();while let Some(f)=d.next_frame().unwrap(){if let crate::decode::Frame::Video{timestamp_ms,bgra,..}=f {times.push(timestamp_ms);images.push(bgra)}}assert_eq!(images.len(),packets.len());assert_eq!(images.concat(),expected);
            for (i,&ts) in times.iter().enumerate(){let numerator=if six_bit {40_000} else {40};let denominator=if six_bit {70} else {1};assert!((ts-(i as i64*numerator+denominator/2)/denominator).abs()<=1,"time {i}: {ts}");}
            assert_eq!(d.keyframes(),vec![0]);
            for index in [4,1,5,0] {d.seek(times[index]).unwrap();let mut got=Vec::new();while let Some(f)=d.next_frame().unwrap(){if let crate::decode::Frame::Video{timestamp_ms,bgra,..}=f {got.push((timestamp_ms,bgra))}}assert_eq!(got.len(),images.len()-index);for (i,(ts,p)) in got.iter().enumerate(){assert_eq!(*ts,times[index+i]);assert_eq!(p,&images[index+i]);}}
            d.select_track(crate::decode::TrackKind::Video,Some(0)).unwrap();d.seek(0).unwrap();assert_eq!(d.native_video(),Some("Blood FLIC"));assert!(d.next_frame().unwrap().is_some());cancel.cancel();assert!(d.next_frame().is_err());
            let accelerated=crate::decode::Cancel::default();let mut hardware=crate::decode::Decoder::open_media(source.to_str().unwrap(),&accelerated,true).unwrap();assert_eq!(hardware.native_video(),Some("Blood FLIC"));assert!(matches!(hardware.next_frame().unwrap(),Some(crate::decode::Frame::Video{..})));assert!(!hardware.hardware_active());
            let cancelled=crate::decode::Cancel::default();cancelled.cancel();assert!(crate::decode::Decoder::open_media(source.to_str().unwrap(),&cancelled,false).is_err());
            let mut unsupported=samples(six_bit);unsupported.push(frame(vec![chunk(7,&[1,0,3,128,0,0])]));let bad=temp.path().join(if six_bit {"fallback.fli"} else {"fallback.flc"});fs::write(&bad,file(&unsupported,six_bit)).unwrap();let token=crate::decode::Cancel::default();let mut fallback=crate::decode::Decoder::open_media(bad.to_str().unwrap(),&token,false).unwrap();assert!(fallback.direct_reader());assert_eq!(fallback.native_video(),None);assert!(fallback.next_frame().unwrap().is_some());
        }
    }

    #[test] fn native_flic_local_open_honors_concurrent_cancellation() {
        use std::{sync::mpsc,thread,time::Duration};
        let temp=tempfile::tempdir().unwrap();let mut packets=samples(false);let repeated=frame(vec![chunk(13,&[])]);packets.extend(std::iter::repeat_n(repeated,30_000));let path=temp.path().join("long.flc");fs::write(&path,file(&packets,false)).unwrap();
        let cancel=crate::decode::Cancel::default();let worker_cancel=cancel.clone();let (started_tx,started_rx)=mpsc::channel();let (done_tx,done_rx)=mpsc::channel();
        // Do not assume that preflighting small frames takes at least 20ms.
        // If the open wins the race, the first read after the cancellation
        // barrier has to observe the same one-shot token.
        let (resume_tx,resume_rx)=mpsc::channel();
        let worker=thread::spawn(move||{
            let _blood=crate::BloodThread::enter().unwrap();
            let name=path.to_str().unwrap();
            let validated=crate::decode::Decoder::open_media(name,&Default::default(),false).unwrap();
            assert_eq!(validated.native_video(),Some("Blood FLIC"));
            drop(validated);
            started_tx.send(()).unwrap();
            let opened=crate::decode::Decoder::open_media(name,&worker_cancel,false);
            resume_rx.recv_timeout(Duration::from_secs(10)).unwrap();
            let result=opened.and_then(|mut decoder| decoder.next_frame().map(|_|()));
            done_tx.send(result).unwrap();
        });
        started_rx.recv_timeout(Duration::from_secs(10)).unwrap();
        cancel.cancel();
        resume_tx.send(()).unwrap();
        let error=done_rx.recv_timeout(Duration::from_secs(5)).expect("local open ignored cancellation").unwrap_err();
        assert!(error.to_ascii_lowercase().contains("cancel"),"unexpected error: {error}");
        worker.join().unwrap();
    }

    fn truecolor_packets(width:u16)->Vec<Vec<u8>> {
        fn words(values:&[u16])->Vec<u8>{values.iter().flat_map(|v|v.to_le_bytes()).collect()}
        let colors=[0u16,0xf800,0x07e0,0xffff,0x1234,0x7fff];let stride=((width as usize+1)/2)*2;
        let mut copy=Vec::new();for y in 0..3 {for x in 0..stride {copy.extend((if x < width as usize {colors[(x+y)%colors.len()]} else {0u16}).to_le_bytes())}}
        let mut brun=Vec::new();for y in 0..3 {brun.push(1);if y==1 {brun.push((0u8).wrapping_sub(width as u8));for x in 0..width {brun.extend(colors[x as usize%colors.len()].to_le_bytes())}} else {brun.push(width as u8);brun.extend(colors[(y+1)%colors.len()].to_le_bytes())}}
        let delta=[2,0,1,0,1,2,31,0,0,124,255,255,1,0,1,254,224,3];
        let delta2=[1,0,1,0,0,1,52,18];
        let mut bytes_brun=Vec::new();for y in 0..3 {bytes_brun.push(1);bytes_brun.push((0u8).wrapping_sub((width*2) as u8));for x in 0..width {bytes_brun.extend(colors[(x as usize+y)%colors.len()].to_le_bytes())}}
        let _=words(&colors);
        vec![frame(vec![chunk(26,&copy)]),frame(vec![chunk(25,&brun)]),frame(vec![chunk(27,&delta)]),frame(vec![chunk(7,&delta2)]),frame(vec![chunk(16,&copy)]),frame(vec![chunk(15,&bytes_brun)]),frame(vec![chunk(13,&[])])]
    }
    #[test] #[ignore = "requires REDUX_TEST_FFMPEG"]
    fn truecolor_direct_frames_and_replay_match_pinned_ffmpeg(){
        let _blood=crate::BloodThread::enter().unwrap();let temp=tempfile::tempdir().unwrap();
        for depth in [15u16,16] {for width in [4u16,5] {
            let packets=truecolor_packets(width);let mut media=file(&packets,false);media[8..10].copy_from_slice(&width.to_le_bytes());media[12..14].copy_from_slice(&depth.to_le_bytes());let source=temp.path().join(format!("true-{depth}-{width}.flc"));let output=temp.path().join("true-reference.bgra");fs::write(&source,&media).unwrap();
            let r=Command::new(std::env::var_os("REDUX_TEST_FFMPEG").unwrap()).args(["-nostdin","-loglevel","error","-i"]).arg(&source).args(["-f","rawvideo","-pix_fmt","bgra","-vsync","0","-threads","1","-y"]).arg(&output).output().unwrap();assert!(r.status.success(),"{}",String::from_utf8_lossy(&r.stderr));let reference=fs::read(output).unwrap();let size=width as usize*3*4;assert_eq!(reference.len(),packets.len()*size);
            let mut raw=Decoder::new(width as u32,3,depth as u32,packets.clone()).unwrap();for (i,expected) in reference.chunks_exact(size).enumerate(){assert_eq!(raw.next_frame().unwrap().unwrap(),expected,"direct depth={depth} width={width} frame={i}")}for i in [5,0,6,2]{assert_eq!(raw.seek_frame(i).unwrap(),&reference[i*size..(i+1)*size])}
            let cancel=crate::decode::Cancel::default();let mut native=crate::decode::Decoder::open_media(source.to_str().unwrap(),&cancel,false).unwrap();assert!(native.direct_reader(),"depth {depth}");assert_eq!(native.native_video(),Some("Blood FLIC"));
            let mut got=Vec::new();let mut times=Vec::new();while let Some(f)=native.next_frame().unwrap(){if let crate::decode::Frame::Video{timestamp_ms,bgra,..}=f{times.push(timestamp_ms);got.extend(bgra)}}assert_eq!(got,reference,"native depth={depth} width={width}");{assert_eq!(native.keyframes(),vec![0]);native.seek(times[4]).unwrap();let mut replay=Vec::new();while let Some(f)=native.next_frame().unwrap(){if let crate::decode::Frame::Video{bgra,..}=f{replay.extend(bgra)}}assert_eq!(replay,&reference[4*size..]);native.seek(0).unwrap();assert!(native.next_frame().unwrap().is_some());cancel.cancel();assert!(native.next_frame().is_err());
                let mut unsupported=packets.clone();unsupported.push(frame(vec![chunk(12,&[0,0,0,0])]));let mut bad=file(&unsupported,false);bad[8..10].copy_from_slice(&width.to_le_bytes());bad[12..14].copy_from_slice(&depth.to_le_bytes());let path=temp.path().join("true-fallback.flc");fs::write(&path,bad).unwrap();let token=crate::decode::Cancel::default();let mut fallback=crate::decode::Decoder::open_media(path.to_str().unwrap(),&token,false).unwrap();assert_eq!(fallback.direct_reader(),depth==16);assert_eq!(fallback.native_video(),None);if let Some(crate::decode::Frame::Video{bgra,..})=fallback.next_frame().unwrap(){assert_eq!(bgra,&reference[..size])}else{panic!("fallback produced no frame")}
            }
        }}
    }
    #[test] fn truecolor_rejects_unsupported_without_mutation(){
        let _blood=crate::BloodThread::enter().unwrap();let frames=truecolor_packets(4);let mut invalid=frames.clone();invalid.push(frame(vec![chunk(27,&[1,0,3,128,0,0])]));assert!(Decoder::new(4,3,16,invalid).is_err());
        let mut palette=vec![3;768];let mut raster=vec![4;24];let mut output=vec![5;48];let p=frame(vec![chunk(26,&[0,0])]);let r=unsafe{redux_flic_decode_frame(p.as_ptr(),p.len(),4,3,16,palette.as_mut_ptr(),palette.len(),raster.as_mut_ptr(),raster.len(),output.as_mut_ptr(),output.len())};assert_eq!(r,0);assert!(palette.iter().all(|&x|x==3));assert!(raster.iter().all(|&x|x==4));assert!(output.iter().all(|&x|x==5));
    }

    #[test] #[ignore = "requires REDUX_TEST_FFMPEG"]
    fn truecolor_all_rgb555_values_match_pinned_ffmpeg(){
        let _blood=crate::BloodThread::enter().unwrap();let mut packets=Vec::new();for high in [0u16,0x8000] {let mut pixels=Vec::new();for color in 0..32768u16 {pixels.extend((color|high).to_le_bytes())}packets.push(frame(vec![chunk(26,&pixels)]));}
        for depth in [15u16,16] {let mut media=file(&packets,false);media[8..10].copy_from_slice(&256u16.to_le_bytes());media[10..12].copy_from_slice(&128u16.to_le_bytes());media[12..14].copy_from_slice(&depth.to_le_bytes());let temp=tempfile::tempdir().unwrap();let src=temp.path().join("rgb555.flc");let out=temp.path().join("rgb555.raw");fs::write(&src,media).unwrap();let r=Command::new(std::env::var_os("REDUX_TEST_FFMPEG").unwrap()).args(["-nostdin","-loglevel","error","-i"]).arg(&src).args(["-f","rawvideo","-pix_fmt","bgra","-vsync","0","-threads","1","-y"]).arg(&out).output().unwrap();assert!(r.status.success(),"{}",String::from_utf8_lossy(&r.stderr));let reference=fs::read(out).unwrap();let size=256*128*4;assert_eq!(reference.len(),2*size);
        let mut direct=Decoder::new(256,128,depth as u32,packets.clone()).unwrap();for (i,expected) in reference.chunks_exact(size).enumerate(){assert_eq!(direct.next_frame().unwrap().unwrap(),expected,"rgb555 frame {i}")}
        let cancel=crate::decode::Cancel::default();let mut decoder=crate::decode::Decoder::open_media(src.to_str().unwrap(),&cancel,false).unwrap();assert_eq!(decoder.native_video(),Some("Blood FLIC"));let mut actual=Vec::new();while let Some(f)=decoder.next_frame().unwrap(){if let crate::decode::Frame::Video{bgra,..}=f{actual.extend(bgra)}}assert_eq!(actual,reference);
        }
    }

    #[test] #[ignore = "requires REDUX_TEST_FFMPEG"]
    fn fli_15_direct_matches_ffmpeg_and_rejects_unsupported_layouts(){
        let _blood=crate::BloodThread::enter().unwrap();let temp=tempfile::tempdir().unwrap();let packets=truecolor_packets(4);let mut media=file(&packets,true);media[12..14].copy_from_slice(&15u16.to_le_bytes());let src=temp.path().join("rgb555.fli");let out=temp.path().join("rgb555.bgra");fs::write(&src,&media).unwrap();
        let index=crate::demux_legacy::direct(&media).unwrap();assert_eq!(index.index.packets.len(),packets.len());assert_eq!(index.streams[0].extradata,media[..128]);
        let ff=Command::new(std::env::var_os("REDUX_TEST_FFMPEG").unwrap()).args(["-nostdin","-loglevel","error","-i"]).arg(&src).args(["-f","rawvideo","-pix_fmt","bgra","-vsync","0","-threads","1","-y"]).arg(&out).output().unwrap();assert!(ff.status.success(),"{}",String::from_utf8_lossy(&ff.stderr));let reference=fs::read(out).unwrap();
        let cancel=crate::decode::Cancel::default();let mut d=crate::decode::Decoder::open_media(src.to_str().unwrap(),&cancel,false).unwrap();assert!(d.direct_reader());assert_eq!(d.native_video(),Some("Blood FLIC"));let mut bytes=Vec::new();let mut times=Vec::new();while let Some(f)=d.next_frame().unwrap(){if let crate::decode::Frame::Video{timestamp_ms,bgra,..}=f{times.push(timestamp_ms);bytes.extend(bgra)}}assert_eq!(bytes,reference);for (i,pts) in times.iter().enumerate(){assert!((*pts-(i as i64*40_000+35)/70).abs()<=1)}assert_eq!(d.keyframes(),vec![0]);d.seek(times[4]).unwrap();let mut replay=Vec::new();while let Some(f)=d.next_frame().unwrap(){if let crate::decode::Frame::Video{bgra,..}=f{replay.extend(bgra)}}assert_eq!(replay,&reference[4*48..]);

        let mut prefixed=media[..128].to_vec();let mut prefix=vec![0u8;16];prefix[..4].copy_from_slice(&16u32.to_le_bytes());prefix[4..6].copy_from_slice(&0xf100u16.to_le_bytes());prefixed.extend(prefix);prefixed.extend(&media[128..]);prefixed.extend(&packets[0]);let length=prefixed.len() as u32;prefixed[..4].copy_from_slice(&length.to_le_bytes());let indexed=crate::demux_legacy::direct(&prefixed).unwrap();assert_eq!(indexed.index.packets.len(),packets.len()+1);assert!(indexed.index.packets[0].key);assert!(!indexed.index.packets.last().unwrap().key);
        let prefixed_path=temp.path().join("prefix-ring.fli");let prefixed_out=temp.path().join("prefix-ring.bgra");fs::write(&prefixed_path,prefixed).unwrap();let ff=Command::new(std::env::var_os("REDUX_TEST_FFMPEG").unwrap()).args(["-nostdin","-loglevel","error","-i"]).arg(&prefixed_path).args(["-f","rawvideo","-pix_fmt","bgra","-vsync","0","-threads","1","-y"]).arg(&prefixed_out).output().unwrap();assert!(ff.status.success(),"{}",String::from_utf8_lossy(&ff.stderr));let expected_ring=fs::read(prefixed_out).unwrap();let t=crate::decode::Cancel::default();let mut ring=crate::decode::Decoder::open_media(prefixed_path.to_str().unwrap(),&t,false).unwrap();assert_eq!(ring.native_video(),Some("Blood FLIC"));let mut actual_ring=Vec::new();while let Some(f)=ring.next_frame().unwrap(){if let crate::decode::Frame::Video{bgra,..}=f{actual_ring.extend(bgra)}}assert_eq!(actual_ring,expected_ring);
        let mut unsupported=packets.clone();unsupported.push(frame(vec![chunk(27,&[1,0,3,128,0,0])]));let mut bad=file(&unsupported,true);bad[12..14].copy_from_slice(&15u16.to_le_bytes());assert!(crate::demux_legacy::parse(&bad).is_none());assert!(crate::demux_legacy::direct(&bad).is_none());let path=temp.path().join("unsupported.fli");fs::write(&path,&bad).unwrap();let t=crate::decode::Cancel::default();let mut fallback=crate::decode::Decoder::open_media(path.to_str().unwrap(),&t,false).unwrap();assert!(!fallback.direct_reader());assert_eq!(fallback.native_video(),None);assert!(fallback.next_frame().unwrap().is_some());
        let mut broken=packets.clone();broken.push(frame(vec![chunk(26,&[0,0])]));let mut bad=file(&broken,true);bad[12..14].copy_from_slice(&15u16.to_le_bytes());assert!(crate::demux_legacy::parse(&bad).is_none());assert!(crate::demux_legacy::direct(&bad).is_none());let bad_path=temp.path().join("malformed.fli");fs::write(&bad_path,bad).unwrap();let token=crate::decode::Cancel::default();let mut rejected=crate::decode::Decoder::open_media(bad_path.to_str().unwrap(),&token,false).unwrap();assert!(!rejected.direct_reader());assert_eq!(rejected.native_video(),None);if let Some(crate::decode::Frame::Video{bgra,..})=rejected.next_frame().unwrap(){assert_eq!(bgra,&reference[..48])}else{panic!("fallback lost the first valid frame")};
        let mut oversized=media.clone();oversized[8..10].copy_from_slice(&8193u16.to_le_bytes());assert!(crate::demux_legacy::parse(&oversized).is_none());
    }
}
