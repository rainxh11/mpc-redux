//! A decoder belongs to exactly one worker. Its only outbound channel is
//! bounded, including while paused. Dropping the receiver unblocks a full
//! queue, and the interrupt token wakes a blocked FFmpeg protocol read.
use crate::decode::{Cancel, Decoder, Frame, Metadata, RawVideoFrame, TrackKind};
use crate::decode::encoded::{self,Encoded,Route};
#[path="pipeline/buffer_filter.rs"]
mod buffer_filter;
#[path="pipeline/reset_queue.rs"]
mod reset_queue;
use buffer_filter::{QueueReceiver,QueueSender};
use reset_queue::{Poll,ResetReceiver,ResetSender};
use std::thread::{self, JoinHandle};
unsafe extern "C" {
    fn redux_playback_queue_selection_changed(old_present:i32,old:i32,new_present:i32,new:i32)->i32;
    fn redux_playback_queue_seek_target(seekable:i32,live:i32,position:i64,offset:i64)->i64;
}
fn selection_changed(old:Option<i32>,new:Option<i32>)->bool {
    unsafe { redux_playback_queue_selection_changed(old.is_some().into(),old.unwrap_or_default(),new.is_some().into(),new.unwrap_or_default()) != 0 }
}


#[derive(Clone, Copy, Debug)]
pub struct Selection {
    pub video: Option<i32>,
    pub audio: Option<i32>,
    pub subtitle: Option<i32>,
}

impl Selection {
    fn read(decoder: &Decoder) -> Self {
        Self {
            video: decoder.selected_track(TrackKind::Video),
            audio: decoder.selected_track(TrackKind::Audio),
            subtitle: decoder.selected_track(TrackKind::Subtitle),
        }
    }
    fn apply(self, decoder: &mut Decoder) -> Result<(), String> {
        for (kind, index) in [(TrackKind::Video, self.video), (TrackKind::Audio, self.audio),
                              (TrackKind::Subtitle, self.subtitle)] {
            if selection_changed(decoder.selected_track(kind),index) {
                decoder.select_track(kind, index)?;
            }
        }
        Ok(())
    }
}

pub struct Opened {
    pub seekable: bool,
    pub metadata: Metadata,
    pub preferred_start: Option<(i64, bool)>,
    pub fonts: Option<crate::embedded_fonts::FontBatch>,
    pub broadcast: Option<crate::devices::BroadcastUpdates>,
    pub selection: Selection,
    pub probe: Option<String>,
    pub splitter: Option<&'static str>,
    pub direct_reader: bool,
    pub native_audio: Option<&'static str>,
    pub stream_ids: Vec<(i32,i32)>,
    pub dispositions: Vec<crate::languages::Disposition>,
    pub subtitle_tags: Vec<(i32,u32)>,
    pub rotation: u32,
    pub programs: crate::program::Programs,
    pub details: crate::container::Details,
    pub companions: crate::sidecar::Matches,
    pub subtitle_headers: Vec<(i32, Vec<u8>)>,
}

pub enum Event {
    Ready(Box<Opened>),
    Radio(i64,i64,std::sync::Arc<[u8]>,Vec<u8>,Option<crate::icy::StationFallback>),
    VideoInfo(i64, bool, Vec<i64>),
    Reselected(i64, Option<&'static str>, Option<(i32,u32, Option<(u32, u32)>)>),
    Decoded(i64, Frame, Option<Encoded>, Option<RawVideoFrame>),
    End(i64),
    Failed(i64, String),
}

fn emit(events:&QueueSender<Event>,generation:u64,event:Event)->Result<(),()> {
    let serial=match &event {
        Event::Ready(_) | Event::Failed(..)=>None,
        Event::Radio(s,..) | Event::VideoInfo(s,..) | Event::Reselected(s,..)
        | Event::Decoded(s,..) | Event::End(s)=>Some(*s),
    };
    events.send(serial.map(|s|(s,generation)),event)
}

struct Reset {
    serial: i64,
    generation: u64,
    position: i64,
    selection: Selection,
}

struct Request {
    path: String,
    audio_only: bool,
    live: bool,
    segment: Option<crate::disc::Segment>,
    options: crate::sidecar::Options,
    service: Option<(u16,Option<u16>)>,
    hardware: bool,
    deinterlace: i32,
    encoded: encoded::Options,
}

// Snapshot on the initiating thread; worker threads do not own the profile.
pub(crate) fn decoder_settings(audio_only: bool) -> (bool, i32) {
    (crate::settings::output_value("video_hwdecode",1)!=0 && !audio_only,
     crate::settings::output_value("video_deinterlace",0))
}

pub struct Pipeline {
    cancel: Cancel,
    commands: Option<ResetSender<Reset>>,
    events: Option<QueueReceiver<Event>>,
    worker: Option<JoinHandle<()>>,
    pending: std::cell::RefCell<Option<Event>>,
}

impl Pipeline {
    pub fn open(path: String, serial: i64, audio_only: bool, service:Option<(u16,Option<u16>)>, live:bool) -> Result<Self, String> {
        // These are owned by the application thread. Capture the options
        // before giving the worker any filesystem or decoder work.
        let segment = if audio_only || live { None } else { crate::disc::segment(&path) };
        Self::open_segment(path,serial,audio_only,service,live,segment)
    }
    pub(crate) fn open_menu(path:String,serial:i64,segment:crate::disc::Segment)->Result<Self,String> {
        Self::open_segment(path,serial,false,None,false,Some(segment))
    }
    fn open_segment(path:String,serial:i64,audio_only:bool,service:Option<(u16,Option<u16>)>,live:bool,segment:Option<crate::disc::Segment>)->Result<Self,String> {
        let (hardware, deinterlace) = decoder_settings(audio_only);
        let request = Request {
            path, audio_only, live, segment, service, options: crate::sidecar::Options::from_settings(),
            hardware, deinterlace,
            encoded: if live || audio_only {Default::default()} else {encoded::Options::from_settings()},
        };
        let cancel = Cancel::default();
        let token = cancel.clone();
        let (commands, requests) = reset_queue::channel();
        let (sender, events) = buffer_filter::channel(serial,4);
        let worker = thread::Builder::new().name("Blood decoder".into()).spawn(move || {
            let _scope = match crate::BloodThread::enter() {
                Ok(scope) => scope,
                Err(e) => { sender.startup_failure(Event::Failed(serial, e)); return; }
            };
            let mut current = serial;
            if let Err(error) = run(request, token, requests, &sender, &mut current) {
                let _ = emit(&sender,0,Event::Failed(current, error));
            }
            crate::video::shutdown_renderer();
        }).map_err(|e| e.to_string())?;
        Ok(Self { cancel, commands: Some(commands), events: Some(events), worker: Some(worker),pending:std::cell::RefCell::new(None) })
    }

    pub fn reset(&self, serial: i64, position: i64, selection: Selection) -> bool {
        self.events.as_ref().is_some_and(|events| events.reset(serial,|generation| self.commands.as_ref().is_some_and(|tx| tx.send(Reset { serial, generation, position, selection }))))
    }

    pub fn poll(&self) -> Option<Event> {
        self.pending.borrow_mut().take().or_else(||self.events.as_ref()?.try_recv())
    }
    pub(crate) fn put_ready(&self,event:Event) { *self.pending.borrow_mut()=Some(event); }
    // A superseded menu preparation must not block the player thread while a
    // decoder observes cancellation. Closing both queues wakes bounded sends;
    // the detached worker owns and releases its decoder when it exits.
    pub(crate) fn cancel_preparation(mut self) {
        self.cancel.cancel();
        self.commands.take();self.events.take();self.worker.take();
    }
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        self.cancel.cancel();
        self.commands.take();
        self.events.take();
        if let Some(worker) = self.worker.take() { let _ = worker.join(); }
    }
}

fn run(request: Request, cancel: Cancel, commands: ResetReceiver<Reset>, events: &QueueSender<Event>,
       serial: &mut i64) -> Result<(), String> {
    let Request {path,audio_only,live,segment,options,service,hardware,deinterlace,encoded}=request;
    let local = !live && !path.contains("://") && !path.starts_with(r"\\");
    let xa = if local && segment.is_none() {
        crate::cdxa::layout(&path,||cancel.cancelled())
    } else { None };
    let mut broadcast = None;
    let mut decoder = match segment.as_ref() {
        _ if live => {
            let (reader, updates) = crate::devices::open_broadcast_with_updates(&path, &cancel)?;
            if !service.is_some_and(|(id,_)| id == updates.identity.service_id) {
                return Err("The selected broadcast service does not match this tuner.".into());
            }
            broadcast = Some(updates);
            Decoder::open_live(reader, &cancel)?
        }
        Some(s) if !s.ranges.is_empty() => Decoder::open_disc_ranges(&s.ranges,&cancel,hardware)?,
        _ if xa.is_some() => Decoder::open_xa(&path,xa.as_ref().unwrap(),&cancel,hardware)?,
        _ if segment.is_none() => Decoder::open_media(&path, &cancel, hardware)?,
        _ => Decoder::open_options(&path, &cancel, hardware)?,
    };
    decoder.deinterlace=deinterlace;
    decoder.set_renderer_raw_video_enabled(!audio_only);
    let splitter = if xa.is_some() { Some("CD-XA") } else { decoder.splitter() };
    let mut metadata = decoder.metadata().clone();
    if live { metadata.duration_ms=None; }
    let mut offset = 0;
    let mut clip_end = None;
    if let Some(s) = segment.as_ref().filter(|s|s.end_ms>=0) {
        let origin = decoder.origin_ms();
        offset = s.start_ms.checked_sub(origin).ok_or("Disc time is out of range")?;
        let length = s.end_ms.checked_sub(s.start_ms).filter(|n| *n>0).ok_or("Invalid disc interval")?;
        metadata.duration_ms = Some(length);
        clip_end = Some(length);
        if offset > 0 { decoder.seek(offset)?; }
    } else if let Some(s) = segment.as_ref().filter(|s| s.duration_ms > 0) {
        metadata.duration_ms=Some(s.duration_ms);
        clip_end=Some(s.duration_ms);
    }
    let mut selection = Selection::read(&decoder);
    let programs = decoder.programs();
    let mut headers_left = 16 * 1024 * 1024;
    let mut subtitle_headers = Vec::new();
    let mut stream_ids = Vec::new();
    let mut subtitle_tags = Vec::new();
    let mut dispositions = Vec::new();
    for track in &metadata.tracks {
        let stream_index = track.stream_index;
        stream_ids.push((stream_index, decoder.stream_id(stream_index)));
        let (forced, default) = decoder.stream_flags(stream_index);
        dispositions.push(crate::languages::Disposition { stream_index, forced, default });
        if !audio_only && track.kind == TrackKind::Subtitle {
            subtitle_tags.push((stream_index, decoder.codec_tag(stream_index)));
            if let Some(data) = decoder.subtitle_extradata(stream_index).filter(|d| d.len() <= headers_left) {
                headers_left -= data.len();
                subtitle_headers.push((stream_index, data.to_vec()));
            }
        }
    }
    let preferred = |kind, text: &str, selected| {
        crate::languages::choose_with_dispositions(&metadata.tracks, kind, text, selected, &dispositions)
    };
    selection.audio = preferred(TrackKind::Audio, &options.audio_languages, selection.audio);
    if audio_only {
        if selection.audio.is_none() { return Err("The selected file has no audio track.".into()); }
        selection.video = None;
        selection.subtitle = None;
    } else {
        selection.subtitle = preferred(TrackKind::Subtitle, &options.subtitle_languages, selection.subtitle);
        programs.resolve(service, &mut selection)?;
    }
    selection.apply(&mut decoder)?;
    let mut encoded_route=if segment.is_none(){Route::plan(&decoder,encoded)}else{None};
    let probe = if local && !audio_only { crate::probe::inspect(&path) } else { None };
    let mut details = crate::container::Details::default();
    let mut companions = crate::sidecar::Matches::default();
    if local && segment.is_none() {
        details = crate::container::inspect(&path).unwrap_or_default();
    }
    if !decoder.input_tags.is_empty() {details.tags.append(&mut decoder.input_tags);}
    if local && !audio_only && segment.is_none() {
        companions = crate::sidecar::find_with_options(&path,&options);
        if metadata.chapters.is_empty() { metadata.chapters = std::mem::take(&mut details.chapters); }
        if metadata.chapters.is_empty() { metadata.chapters = std::mem::take(&mut companions.chapters); }
    }
    let radio=!audio_only && !live && path.split_once("://").is_some_and(|(scheme,_)|
        scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"));
    let headers:std::sync::Arc<[u8]>=if radio {decoder.radio_data(false)} else {Vec::new()}.into();
    let mut last_packet=if radio {decoder.radio_data(true)} else {Vec::new()};
    let station_fallback=decoder.station_fallback();
    let mut radio_tags = radio.then(crate::icy::MetadataTracker::default);
    if let Some(tracker) = &mut radio_tags {
        tracker.set_station_fallback(station_fallback.clone());
        details.tags = tracker.update(&headers,&last_packet);
    }
    let mut packet_buffer=Vec::with_capacity(4080);
    let mut radio_resync=false;
    let current_video = selection.video;
    let opened = Opened { seekable: decoder.seekable() && !live, metadata,selection,probe,splitter,details,companions,subtitle_headers,programs,broadcast,
        preferred_start: decoder.preferred_start,
        fonts: if audio_only {None} else {decoder.fonts.take()},
        direct_reader: decoder.direct_reader(), native_audio: decoder.native_audio(), stream_ids, dispositions, subtitle_tags,
        rotation: current_video.map_or(0, |v|decoder.rotation(v)) };
    let mut generation=0u64;
    if emit(events, generation, Event::Ready(Box::new(opened))).is_err() { return Ok(()); }
    let mut reported_hardware = None;
    let mut drained = false;
    loop {
        let request = if drained {
            match commands.recv() { Ok(c) => Some(c), Err(_) => return Ok(()) }
        } else {
            match commands.try_recv() {
                Poll::Item(c) => Some(c),
                Poll::Closed => return Ok(()),
                Poll::Empty => None,
            }
        };
        if let Some(request) = request {
            // A complete selection accompanies the latest pending seek.
            *serial = request.serial;
            generation=request.generation;
            let audio_changed=selection_changed(decoder.selected_track(TrackKind::Audio),request.selection.audio);
            request.selection.apply(&mut decoder)?;
            if audio_changed && segment.is_none(){encoded_route=Route::plan(&decoder,encoded);}
            let target=unsafe { redux_playback_queue_seek_target(decoder.seekable().into(),live.into(),request.position,offset) };
            if target >= 0 {
                decoder.seek(target)?;
                if let Some(route)=&encoded_route { route.reset(); }
            }
            // The UI can discard this acknowledgement if a new seek wins the
            // race. Carry full metadata on every acknowledgement.
            let changed = request.selection.video
                .map(|v| (v,decoder.rotation(v), decoder.metadata().sample_aspect_ratio));
            if emit(events, generation, Event::Reselected(*serial, decoder.native_audio(), changed)).is_err() { return Ok(()) }
            reported_hardware = None;
            radio_resync=radio;
            drained = false;
        }
        let event = match decoder.next_frame()? {
            Some(mut frame) => {
                let mut raw = if matches!(frame, Frame::Video { .. }) { decoder.take_raw_video_frame() } else { None };
                if let (Some(info), Frame::Video { timestamp_ms, width, height, .. }) = (&raw, &frame) {
                    if info.width != *width || info.height != *height || (info.timestamp_known && info.timestamp_ms != *timestamp_ms) { raw = None; }
                }
                if radio && let Frame::Audio{timestamp_ms,..} = &frame {
                    decoder.radio_data_into(true,&mut packet_buffer);
                    if radio_resync || packet_buffer!=last_packet {
                        if emit(events, generation, Event::Radio(*serial,*timestamp_ms,headers.clone(),packet_buffer.clone(),station_fallback.clone())).is_err(){return Ok(())}
                        last_packet.clear();
                        last_packet.extend_from_slice(&packet_buffer);
                        radio_resync=false;
                    }
                }
                if let Some(end) = clip_end {
                    let pts = match &mut frame {
                        Frame::Video{timestamp_ms,..}|Frame::Audio{timestamp_ms,..} => timestamp_ms,
                        Frame::Subtitle(packet) => &mut packet.timestamp_ms,
                    };
                    *pts = pts.saturating_sub(offset);
                    let relative = *pts;
                    if relative >= end {
                        // Audio and subtitles can be interleaved ahead of the
                        // last video frame. Use the selected clock stream.
                        if matches!(frame,Frame::Video{..}) || request_clock_is_audio(&frame, &decoder) {
                            drained = true;
                            if emit(events, generation, Event::End(*serial)).is_err() { return Ok(()); }
                        }
                        continue;
                    }
                    if let Frame::Audio{samples,..} = &mut frame {
                        let available = end.saturating_sub(relative).saturating_mul(96);
                        samples.truncate(available as usize);
                    } else if let Frame::Subtitle(packet) = &mut frame {
                        packet.duration_ms=packet.duration_ms.min(end.saturating_sub(relative));
                    }
                }
                if matches!(frame, Frame::Video { .. }) && reported_hardware != Some(decoder.hardware_active()) {
                    let accelerated = decoder.hardware_active();
                    reported_hardware = Some(accelerated);
                    if emit(events, generation, Event::VideoInfo(*serial, accelerated, decoder.keyframes())).is_err() {
                        return Ok(());
                    }
                }
                let compressed=match (&encoded_route,&frame) {
                    (Some(route),Frame::Audio{timestamp_ms,samples})=>route.frame(&decoder,*timestamp_ms,samples),
                    _=>None,
                };
                if let Some(raw) = &mut raw { raw.timestamp_ms = raw.timestamp_ms.saturating_sub(offset); }
                Event::Decoded(*serial, frame,compressed,raw)
            }
            None => { drained = true; Event::End(*serial) }
        };
        if emit(events, generation, event).is_err() { return Ok(()); }
    }
}

fn request_clock_is_audio(frame:&Frame,decoder:&Decoder)->bool {
    matches!(frame,Frame::Audio{..}) && decoder.selected_track(TrackKind::Video).is_none()
}

#[cfg(test)]
#[path = "playback_queue_pipeline_tests.rs"]
mod playback_queue_pipeline_tests;
