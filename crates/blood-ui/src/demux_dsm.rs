//! DirectShow Media adapter; Blood owns DSM framing and format interpretation.
use crate::splitter_api::{Index, LIMIT, UNKNOWN};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stream {
    pub codec: String,
    pub kind: i32,
    pub width: u32,
    pub height: u32,
    pub sample_rate: u32,
    pub channels: u32,
    pub bits: u32,
    pub extradata: Vec<u8>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tag { pub stream: Option<usize>, pub key: String, pub value: String }
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resource { pub name: String, pub description: String, pub mime: String, pub data: Vec<u8> }
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chapter { pub time: i64, pub title: String }
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SyncPoint { pub time: i64, pub offset: usize }
/// Additional fields stored in the DSM media type, in stream-index order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StreamDetails {
    pub id:u32, pub bit_rate:u64, pub block_align:u32,
    pub frame_rate:(u32,u32), pub aspect:(u32,u32),
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Metadata { pub tags: Vec<Tag>, pub resources: Vec<Resource>, pub chapters: Vec<Chapter>, pub sync_points: Vec<SyncPoint> }

unsafe extern "C" {
    fn redux_demux_dsm_codec(code:u64, out:*mut u8, out_len:usize)->u64;
    fn redux_demux_dsm_scan(data:*const u8, len:usize, streams:*mut u64, streams_len:usize,
        packets:*mut u64, packets_len:usize, meta:*mut u64, meta_len:usize, counts:*mut u64, counts_len:usize)->u32;
    fn redux_demux_dsm_font_candidate(name:*const u8,name_len:usize,mime:*const u8,mime_len:usize,data:*const u8,data_len:usize)->u32;
    fn redux_embedded_font_validate(data:*const u8,data_len:usize,name:*const u8,name_len:usize,mime:*const u8,mime_len:usize)->u32;
}
pub(super) struct Parsed {
    pub streams: Vec<Stream>,
    pub packets: Index,
    pub metadata: Metadata,
    pub details: Vec<StreamDetails>,
}
fn range(data:&[u8], off:u64, len:u64)->Option<&[u8]> {
    let start=usize::try_from(off).ok()?; let len=usize::try_from(len).ok()?;
    data.get(start..start.checked_add(len)?)
}
fn time(sign:u64, magnitude:u64)->Option<i64> {
    let value=i64::try_from(magnitude).ok()?;
    match sign { 0=>Some(value), 1=>value.checked_neg(), _=>None }
}
fn codec(id:u64)->Option<String> {
    let mut name=[0u8;32];
    let n=usize::try_from(unsafe {redux_demux_dsm_codec(id,name.as_mut_ptr(),name.len())}).ok()?;
    if n==0 || n>name.len() { return None; }
    Some(std::str::from_utf8(&name[..n]).ok()?.to_owned())
}
pub(super) fn read(data:&[u8], include_metadata:bool)->Option<Parsed> {
    if !(7..=256*1024*1024).contains(&data.len()) {return None;}
    let cap=data.len().min(LIMIT);
    let mut stream_rows=vec![0u64;256*10];
    let mut packet_rows=vec![0u64;cap.checked_mul(8)?];
    let mut meta_rows=vec![0u64;cap.checked_mul(10)?];
    let mut counts=[0u64;3];
    let ok=unsafe { redux_demux_dsm_scan(data.as_ptr(),data.len(),stream_rows.as_mut_ptr(),stream_rows.len(),packet_rows.as_mut_ptr(),packet_rows.len(),meta_rows.as_mut_ptr(),meta_rows.len(),counts.as_mut_ptr(),counts.len()) };
    if ok!=1 {return None;}
    let ns=usize::try_from(counts[0]).ok()?; let np=usize::try_from(counts[1]).ok()?; let nm=usize::try_from(counts[2]).ok()?;
    if ns==0 || ns>256 || np==0 || np>cap || nm>cap {return None;}
    let mut streams=Vec::with_capacity(ns);
    for row in stream_rows[..ns*10].chunks_exact(10) {
        let name=codec(row[1])?;
        let kind=i32::try_from(row[2]).ok()?;
        if !(1..=3).contains(&kind) {return None;}
        streams.push(Stream { codec:name,kind,width:u32::try_from(row[3]).ok()?,height:u32::try_from(row[4]).ok()?,sample_rate:u32::try_from(row[5]).ok()?,channels:u32::try_from(row[6]).ok()?,bits:u32::try_from(row[7]).ok()?,extradata:range(data,row[8],row[9])?.to_vec() });
    }
    let mut packets=Index::new("dsm");
    for row in packet_rows[..np*8].chunks_exact(8) {
        let stream=usize::try_from(row[0]).ok()?;
        if stream>=ns || row[6]>1 || row[7]>1 {return None;}
        let offset=usize::try_from(row[1]).ok()?; let size=usize::try_from(row[2]).ok()?;
        data.get(offset..offset.checked_add(size)?)?;
        let pts=if row[7]==1 { UNKNOWN } else { time(row[3],row[4])? };
        packets.push(i32::try_from(stream).ok()?,offset,size,pts,UNKNOWN,i64::try_from(row[5]).ok()?,row[6]==1)?;
    }
    let mut metadata=Metadata::default();
    let mut subtitle_info=Vec::new();
    let mut details=vec![None;ns];
    for row in meta_rows[..nm*10].chunks_exact(10) {
        match row[0] {
            1=>{
                let stream=if row[1]==256 {None} else {let s=usize::try_from(row[1]).ok()?; if s>=ns{return None;} Some(s)};
                let key=std::str::from_utf8(range(data,row[2],row[3])?).ok()?;
                let value=std::str::from_utf8(range(data,row[4],row[5])?).ok()?;
                if include_metadata { metadata.tags.push(Tag {stream,key:key.to_owned(),value:value.to_owned()}); }
            }
            2=>{
                let name=std::str::from_utf8(range(data,row[2],row[3])?).ok()?;
                let description=std::str::from_utf8(range(data,row[4],row[5])?).ok()?;
                let mime=std::str::from_utf8(range(data,row[6],row[7])?).ok()?;
                let bytes=range(data,row[8],row[9])?;
                if include_metadata {metadata.resources.push(Resource {name:name.to_owned(),description:description.to_owned(),mime:mime.to_owned(),data:bytes.to_vec()});}
            },
            3=>{let t=time(row[2],row[3])?; let title=std::str::from_utf8(range(data,row[4],row[5])?).ok()?; if include_metadata {metadata.chapters.push(Chapter {time:t,title:title.to_owned()});}},
            4=>{let offset=usize::try_from(row[4]).ok()?; if offset>=data.len(){return None;} let t=time(row[2],row[3])?; if include_metadata {metadata.sync_points.push(SyncPoint {time:t,offset});}}
            5 | 6=>{
                let stream=usize::try_from(row[1]).ok()?;
                if stream>=ns {return None;}
                let bytes=range(data,row[2],row[3])?;
                if include_metadata {
                    let value=if row[0]==5 {
                        std::str::from_utf8(bytes).ok().filter(|s|s.bytes().all(|b|b.is_ascii_alphabetic())).map(str::to_owned)
                    } else {
                        let units:Vec<u16>=bytes.chunks_exact(2).map(|b|u16::from_le_bytes([b[0],b[1]])).collect();
                        String::from_utf16(&units).ok()
                    };
                    if let Some(value)=value {subtitle_info.push(Tag {stream:Some(stream),key:if row[0]==5 {"LANG"} else {"NAME"}.into(),value});}
                }
            }
            7=>{
                let stream=usize::try_from(row[1]).ok()?;
                let slot=details.get_mut(stream)?;
                if slot.is_some() {return None;}
                *slot=Some(StreamDetails {id:u32::try_from(row[8]).ok()?,bit_rate:row[2],
                    block_align:u32::try_from(row[3]).ok()?,frame_rate:(u32::try_from(row[4]).ok()?,u32::try_from(row[5]).ok()?),
                    aspect:(u32::try_from(row[6]).ok()?,u32::try_from(row[7]).ok()?)});
            }
            _=>return None,
        }
    }
    for tag in subtitle_info {
        if !metadata.tags.iter().any(|existing|existing.stream==tag.stream && (existing.key==tag.key || tag.key=="NAME" && existing.key=="TITL")) {
            metadata.tags.push(tag);
        }
    }
    // Upstream sorts chapter records before exposing the chapter bag.
    metadata.chapters.sort_by_key(|chapter|chapter.time);
    Some(Parsed {streams,packets,metadata,details:details.into_iter().collect::<Option<Vec<_>>>()?})
}
pub fn parse(data:&[u8])->Option<Index> { Some(read(data,false)?.packets) }
pub fn streams(data:&[u8])->Option<Vec<Stream>> { Some(read(data,false)?.streams) }
pub fn metadata(data:&[u8])->Option<Metadata> { Some(read(data,true)?.metadata) }
pub fn stream_details(data:&[u8])->Option<Vec<StreamDetails>> { Some(read(data,false)?.details) }

/// A validated embedded font borrowing its name, MIME and bytes from the DSM
/// backing. The offset is suitable for the existing mapped-font batch API.
pub struct FontResource<'a> { pub name:&'a str, pub mime:&'a str, pub offset:usize, pub data:&'a [u8] }

/// Return all font-like resources only if every candidate passes the same
/// validation and batch limits used by the subtitle renderer. Non-font DSM
/// resources remain available through `metadata` and are not copied here.
pub fn font_attachments(data:&[u8])->Option<Vec<FontResource<'_>>> {
    font_attachments_impl(data,false)
}

/// Copy-only validation: results must never be passed directly to GDI.
pub(crate) fn font_attachments_for_copy(data:&[u8])->Option<Vec<FontResource<'_>>> {
    font_attachments_impl(data,true)
}

fn font_attachments_impl(data:&[u8],copy_only:bool)->Option<Vec<FontResource<'_>>> {
    if !(7..=256*1024*1024).contains(&data.len()) {return None;}
    let cap=data.len().min(LIMIT);
    let mut streams=vec![0u64;256*10];
    let mut packets=vec![0u64;cap.checked_mul(8)?];
    let mut rows=vec![0u64;cap.checked_mul(10)?];
    let mut counts=[0u64;3];
    if unsafe {redux_demux_dsm_scan(data.as_ptr(),data.len(),streams.as_mut_ptr(),streams.len(),packets.as_mut_ptr(),packets.len(),rows.as_mut_ptr(),rows.len(),counts.as_mut_ptr(),counts.len())}!=1 {return None;}
    let count=usize::try_from(counts[2]).ok()?;
    if counts[0]==0 || counts[0]>256 || counts[1]==0 || usize::try_from(counts[1]).ok()?>cap || count>cap {return None;}
    let mut fonts=Vec::new();
    let mut total=0usize;
    for row in rows[..count*10].chunks_exact(10).filter(|r|r[0]==2) {
        let name=std::str::from_utf8(range(data,row[2],row[3])?).ok()?;
        std::str::from_utf8(range(data,row[4],row[5])?).ok()?;
        let mime=std::str::from_utf8(range(data,row[6],row[7])?).ok()?;
        let bytes=range(data,row[8],row[9])?;
        let candidate=unsafe {redux_demux_dsm_font_candidate(name.as_ptr(),name.len(),mime.as_ptr(),mime.len(),bytes.as_ptr(),bytes.len())};
        if candidate==0 {continue;}
        if candidate!=1 || fonts.len()>=16 || bytes.is_empty() || bytes.len()>4*1024*1024 {return None;}
        total=total.checked_add(bytes.len())?;
        if total>16*1024*1024 {return None;}
        let valid=if copy_only {crate::embedded_fonts::validate_bytes_for_copy(bytes,name,mime)} else {
            (unsafe {redux_embedded_font_validate(bytes.as_ptr(),bytes.len(),name.as_ptr(),name.len(),mime.as_ptr(),mime.len())})==1
        };
        if !valid {return None;}
        fonts.push(FontResource {name,mime,offset:usize::try_from(row[8]).ok()?,data:bytes});
    }
    Some(fonts)
}

#[cfg(test)]
mod subtitle_info_tests {
    use super::*;
    use crate::{mux_dsm::MediaWriter, splitter_api::{Packet, Stream, UNKNOWN}};

    fn sample(payload: &[u8], tags: Vec<Tag>) -> Vec<u8> {
        let stream = Stream { kind: 3, codec: "subrip".into(), ..Stream::default() };
        let metadata = Metadata {
            tags,
            chapters: vec![Chapter { time: 800_000, title: "Deuxième".into() },
                Chapter { time: 0, title: "Start".into() }],
            ..Metadata::default()
        };
        let mut writer = MediaWriter::new(Vec::new(), &[stream], &metadata).unwrap();
        let packet = Packet { stream: 0, offset: 0, size: payload.len(), pts: 100_000,
            dts: UNKNOWN, duration: 900_000, key: true, restart_audio: false,
            payload: None, skip: 0, discard: 0 };
        writer.write_packet(&packet, payload).unwrap();
        writer.finish().unwrap()
    }

    // Test fixture mutates the known SUBTITLEINFO in the generated media-type
    // record; the scanner itself identifies and bounds the fields in Blood.
    fn subtitle_fields(bytes: &mut [u8]) -> usize {
        let mut p = 0;
        loop {
            assert_eq!(&bytes[p..p+4], b"DSMS");
            let flags = bytes[p+4];
            let width = usize::from(flags & 7) + 1;
            let size = bytes[p+5..p+5+width].iter().fold(0usize, |n, b| n*256 + usize::from(*b));
            let start = p+5+width;
            if flags >> 3 == 2 { return start+53; }
            p = start+size;
        }
    }
    fn embed_subtitle_info(bytes: &mut [u8]) {
        let f = subtitle_fields(bytes);
        bytes[f+4..f+8].copy_from_slice(b"fra\0");
        for (i, word) in "Français 🎬".encode_utf16().enumerate() {
            bytes[f+8+i*2..f+10+i*2].copy_from_slice(&word.to_le_bytes());
        }
    }
    fn check(payload: &[u8]) {
        let mut bytes = sample(payload, vec![]);
        embed_subtitle_info(&mut bytes);
        let parsed = read(&bytes,true).unwrap();
        assert_eq!(parsed.metadata.tags, vec![
            Tag {stream:Some(0), key:"LANG".into(), value:"fra".into()},
            Tag {stream:Some(0), key:"NAME".into(), value:"Français 🎬".into()},
        ]);
        assert_eq!(parsed.metadata.chapters, vec![Chapter {time:0,title:"Start".into()}, Chapter {time:800_000,title:"Deuxième".into()}]);
        assert_eq!(parsed.packets.packets.len(), 1);
        let packet = &parsed.packets.packets[0];
        assert_eq!((packet.pts,packet.duration,packet.key),(100_000,900_000,true));
        assert_eq!(&bytes[packet.offset..packet.offset+packet.size], payload);
        assert_eq!(parsed.metadata.sync_points.len(),1);
        assert_eq!(read(&bytes,false).unwrap().metadata,Metadata::default());
        let tags=vec![Tag {stream:Some(0),key:"TITL".into(),value:"Explicit".into()},Tag {stream:Some(0),key:"LANG".into(),value:"eng".into()}];
        let mut explicit=sample(payload,tags.clone());
        embed_subtitle_info(&mut explicit);
        assert_eq!(metadata(&explicit).unwrap().tags,tags);
    }
    #[test]
    fn subtitle_info_fallback_and_chapter_order() { check(b"A synthetic caption"); }

    #[test]
    fn malformed_optional_subtitle_names_do_not_hide_packets() {
        let mut bytes=sample(b"caption",vec![]);
        let f=subtitle_fields(&mut bytes);
        bytes[f+4..f+8].copy_from_slice(b"abcd"); // no language terminator
        bytes[f+8..f+12].copy_from_slice(&[0x00,0xd8,0,0]); // unpaired UTF-16 surrogate
        let parsed=read(&bytes,true).unwrap();
        assert!(parsed.metadata.tags.is_empty());
        assert_eq!(parsed.packets.packets.len(),1);
    }

    fn resource_sample(resources:Vec<Resource>)->Vec<u8> {
        let stream=Stream {kind:3,codec:"subrip".into(),..Stream::default()};
        let metadata=Metadata {resources,..Metadata::default()};
        let mut writer=MediaWriter::new(Vec::new(),&[stream],&metadata).unwrap();
        let payload=b"caption";
        let packet=Packet {stream:0,offset:0,size:payload.len(),pts:0,dts:UNKNOWN,duration:100_000,
            key:true,restart_audio:false,payload:None,skip:0,discard:0};
        writer.write_packet(&packet,payload).unwrap();
        writer.finish().unwrap()
    }
    #[test]
    fn font_ranges_ignore_non_fonts_and_reject_bad_candidates() {
        let note=Resource {name:"note.bin".into(),description:"".into(),mime:"application/octet-stream".into(),data:vec![1,2,3,4]};
        let bytes=resource_sample(vec![note.clone()]);
        assert!(font_attachments(&bytes).unwrap().is_empty());
        let bad=Resource {name:"broken.ttf".into(),description:"".into(),mime:"font/ttf".into(),data:vec![0,1,0,0]};
        let bytes=resource_sample(vec![note,bad]);
        assert!(font_attachments(&bytes).is_none());
        assert!(font_attachments(&bytes[..bytes.len()-1]).is_none());
    }
    #[test]
    fn midstream_media_type_change_is_rejected() {
        let mut bytes=resource_sample(vec![]);
        let mut p=0usize;
        let record=loop {
            let flags=bytes[p+4];
            let width=usize::from(flags&7)+1;
            let size=bytes[p+5..p+5+width].iter().fold(0usize,|n,b|n*256+usize::from(*b));
            let end=p+5+width+size;
            if flags>>3==2 {break bytes[p..end].to_vec();}
            p=end;
        };
        bytes.extend(record);
        assert!(read(&bytes,true).is_none());
    }

    #[test]
    #[ignore = "requires REDUX_TEST_FFMPEG"]
    fn generated_timed_text_packet_round_trip() {
        use std::io::Write;
        use std::process::{Command,Stdio};
        let exe=std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG");
        let mut child=Command::new(exe).args(["-hide_banner","-loglevel","error","-f","srt","-i","pipe:0",
            "-map","0:s:0","-c:s","copy","-f","data","pipe:1"])
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(b"1\n00:00:00,100 --> 00:00:01,000\nSynthetic caption\n").unwrap();
        let output=child.wait_with_output().unwrap();
        assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
        assert_eq!(output.stdout,b"Synthetic caption");
        check(&output.stdout);
    }
}
