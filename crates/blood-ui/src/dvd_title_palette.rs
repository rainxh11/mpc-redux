//! Read authored title-PGC palette metadata as VobSub extradata.
use std::{io::Read, path::{Path, PathBuf}};

unsafe extern "C" {
    fn redux_dvd_title_palette_header(data: *const u8, len: usize, pgc: u32, out: *mut u8, cap: usize) -> u64;
}

fn header(data: &[u8], pgc: u32) -> Result<Vec<u8>, String> {
    let mut header = [0u8; 256];
    let n = unsafe { redux_dvd_title_palette_header(data.as_ptr(), data.len(), pgc, header.as_mut_ptr(), header.len()) };
    let n = usize::try_from(n).ok().filter(|n| *n > 0 && *n <= header.len()).ok_or("Invalid VTS title PGC palette")?;
    Ok(header[..n].to_vec())
}

/// Read the title PGC's palette from a VTS IFO or a numbered title VOB path.
/// `pgc` is the one-based VTS_PGCIT index. The returned bytes can be passed
/// directly to `Subtitles::set_extradata` for a `dvd_subtitle` stream.
pub fn header_for_vts(active_vts: &Path, pgc: u32) -> Result<Vec<u8>, String> {
    let file = active_vts.file_name().and_then(|n| n.to_str()).ok_or("Invalid VTS filename")?;
    let upper = file.to_ascii_uppercase();
    let b = upper.as_bytes();
    if b.len() != 12 || &b[..4] != b"VTS_" || !b[4].is_ascii_digit() || !b[5].is_ascii_digit() || &b[6..7] != b"_" || &b[8..9] != b"." || (b[4] == b'0' && b[5] == b'0') { return Err("Invalid VTS filename".into()); }
    let ifo: PathBuf = if b[7] == b'0' && &b[9..] == b"IFO" {
        active_vts.to_path_buf()
    } else if (b'1'..=b'9').contains(&b[7]) && &b[9..] == b"VOB" {
        active_vts.with_file_name(format!("VTS_{}{}_0.IFO", char::from(b[4]), char::from(b[5])))
    } else { return Err("Expected title VOB or VTS IFO".into()); };
    let file = std::fs::File::open(&ifo).map_err(|e| format!("{}: {e}", ifo.display()))?;
    let metadata = file.metadata().map_err(|e| format!("{}: {e}", ifo.display()))?;
    if !metadata.is_file() || metadata.len() > 16 * 1024 * 1024 { return Err("VTS IFO is not a bounded regular file".into()); }
    let mut data = Vec::new();
    file.take(16 * 1024 * 1024 + 1).read_to_end(&mut data).map_err(|e| format!("{}: {e}", ifo.display()))?;
    if data.len() > 16 * 1024 * 1024 { return Err("VTS IFO is too large".into()); }
    header(&data, pgc)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_pgc_and_color_header() {
        let mut data=vec![0u8;4096]; data[..12].copy_from_slice(b"DVDVIDEO-VTS");
        data[204..208].copy_from_slice(&1u32.to_be_bytes()); data[512]=0x10;
        data[2048..2050].copy_from_slice(&1u16.to_be_bytes()); data[2052..2056].copy_from_slice(&511u32.to_be_bytes());
        data[2060..2064].copy_from_slice(&16u32.to_be_bytes());
        let pgc=2064; for i in 0..16 { data[pgc+164+i*4..pgc+168+i*4].copy_from_slice(&[0,16,128,128]); }
        data[pgc+164..pgc+168].copy_from_slice(&[0,170,16,166]);
        let output=String::from_utf8(header(&data,1).unwrap()).unwrap();
        assert!(output.starts_with("size: 720x576\npalette: 00ffff, 000000"));
        assert!(header(&data,0).is_err()); assert!(header(&data,2).is_err());
        for i in 0..16 { let mut nonzero=data.clone(); nonzero[pgc+164+i*4]=1; assert!(header(&nonzero,1).is_err()); }
        let mut bad=data.clone(); bad[2060..2064].copy_from_slice(&510u32.to_be_bytes()); assert!(header(&bad,1).is_err());
        for end in [0,11,207,513,2048,2055,pgc+227] { assert!(header(&data[..end],1).is_err()); }
        let mut bad=data.clone(); bad[512]=0x20; assert!(header(&bad,1).is_err());
        let mut bad=data.clone(); bad[0]=0; assert!(header(&bad,1).is_err());
        let mut bad=data.clone(); bad[204..208].fill(0); assert!(header(&bad,1).is_err());
        let mut bad=data.clone(); bad[2048..2050].copy_from_slice(&2u16.to_be_bytes());
        bad[2068..2072].copy_from_slice(&16u32.to_be_bytes()); assert!(header(&bad,1).is_err());
        for (format, size, expected) in [(0,0,"720x480"),(1,0,"720x576"),(0,1,"704x480"),(1,2,"352x576"),(1,3,"352x288")] {
            let mut variant=data.clone(); variant[512]=format<<4; variant[513]=size<<2;
            assert!(std::str::from_utf8(&header(&variant,1).unwrap()).unwrap().starts_with(&format!("size: {expected}\n")));
        }
    }
}
