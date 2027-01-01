use super::*;

#[test]
fn source_encoding_roundtrips_through_load_and_export_abi() {
    let _blood = crate::BloodThread::enter().expect("Blood runtime");
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.cache/blood-subtitle-source-encoding").join(format!("{}-{:?}", std::process::id(), std::thread::current().id()).replace(['(', ')'], ""));
    std::fs::create_dir_all(&root).unwrap();
    crate::with_player(|p| {
        p.subtitles = Subtitles::default();
        let generation = p.transport.open();
        assert!(p.transport.ready(generation, 10000, 0));
    });
    let original = "1\r\n00:00:01,000 --> 00:00:02,000\r\ncafé\r\n\r\n";
    for code in [65001, 1200, 1201] {
        let file = root.join(format!("source-{code}.srt"));
        std::fs::write(&file, encode_export(original, code).unwrap()).unwrap();
        let file_w = crate::wide(&file.to_string_lossy());
        assert_eq!(unsafe { mpc_load_subtitle(0, file_w.as_ptr(), std::ptr::null(), std::ptr::null()) }, 1);
        let (mut bitmap, mut encoding, mut style, mut name) = (0, 0, 0, std::ptr::null());
        let source = unsafe { mpc_subtitle_export_open(&mut bitmap, &mut encoding, &mut style, &mut name) };
        assert!(!source.is_null());
        assert_eq!(encoding, code);
        let output = root.join(format!("saved-{code}.srt"));
        let output_w = crate::wide(&output.to_string_lossy());
        assert_eq!(unsafe { mpc_subtitle_export_save(source, output_w.as_ptr(), 0, encoding, 0) }, 1);
        let (text, detected) = decode_subtitle_bytes(&std::fs::read(&output).unwrap()).unwrap();
        assert_eq!(detected, code);
        assert!(text.contains("café"));
        unsafe { mpc_subtitle_export_close(source) };
        assert_eq!(unsafe { mpc_load_subtitle(0, file_w.as_ptr(), std::ptr::null(), std::ptr::null()) }, 1);
        let source = unsafe { mpc_subtitle_export_open(&mut bitmap, &mut encoding, &mut style, &mut name) };
        assert!(!source.is_null()); assert_eq!(encoding, code);
        unsafe { mpc_subtitle_export_close(source) };
    }
    for (name, bytes) in [("bad-utf8.srt", vec![0xef,0xbb,0xbf,0xff]), ("bad-utf16.srt", vec![0xff,0xfe,65]), ("bad-surrogate.srt", vec![0xff,0xfe,0x00,0xd8])] {
        let file = root.join(name); std::fs::write(&file, bytes).unwrap();
        let wide = crate::wide(&file.to_string_lossy());
        assert_eq!(unsafe { mpc_load_subtitle(0, wide.as_ptr(), std::ptr::null(), std::ptr::null()) }, 0);
    }
    if system_codepage() != 65001 {
        if let Some(bytes) = encode_system_codepage(original) {
            if std::str::from_utf8(&bytes).is_err() {
                let (text, code) = decode_subtitle_bytes(&bytes).unwrap();
                assert_eq!(code, system_codepage()); assert_eq!(text, original);
                let file = root.join("legacy.srt"); std::fs::write(&file, bytes).unwrap();
                let file_w = crate::wide(&file.to_string_lossy());
                assert_eq!(unsafe { mpc_load_subtitle(0, file_w.as_ptr(), std::ptr::null(), std::ptr::null()) }, 1);
                let (mut bitmap, mut selected, mut style, mut name) = (0, 0, 0, std::ptr::null());
                let source = unsafe { mpc_subtitle_export_open(&mut bitmap, &mut selected, &mut style, &mut name) };
                assert!(!source.is_null()); assert_eq!(selected, code);
                let output = root.join("legacy-output.srt"); let output_w = crate::wide(&output.to_string_lossy());
                assert_eq!(unsafe { mpc_subtitle_export_save(source, output_w.as_ptr(), 0, selected, 0) }, 1);
                assert!(decode_subtitle_bytes(&std::fs::read(output).unwrap()).unwrap().0.contains("café"));
                unsafe { mpc_subtitle_export_close(source) };
            }
        }
    }
    std::fs::remove_dir_all(root).unwrap();
}
