// Additional coordinator-only verification. No windows and no audio output.
#[cfg(test)]
mod independent_uhd {
    use super::*;
    use std::io::Read;
    #[test]
    fn raw_uhd_host_sample() {
        let path=std::env::var("REDUX_UHD_INPUT").unwrap();
        let refs=std::path::PathBuf::from(std::env::var_os("REDUX_UHD_REFERENCE").unwrap());
        for hardware in [false,true] {
            let mut d=Decoder::open_media(&path,&Cancel::default(),hardware).unwrap();
            d.set_raw_video_enabled(true);
            eprintln!("UHD route: direct={} hardware_requested={hardware}",d.direct_reader());
            for pass in [0,1] {
                if pass==1{d.seek(0).unwrap();assert!(d.take_raw_video_frame().is_none())}
                let mut reference=std::fs::File::open(refs.join(if hardware{"p010le.ref"}else{"yuv420p10le.ref"})).unwrap();
                let mut audio=0;
                let mut i=0;
                for _ in 0..256 {
                    let Some(frame)=d.next_frame().unwrap() else{break};
                    match frame {
                        Frame::Video{width,height,bgra,timestamp_ms}=>{
                            assert_eq!((width,height,bgra.len()),(3840,2160,3840*2160*4));
                            let raw=d.take_raw_video_frame().expect("missing raw output");
                            assert!((timestamp_ms-[0i64,42,83,125][i]).abs()<=1);
                            assert!(raw.timestamp_known);
                            assert_eq!(timestamp_ms,raw.timestamp_ms);
                            let light=raw.content_light.as_ref().map(|v|v.max_cll);
                            eprintln!("UHD pass={pass} frame={i} hw={} downloaded={} fmt={} pts={timestamp_ms} siting={} light={light:?} matrix={} transfer={} dv={}",d.hardware_active(),raw.hardware_downloaded,raw.pixel_format,raw.chroma_location,raw.color_matrix,raw.color_transfer,raw.dolby_vision);
                            assert_eq!((raw.color_primaries,raw.color_matrix,raw.color_transfer,raw.bit_depth,raw.chroma_location),(9,9,16,10,3));
                            assert!(raw.mastering.is_some());assert_eq!(light,Some(1051));
                            assert_eq!(raw.hardware_downloaded,hardware);
                            assert_eq!(d.hardware_active(),hardware);
                            assert_eq!(raw.planes.iter().map(|p|p.data.len()).sum::<usize>(),3840*2160*3);
                            let mut buf=[0u8;32768];
                            for plane in &raw.planes {
                                for chunk in plane.data.chunks(buf.len()){
                                    reference.read_exact(&mut buf[..chunk.len()]).unwrap();
                                    if let Some(off)=chunk.iter().zip(&buf).position(|(x,y)|x!=y){panic!("UHD mismatch channel sample at byte {off} of block, got {} expected {}",chunk[off],buf[off]);}
                                }
                            }
                            i+=1;if i==4{break;}
                        }
                        Frame::Audio{samples,..}=>{assert!(samples.iter().all(|s|s.is_finite()));audio+=samples.len();}
                        Frame::Subtitle(_)=>{}
                    }
                }
                eprintln!("UHD checked {i} frames, {audio} interleaved decoded PCM samples");
                assert_eq!(i,4);
                assert!(audio>0);
            }
        }
    }
}
