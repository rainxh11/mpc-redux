//! Synthetic end-to-end coverage of the Blood PCM and Matroska paths.
use super::*;
use crate::splitter_api::{Direct, Stream};
unsafe extern "C" {
    fn redux_pcm_decode(
        codec: *const u8,
        codec_len: usize,
        bits: i32,
        channels: i32,
        data: *const u8,
        data_len: usize,
        out: *mut f32,
        out_len: usize,
    ) -> i32;
    fn redux_splitter_seek_mode(
        rows: *const i64,
        rows_len: usize,
        video: i32,
        audio: i32,
        subtitle: i32,
        target: i64,
        mode: i32,
    ) -> i64;
}
fn synthetic_wave() -> (Vec<u8>, Vec<i16>) {
    let samples: Vec<i16> = (0..48_000i32)
        .flat_map(|n| [(n % 953) as i16, -(n % 419) as i16])
        .collect();
    let size = (samples.len() * 2) as u32;
    let mut wav = b"RIFF".to_vec();
    wav.extend((size + 36).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(2u16.to_le_bytes());
    wav.extend(48000u32.to_le_bytes());
    wav.extend(192000u32.to_le_bytes());
    wav.extend(4u16.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(size.to_le_bytes());
    for v in &samples {
        wav.extend(v.to_le_bytes());
    }
    (wav, samples)
}
#[test]
fn blood_indexed_wav_to_mkv_is_direct_lossless_and_seekable() {
    let _scope = crate::BloodThread::enter().unwrap();
    let (wav, samples) = synthetic_wave();
    let index = crate::demux_pcm::parse(&wav).expect("Blood WAV index");
    let f = crate::demux_pcm::format(&wav).expect("Blood WAV format");
    let mut source = Direct::new(
        index,
        vec![Stream {
            kind: 2,
            codec: f.codec.into(),
            sample_rate: f.sample_rate,
            channels: f.channels,
            bits: f.bits,
            channel_mask: f.channel_mask,
            ..Stream::default()
        }],
    );
    source.duration_us = 1_000_000;
    let mut output = Vec::new();
    crate::mux_mkv::remux(&mut output, &source, &wav).expect("Blood MKV writer");
    let direct = direct(&output).expect("Blood MKV direct reader");
    assert_eq!(direct.index.packets.len(), source.index.packets.len());
    assert_eq!(direct.streams.len(), 1);
    assert_eq!(direct.streams[0].codec, "pcm_s16le");
    let mut actual = Vec::new();
    let mut rows = Vec::<i64>::new();
    for p in &direct.index.packets {
        let data = &output[p.offset..p.offset + p.size];
        let mut decoded = vec![0f32; data.len() / 2];
        let codec = b"pcm_s16le";
        let n = unsafe {
            redux_pcm_decode(
                codec.as_ptr(),
                codec.len(),
                16,
                2,
                data.as_ptr(),
                data.len(),
                decoded.as_mut_ptr(),
                decoded.len(),
            )
        };
        assert_eq!(n as usize, decoded.len() / 2);
        actual.extend(decoded);
        rows.extend_from_slice(&[
            i64::from(p.stream),
            data.as_ptr() as i64,
            p.size as i64,
            p.pts,
            p.dts,
            p.duration,
            i64::from(p.key),
            i64::from(p.skip),
            i64::from(p.discard),
            p.offset as i64,
        ]);
    }
    assert_eq!(actual.len(), samples.len());
    assert!(
        samples
            .iter()
            .zip(&actual)
            .all(|(&a, &b)| f32::from(a) / 32768.0 == b)
    );
    // Widening integer fields must not widen the supported time-scale value.
    let mut invalid = output.clone();
    let marker = [0x2a, 0xd7, 0xb1, 1, 0, 0, 0, 0, 0, 0, 8];
    let pos = invalid
        .windows(marker.len())
        .position(|w| w == marker)
        .unwrap()
        + marker.len();
    invalid[pos..pos + 8].copy_from_slice(&1_000_000_001u64.to_be_bytes());
    assert!(super::direct(&invalid).is_none());
    let seek =
        unsafe { redux_splitter_seek_mode(rows.as_ptr(), rows.len(), -1, 0, -1, 500_000, 0) };
    let packet = direct
        .index
        .packets
        .get(usize::try_from(seek).unwrap())
        .unwrap();
    assert!(packet.pts <= 250_000 && packet.pts > 100_000);
    let base: usize = direct
        .index
        .packets
        .iter()
        .take(seek as usize)
        .map(|p| p.size / 2)
        .sum();
    let slice = &output[packet.offset..packet.offset + packet.size];
    let mut decoded = vec![0f32; slice.len() / 2];
    let codec = b"pcm_s16le";
    assert!(
        unsafe {
            redux_pcm_decode(
                codec.as_ptr(),
                codec.len(),
                16,
                2,
                slice.as_ptr(),
                slice.len(),
                decoded.as_mut_ptr(),
                decoded.len(),
            )
        } > 0
    );
    assert!(
        decoded
            .iter()
            .zip(&samples[base..base + decoded.len()])
            .all(|(&a, &b)| a == f32::from(b) / 32768.0)
    );
}

#[test]
fn relative_chapters_are_not_shifted_twice_when_origin_is_nonzero() {
    let _scope = crate::BloodThread::enter().unwrap();
    let (wav, _) = synthetic_wave();
    let mut index = crate::demux_pcm::parse(&wav).unwrap();
    let f = crate::demux_pcm::format(&wav).unwrap();
    for p in &mut index.packets {
        p.pts += 5_000_000;
        p.dts += 5_000_000;
    }
    let mut source = Direct::new(
        index,
        vec![Stream {
            kind: 2,
            codec: f.codec.into(),
            sample_rate: f.sample_rate,
            channels: f.channels,
            bits: f.bits,
            channel_mask: f.channel_mask,
            ..Stream::default()
        }],
    );
    source.origin_us = 5_000_000;
    source.duration_us = 1_000_000;
    source.chapters = vec![(0, "Start".into()), (500_000, "Second".into())];
    let mut output = Vec::new();
    crate::mux_mkv::remux(&mut output, &source, &wav).unwrap();
    let parsed = super::direct(&output).unwrap();
    assert_eq!(parsed.origin_us, 0);
    assert_eq!(parsed.chapters, source.chapters);
}

fn cue_fixture() -> Vec<u8> {
    use crate::splitter_api::Index;
    let mut index = Index::new("synthetic");
    index.owned(0, vec![0; 1920], 0, 0, 10_000, true).unwrap();
    index.owned(1, b"active".to_vec(), 100_000, 100_000, 800_000, true).unwrap();
    for t in [200_000, 400_000, 600_000, 800_000, 1_000_000] {
        index.owned(0, vec![0; 1920], t, t, 10_000, true).unwrap();
    }
    let streams = vec![
        Stream { kind: 2, codec: "pcm_s16le".into(), sample_rate: 48_000, channels: 2, bits: 16, ..Stream::default() },
        Stream { kind: 3, codec: "subrip".into(), ..Stream::default() },
    ];
    let mut output = Vec::new();
    crate::mux_mkv::remux(&mut output, &Direct::new(index, streams), &[]).unwrap();
    output
}

fn mkv_elements(data: &[u8], mut pos: usize, end: usize) -> Vec<(u64, usize, usize, usize)> {
    let mut result = Vec::new();
    while pos < end {
        let first = pos;
        let id_len = data[pos].leading_zeros() as usize + 1;
        let id = data[pos..pos + id_len].iter().fold(0u64, |n, &b| n * 256 + u64::from(b));
        pos += id_len;
        let size_len = data[pos].leading_zeros() as usize + 1;
        let mask = 0xffu8.checked_shr(size_len as u32).unwrap_or(0);
        let unknown = data[pos] & mask == mask && data[pos + 1..pos + size_len].iter().all(|&b| b == 255);
        let mut size = usize::from(data[pos] & mask);
        for &byte in &data[pos + 1..pos + size_len] { size = size * 256 + usize::from(byte); }
        pos += size_len;
        let stop = if unknown && id == 0x18538067 { end } else { pos + size };
        assert!(stop <= end);
        result.push((id, first, pos, stop));
        pos = stop;
    }
    result
}

#[test]
fn full_index_seek_survives_bad_and_missing_cues_with_active_subtitle() {
    let _scope = crate::BloodThread::enter().unwrap();
    let original = cue_fixture();
    let root = mkv_elements(&original, 0, original.len());
    let segment = root.iter().find(|e| e.0 == 0x18538067).unwrap();
    let top = mkv_elements(&original, segment.2, segment.3);
    let cues = top.iter().find(|e| e.0 == 0x1c53bb6b).unwrap();
    let point = mkv_elements(&original, cues.2, cues.3)[0];
    let children = mkv_elements(&original, point.2, point.3);
    let time = children.iter().find(|e| e.0 == 0xb3).unwrap();
    let positions = children.iter().find(|e| e.0 == 0xb7).unwrap();
    let fields = mkv_elements(&original, positions.2, positions.3);
    let track = fields.iter().find(|e| e.0 == 0xf7).unwrap();
    let cluster = fields.iter().find(|e| e.0 == 0xf1).unwrap();
    let base = super::direct(&original).unwrap();
    for field in [time, track, cluster] {
        let mut bad = original.clone();
        bad[field.3 - 1] ^= 0x7f;
        let parsed = super::direct(&bad).expect("invalid cues must not discard packet streams");
        assert_eq!(parsed.index.packets, base.index.packets);
    }
    let mut absent = original.clone();
    absent[cues.1..cues.1 + 4].copy_from_slice(&[0x1f, 0xff, 0xff, 0xff]);
    let parsed = super::direct(&absent).unwrap();
    assert_eq!(parsed.index.packets, base.index.packets);
    let mut rows = Vec::new();
    for p in &parsed.index.packets {
        rows.extend_from_slice(&[i64::from(p.stream), 1, p.size as i64, p.pts, p.dts, p.duration, i64::from(p.key), i64::from(p.skip), i64::from(p.discard), p.offset as i64]);
    }
    for target in [750_000, 350_000] {
        let seek = unsafe { redux_splitter_seek_mode(rows.as_ptr(), rows.len(), -1, 0, 1, target, 0) } as usize;
        let active = parsed.index.packets.iter().position(|p| p.stream == 1).unwrap();
        let audio = parsed.index.packets.iter().rposition(|p| p.stream == 0 && p.pts <= target - 250_000).unwrap();
        assert_eq!(seek, active.min(audio));
    }
}


#[test]
fn generated_video_cues_are_verified_against_actual_blocks() {
    let _scope = crate::BloodThread::enter().unwrap();
    let ffmpeg = std::env::var_os("REDUX_TEST_FFMPEG").expect("pinned ffmpeg");
    let path = std::env::temp_dir().join(format!("blood-cue-{}-{:?}.mkv", std::process::id(), std::thread::current().id()));
    let status = std::process::Command::new(ffmpeg).args(["-v", "error", "-f", "lavfi", "-i", "testsrc=size=64x64:rate=4", "-t", "2", "-c:v", "ffv1", "-g", "2", "-y"]).arg(&path).status().unwrap();
    assert!(status.success());
    let probe = std::process::Command::new(std::env::var_os("REDUX_TEST_FFPROBE").expect("pinned ffprobe"))
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "packet=pts_time,flags", "-of", "csv=p=0"])
        .arg(&path).output().unwrap();
    assert!(probe.status.success());
    let probe = std::str::from_utf8(&probe.stdout).unwrap();
    let data = std::fs::read(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    let parsed = super::direct(&data).expect("generated MKV direct parse");
    let expected: Vec<_> = probe.lines().map(|line| {
        let (time, flags) = line.trim().split_once(',').unwrap();
        let pts = (time.parse::<f64>().unwrap() * 1_000_000.0).round() as i64;
        (pts, flags.contains('K'))
    }).collect();
    let actual: Vec<_> = parsed.index.packets.iter().filter(|p| p.stream == 0).map(|p| (p.pts,p.key)).collect();
    assert_eq!(actual, expected);
    assert!(!parsed.index.cue_packets.is_empty());
    assert!(parsed.index.cue_packets.iter().all(|&n| parsed.index.packets[n].key && parsed.streams[parsed.index.packets[n].stream as usize].kind == 1));
    let root = mkv_elements(&data,0,data.len());
    let segment = root.iter().find(|e| e.0 == 0x18538067).unwrap();
    let top = mkv_elements(&data,segment.2,segment.3);
    let cues = top.iter().find(|e| e.0 == 0x1c53bb6b).unwrap();
    assert_eq!(cues.3, data.len());
    let truncated = &data[..cues.2 + 3];
    let recovered = super::direct(truncated).expect("final truncated cues fall back to complete blocks");
    assert_eq!(recovered.index.packets, parsed.index.packets);
    assert!(recovered.index.cue_packets.is_empty());
    let first_cluster = top.iter().find(|e| e.0 == 0x1f43b675).unwrap();
    assert!(super::direct(&data[..first_cluster.3 - 1]).is_none());
    let point = *mkv_elements(&data,cues.2,cues.3).iter().find(|e| e.0 == 0xbb).unwrap();
    let fields = mkv_elements(&data,point.2,point.3);
    let positions = fields.iter().find(|e| e.0 == 0xb7).unwrap();
    let locations = mkv_elements(&data,positions.2,positions.3);
    for field in [fields.iter().find(|e| e.0 == 0xb3).unwrap(), locations.iter().find(|e| e.0 == 0xf7).unwrap(), locations.iter().find(|e| e.0 == 0xf1).unwrap()] {
        let mut damaged = data.clone(); damaged[field.3 - 1] ^= 0x7f;
        let bad = super::direct(&damaged).unwrap();
        assert_eq!(bad.index.packets, parsed.index.packets);
        assert!(bad.index.cue_packets.len() < parsed.index.cue_packets.len());
    }
    if let Some(relative) = locations.iter().find(|e| e.0 == 0xf0) {
        let mut damaged = data.clone(); damaged[relative.3 - 1] ^= 0x7f;
        let bad = super::direct(&damaged).unwrap();
        assert_eq!(bad.index.packets, parsed.index.packets);
        assert!(bad.index.cue_packets.len() < parsed.index.cue_packets.len());
    }
    let payload = parsed.index.packets[parsed.index.cue_packets[0]].offset;
    let cluster = top.iter().find(|e| e.0 == 0x1f43b675 && e.2 < payload && payload < e.3).unwrap();
    let simple = mkv_elements(&data, cluster.2, cluster.3).into_iter().find(|e| e.0 == 0xa3 && e.2 < payload && payload < e.3).expect("FFmpeg SimpleBlock");
    let track_len = data[simple.2].leading_zeros() as usize + 1;
    let mut damaged = data.clone();
    damaged[simple.2 + track_len + 2] &= !0x80;
    let bad = super::direct(&damaged).unwrap();
    assert!(!bad.index.packets[parsed.index.cue_packets[0]].key);
    assert!(!bad.index.cue_packets.contains(&parsed.index.cue_packets[0]));
}
