//! Bounded, read-only DVB service information for local MPEG transport streams.
use std::{collections::{BTreeMap, BTreeSet, HashMap}, fs::File, io::Read};

unsafe extern "C" {
    fn redux_dvb_packet(b: *const u8, n: usize, buf: *mut u8, bn: usize, st: *mut u64, sn: usize, out: *mut u8, on: usize, used: *mut u64, un: usize) -> u32;
    fn redux_dvb_live_table_action(old:u32, old_last:u32, version:u32, number:u32, last:u32, slot:u32) -> u32;
    fn redux_dvb_table(b: *const u8, n: usize, pid: u32, out: *mut u64, on: usize) -> u32;
    fn redux_dvb_text_encoding(b: *const u8, n: usize, out: *mut u64, on: usize) -> u32;
    fn redux_dvb_pat_entry(b: *const u8, n: usize, p: u64, out: *mut u64, on: usize) -> u64;
    fn redux_dvb_pmt_header(b: *const u8, n: usize, out: *mut u64, on: usize) -> u32;
    fn redux_dvb_service(b: *const u8, n: usize, p: u64, out: *mut u64, on: usize) -> u64;
    fn redux_dvb_stream(b: *const u8, n: usize, p: u64, out: *mut u64, on: usize) -> u64;
    fn redux_dvb_stream_language(b: *const u8, n: usize, p: u64, kind: u32, index: u64, out: *mut u64, on: usize) -> u32;
    fn redux_dvb_event(b: *const u8, n: usize, p: u64, out: *mut u64, on: usize) -> u64;
}

unsafe extern "system" {
    fn MultiByteToWideChar(code_page: u32, flags: u32, bytes: *const u8, count: i32, wide: *mut u16, capacity: i32) -> i32;
    fn GetDriveTypeW(root: *const u16) -> u32;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stream { pub pid: u16, pub stream_type: u8, pub language: Option<String>, pub subtitle_type: Option<u8>, pub composition_page: Option<u16>, pub ancillary_page: Option<u16> }
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event { pub id: u16, pub start_utc: i64, pub duration_seconds: u32, pub language: Option<String>, pub name: String, pub description: String }
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Service {
    pub id: u16, pub transport_stream_id: u16, pub original_network_id: Option<u16>,
    pub pmt_pid: Option<u16>, pub pcr_pid: Option<u16>, pub service_type: Option<u8>,
    pub name: String, pub provider: String, pub encrypted: bool,
    pub audio: Vec<Stream>, pub subtitles: Vec<Stream>, pub events: Vec<Event>,
}
#[derive(Clone, Debug, Default)]
pub struct Catalogue { pub services: Vec<Service>, pub bytes_scanned: u64, pub truncated: bool }

const LIMIT: u64 = 32 * 1024 * 1024;
const MAX_SECTIONS: usize = 4096;
const MAX_SERVICES: usize = 1024;
const MAX_EVENTS: usize = 16384;
const MAX_STREAMS_PER_SERVICE: usize = 256;
struct Assembler { buffer: Vec<u8>, state: [u64; 2] }
impl Assembler { fn new() -> Self { Self { buffer: vec![0; 4096], state: [0, 16] } } }
fn be16(b: &[u8], p: usize) -> u16 { u16::from_be_bytes([b[p], b[p + 1]]) }
fn bytes<'a>(b: &'a [u8], p: u64, n: u64) -> &'a [u8] {
    usize::try_from(p).ok().zip(usize::try_from(n).ok()).and_then(|(p,n)| p.checked_add(n).and_then(|e| b.get(p..e))).unwrap_or(&[])
}
fn language(b: &[u8], p: u64) -> Option<String> {
    let raw = bytes(b,p,3);
    if raw.len() == 3 && raw.iter().all(u8::is_ascii_alphabetic) { Some(String::from_utf8_lossy(raw).to_ascii_lowercase()) } else { None }
}
fn text(b: &[u8]) -> String {
    if b.is_empty() { return String::new(); }
    let mut encoding=[0u64;2];
    if unsafe { redux_dvb_text_encoding(b.as_ptr(),b.len(),encoding.as_mut_ptr(),2) } == 0 { return String::new(); }
    let cp=encoding[0] as u32;
    let data=&b[encoding[1] as usize..];
    if cp==65001 { return String::from_utf8_lossy(data).into_owned(); }
    if cp==1200 { return String::from_utf16_lossy(&data.chunks_exact(2).map(|c| u16::from_be_bytes([c[0],c[1]])).collect::<Vec<_>>()); }
    if data.is_empty() { return String::new(); }
    let mut wide = vec![0u16; data.len()];
    let n = unsafe { MultiByteToWideChar(cp, 0, data.as_ptr(), data.len() as i32, wide.as_mut_ptr(), wide.len() as i32) };
    if n <= 0 { return String::new(); }
    String::from_utf16_lossy(&wide[..n as usize]).replace('\u{0086}', "").replace('\u{0087}', "").replace('\u{008a}', "\n")
}

type Key = (u16,u8,u16,u8);
fn local_disk(path: &std::path::Path) -> bool {
    use std::path::{Component, Prefix};
    let letter = match path.components().next() {
        Some(Component::Prefix(p)) => match p.kind() { Prefix::Disk(c) | Prefix::VerbatimDisk(c) => c, _ => return false },
        _ => return false,
    };
    if !path.has_root() { return false; }
    let root = [letter as u16, b':' as u16, b'\\' as u16, 0];
    matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 6)
}
// Validate every entry before a newer version can supersede a complete table.
fn valid_entries(kind: u32, b: &[u8]) -> bool {
    let end=(b.len()-4) as u64;
    let mut header=[0u64;3];
    let mut pos=match kind {
        1 => 8,
        2 => { if unsafe { redux_dvb_pmt_header(b.as_ptr(),b.len(),header.as_mut_ptr(),3) }==0 { return false; } header[2] },
        3 | 4 => 11,
        5 | 6 => 14,
        _ => return false,
    };
    while pos<end {
        let mut values=[0u64;8];
        let next=unsafe { match kind {
            1 => redux_dvb_pat_entry(b.as_ptr(),b.len(),pos,values.as_mut_ptr(),2),
            2 => redux_dvb_stream(b.as_ptr(),b.len(),pos,values.as_mut_ptr(),4),
            3 | 4 => redux_dvb_service(b.as_ptr(),b.len(),pos,values.as_mut_ptr(),7),
            _ => redux_dvb_event(b.as_ptr(),b.len(),pos,values.as_mut_ptr(),8),
        }};
        if next<=pos || next>end { return false; }
        pos=next;
    }
    pos==end
}
#[derive(Default)]
struct TableVersion { version: u8, last: u8, sections: BTreeMap<u8, Vec<u8>> }
impl TableVersion {
    fn complete(&self) -> bool { self.sections.len() == usize::from(self.last) + 1 }
}
#[derive(Default)]
struct TableVersions { current: Option<TableVersion>, previous: Option<TableVersion> }
fn retain_section(pid: u16, b: &[u8], tables: &mut BTreeMap<(u16,u8,u16),TableVersions>, pids: &mut BTreeSet<u16>, retained: &mut usize, limited: &mut bool) {
    let mut h=[0u64;6];
    let kind=unsafe { redux_dvb_table(b.as_ptr(),b.len(),pid as u32,h.as_mut_ptr(),h.len()) };
    if kind == 0 || !valid_entries(kind,b) { return; }
    let table=(pid,h[0] as u8,h[1] as u16);
    let version=h[2] as u8; let number=h[3] as u8; let last=b[7];
    // A conflicting section or last-section number cannot replace validated data.
    let entry=tables.entry(table).or_default();
    let current=entry.current.as_ref();
    let slot=match current.and_then(|c|c.sections.get(&number)) {
        None => 0,
        Some(old) if old == b => 1,
        Some(_) => 2,
    };
    let action=unsafe { redux_dvb_live_table_action(current.map_or(32,|c|u32::from(c.version)),current.map_or(0,|c|u32::from(c.last)),version.into(),number.into(),last.into(),slot) };
    if action==0 || action==3 { return; }
    if *retained >= MAX_SECTIONS { *limited=true; return; }
    if entry.current.as_ref().is_none_or(|c| c.version != version) {
        if let Some(old)=entry.current.take() {
            if old.complete() {
                if let Some(previous)=entry.previous.replace(old) { *retained-=previous.sections.len(); }
            } else { *retained-=old.sections.len(); }
        }
        entry.current=Some(TableVersion { version,last,sections:BTreeMap::new() });
    }
    if table.1 == 0 {
        let mut p=8;
        while (p as usize)<b.len()-4 {
            let mut r=[0;2];
            let next=unsafe { redux_dvb_pat_entry(b.as_ptr(),b.len(),p,r.as_mut_ptr(),2) };
            if next==0 { return; }
            if r[0]!=0 && r[1]<8191 {
                if pids.len()<256 || pids.contains(&(r[1] as u16)) { pids.insert(r[1] as u16); } else { *limited=true; }
            }
            p=next;
        }
    }
    entry.current.as_mut().unwrap().sections.insert(number,b.to_vec());
    *retained+=1;
    if entry.current.as_ref().unwrap().complete() {
        if let Some(previous)=entry.previous.take() { *retained-=previous.sections.len(); }
    }
}
fn select_sections(tables: BTreeMap<(u16,u8,u16),TableVersions>, limited: &mut bool) -> BTreeMap<Key,Vec<u8>> {
    let mut result=BTreeMap::new();
    for ((pid,typ,ext), versions) in tables {
        let Some(current)=versions.current else { continue; };
        let selected=if current.complete() { current } else {
            *limited=true;
            versions.previous.unwrap_or(current)
        };
        for (number, section) in selected.sections { result.insert((pid,typ,ext,number),section); }
    }
    result
}

/// Scan a bounded prefix of a local 188-byte MPEG transport stream.
pub fn catalogue(path: &str) -> Option<Catalogue> {
    let input = std::path::Path::new(path);
    let full = if input.is_absolute() { input.to_owned() } else { std::env::current_dir().ok()?.join(input) };
    if !local_disk(&full) { return None; }
    let path = std::fs::canonicalize(full).ok()?;
    if !local_disk(&path) { return None; }
    let file = File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    if !file.metadata().ok()?.is_file() { return None; }
    let mut data = Vec::new();
    file.take(LIMIT).read_to_end(&mut data).ok()?;
    catalogue_data(&data,length)
}

fn catalogue_data(data: &[u8], length: u64) -> Option<Catalogue> {
    if data.len() < 188 * 3 || data[0] != 0x47 || data[188] != 0x47 || data[376] != 0x47 { return None; }
    let mut pids = BTreeSet::from([0u16,17,18]);
    let mut assemblers: HashMap<u16,Assembler> = HashMap::new();
    let mut tables = BTreeMap::new();
    let mut retained=0;
    let mut limited=length>LIMIT || data.len()%188 != 0;
    let mut scanned=0u64;
    let mut out = vec![0u8;8192];
    for packet in data.chunks_exact(188) {
        if packet[0] != 0x47 { limited=true; break; }
        scanned+=188;
        let pid = (((packet[1] & 31) as u16) << 8) | packet[2] as u16;
        if !pids.contains(&pid) { continue; }
        let a = assemblers.entry(pid).or_insert_with(Assembler::new);
        let mut used = [0u64];
        let ok = unsafe { redux_dvb_packet(packet.as_ptr(),188,a.buffer.as_mut_ptr(),a.buffer.len(),a.state.as_mut_ptr(),a.state.len(),out.as_mut_ptr(),out.len(),used.as_mut_ptr(),1) };
        if ok == 0 { continue; }
        let mut p = 0;
        while p + 2 <= used[0] as usize {
            let n = be16(&out,p) as usize;
            p += 2;
            if p + n > used[0] as usize { break; }
            retain_section(pid,&out[p..p+n],&mut tables,&mut pids,&mut retained,&mut limited);
            p += n;
        }
    }
    let sections=select_sections(tables,&mut limited);
    let mut services: BTreeMap<(u16,u16),Service> = BTreeMap::new();
    for (&(_,typ,ext,_), b) in &sections {
        if typ != 0 { continue; }
        let mut p = 8;
        while (p as usize) < b.len()-4 {
            let mut r = [0;2];
            let next = unsafe { redux_dvb_pat_entry(b.as_ptr(),b.len(),p,r.as_mut_ptr(),2) };
            if next == 0 { break; }
            if r[0] != 0 {
                let key=(ext,r[0] as u16);
                if services.len() >= MAX_SERVICES && !services.contains_key(&key) { limited=true; p=next; continue; }
                let s = services.entry(key).or_default(); s.transport_stream_id=ext; s.id=r[0] as u16; s.pmt_pid=Some(r[1] as u16);
            }
            p = next;
        }
    }
    for (&(pid,typ,ext,_), b) in &sections {
        if typ != 2 { continue; }
        let mut h = [0;3];
        if unsafe { redux_dvb_pmt_header(b.as_ptr(),b.len(),h.as_mut_ptr(),3) } == 0 { continue; }
        for s in services.values_mut().filter(|s| s.id == ext && s.pmt_pid == Some(pid)) {
            s.pcr_pid=Some(h[1] as u16);
            let mut p = h[2];
            while (p as usize) < b.len()-4 {
                let mut r=[0;4];
                let next=unsafe { redux_dvb_stream(b.as_ptr(),b.len(),p,r.as_mut_ptr(),4) };
                if next==0 { break; }
                let target = match r[2] { 1 => Some(&mut s.audio), 2 => Some(&mut s.subtitles), _ => None };
                if let Some(target)=target {
                    let mut index=0;
                    loop {
                        let mut lang=[0;4];
                        let found=unsafe { redux_dvb_stream_language(b.as_ptr(),b.len(),p,r[2] as u32,index,lang.as_mut_ptr(),4) } != 0;
                        if !found && index>0 { break; }
                        let sub=found && r[2]==2;
                        let stream=Stream { pid:r[0] as u16, stream_type:r[1] as u8, language:if found { language(b,lang[0]) } else { None }, subtitle_type:sub.then_some(lang[1] as u8), composition_page:sub.then_some(lang[2] as u16), ancillary_page:sub.then_some(lang[3] as u16) };
                        if !target.contains(&stream) { if target.len()<MAX_STREAMS_PER_SERVICE { target.push(stream); } else { limited=true; } }
                        if !found { break; }
                        index+=1;
                    }
                }
                p=next;
            }
        }
    }
    let pat_transports: BTreeSet<u16> = sections.keys().filter_map(|&(_,typ,ext,_)| (typ==0).then_some(ext)).collect();
    for (&(_,typ,tsid,_), b) in &sections {
        if typ != 0x42 || b.len() < 15 { continue; }
        let onid=be16(b,8);
        let mut p=11;
        while (p as usize)<b.len()-4 {
            let mut r=[0;7];
            let next=unsafe { redux_dvb_service(b.as_ptr(),b.len(),p,r.as_mut_ptr(),7) };
            if next==0 { break; }
            let key=(tsid,r[0] as u16);
            if pat_transports.contains(&tsid) && !services.contains_key(&key) { p=next; continue; }
            if services.len() >= MAX_SERVICES && !services.contains_key(&key) { limited=true; p=next; continue; }
            let s=services.entry(key).or_default();
            s.id=r[0] as u16; s.transport_stream_id=tsid; s.original_network_id=Some(onid); s.encrypted=r[1]!=0;
            if r[5]!=0 { s.service_type=Some(r[2] as u8); s.provider=text(bytes(b,r[3],r[4])); s.name=text(bytes(b,r[5],r[6])); }
            p=next;
        }
    }
    let mut event_keys=BTreeSet::new();
    for (&(_,typ,sid,_), b) in &sections {
        if !(typ == 0x4e || (0x50..=0x5f).contains(&typ)) || b.len() < 18 { continue; }
        let tsid=be16(b,8); let onid=be16(b,10);
        let Some(s)=services.get_mut(&(tsid,sid)) else { continue; };
        if s.original_network_id.is_some_and(|id| id != onid) { continue; }
        let mut p=14;
        while (p as usize)<b.len()-4 {
            let mut r=[0;8];
            let next=unsafe { redux_dvb_event(b.as_ptr(),b.len(),p,r.as_mut_ptr(),8) };
            if next==0 { break; }
            let event=Event { id:r[0] as u16, start_utc:r[1] as i64, duration_seconds:r[2] as u32, language:language(b,r[3]), name:text(bytes(b,r[4],r[5])), description:text(bytes(b,r[6],r[7])) };
            let key=(tsid,sid,event.id,event.start_utc);
            if !event_keys.contains(&key) {
                if event_keys.len() < MAX_EVENTS { event_keys.insert(key); s.events.push(event); } else { limited=true; }
            }
            p=next;
        }
    }
    let mut services: Vec<_> = services.into_values().collect();
    for s in &mut services { s.events.sort_by_key(|e| e.start_utc); }
    if services.is_empty() { return None; }
    Some(Catalogue { services, bytes_scanned:scanned, truncated:limited })
}

pub fn inspect(path: &str) -> Option<Vec<(String,String)>> {
    let cat=catalogue(path)?;
    let mut rows=vec![("DVB services".into(),cat.services.len().to_string())];
    if cat.truncated { rows.push(("DVB catalogue".into(),format!("Partial; scanned {} bytes",cat.bytes_scanned))); }
    for s in cat.services {
        let name=if s.name.is_empty() { format!("Service {}",s.id) } else { s.name };
        let mut details=vec![format!("service {}",s.id)];
        if !s.provider.is_empty() { details.push(format!("provider {}",s.provider)); }
        if !s.audio.is_empty() { details.push(format!("audio {}",s.audio.iter().map(|t| format!("{}{}",t.pid,t.language.as_deref().map(|l| format!(" ({l})")).unwrap_or_default())).collect::<Vec<_>>().join(", "))); }
        if !s.subtitles.is_empty() { details.push(format!("subtitles {}",s.subtitles.iter().map(|t| format!("{}{}",t.pid,t.language.as_deref().map(|l| format!(" ({l})")).unwrap_or_default())).collect::<Vec<_>>().join(", "))); }
        if !s.events.is_empty() { details.push(format!("{} guide events",s.events.len())); }
        rows.push((name.clone(),details.join(", ")));
        for event in s.events {
            if rows.len() >= 512 { rows.push(("DVB details".into(),"Further events omitted".into())); return Some(rows); }
            let title=if event.name.is_empty() { format!("Event {}",event.id) } else { event.name };
            let lang=event.language.map(|l| format!(", {l}")).unwrap_or_default();
            rows.push((format!("{name}: {title}"),format!("UTC Unix {}, duration {} seconds{}",event.start_utc,event.duration_seconds,lang)));
        }
        if rows.len() >= 512 { rows.push(("DVB details".into(),"Further services omitted".into())); break; }
    }
    Some(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn section(mut b: Vec<u8>) -> Vec<u8> {
        let len=b.len()+4-3;
        b[1]=0xb0|((len>>8) as u8 & 15); b[2]=len as u8;
        let mut crc=0xffff_ffffu32;
        for &byte in &b { crc ^= (byte as u32)<<24; for _ in 0..8 { crc=if crc & 0x8000_0000 != 0 { (crc<<1)^0x04c11db7 } else { crc<<1 }; } }
        b.extend_from_slice(&crc.to_be_bytes()); b
    }
    fn packets(pid:u16, b:&[u8]) -> Vec<u8> {
        let mut out=Vec::new(); let mut p=0; let mut cc=0;
        while p<b.len() {
            let first=p==0; let start=if first {5} else {4}; let count=(188-start).min(b.len()-p);
            let mut packet=[0xff;188]; packet[0]=0x47; packet[1]=((pid>>8) as u8 & 31) | if first {64} else {0}; packet[2]=pid as u8; packet[3]=0x10|cc;
            if first { packet[4]=0; }
            packet[start..start+count].copy_from_slice(&b[p..p+count]);
            out.extend_from_slice(&packet); p+=count; cc=(cc+1)&15;
        }
        out
    }
    #[test]
    fn synthetic_catalogue_with_split_eit_and_invalid_crc() {
        let pat=section(vec![0,0,0,0,1,0xc1,0,0,0,1,0xe1,0]);
        let pmt=section(vec![2,0,0,0,1,0xc1,0,0,0xe1,1,0xf0,0,
            3,0xe1,1,0xf0,6,10,4,b'e',b'n',b'g',0,
            6,0xe1,2,0xf0,18,89,16,b'f',b'r',b'a',0x10,0,1,0,2,b'e',b'n',b'g',0x20,0,3,0,4]);
        let sdt=section(vec![0x42,0,0,0,1,0xc1,0,0,0,2,0xff,0,1,3,0xf0,12,72,10,1,2,b'T',b'V',5,b'N',b'e',b'w',b's',b'1']);
        let mut eit=vec![0x4e,0,0,0,1,0xc1,0,0,0,1,0,2,0,0x4e,0,42,0x9e,0x8b,0x12,0x34,0x56,0x01,0x35,0x00,0xf0,0];
        let desc_len=190usize;
        let descriptor_len=5+4+desc_len;
        eit[24]=0xf0|(((descriptor_len+2)>>8) as u8); eit[25]=(descriptor_len+2) as u8;
        eit.extend_from_slice(&[77,descriptor_len as u8,b'e',b'n',b'g',4,b'T',b'e',b's',b't',desc_len as u8]);
        eit.extend(std::iter::repeat_n(b'x',desc_len));
        let eit=section(eit);
        let mut data=packets(0,&pat); data.extend(packets(17,&sdt)); data.extend(packets(0x100,&pmt)); data.extend(packets(18,&eit));
        let mut stale=sdt[..sdt.len()-4].to_vec(); stale[5]=0xff; stale[23]=b'X';
        let mut stale_packet=packets(17,&section(stale)); stale_packet[3]=0x11; data.extend(stale_packet);
        let mut corrupt=sdt.clone(); corrupt[23]^=1; let mut corrupt_packet=packets(17,&corrupt); corrupt_packet[3]=0x12; data.extend(corrupt_packet);
        let cat=catalogue_data(&data,data.len() as u64).unwrap(); let s=&cat.services[0];
        assert_eq!((s.name.as_str(),s.provider.as_str(),s.id),("News1","TV",1));
        assert_eq!((s.audio[0].pid,s.audio[0].language.as_deref()),(257,Some("eng")));
        assert_eq!((s.subtitles[0].pid,s.subtitles[0].language.as_deref()),(258,Some("fra")));
        assert_eq!((s.subtitles[1].language.as_deref(),s.subtitles[1].composition_page,s.subtitles[1].ancillary_page),(Some("eng"),Some(3),Some(4)));
        assert_eq!((s.events[0].id,s.events[0].start_utc,s.events[0].duration_seconds),(42,45296,5700));
        assert_eq!(s.events[0].description.len(),190);
    }
    #[test]
    fn generated_catalogue_preserves_complete_version_until_replacement_is_complete() {
        fn pat(version:u8, number:u8, last:u8, entries:&[(u8,u8)]) -> Vec<u8> {
            let mut b=vec![0,0,0,0,1,0xc1 | (version<<1),number,last];
            for &(id,pid) in entries { b.extend_from_slice(&[0,id,0xe1,pid]); }
            section(b)
        }
        fn sdt(id:u8,name:u8) -> Vec<u8> {
            section(vec![0x42,0,0,0,1,0xc1,0,0,0,2,0xff,0,id,3,0xf0,7,72,5,1,1,b'P',1,name])
        }
        fn push(dst:&mut Vec<u8>, pid:u16, section:&[u8], cc:&mut u8) {
            let mut data=packets(pid,section);
            for p in data.chunks_exact_mut(188) { p[3]=(p[3]&0xf0)|*cc; *cc=(*cc+1)&15; }
            dst.extend(data);
        }
        let mut stream=Vec::new(); let mut pat_cc=0; let mut sdt_cc=0;
        push(&mut stream,0,&pat(31,0,0,&[(1,0),(2,1)]),&mut pat_cc);
        push(&mut stream,17,&sdt(1,b'A'),&mut sdt_cc);
        let mut new_last=pat(0,1,1,&[(3,2)]);
        push(&mut stream,0,&pat(0,0,1,&[(2,1)]),&mut pat_cc);
        new_last[9]^=1; // bad CRC must not complete the new PAT
        push(&mut stream,0,&new_last,&mut pat_cc);
        let partial=catalogue_data(&stream,stream.len() as u64).unwrap();
        assert!(partial.truncated);
        assert_eq!(partial.services[0].name,"A");
        assert_eq!(partial.services.iter().map(|s|s.id).collect::<Vec<_>>(),vec![1,2]);
        push(&mut stream,0,&pat(0,1,1,&[(3,2)]),&mut pat_cc);
        push(&mut stream,17,&sdt(1,b'A'),&mut sdt_cc);
        let complete=catalogue_data(&stream,stream.len() as u64).unwrap();
        assert_eq!(complete.services.iter().map(|s|s.id).collect::<Vec<_>>(),vec![2,3]);
        assert_eq!(complete.services[1].pmt_pid,Some(258));
    }
    #[test]
    fn generated_table_rejects_invalid_section_number_and_conflicting_version() {
        let make=|version:u8,number:u8,last:u8,id:u8| section(vec![0,0,0,0,1,0xc1|(version<<1),number,last,0,id,0xe1,id]);
        let mut tables=BTreeMap::new(); let mut pids=BTreeSet::from([0,17,18]); let mut retained=0; let mut limited=false;
        retain_section(0,&make(0,0,0,1),&mut tables,&mut pids,&mut retained,&mut limited);
        retain_section(0,&make(1,2,1,2),&mut tables,&mut pids,&mut retained,&mut limited);
        retain_section(0,&make(0,0,0,3),&mut tables,&mut pids,&mut retained,&mut limited);
        let selected=select_sections(tables,&mut limited);
        assert_eq!(selected.values().next().unwrap()[9],1);
        assert!(!limited);
    }
    #[test]
    fn malformed_new_sdt_does_not_replace_complete_station() {
        let make=|version:u8,name:u8| section(vec![0x42,0,0,0,1,0xc1|(version<<1),0,0,0,2,0xff,0,1,3,0xf0,7,72,5,1,1,b'P',1,name]);
        let mut tables=BTreeMap::new(); let mut pids=BTreeSet::from([0,17,18]); let mut retained=0; let mut limited=false;
        retain_section(17,&make(0,b'A'),&mut tables,&mut pids,&mut retained,&mut limited);
        let source=make(1,b'B'); let mut bad=source[..source.len()-4].to_vec();
        bad[17]=30; // invalid descriptor length, with a freshly valid CRC
        retain_section(17,&section(bad),&mut tables,&mut pids,&mut retained,&mut limited);
        assert_eq!(tables.get(&(17,0x42,1)).unwrap().current.as_ref().unwrap().version,0);
        retain_section(17,&source,&mut tables,&mut pids,&mut retained,&mut limited);
        assert_eq!(tables.get(&(17,0x42,1)).unwrap().current.as_ref().unwrap().version,1);
    }
    #[test]
    fn interleaved_replacement_matches_fresh_catalogue_and_retuned_live() {
        use crate::dvb_live::{Identity,LiveParser};
        fn pat(v:u8, entries:&[(u8,u8)]) -> Vec<u8> {
            let mut b=vec![0,0,0,0,1,0xc1|(v<<1),0,0];
            for &(sid,pid) in entries { b.extend_from_slice(&[0,sid,0xe1,pid]); }
            section(b)
        }
        fn sdt(v:u8, services:&[(u8,u8)]) -> Vec<u8> {
            let mut b=vec![0x42,0,0,0,1,0xc1|(v<<1),0,0,0,2,0xff];
            for &(sid,name) in services { b.extend_from_slice(&[0,sid,3,0xf0,7,72,5,1,1,b'P',1,name]); }
            section(b)
        }
        fn pmt(sid:u8,version:u8,language:&[u8;3]) -> Vec<u8> {
            section(vec![2,0,0,0,sid,0xc1|(version<<1),0,0,0xe1,1,0xf0,0,3,0xe1,1,0xf0,6,10,4,language[0],language[1],language[2],0])
        }
        fn eit(sid:u8,lang:&[u8;3],title:u8) -> Vec<u8> {
            section(vec![0x4e,0,0,0,sid,0xc1,0,1,0,1,0,2,0,0x4e,0,42,0x9e,0x8b,0x12,0x34,0x56,1,0x35,0,0xf0,8,77,6,lang[0],lang[1],lang[2],1,title,0])
        }
        fn push(data:&mut Vec<u8>,pid:u16,sec:&[u8],cc:&mut u8) {
            let mut pkts=packets(pid,sec);
            for packet in pkts.chunks_exact_mut(188) { packet[3]=(packet[3]&0xf0)|*cc; *cc=(*cc+1)&15; }
            data.extend(pkts);
        }
        let mut data=Vec::new();let(mut p,mut d,mut e,mut old_pmt,mut new_pmt)=(0,0,0,0,0);
        push(&mut data,0,&pat(0,&[(1,0),(2,1)]),&mut p);
        push(&mut data,17,&sdt(0,&[(1,b'A'),(2,b'B')]),&mut d);
        push(&mut data,0x100,&pmt(1,0,b"eng"),&mut old_pmt);
        push(&mut data,18,&eit(1,b"eng",b'X'),&mut e);
        let old_len=data.len();
        push(&mut data,0,&pat(1,&[(3,2),(4,3)]),&mut p);
        push(&mut data,17,&sdt(1,&[(4,b'D'),(3,b'C')]),&mut d);
        push(&mut data,0x102,&pmt(3,0,b"fra"),&mut new_pmt);
        push(&mut data,18,&eit(3,b"fra",b'Y'),&mut e);
        let cat=catalogue_data(&data,data.len() as u64).unwrap();
        assert_eq!(cat.services.iter().map(|s|s.id).collect::<Vec<_>>(),vec![3,4]);
        let service=&cat.services[0];
        assert_eq!((service.name.as_str(),service.pmt_pid,service.audio[0].language.as_deref()),("C",Some(258),Some("fra")));
        assert_eq!((service.events[0].name.as_str(),service.events[0].language.as_deref()),("Y",Some("fra")));
        let mut old=LiveParser::new(Identity {service_id:1,transport_stream_id:1,original_network_id:2}).unwrap();
        old.push(&data[..old_len]).unwrap();
        assert_eq!(old.snapshot().now.unwrap().language.as_deref(),Some("eng"));
        old.push(&data[old_len..]).unwrap();
        assert!(old.snapshot().station.is_none());
        assert!(old.snapshot().now.is_none());
        let mut new=LiveParser::new(Identity {service_id:3,transport_stream_id:1,original_network_id:2}).unwrap();
        assert!(new.snapshot().now.is_none());
        new.push(&data[old_len..]).unwrap();
        let current=new.snapshot();
        assert_eq!(current.station.unwrap().name,service.name);
        let event=current.now.unwrap();
        assert_eq!((event.title.as_str(),event.language.as_deref()),("Y",Some("fra")));
    }
    #[test]
    fn pointer_field_finishes_previous_section_and_starts_another() {
        let pat=section(vec![0,0,0,0,1,0xc1,0,0,0,1,0xe1,0]);
        let mut first=[0xff;188];
        first[0]=0x47; first[1]=0x40; first[2]=0; first[3]=0x30; first[4]=176; first[5]=0; first[181]=0; first[182..188].copy_from_slice(&pat[..6]);
        let mut second=[0xff;188];
        second[0]=0x47; second[1]=0x40; second[2]=0; second[3]=0x11; second[4]=10;
        second[5..15].copy_from_slice(&pat[6..]); second[15..31].copy_from_slice(&pat);
        let mut a=Assembler::new(); let mut out=[0u8;8192]; let mut used=[0u64];
        let mut push=|p: &[u8]| unsafe { redux_dvb_packet(p.as_ptr(),p.len(),a.buffer.as_mut_ptr(),a.buffer.len(),a.state.as_mut_ptr(),2,out.as_mut_ptr(),out.len(),used.as_mut_ptr(),1) };
        assert_eq!(push(&first),1);
        assert_eq!(push(&second),1);
        assert_eq!(used[0],36);
        assert_eq!(&out[2..18],pat); assert_eq!(&out[20..36],pat);
    }
    #[test]
    fn rejects_nonlocal_and_non_transport_paths() {
        assert!(catalogue(r"\\example.invalid\stream.ts").is_none());
        assert!(catalogue("generated.ts.missing").is_none());
    }
}
