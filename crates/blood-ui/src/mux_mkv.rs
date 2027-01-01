//! Bounded Matroska serialization through the Blood EBML writer.
use crate::splitter_api::{Direct, UNKNOWN};
use std::{borrow::Cow, io::{self, Write}};

unsafe extern "C" {
    fn redux_mux_mkv_transform_mode(format:*const u8,format_len:usize,codec:*const u8,codec_len:usize)->u32;
    fn redux_mux_mkv_annexb_config(data:*const u8,len:usize,out:*mut u8,out_len:usize)->u64;
    fn redux_mux_mkv_annexb_packet_config(data:*const u8,len:usize,out:*mut u8,out_len:usize)->u64;
    fn redux_mux_mkv_annexb_packet(data:*const u8,len:usize,out:*mut u8,out_len:usize)->u64;
    fn redux_mux_mkv_inputs_valid(tracks:u64,packets:u64,chapters:u64,duration:i64)->u32;
    fn redux_mux_mkv_chapter_time(time:i64,previous:i64,out:*mut i64,out_len:usize)->u32;
    fn redux_mux_mkv_chapter_range(start:i64,end:i64,has_end:u32,out:*mut i64,out_len:usize)->u32;
    fn redux_mux_mkv_language_valid(data:*const u8,len:usize)->u32;
    fn redux_mux_mkv_stream_policy(params:*const u64,params_len:usize,codec:*const u8,codec_len:usize,extra:*const u8,extra_len:usize,language:*const u8,language_len:usize,out:*mut i64,out_len:usize)->u32;
    fn redux_mux_mkv_text_valid(text:*const u8,len:usize)->u32;
    fn redux_mux_mkv_packet_policy(packet:*const i64,packet_len:usize,stream:*const i64,stream_len:usize,codec:*const u8,codec_len:usize,extra:*const u8,extra_len:usize,data:*const u8,data_len:usize,state:*mut i64,state_len:usize,out:*mut i64,out_len:usize)->u32;
    fn redux_mux_mkv_interleave_time(pts:i64,dts:i64,origin:i64,padding:u64,rate:u64,out:*mut i64,out_len:usize)->u32;
    fn redux_mux_dsm_mkv_tag(key: *const u8, key_len: usize, global: u32) -> u32;
    fn redux_mux_mkv_dsm_tags_build(rows:*const i64,rows_len:usize,blob:*const u8,blob_len:usize,tracks:*const u64,tracks_len:usize,out:*mut u8,out_len:usize)->i64;
    fn redux_mux_mkv_font_metadata_safe(data:*const u8,len:usize)->u32;
    fn redux_mux_mkv_header(
        tracks: *const i64,
        tracks_len: usize,
        chapters: *const i64,
        chapters_len: usize,
        blob: *const u8,
        blob_len: usize,
        duration_bits: i64,
        cues_position: i64,
        out: *mut u8,
        out_len: usize,
        state: *mut i64,
        state_len: usize,
    ) -> i64;
    fn redux_mux_mkv_block(
        track: i32,
        kind: i32,
        key: i32,
        pts: i64,
        dts: i64,
        previous: i64,
        size: i64,
        duration: i64,
        discard_ns: i64,
        out: *mut u8,
        out_len: usize,
        state: *mut i64,
        state_len: usize,
    ) -> i64;
    fn redux_mux_mkv_cue_header(count: i64, out: *mut u8, out_len: usize) -> i64;
    fn redux_mux_mkv_cue(track: i32, pts: i64, position: i64, out: *mut u8, out_len: usize) -> i64;
    fn redux_mux_mkv_order(
        rows: *const i64,
        rows_len: usize,
        tracks: i32,
        order: *mut i64,
        order_len: usize,
    ) -> i64;
    fn redux_mux_mkv_sort_cues(
        rows: *const i64,
        rows_len: usize,
        order: *mut i64,
        order_len: usize,
    ) -> i64;
    fn redux_mux_mkv_track_cue(kind: i32, key: i32, pts: i64, last: i64) -> i32;
    fn redux_mux_mkv_cues_header_bytes(size: i64, out: *mut u8, out_len: usize) -> i64;
    fn redux_mux_mkv_subtitle_cue(
        track: i32,
        pts: i64,
        position: i64,
        duration: i64,
        out: *mut u8,
        out_len: usize,
    ) -> i64;
    fn redux_mux_mkv_chapters_extended(
        rows: *const i64,
        rows_len: usize,
        blob: *const u8,
        blob_len: usize,
        out: *mut u8,
        out_len: usize,
    ) -> i64;
    fn redux_mux_mkv_attachments_header(size: i64, out: *mut u8, out_len: usize) -> i64;
    fn redux_mux_mkv_attachment_prefix(
        name: *const u8,
        name_len: usize,
        mime: *const u8,
        mime_len: usize,
        size: i64,
        uid: i64,
        out: *mut u8,
        out_len: usize,
    ) -> i64;
    fn redux_mux_mkv_chapter_uids(
        data: *const u8,
        data_len: usize,
        out: *mut u64,
        out_len: usize,
    ) -> i64;
    fn redux_mux_mkv_track_uids(
        data: *const u8,
        data_len: usize,
        out: *mut u64,
        out_len: usize,
    ) -> i64;
    fn redux_mux_mkv_supported_tags(
        data: *const u8,
        data_len: usize,
        chapters: *const u64,
        chapters_len: usize,
        tracks: *const u64,
        tracks_len: usize,
        out: *mut u8,
        out_len: usize,
    ) -> i64;
    fn redux_mux_mkv_segment_title(
        data: *const u8,
        data_len: usize,
        out: *mut u8,
        out_len: usize,
    ) -> i64;
    fn redux_mux_mkv_track_languages(
        data: *const u8,
        data_len: usize,
        out: *mut i64,
        out_len: usize,
    ) -> i64;
    fn redux_mux_mkv_header_languages(
        tracks: *const i64,
        tracks_len: usize,
        chapters: *const i64,
        chapters_len: usize,
        blob: *const u8,
        blob_len: usize,
        uids: *const u64,
        uids_len: usize,
        title: *const u8,
        title_len: usize,
        langs: *const i64,
        langs_len: usize,
        duration_bits: i64,
        cues_position: i64,
        out: *mut u8,
        out_len: usize,
        state: *mut i64,
        state_len: usize,
    ) -> i64;
    fn blood_last_trap_code() -> i32;
}
const MAX_BLOB: usize = 16 * 1024 * 1024;
fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
fn append(blob: &mut Vec<u8>, data: &[u8]) -> io::Result<(i64, i64)> {
    let end = blob
        .len()
        .checked_add(data.len())
        .filter(|n| *n <= MAX_BLOB)
        .ok_or_else(|| invalid("Matroska input exceeds the bounded mux size"))?;
    blob.try_reserve(data.len())
        .map_err(|_| invalid("Could not allocate Matroska input"))?;
    let offset = blob.len() as i64;
    blob.extend_from_slice(data);
    debug_assert_eq!(blob.len(), end);
    Ok((offset, data.len() as i64))
}
fn positive_bits(n: f64) -> io::Result<i64> {
    if !n.is_finite() || n < 0.0 {
        return Err(invalid("Invalid Matroska numeric value"));
    }
    i64::try_from(n.to_bits()).map_err(|_| invalid("Invalid floating-point value"))
}
fn text(blob: &mut Vec<u8>, s: &str) -> io::Result<(i64, i64)> {
    if unsafe { redux_mux_mkv_text_valid(s.as_ptr(),s.len()) } != 1 || unsafe { blood_last_trap_code() } != 0 {
        return Err(invalid("Invalid Matroska text"));
    }
    append(blob, s.as_bytes())
}
#[cfg(test)]
fn valid_avcc(data: &[u8]) -> bool {
    if data.len() < 7 || data[0] != 1 || data[4] & 3 == 2 { return false; }
    let mut pos = 6usize;
    let mut count = data[5] & 31;
    for pass in 0..2 {
        if pass == 1 {
            let Some(&n) = data.get(pos) else { return false; };
            pos += 1; count = n;
        }
        if count == 0 { return false; }
        for _ in 0..count {
            let Some(length) = data.get(pos..pos + 2) else { return false; };
            let size = usize::from(u16::from_be_bytes([length[0], length[1]]));
            pos += 2;
            if size == 0 || size > data.len() - pos { return false; }
            pos += size;
        }
    }
    true
}
#[cfg(test)]
fn valid_aac(data: &[u8], rate: u32, channels: u32) -> bool {
    const RATES: [u32; 13] = [96000,88200,64000,48000,44100,32000,24000,22050,16000,12000,11025,8000,7350];
    if data.len() < 2 || data[0] >> 3 != 2 { return false; }
    let index = usize::from(((data[0] & 7) << 1) | (data[1] >> 7));
    RATES.get(index) == Some(&rate) && u32::from((data[1] >> 3) & 15) == channels
}
/// Writes indexed Matroska incrementally, preserving input decode order.
/// A single packet is a bounded cluster; payloads are never accumulated.
pub fn remux<W: Write>(mut sink: W, source: &Direct, bytes: &[u8]) -> io::Result<()> {
    let valid = unsafe { redux_mux_mkv_inputs_valid(source.streams.len() as u64,source.index.packets.len() as u64,source.chapters.len() as u64,source.duration_us) };
    if valid != 1 || unsafe { blood_last_trap_code() } != 0 { return Err(invalid("Unsupported Matroska track, packet, chapter or duration")); }
    let mut blob = Vec::new();
    let mut tracks = Vec::<i64>::new();
    tracks
        .try_reserve_exact(source.streams.len() * 19)
        .map_err(|_| invalid("Track allocation failed"))?;
    let mut normalized_extras = Vec::with_capacity(source.streams.len());
    for (stream_index,s) in source.streams.iter().enumerate() {
        let mode = unsafe { redux_mux_mkv_transform_mode(source.index.format.as_ptr(),source.index.format.len(),s.codec.as_ptr(),s.codec.len()) };
        if unsafe { blood_last_trap_code() } != 0 { return Err(invalid("Invalid AVC transform")); }
        let normalized = if mode == 1 {
            let in_band = s.extradata.is_empty();
            let config = if in_band {
                let packet = source.index.packets.iter().find(|p|p.stream == stream_index as i32).ok_or_else(|| invalid("Missing AVC packet"))?;
                if let Some(payload) = &packet.payload {
                    if payload.len() != packet.size { return Err(invalid("Packet payload length mismatch")); }
                    payload.as_ref()
                } else {
                    let end = packet.offset.checked_add(packet.size).ok_or_else(|| invalid("Packet range overflow"))?;
                    bytes.get(packet.offset..end).ok_or_else(|| invalid("Packet range outside source"))?
                }
            } else { &s.extradata };
            if !in_band && config.len() > 1048576 { return Err(invalid("AVC configuration too large")); }
            let capacity = if in_band { 1048587 } else { config.len().checked_add(11).ok_or_else(|| invalid("AVC configuration too large"))? };
            let mut output = vec![0u8;capacity];
            let count = unsafe { if in_band { redux_mux_mkv_annexb_packet_config(config.as_ptr(),config.len(),output.as_mut_ptr(),output.len()) } else { redux_mux_mkv_annexb_config(config.as_ptr(),config.len(),output.as_mut_ptr(),output.len()) } };
            if unsafe { blood_last_trap_code() } != 0 { return Err(invalid("Invalid Annex B AVC configuration")); }
            let size = usize::try_from(count).ok().and_then(|v|v.checked_sub(1)).filter(|&n|n<=output.len()).ok_or_else(|| invalid("Invalid Annex B AVC configuration"))?;
            output.truncate(size); Some(output)
        } else if mode == 0 { None } else { return Err(invalid("Invalid AVC transform")); };
        let extra = normalized.as_deref().unwrap_or(&s.extradata);
        let params = [u64::from(s.kind as u32),u64::from(s.width),u64::from(s.height),
            u64::from(s.sample_rate),u64::from(s.channels),u64::from(s.bits),u64::from(s.block_align),
            s.channel_mask,u64::from(s.initial_padding),u64::from(s.frame_rate.0),u64::from(s.frame_rate.1),
            u64::from(s.aspect.0),u64::from(s.aspect.1)];
        let mut policy = [0i64; 4];
        let codec = unsafe { redux_mux_mkv_stream_policy(params.as_ptr(),params.len(),s.codec.as_ptr(),s.codec.len(),
            extra.as_ptr(),extra.len(),s.language.as_ptr(),s.language.len(),policy.as_mut_ptr(),policy.len()) };
        if codec == 0 || unsafe { blood_last_trap_code() } != 0 { return Err(invalid("Blood rejected Matroska stream")); }
        let codec = i64::from(codec);
        let (private_off, private_len) = append(&mut blob, extra)?;
        let (lang_off, lang_len) = text(&mut blob, &s.language)?;
        let (title_off, title_len) = text(&mut blob, &s.title)?;
        let [default_duration, display_w, display_h, codec_delay] = policy;
        tracks.extend_from_slice(&[
            codec,
            s.kind as i64,
            s.width as i64,
            s.height as i64,
            positive_bits(s.sample_rate as f64)?,
            s.channels as i64,
            if codec == 1 { s.bits as i64 } else { 0 },
            s.default as i64,
            s.forced as i64,
            private_off,
            private_len,
            lang_off,
            lang_len,
            title_off,
            title_len,
            default_duration,
            display_w,
            display_h,
            codec_delay,
        ]);
        normalized_extras.push(normalized);
    }
    let mut chapters = Vec::<i64>::new();
    let mut previous_chapter = -1;
    for (time, title) in &source.chapters {
        // Direct chapter timestamps are already relative to the media origin.
        let mut value = [0i64];
        let ok = unsafe { redux_mux_mkv_chapter_time(*time,previous_chapter,value.as_mut_ptr(),value.len()) };
        if ok != 1 || unsafe { blood_last_trap_code() } != 0 { return Err(invalid("Invalid chapter timestamp")); }
        let time = value[0];
        previous_chapter = time;
        let (off, len) = text(&mut blob, title)?;
        chapters.extend_from_slice(&[time, off, len]);
    }
    // Recover metadata that Direct deliberately keeps outside its flat fields.
    // Both readers reject unsupported attachments and malformed chapter trees.
    let mut chapter_header = Vec::new();
    let mut chapter_tags = Vec::new();
    let mut track_uids = Vec::<u64>::new();
    let mut track_languages = Vec::<i64>::new();
    let mut segment_title = Vec::<u8>::new();
    let mut attachment_headers = Vec::new();
    let mut attachment_size = 0usize;
    let mut attachment_payload = 0usize;
    if source.index.format == "matroska" {
        if unsafe { redux_mux_mkv_font_metadata_safe(bytes.as_ptr(),bytes.len()) } != 1 {
            return Err(invalid("Matroska attachment metadata cannot be preserved"));
        }
        // UID association is safe only when the caller retains the exact track order.
        let (original, _) = crate::demux_mkv::direct_with_fonts(bytes)
            .ok_or_else(|| invalid("Unsupported Matroska source"))?;
        if original.streams != source.streams {
            return Err(invalid("Matroska track mapping changed"));
        }
        track_uids.resize(source.streams.len(), 0);
        let count = unsafe {
            redux_mux_mkv_track_uids(
                bytes.as_ptr(),
                bytes.len(),
                track_uids.as_mut_ptr(),
                track_uids.len(),
            )
        };
        if unsafe { blood_last_trap_code() } != 0 || count != track_uids.len() as i64 {
            return Err(invalid("Unsupported Matroska track UID"));
        }
        track_languages.resize(source.streams.len() * 3, 0);
        let count = unsafe {
            redux_mux_mkv_track_languages(
                bytes.as_ptr(),
                bytes.len(),
                track_languages.as_mut_ptr(),
                track_languages.len(),
            )
        };
        if unsafe { blood_last_trap_code() } != 0 || count != source.streams.len() as i64 {
            return Err(invalid("Unsupported track languages"));
        }
        for row in track_languages.chunks_exact_mut(3) {
            let offset =
                usize::try_from(row[1]).map_err(|_| invalid("Invalid track language offset"))?;
            let len =
                usize::try_from(row[2]).map_err(|_| invalid("Invalid track language length"))?;
            let end = offset
                .checked_add(len)
                .ok_or_else(|| invalid("Invalid track language range"))?;
            let lang = bytes
                .get(offset..end)
                .ok_or_else(|| invalid("Invalid track language range"))?;
            if !lang.is_ascii() || lang.contains(&0) {
                return Err(invalid("Invalid IETF track language"));
            }
            let (off, size) = append(&mut blob, lang)?;
            row[1] = off;
            row[2] = size;
        }
        segment_title.resize(65536, 0);
        let n = unsafe {
            redux_mux_mkv_segment_title(
                bytes.as_ptr(),
                bytes.len(),
                segment_title.as_mut_ptr(),
                segment_title.len(),
            )
        };
        let n = checked_count(n, segment_title.len(), 0)?;
        segment_title.truncate(n);
        if std::str::from_utf8(&segment_title).is_err() || segment_title.contains(&0) {
            return Err(invalid("Invalid Matroska segment title"));
        }
        let mut chapter_uids = Vec::<u64>::new();
        let detailed = crate::demux_mkv::chapter_details_extended(bytes, source.origin_us)
            .ok_or_else(|| invalid("Unsupported Matroska chapter metadata"))?;
        if !detailed.is_empty() {
            chapters.clear();
            chapter_uids.resize(detailed.len(), 0);
            let count = unsafe {
                redux_mux_mkv_chapter_uids(
                    bytes.as_ptr(),
                    bytes.len(),
                    chapter_uids.as_mut_ptr(),
                    chapter_uids.len(),
                )
            };
            if unsafe { blood_last_trap_code() } != 0 || count != detailed.len() as i64 {
                return Err(invalid("Unsupported chapter UID"));
            }
            let mut rows = Vec::new();
            for (chapter, &uid) in detailed.iter().zip(&chapter_uids) {
                let mut range = [0i64; 2];
                let ok = unsafe { redux_mux_mkv_chapter_range(chapter.chapter.start_us,chapter.end_us.unwrap_or(0),u32::from(chapter.end_us.is_some()),range.as_mut_ptr(),range.len()) };
                if ok != 1 || unsafe { blood_last_trap_code() } != 0 { return Err(invalid("Invalid chapter range")); }
                let [start,end] = range;
                let (title, title_len) = text(&mut blob, &chapter.chapter.title)?;
                if unsafe { redux_mux_mkv_language_valid(chapter.language.as_ptr(),chapter.language.len()) } != 1 || unsafe { blood_last_trap_code() } != 0 {
                    return Err(invalid("Invalid chapter language"));
                }
                let (lang, lang_len) = text(&mut blob, &chapter.language)?;
                rows.extend_from_slice(&[
                    start,
                    end,
                    title,
                    title_len,
                    lang,
                    lang_len,
                    i64::from(chapter.chapter.edition),
                    i64::from(chapter.chapter.depth),
                    i64::from(chapter.chapter.default_edition),
                    (uid >> 32) as i64,
                    (uid & 0xffff_ffff) as i64,
                ]);
            }
            let cap = blob
                .len()
                .checked_add(detailed.len() * 256)
                .and_then(|n| n.checked_add(8192))
                .ok_or_else(|| invalid("Chapter metadata overflow"))?;
            chapter_header
                .try_reserve_exact(cap)
                .map_err(|_| invalid("Chapter allocation failed"))?;
            chapter_header.resize(cap, 0);
            let n = unsafe {
                redux_mux_mkv_chapters_extended(
                    rows.as_ptr(),
                    rows.len(),
                    blob.as_ptr(),
                    blob.len(),
                    chapter_header.as_mut_ptr(),
                    chapter_header.len(),
                )
            };
            let n = checked_count(n, chapter_header.len(), 1)?;
            chapter_header.truncate(n);
        }
        let cap = bytes
            .len()
            .min(16 * 1024 * 1024)
            .checked_add(12)
            .ok_or_else(|| invalid("Tag metadata overflow"))?;
        chapter_tags
            .try_reserve_exact(cap)
            .map_err(|_| invalid("Tag allocation failed"))?;
        chapter_tags.resize(cap, 0);
        let n = unsafe {
            redux_mux_mkv_supported_tags(
                bytes.as_ptr(),
                bytes.len(),
                chapter_uids.as_ptr(),
                chapter_uids.len(),
                track_uids.as_ptr(),
                track_uids.len(),
                chapter_tags.as_mut_ptr(),
                chapter_tags.len(),
            )
        };
        let n = checked_count(n, chapter_tags.len(), 0)?;
        chapter_tags.truncate(n);
    }
    let fonts = if source.index.format == "matroska" {
        crate::demux_mkv::font_attachments(bytes).ok_or_else(|| invalid("Unsupported Matroska attachment"))?
    } else if source.index.format == "dsm" {
        let parsed = crate::demux_dsm::read(bytes,true).ok_or_else(|| invalid("Invalid DSM metadata source"))?;
        if parsed.packets.packets != source.index.packets || parsed.streams.len() != source.streams.len() ||
            parsed.streams.iter().zip(&source.streams).any(|(a,b)| a.kind!=b.kind || a.codec!=b.codec ||
                a.width!=b.width || a.height!=b.height || a.sample_rate!=b.sample_rate || a.channels!=b.channels ||
                a.bits!=b.bits || a.extradata!=b.extradata) {
            return Err(invalid("DSM packet or stream mapping changed"));
        }
        let found = crate::demux_dsm::font_attachments_for_copy(bytes).ok_or_else(|| invalid("Invalid DSM font resource"))?;
        if found.len() != parsed.metadata.resources.len() || parsed.metadata.resources.iter().any(|r| !r.description.is_empty()) {
            return Err(invalid("DSM resource cannot be represented as a Matroska font"));
        }
        let mut encoded_rows=Vec::<i64>::new();
        let mut encoded_blob=Vec::<u8>::new();
        let mut copied_seen=std::collections::HashSet::new();
        let mut language_presence=vec![None;source.streams.len()];
        let mut seen_tags = vec![0u8; source.streams.len()];
        let mut title_seen = false;
        for tag in &parsed.metadata.tags {
            let class = unsafe { redux_mux_dsm_mkv_tag(tag.key.as_ptr(),tag.key.len(),u32::from(tag.stream.is_none())) };
            if class == 8 {
                let id=tag.stream.filter(|&id|id<source.streams.len()).ok_or_else(||invalid("Invalid copied language scope"))?;
                let present=match tag.value.as_str() {"0"=>false,"1"=>true,_=>return Err(invalid("Invalid copied language marker"))};
                if language_presence[id].replace(present).is_some() || (!present && !source.streams[id].language.is_empty()) {
                    return Err(invalid("Conflicting copied language marker"));
                }
            } else if class == 6 || class == 7 {
                let scope=match tag.stream {None=>-1,Some(id) if id<source.streams.len()=>id as i64,_=>return Err(invalid("Invalid copied tag scope"))};
                if !copied_seen.insert((scope,class)) { return Err(invalid("Duplicate copied Matroska tag")); }
                let encoded=tag.value.strip_prefix("mk1:").ok_or_else(||invalid("Invalid copied Matroska tag"))?.as_bytes();
                if encoded.is_empty() || encoded.len()%2!=0 || encoded.len()>131072 {return Err(invalid("Invalid copied Matroska tag length"));}
                let digit=|b:u8| -> Option<u8> { match b {b'0'..=b'9'=>Some(b-b'0'),b'a'..=b'f'=>Some(b-b'a'+10),_=>None} };
                let mut value=Vec::with_capacity(encoded.len()/2);
                for pair in encoded.chunks_exact(2) {
                    let hi=digit(pair[0]).ok_or_else(||invalid("Invalid copied Matroska tag"))?;
                    let lo=digit(pair[1]).ok_or_else(||invalid("Invalid copied Matroska tag"))?;
                    value.push((hi<<4)|lo);
                }
                if std::str::from_utf8(&value).is_err() {return Err(invalid("Invalid copied Matroska tag text"));}
                let (offset,len)=append(&mut encoded_blob,&value)?;
                encoded_rows.extend_from_slice(&[scope,i64::from(class-5),offset,len]);
            } else if class == 1 {
                if title_seen { return Err(invalid("Duplicate DSM title")); }
                title_seen = true;
                if tag.value.is_empty() { return Err(invalid("Empty DSM title cannot be represented")); }
                if !segment_title.is_empty() && segment_title != tag.value.as_bytes() { return Err(invalid("Conflicting DSM title")); }
                segment_title = tag.value.as_bytes().to_vec();
            } else {
                let id = tag.stream.ok_or_else(|| invalid("Unsupported DSM metadata"))?;
                let s = source.streams.get(id).ok_or_else(|| invalid("Unsupported DSM metadata"))?;
                if !(2..=5).contains(&class) { return Err(invalid("Unsupported DSM metadata")); }
                let bit = 1u8 << (class - 2);
                if seen_tags[id] & bit != 0 { return Err(invalid("Duplicate DSM stream tag")); }
                seen_tags[id] |= bit;
                let matches = match class { 2 => !tag.value.is_empty() && s.title == tag.value, 3 => !tag.value.is_empty() && s.language == tag.value,
                    4 => tag.value == "1" && s.default,
                    5 => tag.value == "1" && s.forced, _ => false };
                if !matches { return Err(invalid("DSM tag cannot be represented in Matroska")); }
            }
        }
        let has_language_markers=language_presence.iter().any(Option::is_some);
        if has_language_markers && language_presence.iter().zip(&source.streams).any(|(marker,stream)|marker.is_none() && stream.language.is_empty()) {
            return Err(invalid("Incomplete copied language markers"));
        }
        if !segment_title.is_empty() || !encoded_rows.is_empty() || has_language_markers {
            track_uids = (1..=source.streams.len() as u64).collect();
            track_languages = vec![0; source.streams.len() * 3];
            for (i,(row,stream)) in track_languages.chunks_exact_mut(3).zip(&source.streams).enumerate() {
                row[0] = i64::from(language_presence[i].unwrap_or(!stream.language.is_empty()));
            }
        }
        if !encoded_rows.is_empty() {
            let cap=encoded_blob.len().checked_add((encoded_rows.len()/4).checked_mul(128).ok_or_else(||invalid("Tag size overflow"))?).and_then(|n|n.checked_add(12)).ok_or_else(||invalid("Tag size overflow"))?;
            chapter_tags.resize(cap,0);
            let n=unsafe {redux_mux_mkv_dsm_tags_build(encoded_rows.as_ptr(),encoded_rows.len(),encoded_blob.as_ptr(),encoded_blob.len(),track_uids.as_ptr(),track_uids.len(),chapter_tags.as_mut_ptr(),chapter_tags.len())};
            let n=checked_count(n,chapter_tags.len(),1)?;
            chapter_tags.truncate(n);
        }
        found.into_iter().map(|f| crate::demux_mkv::FontAttachment { name:f.name.to_owned(), mime:f.mime.to_owned(), offset:f.offset, size:f.data.len() }).collect()
    } else { Vec::new() };
        for (i, font) in fonts.iter().enumerate() {
            if font.name.contains('\0') || font.mime.contains('\0') {
                return Err(invalid("Invalid attachment metadata"));
            }
            let end = font
                .offset
                .checked_add(font.size)
                .ok_or_else(|| invalid("Attachment range overflow"))?;
            bytes
                .get(font.offset..end)
                .ok_or_else(|| invalid("Attachment outside source"))?;
            attachment_payload = attachment_payload
                .checked_add(font.size)
                .filter(|v| *v <= 64 * 1024 * 1024)
                .ok_or_else(|| invalid("Attachment payload limit exceeded"))?;
            let mut prefix = vec![0u8; 4352];
            let n = unsafe {
                redux_mux_mkv_attachment_prefix(
                    font.name.as_ptr(),
                    font.name.len(),
                    font.mime.as_ptr(),
                    font.mime.len(),
                    font.size as i64,
                    (i + 1) as i64,
                    prefix.as_mut_ptr(),
                    prefix.len(),
                )
            };
            let n = checked_count(n, prefix.len(), 1)?;
            prefix.truncate(n);
            attachment_size = attachment_size
                .checked_add(n)
                .and_then(|v| v.checked_add(font.size))
                .ok_or_else(|| invalid("Attachment size overflow"))?;
            attachment_headers.push((prefix, font.offset, end));
        }
    let mut attachment_header = [0u8; 12];
    let attachment_header_len = if attachment_headers.is_empty() {
        0
    } else {
        let n = unsafe {
            redux_mux_mkv_attachments_header(
                i64::try_from(attachment_size).map_err(|_| invalid("Attachment size overflow"))?,
                attachment_header.as_mut_ptr(),
                attachment_header.len(),
            )
        };
        checked_count(n, attachment_header.len(), 12)?
    };
    let extra_metadata = chapter_header
        .len()
        .checked_add(chapter_tags.len())
        .and_then(|v| v.checked_add(attachment_header_len))
        .and_then(|v| v.checked_add(attachment_size))
        .ok_or_else(|| invalid("Metadata size overflow"))?;
    let mut used = vec![false; source.streams.len()];
    for packet in &source.index.packets {
        let i = usize::try_from(packet.stream)
            .ok()
            .filter(|i| *i < used.len())
            .ok_or_else(|| invalid("Packet stream is invalid"))?;
        used[i] = true;
    }
    // Blood schedules distant tracks by decode time while retaining each
    // stream's original decode order. Normally ordered input stays untouched.
    let mut rows = Vec::new();
    rows.try_reserve_exact(source.index.packets.len() * 2)
        .map_err(|_| invalid("Interleave allocation failed"))?;
    for p in &source.index.packets {
        let stream = &source.streams[p.stream as usize];
        let mut ms = [0i64];
        let ok = unsafe { redux_mux_mkv_interleave_time(p.pts,p.dts,source.origin_us,stream.initial_padding.into(),stream.sample_rate.into(),ms.as_mut_ptr(),ms.len()) };
        if ok != 1 || unsafe { blood_last_trap_code() } != 0 { return Err(invalid("Interleave timestamp overflow")); }
        rows.extend_from_slice(&[i64::from(p.stream), ms[0]]);
    }
    let mut order = Vec::new();
    order
        .try_reserve_exact(source.index.packets.len())
        .map_err(|_| invalid("Interleave allocation failed"))?;
    order.resize(source.index.packets.len(), 0i64);
    let status = unsafe {
        redux_mux_mkv_order(
            rows.as_ptr(),
            rows.len(),
            source.streams.len() as i32,
            order.as_mut_ptr(),
            order.len(),
        )
    };
    if unsafe { blood_last_trap_code() } != 0 || status < 0 {
        return Err(invalid("Invalid Matroska interleave timing"));
    }
    drop(rows);
    let mut previous = 0i64;
    let mut cluster_bytes = 0u64;
    let mut cues = Vec::<i64>::new();
    let mut cue_size = 0i64;
    let mut last_cue = vec![-1i64; source.streams.len()];
    let mut end_ms = 0i64;
    let mut packet_state = vec![[0i64; 4]; source.streams.len()];
    for &packet_index in &order {
        let p = &source.index.packets[packet_index as usize];
        let info = packet_info(source, bytes, p, &normalized_extras, &mut packet_state)?;
        let mut prefix = [0u8; 128];
        let (len, base) = block_header(&info, previous, &mut prefix)?;
        previous = base;
        let track = info.stream as usize;
        let decision = unsafe {
            redux_mux_mkv_track_cue(info.kind, i32::from(info.key), info.pts, last_cue[track])
        };
        if unsafe { blood_last_trap_code() } != 0 || decision < 0 {
            return Err(invalid("Invalid Matroska cue timing"));
        }
        if decision != 0 {
            last_cue[track] = info.pts;
            cues.try_reserve(4)
                .map_err(|_| invalid("Cue allocation failed"))?;
            cues.extend_from_slice(&[
                info.pts,
                i64::from(info.stream),
                i64::try_from(cluster_bytes).map_err(|_| invalid("Cue position overflow"))?,
                if decision == 2 { info.duration } else { 0 },
            ]);
            cue_size = cue_size
                .checked_add(if decision == 2 { 103 } else { 69 })
                .ok_or_else(|| invalid("Cue size overflow"))?;
        }
        cluster_bytes = cluster_bytes
            .checked_add(len as u64)
            .and_then(|v| v.checked_add(info.data.len() as u64))
            .ok_or_else(|| invalid("Matroska output position overflow"))?;
        end_ms = end_ms.max(info.presentation_end_ms);
    }
    if cues.is_empty() {
        return Err(invalid("No keyframe is available for indexing"));
    }
    let mut cue_order = Vec::new();
    cue_order
        .try_reserve_exact(cues.len() / 4)
        .map_err(|_| invalid("Cue order allocation failed"))?;
    cue_order.resize(cues.len() / 4, 0i64);
    let sorted = unsafe {
        redux_mux_mkv_sort_cues(
            cues.as_ptr(),
            cues.len(),
            cue_order.as_mut_ptr(),
            cue_order.len(),
        )
    };
    if unsafe { blood_last_trap_code() } != 0 || sorted != 0 {
        return Err(invalid("Invalid cue order"));
    }
    let duration_ms = if source.duration_us == UNKNOWN {
        end_ms as f64
    } else {
        (source.duration_us as f64 / 1000.0).max(end_ms as f64)
    };
    let cap = blob
        .len()
        .checked_add(segment_title.len())
        .and_then(|n| n.checked_add(source.streams.len() * 1024))
        .and_then(|n| n.checked_add(source.chapters.len() * 512))
        .and_then(|n| n.checked_add(8192))
        .ok_or_else(|| invalid("Matroska header overflow"))?;
    let mut header = Vec::new();
    header
        .try_reserve_exact(cap)
        .map_err(|_| invalid("Matroska header allocation failed"))?;
    header.resize(cap, 0);
    let (initial_len, segment_start) = metadata_header(
        &tracks,
        &chapters,
        &blob,
        &track_uids,
        &segment_title,
        &track_languages,
        duration_ms,
        0,
        &mut header,
    )?;
    let cues_pos = (initial_len as u64)
        .checked_sub(segment_start as u64)
        .and_then(|n| n.checked_add(extra_metadata as u64))
        .and_then(|n| n.checked_add(cluster_bytes))
        .and_then(|n| i64::try_from(n).ok())
        .ok_or_else(|| invalid("Matroska cue position overflow"))?;
    let (header_len, start) = metadata_header(
        &tracks,
        &chapters,
        &blob,
        &track_uids,
        &segment_title,
        &track_languages,
        duration_ms,
        cues_pos,
        &mut header,
    )?;
    if header_len != initial_len || start != segment_start {
        return Err(invalid("Matroska header size changed"));
    }
    sink.write_all(&header[..header_len])?;
    sink.write_all(&chapter_header)?;
    sink.write_all(&chapter_tags)?;
    sink.write_all(&attachment_header[..attachment_header_len])?;
    for (prefix, start, end) in &attachment_headers {
        sink.write_all(prefix)?;
        sink.write_all(&bytes[*start..*end])?;
    }
    previous = 0;
    let mut written = 0u64;
    packet_state.fill([0; 4]);
    for &packet_index in &order {
        let p = &source.index.packets[packet_index as usize];
        let info = packet_info(source, bytes, p, &normalized_extras, &mut packet_state)?;
        let mut prefix = [0u8; 128];
        let (len, base) = block_header(&info, previous, &mut prefix)?;
        previous = base;
        sink.write_all(&prefix[..len])?;
        sink.write_all(&info.data)?;
        written = written
            .checked_add(len as u64 + info.data.len() as u64)
            .ok_or_else(|| invalid("Matroska output overflow"))?;
    }
    if written != cluster_bytes {
        return Err(invalid("Matroska cluster size changed"));
    }
    let mut cue_buffer = [0u8; 128];
    let n = unsafe {
        redux_mux_mkv_cues_header_bytes(cue_size, cue_buffer.as_mut_ptr(), cue_buffer.len())
    };
    let n = checked_count(n, cue_buffer.len(), 12)?;
    sink.write_all(&cue_buffer[..n])?;
    let cluster_start = i64::try_from(
        (header_len - segment_start)
            .checked_add(extra_metadata)
            .ok_or_else(|| invalid("Cue position overflow"))?,
    )
    .map_err(|_| invalid("Cue position overflow"))?;
    for &i in &cue_order {
        let row = &cues[(i as usize) * 4..][..4];
        let position = cluster_start
            .checked_add(row[2])
            .ok_or_else(|| invalid("Cue position overflow"))?;
        let n = unsafe {
            if row[3] == 0 {
                redux_mux_mkv_cue(
                    row[1] as i32,
                    row[0],
                    position,
                    cue_buffer.as_mut_ptr(),
                    cue_buffer.len(),
                )
            } else {
                redux_mux_mkv_subtitle_cue(
                    row[1] as i32,
                    row[0],
                    position,
                    row[3],
                    cue_buffer.as_mut_ptr(),
                    cue_buffer.len(),
                )
            }
        };
        let n = checked_count(n, cue_buffer.len(), if row[3] == 0 { 69 } else { 103 })?;
        sink.write_all(&cue_buffer[..n])?;
    }
    Ok(())
}

struct PacketInfo<'a> {
    stream: i32,
    kind: i32,
    key: bool,
    pts: i64,
    dts: i64,
    duration: i64,
    discard_ns: i64,
    data: Cow<'a, [u8]>,
    presentation_end_ms: i64,
}
fn packet_info<'a>(
    source: &'a Direct,
    bytes: &'a [u8],
    p: &'a crate::splitter_api::Packet,
    extras: &'a [Option<Vec<u8>>],
    states: &mut [[i64; 4]],
) -> io::Result<PacketInfo<'a>> {
    let index = usize::try_from(p.stream).ok().filter(|&i| i < source.streams.len())
        .ok_or_else(|| invalid("Packet stream is invalid"))?;
    let stream = &source.streams[index];
    let data = if let Some(data) = &p.payload {
        if data.len() != p.size { return Err(invalid("Packet payload length mismatch")); }
        data.as_ref()
    } else {
        let end = p.offset.checked_add(p.size).ok_or_else(|| invalid("Packet range overflow"))?;
        bytes.get(p.offset..end).ok_or_else(|| invalid("Packet range outside source"))?
    };
    let normalized = extras.get(index).ok_or_else(|| invalid("Missing AVC transform state"))?;
    let data = if normalized.is_some() {
        let count = unsafe { redux_mux_mkv_annexb_packet(data.as_ptr(),data.len(),std::ptr::null_mut(),0) };
        let len = usize::try_from(count).ok().and_then(|n|n.checked_sub(1)).filter(|&n|n<=64*1024*1024).ok_or_else(|| invalid("Invalid Annex B AVC packet"))?;
        let mut output = vec![0u8;len];
        let written = unsafe { redux_mux_mkv_annexb_packet(data.as_ptr(),data.len(),output.as_mut_ptr(),output.len()) };
        if written != count || unsafe { blood_last_trap_code() } != 0 { return Err(invalid("Invalid Annex B AVC packet")); }
        Cow::Owned(output)
    } else { Cow::Borrowed(data) };
    let extra = normalized.as_deref().unwrap_or(&stream.extradata);
    let packet = [i64::from(p.stream),p.pts,p.dts,p.duration,i64::from(p.key),
        i64::from(p.restart_audio),i64::from(p.skip),i64::from(p.discard),source.origin_us];
    let desc = [i64::from(stream.kind),i64::from(stream.channels),i64::from(stream.bits),
        i64::from(stream.sample_rate),i64::from(stream.initial_padding)];
    let state = states.get_mut(index).ok_or_else(|| invalid("Packet state is invalid"))?;
    let mut result = [0i64; 5];
    let ok = unsafe { redux_mux_mkv_packet_policy(packet.as_ptr(),packet.len(),desc.as_ptr(),desc.len(),
        stream.codec.as_ptr(),stream.codec.len(),extra.as_ptr(),extra.len(),
        data.as_ptr(),data.len(),state.as_mut_ptr(),state.len(),result.as_mut_ptr(),result.len()) };
    if ok != 1 || unsafe { blood_last_trap_code() } != 0 { return Err(invalid("Blood rejected Matroska packet")); }
    Ok(PacketInfo { stream:p.stream,kind:stream.kind,key:p.key,pts:result[0],dts:result[1],
        duration:result[2],discard_ns:result[3],data,presentation_end_ms:result[4] })
}
fn checked_count(n: i64, cap: usize, min: usize) -> io::Result<usize> {
    if unsafe { blood_last_trap_code() } != 0 {
        return Err(invalid("Blood Matroska writer trapped"));
    }
    usize::try_from(n)
        .ok()
        .filter(|v| *v >= min && *v <= cap)
        .ok_or_else(|| invalid("Blood Matroska writer rejected input"))
}
fn block_header(
    info: &PacketInfo<'_>,
    previous: i64,
    out: &mut [u8; 128],
) -> io::Result<(usize, i64)> {
    let mut state = [0i64];
    let n = unsafe {
        redux_mux_mkv_block(
            info.stream,
            info.kind,
            info.key as i32,
            info.pts,
            info.dts,
            previous,
            info.data.len() as i64,
            info.duration,
            info.discard_ns,
            out.as_mut_ptr(),
            out.len(),
            state.as_mut_ptr(),
            state.len(),
        )
    };
    Ok((checked_count(n, out.len(), 42)?, state[0]))
}
fn metadata_header(
    tracks: &[i64],
    chapters: &[i64],
    blob: &[u8],
    uids: &[u64],
    title: &[u8],
    langs: &[i64],
    duration: f64,
    position: i64,
    out: &mut [u8],
) -> io::Result<(usize, usize)> {
    let mut state = [0i64];
    let bits = positive_bits(duration)?;
    let n = unsafe {
        if uids.is_empty() {
            redux_mux_mkv_header(
                tracks.as_ptr(),
                tracks.len(),
                chapters.as_ptr(),
                chapters.len(),
                blob.as_ptr(),
                blob.len(),
                bits,
                position,
                out.as_mut_ptr(),
                out.len(),
                state.as_mut_ptr(),
                state.len(),
            )
        } else {
            redux_mux_mkv_header_languages(
                tracks.as_ptr(),
                tracks.len(),
                chapters.as_ptr(),
                chapters.len(),
                blob.as_ptr(),
                blob.len(),
                uids.as_ptr(),
                uids.len(),
                title.as_ptr(),
                title.len(),
                langs.as_ptr(),
                langs.len(),
                bits,
                position,
                out.as_mut_ptr(),
                out.len(),
                state.as_mut_ptr(),
                state.len(),
            )
        }
    };
    let n = checked_count(n, out.len(), 1)?;
    let start = usize::try_from(state[0])
        .ok()
        .filter(|v| *v <= n)
        .ok_or_else(|| invalid("Invalid segment offset"))?;
    Ok((n, start))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::splitter_api::{Direct, Index, Stream};
    fn pcm() -> Direct {
        let mut i = Index::new("synthetic");
        i.push(0, 0, 4, 0, 0, 1000, true).unwrap();
        i.owned(0, vec![5, 6, 7, 8], 1000, 1000, 1000, true)
            .unwrap();
        let mut d = Direct::new(
            i,
            vec![Stream {
                kind: 2,
                codec: "pcm_s16le".into(),
                sample_rate: 48000,
                channels: 2,
                bits: 16,
                block_align: 4,
                default: true,
                ..Stream::default()
            }],
        );
        d.duration_us = 2000;
        d.chapters.push((1000, "مثال".into()));
        d
    }
    #[test]
    fn indexed_pcm_owned_and_borrowed_payloads_and_unicode() {
        let _scope = crate::BloodThread::enter().unwrap();
        let mut out = Vec::new();
        remux(&mut out, &pcm(), &[1, 2, 3, 4]).unwrap();
        assert!(out.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]));
        assert!(out.windows(4).any(|b| b == [0x1c, 0x53, 0xbb, 0x6b]));
        assert!(out.windows("مثال".len()).any(|b| b == "مثال".as_bytes()));
        assert!(out.windows(4).any(|b| b == [1, 2, 3, 4]));
        assert!(out.windows(4).any(|b| b == [5, 6, 7, 8]));
    }
    #[test]
    fn validates_inputs_and_propagates_sink_failure() {
        let _scope = crate::BloodThread::enter().unwrap();
        let mut output = Vec::new();
        let mut d = pcm();
        d.index.packets[0].offset = 100;
        assert!(remux(&mut output, &d, &[1, 2, 3, 4]).is_err());
        assert!(output.is_empty());
        d = pcm();
        d.streams[0].codec = "opus".into();
        assert!(remux(&mut output, &d, &[1, 2, 3, 4]).is_err());
        d = pcm();
        d.index.packets[0].discard = 1;
        assert!(remux(&mut output, &d, &[1, 2, 3, 4]).is_err());
        d = pcm();
        d.index.packets[1].dts = -1000;
        assert!(remux(&mut output, &d, &[1, 2, 3, 4]).is_err());
        assert!(output.is_empty());
        assert!(!valid_avcc(&[1, 100, 0, 10, 255, 225, 0]));
        assert!(!valid_aac(&[0x11, 0x88], 44100, 1));
        struct Broken;
        impl Write for Broken {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::Error::other("sink failed"))
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        assert_eq!(
            remux(Broken, &pcm(), &[1, 2, 3, 4])
                .unwrap_err()
                .to_string(),
            "sink failed"
        );
    }
    #[test]
    fn cue_anchor_ignores_video_tracks_with_no_packets() {
        let _scope = crate::BloodThread::enter().unwrap();
        let mut d = pcm();
        d.streams.insert(
            0,
            Stream {
                kind: 1,
                codec: "ffv1".into(),
                extradata: vec![1],
                width: 64,
                height: 48,
                ..Stream::default()
            },
        );
        for packet in &mut d.index.packets {
            packet.stream = 1;
        }
        let mut out = Vec::new();
        remux(&mut out, &d, &[1, 2, 3, 4]).unwrap();
        assert!(out.windows(4).any(|b| b == [0x1c, 0x53, 0xbb, 0x6b]));
    }
    #[test]
    fn partial_writes_and_aac_discard_are_handled() {
        let _scope = crate::BloodThread::enter().unwrap();
        struct Tiny(Vec<u8>);
        impl Write for Tiny {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                let n = bytes.len().min(3);
                self.0.extend_from_slice(&bytes[..n]);
                Ok(n)
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let mut expected = Vec::new();
        remux(&mut expected, &pcm(), &[1, 2, 3, 4]).unwrap();
        let mut small = Tiny(Vec::new());
        remux(&mut small, &pcm(), &[1, 2, 3, 4]).unwrap();
        assert_eq!(small.0, expected);
        let mut index = Index::new("aac");
        index
            .owned(0, vec![0x21, 0x10], 0, 0, 21_000, true)
            .unwrap();
        index.packets[0].discard = 512;
        let mut direct = Direct::new(
            index,
            vec![Stream {
                kind: 2,
                codec: "aac".into(),
                extradata: vec![0x11, 0x88],
                sample_rate: 48000,
                channels: 1,
                ..Stream::default()
            }],
        );
        let mut out = Vec::new();
        remux(&mut out, &direct, &[]).unwrap();
        assert!(out.windows(2).any(|b| b == [0x75, 0xa2]));
        direct.index.packets[0].discard = 1025;
        assert!(remux(Vec::new(), &direct, &[]).is_err());
    }
    #[test]
    fn distant_subtitles_are_interleaved_and_each_track_retained() {
        let _scope = crate::BloodThread::enter().unwrap();
        let mut d = pcm();
        d.streams.extend([
            Stream {
                kind: 3,
                codec: "subrip".into(),
                language: "eng".into(),
                default: true,
                ..Stream::default()
            },
            Stream {
                kind: 3,
                codec: "subrip".into(),
                language: "fra".into(),
                forced: true,
                ..Stream::default()
            },
        ]);
        d.index
            .owned(1, b"one".to_vec(), 60_000_000, 60_000_000, 1_000_000, true)
            .unwrap();
        d.index
            .owned(2, b"deux".to_vec(), 61_000_000, 61_000_000, 1_000_000, true)
            .unwrap();
        d.index.packets.rotate_right(2);
        d.duration_us = 100_000;
        let mut output = Vec::new();
        remux(&mut output, &d, &[1, 2, 3, 4]).unwrap();
        let parsed = crate::demux_mkv::direct(&output).unwrap();
        assert_eq!(parsed.streams.len(), 3);
        assert_eq!(parsed.index.packets.len(), 4);
        assert_eq!(parsed.streams[1].language, "eng");
        assert_eq!(parsed.streams[2].language, "fra");
        assert!(parsed.streams[1].default && parsed.streams[2].forced);
        for (i, data) in [(1, &b"one"[..]), (2, &b"deux"[..])] {
            let p = parsed.index.packets.iter().find(|p| p.stream == i).unwrap();
            assert_eq!(&output[p.offset..p.offset + p.size], data);
        }
        assert!(parsed.duration_us >= 62_000_000);
    }
    #[test]
    fn independently_encoded_audio_restart_fails_before_output() {
        let _scope = crate::BloodThread::enter().unwrap();
        let mut d = pcm();
        d.index.packets[1].restart_audio = true;
        let mut output = Vec::new();
        assert!(remux(&mut output, &d, &[1, 2, 3, 4]).is_err());
        assert!(output.is_empty());
    }
    #[test]
    fn subtitle_cues_point_to_overlapping_blocks_and_are_time_sorted() {
        let _scope = crate::BloodThread::enter().unwrap();
        let mut d = pcm();
        d.streams.extend([
            Stream {
                kind: 3,
                codec: "subrip".into(),
                ..Stream::default()
            },
            Stream {
                kind: 3,
                codec: "subrip".into(),
                ..Stream::default()
            },
        ]);
        d.index
            .owned(1, b"first".to_vec(), 1_000_000, 1_000_000, 5_000_000, true)
            .unwrap();
        d.index
            .owned(2, b"second".to_vec(), 2_000_000, 2_000_000, 5_000_000, true)
            .unwrap();
        d.index
            .owned(1, b"third".to_vec(), 3_000_000, 3_000_000, 5_000_000, true)
            .unwrap();
        d.index.packets.rotate_right(3);
        let mut output = Vec::new();
        remux(&mut output, &d, &[1, 2, 3, 4]).unwrap();
        let roundtrip =
            crate::demux_mkv::direct(&output).expect("read overlapping subtitle blocks");
        let subs = roundtrip
            .index
            .packets
            .iter()
            .filter(|p| p.stream == 1)
            .map(|p| (p.pts, p.duration, &output[p.offset..p.offset + p.size]))
            .collect::<Vec<_>>();
        assert_eq!(
            subs,
            [
                (1_000_000, 5_000_000, &b"first"[..]),
                (3_000_000, 5_000_000, &b"third"[..])
            ]
        );
        // These writers always use an eight-byte EBML length for every element.
        fn elements(data: &[u8], mut p: usize, end: usize) -> Vec<(u64, usize, usize)> {
            let mut out = Vec::new();
            while p < end {
                let ilen = data[p].leading_zeros() as usize + 1;
                let mut id = 0u64;
                for &v in &data[p..p + ilen] {
                    id = (id << 8) | u64::from(v);
                }
                let at = p + ilen;
                assert_eq!(data[at], 1);
                let mut len = 0usize;
                for &v in &data[at + 1..at + 8] {
                    len = (len << 8) | v as usize;
                }
                let start = at + 8;
                let stop = start + len;
                assert!(stop <= end);
                out.push((id, start, stop));
                p = stop;
            }
            out
        }
        fn number(data: &[u8]) -> u64 {
            data.iter().fold(0, |v, b| (v << 8) | u64::from(*b))
        }
        let ebml_end = elements(&output, 0, {
            let mut n = 0usize;
            for &v in &output[5..12] {
                n = (n << 8) | v as usize;
            }
            12 + n
        })[0]
            .2;
        assert_eq!(&output[ebml_end..ebml_end + 4], &[0x18, 0x53, 0x80, 0x67]);
        let segment = ebml_end + 12;
        let top = elements(&output, segment, output.len());
        let (_, a, b) = *top.iter().find(|e| e.0 == 0x1c53bb6b).unwrap();
        let mut last = 0;
        let mut subtitles = Vec::new();
        for (_, a, b) in elements(&output, a, b) {
            let point = elements(&output, a, b);
            let time = number(&output[point[0].1..point[0].2]);
            assert!(time >= last);
            last = time;
            let positions = elements(&output, point[1].1, point[1].2);
            let get = |id| {
                let e = positions.iter().find(|e| e.0 == id).unwrap();
                number(&output[e.1..e.2])
            };
            let track = get(0xf7);
            if track > 1 {
                let cluster = segment + get(0xf1) as usize;
                let relative = get(0xf0) as usize;
                assert_eq!(&output[cluster..cluster + 4], &[0x1f, 0x43, 0xb6, 0x75]);
                assert_eq!(output[cluster + 12 + relative], 0xa0);
                let duration = get(0xb2);
                assert_eq!(duration, 5000);
                assert!(time <= 4000 && time + duration > 4000);
                subtitles.push((track, time));
            }
        }
        assert_eq!(subtitles, vec![(2, 1000), (3, 2000), (2, 3000)]);
    }
    #[test]
    fn nested_chapters_and_font_attachments_round_trip() {
        let _scope = crate::BloodThread::enter().unwrap();
        let mut d = pcm();
        d.chapters.clear();
        let mut src = Vec::new();
        remux(&mut src, &d, &[1, 2, 3, 4]).unwrap();
        let seg = src
            .windows(4)
            .position(|v| v == [0x18, 0x53, 0x80, 0x67])
            .unwrap()
            + 12;
        let blob = b"ParentengChildfra";
        let rows = [
            500_000_000i64,
            2_000_000_000,
            0,
            6,
            6,
            3,
            0,
            0,
            1,
            0xdead_beef,
            1,
            700_000_000,
            1_000_000_000,
            9,
            5,
            14,
            3,
            0,
            1,
            1,
            0,
            2,
            1_500_000_000,
            2_000_000_000,
            0,
            6,
            6,
            3,
            1,
            0,
            0,
            0,
            3,
        ];
        let mut chapter = vec![0u8; 4096];
        let n = unsafe {
            redux_mux_mkv_chapters_extended(
                rows.as_ptr(),
                rows.len(),
                blob.as_ptr(),
                blob.len(),
                chapter.as_mut_ptr(),
                chapter.len(),
            )
        };
        chapter.truncate(checked_count(n, chapter.len(), 1).unwrap());
        let name = b"synthetic.ttf";
        let mime = b"font/ttf";
        let font = [0u8, 1, 0, 0, 42, 43, 44, 45];
        let mut prefix = [0u8; 256];
        let n = unsafe {
            redux_mux_mkv_attachment_prefix(
                name.as_ptr(),
                name.len(),
                mime.as_ptr(),
                mime.len(),
                font.len() as i64,
                1,
                prefix.as_mut_ptr(),
                prefix.len(),
            )
        };
        let n = checked_count(n, prefix.len(), 1).unwrap();
        let mut head = [0u8; 12];
        assert_eq!(
            unsafe {
                redux_mux_mkv_attachments_header(
                    (n + font.len()) as i64,
                    head.as_mut_ptr(),
                    head.len(),
                )
            },
            12
        );
        let mut metadata = chapter;
        metadata.extend_from_slice(&head);
        metadata.extend_from_slice(&prefix[..n]);
        metadata.extend_from_slice(&font);
        src.splice(seg..seg, metadata);
        let (direct, original_fonts) = crate::demux_mkv::direct_with_fonts(&src).unwrap();
        let before = crate::demux_mkv::chapter_details_extended(&src, direct.origin_us).unwrap();
        assert_eq!(before.len(), 3);
        assert_eq!(before[0].language, "eng");
        assert_eq!(before[1].language, "fra");
        assert_eq!(before[1].chapter.depth, 1);
        assert_eq!(before[2].chapter.edition, 1);
        assert!(!before[2].chapter.default_edition);
        let mut out = Vec::new();
        remux(&mut out, &direct, &src).unwrap();
        let (parsed, fonts) = crate::demux_mkv::direct_with_fonts(&out).unwrap();
        let after = crate::demux_mkv::chapter_details_extended(&out, parsed.origin_us).unwrap();
        assert_eq!(before, after);
        assert_eq!(fonts.len(), 1);
        assert_eq!(fonts[0].name, original_fonts[0].name);
        assert_eq!(fonts[0].mime, original_fonts[0].mime);
        assert_eq!(
            &out[fonts[0].offset..fonts[0].offset + fonts[0].size],
            &font
        );
        let mut invalid = direct;
        invalid.origin_us = 3_000_000;
        let mut rejected = Vec::new();
        assert!(remux(&mut rejected, &invalid, &src).is_err());
        assert!(rejected.is_empty());
    }
    #[test]
    fn remux_keeps_supported_tags_and_rejects_changed_track_mapping() {
        let _scope = crate::BloodThread::enter().unwrap();
        fn el(id: &[u8], body: &[u8]) -> Vec<u8> {
            assert!(body.len() < 16383);
            let mut v = id.to_vec();
            if body.len() < 127 {
                v.push(0x80 | body.len() as u8);
            } else {
                v.push(0x40 | (body.len() >> 8) as u8);
                v.push(body.len() as u8);
            }
            v.extend_from_slice(body);
            v
        }
        fn tag(target: Option<(&[u8], u8)>, value: &[u8]) -> Vec<u8> {
            let mut data = Vec::new();
            if let Some((id, uid)) = target {
                data.extend(el(&[0x63, 0xc0], &el(id, &[uid])));
            }
            let mut simple = el(&[0x45, 0xa3], b"COMMENT");
            simple.extend(el(&[0x44, 0x87], value));
            data.extend(el(&[0x67, 0xc8], &simple));
            el(&[0x73, 0x73], &data)
        }
        let mut d = pcm();
        d.chapters.clear();
        let mut source = Vec::new();
        remux(&mut source, &d, &[1, 2, 3, 4]).unwrap();
        let seg = source
            .windows(4)
            .position(|v| v == [0x18, 0x53, 0x80, 0x67])
            .unwrap()
            + 12;
        let mut tags = tag(None, b"global-marker");
        tags.extend(tag(Some((&[0x63, 0xc5], 1)), b"track-marker"));
        tags.extend(tag(Some((&[0x63, 0xc5], 99)), b"orphan-marker"));
        tags.extend(tag(Some((&[0x63, 0xc6], 1)), b"attachment-marker"));
        source.splice(seg..seg, el(&[0x12, 0x54, 0xc3, 0x67], &tags));
        let direct = crate::demux_mkv::direct(&source).unwrap();
        let mut output = Vec::new();
        remux(&mut output, &direct, &source).unwrap();
        assert!(output.windows(13).any(|v| v == b"global-marker"));
        assert!(output.windows(12).any(|v| v == b"track-marker"));
        assert!(!output.windows(13).any(|v| v == b"orphan-marker"));
        assert!(!output.windows(17).any(|v| v == b"attachment-marker"));
        let mut changed = direct;
        changed.streams[0].title = "changed".into();
        let mut rejected = Vec::new();
        assert!(remux(&mut rejected, &changed, &source).is_err());
        assert!(rejected.is_empty());
    }
    #[test]
    fn sparse_large_sequence_streams_without_large_writes() {
        let _scope = crate::BloodThread::enter().unwrap();
        let mut index = Index::new("sparse");
        for n in 0..270_000i64 {
            index
                .push(0, 0, 4096, n * 20_000, n * 20_000, 20_000, true)
                .unwrap();
        }
        let direct = Direct::new(
            index,
            vec![Stream {
                kind: 2,
                codec: "pcm_s16le".into(),
                sample_rate: 48000,
                channels: 2,
                bits: 16,
                block_align: 4,
                ..Stream::default()
            }],
        );
        #[derive(Default)]
        struct Counter {
            bytes: u64,
            max: usize,
        }
        impl Write for Counter {
            fn write(&mut self, b: &[u8]) -> io::Result<usize> {
                self.bytes += b.len() as u64;
                self.max = self.max.max(b.len());
                Ok(b.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let mut sink = Counter::default();
        remux(&mut sink, &direct, &[0u8; 4096]).unwrap();
        println!(
            "sparse logical output: {} bytes, largest write: {} bytes",
            sink.bytes, sink.max
        );
        assert!(sink.bytes > 1_000_000_000);
        assert!(sink.max <= 4096);
    }
}
#[cfg(test)]
#[path = "mux_mkv_cues_tests.rs"]
mod cue_tests;
#[cfg(test)]
#[path = "mux_mkv_policy_tests.rs"]
mod policy_tests;

