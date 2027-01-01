//! Headless cue coverage for independent active tracks.
use super::*;
use crate::splitter_api::{Direct, Index, Stream};
fn elements(b: &[u8], mut p: usize, end: usize) -> Vec<(u64, usize, usize)> {
    let mut out = Vec::new();
    while p < end {
        let id_len = b[p].leading_zeros() as usize + 1;
        let mut id = 0u64;
        for &v in &b[p..p + id_len] {
            id = (id << 8) | u64::from(v);
        }
        let n = p + id_len;
        assert_eq!(b[n], 1);
        let mut len = 0usize;
        for &v in &b[n + 1..n + 8] {
            len = (len << 8) | v as usize;
        }
        let a = n + 8;
        let z = a + len;
        assert!(z <= end);
        out.push((id, a, z));
        p = z;
    }
    out
}
fn number(b: &[u8]) -> u64 {
    b.iter().fold(0, |v, x| (v << 8) | u64::from(*x))
}
#[test]
fn cues_index_both_audio_tracks_and_captions_independently() {
    let _scope = crate::BloodThread::enter().unwrap();
    let mut index = Index::new("synthetic");
    for t in [0i64, 5_000_000, 10_000_000] {
        for track in [0, 1] {
            index
                .owned(track, vec![1, 2, 3, 4], t, t, 1000, true)
                .unwrap();
        }
    }
    index
        .owned(
            2,
            b"caption".to_vec(),
            6_000_000,
            6_000_000,
            2_000_000,
            true,
        )
        .unwrap();
    let audio = Stream {
        kind: 2,
        codec: "pcm_s16le".into(),
        sample_rate: 48000,
        channels: 2,
        bits: 16,
        ..Stream::default()
    };
    let source = Direct::new(
        index,
        vec![
            audio.clone(),
            audio,
            Stream {
                kind: 3,
                codec: "subrip".into(),
                ..Stream::default()
            },
        ],
    );
    let mut output = Vec::new();
    remux(&mut output, &source, &[]).unwrap();
    let direct = crate::demux_mkv::direct(&output).expect("output parsed by Blood");
    assert_eq!(direct.streams.len(), 3);
    assert_eq!(direct.index.packets.len(), 7);
    let ebml_size = output[5..12]
        .iter()
        .fold(0usize, |a, x| (a << 8) | usize::from(*x));
    let segment = 12 + ebml_size + 12;
    let top = elements(&output, segment, output.len());
    let (_, a, b) = *top.iter().find(|e| e.0 == 0x1c53bb6b).unwrap();
    let mut tracks = [Vec::<u64>::new(), Vec::new(), Vec::new()];
    let mut previous = 0;
    for (_, a, b) in elements(&output, a, b) {
        let point = elements(&output, a, b);
        let time = number(&output[point[0].1..point[0].2]);
        assert!(time >= previous);
        previous = time;
        let pos = elements(&output, point[1].1, point[1].2);
        let t = pos.iter().find(|v| v.0 == 0xf7).unwrap();
        let track = number(&output[t.1..t.2]) as usize;
        tracks[track - 1].push(time);
        if track == 3 {
            let d = pos.iter().find(|v| v.0 == 0xb2).unwrap();
            assert_eq!(number(&output[d.1..d.2]), 2000);
        }
    }
    assert_eq!(tracks[0], [0, 5000, 10000]);
    assert_eq!(tracks[1], [0, 5000, 10000]);
    assert_eq!(tracks[2], [6000]);
}
#[test]
fn remux_preserves_absent_legacy_language_and_ietf_language() {
    let _scope = crate::BloodThread::enter().unwrap();
    let row = [
        1i64,
        2,
        0,
        0,
        48000f64.to_bits() as i64,
        2,
        16,
        1,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
    ];
    let langs = [0i64, 0, 5];
    let blob = b"en-US";
    let uid = [123u64];
    let mut header = vec![0u8; 8192];
    let mut state = [0i64];
    let n = unsafe {
        redux_mux_mkv_header_languages(
            row.as_ptr(),
            row.len(),
            std::ptr::null(),
            0,
            blob.as_ptr(),
            blob.len(),
            uid.as_ptr(),
            uid.len(),
            std::ptr::null(),
            0,
            langs.as_ptr(),
            langs.len(),
            0,
            0,
            header.as_mut_ptr(),
            header.len(),
            state.as_mut_ptr(),
            state.len(),
        )
    };
    assert!(n > 0);
    header.truncate(n as usize);
    let mut prefix = [0u8; 128];
    let n = unsafe {
        redux_mux_mkv_block(
            0,
            2,
            1,
            0,
            0,
            0,
            4,
            0,
            0,
            prefix.as_mut_ptr(),
            prefix.len(),
            state.as_mut_ptr(),
            state.len(),
        )
    };
    assert!(n > 0);
    header.extend_from_slice(&prefix[..n as usize]);
    header.extend_from_slice(&[0, 0, 0, 0]);
    let direct = crate::demux_mkv::direct(&header).unwrap();
    let mut output = Vec::new();
    remux(&mut output, &direct, &header).unwrap();
    let mut language = [0i64; 3];
    let n = unsafe {
        redux_mux_mkv_track_languages(
            output.as_ptr(),
            output.len(),
            language.as_mut_ptr(),
            language.len(),
        )
    };
    assert_eq!(n, 1);
    assert_eq!(language[0], 0);
    let start = language[1] as usize;
    let end = start + language[2] as usize;
    assert_eq!(&output[start..end], b"en-US");
}
#[test]
fn known_first_aac_duration_survives_unlaced_output() {
    let _scope = crate::BloodThread::enter().unwrap();
    let mut index = Index::new("synthetic");
    index.owned(0, vec![1, 2, 3], 0, 0, 40_000, true).unwrap();
    index
        .owned(1, vec![0x21, 0x10], 0, 0, 21_000, true)
        .unwrap();
    let source = Direct::new(
        index,
        vec![
            Stream {
                kind: 1,
                codec: "ffv1".into(),
                extradata: vec![1],
                width: 16,
                height: 16,
                frame_rate: (25, 1),
                ..Stream::default()
            },
            Stream {
                kind: 2,
                codec: "aac".into(),
                extradata: vec![0x11, 0x88],
                sample_rate: 48000,
                channels: 1,
                ..Stream::default()
            },
        ],
    );
    let mut output = Vec::new();
    remux(&mut output, &source, &[]).unwrap();
    let parsed = crate::demux_mkv::direct(&output).unwrap();
    let packet = parsed.index.packets.iter().find(|p| p.stream == 1).unwrap();
    assert_eq!(packet.duration, 21_000);
}
