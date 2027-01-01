//! Complete-index WAV/RF64 remuxer. Header, byte-order and frame policy live in Blood.
use std::io::{self, Write};
use crate::splitter_api::{Direct, Packet, LIMIT, UNKNOWN};

unsafe extern "C" {
    fn redux_mux_wave_format(codec:*const u8, codec_len:usize, params:*const u64, params_len:usize, info:*mut u64, info_len:usize)->u32;
    fn redux_mux_wave_trim(info:*const u64, info_len:usize, size:u64, skip:u64, discard:u64, out:*mut u64, out_len:usize)->u32;
    fn redux_mux_wave_header(info:*const u64, info_len:usize, size:u64, out:*mut u8, out_len:usize)->u64;
    fn redux_mux_wave_convert(info:*const u64, info_len:usize, input:*const u8, input_len:usize, output:*mut u8, output_len:usize)->u32;
    fn redux_mux_wave_contiguous(rate:u64,frames:u64,first:i64,current:i64)->u32;
}
fn invalid(message:&str)->io::Error { io::Error::new(io::ErrorKind::InvalidInput,message) }
fn payload<'a>(packet:&'a Packet, data:&'a [u8])->io::Result<&'a [u8]> {
    let data=match &packet.payload {
        Some(bytes)=>bytes.as_ref(),
        None=>data.get(packet.offset..packet.offset.checked_add(packet.size).ok_or_else(||invalid("WAV packet range overflow"))?).ok_or_else(||invalid("WAV packet outside source"))?,
    };
    if data.len()!=packet.size || data.is_empty() || data.len()>64*1024*1024 {return Err(invalid("invalid WAV packet size"));}
    Ok(data)
}
fn trimmed(info:&[u64;12],packet:&Packet,len:usize)->io::Result<(usize,usize)> {
    let mut row=[0u64;2];
    if unsafe{redux_mux_wave_trim(info.as_ptr(),info.len(),len as u64,packet.skip as u64,packet.discard as u64,row.as_mut_ptr(),row.len())}!=1{return Err(invalid("invalid WAV packet alignment or trim"));}
    let start=usize::try_from(row[0]).map_err(|_|invalid("WAV trim overflow"))?;
    let size=usize::try_from(row[1]).map_err(|_|invalid("WAV trim overflow"))?;
    Ok((start,size))
}
/// Remux a single complete PCM-family stream. Lengths are computed before writing,
/// so the sink only needs Write and can be a pipe or another non-seekable sink.
pub fn remux<W:Write>(mut sink:W,source:&Direct,bytes:&[u8])->io::Result<()> {
    if source.streams.len()!=1 || source.index.packets.is_empty() || source.index.packets.len()>LIMIT {return Err(invalid("WAV needs one audio stream and packets"));}
    if !source.chapters.is_empty() {return Err(invalid("WAV chapter export is unsupported"));}
    let stream=&source.streams[0];
    if stream.kind!=2 || !stream.extradata.is_empty() || stream.initial_padding!=0 {return Err(invalid("unsupported WAV codec metadata"));}
    let params=[stream.sample_rate as u64,stream.channels as u64,stream.bits as u64,stream.block_align as u64,stream.channel_mask];
    let mut info=[0u64;12];
    if unsafe{redux_mux_wave_format(stream.codec.as_ptr(),stream.codec.len(),params.as_ptr(),params.len(),info.as_mut_ptr(),info.len())}!=1{return Err(invalid("unsupported WAV audio format"));}
    let mut total=0u64; let mut untrimmed_frames=0u64;
    let first=source.index.packets[0].pts; let timed=first!=UNKNOWN;
    for (i,packet) in source.index.packets.iter().enumerate() {
        if packet.stream!=0 || (packet.pts!=UNKNOWN)!=timed {return Err(invalid("invalid WAV packet stream or timestamps"));}
        if (i!=0 && packet.skip!=0) || (i+1!=source.index.packets.len() && packet.discard!=0) {return Err(invalid("WAV trim must be at stream boundaries"));}
        if timed && unsafe{redux_mux_wave_contiguous(info[9],untrimmed_frames,first,packet.pts)}!=1{return Err(invalid("WAV cannot represent timeline gaps or overlaps"));}
        let data=payload(packet,bytes)?;
        let (_,size)=trimmed(&info,packet,data.len())?;
        total=total.checked_add(size as u64).ok_or_else(||invalid("WAV data too large"))?;
        untrimmed_frames=untrimmed_frames.checked_add(data.len() as u64/info[0]).ok_or_else(||invalid("WAV timeline too large"))?;
    }
    if total==0 {return Err(invalid("WAV has no samples after trim"));}
    let mut header=[0u8;128];
    let h=unsafe{redux_mux_wave_header(info.as_ptr(),info.len(),total,header.as_mut_ptr(),header.len())};
    let h=usize::try_from(h).map_err(|_|invalid("invalid WAV header"))?;
    if h==0 || h>header.len(){return Err(invalid("WAV output too large"));}
    // Every format, range and timing check above occurs before the first write.
    sink.write_all(&header[..h])?;
    let mut converted=vec![0u8;49152];
    for packet in &source.index.packets {
        let data=payload(packet,bytes)?; let (start,size)=trimmed(&info,packet,data.len())?;
        let data=data.get(start..start.checked_add(size).ok_or_else(||invalid("WAV trim overflow"))?).ok_or_else(||invalid("invalid WAV trim"))?;
        if info[1]==0 {sink.write_all(data)?;} else {
            for chunk in data.chunks(converted.len()) {
                if unsafe{redux_mux_wave_convert(info.as_ptr(),info.len(),chunk.as_ptr(),chunk.len(),converted.as_mut_ptr(),converted.len())}!=1{return Err(invalid("invalid WAV sample conversion"));}
                sink.write_all(&converted[..chunk.len()])?;
            }
        }
    }
    if total & 1 != 0 {sink.write_all(&[0])?;}
    sink.flush()
}
