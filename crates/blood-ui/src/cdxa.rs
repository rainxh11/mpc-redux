//! Read-only local CD-XA and CD-quality PCM WAVE sector mapping.
use std::{fs::File, io::{BufReader, Read, Seek, SeekFrom}, path::{Component, Path, Prefix}};

unsafe extern "C" {
    fn redux_cdxa_riff(b: *const u8, n: usize, file_size: u64, out: *mut u64, out_len: usize) -> u32;
    fn redux_cdxa_edc_table(table: *mut u64, n: usize) -> u32;
    fn redux_cdxa_index(b: *const u8, n: usize, table: *const u64, tn: usize, base: u64, file_size: u64, sectors: u64, index: u64, state: *mut u64, sn: usize, out: *mut u64, on: usize) -> u32;
    fn redux_cdxa_layout_valid(base: u64, file_size: u64, sectors: u64) -> u32;
    fn redux_cdxa_layout_step(b: *const u8, n: usize, table: *const u64, tn: usize, index: u64, sectors: u64, state: *mut u64, sn: usize) -> u32;
    fn redux_cdxa_layout_finish(base: u64, file_size: u64, sectors: u64, state: *const u64, sn: usize, out: *mut u64, on: usize) -> u32;
}
unsafe extern "system" { fn GetDriveTypeW(root: *const u16) -> u32; }

fn local_disk(path: &Path) -> bool {
    let letter = match path.components().next() {
        Some(Component::Prefix(p)) => match p.kind() { Prefix::Disk(c) | Prefix::VerbatimDisk(c) => c, _ => return false },
        _ => return false,
    };
    if !path.has_root() { return false; }
    let root = [letter as u16, b':' as u16, b'\\' as u16, 0];
    // Reject optical drives, remote mappings, and unknown device paths.
    matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 6)
}

// Reject junctions and symbolic links before canonicalization can traverse them
// into a network share or an optical device.
fn no_reparse(path: &Path) -> bool {
    use std::os::windows::fs::MetadataExt;
    let mut current=std::path::PathBuf::new();
    for part in path.components() {
        match part {
            Component::Prefix(_) | Component::RootDir => current.push(part.as_os_str()),
            Component::Normal(name) => {
                current.push(name);
                let Ok(meta)=std::fs::symlink_metadata(&current) else { return false; };
                if meta.file_attributes() & 0x400 != 0 { return false; }
            }
            _ => return false,
        }
    }
    true
}

/// A validated strided physical extent for the CD-XA MPEG program stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub base: u64,
    pub sectors: u64,
    pub stride: u32,
    pub payload_offset: u32,
    pub payload_size: u32,
}

/// Validate every sector of a bounded local CD-XA image without retaining it.
/// Returns `None` for unsupported, malformed, changed, or cancelled input.
/// The caller must keep the source unchanged during subsequent strided reads.
pub fn layout(path: &str, interrupted: impl Fn() -> bool) -> Option<Layout> {
    if interrupted() { return None; }
    let input=Path::new(path);
    let extension=input.extension()?.to_str()?;
    if !["dat","bin","cdxa"].iter().any(|x| extension.eq_ignore_ascii_case(x)) { return None; }
    let full=if input.is_absolute() { input.to_owned() } else { std::env::current_dir().ok()?.join(input) };
    if !local_disk(&full) || !no_reparse(&full) || interrupted() { return None; }
    let canonical=std::fs::canonicalize(full).ok()?;
    if !local_disk(&canonical) || interrupted() { return None; }
    let file=File::open(&canonical).ok()?;
    let before=file.metadata().ok()?;
    if !before.is_file() || before.len() < 12 || before.len() > i64::MAX as u64 { return None; }
    let mut file=BufReader::with_capacity(256*1024,file);
    let mut header=vec![0u8;before.len().min(65536) as usize];
    file.read_exact(&mut header).ok()?;
    if interrupted() { return None; }
    let mut riff=[0u64;3];
    let kind=unsafe { redux_cdxa_riff(header.as_ptr(),header.len(),before.len(),riff.as_mut_ptr(),riff.len()) };
    let (base,bytes)=if kind==1 { (riff[0],riff[1]) } else {
        if kind!=0 || header.starts_with(b"RIFF") || before.len()%2352!=0 { return None; }
        (0,before.len())
    };
    let sectors=bytes/2352;
    if unsafe { redux_cdxa_layout_valid(base,before.len(),sectors) } == 0 { return None; }
    file.seek(SeekFrom::Start(base)).ok()?;
    let mut table=[0u64;256];
    if unsafe { redux_cdxa_edc_table(table.as_mut_ptr(),table.len()) }==0 { return None; }
    let mut state=[0u64;2];
    let mut sector=[0u8;2352];
    for index in 0..sectors {
        if interrupted() { return None; }
        file.read_exact(&mut sector).ok()?;
        if unsafe { redux_cdxa_layout_step(sector.as_ptr(),sector.len(),table.as_ptr(),table.len(),index,sectors,state.as_mut_ptr(),state.len()) } == 0 { return None; }
    }
    if interrupted() { return None; }
    let after=file.get_ref().metadata().ok()?;
    if before.len()!=after.len() || before.modified().ok()!=after.modified().ok() { return None; }
    let mut out=[0u64;5];
    if unsafe { redux_cdxa_layout_finish(base,before.len(),sectors,state.as_ptr(),state.len(),out.as_mut_ptr(),out.len()) } == 0 { return None; }
    Some(Layout { base:out[0], sectors:out[1], stride:u32::try_from(out[2]).ok()?, payload_offset:u32::try_from(out[3]).ok()?, payload_size:u32::try_from(out[4]).ok()? })
}

/// Return physical file ranges making one seekable logical media stream.
/// Unsupported, invalid, oversized or nonlocal input returns `None`.
pub fn ranges(path: &str) -> Option<Vec<(String,u64,u64)>> {
    let input=Path::new(path);
    let extension=input.extension()?.to_str()?;
    let is_wave=extension.eq_ignore_ascii_case("wav");
    if !is_wave && !["dat","bin","cdxa"].iter().any(|x| extension.eq_ignore_ascii_case(x)) { return None; }
    let full=if input.is_absolute() { input.to_owned() } else { std::env::current_dir().ok()?.join(input) };
    if !local_disk(&full) || !no_reparse(&full) { return None; }
    let canonical=std::fs::canonicalize(full).ok()?;
    if !local_disk(&canonical) { return None; }
    let file=File::open(&canonical).ok()?;
    let meta=file.metadata().ok()?;
    if !meta.is_file() || meta.len() < 12 || meta.len() > i64::MAX as u64 { return None; }
    let name=canonical.to_str()?.to_owned();
    let mut file=BufReader::new(file);
    let mut header=vec![0u8;meta.len().min(65536) as usize];
    file.read_exact(&mut header).ok()?;
    let mut riff=[0u64;3];
    let kind=unsafe { redux_cdxa_riff(header.as_ptr(),header.len(),meta.len(),riff.as_mut_ptr(),riff.len()) };
    if is_wave && kind!=2 { return None; }
    if kind==2 { return Some(vec![(name,0,riff[2])]); }
    let (base,bytes)=if kind==1 { (riff[0],riff[1]) } else {
        if header.starts_with(b"RIFF") || meta.len()%2352!=0 { return None; }
        (0,meta.len())
    };
    let sectors=bytes/2352;
    // At most 1000 lead-in sectors plus the decoder's 4096 range limit.
    if sectors==0 || sectors>5096 { return None; }
    file.seek(SeekFrom::Start(base)).ok()?;
    let mut table=[0u64;256];
    if unsafe { redux_cdxa_edc_table(table.as_mut_ptr(),table.len()) }==0 { return None; }
    let mut state=[0u64;2];
    let mut sector=[0u8;2352];
    let mut result=Vec::new();
    for index in 0..sectors {
        file.read_exact(&mut sector).ok()?;
        let mut record=[0u64;2];
        let action=unsafe { redux_cdxa_index(sector.as_ptr(),sector.len(),table.as_ptr(),table.len(),base,meta.len(),sectors,index,state.as_mut_ptr(),state.len(),record.as_mut_ptr(),record.len()) };
        match action {
            1 => (),
            2 => result.push((name.clone(),record[0],record[1])),
            _ => return None,
        }
    }
    if result.is_empty() { None } else { Some(result) }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn path(name: &str) -> std::path::PathBuf { std::env::temp_dir().join(format!("blood-cdxa-{}-{name}",std::process::id())) }
    fn sector(payload: &[u8], with_edc: bool) -> Vec<u8> {
        let mut s=vec![0u8;2352];
        s[1..11].fill(255); s[15]=2; s[18]=0x20; s[22]=0x20;
        s[24..24+payload.len()].copy_from_slice(payload);
        if with_edc {
            let mut crc=0u32;
            for &byte in &s[16..2348] { crc^=byte as u32; for _ in 0..8 { crc=if crc & 1 != 0 { (crc>>1)^0xd8018001 } else { crc>>1 }; } }
            s[2348..].copy_from_slice(&crc.to_le_bytes());
        }
        s
    }
    fn riff(kind: &[u8;4], data: &[u8]) -> Vec<u8> {
        let mut out=b"RIFF\0\0\0\0CDXAf\x6dt \x10\0\0\0".to_vec();
        out[8..12].copy_from_slice(kind); out.extend_from_slice(&[0;16]); out.extend_from_slice(b"data"); out.extend_from_slice(&(data.len() as u32).to_le_bytes()); out.extend_from_slice(data);
        let size=(out.len()-8) as u32; out[4..8].copy_from_slice(&size.to_le_bytes()); out
    }
    fn materialize(rows: &[(String,u64,u64)]) -> Vec<u8> {
        let mut bytes=Vec::new();
        for (name,pos,len) in rows { let mut file=File::open(name).unwrap(); file.seek(SeekFrom::Start(*pos)).unwrap(); let mut data=vec![0;*len as usize]; file.read_exact(&mut data).unwrap(); bytes.extend(data); }
        bytes
    }
    #[test]
    fn xa_skips_lead_sectors_maps_payload_and_rejects_corruption() {
        let file=path("sample.dat");
        let mut payload=vec![0;2324]; payload[..5].copy_from_slice(&[0,0,1,0xba,0x44]); payload[2323]=0x57;
        let mut raw=sector(&[0],false); raw.extend(sector(&payload,true)); raw.extend(sector(&[0x12,0x34],false));
        std::fs::write(&file,riff(b"CDXA",&raw)).unwrap();
        let rows=ranges(file.to_str().unwrap()).unwrap();
        assert_eq!(rows.len(),2); assert_eq!(rows[0].1,44+2352+24); assert_eq!(rows[1].1,44+2*2352+24);
        let joined=materialize(&rows); assert_eq!(&joined[..2324],payload); assert_eq!(&joined[2324..2326],&[0x12,0x34]);
        let mut corrupt=riff(b"CDXA",&raw); corrupt[44+2352+100]^=1; std::fs::write(&file,corrupt).unwrap(); assert!(ranges(file.to_str().unwrap()).is_none());
        std::fs::remove_file(file).unwrap();
    }
    #[test]
    fn cd_quality_wave_requires_exact_format_and_full_sector() {
        let file=path("audio.wav");
        let mut b=riff(b"WAVE",&vec![0;2352]);
        b[20..22].copy_from_slice(&1u16.to_le_bytes()); b[22..24].copy_from_slice(&2u16.to_le_bytes());
        b[24..28].copy_from_slice(&44100u32.to_le_bytes()); b[28..32].copy_from_slice(&176400u32.to_le_bytes());
        b[32..34].copy_from_slice(&4u16.to_le_bytes()); b[34..36].copy_from_slice(&16u16.to_le_bytes());
        std::fs::write(&file,&b).unwrap(); let rows=ranges(file.to_str().unwrap()).unwrap(); assert_eq!(materialize(&rows),b);
        b[24]=0; std::fs::write(&file,&b).unwrap(); assert!(ranges(file.to_str().unwrap()).is_none());
        std::fs::remove_file(file).unwrap();
    }
    #[test]
    fn rejects_unknown_extension_remote_path_and_oversized_input() {
        assert!(ranges(r"\\example.invalid\a.dat").is_none());
        assert!(ranges("generated.mpg").is_none());
        let file=path("oversized.bin"); let f=File::create(&file).unwrap(); f.set_len(5097*2352).unwrap(); drop(f);
        assert!(ranges(file.to_str().unwrap()).is_none()); std::fs::remove_file(file).unwrap();
    }
    #[test]
    fn strided_layout_scans_large_image_and_rejects_late_corruption_and_cancellation() {
        use std::{cell::Cell, io::Write};
        let file=path("large.bin");
        let lead=sector(&[0],false);
        let start=sector(&[0,0,1,0xba,0x21],true);
        let valid=sector(&[0x54,0x11],true);
        let mut f=File::create(&file).unwrap();
        f.write_all(&lead).unwrap(); f.write_all(&start).unwrap();
        for _ in 0..5000 { f.write_all(&valid).unwrap(); }
        drop(f);
        let name=file.to_str().unwrap();
        let found=layout(name,||false).unwrap();
        assert_eq!(found,Layout {base:2352,sectors:5001,stride:2352,payload_offset:24,payload_size:2324});
        assert!(ranges(name).is_none());
        let checks=Cell::new(0u32);
        assert!(layout(name,|| { checks.set(checks.get()+1); checks.get()>123 }).is_none());
        assert_eq!(checks.get(),124);
        assert!(layout(name,||true).is_none());
        let mut f=std::fs::OpenOptions::new().write(true).open(&file).unwrap();
        f.seek(SeekFrom::Start(5001*2352+100)).unwrap(); f.write_all(&[0x8f]).unwrap(); drop(f);
        assert!(layout(name,||false).is_none());
        std::fs::remove_file(file).unwrap();
    }
    #[test]
    fn strided_layout_reads_riff_header_and_rejects_unrecognized_sources() {
        let file=path("layout.cdxa");
        let mut raw=sector(&[0],false); raw.extend(sector(&[0,0,1,0xba,0x44],false));
        std::fs::write(&file,riff(b"CDXA",&raw)).unwrap();
        assert_eq!(layout(file.to_str().unwrap(),||false),Some(Layout {base:44+2352,sectors:1,stride:2352,payload_offset:24,payload_size:2324}));
        assert!(layout(r"\\example.invalid\remote.dat",||false).is_none());
        assert!(layout("generated.mpg",||false).is_none());
        std::fs::remove_file(file).unwrap();
    }
}
