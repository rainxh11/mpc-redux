//! A compact immutable snapshot of the actual subtitle renderer output.
//! Creation is on the player thread; only owned pixels are sent to workers.
use std::{collections::HashMap,sync::Arc};
use crate::subtitles::Subtitles;
unsafe extern "C" {
 fn redux_stills_overlay_bounds(src:*const u8,len:usize,w:u32,h:u32,out:*mut u32,out_len:usize)->u32;
 fn redux_stills_overlay_pack(src:*const u8,len:usize,w:u32,h:u32,x:u32,y:u32,cw:u32,ch:u32,dst:*mut u8,dst_len:usize)->u32;
 fn redux_stills_overlay_apply(src:*const u8,len:usize,w:u32,h:u32,dst:*mut u8,dst_len:usize,dw:u32,dh:u32,x:u32,y:u32)->u32;
}
const MAX_SNAPSHOT_BYTES:usize=64*1024*1024;
#[derive(Debug)]
pub(super) struct Snapshot {width:u32,height:u32,bounds:[u32;4],pixels:Vec<u8>}
impl Snapshot {
 pub(super) fn apply(&self,width:u32,height:u32,dst:&mut [u8])->Result<(),String>{
  if (width,height)!=(self.width,self.height) {return Err("The video dimensions changed while preparing subtitle images.".into())}
  let [x,y,w,h]=self.bounds;
  if unsafe{redux_stills_overlay_apply(self.pixels.as_ptr(),self.pixels.len(),w,h,dst.as_mut_ptr(),dst.len(),width,height,x,y)}!=1{return Err("Could not composite captured subtitles.".into())}
  Ok(())
 }
}
/// Must be called while the player is borrowed on the UI thread.
pub(super) fn capture(subs:&Subtitles,width:u32,height:u32,times:&[i64])->Result<Vec<Option<Arc<Snapshot>>>,String>{
 if subs.selected_index().is_none(){return Ok(vec![None;times.len()])}
 let len=(width as usize).checked_mul(height as usize).and_then(|n|n.checked_mul(4)).filter(|&n|n>0 && n<=128*1024*1024).ok_or("Subtitle frame dimensions are unavailable or too large.")?;
 if width>8192 || height>8192{return Err("Subtitle frame dimensions are too large.".into())}
 let mut canvas=vec![0u8;len];let mut cache:HashMap<u64,Arc<Snapshot>>=HashMap::new();let mut total=0usize;let mut result=Vec::with_capacity(times.len());
 for &time in times {
  let revision=subs.display_revision(time);
  if let Some(existing)=cache.get(&revision) {result.push(Some(existing.clone()));continue}
  canvas.fill(0);subs.overlay(time,width,height,&mut canvas)?;
  let mut bounds=[0u32;4];
  if unsafe{redux_stills_overlay_bounds(canvas.as_ptr(),canvas.len(),width,height,bounds.as_mut_ptr(),4)}!=1{return Err("Could not inspect subtitle pixels.".into())}
  let [x,y,w,h]=bounds;let packed_len=(w as usize).checked_mul(h as usize).and_then(|n|n.checked_mul(4)).ok_or("Subtitle image too large.")?;
  total=total.checked_add(packed_len).filter(|&n|n<=MAX_SNAPSHOT_BYTES).ok_or("Too many subtitle pixels for one export.")?;
  let mut pixels=vec![0;packed_len];
  if unsafe{redux_stills_overlay_pack(canvas.as_ptr(),canvas.len(),width,height,x,y,w,h,pixels.as_mut_ptr(),pixels.len())}!=1{return Err("Could not capture subtitle pixels.".into())}
  let snapshot=Arc::new(Snapshot{width,height,bounds,pixels});cache.insert(revision,snapshot.clone());result.push(Some(snapshot));
 }
 Ok(result)
}
#[cfg(test)] mod tests {
 use super::*;
 #[test] fn packed_pixels_preserve_alpha_and_reject_wrong_dimensions(){
  let snapshot=Snapshot{width:2,height:1,bounds:[1,0,1,1],pixels:vec![0,0,128,128]};
  let mut dst=[20,40,60,255,20,40,60,255];snapshot.apply(2,1,&mut dst).unwrap();assert_eq!(dst,[20,40,60,255,10,20,158,255]);
  assert!(snapshot.apply(1,2,&mut dst).is_err());
 }
}
#[cfg(test)] mod bitmap_tests {
 use super::*;
 fn track(codec:&str)->crate::subtitles::SubtitleTrack {crate::subtitles::SubtitleTrack{stream_index:4,codec:codec.into(),language:None,title:None}}
 fn verify(s:&Subtitles,w:u32,h:u32,times:&[i64]) {
  let layers=capture(s,w,h,times).unwrap();
  for (&time,layer) in times.iter().zip(layers) {
   let mut direct=[30,60,90,255].repeat((w*h) as usize);let mut captured=direct.clone();
   s.overlay(time,w,h,&mut direct).unwrap();layer.unwrap().apply(w,h,&mut captured).unwrap();
   for (a,b) in direct.iter().zip(captured.iter()) {assert!((i16::from(*a)-i16::from(*b)).abs()<=1,"time {time}: {a} != {b}");}
  }
 }
 #[test] fn real_pgs_forced_alpha_and_clear_timing(){
  let mut s=Subtitles::default();s.set_embedded_tracks(vec![track("hdmv_pgs_subtitle")]);assert!(s.select(Some(0)));s.set_forced_only(true);s.set_delay_ms(100);
  let p=[22,0,19,0,4,0,3,16,0,1,128,0,0,1,0,2,0,64,0,1,0,1,20,0,7,0,0,1,81,240,90,255,21,0,15,0,2,0,192,0,0,8,0,2,0,1,1,1,0,0,128,0,0];
  assert!(s.push_packet(4,1000,0,&p));let u=[20,0,7,0,1,1,81,240,90,128,128,0,0];assert!(s.push_packet(4,2000,0,&u));let clear=[22,0,11,0,4,0,3,16,0,2,0,0,0,0,128,0,0];assert!(s.push_packet(4,3000,0,&clear));
  let layers=capture(&s,4,3,&[1099,1100,2099,2100,3100]).unwrap();assert_eq!(layers[0].as_ref().unwrap().pixels.len(),0);assert!(!layers[1].as_ref().unwrap().pixels.is_empty());assert!(Arc::ptr_eq(layers[1].as_ref().unwrap(),layers[2].as_ref().unwrap()));assert_eq!(layers[4].as_ref().unwrap().pixels.len(),0);
  verify(&s,4,3,&[1099,1100,2099,2100,3099,3100]);
 }
 #[test] fn real_vobsub_forced_delay_and_seek_timing(){
  let idx=b"size: 2x2\npalette: 000000, ff0000, 00ff00, 0000ff, 444444, 555555, 666666, 777777, 888888, 999999, aaaaaa, bbbbbb, cccccc, dddddd, eeeeee, ffffff\n";
  let mut s=Subtitles::default();s.set_embedded_tracks(vec![track("dvd_subtitle")]);s.set_extradata(4,idx);assert!(s.select(Some(0)));s.set_forced_only(true);s.set_delay_ms(100);
  let p=[0,36,0,6,0x90,0xa0,0,0,0,30,0,3,0x32,0x10,4,0xff,0xff,5,0,0,1,0,0,1,6,0,4,0,5,255,0,90,0,30,2,255];assert!(s.push_packet(4,1000,2000,&p));
  verify(&s,2,2,&[1099,1100,1500,2124]);let layers=capture(&s,2,2,&[1099,1100,2124]).unwrap();assert!(layers[0].as_ref().unwrap().pixels.is_empty());assert!(!layers[1].as_ref().unwrap().pixels.is_empty());assert!(layers[2].as_ref().unwrap().pixels.is_empty());
 }
}
#[cfg(test)] mod text_tests {
 use super::*;
 #[test] fn real_text_unicode_snapshot_uses_real_subtitle_timing(){
  let mut s=Subtitles::default();s.set_embedded_tracks(vec![crate::subtitles::SubtitleTrack{stream_index:1,codec:"srt".into(),language:None,title:None}]);assert!(s.select(Some(0)));s.push_text(1,100,300,"Hello العربية 世界");
  let snapshots=capture(&s,320,180,&[99,100,299,300]).unwrap();assert!(snapshots[0].as_ref().unwrap().pixels.is_empty());assert!(!snapshots[1].as_ref().unwrap().pixels.is_empty());assert!(snapshots[3].as_ref().unwrap().pixels.is_empty());
  let mut expected=[30,60,90,255].repeat(320*180);let mut actual=expected.clone();s.overlay(100,320,180,&mut expected).unwrap();snapshots[1].as_ref().unwrap().apply(320,180,&mut actual).unwrap();
  for (a,b) in actual.iter().zip(expected.iter()){assert!((i16::from(*a)-i16::from(*b)).abs()<=1)}
 }
}
#[cfg(test)] mod dvb_snapshot_tests {
 use super::*;
 #[test] fn selected_dvb_snapshot_matches_real_overlay_and_expires(){let mut s=Subtitles::default();s.set_embedded_tracks(vec![crate::subtitles::SubtitleTrack{stream_index:4,codec:"dvb_subtitle".into(),language:None,title:None}]);s.select(Some(0));let bytes=[32,0,15,20,0,1,0,5,0,0,3,0,2,15,16,0,1,0,8,5,4,1,0,0,1,0,1,15,17,0,1,0,16,1,0,0,2,0,1,12,0,0,0,0,2,0,0,0,0,15,18,0,1,0,8,0,0,1,33,81,240,90,0,15,19,0,1,0,12,0,2,0,0,5,0,0,18,1,1,0,0,15,128,0,1,0,0,255];assert!(s.push_packet(4,100,300,&bytes));let layers=capture(&s,4,3,&[99,100,399,400]).unwrap();assert!(layers[0].as_ref().unwrap().pixels.is_empty());assert!(!layers[1].as_ref().unwrap().pixels.is_empty());assert!(layers[3].as_ref().unwrap().pixels.is_empty());let mut direct=[30,60,90,255].repeat(12);let mut actual=direct.clone();s.overlay(100,4,3,&mut direct).unwrap();layers[1].as_ref().unwrap().apply(4,3,&mut actual).unwrap();assert_eq!(actual,direct);}
}
