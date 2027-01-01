//! Fragmented MP4 packet and direct codec metadata adapters.
unsafe extern "C" {
    fn redux_demux_fmp4_parse(data: *const u8, len: u64, out: *mut i64, out_len: u64) -> u64;
    fn redux_demux_fmp4_direct(data: *const u8, len: u64, rows: *const i64, rows_len: u64, out: *mut i64, out_len: u64) -> u64;
}

fn packet_rows(data: &[u8]) -> Option<Vec<i64>> {
    if data.len() > 256 * 1024 * 1024 { return None; }
    let mut rows = vec![0i64; crate::splitter_api::LIMIT * 9];
    let count = unsafe { redux_demux_fmp4_parse(data.as_ptr(), data.len() as u64, rows.as_mut_ptr(), rows.len() as u64) };
    let count = usize::try_from(count).ok()?;
    if count == 0 || count > crate::splitter_api::LIMIT { return None; }
    rows.truncate(count.checked_mul(9)?);
    Some(rows)
}

fn index(data: &[u8], rows: &[i64]) -> Option<crate::splitter_api::Index> {
    let mut index = crate::splitter_api::Index::new("fmp4");
    for row in rows.chunks_exact(9) {
        let offset = usize::try_from(row[1]).ok()?;
        let size = usize::try_from(row[2]).ok()?;
        if offset.checked_add(size)? > data.len() || !(0..=1).contains(&row[6]) { return None; }
        index.push(i32::try_from(row[0]).ok()?, offset, size, row[3], row[4], row[5], row[6] != 0)?;
        let packet = index.packets.last_mut()?;
        packet.skip = u32::try_from(row[7]).ok()?;
        packet.discard = u32::try_from(row[8]).ok()?;
    }
    Some(index)
}

pub fn parse(data: &[u8]) -> Option<crate::splitter_api::Index> {
    index(data, &packet_rows(data)?)
}

pub fn direct(data: &[u8]) -> Option<crate::splitter_api::Direct> {
    let rows = packet_rows(data)?;
    let mut meta = [0i64; 323];
    let n = unsafe { redux_demux_fmp4_direct(data.as_ptr(), data.len() as u64, rows.as_ptr(), rows.len() as u64, meta.as_mut_ptr(), meta.len() as u64) };
    let n = usize::try_from(n).ok()?;
    if n == 0 || n > 16 || meta[0] != n as i64 { return None; }
    let mut streams = Vec::with_capacity(n);
    for m in meta[2..2+n*20].chunks_exact(20) {
        let offset = usize::try_from(m[2]).ok()?;
        let len = usize::try_from(m[3]).ok()?;
        let extra = data.get(offset..offset.checked_add(len)?)?.to_vec();
        let code = u16::try_from(m[12]).ok()?;
        let mut language = String::new();
        if code != 0 {
            for shift in [10, 5, 0] {
                let letter = ((code >> shift) & 31) as u8;
                if !(1..=26).contains(&letter) { return None; }
                language.push(char::from(letter + 96));
            }
        }
        let codec = match (m[0],m[1]) { (1,1) => "h264", (2,2) => "aac", _ => return None };
        let stream = crate::splitter_api::Stream {
            kind: i32::try_from(m[0]).ok()?, codec: codec.to_owned(), extradata: extra,
            width: u32::try_from(m[4]).ok()?, height: u32::try_from(m[5]).ok()?,
            sample_rate: u32::try_from(m[6]).ok()?, channels: u32::try_from(m[7]).ok()?,
            channel_mask: u64::try_from(m[8]).ok()?, bit_rate: u64::try_from(m[9]).ok()?,
            codec_tag: u32::try_from(m[10]).ok()?, id: i32::try_from(m[11]).ok()?, language,
            default: match m[13] { 0 => false, 1 => true, _ => return None },
            aspect: (u32::try_from(m[14]).ok()?,u32::try_from(m[15]).ok()?),
            frame_rate: (u32::try_from(m[16]).ok()?,u32::try_from(m[17]).ok()?),
            time_base: (u32::try_from(m[18]).ok()?,u32::try_from(m[19]).ok()?),
            ..Default::default()
        };
        streams.push(stream);
    }
    let mut direct = crate::splitter_api::Direct::new(index(data, &rows)?, streams);
    direct.origin_us = meta[1];
    if meta[322] <= 0 { return None; }
    direct.duration_us = meta[322];
    Some(direct)
}
