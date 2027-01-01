//! Windowless GDI glyph rasterization; Blood performs source-over composition.
use std::{ffi::c_void, ptr};
type Handle = *mut c_void;
#[repr(C)] struct Header { size:u32,width:i32,height:i32,planes:u16,bits:u16,compression:u32,image:u32,x:i32,y:i32,used:u32,important:u32 }
#[repr(C)] struct Info { header:Header, colors:[u32;1] }
#[repr(C)] struct Rect { left:i32,top:i32,right:i32,bottom:i32 }
#[link(name="gdi32")]
unsafe extern "system" {
 fn CreateCompatibleDC(dc:Handle)->Handle; fn DeleteDC(dc:Handle)->i32;
 fn CreateDIBSection(dc:Handle,info:*const Info,usage:u32,bits:*mut *mut c_void,section:Handle,offset:u32)->Handle;
 fn SelectObject(dc:Handle,obj:Handle)->Handle; fn DeleteObject(obj:Handle)->i32;
 fn CreateFontW(height:i32,width:i32,esc:i32,orient:i32,weight:i32,italic:u32,underline:u32,strike:u32,charset:u32,out:u32,clip:u32,quality:u32,pitch:u32,face:*const u16)->Handle;
 fn SetTextColor(dc:Handle,color:u32)->u32; fn SetBkMode(dc:Handle,mode:i32)->i32; fn GdiFlush()->i32;
}
#[link(name="user32")]
unsafe extern "system" { fn DrawTextW(dc:Handle,text:*const u16,count:i32,rect:*mut Rect,flags:u32)->i32; }
unsafe extern "C" { fn redux_compositor_effects_active(effects:*const i32,len:usize)->u32; fn redux_compositor_effects(outline:f64,shadow:f64,outline_color:i32,outline_opacity:i32,shadow_color:i32,shadow_opacity:i32,out:*mut i32,len:usize)->u32; fn redux_compositor_mask_bounds(mask:*const u8,len:usize,width:u32,height:u32,out:*mut u32,out_len:usize)->u32; fn redux_compositor_mask_crop(src:*const u8,len:usize,width:u32,height:u32,x:u32,y:u32,cw:u32,ch:u32,dst:*mut u8,dst_len:usize)->u32; fn redux_compositor_font(weight:i32,charset:i32,italic:i32,underline:i32,strikeout:i32,out:*mut i32,len:usize)->u32; fn redux_compositor_layout(width:u32,height:u32,text_height:u32,out:*mut u32,len:usize)->u32; fn redux_compositor_blend(dst:*mut u8,dl:usize,mask:*const u8,ml:usize,color:u32,opacity:u32)->u32; }
struct Surface { dc:Handle, bitmap:Handle, old_bitmap:Handle, font:Handle, old_font:Handle }
impl Drop for Surface { fn drop(&mut self) { unsafe { if !self.old_font.is_null(){SelectObject(self.dc,self.old_font);} if !self.old_bitmap.is_null(){SelectObject(self.dc,self.old_bitmap);} if !self.font.is_null(){DeleteObject(self.font);} if !self.bitmap.is_null(){DeleteObject(self.bitmap);} if !self.dc.is_null(){DeleteDC(self.dc);} } } }
#[derive(Clone,Copy,Debug)]
pub(crate) struct FontOptions {pub weight:i32,pub charset:i32,pub italic:i32,pub underline:i32,pub strikeout:i32}
impl Default for FontOptions {fn default()->Self {Self{weight:700,charset:1,italic:0,underline:0,strikeout:0}}}
#[derive(Clone,Copy,Debug)]
pub(crate) struct EffectOptions {pub outline:f64,pub shadow:f64,pub outline_color:i32,pub outline_opacity:i32,pub shadow_color:i32,pub shadow_opacity:i32}
impl Default for EffectOptions {fn default()->Self {Self{outline:2.0,shadow:3.0,outline_color:0,outline_opacity:255,shadow_color:0,shadow_opacity:127}}}
pub(crate) fn has_visible_effects(effect:EffectOptions)->bool {
 let mut effects=[0i32;6];
 unsafe{redux_compositor_effects(effect.outline,effect.shadow,effect.outline_color,effect.outline_opacity,effect.shadow_color,effect.shadow_opacity,effects.as_mut_ptr(),effects.len())==1 && redux_compositor_effects_active(effects.as_ptr(),effects.len())==1}
}
/// Composite text into premultiplied BGRA. No window or UI state is accessed.
pub fn overlay(width:u32,height:u32,bgra:&mut [u8],text:&str,style:&crate::subtitles::SubtitleRenderStyle)->Result<(),String> {
 overlay_with_font(width,height,bgra,text,style,FontOptions::default())
}
pub(crate) fn overlay_with_font(width:u32,height:u32,bgra:&mut [u8],text:&str,style:&crate::subtitles::SubtitleRenderStyle,font:FontOptions)->Result<(),String> {
 overlay_with_effects(width,height,bgra,text,style,font,EffectOptions::default())
}
pub(crate) fn overlay_with_effects(width:u32,height:u32,bgra:&mut [u8],text:&str,style:&crate::subtitles::SubtitleRenderStyle,font:FontOptions,effect:EffectOptions)->Result<(),String> {
 let pixels=(width as usize).checked_mul(height as usize).filter(|&n|n>0 && n<=32*1024*1024).ok_or("Invalid subtitle dimensions")?;
 if width>i32::MAX as u32 || height>i32::MAX as u32 || bgra.len()!=pixels*4 {return Err("Invalid subtitle buffer".into())}
 if text.is_empty() {return Ok(())}
 if !style.size.is_finite() {return Err("Invalid subtitle font size".into())}
 let chars:Vec<u16>=text.encode_utf16().collect(); if chars.len()>i32::MAX as usize {return Err("Subtitle text too long".into())}
 let face:Vec<u16>=style.face.encode_utf16().take(31).chain([0]).collect();
 let mut options=[0i32;5];let mut effects=[0i32;6];
 if unsafe{redux_compositor_effects(effect.outline,effect.shadow,effect.outline_color,effect.outline_opacity,effect.shadow_color,effect.shadow_opacity,effects.as_mut_ptr(),effects.len())}!=1{return Err("Invalid subtitle effects".into())}
 if style.opacity==0 && unsafe{redux_compositor_effects_active(effects.as_ptr(),effects.len())}==0 {return Ok(())}
 if unsafe{redux_compositor_font(font.weight,font.charset,font.italic,font.underline,font.strikeout,options.as_mut_ptr(),options.len())}!=1{return Err("Invalid subtitle font settings".into())}
 unsafe {
  let mut s=Surface{dc:CreateCompatibleDC(ptr::null_mut()),bitmap:ptr::null_mut(),old_bitmap:ptr::null_mut(),font:ptr::null_mut(),old_font:ptr::null_mut()};
  if s.dc.is_null(){return Err("Could not create subtitle drawing context".into())}
  let info=Info{header:Header{size:40,width:width as i32,height:-(height as i32),planes:1,bits:32,compression:0,image:0,x:0,y:0,used:0,important:0},colors:[0]};
  let mut bits=ptr::null_mut();s.bitmap=CreateDIBSection(s.dc,&info,0,&mut bits,ptr::null_mut(),0);
  if s.bitmap.is_null() || bits.is_null(){return Err("Could not create subtitle mask".into())}
  s.old_bitmap=SelectObject(s.dc,s.bitmap); if s.old_bitmap.is_null() || s.old_bitmap as isize == -1 {s.old_bitmap=ptr::null_mut();return Err("Could not select subtitle mask".into())}
  ptr::write_bytes(bits,0,pixels*4);
  s.font=CreateFontW(-(style.size.round().clamp(1.0,512.0) as i32),0,0,0,options[0],options[2] as u32,options[3] as u32,options[4] as u32,options[1] as u32,0,0,4,0,face.as_ptr());
  if s.font.is_null(){return Err("Could not create subtitle font".into())}
  s.old_font=SelectObject(s.dc,s.font);if s.old_font.is_null() || s.old_font as isize == -1 {s.old_font=ptr::null_mut();return Err("Could not select subtitle font".into())}
  SetTextColor(s.dc,0xffffff);SetBkMode(s.dc,1);
  let mut bounds=[0u32;4];
  if redux_compositor_layout(width,height,0,bounds.as_mut_ptr(),bounds.len())!=1{return Err("Invalid subtitle layout".into())}
  let mut rect=Rect{left:bounds[0] as i32,top:0,right:bounds[2] as i32,bottom:bounds[3] as i32};
  let flags=0x1|0x10|0x800|0x400; // center, wrap, no mnemonic, measure
  if DrawTextW(s.dc,chars.as_ptr(),chars.len() as i32,&mut rect,flags)==0 {return Err("Could not measure subtitle text".into())}
  let text_height=(rect.bottom-rect.top).max(0) as u32;
  if redux_compositor_layout(width,height,text_height,bounds.as_mut_ptr(),bounds.len())!=1{return Err("Invalid subtitle layout".into())}
  rect.left=bounds[0] as i32;rect.top=bounds[1] as i32;rect.right=bounds[2] as i32;rect.bottom=bounds[3] as i32;
  if DrawTextW(s.dc,chars.as_ptr(),chars.len() as i32,&mut rect,flags & !0x400)==0 {return Err("Could not draw subtitle text".into())}
  if GdiFlush()==0 {return Err("Could not flush subtitle mask".into())}
  let raw=std::slice::from_raw_parts(bits.cast::<u8>(),pixels*4);
  let mask:Vec<u8>=raw.chunks_exact(4).map(|p|p[0]).collect();
  if (effects[0]>0 && effects[3]>0) || (effects[1]>0 && effects[5]>0) {
   let mut bounds=[0u32;4];
   match redux_compositor_mask_bounds(mask.as_ptr(),mask.len(),width,height,bounds.as_mut_ptr(),bounds.len()) {
    0=>{},
    1=>{
     let (x,y,w,h)=(bounds[0],bounds[1],bounds[2],bounds[3]);
     let len=(w as usize).checked_mul(h as usize).ok_or("Subtitle mask is too large")?;
     let mut crop=vec![0u8;len];
     if redux_compositor_mask_crop(mask.as_ptr(),mask.len(),width,height,x,y,w,h,crop.as_mut_ptr(),crop.len())!=1{return Err("Could not crop subtitle mask".into())}
     let span=crate::ass_span::Span{outline_color:effects[2].into(),outline_opacity:effects[3].into(),shadow_color:effects[4].into(),shadow_opacity:effects[5].into(),border_x_milli:i64::from(effects[0])*1000,border_y_milli:i64::from(effects[0])*1000,shadow_x_milli:i64::from(effects[1])*1000,shadow_y_milli:i64::from(effects[1])*1000,..Default::default()};
     let metrics=crate::ass_span::effect_metrics(&span,height,height,100000).ok_or("Invalid subtitle effect metrics")?;
     let (effect,size)=crate::ass_span::effect_mask(&crop,(w,h),&metrics).ok_or("Subtitle effects exceed rendering limits")?;
     let origin=(i64::from(x)-metrics[5],i64::from(y)-metrics[6]);
     if effects[1]>0 && effects[5]>0 && !crate::ass_span::effect_layer(bgra,(width,height),&effect,size,(origin.0+metrics[3],origin.1+metrics[4]),&span,0){return Err("Could not composite subtitle shadow".into())}
     if effects[0]>0 && effects[3]>0 && !crate::ass_span::effect_layer(bgra,(width,height),&effect,size,origin,&span,1){return Err("Could not composite subtitle outline".into())}
    },
    _=>return Err("Invalid subtitle mask bounds".into()),
   }
  }
  if redux_compositor_blend(bgra.as_mut_ptr(),bgra.len(),mask.as_ptr(),mask.len(),style.color,style.opacity as u32)!=1 {return Err("Could not composite subtitle mask".into())}
 }
 Ok(())
}
#[unsafe(no_mangle)] pub unsafe extern "C" fn mpc_subtitle_sample(out:*mut u8,bytes:usize)->i32 {
 if out.is_null() || bytes!=800*450*4{return 0}
 let style=crate::with_player(|p|p.subtitles.render_style());
 let target=unsafe{std::slice::from_raw_parts_mut(out,bytes)};
 for (y,row) in target.chunks_exact_mut(800*4).enumerate(){let shade=(8+(450-y)*32/450) as u8;for px in row.chunks_exact_mut(4){px.copy_from_slice(&[shade,shade,shade,255]);}}
 i32::from(overlay(800,450,target,"Can you see the stars?",&style).is_ok())
}
#[cfg(test)] mod tests {
 use super::*;
 fn style()->crate::subtitles::SubtitleRenderStyle {crate::subtitles::SubtitleRenderStyle{face:"Arial".into(),size:32.0,color:0xff0000,opacity:128}}

fn legacy_overlay(width:u32,height:u32,bgra:&mut [u8],text:&str,style:&crate::subtitles::SubtitleRenderStyle)->Result<(),String> {
 let pixels=(width as usize).checked_mul(height as usize).filter(|&n|n>0 && n<=32*1024*1024).ok_or("Invalid subtitle dimensions")?;
 if width>i32::MAX as u32 || height>i32::MAX as u32 || bgra.len()!=pixels*4 {return Err("Invalid subtitle buffer".into())}
 if text.is_empty() || style.opacity==0 {return Ok(())}
 if !style.size.is_finite() {return Err("Invalid subtitle font size".into())}
 let chars:Vec<u16>=text.encode_utf16().collect(); if chars.len()>i32::MAX as usize {return Err("Subtitle text too long".into())}
 let face:Vec<u16>=style.face.encode_utf16().take(31).chain([0]).collect();
 unsafe {
  let mut s=Surface{dc:CreateCompatibleDC(ptr::null_mut()),bitmap:ptr::null_mut(),old_bitmap:ptr::null_mut(),font:ptr::null_mut(),old_font:ptr::null_mut()};
  if s.dc.is_null(){return Err("Could not create subtitle drawing context".into())}
  let info=Info{header:Header{size:40,width:width as i32,height:-(height as i32),planes:1,bits:32,compression:0,image:0,x:0,y:0,used:0,important:0},colors:[0]};
  let mut bits=ptr::null_mut();s.bitmap=CreateDIBSection(s.dc,&info,0,&mut bits,ptr::null_mut(),0);
  if s.bitmap.is_null() || bits.is_null(){return Err("Could not create subtitle mask".into())}
  s.old_bitmap=SelectObject(s.dc,s.bitmap); if s.old_bitmap.is_null() || s.old_bitmap as isize == -1 {s.old_bitmap=ptr::null_mut();return Err("Could not select subtitle mask".into())}
  ptr::write_bytes(bits,0,pixels*4);
  s.font=CreateFontW(-(style.size.round().clamp(1.0,512.0) as i32),0,0,0,400,0,0,0,1,0,0,4,0,face.as_ptr());
  if s.font.is_null(){return Err("Could not create subtitle font".into())}
  s.old_font=SelectObject(s.dc,s.font);if s.old_font.is_null() || s.old_font as isize == -1 {s.old_font=ptr::null_mut();return Err("Could not select subtitle font".into())}
  SetTextColor(s.dc,0xffffff);SetBkMode(s.dc,1);
  let mut bounds=[0u32;4];
  if redux_compositor_layout(width,height,0,bounds.as_mut_ptr(),bounds.len())!=1{return Err("Invalid subtitle layout".into())}
  let mut rect=Rect{left:bounds[0] as i32,top:0,right:bounds[2] as i32,bottom:bounds[3] as i32};
  let flags=0x1|0x10|0x800|0x400; // center, wrap, no mnemonic, measure
  if DrawTextW(s.dc,chars.as_ptr(),chars.len() as i32,&mut rect,flags)==0 {return Err("Could not measure subtitle text".into())}
  let text_height=(rect.bottom-rect.top).max(0) as u32;
  if redux_compositor_layout(width,height,text_height,bounds.as_mut_ptr(),bounds.len())!=1{return Err("Invalid subtitle layout".into())}
  rect.left=bounds[0] as i32;rect.top=bounds[1] as i32;rect.right=bounds[2] as i32;rect.bottom=bounds[3] as i32;
  if DrawTextW(s.dc,chars.as_ptr(),chars.len() as i32,&mut rect,flags & !0x400)==0 {return Err("Could not draw subtitle text".into())}
  if GdiFlush()==0 {return Err("Could not flush subtitle mask".into())}
  let raw=std::slice::from_raw_parts(bits.cast::<u8>(),pixels*4);
  let mask:Vec<u8>=raw.chunks_exact(4).map(|p|p[0]).collect();
  if redux_compositor_blend(bgra.as_mut_ptr(),bgra.len(),mask.as_ptr(),mask.len(),style.color,style.opacity as u32)!=1 {return Err("Could not composite subtitle mask".into())}
 }
 Ok(())
}
 #[test] fn default_font_preserves_pixels_and_custom_attributes_change_mask() {
  let _blood=crate::BloodThread::enter().unwrap();
  let mut old=vec![0;400*120*4];let mut default=old.clone();let mut styled=old.clone();
  legacy_overlay(400,120,&mut old,"Subtitle text",&style()).unwrap();
  overlay_with_font(400,120,&mut default,"Subtitle text",&style(),FontOptions::default()).unwrap();
  assert_eq!(old,default);
  let options=FontOptions{weight:900,charset:1,italic:1,underline:1,strikeout:0,..FontOptions::default()};
  overlay_with_font(400,120,&mut styled,"Subtitle text",&style(),options).unwrap();
  assert_ne!(styled,default);assert!(styled.chunks_exact(4).any(|p|p[3]>0));
  for options in [FontOptions{weight:900,..FontOptions::default()},FontOptions{italic:1,..FontOptions::default()},FontOptions{underline:1,..FontOptions::default()},FontOptions{strikeout:1,..FontOptions::default()}] {
   let mut single=vec![0;400*120*4];overlay_with_font(400,120,&mut single,"Subtitle text",&style(),options).unwrap();
   assert!(single!=default,"font attribute had no visible effect: {options:?}");
  }
 }
 #[test] fn custom_outline_shadow_and_default_pixel_parity() {
  let _blood=crate::BloodThread::enter().unwrap();let mut baseline=vec![0;400*120*4];let mut default=baseline.clone();
  legacy_overlay(400,120,&mut baseline,"Subtitle",&style()).unwrap();
  overlay_with_font(400,120,&mut default,"Subtitle",&style(),FontOptions::default()).unwrap();assert_eq!(baseline,default);
  let mut outlined=vec![0;400*120*4];let opt=EffectOptions{outline:4.0,shadow:0.0,outline_color:0x0000ff,outline_opacity:255,..EffectOptions::default()};
  overlay_with_effects(400,120,&mut outlined,"Subtitle",&style(),FontOptions::default(),opt).unwrap();assert!(outlined.chunks_exact(4).any(|p|p[0]>0));
  let mut invisible_fill=style();invisible_fill.opacity=0;let mut outline_only=vec![0;400*120*4];
  overlay_with_effects(400,120,&mut outline_only,"Subtitle",&invisible_fill,FontOptions::default(),opt).unwrap();assert!(outline_only.chunks_exact(4).any(|p|p[0]>0 && p[3]>0));
  let mut shadowed=vec![0;400*120*4];let opt=EffectOptions{outline:0.0,shadow:4.0,shadow_color:0x00ff00,shadow_opacity:255,..EffectOptions::default()};
  overlay_with_effects(400,120,&mut shadowed,"Subtitle",&style(),FontOptions::default(),opt).unwrap();assert!(shadowed.chunks_exact(4).any(|p|p[1]>0));
 }
 #[test] fn unicode_and_color_alpha() { let mut p=vec![0;400*120*4];overlay(400,120,&mut p,"Hello العربية 世界",&style()).unwrap();assert!(p.chunks_exact(4).any(|x|x[2]>0 && x[2]==x[3] && x[0]==0));let mut invisible=vec![0;400*120*4];let mut s=style();s.opacity=0;overlay(400,120,&mut invisible,"Hello",&s).unwrap();assert!(invisible.iter().all(|x|*x==0)); }
 #[test] fn style_size_and_color_change_pixels() { let mut small=vec![0;400*120*4];let mut large=small.clone();let mut s=style();s.size=16.0;overlay(400,120,&mut small,"Sample text",&s).unwrap();s.size=42.0;s.color=0x0000ff;overlay(400,120,&mut large,"Sample text",&s).unwrap();assert!(large.chunks_exact(4).filter(|p|p[3]>0).count()>small.chunks_exact(4).filter(|p|p[3]>0).count());assert!(large.chunks_exact(4).any(|p|p[0]>0 && p[2]==0));assert!(overlay(2,2,&mut [0;3],"text",&s).is_err()); }
}
