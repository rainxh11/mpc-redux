//! Owned, headless adapter for the experimental Blood/FFmpeg decoder.
#[path="direct.rs"]
mod direct;
#[path="encoded.rs"]
pub(crate) mod encoded;
#[path="reader.rs"]
mod reader;
#[cfg(test)]
#[path="decode_planes_tests.rs"]
mod decode_planes_tests;
#[cfg(test)]
#[path="audio_reader_tests.rs"]
mod audio_reader_tests;
#[cfg(test)]
#[path="ape_reader_tests.rs"]
mod ape_reader_tests;
#[cfg(test)]
#[path="raw_obu_media_tests.rs"]
mod raw_obu_media_tests;
#[cfg(test)]
#[path="avi_audio_media_tests.rs"]
mod avi_audio_media_tests;
#[cfg(test)]
#[path="asf_media_tests.rs"]
mod asf_media_tests;
#[cfg(test)]
#[path="tta_media_tests.rs"]
mod tta_media_tests;
#[cfg(test)]
#[path="ima_media_tests.rs"]
mod ima_media_tests;
#[cfg(test)]
#[path="flic_media_tests.rs"]
mod flic_media_tests;
#[cfg(test)]
#[path="elementary_tests.rs"]
mod elementary_tests;
#[cfg(test)]
#[path="demux_rawvideo_hevc_tests.rs"]
mod demux_rawvideo_hevc_tests;
#[cfg(test)]
#[path="truehd_tests.rs"]
mod truehd_tests;
#[cfg(test)]
#[path="cd_image_tests.rs"]
mod cd_image_tests;
#[cfg(test)]
#[path="avi_carrier_tests.rs"]
mod avi_carrier_tests;
#[cfg(test)]
#[path="hls_media_tests.rs"]
pub(crate) mod hls_media_tests;
#[cfg(test)]
#[path="recovery_tests.rs"]
mod recovery_tests;
use std::{
    cell::Cell,
    ffi::{CStr, CString},
    marker::PhantomData,
    slice,
    sync::Arc,
};

unsafe extern "C" {
    fn redux_codec_raw_name(handle: u64) -> u64;
    fn redux_codec_raw_info(handle: u64, out: *mut i64, len: usize) -> i32;
    fn redux_mpcvr_capture_info(info:*const i64,info_len:usize,format:*const u8,format_len:usize)->u32;
    fn redux_codec_renderer_lazy(handle:u64,enabled:i32)->i32;
    fn redux_codec_renderer_raw_only(handle:u64)->i32;
    fn redux_codec_materialize_video(handle:u64)->i32;
    fn redux_codec_raw_plane(handle: u64, plane: i32, key: i32, out: *mut u8, len: usize) -> i64;
    fn redux_decode_open_cancelable(path: u64, cancel: u64) -> u64;
    fn redux_decode_open_options(path: u64, cancel: u64, hardware:i32) -> u64;
    fn redux_decode_open_station(path:u64,cancel:u64)->u64;
    fn redux_decode_ranges_new() -> u64;
    fn redux_decode_ranges_add(ranges: u64, path: u64, offset: u64, length: u64) -> i32;
    fn redux_decode_ranges_free(ranges: u64);
    fn redux_decode_open_ranges_options(ranges: u64, cancel: u64, hardware: i32) -> u64;
    fn redux_decode_open_xa_options(path:u64, base:u64, sectors:u64, cancel:u64, hardware:i32)->u64;
    fn redux_decode_open_error() -> u64;
    fn redux_decode_cancel_new() -> u64;
    fn redux_decode_cancel_set(cancel: u64);
    fn redux_decode_cancel_free(cancel: u64);
    fn redux_decode_close(handle: u64);
    fn redux_decode_seek(handle: u64, ms: i64) -> i32;
    fn redux_decode_next(handle: u64) -> i32;
    fn redux_decode_attach_index(handle: u64, rows: u64, count: u64) -> i32;
    fn redux_decode_format_name(handle: u64) -> u64;
    fn redux_graph_rotation(millidegrees:i64) -> u32;
    fn redux_decode_interrupted(handle: u64) -> i32;
    fn redux_decode_info(handle: u64, key: i32) -> i64;
    fn redux_decode_icy(handle:u64,packet:i32,out:*mut u8,limit:i32)->i32;
    fn redux_decode_keyframe(handle: u64, index: i32) -> i64;
    fn redux_decode_neighbor_keyframe(handle: u64, from_ms: i64, forward: i32) -> i64;
    fn redux_decode_neighbor_status(handle: u64) -> i32;
    fn redux_decode_data(handle: u64) -> u64;
    fn redux_decode_size(handle: u64) -> i64;
    fn redux_decode_error(handle: u64) -> u64;
    fn redux_decode_select(handle: u64, kind: i32, index: i32) -> i32;
    fn redux_decode_track_info(handle: u64, index: i32, key: i32) -> i64;
    fn redux_decode_track_format(handle: u64, index: i32, out: *mut i64, len: usize) -> i32;
    fn redux_decode_program_info(handle: u64, program: i32, key: i32) -> i64;
    fn redux_decode_track_text(handle: u64, index: i32, key: i32) -> u64;
    fn redux_decode_chapter_info(handle: u64, index: i32, key: i32) -> i64;
    fn redux_decode_chapter_text(handle: u64, index: i32) -> u64;
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TrackKind {
    Video,
    Audio,
    Subtitle,
}
impl TrackKind {
    fn code(self) -> i32 {
        match self {
            Self::Video => 1,
            Self::Audio => 2,
            Self::Subtitle => 3,
        }
    }
    fn from_code(n: i64) -> Option<Self> {
        match n {
            1 => Some(Self::Video),
            2 => Some(Self::Audio),
            3 => Some(Self::Subtitle),
            _ => None,
        }
    }
}
#[derive(Clone, Debug)]
pub struct Track {
    /// Container codec parameters shared by the Blood reader and filter report.
    pub format: [i64; 7],
    pub stream_index: i32,
    pub kind: TrackKind,
    pub codec: String,
    pub language: Option<String>,
    pub title: Option<String>,
}
#[derive(Clone, Debug)]
pub struct Chapter {
    pub start_ms: i64,
    pub end_ms: i64,
    pub title: Option<String>,
}
#[derive(Clone, Debug)]
pub struct Metadata {
    pub duration_ms: Option<i64>,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub sample_aspect_ratio: Option<(u32, u32)>,
    pub frame_rate: Option<(u32, u32)>,
    pub tracks: Vec<Track>,
    pub chapters: Vec<Chapter>,
}
#[derive(Clone, Debug)]
pub struct SubtitlePacket {
    pub stream_index: i32,
    pub timestamp_ms: i64,
    pub duration_ms: i64,
    pub data: Vec<u8>,
}
#[derive(Clone, Debug)]
pub enum Frame {
    Video {
        timestamp_ms: i64,
        width: u32,
        height: u32,
        bgra: Vec<u8>,
    },
    Audio {
        timestamp_ms: i64,
        samples: Vec<f32>,
    },
    Subtitle(SubtitlePacket),
}
/// Raw planes are owned and tightly packed in display row order.
#[derive(Clone, Debug)]
pub struct RawVideoPlane { pub data: Vec<u8>, pub row_bytes: u32, pub height: u32 }
#[derive(Clone, Debug)]
pub struct RawMasteringDisplay {
    pub has_primaries: bool, pub has_luminance: bool,
    pub display_primaries: [[(i32, i32); 2]; 3], pub white_point: [(i32, i32); 2],
    pub min_luminance: (i32, i32), pub max_luminance: (i32, i32),
}
#[derive(Clone, Debug)]
pub struct RawContentLight { pub max_cll: u32, pub max_fall: u32 }
#[derive(Clone, Debug)]
pub struct RawVideoFrame {
    pub width: u32, pub height: u32, pub pixel_format: String, pub bit_depth: u8,
    pub planes: Vec<RawVideoPlane>, pub color_range: i32, pub color_matrix: i32,
    pub color_transfer: i32, pub color_primaries: i32, pub chroma_location: i32, pub dolby_vision: bool, pub mastering: Option<RawMasteringDisplay>,
    pub content_light: Option<RawContentLight>, pub timestamp_ms: i64, pub duration_ms: i64,
    pub timestamp_known: bool, pub interlaced: bool, pub top_field_first: bool, pub hardware_downloaded: bool,
    pub(crate) materialized: bool,
}

struct CancelInner {
    raw: u64,
    io: crate::cdda::Cancel,
}
impl Drop for CancelInner {
    fn drop(&mut self) {
        unsafe { redux_decode_cancel_free(self.raw) }
    }
}
/// Shared, one-shot cancellation token. Create a new token for a replacement stream.
#[derive(Clone)]
pub struct Cancel(Arc<CancelInner>);
impl Default for Cancel {
    fn default() -> Self {
        let handle = unsafe { redux_decode_cancel_new() };
        assert_ne!(handle, 0, "could not allocate media cancellation token");
        Self(Arc::new(CancelInner { raw: handle, io: Default::default() }))
    }
}
impl Cancel {
    pub fn cancel(&self) {
        self.0.io.cancel();
        unsafe { redux_decode_cancel_set(self.0.raw) }
    }
    pub(crate) fn reader_flag(&self)->Arc<std::sync::atomic::AtomicBool> { self.0.io.flag() }
}
pub struct Decoder {
    handle: u64,
    metadata: Metadata,
    // The handle is closed by Drop before its borrowed packet buffers go away.
    index: Option<crate::splitters::Storage>,
    indexed_programs: Option<crate::demux_ts::ProgramCatalog>,
    rotations: Vec<(i32,u32)>,
    pub(crate) preferred_start: Option<(i64, bool)>,
    pub(crate) fonts: Option<crate::embedded_fonts::FontBatch>,
    pub input_tags:Vec<(String,String)>,
    station_fallback:Option<crate::icy::StationFallback>,
    reader: Option<Box<reader::Source>>,
    pub deinterlace: i32,
    second_field: Option<Frame>,
    raw_video_enabled: bool,
    raw_video_renderer_only: bool,
    renderer_gpu_used: bool,
    raw_video: Option<RawVideoFrame>,
    _cancel: Cancel,
    _not_sync: PhantomData<Cell<()>>,
}

/// Find a confirmed decoded video keyframe on a separate, cancellable decoder.
/// The scan is bounded and returns an error if its limit or a seek fails.
pub fn neighbor_keyframe(
    path: &str,
    video: i32,
    from_ms: i64,
    forward: bool,
    cancel: &Cancel,
) -> Result<Option<i64>, String> {
    let mut decoder = Decoder::open_media(path, cancel, false)?;
    decoder.select_track(TrackKind::Video, Some(video))?;
    decoder.select_track(TrackKind::Audio, None)?;
    decoder.select_track(TrackKind::Subtitle, None)?;
    let timestamp = unsafe { redux_decode_neighbor_keyframe(decoder.handle, from_ms, i32::from(forward)) };
    match unsafe { redux_decode_neighbor_status(decoder.handle) } {
        0 => Ok(None),
        1 => Ok(Some(timestamp)),
        -1 => Err(decoder.error()),
        -2 => Err("keyframe scan exceeded its time or frame limit".into()),
        -3 => Err("keyframe scan encountered unordered video timestamps".into()),
        -4 => Err("keyframe scan encountered a video frame without a timestamp".into()),
        _ => Err("keyframe scan failed".into()),
    }
}

// Each non-null pointer comes from FFmpeg and is copied before its owner changes.
unsafe fn copy_text(ptr: u64) -> Option<String> {
    if ptr == 0 {
        None
    } else {
        Some(
            unsafe { CStr::from_ptr(ptr as *const _) }
                .to_string_lossy()
                .into_owned(),
        )
    }
}
impl Decoder {
    pub fn open(path: &str) -> Result<Self, String> {
        Self::open_cancelable(path, &Cancel::default())
    }
    pub fn open_cancelable(path: &str, cancel: &Cancel) -> Result<Self, String> {
        Self::open_options(path,cancel,true)
    }
    pub fn open_options(path:&str,cancel:&Cancel,hardware:bool)->Result<Self,String>{
        if crate::icy_station::explicit(path) {
            let station=crate::icy_station::fetch(path,cancel.reader_flag())?;
            if cancel.cancelled() {return Err("Station opening cancelled".into())}
            let source=CString::new(station.url).map_err(|_|"Invalid station URL")?;
            let handle=unsafe {redux_decode_open_station(source.as_ptr() as u64,cancel.0.raw)};
            let mut decoder=Self::from_handle(handle,cancel.clone())?;
            if let Some(title)=station.title.filter(|s|!s.is_empty()) {
                decoder.input_tags.push(("name".into(),title.clone()));
                decoder.station_fallback=Some(crate::icy::StationFallback::new(&title)?);
            }
            return Ok(decoder);
        }
        let cancel = cancel.clone();
        let path = CString::new(path).map_err(|_| "media path contains NUL".to_owned())?;
        let handle = unsafe { if hardware {
            redux_decode_open_cancelable(path.as_ptr() as u64, cancel.0.raw)
        } else {
            redux_decode_open_options(path.as_ptr() as u64,cancel.0.raw,0)
        } };
        Self::from_handle(handle, cancel)
    }
    pub fn open_xa(path:&str,layout:&crate::cdxa::Layout,cancel:&Cancel,hardware:bool)->Result<Self,String> {
        if (layout.stride,layout.payload_offset,layout.payload_size)!=(2352,24,2324) {
            return Err("Unsupported CD-XA sector layout".into());
        }
        let path = CString::new(path).map_err(|_| "CD-XA path contains NUL".to_owned())?;
        let handle=unsafe { redux_decode_open_xa_options(path.as_ptr() as u64,layout.base,layout.sectors,cancel.0.raw,i32::from(hardware)) };
        Self::from_handle(handle,cancel.clone())
    }
    /// Open a single logical read-only stream assembled from local file byte ranges.
    /// Each range must be nonempty and lie entirely inside an existing file.
    #[cfg(test)]
    pub fn open_ranges(ranges: &[(String, u64, u64)], cancel: &Cancel) -> Result<Self, String> {
        Self::open_ranges_options(ranges, cancel, false)
    }
    pub fn open_ranges_options(ranges: &[(String, u64, u64)], cancel: &Cancel, hardware: bool) -> Result<Self, String> {
        struct RangeGuard(u64);
        impl Drop for RangeGuard {
            fn drop(&mut self) { if self.0 != 0 { unsafe { redux_decode_ranges_free(self.0) } } }
        }
        let cancel = cancel.clone();
        let mut builder = RangeGuard(unsafe { redux_decode_ranges_new() });
        if builder.0 == 0 { return Err("could not allocate media ranges".into()); }
        for (path, offset, length) in ranges {
            let path = CString::new(path.as_str()).map_err(|_| "range path contains NUL".to_owned())?;
            if unsafe { redux_decode_ranges_add(builder.0, path.as_ptr() as u64, *offset, *length) } < 0 {
                return Err(unsafe { copy_text(redux_decode_open_error()) }
                    .filter(|s| !s.is_empty()).unwrap_or_else(|| "invalid media range".into()));
            }
        }
        // The open operation consumes the builder on both success and failure.
        let handle = unsafe { redux_decode_open_ranges_options(builder.0, cancel.0.raw, i32::from(hardware)) };
        builder.0 = 0;
        Self::from_handle(handle, cancel)
    }
    fn from_handle(handle: u64, cancel: Cancel) -> Result<Self, String> {
        if handle == 0 {
            return Err(unsafe { copy_text(redux_decode_open_error()) }
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "could not open media".into()));
        }
        let mut decoder = Self {
            handle,
            index: None,
            indexed_programs: None,
            rotations: Vec::new(),
            preferred_start: None,
            fonts: None,
            input_tags:Vec::new(),
            station_fallback:None,
            reader: None,
            deinterlace: 0,
            second_field: None,
            raw_video_enabled: false,
            raw_video_renderer_only: false,
            renderer_gpu_used: false,
            raw_video: None,
            metadata: Metadata {
                duration_ms: None,
                width: 0,
                height: 0,
                fps: 0.0,
                sample_aspect_ratio: None,
                frame_rate: None,
                tracks: Vec::new(),
                chapters: Vec::new(),
            },
            _cancel: cancel,
            _not_sync: PhantomData,
        };
        decoder.metadata = decoder.read_metadata();
        Ok(decoder)
    }
    /// Original container timestamp origin in milliseconds, or zero if unknown.
    pub fn origin_ms(&self) -> i64 {
        unsafe { redux_decode_info(self.handle, 18) }
    }
    fn attach(&mut self, storage: crate::splitters::Storage) -> bool {
        if self.index.is_some() { return false; }
        let (rows, count) = storage.table();
        if unsafe { redux_decode_attach_index(self.handle, rows, count) } != 1 { return false; }
        self.index = Some(storage);
        true
    }
    pub fn install_index(&mut self, path: &str) -> bool {
        let Some(name) = (unsafe { copy_text(redux_decode_format_name(self.handle)) }) else { return false };
        let interrupted = || unsafe { redux_decode_interrupted(self.handle) != 0 };
        let Some(index) = crate::splitters::Storage::load(path, &name, interrupted) else { return false };
        self.attach(index)
    }
    pub fn splitter(&self) -> Option<&'static str> {
        self.index.as_ref().map(|index| index.format)
    }
    pub fn direct_reader(&self) -> bool {
        self.index.is_some() && unsafe { redux_decode_format_name(self.handle) == 0 }
    }
    pub fn native_audio(&self) -> Option<&'static str> {
        match unsafe { redux_decode_info(self.handle, 23) } {
            1 => Some("Blood PCM"), 2 => Some("Blood ADPCM"), 3 => Some("Blood FLAC"), 4 => Some("Blood TTA"), 5 => Some("Blood DVD LPCM"), 6 => Some("Blood IMA4"), 7 => Some("Blood Blu-ray LPCM"),
            _ => None,
        }
    }
    pub fn stream_id(&self, stream:i32) -> i32 {
        unsafe { redux_decode_track_info(self.handle, stream, 6) as i32 }
    }
    pub fn codec_tag(&self, stream:i32) -> u32 {
        unsafe { redux_decode_track_info(self.handle, stream, 7) as u32 }
    }
    pub fn rotation(&self, stream:i32) -> u32 {
        if let Some(&(_,angle))=self.rotations.iter().find(|(i,_)|*i==stream) {return angle;}
        unsafe { redux_graph_rotation(redux_decode_track_info(self.handle, stream, 8)) }
    }
    pub fn native_video(&self)->Option<&'static str> {
        if unsafe { redux_decode_info(self.handle,27) } == 1 { return Some("Blood FLIC"); }
        if unsafe { redux_decode_info(self.handle,28) } == 1 { return Some("Blood HDR"); }
        None
    }
    pub fn seekable(&self)->bool {
        unsafe { redux_decode_info(self.handle,24)>0 }
    }
    pub fn current_video_keyframe(&self) -> bool {
        unsafe { redux_decode_info(self.handle, 29) != 0 }
    }
    pub fn video_timestamp_known(&self)->bool {
        unsafe { redux_decode_info(self.handle,17)!=0 }
    }
    /// A validated Annex B rate or a delayed MPEG picture can supply display time without packet PTS.
    pub fn video_clock_known(&self) -> bool {
        self.video_timestamp_known() || unsafe { redux_decode_info(self.handle,26) != 0 }
    }
    pub(crate) fn station_fallback(&self)->Option<crate::icy::StationFallback> {self.station_fallback.clone()}
    pub fn radio_data(&self,packet:bool)->Vec<u8> {
        let mut data=vec![0u8;if packet {4080} else {16384}];
        self.radio_data_into(packet,&mut data);
        data
    }
    pub fn radio_data_into(&self,packet:bool,data:&mut Vec<u8>) {
        data.resize(if packet {4080} else {16384},0);
        let n=unsafe {redux_decode_icy(self.handle,packet.into(),data.as_mut_ptr(),data.len() as i32)};
        data.truncate(n.max(0) as usize);
    }
    fn read_metadata(&self) -> Metadata {
        unsafe {
            let h = self.handle;
            let duration = redux_decode_info(h, 0);
            let mut tracks = Vec::new();
            let count = redux_decode_track_info(h, 0, 0).clamp(0, i32::MAX as i64) as i32;
            let mut fps = 0.0;
            for i in 0..count {
                if let Some(kind) = TrackKind::from_code(redux_decode_track_info(h, i, 1)) {
                    if kind == TrackKind::Video && fps == 0.0 {
                        let den = redux_decode_track_info(h, i, 3);
                        if den > 0 {
                            fps = redux_decode_track_info(h, i, 2) as f64 / den as f64;
                        }
                    }
                    let mut format = [0; 7];
                    redux_decode_track_format(h, i, format.as_mut_ptr(), format.len());
                    tracks.push(Track {
                        format,
                        stream_index: i,
                        kind,
                        codec: copy_text(redux_decode_track_text(h, i, 0)).unwrap_or_default(),
                        language: copy_text(redux_decode_track_text(h, i, 1)),
                        title: copy_text(redux_decode_track_text(h, i, 2)),
                    });
                }
            }
            let count = redux_decode_chapter_info(h, 0, 0).clamp(0, i32::MAX as i64) as i32;
            let mut chapters = Vec::new();
            for i in 0..count {
                chapters.push(Chapter {
                    start_ms: redux_decode_chapter_info(h, i, 1),
                    end_ms: redux_decode_chapter_info(h, i, 2),
                    title: copy_text(redux_decode_chapter_text(h, i)),
                });
            }
            let rational = |num: i64, den: i64| -> Option<(u32, u32)> {
                if num > 0 && den > 0 {
                    Some((u32::try_from(num).ok()?, u32::try_from(den).ok()?))
                } else {
                    None
                }
            };
            let sample_aspect_ratio = rational(redux_decode_info(h, 11), redux_decode_info(h, 12));
            let frame_rate = rational(redux_decode_info(h, 13), redux_decode_info(h, 14));
            if let Some((n, d)) = frame_rate {
                fps = n as f64 / d as f64;
            }
            Metadata {
                duration_ms: (duration >= 0).then_some(duration),
                width: redux_decode_info(h, 1).max(0) as u32,
                height: redux_decode_info(h, 2).max(0) as u32,
                fps,
                sample_aspect_ratio,
                frame_rate,
                tracks,
                chapters,
            }
        }
    }
    fn error(&self) -> String {
        unsafe {
            copy_text(redux_decode_error(self.handle))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "media decoding failed".into())
        }
    }
    pub fn metadata(&self) -> &Metadata {
        &self.metadata
    }
    /// Whether the most recently delivered video frame was decoded on D3D11VA.
    pub fn hardware_active(&self) -> bool {
        unsafe { redux_decode_info(self.handle, 15) != 0 }
    }
    /// Confirmed keyframe presentation times observed while decoding the selected video.
    /// The list grows as frames are decoded and can be incomplete.
    pub fn keyframes(&self) -> Vec<i64> {
        let count = unsafe { redux_decode_keyframe(self.handle, -1) }.clamp(0, i32::MAX as i64);
        let mut times: Vec<i64> = (0..count as i32)
            .map(|i| unsafe { redux_decode_keyframe(self.handle, i) })
            .collect();
        times.sort_unstable();
        times.dedup();
        times
    }
    pub fn selected_track(&self, kind: TrackKind) -> Option<i32> {
        let index = unsafe { redux_decode_info(self.handle, 7 + kind.code()) };
        i32::try_from(index).ok().filter(|n| *n >= 0)
    }
    pub fn programs(&self) -> crate::program::Programs {
        if let Some(catalog)=&self.indexed_programs {
            return crate::program::Programs(catalog.routes.clone());
        }
        let query = |program, key| unsafe { redux_decode_program_info(self.handle, program, key) };
        let mut rows = Vec::new();
        for program in 0..query(0,-1).clamp(0,1024) as i32 {
            let id = query(program,-2);
            if !(1..=65535).contains(&id) { continue; }
            for i in 0..query(program,-3).clamp(0,1024) as i32 {
                let Ok(stream) = i32::try_from(query(program,i)) else { continue };
                let pid = unsafe { redux_decode_track_info(self.handle, stream, 6) };
                let kind = unsafe { redux_decode_track_info(self.handle, stream, 1) };
                if !(0..8191).contains(&pid) || !(1..=3).contains(&kind) { continue; }
                if rows.len() >= 16384 { return crate::program::Programs::default(); }
                rows.push([id as i32, stream, pid as i32, kind as i32]);
            }
        }
        crate::program::Programs(rows)
    }
    pub fn stream_flags(&self, stream: i32) -> (bool, bool) {
        let flags = unsafe { redux_decode_track_info(self.handle, stream, 4) }.max(0);
        (flags & 1 != 0, flags & 2 != 0)
    }
    /// Codec initialization bytes belong to the format context. Copy them
    /// before the worker can switch tracks or close the demuxer.
    pub fn subtitle_extradata(&self, stream: i32) -> Option<&[u8]> {
        unsafe {
            if redux_decode_track_info(self.handle, stream, 1) != 3 { return None; }
            let len = usize::try_from(redux_decode_track_info(self.handle, stream, 5)).ok()?;
            if !(1..=4*1024*1024).contains(&len) { return None; }
            let data = redux_decode_track_text(self.handle, stream, 3) as *const u8;
            if data.is_null() { return None; }
            Some(std::slice::from_raw_parts(data, len))
        }
    }
    pub fn seek(&mut self, ms: i64) -> Result<(), String> {
        self.raw_video = None;
        if unsafe { redux_decode_seek(self.handle, ms) } < 0 {
            Err(self.error())
        } else {
            self.second_field = None;
            Ok(())
        }
    }
    pub fn select_track(
        &mut self,
        kind: TrackKind,
        stream_index: Option<i32>,
    ) -> Result<(), String> {
        self.raw_video = None;
        if stream_index.is_some_and(|n| n < 0) {
            return Err("negative stream index".into());
        }
        if unsafe { redux_decode_select(self.handle, kind.code(), stream_index.unwrap_or(-1)) } < 0
        {
            Err(self.error())
        } else {
            if kind == TrackKind::Video { self.second_field = None; }
            self.metadata = self.read_metadata();
            Ok(())
        }
    }
    /// Enable or disable snapshots. Disabled decoding performs no raw-plane copies.
    pub fn set_raw_video_enabled(&mut self, enabled: bool) { unsafe{redux_codec_renderer_lazy(self.handle,0)}; self.raw_video_enabled = enabled; self.raw_video_renderer_only = false; self.raw_video = None; }
    /// Enable snapshots only when the renderer can consume the source directly.
    pub(crate) fn set_renderer_raw_video_enabled(&mut self, enabled: bool) { unsafe{redux_codec_renderer_lazy(self.handle,i32::from(enabled))}; self.raw_video_enabled = enabled; self.raw_video_renderer_only = enabled; self.raw_video = None; }
    pub fn take_raw_video_frame(&mut self) -> Option<RawVideoFrame> { self.raw_video.take() }
    fn snapshot_raw_video(&self) -> Option<RawVideoFrame> {
        let mut v = [0i64; 42];
        unsafe {
            if redux_codec_raw_info(self.handle, v.as_mut_ptr(), v.len()) != 1 { return None; }
            let pixel_format = copy_text(redux_codec_raw_name(self.handle))?;
            if self.raw_video_renderer_only && redux_mpcvr_capture_info(v.as_ptr(),v.len(),pixel_format.as_ptr(),pixel_format.len()) != 1 { return None; }
            let mut planes = Vec::new();
            let mut total = 0usize;
            for index in 0..i32::try_from(v[13]).ok()? {
                let row_bytes = u32::try_from(redux_codec_raw_plane(self.handle, index, 0, std::ptr::null_mut(), 0)).ok()?;
                let height = u32::try_from(redux_codec_raw_plane(self.handle, index, 1, std::ptr::null_mut(), 0)).ok()?;
                let len = (row_bytes as usize).checked_mul(height as usize)?;
                total = total.checked_add(len)?;
                if len == 0 || total > 128 * 1024 * 1024 { return None; }
                let mut data = vec![0; len];
                if redux_codec_raw_plane(self.handle, index, 2, data.as_mut_ptr(), len) != len as i64 { return None; }
                planes.push(RawVideoPlane { data, row_bytes, height });
            }
            if planes.is_empty() || planes.len() > 3 { return None; }
            let rational = |i: usize| (v[i] as i32, v[i+1] as i32);
            let mastering = (v[14] != 0).then(|| RawMasteringDisplay {
                has_primaries: v[15] != 0, has_luminance: v[16] != 0,
                display_primaries: [[rational(17),rational(19)],[rational(21),rational(23)],[rational(25),rational(27)]],
                white_point: [rational(29), rational(31)], min_luminance: rational(33), max_luminance: rational(35),
            });
            let content_light = (v[37] != 0).then(|| RawContentLight { max_cll: v[38] as u32, max_fall: v[39] as u32 });
            Some(RawVideoFrame { width: v[0] as u32, height: v[1] as u32, pixel_format, bit_depth: v[2] as u8,
                planes, color_range: v[3] as i32, color_matrix: v[4] as i32, color_transfer: v[5] as i32,
                color_primaries: v[6] as i32, chroma_location: v[40] as i32, dolby_vision: v[41] != 0, mastering, content_light, timestamp_ms: v[7], duration_ms: v[8],
                timestamp_known: v[9] != 0, interlaced: v[10] != 0, top_field_first: v[11] != 0, hardware_downloaded: v[12] != 0, materialized:false })
        }
    }
    pub fn next_frame(&mut self) -> Result<Option<Frame>, String> {
        self.raw_video = None;
        if let Some(frame) = self.second_field.take() { return Ok(Some(frame)); }
        unsafe {
            let kind = redux_decode_next(self.handle);
            if kind == 0 {
                return Ok(None);
            }
            if kind < 0 {
                return Err(self.error());
            }
            let size = usize::try_from(redux_decode_size(self.handle))
                .map_err(|_| "invalid decoded buffer size".to_owned())?;
            if size > isize::MAX as usize {
                return Err("decoded buffer too large".into());
            }
            let ptr = redux_decode_data(self.handle) as *const u8;
            if size != 0 && ptr.is_null() {
                return Err("decoder returned a null buffer".into());
            }
            let bytes = if size == 0 {
                Vec::new()
            } else {
                slice::from_raw_parts(ptr, size).to_vec()
            };
            let timestamp_ms = redux_decode_info(self.handle, 3);
            let frame = match kind {
                1 => {
                    let width = redux_decode_info(self.handle,4).max(0) as u32;
                    let height = redux_decode_info(self.handle,5).max(0) as u32;
                    let fields = redux_decode_info(self.handle,21);
                    if self.raw_video_enabled && !(fields != 0 && self.deinterlace != 0) {
                        self.raw_video = self.snapshot_raw_video();
                    }
                    let mut bgra = bytes;
                    if redux_codec_renderer_raw_only(self.handle) == 1 {
                        self.renderer_gpu_used=true;
                        let converted=self.raw_video.as_ref().and_then(crate::video::render_raw_hdr);
                        if let Some(pixels)=converted {
                            bgra=pixels;
                            if let Some(raw)=self.raw_video.as_mut() {raw.materialized=true;}
                        } else {
                            if redux_codec_materialize_video(self.handle) != 1 {return Err(self.error())}
                            let len=usize::try_from(redux_decode_size(self.handle)).map_err(|_|"invalid fallback frame size".to_owned())?;
                            let ptr=redux_decode_data(self.handle) as *const u8;
                            if ptr.is_null() || len!=(width as usize).checked_mul(height as usize).and_then(|v|v.checked_mul(4)).ok_or("fallback frame too large")? {return Err("invalid fallback frame".into())}
                            bgra=slice::from_raw_parts(ptr,len).to_vec();
                            self.raw_video=None;
                        }
                    }
                    if fields != 0 && self.deinterlace != 0 {
                        if self.deinterlace==2 {
                            let mut second=bgra.clone();
                            let duration=redux_decode_info(self.handle,22);
                            let half=if duration>0 {(duration/2).max(1)}
                                else if self.metadata.fps>0. {(500.0/self.metadata.fps).round().max(1.) as i64}
                                else {20};
                            crate::video::deinterlace(&mut second,width,height,fields==1,4)?;
                            crate::video::deinterlace(&mut bgra,width,height,fields==1,3)?;
                            self.second_field=Some(Frame::Video{timestamp_ms:timestamp_ms.saturating_add(half),width,height,bgra:second});
                        } else {
                            crate::video::deinterlace(&mut bgra,width,height,fields==1,0)?;
                        }
                    }
                    Frame::Video{timestamp_ms,width,height,bgra}
                },
                2 => {
                    if bytes.len() % 8 != 0 {
                        return Err("invalid stereo float audio buffer".into());
                    }
                    let samples = bytes
                        .chunks_exact(4)
                        .map(|b| f32::from_ne_bytes([b[0], b[1], b[2], b[3]]))
                        .collect();
                    Frame::Audio {
                        timestamp_ms,
                        samples,
                    }
                }
                3 => Frame::Subtitle(SubtitlePacket {
                    stream_index: redux_decode_info(self.handle, 7) as i32,
                    timestamp_ms,
                    duration_ms: redux_decode_info(self.handle, 6),
                    data: bytes,
                }),
                _ => return Err("unknown decoder frame type".into()),
            };
            Ok(Some(frame))
        }
    }
}
impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe { redux_decode_close(self.handle) }
        if self.renderer_gpu_used { crate::video::shutdown_renderer(); }
    }
}

#[cfg(test)]
#[path = "decode_index_tests.rs"]
mod index_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        io::{Read, Write},
        net::TcpListener,
        sync::{
            atomic::{AtomicU64, Ordering},
            mpsc,
        },
        thread,
        time::{Duration, Instant},
    };

    #[test]
    #[ignore = "requires the FFmpeg MP3 encoder"]
    fn icy_titles_change_during_unseekable_http_audio() {
        let _rt=crate::BloodThread::enter().unwrap();
        let media=crate::fixtures::Media::new("radio.mp3",&[
            "-f","lavfi","-i","anullsrc=r=48000:cl=stereo:d=24","-c:a","libmp3lame",
            "-b:a","128k","-write_xing","0","-id3v2_version","0",
        ]);
        let bytes=fs::read(&media.0).unwrap();
        let listener=TcpListener::bind("127.0.0.1:0").unwrap();
        let url=format!("http://{}/radio",listener.local_addr().unwrap());
        let server=thread::spawn(move ||{
            let (mut client,_)=listener.accept().unwrap();
            client.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            client.set_write_timeout(Some(Duration::from_secs(10))).unwrap();
            let mut req=Vec::new();
            while !req.ends_with(b"\r\n\r\n") && req.len()<8192 {
                let mut byte=[0u8;1];
                client.read_exact(&mut byte).unwrap();
                req.push(byte[0]);
            }
            let request=String::from_utf8(req).unwrap().to_ascii_lowercase();
            assert!(request.contains("icy-metadata: 1"),"{request}");
            let length=bytes.len()+(bytes.len()/4096)*33;
            write!(client,"HTTP/1.1 200 OK\r\nContent-Type: audio/mpeg\r\nContent-Length: {length}\r\nAccept-Ranges: none\r\nicy-name: Test station\r\nicy-genre: Talk\r\nicy-metaint: 4096\r\nConnection: close\r\n\r\n").unwrap();
            for (index,data) in bytes.chunks(4096).enumerate() {
                client.write_all(data).unwrap();
                if data.len()==4096 {
                    let mut tag=[0u8;33];
                    tag[0]=2;
                    let title=if index<50 {b"StreamTitle='First';"} else {b"StreamTitle='Later';"};
                    tag[1..1+title.len()].copy_from_slice(title);
                    client.write_all(&tag).unwrap();
                }
            }
        });
        let mut decoder=Decoder::open_media(&url,&Cancel::default(),false).unwrap();
        assert!(!decoder.seekable());
        let headers=decoder.radio_data(false);
        assert!(decoder.radio_data(true).is_empty(), "probe read-ahead leaked a future title");
        let mut first=false;
        let mut later=false;
        let mut count=0;
        while let Some(frame)=decoder.next_frame().unwrap() {
            let Frame::Audio{samples,..}=frame else {panic!("not an audio stream")};
            // 128 kbps at 48 kHz is exactly 384 bytes per 1,152-sample
            // MP3 frame. The packet straddling a tag keeps the old title.
            let byte_pos = (count / 1152) * 384;
            let tags=crate::icy::metadata(&headers,&decoder.radio_data(true));
            assert!(tags.contains(&("name".into(),"Test station".into())),"{tags:?}");
            let expected = if byte_pos<4096 {None} else if byte_pos<51*4096 {Some("First")} else {Some("Later")};
            let title=tags.iter().find(|(key,_)|key=="title").map(|(_,s)|s.as_str());
            assert_eq!(title,expected,"metadata at byte {byte_pos}, output sample {count}");
            first |= title==Some("First");
            later |= title==Some("Later");
            count+=samples.len()/2;
        }
        server.join().unwrap();
        assert!(first && later && count>=24*48000,"first={first} later={later} frames={count}");
    }

    pub(super) fn wav_fixture() -> std::path::PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = option_env!("CARGO_MANIFEST_DIR")
            .map(std::path::PathBuf::from)
            .and_then(|p| p.parent().and_then(|p| p.parent()).map(|p| p.to_path_buf()))
            .unwrap_or_else(|| std::env::current_dir().unwrap());
        let dir = root.join(".cache/blood-decode/tests");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!(
            "fixture-{}-{}.wav",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let samples = 4800u32;
        let data_size = samples * 2;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_size).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&48000u32.to_le_bytes());
        bytes.extend_from_slice(&96000u32.to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_size.to_le_bytes());
        for n in 0..samples {
            bytes.extend_from_slice(&((n as i16).wrapping_mul(7)).to_le_bytes());
        }
        fs::write(&path, bytes).unwrap();
        path
    }
    #[test]
    fn range_input_rejects_invalid_ranges_and_cancelled_open() {
        let path = wav_fixture();
        let name = path.to_str().unwrap().to_owned();
        let size = fs::metadata(&path).unwrap().len();
        let cancel = Cancel::default();
        assert!(Decoder::open_ranges(&[], &cancel).is_err());
        assert!(Decoder::open_ranges(&[(name.clone(), 0, 0)], &cancel).is_err());
        assert!(Decoder::open_ranges(&[(name.clone(), size, 1)], &cancel).is_err());
        assert!(Decoder::open_ranges(&[(name.clone(), u64::MAX, 2)], &cancel).is_err());
        assert!(Decoder::open_ranges(&[("http://127.0.0.1/no".into(), 0, 1)], &cancel).is_err());
        assert!(Decoder::open_ranges(&[("bad\0path".into(), 0, 1)], &cancel).is_err());
        let cancelled = Cancel::default();
        cancelled.cancel();
        assert!(Decoder::open_ranges(&[(name, 0, size)], &cancelled).err().unwrap().contains("cancelled"));
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn ranges_reassemble_wav_with_unicode_path_and_seek() {
        let original = wav_fixture();
        let unicode = original.with_file_name(format!("range-{}-é-م.wav", std::process::id()));
        fs::copy(&original, &unicode).unwrap();
        let name = unicode.to_str().unwrap().to_owned();
        let size = fs::metadata(&unicode).unwrap().len();
        let ranges = [(name.clone(), 0, 17), (name.clone(), 17, 19), (name, 36, size - 36)];
        let mut direct = Decoder::open(original.to_str().unwrap()).unwrap();
        let mut joined = Decoder::open_ranges(&ranges, &Cancel::default()).unwrap();
        fn audio(d: &mut Decoder) -> Vec<f32> {
            let mut output = Vec::new();
            while let Some(frame) = d.next_frame().unwrap() {
                if let Frame::Audio { samples, .. } = frame { output.extend(samples); }
            }
            output
        }
        assert_eq!(direct.origin_ms(), joined.origin_ms());
        assert_eq!(audio(&mut direct), audio(&mut joined));
        direct.seek(0).unwrap(); joined.seek(0).unwrap();
        assert_eq!(audio(&mut direct), audio(&mut joined));
        drop((direct, joined));
        fs::remove_file(original).unwrap();
        fs::remove_file(unicode).unwrap();
    }
    #[test]
    fn pcm_seek_keeps_sample_precision() {
        let path = wav_fixture();
        let mut decoder = Decoder::open(path.to_str().unwrap()).unwrap();
        fn audio(d: &mut Decoder) -> Vec<f32> {
            let mut out = Vec::new();
            while let Some(frame) = d.next_frame().unwrap() {
                if let Frame::Audio { samples, .. } = frame { out.extend(samples); }
            }
            out
        }
        let full = audio(&mut decoder);
        decoder.seek(50).unwrap();
        let tail = audio(&mut decoder);
        assert_eq!(tail, full[2400 * 2..]);
        drop(decoder);
        fs::remove_file(path).unwrap();
    }
    #[test]
    #[ignore = "requires FFmpeg with MPEG-2 encoder and MPEG-TS muxer"]
    fn m2ts_seek_returns_earlier_video_preroll() {
        let ffmpeg = std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG");
        let dir = std::path::Path::new(".cache/blood-hwdecode/tests");
        fs::create_dir_all(dir).unwrap();
        let path = dir.join(format!("seek-{}.m2ts", std::process::id()));
        let status = std::process::Command::new(ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i",
                "testsrc2=size=320x240:rate=25:duration=3", "-c:v", "mpeg2video", "-g", "12", "-bf", "2",
                "-f", "mpegts", "-mpegts_m2ts_mode", "1", "-y"])
            .arg(&path).status().unwrap();
        assert!(status.success());
        fn times(d: &mut Decoder) -> Vec<i64> {
            let mut values = Vec::new();
            while let Some(frame) = d.next_frame().unwrap() {
                if let Frame::Video { timestamp_ms, .. } = frame { values.push(timestamp_ms); }
            }
            values
        }
        let mut decoder = Decoder::open(path.to_str().unwrap()).unwrap();
        assert!(decoder.origin_ms() > 0);
        let baseline = times(&mut decoder);
        assert_eq!(baseline.len(), 75);
        let name = path.to_str().unwrap().to_owned();
        let size = fs::metadata(&path).unwrap().len();
        let split = size / 2 + 11;
        let mut ranged = Decoder::open_ranges(&[(name.clone(), 0, split), (name, split, size - split)], &Cancel::default()).unwrap();
        assert_eq!(times(&mut ranged), baseline);
        for d in [&mut decoder, &mut ranged] {
            for target in [0, 500, 1000, 1500] {
                d.seek(target).unwrap();
                let seeked = times(d);
                assert!(!seeked.is_empty() && seeked[0] <= target, "target={target} first={:?}", seeked.first());
                let got: Vec<_> = seeked.into_iter().filter(|t| *t >= target).collect();
                let expected: Vec<_> = baseline.iter().copied().filter(|t| *t >= target).collect();
                assert_eq!(got, expected, "target={target}");
            }
        }
        drop((decoder, ranged));
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn ranges_do_not_open_nested_network_urls() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let wav = wav_fixture();
        let path = wav.with_extension("m3u8");
        let text = format!("#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXTINF:1,\nhttp://{}/media.ts\n#EXT-X-ENDLIST\n", listener.local_addr().unwrap());
        fs::write(&path, text.as_bytes()).unwrap();
        let range = [(path.to_str().unwrap().to_owned(), 0, text.len() as u64)];
        assert!(Decoder::open_ranges(&range, &Cancel::default()).is_err());
        assert_eq!(listener.accept().unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
        fs::remove_file(path).unwrap();
        fs::remove_file(wav).unwrap();
    }
    /// Exercises the live FFmpeg -> Blood mixer path with per-speaker impulses,
    /// plus an unsupported layout against FFmpeg's stereo conversion.
    #[test]
    #[ignore = "requires FFmpeg with lavfi and PCM encoding"]
    fn multichannel_impulses_use_blood_and_unknown_layout_uses_swr() {
        let ffmpeg = std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG");
        let dir = std::path::Path::new(".cache/blood-hwdecode/tests");
        fs::create_dir_all(dir).unwrap();
        let path = dir.join(format!("impulses-{}.wav", std::process::id()));
        fn generate(ffmpeg: &std::ffi::OsStr, path: &std::path::Path, layout: &str, channels: usize, rate: u32) {
            let expr = (0..channels).map(|i| format!("if(eq(n\\,{})\\,0.5\\,0)", 100 + i * 100)).collect::<Vec<_>>().join("|");
            let source = format!("aevalsrc={expr}:s={rate}:d=0.05:c={layout}");
            let status = std::process::Command::new(ffmpeg)
                .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", &source, "-c:a", "pcm_f32le", "-y"])
                .arg(path).status().unwrap();
            assert!(status.success());
        }
        fn decode(path: &std::path::Path, expected_channels: i64) -> Vec<f32> {
            let mut decoder = Decoder::open(path.to_str().unwrap()).unwrap();
            let mut result = Vec::new();
            while let Some(frame) = decoder.next_frame().unwrap() {
                if let Frame::Audio { samples, .. } = frame {
                    assert_eq!(unsafe { redux_decode_info(decoder.handle, 19) }, expected_channels);
                    result.extend(samples);
                }
            }
            result
        }
        generate(&ffmpeg, &path, "5.1", 6, 48000);
        let audio = decode(&path, 6);
        assert_eq!(audio.len(), 2400 * 2);
        let k = 0.5 * std::f32::consts::FRAC_1_SQRT_2;
        let expected = [(0.5, 0.0), (0.0, 0.5), (k, k), (k, k), (k, 0.0), (0.0, k)];
        for (i, (left, right)) in expected.into_iter().enumerate() {
            let at = (100 + i * 100) * 2;
            assert!((audio[at] - left).abs() < 0.00001, "left channel {i}: {}", audio[at]);
            assert!((audio[at + 1] - right).abs() < 0.00001, "right channel {i}: {}", audio[at + 1]);
        }
        generate(&ffmpeg, &path, "7.1", 8, 48000);
        let audio = decode(&path, 8);
        let expected = [(0.5, 0.0), (0.0, 0.5), (k, k), (k, k), (k, 0.0), (0.0, k), (k, 0.0), (0.0, k)];
        for (i, (left, right)) in expected.into_iter().enumerate() {
            let at = (100 + i * 100) * 2;
            assert!((audio[at] - left).abs() < 0.00001, "7.1 left channel {i}");
            assert!((audio[at + 1] - right).abs() < 0.00001, "7.1 right channel {i}");
        }
        // Exercise resampling and its delayed tail before applying the Blood matrix.
        generate(&ffmpeg, &path, "5.1", 6, 44100);
        let actual = decode(&path, 6);
        let reference = std::process::Command::new(&ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-i"]).arg(&path)
            .args(["-ac", "6", "-ar", "48000", "-f", "f32le", "-"]).output().unwrap();
        assert!(reference.status.success());
        let multichannel: Vec<f32> = reference.stdout.chunks_exact(4)
            .map(|v| f32::from_le_bytes(v.try_into().unwrap())).collect();
        assert_eq!(actual.len() / 2, multichannel.len() / 6);
        let k = std::f32::consts::FRAC_1_SQRT_2;
        for (stereo, source) in actual.chunks_exact(2).zip(multichannel.chunks_exact(6)) {
            let left = source[0] + k * (source[2] + source[3] + source[4]);
            let right = source[1] + k * (source[2] + source[3] + source[5]);
            assert!((stereo[0] - left).abs() < 0.00001);
            assert!((stereo[1] - right).abs() < 0.00001);
        }
        // 6.1(front) contains FLC/FRC which the Blood matrix deliberately rejects.
        generate(&ffmpeg, &path, "6.1(front)", 7, 48000);
        let actual = decode(&path, 0);
        let reference = std::process::Command::new(&ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-i"]).arg(&path)
            .args(["-ac", "2", "-ar", "48000", "-f", "f32le", "-"]).output().unwrap();
        assert!(reference.status.success());
        let reference: Vec<f32> = reference.stdout.chunks_exact(4)
            .map(|v| f32::from_le_bytes(v.try_into().unwrap())).collect();
        assert_eq!(actual.len(), reference.len());
        for (a, b) in actual.iter().zip(reference.iter()) { assert!((a - b).abs() < 0.00001); }
        for (layout, channels) in [("mono", 1), ("stereo", 2)] {
            generate(&ffmpeg, &path, layout, channels, 48000);
            let actual = decode(&path, 0);
            let reference = std::process::Command::new(&ffmpeg)
                .args(["-hide_banner", "-loglevel", "error", "-i"]).arg(&path)
                .args(["-ac", "2", "-ar", "48000", "-f", "f32le", "-"]).output().unwrap();
            assert!(reference.status.success());
            let reference: Vec<f32> = reference.stdout.chunks_exact(4)
                .map(|v| f32::from_le_bytes(v.try_into().unwrap())).collect();
            assert_eq!(actual.len(), reference.len());
            for (a, b) in actual.iter().zip(reference.iter()) { assert!((a - b).abs() < 0.00001); }
        }
        fs::remove_file(path).unwrap();
    }
    #[test]
    #[ignore = "requires FFmpeg with AAC encoder"]
    fn multichannel_to_stereo_transition_drains_and_switches_mixer() {
        let ffmpeg = std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG");
        let dir = std::path::Path::new(".cache/blood-hwdecode/tests");
        fs::create_dir_all(dir).unwrap();
        let id = std::process::id();
        let a = dir.join(format!("transition-{id}-a.aac"));
        let b = dir.join(format!("transition-{id}-b.aac"));
        let joined = dir.join(format!("transition-{id}.aac"));
        for (path, source) in [(&a, "anullsrc=r=44100:cl=5.1:d=0.3"), (&b, "anullsrc=r=48000:cl=stereo:d=0.3")] {
            let status = std::process::Command::new(&ffmpeg)
                .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", source, "-c:a", "aac", "-f", "adts", "-y"])
                .arg(path).status().unwrap();
            assert!(status.success());
        }
        fs::write(&joined, [fs::read(&a).unwrap(), fs::read(&b).unwrap()].concat()).unwrap();
        let mut decoder = Decoder::open(joined.to_str().unwrap()).unwrap();
        let (mut multi, mut stereo) = (0, 0);
        while let Some(frame) = decoder.next_frame().unwrap() {
            if let Frame::Audio { samples, .. } = frame {
                assert!(samples.iter().all(|s| s.is_finite()));
                match unsafe { redux_decode_info(decoder.handle, 19) } {
                    6 => multi += samples.len(),
                    0 => stereo += samples.len(),
                    other => panic!("unexpected mixer channels: {other}"),
                }
            }
        }
        assert!(multi > 10000 && stereo > 10000, "multi={multi} stereo={stereo}");
        drop(decoder);
        for path in [a, b, joined] { fs::remove_file(path).unwrap(); }
    }
    /// Explicitly exercised with REDUX_TEST_FFMPEG and software decoding.
    #[test]
    #[ignore = "requires FFmpeg with MPEG-2 and MP2 encoders"]
    fn joined_ranges_match_vob_decode_and_seek() {
        let ffmpeg = std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG");
        let dir = std::path::Path::new(".cache/blood-hwdecode/tests");
        fs::create_dir_all(dir).unwrap();
        let id = std::process::id();
        let original = dir.join(format!("range-{id}.vob"));
        let a = dir.join(format!("range-{id}-a.vob"));
        let b = dir.join(format!("range-{id}-b.vob"));
        let status = std::process::Command::new(ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=size=320x240:rate=25:duration=2",
                "-f", "lavfi", "-i", "sine=frequency=800:sample_rate=48000:duration=2", "-c:v", "mpeg2video",
                "-g", "12", "-c:a", "mp2", "-f", "vob", "-y"])
            .arg(&original).status().unwrap();
        assert!(status.success());
        let source = fs::read(&original).unwrap();
        let split = source.len() / 2 + 17;
        let prefix = [0x5a; 13];
        let suffix = [0xa5; 23];
        fs::write(&a, [prefix.as_slice(), &source[..split], suffix.as_slice()].concat()).unwrap();
        fs::write(&b, [prefix.as_slice(), &source[split..], suffix.as_slice()].concat()).unwrap();
        let ranges = vec![
            (a.to_str().unwrap().to_owned(), prefix.len() as u64, split as u64),
            (b.to_str().unwrap().to_owned(), prefix.len() as u64, (source.len() - split) as u64),
        ];
        let cancel = Cancel::default();
        let mut direct = Decoder::open(original.to_str().unwrap()).unwrap();
        let mut joined = Decoder::open_ranges(&ranges, &cancel).unwrap();
        assert_eq!(direct.origin_ms(), joined.origin_ms());
        assert!(joined.origin_ms() > 0);
        fn collect(d: &mut Decoder, phase: &str) -> Vec<(i64, usize, u64)> {
            let mut frames = Vec::new();
            while let Some(frame) = d.next_frame().unwrap_or_else(|e| panic!("{phase}: {e}")) {
                match frame {
                    Frame::Video { timestamp_ms, bgra, .. } => frames.push((timestamp_ms, bgra.len(), bgra.iter().map(|b| u64::from(*b)).sum())),
                    Frame::Audio { timestamp_ms, samples } => frames.push((timestamp_ms, samples.len(), samples.iter().map(|v| u64::from(v.to_bits())).sum())),
                    _ => {}
                }
            }
            frames
        }
        let expected = collect(&mut direct, "direct");
        let actual = collect(&mut joined, "joined");
        assert!(expected.len() > 50);
        assert_eq!(expected, actual);
        direct.seek(1000).unwrap();
        joined.seek(1000).unwrap();
        let expected_after_seek = collect(&mut direct, "direct after seek");
        assert!(expected_after_seek.iter().any(|(_, len, _)| *len != 320 * 240 * 4), "audio did not resume after seek");
        assert_eq!(expected_after_seek, collect(&mut joined, "joined after seek"));
        drop((direct, joined));
        for path in [original, a, b] { fs::remove_file(path).unwrap(); }
    }
    /// Run explicitly with REDUX_TEST_FFMPEG set to the FFmpeg executable and
    /// REDUX_EXPECT_D3D11VA=1 on a machine with a usable D3D11VA H.264 decoder.
    #[test]
    #[ignore = "requires FFmpeg with libx264 and optionally a D3D11VA device"]
    fn h264_video_hardware_and_confirmed_keyframes() {
        let ffmpeg = std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG");
        let dir = std::path::Path::new(".cache/blood-hwdecode/tests");
        fs::create_dir_all(dir).unwrap();
        let path = dir.join(format!("h264-{}.mp4", std::process::id()));
        let status = std::process::Command::new(ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i",
                "testsrc2=size=320x240:rate=30:duration=2", "-c:v", "libx264", "-g", "15", "-y"])
            .arg(&path).status().unwrap();
        assert!(status.success());
        let mut decoder = Decoder::open(path.to_str().unwrap()).unwrap();
        assert!(!decoder.hardware_active());
        let expected = std::env::var("REDUX_EXPECT_D3D11VA").as_deref() == Ok("1");
        let mut timestamps = Vec::new();
        while let Some(frame) = decoder.next_frame().unwrap() {
            if let Frame::Video { timestamp_ms, bgra, .. } = frame {
                assert_eq!(bgra.len(), 320 * 240 * 4);
                assert_eq!(decoder.hardware_active(), expected);
                timestamps.push(timestamp_ms);
            }
        }
        assert_eq!(timestamps.len(), 60);
        assert!(timestamps.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(decoder.keyframes(), [0, 500, 1000, 1500]);
        decoder.seek(1000).unwrap();
        assert!(!decoder.hardware_active());
        assert!(decoder.next_frame().unwrap().is_some());
        assert_eq!(decoder.hardware_active(), expected);
        assert_eq!(decoder.keyframes(), [0, 500, 1000, 1500]);
        drop(decoder);
        let name = path.to_str().unwrap();
        let cancel = Cancel::default();
        assert_eq!(neighbor_keyframe(name, 0, 500, true, &cancel).unwrap(), Some(1000));
        assert_eq!(neighbor_keyframe(name, 0, 500, false, &cancel).unwrap(), Some(0));
        assert_eq!(neighbor_keyframe(name, 0, 750, true, &cancel).unwrap(), Some(1000));
        assert_eq!(neighbor_keyframe(name, 0, 750, false, &cancel).unwrap(), Some(500));
        assert_eq!(neighbor_keyframe(name, 0, 0, false, &cancel).unwrap(), None);
        assert_eq!(neighbor_keyframe(name, 0, 1500, true, &cancel).unwrap(), None);
        assert!(neighbor_keyframe(name, 10, 0, true, &cancel).is_err());
        let cancelled = Cancel::default();
        cancelled.cancel();
        assert!(neighbor_keyframe(name, 0, 0, true, &cancelled).unwrap_err().contains("cancelled"));
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn local_wav_decodes_drains_and_seeks() {
        let path = wav_fixture();
        let mut decoder = Decoder::open(path.to_str().unwrap()).unwrap();
        assert!(decoder.selected_track(TrackKind::Audio).is_some());
        assert_eq!(decoder.selected_track(TrackKind::Video), None);
        let mut samples = 0;
        while let Some(frame) = decoder.next_frame().unwrap() {
            if let Frame::Audio { samples: data, .. } = frame {
                assert_eq!(data.len() % 2, 0);
                samples += data.len();
            }
        }
        assert_eq!(samples, 9600);
        assert!(decoder.next_frame().unwrap().is_none());
        decoder.seek(0).unwrap();
        assert!(decoder.next_frame().unwrap().is_some());
        decoder.select_track(TrackKind::Audio, None).unwrap();
        assert_eq!(decoder.selected_track(TrackKind::Audio), None);
        drop(decoder);
        fs::remove_file(path).unwrap();
    }
    #[cfg(windows)]
    #[test]
    fn opens_windows_extended_length_path() {
        let path = wav_fixture();
        let extended = fs::canonicalize(&path).unwrap();
        let name = extended.to_str().unwrap();
        assert!(name.starts_with(r"\\?\"));
        let mut decoder = Decoder::open(name).unwrap();
        assert!(decoder.next_frame().unwrap().is_some());
        drop(decoder);
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn errors_include_protocol_and_open_diagnostics() {
        assert!(
            Decoder::open("ftp://example.invalid/x")
                .err()
                .unwrap()
                .contains("protocol")
        );
        assert!(Decoder::open("bad\0path").is_err());
        assert!(
            Decoder::open("nonexistent-media-file-91.wav")
                .err()
                .unwrap()
                .contains("open media")
        );
        let token = Cancel::default();
        token.cancel();
        assert!(
            Decoder::open_cancelable("nonexistent-media-file-91.wav", &token)
                .err()
                .unwrap()
                .contains("cancelled")
        );
    }
    #[test]
    fn cancellation_interrupts_stalled_http_open() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Cancel>();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (accepted_tx, accepted_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let server = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut buffer = [0; 1024];
            let _ = socket.read(&mut buffer);
            accepted_tx.send(()).unwrap();
            let _ = release_rx.recv_timeout(Duration::from_secs(5));
            let _ =
                socket.write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\n\r\n");
        });
        let cancel = Cancel::default();
        let worker_cancel = cancel.clone();
        let (result_tx, result_rx) = mpsc::channel();
        let worker = thread::spawn(move || {
            let result =
                Decoder::open_cancelable(&format!("http://{addr}/stall"), &worker_cancel).err();
            let _ = result_tx.send(result);
        });
        accepted_rx
            .recv_timeout(Duration::from_secs(3))
            .expect("HTTP request did not arrive");
        let start = Instant::now();
        cancel.cancel();
        let result = result_rx
            .recv_timeout(Duration::from_secs(3))
            .expect("cancellation did not interrupt open");
        assert!(result.unwrap().contains("cancelled"));
        assert!(start.elapsed() < Duration::from_secs(3));
        release_tx.send(()).unwrap();
        worker.join().unwrap();
        server.join().unwrap();
    }

    #[test]
    fn cancellation_interrupts_stalled_http_read() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (release_tx, release_rx) = mpsc::channel();
        let server = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut request = [0; 1024];
            let _ = socket.read(&mut request);
            let length = 96_000_000u32;
            let mut header = Vec::new();
            header.extend_from_slice(b"RIFF");
            header.extend_from_slice(&(36 + length).to_le_bytes());
            header.extend_from_slice(b"WAVEfmt ");
            header.extend_from_slice(&16u32.to_le_bytes());
            header.extend_from_slice(&1u16.to_le_bytes());
            header.extend_from_slice(&1u16.to_le_bytes());
            header.extend_from_slice(&48000u32.to_le_bytes());
            header.extend_from_slice(&96000u32.to_le_bytes());
            header.extend_from_slice(&2u16.to_le_bytes());
            header.extend_from_slice(&16u16.to_le_bytes());
            header.extend_from_slice(b"data");
            header.extend_from_slice(&length.to_le_bytes());
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\n\r\n",
                length + 44
            )
            .unwrap();
            socket.write_all(&header).unwrap();
            socket.write_all(&vec![0u8; 2_097_152]).unwrap();
            let _ = release_rx.recv_timeout(Duration::from_secs(8));
        });
        let cancel = Cancel::default();
        let worker_cancel = cancel.clone();
        let (started_tx, started_rx) = mpsc::channel();
        let (result_tx, result_rx) = mpsc::channel();
        let worker = thread::spawn(move || {
            let result = (|| {
                let mut decoder =
                    Decoder::open_cancelable(&format!("http://{addr}/audio.wav"), &worker_cancel)?;
                started_tx.send(()).unwrap();
                loop {
                    if decoder.next_frame()?.is_none() {
                        return Err("unexpected EOF".to_owned());
                    }
                }
            })();
            let _ = result_tx.send(result);
        });
        started_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("HTTP decoder did not open");
        thread::sleep(Duration::from_millis(200));
        cancel.cancel();
        let result: Result<(), String> = result_rx
            .recv_timeout(Duration::from_secs(3))
            .expect("cancellation did not interrupt read");
        assert!(result.unwrap_err().contains("cancelled"));
        release_tx.send(()).unwrap();
        worker.join().unwrap();
        server.join().unwrap();
    }
}
