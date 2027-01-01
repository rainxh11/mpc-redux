//! Thin ownership and ABI adapter for Blood subtitle parsing.
use std::ffi::c_void;
#[path = "subtitles_render.rs"]
mod render;
#[path = "subtitle_reload.rs"]
mod reload;
pub(crate) use reload::mpc_subtitle_reload;

unsafe extern "C" {
    fn redux_subtitle_encoding_detect(bytes: *const u8, len: usize, utf8: i32, acp: i32) -> i32;
    fn redux_subtitles_index_build(timings:*const Timing,len:usize,out:*mut TextIndexEntry,out_len:usize)->i64;
    fn redux_subtitles_index_query(index:*const TextIndexEntry,len:usize,position:i64,delay:i64,out:*mut u64,out_len:usize)->u64;
    fn redux_subtitles_snapshot_match(bytes:*const u8,len:usize,current:*const SnapshotKeyRef,current_len:usize,groups:*const SnapshotKeyRef,groups_len:usize,out:*mut u64,out_len:usize)->i32;
    fn redux_subtitles_snapshot_groups(bytes:*const u8,len:usize,current:*const SnapshotKeyRef,current_len:usize,out:*mut u64,out_len:usize)->i32;
    fn redux_subtitles_collision_bounds(data:*const u8,len:usize,width:i64,height:i64,out:*mut i64,out_len:usize)->i32;
    fn redux_subtitles_collision_place(current:*mut TextCollision,current_len:usize,previous:*const TextCollision,previous_len:usize)->i32;
    fn redux_subtitles_styles(data: *const u8, len: usize, out: *mut u8, cap: usize) -> u64;
    fn redux_subtitles_ass_resolution(data: *const u8, len: usize) -> u64;
    fn redux_subtitles_idx_tracks(data: *const u8, len: usize, out: *mut u8, cap: usize) -> u64;
    fn redux_subtitles_idx_forced(data: *const u8, len: usize) -> i32;
    fn redux_subtitles_cue_format(data: *const u8, len: usize) -> i32;
    fn redux_subtitles_parse(data: *const u8, len: usize, out: *mut u8, cap: usize) -> u64;
    fn redux_subtitles_microdvd(data: *const u8, len: usize, fps: f64, out: *mut u8, cap: usize) -> u64;
    fn redux_subtitles_sami_tracks(data: *const u8, len: usize, out: *mut u8, cap: usize) -> u64;
    fn redux_subtitles_parse_sami(data: *const u8, len: usize, out: *mut u8, cap: usize) -> u64;
    fn redux_subtitles_export_microdvd(data: *const u8, len: usize, start: i64, end: i64, fps: f64, out: *mut u8, cap: usize) -> u64;
    fn redux_subtitles_packet(data: *const u8, len: usize, kind: i32, start: i64, end: i64, out: *mut u8, cap: usize) -> u64;
    fn redux_subtitles_file_margins(data:*const u8,len:usize,out:*mut u64,out_len:usize)->u64;
    fn redux_subtitles_packet_margins(data:*const u8,len:usize,out:*mut u64,out_len:usize)->i32;
    fn redux_subtitles_ass_style_scales(data:*const u8,len:usize,out:*mut u64,out_len:usize)->u64;
    fn redux_subtitles_mov_text(data: *const u8, len: usize, start: i64, end: i64, out: *mut u8, cap: usize) -> u64;
    fn redux_subtitles_clear_at(cue: *mut Timing, time: i64) -> i32;
    fn redux_subtitles_hash(data: *const u8, len: usize, initial: u64) -> u64;
    fn redux_subtitles_pgs_decode(data: *const u8, len: usize, out: *mut u8, cap: usize) -> u64;
    fn redux_subtitles_sup_index(data: *const u8, len: usize, out: *mut u8, cap: usize) -> u64;
    fn redux_subtitles_pgs_blend(data: *const u8, len: usize, sw: u64, sh: u64, dst: *mut u8, dst_len: usize, tw: u64, th: u64, opacity: u32) -> i32;
    fn redux_subtitles_edit_timing(cue: *mut Timing, action: i32, value: i64) -> i32;
    fn redux_subtitles_export_srt(data: *const u8, len: usize, index: u64, start: i64, end: i64, out: *mut u8, cap: usize) -> u64;
    fn redux_subtitles_export_psb(data: *const u8, len: usize, start: i64, end: i64, out: *mut u8, cap: usize) -> u64;
    fn redux_subtitles_export_sami(data: *const u8, len: usize, start: i64, end: i64, out: *mut u8, cap: usize) -> u64;
    fn redux_subtitles_sami_wrapper(section: i32, out: *mut u8, cap: usize) -> u64;
    fn redux_subtitles_ass_header(section: i32, format: i32, width: u64, height: u64, out: *mut u8, cap: usize) -> u64;
    fn redux_subtitles_ass_style(name: *const u8, name_len: usize, face: *const u8, face_len: usize, values: *const AssExportStyle, format: i32, out: *mut u8, cap: usize) -> u64;
    fn redux_subtitles_ass_style_scaled(name:*const u8,name_len:usize,face:*const u8,face_len:usize,values:*const AssExportStyle,format:i32,scale_x:i64,scale_y:i64,out:*mut u8,cap:usize)->u64;
    fn redux_subtitles_ass_cue(text: *const u8, text_len: usize, style: *const u8, style_len: usize, actor: *const u8, actor_len: usize, effect: *const u8, effect_len: usize, layer: i64, start: i64, end: i64, format: i32, out: *mut u8, cap: usize) -> u64;
    fn redux_subtitles_ass_cue_margins(text:*const u8,text_len:usize,style:*const u8,style_len:usize,actor:*const u8,actor_len:usize,effect:*const u8,effect_len:usize,margins:*const u64,margins_len:usize,layer:i64,start:i64,end:i64,format:i32,out:*mut u8,cap:usize)->u64;
    fn redux_subtitles_preview(cues: *mut Timing, len: usize);
    fn redux_commands_caption_shift(cues: *mut Timing, len: usize, selected: u64, delta: i64) -> i32;
    fn redux_subtitles_display(data: *const u8, len: usize, out: *mut u8, cap: usize) -> u64;
    fn redux_subtitles_visible(start: i64, end: i64, position: i64, delay: i64) -> i32;
}
#[repr(C)]
#[derive(Clone,Copy,Default)]
struct TextIndexEntry { start:i64,end:i64,prefix_end:i64,ordinal:u64 }
struct TextIndexCache { revision:u64,selected:Option<usize>,generation:u64,count:usize,entries:Vec<TextIndexEntry> }
#[repr(C)]
#[derive(Clone,Copy)]
struct SnapshotKeyRef { offset:u64,len:u64,count:u64 }

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TextCollision { id:u64,left:i64,top:i64,right:i64,bottom:i64,layer:i64,alignment:i64,fixed:i64,offset:i64 }
struct TextCollisionCache { selected:Option<usize>, generation:u64, edit_epoch:u64, width:u32, height:u32, position:i64, records:Vec<TextCollision> }

#[derive(Clone, Debug)]
pub struct SubtitleTrack {
    pub stream_index: i32,
    pub codec: String,
    pub language: Option<String>,
    pub title: Option<String>,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Timing { start: i64, end: i64, original_start: i64, original_end: i64, flags: i64, layer: i64, preview_start: i64, preview_end: i64 }
#[derive(Clone, Debug)]
struct Cue { timing: Timing, text: String, style: String, actor: String, effect: String, rich: bool, margins:[u64;3] }
impl Cue {
    fn new(start: i64, end: i64, text: String, style: String) -> Self {
        Self { timing: Timing { start, end, original_start: start, original_end: end, flags: 0, layer: 0, preview_start: start, preview_end: end }, text, style, actor: String::new(), effect: String::new(), rich: false, margins:[0;3] }
    }
}
type SharedVobSub = std::sync::Arc<std::sync::Mutex<crate::vobsub::VobSub>>;
fn vob_lock(vob: &SharedVobSub) -> std::sync::MutexGuard<'_, crate::vobsub::VobSub> { vob.lock().unwrap_or_else(|error| error.into_inner()) }
struct External { path: String, cues: Vec<Cue>, styles: Vec<SubtitleStyle>, authored_default_style: bool, encoding: u32, resolution: (u32, u32), vobsub: Option<SharedVobSub>, vob_track: Option<u32>, vob_forced_default: Option<bool>, label: String, sup: Option<SupTrack> }
struct EmbeddedData { stream: i32, extradata: Vec<u8>, styles: Vec<SubtitleStyle>, resolution: (u32,u32), vobsub: SharedVobSub, vob_forced_default: Option<bool>, broadcast: crate::broadcast::Broadcast, codec_tag: u32 }

struct PgsFrame { start: i64, end: Option<i64>, width: u64, height: u64, pixels: Vec<u8>, forced_pixels: Vec<u8>, fingerprint: u64, forced_fingerprint: u64 }
struct SupTrack { data: Vec<u8>, entries: Vec<(i64,usize)>, cache: std::cell::RefCell<Option<(usize,std::sync::Arc<PgsFrame>)>> }

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StyleValues {
    pub size: f64, pub spacing: f64, pub angle: f64, pub scale_x: f64, pub scale_y: f64, pub outline: f64, pub shadow: f64,
    pub weight: i32, pub charset: i32, pub italic: i32, pub underline: i32, pub strikeout: i32, pub border: i32,
    pub alignment: i32, pub relative: i32, pub margins: [i32; 4], pub colors: [i32; 4], pub opacity: [i32; 4],
}
impl Default for StyleValues {
    fn default() -> Self { Self { size: 18.0, spacing: 0.0, angle: 0.0, scale_x: 100.0, scale_y: 100.0, outline: 2.0, shadow: 3.0, weight: 700, charset: 1, italic: 0, underline: 0, strikeout: 0, border: 0, alignment: 2, relative: 0, margins: [20, 20, 20, 20], colors: [0xffffff, 0xffff00, 0, 0], opacity: [255, 255, 255, 127] } }
}
#[derive(Clone, Debug, PartialEq)]
struct SubtitleStyle { name: String, face: String, values: StyleValues }
impl Default for SubtitleStyle { fn default() -> Self { Self { name: "Default".into(), face: "Arial".into(), values: StyleValues::default() } } }
#[derive(Clone, Hash, PartialEq, Eq)]
struct SnapshotCueKey { start:i64, end:i64, text:String, style:String, actor:String, effect:String, rich:bool, margins:[u64;3] }
impl From<&Cue> for SnapshotCueKey {
    fn from(c: &Cue) -> Self { Self { start:c.timing.original_start, end:c.timing.original_end, text:c.text.clone(), style:c.style.clone(), actor:c.actor.clone(), effect:c.effect.clone(), rich:c.rich, margins:c.margins } }
}
fn encode_snapshot_key(bytes:&mut Vec<u8>,key:&SnapshotCueKey,count:usize)->Option<SnapshotKeyRef> {
    let fields=[key.text.as_bytes(),key.style.as_bytes(),key.actor.as_bytes(),key.effect.as_bytes()];
    let size=fields.iter().try_fold(8usize*9+1,|n,s|n.checked_add(s.len()))?;
    if bytes.len().checked_add(size)?>64*1024*1024 || bytes.try_reserve(size).is_err(){return None}
    let offset=bytes.len();
    bytes.extend_from_slice(&key.start.to_le_bytes());bytes.extend_from_slice(&key.end.to_le_bytes());
    bytes.push(u8::from(key.rich));
    for n in key.margins {bytes.extend_from_slice(&n.to_le_bytes());}
    for field in fields {bytes.extend_from_slice(&(field.len() as u64).to_le_bytes());bytes.extend_from_slice(field);}
    Some(SnapshotKeyRef{offset:offset as u64,len:(bytes.len()-offset) as u64,count:count as u64})
}
fn group_snapshot_occurrences(cues:&[Cue])->Option<Vec<usize>> {
    if cues.len()>250_000{return None}
    let mut bytes=Vec::new();let mut keys=Vec::new();let mut out=Vec::new();
    if keys.try_reserve_exact(cues.len()).is_err() || out.try_reserve_exact(cues.len()).is_err(){return None}
    for cue in cues {keys.push(encode_snapshot_key(&mut bytes,&SnapshotCueKey::from(cue),1)?);}
    out.resize(cues.len(),0u64);
    if unsafe{redux_subtitles_snapshot_groups(bytes.as_ptr(),bytes.len(),keys.as_ptr(),keys.len(),out.as_mut_ptr(),out.len())}!=1{return None}
    out.into_iter().map(|i|usize::try_from(i).ok().filter(|&i|i<cues.len())).collect()
}
// None requests the compatibility path if bounds/allocation prevent indexing;
// Some(None) is a real occurrence mismatch and must not mutate the snapshot.
fn match_snapshot_occurrences(cues:&[Cue],groups:&[(&SnapshotCueKey,&Vec<Option<Timing>>)]) -> Option<Option<Vec<usize>>> {
    if groups.is_empty(){return Some(Some(Vec::new()))}
    if cues.len()>250_000 || groups.len()>250_000{return None}
    let mut bytes=Vec::new();let mut current=Vec::new();let mut expected=Vec::new();
    if current.try_reserve_exact(cues.len()).is_err() || expected.try_reserve_exact(groups.len()).is_err(){return None}
    for cue in cues {current.push(encode_snapshot_key(&mut bytes,&SnapshotCueKey::from(cue),1)?);}
    let mut count=0usize;
    for (key,values) in groups {count=count.checked_add(values.len())?;if count>250_000{return None} expected.push(encode_snapshot_key(&mut bytes,key,values.len())?);}
    let mut out=Vec::new();if out.try_reserve_exact(count).is_err(){return None}out.resize(count,0u64);
    let status=unsafe{redux_subtitles_snapshot_match(bytes.as_ptr(),bytes.len(),current.as_ptr(),current.len(),expected.as_ptr(),expected.len(),out.as_mut_ptr(),out.len())};
    if status==0{return Some(None)} if status!=1{return None}
    let mapped:Option<Vec<_>>=out.into_iter().map(|i|usize::try_from(i).ok().filter(|&i|i<cues.len())).collect();
    Some(mapped)
}
#[derive(Clone)]
pub struct RenderSnapshot { stream: Option<i32>, external: Option<(String, Option<u32>)>, delay: i64, forced_only: bool, canvas: (u32, u32), global_style: SubtitleStyle, styles: Vec<SubtitleStyle>, timing: std::collections::HashMap<SnapshotCueKey, Vec<Option<Timing>>> }
impl RenderSnapshot { pub fn stream(&self) -> Option<i32> { self.stream } }

#[cfg(test)]
mod embedded_xsub_tests {
    use super::*;
    fn track(id:i32, codec:&str) -> SubtitleTrack { SubtitleTrack { stream_index:id, codec:codec.into(), language:None, title:None } }
    fn packet(alpha:bool) -> Vec<u8> {
        let mut bytes = b"[00:00:01.250-00:00:03.500]".to_vec();
        bytes.extend_from_slice(&[4,0,2,0,1,0,2,0,4,0,3,0,1,0, 0,0,0, 255,0,0, 0,255,0, 0,0,255]);
        if alpha { bytes.extend_from_slice(&[0,64,128,255]); }
        bytes.extend_from_slice(&[0x9a,0x10]);
        bytes
    }
    #[test]
    fn packet_overlay_expiry_revision_seek_and_tags() {
        for alpha in [false, true] {
            let mut subs=Subtitles::default();
            subs.set_embedded_tracks(vec![track(7,"xsub"),track(8,"text")]);
            subs.set_canvas(6,4);
            subs.set_codec_tag(7, u32::from_le_bytes(if alpha { *b"DXSA" } else { *b"DXSB" }));
            assert!(subs.select(Some(0)));
            let before=subs.display_revision(1249);
            assert!(!subs.push_packet(8,0,1,&packet(alpha)));
            assert!(subs.push_packet(7,999,1,&packet(alpha)));
            assert_eq!(subs.display_revision(1249),before);
            assert_ne!(subs.display_revision(1250),before);
            assert_eq!(subs.display_revision(3500),before);
            let mut frame=vec![0;12*8*4];
            subs.overlay(1250,12,8,&mut frame).unwrap();
            let at=(4*12+2)*4;
            let expected=if alpha {64} else {255};
            assert_eq!(&frame[at..at+4],&[0,0,expected,expected]);
            assert_eq!(&frame[0..4],&[0,0,0,0]);
            let old_revision = subs.display_revision(1250);
            let mut second = packet(alpha); second[31] = 0; second[33] = 0; second[35] = 3; second[37] = 1;
            assert!(subs.push_packet(7,0,0,&second));
            assert_ne!(subs.display_revision(1250),old_revision);
            let mut both=vec![0;12*8*4]; subs.overlay(1250,12,8,&mut both).unwrap();
            assert_eq!(&both[0..4],&[0,0,expected,expected]); assert_eq!(&both[at..at+4],&[0,0,expected,expected]);
            subs.set_delay_ms(100);
            assert_eq!(subs.display_revision(1250),before);
            assert_ne!(subs.display_revision(1350),before);
            subs.set_forced_only(true);
            assert_eq!(subs.display_revision(1350),before);
            subs.set_forced_only(false);
            subs.clear_on_seek();
            assert_eq!(subs.display_revision(1350),before);
            assert!(subs.push_packet(7,0,0,&packet(alpha)));
            assert!(subs.select(Some(1)));
            assert_eq!(subs.display_revision(1350),before);
        }
    }
    #[test]
    fn snapshot_preserves_ordered_timing_and_owned_style_after_preroll() {
        fn assert_send<T: Send>() {}
        assert_send::<RenderSnapshot>();
        let mut source=Subtitles::default();
        source.set_embedded_tracks(vec![track(9,"text")]); assert!(source.select(Some(0)));
        source.push_text(9,1000,2000,"unique");
        source.push_text(9,1000,2000,"duplicate"); source.push_text(9,1000,2000,"duplicate");
        source.live[0].timing.start=1500; source.live[0].timing.preview_start=1500;
        source.live[1].timing.preview_start=1700; source.live[2].timing.preview_start=1800;
        source.delay=200; source.embedded_data[0].styles[0].values.size=41.0;
        let snapshot=source.render_snapshot(); assert_eq!(snapshot.stream(),Some(9));
        let mut target=Subtitles::default(); target.set_embedded_tracks(vec![track(9,"text")]); assert!(target.select(Some(0)));
        target.push_text(9,1000,2000,"unique"); target.push_text(9,1000,2000,"duplicate"); target.push_text(9,1000,2000,"duplicate");
        assert!(target.apply_snapshot(&snapshot));
        assert_eq!(target.live[0].timing.preview_start,1500);
        assert_eq!(target.live[1].timing.preview_start,1700); assert_eq!(target.live[2].timing.preview_start,1800);
        assert_eq!(target.delay_ms(),200); assert_eq!(target.styles()[0].values.size,41.0);
        let mut other=Subtitles::default(); other.set_embedded_tracks(vec![track(10,"text")]); assert!(other.select(Some(0)));
        other.push_text(10,1000,2000,"unique"); assert!(!other.apply_snapshot(&snapshot));
        assert_eq!(other.delay_ms(),0); assert_eq!(other.live[0].timing.preview_start,1000);
        let mut duplicates=Subtitles::default(); duplicates.set_embedded_tracks(vec![track(9,"text")]); assert!(duplicates.select(Some(0)));
        duplicates.push_text(9,1000,2000,"unique"); duplicates.push_text(9,1000,2000,"unique"); assert!(!duplicates.apply_snapshot(&snapshot));
        assert_eq!(duplicates.live[0].timing.preview_start,1000); assert_eq!(duplicates.live[1].timing.preview_start,1000);
        fn external(path:&str) -> Subtitles {
            let mut s=Subtitles::default();
            s.external.push(External { path:path.into(), cues:vec![Cue::new(1000,2000,"external".into(),"Default".into())], styles:vec![SubtitleStyle::default()], authored_default_style:false, encoding:65001, resolution:(384,288), vobsub:None, vob_track:None, vob_forced_default:None, label:path.into(), sup:None });
            assert!(s.select(Some(0))); s
        }
        let mut source_ext=external("one.srt"); source_ext.external[0].cues[0].timing.preview_start=1200; source_ext.set_delay_ms(50);
        let ext_snapshot=source_ext.render_snapshot(); assert_eq!(ext_snapshot.stream(),None);
        let mut target_ext=external("one.srt"); assert!(target_ext.apply_snapshot(&ext_snapshot));
        assert_eq!(target_ext.external[0].cues[0].timing.preview_start,1200); assert_eq!(target_ext.delay_ms(),50);
        let mut wrong_ext=external("two.srt"); assert!(!wrong_ext.apply_snapshot(&ext_snapshot));
        assert_eq!(wrong_ext.external[0].cues[0].timing.preview_start,1000); assert_eq!(wrong_ext.delay_ms(),0);
    }
    #[test]
    fn snapshot_replay_validates_occurrences_atomically() {
        fn build(count:usize) -> Subtitles {
            let mut s=Subtitles::default(); s.set_embedded_tracks(vec![track(11,"text")]); assert!(s.select(Some(0)));
            for _ in 0..count { s.push_text(11,1000,4000,"same"); }
            s
        }
        let mut source=build(3);
        source.live[0].timing.start=1200; source.live[0].timing.end=3500;
        source.live[0].timing.preview_start=1300; source.live[0].timing.preview_end=3400;
        source.live[2].timing.preview_start=1600;
        source.set_delay_ms(111);
        let snapshot=source.render_snapshot();
        let mut full=build(3); assert!(full.apply_snapshot(&snapshot));
        assert_eq!((full.live[0].timing.start,full.live[0].timing.end,full.live[0].timing.preview_start,full.live[0].timing.preview_end),(1200,3500,1300,3400));
        assert_eq!(full.live[1].timing.preview_start,1000); assert_eq!(full.live[2].timing.preview_start,1600);
        assert_eq!(full.delay_ms(),111);
        for n in [0,1,2,4] {
            let mut partial=build(n); partial.set_delay_ms(5);
            assert!(!partial.apply_snapshot(&snapshot));
            assert_eq!(partial.delay_ms(),5);
            assert!(partial.live.iter().all(|cue| cue.timing.start==1000 && cue.timing.preview_start==1000 && cue.timing.preview_end==4000));
        }
    }
    #[test]
    fn snapshot_replays_duplicate_real_packets_in_occurrence_order() {
        fn replay(count:usize) -> Subtitles {
            let mut s=Subtitles::default(); s.set_embedded_tracks(vec![track(12,"subrip")]); assert!(s.select(Some(0)));
            for _ in 0..count { assert!(s.push_packet(12,1000,3000,b"same")); }
            s
        }
        let mut source=replay(2);
        source.live[0].timing.preview_end=2000;
        source.live[1].timing.preview_start=2500;
        let snapshot=source.render_snapshot();
        let mut target=replay(2); assert!(target.apply_snapshot(&snapshot));
        assert_eq!(target.visible_text(1500),"same");
        assert_eq!(target.visible_text(2200),"");
        assert_eq!(target.visible_text(3000),"same");
        let mut truncated=replay(1); assert!(!truncated.apply_snapshot(&snapshot));
        assert_eq!(truncated.visible_text(2200),"same");
    }
    #[test]
    fn dvbsub_alias_uses_broadcast_bitmap_path() {
        let sample=vec![32,0,15,20,0,1,0,5,0,0,3,0,2,15,16,0,1,0,8,5,4,1,0,0,1,0,1,
            15,17,0,1,0,16,1,0,0,2,0,1,12,0,0,0,0,2,0,0,0,0,
            15,18,0,1,0,8,0,0,1,33,81,240,90,0,
            15,19,0,1,0,12,0,2,0,0,5,0,0,18,1,1,0,0,15,128,0,1,0,0,255];
        let mut subs=Subtitles::default(); subs.set_embedded_tracks(vec![track(12,"dvbsub")]); assert!(subs.select(Some(0)));
        assert!(subs.push_packet(12,100,1000,&sample));
        let mut pixels=[0u8;24]; subs.overlay(150,3,2,&mut pixels).unwrap();
        assert!(pixels.iter().any(|p| *p != 0));
        subs.clear_on_seek(); let mut blank=[0u8;24]; subs.overlay(150,3,2,&mut blank).unwrap(); assert_eq!(blank,[0;24]);
    }
}
#[repr(C)]
struct AssExportStyle { size:i64, color:i64, opacity:i64, weight:i64, italic:i64, underline:i64, alignment:i64, margin_l:i64, margin_r:i64, margin_v:i64, charset:i64, outline:i64, shadow:i64 }
impl From<&SubtitleStyle> for AssExportStyle {
    fn from(s: &SubtitleStyle) -> Self {
        let v = s.values;
        Self { size:(v.size.round() as i64).max(1), color:i64::from(v.colors[0]), opacity:i64::from(v.opacity[0]), weight:i64::from(v.weight), italic:i64::from(v.italic), underline:i64::from(v.underline), alignment:i64::from(v.alignment), margin_l:i64::from(v.margins[0]), margin_r:i64::from(v.margins[1]), margin_v:i64::from(v.margins[3]), charset:i64::from(v.charset), outline:v.outline.round() as i64, shadow:v.shadow.round() as i64 }
    }
}
/// Basic style used by the UI presenter. Color uses 0xRRGGBB ordering.
#[derive(Clone, Debug)]
pub struct SubtitleRenderStyle { pub face: String, pub size: f64, pub color: u32, pub opacity: u8 }
#[derive(Clone)]
pub struct CaptionSnapshot {
    pub starts: Vec<i64>,
    pub ends: Vec<i64>,
    selected: usize,
    generation: u64,
    edit_epoch: u64,
}
#[derive(Clone, Copy)]
struct CaptionCursor { index: usize, selected: usize, generation: u64, edit_epoch: u64 }
pub struct CaptionShift {
    pub target: i64,
    cursor: CaptionCursor,
    before: Vec<Timing>,
    after: Vec<Timing>,
}
#[derive(Default)]
pub struct Subtitles {
    embedded: Vec<SubtitleTrack>,
    external: Vec<External>,
    selected: Option<usize>,
    live: Vec<Cue>,
    delay: i64,
    revision: u64,
    sessions: u32,
    embedded_data: Vec<EmbeddedData>,
    global_style: SubtitleStyle,
    styles_revision: u64,
    track_generation: u64,
    edit_epoch: u64,
    caption_cursor: Option<CaptionCursor>,
    text_index: std::cell::RefCell<Option<TextIndexCache>>,
    text_collision: std::cell::RefCell<Option<TextCollisionCache>>,
    text_collision_epoch: std::cell::Cell<u64>,
    pgs_history: Vec<u8>,
    pgs_chunks: Vec<(usize, i64)>,
    pgs_frames: Vec<PgsFrame>,
    pgs_checkpoint: usize,
    forced_only: bool,
    forced_override: Option<bool>,
    xsub: crate::xsub::Stream,
    canvas: (u32, u32),
}

impl Subtitles {
    /// A complete authored external text cue list; embedded live packets and
    /// bitmap tracks do not constitute a complete, seekable cue index.
    pub fn caption_snapshot(&self) -> Option<CaptionSnapshot> {
        let selected = self.selected?;
        let track = self.external.get(selected.checked_sub(self.embedded.len())?)?;
        if track.vobsub.is_some() || track.sup.is_some() || track.cues.is_empty() { return None; }
        Some(CaptionSnapshot {
            starts: track.cues.iter().map(|c| c.timing.preview_start).collect(),
            ends: track.cues.iter().map(|c| c.timing.preview_end).collect(),
            selected, generation: self.track_generation, edit_epoch: self.edit_epoch,
        })
    }
    pub fn remember_caption(&mut self, snapshot: &CaptionSnapshot, index: usize) -> bool {
        let Some(current) = self.caption_snapshot() else { self.caption_cursor = None; return false; };
        if snapshot.selected != current.selected || snapshot.generation != current.generation || snapshot.edit_epoch != current.edit_epoch || snapshot.starts != current.starts || snapshot.ends != current.ends || index >= current.starts.len() {
            self.caption_cursor = None; return false;
        }
        self.caption_cursor = Some(CaptionCursor { index, selected: current.selected, generation: current.generation, edit_epoch: current.edit_epoch });
        true
    }
    pub fn clear_caption_cursor(&mut self) { self.caption_cursor = None; }
    /// Prepare without mutating so the caller can validate/perform the seek.
    pub fn prepare_caption_shift(&self, delta: i64) -> Option<CaptionShift> {
        let cursor = self.caption_cursor?;
        let snapshot = self.caption_snapshot()?;
        if cursor.selected != snapshot.selected || cursor.generation != snapshot.generation || cursor.edit_epoch != snapshot.edit_epoch { return None; }
        let before: Vec<Timing> = self.cues().iter().map(|c| c.timing).collect();
        let mut after = before.clone();
        if unsafe { redux_commands_caption_shift(after.as_mut_ptr(), after.len(), cursor.index as u64, delta) } == 0 { return None; }
        unsafe { redux_subtitles_preview(after.as_mut_ptr(), after.len()); }
        let target = after.get(cursor.index)?.preview_start;
        if target < 0 { return None; }
        Some(CaptionShift { target, cursor, before, after })
    }
    pub fn commit_caption_shift(&mut self, plan: CaptionShift) -> bool {
        let Some(snapshot) = self.caption_snapshot() else { return false; };
        if plan.cursor.selected != snapshot.selected || plan.cursor.generation != snapshot.generation || plan.cursor.edit_epoch != snapshot.edit_epoch || self.cues().iter().map(|c| c.timing).ne(plan.before.iter().copied()) { return false; }
        let Some(index) = snapshot.selected.checked_sub(self.embedded.len()) else { return false; };
        let Some(track) = self.external.get_mut(index) else { return false; };
        if track.cues.len() != plan.after.len() { return false; }
        for (cue, timing) in track.cues.iter_mut().zip(plan.after) { cue.timing = timing; }
        self.bump();
        self.edit_epoch = self.edit_epoch.wrapping_add(1);
        self.caption_cursor = Some(CaptionCursor { edit_epoch: self.edit_epoch, ..plan.cursor });
        true
    }
    pub fn set_canvas(&mut self, width: u32, height: u32) { self.canvas = (width, height); }
    pub fn set_codec_tag(&mut self, stream: i32, tag: u32) { if let Some(entry) = self.embedded_data.iter_mut().find(|entry| entry.stream == stream) { entry.codec_tag = tag; } }
    pub fn render_snapshot(&self) -> RenderSnapshot {
        let stream = self.selected.and_then(|i| self.embedded.get(i)).map(|t| t.stream_index);
        let mut timing = std::collections::HashMap::<SnapshotCueKey, Vec<Option<Timing>>>::new();
        let has_edits=self.cues().iter().any(|cue|{let t=cue.timing;t.start!=t.original_start || t.end!=t.original_end || t.preview_start!=t.original_start || t.preview_end!=t.original_end});
        if !has_edits {
            // No occurrence matching is required for an unedited cue set.
        } else if let Some(groups)=group_snapshot_occurrences(self.cues()) {
            let mut occurrences=std::collections::HashMap::<usize,(SnapshotCueKey,Vec<Option<Timing>>)>::new();
            for (cue,group) in self.cues().iter().zip(groups) {
                let t=cue.timing;
                let edited=t.start!=t.original_start || t.end!=t.original_end || t.preview_start!=t.original_start || t.preview_end!=t.original_end;
                occurrences.entry(group).or_insert_with(||(SnapshotCueKey::from(cue),Vec::new())).1.push(edited.then_some(t));
            }
            for (_, (key,entries)) in occurrences {if entries.iter().any(Option::is_some){timing.insert(key,entries);}}
        } else {
            for cue in self.cues() {
                let t = cue.timing;
                let edited = t.start != t.original_start || t.end != t.original_end || t.preview_start != t.original_start || t.preview_end != t.original_end;
                timing.entry(SnapshotCueKey::from(cue)).or_default().push(edited.then_some(t));
            }
            timing.retain(|_, entries| entries.iter().any(Option::is_some));
        }
        let external = self.selected.and_then(|i| i.checked_sub(self.embedded.len())).and_then(|i| self.external.get(i)).map(|t| (t.path.clone(), t.vob_track));
        RenderSnapshot { stream, external, delay:self.delay, forced_only:self.forced_only(), canvas:self.canvas, global_style:self.global_style.clone(), styles:self.styles().to_vec(), timing }
    }
    /// Apply after complete preroll. Returns false without changing state if a
    /// stream or edited cue group does not match the snapshot occurrence count.
    pub fn apply_snapshot(&mut self, config: &RenderSnapshot) -> bool {
        let stream = self.selected.and_then(|i| self.embedded.get(i)).map(|t| t.stream_index);
        let external = self.selected.and_then(|i| i.checked_sub(self.embedded.len())).and_then(|i| self.external.get(i)).map(|t| (t.path.clone(), t.vob_track));
        if (stream.is_none() && external.is_none()) || stream != config.stream || external != config.external { return false; }
        let groups:Vec<_>=config.timing.iter().collect();
        let matches=match match_snapshot_occurrences(self.cues(),&groups) {
            Some(Some(matches))=>matches,
            Some(None)=>return false,
            None=>{
                let mut indexes=std::collections::HashMap::<SnapshotCueKey,Vec<usize>>::new();
                for (i,cue) in self.cues().iter().enumerate(){indexes.entry(SnapshotCueKey::from(cue)).or_default().push(i);}
                if groups.iter().any(|(key,entries)|indexes.get(*key).is_none_or(|found|found.len()!=entries.len())){return false}
                groups.iter().flat_map(|(key,_)|indexes.get(*key).into_iter().flatten().copied()).collect()
            }
        };
        self.delay = config.delay;
        self.canvas = config.canvas;
        self.global_style = config.global_style.clone();
        if let Some(styles) = self.styles_mut() { *styles = config.styles.clone(); }
        self.set_forced_only(config.forced_only);
        let mut at=0usize;
        for (_, entries) in groups {
            let Some(selected) = self.selected else { unreachable!() };
            let cues = if selected < self.embedded.len() { &mut self.live } else { &mut self.external[selected - self.embedded.len()].cues };
            for timing in entries {
                let index=matches[at];at+=1;
                let Some(timing) = timing else { continue; };
                let target = &mut cues[index].timing;
                target.start = timing.start; target.end = timing.end;
                target.preview_start = timing.preview_start; target.preview_end = timing.preview_end;
            }
        }
        self.bump();
        true
    }
    pub fn delay_ms(&self) -> i32 { self.delay as i32 }
    pub fn set_delay_ms(&mut self, value: i32) { self.delay = i64::from(value); }
    pub fn selected_index(&self) -> Option<usize> { self.selected }
    pub fn track_count(&self) -> usize { self.embedded.len() + self.external.len() }
    pub fn track_descriptors(&self) -> Vec<(i32, String, bool, bool, String)> { self.tracks() }
    pub fn resync_open(&self) -> bool { self.sessions != 0 }
    pub fn selection_generation(&self) -> u64 { self.track_generation }
    pub fn can_reload(&self) -> bool { self.selected.is_some() && !self.external.is_empty() }
    pub fn can_style(&self) -> bool {
        let Some(index) = self.selected else { return false };
        if index >= self.embedded.len() {
            return self.external.get(index - self.embedded.len()).is_some_and(|track| track.vobsub.is_none() && track.sup.is_none());
        }
        matches!(self.embedded[index].codec.to_ascii_lowercase().as_str(), "ass" | "ssa" | "subrip" | "srt" | "webvtt" | "text" | "mov_text" | "dvb_teletext")
    }
    pub fn forced_only(&self) -> bool {
        if let Some(enabled) = self.forced_override { return enabled }
        if let Some(index) = self.selected {
            let intrinsic = if index >= self.embedded.len() { self.external.get(index - self.embedded.len()).and_then(|s| s.vob_forced_default) } else { self.embedded_data.get(index).and_then(|s| s.vob_forced_default) };
            if let Some(enabled) = intrinsic { return enabled }
        }
        self.forced_only
    }
    pub fn set_forced_only(&mut self, enabled: bool) {
        self.forced_only = enabled;
        self.forced_override = Some(enabled);
        for entry in &self.embedded_data { vob_lock(&entry.vobsub).set_forced_only(enabled); }
        for track in &self.external { if let Some(vobsub) = &track.vobsub { vob_lock(vobsub).set_forced_only(enabled); } }
    }
    /// Changes only local state; caller must select the decoder stream first.
    pub fn select(&mut self, index: Option<usize>) -> bool {
        if index.is_some_and(|i| i >= self.track_count()) { return false }
        if let Some(i) = index.and_then(|i| i.checked_sub(self.embedded.len())) {
            if let Some(track) = self.external.get(i) {
                if let (Some(vobsub), Some(language)) = (&track.vobsub, track.vob_track) {
                    if !vob_lock(vobsub).set_track(language) { return false }
                }
            }
        }
        if self.selected != index { self.selected = index; self.clear_embedded(); self.track_generation = self.track_generation.wrapping_add(1); self.bump(); }
        true
    }
    pub fn set_embedded_tracks(&mut self, tracks: Vec<SubtitleTrack>) {
        let forced_override = self.forced_override;
        self.embedded_data = tracks.iter().map(|track| {
            let mut vobsub = crate::vobsub::VobSub::default();
            if let Some(enabled) = forced_override { vobsub.set_forced_only(enabled); }
            EmbeddedData { stream: track.stream_index, extradata: Vec::new(), styles: vec![SubtitleStyle::default()], resolution: (384,288), vobsub: std::sync::Arc::new(std::sync::Mutex::new(vobsub)), vob_forced_default: None, broadcast: crate::broadcast::Broadcast::default(), codec_tag: 0 }
        }).collect();
        self.embedded = tracks;
        self.track_generation = self.track_generation.wrapping_add(1);
        self.external.clear();
        self.selected = None;
        self.clear_embedded();
        self.bump();
    }
    /// Accepts decoded UTF-8 subtitle text, never compressed packets.
    pub fn push_text(&mut self, stream_index: i32, start_ms: i64, end_ms: i64, text: &str) {
        if end_ms <= start_ms || self.selected.and_then(|i| self.embedded.get(i)).map(|t| t.stream_index) != Some(stream_index) { return; }
        self.live.push(Cue::new(start_ms, end_ms, text.to_owned(), "Default".into()));
        self.bump();
    }
    /// Accepts a UTF-8 text packet or the Matroska ASS/SSA packet payload.
    /// PGS display sets and ISO mov_text samples are decoded by Blood.
    pub fn push_packet(&mut self, stream_index: i32, start_ms: i64, duration_ms: i64, data: &[u8]) -> bool {
        let Some(track) = self.selected.and_then(|i| self.embedded.get(i)) else { return false };
        if track.stream_index != stream_index { return false }
        let codec = track.codec.to_ascii_lowercase();
        if matches!(codec.as_str(), "hdmv_pgs_subtitle" | "pgssub" | "pgs") { return self.push_pgs(start_ms, data); }
        if matches!(codec.as_str(), "dvb_subtitle" | "dvbsub" | "dvb_teletext") {
            let canonical = if codec == "dvbsub" { "dvb_subtitle" } else { &codec };
            return self.embedded_data.iter_mut().find(|entry| entry.stream == stream_index).is_some_and(|entry| entry.broadcast.packet(canonical, start_ms, duration_ms, data));
        }
        if matches!(codec.as_str(), "xsub" | "dxsb" | "dxsa") {
            let tag = self.embedded_data.iter().find(|entry| entry.stream == stream_index).map_or(0, |entry| entry.codec_tag);
            let tag = if tag == 0 && codec == "dxsb" { u32::from_le_bytes(*b"DXSB") } else if tag == 0 && codec == "dxsa" { u32::from_le_bytes(*b"DXSA") } else { tag };
            return self.xsub.packet(data, self.canvas, tag);
        }
        if matches!(codec.as_str(), "dvd_subtitle" | "dvdsub" | "vobsub") {
            return self.embedded_data.iter_mut().find(|entry| entry.stream == stream_index).is_some_and(|entry| vob_lock(&entry.vobsub).packet(start_ms, duration_ms, data));
        }
        let kind = match codec.as_str() {
            "ass" | "ssa" => 1,
            "subrip" | "srt" | "webvtt" | "text" => 0,
            "mov_text" => 2,
            _ => return false,
        };
        let Some(end) = start_ms.checked_add(duration_ms) else { return false };
        let Some(cap) = data.len().checked_add(128) else { return false };
        let mut packed = vec![0u8; cap];
        let n = unsafe { if kind == 2 { redux_subtitles_mov_text(data.as_ptr(), data.len(), start_ms, end, packed.as_mut_ptr(), packed.len()) } else { redux_subtitles_packet(data.as_ptr(), data.len(), kind, start_ms, end, packed.as_mut_ptr(), packed.len()) } };
        let Ok(n) = usize::try_from(n) else { return false };
        if n == 0 || n > packed.len() { return false }
        let Some(mut cues) = unpack(&packed[..n]) else { return false };
        if kind == 1 {
            let mut margins=[0u64;3];
            if unsafe { redux_subtitles_packet_margins(data.as_ptr(),data.len(),margins.as_mut_ptr(),margins.len()) } != 1 { return false }
            if let Some(cue)=cues.first_mut() { cue.margins=margins; }
        }
        if kind == 2 && cues.len() == 1 && cues[0].text.is_empty() {
            for cue in &mut self.live { unsafe { redux_subtitles_clear_at(&mut cue.timing, start_ms); } }
            self.bump();
            return true;
        }
        self.live.append(&mut cues);
        self.bump();
        true
    }
    pub fn clear_on_seek(&mut self) { self.clear_embedded(); self.bump(); }
    // Blood owns interval ordering and overlap selection; ordinals preserve
    // source order and distinguish duplicate events. Rebuild only on mutation.
    fn visible_indices(&self,position_ms:i64)->Vec<usize> {
        let cues=self.cues();
        if cues.is_empty(){return Vec::new()}
        let fallback=||cues.iter().enumerate().filter_map(|(i,c)| (unsafe{redux_subtitles_visible(c.timing.preview_start,c.timing.preview_end,position_ms,self.delay)}!=0).then_some(i)).collect();
        if cues.len()>1_000_000{return fallback()}
        let mut cache=self.text_index.borrow_mut();
        let stale=cache.as_ref().is_none_or(|c|c.revision!=self.revision || c.selected!=self.selected || c.generation!=self.track_generation || c.count!=cues.len());
        if stale {
            let mut timings=Vec::new();let mut entries=Vec::new();
            if timings.try_reserve_exact(cues.len()).is_err() || entries.try_reserve_exact(cues.len()).is_err(){return fallback()}
            timings.extend(cues.iter().map(|cue|cue.timing));entries.resize(cues.len(),TextIndexEntry::default());
            let n=unsafe{redux_subtitles_index_build(timings.as_ptr(),timings.len(),entries.as_mut_ptr(),entries.len())};
            if n<0 || n as usize>entries.len(){return fallback()}
            entries.truncate(n as usize);
            *cache=Some(TextIndexCache{revision:self.revision,selected:self.selected,generation:self.track_generation,count:cues.len(),entries});
        }
        let Some(index)=cache.as_ref() else{return fallback()};
        let mut output=vec![0u64;128.min(cues.len())];
        let n=unsafe{redux_subtitles_index_query(index.entries.as_ptr(),index.entries.len(),position_ms,self.delay,output.as_mut_ptr(),output.len())};
        let Ok(n)=usize::try_from(n) else{return fallback()};
        if n>cues.len(){return fallback()}
        if n>output.len() {
            if output.try_reserve_exact(n-output.len()).is_err(){return fallback()}
            output.resize(n,0);
            if unsafe{redux_subtitles_index_query(index.entries.as_ptr(),index.entries.len(),position_ms,self.delay,output.as_mut_ptr(),output.len())}!=n as u64{return fallback()}
        }
        output.truncate(n);
        let result:Option<Vec<usize>>=output.into_iter().map(|i|usize::try_from(i).ok().filter(|&i|i<cues.len())).collect();
        result.unwrap_or_else(fallback)
    }
    pub fn visible_text(&self, position_ms: i64) -> String {
        let mut visible: Vec<String> = self.visible_indices(position_ms).into_iter().map(|i|display(&self.cues()[i].text)).filter(|text| !text.is_empty()).collect();
        if let (Some(broadcast), Some(time)) = (self.selected_broadcast(), position_ms.checked_sub(self.delay)) {
            let text = broadcast.text(time); if !text.is_empty() { visible.push(text); }
        }
        visible.join("\n")
    }
    fn clear_text_collision(&self) {
        if self.text_collision.borrow_mut().take().is_some_and(|cache|cache.records.iter().any(|r|r.offset!=0)) {
            self.text_collision_epoch.set(self.text_collision_epoch.get().wrapping_add(1));
        }
    }
    fn text_collision_offsets(&self,position_ms:i64,width:u32,height:u32,plain:&str,plain_style:&SubtitleRenderStyle,plain_font:crate::compositor::FontOptions,plain_effect:crate::compositor::EffectOptions,cues:&[(usize,&Cue)])->Result<std::collections::HashMap<usize,i64>,String> {
        let mut offsets=std::collections::HashMap::new();
        let pixels=(width as usize).checked_mul(height as usize).filter(|&n|n>0 && n<=32*1024*1024 && width<=8192 && height<=8192).ok_or("Invalid subtitle dimensions")?;
        let mut candidates=Vec::new();
        for &(index,cue) in cues.iter().filter(|(_,cue)|cue.rich) {
            let selected=self.cue_style(cue);
            let elapsed=position_ms.saturating_sub(self.delay).saturating_sub(cue.timing.preview_start).max(0);
            let duration=cue.timing.preview_end.saturating_sub(cue.timing.preview_start);
            if let Some(alignment)=render::collision_alignment(&cue.text,&selected,elapsed,duration)? {
                let text=display(&cue.text);
                if !text.is_empty(){candidates.push((index,cue,selected,elapsed,duration,alignment,text));}
            }
        }
        let previous={
            let cache=self.text_collision.borrow();
            cache.as_ref().filter(|c|c.selected==self.selected && c.generation==self.track_generation && c.edit_epoch==self.edit_epoch && c.width==width && c.height==height && position_ms>=c.position).map(|c|c.records.clone()).unwrap_or_default()
        };
        if candidates.is_empty(){self.clear_text_collision();return Ok(offsets)}
        if candidates.len()==1 && plain.is_empty() && previous.is_empty(){self.clear_text_collision();return Ok(offsets)}
        if candidates.len()+usize::from(!plain.is_empty())>128 || pixels.checked_mul(candidates.len()+usize::from(!plain.is_empty())).is_none_or(|n|n>128*1024*1024) {
            self.clear_text_collision();return Ok(offsets)
        }
        let mut scratch=vec![0u8;pixels.checked_mul(4).ok_or("Invalid subtitle buffer")?];
        let mut records=Vec::with_capacity(candidates.len()+1);
        let bounds=|image:&[u8]|->Result<Option<[i64;4]>,String>{let mut rect=[0i64;4];let status=unsafe{redux_subtitles_collision_bounds(image.as_ptr(),image.len(),width.into(),height.into(),rect.as_mut_ptr(),rect.len())};match status {1=>Ok(Some(rect)),0=>Ok(None),_=>Err("Could not measure subtitle collision bounds".into())}};
        if !plain.is_empty() {
            crate::compositor::overlay_with_effects(width,height,&mut scratch,plain,plain_style,plain_font,plain_effect)?;
            if let Some(r)=bounds(&scratch)? {records.push((i64::MIN,TextCollision{id:0,left:r[0],top:r[1],right:r[2],bottom:r[3],layer:0,alignment:2,fixed:2,offset:0}));}
        }
        for &(index,cue,ref selected,elapsed,duration,alignment,ref text) in &candidates {
            scratch.fill(0);
            render::overlay_with_styles(width,height,&mut scratch,&cue.text,text,selected,self.styles(),self.resolution(),elapsed,duration)?;
            if let Some(r)=bounds(&scratch)? {records.push((cue.timing.preview_start,TextCollision{id:index as u64+1,left:r[0],top:r[1],right:r[2],bottom:r[3],layer:cue.timing.layer,alignment,fixed:0,offset:0}));}
        }
        records.sort_by_key(|(start,r)|(r.layer,*start,r.id));
        let mut current:Vec<_>=records.into_iter().map(|(_,r)|r).collect();
        if unsafe{redux_subtitles_collision_place(current.as_mut_ptr(),current.len(),previous.as_ptr(),previous.len())}!=1 {self.clear_text_collision();return Ok(offsets)}
        for r in &current {if r.id!=0 && r.offset!=0 {offsets.insert((r.id-1) as usize,r.offset);}}
        let changed=previous.iter().filter(|r|r.offset!=0).map(|r|(r.id,r.offset)).ne(current.iter().filter(|r|r.offset!=0).map(|r|(r.id,r.offset)));
        if changed {self.text_collision_epoch.set(self.text_collision_epoch.get().wrapping_add(1));}
        *self.text_collision.borrow_mut()=Some(TextCollisionCache{selected:self.selected,generation:self.track_generation,edit_epoch:self.edit_epoch,width,height,position:position_ms,records:current});
        Ok(offsets)
    }
    pub fn overlay(&self, position_ms: i64, width: u32, height: u32, bgra: &mut [u8]) -> Result<(), String> {
        let style = self.render_style();
        if let Some(frame) = self.visible_pgs(position_ms) {
            let pixels = if self.forced_only { &frame.forced_pixels } else { &frame.pixels };
            let ok = unsafe { redux_subtitles_pgs_blend(pixels.as_ptr(), pixels.len(), frame.width, frame.height, bgra.as_mut_ptr(), bgra.len(), u64::from(width), u64::from(height), u32::from(style.opacity)) };
            if ok == 0 { return Err("Could not composite PGS subtitle".into()) }
        }
        if let Some(frame) = self.visible_sup(position_ms)? {
            let pixels = if self.forced_only { &frame.forced_pixels } else { &frame.pixels };
            let ok = unsafe { redux_subtitles_pgs_blend(pixels.as_ptr(), pixels.len(), frame.width, frame.height, bgra.as_mut_ptr(), bgra.len(), u64::from(width), u64::from(height), u32::from(style.opacity)) };
            if ok == 0 { return Err("Could not composite SUP subtitle".into()) }
        }
        if let (Some(vobsub), Some(time)) = (self.selected_vobsub(), position_ms.checked_sub(self.delay)) {
            let mut bitmap = vec![0u8; bgra.len()];
            vobsub.overlay(time, width, height, &mut bitmap)?;
            let ok = unsafe { redux_subtitles_pgs_blend(bitmap.as_ptr(), bitmap.len(), u64::from(width), u64::from(height), bgra.as_mut_ptr(), bgra.len(), u64::from(width), u64::from(height), u32::from(style.opacity)) };
            if ok == 0 { return Err("Could not composite DVD subtitle".into()) }
        }
        if let (Some(broadcast), Some(time)) = (self.selected_broadcast(), position_ms.checked_sub(self.delay)) {
            let mut bitmap = vec![0u8; bgra.len()];
            broadcast.overlay(time, width, height, &mut bitmap)?;
            let ok = unsafe { redux_subtitles_pgs_blend(bitmap.as_ptr(), bitmap.len(), u64::from(width), u64::from(height), bgra.as_mut_ptr(), bgra.len(), u64::from(width), u64::from(height), u32::from(style.opacity)) };
            if ok == 0 { return Err("Could not composite broadcast subtitle".into()) }
        }
        if self.selected_xsub() && !self.forced_only() {
            if let Some(time) = position_ms.checked_sub(self.delay) { self.xsub.overlay(time, self.canvas, width, height, bgra, style.opacity)?; }
        }
        let mut cues: Vec<(usize,&Cue)> = self.visible_indices(position_ms).into_iter().map(|i|(i,&self.cues()[i])).collect();
        cues.sort_by_key(|(_,c)| c.timing.layer);
        let mut plain: Vec<String> = cues.iter().filter(|(_,c)| !c.rich).map(|(_,c)| display(&c.text)).filter(|text| !text.is_empty()).collect();
        if let (Some(broadcast), Some(time)) = (self.selected_broadcast(), position_ms.checked_sub(self.delay)) { let text = broadcast.text(time); if !text.is_empty() { plain.push(text); } }
        let plain = plain.join("\n");
        let font=self.render_plain_font();let effect=self.render_plain_effect();
        let offsets=self.text_collision_offsets(position_ms,width,height,&plain,&style,font,effect,&cues)?;
        crate::compositor::overlay_with_effects(width, height, bgra, &plain, &style, font, effect)?;
        for (index,cue) in cues.into_iter().filter(|(_,c)| c.rich) {
            let selected = self.cue_style(cue);
            let elapsed = position_ms.saturating_sub(self.delay).saturating_sub(cue.timing.preview_start).max(0);
            let duration = cue.timing.preview_end.saturating_sub(cue.timing.preview_start);
            render::overlay_with_styles_offset(width, height, bgra, &cue.text, &display(&cue.text), &selected, self.styles(), self.resolution(), elapsed, duration,offsets.get(&index).copied().unwrap_or(0))?;
        }
        Ok(())
    }
    pub fn display_revision(&self, position_ms: i64) -> u64 {
        let mut hash = 14695981039346656037 ^ self.edit_epoch ^ self.text_collision_epoch.get().rotate_left(17);
        let mut cues: Vec<&Cue> = self.visible_indices(position_ms).into_iter().map(|i|&self.cues()[i]).collect();
        cues.sort_by_key(|c| c.timing.layer);
        if let Some(frame) = self.visible_pgs(position_ms).filter(|_| self.render_style().opacity != 0) {
            let opacity = self.render_style().opacity;
            let fingerprint = if self.forced_only { frame.forced_fingerprint } else { frame.fingerprint };
            let data = [fingerprint.to_le_bytes().as_slice(), frame.width.to_le_bytes().as_slice(), frame.height.to_le_bytes().as_slice(), &[opacity]].concat();
            hash = unsafe { redux_subtitles_hash(data.as_ptr(), data.len(), hash) };
        }
        if let Ok(Some(frame)) = self.visible_sup(position_ms) {
            let opacity = self.render_style().opacity;
            if opacity != 0 {
                let fingerprint = if self.forced_only { frame.forced_fingerprint } else { frame.fingerprint };
                let data = [fingerprint.to_le_bytes().as_slice(), frame.width.to_le_bytes().as_slice(), frame.height.to_le_bytes().as_slice(), &[opacity]].concat();
                hash = unsafe { redux_subtitles_hash(data.as_ptr(), data.len(), hash) };
            }
        }
        if let (Some(vobsub), Some(time)) = (self.selected_vobsub(), position_ms.checked_sub(self.delay)) {
            let opacity = self.render_style().opacity;
            let revision = vobsub.revision(time);
            if opacity != 0 && revision != 0 {
                let data = [revision.to_le_bytes().as_slice(), &[opacity]].concat();
                hash = unsafe { redux_subtitles_hash(data.as_ptr(), data.len(), hash) };
            }
        }
        if let (Some(broadcast), Some(time)) = (self.selected_broadcast(), position_ms.checked_sub(self.delay)) {
            let revision = broadcast.revision(time);
            let data = [revision.to_le_bytes().as_slice(), &[self.render_style().opacity]].concat();
            hash = unsafe { redux_subtitles_hash(data.as_ptr(), data.len(), hash) };
        }
        if self.selected_xsub() && !self.forced_only() {
            if let Some(time) = position_ms.checked_sub(self.delay) {
                let revision = self.xsub.revision(time);
                let opacity = self.render_style().opacity;
                if revision != 0 && opacity != 0 {
                    let data = [revision.to_le_bytes().as_slice(), self.canvas.0.to_le_bytes().as_slice(), self.canvas.1.to_le_bytes().as_slice(), &[opacity]].concat();
                    hash = unsafe { redux_subtitles_hash(data.as_ptr(), data.len(), hash) };
                }
            }
        }
        let style = self.render_style();
        let mut plain: Vec<String> = cues.iter().filter(|c| !c.rich).map(|c| display(&c.text)).filter(|text| !text.is_empty()).collect();
        if let (Some(broadcast), Some(time)) = (self.selected_broadcast(), position_ms.checked_sub(self.delay)) { let text = broadcast.text(time); if !text.is_empty() { plain.push(text); } }
        let plain = plain.join("\n");
        let font=self.render_plain_font();let effect=self.render_plain_effect();
        if !plain.is_empty() && (style.opacity != 0 || crate::compositor::has_visible_effects(effect)) {
            hash = unsafe { redux_subtitles_hash(plain.as_ptr(), plain.len(), hash) };
            hash = unsafe { redux_subtitles_hash(style.face.as_ptr(), style.face.len(), hash) };
            for value in [style.size.to_bits(), u64::from(style.color), u64::from(style.opacity)] { let bytes = value.to_le_bytes(); hash = unsafe { redux_subtitles_hash(bytes.as_ptr(), bytes.len(), hash) }; }
            for value in [font.weight,font.charset,font.italic,font.underline,font.strikeout,effect.outline_color,effect.outline_opacity,effect.shadow_color,effect.shadow_opacity] {let bytes=value.to_le_bytes();hash=unsafe{redux_subtitles_hash(bytes.as_ptr(),bytes.len(),hash)};}
            for value in [effect.outline.to_bits(),effect.shadow.to_bits()] {let bytes=value.to_le_bytes();hash=unsafe{redux_subtitles_hash(bytes.as_ptr(),bytes.len(),hash)};}
        }
        for cue in cues.into_iter().filter(|c| c.rich) {
            let style = self.cue_style(cue);
            let elapsed = position_ms.saturating_sub(self.delay).saturating_sub(cue.timing.preview_start).max(0);
            let duration = cue.timing.preview_end.saturating_sub(cue.timing.preview_start);
            if let Some(key) = render::fingerprint_with_styles(&cue.text, &display(&cue.text), &style, self.styles(), self.resolution(), elapsed, duration) {
                hash = unsafe { redux_subtitles_hash(key.as_ptr(), key.len(), hash) };
            }
        }
        hash
    }
    fn clear_embedded(&mut self) {
        self.clear_text_collision();
        self.text_index.get_mut().take();
        self.live.clear(); self.pgs_history.clear(); self.pgs_chunks.clear(); self.pgs_frames.clear(); self.pgs_checkpoint = 0; self.xsub.clear_on_seek();
        for entry in &mut self.embedded_data { vob_lock(&entry.vobsub).clear_on_seek(); entry.broadcast.clear_on_seek(); }
    }
    fn reject_pgs(&mut self) -> bool {
        self.pgs_history.truncate(self.pgs_checkpoint);
        self.pgs_chunks.retain(|(start, _)| *start < self.pgs_checkpoint);
        false
    }
    fn push_pgs(&mut self, timestamp_ms: i64, data: &[u8]) -> bool {
        if timestamp_ms < 0 || data.is_empty() || self.pgs_history.len().checked_add(data.len()).is_none_or(|n| n > 64 * 1024 * 1024) { return false }
        let offset = self.pgs_history.len();
        self.pgs_chunks.push((offset, timestamp_ms));
        self.pgs_history.extend_from_slice(data);
        let mut header = [0u8; 48];
        let required = unsafe { redux_subtitles_pgs_decode(self.pgs_history.as_ptr(), self.pgs_history.len(), header.as_mut_ptr(), header.len()) };
        if required == u64::MAX {
            return self.reject_pgs();
        }
        if required == 0 { return true }
        let Ok(size) = usize::try_from(required) else { return self.reject_pgs() };
        if !(48..=48 + 8294400 * 8).contains(&size) { return self.reject_pgs() }
        let field = |n: usize| u64::from_le_bytes(header[n..n + 8].try_into().unwrap());
        let (width, height, pcs, pixels, compact, forced) = (field(0), field(8), field(16), field(24), field(32), field(40));
        let canvas_size = width.checked_mul(height).and_then(|n| n.checked_mul(4));
        let total = pixels.checked_add(forced).and_then(|n| usize::try_from(n).ok()).and_then(|n| n.checked_add(48));
        if width == 0 || height == 0 || width > 8192 || height > 8192 || (pixels != 0 && canvas_size != Some(pixels)) || (forced != 0 && canvas_size != Some(forced)) || total != Some(size) { return self.reject_pgs() }
        let Ok(pcs) = usize::try_from(pcs) else { return self.reject_pgs() };
        let Some(&(_, start)) = self.pgs_chunks.iter().rev().find(|(at, _)| *at <= pcs) else { return self.reject_pgs() };
        if self.pgs_frames.last().is_some_and(|frame| start < frame.start) { return self.reject_pgs() }
        let (bitmap, forced_bitmap) = if pixels == 0 && forced == 0 { (Vec::new(), Vec::new()) } else {
            let mut packed = vec![0u8; size];
            if unsafe { redux_subtitles_pgs_decode(self.pgs_history.as_ptr(), self.pgs_history.len(), packed.as_mut_ptr(), packed.len()) } != required { return self.reject_pgs() }
            packed.drain(..48);
            let forced_bitmap = packed.split_off(pixels as usize);
            (packed, forced_bitmap)
        };
        if let Some(last) = self.pgs_frames.last_mut() { last.end = Some(start); }
        if !bitmap.is_empty() {
            let fingerprint = unsafe { redux_subtitles_hash(bitmap.as_ptr(), bitmap.len(), 14695981039346656037) };
            let forced_fingerprint = unsafe { redux_subtitles_hash(forced_bitmap.as_ptr(), forced_bitmap.len(), 14695981039346656037) };
            self.pgs_frames.push(PgsFrame { start, end: None, width, height, pixels: bitmap, forced_pixels: forced_bitmap, fingerprint, forced_fingerprint });
        }
        let mut total: usize = self.pgs_frames.iter().map(|frame| frame.pixels.len() + frame.forced_pixels.len()).sum();
        while self.pgs_frames.len() > 64 || total > 128 * 1024 * 1024 {
            let frame = self.pgs_frames.remove(0); total -= frame.pixels.len() + frame.forced_pixels.len();
        }
        if let Ok(compact) = usize::try_from(compact) {
            if compact > 0 && compact < self.pgs_history.len() {
                let start_time = self.pgs_chunks.iter().rev().find(|(at, _)| *at <= compact).map(|(_, t)| *t).unwrap_or(timestamp_ms);
                self.pgs_history.drain(..compact);
                self.pgs_chunks.retain(|(at, _)| *at >= compact);
                for (at, _) in &mut self.pgs_chunks { *at -= compact; }
                if self.pgs_chunks.first().is_none_or(|(at, _)| *at != 0) { self.pgs_chunks.insert(0, (0, start_time)); }
            }
        }
        self.pgs_checkpoint = self.pgs_history.len();
        true
    }
    fn visible_pgs(&self, position_ms: i64) -> Option<&PgsFrame> {
        self.selected.and_then(|i| self.embedded.get(i))?;
        let position = position_ms.checked_sub(self.delay)?;
        self.pgs_frames.iter().rev().find(|frame| position >= frame.start && frame.end.is_none_or(|end| position < end) && (!self.forced_only || !frame.forced_pixels.is_empty()))
    }
    fn selected_vobsub(&self) -> Option<std::sync::MutexGuard<'_,crate::vobsub::VobSub>> {
        let index = self.selected?;
        if index >= self.embedded.len() { return self.external.get(index - self.embedded.len())?.vobsub.as_ref().map(vob_lock) }
        let codec = self.embedded[index].codec.to_ascii_lowercase();
        if matches!(codec.as_str(), "dvd_subtitle" | "dvdsub" | "vobsub") { Some(vob_lock(&self.embedded_data.get(index)?.vobsub)) } else { None }
    }
    fn selected_broadcast(&self) -> Option<&crate::broadcast::Broadcast> {
        let index = self.selected?;
        let track = self.embedded.get(index)?;
        if matches!(track.codec.to_ascii_lowercase().as_str(), "dvb_subtitle" | "dvbsub" | "dvb_teletext") { Some(&self.embedded_data.get(index)?.broadcast) } else { None }
    }
    fn selected_xsub(&self) -> bool {
        self.selected.and_then(|i| self.embedded.get(i)).is_some_and(|track| matches!(track.codec.to_ascii_lowercase().as_str(), "xsub" | "dxsb" | "dxsa"))
    }
    fn visible_sup(&self, position_ms: i64) -> Result<Option<std::sync::Arc<PgsFrame>>,String> {
        let Some(index) = self.selected else { return Ok(None) };
        if index < self.embedded.len() { return Ok(None) }
        let Some(sup) = self.external.get(index - self.embedded.len()).and_then(|track| track.sup.as_ref()) else { return Ok(None) };
        let Some(time) = position_ms.checked_sub(self.delay) else { return Ok(None) };
        let frame = sup.frame_at(time)?;
        Ok(frame.filter(|f| if self.forced_only { !f.forced_pixels.is_empty() } else { !f.pixels.is_empty() }))
    }
    fn bump(&mut self) { self.revision = self.revision.wrapping_add(1).max(1); self.styles_revision = self.styles_revision.wrapping_add(1).max(1); }
    fn cues(&self) -> &[Cue] {
        match self.selected { Some(i) if i >= self.embedded.len() => self.external.get(i - self.embedded.len()).map(|t| t.cues.as_slice()).unwrap_or(&[]), Some(_) => &self.live, None => &[] }
    }
    fn styles(&self) -> &[SubtitleStyle] {
        match self.selected { Some(i) if i >= self.embedded.len() => &self.external[i - self.embedded.len()].styles, Some(i) => self.embedded_data.get(i).map(|s| s.styles.as_slice()).unwrap_or(&[]), None => &[] }
    }
    fn cue_style(&self, cue:&Cue)->SubtitleStyle {
        let mut style=self.styles().iter().find(|s| s.name==cue.style).or_else(||self.styles().iter().find(|s|s.name=="Default")).unwrap_or(&self.global_style).clone();
        if cue.margins[0]!=0 {style.values.margins[0]=cue.margins[0] as i32;}
        if cue.margins[1]!=0 {style.values.margins[1]=cue.margins[1] as i32;}
        if cue.margins[2]!=0 {style.values.margins[2]=cue.margins[2] as i32;style.values.margins[3]=cue.margins[2] as i32;}
        style
    }
    fn resolution(&self) -> (u32, u32) {
        match self.selected { Some(i) if i >= self.embedded.len() => self.external[i - self.embedded.len()].resolution, Some(i) => self.embedded_data.get(i).map(|s| s.resolution).unwrap_or((384,288)), None => (384, 288) }
    }
    pub fn set_embedded_ass_header(&mut self, header: &[u8]) {
        if let Some(stream) = self.selected.and_then(|i| self.embedded.get(i)).map(|t| t.stream_index) { self.set_extradata(stream, header); }
    }
    pub fn set_extradata(&mut self, stream: i32, bytes: &[u8]) {
        let Some(index) = self.embedded.iter().position(|t| t.stream_index == stream) else { return };
        let codec = self.embedded[index].codec.to_ascii_lowercase();
        let entry = &mut self.embedded_data[index];
        entry.extradata = bytes.to_vec();
        if matches!(codec.as_str(), "ass" | "ssa") {
            entry.styles = parse_styles(bytes.strip_suffix(&[0]).unwrap_or(bytes));
            entry.resolution = parse_resolution(bytes.strip_suffix(&[0]).unwrap_or(bytes));
        } else if matches!(codec.as_str(), "dvd_subtitle" | "dvdsub" | "vobsub") {
            if vob_lock(&entry.vobsub).set_extradata(bytes) { entry.vob_forced_default = idx_forced(bytes); }
        }
        self.styles_revision = self.styles_revision.wrapping_add(1).max(1);
    }
    fn styles_mut(&mut self) -> Option<&mut Vec<SubtitleStyle>> {
        match self.selected { Some(i) if i >= self.embedded.len() => self.external.get_mut(i - self.embedded.len()).map(|t| &mut t.styles), Some(i) => self.embedded_data.get_mut(i).map(|s| &mut s.styles), None => None }
    }
    fn render_plain_font(&self) -> crate::compositor::FontOptions {
        let style=self.styles().iter().find(|s|s.name=="Default").or_else(||self.styles().first()).unwrap_or(&self.global_style);
        let v=&style.values;
        crate::compositor::FontOptions{weight:v.weight,charset:v.charset,italic:v.italic,underline:v.underline,strikeout:v.strikeout}
    }
    fn render_plain_effect(&self) -> crate::compositor::EffectOptions {
        let style=self.styles().iter().find(|s|s.name=="Default").or_else(||self.styles().first()).unwrap_or(&self.global_style);
        let v=&style.values;
        crate::compositor::EffectOptions{outline:v.outline,shadow:v.shadow,outline_color:v.colors[2],outline_opacity:v.opacity[2],shadow_color:v.colors[3],shadow_opacity:v.opacity[3]}
    }
    pub fn render_style(&self) -> SubtitleRenderStyle {
        let style = self.styles().iter().find(|s| s.name == "Default").or_else(|| self.styles().first()).unwrap_or(&self.global_style);
        SubtitleRenderStyle { face: style.face.clone(), size: style.values.size, color: style.values.colors[0] as u32, opacity: style.values.opacity[0].clamp(0, 255) as u8 }
    }
    fn tracks(&self) -> Vec<(i32, String, bool, bool, String)> {
        self.embedded.iter().map(|t| (t.title.clone().or_else(|| t.language.clone()).unwrap_or_else(|| t.codec.clone()), false, String::new()))
            .chain(self.external.iter().map(|t| (t.label.clone(), true, t.path.clone())))
            .enumerate().map(|(i, (name, ext, path))| (i as i32, name, self.selected == Some(i), ext, path)).collect()
    }
}

fn parse_idx_tracks(data: &[u8]) -> Option<Vec<(u32,String)>> {
    let cap = data.len().checked_mul(4)?.checked_add(64)?;
    let mut packed = vec![0u8; cap];
    let n = unsafe { redux_subtitles_idx_tracks(data.as_ptr(), data.len(), packed.as_mut_ptr(), packed.len()) };
    let n = usize::try_from(n).ok()?;
    if n > packed.len() { return None }
    let mut bytes = &packed[..n];
    let mut tracks = Vec::new();
    while !bytes.is_empty() {
        let head = bytes.get(..16)?;
        let index = u32::try_from(u64::from_le_bytes(head[..8].try_into().ok()?)).ok()?;
        let len = usize::try_from(u64::from_le_bytes(head[8..].try_into().ok()?)).ok()?;
        bytes = &bytes[16..];
        let name = std::str::from_utf8(bytes.get(..len)?).ok()?.to_owned();
        bytes = &bytes[len..];
        tracks.push((index,name));
    }
    Some(tracks)
}

fn idx_forced(data: &[u8]) -> Option<bool> {
    let data = data.strip_suffix(&[0]).unwrap_or(data);
    match unsafe { redux_subtitles_idx_forced(data.as_ptr(), data.len()) } { 0 => Some(false), 1 => Some(true), _ => None }
}

fn parse(data: &[u8]) -> Vec<Cue> {
    unsafe {
        let Some(size) = data.len().checked_mul(4).and_then(|n| n.checked_add(64)) else { return Vec::new() };
        let mut packed = vec![0u8; size];
        let required = redux_subtitles_parse(data.as_ptr(), data.len(), packed.as_mut_ptr(), packed.len());
        let Ok(size) = usize::try_from(required) else { return Vec::new() };
        if size > packed.len() {
            packed.resize(size, 0);
            if redux_subtitles_parse(data.as_ptr(), data.len(), packed.as_mut_ptr(), packed.len()) != required { return Vec::new() }
        }
        let Some(mut cues)=unpack(&packed[..size]) else {return Vec::new()};
        if cues.iter().any(|cue|cue.rich) {
            let Some(count)=cues.len().checked_mul(3) else {return Vec::new()};
            let mut margins=vec![0u64;count];
            if redux_subtitles_file_margins(data.as_ptr(),data.len(),margins.as_mut_ptr(),margins.len()) != count as u64 {return Vec::new()}
            for (cue,values) in cues.iter_mut().zip(margins.chunks_exact(3)) {cue.margins.copy_from_slice(values);}
        }
        cues
    }
}

fn parse_microdvd(data: &[u8], fps: f64) -> Vec<Cue> {
    let Some(cap) = data.len().checked_mul(6).and_then(|n| n.checked_add(64)) else { return Vec::new() };
    let mut packed = vec![0; cap];
    let n = unsafe { redux_subtitles_microdvd(data.as_ptr(), data.len(), fps, packed.as_mut_ptr(), packed.len()) };
    let Ok(n) = usize::try_from(n) else { return Vec::new() };
    if n > packed.len() {
        packed.resize(n, 0);
        if unsafe { redux_subtitles_microdvd(data.as_ptr(), data.len(), fps, packed.as_mut_ptr(), packed.len()) } != n as u64 { return Vec::new() }
    }
    unpack(&packed[..n]).unwrap_or_default()
}

fn parse_sami(data: &[u8]) -> Vec<Cue> {
    let Some(cap) = data.len().checked_mul(6).and_then(|n| n.checked_add(64)) else { return Vec::new() };
    let mut packed = vec![0; cap];
    let n = unsafe { redux_subtitles_parse_sami(data.as_ptr(), data.len(), packed.as_mut_ptr(), packed.len()) };
    let Ok(n) = usize::try_from(n) else { return Vec::new() };
    if n > packed.len() {
        packed.resize(n, 0);
        if unsafe { redux_subtitles_parse_sami(data.as_ptr(), data.len(), packed.as_mut_ptr(), packed.len()) } != n as u64 { return Vec::new() }
    }
    unpack(&packed[..n]).unwrap_or_default()
}

fn parse_sami_tracks(data: &[u8]) -> Option<Vec<(String, Vec<Cue>)>> {
    let mut dummy = 0u8;
    let n = unsafe { redux_subtitles_sami_tracks(data.as_ptr(), data.len(), &mut dummy, 0) };
    let size = usize::try_from(n).ok()?;
    let mut packed = vec![0; size];
    if unsafe { redux_subtitles_sami_tracks(data.as_ptr(), data.len(), packed.as_mut_ptr(), size) } != n { return None }
    let mut bytes = packed.as_slice();
    let mut tracks = Vec::new();
    while !bytes.is_empty() {
        let header = bytes.get(..16)?;
        let name_len = usize::try_from(u64::from_le_bytes(header[..8].try_into().ok()?)).ok()?;
        let cue_len = usize::try_from(u64::from_le_bytes(header[8..].try_into().ok()?)).ok()?;
        bytes = &bytes[16..];
        let name = std::str::from_utf8(bytes.get(..name_len)?).ok()?.to_owned();
        bytes = &bytes[name_len..];
        let cues = unpack(bytes.get(..cue_len)?)?;
        bytes = &bytes[cue_len..];
        tracks.push((name, cues));
    }
    Some(tracks)
}

fn parse_styles(data: &[u8]) -> Vec<SubtitleStyle> {
    let source=data;
    let Some(cap) = data.len().checked_mul(4).and_then(|n| n.checked_add(64)) else { return vec![SubtitleStyle::default()] };
    let mut bytes = vec![0; cap];
    let Ok(n) = usize::try_from(unsafe { redux_subtitles_styles(data.as_ptr(), data.len(), bytes.as_mut_ptr(), bytes.len()) }) else { return vec![SubtitleStyle::default()] };
    if n > bytes.len() {
        bytes.resize(n, 0);
        if unsafe { redux_subtitles_styles(data.as_ptr(), data.len(), bytes.as_mut_ptr(), bytes.len()) } != n as u64 { return vec![SubtitleStyle::default()] }
    }
    let mut data = &bytes[..n];
    let mut styles = Vec::new();
    while !data.is_empty() {
        let Some(header) = data.get(..104) else { return vec![SubtitleStyle::default()] };
        let number = |i| u64::from_le_bytes(header[i..i + 8].try_into().unwrap());
        let (Ok(name_len), Ok(face_len)) = (usize::try_from(number(0)), usize::try_from(number(8))) else { return vec![SubtitleStyle::default()] };
        let Some(total) = name_len.checked_add(face_len) else { return vec![SubtitleStyle::default()] };
        let charset = number(16) as i32;
        let size = number(24) as f64 / 1000.0;
        let color = number(32) as i32;
        let opacity = number(40) as i32;
        let weight = number(48) as i32;
        let italic = number(56) as i32;
        let underline = number(64) as i32;
        let alignment = number(72) as i32;
        let margins = [number(80) as i32, number(88) as i32, number(96) as i32, number(96) as i32];
        data = &data[104..];
        let Some(fields) = data.get(..total) else { return vec![SubtitleStyle::default()] };
        let (Ok(name), Ok(face)) = (std::str::from_utf8(&fields[..name_len]), std::str::from_utf8(&fields[name_len..])) else { return vec![SubtitleStyle::default()] };
        let mut style = SubtitleStyle::default();
        style.name = name.to_owned(); style.face = face.to_owned(); style.values.charset = charset;
        style.values.size = size; style.values.colors[0] = color; style.values.opacity[0] = opacity;
        style.values.weight = weight; style.values.italic = italic; style.values.underline = underline; style.values.alignment = alignment; style.values.margins = margins;
        styles.push(style);
        data = &data[total..];
    }
    if styles.is_empty() { styles.push(SubtitleStyle::default()); }
    else if let Some(count)=styles.len().checked_mul(2) {
        let mut scales=vec![0u64;count];
        if unsafe {redux_subtitles_ass_style_scales(source.as_ptr(),source.len(),scales.as_mut_ptr(),scales.len())} == count as u64 {
            for (style,values) in styles.iter_mut().zip(scales.chunks_exact(2)) {style.values.scale_x=values[0] as f64/1000.0; style.values.scale_y=values[1] as f64/1000.0;}
        }
    }
    styles
}

fn parse_resolution(data: &[u8]) -> (u32, u32) {
    let value = unsafe { redux_subtitles_ass_resolution(data.as_ptr(), data.len()) };
    ((value >> 32) as u32, value as u32)
}

impl SupTrack {
    fn new(data: Vec<u8>) -> Result<Self,String> {
        if data.len() > 256 * 1024 * 1024 { return Err("SUP file is too large".into()) }
        let mut index = vec![0u8; data.len().saturating_add(16)];
        let n = unsafe { redux_subtitles_sup_index(data.as_ptr(), data.len(), index.as_mut_ptr(), index.len()) };
        let n = usize::try_from(n).map_err(|_| "Invalid SUP index")?;
        if n == 0 || n > index.len() || n % 16 != 0 { return Err("Invalid SUP index".into()) }
        let mut entries = Vec::new();
        for row in index[..n].chunks_exact(16) {
            let time = i64::try_from(u64::from_le_bytes(row[..8].try_into().unwrap())).map_err(|_| "Invalid SUP timestamp")?;
            let end = usize::try_from(u64::from_le_bytes(row[8..].try_into().unwrap())).map_err(|_| "Invalid SUP offset")?;
            if end > data.len() || entries.last().is_some_and(|(t, e)| *t > time || *e >= end) { return Err("Invalid SUP ordering".into()) }
            entries.push((time,end));
        }
        let track = Self { data, entries, cache: std::cell::RefCell::new(None) };
        track.frame_at(track.entries[0].0)?;
        Ok(track)
    }
    fn frame_at(&self, time: i64) -> Result<Option<std::sync::Arc<PgsFrame>>,String> {
        let count = self.entries.partition_point(|(start,_)| *start <= time);
        if count == 0 { return Ok(None) }
        let i = count - 1;
        if let Some((cached, frame)) = &*self.cache.borrow() { if *cached == i { return Ok(Some(frame.clone())) } }
        let end = self.entries[i].1;
        let mut header = [0u8;48];
        let n = unsafe { redux_subtitles_pgs_decode(self.data.as_ptr(), end, header.as_mut_ptr(), header.len()) };
        let size = usize::try_from(n).map_err(|_| "Invalid SUP presentation")?;
        if !(48..=48 + 8294400 * 8).contains(&size) { return Err("Invalid SUP presentation".into()) }
        let field = |at:usize| u64::from_le_bytes(header[at..at+8].try_into().unwrap());
        let (width,height,pixels,forced) = (field(0),field(8),field(24),field(40));
        let canvas = width.checked_mul(height).and_then(|n| n.checked_mul(4));
        let total = pixels.checked_add(forced).and_then(|n| usize::try_from(n).ok()).and_then(|n| n.checked_add(48));
        if width == 0 || height == 0 || width > 8192 || height > 8192 || (pixels != 0 && canvas != Some(pixels)) || (forced != 0 && canvas != Some(forced)) || total != Some(size) { return Err("Invalid SUP geometry".into()) }
        let (bitmap,forced_bitmap) = if size == 48 { (Vec::new(),Vec::new()) } else {
            let mut packed = vec![0u8;size];
            if unsafe { redux_subtitles_pgs_decode(self.data.as_ptr(), end, packed.as_mut_ptr(), packed.len()) } != n { return Err("Invalid SUP image".into()) }
            packed.drain(..48);
            let forced_bitmap = packed.split_off(pixels as usize);
            (packed,forced_bitmap)
        };
        let fingerprint = unsafe { redux_subtitles_hash(bitmap.as_ptr(), bitmap.len(), 14695981039346656037) };
        let forced_fingerprint = unsafe { redux_subtitles_hash(forced_bitmap.as_ptr(), forced_bitmap.len(), 14695981039346656037) };
        let frame = std::sync::Arc::new(PgsFrame { start:self.entries[i].0, end:self.entries.get(i+1).map(|entry|entry.0), width,height,pixels:bitmap,forced_pixels:forced_bitmap,fingerprint,forced_fingerprint });
        *self.cache.borrow_mut() = Some((i,frame.clone()));
        Ok(Some(frame))
    }
}
fn display(text: &str) -> String {
    let mut bytes = vec![0; text.len()];
    let n = unsafe { redux_subtitles_display(text.as_ptr(), text.len(), bytes.as_mut_ptr(), bytes.len()) } as usize;
    if n > bytes.len() { return String::new() }
    String::from_utf8(bytes[..n].to_vec()).unwrap_or_default()
}
fn unpack(mut bytes: &[u8]) -> Option<Vec<Cue>> {
    let mut cues = Vec::new();
    while !bytes.is_empty() {
        let header = bytes.get(..64)?;
        let number = |i| u64::from_le_bytes(header[i..i + 8].try_into().unwrap());
        let start = i64::try_from(number(0)).ok()?;
        let end = i64::try_from(number(8)).ok()?;
        let text_len = usize::try_from(number(16)).ok()?;
        let style_len = usize::try_from(number(24)).ok()?;
        let actor_len = usize::try_from(number(32)).ok()?;
        let effect_len = usize::try_from(number(40)).ok()?;
        let layer = i64::try_from(number(48)).ok()?.checked_sub(2147483648)?;
        let rich = number(56) != 0;
        if !(i64::from(i32::MIN)..=i64::from(i32::MAX)).contains(&layer) { return None }
        bytes = &bytes[64..];
        let style_end = text_len.checked_add(style_len)?;
        let actor_end = style_end.checked_add(actor_len)?;
        let total = actor_end.checked_add(effect_len)?;
        let fields = bytes.get(..total)?;
        let text = std::str::from_utf8(&fields[..text_len]).ok()?.to_owned();
        let style = std::str::from_utf8(&fields[text_len..style_end]).ok()?.to_owned();
        let actor = std::str::from_utf8(&fields[style_end..actor_end]).ok()?.to_owned();
        let effect = std::str::from_utf8(&fields[actor_end..]).ok()?.to_owned();
        let mut cue = Cue::new(start, end, text, style);
        cue.actor = actor; cue.effect = effect; cue.timing.layer = layer; cue.rich = rich;
        cues.push(cue);
        bytes = &bytes[total..];
    }
    Some(cues)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_subtitle_tracks(ctx: *mut c_void, visit: Option<unsafe extern "C" fn(*mut c_void, i32, *const u16, i32, i32, *const u16)>) -> i32 {
    let Some(visit) = visit else { return 0 };
    let rows = crate::with_player(|p| crate::tracks::disc_subtitle_rows(p).unwrap_or_else(|| p.subtitles.tracks()));
    for (id, name, selected, external, path) in rows {
        unsafe { visit(ctx, id, crate::wide(&name).as_ptr(), selected as i32, external as i32, crate::wide(&path).as_ptr()) };
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn mpc_select_subtitle_track(index: i32) -> i32 {
    crate::with_player(|p| {
        if let Some(ok) = crate::tracks::select_disc_subtitle(p, index) { return i32::from(ok); }
        let Ok(i) = usize::try_from(index) else { return 0 };
        if i >= p.subtitles.embedded.len() + p.subtitles.external.len() { return 0 }
        let stream = p.subtitles.embedded.get(i).map(|t| t.stream_index);
        if !p.select_embedded_subtitle(stream) { return 0 }
        i32::from(p.subtitles.select(Some(i)))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mpc_subtitle_off() -> i32 {
    crate::with_player(|p| {
        if !p.select_embedded_subtitle(None) { return 0 }
        i32::from(p.subtitles.select(None))
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn mpc_set_subtitle_delay(delay: i32) -> i32 {
    crate::with_player(|p| { p.subtitles.delay = i64::from(delay); 1 })
}

#[cfg(windows)]
fn decode_codepage(bytes: &[u8], codepage: u32) -> Option<String> {
    #[link(name = "kernel32")]
    unsafe extern "system" { fn MultiByteToWideChar(codepage: u32, flags: u32, input: *const u8, len: i32, output: *mut u16, cap: i32) -> i32; }
    let len = i32::try_from(bytes.len()).ok()?;
    if len == 0 { return Some(String::new()) }
    let n = unsafe { MultiByteToWideChar(codepage, 8, bytes.as_ptr(), len, std::ptr::null_mut(), 0) };
    if n <= 0 { return None }
    let mut out = vec![0u16; n as usize];
    if unsafe { MultiByteToWideChar(codepage, 8, bytes.as_ptr(), len, out.as_mut_ptr(), n) } != n { return None }
    String::from_utf16(&out).ok()
}
#[cfg(not(windows))]
fn decode_codepage(_bytes: &[u8], _codepage: u32) -> Option<String> { None }

#[cfg(windows)]
fn system_codepage() -> u32 {
    #[link(name = "kernel32")]
    unsafe extern "system" { fn GetACP() -> u32; }
    unsafe { GetACP() }
}
#[cfg(not(windows))]
fn system_codepage() -> u32 { 0 }

fn decode_subtitle_bytes(bytes: &[u8]) -> Option<(String, u32)> {
    let encoding = unsafe { redux_subtitle_encoding_detect(bytes.as_ptr(), bytes.len(), i32::from(std::str::from_utf8(bytes).is_ok()), system_codepage() as i32) } as u32;
    let text = if matches!(encoding, 12000 | 12001) {
        let little = bytes[0] == 0xff;
        let payload = &bytes[4..];
        if payload.len() % 4 != 0 { return None }
        payload.chunks_exact(4).map(|b| {
            let word = [b[0], b[1], b[2], b[3]];
            char::from_u32(if little { u32::from_le_bytes(word) } else { u32::from_be_bytes(word) })
        }).collect::<Option<String>>()?
    } else if matches!(encoding, 1200 | 1201) {
        let little = encoding == 1200;
        let marked = bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]);
        let payload = if marked { &bytes[2..] } else { bytes };
        if payload.len() % 2 != 0 { return None }
        let words: Vec<u16> = payload.chunks_exact(2).map(|b| if little { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) }).collect();
        String::from_utf16(&words).ok()?
    } else if encoding == 65001 {
        let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
        std::str::from_utf8(bytes).ok()?.to_owned()
    } else if encoding == 54936 && bytes.starts_with(&[0x84, 0x31, 0x95, 0x33]) {
        decode_codepage(&bytes[4..], encoding)?
    } else { decode_codepage(bytes, encoding)? };
    Some((text, encoding))
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_load_subtitle(id: u32, path: *const u16, _original: *const u16, _video: *const u16) -> i32 {
    if path.is_null() { return 0 }
    let path = unsafe { crate::wide_string(path) };
    let reused = crate::with_player(|p| {
        if p.current_id() != id { return Some(-1) }
        let existing = p.subtitles.external.iter().position(|track| track.path.eq_ignore_ascii_case(&path));
        let Some(index) = existing else { return None };
        if !p.select_embedded_subtitle(None) { return Some(0) }
        let selected = p.subtitles.embedded.len() + index;
        p.subtitles.select(Some(selected));
        Some(1)
    });
    if let Some(result) = reused { return result }
    let subtitle_path = std::path::Path::new(&path);
    let bitmap = subtitle_path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("idx"))
        || (subtitle_path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("sub")) && subtitle_path.with_extension("idx").is_file());
    if bitmap {
        let mut vobsub = crate::vobsub::VobSub::default();
        if let Err(error) = vobsub.load(&path) { crate::set_error(&error); return 0 }
        let idx_path = if subtitle_path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("sub")) { subtitle_path.with_extension("idx") } else { subtitle_path.to_path_buf() };
        let idx_data = match std::fs::read(&idx_path) { Ok(data) => data, Err(error) => { crate::set_error(&error.to_string()); return 0 } };
        let forced_default = idx_forced(&idx_data);
        let labels = match parse_idx_tracks(&idx_data) { Some(labels) => labels, None => { crate::set_error("Invalid VobSub track labels"); return 0 } };
        let labels: Vec<_> = labels.into_iter().filter(|(index, _)| vobsub.set_track(*index)).collect();
        let Some((first, _)) = labels.first() else { crate::set_error("VobSub has no selectable tracks"); return 0 };
        let default = crate::vobsub::default_track(&idx_data).filter(|id| labels.iter().any(|(index, _)| index == id)).unwrap_or(*first);
        if !vobsub.set_track(default) { return 0 }
        let vobsub = std::sync::Arc::new(std::sync::Mutex::new(vobsub));
        let basename = idx_path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "VobSub".into());
        return crate::with_player(|p| {
            if p.current_id() != id { return -1 }
            if !p.select_embedded_subtitle(None) { return 0 }
            if let Some(enabled) = p.subtitles.forced_override { vob_lock(&vobsub).set_forced_only(enabled); }
            let selected = p.subtitles.embedded.len() + p.subtitles.external.len() + labels.iter().position(|(id, _)| *id == default).unwrap();
            for (track, language) in labels {
                p.subtitles.external.push(External { path: path.clone(), cues: Vec::new(), styles: Vec::new(), authored_default_style: false, encoding: 65001, resolution: (384,288), vobsub: Some(vobsub.clone()), vob_track: Some(track), vob_forced_default: forced_default, label: format!("{basename} · {language}"), sup: None });
            }
            i32::from(p.subtitles.select(Some(selected)))
        });
    }
    let bytes = match std::fs::read(&path) { Ok(b) => b, Err(e) => { crate::set_error(&e.to_string()); return 0 } };
    if subtitle_path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("sup")) {
        let sup = match SupTrack::new(bytes) { Ok(sup) => sup, Err(error) => { crate::set_error(&error); return 0 } };
        return crate::with_player(|p| {
            if p.current_id() != id { return -1 }
            if !p.select_embedded_subtitle(None) { return 0 }
            p.subtitles.external.push(External { label: path.clone(), path, cues: Vec::new(), styles: Vec::new(), authored_default_style: false, encoding: 65001, resolution: (384,288), vobsub: None, vob_track: None, vob_forced_default: None, sup: Some(sup) });
            p.subtitles.selected = Some(p.subtitles.embedded.len() + p.subtitles.external.len() - 1);
            p.subtitles.track_generation = p.subtitles.track_generation.wrapping_add(1);
            p.subtitles.clear_embedded();
            p.subtitles.bump();
            1
        });
    }
    let Some((text, encoding)) = decode_subtitle_bytes(&bytes) else { crate::set_error("Subtitle encoding is not supported"); return 0 };
    let fps = crate::with_player(|p| if p.current_id() == id { Some(p.metadata.as_ref().map_or(0.0, |m| m.fps)) } else { None });
    let Some(fps) = fps else { return -1 };
    let format = unsafe { redux_subtitles_cue_format(text.as_ptr(), text.len()) };
    let mut sami_tracks = if format == 1 {
        match parse_sami_tracks(text.as_bytes()) { Some(tracks) => tracks, None => { crate::set_error("Invalid SAMI tracks"); return 0 } }
    } else { Vec::new() };
    let has_sami_classes = !sami_tracks.is_empty();
    sami_tracks.retain(|(_, cues)| !cues.is_empty());
    let cues = match format {
        1 if !has_sami_classes => parse_sami(text.as_bytes()),
        1 => Vec::new(),
        2 => parse_microdvd(text.as_bytes(), fps),
        _ => {
            let mut cues = parse(text.as_bytes());
            if cues.is_empty() {
                let ext = subtitle_path.extension().and_then(|e| e.to_str()).unwrap_or_default();
                if let Some(converted) = crate::caption_text::convert(&text, ext, fps) {
                    cues = parse(converted.as_bytes());
                }
            }
            cues
        }
    };
    let companion = std::fs::read(format!("{path}.style")).ok().and_then(|b| decode_subtitle_bytes(&b).map(|decoded| decoded.0));
    let styles = companion.as_ref().map(|s| parse_styles(s.as_bytes())).unwrap_or_else(|| parse_styles(text.as_bytes()));
    let style_source = companion.as_deref().unwrap_or(&text);
    let authored_default_style = style_source.lines().any(|line| {
        line.trim().split_once(':').is_some_and(|(key, rest)| key.eq_ignore_ascii_case("style") && rest.trim().split(',').next().is_some_and(|name| name.trim() == "Default"))
    });
    let resolution = companion.as_ref().map(|s| parse_resolution(s.as_bytes())).unwrap_or_else(|| parse_resolution(text.as_bytes()));
    if cues.is_empty() && sami_tracks.is_empty() { crate::set_error("No supported subtitle cues found"); return 0 }
    crate::with_player(|p| {
        if p.current_id() != id { return -1 }
        if !p.select_embedded_subtitle(None) { return 0 }
        let selected = p.subtitles.embedded.len() + p.subtitles.external.len();
        if sami_tracks.is_empty() { sami_tracks.push((String::new(), cues)); }
        for (language, cues) in sami_tracks {
            let label = if language.is_empty() { path.clone() } else { format!("{path} · {language}") };
            p.subtitles.external.push(External { label, path: path.clone(), cues, styles: styles.clone(), authored_default_style, encoding, resolution, vobsub: None, vob_track: None, vob_forced_default: None, sup: None });
        }
        p.subtitles.selected = Some(selected);
        p.subtitles.track_generation = p.subtitles.track_generation.wrapping_add(1);
        p.subtitles.clear_embedded();
        p.subtitles.bump();
        1
    })
}

#[repr(C)]
pub struct NativeCue {
    start: i32, end: i32, preview_start: i32, preview_end: i32,
    flags: u32, layer: i32, bitmap: i32, charset: i32,
    text: *const u16, style: *const u16, actor: *const u16,
    effect: *const u16, font: *const u16,
}

#[unsafe(no_mangle)]
pub extern "C" fn mpc_cue_session(begin: i32) {
    crate::with_player(|p| {
        if begin != 0 { p.subtitles.sessions = p.subtitles.sessions.saturating_add(1); }
        else { p.subtitles.sessions = p.subtitles.sessions.saturating_sub(1); }
    });
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_cues(ctx: *mut c_void, visit: Option<unsafe extern "C" fn(*mut c_void, *const NativeCue)>) -> u64 {
    let (revision, cues, styles) = crate::with_player(|p| {
        let sup = p.subtitles.selected.and_then(|i| i.checked_sub(p.subtitles.embedded.len())).and_then(|i| p.subtitles.external.get(i)).is_some_and(|track| track.sup.is_some());
        if p.subtitles.sessions == 0 || p.subtitles.selected.is_none() || p.subtitles.selected_vobsub().is_some() || p.subtitles.selected_broadcast().is_some() || p.subtitles.selected_xsub() || sup { (0, Vec::new(), Vec::new()) }
        else { (p.subtitles.revision, p.subtitles.cues().to_vec(), p.subtitles.styles().to_vec()) }
    });
    if let Some(visit) = visit {
        for cue in cues {
            let text = crate::wide(&cue.text);
            let style = crate::wide(&cue.style);
            let actor = crate::wide(&cue.actor);
            let effect = crate::wide(&cue.effect);
            let selected_style = styles.iter().find(|s| s.name == cue.style).or_else(|| styles.iter().find(|s| s.name == "Default"));
            let font = crate::wide(selected_style.map(|s| s.face.as_str()).unwrap_or("Arial"));
            let charset = selected_style.map(|s| s.values.charset).unwrap_or(1);
            let start = cue.timing.start.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
            let end = cue.timing.end.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
            let row = NativeCue { start, end, preview_start: cue.timing.preview_start.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32, preview_end: cue.timing.preview_end.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32, flags: cue.timing.flags as u32, layer: cue.timing.layer as i32, bitmap: 0, charset, text: text.as_ptr(), style: style.as_ptr(), actor: actor.as_ptr(), effect: effect.as_ptr(), font: font.as_ptr() };
            unsafe { visit(ctx, &row) };
        }
    }
    revision
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_cue_styles(revision: u64, since: u64, ctx: *mut c_void, visit: Option<unsafe extern "C" fn(*mut c_void, *const u16, *const u16, i32)>) -> u64 {
    let Some(visit) = visit else { return 0 };
    let (version, styles) = crate::with_player(|p| {
        if p.subtitles.sessions == 0 || p.subtitles.selected.is_none() || revision != p.subtitles.revision { return (0, Vec::new()) }
        (p.subtitles.styles_revision.max(1), p.subtitles.styles().to_vec())
    });
    if version != 0 && version != since {
        for style in styles {
            unsafe { visit(ctx, crate::wide(&style.name).as_ptr(), crate::wide(&style.face).as_ptr(), style.values.charset) }
        }
    }    version
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_cue_edit(revision: u64, indices: *const usize, count: usize, action: i32, value: *const u16) -> i32 {
    if indices.is_null() || value.is_null() || count == 0 { return 0 }
    let value = unsafe { crate::wide_string(value) };
    let indices = unsafe { std::slice::from_raw_parts(indices, count) };
    crate::with_player(|p| {
        let now = p.transport.state().position;
        let s = &mut p.subtitles;
        if s.sessions == 0 || s.selected.is_none() || s.revision != revision || count > s.cues().len() { return 0 }
        if indices.iter().any(|&i| i >= s.cues().len()) || indices.windows(2).any(|p| p[0] >= p[1]) { return 0 }
        if count != 1 && matches!(action, 8 | 9 | 10 | 15) { return 0 }
        if !matches!(action, 1..=19) { return 0 }
        let number = if matches!(action, 8 | 9 | 12) {
            match value.parse::<i64>() { Ok(n) => n, Err(_) => return 0 }
        } else if matches!(action, 5 | 6) { now } else { 0 };
        if action == 11 && value.trim().is_empty() { return 0 }
        let mut result = s.cues().to_vec();
        let targets: Vec<usize> = if action == 15 { (0..result.len()).collect() } else { indices.to_vec() };
        for &i in targets.iter().rev() {
            let cue = &mut result[i];
            match action {
                10 => cue.text = value.clone(),
                11 => cue.style = value.trim().to_owned(),
                13 => cue.actor = value.clone(),
                14 => cue.effect = value.clone(),
                16 => { let copy = cue.clone(); result.insert(i + 1, copy); },
                17 => { result.remove(i); },
                _ => if unsafe { redux_subtitles_edit_timing(&mut cue.timing, match action { 5 => 8, 6 => 9, _ => action }, number) } == 0 { return 0 },
            }
        }
        if action == 11 {
            let style_name = value.trim();
            if let Some(styles) = s.styles_mut() {
                if !styles.iter().any(|s| s.name == style_name) {
                    let mut style = SubtitleStyle::default();
                    style.name = style_name.to_owned();
                    styles.push(style);
                }
            }
        }
        let mut timing: Vec<Timing> = result.iter().map(|c| c.timing).collect();
        unsafe { redux_subtitles_preview(timing.as_mut_ptr(), timing.len()) };
        for (cue, timing) in result.iter_mut().zip(timing) { cue.timing = timing; }
        if let Some(i) = s.selected {
            if i < s.embedded.len() { s.live = result; }
            else { s.external[i - s.embedded.len()].cues = result; }
        }
        s.bump();
        s.edit_epoch = s.edit_epoch.wrapping_add(1);
        1
    })
}


struct ExportSource { revision: u64, id: u32, encoding: u32, bitmap: bool, name: Vec<u16> }

#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_subtitle_export_open(bitmap: *mut i32, encoding: *mut u32, style: *mut i32, name: *mut *const u16) -> *mut c_void {
    if bitmap.is_null() || encoding.is_null() || style.is_null() || name.is_null() { return std::ptr::null_mut() }
    let source = crate::with_player(|p| {
        let s = &p.subtitles;
        let selected = s.selected?;
        let track = s.external.get(selected.checked_sub(s.embedded.len())?)?;
        let bitmap = if let Some(vobsub) = &track.vobsub {
            if !vob_lock(vobsub).exportable(track.vob_track?) { return None }
            true
        } else {
            if track.sup.is_some() || track.cues.is_empty() { return None }
            false
        };
        let suggestion = if !p.source.is_empty() && !p.source.contains("://") { p.source.as_str() } else { "subtitle" };
        Some(Box::new(ExportSource { revision: s.revision, id: p.current_id(), encoding: track.encoding, bitmap, name: crate::wide(suggestion) }))
    });
    let Some(source) = source else { return std::ptr::null_mut() };
    unsafe { *bitmap = source.bitmap.into(); *encoding = source.encoding; *style = crate::settings::subtitle_export_style(); *name = source.name.as_ptr(); }
    Box::into_raw(source).cast()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_subtitle_export_close(source: *mut c_void) {
    if !source.is_null() { drop(unsafe { Box::from_raw(source.cast::<ExportSource>()) }); }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_subtitle_export_save(source: *mut c_void, path: *const u16, format: i32, encoding: u32, style: i32) -> i32 {
    if source.is_null() || path.is_null() || !matches!(format, 0..=5) { return 0 }
    let source = unsafe { &*source.cast::<ExportSource>() };
    if source.bitmap {
        let pair = crate::with_player(|p| {
            if p.current_id() != source.id || p.subtitles.revision != source.revision { return None }
            let selected = p.subtitles.selected?.checked_sub(p.subtitles.embedded.len())?;
            let track = p.subtitles.external.get(selected)?;
            Some(vob_lock(track.vobsub.as_ref()?).export_pair(track.vob_track?))
        });
        let Some(pair) = pair else { return -1 };
        let Some((idx, sub)) = pair else { return 0 };
        let path = std::path::PathBuf::from(unsafe { crate::wide_string(path) });
        let Some(ext) = path.extension() else { return 0 };
        if !ext.eq_ignore_ascii_case("idx") && !ext.eq_ignore_ascii_case("sub") { return 0 }
        let idx_path = path.with_extension("idx");
        let sub_path = path.with_extension("sub");
        // Preserve the caller's exact primary spelling, including extension case.
        let (idx_path, sub_path) = if ext.eq_ignore_ascii_case("idx") { (path, sub_path) } else { (idx_path, path) };
        return match write_vobsub_pair(&idx_path, &sub_path, &idx, &sub) {
            Ok(()) => 2,
            Err(e) => { crate::set_error(&e.to_string()); 0 }
        };
    }
    let state = crate::with_player(|p| {
        if p.current_id() != source.id || p.subtitles.revision != source.revision || p.subtitles.selected.is_none() { None }
        else {
            let track = p.subtitles.selected.and_then(|i| i.checked_sub(p.subtitles.embedded.len())).and_then(|i| p.subtitles.external.get(i))?;
            if track.vobsub.is_some() || track.sup.is_some() { return None }
            let custom = track.authored_default_style || track.styles.iter().find(|s| s.name == "Default").is_some_and(|s| *s != SubtitleStyle::default());
            Some((p.subtitles.cues().to_vec(), p.subtitles.styles().to_vec(), p.subtitles.delay, p.metadata.as_ref().map_or(0.0, |m| m.fps), p.subtitles.resolution(), custom))
        }
    });
    let Some((cues, mut styles, delay, fps, resolution, custom_style)) = state else { return -1 };
    let path = unsafe { crate::wide_string(path) };
    let ext = ["srt", "ssa", "ass", "sub", "smi", "psb"][format as usize];
    if !std::path::Path::new(&path).extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)) { return 0 }
    if format == 3 && !(1.0..=240.0).contains(&fps) { return 0 }
    let mut text = String::new();
    if format == 4 {
        let mut header = [0; 64];
        let n = unsafe { redux_subtitles_sami_wrapper(0, header.as_mut_ptr(), header.len()) } as usize;
        if n > header.len() { return 0 }
        let Ok(fragment) = std::str::from_utf8(&header[..n]) else { return 0 };
        text.push_str(fragment);
    }
    if matches!(format, 1 | 2) {
        let mut header = [0; 1024];
        let n = unsafe { redux_subtitles_ass_header(0, format, u64::from(resolution.0), u64::from(resolution.1), header.as_mut_ptr(), header.len()) } as usize;
        if n > header.len() { return 0 }
        let Ok(fragment) = std::str::from_utf8(&header[..n]) else { return 0 };
        text.push_str(fragment);
        if !styles.iter().any(|s| s.name == "Default") { styles.push(SubtitleStyle::default()); }
        for style in &styles {
            let mut buf = vec![0; style.name.len() + style.face.len() + 512];
            let values = AssExportStyle::from(style);
            let n = unsafe { redux_subtitles_ass_style_scaled(style.name.as_ptr(), style.name.len(), style.face.as_ptr(), style.face.len(), &values, format, (style.values.scale_x*1000.0).round() as i64, (style.values.scale_y*1000.0).round() as i64, buf.as_mut_ptr(), buf.len()) } as usize;
            if n == 0 || n > buf.len() { return 0 }
            let Ok(fragment) = std::str::from_utf8(&buf[..n]) else { return 0 };
            text.push_str(fragment);
        }
        let n = unsafe { redux_subtitles_ass_header(1, format, u64::from(resolution.0), u64::from(resolution.1), header.as_mut_ptr(), header.len()) } as usize;
        if n > header.len() { return 0 }
        let Ok(fragment) = std::str::from_utf8(&header[..n]) else { return 0 };
        text.push_str(fragment);
    }
    for (i, cue) in cues.iter().enumerate() {
        let Some(cap) = cue.text.len().checked_mul(6).and_then(|n| n.checked_add(cue.style.len() + cue.actor.len() + cue.effect.len() + 256)) else { return 0 };
        let mut bytes = vec![0; cap];
        let start = cue.timing.preview_start.saturating_add(delay);
        let end = cue.timing.preview_end.saturating_add(delay);
        let n = unsafe { if format == 0 {
            redux_subtitles_export_srt(cue.text.as_ptr(), cue.text.len(), (i + 1) as u64, start, end, bytes.as_mut_ptr(), bytes.len())
        } else if format == 5 {
            redux_subtitles_export_psb(cue.text.as_ptr(), cue.text.len(), start, end, bytes.as_mut_ptr(), bytes.len())
        } else if format == 4 {
            redux_subtitles_export_sami(cue.text.as_ptr(), cue.text.len(), start, end, bytes.as_mut_ptr(), bytes.len())
        } else if format == 3 {
            redux_subtitles_export_microdvd(cue.text.as_ptr(), cue.text.len(), start.max(0), end.max(0), fps, bytes.as_mut_ptr(), bytes.len())
        } else {
            redux_subtitles_ass_cue_margins(cue.text.as_ptr(), cue.text.len(), cue.style.as_ptr(), cue.style.len(), cue.actor.as_ptr(), cue.actor.len(), cue.effect.as_ptr(), cue.effect.len(), cue.margins.as_ptr(),cue.margins.len(),cue.timing.layer, start, end, format, bytes.as_mut_ptr(), bytes.len())
        }};
        let Ok(n) = usize::try_from(n) else { return 0 };
        if n > bytes.len() { return 0 }
        let Ok(fragment) = std::str::from_utf8(&bytes[..n]) else { return 0 };
        text.push_str(fragment);
    }
    if format == 4 {
        let mut footer = [0; 64];
        let n = unsafe { redux_subtitles_sami_wrapper(1, footer.as_mut_ptr(), footer.len()) } as usize;
        if n > footer.len() { return 0 }
        let Ok(fragment) = std::str::from_utf8(&footer[..n]) else { return 0 };
        text.push_str(fragment);
    }
    let companion = if style != 0 && custom_style && !matches!(format, 1 | 2) {
        let Some(default) = styles.iter().find(|s| s.name == "Default") else { return 0 };
        let mut header = [0; 1024];
        let n = unsafe { redux_subtitles_ass_header(0, 2, u64::from(resolution.0), u64::from(resolution.1), header.as_mut_ptr(), header.len()) } as usize;
        if n > header.len() { return 0 }
        let Ok(prefix) = std::str::from_utf8(&header[..n]) else { return 0 };
        let mut content = prefix.to_owned();
        let mut buf = vec![0; default.name.len() + default.face.len() + 512];
        let values = AssExportStyle::from(default);
        let n = unsafe { redux_subtitles_ass_style_scaled(default.name.as_ptr(), default.name.len(), default.face.as_ptr(), default.face.len(), &values, 2, (default.values.scale_x*1000.0).round() as i64, (default.values.scale_y*1000.0).round() as i64, buf.as_mut_ptr(), buf.len()) } as usize;
        if n == 0 || n > buf.len() { return 0 }
        let Ok(row) = std::str::from_utf8(&buf[..n]) else { return 0 };
        content.push_str(row);
        Some(content)
    } else { None };
    let Some(bytes) = encode_export(&text, encoding) else { return 0 };
    let companion = match companion { Some(content) => match encode_export(&content, encoding) { Some(b) => Some(b), None => return 0 }, None => None };
    if let Err(error) = std::fs::write(&path, bytes) { crate::set_error(&error.to_string()); return 0 }
    if let Some(bytes) = companion {
        if let Err(error) = std::fs::write(format!("{path}.style"), bytes) { crate::set_error(&error.to_string()); return 0 }
        return 2;
    }
    1
}

fn write_vobsub_pair(idx: &std::path::Path, sub: &std::path::Path, idx_bytes: &[u8], sub_bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut first = std::fs::OpenOptions::new().write(true).create_new(true).open(idx)?;
    let result = (|| {
        first.write_all(idx_bytes)?;
        let mut second = std::fs::OpenOptions::new().write(true).create_new(true).open(sub)?;
        if let Err(error) = second.write_all(sub_bytes) {
            drop(second);
            if let Err(cleanup) = std::fs::remove_file(sub) {
                return Err(std::io::Error::other(format!("{error}; could not remove partial {}: {cleanup}", sub.display())));
            }
            return Err(error);
        }
        Ok(())
    })();
    drop(first);
    if let Err(error) = &result {
        if let Err(cleanup) = std::fs::remove_file(idx) {
            return Err(std::io::Error::other(format!("{error}; could not remove partial {}: {cleanup}", idx.display())));
        }
    }
    result
}

fn encode_export(text: &str, encoding: u32) -> Option<Vec<u8>> {
    match encoding {
        65001 => { let mut bytes = vec![0xef, 0xbb, 0xbf]; bytes.extend_from_slice(text.as_bytes()); Some(bytes) },
        1200 | 1201 => {
            let mut bytes = if encoding == 1200 { vec![0xff, 0xfe] } else { vec![0xfe, 0xff] };
            for ch in text.encode_utf16() { let pair = if encoding == 1200 { ch.to_le_bytes() } else { ch.to_be_bytes() }; bytes.extend_from_slice(&pair); }
            Some(bytes)
        }
        20127 => encode_system_codepage(text),
        0 | 12000 | 12001 => None,
        _ => encode_codepage(text, encoding),
    }
}

#[cfg(windows)]
fn encode_system_codepage(text: &str) -> Option<Vec<u8>> {
    encode_codepage(text, system_codepage())
}
#[cfg(windows)]
fn encode_codepage(text: &str, cp: u32) -> Option<Vec<u8>> {
    #[link(name = "kernel32")]
    unsafe extern "system" { fn WideCharToMultiByte(codepage: u32, flags: u32, input: *const u16, len: i32, output: *mut u8, cap: i32, default: *const u8, used: *mut i32) -> i32; }
    let input: Vec<u16> = text.encode_utf16().collect();
    if input.is_empty() { return Some(Vec::new()) }
    let len = i32::try_from(input.len()).ok()?;
    let unicode_flags = matches!(cp, 65001 | 54936);
    let flags = if unicode_flags { 0x80 } else { 0x400 };
    let mut used = 0;
    let used_ptr = if unicode_flags { std::ptr::null_mut() } else { &mut used };
    let n = unsafe { WideCharToMultiByte(cp, flags, input.as_ptr(), len, std::ptr::null_mut(), 0, std::ptr::null(), used_ptr) };
    if n <= 0 || used != 0 { return None }
    let mut out = vec![0; n as usize];
    if unsafe { WideCharToMultiByte(cp, flags, input.as_ptr(), len, out.as_mut_ptr(), n, std::ptr::null(), used_ptr) } != n || used != 0 { return None }
    Some(out)
}
#[cfg(not(windows))]
fn encode_system_codepage(text: &str) -> Option<Vec<u8>> { text.is_ascii().then(|| text.as_bytes().to_vec()) }
#[cfg(not(windows))]
fn encode_codepage(_text: &str, _codepage: u32) -> Option<Vec<u8>> { None }

#[unsafe(no_mangle)]
pub extern "C" fn mpc_subtitle_export_saved(style: i32) { crate::settings::subtitle_export_saved(style); }

#[cfg(test)]
#[path = "subtitle_export_tests.rs"]
mod export_tests;
#[cfg(test)]
#[path = "subtitle_encoding_tests.rs"]
mod encoding_tests;
#[cfg(test)]
#[path = "subtitle_bitmap_tests.rs"]
mod bitmap_tests;
#[cfg(test)]
#[path = "subtitle_reload_tests.rs"]
mod reload_tests;







struct StyleSession {
    id: u32, selected: usize, generation: u64, saved: Vec<SubtitleStyle>, current: Vec<SubtitleStyle>, name: Vec<u16>, face: Vec<u16>,
}
fn style_session_valid(session: &StyleSession) -> bool {
    crate::with_player(|p| p.current_id() == session.id && p.subtitles.selected == Some(session.selected) && p.subtitles.track_generation == session.generation && p.subtitles.styles() == session.current.as_slice())
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_track_styles_begin(count: *mut usize) -> *mut c_void {
    if count.is_null() { return std::ptr::null_mut() }
    let session = crate::with_player(|p| {
        if !p.subtitles.can_style() { return None }
        let selected = p.subtitles.selected?;
        let styles = p.subtitles.styles().to_vec();
        if styles.is_empty() { return None }
        Some(Box::new(StyleSession { id: p.current_id(), selected, generation: p.subtitles.track_generation, saved: styles.clone(), current: styles, name: Vec::new(), face: Vec::new() }))
    });
    let Some(session) = session else { return std::ptr::null_mut() };
    unsafe { *count = session.current.len() };
    Box::into_raw(session).cast()
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_track_styles_status(session: *mut c_void) -> i32 {
    if session.is_null() { return 0 }
    if style_session_valid(unsafe { &*session.cast::<StyleSession>() }) { 1 } else { 0 }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_track_styles_refresh(session: *mut c_void, count: *mut usize) -> i32 {
    if session.is_null() || count.is_null() { return 0 }
    let session = unsafe { &mut *session.cast::<StyleSession>() };
    let styles = crate::with_player(|p| {
        if p.current_id() != session.id || p.subtitles.selected != Some(session.selected) || p.subtitles.track_generation != session.generation { return None }
        let styles = p.subtitles.styles();
        if styles.len() < session.current.len() || styles[..session.current.len()] != session.current { return None }
        Some(styles.to_vec())
    });
    let Some(styles) = styles else { return 0 };
    session.saved.extend_from_slice(&styles[session.current.len()..]);
    session.current = styles;
    unsafe { *count = session.current.len() };
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_track_style_get(session: *mut c_void, index: usize, name: *mut *const u16, face: *mut *const u16, values: *mut StyleValues) -> i32 {
    if session.is_null() || name.is_null() || face.is_null() || values.is_null() { return 0 }
    let session = unsafe { &mut *session.cast::<StyleSession>() };
    if !style_session_valid(session) { return 0 }
    let Some(style) = session.current.get(index) else { return 0 };
    session.name = crate::wide(&style.name);
    session.face = crate::wide(&style.face);
    unsafe { *name = session.name.as_ptr(); *face = session.face.as_ptr(); *values = style.values; }
    1
}
fn style_preview(session: &mut StyleSession, index: usize, style: SubtitleStyle) -> bool {
    if index >= session.current.len() || !style_session_valid(session) { return false }
    let success = crate::with_player(|p| {
        let Some(styles) = p.subtitles.styles_mut() else { return false };
        styles[index] = style.clone();
        p.subtitles.styles_revision = p.subtitles.styles_revision.wrapping_add(1).max(1);
        true
    });
    if success { session.current[index] = style; }
    success
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_track_style_reset(session: *mut c_void, index: usize) -> i32 {
    if session.is_null() { return 0 }
    let session = unsafe { &mut *session.cast::<StyleSession>() };
    let Some(original) = session.current.get(index) else { return 0 };
    let mut style = SubtitleStyle::default(); style.name = original.name.clone();
    style_preview(session, index, style) as i32
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_track_style_preview(session: *mut c_void, index: usize, values: *const StyleValues, face: *const u16) -> i32 {
    if session.is_null() || values.is_null() || face.is_null() { return 0 }
    let session = unsafe { &mut *session.cast::<StyleSession>() };
    let Some(old) = session.current.get(index) else { return 0 };
    let values = unsafe { *values };
    let face = unsafe { crate::wide_string(face) };
    let changed_float = |n: f64, old: f64, low: f64, high: f64| n == old || (n.is_finite() && (low..=high).contains(&n));
    let changed_int = |n: i32, old: i32, low: i32, high: i32| n == old || (low..=high).contains(&n);
    let before = old.values;
    if face.is_empty() || face.encode_utf16().count() >= 32
        || !changed_float(values.size, before.size, 0.01, 10000.0)
        || !changed_float(values.spacing, before.spacing, -100.0, 100.0)
        || !changed_float(values.angle, before.angle, 0.0, 359.0)
        || !changed_float(values.scale_x, before.scale_x, -10000.0, 10000.0)
        || !changed_float(values.scale_y, before.scale_y, -10000.0, 10000.0)
        || !changed_float(values.outline, before.outline, 0.0, 100.0)
        || !changed_float(values.shadow, before.shadow, 0.0, 100.0)
        || !changed_int(values.weight, before.weight, 0, 1000)
        || !changed_int(values.charset, before.charset, 0, 255)
        || !changed_int(values.border, before.border, 0, 1)
        || !changed_int(values.alignment, before.alignment, 1, 9)
        || !changed_int(values.relative, before.relative, 0, 2)
        || values.margins.iter().zip(before.margins).any(|(&v, old)| !changed_int(v, old, -10000, 10000))
        || values.opacity.iter().any(|&v| !(0..=255).contains(&v))
        || values.colors.iter().any(|&v| !(0..=0xffffff).contains(&v)) { return 0 }
    let mut style = old.clone(); style.face = face; style.values = values;
    style_preview(session, index, style) as i32
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_track_styles_apply(session: *mut c_void) -> i32 {
    if session.is_null() { return 0 }
    let session = unsafe { &mut *session.cast::<StyleSession>() };
    if !style_session_valid(session) { return 0 }
    session.saved = session.current.clone();
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_track_styles_close(session: *mut c_void) {
    if session.is_null() { return }
    let session = unsafe { Box::from_raw(session.cast::<StyleSession>()) };
    if !style_session_valid(&session) { return }
    crate::with_player(|p| {
        if let Some(styles) = p.subtitles.styles_mut() { *styles = session.saved.clone(); }
        p.subtitles.styles_revision = p.subtitles.styles_revision.wrapping_add(1).max(1);
    });
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_reset_subtitle_style() -> i32 {
    crate::with_player(|p| {
        p.subtitles.global_style = SubtitleStyle::default();
        if let Some(styles) = p.subtitles.styles_mut() { if let Some(style) = styles.iter_mut().find(|s| s.name == "Default") { *style = SubtitleStyle::default(); } }
        p.subtitles.styles_revision = p.subtitles.styles_revision.wrapping_add(1).max(1);
        1
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_set_subtitle_opacity(opacity: u8) -> i32 {
    crate::with_player(|p| {
        p.subtitles.global_style.values.opacity[0] = i32::from(opacity);
        if let Some(styles) = p.subtitles.styles_mut() { for style in styles { style.values.opacity[0] = i32::from(opacity); } }
        p.subtitles.styles_revision = p.subtitles.styles_revision.wrapping_add(1).max(1);
        1
    })
}





#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blood_cue_boundaries_and_utf16_dispatch() {
        let source = "<SaMi><SYNC Start=100><P>é<Br />世界</BODY></SAMI>";
        let mut utf16 = vec![0xff, 0xfe];
        for word in source.encode_utf16() { utf16.extend_from_slice(&word.to_le_bytes()); }
        let (text, encoding) = decode_subtitle_bytes(&utf16).unwrap();
        assert_eq!(encoding, 1200);
        assert_eq!(unsafe { redux_subtitles_cue_format(text.as_ptr(), text.len()) }, 1);
        let cues = parse_sami(text.as_bytes());
        assert_eq!(cues.len(), 1);
        assert_eq!((cues[0].timing.start, cues[0].timing.end), (100, 2147483647));
        assert_eq!(cues[0].text, "é\n世界");
        let multi = b"<SAMI><SYNC Start=100><P Class=ENCC>Hello<P class=FRCC>Salut<SYNC Start=200><P Class=ENCC>&nbsp;<P Class=FRCC>Suite</SAMI>";
        let tracks = parse_sami_tracks(multi).unwrap();
        assert_eq!(tracks.len(), 2);
        assert_eq!((&*tracks[0].0, &*tracks[0].1[0].text), ("encc", "Hello"));
        assert_eq!((&*tracks[1].0, &*tracks[1].1[1].text), ("frcc", "Suite"));
        let mut subs = Subtitles::default();
        for (language, cues) in tracks {
            subs.external.push(External { path: "synthetic.smi".into(), label: language, cues, styles: vec![SubtitleStyle::default()], authored_default_style: false, encoding: 65001, resolution: (384, 288), vobsub: None, vob_track: None, vob_forced_default: None, sup: None });
        }
        assert!(subs.select(Some(0)));
        assert_eq!(subs.visible_text(150), "Hello");
        assert!(subs.select(Some(1)));
        assert_eq!(subs.visible_text(150), "Salut");
        assert_eq!(subs.visible_text(250), "Suite");
        let micro = b"{10}{}First\n{20}{30}Next\n{40}{}Last";
        assert_eq!(unsafe { redux_subtitles_cue_format(micro.as_ptr(), micro.len()) }, 2);
        let cues = parse_microdvd(micro, 10.0);
        assert_eq!(cues.len(), 3);
        assert_eq!((cues[0].timing.start, cues[0].timing.end), (1000, 2000));
        assert_eq!((cues[2].timing.start, cues[2].timing.end), (4000, 10000));
        let malformed = b"<SAMI><SYNC Start=bad>00:00:01.000 --> 00:00:02.000\nwrong";
        assert_eq!(unsafe { redux_subtitles_cue_format(malformed.as_ptr(), malformed.len()) }, 1);
        assert!(parse_sami(malformed).is_empty());
    }

    fn track(stream_index:i32, codec:&str) -> SubtitleTrack { SubtitleTrack { stream_index, codec:codec.into(), language:None, title:None } }

    #[test]
    fn plain_font_attribute_changes_redraw_and_pixels() {
        let _blood=crate::BloodThread::enter().unwrap();
        let mut subs=Subtitles::default();subs.set_embedded_tracks(vec![track(3,"mov_text")]);assert!(subs.select(Some(0)));
        assert!(subs.push_packet(3,1000,1000,&[0,8,b'S',b'u',b'b',b't',b'i',b't',b'l',b'e']));
        let mut before=vec![0u8;400*120*4];subs.overlay(1500,400,120,&mut before).unwrap();let revision=subs.display_revision(1500);
        let values=if subs.styles().is_empty() {&mut subs.global_style.values} else {&mut subs.styles_mut().unwrap()[0].values};
        values.italic=1;values.underline=1;values.weight=900;
        let mut after=vec![0u8;400*120*4];subs.overlay(1500,400,120,&mut after).unwrap();
        assert!(before!=after,"custom font attributes did not change the rendered mask");assert_ne!(revision,subs.display_revision(1500));
    }

    #[test]
    fn custom_plain_effects_survive_snapshot_and_change_pixels() {
        let _blood=crate::BloodThread::enter().unwrap();
        let mut source=Subtitles::default();source.set_embedded_tracks(vec![track(3,"mov_text")]);assert!(source.select(Some(0)));
        assert!(source.push_packet(3,1000,1000,&[0,8,b'S',b'u',b'b',b't',b'i',b't',b'l',b'e']));
        let mut before=vec![0;400*120*4];source.overlay(1500,400,120,&mut before).unwrap();let rev=source.display_revision(1500);
        let values=if source.styles().is_empty(){&mut source.global_style.values}else{&mut source.styles_mut().unwrap()[0].values};
        values.outline=4.0;values.shadow=4.0;values.colors[2]=0x0000ff;values.colors[3]=0x00ff00;
        let mut after=vec![0;400*120*4];source.overlay(1500,400,120,&mut after).unwrap();
        assert!(before!=after);assert_ne!(rev,source.display_revision(1500));
        let snapshot=source.render_snapshot();let mut target=Subtitles::default();target.set_embedded_tracks(vec![track(3,"mov_text")]);assert!(target.select(Some(0)));
        assert!(target.push_packet(3,1000,1000,&[0,8,b'S',b'u',b'b',b't',b'i',b't',b'l',b'e']));assert!(target.apply_snapshot(&snapshot));
        let mut captured=vec![0;400*120*4];target.overlay(1500,400,120,&mut captured).unwrap();assert_eq!(captured,after);
        let values=if target.styles().is_empty(){&mut target.global_style.values}else{&mut target.styles_mut().unwrap()[0].values};values.opacity[0]=0;
        let transparent_revision=target.display_revision(1500);let mut outline_only=vec![0;400*120*4];target.overlay(1500,400,120,&mut outline_only).unwrap();
        assert!(outline_only.chunks_exact(4).any(|p|p[3]>0));
        let values=if target.styles().is_empty(){&mut target.global_style.values}else{&mut target.styles_mut().unwrap()[0].values};values.outline=0.0;values.shadow=0.0;
        assert_ne!(transparent_revision,target.display_revision(1500));
    }

    #[test]
    fn per_stream_extradata_and_mov_text_clear() {
        let mut subs = Subtitles::default();
        subs.set_embedded_tracks(vec![track(1,"ass"),track(2,"ass"),track(3,"mov_text")]);
        subs.set_extradata(1,b"[Script Info]\nPlayResX: 400\nPlayResY: 300\n[V4+ Styles]\nStyle: Default,Tahoma,40,&H00FFFFFF");
        subs.set_extradata(2,b"[V4+ Styles]\nStyle: Default,Arial,20,&H00FFFFFF");
        assert!(subs.select(Some(0))); assert_eq!(subs.render_style().face,"Tahoma");
        assert!(subs.select(Some(1))); assert_eq!(subs.render_style().face,"Arial");
        assert!(subs.select(Some(0))); assert_eq!(subs.render_style().face,"Tahoma");
        assert!(subs.select(Some(2)));
        let sample = [0,6,254,255,0,65,0,66,0,0,0,22,115,116,121,108,0,1,0,0,0,2,0,1,3,24,255,0,0,128];
        assert!(subs.push_packet(3,1000,1000,&sample));
        assert_eq!(subs.visible_text(1500),"AB");
        assert_eq!(subs.display_revision(1200),subs.display_revision(1500));
        assert!(subs.push_packet(3,1600,0,&[0,0]));
        assert_eq!(subs.visible_text(1599),"AB"); assert_eq!(subs.visible_text(1600),"");
        assert!(!subs.push_packet(3,1700,500,&[0,3,65]));
    }

    #[test]
    fn pgs_forced_palette_update_and_clear() {
        let mut subs = Subtitles::default();
        subs.set_embedded_tracks(vec![track(1,"hdmv_pgs_subtitle")]);
        assert!(subs.select(Some(0)));
        let data = [22,0,19, 0,4,0,3,16,0,1,128,0,0,1, 0,2,0,64,0,1,0,1,
            20,0,7, 0,0,1,81,240,90,255, 21,0,15, 0,2,0,192,0,0,8,0,2,0,1,1,1,0,0, 128,0,0];
        assert!(subs.push_packet(1,1000,0,&data[..5]));
        assert!(subs.push_packet(1,1000,0,&data[5..]));
        subs.set_forced_only(true);
        let mut image = [0u8;48]; subs.overlay(1500,4,3,&mut image).unwrap();
        assert!(image[22] > 248 && image[23] == 255);
        let revision = subs.display_revision(1500);
        assert_eq!(revision,subs.display_revision(1999));
        let update = [20,0,7, 0,1,1,81,240,90,128, 128,0,0];
        assert!(subs.push_packet(1,2000,0,&update));
        assert_ne!(revision,subs.display_revision(2000));
        let mut faded = [0u8;48]; subs.overlay(2000,4,3,&mut faded).unwrap();
        assert_eq!(faded[23],128);
        assert!(!subs.push_packet(1,2100,0,&[20,0,3,0,0,0]));
        let clear = [22,0,11, 0,4,0,3,16,0,2,0,0,0,0, 128,0,0];
        assert!(subs.push_packet(1,3000,0,&clear));
        let mut blank = [0u8;48]; subs.overlay(3000,4,3,&mut blank).unwrap();
        assert_eq!(blank,[0;48]);
    }

    #[test]
    fn dvd_extradata_forced_flag_and_seek() {
        let idx = b"size: 2x2\npalette: 000000, ff0000, 00ff00, 0000ff, 444444, 555555, 666666, 777777, 888888, 999999, aaaaaa, bbbbbb, cccccc, dddddd, eeeeee, ffffff\n";
        let spu = [0,36,0,6,0x90,0xa0,0,0,0,30,0,3,0x32,0x10,4,0xff,0xff,5,0,0,1,0,0,1,6,0,4,0,5,255,0,90,0,30,2,255];
        let mut subs=Subtitles::default(); subs.set_embedded_tracks(vec![track(4,"dvd_subtitle")]);
        subs.set_extradata(4,idx); assert!(subs.select(Some(0))); subs.set_forced_only(true);
        assert!(subs.push_packet(4,1000,2000,&spu));
        let mut pixels=[0u8;16]; subs.overlay(1000,2,2,&mut pixels).unwrap();
        assert_eq!(&pixels[..4],&[0,0,255,255]);
        let mut ordinary=spu; ordinary[10]=1;
        assert!(subs.push_packet(4,3000,2000,&ordinary));
        let mut blank=[0u8;16]; subs.overlay(3000,2,2,&mut blank).unwrap(); assert_eq!(blank,[0;16]);
        subs.clear_on_seek(); assert_eq!(subs.display_revision(1000),subs.display_revision(999));
    }

    fn dvb_sample() -> Vec<u8> {
        vec![32,0,15,20,0,1,0,5,0,0,3,0,2,15,16,0,1,0,8,5,4,1,0,0,1,0,1,
            15,17,0,1,0,16,1,0,0,2,0,1,12,0,0,0,0,2,0,0,0,0,
            15,18,0,1,0,8,0,0,1,33,81,240,90,0,
            15,19,0,1,0,12,0,2,0,0,5,0,0,18,1,1,0,0,15,128,0,1,0,0,255]
    }
    fn teletext_sample() -> Vec<u8> {
        const H:[u8;16]=[0x15,0x02,0x49,0x5e,0x64,0x73,0x38,0x2f,0xd0,0xc7,0x8c,0x9b,0xa1,0xb6,0xfd,0xea];
        let mut packet=vec![16,3,44]; let mut header=[H[0];44];
        header[1]=0xe4; header[2]=H[1]; header[3]=H[0]; header[9]=H[8];
        packet.extend(header.into_iter().map(u8::reverse_bits)); packet.extend([3,44]);
        let mut row=[0x20u8;44]; row[1]=0xe4; row[2]=H[9]; row[3]=H[0]; row[4..8].copy_from_slice(&[0x0b,0xc8,0x49,0x8a]);
        packet.extend(row.into_iter().map(u8::reverse_bits)); packet
    }

    #[test]
    fn broadcast_streams_use_selection_timing_overlay_and_seek() {
        let mut subs=Subtitles::default();
        subs.set_embedded_tracks(vec![track(41,"dvb_subtitle"),track(42,"dvb_teletext")]);
        assert!(!subs.can_style()); assert!(subs.select(Some(0))); assert!(!subs.can_style());
        let generation=subs.selection_generation(); assert!(subs.select(Some(0))); assert_eq!(generation,subs.selection_generation());
        let bytes=dvb_sample();
        assert!(!subs.push_packet(42,100,1000,&bytes));
        assert!(subs.push_packet(41,100,1000,&bytes[..25]));
        let pending=subs.display_revision(150);
        assert!(subs.push_packet(41,200,1000,&bytes[25..]));
        assert_ne!(pending,subs.display_revision(150));
        let mut frame=[0u8;48]; subs.overlay(150,4,3,&mut frame).unwrap();
        assert!(frame[22]>248 && frame[23]==255 && frame[26]>248 && frame[27]==255);
        assert!(subs.visible_text(150).is_empty());
        let mut expired=[0u8;48]; subs.overlay(1100,4,3,&mut expired).unwrap(); assert_eq!(expired,[0;48]);
        assert!(!subs.push_packet(41,200,0,&[15,17,0,1,0,1,1]));
        subs.clear_on_seek(); let mut blank=[0u8;48]; subs.overlay(150,4,3,&mut blank).unwrap(); assert_eq!(blank,[0;48]);
        assert!(subs.select(Some(1))); assert_ne!(generation,subs.selection_generation()); assert!(subs.can_style());
        assert!(subs.push_packet(42,2000,300,&teletext_sample()));
        assert_eq!(subs.visible_text(2000),"HI"); assert_eq!(subs.visible_text(2300),"");
        assert_ne!(subs.display_revision(2000),subs.display_revision(2300));
        subs.clear_on_seek(); assert_eq!(subs.visible_text(2000),"");
    }

    #[test]
    fn forced_toggle_changes_cached_pgs_and_style_capability() {
        let mut subs=Subtitles::default(); subs.set_embedded_tracks(vec![track(8,"hdmv_pgs_subtitle")]);
        assert!(subs.select(Some(0))); assert!(!subs.can_style()); assert!(!subs.forced_only());
        let data=[22,0,19,0,4,0,3,16,0,1,128,0,0,1,0,2,0,0,0,1,0,1,
            20,0,7,0,0,1,81,240,90,255,21,0,15,0,2,0,192,0,0,8,0,2,0,1,1,1,0,0,128,0,0];
        assert!(subs.push_packet(8,1000,0,&data));
        let initial=subs.display_revision(1500); let generation=subs.selection_generation();
        subs.set_forced_only(true); assert!(subs.forced_only()); assert_ne!(initial,subs.display_revision(1500));
        let mut blank=[0u8;48]; subs.overlay(1500,4,3,&mut blank).unwrap(); assert_eq!(blank,[0;48]);
        subs.set_forced_only(false); assert!(!subs.forced_only()); assert_eq!(initial,subs.display_revision(1500));
        assert_eq!(generation,subs.selection_generation());
    }

    #[test]
    fn ass_timed_motion_fades_scale_and_clips_render_pixels() {
        fn fixture(tags:&str)->Subtitles {
            let mut subs=Subtitles::default(); subs.set_embedded_tracks(vec![track(77,"ass")]);
            subs.set_extradata(77,b"[Script Info]\nPlayResX: 400\nPlayResY: 300\n[V4+ Styles]\nStyle: Default,Arial,40,&H00FFFFFF\n");
            assert!(subs.select(Some(0)));
            let packet=format!("0,0,Default,,0,0,0,,{{{tags}}}MMMM"); assert!(subs.push_packet(77,0,1000,packet.as_bytes())); subs
        }
        fn image(subs:&Subtitles,time:i64)->Vec<u8> { let mut p=vec![0;400*300*4]; subs.overlay(time,400,300,&mut p).unwrap(); p }
        fn bounds(p:&[u8])->Option<(usize,usize,usize,usize,u8)> {
            let(mut x0,mut y0,mut x1,mut y1,mut a)=(400,300,0,0,0);
            for(i,px) in p.chunks_exact(4).enumerate(){if px[3]>0{let x=i%400;let y=i/400;x0=x0.min(x);y0=y0.min(y);x1=x1.max(x);y1=y1.max(y);a=a.max(px[3]);}}
            (a>0).then_some((x0,y0,x1,y1,a))
        }
        let moving=fixture(r"\an7\move(20,20,220,20,0,1000)\fad(200,200)\c&H0000FF&");
        assert!(bounds(&image(&moving,0)).is_none());
        let a=bounds(&image(&moving,100)).unwrap(); let b=bounds(&image(&moving,500)).unwrap(); let c=bounds(&image(&moving,900)).unwrap();
        assert!(a.0<b.0 && b.0<c.0 && a.4<=128 && b.4>245 && c.4<=128);
        assert_ne!(moving.display_revision(100),moving.display_revision(500));
        assert_eq!(moving.display_revision(0),moving.display_revision(1000));
        let normal=fixture(r"\an7\pos(20,20)\c&H0000FF&"); let scaled=fixture(r"\an7\pos(20,20)\fscx200\fscy100\c&H0000FF&");
        let a=bounds(&image(&normal,500)).unwrap(); let b=bounds(&image(&scaled,500)).unwrap(); assert!(b.2-b.0>(a.2-a.0)*3/2);
        let clip=fixture(r"\an7\pos(20,20)\clip(0,0,40,300)\c&H0000FF&"); assert!(bounds(&image(&clip,500)).unwrap().2<40);
        let inverse=fixture(r"\an7\pos(20,20)\iclip(0,0,40,300)\c&H0000FF&"); assert!(bounds(&image(&inverse,500)).unwrap().0>=40);
        let fade=fixture(r"\an7\pos(20,20)\fade(255,0,255,0,200,800,1000)");
        assert!(bounds(&image(&fade,0)).is_none()); assert!(bounds(&image(&fade,500)).unwrap().4>245); assert!(bounds(&image(&fade,950)).unwrap().4<100);
    }

    #[test]
    fn ass_named_scale_and_packet_margins_are_retained() {
        let mut subs=Subtitles::default(); subs.set_embedded_tracks(vec![track(80,"ass")]);
        subs.set_extradata(80,b"[Script Info]\nPlayResX: 400\nPlayResY: 300\n[V4+ Styles]\nStyle: Default,Arial,40,&H00FFFFFF,0,0,0,0,0,0,0,150,100,0,0,1,2,2,7,20,20,20,1\n");
        assert!(subs.select(Some(0)));
        assert_eq!(subs.track_descriptors()[0].0,0);
        assert!(subs.track_descriptors()[0].2);
        assert_eq!(subs.styles()[0].values.scale_x,150.0);
        let packet=br"0,0,Default,,60,0,30,,{\an7}MMMM";
        assert!(subs.push_packet(80,0,1000,packet));
        assert_eq!(subs.cues()[0].margins,[60,0,30]);
        let mut image=vec![0u8;400*300*4]; subs.overlay(500,400,300,&mut image).unwrap();
        let mut found=false;
        for (i,px) in image.chunks_exact(4).enumerate() {if px[3]>0 {found=true; assert!(i%400>=60 && i/400>=30);}}
        assert!(found);
    }
    #[test]
    fn ass_named_style_reset_changes_actual_overlay_and_revision() {
        let mut subs=Subtitles::default();subs.set_embedded_tracks(vec![track(81,"ass")]);
        subs.set_extradata(81,b"[Script Info]\nPlayResX: 400\nPlayResY: 300\n[V4+ Styles]\nStyle: Default,Arial,40,&H00FFFFFF,0,0,0,0,0,0,0,100,100,0,0,1,2,2,7,20,20,20,1\nStyle: Accent,Courier New,20,&H000000FF,0,0,0,0,0,0,0,100,100,0,0,1,2,2,7,20,20,20,1\n");
        assert!(subs.select(Some(0)));
        assert!(subs.push_packet(81,0,1000,br"0,0,Default,,0,0,0,,{\an7\pos(10,10)}Wide {\rAccent}red{\r} white"));
        let mut image=vec![0u8;400*300*4];subs.overlay(500,400,300,&mut image).unwrap();
        assert!(image.chunks_exact(4).any(|p|p[2]>50 && p[0]==0 && p[1]==0));
        assert!(image.chunks_exact(4).any(|p|p[0]>50 && p[0]==p[1] && p[1]==p[2]));
        let before=subs.display_revision(500);
        subs.embedded_data[0].styles.iter_mut().find(|s|s.name=="Accent").unwrap().face="Arial".into();
        assert_ne!(before,subs.display_revision(500));
    }
    #[test]
    fn ass_wrap_modes_and_ssa_alignment_change_real_overlay() {
        fn fixture(tags:&str)->Subtitles {
            let mut subs=Subtitles::default();subs.set_embedded_tracks(vec![track(82,"ass")]);
            subs.set_extradata(82,b"[Script Info]\nPlayResX: 400\nPlayResY: 300\n[V4+ Styles]\nStyle: Default,Arial,28,&H00FFFFFF,0,0,0,0,0,0,0,100,100,0,0,1,2,2,7,20,20,20,1\n");
            assert!(subs.select(Some(0)));
            let packet=format!("0,0,Default,,0,0,0,,{{{tags}}}alpha beta gamma {{\\c&H0000FF&}}delta epsilon zeta eta theta iota");
            assert!(subs.push_packet(82,0,1000,packet.as_bytes()));subs
        }
        fn frame(s:&Subtitles)->Vec<u8> {let mut image=vec![0;400*300*4];s.overlay(500,400,300,&mut image).unwrap();image}
        fn height(frame:&[u8])->usize {let rows:Vec<_>=frame.chunks_exact(4).enumerate().filter(|(_,p)|p[3]>0).map(|(i,_)|i/400).collect();rows.iter().max().unwrap()-rows.iter().min().unwrap()}
        let wrapped=frame(&fixture(r"\an7\pos(0,10)\q1"));
        let unwrapped=frame(&fixture(r"\an7\pos(0,10)\q2"));
        assert!(height(&wrapped)>height(&unwrapped)+20);
        let legacy=frame(&fixture(r"\a6\pos(200,50)\q1"));
        let modern=frame(&fixture(r"\an8\pos(200,50)\q1"));
        assert_eq!(legacy,modern);
    }
    #[test]
    fn embedded_ass_overlaps_stack_stably_and_seek_resets_placement() {
        let mut subs=Subtitles::default();subs.set_embedded_tracks(vec![track(83,"ass")]);
        subs.set_extradata(83,b"[Script Info]\nPlayResX: 400\nPlayResY: 300\n[V4+ Styles]\nStyle: Default,Arial,32,&H00FFFFFF,0,0,0,0,0,0,0,100,100,0,0,1,0,0,2,20,20,20,1\n");
        assert!(subs.select(Some(0)));
        assert!(subs.push_packet(83,0,2000,br"0,0,Default,,0,0,0,,AAAA"));
        assert!(subs.push_packet(83,500,3000,br"1,0,Default,,0,0,0,,{\c&H0000FF&}BBBB"));
        let frame=|subs:&Subtitles,t|{let mut image=vec![0u8;400*300*4];subs.overlay(t,400,300,&mut image).unwrap();image};
        let range=|img:&[u8],red:bool|{let rows:Vec<_>=img.chunks_exact(4).enumerate().filter(|(_,p)|if red{p[2]>40 && p[1]==0 && p[0]==0}else{p[0]>40 && p[0]==p[1] && p[1]==p[2]}).map(|(i,_)|i/400).collect();(*rows.iter().min().unwrap(),*rows.iter().max().unwrap())};
        let before=frame(&subs,250);let original=range(&before,false);
        let overlap=frame(&subs,750);let white=range(&overlap,false);let red=range(&overlap,true);
        assert_eq!(white,original);assert!(red.1<white.0,"{red:?} {white:?}");
        let remaining=frame(&subs,2500);assert_eq!(range(&remaining,true),red);
        let revision=subs.display_revision(2500);
        subs.clear_on_seek();
        assert!(subs.push_packet(83,500,3000,br"1,0,Default,,0,0,0,,{\c&H0000FF&}BBBB"));
        let sought=frame(&subs,2500);let reset=range(&sought,true);
        assert!(reset.0>red.0);assert_ne!(revision,subs.display_revision(2500));
        assert!(frame(&subs,3500).iter().all(|&x|x==0));
    }
    #[test]
    fn embedded_ass_explicit_positions_and_layers_remain_independent() {
        fn fixture(layer:u8,positioned:bool,both:bool)->Subtitles {
            let mut subs=Subtitles::default();subs.set_embedded_tracks(vec![track(84,"ass")]);
            subs.set_extradata(84,b"[Script Info]\nPlayResX: 400\nPlayResY: 300\n[V4+ Styles]\nStyle: Default,Arial,32,&H00FFFFFF,0,0,0,0,0,0,0,100,100,0,0,1,0,0,2,20,20,20,1\n");assert!(subs.select(Some(0)));
            if both {assert!(subs.push_packet(84,0,2000,br"0,0,Default,,0,0,0,,AAAA"));}
            let packet=format!("1,{layer},Default,,0,0,0,,{}{{\\c&H0000FF&}}BBBB",if positioned {r"{\an2\pos(200,280)}"} else {""});
            assert!(subs.push_packet(84,0,2000,packet.as_bytes()));subs
        }
        let red_bounds=|subs:&Subtitles|{let mut image=vec![0u8;400*300*4];subs.overlay(500,400,300,&mut image).unwrap();let rows:Vec<_>=image.chunks_exact(4).enumerate().filter(|(_,p)|p[2]>40 && p[1]==0 && p[0]==0).map(|(i,_)|i/400).collect();(*rows.iter().min().unwrap(),*rows.iter().max().unwrap())};
        assert_eq!(red_bounds(&fixture(1,false,false)),red_bounds(&fixture(1,false,true)));
        assert_eq!(red_bounds(&fixture(0,true,false)),red_bounds(&fixture(0,true,true)));
    }
    #[test]
    fn embedded_subrip_overlap_and_seek_visibility() {
        let mut subs=Subtitles::default();subs.set_embedded_tracks(vec![track(85,"subrip")]);assert!(subs.select(Some(0)));
        assert!(subs.push_packet(85,0,2000,b"FIRST"));assert!(subs.push_packet(85,500,3000,b"SECOND"));
        assert_eq!(subs.visible_text(250),"FIRST");assert_eq!(subs.visible_text(750),"FIRST\nSECOND");assert_eq!(subs.visible_text(2500),"SECOND");
        let draw=|t|{let mut image=vec![0u8;400*300*4];subs.overlay(t,400,300,&mut image).unwrap();image};
        let span=|image:Vec<u8>|{let rows:Vec<_>=image.chunks_exact(4).enumerate().filter(|(_,p)|p[3]>0).map(|(i,_)|i/400).collect();rows.iter().max().unwrap()-rows.iter().min().unwrap()};
        assert!(span(draw(750))>span(draw(250)));
        subs.clear_on_seek();assert!(subs.visible_text(750).is_empty());
        assert!(subs.push_packet(85,500,3000,b"SECOND"));assert_eq!(subs.visible_text(750),"SECOND");
    }
    #[test]
    fn blood_index_keeps_out_of_order_embedded_duplicates_and_resets() {
        let mut subs=Subtitles::default();subs.set_embedded_tracks(vec![track(86,"subrip")]);assert!(subs.select(Some(0)));
        assert!(subs.push_packet(86,2000,2000,b"later"));
        assert!(subs.push_packet(86,0,3000,b"duplicate"));
        assert!(subs.push_packet(86,0,3000,b"duplicate"));
        assert_eq!(subs.visible_text(2500),"later\nduplicate\nduplicate");
        assert_eq!(subs.visible_text(1000),"duplicate\nduplicate");
        assert_eq!(subs.visible_text(3000),"later");
        subs.set_delay_ms(250);assert_eq!(subs.visible_text(200),"");assert_eq!(subs.visible_text(250),"duplicate\nduplicate");
        let mut image=vec![0u8;400*300*4];subs.overlay(2750,400,300,&mut image).unwrap();assert!(image.chunks_exact(4).any(|p|p[3]>0));
        subs.clear_on_seek();assert!(subs.visible_text(2750).is_empty());
        assert!(subs.push_packet(86,0,3000,b"duplicate"));assert_eq!(subs.visible_text(1250),"duplicate");
    }
    #[test]
    fn blood_index_handles_external_srt_vtt_ass_overlap_and_edits() {
        for source in [
            "1\n00:00:02,000 --> 00:00:04,000\nlate\n\n2\n00:00:00,000 --> 00:00:03,000\nearly\n",
            "WEBVTT\n\n00:00:02.000 --> 00:00:04.000\nlate\n\n00:00:00.000 --> 00:00:03.000\nearly\n",
            "Dialogue: 0,0:00:02.00,0:00:04.00,Default,,0,0,0,,late\nDialogue: 0,0:00:00.00,0:00:03.00,Default,,0,0,0,,early\n",
        ] {
            let cues=parse(source.as_bytes());assert_eq!(cues.len(),2);
            let mut subs=Subtitles::default();
            subs.external.push(External{path:"synthetic".into(),label:"synthetic".into(),cues,styles:vec![SubtitleStyle::default()],authored_default_style:false,encoding:65001,resolution:(400,300),vobsub:None,vob_track:None,vob_forced_default:None,sup:None});
            assert!(subs.select(Some(0)));
            assert_eq!(subs.visible_text(2500),"late\nearly");
            let mut image=vec![0u8;400*300*4];subs.overlay(2500,400,300,&mut image).unwrap();assert!(image.chunks_exact(4).any(|p|p[3]>0));
            assert_eq!(subs.visible_text(500),"early");
            assert_eq!(subs.visible_text(3000),"late");
            subs.external[0].cues[1].timing.preview_end=1000;subs.bump();
            assert_eq!(subs.visible_text(2500),"late");
        }
    }
    #[test]
    fn blood_index_matches_linear_visibility_for_overlaps_and_backward_queries() {
        let mut subs=Subtitles::default();subs.set_embedded_tracks(vec![track(87,"text")]);assert!(subs.select(Some(0)));
        for i in 0..400 {let start=((i*137)%2200) as i64;let end=start+1+((i*73)%1200) as i64;subs.push_text(87,start,end,"x");}
        for delay in [-300,0,250] {
            subs.set_delay_ms(delay);
            for time in [0,100,800,1500,2500,3400,2000,500,3000] {
                let expected:Vec<_>=subs.cues().iter().enumerate().filter_map(|(i,c)| (unsafe{redux_subtitles_visible(c.timing.preview_start,c.timing.preview_end,time,subs.delay)}!=0).then_some(i)).collect();
                assert_eq!(subs.visible_indices(time),expected,"delay={delay} time={time}");
            }
        }
        subs.push_text(87,0,5000,"new");assert!(subs.visible_indices(1000).contains(&400));
        let mut many=Subtitles::default();many.set_embedded_tracks(vec![track(88,"text")]);assert!(many.select(Some(0)));
        for _ in 0..256 {many.push_text(88,0,1000,"same");}
        assert_eq!(many.visible_indices(500),(0..256).collect::<Vec<_>>());
    }
    #[test]
    fn blood_snapshot_matching_preserves_duplicate_occurrences_atomically() {
        let cues=vec![Cue::new(0,1000,"b".into(),"Default".into()),Cue::new(0,1000,"a".into(),"Default".into()),Cue::new(0,1000,"b".into(),"Default".into())];
        let b=SnapshotCueKey::from(&cues[0]);let a=SnapshotCueKey::from(&cues[1]);
        let bs=vec![None,None];let as_=vec![None];
        assert_eq!(group_snapshot_occurrences(&cues),Some(vec![0,1,0]));
        assert_eq!(match_snapshot_occurrences(&cues,&[(&b,&bs),(&a,&as_)]),Some(Some(vec![0,2,1])));
        let missing=vec![None,None,None];
        assert_eq!(match_snapshot_occurrences(&cues,&[(&b,&missing)]),Some(None));
    }
}


#[cfg(test)]
mod caption_command_tests {
    use super::*;

    fn text_subtitles() -> Subtitles {
        let mut subs = Subtitles::default();
        let mut track = External {
            path: "synthetic.srt".into(), cues: Vec::new(),
            styles: vec![SubtitleStyle::default()], authored_default_style: false, encoding: 65001, resolution: (384, 288),
            vobsub: None, vob_track: None, vob_forced_default: None,
            label: "synthetic".into(), sup: None,
        };
        for (start, end) in [(1000, 2000), (3000, 4000), (5000, 6000)] {
            track.cues.push(Cue::new(start, end, "caption".into(), "Default".into()));
        }
        subs.external.push(track);
        assert!(subs.select(Some(0)));
        subs
    }

    #[test]
    fn caption_tail_shift_revalidates_and_refreshes_render_and_resync() {
        let _blood = crate::BloodThread::enter().expect("Blood runtime");
        let mut subs = text_subtitles();
        let snapshot = subs.caption_snapshot().unwrap();
        assert!(subs.remember_caption(&snapshot, 1));
        let before_revision = subs.revision;
        let before_render = subs.display_revision(2950);
        let plan = subs.prepare_caption_shift(-100).unwrap();
        assert_eq!(plan.target, 2900);
        subs.clear_on_seek(); // real seek invalidates embedded state but external cues survive.
        assert!(subs.commit_caption_shift(plan));
        let shifted = subs.caption_snapshot().unwrap();
        assert_eq!(shifted.starts, [1000, 2900, 4900]);
        assert_eq!(shifted.ends, [2000, 3900, 5900]);
        assert_ne!(subs.revision, before_revision);
        assert_ne!(subs.display_revision(2950), before_render);
        assert!(!subs.resync_open());
        let stale_plan = subs.prepare_caption_shift(100).unwrap();
        subs.edit_epoch = subs.edit_epoch.wrapping_add(1);
        assert!(!subs.commit_caption_shift(stale_plan));
        assert_eq!(subs.caption_snapshot().unwrap().starts, [1000, 2900, 4900]);
        assert!(!subs.remember_caption(&snapshot, 1));
        assert!(subs.prepare_caption_shift(100).is_none());
    }

    #[test]
    fn caption_shift_rejects_overlap_and_stale_selection_without_mutation() {
        let _blood = crate::BloodThread::enter().expect("Blood runtime");
        let mut subs = text_subtitles();
        subs.external[0].cues[1].timing.preview_start = 2050;
        let snapshot = subs.caption_snapshot().unwrap();
        assert!(subs.remember_caption(&snapshot, 1));
        assert!(subs.prepare_caption_shift(-100).is_none());
        assert_eq!(subs.external[0].cues[1].timing.start, 3000);
        assert!(subs.select(None));
        assert!(subs.prepare_caption_shift(100).is_none());
        assert!(!subs.remember_caption(&snapshot, 1));
    }
}

