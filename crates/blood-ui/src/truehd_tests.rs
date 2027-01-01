//! Integrated, headless direct-reader checks for raw TrueHD and MLP.
use super::*;
use std::{path::Path, process::Command};

fn ffmpeg(args: &[&str], path: &Path) -> std::process::Output {
    Command::new(std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG"))
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-filter_threads", "1"])
        .args(args).arg(path).output().expect("run FFmpeg")
}

fn samples(decoder: &mut Decoder) -> Vec<f32> {
    let mut result = Vec::new();
    while let Some(frame) = decoder.next_frame().expect("decode frame") {
        match frame {
            Frame::Audio { samples, .. } => result.extend(samples),
            _ => panic!("unexpected non-audio frame"),
        }
        assert!(result.len() <= 1_000_000, "unbounded decoder output");
    }
    result
}

fn seek_suffix<'a>(full: &'a [f32], tail: &[f32], target_ms: usize, codec: &str) -> &'a [f32] {
    assert!(tail.len() >= 512, "{codec}: seek produced no useful audio");
    // Non-repeating seeded noise lets us locate the actual major-sync preroll
    // without assuming millisecond timestamps identify a 40-sample boundary.
    let at = full.windows(256).position(|w| w == &tail[..256])
        .unwrap_or_else(|| panic!("{codec}: seek output is absent from reference"));
    assert_eq!(at % 2, 0, "{codec}: seek was not stereo aligned");
    let actual = at / 2;
    let target = target_ms * 48;
    assert!(actual <= target && target - actual <= 16_000,
        "{codec}: target={target_ms}ms, started at sample {actual}");
    &full[at..]
}

#[test]
#[ignore = "requires REDUX_TEST_FFMPEG with TrueHD and MLP encoders"]
fn truehd_mlp_direct_decode_and_major_sync_seeks() {
    let _rt = crate::BloodThread::enter().expect("initialize Blood thread");
    let dir = tempfile::tempdir().expect("temporary fixture directory");
    for codec in ["truehd", "mlp"] {
        let path = dir.path().join(format!("source.{codec}"));
        let generated = ffmpeg(&[
            "-f", "lavfi", "-i", "anoisesrc=r=48000:seed=197:d=2.4",
            "-ac", "2", "-c:a", codec, "-strict", "-2", "-threads", "1",
            "-f", codec, "-y",
        ], &path);
        assert!(generated.status.success(), "{codec}: {}", String::from_utf8_lossy(&generated.stderr));

        let reference = Command::new(std::env::var_os("REDUX_TEST_FFMPEG").unwrap())
            .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-f", codec, "-threads", "1", "-i"])
            .arg(&path).args(["-map", "0:a:0", "-ac", "2", "-ar", "48000", "-c:a", "pcm_f32le", "-f", "f32le", "pipe:1"])
            .output().expect("decode independent FFmpeg reference");
        assert!(reference.status.success(), "{codec}: {}", String::from_utf8_lossy(&reference.stderr));
        assert_eq!(reference.stdout.len() % 4, 0);
        let expected: Vec<f32> = reference.stdout.chunks_exact(4)
            .map(|x| f32::from_le_bytes([x[0],x[1],x[2],x[3]])).collect();
        assert!(expected.len() > 200_000 && expected.iter().any(|v| v.abs() > 0.001), "{codec}: silent or short reference");

        let name = path.to_str().unwrap();
        let cancel = Cancel::default();
        // This entry point has no generic-demux fallback; assert both it and
        // the public automatic path create the indexed direct reader.
        let mut direct = Decoder::direct(name, &cancel, false)
            .unwrap_or_else(|| panic!("{codec}: no direct reader"))
            .unwrap_or_else(|e| panic!("{codec}: direct open failed: {e}"));
        assert!(direct.direct_reader(), "{codec}: opened through fallback");
        assert_eq!(direct.splitter(), Some(codec));
        assert_eq!(unsafe { redux_decode_format_name(direct.handle) }, 0);
        assert!(direct.seekable());
        assert!(direct.metadata.tracks.iter().any(|t| t.kind == TrackKind::Audio && t.codec == codec));
        let got = samples(&mut direct);
        assert_eq!(got, expected, "{codec}: full PCM differs from FFmpeg");

        for target_ms in [0usize, 450, 1100, 2000] {
            direct.seek(target_ms as i64).unwrap_or_else(|e| panic!("{codec}: seek {target_ms}: {e}"));
            assert!(direct.direct_reader(), "{codec}: seek switched readers");
            let got = samples(&mut direct);
            if target_ms == 0 { assert_eq!(got, expected, "{codec}: rewind differs"); }
            else { assert_eq!(got, seek_suffix(&expected, &got, target_ms, codec), "{codec}: seek tail differs"); }
        }
        let mut automatic = Decoder::open_media(name, &cancel, false).expect("automatic direct open");
        assert!(automatic.direct_reader(), "{codec}: automatic path fell back");
        assert_eq!(automatic.splitter(), Some(codec));
        assert_eq!(samples(&mut automatic), expected, "{codec}: automatic path differs");
    }
}
