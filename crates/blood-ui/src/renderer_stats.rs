//! Windowless rasterization for the software renderer diagnostics.
use crate::{decode::TrackKind, engine::Player};
use std::{ffi::c_void, ptr};
type Handle = *mut c_void;
#[repr(C)] struct Header {size:u32,width:i32,height:i32,planes:u16,bits:u16,compression:u32,image:u32,x:i32,y:i32,used:u32,important:u32}
#[repr(C)] struct Info {header:Header,colors:[u32;1]}
#[repr(C)] struct Rect {left:i32,top:i32,right:i32,bottom:i32}
#[link(name="gdi32")]
unsafe extern "system" {
 fn CreateCompatibleDC(dc:Handle)->Handle; fn DeleteDC(dc:Handle)->i32;
 fn CreateDIBSection(dc:Handle,info:*const Info,usage:u32,bits:*mut *mut c_void,section:Handle,offset:u32)->Handle;
 fn SelectObject(dc:Handle,obj:Handle)->Handle; fn DeleteObject(obj:Handle)->i32;
 fn CreateFontW(height:i32,width:i32,esc:i32,orient:i32,weight:i32,italic:u32,underline:u32,strike:u32,charset:u32,out:u32,clip:u32,quality:u32,pitch:u32,face:*const u16)->Handle;
 fn SetTextColor(dc:Handle,color:u32)->u32; fn SetBkMode(dc:Handle,mode:i32)->i32; fn GdiFlush()->i32;
}
#[link(name="user32")]
unsafe extern "system" {fn DrawTextW(dc:Handle,text:*const u16,count:i32,rect:*mut Rect,flags:u32)->i32;}
unsafe extern "C" {fn redux_renderer_stats_selected_offset(pts:i64,position:i64,out:*mut i64,len:usize)->u32; fn redux_renderer_stats_rate(generation:i64,serial:i64,frames:u64,now:u64,running:u32,state:*mut u64,len:usize)->u32; fn redux_renderer_stats_blend(dst:*mut u8,dl:usize,w:u32,h:u32,mask:*const u8,ml:usize,mw:u32,mh:u32)->u32;}
struct Surface {dc:Handle,bitmap:Handle,old_bitmap:Handle,font:Handle,old_font:Handle}
impl Drop for Surface {fn drop(&mut self){unsafe {if !self.old_font.is_null(){SelectObject(self.dc,self.old_font);}if !self.old_bitmap.is_null(){SelectObject(self.dc,self.old_bitmap);}if !self.font.is_null(){DeleteObject(self.font);}if !self.bitmap.is_null(){DeleteObject(self.bitmap);}if !self.dc.is_null(){DeleteDC(self.dc);}}}}

struct RateSample {start:std::time::Instant,state:[u64;9]}
thread_local! {static RATE:std::cell::RefCell<RateSample>=std::cell::RefCell::new(RateSample{start:std::time::Instant::now(),state:[0;9]});}
fn selected_rate(p:&Player)->Option<u64> {
 RATE.with_borrow_mut(|sample| {
  let now=u64::try_from(sample.start.elapsed().as_millis()).ok()?;
  let t=p.transport.state();
  match unsafe{redux_renderer_stats_rate(t.generation,t.serial,p.rendered,now,(t.play==2).into(),sample.state.as_mut_ptr(),sample.state.len())} {2=>Some(sample.state[5]),_=>None}
 })
}
fn text(p:&Player,rate:Option<u64>)->String {
 let s=p.transport.state();
 let codec=p.metadata.as_ref().and_then(|m|m.tracks.iter().find(|t|t.kind==TrackKind::Video && i64::from(t.stream_index)==s.video)).map(|t|t.codec.as_str()).unwrap_or("unknown");
 let codec:String=codec.chars().filter(|c|!c.is_control()).take(40).collect();
 let (w,h)=p.metadata.as_ref().map_or((0,0),|m|(m.width,m.height));
 let fps=p.metadata.as_ref().map_or(0.0,|m|m.fps);
 let nominal=if fps.is_finite() && fps>0.0 {format!("{fps:.3} FPS / {:.2} MS NOMINAL",1000.0/fps)} else {"FPS / NOMINAL DURATION UNKNOWN".into()};
 let timing=rate.map_or(nominal.clone(),|m|format!("{nominal}  SELECTED {:.2} FPS",m as f64/1000.0));
 let frame=p.presented.as_ref().map_or("N/A".to_owned(),|f|format!("{} MS",f.timestamp));
 let offset=p.presented.as_ref().and_then(|f|{let mut value=[0i64;1];(unsafe{redux_renderer_stats_selected_offset(f.timestamp,s.position,value.as_mut_ptr(),value.len())}==1).then_some(value[0])});
 let offset=offset.map_or("N/A".to_owned(),|v|format!("{v:+} MS"));
 let muted=if s.muted!=0 {" MUTED"} else {""};
 let decoder=if p.hardware {"D3D11VA"} else if p.presented.is_some() {"SOFTWARE"} else {"UNKNOWN"};
 format!("VIDEO FRAME BGRA  DECODER {decoder}\nSOURCE {w}X{h}  {codec}\n{timing}\nSELECTED PTS {frame}  CLOCK {} MS  OFFSET {offset}\nSELECTED {}  DROPPED {}  AUDIO {}\nVOLUME {}%{muted}",s.position,p.rendered,p.dropped,p.audio_frames,s.volume)
}

pub(super) fn overlay(p:&Player,width:u32,height:u32,bgra:&mut [u8])->Result<(),String> {
 let count=(width as usize).checked_mul(height as usize).filter(|&n|n>0 && n<=32*1024*1024).ok_or("Invalid renderer statistics dimensions")?;
 if bgra.len()!=count.checked_mul(4).ok_or("Invalid renderer statistics buffer")? {return Err("Invalid renderer statistics buffer".into())}
 if !p.stats {return Ok(())}
 let mw=width.min(720); let mh=height.min(156);
 let pixels=(mw as usize)*(mh as usize); let chars:Vec<u16>=text(p,selected_rate(p)).encode_utf16().collect();
 unsafe {
  let mut s=Surface{dc:CreateCompatibleDC(ptr::null_mut()),bitmap:ptr::null_mut(),old_bitmap:ptr::null_mut(),font:ptr::null_mut(),old_font:ptr::null_mut()};
  if s.dc.is_null(){return Err("Could not create renderer statistics drawing context".into())}
  let info=Info{header:Header{size:40,width:mw as i32,height:-(mh as i32),planes:1,bits:32,compression:0,image:0,x:0,y:0,used:0,important:0},colors:[0]};
  let mut bits=ptr::null_mut();s.bitmap=CreateDIBSection(s.dc,&info,0,&mut bits,ptr::null_mut(),0);
  if s.bitmap.is_null() || bits.is_null(){return Err("Could not create renderer statistics mask".into())}
  s.old_bitmap=SelectObject(s.dc,s.bitmap);if s.old_bitmap.is_null() || s.old_bitmap as isize == -1 {s.old_bitmap=ptr::null_mut();return Err("Could not select renderer statistics mask".into())}
  ptr::write_bytes(bits,0,pixels*4);
  let face:Vec<u16>="Consolas".encode_utf16().chain([0]).collect();
  let font_size=(mh/9).clamp(8,20) as i32;
  s.font=CreateFontW(-font_size,0,0,0,400,0,0,0,1,0,0,4,0,face.as_ptr());
  if s.font.is_null(){return Err("Could not create renderer statistics font".into())}
  s.old_font=SelectObject(s.dc,s.font);if s.old_font.is_null() || s.old_font as isize == -1 {s.old_font=ptr::null_mut();return Err("Could not select renderer statistics font".into())}
  SetTextColor(s.dc,0xffffff);SetBkMode(s.dc,1);
  let mut bounds=Rect{left:4.min(mw as i32),top:3.min(mh as i32),right:mw as i32,bottom:mh as i32};
  // Tiny images cannot contain a glyph; the background still identifies the enabled panel.
  if mw>8 && mh>8 && DrawTextW(s.dc,chars.as_ptr(),chars.len() as i32,&mut bounds,0x800)==0 {return Err("Could not draw renderer statistics".into())}
  if GdiFlush()==0 {return Err("Could not flush renderer statistics".into())}
  let raw=std::slice::from_raw_parts(bits.cast::<u8>(),pixels*4);
  if redux_renderer_stats_blend(bgra.as_mut_ptr(),bgra.len(),width,height,raw.as_ptr(),raw.len(),mw,mh)!=1 {return Err("Could not blend renderer statistics".into())}
 }
 Ok(())
}

#[cfg(test)] mod tests {
 use super::*;
 #[test] fn decoder_status_does_not_mislabel_hardware_as_software() {
  let _blood=crate::BloodThread::enter().unwrap();let mut p=Player::default();
  assert!(text(&p,None).contains("DECODER UNKNOWN"));p.hardware=true;
  assert!(text(&p,Some(25125)).contains("DECODER D3D11VA"));assert!(text(&p,Some(25125)).contains("SELECTED 25.12 FPS"));assert!(!text(&p,None).contains("SOFTWARE RENDERER"));
 }
 #[test] fn disabled_and_bad_buffers() {
  let p=Player::default();let mut bgra=vec![123;4*8*8];let original=bgra.clone();
  overlay(&p,8,8,&mut bgra).unwrap();assert_eq!(bgra,original);
  assert!(overlay(&p,8,8,&mut bgra[..3]).is_err());
 }
 #[test] fn real_gdi_mask_changes_only_panel() {
  let mut p=Player::default();p.stats=true;
  let mut bgra=vec![160;800*240*4];let old=bgra.clone();overlay(&p,800,240,&mut bgra).unwrap();
  assert!(bgra[..800*156*4].chunks_exact(4).any(|v|v[0]>200));
  assert_eq!(&bgra[800*156*4..],&old[800*156*4..]);
 }
}
