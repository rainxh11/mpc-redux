use super::*;

#[test]
#[ignore = "requires the pinned FFmpeg encoders"]
fn seek_policy_linked_media_repeated_and_failed_seeks() {
    let root = tempfile::tempdir().unwrap();
    for (file, args, mode, indexed) in [
        ("pcm.wav", "-c:a pcm_s16le", 2, true),
        ("adpcm.wav", "-c:a adpcm_ima_wav", 2, true),
        ("lossless.wv", "-c:a wavpack", 2, true),
        ("resampled.flac", "-ar 44100 -c:a flac", 2, true),
        ("audio.m4a", "-c:a aac", 2, true),
        ("video.ts", "-c:v mpeg2video -g 10 -bf 0 -f mpegts", 1, false),
        ("video.vob", "-c:v mpeg2video -g 10 -bf 0 -f vob", 1, false),
    ] {
        let path = root.path().join(file);
        make(&path, args, mode);
        let name = path.to_str().unwrap();
        let open = || {
            if indexed {
                let d = Decoder::open_media(name, &Cancel::default(), false).unwrap();
                assert!(d.direct_reader(), "{file}: direct indexed reader unavailable");
                d
            } else {
                Decoder::open_options(name, &Cancel::default(), false).unwrap()
            }
        };
        let mut decoder = open();
        for ms in [600, 0, 300, 600, 0] {
            decoder.seek(ms).unwrap_or_else(|e| panic!("{file} seek {ms}: {e}"));
            let actual = decoder.next_frame().unwrap().expect("seek produced no frame");
            let mut fresh = open();
            if ms != 0 || !indexed { fresh.seek(ms).unwrap(); }
            let expected = fresh.next_frame().unwrap().expect("fresh seek produced no frame");
            assert!(same_frame(&actual, &expected), "{file}: repeated seek {ms} differs");
        }
        let mut uninterrupted = open();
        if !indexed { uninterrupted.seek(0).unwrap(); }
        let _ = uninterrupted.next_frame().unwrap().unwrap();
        assert!(decoder.seek(-1).is_err(), "{file}: negative seek accepted");
        assert!(decoder.seek(i64::MAX).is_err(), "{file}: overflowing seek accepted");
        let after_failure = decoder.next_frame().unwrap();
        let expected_next = uninterrupted.next_frame().unwrap();
        match (after_failure, expected_next) {
            (Some(a), Some(b)) => assert!(same_frame(&a, &b), "{file}: failed seek changed decoder state"),
            (None, None) => {},
            _ => panic!("{file}: failed seek changed frame count"),
        }
        decoder.seek(0).unwrap();
        let mut fresh = open();
        fresh.seek(0).unwrap();
        assert!(same_frame(&decoder.next_frame().unwrap().unwrap(), &fresh.next_frame().unwrap().unwrap()), "{file}: failure changed seek recovery");
    }
}
