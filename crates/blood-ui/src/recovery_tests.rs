//! Exercise the same handover used on a hardware send/receive/download error.
//! Asking the real decoder to hand over avoids provoking a real device loss.
use super::*;

unsafe extern "C" {
    fn redux_decode_software(handle: u64) -> i32;
}

#[test]
#[ignore = "requires REDUX_TEST_FFMPEG and uses D3D11VA in the accelerated run"]
fn software_handover_preserves_delayed_video_and_audio() {
    let _rt = crate::BloodThread::enter().unwrap();
    let clip = crate::fixtures::Media::new("handover.mp4", &[
        "-f","lavfi","-i","testsrc2=size=320x240:rate=30:duration=2",
        "-f","lavfi","-i","sine=frequency=707:sample_rate=48000:duration=2",
        "-c:v","libx264","-pix_fmt","yuv420p","-bf","3","-g","15","-sc_threshold","0",
        "-c:a","aac",
    ]);
    let name = clip.0.to_str().unwrap();
    let accelerated = std::env::var("REDUX_EXPECT_D3D11VA").as_deref() == Ok("1");
    let cancel = Cancel::default();
    for indexed in [true,false] {
        let open = |hardware| {
            if indexed { Decoder::open_media(name,&cancel,hardware).unwrap() }
            else { Decoder::open_options(name,&cancel,hardware).unwrap() }
        };
        let mut reference = open(false);
        assert_eq!(reference.direct_reader(),indexed);
        let mut video = Vec::new();
        let mut audio = Vec::new();
        while let Some(frame) = reference.next_frame().unwrap() {
            match frame {
                Frame::Video{timestamp_ms,bgra,..} => video.push((timestamp_ms,bgra)),
                Frame::Audio{timestamp_ms,samples} => audio.push((timestamp_ms,samples)),
                _ => unreachable!(),
            }
        }
        assert_eq!(video.len(),60);
        assert!(!audio.is_empty());
        for at in [1,14,15,16,27,59] {
            let mut decoder = open(true);
            let (mut v,mut a)=(0,0);
            while let Some(frame)=decoder.next_frame().unwrap() {
                match frame {
                    Frame::Video{timestamp_ms,bgra,..} => {
                        assert_eq!(video[v].0,timestamp_ms,"{indexed} at {at}, picture {v}");
                        if v >= at {
                            assert!(!decoder.hardware_active());
                            assert!(bgra == video[v].1, "software output differs on picture {v} after switch {at}");
                        }
                        v+=1;
                        if v==at {
                            assert_eq!(decoder.hardware_active(),accelerated);
                            assert_eq!(unsafe{redux_decode_software(decoder.handle)},i32::from(accelerated));
                            assert!(!decoder.hardware_active());
                            assert_eq!(unsafe{redux_decode_software(decoder.handle)},0);
                        }
                    }
                    Frame::Audio{timestamp_ms,samples} => {
                        assert_eq!(audio[a].0,timestamp_ms);
                        assert!(samples == audio[a].1, "audio changed at {a} after switch {at}");
                        a+=1;
                    }
                    _ => unreachable!(),
                }
            }
            assert_eq!((v,a),(video.len(),audio.len()));
            decoder.seek(0).unwrap();
            let first=std::iter::from_fn(|| decoder.next_frame().unwrap()).find_map(|frame| {
                if let Frame::Video{timestamp_ms,..}=frame { Some(timestamp_ms) } else { None }
            });
            assert_eq!(first,Some(0));
            assert!(!decoder.hardware_active());
        }
    }
}
