use super::*;
#[test]
#[ignore = "requires pinned FFmpeg with lavfi and FFV1"]
fn raw_video_planes_match_lossless_reference_after_seeks() {
    let ffmpeg = std::env::var_os("REDUX_TEST_FFMPEG").unwrap();
    let path = std::env::temp_dir().join(format!("raw-planes-{}.mkv", std::process::id()));
    let input = path.with_extension("yuv");
    let frame_size = 64 * 48 * 3;
    let mut reference = Vec::new();
    for frame in 0..4 {
        for sample in 0..frame_size/2 {
            let value = ((sample * 37 + frame * 131) % 1024) as u16;
            reference.extend_from_slice(&value.to_le_bytes());
        }
    }
    std::fs::write(&input, &reference).unwrap();
    let status = std::process::Command::new(&ffmpeg).args(["-v", "error", "-f", "rawvideo", "-pixel_format", "yuv420p10le", "-video_size", "64x48", "-framerate", "4", "-i"]).arg(&input).args(["-c:v", "ffv1", "-y"]).arg(&path).status().unwrap();
    assert!(status.success());
    let mut decoder = Decoder::open_options(path.to_str().unwrap(), &Cancel::default(), false).unwrap();
    assert!(matches!(decoder.next_frame().unwrap(), Some(Frame::Video{..})));
    assert!(decoder.take_raw_video_frame().is_none());
    decoder.set_raw_video_enabled(true);
    for _ in 0..3 {
        decoder.seek(0).unwrap();
        for index in 0..4 {
            assert!(matches!(decoder.next_frame().unwrap(), Some(Frame::Video{..})));
            let mut too_small = [0u8; 4];
            unsafe {
                assert_eq!(redux_codec_raw_plane(decoder.handle, 3, 0, std::ptr::null_mut(), 0), -1);
                assert_eq!(redux_codec_raw_plane(decoder.handle, 0, 2, too_small.as_mut_ptr(), too_small.len()), -1);
            }
            let raw = decoder.take_raw_video_frame().unwrap();
            assert_eq!((raw.width, raw.height, raw.pixel_format.as_str(), raw.bit_depth), (64,48,"yuv420p10le",10));
            assert_eq!(raw.chroma_location, 0);
            assert!(!raw.dolby_vision);
            assert_eq!(raw.planes.iter().map(|p| (p.row_bytes,p.height)).collect::<Vec<_>>(), vec![(128,48),(64,24),(64,24)]);
            let joined = raw.planes.iter().flat_map(|p| p.data.iter().copied()).collect::<Vec<_>>();
            assert_eq!(joined, reference[index*frame_size..(index+1)*frame_size]);
            assert!(decoder.take_raw_video_frame().is_none());
        }
    }
    decoder.set_renderer_raw_video_enabled(true);
    decoder.seek(0).unwrap();
    assert!(matches!(decoder.next_frame().unwrap(), Some(Frame::Video{..})));
    assert!(decoder.take_raw_video_frame().is_none(), "SDR/unspecified frames must not be copied for the renderer");
    decoder.set_raw_video_enabled(true);
    decoder.seek(0).unwrap();
    assert!(matches!(decoder.next_frame().unwrap(), Some(Frame::Video{..})));
    assert!(decoder.take_raw_video_frame().is_some(), "generic opt-in must retain all supported raw formats");
    decoder.set_raw_video_enabled(false);
    decoder.seek(0).unwrap();
    assert!(matches!(decoder.next_frame().unwrap(), Some(Frame::Video{..})));
    assert!(decoder.take_raw_video_frame().is_none());
    drop(decoder);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_file(input).unwrap();
}

#[test]
#[ignore = "requires pinned FFmpeg with FFV1"]
fn hdr_black_reference_reaches_active_decoder() {
    let ffmpeg = std::env::var_os("REDUX_TEST_FFMPEG").unwrap();
    let path = std::env::temp_dir().join(format!("hdr-black-{}.mkv", std::process::id()));
    let input = path.with_extension("yuv");
    let mut reference = Vec::new();
    for _ in 0..64*64 { reference.extend_from_slice(&64u16.to_le_bytes()); }
    for _ in 0..2*32*32 { reference.extend_from_slice(&512u16.to_le_bytes()); }
    std::fs::write(&input, &reference).unwrap();
    let status = std::process::Command::new(&ffmpeg).args(["-v", "error", "-f", "rawvideo", "-pixel_format", "yuv420p10le", "-video_size", "64x64", "-framerate", "1", "-i"]).arg(&input)
        .args(["-c:v", "libx265", "-x265-params", "log-level=error:colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc:range=limited:chromaloc=0", "-y"]).arg(&path).status().unwrap();
    assert!(status.success());
    let mut decoder = Decoder::open_options(path.to_str().unwrap(), &Cancel::default(), false).unwrap();
    decoder.set_raw_video_enabled(true);
    let Some(Frame::Video { bgra, .. }) = decoder.next_frame().unwrap() else { panic!("missing video") };
    assert_eq!(unsafe { redux_decode_info(decoder.handle, 28) }, 1, "native Blood HDR path");
    assert!(bgra.chunks_exact(4).all(|p| p == [0, 0, 0, 255]));
    let raw = decoder.take_raw_video_frame().unwrap();
    assert_eq!((raw.color_range, raw.color_matrix, raw.color_transfer, raw.color_primaries), (1, 9, 16, 9));
    assert_eq!(raw.chroma_location, 1);
    assert!(!raw.dolby_vision);
    assert_eq!(raw.planes.iter().flat_map(|p| p.data.iter().copied()).collect::<Vec<_>>(), reference);
    decoder.set_renderer_raw_video_enabled(true);
    for _ in 0..3 {
        decoder.seek(0).unwrap();
        let Some(Frame::Video{bgra,..})=decoder.next_frame().unwrap() else {panic!("renderer video")};
        assert!(bgra.chunks_exact(4).all(|p|p==[0,0,0,255]));
        let rendered=decoder.take_raw_video_frame().expect("supported PQ must reach renderer capture");
        assert!(rendered.materialized, "renderer GPU must materialize the actual decoded pixels");
    }
    decoder.seek(0).unwrap();crate::video::renderer_force_failure(true);
    let result=decoder.next_frame();crate::video::renderer_force_failure(false);
    let Some(Frame::Video{bgra,..})=result.unwrap() else {panic!("CPU fallback video")};
    assert!(bgra.chunks_exact(4).all(|p|p==[0,0,0,255]));
    assert!(decoder.take_raw_video_frame().is_none());
    assert_eq!(decoder.native_video(),Some("Blood HDR"));
    drop(decoder);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_file(input).unwrap();
}

// Numeric values match the pinned FFmpeg 8.1.2 headers; these are synthetic
// signal-presence tests only, not Dolby Vision content or decoding.
#[test]
fn dolby_vision_side_data_is_detected_conservatively() {
    use std::ffi::c_void;
    unsafe extern "C" {
        fn av_frame_alloc() -> *mut c_void;
        fn av_frame_free(frame: *mut *mut c_void);
        fn av_frame_new_side_data(frame: *mut c_void, kind: i32, len: usize) -> *mut c_void;
        fn av_frame_remove_side_data(frame: *mut c_void, kind: i32);
        fn av_packet_side_data_new(data: *mut *mut c_void, count: *mut i32, kind: i32, len: usize, flags: i32) -> *mut c_void;
        fn av_packet_side_data_free(data: *mut *mut c_void, count: *mut i32);
        fn redux_codec_dovi_signalled(original: *const c_void, downloaded: *const c_void,
            stream_data: *const c_void, stream_count: i32, codec_data: *const c_void, codec_count: i32) -> i32;
    }
    unsafe {
        let mut frame = av_frame_alloc();
        let mut downloaded = av_frame_alloc();
        assert!(!frame.is_null() && !downloaded.is_null());
        assert_eq!(redux_codec_dovi_signalled(frame, downloaded, std::ptr::null(), 0, std::ptr::null(), 0), 0);
        for kind in [23, 24] {
            assert!(!av_frame_new_side_data(frame, kind, 1).is_null());
            assert_eq!(redux_codec_dovi_signalled(frame, downloaded, std::ptr::null(), 0, std::ptr::null(), 0), 1);
            av_frame_remove_side_data(frame, kind);
            assert!(!av_frame_new_side_data(downloaded, kind, 1).is_null());
            assert_eq!(redux_codec_dovi_signalled(frame, downloaded, std::ptr::null(), 0, std::ptr::null(), 0), 1);
            av_frame_remove_side_data(downloaded, kind);
        }
        let mut side = std::ptr::null_mut();
        let mut count = 0;
        assert!(!av_packet_side_data_new(&mut side, &mut count, 29, 1, 0).is_null());
        assert_eq!(redux_codec_dovi_signalled(frame, downloaded, side, count, std::ptr::null(), 0), 1);
        assert_eq!(redux_codec_dovi_signalled(frame, downloaded, std::ptr::null(), 0, side, count), 1);
        av_packet_side_data_free(&mut side, &mut count);
        av_frame_free(&mut frame);
        av_frame_free(&mut downloaded);
    }
}

#[test]
#[ignore = "requires pinned FFmpeg HEVC encoder and D3D11"]
fn renderer_gpu_failure_materializes_generic_pq_and_hlg_pixels() {
    let _blood=crate::BloodThread::enter().unwrap();
    for (name,transfer,code) in [("pq", "smpte2084",16),("hlg","arib-std-b67",18)] {
        let options=format!("log-level=error:pools=none:frame-threads=1:keyint=1:chromaloc=0:colorprim=9:transfer={code}:colormatrix=9:range=limited");
        let media=crate::fixtures::Media::new(&format!("fallback-{name}.mkv"),&["-f","lavfi","-i","testsrc2=size=64x48:rate=1:duration=1,format=yuv420p10le","-c:v","libx265","-preset","ultrafast","-x265-params",&options,"-color_primaries","bt2020","-color_trc",transfer,"-colorspace","bt2020nc","-color_range","tv","-chroma_sample_location","left"]);
        let mut decoder=Decoder::open_options(media.0.to_str().unwrap(),&Cancel::default(),false).unwrap();
        let Some(Frame::Video{bgra:expected,..})=decoder.next_frame().unwrap() else {panic!("generic {name} frame")};
        assert!(expected.chunks_exact(4).any(|p|p[0]!=p[1] || p[1]!=p[2]));
        decoder.seek(0).unwrap();decoder.set_renderer_raw_video_enabled(true);crate::video::renderer_force_failure(true);
        let result=decoder.next_frame();crate::video::renderer_force_failure(false);
        let Some(Frame::Video{bgra:actual,..})=result.unwrap() else {panic!("fallback {name} frame")};
        assert_eq!(actual,expected,"fallback differs from generic {name} conversion");
        assert!(decoder.take_raw_video_frame().is_none());
    }
}
