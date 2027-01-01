//! Fail-closed adapter for Blood's supported legacy container subset.
use crate::splitter_api::{Index, LIMIT};

unsafe extern "C" {
    fn redux_demux_legacy_parse(data: *const u8, len: usize, out: *mut i64, out_len: usize) -> u64;
    fn redux_demux_legacy_bink_refine(data:*const u8,len:usize,records:*mut i64,records_len:usize,result:*mut i64,result_len:usize)->u32;
}

pub fn parse(data: &[u8]) -> Option<Index> {
    parse_impl(data,false).map(|v|v.0)
}
fn parse_impl(data: &[u8], refine:bool) -> Option<(Index,Option<i64>)> {
    if data.len() > 256 * 1024 * 1024 { return None; }
    // Every supported packet consumes at least four bytes in the source.
    let capacity = LIMIT.min(data.len() / 4);
    let mut records = vec![0i64; capacity * 7];
    let count = usize::try_from(unsafe {
        redux_demux_legacy_parse(data.as_ptr(), data.len(), records.as_mut_ptr(), records.len())
    }).ok()?;
    if count == 0 || count > LIMIT { return None; }
    let format = if data.starts_with(b"BIK") || data.starts_with(b"KB2") { "bink" }
        else if matches!(data.get(4..6), Some([0x11 | 0x12 | 0x44, 0xaf])) { "flic" } else { "roq" };
    let mut end=[0i64;1];
    let refined=if refine && data.starts_with(b"BIK") {
        if unsafe { redux_demux_legacy_bink_refine(data.as_ptr(),data.len(),records.as_mut_ptr(),count*7,end.as_mut_ptr(),end.len()) } != 1 { return None; }
        Some(end[0])
    } else { None };
    let mut index = Index::new(format);
    for row in records[..count * 7].chunks_exact(7) {
        let stream = i32::try_from(row[0]).ok()?;
        let offset = usize::try_from(row[1]).ok()?;
        let size = usize::try_from(row[2]).ok()?;
        if offset.checked_add(size)? > data.len() || !(0..=1).contains(&row[6]) { return None; }
        index.push(stream, offset, size, row[3], row[4], row[5], row[6] != 0)?;
    }
    Some((index,refined))
}

unsafe extern "C" {
    fn redux_demux_legacy_direct(data: *const u8, len: usize, out: *mut i64, out_len: usize) -> u64;
}

/// Build decoder descriptors only when Blood has packetized the entire input.
pub fn direct(data: &[u8]) -> Option<crate::splitter_api::Direct> {
    use crate::splitter_api::{Direct, Stream, UNKNOWN};
    let (index,refined_duration) = parse_impl(data,true)?;
    let mut meta = vec![0i64; 2 + 257 * 18];
    let n = usize::try_from(unsafe {
        redux_demux_legacy_direct(data.as_ptr(), data.len(), meta.as_mut_ptr(), meta.len())
    }).ok()?;
    if n == 0 || n > 257 || 2 + n * 18 > meta.len() { return None; }
    let mut streams = Vec::with_capacity(n);
    for r in meta[2..2 + n * 18].chunks_exact(18) {
        let codec = match r[0] {
            1 => "binkvideo", 2 => "binkaudio_rdft", 3 => "binkaudio_dct",
            4 => "flic", 5 => "pcm_u8", 6 => "roq", 7 => "roq_dpcm", _ => return None,
        };
        let offset = usize::try_from(r[13]).ok()?;
        let len = usize::try_from(r[14]).ok()?;
        let extradata = data.get(offset..offset.checked_add(len)?)?.to_vec();
        streams.push(Stream {
            codec: codec.to_string(), kind: i32::try_from(r[1]).ok()?,
            width: u32::try_from(r[2]).ok()?, height: u32::try_from(r[3]).ok()?,
            frame_rate: (u32::try_from(r[4]).ok()?, u32::try_from(r[5]).ok()?),
            sample_rate: u32::try_from(r[6]).ok()?, channels: u32::try_from(r[7]).ok()?,
            channel_mask: u64::try_from(r[8]).ok()?, bits: u32::try_from(r[9]).ok()?,
            block_align: u32::try_from(r[10]).ok()?, bit_rate: u64::try_from(r[11]).ok()?,
            codec_tag: u32::try_from(r[12]).ok()?, extradata, id: i32::try_from(r[15]).ok()?,
            time_base: (u32::try_from(r[16]).ok()?, u32::try_from(r[17]).ok()?),
            ..Stream::default()
        });
    }
    if index.packets.iter().any(|p| usize::try_from(p.stream).map_or(true, |i| i >= n)) { return None; }
    let mut direct = Direct::new(index, streams);
    direct.duration_us = refined_duration.unwrap_or(if meta[1] < 0 { UNKNOWN } else { meta[1] });
    Some(direct)
}

#[cfg(test)]
mod tests {
    use super::{direct,parse};
    #[test]
    fn flic_prefix_and_ring_frames() {
        let mut b=vec![0u8;176];
        b[0..4].copy_from_slice(&176u32.to_le_bytes()); b[4..6].copy_from_slice(&0xaf12u16.to_le_bytes());
        b[6..8].copy_from_slice(&1u16.to_le_bytes()); b[8..10].copy_from_slice(&32u16.to_le_bytes());
        b[10..12].copy_from_slice(&32u16.to_le_bytes()); b[12..14].copy_from_slice(&8u16.to_le_bytes()); b[16..20].copy_from_slice(&40u32.to_le_bytes());
        b[128..132].copy_from_slice(&16u32.to_le_bytes()); b[132..134].copy_from_slice(&0xf100u16.to_le_bytes());
        for at in [144,160] { b[at..at+4].copy_from_slice(&16u32.to_le_bytes()); b[at+4..at+6].copy_from_slice(&0xf1fau16.to_le_bytes()); }
        let d=direct(&b).unwrap(); assert_eq!(d.index.packets.len(),2); assert_eq!(d.index.packets[1].pts,40000);
        b[128]=255; assert!(direct(&b).is_none());
    }
    #[test]
    fn bink_direct_uses_reported_audio_sample_count() {
        let mut b=vec![0u8;84]; b[..4].copy_from_slice(b"BIKi");
        for (at,v) in [(4,76u32),(8,1),(12,16),(20,32),(24,32),(28,30),(32,1),(40,1),(44,8),(52,7),(56,60),(60,8),(64,1920)] { b[at..at+4].copy_from_slice(&v.to_le_bytes()); }
        b[48..50].copy_from_slice(&22050u16.to_le_bytes());
        // One eight-byte audio block and twelve-byte video block.
        let raw=parse(&b).unwrap(); assert_eq!(raw.packets[0].duration,0);
        let d=direct(&b).unwrap(); assert_eq!(d.index.packets[0].duration,43537); assert_eq!(d.duration_us,43537);
        b[64]=1; assert!(direct(&b).is_none());
    }

    #[test] #[ignore = "requires REDUX_TEST_FFMPEG"]
    fn generated_roq_remains_indexable_and_decodable() {
        let _blood=crate::BloodThread::enter().unwrap();let dir=tempfile::tempdir().unwrap();let path=dir.path().join("fixture.roq");let ffmpeg=std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG");
        let result=std::process::Command::new(&ffmpeg).args(["-nostdin","-loglevel","error","-f","lavfi","-i","testsrc2=size=64x64:rate=30:duration=0.2","-c:v","roq","-threads","1","-y"]).arg(&path).output().unwrap();assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));let data=std::fs::read(&path).unwrap();let parsed=super::parse(&data).expect("RoQ packet index");let direct=super::direct(&data).expect("RoQ direct descriptor");assert_eq!(parsed.format,"roq");assert!(!parsed.packets.is_empty());assert_eq!(direct.index.packets.len(),parsed.packets.len());
        let decoded=std::process::Command::new(&ffmpeg).args(["-nostdin","-loglevel","error","-i"]).arg(&path).args(["-frames:v","1","-f","rawvideo","-pix_fmt","bgra","-threads","1","-"]).output().unwrap();assert!(decoded.status.success(),"{}",String::from_utf8_lossy(&decoded.stderr));assert_eq!(decoded.stdout.len(),64*64*4);assert!(decoded.stdout.chunks_exact(4).any(|p|p[0]!=0 || p[1]!=0 || p[2]!=0));
    }
}
