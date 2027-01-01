//! Lifetime boundary for the Blood readers. No file handle or path passes to
//! the codec library when the reader supplies a complete stream description.
use super::{Cancel, Chapter, Decoder};
use crate::{splitter_api::{Direct, Index, Stream}, splitters::Storage};
use std::ffi::CString;

unsafe extern "C" {
    fn redux_direct_kind(prefix:*const u8, len:usize)->i32;
    fn redux_direct_sample_time(samples:u64, rate:u32)->i64;
    fn redux_decode_open_indexed(input:u64, cancel:u64, hardware:i32)->u64;
    fn redux_decode_open_mp4_indexed(input:u64, cancel:u64, hardware:i32)->u64;
    fn redux_decode_cancelled(cancel:u64)->i32;
}

impl Cancel {
    pub fn cancelled(&self)->bool { unsafe { redux_decode_cancelled(self.0.raw) != 0 } }
}

fn audio(index:Index, stream:Stream, frames:u64, delay:u32) -> Option<Direct> {
    let rate=stream.sample_rate;
    let mut result=Direct::new(index,vec![stream]);
    result.duration_us=unsafe { redux_direct_sample_time(frames,rate) };
    result.origin_us=unsafe { redux_direct_sample_time(delay.into(),rate) };
    (result.duration_us>0 && result.origin_us>=0).then_some(result)
}

fn describe(kind:i32, data:&[u8])->Option<Direct> {
    // A complete leading ID3 tag may be longer than the sniff buffer.
    let kind = if kind == 8 && data.starts_with(b"ID3") {
        unsafe { redux_direct_kind(data.as_ptr(), data.len()) }
    } else { kind };
    match kind {
        1 => crate::demux_mp4::direct_timed(data).or_else(||crate::demux_fmp4::direct(data)),
        2 => crate::demux_mkv::direct(data),
        3 => crate::demux_ts::direct_with_programs(data).map(|(direct,_)|direct)
            .or_else(||crate::demux_ts::direct(data)),
        4 => crate::demux_avi::direct(data),
        5 => crate::demux_ogg::direct(data),
        6 => crate::demux_flv::direct(data),
        7 => {
            let Some(index)=crate::demux_pcm::parse(data) else {
                return crate::demux_adpcm::direct(data).or_else(||crate::demux_adpcm_ima4::direct(data));
            };
            let fmt=crate::demux_pcm::format(data)?;
            audio(index,Stream {kind:2,codec:fmt.codec.into(),sample_rate:fmt.sample_rate,
                channels:fmt.channels,bits:fmt.bits,channel_mask:fmt.channel_mask,
                ..Stream::default()},fmt.frames,0)
        }
        8 => {
            let index=crate::demux_mpa::parse(data)?;
            let fmt=crate::demux_mpa::format_from_index(data,&index)?;
            audio(index,Stream {kind:2,codec:fmt.codec.into(),sample_rate:fmt.sample_rate,
                channels:fmt.channels,extradata:fmt.extradata,initial_padding:fmt.initial_padding,
                ..Stream::default()},fmt.frames,fmt.initial_padding)
        }
        9 => {
            let index=crate::demux_lossless::parse(data)?;
            let fmt=crate::demux_lossless::format_from_index(data)?;
            audio(index,Stream {kind:2,codec:fmt.codec.into(),sample_rate:fmt.sample_rate,
                channels:fmt.channels,bits:fmt.bits,channel_mask:fmt.channel_mask,
                extradata:fmt.extradata,..Stream::default()},fmt.frames,0)
        }
        10 => crate::demux_ps::direct(data),
        11 => crate::demux_rawvideo::direct(data),
        12 => crate::demux_surround::direct(data),
        13 => crate::demux_rm::direct(data),
        14 => crate::demux_legacy::direct(data),
        15 if data.starts_with(b"TTA1") => crate::demux_ape::direct(data),
        15 if data.starts_with(b"MAC ") => crate::demux_ape::direct_verified(data),
        16 => crate::demux_dsd::direct(data),
        17 => crate::demux_asf::direct(data),
        19 => crate::demux_dvr::direct(data),
        18 => {
            let parsed=crate::demux_dsm::read(data,true)?;
            let streams=parsed.streams.into_iter().zip(parsed.details).map(|(s,d)|Stream { kind:s.kind,codec:s.codec,
                width:s.width,height:s.height,sample_rate:s.sample_rate,channels:s.channels,
                bits:s.bits,extradata:s.extradata,time_base:(1,1_000_000),id:d.id as i32,
                bit_rate:d.bit_rate,block_align:d.block_align,frame_rate:d.frame_rate,aspect:d.aspect,..Stream::default() }).collect();
            let mut d=Direct::new(parsed.packets,streams);
            for tag in parsed.metadata.tags {
                if let Some(n)=tag.stream {
                    let stream=d.streams.get_mut(n)?;
                    match tag.key.as_str() {
                        "NAME" | "TITL" => stream.title=tag.value,
                        "LANG" => stream.language=tag.value,
                        "DFLT" if tag.value=="1" => stream.default=true,
                        "DFLT" if tag.value=="0" => stream.default=false,
                        "FRCD" if tag.value=="1" => stream.forced=true,
                        "FRCD" if tag.value=="0" => stream.forced=false,
                        _ => {}
                    }
                }
            }
            d.chapters=parsed.metadata.chapters.into_iter().map(|c|(c.time,c.title)).collect();
            Some(d)
        }
        _=>None,
    }
}

// Each pointer is either an allocation in the strings vector or the original
// codec extra, both kept alive until open_indexed copies the AVCodecParameters.
fn stream_rows(streams:&[Stream],strings:&mut Vec<CString>)->Option<Vec<[i64;25]>> {
    let mut string=|s:&str|->Option<i64>{
        if s.is_empty(){return Some(0)}
        if s.len()>65536 {return None}
        let value=CString::new(s).ok()?;
        let address=value.as_ptr() as i64;
        strings.push(value);
        Some(address)
    };
    streams.iter().map(|s|Some([
        s.kind.into(),string(&s.codec)?,s.extradata.as_ptr() as i64,s.extradata.len() as i64,
        s.width.into(),s.height.into(),s.frame_rate.0.into(),s.frame_rate.1.into(),
        s.aspect.0.into(),s.aspect.1.into(),s.sample_rate.into(),s.channels.into(),
        s.channel_mask as i64,s.bits.into(),s.block_align.into(),s.initial_padding.into(),
        i64::try_from(s.bit_rate).ok()?,s.codec_tag.into(),s.time_base.0.into(),s.time_base.1.into(),
        string(&s.language)?,string(&s.title)?,s.default.into(),s.forced.into(),s.id.into()
    ])).collect()
}

impl Decoder {
    pub(crate) fn remux_input(path:&str, preserve_mkv:bool)->Option<(Direct,crate::splitters::Backing)> {
        if std::path::Path::new(path).extension().is_some_and(|e|e.eq_ignore_ascii_case("cue")) {
            let image=crate::cd_image::image(path)?;
            return Some((image.direct,image.backing.into()));
        }
        let (kind,data)=Storage::read_local(path,||false,|head,_|unsafe{
            redux_direct_kind(head.as_ptr(),head.len())
        })?;
        let source = if preserve_mkv && kind == 2 {
            // Both container writers validate and retain supported fonts.
            // Validate against the same mapped bytes that they will write.
            let (description, fonts) = crate::demux_mkv::direct_with_fonts(&data)?;
            crate::embedded_fonts::validate_for_copy(&data, &fonts).ok()?;
            description
        } else if preserve_mkv && kind == 18 {
            crate::demux_dsm::font_attachments_for_copy(&data)?;
            describe(kind,&data)?
        } else {
            describe(kind,&data)?
        };
        Some((source,data))
    }

    #[cfg(test)]
    pub(super) fn direct(path:&str, cancel:&Cancel, hardware:bool)->Option<Result<Self,String>> {
        Self::direct_attempt(path,cancel,hardware,&mut true)
    }

    fn direct_attempt(path:&str,cancel:&Cancel,hardware:bool,fallback:&mut bool)->Option<Result<Self,String>> {
        if std::path::Path::new(path).extension().is_some_and(|x|x.eq_ignore_ascii_case("cue")) {
            if let Some((reader,chapters))=crate::cd_image::reader(path) {
                return Some(Self::open_reader(reader,cancel,false).map(|mut decoder|{
                    decoder.metadata.chapters=chapters;
                    decoder
                }));
            }
            let image=crate::cd_image::image(path)?;
            return Self::open_description(image.direct,image.backing.into(),0,cancel,hardware);
        }
        let (kind,data)=Storage::read_local(path, || cancel.cancelled(), |head,_| {
            unsafe { redux_direct_kind(head.as_ptr(),head.len()) }
        })?;
        if matches!(kind, 2 | 18) {
            let (source, attachments) = if kind == 2 {
                crate::demux_mkv::direct_with_fonts(&data)?
            } else {
                let fonts = crate::demux_dsm::font_attachments(&data)?.into_iter()
                    .map(|font| crate::demux_mkv::FontAttachment {
                        name: font.name.to_owned(), mime: font.mime.to_owned(),
                        offset: font.offset, size: font.data.len(),
                    }).collect();
                (describe(kind, &data)?, fonts)
            };
            let fonts = if attachments.is_empty() {
                None
            } else {
                // Reject the whole attachment batch if any file is unsuitable.
                // Playback can still use the standard stream reader.
                Some(crate::embedded_fonts::FontBatch::read(&data, &attachments).ok()?)
            };
            return Self::open_description(source, data, 0, cancel, hardware).map(|r| r.map(|mut decoder| {
                decoder.fonts = fonts;
                decoder
            }));
        }
        if kind==4 {
            // A WAV-style PCM tag may describe an encoded IEC carrier. Once
            // recognized, it is never safe to send those bytes to a PCM sink.
            use crate::demux_avi::CarrierStatus;
            let Some(source)=crate::demux_avi::direct(&data) else {
                if matches!(crate::demux_avi::carrier_status(&data),CarrierStatus::Invalid|CarrierStatus::Valid) {
                    *fallback=false;
                    return Some(Err("Invalid or unsupported AVI compressed audio carrier".into()));
                }
                return None;
            };
            if source.streams.iter().any(|s|matches!(s.codec.as_str(),"ac3"|"dts"|"dca")) {
                *fallback=false;
            }
            return Self::open_description(source,data,0,cancel,hardware)
        }
        if kind == 3 && let Some((source,catalog))=crate::demux_ts::direct_with_programs(&data) {
            let program=if catalog.programs.len()==1 {catalog.programs[0].0} else {0};
            return Self::open_description(source,data,program,cancel,hardware).map(|r|r.map(|mut decoder|{
                decoder.indexed_programs=Some(catalog);
                decoder
            }));
        }
        let (source,program)=if kind==3 {crate::demux_ts::direct_program(&data)?} else {(describe(kind,&data)?,0)};
        Self::open_description(source,data,program,cancel,hardware)
    }

    /// An authored cell is a logical program stream. It can start in the
    /// middle of one VOB and finish in a different file. Never include the
    /// surrounding cells, even when they share the same VOB.
    pub fn open_disc_ranges(ranges: &[(String,u64,u64)], cancel: &Cancel, hardware: bool) -> Result<Self,String> {
        let indexed = || {
            if ranges.len() > 1024 { return None; }
            let lengths: Vec<_> = ranges.iter().map(|r| r.2).collect();
            crate::demux_ps::segmented_size(&lengths)?;
            let mut parts = Vec::with_capacity(ranges.len());
            for (path, start, size) in ranges {
                if cancel.cancelled() { return None; }
                parts.push(Storage::map_range(path, *start, *size)?);
            }
            let (source, backing) = if parts.len() == 1 {
                let backing = parts.pop()?;
                (crate::demux_ps::direct(&backing)?, backing)
            } else {
                let views: Vec<&[u8]> = parts.iter().map(|part| &**part).collect();
                let source = crate::demux_ps::direct_segments(&views)?;
                drop(parts);
                (source, Vec::new().into())
            };
            Self::open_description(source, backing, 0, cancel, hardware)
        };
        match indexed() {
            Some(Ok(decoder)) => Ok(decoder),
            _ if cancel.cancelled() => Err("Opening cancelled".into()),
            // Large cells and unsupported streams retain the bounded AVIO path.
            _ => Self::open_ranges_options(ranges, cancel, hardware),
        }
    }

    fn open_description(source:Direct,data:crate::splitters::Backing,program:u16,cancel:&Cancel,hardware:bool)->Option<Result<Self,String>> {
        if cancel.cancelled() {return Some(Err("Opening cancelled".into()))}
        let is_mp4=source.index.format=="mp4";
        let mut strings=Vec::with_capacity(source.streams.len()*3);
        let rows=stream_rows(&source.streams,&mut strings)?;
        let mut rotations=Vec::new();
        if source.index.format=="mp4" {
            for (i,stream) in source.streams.iter().enumerate() {
                if stream.kind==1 && let Some(angle)=crate::demux_mp4::rotation(&data,i as i32) {
                    rotations.push((i as i32,angle as u32));
                }
            }
        }
        let storage=Storage::from_index(source.index,data)?;
        let (packets,count)=storage.table();
        let params=[rows.as_ptr() as i64,rows.len() as i64,packets as i64,count as i64,source.origin_us,source.duration_us,program.into()];
        let handle=unsafe { if is_mp4 { redux_decode_open_mp4_indexed(params.as_ptr() as u64,cancel.0.raw,hardware.into()) } else { redux_decode_open_indexed(params.as_ptr() as u64,cancel.0.raw,hardware.into()) } };
        Some(Self::from_handle(handle,cancel.clone()).map(|mut decoder|{
            decoder.index=Some(storage);
            decoder.rotations=rotations;
            let length=decoder.metadata.duration_ms.unwrap_or(i64::MAX);
            for (us,title) in source.chapters {
                let start_ms=us/1000;
                if start_ms<0 || start_ms>=length {continue}
                if let Some(prev)=decoder.metadata.chapters.last_mut() {
                    if start_ms<=prev.start_ms {continue}
                    prev.end_ms=start_ms;
                }
                decoder.metadata.chapters.push(Chapter{ start_ms,end_ms:length,title:Some(title) });
            }
            decoder
        }))
    }

    pub fn open_media(path:&str,cancel:&Cancel,hardware:bool)->Result<Self,String>{
        if cancel.cancelled() {return Err("Opening cancelled".into())}
        if crate::devices::is_broadcast(path) {
            return Err("Broadcast channels require an explicit tuning request".into());
        }
        if let Some(http)=crate::reader_http::net::eligible(path) {
            let token=cancel.reader_flag();
            let mut reader=crate::reader_http::RangeReader::new(http.with_cancel(token.clone()),token).map_err(|e|e.to_string())?;
            match reader.prime() {
                Ok(_)=>return Self::open_reader(reader,cancel,hardware),
                Err(e) if !cancel.cancelled() && !reader.is_poisoned() && reader.length().is_none()
                    && matches!(e.kind(),std::io::ErrorKind::InvalidData|std::io::ErrorKind::Unsupported)=>{},
                Err(e)=>return Err(e.to_string()),
            }
        }
        if !path.contains("://") && !path.starts_with(r"\\") {
            if std::path::Path::new(path).extension().is_some_and(|x| x.eq_ignore_ascii_case("cda")) {
                let disc=crate::cdda::open_with_cancel(path,cancel.0.io.clone()).map_err(|err| format!("Could not read CD audio. {err}"))?;
                let tags=disc.metadata();
                let mut decoder=Self::open_reader(disc,cancel,false)?;
                decoder.input_tags=tags;
                return Ok(decoder);
            }
            if std::path::Path::new(path).extension().is_some_and(|x| x.eq_ignore_ascii_case("m3u8") || x.eq_ignore_ascii_case("m3u")) {
                if let Some(media) = crate::hls::resolve_with_start(path)? {
                    let mut decoder = Self::open_ranges_options(&media.ranges, cancel, hardware)?;
                    decoder.preferred_start = media.start_ms.map(|ms| (ms, media.precise));
                    return Ok(decoder);
                }
            }
            let mut fallback=true;
            match Self::direct_attempt(path,cancel,hardware,&mut fallback) {
                Some(Ok(decoder))=>return Ok(decoder),
                Some(Err(error)) if !fallback || cancel.cancelled()=>return Err(error),
                None if !fallback=>return Err("Cannot decode this compressed audio carrier".into()),
                _=>{}
            }
        }
        if cancel.cancelled(){return Err("Opening cancelled".into())}
        let mut decoder=Self::open_options(path,cancel,hardware)?;
        if !path.contains("://") && !path.starts_with(r"\\") {
            decoder.install_index(path);
        }
        Ok(decoder)
    }
}

#[cfg(test)]
mod wavpack_playback_tests {
    use super::*;
    use crate::decode::Frame;
    use std::{fs, process::Command};

    fn collect(decoder: &mut Decoder) -> Vec<f32> {
        let mut out = Vec::new();
        while let Some(frame) = decoder.next_frame().unwrap() {
            if let Frame::Audio { samples, .. } = frame { out.extend(samples); }
        }
        out
    }

    fn same_audio(actual: &[f32], expected: &[f32], context: &str) {
        assert_eq!(actual.len(), expected.len(), "{context}: sample count");
        if let Some(i) = actual.iter().zip(expected).position(|(a,b)| a != b) {
            panic!("{context}: sample {i} differs: {} != {}", actual[i], expected[i]);
        }
    }

    #[test]
    #[ignore = "requires REDUX_TEST_FFMPEG"]
    fn wavpack_native_playback_tag_origin_and_seek() {
        let ffmpeg = std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG");
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let mut seek_errors = Vec::new();
        for channels in [2u32, 6] {
            let mut raw = Vec::new();
            for i in 0..96_000u32 {
                for ch in 0..channels {
                    let sample = (((i * 97 + ch * 311) % 20001) as i32 - 10000) as i16;
                    raw.extend_from_slice(&sample.to_le_bytes());
                }
            }
            let source = dir.join(format!("playback-{channels}.raw"));
            let media = dir.join(format!("playback-{channels}.wv"));
            fs::write(&source, &raw).unwrap();
            let output = Command::new(&ffmpeg).args(["-v","error","-nostdin","-y","-f","s16le","-ar","48000","-ac"])
                .arg(channels.to_string()).arg("-i").arg(&source).args(["-c:a","wavpack"]).arg(&media).output().unwrap();
            assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
            let original = fs::read(&media).unwrap();
            let mut shifted = original.clone();
            let mut p = 0;
            while p + 32 <= shifted.len() && &shifted[p..p+4] == b"wvpk" {
                let n = u32::from_le_bytes(shifted[p+4..p+8].try_into().unwrap()) as usize + 8;
                for field in [12,16] {
                    let value = u32::from_le_bytes(shifted[p+field..p+field+4].try_into().unwrap());
                    shifted[p+field..p+field+4].copy_from_slice(&(value+777).to_le_bytes());
                }
                p += n;
            }
            let shifted_path = dir.join(format!("playback-{channels}-shifted.wv"));
            fs::write(&shifted_path, &shifted).unwrap();
            let mut tagged = b"ID3\x04\0\0\0\0\0\0".to_vec();
            tagged.extend_from_slice(&original);
            let tagged_path = dir.join(format!("playback-{channels}-tagged.wv"));
            fs::write(&tagged_path, &tagged).unwrap();
            let mut tagged_shifted = b"ID3\x04\0\0\0\0\0\0".to_vec();
            tagged_shifted.extend_from_slice(&shifted);
            let tagged_shifted_path = dir.join(format!("playback-{channels}-tagged-shifted.wv"));
            fs::write(&tagged_shifted_path, &tagged_shifted).unwrap();
            let mut reference = Decoder::open_options(media.to_str().unwrap(), &Cancel::default(), false).unwrap();
            let expected = collect(&mut reference);
            assert_eq!(expected.len(), 96_000 * 2);
            if channels == 2 {
                let known: Vec<f32> = raw.chunks_exact(2).map(|s| i16::from_le_bytes([s[0],s[1]]) as f32 / 32768.0).collect();
                same_audio(&expected, &known, "known PCM");
            }
            for path in [&media, &shifted_path, &tagged_path, &tagged_shifted_path] {
                let mut decoder = Decoder::open_media(path.to_str().unwrap(), &Cancel::default(), false).unwrap();
                assert_eq!(decoder.splitter(), Some("wv"));
                same_audio(&collect(&mut decoder), &expected, &format!("full decode {path:?}"));
                for target in [1usize, 333, 777, 1000, 1501] {
                    decoder.seek(target as i64).unwrap();
                    let seeked = collect(&mut decoder);
                    let start = target * 48 * 2;
                    if seeked != expected[start..] {
                        seek_errors.push(format!("{path:?} at {target}ms: got {} samples, expected {}", seeked.len(), expected.len() - start));
                    }
                }
            }
            let index = crate::demux_lossless::parse(&tagged).unwrap();
            let last = index.packets.last().unwrap();
            let mut malformed = tagged.clone();
            malformed.truncate(last.offset + last.size - 1);
            assert!(describe(9, &malformed).is_none());
        }
        assert!(seek_errors.is_empty(), "seek mismatch: {}", seek_errors.join("; "));
    }
}
