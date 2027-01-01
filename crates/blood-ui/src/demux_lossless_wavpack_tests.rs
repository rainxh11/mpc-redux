//! Synthetic WavPack packet and clock comparisons with the pinned FFmpeg tools.
use std::{fs, process::Command};

unsafe extern "C" {
    fn redux_splitter_seek(rows:*const i64, len:usize, video:i32, audio:i32, subtitle:i32, target:i64)->i64;
}

fn run(command: &mut Command) -> Vec<u8> {
    let out = command.output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    out.stdout
}

#[test]
#[ignore = "requires REDUX_TEST_FFMPEG and REDUX_TEST_FFPROBE"]
fn generated_multichannel_custom_rates_and_metadata_blocks() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let ffmpeg = std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG");
    let ffprobe = std::env::var_os("REDUX_TEST_FFPROBE").expect("set REDUX_TEST_FFPROBE");
    for (rate, channels, bits) in [(44100u32, 1u32, 16usize), (44100, 6, 24), (48000, 8, 16), (12345, 2, 24)] {
        let mut raw = Vec::new();
        for i in 0..rate + 173 {
            for ch in 0..channels {
                let scale = if bits == 24 { 11 } else { 1 };
                let mut sample = (((i * 97 + ch * 311) % 2001) as i32 - 1000) * scale;
                if i % 7919 == 0 { sample = if ch % 2 == 0 { 12000 * scale } else { -12000 * scale }; }
                raw.extend_from_slice(&sample.to_le_bytes()[..bits / 8]);
            }
        }
        let source = root.join("source.raw"); let media = root.join(format!("{rate}-{channels}-{bits}.wv"));
        fs::write(&source, raw).unwrap();
        run(Command::new(&ffmpeg).args(["-v", "error", "-nostdin", "-y", "-f", if bits == 16 { "s16le" } else { "s24le" }, "-ar"]).arg(rate.to_string())
            .arg("-ac").arg(channels.to_string()).arg("-i").arg(&source).args(["-c:a", "wavpack", "-bits_per_raw_sample"]).arg(bits.to_string()).arg(&media));
        let data = fs::read(&media).unwrap();
        let format = crate::demux_lossless::format(&data).unwrap();
        let index = crate::demux_lossless::parse(&data).unwrap();
        assert_eq!((format.sample_rate, format.channels, format.bits, format.frames), (rate, channels, bits as u32, u64::from(rate + 173)));
        let csv = run(Command::new(&ffprobe).args(["-v", "error", "-select_streams", "a:0", "-show_entries", "packet=pts,duration,pos,size", "-of", "csv=p=0"]).arg(&media));
        let csv = String::from_utf8(csv).unwrap();
        assert_eq!(index.packets.len(), csv.lines().count());
        for (row, line) in index.packets.iter().zip(csv.lines()) {
            let fields = line.split(',').map(|x| x.parse::<u64>().unwrap()).collect::<Vec<_>>();
            assert_eq!((row.offset as u64, row.size as u64), (fields[3], fields[2]));
            assert_eq!(row.pts as u64, (fields[0] * 1_000_000 + u64::from(rate / 2)) / u64::from(rate));
            assert_eq!(row.duration as u64, (fields[1] * 1_000_000 + u64::from(rate / 2)) / u64::from(rate));
        }
        // Exercise the actual Blood index selector on either side of every
        // packet boundary, including the normal 250 ms audio preroll.
        let rows = index.packets.iter().flat_map(|p| [0, 0, p.size as i64, p.pts, p.dts, p.duration, 1, 0, 0, p.offset as i64]).collect::<Vec<_>>();
        for (i, packet) in index.packets.iter().enumerate().skip(1) {
            let threshold = packet.pts + 250_000;
            let before = unsafe { redux_splitter_seek(rows.as_ptr(),rows.len(),-1,0,-1,threshold-1) };
            let at = unsafe { redux_splitter_seek(rows.as_ptr(),rows.len(),-1,0,-1,threshold) };
            assert_eq!(before, (i-1) as i64);
            assert_eq!(at, i as i64);
        }
        let mut prefix = b"ID3\x04\0\0\0\0\0\0".to_vec(); prefix.extend_from_slice(&data);
        let prefixed = crate::demux_lossless::parse(&prefix).unwrap();
        assert_eq!(prefixed.format, "wv");
        for (a,b) in prefixed.packets.iter().zip(&index.packets) { assert_eq!((a.offset,a.size,a.pts,a.duration),(b.offset+10,b.size,b.pts,b.duration)); }
        let mut unknown = data.clone(); let mut p = 0;
        while p + 32 <= unknown.len() && &unknown[p..p+4] == b"wvpk" {
            let n = u32::from_le_bytes(unknown[p+4..p+8].try_into().unwrap()) as usize + 8;
            unknown[p+12..p+16].copy_from_slice(&u32::MAX.to_le_bytes()); p += n;
        }
        assert_eq!(crate::demux_lossless::format(&unknown).unwrap().frames, u64::from(rate+173));
        assert_eq!(crate::demux_lossless::parse(&unknown).unwrap().packets, index.packets);
        let mut empty = [0u8;32]; empty[..4].copy_from_slice(b"wvpk"); empty[4..8].copy_from_slice(&24u32.to_le_bytes()); empty[8..10].copy_from_slice(&1040u16.to_le_bytes());
        let mut with_empty = empty.to_vec(); with_empty.extend_from_slice(&data);
        let idx = crate::demux_lossless::parse(&with_empty).unwrap();
        for (a,b) in idx.packets.iter().zip(&index.packets) { assert_eq!((a.offset,a.size,a.pts,a.duration),(b.offset+32,b.size,b.pts,b.duration)); }
        assert!(crate::demux_lossless::parse(&data[..index.packets.last().unwrap().offset + index.packets.last().unwrap().size - 1]).is_none());
    }
}
