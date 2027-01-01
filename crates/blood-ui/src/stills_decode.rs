//! Worker-local replay of the selected embedded subtitle stream.
use std::collections::VecDeque;
use crate::decode::{Cancel,Decoder,Frame,SubtitlePacket,TrackKind};
use crate::subtitles::{RenderSnapshot,Subtitles,SubtitleTrack};
unsafe extern "C" {
 fn redux_stills_subtitle_kind(data:*const u8,len:usize)->i32;
 fn redux_stills_subtitle_packet(kind:i32,start:i64,previous:i64,count:u64,bytes:u64)->i32;
 fn redux_stills_subtitle_due(start:i64,time:i64,delay:i64)->i32;
 fn redux_stills_xsub_start(data:*const u8,len:usize,width:u32,height:u32,tag:u32,codec:*const u8,codec_len:usize)->i64;
}
fn kind(codec:&str)->i32 {let lower=codec.to_ascii_lowercase();unsafe{redux_stills_subtitle_kind(lower.as_ptr(),lower.len())}}
pub(super) fn supported(codec:&str)->bool {kind(codec)!=0}
/// A bounded, cancellable source scan collects all packets once. Text cues
/// must all be present before timing overrides can be matched. Stateful
/// bitmaps stay compressed until each ordered sample is rendered.
pub(super) struct Reader {
 cancel:Cancel, subtitles:Subtitles, config:RenderSnapshot, stream:i32,
 text:bool, pending:VecDeque<(i64,SubtitlePacket)>, last_target:i64, delay:i64,
}
impl Reader {
 pub(super) fn new(source:&str,cancel:&Cancel,config:RenderSnapshot,delay:i64)->Result<Self,String>{
  let stream=config.stream().ok_or("No embedded subtitle stream is selected.")?;
  let mut decoder=Decoder::open_media(source,cancel,false)?;
  let track=decoder.metadata().tracks.iter().find(|t|t.kind==TrackKind::Subtitle && t.stream_index==stream).ok_or("The selected subtitle stream is no longer present.")?;
  let codec=track.codec.to_ascii_lowercase();
  let codec_kind=kind(&codec);let text=codec_kind==1;let xsub=codec_kind==3;
  if codec_kind==0{return Err(format!("Embedded subtitle format {codec} is not supported."))}
  let descriptor=SubtitleTrack{stream_index:stream,codec:track.codec.clone(),language:track.language.clone(),title:track.title.clone()};
  let header=decoder.subtitle_extradata(stream).map(<[u8]>::to_vec);let tag=decoder.codec_tag(stream);let canvas=(decoder.metadata().width,decoder.metadata().height);
  decoder.select_track(TrackKind::Video,None)?;decoder.select_track(TrackKind::Audio,None)?;decoder.select_track(TrackKind::Subtitle,Some(stream))?;
  let mut subtitles=Subtitles::default();subtitles.set_embedded_tracks(vec![descriptor]);subtitles.set_canvas(canvas.0,canvas.1);subtitles.set_codec_tag(stream,tag);
  if let Some(header)=header{subtitles.set_extradata(stream,&header)}
  if !subtitles.select(Some(0)){return Err("Could not select the embedded subtitle stream.".into())}
  let mut pending=VecDeque::new();let mut packets=0usize;let mut bytes=0usize;let mut last_pts=i64::MIN;
  loop {
   if cancel.cancelled(){return Err("Subtitle preparation cancelled.".into())}
   let Some(frame)=decoder.next_frame()? else {break};
   if let Frame::Subtitle(packet)=frame {
    if packet.stream_index!=stream{continue}
    packets=packets.checked_add(1).ok_or("Subtitle packet limit exceeded.")?;
    bytes=bytes.checked_add(packet.data.len()).ok_or("Subtitle packet limit exceeded.")?;
    if text {
     if unsafe{redux_stills_subtitle_packet(codec_kind,packet.timestamp_ms,last_pts,packets as u64,bytes as u64)}!=1{return Err("Subtitle preroll is too large.".into())}
     if !subtitles.push_packet(stream,packet.timestamp_ms,packet.duration_ms,&packet.data){return Err("Could not decode the selected embedded subtitle packet.".into())}
    } else {
     let start=if xsub {
      let start=unsafe{redux_stills_xsub_start(packet.data.as_ptr(),packet.data.len(),canvas.0,canvas.1,tag,codec.as_ptr(),codec.len())};
      if start<0{return Err("Could not decode an embedded XSUB packet.".into())}start
     } else {packet.timestamp_ms};
     match unsafe{redux_stills_subtitle_packet(codec_kind,start,last_pts,packets as u64,bytes as u64)} {1=>{},-2=>return Err("Bitmap subtitle packets are not ordered.".into()),_=>return Err("Subtitle preroll is too large.".into())}
     last_pts=start;pending.push_back((start,packet));
    }
   }
  }
  if cancel.cancelled(){return Err("Subtitle preparation cancelled.".into())}
  if text && !subtitles.apply_snapshot(&config){return Err("Edited subtitle timing could not be matched after preroll.".into())}
  Ok(Self{cancel:cancel.clone(),subtitles,config,stream,text,pending,last_target:i64::MIN,delay})
 }
 pub(super) fn overlay(&mut self,time:i64,width:u32,height:u32,pixels:&mut [u8])->Result<(),String>{
  if time<self.last_target{return Err("Subtitle sample times are not ordered.".into())}self.last_target=time;
  if !self.text {
   while self.pending.front().is_some_and(|(start,_)|unsafe{redux_stills_subtitle_due(*start,time,self.delay)}!=0) {
    if self.cancel.cancelled(){return Err("Subtitle preparation cancelled.".into())}
    let (_,packet)=self.pending.pop_front().unwrap();
    if !self.subtitles.push_packet(self.stream,packet.timestamp_ms,packet.duration_ms,&packet.data){return Err("Could not decode the selected embedded subtitle packet.".into())}
   }
   if !self.subtitles.apply_snapshot(&self.config){return Err("Subtitle settings could not be matched after preroll.".into())}
  }
  if self.cancel.cancelled(){return Err("Subtitle preparation cancelled.".into())}
  self.subtitles.overlay(time,width,height,pixels)
 }
}

#[cfg(test)] #[path="stills_tests/fixtures.rs"] mod fixtures;
#[cfg(test)] mod tests {
 use super::*;
 use std::time::{Duration,Instant};
 fn config(codec:&str,delay:i32,canvas:(u32,u32))->RenderSnapshot {let mut s=Subtitles::default();s.set_embedded_tracks(vec![SubtitleTrack{stream_index:1,codec:codec.into(),language:None,title:None}]);assert!(s.select(Some(0)));s.set_canvas(canvas.0,canvas.1);s.set_delay_ms(delay);s.render_snapshot()}
 #[test] #[ignore = "requires REDUX_TEST_FFMPEG"] fn decoder_reads_unseen_embedded_cues_and_respects_time(){
  let _rt=crate::BloodThread::enter().unwrap();let media=fixtures::Media::new();let source=media.text();let cancel=Cancel::default();let mut reader=Reader::new(fixtures::str_path(&source),&cancel,config("subrip",200,(128,72)),200).unwrap();
  assert_eq!(reader.subtitles.visible_text(500),"First cue");assert!(reader.subtitles.visible_text(4050).is_empty());assert_eq!(reader.subtitles.visible_text(4500),"Unseen العربية cue");assert!(reader.subtitles.visible_text(7000).is_empty());
  let mut p=vec![0;128*72*4];reader.overlay(4500,128,72,&mut p).unwrap();assert!(p.iter().any(|x|*x!=0));cancel.cancel();assert!(reader.overlay(4600,128,72,&mut p).is_err());
 }
 #[test] #[ignore = "requires REDUX_TEST_FFMPEG"] fn selected_pgs_and_dvd_packets_replay_with_real_media(){
  let _rt=crate::BloodThread::enter().unwrap();let media=fixtures::Media::new();media.bitmap();let token=Cancel::default();
  for (name,codec,end) in [("pgs.mkv","hdmv_pgs_subtitle",2500),("dvd.mkv","dvd_subtitle",2500)] {
   let mut reader=Reader::new(fixtures::str_path(&media.path(name)),&token,config(codec,0,(64,64)),0).unwrap();let mut pixels=vec![0;64*64*4];reader.overlay(500,64,64,&mut pixels).unwrap();assert!(pixels.chunks_exact(4).any(|p|p[3]>0),"{name}");pixels.fill(0);reader.overlay(end,64,64,&mut pixels).unwrap();assert!(pixels.chunks_exact(4).all(|p|p[3]==0),"{name}");
  }
 }
 #[test] #[ignore = "requires REDUX_TEST_FFMPEG"] fn real_encoded_dxsb_and_dxsa_tags_control_worker_overlay(){
  let _rt=crate::BloodThread::enter().unwrap();let media=fixtures::Media::new();media.xsub();let token=Cancel::default();
  for name in ["xsub.avi","alpha.avi"] {let mut reader=Reader::new(fixtures::str_path(&media.path(name)),&token,config("xsub",0,(64,64)),0).unwrap();let mut pixels=vec![0;64*64*4];reader.overlay(1000,64,64,&mut pixels).unwrap();assert!(pixels.iter().all(|b|*b==0));reader.overlay(1500,64,64,&mut pixels).unwrap();assert!(pixels.chunks_exact(4).any(|p|p[3]>0),"{name}");if name=="alpha.avi" {assert!(pixels.chunks_exact(4).any(|p|p[3]>0 && p[3]<255),"DXSA alpha was not preserved");}pixels.fill(0);reader.overlay(3600,64,64,&mut pixels).unwrap();assert!(pixels.chunks_exact(4).all(|p|p[3]==0),"{name}");}
 }
 #[test] #[ignore = "requires REDUX_TEST_FFMPEG"] fn real_ffmpeg_dvb_subtitle_replays_and_clears(){
  let _rt=crate::BloodThread::enter().unwrap();let media=fixtures::Media::new();media.bitmap();let token=Cancel::default();let mut reader=Reader::new(fixtures::str_path(&media.path("dvb.ts")),&token,config("dvbsub",0,(64,64)),0).unwrap();let mut seen=false;let mut cleared=false;for ms in [0,500,1000,1500,2000,2500,3000,3500] {let mut pixels=vec![0;64*64*4];reader.overlay(ms,64,64,&mut pixels).unwrap();let any=pixels.chunks_exact(4).any(|p|p[3]!=0);if any{seen=true}else if seen{cleared=true}}assert!(seen,"DVB caption was never visible");assert!(cleared,"DVB caption did not clear");
 }
 #[test] #[ignore = "requires REDUX_TEST_FFMPEG"] fn subtitle_open_is_interrupted_by_cancellation(){
  let _rt=crate::BloodThread::enter().unwrap();let media=fixtures::Media::new();let source=media.text();let token=Cancel::default();token.cancel();let start=Instant::now();let result=Reader::new(fixtures::str_path(&source),&token,config("subrip",0,(128,72)),0);assert!(result.is_err());assert!(start.elapsed()<Duration::from_secs(5),"cancelled local open took too long");
 }
}
