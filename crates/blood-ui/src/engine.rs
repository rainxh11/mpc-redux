//! Adapter between the GPUI thread, Blood graph state, and Windows devices.
//! No borrowed frame pointers cross threads. The UI consumes owned samples.
use crate::{
    audio::{Audio, Output},
    decode::{Frame, Metadata, TrackKind},
    library,
    pipeline::{Event, Pipeline, Selection},
    playlist::Playlist,
    publish_source, set_error, settings,
    subtitles::{SubtitleTrack, Subtitles},
    transport::Transport,
    video::Video,
};
use std::{collections::VecDeque, path::Path, time::Instant};

#[path = "playback.rs"]
mod playback;

#[cfg(test)]
#[path = "engine_tests.rs"]
mod tests;

unsafe extern "C" {
    fn redux_audio_delay_effective(delay:i32, enabled:i32) -> i64;
    fn redux_audio_delay_config_valid(enabled:i32,delay:i32) -> i32;
    fn redux_playback_queue_poll(external:i32,audio:u64,video:u64,bytes:u64,radio:u64,video_limit:u64)->i32;
    fn redux_playback_queue_event(kind:i32,serial:i64,current:i64,external:i32)->i32;
    fn redux_playback_queue_frame(kind:i32,external:i32,secondary:i32)->i32;
    fn redux_playback_queue_transition(load:i64,old_serial:i64,serial:i64,old_rate:i64,rate:i64)->i32;
    fn redux_playback_queue_audio_full(buffered:u64,limit:u64,building:i32)->i32;
    fn redux_playback_queue_eof(duration:i64,position:i64,last_end:i64,drained:i32,buffered:u64,video:u64,audio:u64,pcm:u64,running:i32)->i32;
    fn redux_graph_start(request: i64, resume: i64, preferred: i64, precise: i64, duration: i64, out: *mut i64, len: usize);
    fn redux_graph_video(pts: i64, position: i64, target: i64, priming: i32, running: i32, frame: i64) -> i32;
    fn redux_graph_audio_limit(pts: i64, position: i64, target: i64, frames: i64, buffered: i64, rate: i64, limit:i64) -> i64;
    fn redux_graph_pcm_retry(position:i64,duration:i64,end:i64,frames:i64,rate:i64,state:i32,ready:i32)->i64;
    fn redux_graph_keyframe_from(position:i64, playing:i32, forward:i32) -> i64;
    fn redux_graph_end_action(iteration: i32, count: i32, forever: i32, following: i32, rewind: i32) -> i32;
    fn redux_graph_title_position(local:i64,offset:i64,total:i64)->i64;
    fn redux_graph_title_target(request:i64,delta:i64,total:i64)->i64;
    fn redux_graph_title_end(iteration:i32,count:i32,forever:i32,following:i32,rewind:i32)->i32;
}
#[cfg(test)]
#[path = "audio_delay_tests.rs"]
mod audio_delay_tests;

pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    pub raw: Option<crate::decode::RawVideoFrame>,
    pub timestamp: i64,
}

impl Picture {
    fn queued_bytes(&self) -> usize {
        self.raw.as_ref().map_or(self.bgra.len(), |raw| raw.planes.iter().fold(self.bgra.len(), |n,p| n.saturating_add(p.data.len())))
    }
}

#[derive(Default)]
struct Queue {
    radio: Option<crate::icy::MetadataTracker>,
    audio: VecDeque<(i64, Vec<f32>,Option<crate::decode::encoded::Encoded>)>,
    video: VecDeque<Picture>,
    pcm: VecDeque<i16>,
    pcm_end: Option<i64>,
    // 0 = normal, 1 = reopen once, 2 = device backoff, 3 = lost acknowledgement.
    pcm_retry: u8,
    video_bytes: usize,
    drained: bool,
    tail: bool,
    priming: bool,
    exact_frame: bool,
    target: i64,
    last_end: i64,
    serial: i64,
}

impl Queue {
    fn new(serial: i64, target: i64) -> Self {
        Self { serial, target, priming: true, ..Default::default() }
    }
    fn can_receive(&self, external: bool) -> bool {
        let limit=settings::output_clamped("video_prefetch_frames",8,1,8) as u64;
        let radio=self.radio.as_ref().map_or(0,|r|r.pending_len()) as u64;
        unsafe { redux_playback_queue_poll(external.into(),self.audio.len() as u64,self.video.len() as u64,self.video_bytes as u64,radio,limit) != 0 }
    }
    #[cfg(test)]
    fn has_room(&self) -> bool { self.can_receive(false) }
}

pub struct Player {
    pub transport: Transport,
    pub playlist: Playlist,
    pending_menu: Option<(Pipeline,i64)>,
    pub subtitles: Subtitles,
    pub metadata: Option<Metadata>,
    pub(crate) seekable: bool,
    disc_ab_key: Option<(u64,usize)>,
    disc_ab: [i64;2],
    fonts: Option<crate::embedded_fonts::EmbeddedFonts>,
    broadcast: Option<(i64, crate::devices::BroadcastUpdates)>,
    pub source: String,
    pub video: Video,
    pub presented: Option<Picture>,
    pub revision: u64,
    pub rendered: u64,
    pub dropped: u64,
    pub audio_frames: u64,
    pub hardware: bool,
    pub keyframes: Vec<i64>,
    pub probe: Option<String>,
    pub splitter: Option<&'static str>,
    pub direct_reader: bool,
    pub native_audio: Option<&'static str>,
    pub stream_ids: Vec<(i32,i32)>,
    pub dispositions: Vec<crate::languages::Disposition>,
    pub programs: crate::program::Programs,
    pub details: std::sync::Arc<crate::container::Details>,
    pub audio: Audio,
    gain: Option<(i32,i32,f32)>,
    secondary_tags: Vec<(String,String)>,
    forced_only: bool,
    mixer: crate::mixer::Mixer,
    pub volume_step: i32,
    pub size: u32,
    pub aspect: u32,
    pub bars: i32,
    pub caption_mode: i32,
    pub show_ms: bool,
    pub remaining: bool,
    pub flybar_pinned: bool,
    pub stats: bool,
    pub top: i32,
    pub audio_delay: i32,
    launch_delay_restore: Option<(i32, bool)>,
    pub audio_shift: bool,
    observed_audio_config: (i32, bool),
    pub external_audio: Vec<String>,
    pub selected_external: Option<usize>,
    pub attachments: Vec<String>,
    pub restore_tracks: Option<(bool,bool)>,
    pub track_baseline: Option<(i64, Option<usize>, u64)>,
    pub after: u32,
    pub queued: VecDeque<i32>,
    start: i64,
    iteration: i32,
    timer: Instant,
    pipeline: Option<Pipeline>,
    second: Option<Pipeline>,
    secondary_stream: Option<i32>,
    queue: Queue,
    output: Option<Output>,
    encoded_output: Option<crate::bitstream::EncodedSink>,
    encoded_batch: playback::encoded_playback::State,
    encoded_fallback_count: usize,
    pub encoded_codec: Option<crate::bitstream::Codec>,
    encoded_blocked: bool,
    pub encoded_frames: u64,
    reference:crate::play_clock::ReferenceClock,
    retry:crate::play_clock::Retry,
    written_end:Option<i64>,
    reference_position:i64,
    output_failed: bool,
    output_paused: bool,
    end_handled: bool,
    secondary_ended: bool,
    audio_rate: i64,
    shader_revision: u64,
    overlay_revision: u64,
    key_seek: Option<playback::KeySeek>,
    step_exact_pending: bool,
    launch_mode: i64,
    launch_rate: i64,
    disc_item: bool,
    menu_item: bool,
    live: bool,
    metadata_video: Option<i32>,
}

fn configured_audio_delay() -> (i32,bool) {
    let delay=settings::get("iAudioTimeShift",0);
    let enabled=settings::get("bAudioTimeShift",0);
    if unsafe { redux_audio_delay_config_valid(enabled,delay) } == 1 { (delay,enabled!=0) } else { (0,false) }
}

impl Default for Player {
    fn default() -> Self {
        let (configured_delay, configured_enabled)=configured_audio_delay();
        let mut audio=Audio::default();
        audio.time_shift_ms=unsafe{redux_audio_delay_effective(configured_delay,configured_enabled.into())};
        Self {
            transport: Transport::new(), playlist: Playlist::default(),pending_menu:None,
            subtitles: Subtitles::default(), source: String::new(), metadata: None, seekable:false, disc_ab_key:None, disc_ab:[-1,-1], fonts: None, broadcast: None,
            video: Video::default(), audio, presented: None,
            gain: None, secondary_tags: Vec::new(), forced_only: false,
            mixer: Default::default(),
            revision: 0, rendered: 0, dropped: 0, audio_frames: 0,
            hardware: false, keyframes: Vec::new(),
            probe: None, splitter: None, direct_reader: false, native_audio: None, stream_ids: Vec::new(), dispositions: Vec::new(),
            programs: Default::default(), key_seek: None, step_exact_pending:false, launch_mode: 2,
            launch_rate: 20, disc_item: false, menu_item: false, live: false,
            metadata_video:None,
            details: Default::default(),
            size: 839, aspect: 850, volume_step: 5, bars: settings::get("nCS",19), caption_mode: settings::get("iCaptionMenuMode",0),
            show_ms: settings::get("bShowMilliSecs",0)!=0, remaining: settings::get("bRemainingTime",0)!=0, flybar_pinned: settings::get("fFlybarOnTop",0)!=0, stats: false, top: 0,
            audio_delay: configured_delay, audio_shift: configured_enabled, observed_audio_config:(configured_delay,configured_enabled), launch_delay_restore: None, external_audio: Vec::new(),
            selected_external: None, attachments: Vec::new(), queued: VecDeque::new(),
            restore_tracks: None, track_baseline: None,
            after: 0, start: 0, iteration: 1, timer: Instant::now(), pipeline: None,
            second: None, secondary_stream: None, queue: Queue::default(),
            output: None, output_failed: false, output_paused: false, end_handled: false,
            encoded_output:None, encoded_batch:Default::default(), encoded_fallback_count:0, encoded_codec:None, encoded_blocked:false, encoded_frames:0,
            reference:Default::default(),retry:Default::default(),written_end:None,reference_position:0,
            secondary_ended: false, audio_rate: 20, shader_revision: 0, overlay_revision: 0,
        }
    }
}

impl Player {
    pub(crate) fn is_live_capture(&self) -> bool { self.live }
    #[cfg(test)]
    pub(crate) fn set_navigation_test_live(&mut self, live: bool) { self.live = live; }
    pub fn now(&self) -> i64 { self.timer.elapsed().as_millis() as i64 }
    pub fn current_id(&self) -> u32 { if self.live {0} else {self.playlist.current_id().unwrap_or(0)} }
    pub fn title(&self) -> String {
        if self.live || self.source.contains("://") || self.source.to_ascii_lowercase().ends_with(".cda") {
            for key in ["title","name"] {
                if let Some((_,value))=self.details.tags.iter().find(|(k,v)|k==key && !v.is_empty()) {
                    return value.clone();
                }
            }
        }
        if self.live { return "Live television".to_owned(); }
        self.playlist.entries().iter().find(|e| e.id == self.current_id())
            .map(|e| e.label.clone()).unwrap_or_else(|| Path::new(&self.source)
                .file_name().unwrap_or_default().to_string_lossy().into_owned())
    }
    pub fn fps(&self) -> f64 {
        self.metadata.as_ref().map_or(0., |m| m.fps)
    }
    pub fn frame_duration(&self) -> i64 {
        if self.fps() > 0. { (1000. / self.fps()).round().clamp(1., 1000.) as i64 } else { 40 }
    }
    pub fn load_current(&mut self, start_ms: i64) -> bool {
        self.load_service(start_ms,None)
    }
    pub fn load_service(&mut self, start_ms:i64, request:Option<(u16,Option<u16>)>) -> bool {
        let Some(path) = self.playlist.path().map(str::to_owned) else { return false };
        self.start_source(path,start_ms,request,false)
    }

    pub fn tune_live(&mut self,path:String,service:(u16,Option<u16>))->bool {
        self.start_source(path,0,Some(service),true)
    }

    pub(crate) fn restore_title_mode(&mut self, paused: bool, rate: i64) {
        if self.disc_item && !self.menu_item && self.transport.state().load == 1 {
            self.launch_mode = if paused { 1 } else { 2 };
            self.launch_rate = rate;
        }
    }

    fn start_source(&mut self,path:String,start_ms:i64,request:Option<(u16,Option<u16>)>,live:bool)->bool {
        self.start_source_prepared(path,start_ms,request,live,None)
    }
    fn start_source_prepared(&mut self,path:String,start_ms:i64,request:Option<(u16,Option<u16>)>,live:bool,prepared:Option<Pipeline>)->bool {
        self.cancel_menu_preparation();
        let disc_item = !live && crate::disc::active(&path);
        if !disc_item { crate::disc::clear(); }
        let previous = *self.transport.state();
        // Carry transport between the cells of a title, but never inherit the
        // pause of an infinite menu still or play the menu at a title's speed.
        let menu_item = disc_item && crate::disc::in_menu();
        let title_key=if disc_item && !menu_item { crate::disc::title_key() } else { None };
        if title_key.is_none() || self.disc_ab_key != title_key { self.disc_ab=[-1,-1]; }
        self.disc_ab_key=title_key;
        let continuing = self.disc_item && disc_item && !menu_item && !self.menu_item && previous.load == 2;
        let restored_launch=self.launch_delay_restore.is_some();
        self.unload();
        let saved_before_config=(self.audio_delay,self.audio_shift);
        if !continuing && !restored_launch { self.apply_configured_audio_delay(); }
        self.disc_item = disc_item;
        self.menu_item = menu_item;
        self.live = live;
        set_error("");
        self.source = path;
        if !live && let Some(entry) = self.playlist.entries().iter().find(|e| e.id == self.current_id()) {
            self.external_audio.clone_from(&entry.audio);
            self.attachments.clone_from(&entry.subtitles);
        }
        self.start = start_ms;
        if !live && !disc_item && request.is_none() {
            self.restore_tracks=Some((!self.external_audio.is_empty(),!self.attachments.is_empty()));
        }
        let requested = crate::opening::take_launch_mode();
        if let Some(ms) = crate::opening::take_launch_audio_delay() {
            self.set_audio_delay(ms, true);
            self.launch_delay_restore = Some(saved_before_config);
        }
        self.launch_mode = if requested == 1 || (continuing && previous.play == 1) {1} else {2};
        self.launch_rate = if continuing {previous.rate} else {20};
        if !continuing { self.iteration = 1; }
        self.rendered = 0;
        self.dropped = 0;
        self.audio_frames = 0;
        self.encoded_frames=0;
        self.output_failed = false;
        self.end_handled = false;
        let generation = self.transport.open();
        crate::host::preview_initialize(self);
        let serial = self.transport.state().serial;
        self.queue = Queue::new(serial, 0);
        match prepared.map(Ok).unwrap_or_else(||Pipeline::open(self.source.clone(), serial, false, request, live)) {
            Ok(pipe) => { self.pipeline = Some(pipe); true }
            Err(e) => {
                if live { crate::devices::revoke_broadcast(&self.source); }
                self.disc_ab=[-1,-1]; self.disc_ab_key=None;
                self.transport.fail(generation, 1); set_error(&e); false
            }
        }
    }

    pub(crate) fn cancel_menu_preparation(&mut self) {
        if let Some((pipe,_))=self.pending_menu.take(){pipe.cancel_preparation()}
        crate::disc::nav::cancel_preparation();
    }
    pub(crate) fn prepare_menu(&mut self,path:String,segment:crate::disc::Segment)->bool {
        self.cancel_menu_preparation();
        let mut next=*self.transport.state();
        unsafe extern "C" {
            fn redux_transport_close(s:*mut crate::transport::TransportState);
            fn redux_transport_open(s:*mut crate::transport::TransportState)->i64;
        }
        unsafe{redux_transport_close(&mut next);redux_transport_open(&mut next);}
        match Pipeline::open_menu(path,next.serial,segment) {
            Ok(pipe)=>{self.pending_menu=Some((pipe,next.serial));true},Err(_)=>false,
        }
    }
    pub(crate) fn poll_menu_preparation(&mut self) {
        let Some((pipe,serial))=self.pending_menu.take() else{return};
        if !self.matches_menu_serial(serial) {pipe.cancel_preparation();crate::disc::nav::cancel_preparation();return}
        match pipe.poll() {
            None=>self.pending_menu=Some((pipe,serial)),
            Some(ready @ crate::pipeline::Event::Ready(_))=>{
                pipe.put_ready(ready);
                crate::disc::nav::commit_preparation(self,pipe,serial);
            },
            Some(crate::pipeline::Event::Failed(_,error))=>{
                pipe.cancel_preparation();crate::disc::nav::cancel_preparation();
                set_error(&format!("DVD menu preparation failed: {error}"));
            },
            Some(_)=>{pipe.cancel_preparation();crate::disc::nav::cancel_preparation()},
        }
    }
    pub(crate) fn load_prepared_menu(&mut self,pipe:Pipeline,serial:i64)->bool {
        let Some(path)=self.playlist.path().map(str::to_owned) else{return false};
        if !self.matches_menu_serial(serial){return false}
        self.start_source_prepared(path,0,None,false,Some(pipe))
    }
    pub(crate) fn matches_menu_serial(&self,serial:i64)->bool {
        let mut next=*self.transport.state();
        unsafe extern "C" {
            fn redux_transport_close(s:*mut crate::transport::TransportState);
            fn redux_transport_open(s:*mut crate::transport::TransportState)->i64;
        }
        unsafe{redux_transport_close(&mut next);redux_transport_open(&mut next);}
        next.serial==serial
    }

    pub fn close(&mut self) {
        self.disc_ab=[-1,-1]; self.disc_ab_key=None;
        crate::disc::clear();
        self.unload();
    }

    // Session edits supersede a /dubdelay override; new media normally starts
    // from the configured shift, while a launch override restores its prior state.
    pub fn set_audio_delay(&mut self, delay: i32, enabled: bool) {
        self.launch_delay_restore = None;
        self.audio_delay = delay;
        self.audio_shift = enabled;
        self.audio.time_shift_ms = unsafe { redux_audio_delay_effective(delay,enabled.into()) };
    }

    pub(crate) fn apply_configured_audio_delay(&mut self) {
        let (delay,enabled)=configured_audio_delay();
        self.observed_audio_config=(delay,enabled);
        self.set_audio_delay(delay,enabled);
    }
    pub(crate) fn sync_configured_audio_delay(&mut self) {
        if configured_audio_delay()!=self.observed_audio_config { self.apply_configured_audio_delay(); }
    }

    fn unload(&mut self) {
        self.cancel_menu_preparation();
        self.step_exact_pending=false;
        crate::settings::timeline::preview_clear();
        if let Some((delay, enabled)) = self.launch_delay_restore.take() {
            self.set_audio_delay(delay, enabled);
        }
        let s = self.transport.state();
        if s.load == 2 && !self.disc_item && !self.live {
            if let Some((audio,external,subtitle))=self.track_baseline {
                let audio_changed = s.audio != audio || self.selected_external != external;
                let subtitle_changed = self.subtitles.selection_generation() != subtitle;
                if let Err(error)=crate::tracks::remember_selection(self,audio_changed,subtitle_changed) {
                    set_error(&format!("Could not remember track selection: {error}"));
                }
            }
            library::save_position(&self.source, s.position, s.duration);
        }
        self.track_baseline=None;
        self.restore_tracks=None;
        self.disc_item = false;
        self.menu_item = false;
        if self.live { crate::devices::revoke_broadcast(&self.source); }
        self.live = false;
        self.broadcast = None;
        self.metadata_video=None;
        self.transport.close();
        publish_source("", self.transport.state().generation);
        self.output.take();
        self.release_encoded();
        self.encoded_blocked=false;
        self.reset_audio_clock();
        self.retry.reset();
        self.key_seek.take();
        crate::disc::menu::clear_highlight();
        self.probe = None;
        self.splitter = None;
        self.direct_reader = false;
        self.native_audio = None;
        self.stream_ids.clear();
        self.dispositions.clear();
        self.programs = Default::default();
        self.details = Default::default();
        self.output_paused = false;
        self.pipeline.take();
        self.second.take();
        self.source.clear();
        self.metadata = None;
        self.seekable = false;
        self.queue = Queue::default();
        self.presented = None;
        crate::input::set_thumbnail_frame(None);
        self.hardware = false;
        self.keyframes.clear();
        self.overlay_revision = 0;
        self.revision = self.revision.wrapping_add(1);
        self.external_audio.clear();
        self.selected_external = None;
        self.secondary_stream = None;
        self.secondary_tags.clear();
        self.gain = None;
        self.forced_only = false;
        self.attachments.clear();
        self.subtitles = Subtitles::default();
        self.release_fonts();
        self.audio.reset();
        self.mixer.reset();
    }
}
