//! Off-screen glyph rasterization. Blood handles ASS timing, layout and pixels.
use std::{ffi::c_void, ptr};
use super::SubtitleStyle;
type Handle = *mut c_void;
#[repr(C)] struct Header { size:u32,width:i32,height:i32,planes:u16,bits:u16,compression:u32,image:u32,x:i32,y:i32,used:u32,important:u32 }
#[repr(C)] struct Info { header:Header, colors:[u32;1] }
#[repr(C)] struct Rect { left:i32,top:i32,right:i32,bottom:i32 }
#[derive(Clone, Copy)]
#[repr(C)] struct Options {
    alignment:i64, pos_x:i64, pos_y:i64, has_pos:i64, size_milli:i64,
    color:i64, opacity:i64, weight:i64, italic:i64, underline:i64,
    margin_l:i64, margin_r:i64, margin_v:i64, face_len:i64,
}
#[repr(C)] struct Timed { scale_x:i64,scale_y:i64,clip_mode:i64,clip_x1:i64,clip_y1:i64,clip_x2:i64,clip_y2:i64 }
#[link(name="gdi32")]
unsafe extern "system" {
 fn CreateCompatibleDC(dc:Handle)->Handle; fn DeleteDC(dc:Handle)->i32;
 fn CreateDIBSection(dc:Handle,info:*const Info,usage:u32,bits:*mut *mut c_void,section:Handle,offset:u32)->Handle;
 fn SelectObject(dc:Handle,obj:Handle)->Handle; fn DeleteObject(obj:Handle)->i32;
 fn CreateFontW(height:i32,width:i32,esc:i32,orient:i32,weight:i32,italic:u32,underline:u32,strike:u32,charset:u32,out:u32,clip:u32,quality:u32,pitch:u32,face:*const u16)->Handle;
 fn SetTextColor(dc:Handle,color:u32)->u32; fn SetBkMode(dc:Handle,mode:i32)->i32; fn GdiFlush()->i32;
 fn GetTextExtentPoint32W(dc:Handle,text:*const u16,count:i32,size:*mut Size)->i32;
 fn GetTextMetricsW(dc:Handle,metrics:*mut TextMetric)->i32;
}
#[link(name="user32")]
unsafe extern "system" { fn DrawTextW(dc:Handle,text:*const u16,count:i32,rect:*mut Rect,flags:u32)->i32; }
unsafe extern "C" {
 fn redux_subtitles_ass_options_timed(text:*const u8,len:usize,options:*mut Options,timed:*mut Timed,elapsed:i64,duration:i64,face:*mut u8,face_len:usize)->i32;
 fn redux_subtitles_ass_layout_timed(options:*const Options,timed:*const Timed,width:i64,height:i64,script_w:i64,script_h:i64,text_w:i64,text_h:i64,out:*mut i64,out_len:usize)->i32;
 fn redux_subtitles_ass_blend(dst:*mut u8,dst_len:usize,width:i64,height:i64,mask:*const u8,mask_len:usize,mask_w:i64,mask_h:i64,rect:*const i64,rect_len:usize,options:*const Options,timed:*const Timed,script_w:i64,script_h:i64)->i32;
 fn redux_ass_span_fade(data:*const u8,len:usize,elapsed:i64,duration:i64)->i64;
 fn redux_ass_span_composite(dst:*mut u8,dst_len:usize,width:i64,height:i64,src:*const u8,src_len:usize,sw:i64,sh:i64,rect:*const i64,rect_len:usize,timed:*const Timed,script_w:i64,script_h:i64,fade:i64)->i32;
}
#[repr(C)] struct Size { cx:i32,cy:i32 }
#[repr(C)] #[derive(Default)] struct TextMetric { height:i32,ascent:i32,descent:i32,internal_leading:i32,external_leading:i32,average_width:i32,max_width:i32,weight:i32,overhang:i32,digitized_x:i32,digitized_y:i32,first_char:u16,last_char:u16,default_char:u16,break_char:u16,italic:u8,underlined:u8,struck_out:u8,pitch_and_family:u8,charset:u8 }
struct Surface { dc:Handle, bitmap:Handle, old_bitmap:Handle, font:Handle, old_font:Handle }
impl Drop for Surface { fn drop(&mut self) { unsafe { if !self.old_font.is_null(){SelectObject(self.dc,self.old_font);} if !self.old_bitmap.is_null(){SelectObject(self.dc,self.old_bitmap);} if !self.font.is_null(){DeleteObject(self.font);} if !self.bitmap.is_null(){DeleteObject(self.bitmap);} if !self.dc.is_null(){DeleteDC(self.dc);} } } }
fn wide_face(name:&str)->Vec<u16> {
 let mut result=Vec::with_capacity(32);
 for ch in name.chars() {if result.len()+ch.len_utf16()>31 {break} let mut units=[0u16;2];result.extend_from_slice(ch.encode_utf16(&mut units));}
 result.push(0);result
}

fn configure(raw:&str,style:&SubtitleStyle,elapsed:i64,duration:i64)->Result<(Options,Timed,Vec<u16>),String> {
 let v=style.values;
 if raw.len()>1024*1024 || !v.size.is_finite() || !v.scale_x.is_finite() || !v.scale_y.is_finite() || !(0.0..=10000.0).contains(&v.scale_x) || !(0.0..=10000.0).contains(&v.scale_y) {return Err("Invalid ASS style or input length".into())}
 let mut options=Options{alignment:i64::from(v.alignment),pos_x:0,pos_y:0,has_pos:0,size_milli:(v.size*1000.0).round() as i64,color:i64::from(v.colors[0]),opacity:i64::from(v.opacity[0]),weight:i64::from(v.weight),italic:i64::from(v.italic),underline:i64::from(v.underline),margin_l:i64::from(v.margins[0]),margin_r:i64::from(v.margins[1]),margin_v:i64::from(v.margins[3]),face_len:0};
 let mut timed=Timed{scale_x:(v.scale_x*1000.0).round() as i64,scale_y:(v.scale_y*1000.0).round() as i64,clip_mode:0,clip_x1:0,clip_y1:0,clip_x2:0,clip_y2:0};
 let mut face_bytes=[0u8;256];
 if unsafe{redux_subtitles_ass_options_timed(raw.as_ptr(),raw.len(),&mut options,&mut timed,elapsed,duration,face_bytes.as_mut_ptr(),face_bytes.len())}==0{return Err("Invalid ASS override or timing".into())}
 let face=if options.face_len>0 {std::str::from_utf8(&face_bytes[..options.face_len as usize]).unwrap_or(&style.face)} else {&style.face};
 Ok((options,timed,wide_face(face)))
}

fn parse_spans(raw:&str,style:&SubtitleStyle,named:&[SubtitleStyle],elapsed:i64,duration:i64)->Option<crate::ass_span::Parsed> {
 if named.len()>255{return None}
 if std::iter::once(style).chain(named.iter()).any(|s|!s.values.outline.is_finite() || !s.values.shadow.is_finite() || !(0.0..=100.0).contains(&s.values.outline) || !(0.0..=100.0).contains(&s.values.shadow)){return None}
 let styles:Vec<_>=std::iter::once(style).chain(named.iter()).map(|s| {let v=s.values;crate::ass_span::Style{name:s.name.clone(),color:v.colors[0].into(),secondary:v.colors[1].into(),opacity:v.opacity[0].into(),secondary_opacity:v.opacity[1].into(),weight:v.weight.into(),italic:v.italic!=0,underline:v.underline!=0,size_milli:(v.size*1000.0).round() as i64,outline_color:v.colors[2].into(),shadow_color:v.colors[3].into(),outline_opacity:v.opacity[2].into(),shadow_opacity:v.opacity[3].into(),border_milli:(v.outline*1000.0).round() as i64,shadow_milli:(v.shadow*1000.0).round() as i64}}).collect();
 crate::ass_span::parse_timed(raw,&styles,elapsed,duration).ok()
}
fn span_style<'a>(base:&'a SubtitleStyle,named:&'a [SubtitleStyle],index:u64)->Option<&'a SubtitleStyle> {if index==0 {Some(base)} else {named.get(usize::try_from(index-1).ok()?)}}
fn span_face<'a>(raw:&'a str,parsed:&crate::ass_span::Parsed,span:&crate::ass_span::Span,selected:&'a SubtitleStyle)->Option<&'a str> {
 match span.font_override {0|2=>Some(&selected.face),1=>parsed.font_of(raw,span).filter(|s|!s.is_empty()),_=>None}
}

fn span_worth_rendering(p:&crate::ass_span::Parsed)->bool {
 p.spans.len()>1 || p.spans.iter().any(|s|s.karaoke_mode!=0 || s.style_index!=0 || s.font_override!=0 || ((s.border_x_milli!=0 || s.border_y_milli!=0) && s.outline_opacity!=0) || ((s.shadow_x_milli!=0 || s.shadow_y_milli!=0) && s.shadow_opacity!=0) || (s.blur_milli!=0 && (s.opacity!=0 || s.secondary_opacity!=0)))
}
fn effect_work(size:(u32,u32),m:&[i64;9])->Option<u64> {
 let ew=u64::from(size.0).checked_add(u64::try_from(m[5]).ok()?.checked_mul(2)?)?;
 let eh=u64::from(size.1).checked_add(u64::try_from(m[6]).ok()?.checked_mul(2)?)?;
 ew.checked_mul(eh)?.checked_mul(u64::try_from(2*m[0]+2*m[1]+4*m[2]+4).ok()?)
}

// Measures and rasterizes one run with the same off-screen GDI ABI as the
// original cue renderer. No destination frame is touched on failure.
fn span_mask(text:&str,span:&crate::ass_span::Span,face:&[u16],charset:i32,font_height:i64)->Option<(Vec<u8>,u32,u32,i64)> {
 let chars:Vec<u16>=text.encode_utf16().collect();
 if chars.is_empty() || chars.len()>65536 {return None}
 unsafe {
  let mut surface=Surface{dc:CreateCompatibleDC(ptr::null_mut()),bitmap:ptr::null_mut(),old_bitmap:ptr::null_mut(),font:ptr::null_mut(),old_font:ptr::null_mut()};
  if surface.dc.is_null(){return None}
  surface.font=CreateFontW(-(font_height as i32),0,0,0,span.weight.clamp(0,1000) as i32,(span.italic!=0) as u32,(span.underline!=0) as u32,0,charset.clamp(0,255) as u32,0,0,4,0,face.as_ptr());
  if surface.font.is_null(){return None}
  surface.old_font=SelectObject(surface.dc,surface.font);
  if surface.old_font.is_null() || surface.old_font as isize == -1 {surface.old_font=ptr::null_mut();return None}
  let mut extent=Size{cx:0,cy:0};
  if GetTextExtentPoint32W(surface.dc,chars.as_ptr(),chars.len() as i32,&mut extent)==0 || extent.cx<=0 || extent.cy<=0 || extent.cx>8192 || extent.cy>8192 || i64::from(extent.cx)*i64::from(extent.cy)>16*1024*1024{return None}
  let mut metrics=TextMetric::default();
  if GetTextMetricsW(surface.dc,&mut metrics)==0 || metrics.ascent<0 || metrics.ascent>extent.cy{return None}
  let info=Info{header:Header{size:40,width:extent.cx,height:-extent.cy,planes:1,bits:32,compression:0,image:0,x:0,y:0,used:0,important:0},colors:[0]};
  let mut bits=ptr::null_mut();surface.bitmap=CreateDIBSection(surface.dc,&info,0,&mut bits,ptr::null_mut(),0);
  if surface.bitmap.is_null() || bits.is_null(){return None}
  surface.old_bitmap=SelectObject(surface.dc,surface.bitmap);
  if surface.old_bitmap.is_null() || surface.old_bitmap as isize == -1 {surface.old_bitmap=ptr::null_mut();return None}
  let pixels=extent.cx as usize*extent.cy as usize;
  ptr::write_bytes(bits,0,pixels*4);
  SetTextColor(surface.dc,0xffffff);SetBkMode(surface.dc,1);
  let mut rect=Rect{left:0,top:0,right:extent.cx,bottom:extent.cy};
  if DrawTextW(surface.dc,chars.as_ptr(),chars.len() as i32,&mut rect,0x20|0x800)==0{return None}
  GdiFlush();let raw=std::slice::from_raw_parts(bits.cast::<u8>(),pixels*4);
  Some((raw.chunks_exact(4).map(|p|p[0]).collect(),extent.cx as u32,extent.cy as u32,i64::from(metrics.ascent)))
 }
}

// Returns false before touching the destination when the legacy cue renderer
// should handle wrapping, complex transforms, or unsupported/malformed input.
fn overlay_spans(width:u32,height:u32,bgra:&mut [u8],raw:&str,style:&SubtitleStyle,named:&[SubtitleStyle],resolution:(u32,u32),elapsed:i64,duration:i64,options:&Options,timed:&Timed,offset_y:i64)->bool {
 let Some(parsed)=parse_spans(raw,style,named,elapsed,duration) else{return false};
 if !span_worth_rendering(&parsed) || parsed.spans.len()>256 {return false}
 let fade=unsafe{redux_ass_span_fade(raw.as_ptr(),raw.len(),elapsed,duration)};
 if fade<0{return false} if fade==0 || timed.scale_x==0 || timed.scale_y==0{return true}
 let Ok((pieces,breaks))=crate::ass_span::tokens(&parsed) else{return false};
 if pieces.len()>256{return false}
 let mut masks=Vec::with_capacity(pieces.len());
 let mut sizes=Vec::with_capacity(pieces.len());
 let mut ascents=Vec::with_capacity(pieces.len());
 let mut effects=Vec::with_capacity(pieces.len());
 let mut blurred=Vec::with_capacity(pieces.len());
 let mut max_pad=(0i64,0i64);
 let mut total_effect_work=0u64;
 let mut total=0usize;
 for span in &pieces {
  if span.line_break!=0 {sizes.push((0,0));ascents.push(0);masks.push(Vec::new());effects.push(None);blurred.push(None);continue}
  let Some(text)=parsed.text_of(span) else{return false};
  let mut local=*options;local.size_milli=span.size_milli;
  let mut initial=[0i64;6];
  if unsafe{redux_subtitles_ass_layout_timed(&local,timed,width.into(),height.into(),resolution.0.into(),resolution.1.into(),0,0,initial.as_mut_ptr(),initial.len())}==0{return false}
  let Some(selected)=span_style(style,named,span.style_index) else{return false};
  let Some(name)=span_face(raw,&parsed,span,selected) else{return false};
  let run_face=wide_face(name);
  let Some((mask,w,h,ascent))=span_mask(text,span,&run_face,selected.values.charset,initial[4]) else{return false};
  total=match total.checked_add(mask.len()){Some(n) if n<=16*1024*1024=>n,_=>return false};
  let Some(metrics)=crate::ass_span::effect_metrics(span,height,resolution.1,timed.scale_y) else{return false};
  let needed=(metrics[0]!=0 || metrics[1]!=0) && span.outline_opacity>0 || (metrics[3]!=0 || metrics[4]!=0) && span.shadow_opacity>0;
  let effect=if needed {
   let Some(work)=effect_work((w,h),&metrics) else{return false};
   total_effect_work=match total_effect_work.checked_add(work){Some(n) if n<=100_000_000=>n,_=>return false};
   let Some((effect,effect_size))=crate::ass_span::effect_mask(&mask,(w,h),&metrics) else{return false};
   total=match total.checked_add(effect.len()){Some(n) if n<=16*1024*1024=>n,_=>return false};
   max_pad.0=max_pad.0.max(metrics[7]);max_pad.1=max_pad.1.max(metrics[8]);Some((effect,effect_size,metrics))
  } else {None};
  let fill=if metrics[2]>0 && (span.opacity>0 || span.secondary_opacity>0) {
   let mut m=metrics;m[0]=0;m[1]=0;m[5]=m[2];m[6]=m[2];
   let Some(work)=effect_work((w,h),&m) else{return false};
   total_effect_work=match total_effect_work.checked_add(work){Some(n) if n<=100_000_000=>n,_=>return false};
   let Some((fill,fill_size))=crate::ass_span::effect_mask(&mask,(w,h),&m) else{return false};
   total=match total.checked_add(fill.len()){Some(n) if n<=16*1024*1024=>n,_=>return false};
   max_pad.0=max_pad.0.max(m[2]);max_pad.1=max_pad.1.max(m[2]);Some((fill,fill_size,m[2]))
  } else {None};
  sizes.push((w,h));ascents.push(ascent);masks.push(mask);effects.push(effect);blurred.push(fill);
 }
 let mut initial=[0i64;6];
 if unsafe{redux_subtitles_ass_layout_timed(options,timed,width.into(),height.into(),resolution.0.into(),resolution.1.into(),0,0,initial.as_mut_ptr(),initial.len())}==0{return false}
 let Ok(plan)=crate::ass_span::wrap_plan(&pieces,&sizes,&breaks,initial[5] as u32) else{return false};
 if plan.len()>512{return false}
 let mut wrapped=Vec::with_capacity(plan.len());let mut wrapped_sizes=Vec::with_capacity(plan.len());let mut wrapped_ascents=Vec::with_capacity(plan.len());
 for item in &plan {
  if let Some(i)=item {wrapped.push(pieces[*i]);wrapped_sizes.push(sizes[*i]);wrapped_ascents.push(ascents[*i]);}
  else {let Some(last)=wrapped.last().copied() else{return false};let mut line=last;line.line_break=1;line.text_len=0;wrapped.push(line);wrapped_sizes.push((0,0));wrapped_ascents.push(0);}
 }
 let alignment=(options.alignment-1)%3+1;
 let Ok((boxes,(w,h)))=crate::ass_span::layout_baseline(&wrapped,&wrapped_sizes,&wrapped_ascents,alignment) else{return false};
 if w==0 || h==0 || w>8192 || h>8192 || u64::from(w)*u64::from(h)>16*1024*1024{return false}
 let mut layout=[0i64;6];
 if unsafe{redux_subtitles_ass_layout_timed(options,timed,width.into(),height.into(),resolution.0.into(),resolution.1.into(),w.into(),h.into(),layout.as_mut_ptr(),layout.len())}==0 {return false}
 let Some(y)=layout[1].checked_add(offset_y) else{return false};layout[1]=y;
 let Ok(padx)=u32::try_from(max_pad.0) else{return false};let Ok(pady)=u32::try_from(max_pad.1) else{return false};
 let Some(bw)=w.checked_add(padx*2) else{return false};let Some(bh)=h.checked_add(pady*2) else{return false};
 if bw>8192 || bh>8192 || u64::from(bw)*u64::from(bh)>16*1024*1024{return false}
 let Some(final_rect)=crate::ass_span::effect_rect(&layout,(w,h),max_pad) else{return false};
 let mut block=vec![0u8;bw as usize*bh as usize*4];
 for phase in 0..2 {
  for (i,span) in wrapped.iter().enumerate() {
   if span.line_break!=0 {continue}
   let Some(source)=plan[i] else{return false};
   let Some((mask,size,metrics))=&effects[source] else{continue};
   if phase==0 && ((metrics[3]==0 && metrics[4]==0) || span.shadow_opacity==0){continue}
   if phase==1 && ((metrics[0]==0 && metrics[1]==0) || span.outline_opacity==0){continue}
   let x=max_pad.0+boxes[i].x-metrics[5]+if phase==0 {metrics[3]} else {0};
   let y=max_pad.1+boxes[i].y-metrics[6]+if phase==0 {metrics[4]} else {0};
   if !crate::ass_span::effect_layer(&mut block,(bw,bh),mask,*size,(x,y),span,phase){return false}
  }
 }
 for (i,span) in wrapped.iter().enumerate() {
  if span.line_break!=0 {continue}
  let Some(source)=plan[i] else{return false};
  if let Some((mask,size,blur))=&blurred[source] {
   if !crate::ass_span::blurred_fill(&mut block,(bw,bh),mask,*size,max_pad,span,&boxes[i],*blur,elapsed){return false}
  } else if crate::ass_span::blend(&mut block,(bw,bh),&masks[source],sizes[source],max_pad,span,&boxes[i],elapsed).is_err(){return false}
 }
 unsafe{redux_ass_span_composite(bgra.as_mut_ptr(),bgra.len(),width.into(),height.into(),block.as_ptr(),block.len(),bw.into(),bh.into(),final_rect.as_ptr(),4,timed,resolution.0.into(),resolution.1.into(),fade)==1}
}

pub(super) fn fingerprint(raw:&str,text:&str,style:&SubtitleStyle,resolution:(u32,u32),elapsed:i64,duration:i64)->Option<Vec<u8>> {
 fingerprint_with_styles(raw,text,style,&[],resolution,elapsed,duration)
}
pub(super) fn fingerprint_with_styles(raw:&str,text:&str,style:&SubtitleStyle,named:&[SubtitleStyle],resolution:(u32,u32),elapsed:i64,duration:i64)->Option<Vec<u8>> {
 let (options,timed,face)=configure(raw,style,elapsed,duration).ok()?;
 if text.is_empty() || timed.scale_x==0 || timed.scale_y==0{return None}
 let spans=parse_spans(raw,style,named,elapsed,duration).filter(span_worth_rendering);
 if let Some(p)=&spans {
  if unsafe{redux_ass_span_fade(raw.as_ptr(),raw.len(),elapsed,duration)}<=0 || !p.spans.iter().any(|s|s.line_break==0 && (s.opacity>0 || (s.karaoke_mode!=0 && s.secondary_opacity>0) || ((s.border_x_milli!=0 || s.border_y_milli!=0) && s.outline_opacity>0) || ((s.shadow_x_milli!=0 || s.shadow_y_milli!=0) && s.shadow_opacity>0))) {return None}
 } else if options.opacity<=0 {return None}
 let mut bytes=text.as_bytes().to_vec();bytes.push(255);
 if let Some(p)=spans {
  bytes.extend_from_slice(raw.as_bytes());bytes.push(254);
  for span in &p.spans {
   for field in [span.color,span.secondary,span.opacity,span.secondary_opacity,span.size_milli,span.weight,span.italic,span.underline,span.outline_color,span.shadow_color,span.outline_opacity,span.shadow_opacity,span.border_x_milli,span.border_y_milli,span.shadow_x_milli,span.shadow_y_milli,span.blur_milli] {bytes.extend_from_slice(&field.to_le_bytes());}
   let selected=span_style(style,named,span.style_index)?;
   let name=span_face(raw,&p,span,selected)?;
   bytes.extend_from_slice(&(name.len() as u64).to_le_bytes());bytes.extend_from_slice(name.as_bytes());bytes.extend_from_slice(&selected.values.charset.to_le_bytes());
   let phase=if span.karaoke_mode==1 || span.karaoke_duration==0 {i64::from(elapsed>=span.karaoke_start)} else if span.karaoke_mode==2 {elapsed.saturating_sub(span.karaoke_start).clamp(0,span.karaoke_duration)} else {0};
   bytes.extend_from_slice(&phase.to_le_bytes());
  }
 }
 for word in face {bytes.extend_from_slice(&word.to_le_bytes());}
 for value in [options.alignment,options.pos_x,options.pos_y,options.has_pos,options.size_milli,options.color,options.opacity,options.weight,options.italic,options.underline,options.margin_l,options.margin_r,options.margin_v,timed.scale_x,timed.scale_y,timed.clip_mode,timed.clip_x1,timed.clip_y1,timed.clip_x2,timed.clip_y2,i64::from(style.values.charset),i64::from(resolution.0),i64::from(resolution.1)] {bytes.extend_from_slice(&value.to_le_bytes());}
 Some(bytes)
}

pub(super) fn overlay(width:u32,height:u32,bgra:&mut [u8],raw:&str,text:&str,style:&SubtitleStyle,resolution:(u32,u32),elapsed:i64,duration:i64)->Result<(),String> {
 overlay_with_styles(width,height,bgra,raw,text,style,&[],resolution,elapsed,duration)
}
pub(super) fn overlay_with_styles(width:u32,height:u32,bgra:&mut [u8],raw:&str,text:&str,style:&SubtitleStyle,named:&[SubtitleStyle],resolution:(u32,u32),elapsed:i64,duration:i64)->Result<(),String> {
 overlay_with_styles_offset(width,height,bgra,raw,text,style,named,resolution,elapsed,duration,0)
}
/// Collision placement is in output pixels; rectangular clips remain fixed.
pub(super) fn overlay_with_styles_offset(width:u32,height:u32,bgra:&mut [u8],raw:&str,text:&str,style:&SubtitleStyle,named:&[SubtitleStyle],resolution:(u32,u32),elapsed:i64,duration:i64,offset_y:i64)->Result<(),String> {
 let pixels=(width as usize).checked_mul(height as usize).filter(|&n|n>0 && n<=32*1024*1024).ok_or("Invalid subtitle dimensions")?;
 if width>8192 || height>8192 || bgra.len()!=pixels*4 {return Err("Invalid subtitle buffer".into())}
 if text.is_empty(){return Ok(())}
 let v=style.values; let (options,timed,face)=configure(raw,style,elapsed,duration)?;
 if !(-10_000_000..=10_000_000).contains(&offset_y){return Err("Invalid subtitle collision offset".into())}
 if overlay_spans(width,height,bgra,raw,style,named,resolution,elapsed,duration,&options,&timed,offset_y){return Ok(())}
 if options.opacity<=0 || timed.scale_x==0 || timed.scale_y==0{return Ok(())}
 let chars:Vec<u16>=text.encode_utf16().collect();
 if chars.len()>65536{return Err("ASS text is too long".into())}
 let mut layout=[0i64;6];
 let layout_call=|w,h,out:&mut [i64;6]|unsafe{redux_subtitles_ass_layout_timed(&options,&timed,width as i64,height as i64,resolution.0 as i64,resolution.1 as i64,w,h,out.as_mut_ptr(),out.len())};
 if layout_call(0,0,&mut layout)==0{return Err("Invalid ASS layout".into())}
 unsafe {
  let mut surface=Surface{dc:CreateCompatibleDC(ptr::null_mut()),bitmap:ptr::null_mut(),old_bitmap:ptr::null_mut(),font:ptr::null_mut(),old_font:ptr::null_mut()};
  if surface.dc.is_null(){return Err("Could not create ASS drawing context".into())}
  surface.font=CreateFontW(-(layout[4] as i32),0,0,0,options.weight.clamp(0,1000) as i32,(options.italic!=0) as u32,(options.underline!=0) as u32,0,v.charset.clamp(0,255) as u32,0,0,4,0,face.as_ptr());
  if surface.font.is_null(){return Err("Could not create ASS font".into())}
  surface.old_font=SelectObject(surface.dc,surface.font);
  if surface.old_font.is_null() || surface.old_font as isize == -1 {surface.old_font=ptr::null_mut();return Err("Could not select ASS font".into())}
  let flags=0x10|0x800;
  let mut rect=Rect{left:0,top:0,right:layout[5] as i32,bottom:8192};
  if DrawTextW(surface.dc,chars.as_ptr(),chars.len() as i32,&mut rect,flags|0x400)==0{return Err("Could not measure ASS text".into())}
  let text_w=i64::from(rect.right-rect.left); let text_h=i64::from(rect.bottom-rect.top);
  if text_w<=0 || text_h<=0 || text_w>8192 || text_h>8192 || text_w*text_h>16*1024*1024{return Err("ASS mask is too large".into())}
  if layout_call(text_w,text_h,&mut layout)==0{return Err("Invalid ASS layout".into())}
  layout[1]=layout[1].checked_add(offset_y).ok_or("Invalid subtitle collision offset")?;
  let info=Info{header:Header{size:40,width:text_w as i32,height:-(text_h as i32),planes:1,bits:32,compression:0,image:0,x:0,y:0,used:0,important:0},colors:[0]};
  let mut bits=ptr::null_mut(); surface.bitmap=CreateDIBSection(surface.dc,&info,0,&mut bits,ptr::null_mut(),0);
  if surface.bitmap.is_null() || bits.is_null(){return Err("Could not create ASS mask".into())}
  surface.old_bitmap=SelectObject(surface.dc,surface.bitmap);
  if surface.old_bitmap.is_null() || surface.old_bitmap as isize == -1 {surface.old_bitmap=ptr::null_mut();return Err("Could not select ASS mask".into())}
  ptr::write_bytes(bits,0,(text_w*text_h*4) as usize);
  SetTextColor(surface.dc,0xffffff);SetBkMode(surface.dc,1);
  rect=Rect{left:0,top:0,right:text_w as i32,bottom:text_h as i32};
  let horizontal=match (options.alignment-1)%3 {1=>1,2=>2,_=>0};
  if DrawTextW(surface.dc,chars.as_ptr(),chars.len() as i32,&mut rect,flags|horizontal)==0{return Err("Could not draw ASS text".into())}
  GdiFlush();let raw=std::slice::from_raw_parts(bits.cast::<u8>(),(text_w*text_h*4) as usize);
  let mask:Vec<u8>=raw.chunks_exact(4).map(|p|p[0]).collect();
  if redux_subtitles_ass_blend(bgra.as_mut_ptr(),bgra.len(),width as i64,height as i64,mask.as_ptr(),mask.len(),text_w,text_h,layout.as_ptr(),4,&options,&timed,resolution.0 as i64,resolution.1 as i64)!=1{return Err("Could not blend ASS text".into())}
 }
 Ok(())
}
pub(super) fn collision_alignment(raw:&str,style:&SubtitleStyle,elapsed:i64,duration:i64)->Result<Option<i64>,String> {
 let (options,_,_)=configure(raw,style,elapsed,duration)?;
 if options.has_pos!=0 || raw.contains("\\org(") {Ok(None)} else {Ok(Some(options.alignment))}
}

#[cfg(test)]
mod span_integration_tests {
 use super::*;
 fn fixture()->SubtitleStyle {
  let mut values=super::super::StyleValues::default();
  values.size=36.0;values.weight=400;values.alignment=7;values.margins=[0;4];values.colors[0]=0xffffff;values.colors[1]=0x0000ff;values.opacity=[255;4];
  SubtitleStyle{name:"Default".into(),face:"Arial".into(),values}
 }
 #[test]
 fn styled_karaoke_renders_and_updates_revision() {
  let style=fixture();let raw=r"{\an7\pos(10,10)\kf100}MM{\c&H0000FF&}MM";
  let mut before=vec![0u8;400*120*4];let mut after=before.clone();
  overlay(400,120,&mut before,raw,"MMMM",&style,(400,120),0,1000).unwrap();
  overlay(400,120,&mut after,raw,"MMMM",&style,(400,120),999,1000).unwrap();
  assert!(before.chunks_exact(4).any(|p|p[0]>30 && p[2]==0));
  assert!(after.chunks_exact(4).any(|p|p[2]>30 && p[0]==0));
  assert_ne!(fingerprint(raw,"MMMM",&style,(400,120),0,1000),fingerprint(raw,"MMMM",&style,(400,120),999,1000));
 }
 #[test]
 fn mixed_style_wrap_and_inline_transform_draw_distinct_pixels() {
  let style=fixture();
  let raw=r"{\an7\pos(0,0)}one two three four five six {\t(0,1000,\c&H0000FF&\alpha&H80&)}seven eight nine";
  let text="one two three four five six seven eight nine";
  let mut early=vec![0u8;240*160*4];let mut later=early.clone();
  overlay(240,160,&mut early,raw,text,&style,(240,160),0,1000).unwrap();
  overlay(240,160,&mut later,raw,text,&style,(240,160),999,1000).unwrap();
  assert_ne!(early,later);
  assert!(later.chunks_exact(4).any(|p|p[2]>30 && p[0]==0 && p[1]==0));
  let rows:Vec<_>=later.chunks_exact(4).enumerate().filter(|(_,p)|p[3]>20).map(|(i,_)|i/240).collect();
  assert!(rows.iter().max().unwrap()-rows.iter().min().unwrap()>36);
 }
 #[test]
 fn named_style_reset_renders_font_size_and_color() {
  let base=fixture();
  let mut alt=fixture();alt.name="Accent".into();alt.face="Courier New".into();alt.values.size=20.0;alt.values.colors[0]=0xff0000;
  let raw=r"{\an7\pos(10,10)}Wide {\rAccent}red{\r} white";
  let mut pixels=vec![0u8;400*120*4];
  overlay_with_styles(400,120,&mut pixels,raw,"Wide red white",&base,&[alt.clone()],(400,120),500,1000).unwrap();
  assert!(pixels.chunks_exact(4).any(|p|p[2]>50 && p[0]==0 && p[1]==0));
  assert!(pixels.chunks_exact(4).any(|p|p[0]>50 && p[0]==p[1] && p[1]==p[2]));
  let before=fingerprint_with_styles(raw,"Wide red white",&base,&[alt.clone()],(400,120),500,1000).unwrap();
  alt.face="Arial".into();
  let after=fingerprint_with_styles(raw,"Wide red white",&base,&[alt],(400,120),500,1000).unwrap();
  assert_ne!(before,after);
 }
 #[test]
 fn collision_displacement_keeps_clip_in_canvas_coordinates() {
  let style=fixture();let raw=r"{\an7\pos(10,10)\clip(0,20,400,35)}MM{\c&H0000FF&}MM";
  let mut pixels=vec![0u8;400*120*4];
  overlay_with_styles_offset(400,120,&mut pixels,raw,"MMMM",&style,&[],(400,120),500,1000,10).unwrap();
  let rows:Vec<_>=pixels.chunks_exact(4).enumerate().filter(|(_,p)|p[3]>0).map(|(i,_)|i/400).collect();
  assert!(!rows.is_empty() && rows.iter().all(|&y|(20..35).contains(&y)));
 }
 #[test]
 fn inline_font_overrides_and_resets_match_named_style_pixels() {
  let base=fixture();let mut mono=fixture();mono.name="Mono".into();mono.face="Courier New".into();
  let inline=r"{\an7\pos(10,10)}AA{\fnCourier New}MMMM{\r}ZZ";
  let named=r"{\an7\pos(10,10)}AA{\rMono}MMMM{\r}ZZ";
  let mut a=vec![0u8;400*120*4];let mut b=a.clone();
  overlay_with_styles(400,120,&mut a,inline,"AAMMMMZZ",&base,&[mono.clone()],(400,120),500,1000).unwrap();
  overlay_with_styles(400,120,&mut b,named,"AAMMMMZZ",&base,&[mono],(400,120),500,1000).unwrap();
  assert_eq!(a,b);assert!(a.chunks_exact(4).any(|p|p[3]>0));
  let reset=r"{\an7\pos(10,10)\fnCourier New\r}AAAA";
  let normal=r"{\an7\pos(10,10)\fnArial}AAAA";
  a.fill(0);b.fill(0);
  overlay(400,120,&mut a,reset,"AAAA",&base,(400,120),500,1000).unwrap();
  overlay(400,120,&mut b,normal,"AAAA",&base,(400,120),500,1000).unwrap();
  assert_eq!(a,b);
  let name=format!("{}😀","A".repeat(30));let wide=wide_face(&name);
  assert!(String::from_utf16(&wide[..wide.len()-1]).is_ok());
 }
 #[test]
 fn centered_text_uses_asymmetric_margins_in_pixels() {
  let mut style=fixture();style.values.alignment=8;style.values.margins=[80,20,10,10];
  let auto=r"{\an8}MM{\b1}MM";
  let positioned=r"{\an8\pos(230,10)}MM{\b1}MM";
  let mut a=vec![0u8;400*120*4];let mut b=a.clone();
  overlay(400,120,&mut a,auto,"MMMM",&style,(400,120),500,1000).unwrap();
  overlay(400,120,&mut b,positioned,"MMMM",&style,(400,120),500,1000).unwrap();
  assert_eq!(a,b);assert!(a.chunks_exact(4).any(|p|p[3]>0));
 }
 #[test]
 fn outline_shadow_blur_and_timed_overrides_change_real_pixels() {
  let mut style=fixture();style.values.outline=0.0;style.values.shadow=0.0;
  let draw=|raw:&str,time|{let mut p=vec![0u8;400*120*4];overlay(400,120,&mut p,raw,"MMMM",&style,(400,120),time,1000).unwrap();p};
  let sharp=r"{\an7\pos(20,20)\bord3\shad5\3c&H00FF00&\4c&HFF0000&}MMMM";
  let blurred=r"{\an7\pos(20,20)\bord3\shad5\blur2\3c&H00FF00&\4c&HFF0000&}MMMM";
  let a=draw(sharp,500);let b=draw(blurred,500);
  assert!(a.chunks_exact(4).any(|p|p[1]>30 && p[0]==0 && p[2]==0));
  assert!(a.chunks_exact(4).any(|p|p[0]>30 && p[1]==0 && p[2]==0));
  assert_ne!(a,b);
  let animated=r"{\an7\pos(20,20)\bord0\shad0\3c&H00FF00&\4c&HFF0000&\t(0,1000,\bord6\shad4\blur2)}MMMM";
  let before=draw(animated,0);let middle=draw(animated,500);
  assert_ne!(before,middle);
  assert!(middle.chunks_exact(4).any(|p|p[1]>20 && p[0]==0 && p[2]==0));
  assert_ne!(fingerprint(animated,"MMMM",&style,(400,120),0,1000),fingerprint(animated,"MMMM",&style,(400,120),500,1000));
  let border_only=r"{\an7\pos(20,20)\1a&HFF&\bord3\shad0\3c&H00FF00&}MMMM";
  assert!(draw(border_only,500).chunks_exact(4).any(|p|p[1]>30 && p[0]==0 && p[2]==0));
  let plain=r"{\an7\pos(20,20)\bord0\shad0\3a&HFF&}MMMM";
  let blur_fill=r"{\an7\pos(20,20)\bord0\shad0\3a&HFF&\blur2}MMMM";
  let sharp_fill=draw(plain,500);let soft_fill=draw(blur_fill,500);
  assert_ne!(sharp_fill,soft_fill);
  assert!(soft_fill.chunks_exact(4).map(|p|p[3]).max().unwrap()<sharp_fill.chunks_exact(4).map(|p|p[3]).max().unwrap());
  let negative=r"{\an7\pos(20,20)\bord0\xshad-6\yshad0\4c&HFF0000&}MMMM";
  let left=draw(negative,500);
  let xmin=|blue:bool|left.chunks_exact(4).enumerate().filter(|(_,p)|if blue {p[0]>30 && p[1]==0 && p[2]==0} else {p[0]>30 && p[0]==p[1] && p[1]==p[2]}).map(|(i,_)|i%400).min().unwrap();
  assert!(xmin(true)<xmin(false));
 }
}
