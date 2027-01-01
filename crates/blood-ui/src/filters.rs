//! Snapshots and C ABI for the running Blood/FFmpeg graph.
use crate::decode::{Decoder, Metadata, TrackKind};
use std::{
    cell::RefCell,
    ffi::c_void,
    sync::{Mutex, OnceLock},
};

unsafe extern "C" {
    fn redux_filter_controls_id(data:*const u8, len:usize) -> i32;
    fn redux_filter_controls_node(id:i32) -> i32;
    fn redux_filter_controls_live_slot(id:i32) -> i32;
    fn redux_filter_controls_effective(id:i32, raw:i32, effective:i32) -> i32;
    fn redux_filter_controls_external_count(kind:i32, audio:i32, subtitles:i32, embedded:i32) -> i32;
    fn redux_filter_controls_session_active(id:i32, audio:i32, external:i32, subtitle:i32) -> i32;
    fn redux_filter_controls_enabled(id:i32, configured:i32, live_auto:i32) -> i32;
    fn redux_filter_controls_decide(id:i32, selected:i32, visible:i32, old:i32, current:i32, old_effective:i32, effective:i32, old_live:u32, live:u32, old_enabled:i32, enabled:i32, valid:i32, value:i32) -> i32;
    fn redux_filters_plan(
        kinds: *const i32,
        kinds_len: usize,
        ids: *const i32,
        ids_len: usize,
        video: i32,
        audio: i32,
        out: *mut i32,
        out_len: usize,
    ) -> i32;
    fn redux_filters_ordinal(
        kinds: *const i32,
        kinds_len: usize,
        ids: *const i32,
        ids_len: usize,
        kind: i32,
        selected: i32,
    ) -> i32;
    fn redux_filters_setting_valid(id: i32, value: i32) -> i32;
    fn redux_filters_setting_enabled(id: i32, normalization: i32, replaygain: i32) -> i32;
    fn redux_filters_setting_action(id: i32, old: i32, value: i32, normalization: i32, replaygain: i32) -> i32;
    fn redux_filters_plan_v2(kinds: *const i32, kinds_len: usize, ids: *const i32, ids_len: usize,
        video: i32, audio: i32, subtitle_active: i32, external_audio: i32, out: *mut i32, out_len: usize) -> i32;
    fn redux_filters_choice(kinds: *const i32, kinds_len: usize, ids: *const i32, ids_len: usize,
        kind: i32, choice: i32, external: i32) -> i32;
    fn redux_filters_selected_choice(kinds:*const i32,kinds_len:usize,ids:*const i32,ids_len:usize,
        kind:i32,selected:i32,external_index:i32,subtitle_index:i32)->i32;
    fn redux_filters_pins(node:i32,video:i32,audio:i32,subtitle:i32,out:*mut i32,cap:usize)->i32;
    fn redux_filters_source_audio_pin(embedded:i32,external:i32)->i32;
    fn redux_filters_audio_pin_text(encoded:i32,out:*mut u8,cap:usize)->u64;
    fn redux_filters_pin_descriptor(pin:i32,out:*mut i32,cap:usize)->i32;
    fn redux_filters_pin_name(pin:i32,out:*mut u8,cap:usize)->u64;
    fn redux_filters_embedded_subtitle(kinds:*const i32,kinds_len:usize,ids:*const i32,ids_len:usize,selected:i32,index:i32)->i32;
    fn redux_filters_pin_peer_v2(pin:i32,external:i32,embedded:i32,subtitle:i32,encoded:i32)->i32;
    fn redux_filters_snapshot_current(old:*const i64,old_len:usize,current:*const i64,current_len:usize, source:i32,external:i32,splitter:i32,native_audio:i32,session:i32)->i32;
    fn redux_filters_property(node:i32, row:i32)->i32;
    fn redux_filters_setting_text(kind:i32, value:i32, out:*mut u8, cap:usize)->u64;
    fn redux_filters_setting_choice_text(id:i32, choice:i32, out:*mut u8, cap:usize)->u64;
    fn redux_filters_track_text(kind:i32, ordinal:i32, id:i32, codec:*const u8, codec_len:usize,
        language:*const u8, language_len:usize, title:*const u8, title_len:usize, out:*mut u8, cap:usize)->u64;
    fn redux_filters_source_text(input:*const u8, len:usize, out:*mut u8, cap:usize)->u64;
    fn redux_filters_route_text(format:*const u8, len:usize, direct:i32, out:*mut u8, cap:usize)->u64;
    fn redux_filters_node_text(node:i32,track:*const u8,track_len:usize,native:*const u8,native_len:usize,
        external:i32,acceleration:i32,out:*mut u8,cap:usize)->u64;
    fn redux_filters_stream_rows(kinds:*const i32,kinds_len:usize,ids:*const i32,ids_len:usize,video:i32,audio:i32,subtitle:i32,out:*mut i32,out_len:usize)->i32;
    fn redux_filters_metadata_fields(duration:i64,width:i64,height:i64,sar_n:i64,sar_d:i64,fps_n:i64,fps_d:i64,fps:f64,video:i32)->i32;
    fn redux_filters_video_dimensions(format:*const i64,format_len:usize,out:*mut u8,cap:usize)->u64;
    fn redux_filters_media_detail(kind:i32,label:*const u8,label_len:usize,codec:*const u8,codec_len:usize,format:*const i64,format_len:usize,out:*mut u8,cap:usize)->u64;
    fn redux_filters_metadata_text(mode:i32, a:i64, b:i64, rate:f64, tail:*const u8, len:usize, out:*mut u8, cap:usize)->u64;
    fn redux_filters_line_text(label:*const u8,label_len:usize,value:*const u8,value_len:usize,out:*mut u8,cap:usize)->u64;
    fn redux_filters_size_text(size:u64,out:*mut u8,cap:usize)->u64;
    fn redux_filters_resource_text(name:*const u8,name_len:usize,mime:*const u8,mime_len:usize,size:u64,out:*mut u8,cap:usize)->u64;
    fn redux_filters_stream_action(id:i32, old:i32, value:i32, active:i32)->i32;
    fn redux_filters_update_action(id:i32, replaygain:i32)->i32;
    fn redux_filters_scalar(id:i32, value:i32)->f32;
    fn redux_filters_output_text(codec:i32,out:*mut u8,cap:usize)->u64;
    fn redux_filters_parse_value(kind:i32,input:*const u8,len:usize,out:*mut i32,out_len:usize)->i32;
}
#[repr(C)]
pub struct FilterInfo {
    name: *const u16,
    clsid: *const u16,
    family: *const u16,
    owned: i32,
    properties: i32,
}
#[repr(C)]
pub struct RowInfo {
    id: *const u16,
    group: *const u16,
    name: *const u16,
    help: *const u16,
    disabled: *const u16,
    value: *const u16,
    factory: *const u16,
    kind: i32,
    count: i32,
}
#[derive(Clone)]
struct Node {
    code: i32,
    name: Vec<u16>,
    id: Vec<u16>,
    family: Vec<u16>,
}
#[derive(Clone)]
struct Row {
    id: Vec<u16>,
    group: Vec<u16>,
    name: Vec<u16>,
    help: Vec<u16>,
    disabled: Vec<u16>,
    value: Vec<u16>,
    factory: Vec<u16>,
    kind: i32,
    choices: Vec<Vec<u16>>,
}
#[derive(Clone, Default)]
struct Context {
    splitter: Option<&'static str>,
    direct_reader: bool,
    native_audio: Option<&'static str>,
    probe: Option<String>,
    hardware: bool,
    video_observed: bool,
    rendered: u64,
    dropped: u64,
    audio_frames: u64,
    encoded_codec: Option<crate::bitstream::Codec>,
    encoded_frames: u64,
    subtitle_selected: Option<usize>,
    subtitle_count: usize,
    subtitle_generation: u64,
    subtitle_delay: i32,
    audio_delay: i32,
    audio_shift: bool,
    external_audio: Vec<String>,
    selected_external: Option<usize>,
    details: std::sync::Arc<crate::container::Details>,
}
#[derive(Clone)]
struct Graph {
    source: String,
    generation: i64,
    metadata: Metadata,
    video: i32,
    audio: i32,
    subtitle: i32,
    context: Context,
    nodes: Vec<Node>,
    selected: Option<usize>,
    rows: Vec<Row>,
    settings_snapshot: Vec<SettingSnapshot>,
}
#[derive(Clone, Copy)]
struct SettingSnapshot { id:i32, raw:i32, effective:i32, live:u32, enabled:i32 }
thread_local! {
    static GRAPH: RefCell<Option<Graph>> = const { RefCell::new(None) };
    static ERROR: RefCell<Vec<u16>> = RefCell::new(wide("No active graph."));
}
fn wide(s: &str) -> Vec<u16> {
    crate::wide(&s.replace('\0', "�"))
}
fn error(s: &str) {
    ERROR.with(|e| *e.borrow_mut() = wide(s));
}
fn kind(k: TrackKind) -> i32 {
    match k {
        TrackKind::Video => 1,
        TrackKind::Audio => 2,
        TrackKind::Subtitle => 3,
    }
}
fn ids(m: &Metadata) -> (Vec<i32>, Vec<i32>) {
    (
        m.tracks.iter().map(|t| kind(t.kind)).collect(),
        m.tracks.iter().map(|t| t.stream_index).collect(),
    )
}
fn ordinal(m: &Metadata, k: TrackKind, id: i32) -> i32 {
    let (kinds, ids) = ids(m);
    unsafe {
        redux_filters_ordinal(
            kinds.as_ptr(),
            kinds.len(),
            ids.as_ptr(),
            ids.len(),
            kind(k),
            id,
        )
    }
}
fn blood_text(call: impl Fn(*mut u8, usize) -> u64) -> Option<String> {
    let needed = usize::try_from(call(std::ptr::null_mut(), 0)).ok()?;
    if needed > 1024 * 1024 { return None; }
    let mut bytes = vec![0; needed];
    if call(bytes.as_mut_ptr(), bytes.len()) != needed as u64 { return None; }
    String::from_utf8(bytes).ok()
}
fn metadata_text(mode:i32, a:i64, b:i64, rate:f64, tail:&str) -> String {
    blood_text(|out, cap| unsafe { redux_filters_metadata_text(mode,a,b,rate,tail.as_ptr(),tail.len(),out,cap) }).unwrap_or_default()
}
fn count_text(value:u64)->String {
    i64::try_from(value).ok().map(|n| metadata_text(8,n,0,0.0,"")).unwrap_or_else(|| value.to_string())
}
fn output_text(codec:Option<crate::bitstream::Codec>)->String {
    let id=codec.map_or(0, |c| c as i32);
    blood_text(|out,cap| unsafe { redux_filters_output_text(id,out,cap) }).unwrap_or_else(|| "Output status unavailable".into())
}
fn line_text(label:&str,value:&str)->String {
    blood_text(|out,cap| unsafe { redux_filters_line_text(label.as_ptr(),label.len(),value.as_ptr(),value.len(),out,cap) }).unwrap_or_default()
}
fn size_text(value:u64)->String {
    blood_text(|out,cap| unsafe { redux_filters_size_text(value,out,cap) }).unwrap_or_default()
}
fn resource_text(name:&str,mime:&str,size:u64)->String {
    blood_text(|out,cap| unsafe { redux_filters_resource_text(name.as_ptr(),name.len(),mime.as_ptr(),mime.len(),size,out,cap) }).unwrap_or_default()
}
fn track_label(m: &Metadata, k: TrackKind, index: i32) -> Option<String> {
    let t = m
        .tracks
        .iter()
        .find(|t| t.kind == k && t.stream_index == index)?;
    let language = t.language.as_deref().unwrap_or("").as_bytes();
    let title = t.title.as_deref().unwrap_or("").as_bytes();
    blood_text(|out, cap| unsafe { redux_filters_track_text(kind(k), ordinal(m,k,index), index,
        t.codec.as_ptr(), t.codec.len(), language.as_ptr(), language.len(), title.as_ptr(), title.len(), out, cap) })
}
// Avoid exposing URL credentials and signed query parameters in user-visible reports.
fn media_detail(t:&crate::decode::Track, label:&str)->String {
    blood_text(|out,cap| unsafe { redux_filters_media_detail(kind(t.kind),label.as_ptr(),label.len(),t.codec.as_ptr(),t.codec.len(),t.format.as_ptr(),t.format.len(),out,cap) }).unwrap_or_default()
}
fn track_detail(m:&Metadata,k:TrackKind,index:i32)->Option<String> {
    let track=m.tracks.iter().find(|t|t.kind==k && t.stream_index==index)?;
    Some(media_detail(track,&track_label(m,k,index)?))
}
fn video_dimensions(m:&Metadata,index:i32)->Option<String> {
    let track=m.tracks.iter().find(|t| t.kind==TrackKind::Video && t.stream_index==index)?;
    blood_text(|out,cap| unsafe { redux_filters_video_dimensions(track.format.as_ptr(),track.format.len(),out,cap) }).filter(|v|!v.is_empty())
}
fn display_source(source: &str) -> String {
    blood_text(|out, cap| unsafe { redux_filters_source_text(source.as_ptr(), source.len(), out, cap) })
        .unwrap_or_else(|| "Source unavailable".into())
}
fn node(code: i32, name: String, family: &str) -> Node {
    Node {
        code,
        name: wide(&name),
        id: wide(&metadata_text(13,i64::from(code),0,0.0,"")),
        family: wide(family),
    }
}
fn source_label(context: &Context) -> String {
    let format = context.splitter.unwrap_or("");
    blood_text(|out, cap| unsafe { redux_filters_route_text(format.as_ptr(), format.len(), i32::from(context.direct_reader), out, cap) })
        .unwrap_or_else(|| "Source unavailable".into())
}
fn node_text(code:i32, track:&str, context:&Context)->String {
    let native=context.native_audio.unwrap_or("");
    let acceleration=if context.hardware { 2 } else if context.video_observed { 1 } else { 0 };
    blood_text(|out,cap| unsafe { redux_filters_node_text(code,track.as_ptr(),track.len(),native.as_ptr(),native.len(),
        i32::from(context.selected_external.is_some()),acceleration,out,cap) }).unwrap_or_default()
}
fn build_graph(source: String, metadata: Metadata, video: i32, audio: i32, subtitle: i32, context: Context) -> Graph {
    let (kinds, ids) = ids(&metadata);
    let mut plan = [0; 6];
    let count = unsafe {
        redux_filters_plan_v2(
            kinds.as_ptr(),
            kinds.len(),
            ids.as_ptr(),
            ids.len(),
            video,
            audio,
            i32::from(context.subtitle_selected.is_some()),
            i32::from(context.selected_external.is_some()),
            plan.as_mut_ptr(),
            plan.len(),
        )
    }
    .clamp(0, 6) as usize;
    let nodes = plan[..count]
        .iter()
        .filter_map(|code| {
            Some(match *code {
                1 => node(1, source_label(&context), "Media source"),
                2 => node(
                    2,
                    node_text(2,&track_label(&metadata, TrackKind::Video, video)?,&context),
                    "Video decoder",
                ),
                3 => node(
                    3,
                    node_text(3,&if context.selected_external.is_some() { String::new() } else { track_label(&metadata, TrackKind::Audio, audio)? },&context),
                    "Audio decoder",
                ),
                4 => node(4, node_text(4,"",&context), "Video processing"),
                5 => node(5, node_text(5,"",&context), "Audio processing"),
                6 => node(6, node_text(6,"",&context), "Subtitle renderer"),
                _ => return None,
            })
        })
        .collect();
    Graph {
        source,
        generation: 0,
        metadata,
        video,
        audio,
        subtitle,
        context,
        nodes,
        selected: None,
        rows: Vec::new(),
        settings_snapshot: Vec::new(),
    }
}
fn current() -> Option<Graph> {
    let (source, metadata, state, context) = crate::with_player(|p| (
        p.source.clone(), p.metadata.clone(), *p.transport.state(), Context {
            splitter: p.splitter, direct_reader: p.direct_reader, native_audio: p.native_audio, probe: p.probe.clone(), hardware: p.hardware,
            video_observed: p.presented.is_some() || p.rendered > 0,
            rendered: p.rendered, dropped: p.dropped, audio_frames: p.audio_frames,
            encoded_codec: p.encoded_codec, encoded_frames: p.encoded_frames,
            subtitle_selected: p.subtitles.selected_index(), subtitle_count: p.subtitles.track_count(),
            subtitle_generation: p.subtitles.selection_generation(), subtitle_delay: p.subtitles.delay_ms(),
            audio_delay: p.audio_delay, audio_shift: p.audio_shift,
            external_audio: p.external_audio.clone(), selected_external: p.selected_external,
            details: p.details.clone(),
        }
    ));
    let metadata = metadata?;
    let mut graph = build_graph(
        source,
        metadata,
        i32::try_from(state.video).unwrap_or(-1),
        i32::try_from(state.audio).unwrap_or(-1),
        i32::try_from(state.subtitle).unwrap_or(-1),
        context,
    );
    graph.generation = state.generation;
    if graph.nodes.is_empty() {
        crate::set_error("Could not build the active graph snapshot.");
        return None;
    }
    Some(graph)
}
fn graph_identity(g:&Graph) -> [i64;14] {
    [g.generation, i64::from(g.video), i64::from(g.audio), i64::from(g.subtitle),
        g.context.subtitle_selected.and_then(|v| i64::try_from(v).ok()).unwrap_or(-1),
        i64::try_from(g.context.subtitle_count).unwrap_or(-2), g.context.subtitle_generation as i64,
        g.context.selected_external.and_then(|v| i64::try_from(v).ok()).unwrap_or(-1),
        i64::from(g.context.direct_reader), i64::from(g.context.hardware),
        i64::from(g.context.encoded_codec.map_or(0, |c| c as i32)),
        i64::from(g.context.audio_delay), i64::from(g.context.audio_shift), i64::from(g.context.subtitle_delay)]
}
fn compare_identity(old:&Graph, values:&[i64;14], source:bool, external:bool, splitter:bool, native_audio:bool, session:bool)->bool {
    let before=graph_identity(old);
    unsafe { redux_filters_snapshot_current(before.as_ptr(),before.len(),values.as_ptr(),values.len(),
        i32::from(source),i32::from(external),i32::from(splitter),i32::from(native_audio),i32::from(session)) == 1 }
}
fn graph_matches(old:&Graph, new:&Graph)->bool {
    compare_identity(old,&graph_identity(new),old.source==new.source,old.context.external_audio==new.context.external_audio,
        old.context.splitter==new.context.splitter,old.context.native_audio==new.context.native_audio,false)
}
// Check against the player without holding the snapshot borrow across callbacks.
fn snapshot_is_current() -> bool {
    let fresh = current();
    let same = GRAPH.with(|slot| match (slot.borrow().as_ref(), fresh.as_ref()) {
        (Some(old), Some(new)) => graph_matches(old, new),
        _ => false,
    });
    if !same { error("Playback changed. Refresh the filter list."); }
    same
}
struct Setting {
    id: &'static str,
    key: &'static str,
    number: i32,
    name: &'static str,
    help: &'static str,
    default: i32,
    kind: i32,
}
const VIDEO_DECODER: &[Setting] = &[
    Setting { id: "video.hwdecode", key: "video_hwdecode", number: 8, name: "Hardware decoding",
        help: "Allow D3D11VA for the next eligible media open; fallback remains available.", default: 1, kind: 0 },
    Setting { id: "video.deinterlace", key: "video_deinterlace", number: 9, name: "Deinterlacing",
        help: "Off, automatic or bob. Applies when the next decoder opens.", default: 0, kind: 2 },
];
const VIDEO: &[Setting] = &[
    Setting {
        id: "video.brightness",
        key: "video_brightness",
        number: 4,
        name: "Brightness",
        help: "Brightness offset, percent.",
        default: 0,
        kind: 1,
    },
    Setting {
        id: "video.contrast",
        key: "video_contrast",
        number: 5,
        name: "Contrast",
        help: "Contrast in percent.",
        default: 100,
        kind: 1,
    },
    Setting {
        id: "video.saturation",
        key: "video_saturation",
        number: 6,
        name: "Saturation",
        help: "Saturation in percent.",
        default: 100,
        kind: 1,
    },
    Setting {
        id: "video.hue",
        key: "video_hue",
        number: 7,
        name: "Hue",
        help: "Hue in degrees.",
        default: 0,
        kind: 1,
    },
    Setting { id: "video.prefetch", key: "video_prefetch_frames", number: 12, name: "Video buffer (frames)",
        help: "Maximum queued decoded video frames, 1–8.", default: 8, kind: 1 },
    Setting { id: "video.scaler", key: "video_scaler", number: 15, name: "Video scaling",
        help: "Select the frame scaling filter used by the presenter.", default: 0, kind: 2 },
];
const AUDIO: &[Setting] = &[
    Setting {
        id: "audio.gain",
        key: "audio_gain_cdb",
        number: 1,
        name: "Gain",
        help: "Audio gain in decibels.",
        default: 0,
        kind: 4,
    },
    Setting {
        id: "audio.balance",
        key: "nBalance",
        number: 2,
        name: "Balance",
        help: "Stereo balance from -100 to 100.",
        default: 0,
        kind: 1,
    },
    Setting {
        id: "audio.auto",
        key: "bAudioAutoVolumeControl",
        number: 3,
        name: "Auto volume",
        help: "Enable automatic volume control.",
        default: 0,
        kind: 0,
    },
    Setting { id: "audio.normalization", key: "audio_norm_limit", number: 10, name: "Normalization target (%)",
        help: "Peak target when automatic volume is enabled, 1–100%.", default: 75, kind: 1 },
    Setting { id: "audio.prefetch", key: "audio_prefetch_ms", number: 11, name: "Audio buffer (ms)",
        help: "Target queued audio duration, 20–250 ms.", default: 150, kind: 1 },
    Setting { id: "audio.replaygain", key: "audio_replaygain", number: 13, name: "ReplayGain",
        help: "Apply track or album ReplayGain tags when present.", default: 0, kind: 2 },
    Setting { id: "audio.replaygain_preamp", key: "audio_replaygain_preamp_cdb", number: 14, name: "ReplayGain preamp (dB)",
        help: "ReplayGain preamp from -20 to 20 dB.", default: 0, kind: 4 },
];
fn defs(code: i32) -> Vec<&'static Setting> {
    let mut result = Vec::new();
    for row in 0..32 {
        let number = unsafe { redux_filters_property(code, row) };
        if number == 0 { break; }
        if let Some(def) = VIDEO_DECODER.iter().chain(VIDEO).chain(AUDIO).find(|d| d.number == number) {
            result.push(def);
        }
    }
    result
}
fn setting_choices(number: i32) -> Vec<Vec<u16>> {
    let mut result = Vec::new();
    for choice in 0..32 {
        let text = blood_text(|out, cap| unsafe { redux_filters_setting_choice_text(number, choice, out, cap) }).unwrap_or_default();
        if text.is_empty() { break; }
        result.push(wide(&text));
    }
    result
}
fn value_text(d: &Setting, v: i32) -> String {
    blood_text(|out, cap| unsafe { redux_filters_setting_text(d.kind, v, out, cap) }).unwrap_or_default()
}
fn control_id(id:&str) -> i32 { unsafe { redux_filter_controls_id(id.as_ptr(),id.len()) } }
fn effective(d:&Setting, raw:i32) -> i32 {
    unsafe { redux_filter_controls_effective(d.number,raw,crate::settings::output_value(d.key,d.default)) }
}
fn live_values() -> [u32;8] {
    crate::with_player(|p| [p.audio.gain_db.to_bits(),p.audio.balance.to_bits(),u32::from(p.audio.auto_gain),p.audio.target_peak.to_bits(),p.video.brightness.to_bits(),p.video.contrast.to_bits(),p.video.saturation.to_bits(),p.video.hue.to_bits()])
}
fn live_for(id:i32, live:&[u32;8]) -> u32 {
    usize::try_from(unsafe { redux_filter_controls_live_slot(id) }).ok().and_then(|i|live.get(i)).copied().unwrap_or(0)
}
fn capture_settings(code:i32) -> Vec<SettingSnapshot> {
    let live=live_values();
    let normalize=crate::settings::output_value("bAudioAutoVolumeControl",0);
    let replaygain=crate::settings::output_value("audio_replaygain",0);
    defs(code).into_iter().map(|d| {
        let raw=crate::settings::get(d.key,d.default);
        SettingSnapshot { id:d.number,raw,effective:effective(d,raw),live:live_for(d.number,&live),enabled:setting_enabled(d.number,normalize,replaygain,live[2]) }
    }).collect()
}
fn setting_enabled(id:i32, normalization:i32, replaygain:i32, live_auto:u32) -> i32 {
    unsafe { redux_filter_controls_enabled(id,redux_filters_setting_enabled(id,normalization,replaygain),live_auto as i32) }
}
fn parse_value(kind:i32, text:&str)->Option<i32> {
    let mut out=0;
    (unsafe { redux_filters_parse_value(kind,text.as_ptr(),text.len(),&mut out,1) } == 1).then_some(out)
}
fn information(id: &str, group: &str, name: &str, value: String) -> Row {
    Row { id: wide(id), group: wide(group), name: wide(name), help: wide("Snapshot at graph refresh."),
        disabled: wide("Read only"), value: wide(&value), factory: wide(""), kind: 3, choices: Vec::new() }
}
fn session_row(id: &str, group: &str, name: &str, help: &str, value: i32, kind: i32) -> Row {
    let formatted = blood_text(|out, cap| unsafe { redux_filters_setting_text(1, value, out, cap) }).unwrap_or_default();
    Row { id: wide(id), group: wide(group), name: wide(name), help: wide(help), disabled: wide(""),
        value: wide(&formatted), factory: wide("0"), kind, choices: Vec::new() }
}
fn external_count(g:&Graph, kind_id:i32, embedded:usize) -> Option<i32> {
    let audio=i32::try_from(g.context.external_audio.len()).ok()?;
    let subtitles=i32::try_from(g.context.subtitle_count).ok()?;
    let embedded=i32::try_from(embedded).ok()?;
    let result=unsafe{redux_filter_controls_external_count(kind_id,audio,subtitles,embedded)};
    (result>=0).then_some(result)
}
fn stream_choice(g: &Graph, k: TrackKind) -> Option<Row> {
    let embedded: Vec<_> = g.metadata.tracks.iter().filter(|t| t.kind == k).collect();
    let external = usize::try_from(external_count(g,kind(k),embedded.len())?).ok()?;
    if embedded.is_empty() && external == 0 { return None; }
    let mut choices = vec![wide("Off")];
    choices.extend(embedded.iter().map(|t| wide(&track_label(&g.metadata, k, t.stream_index).unwrap_or_default())));
    match k {
        TrackKind::Audio => choices.extend(g.context.external_audio.iter().map(|s| wide(&format!("External audio · {}", display_source(s))))),
        TrackKind::Subtitle => choices.extend((0..external).map(|i| wide(&metadata_text(11,i64::try_from(i).unwrap_or(i64::MAX - 1) + 1,0,0.0,"")))),
        TrackKind::Video => {}
    }
    let selected = match k { TrackKind::Video => g.video, TrackKind::Audio => g.audio, TrackKind::Subtitle => g.subtitle };
    let external_index = g.context.selected_external.map(i32::try_from).transpose().ok()?.unwrap_or(-1);
    let subtitle_index = g.context.subtitle_selected.map(i32::try_from).transpose().ok()?.unwrap_or(-1);
    let (kinds, ids) = ids(&g.metadata);
    let value = unsafe { redux_filters_selected_choice(kinds.as_ptr(), kinds.len(), ids.as_ptr(), ids.len(), kind(k), selected, external_index, subtitle_index) };
    if value < 0 || value as usize >= choices.len() { return None; }
    let (id, name) = match k { TrackKind::Video => ("stream.video", "Video"), TrackKind::Audio => ("stream.audio", "Audio"), TrackKind::Subtitle => ("stream.subtitle", "Subtitle") };
    Some(Row { id: wide(id), group: wide("Streams"), name: wide(name),
        help: wide("Switch the active stream. Changes reset buffered playback."), disabled: wide(""),
        value: wide(&metadata_text(8,i64::from(value),0,0.0,"")), factory: wide("0"), kind: 2, choices })
}
fn rows(g: &Graph, code: i32) -> Vec<Row> {
    let normalization = crate::settings::output_value("bAudioAutoVolumeControl", 0);
    let replaygain = crate::settings::output_value("audio_replaygain", 0);
    let live = live_values();
    let mut rows: Vec<Row> = defs(code)
        .into_iter()
        .map(|d| Row {
            id: wide(d.id),
            group: wide(if code == 2 || code == 4 { "Video" } else { "Audio" }),
            name: wide(d.name),
            help: wide(d.help),
            disabled: wide(if setting_enabled(d.number,normalization,replaygain,live[2]) != 0 { "" }
                else if d.number == 10 { "Enable automatic volume first." }
                else if d.number == 14 { "Enable ReplayGain first." } else { "Unavailable." }),
            value: wide(&value_text(d, crate::settings::get(d.key, d.default))),
            factory: wide(&value_text(d, d.default)),
            kind: d.kind,
            choices: setting_choices(d.number),
        })
        .collect();
    match code {
        1 => {
            for k in [TrackKind::Video, TrackKind::Audio, TrackKind::Subtitle] {
                if let Some(row) = stream_choice(g, k) { rows.push(row); }
            }
            if let Some(probe) = &g.context.probe { rows.push(information("source.container", "Source", "Container", probe.clone())); }
            rows.push(information("source.live", "Source", "Live status", "Unavailable from filter snapshot".into()));
        }
        2 => {
            rows.push(information("video.decoder", "Decoder", "Acceleration", if g.context.hardware { "D3D11VA (last reported)" } else if g.context.video_observed { "Software (last reported)" } else { "Pending first video frame" }.into()));
            rows.push(information("video.codec", "Decoder", "Input", track_detail(&g.metadata, TrackKind::Video, g.video).unwrap_or_default()));
            if let Some(size)=video_dimensions(&g.metadata,g.video) {
                rows.push(information("video.size", "Decoder", "Source dimensions", size));
            }
        }
        3 => { rows.push(information("audio.source", "Decoder", "Input", if let Some(i) = g.context.selected_external {
            g.context.external_audio.get(i).map(|s| display_source(s)).unwrap_or_else(|| "External audio".into())
        } else { track_detail(&g.metadata, TrackKind::Audio, g.audio).unwrap_or_default() }));
            rows.push(information("audio.decoder", "Decoder", "Implementation", if g.context.selected_external.is_some() { "External decoder (implementation unavailable)".into() }
                else { metadata_text(10,0,0,0.0,g.context.native_audio.unwrap_or("FFmpeg")) }));
        }
        4 => {
            rows.push(information("video.presentation", "Presentation", "Video output", "GPUI RenderImage; surface status is not reported".into()));
            rows.push(information("stats.presented", "Video statistics", "Frames selected for presentation", count_text(g.context.rendered)));
            rows.push(information("stats.dropped", "Video statistics", "Dropped frames", count_text(g.context.dropped)));
        }
        5 => {
            rows.push(session_row("session.audio_delay", "Audio stream", "Audio delay (ms)",
                "Session delay; applies to newly queued audio while audio shift is enabled.", g.context.audio_delay, 1));
            rows.push(session_row("session.audio_shift", "Audio stream", "Enable audio shift",
                "Apply the session audio delay to newly queued audio.", i32::from(g.context.audio_shift), 0));
            rows.push(information("audio.output", "Audio output", "Route", output_text(g.context.encoded_codec)));
            rows.push(information("audio.clock", "Audio output", "Device clock", "Unavailable from filter snapshot".into()));
            rows.push(information("stats.audio", "Audio statistics", "PCM frames submitted", count_text(g.context.audio_frames)));
            rows.push(information("stats.encoded", "Audio statistics", "Encoded input units accepted (48 kHz)", count_text(g.context.encoded_frames)));
        }
        6 => {
            rows.push(session_row("session.subtitle_delay", "Subtitle stream", "Subtitle delay (ms)",
                "Session delay for the active subtitle renderer.", g.context.subtitle_delay, 1));
            rows.push(information("subtitle.selection", "Subtitles", "Selected track", match g.context.subtitle_selected {
                Some(i) => i.checked_add(1).and_then(|n| i64::try_from(n).ok()).map(|n| metadata_text(9,n,0,0.0,"")).unwrap_or_else(|| "Track unavailable".into()), None => "Off".into()
            }));
        }
        _ => {}
    }
    rows
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_active_open() -> i32 {
    match current() {
        Some(g) => {
            let n = g.nodes.len() as i32;
            GRAPH.with(|s| *s.borrow_mut() = Some(g));
            n
        }
        None => {
            GRAPH.with(|s| *s.borrow_mut() = None);
            let detail = crate::ERROR.with_borrow(|s| safe_text(s, 2048));
            if detail.is_empty() { error("No media is open."); }
            else { error(&format!("No active graph: {detail}")); }
            -1
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_active_filter(index: i32, out: *mut FilterInfo) -> i32 {
    if out.is_null() {
        error("Missing graph entry destination.");
        return 0;
    }
    if !snapshot_is_current() { return 0; }
    GRAPH.with(|g| {
        let g = g.borrow();
        let Some(node) = g
            .as_ref()
            .and_then(|g| usize::try_from(index).ok().and_then(|i| g.nodes.get(i)))
        else {
            error("The graph entry is unavailable.");
            return 0;
        };
        unsafe {
            *out = FilterInfo {
                name: node.name.as_ptr(),
                clsid: node.id.as_ptr(),
                family: node.family.as_ptr(),
                owned: 1,
                properties: 0,
            }
        };
        1
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_active_select(index: i32) -> i32 {
    if !snapshot_is_current() { return -1; }
    GRAPH.with(|g| {
        let mut g = g.borrow_mut();
        let Some(g) = g.as_mut() else {
            error("No active graph snapshot. Refresh the graph.");
            return -1;
        };
        let Some((index, node)) = usize::try_from(index)
            .ok()
            .and_then(|i| g.nodes.get(i).map(|n| (i, n)))
        else {
            error("The graph entry is unavailable.");
            return -1;
        };
        let code = node.code;
        g.selected = Some(index);
        g.rows = rows(g, code);
        g.settings_snapshot = capture_settings(code);
        g.rows.len() as i32
    })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_active_row(index: i32, out: *mut RowInfo) -> i32 {
    if out.is_null() {
        error("Missing setting destination.");
        return 0;
    }
    if !snapshot_is_current() { return 0; }
    GRAPH.with(|g| {
        let g = g.borrow();
        let Some(row) = g
            .as_ref()
            .and_then(|g| usize::try_from(index).ok().and_then(|i| g.rows.get(i)))
        else {
            error("The setting is unavailable.");
            return 0;
        };
        unsafe {
            *out = RowInfo {
                id: row.id.as_ptr(),
                group: row.group.as_ptr(),
                name: row.name.as_ptr(),
                help: row.help.as_ptr(),
                disabled: row.disabled.as_ptr(),
                value: row.value.as_ptr(),
                factory: row.factory.as_ptr(),
                kind: row.kind,
                count: row.choices.len().min(i32::MAX as usize) as i32,
            }
        };
        1
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_active_choice(row: i32, choice: i32) -> *const u16 {
    if !snapshot_is_current() { return std::ptr::null(); }
    let result = GRAPH.with(|g| g.borrow().as_ref()
        .and_then(|g| usize::try_from(row).ok().and_then(|i| g.rows.get(i)))
        .and_then(|r| usize::try_from(choice).ok().and_then(|i| r.choices.get(i)))
        .map_or(std::ptr::null(), |s| s.as_ptr()));
    if result.is_null() { error("The stream choice is unavailable."); }
    result
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_active_set(id: *const u16, value: *const u16) -> i32 {
    if id.is_null() || value.is_null() {
        error("Missing setting or value.");
        return 0;
    }
    let id = unsafe { crate::wide_string(id) };
    let value = unsafe { crate::wide_string(value) };
    let fresh = current();
    let same_graph = GRAPH.with(|slot| match (slot.borrow().as_ref(), fresh.as_ref()) {
        (Some(old), Some(new)) => graph_matches(old, new),
        _ => false,
    });
    if !same_graph {
        error("The active graph changed. Refresh before applying settings.");
        return 0;
    }
    let selected = GRAPH.with(|g| {
        g.borrow()
            .as_ref()
            .and_then(|g| g.selected.and_then(|i| g.nodes.get(i)).map(|n| n.code))
    });
    let control = control_id(&id);
    if (101..=103).contains(&control) {
        let k = match control {
            101 => TrackKind::Video,
            102 => TrackKind::Audio,
            103 => TrackKind::Subtitle,
            _ => unreachable!(),
        };
        let Some(snapshot) = GRAPH.with(|g| g.borrow().as_ref().cloned()) else { error("No active graph."); return 0; };
        if selected != Some(unsafe { redux_filter_controls_node(control) }) || !snapshot.rows.iter().any(|r| unsafe { crate::wide_string(r.id.as_ptr()) } == id) {
            error("Stream control is not in the selected graph entry."); return 0;
        }
        let Some(choice) = parse_value(1, &value) else { error("Invalid stream choice."); return 0; };
        let (kinds, ids) = ids(&snapshot.metadata);
        let embedded = snapshot.metadata.tracks.iter().filter(|t| t.kind == k).count();
        let Some(external_count) = external_count(&snapshot,kind(k),embedded) else { error("Too many external streams."); return 0; };
        let action = unsafe { redux_filters_choice(kinds.as_ptr(), kinds.len(), ids.as_ptr(), ids.len(), kind(k), choice, external_count) };
        if action == -2 { error("Stream choice is unavailable."); return 0; }
        let ok = crate::with_player(|p| {
            let state = *p.transport.state();
            let now=[state.generation,state.video,state.audio,state.subtitle,
                p.subtitles.selected_index().and_then(|v|i64::try_from(v).ok()).unwrap_or(-1),
                i64::try_from(p.subtitles.track_count()).unwrap_or(-2),p.subtitles.selection_generation() as i64,
                p.selected_external.and_then(|v|i64::try_from(v).ok()).unwrap_or(-1),i64::from(p.direct_reader),i64::from(p.hardware),i64::from(p.encoded_codec.map_or(0, |c| c as i32)),
                i64::from(p.audio_delay),i64::from(p.audio_shift),i64::from(p.subtitles.delay_ms())];
            if !compare_identity(&snapshot,&now,p.source==snapshot.source,p.external_audio==snapshot.context.external_audio,
                p.splitter==snapshot.context.splitter,p.native_audio==snapshot.context.native_audio,false) { return false; }
            if k == TrackKind::Subtitle {
                let index = if action == -1 { None } else if action >= 0 {
                    let ord = ordinal(&snapshot.metadata, k, action);
                    if ord <= 0 { return false; }
                    Some((ord - 1) as usize)
                } else { Some(embedded + (-3 - action) as usize) };
                if index.is_some_and(|i| i >= p.subtitles.track_count()) { return false; }
                let stream = (action >= 0).then_some(action);
                p.select_embedded_subtitle(stream) && p.subtitles.select(index)
            } else if k == TrackKind::Audio && action <= -3 {
                p.select_external_audio((-3 - action) as usize)
            } else {
                p.select_stream(k, (action >= 0).then_some(action))
            }
        });
        if !ok { error("Stream change failed or the active graph changed."); return 0; }
        // The UI caches the node list separately, so invalidate this snapshot
        // rather than silently changing node indices beneath that list.
        GRAPH.with(|slot| *slot.borrow_mut() = None);
        error("The graph changed. Refresh to inspect the new streams.");
        return 1;
    }
    if (111..=113).contains(&control) {
        let Some(snapshot) = GRAPH.with(|g| g.borrow().as_ref().cloned()) else { error("No active graph."); return 0; };
        let (number, previous) = match control {
            111 => (1, snapshot.context.audio_delay),
            112 => (2, i32::from(snapshot.context.audio_shift)),
            113 => (3, snapshot.context.subtitle_delay),
            _ => unreachable!(),
        };
        let active=unsafe{redux_filter_controls_session_active(control,snapshot.audio,snapshot.context.selected_external.is_some().into(),snapshot.context.subtitle_selected.is_some().into())};
        if selected != Some(unsafe { redux_filter_controls_node(control) }) || !snapshot.rows.iter().any(|r| unsafe { crate::wide_string(r.id.as_ptr()) } == id) {
            error("Stream property is not in the selected graph entry."); return 0;
        }
        let Some(value) = parse_value(1, &value) else { error("Invalid stream property value."); return 0; };
        let action = unsafe { redux_filters_stream_action(number, previous, value, active) };
        if action < 0 { error("Stream property is unavailable or outside the supported range."); return 0; }
        let ok = crate::with_player(|p| {
            let state = *p.transport.state();
            let now=[state.generation,state.video,state.audio,state.subtitle,
                p.subtitles.selected_index().and_then(|v|i64::try_from(v).ok()).unwrap_or(-1),
                i64::try_from(p.subtitles.track_count()).unwrap_or(-2),p.subtitles.selection_generation() as i64,
                p.selected_external.and_then(|v|i64::try_from(v).ok()).unwrap_or(-1),i64::from(p.direct_reader),i64::from(p.hardware),i64::from(p.encoded_codec.map_or(0, |c| c as i32)),
                i64::from(p.audio_delay),i64::from(p.audio_shift),i64::from(p.subtitles.delay_ms())];
            if !compare_identity(&snapshot,&now,p.source==snapshot.source,p.external_audio==snapshot.context.external_audio,
                p.splitter==snapshot.context.splitter,p.native_audio==snapshot.context.native_audio,true) { return false; }
            if action == 0 { return true; }
            match number {
                1 => p.set_audio_delay(value, p.audio_shift),
                2 => p.set_audio_delay(p.audio_delay, value != 0),
                3 => { p.subtitles.set_delay_ms(value); p.refresh_video(); }
                _ => return false,
            }
            true
        });
        if !ok { error("Stream property changed. Refresh before applying changes."); return 0; }
        if action == 1 {
            GRAPH.with(|slot| *slot.borrow_mut() = None);
            error("The stream property changed. Refresh the graph.");
        }
        return 1;
    }
    let Some(d) = selected.and_then(|code| defs(code).into_iter().find(|d| d.number == control && d.id == id)) else {
        error("Setting is not in the selected graph entry.");
        return 0;
    };
    let parsed = parse_value(d.kind, &value);
    let Some(number) = parsed.filter(|v| unsafe { redux_filters_setting_valid(d.number, *v) } != 0)
    else {
        error("Value is outside the supported range.");
        return 0;
    };
    let old = crate::settings::get(d.key, d.default);
    let normalize = crate::settings::output_value("bAudioAutoVolumeControl", 0);
    let replaygain = crate::settings::output_value("audio_replaygain", 0);
    let snapshot = GRAPH.with(|slot| slot.borrow().as_ref().and_then(|g| g.settings_snapshot.iter().find(|entry|entry.id==control).copied()));
    let Some(snapshot) = snapshot else { error("The setting is unavailable."); return 0; };
    let visible = GRAPH.with(|slot| slot.borrow().as_ref().is_some_and(|g|g.rows.iter().any(|row|unsafe{crate::wide_string(row.id.as_ptr())}==id)));
    let live = live_values();
    let enabled = setting_enabled(d.number,normalize,replaygain,live[2]);
    let decision = unsafe { redux_filter_controls_decide(control,selected.unwrap_or(0),visible.into(),snapshot.raw,old,snapshot.effective,effective(d,old),snapshot.live,live_for(control,&live),snapshot.enabled,enabled,redux_filters_setting_valid(control,number),number) };
    match decision {
        -2 => { error("The setting or active processor changed. Refresh before applying changes."); return 0; }
        -1 => { error("The setting is unavailable or outside its supported range."); return 0; }
        0 => return 1,
        1 => {},
        _ => { error("Could not validate the setting."); return 0; }
    }
    crate::set_error("");
    crate::settings::set(d.key, number);
    if crate::settings::get(d.key, d.default) != number { error("The setting could not be applied."); return 0; }
    crate::settings::flush();
    let persist_error = crate::ERROR.with_borrow(|message| message.clone());
    if !persist_error.is_empty() {
        crate::settings::set(d.key, old);
        error(&format!("Could not save the setting: {}", safe_text(&persist_error, 2048)));
        return 0;
    }
    let update = unsafe { redux_filters_update_action(d.number, replaygain) };
    if update != 0 {
        let scalar = unsafe { redux_filters_scalar(d.number, number) };
        crate::with_player(|p| match update {
            1 => {
                match d.number {
                    4 => p.video.brightness = scalar,
                    5 => p.video.contrast = scalar,
                    6 => p.video.saturation = scalar,
                    7 => p.video.hue = scalar,
                    _ => {}
                }
                p.refresh_video();
            }
            2 => match d.number {
                2 => p.audio.balance = scalar,
                3 => p.audio.auto_gain = number != 0,
                10 => p.audio.target_peak = scalar,
                _ => {}
            },
            3 => { let _ = p.audio.set_gain_db(scalar); }
            _ => {}
        });
    }
    GRAPH.with(|slot| *slot.borrow_mut() = None);
    error("The graph settings changed. Refresh the graph.");
    1
}
#[derive(Clone)]
struct Pin {
    name: String,
    input: bool,
    peer: String,
    media: String,
}
fn pins(g: &Graph, index: usize) -> Option<Vec<Pin>> {
    let node = g.nodes.get(index)?;
    let video = track_detail(&g.metadata, TrackKind::Video, g.video);
    let audio = track_detail(&g.metadata, TrackKind::Audio, g.audio);
    let subtitle = track_detail(&g.metadata, TrackKind::Subtitle, g.subtitle);
    let (kinds,ids)=ids(&g.metadata);
    let selected=g.context.subtitle_selected.and_then(|i|i32::try_from(i).ok()).unwrap_or(-1);
    let embedded=unsafe { redux_filters_embedded_subtitle(kinds.as_ptr(),kinds.len(),ids.as_ptr(),ids.len(),g.subtitle,selected) };
    let external=i32::from(g.context.selected_external.is_some());
    let active=i32::from(g.nodes.iter().any(|n|n.code==6));
    let encoded=i32::from(g.context.encoded_codec.is_some());
    let mut plan = [0;4];
    let source_audio=unsafe { redux_filters_source_audio_pin(i32::from(audio.is_some()),external) };
    if source_audio<0 {return None}
    let count=unsafe { redux_filters_pins(node.code,i32::from(video.is_some()),source_audio,embedded,plan.as_mut_ptr(),plan.len()) };
    if !(0..=4).contains(&count) { return None; }
    plan[..count as usize].iter().map(|&id| {
        let mut descriptor=[0;2];
        if unsafe { redux_filters_pin_descriptor(id,descriptor.as_mut_ptr(),descriptor.len()) } != 1 {return None}
        let name=blood_text(|out,cap| unsafe {redux_filters_pin_name(id,out,cap)})?;
        let connected=unsafe {redux_filters_pin_peer_v2(id,external,embedded,active,encoded)};
        let peer=match connected {
            -1 => "External audio source".into(), -2 => "GPUI RenderImage presenter".into(), -3 => "External subtitle".into(),
            code if code>0 => g.nodes.iter().find(|n|n.code==code).map(|n|unsafe{crate::wide_string(n.name.as_ptr())}).unwrap_or_default(),
            _ => String::new(),
        };
        let media=match descriptor[1] {
            1 => display_source(&g.source),
            2 => video.clone().unwrap_or_default(),
            3 => if external==1 && descriptor[0]==0 {"External audio".into()} else {audio.clone().unwrap_or_default()},
            4 => if embedded==1 {subtitle.clone().unwrap_or_default()} else {"External subtitle".into()},
            5 => video_dimensions(&g.metadata,g.video).map(|size|format!("BGRA · selected source metadata {size}")).unwrap_or_else(||"BGRA · per-track dimensions unavailable".into()),
            6 => "48 kHz stereo f32".into(),
            7 => "BGRA".into(),
            8 => blood_text(|out,cap|unsafe{redux_filters_audio_pin_text(encoded,out,cap)}).unwrap_or_default(),
            _ => return None,
        };
        Some(Pin {name,input:descriptor[0]==0,peer,media})
    }).collect()
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_active_pins(
    index: i32,
    ctx: *mut c_void,
    visit: Option<unsafe extern "C" fn(*mut c_void, *const u16, i32, *const u16, *const u16)>,
) -> i32 {
    let Some(visit) = visit else {
        error("Missing pin visitor.");
        return 0;
    };
    if !snapshot_is_current() { return 0; }
    let pins = GRAPH.with(|g| {
        g.borrow()
            .as_ref()
            .and_then(|g| usize::try_from(index).ok().and_then(|i| pins(g, i)))
    });
    let Some(pins) = pins else {
        error("The graph entry is unavailable.");
        return 0;
    };
    for p in pins {
        let name = wide(&p.name);
        let peer = wide(&p.peer);
        let media = wide(&p.media);
        unsafe {
            visit(
                ctx,
                name.as_ptr(),
                i32::from(!p.input),
                peer.as_ptr(),
                media.as_ptr(),
            )
        }
    }
    1
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_active_external_properties(_: i32, _: isize) -> i32 {
    error("This pipeline has no external property pages.");
    0
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_active_error() -> *const u16 {
    ERROR.with(|e| e.borrow().as_ptr())
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_active_close() {
    GRAPH.with(|g| *g.borrow_mut() = None)
}
fn stream_details(m: &Metadata, video: i32, audio: i32, subtitle: i32) -> Vec<(String, String)> {
    let (kinds, ids) = ids(m);
    let Some(capacity) = kinds.len().checked_mul(2) else { return Vec::new(); };
    let mut rows = vec![0; capacity];
    if unsafe { redux_filters_stream_rows(kinds.as_ptr(),kinds.len(),ids.as_ptr(),ids.len(),video,audio,subtitle,rows.as_mut_ptr(),rows.len()) } != 1 { return Vec::new(); }
    m.tracks.iter().enumerate().map(|(i,t)| {
        let ordinal = rows[i*2];
        let language=t.language.as_deref().unwrap_or("");
        let title=t.title.as_deref().unwrap_or("");
        let label=blood_text(|out,cap| unsafe { redux_filters_track_text(kind(t.kind),ordinal,t.stream_index,t.codec.as_ptr(),t.codec.len(),language.as_ptr(),language.len(),title.as_ptr(),title.len(),out,cap) }).unwrap_or_default();
        (metadata_text(7,i64::from(kind(t.kind)),i64::from(ordinal),0.0,""),
         metadata_text(6,i64::from(rows[i*2+1]),0,0.0,&media_detail(t,&label)))
    }).collect()
}
fn details(m: &Metadata) -> Vec<(String, String)> {
    let mut rows = vec![("Backend".into(), "Blood / FFmpeg (experimental)".into())];
    let (sar_n,sar_d)=m.sample_aspect_ratio.unwrap_or((0,0));
    let (fps_n,fps_d)=m.frame_rate.unwrap_or((0,0));
    let flags=unsafe { redux_filters_metadata_fields(m.duration_ms.unwrap_or(-1),i64::from(m.width),i64::from(m.height),i64::from(sar_n),i64::from(sar_d),i64::from(fps_n),i64::from(fps_d),m.fps,i32::from(m.tracks.iter().any(|t|t.kind==TrackKind::Video))) };
    if flags & 1 != 0 { rows.push(("Duration".into(),metadata_text(1,m.duration_ms.unwrap_or(0),0,0.0,""))); }
    if flags & 2 != 0 { rows.push(("Video size".into(),metadata_text(2,i64::from(m.width),i64::from(m.height),0.0,""))); }
    if flags & 4 != 0 { rows.push(("Sample aspect ratio".into(),metadata_text(3,i64::from(sar_n),i64::from(sar_d),0.0,""))); }
    if flags & 8 != 0 { rows.push(("Frame rate".into(),metadata_text(4,i64::from(fps_n),i64::from(fps_d),m.fps,""))); }
    rows.push(("Streams".into(), metadata_text(8,i64::try_from(m.tracks.len()).unwrap_or(i64::MAX),0,0.0,"")));
    rows.push(("Chapters".into(), metadata_text(8,i64::try_from(m.chapters.len()).unwrap_or(i64::MAX),0,0.0,"")));
    rows
}
fn emit_field(
    ctx: *mut c_void,
    visit: unsafe extern "C" fn(*mut c_void, i32, *const u16, *const u16),
    group: i32,
    name: &str,
    value: &str,
) {
    let n = wide(name);
    let v = wide(value);
    unsafe { visit(ctx, group, n.as_ptr(), v.as_ptr()) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_menu_summary(
    ctx: *mut c_void,
    visit: Option<unsafe extern "C" fn(*mut c_void, *const u16)>,
) {
    let Some(visit) = visit else {
        return;
    };
    let text = if let Some(g) = current() {
        let mut lines = vec![display_source(&g.source)];
        for k in [
            (TrackKind::Video, g.video),
            (TrackKind::Audio, if g.context.selected_external.is_some() { -1 } else { g.audio }),
            (TrackKind::Subtitle, g.subtitle),
        ] {
            if let Some(s) = track_label(&g.metadata, k.0, k.1) {
                lines.push(s)
            }
        }
        if let Some(path) = g.context.selected_external.and_then(|i| g.context.external_audio.get(i)) {
            lines.push(format!("External audio · {}", display_source(path)));
        }
        lines.join("\n")
    } else {
        String::new()
    };
    let w = wide(&text);
    unsafe { visit(ctx, w.as_ptr()) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_file_info(
    ctx: *mut c_void,
    field: Option<unsafe extern "C" fn(*mut c_void, i32, *const u16, *const u16)>,
    resource: Option<
        unsafe extern "C" fn(*mut c_void, *const u16, *const u16, *const u16, *const u8, usize),
    >,
) -> i32 {
    let Some(field) = field else {
        crate::set_error("Missing file information callback.");
        return 0;
    };
    let Some(g) = current() else {
        crate::set_error("No media is open for file information.");
        return 0;
    };
    emit_field(ctx, field, 3, "Source", &display_source(&g.source));
    let demux = source_label(&g.context);
    emit_field(ctx, field, 0, "Splitter", &demux);
    if let Some(header) = &g.context.probe {
        emit_field(ctx, field, 0, "Container", &header);
    }
    if g.video >= 0 {
        emit_field(ctx, field, 0, "Video decoding", if g.context.hardware {"D3D11VA (last reported)"} else if g.context.video_observed {"Software (last reported)"} else {"Pending first video frame"});
    }
    if g.audio >= 0 || g.context.selected_external.is_some() {
        let implementation = if g.context.selected_external.is_some() { "External decoder (implementation unavailable)".into() }
            else { metadata_text(10,0,0,0.0,g.context.native_audio.unwrap_or("FFmpeg")) };
        emit_field(ctx, field, 0, "Audio decoding", &implementation);
    }
    if g.audio >= 0 || g.context.selected_external.is_some() {
        emit_field(ctx, field, 0, "Audio output", &output_text(g.context.encoded_codec));
        emit_field(ctx, field, 0, "Audio device clock", "Unavailable from filter snapshot");
    }
    emit_field(ctx, field, 0, "Live source status", "Unavailable from filter snapshot");
    if let Some(path) = g.context.selected_external.and_then(|i| g.context.external_audio.get(i)) {
        emit_field(ctx, field, 1, "External audio", &display_source(path));
    }
    for (key,value) in &g.context.details.tags { emit_field(ctx,field,0,key,value); }
    if let Some(visit) = resource {
        for item in &g.context.details.resources {
            unsafe { visit(ctx,wide(&item.name).as_ptr(),wide(&item.description).as_ptr(),
                wide(&item.mime).as_ptr(),item.data.as_ptr(),item.data.len()) };
        }
    }
    for (name, value) in details(&g.metadata) {
        emit_field(ctx, field, 0, &name, &value)
    }
    for (name, value) in stream_details(&g.metadata, g.video, if g.context.selected_external.is_some() { -1 } else { g.audio }, g.subtitle) {
        emit_field(ctx, field, 1, &name, &value)
    }
    for (i, c) in g.metadata.chapters.iter().enumerate() {
        let title = c.title.as_deref().unwrap_or("");
        emit_field(
            ctx,
            field,
            1,
            &metadata_text(12,i64::try_from(i).unwrap_or(i64::MAX - 1)+1,0,0.0,""),
            &metadata_text(5, c.start_ms, c.end_ms, 0.0, title),
        );
    }
    if !g.source.contains("://") {
        let path = std::path::Path::new(&g.source);
        if let Ok(meta) = path.metadata() {
            if meta.is_file() {
                emit_field(ctx, field, 0, "Size", &size_text(meta.len()));
                emit_field(ctx, field, 2, "File", &g.source);
            }
        }
    }
    1
}
fn media_report(path: &str, m: &Metadata) -> String {
    let mut lines = vec![line_text("Source", &display_source(path))];
    if let Some(header) = crate::probe::inspect(path) {
        lines.push(line_text("Container", &header));
    }
    if let Some(info) = crate::container::inspect(path) {
        for (k,v) in info.tags { lines.push(line_text(&k,&v)); }
        for item in info.resources { lines.push(resource_text(&item.name,&item.mime,item.data.len() as u64)); }
    }
    if let Ok(meta) = std::fs::metadata(path) {
        lines.push(line_text("File size", &size_text(meta.len())));
    }
    for (k, v) in details(m) {
        lines.push(line_text(&k,&v));
    }
    for (k, v) in stream_details(m, -1, -1, -1) {
        lines.push(line_text(&k,&v));
    }
    for (i, c) in m.chapters.iter().enumerate() {
        lines.push(line_text(&metadata_text(12,i64::try_from(i).unwrap_or(i64::MAX-1)+1,0,0.0,""),
            &metadata_text(5,c.start_ms,c.end_ms,0.0,c.title.as_deref().unwrap_or(""))));
    }
    lines.join("\r\n")
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_media_info(
    path: *const u16,
    ctx: *mut c_void,
    visit: Option<unsafe extern "C" fn(*mut c_void, *const u16)>,
) -> i32 {
    if path.is_null() {
        return 0;
    }
    let Some(visit) = visit else {
        return 0;
    };
    let path = unsafe { crate::wide_string(path) };
    if !std::path::Path::new(&path).is_file() {
        crate::set_error("Media information requires an existing local file.");
        return 0;
    }
    let _runtime = match crate::BloodThread::enter() {
        Ok(scope) => scope,
        Err(e) => {
            crate::set_error(&e);
            return 0;
        }
    };
    match Decoder::open(&path) {
        Ok(decoder) => {
            let w = wide(&media_report(&path, decoder.metadata()));
            unsafe { visit(ctx, w.as_ptr()) }
            1
        }
        Err(e) => {
            crate::set_error(&e);
            0
        }
    }
}
#[derive(Clone)]
struct Report {
    name: String,
    details: String,
}
fn reports() -> &'static Mutex<Vec<Report>> {
    static REPORTS: OnceLock<Mutex<Vec<Report>>> = OnceLock::new();
    REPORTS.get_or_init(|| Mutex::new(Vec::new()))
}
fn safe_text(s: &str, limit: usize) -> String {
    let mut out = String::new();
    for part in s.split_inclusive(char::is_whitespace) {
        let word = part.trim_end_matches(char::is_whitespace);
        let suffix = &part[word.len()..];
        if word.contains("://") {
            out.push_str(&display_source(word));
        } else {
            out.push_str(word);
        }
        out.push_str(suffix);
    }
    out.chars().take(limit).collect()
}
/// Called by the player for actual pipeline failures. The queue is process-wide
/// because the decoder worker and the UI may run on different threads.
pub fn report(name: &str, details: &str) {
    let mut q = reports().lock().unwrap_or_else(|e| e.into_inner());
    if q.len() == 64 {
        q.remove(0);
    }
    q.push(Report {
        name: safe_text(name, 512),
        details: safe_text(details, 8192),
    });
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_take_graph_reports(
    ctx: *mut c_void,
    visit: Option<unsafe extern "C" fn(*mut c_void, *const u16, *const u16, usize)>,
) {
    let Some(visit) = visit else {
        return;
    };
    let batch = {
        let mut q = reports().lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *q)
    };
    for item in batch {
        let name = wide(&item.name);
        let details = wide(&item.details);
        unsafe { visit(ctx, name.as_ptr(), details.as_ptr(), 0) }
    }
}

#[cfg(test)]
#[path = "filter_controls_tests.rs"]
mod control_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        sync::atomic::{AtomicU64, Ordering},
    };
    fn audio_fixture() -> std::path::PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = option_env!("CARGO_MANIFEST_DIR")
            .map(std::path::PathBuf::from)
            .and_then(|p| p.parent().and_then(|p| p.parent()).map(|p| p.to_owned()))
            .unwrap_or_else(|| std::env::current_dir().unwrap());
        let dir = root.join(".cache/blood-filter-graph-reporting");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!(
            "fixture-مثال-{}-{}.wav",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let size = 9600u32;
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + size).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&48000u32.to_le_bytes());
        wav.extend_from_slice(&96000u32.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&size.to_le_bytes());
        wav.resize(wav.len() + size as usize, 0);
        fs::write(&path, wav).unwrap();
        path
    }
    #[test]
    #[ignore = "requires FFmpeg encoders"]
    fn individual_pin_formats_belong_to_the_selected_source_stream() {
        let _runtime = crate::BloodThread::enter().unwrap();
        let file = crate::fixtures::Media::new("different-formats.mkv", &[
            "-f","lavfi","-i","color=blue:size=160x112:rate=10:duration=1",
            "-f","lavfi","-i","color=black:size=320x180:rate=15:duration=1",
            "-f","lavfi","-i","anullsrc=r=44100:cl=mono:d=1",
            "-f","lavfi","-i","anullsrc=r=48000:cl=stereo:d=1",
            "-map","0:v","-map","1:v","-map","2:a","-map","3:a",
            "-c:v","ffv1","-c:a:0","pcm_s16le","-c:a:1","pcm_s24le"
        ]);
        let name = file.0.to_str().unwrap();
        let cancel = crate::decode::Cancel::default();
        let reference = Decoder::open(name).unwrap();
        let indexed = Decoder::open_media(name, &cancel, false).unwrap();
        for decoder in [&reference, &indexed] {
            let m = decoder.metadata();
            assert_eq!(m.tracks.len(), 4);
            for (id, size) in [(0, "160 × 112"), (1, "320 × 180")] {
                let text = track_detail(m, TrackKind::Video, id).unwrap();
                assert!(text.contains(size) && !text.contains("Channels:"), "{text}");
            }
            for (id, rate, channels, bits) in [(2,44100,1,16),(3,48000,2,24)] {
                let text = track_detail(m, TrackKind::Audio, id).unwrap();
                assert!(text.contains(&format!("Sample rate: {rate} Hz")), "{text}");
                assert!(text.contains(&format!("Channels: {channels}")), "{text}");
                assert!(text.contains(&format!("sample: {bits}")), "{text}");
                assert!(!text.contains("Video size:"), "{text}");
            }
        }
        crate::with_player(|p| {
            p.source=name.into(); p.metadata=Some(reference.metadata().clone());
            let generation=p.transport.open(); assert!(p.transport.ready(generation,1000,0));
            assert!(p.transport.control(5,0)); assert!(p.transport.control(3,2));
        });
        assert_eq!(mpc_active_open(),5);
        assert_eq!(mpc_active_select(1),5);
        let get = |id:&str| -> String {
            GRAPH.with(|slot| {
                let g=slot.borrow(); let row=g.as_ref().unwrap().rows.iter().find(|r|unsafe{crate::wide_string(r.id.as_ptr())}==id).unwrap();
                unsafe{crate::wide_string(row.value.as_ptr())}
            })
        };
        assert_eq!(get("video.size"),"160 × 112");
        GRAPH.with(|slot| assert!(pins(slot.borrow().as_ref().unwrap(),1).unwrap().iter().any(|p|p.media.contains("160 × 112"))));
        assert_eq!(mpc_active_select(3),2);
        assert!(get("audio.source").contains("Sample rate: 44100 Hz"));
        assert_eq!(mpc_active_select(0),3);
        assert_eq!(unsafe {mpc_active_set(wide("stream.video").as_ptr(),wide("2").as_ptr())},1);
        assert_eq!(mpc_active_open(),5);
        assert_eq!(mpc_active_select(1),5);
        assert_eq!(get("video.size"),"320 × 180");
        GRAPH.with(|slot| assert!(pins(slot.borrow().as_ref().unwrap(),1).unwrap().iter().any(|p|p.media.contains("320 × 180"))));
        assert!(get("video.codec").contains("Video size: 320 × 180"));
        mpc_active_close();
        crate::with_player(|p| {p.transport.close();p.metadata=None;p.source.clear();});
    }

    #[test]
    fn actual_audio_graph_and_utf16_details() {
        let _runtime = crate::BloodThread::enter().unwrap();
        let path = audio_fixture();
        let decoder = Decoder::open(path.to_str().unwrap()).unwrap();
        let track = decoder
            .metadata()
            .tracks
            .iter()
            .find(|t| t.kind == TrackKind::Audio)
            .unwrap()
            .stream_index;
        let g = build_graph(
            path.to_string_lossy().into_owned(),
            decoder.metadata().clone(),
            -1,
            track,
            -1,
            Context::default(),
        );
        assert_eq!(
            g.nodes.iter().map(|n| n.code).collect::<Vec<_>>(),
            [1, 3, 5]
        );
        assert_eq!(ordinal(&g.metadata, TrackKind::Audio, track), 1);
        let stream = track_label(&g.metadata, TrackKind::Audio, track).unwrap();
        assert!(stream.contains("Audio #1"));
        assert!(
            pins(&g, 0)
                .unwrap()
                .iter()
                .any(|p| p.media.contains("Audio #1"))
        );
        assert!(display_source("C:/مثال.wav").contains("مثال"));
        assert!(media_report(path.to_str().unwrap(), &g.metadata).contains("Audio #1"));
        crate::with_player(|p| {
            p.source = path.to_string_lossy().into_owned(); p.metadata = Some(decoder.metadata().clone());
            let generation = p.transport.open(); assert!(p.transport.ready(generation,100,0));
            assert!(p.transport.control(3,i64::from(track)));
        });
        let mut synthetic=decoder.metadata().clone();
        synthetic.tracks.iter_mut().find(|t|t.kind==TrackKind::Audio).unwrap().codec.clear();
        synthetic.width=320; synthetic.height=240; synthetic.sample_aspect_ratio=Some((1,0));
        synthetic.frame_rate=Some((25,0)); synthetic.fps=25.0;
        let fields=details(&synthetic);
        assert!(!fields.iter().any(|(k,_)| k=="Video size" || k=="Sample aspect ratio" || k=="Frame rate"));
        let streams=stream_details(&synthetic,-1,track,-1);
        assert!(streams.iter().any(|(name,value)| name=="Audio #1" && value.contains("Unknown codec") && value.ends_with("(selected)")));
        assert!(stream_details(&synthetic,-1,-1,-1).iter().all(|(_,value)| !value.ends_with("(selected)")));
        assert_eq!(mpc_active_open(),3);
        assert_eq!(mpc_active_select(2), 13);
        let mut row = std::mem::MaybeUninit::<RowInfo>::uninit();
        assert_eq!(unsafe { mpc_active_row(0, row.as_mut_ptr()) }, 1);
        let row = unsafe { row.assume_init() };
        assert_eq!(unsafe { crate::wide_string(row.name) }, "Gain");
        let id = wide("audio.gain");
        let invalid = wide("NaN");
        assert_eq!(unsafe { mpc_active_set(id.as_ptr(), invalid.as_ptr()) }, 0);
        mpc_active_close();
        crate::with_player(|p| { p.transport.close(); p.metadata=None; p.source.clear(); });
        drop(decoder);
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn reports_are_thread_safe_drained_and_redacted() {
        const CHILD: &str = "MPC_BLOOD_REPORT_TEST_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let status=std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "filters::tests::reports_are_thread_safe_drained_and_redacted", "--nocapture"])
                .env(CHILD,"1").status().unwrap();
            assert!(status.success());
            return;
        }
        unsafe extern "C" fn collect(
            ctx: *mut c_void,
            name: *const u16,
            text: *const u16,
            _: usize,
        ) {
            unsafe {
                (*(ctx as *mut Vec<(String, String)>))
                    .push((crate::wide_string(name), crate::wide_string(text)));
            }
        }
        // Exercise pre-existing reports in this isolated process before
        // asserting the exact contents and drain behavior of the new report.
        report("earlier report", "unrelated diagnostic");
        let mut prior=Vec::<(String,String)>::new();
        unsafe { mpc_take_graph_reports((&mut prior as *mut Vec<_>).cast(),Some(collect)); }
        assert_eq!(prior.len(),1);
        assert_eq!(prior[0].0,"earlier report");
        std::thread::spawn(|| {
            report(
                "خطأ",
                "failed https://u:secret@example.test/v?token=xyz\nsecond line",
            )
        })
        .join()
        .unwrap();
        let mut got = Vec::<(String, String)>::new();
        unsafe {
            mpc_take_graph_reports((&mut got as *mut Vec<_>).cast(), Some(collect));
        }
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].0, "خطأ");
        assert!(got[0].1.contains("https://example.test/v"));
        assert!(!got[0].1.contains("secret"));
        assert!(!got[0].1.contains("token"));
        assert!(got[0].1.contains('\n'));
        unsafe {
            mpc_take_graph_reports((&mut got as *mut Vec<_>).cast(), Some(collect));
        }
        assert_eq!(got.len(), 1);
    }

    #[test]
    fn missing_graph_reports_sanitized_failure() {
        crate::with_player(|p| { p.metadata = None; });
        crate::set_error("failed https://user:secret@example.test/video?token=private");
        assert_eq!(mpc_active_open(), -1);
        let text = unsafe { crate::wide_string(mpc_active_error()) };
        assert!(text.contains("example.test/video"));
        assert!(!text.contains("secret") && !text.contains("token"));
        crate::set_error("");
    }

    #[test]
    fn player_graph_abi_reports_and_setting_change() {
        const CHILD: &str = "MPC_BLOOD_FILTERS_TEST_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let root = option_env!("CARGO_MANIFEST_DIR")
                .map(std::path::PathBuf::from)
                .and_then(|p| p.parent().and_then(|p| p.parent()).map(|p| p.to_owned()))
                .unwrap_or_else(|| std::env::current_dir().unwrap());
            let profile = root
                .join(".cache/blood-filter-graph-reporting")
                .join(format!("profile-{}", std::process::id()));
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "filters::tests::player_graph_abi_reports_and_setting_change",
                    "--nocapture",
                ])
                .env(CHILD, "1")
                .env("MPC_REDUX_CONFIG_DIR", &profile)
                .status()
                .unwrap();
            assert!(status.success());
            return;
        }
        unsafe extern "C" fn collect(
            ctx: *mut c_void,
            group: i32,
            name: *const u16,
            value: *const u16,
        ) {
            unsafe {
                (*(ctx as *mut Vec<(i32, String, String)>)).push((
                    group,
                    crate::wide_string(name),
                    crate::wide_string(value),
                ))
            }
        }
        unsafe extern "C" fn summary(ctx: *mut c_void, text: *const u16) {
            unsafe { *(ctx as *mut String) = crate::wide_string(text) }
        }
        let _runtime = crate::BloodThread::enter().unwrap();
        let path = audio_fixture();
        let name = path.to_str().unwrap().to_owned();
        let decoder = Decoder::open(&name).unwrap();
        let track = decoder.selected_track(TrackKind::Audio).unwrap();
        crate::with_player(|player| {
            player.source = name.clone();
            player.metadata = Some(decoder.metadata().clone());
            let generation = player.transport.open();
            assert!(player.transport.ready(generation, 100, 0));
            assert!(player.transport.control(3, i64::from(track)));
        });
        assert_eq!(mpc_active_open(), 3);
        assert_eq!(mpc_active_select(2), 13);
        let id = wide("audio.gain");
        let value = wide("2.50");
        assert_eq!(unsafe { mpc_active_set(id.as_ptr(), value.as_ptr()) }, 1);
        assert_eq!(crate::settings::get("audio_gain_cdb", 0), 250);
        assert!((crate::with_player(|p| p.audio.gain_db) - 2.5).abs() < 0.00001);
        let processed = crate::with_player(|p| p.audio.process(&[0.1, 0.1]).unwrap());
        assert!(processed[0] > 0.12 && processed[1] > 0.12);
        assert_eq!(mpc_active_select(2), -1);
        assert_eq!(mpc_active_open(), 3);
        assert_eq!(mpc_active_select(2), 13);
        let normalization = wide("audio.normalization");
        assert_eq!(unsafe { mpc_active_set(normalization.as_ptr(), wide("80").as_ptr()) }, 0);
        assert_eq!(unsafe { mpc_active_set(wide("audio.auto").as_ptr(), wide("1").as_ptr()) }, 1);
        assert_eq!(mpc_active_select(2), -1);
        assert_eq!(mpc_active_open(), 3);
        assert_eq!(mpc_active_select(2), 13);
        assert_eq!(unsafe { mpc_active_set(normalization.as_ptr(), wide("101").as_ptr()) }, 0);
        assert_eq!(unsafe { mpc_active_set(normalization.as_ptr(), wide("80").as_ptr()) }, 1);
        assert_eq!(crate::settings::get("audio_norm_limit", 75), 80);
        assert!((crate::with_player(|p| p.audio.target_peak) - 0.8).abs() < 0.00001);
        assert_eq!(mpc_active_select(2), -1);
        assert_eq!(mpc_active_open(), 3);
        assert_eq!(mpc_active_select(2), 13);
        crate::settings::set("audio_prefetch_ms", 180);
        assert_eq!(unsafe { mpc_active_set(wide("audio.prefetch").as_ptr(), wide("200").as_ptr()) }, 0);
        crate::settings::set("audio_prefetch_ms", 150);
        assert_eq!(unsafe { mpc_active_set(wide("audio.prefetch").as_ptr(), wide("251").as_ptr()) }, 0);
        assert_eq!(unsafe { mpc_active_set(wide("audio.prefetch").as_ptr(), wide("200").as_ptr()) }, 1);
        assert_eq!(crate::settings::get("audio_prefetch_ms", 150), 200);
        assert_eq!(mpc_active_open(), 3);
        assert_eq!(mpc_active_select(2), 13);
        assert_eq!(unsafe { mpc_active_set(wide("session.audio_delay").as_ptr(), wide("86400001").as_ptr()) }, 0);
        assert_eq!(unsafe { mpc_active_set(wide("session.audio_delay").as_ptr(), wide("50").as_ptr()) }, 1);
        assert_eq!(crate::with_player(|p| (p.audio_delay, p.audio.time_shift_ms)), (50, 0));
        assert_eq!(mpc_active_open(), 3);
        assert_eq!(mpc_active_select(2), 13);
        assert_eq!(unsafe { mpc_active_set(wide("session.audio_shift").as_ptr(), wide("1").as_ptr()) }, 1);
        assert_eq!(crate::with_player(|p| (p.audio_shift, p.audio.time_shift_ms)), (true, 50));
        assert_eq!(crate::with_player(|p| p.audio.timestamp(1000).unwrap()), 1050);
        let mut fields = Vec::<(i32, String, String)>::new();
        assert_eq!(
            unsafe { mpc_file_info((&mut fields as *mut Vec<_>).cast(), Some(collect), None) },
            1
        );
        assert!(fields.iter().any(|(_, k, _)| k == "Duration"));
        assert!(
            fields
                .iter()
                .any(|(_, k, v)| k == "Audio #1" && v.contains("selected"))
        );
        assert!(
            fields
                .iter()
                .any(|(_, k, v)| k == "File" && v.contains("مثال"))
        );
        let mut text = String::new();
        unsafe { mpc_menu_summary((&mut text as *mut String).cast(), Some(summary)) };
        assert!(text.contains("Audio #1"));
        let media_path = name.clone();
        let text = std::thread::spawn(move || {
            let mut text = String::new();
            let path = wide(&media_path);
            let ok = unsafe {
                mpc_media_info(
                    path.as_ptr(),
                    (&mut text as *mut String).cast(),
                    Some(summary),
                )
            };
            assert_eq!(ok, 1);
            text
        })
        .join()
        .unwrap();
        assert!(text.contains("مثال") && text.contains("Audio #1"));
        crate::with_player(|player| {
            assert!(player.transport.control(3, -1));
        });
        assert_eq!(unsafe { mpc_active_set(id.as_ptr(), value.as_ptr()) }, 0);
        mpc_active_close();
        crate::with_player(|player| {
            player.transport.close();
            player.metadata = None;
            player.source.clear();
        });
        drop(decoder);
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn route_labels_distinguish_direct_native_and_probed_index() {
        let _runtime = crate::BloodThread::enter().unwrap();
        let path = audio_fixture();
        let decoder = Decoder::open(path.to_str().unwrap()).unwrap();
        let metadata = decoder.metadata().clone();
        let audio = decoder.selected_track(TrackKind::Audio).unwrap();
        let context = Context { splitter: Some("WAVE"), direct_reader: true, native_audio: Some("Blood PCM"), ..Context::default() };
        let graph = build_graph(path.to_string_lossy().into_owned(), metadata.clone(), -1, audio, -1, context);
        assert!(unsafe { crate::wide_string(graph.nodes[0].name.as_ptr()) }.contains("Blood WAVE direct reader"));
        assert!(unsafe { crate::wide_string(graph.nodes[1].name.as_ptr()) }.contains("Blood PCM"));
        let context = Context { splitter: Some("WAVE"), direct_reader: false, native_audio: None, ..Context::default() };
        let graph = build_graph(path.to_string_lossy().into_owned(), metadata.clone(), -1, audio, -1, context);
        assert!(unsafe { crate::wide_string(graph.nodes[0].name.as_ptr()) }.contains("FFmpeg stream probe"));
        assert!(unsafe { crate::wide_string(graph.nodes[1].name.as_ptr()) }.contains("FFmpeg"));
        for native in ["Blood PCM", "Blood ADPCM", "Blood FLAC", "Blood TTA"] {
            let context = Context { native_audio:Some(native), ..Context::default() };
            let graph=build_graph(path.to_string_lossy().into_owned(), metadata.clone(), -1, audio, -1, context);
            assert!(unsafe { crate::wide_string(graph.nodes[1].name.as_ptr()) }.contains(native));
        }
        let context=Context { native_audio:Some("Blood FLAC"), selected_external:Some(0),
            external_audio:vec!["external.wav".into()], ..Context::default() };
        let graph=build_graph(path.to_string_lossy().into_owned(),metadata,-1,audio,-1,context);
        let label=unsafe { crate::wide_string(graph.nodes[1].name.as_ptr()) };
        assert!(label.contains("External audio") && !label.contains("Blood FLAC"));
        let context = Context { splitter: Some("CD-XA"), ..Context::default() };
        assert!(source_label(&context).contains("CD-XA sector reader"));
        assert!(!source_label(&context).contains("packet index"));
        drop(decoder);
        fs::remove_file(path).unwrap();
    }
    #[test]
    #[ignore = "requires FFmpeg Matroska muxer"]
    fn multitrack_graph_choices_statistics_and_stale_snapshot() {
        unsafe extern "C" fn summary(ctx: *mut c_void, text: *const u16) {
            unsafe { *(ctx as *mut String) = crate::wide_string(text); }
        }
        unsafe extern "C" fn pin(ctx:*mut c_void,name:*const u16,_:i32,_:*const u16,media:*const u16) {
            unsafe { (*(ctx as *mut Vec<(String,String)>)).push((crate::wide_string(name),crate::wide_string(media))); }
        }
        unsafe extern "C" fn field(ctx: *mut c_void, group: i32, name: *const u16, value: *const u16) {
            unsafe { (*(ctx as *mut Vec<(i32, String, String)>)).push((group, crate::wide_string(name), crate::wide_string(value))); }
        }
        let _runtime = crate::BloodThread::enter().unwrap();
        let media = crate::fixtures::Media::new("filters.mkv", &[
            "-f", "lavfi", "-i", "testsrc2=size=160x112:rate=25:duration=1",
            "-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo:d=1", "-i", "cue.srt",
            "-map", "0:v", "-map", "1:a", "-map", "1:a", "-map", "2:s",
            "-c:v", "ffv1", "-c:a", "pcm_s16le", "-c:a:1", "flac", "-c:s", "srt",
        ]);
        let name = media.0.to_str().unwrap().to_owned();
        let decoder = Decoder::open(&name).unwrap();
        let metadata = decoder.metadata().clone();
        let video = metadata.tracks.iter().find(|t| t.kind == TrackKind::Video).unwrap().stream_index;
        let audio: Vec<i32> = metadata.tracks.iter().filter(|t| t.kind == TrackKind::Audio).map(|t| t.stream_index).collect();
        let subs: Vec<_> = metadata.tracks.iter().filter(|t| t.kind == TrackKind::Subtitle).map(|t| crate::subtitles::SubtitleTrack {
            stream_index: t.stream_index, codec: t.codec.clone(), language: t.language.clone(), title: t.title.clone()
        }).collect();
        assert!(audio.len() >= 2 && !subs.is_empty());
        let subtitle = subs[0].stream_index;
        crate::with_player(|p| {
            p.source = name.clone(); p.metadata = Some(metadata.clone());
            let generation = p.transport.open();
            assert!(p.transport.ready(generation, 2000, 0));
            assert!(p.transport.control(5, i64::from(video)));
            assert!(p.transport.control(3, i64::from(audio[0])));
            assert!(p.transport.control(4, i64::from(subtitle)));
            p.subtitles.set_embedded_tracks(subs);
            assert!(p.subtitles.select(Some(0)));
            p.external_audio.push(name.clone());
            p.splitter = Some("Matroska"); p.hardware = true; p.rendered = 42; p.dropped = 3; p.audio_frames = 512;
        });
        let listed=stream_details(&metadata,video,audio[1],subtitle);
        assert!(listed.iter().any(|(k,v)|k=="Audio #2" && v.contains("Major type: Audio\nCodec: flac") && v.ends_with("(selected)")));
        assert!(listed.iter().any(|(k,v)|k=="Audio #1" && v.contains("Codec: pcm_s16le") && !v.ends_with("(selected)")));
        assert!(listed.iter().any(|(k,v)|k=="Video #1" && v.contains("ffv1") && v.ends_with("(selected)")));
        assert!(details(&metadata).iter().any(|(k,v)|k=="Video size" && v=="160 × 112"));
        assert_eq!(mpc_active_open(), 6);
        let mut pin_rows=Vec::<(String,String)>::new();
        assert_eq!(unsafe { mpc_active_pins(0,(&mut pin_rows as *mut Vec<_>).cast(),Some(pin)) },1);
        assert!(pin_rows.iter().any(|(n,m)|n=="Audio" && m.contains("Codec: pcm_s16le")));
        assert!(pin_rows.iter().any(|(n,m)|n=="Video" && m.contains("Major type: Video\nCodec: ffv1")));
        let mut initial_fields=Vec::<(i32,String,String)>::new();
        assert_eq!(unsafe { mpc_file_info((&mut initial_fields as *mut Vec<_>).cast(),Some(field),None) },1);
        assert!(initial_fields.iter().any(|(_,n,v)|n=="Audio #2" && v.contains("Codec: flac")));
        GRAPH.with(|slot| {
            let g = slot.borrow(); let g = g.as_ref().unwrap();
            assert_eq!(g.nodes.iter().map(|n|n.code).collect::<Vec<_>>(), [1,2,4,6,3,5]);
            assert!(unsafe { crate::wide_string(g.nodes[0].name.as_ptr()) }.contains("Blood Matroska packet index"));
            assert!(unsafe { crate::wide_string(g.nodes[1].name.as_ptr()) }.contains("D3D11VA"));
            assert!(pins(g,2).unwrap().iter().any(|pin| pin.peer.contains("subtitle composition")));
            assert!(pins(g,3).unwrap().iter().any(|pin| pin.peer.contains("GPUI RenderImage")));
        });
        assert_eq!(mpc_active_select(1), 5);
        let mut deinterlace = std::mem::MaybeUninit::<RowInfo>::uninit();
        assert_eq!(unsafe { mpc_active_row(1, deinterlace.as_mut_ptr()) }, 1);
        assert_eq!(unsafe { deinterlace.assume_init() }.count, 3);
        assert_eq!(unsafe { crate::wide_string(mpc_active_choice(1, 2)) }, "Bob");
        let previous = crate::settings::get("video_deinterlace", 0);
        let chosen = if previous == 2 { 1 } else { 2 };
        assert_eq!(unsafe { mpc_active_set(wide("video.deinterlace").as_ptr(), wide(&chosen.to_string()).as_ptr()) }, 1);
        assert_eq!(crate::settings::get("video_deinterlace", 0), chosen);
        assert_eq!(mpc_active_select(1), -1);
        crate::settings::set("video_deinterlace", previous);
        crate::settings::flush();
        assert_eq!(mpc_active_open(), 6);
        assert_eq!(mpc_active_select(3), 2);
        crate::with_player(|p| { assert!(p.subtitles.select(None)); assert!(p.subtitles.select(Some(0))); });
        assert_eq!(unsafe { mpc_active_set(wide("session.subtitle_delay").as_ptr(), wide("120").as_ptr()) }, 0);
        assert_eq!(mpc_active_open(), 6);
        assert_eq!(mpc_active_select(3), 2);
        let old_revision = crate::with_player(|p| p.revision);
        assert_eq!(unsafe { mpc_active_set(wide("session.subtitle_delay").as_ptr(), wide("120").as_ptr()) }, 1);
        assert_eq!(crate::with_player(|p| p.subtitles.delay_ms()), 120);
        assert_ne!(crate::with_player(|p| p.revision), old_revision);
        assert_eq!(mpc_active_open(), 6);
        assert_eq!(mpc_active_select(2), 9);
        let mut scaler = std::mem::MaybeUninit::<RowInfo>::uninit();
        assert_eq!(unsafe { mpc_active_row(5, scaler.as_mut_ptr()) }, 1);
        assert_eq!(unsafe { scaler.assume_init() }.count, 4);
        assert_eq!(unsafe { crate::wide_string(mpc_active_choice(5, 3)) }, "Lanczos");
        let mut stat = std::mem::MaybeUninit::<RowInfo>::uninit();
        assert_eq!(unsafe { mpc_active_row(7, stat.as_mut_ptr()) }, 1);
        let stat = unsafe { stat.assume_init() };
        assert_eq!(unsafe { crate::wide_string(stat.value) }, "42");
        let old_brightness = crate::settings::get("video_brightness", 0);
        let brightness = if old_brightness == 20 { 10 } else { 20 };
        let old_revision = crate::with_player(|p| p.revision);
        assert_eq!(unsafe { mpc_active_set(wide("video.brightness").as_ptr(), wide(&brightness.to_string()).as_ptr()) }, 1);
        assert!((crate::with_player(|p| p.video.brightness) - brightness as f32 / 100.0).abs() < 0.00001);
        let pixels = crate::with_player(|p| p.video.transform(1, 1, &[32, 32, 32, 255]).unwrap().2);
        assert!(pixels[0] > 32 && pixels[1] > 32 && pixels[2] > 32);
        assert_ne!(crate::with_player(|p| p.revision), old_revision);
        crate::settings::set("video_brightness", old_brightness);
        crate::settings::flush();
        assert_eq!(mpc_active_open(), 6);
        assert_eq!(mpc_active_select(0), 4);
        let mut row = std::mem::MaybeUninit::<RowInfo>::uninit();
        assert_eq!(unsafe { mpc_active_row(1, row.as_mut_ptr()) }, 1);
        let row = unsafe { row.assume_init() };
        assert_eq!(row.count, 4);
        assert!(unsafe { crate::wide_string(mpc_active_choice(1, 2)) }.contains("Audio #2"));
        assert_eq!(unsafe { mpc_active_set(wide("stream.audio").as_ptr(), wide("99").as_ptr()) }, 0);
        assert_eq!(unsafe { mpc_active_set(wide("stream.audio").as_ptr(), wide("3").as_ptr()) }, 1);
        assert_eq!(crate::with_player(|p| p.selected_external), Some(0));
        let mut text = String::new();
        unsafe { mpc_menu_summary((&mut text as *mut String).cast(), Some(summary)); }
        assert!(text.contains("External audio"));
        let mut fields = Vec::<(i32, String, String)>::new();
        assert_eq!(unsafe { mpc_file_info((&mut fields as *mut Vec<_>).cast(), Some(field), None) }, 1);
        assert!(fields.iter().any(|(_, name, _)| name == "External audio"));
        assert!(fields.iter().filter(|(_, name, _)| name.starts_with("Audio #")).all(|(_, _, value)| !value.contains("(selected)")));
        assert_eq!(mpc_active_open(), 6);
        GRAPH.with(|slot| {
            let g=slot.borrow(); let graph=g.as_ref().unwrap();
            assert!(unsafe { crate::wide_string(graph.nodes[4].name.as_ptr()) }.to_lowercase().contains("external audio"));
            assert!(!pins(graph,0).unwrap().iter().any(|p| p.name == "Audio"));
            assert!(pins(graph,4).unwrap().iter().any(|p| p.peer == "External audio source"));
        });
        assert_eq!(mpc_active_select(0), 4);
        assert_eq!(unsafe { mpc_active_set(wide("stream.audio").as_ptr(), wide("2").as_ptr()) }, 1);
        assert_eq!(crate::with_player(|p| p.transport.state().audio), i64::from(audio[1]));
        assert_eq!(crate::with_player(|p| p.selected_external), None);
        assert_eq!(mpc_active_select(0), -1);
        assert_eq!(mpc_active_open(), 6);
        assert_eq!(mpc_active_select(0), 4);
        let mut selected_audio = std::mem::MaybeUninit::<RowInfo>::uninit();
        assert_eq!(unsafe { mpc_active_row(1, selected_audio.as_mut_ptr()) }, 1);
        assert_eq!(unsafe { crate::wide_string(selected_audio.assume_init().value) }, "2");
        assert_eq!(unsafe { mpc_active_set(wide("stream.subtitle").as_ptr(), wide("0").as_ptr()) }, 1);
        assert_eq!(crate::with_player(|p| p.subtitles.selected_index()), None);
        assert_eq!(mpc_active_open(), 5);
        mpc_active_close();
        crate::with_player(|p| { p.transport.close(); p.metadata = None; p.source.clear(); p.external_audio.clear(); });
    }
    #[test]
    fn diagnostics_follow_reported_sink_transitions_and_are_read_only() {
        let _runtime = crate::BloodThread::enter().unwrap();
        let path = audio_fixture();
        let decoder = Decoder::open(path.to_str().unwrap()).unwrap();
        let track = decoder.selected_track(TrackKind::Audio).unwrap();
        crate::with_player(|p| {
            p.source = path.to_string_lossy().into_owned();
            p.metadata = Some(decoder.metadata().clone());
            let generation = p.transport.open();
            assert!(p.transport.ready(generation,100,0));
            assert!(p.transport.control(3, i64::from(track)));
            p.encoded_codec = None; p.encoded_frames = 0;
        });
        let row_value = |g:&Graph, id:&str| {
            let row = rows(g,5).into_iter().find(|r| unsafe { crate::wide_string(r.id.as_ptr()) } == id).unwrap();
            (unsafe { crate::wide_string(row.value.as_ptr()) }, unsafe { crate::wide_string(row.disabled.as_ptr()) })
        };
        assert!(row_value(&current().unwrap(), "audio.output").0.contains("PCM or pending"));
        assert_eq!(mpc_active_open(),3);
        GRAPH.with(|slot| {
            let graph=slot.borrow(); let graph=graph.as_ref().unwrap();
            assert!(pins(graph,1).unwrap().iter().any(|p|p.name=="Audio" && p.peer.contains("audio processing")));
        });
        crate::with_player(|p| { p.encoded_codec=Some(crate::bitstream::Codec::Eac3); p.encoded_frames=1536; });
        let mut stale=std::mem::MaybeUninit::<FilterInfo>::uninit();
        assert_eq!(unsafe {mpc_active_filter(1,stale.as_mut_ptr())},0);
        assert_eq!(mpc_active_open(),3);
        GRAPH.with(|slot| {
            let graph=slot.borrow(); let graph=graph.as_ref().unwrap();
            assert!(pins(graph,1).unwrap().iter().any(|p|p.name=="Audio" && p.peer.is_empty()));
            assert!(pins(graph,2).unwrap().iter().any(|p|p.input && p.peer.is_empty()));
        });
        let graph=current().unwrap();
        assert!(row_value(&graph,"audio.output").0.contains("E-AC-3"));
        assert_eq!(row_value(&graph,"stats.encoded").0,"1536");
        assert_eq!(row_value(&graph,"audio.clock").1,"Read only");
        crate::with_player(|p| { p.encoded_codec=None; p.audio_frames=256; });
        assert_eq!(unsafe {mpc_active_filter(1,stale.as_mut_ptr())},0);
        assert_eq!(mpc_active_open(),3);
        GRAPH.with(|slot| {
            let graph=slot.borrow(); let graph=graph.as_ref().unwrap();
            assert!(pins(graph,1).unwrap().iter().any(|p|p.name=="Audio" && p.peer.contains("audio processing")));
        });
        let graph=current().unwrap();
        assert!(row_value(&graph,"audio.output").0.contains("PCM or pending"));
        assert_eq!(row_value(&graph,"stats.encoded").0,"1536");
        assert_eq!(row_value(&graph,"stats.audio").0,"256");
        assert_eq!(mpc_active_open(),3);
        assert_eq!(mpc_active_select(2),13);
        assert_eq!(unsafe { mpc_active_set(wide("audio.clock").as_ptr(),wide("1").as_ptr()) },0);
        assert_eq!(unsafe { mpc_active_set(wide("audio.output").as_ptr(),wide("1").as_ptr()) },0);
        unsafe extern "C" fn close_during_visit(ctx:*mut c_void,_:*const u16,_:i32,_:*const u16,_:*const u16) {
            unsafe { *ctx.cast::<usize>() += 1; }
            mpc_active_close();
        }
        let mut seen=0usize;
        assert_eq!(unsafe { mpc_active_pins(0,(&mut seen as *mut usize).cast(),Some(close_during_visit)) },1);
        assert!(seen>0);
        assert_eq!(mpc_active_open(),3);
        assert_eq!(mpc_active_select(2),13);
        crate::with_player(|p| {p.transport.close();});
        let mut info=std::mem::MaybeUninit::<FilterInfo>::uninit();
        let mut row=std::mem::MaybeUninit::<RowInfo>::uninit();
        assert_eq!(unsafe {mpc_active_filter(0,info.as_mut_ptr())},0);
        assert_eq!(mpc_active_select(0),-1);
        assert_eq!(unsafe {mpc_active_row(0,row.as_mut_ptr())},0);
        assert!(mpc_active_choice(0,0).is_null());
        seen=0;
        assert_eq!(unsafe {mpc_active_pins(0,(&mut seen as *mut usize).cast(),Some(close_during_visit))},0);
        assert_eq!(seen,0);
        mpc_active_close();
        crate::with_player(|p| {p.transport.close();p.metadata=None;p.source.clear();p.encoded_frames=0;});
        drop(decoder); let _=std::fs::remove_file(path);
    }

}



