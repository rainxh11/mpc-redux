//! Move owned frames between the decoder thread, Blood scheduler and OS devices.
//! The frontend never retains a codec buffer or a reference into Blood memory.
use super::*;
#[path = "encoded_playback.rs"]
pub(super) mod encoded_playback;
use crate::decode::Cancel;
use std::thread::{self, JoinHandle};

#[cfg(test)]
#[path = "disc_step_tests.rs"]
mod disc_step_tests;

pub(super) struct KeySeek {
    serial: i64,
    generation: i64,
    video: i64,
    play: i64,
    frame: bool,
    segment: Option<crate::disc::Segment>,
    snapshot: Option<crate::disc::StepSnapshot>,
    cancel: Cancel,
    worker: Option<JoinHandle<Result<Option<PictureTarget>,String>>>,
}

enum PictureTarget { Local(i64), Disc(crate::frame_step::DiscStepTarget) }

impl Drop for KeySeek {
    fn drop(&mut self) {
        self.cancel.cancel();
        if let Some(worker) = self.worker.take() { let _ = worker.join(); }
    }
}

fn radio_played(position:i64,end:i64,buffered:usize,rate:i64)->Option<u64> {
    if end<=0 { return None; }
    Some(end.saturating_sub((buffered as i64).saturating_mul(rate)/960)
        .min(end-1).min(position).max(0) as u64)
}

#[cfg(test)]
mod pcm_recovery_tests {
    use super::*;
    use crate::audio::WriteError;

    fn queued() -> Player {
        let mut p = Player::default();
        let generation = p.transport.open();
        assert!(p.transport.ready(generation, 2000, 0));
        assert!(p.transport.play(0));
        p.sync_transport();
        p.queue.pcm = (0..3072).collect();
        p.queue.pcm_end = Some(32);
        p
    }

    #[test]
    fn rejected_pcm_is_retried_until_acknowledged_and_only_then_consumed() {
        let _runtime = crate::BloodThread::enter().unwrap();
        let mut p = queued();
        let original = p.queue.pcm.clone();
        let error = p.acknowledge_pcm(Err(WriteError::Rejected("device closed".into())), 1024).unwrap_err();
        p.pcm_failure(&error);
        assert!(p.pending_pcm(0));
        assert_eq!(p.queue.pcm, original);
        assert_eq!(p.audio_frames, 0);
        p.acknowledge_pcm(Ok(()), 1024).unwrap();
        assert_eq!(p.audio_frames, 512);
        assert!(p.queue.pcm.iter().copied().eq(1024..3072));
        assert!(!p.output_failed);
        assert_eq!(p.queue.pcm_retry, 0);
    }

    #[test]
    fn disconnected_endpoint_keeps_pcm_until_recovery_or_media_expiry() {
        let _runtime = crate::BloodThread::enter().unwrap();
        let mut p = queued();
        p.pcm_failure("first rejection");
        p.pcm_failure("endpoint absent");
        assert!(!p.pending_pcm(0));
        assert_eq!(p.queue.pcm.len(), 3072);
        // A paused clock has not advanced, so all 32 ms are still relevant.
        assert!(p.pending_pcm(p.now() + 500));
        assert_eq!(p.queue.pcm.len(), 3072);
        p.transport.tick(500);
        assert!(p.pending_pcm(p.now() + 500));
        assert!(p.queue.pcm.is_empty());
        assert_eq!(p.audio_frames, 0);
    }

    #[test]
    fn missing_ack_blocks_replay_until_a_new_transport_serial() {
        let _runtime = crate::BloodThread::enter().unwrap();
        let mut p = queued();
        let error = p.acknowledge_pcm(Err(WriteError::Unconfirmed), 1024).unwrap_err();
        p.pcm_failure(&error);
        assert!(!p.pending_pcm(3000));
        assert_eq!(p.queue.pcm.len(), 3072);
        assert_eq!(p.audio_frames, 0);
        assert!(p.transport.play(p.now()));
        assert_eq!(p.pump_audio().unwrap(), 1);
        assert_ne!(p.transport.state().play, 2);
        assert!(p.transport.seek(200, p.now()));
        p.sync_transport();
        assert!(p.queue.pcm.is_empty());
        assert_eq!(p.queue.pcm_retry, 0);
    }

    #[test]
    fn radio_stall_and_audio_boundary_do_not_publish_future_title() {
        let _runtime = crate::BloodThread::enter().unwrap();
        let mut tracker=crate::icy::MetadataTracker::default();
        tracker.schedule(b"icy-name: Station\r\n",b"StreamTitle='Future';",100).unwrap();
        // A transport clock can keep ticking while a device is stalled.
        for position in [50,100,1000] {
            assert!(tracker.advance(radio_played(position,150,4800,20).unwrap()).is_empty());
        }
        // The previous frame's end alone does not make the next frame playable.
        assert!(tracker.advance(radio_played(1000,100,0,20).unwrap()).is_empty());
        assert_eq!(tracker.advance(radio_played(1000,125,1200,20).unwrap()).len(),1);
        let queue=Queue::new(2,0);
        assert!(queue.radio.is_none());
    }

    #[test]
    fn stale_radio_event_cannot_install_an_old_typed_fallback() {
        let _runtime=crate::BloodThread::enter().unwrap();
        let fallback=crate::icy::StationFallback::new("old station").unwrap();
        let event=Event::Radio(8,100,std::sync::Arc::from(&b""[..]),Vec::new(),Some(fallback));
        assert!(queue_event_allowed(&event,8,false));
        assert!(!queue_event_allowed(&event,9,false));
        assert!(!queue_event_allowed(&event,8,true));
        assert!(Queue::new(9,0).radio.is_none());
    }
}

fn queue_event_allowed(event:&Event,current:i64,external:bool)->bool {
    let (kind,serial)=match event {
        Event::Ready(_)=>(0,0), Event::Reselected(s,..)=>(1,*s), Event::Radio(s,..)=>(2,*s),
        Event::VideoInfo(s,..)=>(3,*s), Event::Decoded(s,..)=>(4,*s),
        Event::End(s)=>(5,*s), Event::Failed(s,..)=>(6,*s),
    };
    unsafe { redux_playback_queue_event(kind,serial,current,external.into()) != 0 }
}

fn queue_frame_route(frame:&Frame,external:bool,secondary:bool)->i32 {
    let kind=match frame { Frame::Video{..}=>0, Frame::Audio{..}=>1, Frame::Subtitle(_)=>2 };
    unsafe { redux_playback_queue_frame(kind,external.into(),secondary.into()) }
}

unsafe extern "C" {
    fn redux_disc_ab_command(id:i64,pos:i64,duration:i64,running:i32,marks:*mut i64,len:usize)->i64;
    fn redux_disc_ab_tick(marks:*const i64,len:usize,pos:i64,running:i32)->i64;
    fn redux_disc_ab_seek_clear(marks:*const i64,len:usize,target:i64)->i32;
    fn redux_disc_ab_allowed(load:i64,seekable:i32,live:i32,menu:i32,title:i32)->i32;
}

impl Player {
    pub(crate) fn can_repeat(&self)->bool {
        let title=if self.disc_item { self.disc_ab_key.is_some() && self.disc_ab_key==crate::disc::title_key() && crate::disc::active(&self.source) && crate::disc::title_duration_ms().is_some_and(|v|v>0) } else { true };
        unsafe { redux_disc_ab_allowed(self.transport.state().load,self.seekable.into(),self.live.into(),crate::disc::in_menu().into(),title.into()) != 0 }
    }
    pub(crate) fn repeat_markers(&self)->(i64,i64) {
        if !self.can_repeat() { return (-1,-1); }
        if self.disc_item { (self.disc_ab[0],self.disc_ab[1]) }
        else { let s=self.transport.state(); (s.repeat_a,s.repeat_b) }
    }
    pub(crate) fn disc_ab_on_seek(&mut self,target:i64) {
        if self.disc_ab_key.is_some() && self.disc_ab_key==crate::disc::title_key() &&
            unsafe { redux_disc_ab_seek_clear(self.disc_ab.as_ptr(),self.disc_ab.len(),target) } != 0 {
            self.disc_ab=[-1,-1];
        }
    }
    pub(crate) fn title_ab_command(&mut self,id:u32)->bool {
        if !self.disc_item || !self.can_repeat() { return false; }
        self.transport.tick(self.now());
        self.sync_transport();
        if !self.can_repeat() { return false; }
        let (pos,duration)=self.timeline();
        let mut next=self.disc_ab;
        let target=unsafe { redux_disc_ab_command(id.into(),pos,duration,(self.transport.state().play==2).into(),next.as_mut_ptr(),next.len()) };
        if target == -2 { return false; }
        if target >= 0 && !crate::disc::seek_title(self,target) { return false; }
        self.disc_ab=next;
        true
    }
    fn title_ab_tick(&mut self,was_running:bool)->bool {
        if !self.disc_item || !self.can_repeat() { return false; }
        let target=unsafe { redux_disc_ab_tick(self.disc_ab.as_ptr(),self.disc_ab.len(),self.timeline().0,was_running.into()) };
        if target < 0 { return false; }
        if !crate::disc::seek_title(self,target) {
            self.disc_ab=[-1,-1];
            set_error("Could not repeat the selected title interval.");
            return false;
        }
        if self.transport.state().load==1 { self.launch_mode=2; }
        else { self.transport.play(self.now()); self.sync_transport(); }
        true
    }
    pub fn timeline(&self) -> (i64,i64) {
        let s=self.transport.state();
        if self.disc_item && !crate::disc::in_menu() && let (Some(offset),Some(total))=
            (crate::disc::timeline_offset_ms(),crate::disc::title_duration_ms())
            && let (Ok(offset),Ok(total))=(i64::try_from(offset),i64::try_from(total)) {
            let pos=unsafe {redux_graph_title_position(s.position,offset,total)};
            if pos>=0 {return (pos,total)}
        }
        (s.position,s.duration)
    }

    pub fn seek_timeline(&mut self,request:i64,delta:i64)->bool {
        let now=self.now();
        let s=*self.transport.state();
        if s.load!=2 || self.live || crate::disc::in_menu() {return false}
        self.cancel_menu_preparation();
        if !self.disc_item {
            let ok=if delta==0 {self.transport.seek(request,now)} else {self.transport.step(delta,now)};
            if ok {self.sync_transport()}
            return ok
        }
        let target=unsafe {redux_graph_title_target(request,delta,self.timeline().1)};
        if target<0 || !crate::disc::seek_title(self,target) {return false}
        if delta!=0 || s.play!=2 {
            if self.transport.state().load==1 {self.launch_mode=1}
            else { self.transport.pause(self.now());self.sync_transport(); }
        }
        true
    }

    pub fn transport_command(&mut self,id:u32)->bool {
        let s=*self.transport.state();
        if self.disc_item && !crate::disc::in_menu() && s.load==2 && (id==890 || (s.ended!=0 && matches!(id,887|889))) {
            if !crate::disc::seek_title(self,0) {return false;}
            if id==890 {self.disc_ab=[-1,-1];}
            if self.transport.state().load==1 {
                self.launch_mode=if id==890 {0} else {2};
                return true
            }
            if id!=890 {
                let ok=self.transport.play(self.now());
                self.sync_transport();
                return ok
            }
        }
        let ok=self.transport.command(id,self.now());
        if ok {self.sync_transport()}
        ok
    }

    pub fn seek_keyframe(&mut self, forward: bool) -> bool {
        self.locate_picture(forward, false)
    }

    pub fn step_frame(&mut self, forward: bool) -> bool {
        self.locate_picture(forward, true)
    }

    fn locate_picture(&mut self, forward: bool, frame: bool) -> bool {
        let state = *self.transport.state();
        if self.live || state.load != 2 || state.video < 0 || crate::disc::in_menu() { return false; }
        self.cancel_menu_preparation();
        let segment = if self.disc_item { crate::disc::segment(&self.source) } else { None };
        if self.disc_item && segment.is_none() { return false; }
        let snapshot=if self.disc_item {
            let Some(id)=self.stream_ids.iter().find(|(index,_)|i64::from(*index)==state.video).map(|(_,id)|*id) else{return false};
            let Some(snapshot)=crate::disc::step_snapshot(&self.source,id,state.video as i32) else{return false};
            Some(snapshot)
        } else {None};
        let anchor = if frame {
            let Some(anchor) = self.presented.as_ref().map(|p| p.timestamp.max(0)) else { return false };
            if !self.transport.pause(self.now()) { return false; }
            self.sync_transport();
            anchor
        } else {
            unsafe { redux_graph_keyframe_from(state.position, (state.play==2).into(), forward.into()) }
        };
        let state = *self.transport.state();
        let source = self.source.clone();
        let cancel = Cancel::default();
        let token = cancel.clone();
        let lookup_snapshot = snapshot.clone();
        let worker = thread::Builder::new().name("Blood frame lookup".into()).spawn(move || {
            let _rt = crate::BloodThread::enter()?;
            if let Some(snapshot) = lookup_snapshot {
                crate::frame_step::neighbor_disc_across(&snapshot.segments,snapshot.index,anchor,if forward {1}else{-1},!frame,&token).map(|x|x.map(PictureTarget::Disc))
            } else if frame {
                crate::frame_step::neighbor(&source, state.video as i32, anchor, if forward {1} else {-1}, &token).map(|x|x.map(PictureTarget::Local))
            } else {
                crate::decode::neighbor_keyframe(&source, state.video as i32, anchor, forward, &token).map(|x|x.map(PictureTarget::Local))
            }
        });
        match worker {
            Ok(worker) => {
                self.key_seek = Some(KeySeek { serial:state.serial, generation:state.generation, video:state.video, play:state.play, frame, segment, snapshot, cancel, worker:Some(worker) });
                true
            }
            Err(e) => { set_error(&e.to_string()); false }
        }
    }

    fn apply_keyframe(&mut self) {
        let Some(job) = &mut self.key_seek else { return };
        let s = self.transport.state();
        let segment_changed = job.segment.as_ref().is_some_and(|old| {
            crate::disc::segment(&self.source).is_none_or(|now|
                now.ranges != old.ranges || now.start_ms != old.start_ms ||
                now.end_ms != old.end_ms || now.duration_ms != old.duration_ms)
        });
        let snapshot_changed=job.snapshot.as_ref().is_some_and(|old| {
            let id=self.stream_ids.iter().find(|(index,_)|i64::from(*index)==s.video).map(|(_,id)|*id);
            crate::disc::in_menu() || id.and_then(|id|crate::disc::step_snapshot(&self.source,id,s.video as i32)).as_ref()!=Some(old)
        });
        if job.serial != s.serial || job.generation != s.generation || job.video != s.video ||
            s.load != 2 || job.play!=s.play || (job.frame && s.play != 1) || segment_changed || snapshot_changed {
            self.key_seek.take();
            return;
        }
        let frame = job.frame;
        if !job.worker.as_ref().is_some_and(JoinHandle::is_finished) { return; }
        let result = job.worker.take().unwrap().join();
        self.key_seek.take();
        match result {
            Ok(Ok(Some(PictureTarget::Local(ms)))) => {
                if !frame && let Err(i) = self.keyframes.binary_search(&ms) { self.keyframes.insert(i, ms); }
                if self.transport.seek(ms,self.now()) {
                    self.sync_transport();
                    self.queue.exact_frame = frame;
                }
            }
            Ok(Ok(Some(PictureTarget::Disc(target)))) => {
                if crate::disc::locate_title(target.title_ms)!=Some(crate::disc::TitleLocation{index:target.index,local_ms:target.local_ms}) {return}
                if crate::disc::seek_title(self,target.title_ms) {
                    if frame && self.transport.state().load==1 {self.step_exact_pending=true}
                    else {self.queue.exact_frame=frame}
                }
            }
            Ok(Ok(None)) => {}
            Ok(Err(message)) => set_error(&message),
            Err(_) => set_error("Frame lookup terminated unexpectedly."),
        }
    }

    pub(super) fn release_fonts(&mut self) {
        if let Some(mut fonts) = self.fonts.take() && let Err(e) = fonts.unload() {
            crate::filters::report("Subtitle fonts", &format!("Could not unload embedded fonts ({e:?})"));
        }
    }

    pub fn refresh_video(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn select_embedded_subtitle(&mut self, stream: Option<i32>) -> bool {
        self.select_stream(TrackKind::Subtitle, stream)
    }

    pub fn select_stream(&mut self, kind: TrackKind, stream: Option<i32>) -> bool {
        if self.transport.state().load != 2 { return false; }
        if let Some(index) = stream {
            if !self.metadata.as_ref().is_some_and(|m|
                m.tracks.iter().any(|t| t.kind == kind && t.stream_index == index)) {
                return false;
            }
        }
        let s = *self.transport.state();
        let (which, previous) = match kind {
            TrackKind::Audio => (3, s.audio),
            TrackKind::Subtitle => (4, s.subtitle),
            TrackKind::Video => (5, s.video),
        };
        let value = i64::from(stream.unwrap_or(-1));
        let switch_back = kind == TrackKind::Audio && self.selected_external.is_some();
        if previous == value && !switch_back { return true; }
        if !self.transport.control(which, value) { return false; }
        if kind == TrackKind::Audio {
            self.second.take();
            self.secondary_stream = None;
            self.gain = None;
            self.secondary_tags.clear();
            self.selected_external = None;
        }
        if kind == TrackKind::Video {
            self.keyframes.clear();
            self.hardware = false;
        }
        self.transport.resync();
        self.sync_transport();
        true
    }

    pub fn attach_audio(&mut self, path: String) -> u8 {
        if self.transport.state().load != 2 || path.is_empty() { return 0; }
        if self.external_audio.iter().any(|p| p.eq_ignore_ascii_case(&path)) { return 2; }
        if !Path::new(&path).is_file() { return 0; }
        let index = self.external_audio.len();
        self.external_audio.push(path);
        if self.select_external_audio(index) { 1 } else { self.external_audio.pop(); 0 }
    }

    pub fn select_external_audio(&mut self, index: usize) -> bool {
        let Some(path) = self.external_audio.get(index) else { return false };
        if self.transport.state().load != 2 { return false; }
        if self.selected_external == Some(index) { return true; }
        match Pipeline::open(path.clone(), self.transport.state().serial, true, None, false) {
            Ok(pipe) => {
                self.secondary_stream = None;
                self.secondary_ended = false;
                self.selected_external = Some(index);
                self.second = Some(pipe);
                true
            }
            Err(e) => { set_error(&e); false }
        }
    }

    pub fn sync_transport(&mut self) {
        let s = *self.transport.state();
        let transition=unsafe { redux_playback_queue_transition(s.load,self.queue.serial,s.serial,self.audio_rate,s.rate) };
        if transition < 0 { return; }
        self.audio.volume = if s.muted != 0 { 0 } else { s.volume as u8 };
        self.audio.set_dither(crate::settings::pcm_dither());
        if transition & 1 != 0 {
            self.release_encoded();
            self.reset_audio_clock();
            self.retry.reset();
            self.encoded_blocked=false;
            self.key_seek.take();
            self.queue = Queue::new(s.serial, s.position);
            self.audio.reset();
            self.mixer.reset();
            self.end_handled = false;
            self.secondary_ended = false;
            self.subtitles.clear_on_seek();
            crate::disc::menu::clear_highlight();
            if let Some(output) = &mut self.output {
                if let Err(e) = output.flush() { set_error(&e); self.output.take(); }
            }
            self.output_failed = false;
            let index = |n:i64| (n >= 0).then_some(n as i32);
            let selection = Selection { audio:index(s.audio), subtitle:index(s.subtitle), video:index(s.video) };
            if let Some(pipe) = &self.pipeline {
                if !pipe.reset(s.serial, s.position, selection) { self.failed("The decoder stopped during a seek."); return; }
            }
            if let (Some(pipe),Some(index)) = (&self.second, self.secondary_stream) {
                if !pipe.reset(s.serial, s.position, Selection { audio:Some(index), video:None, subtitle:None }) {
                    self.external_failed("External audio stopped during a seek.");
                }
            }
        }
        if transition & 2 != 0 {
            self.reset_audio_clock();
            self.queue.pcm_end=None;
            // Retain the tail already converted at the previous tempo. A
            // discontinuous seek is handled above. Only a transition into
            // silent trick play needs to throw buffered audio away.
            if transition & 4 != 0 {
                self.audio.reset();
                self.queue.pcm.clear();
                self.queue.pcm_retry = 0;
                if let Some(output) = &mut self.output { let _ = output.flush(); }
            }
            self.audio_rate = s.rate;
        }
        if self.encoded_codec.is_some_and(|codec|!self.permits_encoded(codec)) {
            self.release_encoded();
        }
        if let Some(output)=&mut self.encoded_output {
            let pause=s.play!=2;
            if self.output_paused!=pause {
                let result=if pause {output.pause()} else {output.restart()};
                if let Err(e)=result {self.encoded_failed(&e);}
                self.output_paused=pause;
            }
        }
        if let Some(output) = &mut self.output {
            let pause = s.play != 2;
            if self.output_paused != pause {
                let result = if pause { output.pause() } else { output.restart() };
                if let Err(message) = result { set_error(&message); self.output.take(); }
                self.output_paused = pause;
                self.reset_audio_clock();
            }
        }
    }

    fn failed(&mut self, reason:&str) {
        let s = *self.transport.state();
        self.pipeline.take();
        self.second.take();
        self.output.take();
        self.release_encoded();
        self.reset_audio_clock();
        self.queue = Queue::default();
        self.presented = None;
        crate::disc::menu::clear_highlight();
        self.refresh_video();
        self.metadata = None;
        self.seekable = false;
        self.disc_ab = [-1,-1]; self.disc_ab_key = None;
        self.broadcast = None;
        self.release_fonts();
        self.direct_reader = false;
        self.native_audio = None;
        self.stream_ids.clear();
        self.dispositions.clear();
        self.splitter = None;
        if !self.transport.fail(s.generation, 1) { self.transport.close(); }
        publish_source("", self.transport.state().generation);
        crate::filters::report("Media decoder", reason);
        set_error(reason);
    }

    fn external_failed(&mut self, reason:&str) {
        self.second.take();
        self.selected_external = None;
        self.gain = None;
        self.secondary_tags.clear();
        if self.secondary_stream.take().is_some() {
            self.transport.resync();
        }
        crate::filters::report("External audio", reason);
        set_error(reason);
    }

    fn ready(&mut self, mut metadata: Metadata, selected: Selection, probe: Option<String>, headers: Vec<(i32, Vec<u8>)>, preferred_start: Option<(i64, bool)>) {
        let generation = self.transport.state().generation;
        let now = self.now();
        let duration = metadata.duration_ms.unwrap_or(0);
        if !self.transport.ready(generation, duration, now) {
            self.failed("The stream has an unsupported duration.");
            return;
        }
        let mut chapters=if self.live {Vec::new()} else {self.playlist.current_chapters()};
        if duration>0 {
            chapters.retain(|chapter|chapter.start_ms>=0 && chapter.start_ms<duration);
            for chapter in &mut chapters { chapter.end_ms=chapter.end_ms.min(duration); }
        }
        if !chapters.is_empty() { metadata.chapters=chapters; }
        self.probe = probe;
        for (which, index) in [(3,selected.audio),(4,selected.subtitle),(5,selected.video)] {
            self.transport.control(which,i64::from(index.unwrap_or(-1)));
        }
        let tracks:Vec<_> = metadata.tracks.iter().filter(|t| t.kind == TrackKind::Subtitle)
            .map(|t| SubtitleTrack { stream_index:t.stream_index, codec:t.codec.clone(),
                language:t.language.clone(), title:t.title.clone() }).collect();
        let subtitle = tracks.iter().position(|t| Some(t.stream_index) == selected.subtitle);
        self.subtitles.set_embedded_tracks(tracks);
        self.subtitles.set_forced_only(settings::get("fForcedSubtitles",0) != 0);
        for (stream, bytes) in headers { self.subtitles.set_extradata(stream, &bytes); }
        // MPEG-PS does not carry the authored subtitle palette. Each PGC
        // supplies its own CLUT, even when two titles share the same VOB.
        if self.disc_item && !self.menu_item
            && metadata.tracks.iter().any(|t| t.codec == "dvd_subtitle")
            && let Some((vts, pgc)) = crate::disc::current_title_pgc()
            && let Ok(header) = crate::dvd_title_palette::header_for_vts(&vts, pgc)
        {
            for t in &metadata.tracks {
                if t.kind == TrackKind::Subtitle && t.codec == "dvd_subtitle" {
                    self.subtitles.set_extradata(t.stream_index, &header);
                }
            }
        }
        self.subtitles.select(subtitle);
        crate::settings::timeline::preview_reset(metadata.width > 0 && metadata.height > 0 && duration > 0);
        self.metadata = Some(metadata);
        self.transport.repeat(-1,-1,!self.live && !self.disc_item && settings::get("fLoopForever",0)!=0);
        if self.launch_rate!=20 {self.transport.rate(self.launch_rate,now);}
        let resume = if self.start < 0 { library::resume(&self.source).unwrap_or(0) } else { 0 };
        let (preferred, precise) = preferred_start.unwrap_or((-1, false));
        let mut initial = [0_i64; 2];
        unsafe { redux_graph_start(self.start, resume, preferred, i64::from(precise), duration,
                                   initial.as_mut_ptr(), initial.len()) };
        if initial[0] > 0 { self.transport.seek(initial[0], now); }
        match self.launch_mode {
            0 => self.transport.stop(now),
            1 => self.transport.pause(now),
            _ => self.transport.play(now),
        };
        publish_source(if self.live {""} else {&self.source},generation);
        if !self.live && !crate::disc::in_menu() { library::remember(&self.source,&self.title()); }
        if !self.external_audio.is_empty() { self.select_external_audio(0); }
        self.sync_transport();
        self.queue.exact_frame = initial[1] != 0 || std::mem::take(&mut self.step_exact_pending);
    }

    fn receive(&mut self, external:bool) {
        // Never monopolize the UI thread, even when the worker is reading a
        // cached file and many preroll packets have to be discarded.
        for _ in 0..32 {
            if !self.queue.can_receive(external) { break; }
            let pipe = if external { &self.second } else { &self.pipeline };
            let Some(event) = pipe.as_ref().and_then(Pipeline::poll) else { break };
            if !queue_event_allowed(&event,self.queue.serial,external) { continue; }
            match event {
                Event::Ready(opened) if external => {
                    self.secondary_stream = opened.selection.audio;
                    self.secondary_tags = opened.details.tags;
                    self.gain = None;
                    self.preferences();
                    self.transport.resync();
                    self.sync_transport();
                }
                Event::Ready(opened) => {
                    self.seekable = opened.seekable;
                    self.broadcast = opened.broadcast.map(|updates| (self.transport.state().generation, updates));
                    if let Some(fonts) = opened.fonts {
                        match crate::embedded_fonts::EmbeddedFonts::install(fonts) {
                            Ok(guard) => self.fonts = Some(guard),
                            Err(e) => crate::filters::report("Subtitle fonts", &format!("Embedded fonts unavailable ({e:?})")),
                        }
                    }
                    self.splitter = opened.splitter;
                    self.direct_reader = opened.direct_reader;
                    self.native_audio = opened.native_audio;
                    self.stream_ids = opened.stream_ids;
                    self.dispositions = opened.dispositions;
                    self.programs = opened.programs;
                    self.details = std::sync::Arc::new(opened.details);
                    self.gain = None;
                    self.preferences();
                    for path in opened.companions.subtitles {
                        if !self.attachments.iter().any(|p| p.eq_ignore_ascii_case(&path)) { self.attachments.push(path); }
                    }
                    // Explicit playlist audio wins. Discover other tracks for
                    // switching without replacing an embedded soundtrack.
                    let auto_select = opened.selection.audio.is_none();
                    let discovered = opened.companions.audio;
                    if auto_select && self.external_audio.is_empty() {
                        if let Some(first) = discovered.first() { self.external_audio.push(first.clone()); }
                    }
                    let sar = opened.metadata.sample_aspect_ratio;
                    let canvas = (opened.metadata.width,opened.metadata.height);
                    self.metadata_video=opened.selection.video;
                    self.ready(opened.metadata,opened.selection,opened.probe,opened.subtitle_headers,opened.preferred_start);
                    crate::framing::apply_video_metadata(self, sar, None, Some(opened.rotation));
                    self.subtitles.set_canvas(canvas.0,canvas.1);
                    for (stream,tag) in opened.subtitle_tags {
                        self.subtitles.set_codec_tag(stream,tag);
                    }
                    for path in discovered {
                        if !self.external_audio.iter().any(|p| p.eq_ignore_ascii_case(&path)) { self.external_audio.push(path); }
                    }
                }
                Event::Reselected(_serial,route,video) => {
                    self.native_audio = route;
                    if let Some((stream,rotation, sar)) = video && self.metadata_video!=Some(stream) {
                        crate::framing::apply_video_metadata(self, sar, None, Some(rotation));
                    }
                    self.metadata_video=video.map(|(stream,_,_)|stream);
                }
                Event::Radio(_serial,due,headers,packet,fallback) => {
                    let tracker=self.queue.radio.get_or_insert_with(Default::default);
                    tracker.set_station_fallback(fallback);
                    if let Err(error)=tracker.schedule(&headers,&packet,due.max(0) as u64) {
                        self.failed(&error);
                        return;
                    }
                }
                Event::VideoInfo(_serial,hw,points) => {
                    self.hardware = hw;
                    self.keyframes = points;
                }
                Event::Decoded(_serial,frame,encoded,raw) => {
                    let route=queue_frame_route(&frame,external,self.secondary_stream.is_some());
                    match (frame,route) {
                        (Frame::Video{timestamp_ms,width,height,bgra},1) => {
                            let picture=Picture{timestamp:timestamp_ms,width,height,bgra,raw};
                            self.queue.video_bytes = self.queue.video_bytes.saturating_add(picture.queued_bytes());
                            self.queue.last_end = self.queue.last_end.max(timestamp_ms.saturating_add(self.frame_duration()));
                            self.queue.video.push_back(picture);
                        }
                        (Frame::Audio{timestamp_ms,samples},route @ (2|3|4)) => {
                            if route == 2 || route == 3 {
                                let end = timestamp_ms.saturating_add((samples.len()/96) as i64);
                                self.queue.last_end = self.queue.last_end.max(end);
                            }
                            if route == 2 || route == 4 {
                                self.queue.audio.push_back((timestamp_ms,samples,encoded));
                            }
                        }
                        (Frame::Subtitle(packet),5) => {
                            self.subtitles.push_packet(packet.stream_index,packet.timestamp_ms,packet.duration_ms,&packet.data);
                        }
                        _ => {}
                    }
                }
                Event::End(_serial) => {
                    if external { self.secondary_ended = true; } else { self.queue.drained = true; }
                    break;
                }
                Event::Failed(_serial,message) => {
                    // A failed decoder exits its worker permanently. Any newer
                    // requests to that same worker cannot have been processed.
                    if external { self.external_failed(&message); } else { self.failed(&message); }
                    break;
                }
            }
        }
    }

    fn video_due(&mut self) {
        let s = *self.transport.state();
        let mut next = None;
        while let Some(front) = self.queue.video.front() {
            let action = unsafe { redux_graph_video(front.timestamp, s.position,
                self.queue.target, self.queue.priming.into(), (s.play == 2).into(),
                if self.queue.exact_frame { 1 } else { self.frame_duration() }) };
            if action == 2 { break; }
            let frame = self.queue.video.pop_front().unwrap();
            self.queue.video_bytes -= frame.queued_bytes();
            if action == 1 {
                self.queue.priming = false;
                self.queue.exact_frame = false;
                if next.replace(frame).is_some() { self.dropped += 1; }
            } else { self.dropped += 1; }
        }
        if let Some(frame) = next {
            if crate::disc::in_menu() { crate::disc::present_menu(self, frame.timestamp); }
            self.presented = Some(frame);
            self.rendered += 1;
            self.refresh_video();
        }
        let overlay = self.subtitles.display_revision(s.position);
        let shaders = crate::shaders::revision();
        if self.overlay_revision != overlay || self.shader_revision != shaders {
            self.overlay_revision = overlay;
            self.shader_revision = shaders;
            self.refresh_video();
        }
    }

    pub(super) fn reset_audio_clock(&mut self) {
        self.written_end=None;
        self.reference.reset();
        self.reference_position=self.transport.state().position;
    }

    fn restore_encoded_pcm(&mut self, pcm: Vec<crate::bitstream::PairedPcm>) {
        self.encoded_fallback_count=self.encoded_fallback_count.saturating_add(pcm.len());
        for p in pcm.into_iter().rev() { self.queue.audio.push_front((p.timestamp_ms,p.samples,None)); }
    }

    pub(super) fn release_encoded(&mut self) {
        let restored=self.encoded_batch.recover();
        self.restore_encoded_pcm(restored);
        if self.queue.serial!=self.transport.state().serial || self.transport.state().load!=2 {
            self.encoded_batch.discard_uncertain();
            self.encoded_fallback_count=0;
        }
        if let Some(mut output)=self.encoded_output.take() {
            if let Err(e)=output.flush() { crate::filters::report("Encoded audio",&e); }
        }
        self.encoded_codec=None;
    }

    fn permits_encoded(&self,codec:crate::bitstream::Codec)->bool {
        let s=self.transport.state();
        !self.encoded_blocked && self.selected_external.is_none() &&
            self.audio.balance==0.0 && self.audio.gain_db==0.0 && !self.audio.auto_gain &&
            settings::output_value("audio_bass",0)==0 && settings::output_value("audio_treble",0)==0 &&
            settings::output_value("audio_width",100)==100 && settings::output_value("audio_crossfeed",0)==0 &&
            crate::bitstream::passthrough_allowed(codec,crate::decode::encoded::Options::from_settings().enabled(codec),
                s.rate,s.muted!=0,s.volume)
    }

    fn encoded_failed(&mut self,e:&str) {
        self.release_encoded();
        self.encoded_blocked=true;
        crate::filters::report("Encoded audio",e);
        set_error(&format!("Encoded output unavailable. Using PCM. {e}"));
    }

    fn pcm_failure(&mut self, error: &str) {
        self.output.take();
        self.output_failed = true;
        self.reset_audio_clock();
        if !self.queue.pcm.is_empty() && self.queue.pcm_retry == 0 {
            self.queue.pcm_retry = 1;
        } else if self.queue.pcm_retry != 3 {
            self.retry.failed(self.now());
            if !self.queue.pcm.is_empty() { self.queue.pcm_retry = 2; }
        }
        crate::filters::report("Audio output", error);
        set_error(error);
    }

    fn pending_pcm(&mut self, now: i64) -> bool {
        if self.queue.pcm_retry == 0 { return self.retry.ready(now); }
        let s = self.transport.state();
        let skip = unsafe { redux_graph_pcm_retry(
            s.position, s.duration, self.queue.pcm_end.unwrap_or(-1),
            (self.queue.pcm.len()/2) as i64, s.rate, self.queue.pcm_retry.into(),
            self.retry.ready(now).into(),
        ) };
        if skip < 0 { return false; }
        self.queue.pcm.drain(..2 * skip as usize);
        if self.queue.pcm.is_empty() { self.queue.pcm_retry = 0; }
        true
    }

    fn acknowledge_pcm(&mut self, result: Result<(), crate::audio::WriteError>, count: usize) -> Result<(), String> {
        match result {
            Ok(()) => {
                self.queue.pcm.drain(..count);
                self.queue.pcm_retry = 0;
                self.retry.reset();
                self.output_failed = false;
                self.audio_frames += (count/2) as u64;
                Ok(())
            }
            Err(crate::audio::WriteError::Rejected(error)) => Err(error),
            Err(crate::audio::WriteError::Unconfirmed) => {
                // A new transport serial discards these samples. Do not play
                // them a second time if the previous endpoint accepted them.
                self.queue.pcm_retry = 3;
                self.transport.pause(self.now());
                Err("PCM delivery unconfirmed. Seek or reopen before resuming.".into())
            }
        }
    }

    fn pump_audio(&mut self) -> Result<usize,String> {
        let s = *self.transport.state();
        if s.play != 2 {return Ok(0)}
        if self.queue.pcm_retry == 3 {
            self.transport.pause(self.now());
            return Ok(1);
        }
        if self.encoded_batch.uncertain() {return Ok(self.encoded_batch.held_samples().max(1))}
        if self.queue.audio.is_empty() && self.queue.pcm.is_empty() && self.output.is_none() && self.encoded_output.is_none() && !self.encoded_batch.building() && !self.encoded_batch.ready() {return Ok(0)}
        let rate=s.rate as f64/20.0;
        if !(0.15..=4.0).contains(&rate) {
            self.queue.audio.clear();
            self.encoded_fallback_count=0;
            self.queue.pcm.clear();
            self.queue.pcm_retry = 0;
            return Ok(0);
        }
        let mut buffered=0;
        if let Some(output)=&mut self.encoded_output {
            match output.queued_frames() {
                Ok(n)=>buffered=n,
                Err(e)=>self.encoded_failed(&e),
            }
        }
        let now=self.now();
        if let Some(output)=&mut self.output {
            let snapshot=output.clock()?;
            buffered=snapshot.queued_frames as usize;
            if let Some(end)=self.written_end && s.rate==20 {
                let delta=self.reference.correction(s.position,now,s.rate,&snapshot,end,true);
                self.transport.correct(delta,self.reference_position);
                self.reference_position=self.transport.state().position;
            }
        }
        let s=*self.transport.state();
        let limit=settings::output_clamped("audio_prefetch_ms",150,20,250) as usize*48;
        buffered=buffered.saturating_add(self.encoded_batch.held_samples());
        for _ in 0..96 {
            if self.encoded_batch.ready() {
                if !self.permits_encoded(crate::bitstream::Codec::Eac3) {
                    let held=self.encoded_batch.held_samples();
                    self.release_encoded(); buffered=buffered.saturating_sub(held); continue;
                }
                if self.output.is_some() && buffered>self.encoded_batch.held_samples() {break}
                self.output.take(); self.written_end=None;
                let endpoint=crate::endpoints::selected();
                let output=self.encoded_output.get_or_insert_with(crate::bitstream::EncodedSink::new);
                match self.encoded_batch.submit(output,(!endpoint.is_empty()).then_some(endpoint.as_str())) {
                    encoded_playback::Submission::Accepted(n)=>{
                        self.encoded_codec=Some(crate::bitstream::Codec::Eac3);
                        self.encoded_frames=self.encoded_frames.saturating_add(n as u64);
                        self.output_paused=false;
                    }
                    encoded_playback::Submission::Retry=>break,
                    encoded_playback::Submission::Fallback(pcm,error)=>{
                        let held=pcm.iter().map(|p|p.samples.len()/2).sum::<usize>();
                        self.restore_encoded_pcm(pcm); buffered=buffered.saturating_sub(held);
                        self.encoded_failed(&error); continue;
                    }
                    encoded_playback::Submission::Uncertain(error)=>{
                        self.encoded_blocked=true;
                        crate::filters::report("Encoded audio",&error);
                        set_error(&format!("Encoded delivery uncertain; seek or reopen before resuming. {error}"));
                        return Ok(buffered.max(1));
                    }
                    encoded_playback::Submission::Empty=>{}
                }
            }
            if unsafe { redux_playback_queue_audio_full(buffered as u64,limit as u64,self.encoded_batch.building().into()) } != 0 {break}
            if !self.queue.pcm.is_empty() {
                if self.encoded_output.is_some() {
                    if buffered!=0 {break}
                    self.release_encoded();
                }
                if self.output.is_none(){
                    if !self.pending_pcm(now) { break; }
                    if self.queue.pcm.is_empty() { continue; }
                    self.output=Some(Output::open(None)?);
                    self.output_paused=false;
                    self.reset_audio_clock();
                }
                let count=(2*(limit-buffered)).min(self.queue.pcm.len());
                let part = &mut self.queue.pcm.make_contiguous()[..count];
                if s.muted != 0 || s.volume == 0 { part.fill(0); }
                let result = self.output.as_mut().unwrap().write(part);
                self.acknowledge_pcm(result, count)?;
                buffered += count/2;
                self.written_end=self.queue.pcm_end.map(|end|
                    end.saturating_sub((self.queue.pcm.len() as i64).saturating_mul(s.rate)/1920));
                continue;
            }
            let Some((ts,samples,packet))=self.queue.audio.front() else {
                let done=if self.secondary_stream.is_some(){self.secondary_ended}else{self.queue.drained};
                if done && self.encoded_batch.building() {
                    let held=self.encoded_batch.held_samples();
                    let pcm=self.encoded_batch.recover(); self.restore_encoded_pcm(pcm);
                    self.encoded_blocked=true; buffered=buffered.saturating_sub(held); continue;
                }
                if done && !self.queue.tail {
                    self.queue.tail=true;
                    self.queue.pcm.extend(self.audio.drain_rate_pcm16(rate)?);
                    continue;
                }
                break;
            };
            let pts=self.audio.timestamp(*ts)?;
            let scheduled=buffered.saturating_sub(if self.encoded_batch.building() {self.encoded_batch.held_samples()} else {0});
            let skip=if self.encoded_fallback_count>0 {0} else {unsafe{redux_graph_audio_limit(pts,s.position,self.queue.target,(samples.len()/2) as i64,
                scheduled as i64,s.rate,limit as i64)}};
            if skip<0 {break}
            let can_batch=skip==0 && packet.as_ref().is_some_and(|p|p.codec==crate::bitstream::Codec::Eac3 && self.permits_encoded(p.codec));
            if self.encoded_batch.building() && !can_batch {
                let held=self.encoded_batch.held_samples();
                let pcm=self.encoded_batch.recover(); self.restore_encoded_pcm(pcm);
                self.encoded_blocked=true; buffered=buffered.saturating_sub(held); continue;
            }
            if can_batch {
                let (ts,samples,packet)=self.queue.audio.pop_front().unwrap();
                let packet=packet.unwrap(); let count=samples.len()/2;
                let old=self.encoded_batch.held_samples();
                match self.encoded_batch.push(ts,&packet.data,samples) {
                    encoded_playback::Intake::Pending|encoded_playback::Intake::Ready=>{
                        self.encoded_codec=Some(crate::bitstream::Codec::Eac3);
                        buffered=buffered.saturating_add(count);
                    }
                    encoded_playback::Intake::Fallback(pcm,reason)=>{
                        self.restore_encoded_pcm(pcm); buffered=buffered.saturating_sub(old);
                        self.encoded_blocked=true; crate::filters::report("Encoded audio",&reason);
                    }
                }
                continue;
            }
            if skip==0 && let Some(packet)=packet && self.permits_encoded(packet.codec) {
                if self.output.is_some() && buffered!=0 {break}
                self.output.take();
                self.written_end=None;
                let endpoint=crate::endpoints::selected();
                let output=self.encoded_output.get_or_insert_with(crate::bitstream::EncodedSink::new);
                match encoded_playback::submit_single(output,(!endpoint.is_empty()).then_some(endpoint.as_str()),packet.codec,packet.rate,&packet.data) {
                    encoded_playback::SingleSubmission::Accepted(n)=>{
                        self.encoded_codec=Some(packet.codec);
                        self.encoded_frames=self.encoded_frames.saturating_add(n as u64);
                        self.queue.audio.pop_front();
                        self.output_paused=false;
                        buffered+=n;
                        continue;
                    }
                    encoded_playback::SingleSubmission::Retry=>break,
                    encoded_playback::SingleSubmission::Fallback(e)=>self.encoded_failed(&e),
                    encoded_playback::SingleSubmission::Uncertain(e)=>{
                        let (ts,samples,_)=self.queue.audio.pop_front().unwrap();
                        buffered=buffered.saturating_add(samples.len()/2);
                        self.encoded_batch.quarantine_single(ts,samples);
                        self.encoded_blocked=true;
                        crate::filters::report("Encoded audio",&e);
                        set_error(&format!("Encoded delivery is uncertain; seek or reload to resume. {e}"));
                        break;
                    }
                }
            }
            if !self.retry.ready(now) { break; }
            let (_,mut samples,_)=self.queue.audio.pop_front().unwrap();
            self.encoded_fallback_count=self.encoded_fallback_count.saturating_sub(1);
            let offset=(skip as usize).saturating_mul(2);
            if offset>=samples.len() {continue}
            self.queue.pcm_end=Some(pts.saturating_add(samples.len() as i64/96));
            self.mixer.process(&mut samples[offset..])?;
            let converted=self.audio.process_rate_pcm16(&samples[offset..],rate)?;
            self.queue.pcm.extend(converted);
        }
        Ok(buffered)
    }

    fn finished(&mut self) {
        if self.end_handled { return; }
        self.end_handled = true;
        if self.live { return; }
        if crate::disc::in_menu() {
            if !crate::disc::nav::on_end(self) {
                set_error("The DVD menu's end command is unavailable.");
                self.transport.pause(self.now());
                self.sync_transport();
            }
            return;
        }
        if self.disc_item && let Some(done) = crate::disc::on_title_end(self) {
            if !done {
                set_error("The DVD title's end command is unavailable.");
                self.transport.pause(self.now());
                self.sync_transport();
            }
            return;
        }
        let s = *self.transport.state();
        let mut items = self.playlist.entries().iter().filter(|e| !e.folder);
        let following = items.any(|e| e.id == self.current_id()) && items.next().is_some();
        let count=settings::get("nLoops",1);
        let rewind=settings::get("fRewind",0);
        let action = unsafe {
            if self.disc_item {redux_graph_title_end(self.iteration,count,settings::get("fLoopForever",0),following.into(),rewind)}
            else {redux_graph_end_action(self.iteration,count,s.repeat_forever as i32,following.into(),rewind)}
        };
        if action == 1 {
            self.iteration = self.iteration.saturating_add(1);
            if self.disc_item {
                if !crate::disc::seek_title(self,0) {set_error("Could not restart disc title.");return;}
                if self.transport.state().load==1 {self.launch_mode=2;return;}
            }
            self.transport.play(self.now());
            self.sync_transport();
        } else if action == 2 && self.playlist.next() {
            crate::disc::advance(&self.source);
            self.load_current(0);
        } else if !crate::commands::completed(self) && action == 3 {
            if !self.seek_timeline(0,0) || self.transport.state().load!=2 {return;}
            self.transport.pause(self.now());
            self.sync_transport();
        }
    }

    fn preferences(&mut self) {
        self.sync_configured_audio_delay();
        self.volume_step = settings::get("nVolumeStep",5);
        let mode = settings::output_value("audio_replaygain",0);
        let preamp = settings::output_value("audio_replaygain_preamp_cdb",0);
        let gain = match self.gain {
            Some((m,p,db)) if (m,p)==(mode,preamp) => db,
            _ => {
                let tags = if self.secondary_stream.is_some() { &self.secondary_tags } else { &self.details.tags };
                let db = crate::audio_tags::replay_gain(tags,mode,preamp);
                self.gain = Some((mode,preamp,db));
                db
            }
        };
        let db = gain + settings::output_value("audio_gain_cdb",0) as f32 / 100.0;
        if let Err(error) = self.audio.set_gain_db(db.clamp(-120.0,60.0)) { set_error(&error); }
        self.audio.auto_gain = settings::output_value("bAudioAutoVolumeControl",0) != 0;
        self.audio.target_peak = settings::output_clamped("audio_norm_limit",75,1,100) as f32 / 100.;
        let forced = settings::get("fForcedSubtitles",0) != 0;
        if self.forced_only != forced {
            self.subtitles.set_forced_only(forced);
            self.forced_only = forced;
            self.refresh_video();
        }
        self.audio.balance = settings::output_value("nBalance",0) as f32 / 100.0;
        self.audio.set_pitch_preserving(settings::output_value("audio_pitch_preserving",1)!=0);
        let brightness = settings::output_value("video_brightness",0) as f32 / 100.;
        let contrast = settings::output_value("video_contrast",100) as f32 / 100.;
        let saturation = settings::output_value("video_saturation",100) as f32 / 100.;
        let hue = (settings::output_value("video_hue",0) as f32).to_radians();
        if (self.video.brightness,self.video.contrast,self.video.saturation,self.video.hue)
            != (brightness,contrast,saturation,hue) {
            self.video.brightness = brightness;
            self.video.contrast = contrast;
            self.video.saturation = saturation;
            self.video.hue = hue;
            self.refresh_video();
        }
    }

    fn update_broadcast(&mut self) {
        use crate::devices::BroadcastUpdate;
        let Some((generation, updates)) = &self.broadcast else { return };
        if !self.live || self.transport.state().generation != *generation || self.source != updates.source() {
            return;
        }
        if let Ok(elapsed) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
            if let Ok(seconds) = i64::try_from(elapsed.as_secs()) {
                updates.request_fallback_utc(seconds);
            }
        }
        let mut tags = Vec::new();
        match updates.take_latest() {
            Some(BroadcastUpdate::Snapshot(snapshot)) if snapshot.identity == updates.identity => {
                if let Some(station) = snapshot.station {
                    tags.push(("name".into(),station.name));
                    tags.push(("provider".into(),station.provider));
                }
                if let Some(current) = snapshot.now {
                    tags.push(("title".into(),current.title));
                    tags.push(("description".into(),current.description));
                }
                if let Some(next) = snapshot.next { tags.push(("next".into(),next.title)); }
            }
            Some(BroadcastUpdate::Discontinuity(id)) if id==updates.identity => {}
            _ => return,
        }
        std::sync::Arc::make_mut(&mut self.details).tags = tags;
        self.refresh_video();
    }

    pub fn service(&mut self) {
        self.poll_menu_preparation();
        self.preferences();
        self.apply_keyframe();
        let was_running=self.transport.state().play==2;
        self.transport.tick(self.now());
        if self.title_ab_tick(was_running) { return; }
        self.sync_transport();
        self.receive(false);
        if self.transport.state().load != 2 { return; }
        self.receive(true);
        self.update_broadcast();
        self.video_due();
        let buffered = self.pump_audio().unwrap_or_else(|e| {
            self.pcm_failure(&e);
            0
        });
        // The transport may run ahead while the output is stalled. Bound the
        // clock by samples actually accepted by the PCM device and drained.
        if self.transport.state().play == 2 && self.output.is_some() {
            if let (Some(end),Some(tracker))=(self.written_end,self.queue.radio.as_mut()) {
                let rate=self.transport.state().rate;
                if let Some(played)=radio_played(self.transport.state().position,end,buffered,rate) {
                    for tags in tracker.advance(played) {
                        std::sync::Arc::make_mut(&mut self.details).tags=tags;
                        self.revision=self.revision.wrapping_add(1);
                    }
                }
            }
        }
        let s = *self.transport.state();
        if unsafe { redux_playback_queue_eof(s.duration,s.position,self.queue.last_end,
            self.queue.drained.into(),buffered as u64,self.queue.video.len() as u64,self.queue.audio.len() as u64,
            self.queue.pcm.len() as u64,(s.play == 2).into()) } != 0 {
            self.transport.finish();
        }
        if self.transport.state().ended != 0 { self.finished(); }
    }
}

#[cfg(test)]
#[path = "settings_output_tests.rs"]
mod settings_output_tests;

#[cfg(test)]
#[path = "playback_queue_tests.rs"]
mod playback_queue_tests;

#[cfg(test)]
#[path = "playback_ab_tests.rs"]
mod playback_ab_tests;
