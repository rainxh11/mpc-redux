//! The oracle decodes each independent AIFF-C link using the FFmpeg
//! demuxer and decoder. Production opens the concatenation through Blood.
use super::*;
use crate::fixtures::Media;
use std::fs;

fn pcm(decoder: &mut Decoder, expected_start: Option<i64>) -> Vec<u32> {
    let mut output = Vec::new();
    while let Some(frame) = decoder.next_frame().unwrap() {
        let Frame::Audio {
            samples,
            timestamp_ms,
            ..
        } = frame
        else {
            panic!("unexpected non-audio frame");
        };
        if let Some(start) = expected_start {
            let expected = start + (output.len() as i64 / 2 + 24) / 48;
            assert_eq!(timestamp_ms, expected, "clock after seeking to {start}");
        }
        assert!(!samples.is_empty());
        output.extend(samples.into_iter().map(f32::to_bits));
        assert!(output.len() <= 96_000);
    }
    output
}

#[test]
#[ignore = "requires REDUX_TEST_FFMPEG with AIFF-C ima4"]
fn joined_ima4_predictor_and_seek_match_independent_decoders() {
    let _rt = crate::BloodThread::enter().unwrap();
    let first = Media::new(
        "link-a.aiff",
        &[
            "-f",
            "lavfi",
            "-i",
            "aevalsrc=0.2*sin(2*PI*317*t)|0.3*sin(2*PI*181*t):s=48000:d=0.2",
            "-c:a",
            "adpcm_ima_qt",
        ],
    );
    let second = Media::new(
        "link-b.aiff",
        &[
            "-f",
            "lavfi",
            "-i",
            "aevalsrc=0.15*cos(2*PI*503*t)|0.1*sin(2*PI*99*t):s=48000:d=0.16",
            "-c:a",
            "adpcm_ima_qt",
        ],
    );
    let links = Media::path("joined.aiff");
    let mut joined = Vec::new();
    let mut reference = Vec::new();
    for media in [&first, &second] {
        let mut oracle =
            Decoder::open_options(media.0.to_str().unwrap(), &Cancel::default(), false).unwrap();
        assert!(!oracle.direct_reader());
        reference.extend(pcm(&mut oracle, None));
        joined.extend(fs::read(&media.0).unwrap());
    }
    assert_eq!(reference.len(), 360 * 96);
    assert!(reference.iter().any(|&n| n != 0));
    let parsed = crate::demux_adpcm_ima4::direct(&joined).unwrap();
    assert_eq!(parsed.index.packets.len(), 270);
    assert!(
        parsed
            .index
            .packets
            .iter()
            .enumerate()
            .all(|(i, p)| p.restart_audio == (i == 150))
    );
    fs::write(&links.0, &joined).unwrap();
    let mut native =
        Decoder::open_media(links.0.to_str().unwrap(), &Cancel::default(), false).unwrap();
    assert!(native.direct_reader());
    assert_eq!(native.native_audio(), Some("Blood IMA4"));
    assert!(
        pcm(&mut native, None) == reference,
        "linear output differs across predictor restart"
    );
    for ms in [201, 147, 200, 199, 359, 0, 1, 280, 360, 500, 204] {
        native.seek(ms).unwrap();
        let actual = pcm(&mut native, Some(ms));
        let expected = &reference[(ms as usize * 96).min(reference.len())..];
        assert_eq!(actual.len(), expected.len(), "length at {ms}ms");
        if let Some(i) = actual.iter().zip(expected).position(|(a, b)| a != b) {
            panic!(
                "sample {i} after {ms}ms differs: {} != {}",
                actual[i], expected[i]
            );
        }
    }
    joined.push(0);
    assert!(crate::demux_adpcm_ima4::direct(&joined).is_none());
    let mut incompatible = fs::read(&second.0).unwrap();
    incompatible[33] = 1;
    let mut pair = fs::read(&first.0).unwrap();
    pair.extend(incompatible);
    assert!(crate::demux_adpcm_ima4::direct(&pair).is_none());
}
