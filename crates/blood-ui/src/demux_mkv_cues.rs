//! ABI marshaling for Blood-validated Matroska cue packet ordinals.
use crate::splitter_api::Index;
unsafe extern "C" {
    fn redux_demux_mkv_cues(data: *const u8, len: usize, packets: *const i64, packets_len: usize, out: *mut u64, out_len: usize) -> u64;
}
pub(super) fn apply(data: &[u8], records: &[i64], index: &mut Index) {
    let mut out = vec![0u64; index.packets.len()];
    let count = unsafe { redux_demux_mkv_cues(data.as_ptr(), data.len(), records.as_ptr(), records.len(), out.as_mut_ptr(), out.len()) };
    let Ok(count) = usize::try_from(count) else { return };
    if count > out.len() { return; }
    let mut result = Vec::with_capacity(count);
    for &value in &out[..count] {
        let Ok(value) = usize::try_from(value) else { return };
        if value >= index.packets.len() || result.last().is_some_and(|&v| v >= value) || !index.packets[value].key { return; }
        result.push(value);
    }
    index.cue_packets = result;
}
#[cfg(test)]
mod tests {
    use super::*;
    fn run(data: &[u8], index: &mut Index) { let rows: Vec<i64> = index.packets.iter().flat_map(|p| [i64::from(p.stream),p.offset as i64,p.size as i64,p.pts,p.dts,p.duration,i64::from(p.key),i64::from(p.skip),i64::from(p.discard)]).collect(); apply(data,&rows,index); }
    fn elem(id: &[u8], body: &[u8]) -> Vec<u8> {
        assert!(body.len() < 127);
        let mut result = id.to_vec(); result.push(0x80 | body.len() as u8); result.extend(body); result
    }
    fn fixture(relative: u8, ordinal: u8, track: u8, time: u8, key: bool) -> (Vec<u8>, Index) {
        let mut t = elem(&[0xd7], &[1]); t.extend(elem(&[0x83], &[1]));
        let tracks = elem(&[0x16,0x54,0xae,0x6b], &elem(&[0xae], &t));
        let mut cb = elem(&[0xe7], &[0]);
        cb.extend(elem(&[0xa3], &[0x81,0,0,0x80,0x11]));
        let cluster = elem(&[0x1f,0x43,0xb6,0x75], &cb);
        let mut cp = elem(&[0xf7], &[track]);
        cp.extend(elem(&[0xf1], &[tracks.len() as u8]));
        cp.extend(elem(&[0xf0], &[relative]));
        cp.extend(elem(&[0x53,0x78], &[ordinal]));
        let mut point = elem(&[0xb3], &[time]); point.extend(elem(&[0xb7], &cp));
        let cues = elem(&[0x1c,0x53,0xbb,0x6b], &elem(&[0xbb], &point));
        let mut segment_body = tracks; segment_body.extend(cluster); segment_body.extend(cues);
        let mut file = elem(&[0x1a,0x45,0xdf,0xa3], &[]); file.extend(elem(&[0x18,0x53,0x80,0x67], &segment_body));
        let payload = file.windows(5).position(|w| w == [0x81,0,0,0x80,0x11]).unwrap() + 4;
        let mut index = Index::new("matroska"); index.push(0,payload,1,0,0,1,key).unwrap();
        (file,index)
    }
    #[test]
    fn cue_matching_requires_position_track_tick_ordinal_and_key() {
        let (data, mut index) = fixture(3,1,1,0,true); run(&data,&mut index); assert_eq!(index.cue_packets, vec![0]);
        for (relative,ordinal,track,time,key) in [(4,1,1,0,true),(3,2,1,0,true),(3,1,2,0,true),(3,1,1,1,true),(3,1,1,0,false)] {
            let (data, mut index) = fixture(relative,ordinal,track,time,key); run(&data,&mut index); assert!(index.cue_packets.is_empty());
        }
    }
}

