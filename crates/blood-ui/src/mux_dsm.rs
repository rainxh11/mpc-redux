//! Streaming DirectShow Media writer. Blood builds every DSM record.
use std::borrow::Cow;
use std::io::{self, Write};
use crate::demux_dsm::{Chapter, Metadata, Resource};
use crate::splitter_api::{Direct, Packet, Stream, LIMIT, UNKNOWN};

unsafe extern "C" {
    fn redux_mux_mkv_segment_title(data:*const u8,len:usize,out:*mut u8,out_len:usize)->i64;
    fn redux_mux_mkv_track_uids(data:*const u8,len:usize,out:*mut u64,out_len:usize)->i64;
    fn redux_mux_mkv_track_languages(data:*const u8,len:usize,out:*mut i64,out_len:usize)->i64;
    fn redux_mux_mkv_dsm_tag_rows(data:*const u8,len:usize,tracks:*const u64,tracks_len:usize,out:*mut u64,out_len:usize)->i64;
    fn redux_mux_mkv_font_metadata_safe(data:*const u8,len:usize)->u32;
    fn redux_mux_mkv_dsm_chapters_safe(data:*const u8,len:usize,origin:i64)->u32;
    fn redux_mux_mkv_dsm_languages_safe(data:*const u8,len:usize)->u32;
    fn redux_mux_dsm_packet_action(codec:u64,nal_width:u64,declared:u64,actual:u64)->u32;
    fn redux_mux_dsm_interleave(rows:*const i64,rows_len:usize,streams:u64,order:*mut u64,order_len:usize,temp:*mut u64,temp_len:usize)->u32;
    fn redux_mux_dsm_avcc_config(extra:*const u8,extra_len:usize,out:*mut u8,out_len:usize,info:*mut u64,info_len:usize)->u64;
    fn redux_mux_dsm_avcc_packet(data:*const u8,data_len:usize,width:u64,out:*mut u8,out_len:usize)->u64;
    fn redux_mux_dsm_seek_config(state:*const i64,state_len:usize)->u32;
    fn redux_mux_dsm_seek_step(state:*mut i64,state_len:usize,stream:u64,pts:i64,dts:i64,duration:i64,key:u64,position:u64,result:*mut i64,result_len:usize)->u32;
    fn redux_mux_dsm_seek_complete(state:*const i64,state_len:usize)->u32;
    fn redux_mux_dsm_stream(codec:*const u8,codec_len:usize,p:*const u64,p_len:usize,extra:*const u8,extra_len:usize,out:*mut u8,out_len:usize,status:*mut u64,status_len:usize)->u64;
    fn redux_mux_dsm_tags(stream:u64,rows:*const u64,rows_len:usize,text:*const u8,text_len:usize,out:*mut u8,out_len:usize)->u64;
    fn redux_mux_dsm_resource(name:*const u8,name_len:usize,desc:*const u8,desc_len:usize,mime:*const u8,mime_len:usize,size:u64,out:*mut u8,out_len:usize)->u64;
    fn redux_mux_dsm_chapters(rows:*const i64,rows_len:usize,text:*const u8,text_len:usize,origin:i64,out:*mut u8,out_len:usize)->u64;
    fn redux_mux_dsm_sync(rows:*const i64,rows_len:usize,out:*mut u8,out_len:usize)->u64;
    fn redux_mux_dsm_sample(id:u64,pts:i64,duration:i64,key:u64,code:u64,align:u64,skip:u64,discard:u64,data:*const u8,data_len:usize,out:*mut u8,out_len:usize)->u64;
}
// DSM values are NUL-terminated; use a versioned byte encoding for Matroska
// TagString, which may legally end in NUL. Keep global/stream scope separate.
fn matroska_copy_tags(bytes:&[u8],stream_count:usize)->io::Result<Vec<crate::demux_dsm::Tag>> {
    if stream_count==0 || stream_count>256 { return Err(invalid("invalid Matroska track count")); }
    let mut tracks=vec![0u64;stream_count];
    let n=unsafe {redux_mux_mkv_track_uids(bytes.as_ptr(),bytes.len(),tracks.as_mut_ptr(),tracks.len())};
    if n!=stream_count as i64 { return Err(invalid("invalid Matroska track UIDs")); }
    let mut rows=vec![0u64;1024*4];
    let n=unsafe {redux_mux_mkv_dsm_tag_rows(bytes.as_ptr(),bytes.len(),tracks.as_ptr(),tracks.len(),rows.as_mut_ptr(),rows.len())};
    let n=usize::try_from(n).ok().filter(|&n|n<=1024).ok_or_else(||invalid("unsupported Matroska tags"))?;
    let mut tags=Vec::with_capacity(n);
    for row in rows[..n*4].chunks_exact(4) {
        let scope=if row[0]==256 {None} else {Some(usize::try_from(row[0]).ok().filter(|&id|id<stream_count).ok_or_else(||invalid("invalid Matroska tag target"))?)};
        let key=match row[1] {1=>"MENC",2=>"MDUR",_=>return Err(invalid("invalid Matroska tag kind"))};
        let start=usize::try_from(row[2]).map_err(|_|invalid("invalid Matroska tag offset"))?;
        let len=usize::try_from(row[3]).map_err(|_|invalid("invalid Matroska tag length"))?;
        let end=start.checked_add(len).ok_or_else(||invalid("invalid Matroska tag range"))?;
        let value=bytes.get(start..end).ok_or_else(||invalid("invalid Matroska tag range"))?;
        if value.is_empty() || value.len()>65536 || std::str::from_utf8(value).is_err() { return Err(invalid("invalid Matroska tag text")); }
        const HEX:&[u8;16]=b"0123456789abcdef";
        let mut encoded=String::with_capacity(4+value.len()*2); encoded.push_str("mk1:");
        for &byte in value {encoded.push(HEX[(byte>>4) as usize] as char);encoded.push(HEX[(byte&15) as usize] as char);}
        tags.push(crate::demux_dsm::Tag {stream:scope,key:key.into(),value:encoded});
    }
    Ok(tags)
}
// Direct normalizes explicit `und` to an empty language. Preserve whether the
// Matroska Language element existed, independently of DSM's LANG value.
fn matroska_language_tags(bytes:&[u8],streams:&[Stream])->io::Result<Vec<crate::demux_dsm::Tag>> {
    let mut rows=vec![0i64;streams.len().checked_mul(3).ok_or_else(||invalid("language count overflow"))?];
    let n=unsafe {redux_mux_mkv_track_languages(bytes.as_ptr(),bytes.len(),rows.as_mut_ptr(),rows.len())};
    if n!=streams.len() as i64 {return Err(invalid("invalid Matroska languages"));}
    let mut tags=Vec::with_capacity(streams.len());
    for (i,(row,stream)) in rows.chunks_exact(3).zip(streams).enumerate() {
        if !(0..=1).contains(&row[0]) || row[2]!=0 || (row[0]==0 && !stream.language.is_empty()) {
            return Err(invalid("Matroska language cannot be represented in DSM"));
        }
        // A nonempty language already proves the element was present. Only
        // normalized-empty languages need a marker; this avoids adding
        // redundant metadata when an ordinary DSM makes a round trip.
        if stream.language.is_empty() {
            tags.push(crate::demux_dsm::Tag {stream:Some(i),key:"MLNG".into(),value:row[0].to_string()});
        }
    }
    Ok(tags)
}
const MAX_OUTPUT:u64=256*1024*1024;
const MAX_HEADER:usize=64*1024*1024;
fn invalid(message:&str)->io::Error {io::Error::new(io::ErrorKind::InvalidInput,message)}
fn sized(n:usize,extra:usize)->io::Result<Vec<u8>> {
    let n=n.checked_add(extra).ok_or_else(||invalid("DSM header is too large"))?;
    if n>MAX_HEADER {return Err(invalid("DSM header is too large"));}
    Ok(vec![0;n])
}
fn trim(out: &mut Vec<u8>, n:u64)->io::Result<()> {
    let n=usize::try_from(n).map_err(|_|invalid("invalid DSM record length"))?;
    if n==0 || n>out.len() {return Err(invalid("unsupported or invalid DSM record"));}
    out.truncate(n); Ok(())
}
struct StreamLayout {code:u64,align:u64,nal_width:u64,kind:i32}
fn avc_config(extra:&[u8])->io::Result<(Vec<u8>,u64)> {
    if extra.len()>1048576 {return Err(invalid("AVC configuration too large"));}
    let mut out=sized(extra.len().checked_mul(2).ok_or_else(||invalid("AVC configuration too large"))?,16)?;
    let mut info=[0u64;1];
    let n=unsafe {redux_mux_dsm_avcc_config(extra.as_ptr(),extra.len(),out.as_mut_ptr(),out.len(),info.as_mut_ptr(),info.len())};
    if n==0{return Err(invalid("invalid or unsupported AVC configuration"));}
    let len=usize::try_from(n-1).map_err(|_|invalid("AVC configuration too large"))?;
    if len>out.len() {return Err(invalid("invalid AVC configuration length"));}
    out.truncate(len);Ok((out,info[0]))
}
fn normalize_payload<'a>(packet:&Packet,payload:&'a [u8],layout:&StreamLayout)->io::Result<Cow<'a,[u8]>> {
    match unsafe {redux_mux_dsm_packet_action(layout.code,layout.nal_width,packet.size as u64,payload.len() as u64)} {
        1 => return Ok(Cow::Borrowed(payload)),
        2 => {},
        _ => return Err(invalid("invalid DSM packet size")),
    }
    let n=unsafe {redux_mux_dsm_avcc_packet(payload.as_ptr(),payload.len(),layout.nal_width,std::ptr::null_mut(),0)};
    if n==0 {return Err(invalid("invalid AVC length-prefixed sample"));}
    let len=usize::try_from(n-1).map_err(|_|invalid("AVC sample too large"))?;
    let mut out=vec![0u8;len];
    let written=unsafe {redux_mux_dsm_avcc_packet(payload.as_ptr(),payload.len(),layout.nal_width,out.as_mut_ptr(),out.len())};
    if written!=n{return Err(invalid("invalid AVC sample"));}Ok(Cow::Owned(out))
}
fn seek_state(streams:&[StreamLayout])->io::Result<Vec<i64>> {
    let mut state=vec![0i64;8+streams.len()*8];
    for (i,s) in streams.iter().enumerate(){state[8+i*8]=s.kind as i64;state[9+i*8]=s.code as i64;}
    if unsafe {redux_mux_dsm_seek_config(state.as_ptr(),state.len())}!=1 {return Err(invalid("unsupported codec combination for safe DSM seeking"));}
    Ok(state)
}
fn seek_step(state:&mut [i64],stream:usize,p:&Packet,pos:u64)->io::Result<Option<(i64,u64)>> {
    let mut result=[0i64;3];
    let ok=unsafe {redux_mux_dsm_seek_step(state.as_mut_ptr(),state.len(),stream as u64,p.pts,p.dts,p.duration,u64::from(p.key),pos,result.as_mut_ptr(),result.len())};
    if ok!=1{return Err(invalid("DSM cannot represent reordered or untimed packets, overlapping A/V, or unkeyed streams"));}
    if result[0]==0{return Ok(None);}
    if result[0]!=1{return Err(invalid("invalid DSM sync result"));}
    Ok(Some((result[1],u64::try_from(result[2]).map_err(|_|invalid("invalid DSM sync offset"))?)))
}
fn seek_complete(state:&[i64])->bool {unsafe {redux_mux_dsm_seek_complete(state.as_ptr(),state.len())==1}}
fn sample_prefix(packet:&Packet,payload:&[u8],layout:&StreamLayout,stream:usize)->io::Result<([u8;64],usize)> {
    let mut header=[0u8;64];
    let n=unsafe {redux_mux_dsm_sample(stream as u64,packet.pts,packet.duration,u64::from(packet.key),layout.code,layout.align,packet.skip as u64,packet.discard as u64,payload.as_ptr(),payload.len(),header.as_mut_ptr(),header.len())};
    let n=usize::try_from(n).map_err(|_|invalid("invalid sample"))?;
    if n==0 || n>header.len(){return Err(invalid("unsupported DSM sample"));}
    Ok((header,n))
}
fn source_payload<'a>(packet:&'a Packet,bytes:&'a [u8])->io::Result<&'a [u8]> {
    match &packet.payload {Some(p)=>Ok(p.as_ref()),None=>bytes.get(packet.offset..packet.offset.checked_add(packet.size).ok_or_else(||invalid("packet range overflow"))?).ok_or_else(||invalid("packet outside input"))}
}
fn stream_record(stream:&Stream,id:usize)->io::Result<(Vec<u8>,StreamLayout)> {
    let p=[stream.kind as u64,stream.width as u64,stream.height as u64,stream.sample_rate as u64,stream.channels as u64,stream.bits as u64,stream.block_align as u64,stream.bit_rate,stream.frame_rate.0 as u64,stream.frame_rate.1 as u64,stream.aspect.0 as u64,stream.aspect.1 as u64,id as u64,stream.channel_mask,stream.initial_padding as u64];
    let (extra,nal_width)=if stream.codec=="h264" {avc_config(&stream.extradata)?} else {(stream.extradata.clone(),0)};
    let mut out=sized(extra.len(),700)?;let mut status=[0u64;2];
    let n=unsafe {redux_mux_dsm_stream(stream.codec.as_ptr(),stream.codec.len(),p.as_ptr(),p.len(),extra.as_ptr(),extra.len(),out.as_mut_ptr(),out.len(),status.as_mut_ptr(),status.len())};
    trim(&mut out,n)?;Ok((out,StreamLayout{code:status[0],align:status[1],nal_width,kind:stream.kind}))
}
fn tags_record(stream:u64,tags:&[(&str,&str)])->io::Result<Vec<u8>> {
    let mut rows=Vec::<u64>::new();let mut text=Vec::<u8>::new();
    if tags.len()>65536{return Err(invalid("too many DSM tags"));}
    for &(key,value) in tags {
        if key.len()!=4 || text.len().checked_add(key.len()).and_then(|n|n.checked_add(value.len())).is_none_or(|n|n>MAX_HEADER) {return Err(invalid("invalid DSM tag"));}
        rows.extend_from_slice(&[text.len() as u64,key.len() as u64,(text.len()+key.len()) as u64,value.len() as u64]);
        text.extend_from_slice(key.as_bytes());text.extend_from_slice(value.as_bytes());
    }
    let extra=tags.len().checked_mul(5).and_then(|n|n.checked_add(24)).ok_or_else(||invalid("too many DSM tags"))?;
    let mut out=sized(text.len(),extra)?;
    let n=unsafe {redux_mux_dsm_tags(stream,rows.as_ptr(),rows.len(),text.as_ptr(),text.len(),out.as_mut_ptr(),out.len())};trim(&mut out,n)?;Ok(out)
}
fn resource_prefix(r:&Resource)->io::Result<Vec<u8>> {
    let n=r.name.len().checked_add(r.description.len()).and_then(|n|n.checked_add(r.mime.len())).ok_or_else(||invalid("resource name too large"))?;
    let mut out=sized(n,32)?;
    let n=unsafe {redux_mux_dsm_resource(r.name.as_ptr(),r.name.len(),r.description.as_ptr(),r.description.len(),r.mime.as_ptr(),r.mime.len(),r.data.len() as u64,out.as_mut_ptr(),out.len())};trim(&mut out,n)?;Ok(out)
}
fn chapter_record(chapters:&[Chapter],origin:i64)->io::Result<Vec<u8>> {
    if chapters.len()>65536{return Err(invalid("too many DSM chapters"));}
    let mut rows=Vec::<i64>::new();let mut text=Vec::<u8>::new();
    for c in chapters {
        if text.len().checked_add(c.title.len()).is_none_or(|n|n>MAX_HEADER){return Err(invalid("chapters too large"));}
        rows.extend_from_slice(&[c.time,i64::try_from(text.len()).map_err(|_|invalid("chapter too large"))?,i64::try_from(c.title.len()).map_err(|_|invalid("chapter too large"))?]);text.extend_from_slice(c.title.as_bytes());
    }
    let extra=chapters.len().checked_mul(9).and_then(|n|n.checked_add(16)).ok_or_else(||invalid("too many chapters"))?;
    let mut out=sized(text.len(),extra)?;
    let n=unsafe {redux_mux_dsm_chapters(rows.as_ptr(),rows.len(),text.as_ptr(),text.len(),origin,out.as_mut_ptr(),out.len())};trim(&mut out,n)?;Ok(out)
}
fn sync_record(points:&[(i64,u64)])->io::Result<Vec<u8>> {
    let mut rows=Vec::with_capacity(points.len().checked_mul(2).ok_or_else(||invalid("too many sync points"))?);
    for &(t,pos) in points {rows.push(t);rows.push(i64::try_from(pos).map_err(|_|invalid("sync offset too large"))?);}
    let mut out=sized(points.len().checked_mul(15).ok_or_else(||invalid("too many sync points"))?,16)?;
    let n=unsafe {redux_mux_dsm_sync(rows.as_ptr(),rows.len(),out.as_mut_ptr(),out.len())};trim(&mut out,n)?;Ok(out)
}

/// Streaming DSM writer. Call `finish` to write the sync-point footer.
/// A failed sink write poisons the writer because its position is then unknown.
pub struct MediaWriter<W:Write> {
    sink:W, position:u64, streams:Vec<StreamLayout>, state:Vec<i64>, sync:Vec<(i64,u64)>,
    samples:usize, timed:bool, failed:bool,
}
impl<W:Write> MediaWriter<W> {
    /// `metadata` chapters are absolute microseconds. Old sync-point offsets
    /// cannot be reused; Blood computes safe output sync points.
    pub fn new(sink:W,streams:&[Stream],metadata:&Metadata)->io::Result<Self> {Self::new_at(sink,streams,metadata,0)}
    fn new_at(sink:W,streams:&[Stream],metadata:&Metadata,chapter_origin:i64)->io::Result<Self> {
        if streams.is_empty() || streams.len()>256 {return Err(invalid("DSM needs 1..=256 streams"));}
        if !metadata.sync_points.is_empty(){return Err(invalid("source sync offsets must be remapped to output"));}
        let mut layouts=Vec::with_capacity(streams.len());let mut descriptors=Vec::with_capacity(streams.len());
        for (id,s) in streams.iter().enumerate(){let (record,layout)=stream_record(s,id)?;descriptors.push(record);layouts.push(layout);}
        let mut global=Vec::new();let mut per_stream:Vec<Vec<(&str,&str)>>=(0..streams.len()).map(|_|Vec::new()).collect();
        for tag in &metadata.tags {match tag.stream {None=>global.push((tag.key.as_str(),tag.value.as_str())),Some(id)=>per_stream.get_mut(id).ok_or_else(||invalid("tag references missing stream"))?.push((tag.key.as_str(),tag.value.as_str()))}}
        for (id,s) in streams.iter().enumerate(){
            for (key,value) in [("LANG",s.language.as_str()),("NAME",s.title.as_str()),("DFLT",if s.default {"1"} else {""}),("FRCD",if s.forced {"1"} else {""})] {
                if value.is_empty(){continue;}
                let matches:Vec<_>=per_stream[id].iter().filter(|(k,_)|*k==key).collect();
                if matches.iter().any(|(_,v)|*v!=value){return Err(invalid("conflicting stream tag"));}
                if matches.is_empty(){per_stream[id].push((key,value));}
            }
        }
        // Construct all bounded headers before touching the sink.
        let file_info=tags_record(256,&global)?;
        let mut stream_info=Vec::with_capacity(streams.len());
        for (id,tags) in per_stream.iter().enumerate(){stream_info.push(if tags.is_empty(){None}else{Some(tags_record(id as u64,tags)?)});}
        let chapters=if metadata.chapters.is_empty(){None}else{Some(chapter_record(&metadata.chapters,chapter_origin)?)};
        let mut resources=Vec::with_capacity(metadata.resources.len());
        for r in &metadata.resources {resources.push(resource_prefix(r)?);}
        let mut header_size=file_info.len() as u64;
        for (record,info) in descriptors.iter().zip(stream_info.iter()) {header_size=header_size.checked_add(record.len() as u64).and_then(|n|n.checked_add(info.as_ref().map_or(0,|v|v.len() as u64))).ok_or_else(||invalid("DSM output too large"))?;}
        for (prefix,r) in resources.iter().zip(metadata.resources.iter()) {header_size=header_size.checked_add(prefix.len() as u64).and_then(|n|n.checked_add(r.data.len() as u64)).ok_or_else(||invalid("DSM output too large"))?;}
        header_size=header_size.checked_add(chapters.as_ref().map_or(0,|v|v.len() as u64)).ok_or_else(||invalid("DSM output too large"))?;
        if header_size>MAX_OUTPUT{return Err(invalid("DSM output exceeds 256 MiB"));}
        let state=seek_state(&layouts)?;
        let mut writer=Self{sink,position:0,streams:layouts,state,sync:Vec::new(),samples:0,timed:false,failed:false};
        writer.write_part(&file_info)?;
        for (record,info) in descriptors.iter().zip(stream_info.iter()){writer.write_part(record)?;if let Some(info)=info {writer.write_part(info)?;}}
        for (prefix,r) in resources.iter().zip(metadata.resources.iter()){writer.write_part(prefix)?;writer.write_part(&r.data)?;}
        if let Some(chapters)=chapters {writer.write_part(&chapters)?;}
        Ok(writer)
    }
    fn write_part(&mut self,data:&[u8])->io::Result<()> {
        if self.failed{return Err(invalid("DSM writer is poisoned"));}
        let next=self.position.checked_add(data.len() as u64).filter(|n|*n<=MAX_OUTPUT).ok_or_else(||invalid("DSM output exceeds 256 MiB"))?;
        if let Err(e)=self.sink.write_all(data){self.failed=true;return Err(e);}
        self.position=next;Ok(())
    }
    /// Writes a packet and returns the DSM sample-header position.
    pub fn write_packet(&mut self,packet:&Packet,payload:&[u8])->io::Result<u64> {
        if self.failed{return Err(invalid("DSM writer is poisoned"));}
        if self.samples>=LIMIT || packet.size!=payload.len(){return Err(invalid("invalid DSM packet size or count"));}
        let stream=usize::try_from(packet.stream).map_err(|_|invalid("invalid stream"))?;
        let layout=self.streams.get(stream).ok_or_else(||invalid("missing stream"))?;
        let payload=normalize_payload(packet,payload,layout)?;
        let (header,n)=sample_prefix(packet,&payload,layout,stream)?;
        if self.position.checked_add(n as u64).and_then(|p|p.checked_add(payload.len() as u64)).is_none_or(|p|p>MAX_OUTPUT){return Err(invalid("DSM output exceeds 256 MiB"));}
        let pos=self.position;
        // Blood validates every rejecting condition before mutating the state.
        let sync=seek_step(&mut self.state,stream,packet,pos)?;
        self.write_part(&header[..n])?;self.write_part(&payload)?;
        self.samples+=1;self.timed|=packet.pts!=UNKNOWN;
        if let Some(point)=sync {self.sync.push(point);}
        Ok(pos)
    }
    /// Confirm a point already proven safe by Blood's cross-stream indexer.
    /// Unsafe or not-yet-proven offsets are rejected.
    pub fn mark_sync_point(&mut self,time:i64,offset:u64)->io::Result<()> {
        if self.failed{return Err(invalid("DSM writer is poisoned"));}
        if self.sync.binary_search_by_key(&offset,|p|p.1).ok().is_some_and(|i|self.sync[i].0==time){return Ok(());}
        Err(invalid("sync point is not proven safe across all active streams"))
    }
    pub fn position(&self)->u64 {self.position}
    pub fn finish(mut self)->io::Result<W> {
        if self.failed || self.samples==0 || !self.timed || !seek_complete(&self.state) {return Err(invalid("DSM requires a safe key point for each audio/video stream"));}
        if !self.sync.is_empty(){let footer=sync_record(&self.sync)?;self.write_part(&footer)?;}
        self.sink.flush()?;Ok(self.sink)
    }
}
/// Remux a fully indexed source. Timestamps remain unshifted; AVC samples
/// are converted as necessary. Decoder-specific trim cannot be represented.
pub fn remux<W:Write>(sink:W,source:&Direct,bytes:&[u8])->io::Result<()> {
    if source.streams.is_empty() || source.streams.len()>256 || source.index.packets.is_empty() || source.index.packets.len()>LIMIT {return Err(invalid("invalid DSM source"));}
    let order=if source.streams.len()>1 {
        let mut rows=Vec::with_capacity(source.index.packets.len()*3);
        for p in &source.index.packets {rows.extend_from_slice(&[p.stream as i64,p.pts,p.dts]);}
        let mut order=vec![0u64;source.index.packets.len()];
        let mut temp=vec![0u64;order.len()];
        if unsafe {redux_mux_dsm_interleave(rows.as_ptr(),rows.len(),source.streams.len() as u64,order.as_mut_ptr(),order.len(),temp.as_mut_ptr(),temp.len())}!=1 {
            return Err(invalid("DSM requires ordered, timed packets within every stream"));
        }
        Some(order)
    } else {None};
    // Recover DSM-only media parameters before preflight. Direct's legacy
    // projection may omit WAVE block alignment/bitrate and video timing.
    let mut restored=None;
    let mut metadata=if source.index.format=="dsm" {
        let parsed=crate::demux_dsm::read(bytes,true).ok_or_else(||invalid("invalid DSM metadata source"))?;
        if parsed.packets.packets!=source.index.packets || parsed.streams.len()!=source.streams.len() ||
            parsed.streams.iter().zip(&source.streams).any(|(a,b)|
                a.kind!=b.kind || a.codec!=b.codec || a.width!=b.width || a.height!=b.height ||
                a.sample_rate!=b.sample_rate || a.channels!=b.channels || a.bits!=b.bits || a.extradata!=b.extradata) {
            return Err(invalid("DSM metadata does not match indexed source"));
        }
        let mut streams=source.streams.clone();
        for (stream,details) in streams.iter_mut().zip(&parsed.details) {
            if stream.block_align==0 {stream.block_align=details.block_align;}
            if stream.bit_rate==0 {stream.bit_rate=details.bit_rate;}
            if stream.frame_rate==(0,0) {stream.frame_rate=details.frame_rate;}
            if stream.aspect==(0,0) {stream.aspect=details.aspect;}
            stream.title.clear();stream.language.clear();stream.default=false;stream.forced=false;
        }
        restored=Some(streams);
        let mut metadata=parsed.metadata;
        metadata.sync_points.clear();
        metadata
    } else if source.index.format=="matroska" {
        let (original,fonts)=crate::demux_mkv::direct_with_fonts(bytes).ok_or_else(||invalid("invalid Matroska metadata source"))?;
        if unsafe {redux_mux_mkv_font_metadata_safe(bytes.as_ptr(),bytes.len())}!=1 ||
           (!fonts.is_empty() && (unsafe {redux_mux_mkv_dsm_chapters_safe(bytes.as_ptr(),bytes.len(),source.origin_us)}!=1 ||
            unsafe {redux_mux_mkv_dsm_languages_safe(bytes.as_ptr(),bytes.len())}!=1)) {
            return Err(invalid("Matroska metadata cannot be represented in DSM"));
        }
        if original.index.packets != source.index.packets || original.streams != source.streams {
            return Err(invalid("Matroska metadata does not match indexed source"));
        }
        crate::embedded_fonts::validate_for_copy(bytes,&fonts).map_err(|_|invalid("unsupported Matroska font"))?;
        let mut metadata=Metadata::default();
        metadata.tags=matroska_copy_tags(bytes,source.streams.len())?;
        metadata.tags.extend(matroska_language_tags(bytes,&source.streams)?);
        for font in fonts {
            let end=font.offset.checked_add(font.size).ok_or_else(||invalid("font range overflow"))?;
            let data=bytes.get(font.offset..end).ok_or_else(||invalid("font outside source"))?;
            metadata.resources.push(Resource {name:font.name,description:String::new(),mime:font.mime,data:data.to_vec()});
        }
        let mut title=vec![0u8;65536];
        let n=unsafe {redux_mux_mkv_segment_title(bytes.as_ptr(),bytes.len(),title.as_mut_ptr(),title.len())};
        let n=usize::try_from(n).ok().filter(|&n|n<=title.len()).ok_or_else(||invalid("invalid Matroska title"))?;
        if n>0 {
            let value=std::str::from_utf8(&title[..n]).map_err(|_|invalid("invalid Matroska title"))?;
            metadata.tags.push(crate::demux_dsm::Tag {stream:None,key:"TITL".into(),value:value.to_owned()});
        }
        metadata
    } else {Metadata::default()};
    let streams=restored.as_deref().unwrap_or(&source.streams);
    let mut layouts=Vec::with_capacity(streams.len());
    for (id,stream) in streams.iter().enumerate() {layouts.push(stream_record(stream,id)?.1);}
    let mut timed=false;
    let mut sample_bytes=0u64;
    let mut state=seek_state(&layouts)?;
    for i in 0..source.index.packets.len() {
        let packet=&source.index.packets[order.as_ref().map_or(i,|order|order[i] as usize)];
        let id=usize::try_from(packet.stream).map_err(|_|invalid("invalid stream"))?;
        let layout=layouts.get(id).ok_or_else(||invalid("missing stream"))?;
        let payload=normalize_payload(packet,source_payload(packet,bytes)?,layout)?;
        let (_,n)=sample_prefix(packet,&payload,layout,id)?;
        seek_step(&mut state,id,packet,sample_bytes)?;
        sample_bytes=sample_bytes.checked_add(n as u64).and_then(|x|x.checked_add(payload.len() as u64)).filter(|x|*x<=MAX_OUTPUT).ok_or_else(||invalid("DSM output exceeds 256 MiB"))?;
        timed|=packet.pts!=UNKNOWN;
    }
    if !timed || !seek_complete(&state) {return Err(invalid("DSM requires a safe key point for each audio/video stream"));}
    metadata.chapters=source.chapters.iter().map(|(time,title)|Chapter {time:*time,title:title.clone()}).collect();
    let mut writer=MediaWriter::new_at(sink,streams,&metadata,source.origin_us)?;
    for i in 0..source.index.packets.len() {
        let packet=&source.index.packets[order.as_ref().map_or(i,|order|order[i] as usize)];
        writer.write_packet(packet,source_payload(packet,bytes)?)?;
    }
    writer.finish().map(|_|())
}

#[cfg(test)]
mod embedded_tests {
    use super::*;
    use crate::{demux_dsm::{self,Tag}, splitter_api::{Direct,UNKNOWN}};

    fn packet(stream:i32, pts:i64, duration:i64, payload:&[u8])->Packet {
        Packet {stream,offset:0,size:payload.len(),pts,dts:UNKNOWN,duration,key:true,
            restart_audio:false,payload:None,skip:0,discard:0}
    }
    fn fixture_with_audio(audio:&[u8]) -> Vec<u8> {
        let streams=vec![
            Stream {kind:2,codec:"pcm_s16le".into(),sample_rate:48000,channels:1,bits:16,
                language:"eng".into(),title:"Audio".into(),..Stream::default()},
            Stream {kind:3,codec:"subrip".into(),language:"fra".into(),title:"Captions".into(),..Stream::default()},
        ];
        let metadata=Metadata {
            tags:vec![Tag {stream:None,key:"TITL".into(),value:"Essai".into()},
                Tag {stream:Some(1),key:"NOTE".into(),value:"Texte".into()},
                Tag {stream:Some(1),key:"NAME".into(),value:"Captions".into()},
                Tag {stream:Some(1),key:"TITL".into(),value:"Alternate title".into()}],
            resources:vec![Resource {name:"couverture.bin".into(),description:"Échantillon".into(),
                mime:"application/octet-stream".into(),data:vec![0,255,3,0,7,13]}],
            chapters:vec![Chapter {time:0,title:"Début".into()}],sync_points:vec![],
        };
        assert_eq!(audio.len(),9600);
        let cue=b"Test caption";
        let mut writer=MediaWriter::new(Vec::new(),&streams,&metadata).unwrap();
        writer.write_packet(&packet(0,0,100_000,audio),audio).unwrap();
        writer.write_packet(&packet(1,50_000,100_000,cue),cue).unwrap();
        writer.write_packet(&packet(0,100_000,100_000,audio),audio).unwrap();
        writer.finish().unwrap()
    }
    fn fixture() -> Vec<u8> {
        let audio:Vec<u8>=(0..9600).map(|i| (i%251) as u8).collect();
        fixture_with_audio(&audio)
    }
    // Mirrors the current production direct.rs conversion, whose Direct API
    // intentionally does not carry DSM container resources.
    fn indexed(bytes:&[u8])->Direct {
        let parsed=demux_dsm::read(bytes,true).unwrap();
        let streams=parsed.streams.into_iter().map(|s|Stream {kind:s.kind,codec:s.codec,
            width:s.width,height:s.height,sample_rate:s.sample_rate,channels:s.channels,bits:s.bits,
            extradata:s.extradata,time_base:(1,1_000_000),..Stream::default()}).collect();
        let mut source=Direct::new(parsed.packets,streams);
        for tag in parsed.metadata.tags {
            if let Some(i)=tag.stream {
                match tag.key.as_str() {"NAME"|"TITL"=>source.streams[i].title=tag.value,
                    "LANG"=>source.streams[i].language=tag.value,_=>{}}
            }
        }
        source.chapters=parsed.metadata.chapters.into_iter().map(|c|(c.time,c.title)).collect();
        source
    }
    #[test]
    fn remux_preserves_resources_tags_and_rebuilds_sync_offsets() {
        let input=fixture();
        let input_metadata=demux_dsm::metadata(&input).unwrap();
        let details=demux_dsm::stream_details(&input).unwrap();
        assert_eq!((details[0].id,details[0].block_align,details[0].bit_rate),(0,2,768_000));
        assert_eq!(details[1].id,1);
        assert_eq!(input_metadata.resources.len(),1);
        let mut source=indexed(&input);
        source.chapters.push((150_000,"Next chapter makes offsets different".into()));
        let mut output=Vec::new();
        remux(&mut output,&source,&input).unwrap();
        let result=demux_dsm::read(&output,true).unwrap();
        assert_eq!(result.details,details);
        assert_eq!(result.metadata.resources,input_metadata.resources);
        assert_eq!(result.metadata.tags,input_metadata.tags);
        assert_eq!(result.metadata.chapters.len(),2);
        assert_eq!(result.metadata.chapters[1].time,150_000);
        assert!(!input_metadata.sync_points.is_empty());
        assert!(!result.metadata.sync_points.is_empty());
        assert_ne!(result.metadata.sync_points[0].offset,input_metadata.sync_points[0].offset);
        for point in &result.metadata.sync_points {
            assert_eq!(&output[point.offset..point.offset+4],b"DSMS");
            assert_eq!(output[point.offset+4] >> 3,4);
        }
        assert_eq!(result.packets.packets.len(),source.index.packets.len());
        for (a,b) in source.index.packets.iter().zip(&result.packets.packets) {
            assert_eq!((a.stream,a.pts,a.duration,a.key),(b.stream,b.pts,b.duration,b.key));
            assert_eq!(&input[a.offset..a.offset+a.size],&output[b.offset..b.offset+b.size]);
        }
    }
    #[test]
    fn remux_rejects_unrelated_or_changed_dsm_index_without_writes() {
        let input=fixture();
        let mut source=indexed(&input);
        source.index.packets[0].pts+=1;
        let mut output=Vec::new();
        assert!(remux(&mut output,&source,&input).is_err());
        assert!(output.is_empty());
        let mut source=indexed(&input);
        source.streams[0].sample_rate=44100;
        assert!(remux(&mut output,&source,&input).is_err());
        assert!(output.is_empty());
    }
    #[test]
    fn remux_interleaves_tracks_and_keeps_overlapping_captions() {
        use crate::splitter_api::Index;
        let streams=vec![Stream {kind:2,codec:"pcm_s16le".into(),sample_rate:48000,channels:1,bits:16,..Stream::default()},
            Stream {kind:3,codec:"subrip".into(),..Stream::default()}];
        let mut index=Index::new("synthetic");
        for pts in [0,100_000] {index.owned(0,vec![0;9600],pts,UNKNOWN,100_000,true).unwrap();}
        index.owned(1,b"first".to_vec(),50_000,UNKNOWN,100_000,true).unwrap();
        index.owned(1,b"second".to_vec(),80_000,UNKNOWN,100_000,true).unwrap();
        let source=Direct::new(index,streams);
        let mut output=Vec::new();
        remux(&mut output,&source,&[]).unwrap();
        let parsed=demux_dsm::read(&output,true).unwrap();
        assert_eq!(parsed.packets.packets.iter().map(|p|(p.stream,p.pts)).collect::<Vec<_>>(),
            vec![(0,0),(1,50_000),(1,80_000),(0,100_000)]);
        assert_eq!(&output[parsed.packets.packets[1].offset..][..5],b"first");
        assert_eq!(&output[parsed.packets.packets[2].offset..][..6],b"second");
        assert!(!parsed.metadata.sync_points.is_empty());
        let mut bad=source;
        bad.index.packets[1].pts=-1;
        let mut sink=Vec::new();
        assert!(remux(&mut sink,&bad,&[]).is_err());
        assert!(sink.is_empty());
        bad.index.packets[1].pts=100_000;
        bad.index.packets[1].dts=99_999;
        assert!(remux(&mut sink,&bad,&[]).is_err());
        assert!(sink.is_empty());
    }
    #[test]
    #[ignore = "requires REDUX_TEST_FFMPEG"]
    fn generated_audio_and_embedded_resource_round_trip() {
        let exe=std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG");
        let generated=std::process::Command::new(exe).args(["-hide_banner","-loglevel","error",
            "-f","lavfi","-i","anoisesrc=sample_rate=48000:duration=0.1:seed=237",
            "-ac","1","-ar","48000","-c:a","pcm_s16le","-f","s16le","pipe:1"]).output().unwrap();
        assert!(generated.status.success(),"{}",String::from_utf8_lossy(&generated.stderr));
        let input=fixture_with_audio(&generated.stdout);
        let source=indexed(&input);
        let mut output=Vec::new();
        remux(&mut output,&source,&input).unwrap();
        let parsed=demux_dsm::read(&output,true).unwrap();
        assert_eq!(parsed.metadata.resources,demux_dsm::metadata(&input).unwrap().resources);
        let audio:Vec<_>=parsed.packets.packets.iter().filter(|p|p.stream==0).collect();
        assert_eq!(audio.len(),2);
        for p in audio {assert_eq!(&output[p.offset..p.offset+p.size],generated.stdout);}
        assert!(!parsed.metadata.sync_points.is_empty());
    }
}
