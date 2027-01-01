//! Generated, nonmusical TTA playback and seek comparisons.
use super::*;
use std::{fs, process::Command};

fn read_audio(decoder: &mut Decoder) -> Vec<u32> {
    let mut pcm = Vec::new();
    while let Some(frame) = decoder.next_frame().unwrap() {
        let Frame::Audio { samples, .. } = frame else { panic!("unexpected non-audio frame") };
        pcm.extend(samples.into_iter().map(f32::to_bits));
        assert!(pcm.len() <= 50488 * 2);
    }
    pcm
}

#[test]
#[ignore = "requires REDUX_TEST_FFMPEG with the TTA encoder"]
fn generated_tta_playback_seek_and_damage() {
    let _rt = crate::BloodThread::enter().unwrap();
    let media = crate::fixtures::Media::path("generated.tta");
    let path = media.0.to_str().unwrap();
    let raw_path = media.0.with_extension("raw");
    for bits in [16, 24] {
        for channels in 1..=8 {
            let mut raw = Vec::new();
            for i in 0..50488i32 {
                for c in 0..channels {
                    let scale = if bits == 16 { 1 } else { 11 };
                    let mut value = if i < 31 { 0 } else { ((i * 97 + c * 311) % 2001 - 1000) * scale };
                    if i % 7919 == 0 { value = if c % 2 == 0 { 12000 * scale } else { -12000 * scale }; }
                    raw.extend_from_slice(&value.to_le_bytes()[..bits / 8]);
                }
            }
            fs::write(&raw_path, raw).unwrap();
            let output = Command::new(std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG"))
                .args(["-nostdin", "-loglevel", "error", "-y", "-f", if bits == 16 { "s16le" } else { "s24le" }, "-ar", "48000", "-ac"])
                .arg(channels.to_string()).arg("-i").arg(&raw_path).args(["-c:a", "tta", "-bits_per_raw_sample"])
                .arg(bits.to_string()).arg(&media.0).output().unwrap();
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
            let mut native = Decoder::open_media(path, &Cancel::default(), false).unwrap();
            assert!(native.direct_reader());
            assert_eq!(native.native_audio(), Some("Blood TTA"));
            let mut reference = Decoder::open_options(path, &Cancel::default(), false).unwrap();
            let expected = read_audio(&mut reference);
            assert_eq!(read_audio(&mut native), expected, "{bits}-bit {channels}-channel playback");
            for ms in [1i64, 500, 1044, 1045, 1051, 1052, 0] {
                native.seek(ms).unwrap();
                let start = (ms as usize * 96).min(expected.len());
                assert_eq!(read_audio(&mut native), &expected[start..], "{bits}-bit {channels}-channel seek {ms}");
            }
            let data = fs::read(path).unwrap();
            let direct = crate::demux_ape::direct(&data).unwrap();
            let first = &direct.index.packets[0];
            let mut corrupt = data.clone(); corrupt[first.offset] ^= 1;
            assert!(crate::demux_ape::direct(&corrupt).is_none());
            let last = direct.index.packets.last().unwrap();
            assert!(crate::demux_ape::direct(&data[..last.offset + last.size - 1]).is_none());
        }
    }
    fs::remove_file(raw_path).unwrap();
}
