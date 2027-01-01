//! Fail-closed Ogg Opus/Vorbis splitter. Parsing and timestamp policy reside in Blood.
use crate::splitter_api::{Direct, Index, Stream, LIMIT};

unsafe extern "C" {
    fn redux_demux_ogg_streams(data:*const u8, data_len:usize, raw:*mut u8, raw_len:usize, out:*mut u64, out_len:usize)->u32;
    fn redux_demux_ogg_stream_extra(raw:*const u8, raw_len:usize, info:*const u64, info_len:usize, extra:*mut u8, extra_len:usize)->u32;
    fn redux_demux_ogg_sizes(data:*const u8, data_len:usize, result:*mut u64, result_len:usize)->u32;
    fn redux_demux_ogg_header_size(data:*const u8, data_len:usize, out:*mut u64, out_len:usize)->u32;
    fn redux_demux_ogg_format(data:*const u8, data_len:usize, raw:*mut u8, raw_len:usize, meta:*mut u64, meta_len:usize)->u32;
    fn redux_demux_ogg_extradata(raw:*const u8, raw_len:usize, meta:*const u64, meta_len:usize, extra:*mut u8, extra_len:usize)->u32;
    fn redux_demux_ogg_parse_direct(data:*const u8, data_len:usize, payload:*mut u8, payload_len:usize, records:*mut i64, records_len:usize, count:*mut u64, count_len:usize)->u32;
    fn redux_demux_ogg_parse(data:*const u8, data_len:usize, payload:*mut u8, payload_len:usize, records:*mut i64, records_len:usize, count:*mut u64, count_len:usize)->u32;
}

pub fn parse(data:&[u8])->Option<Index> { parse_mode(data,false).map(|value|value.0) }
fn parse_mode(data:&[u8], direct:bool)->Option<(Index,u64)> {
    if data.len()<27 || data.len()>256*1024*1024 { return None; }
    let mut sizes=[0u64;2];
    if unsafe { redux_demux_ogg_sizes(data.as_ptr(),data.len(),sizes.as_mut_ptr(),sizes.len()) } != 1 { return None; }
    let max_packets=usize::try_from(sizes[0]).ok()?.min(LIMIT);
    let bytes=usize::try_from(sizes[1]).ok()?;
    let capacity=bytes.checked_add(bytes.min(4*1024*1024))?;
    let mut payload=vec![0u8;capacity];
    let mut records=vec![0i64;max_packets.checked_mul(9)?];
    let mut count=[0u64;2];
    let ok=unsafe { if direct { redux_demux_ogg_parse_direct(data.as_ptr(),data.len(),payload.as_mut_ptr(),payload.len(),records.as_mut_ptr(),records.len(),count.as_mut_ptr(),count.len()) } else { redux_demux_ogg_parse(data.as_ptr(),data.len(),payload.as_mut_ptr(),payload.len(),records.as_mut_ptr(),records.len(),count.as_mut_ptr(),count.len()) } };
    if ok!=1 || count[0] as usize>max_packets { return None; }
    let mut index=Index::new("ogg");
    for record in records.chunks_exact(9).take(count[0] as usize) {
        let size=usize::try_from(record[2]).ok()?;
        let scratch=usize::try_from(record[1]).ok()?;
        if !(0..=3).contains(&record[8]) { return None; }
        if record[0]>=0 {
            let offset=usize::try_from(record[0]).ok()?;
            data.get(offset..offset.checked_add(size)?)?;
            index.push(i32::try_from(record[7]).ok()?,offset,size,record[3],record[3],record[4],record[8]&1!=0)?;
        } else {
            let bytes=payload.get(scratch..scratch.checked_add(size)?)?.to_vec();
            index.owned(i32::try_from(record[7]).ok()?,bytes,record[3],record[3],record[4],record[8]&1!=0)?;
        }
        let packet=index.packets.last_mut()?;
        packet.skip=u32::try_from(record[5]).ok()?;
        packet.discard=u32::try_from(record[6]).ok()?;
        packet.restart_audio=record[8]&2!=0;
    }
    Some((index,count[1]))
}

/// Decoder parameters for a fully packetizable, single logical track.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Format {
    pub codec: &'static str,
    pub sample_rate: u32,
    pub channels: u32,
    /// Playable sample frames, after Opus pre-skip.
    pub frames: u64,
    pub extradata: Vec<u8>,
    pub initial_padding: u32,
}

pub fn format(data:&[u8])->Option<Format> {
    // A standalone format must be usable by the packet path. Chained or
    // multiplexed streams have no single codec-parameter description.
    drop(parse(data)?);
    format_from_index(data)
}
pub(super) fn format_from_index(data:&[u8])->Option<Format> {
    let mut header_size=0u64;
    if unsafe { redux_demux_ogg_header_size(data.as_ptr(),data.len(),&mut header_size,1) } != 1 { return None; }
    let mut raw=vec![0u8;usize::try_from(header_size).ok()?];
    let mut meta=[0u64;10];
    if unsafe { redux_demux_ogg_format(data.as_ptr(),data.len(),raw.as_mut_ptr(),raw.len(),meta.as_mut_ptr(),meta.len()) } != 1 { return None; }
    let codec=match meta[0] { 1=>"opus", 2=>"vorbis", _=>return None };
    let size=usize::try_from(meta[8]).ok()?;
    if size>16*1024*1024 { return None; }
    let mut extradata=vec![0;size];
    if unsafe { redux_demux_ogg_extradata(raw.as_ptr(),raw.len(),meta.as_ptr(),meta.len(),extradata.as_mut_ptr(),extradata.len()) } != 1 { return None; }
    Some(Format { codec, sample_rate:u32::try_from(meta[1]).ok()?, channels:u32::try_from(meta[2]).ok()?, frames:meta[3], extradata, initial_padding:u32::try_from(meta[4]).ok()? })
}

/// Opens supported complete Ogg streams without libavformat.
/// Compatible audio chains use a continuous timeline; `parse` mirrors libavformat.
pub fn direct(data:&[u8])->Option<Direct> {
    let (index,cut_origin)=parse_mode(data,true)?;
    let bytes=data.len().min(16*1024*1024);
    let mut raw=vec![0u8;bytes.checked_add(bytes.min(4*1024*1024))?];
    let mut info=vec![0u64;20483];
    if unsafe { redux_demux_ogg_streams(data.as_ptr(),data.len(),raw.as_mut_ptr(),raw.len(),info.as_mut_ptr(),info.len()) } != 1 { return None; }
    let count=usize::try_from(info[0]).ok()?;
    if count==0 || count>1024 { return None; }
    let mut streams=Vec::with_capacity(count);
    for (id,r) in info[3..3+count*20].chunks_exact(20).enumerate() {
        let (kind,codec)=match r[0] {1=>(2,"opus"),2=>(2,"vorbis"),3=>(1,"theora"),4=>(2,"flac"),5=>(2,"speex"),_=>return None};
        let size=usize::try_from(r[17]).ok()?;
        if size==0 || size>16*1024*1024 { return None; }
        let mut extradata=vec![0u8;size];
        if unsafe { redux_demux_ogg_stream_extra(raw.as_ptr(),raw.len(),r.as_ptr(),r.len(),extradata.as_mut_ptr(),extradata.len()) } != 1 { return None; }
        let sample_rate=u32::try_from(r[1]).ok()?;
        let channels=u32::try_from(r[2]).ok()?;
        let frame_rate=(u32::try_from(r[5]).ok()?,u32::try_from(r[6]).ok()?);
        let time_base=if kind==1 { (frame_rate.1,frame_rate.0) } else { (1,sample_rate) };
        if time_base.0==0 || time_base.1==0 { return None; }
        streams.push(Stream {kind,codec:codec.into(),extradata,width:u32::try_from(r[3]).ok()?,height:u32::try_from(r[4]).ok()?,frame_rate,aspect:(u32::try_from(r[7]).ok()?,u32::try_from(r[8]).ok()?),sample_rate,channels,channel_mask:match channels {1=>4,2=>3,_=>0},bits:u32::try_from(r[19]).ok()?,initial_padding:u32::try_from(r[9]).ok()?,time_base,id:i32::try_from(id).ok()?,..Default::default()});
    }
    if index.packets.iter().any(|p|usize::try_from(p.stream).map_or(true,|id|id>=count)) {return None;}
    Some(Direct {index,streams,origin_us:-i64::try_from(info[2].max(cut_origin)).ok()?,duration_us:i64::try_from(info[1]).ok()?,chapters:Vec::new()})
}
