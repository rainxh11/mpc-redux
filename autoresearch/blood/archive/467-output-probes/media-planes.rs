// Additional coordinator-only validation for exact planes and frame lifetime.
#[cfg(test)]
mod independent_matrix {
    use super::*;
    fn one(fields:&[&str]) {
        let dir=std::path::PathBuf::from(std::env::var_os("REDUX_VERIFY_RAW").unwrap());
        let video=dir.join(fields[0]);
        let read=|k:usize|fields[k].parse::<usize>().unwrap();
        let (depth,w,h,count,hardware)=(read(2),read(3),read(4),read(5),read(6)>0);
        let name=video.file_stem().unwrap().to_str().unwrap();
        let hdr=read(8)>0;
        let expected=std::fs::read(dir.join(format!("{}{}.ref",name,fields[7]))).unwrap();
        let size=expected.len()/count;
        assert_eq!(size*count,expected.len());
        let cancel=Cancel::default();
        let mut d=Decoder::open_media(video.to_str().unwrap(),&cancel,hardware).unwrap();
        d.set_raw_video_enabled(true);
        eprintln!("READER {} {} direct={}",fields[0],fields[1],d.direct_reader());let mut saved=None;
        for pass in 0..2 {
            if pass>0 { d.seek(0).unwrap(); assert!(d.take_raw_video_frame().is_none()) }
            for frame in 0..count {
                let Some(Frame::Video{timestamp_ms,bgra,width,height})=d.next_frame().unwrap() else { panic!("missing picture at {frame}") };
                assert_eq!((width as usize,height as usize,bgra.len()),(w,h,w*h*4));
                assert_eq!(timestamp_ms,frame as i64*100);
                let raw=d.take_raw_video_frame().expect("missing planes on enabled decoder");
                assert_eq!(d.hardware_active(),hardware,"unconfirmed hardware route");
                assert_eq!(raw.hardware_downloaded,hardware,"inaccurate hardware provenance");
                assert_eq!((raw.width as usize,raw.height as usize,raw.bit_depth as usize),(w,h,depth));
                assert_eq!((raw.timestamp_ms,raw.timestamp_known,raw.interlaced),(timestamp_ms,true,false));
                assert_eq!(raw.pixel_format,fields[1]);
                if hdr {
                    assert_eq!((raw.color_transfer,raw.color_matrix,raw.color_primaries,raw.color_range,raw.chroma_location),(16,9,9,1,1));
                    let light=raw.content_light.as_ref().expect("HDR content light missing");
                    assert_eq!((light.max_cll,light.max_fall),(1000,400));
                    let md=raw.mastering.as_ref().expect("mastering display missing");
                    assert!(md.has_luminance && md.has_primaries);
                    assert_eq!(md.max_luminance.0 as i64,1000i64*md.max_luminance.1 as i64);
                }
                assert_eq!(raw.planes.len(),if hardware{2}else{3});
                let mut pos=0usize;
                for plane in &raw.planes {
                    let len=plane.row_bytes as usize*plane.height as usize;
                    assert_eq!(plane.data.len(),len);
                    let target=&expected[frame*size+pos..frame*size+pos+len];
                    if let Some(at)=plane.data.iter().zip(target).position(|(a,b)|a!=b){panic!("frame {frame} offset {}: got {} expected {}",pos+at,plane.data[at],target[at])}
                    pos+=len;
                }
                assert_eq!(pos,size);
                if pass==0 && frame==0 { saved=Some(raw); }
                assert!(d.take_raw_video_frame().is_none());
            }
            assert!(d.next_frame().unwrap().is_none());
        }
        let held:Vec<_>=saved.unwrap().planes.into_iter().flat_map(|p|p.data).collect();
        assert!(held==expected[..size],"stale retained raw frame");
        d.set_raw_video_enabled(false);
        d.seek(0).unwrap();
        assert!(matches!(d.next_frame().unwrap(),Some(Frame::Video{..})));
        assert!(d.take_raw_video_frame().is_none());
    }
    #[test] fn raw_matrix_peer() {
        let dir=std::path::PathBuf::from(std::env::var_os("REDUX_VERIFY_RAW").unwrap());
        let manifest=std::fs::read_to_string(dir.join("matrix.txt")).unwrap();
        let mut errors=0;
        let mut total=0;
        for line in manifest.lines(){
            let fields:Vec<_>=line.split('\t').collect();
            eprintln!("checking {} {}",fields[0],fields[1]);
            let pass=std::panic::catch_unwind(||one(&fields)).is_ok();
            eprintln!("RESULT {} {} {}",fields[0],fields[1],if pass{"PASS"}else{"FAIL"});
            if !pass{errors+=1;}
            total+=1;
        }
        assert_eq!(total,22);assert_eq!(errors,0);
    }
}
