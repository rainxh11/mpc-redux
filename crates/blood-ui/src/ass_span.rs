//! Safe ownership adapter for Blood ASS span parsing and mask composition.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct RawStyle { name_start:u64,name_len:u64,color:i64,secondary:i64,opacity:i64,secondary_opacity:i64,weight:i64,italic:i64,underline:i64,size_milli:i64,outline_color:i64,shadow_color:i64,outline_opacity:i64,shadow_opacity:i64,border_milli:i64,shadow_milli:i64 }
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub text_start:u64,pub text_len:u64,pub style_index:u64,pub line_break:i64,
    pub color:i64,pub secondary:i64,pub opacity:i64,pub secondary_opacity:i64,
    pub weight:i64,pub italic:i64,pub underline:i64,pub size_milli:i64,
    pub karaoke_id:i64,pub karaoke_mode:i64,pub karaoke_start:i64,pub karaoke_duration:i64,
    pub wrap_mode:i64,
    pub font_start:u64,pub font_len:u64,pub font_override:i64,
    pub outline_color:i64,pub shadow_color:i64,pub outline_opacity:i64,pub shadow_opacity:i64,
    pub border_x_milli:i64,pub border_y_milli:i64,pub shadow_x_milli:i64,pub shadow_y_milli:i64,pub blur_milli:i64,
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpanBox { pub x:i64,pub y:i64,pub width:i64,pub height:i64,pub karaoke_x:i64,pub karaoke_width:i64 }
#[derive(Clone, Debug)]
pub struct Style { pub name:String,pub color:i64,pub secondary:i64,pub opacity:i64,pub secondary_opacity:i64,pub weight:i64,pub italic:bool,pub underline:bool,pub size_milli:i64,pub outline_color:i64,pub shadow_color:i64,pub outline_opacity:i64,pub shadow_opacity:i64,pub border_milli:i64,pub shadow_milli:i64 }
#[derive(Clone, Debug)]
pub struct Parsed { pub text:String,pub spans:Vec<Span> }
impl Parsed {
    pub fn text_of(&self, span:&Span)->Option<&str> {
        let start=usize::try_from(span.text_start).ok()?;
        self.text.get(start..start.checked_add(usize::try_from(span.text_len).ok()?)?)
    }
    /// Font-name bytes refer to the original ASS source supplied to `parse`.
    pub fn font_of<'a>(&self,source:&'a str,span:&Span)->Option<&'a str> {
        if span.font_override!=1{return None}
        let start=usize::try_from(span.font_start).ok()?;
        source.get(start..start.checked_add(usize::try_from(span.font_len).ok()?)?)
    }
}
unsafe extern "C" {
    fn redux_ass_span_parse(src:*const u8,len:usize,names:*const u8,names_len:usize,styles:*const RawStyle,style_count:usize,text:*mut u8,text_len:usize,spans:*mut Span,span_cap:usize)->i64;
    fn redux_ass_span_parse_timed(src:*const u8,len:usize,names:*const u8,names_len:usize,styles:*const RawStyle,style_count:usize,text:*mut u8,text_len:usize,spans:*mut Span,span_cap:usize,elapsed:i64,duration:i64)->i64;
    fn redux_ass_span_tokens(text:*const u8,text_len:usize,spans:*const Span,span_len:usize,pieces:*mut Span,piece_cap:usize,breaks:*mut u8,break_cap:usize)->i64;
    fn redux_ass_span_wrap(spans:*const Span,span_len:usize,boxes:*const SpanBox,box_len:usize,breaks:*const u8,break_len:usize,limit:i64,out:*mut u64,out_len:usize)->i64;
    fn redux_ass_span_layout(spans:*const Span,span_len:usize,boxes:*mut SpanBox,box_len:usize,alignment:i64,bounds:*mut i64,bounds_len:usize)->i32;
    fn redux_ass_span_layout_baseline(spans:*const Span,span_len:usize,boxes:*mut SpanBox,box_len:usize,ascents:*const i64,ascents_len:usize,alignment:i64,bounds:*mut i64,bounds_len:usize)->i32;
    fn redux_ass_span_blend(dst:*mut u8,dst_len:usize,width:i64,height:i64,mask:*const u8,mask_len:usize,mask_w:i64,mask_h:i64,origin_x:i64,origin_y:i64,span:*const Span,rect:*const SpanBox,elapsed:i64)->i32;
    fn redux_ass_span_effect_metrics(span:*const Span,height:i64,script_h:i64,scale_y:i64,out:*mut i64,out_len:usize)->i32;
    fn redux_ass_span_effect_mask(mask:*const u8,len:usize,width:i64,height:i64,metrics:*const i64,metrics_len:usize,out:*mut u8,out_len:usize)->i32;
    fn redux_ass_span_effect_layer(dst:*mut u8,dst_len:usize,width:i64,height:i64,mask:*const u8,mask_len:usize,mw:i64,mh:i64,x:i64,y:i64,span:*const Span,phase:i64)->i32;
    fn redux_ass_span_effect_rect(rect:*const i64,rect_len:usize,w:i64,h:i64,padx:i64,pady:i64,out:*mut i64,out_len:usize)->i32;
    fn redux_ass_span_blurred_fill(dst:*mut u8,dst_len:usize,width:i64,height:i64,mask:*const u8,mask_len:usize,mw:i64,mh:i64,origin_x:i64,origin_y:i64,span:*const Span,rect:*const SpanBox,blur:i64,elapsed:i64)->i32;
}
/// Styles[0] is the event's default style; subsequent names support `\rName`.
pub fn parse(raw:&str,styles:&[Style])->Result<Parsed,&'static str> {
    parse_inner(raw,styles,None)
}
pub fn parse_timed(raw:&str,styles:&[Style],elapsed:i64,duration:i64)->Result<Parsed,&'static str> {
    parse_inner(raw,styles,Some((elapsed,duration)))
}
fn parse_inner(raw:&str,styles:&[Style],timing:Option<(i64,i64)>)->Result<Parsed,&'static str> {
    if raw.len()>1024*1024 || styles.is_empty() || styles.len()>256 {return Err("invalid ASS input or styles")}
    let mut names=String::new();
    let mut converted=Vec::with_capacity(styles.len());
    for style in styles {
        let start=names.len();names.push_str(&style.name);
        if names.len()>65536 {return Err("ASS style names are too large")}
        converted.push(RawStyle{name_start:start as u64,name_len:style.name.len() as u64,color:style.color,secondary:style.secondary,opacity:style.opacity,secondary_opacity:style.secondary_opacity,weight:style.weight,italic:i64::from(style.italic),underline:i64::from(style.underline),size_milli:style.size_milli,outline_color:style.outline_color,shadow_color:style.shadow_color,outline_opacity:style.outline_opacity,shadow_opacity:style.shadow_opacity,border_milli:style.border_milli,shadow_milli:style.shadow_milli});
    }
    let mut bytes=vec![0u8;raw.len()];
    let mut spans=vec![Span::default();4096];
    let count=unsafe{match timing {Some((elapsed,duration))=>redux_ass_span_parse_timed(raw.as_ptr(),raw.len(),names.as_ptr(),names.len(),converted.as_ptr(),converted.len(),bytes.as_mut_ptr(),bytes.len(),spans.as_mut_ptr(),spans.len(),elapsed,duration),None=>redux_ass_span_parse(raw.as_ptr(),raw.len(),names.as_ptr(),names.len(),converted.as_ptr(),converted.len(),bytes.as_mut_ptr(),bytes.len(),spans.as_mut_ptr(),spans.len())}};
    if count<0 {return Err("invalid or overly complex ASS spans")}
    spans.truncate(count as usize);
    let written=spans.last().map_or(0,|s|s.text_start.saturating_add(s.text_len));
    bytes.truncate(usize::try_from(written).map_err(|_|"invalid ASS text length")?);
    let text=String::from_utf8(bytes).map_err(|_|"invalid ASS UTF-8")?;
    Ok(Parsed{text,spans})
}
/// Conservative word boundaries; all offsets refer to the original UTF-8 text.
pub fn tokens(parsed:&Parsed)->Result<(Vec<Span>,Vec<u8>),&'static str> {
    let mut pieces=vec![Span::default();4096];let mut breaks=vec![0u8;4096];
    let n=unsafe{redux_ass_span_tokens(parsed.text.as_ptr(),parsed.text.len(),parsed.spans.as_ptr(),parsed.spans.len(),pieces.as_mut_ptr(),pieces.len(),breaks.as_mut_ptr(),breaks.len())};
    if n<0{return Err("invalid or overly complex ASS words")}
    pieces.truncate(n as usize);breaks.truncate(n as usize);Ok((pieces,breaks))
}
/// None in the returned plan is an inserted soft line break.
pub fn wrap_plan(spans:&[Span],sizes:&[(u32,u32)],breaks:&[u8],width:u32)->Result<Vec<Option<usize>>,&'static str> {
    if spans.len()!=sizes.len() || spans.len()!=breaks.len() || spans.len()>4096{return Err("invalid ASS wrap input")}
    let boxes:Vec<_>=sizes.iter().map(|&(w,h)|SpanBox{width:w.into(),height:h.into(),..SpanBox::default()}).collect();
    let mut out=vec![0u64;8192];
    let n=unsafe{redux_ass_span_wrap(spans.as_ptr(),spans.len(),boxes.as_ptr(),boxes.len(),breaks.as_ptr(),breaks.len(),width.into(),out.as_mut_ptr(),out.len())};
    if n<0{return Err("ASS word exceeds available width")}
    out.truncate(n as usize);
    out.into_iter().map(|v|if v==u64::MAX {Ok(None)} else {let i=usize::try_from(v).map_err(|_|"invalid ASS wrap result")?;if i>=spans.len(){Err("invalid ASS wrap result")}else{Ok(Some(i))}}).collect()
}
/// Supply one raster mask size per span (zero for breaks). Alignment: 1 left,
/// 2 center, 3 right. Coordinates returned are relative to the whole block.
pub fn layout(spans:&[Span],sizes:&[(u32,u32)],alignment:i64)->Result<(Vec<SpanBox>,(u32,u32)),&'static str> {
    if spans.len()!=sizes.len() || spans.len()>4096 {return Err("invalid ASS span sizes")}
    let mut boxes:Vec<_>=sizes.iter().map(|&(w,h)|SpanBox{width:w.into(),height:h.into(),..SpanBox::default()}).collect();
    let mut bounds=[0i64;2];
    if unsafe{redux_ass_span_layout(spans.as_ptr(),spans.len(),boxes.as_mut_ptr(),boxes.len(),alignment,bounds.as_mut_ptr(),bounds.len())}!=1 {return Err("invalid ASS layout")}
    Ok((boxes,(bounds[0] as u32,bounds[1] as u32)))
}
/// Lay out measured runs on shared line baselines, using ascent in pixels.
pub fn layout_baseline(spans:&[Span],sizes:&[(u32,u32)],ascents:&[i64],alignment:i64)->Result<(Vec<SpanBox>,(u32,u32)),&'static str> {
    if spans.len()!=sizes.len() || spans.len()!=ascents.len() || spans.len()>4096 {return Err("invalid ASS span metrics")}
    let mut boxes:Vec<_>=sizes.iter().map(|&(w,h)|SpanBox{width:w.into(),height:h.into(),..SpanBox::default()}).collect();
    let mut bounds=[0i64;2];
    if unsafe{redux_ass_span_layout_baseline(spans.as_ptr(),spans.len(),boxes.as_mut_ptr(),boxes.len(),ascents.as_ptr(),ascents.len(),alignment,bounds.as_mut_ptr(),bounds.len())}!=1 {return Err("invalid ASS baseline layout")}
    Ok((boxes,(bounds[0] as u32,bounds[1] as u32)))
}
/// Composes a measured grayscale mask into a premultiplied BGRA frame.
pub fn blend(dst:&mut [u8],size:(u32,u32),mask:&[u8],mask_size:(u32,u32),origin:(i64,i64),span:&Span,rect:&SpanBox,elapsed_ms:i64)->Result<(),&'static str> {
    let ok=unsafe{redux_ass_span_blend(dst.as_mut_ptr(),dst.len(),size.0.into(),size.1.into(),mask.as_ptr(),mask.len(),mask_size.0.into(),mask_size.1.into(),origin.0,origin.1,span,rect,elapsed_ms)};
    if ok==1 {Ok(())} else {Err("invalid ASS mask or destination")}
}
pub fn effect_metrics(span:&Span,height:u32,script_h:u32,scale_y:i64)->Option<[i64;9]> {
    let mut out=[0i64;9];
    (unsafe{redux_ass_span_effect_metrics(span,height.into(),script_h.into(),scale_y,out.as_mut_ptr(),out.len())}==1).then_some(out)
}
pub fn effect_mask(mask:&[u8],size:(u32,u32),metrics:&[i64;9])->Option<(Vec<u8>,(u32,u32))> {
    let px=u32::try_from(metrics[5]).ok()?;let py=u32::try_from(metrics[6]).ok()?;
    let w=size.0.checked_add(px.checked_mul(2)?)?;let h=size.1.checked_add(py.checked_mul(2)?)?;
    let n=(w as usize).checked_mul(h as usize).filter(|&n|n<=16*1024*1024)?;
    let mut out=Vec::new();out.try_reserve_exact(n).ok()?;out.resize(n,0);
    if unsafe{redux_ass_span_effect_mask(mask.as_ptr(),mask.len(),size.0.into(),size.1.into(),metrics.as_ptr(),metrics.len(),out.as_mut_ptr(),out.len())}!=1{return None}
    Some((out,(w,h)))
}
pub fn effect_layer(dst:&mut [u8],size:(u32,u32),mask:&[u8],mask_size:(u32,u32),origin:(i64,i64),span:&Span,phase:i64)->bool {
    unsafe{redux_ass_span_effect_layer(dst.as_mut_ptr(),dst.len(),size.0.into(),size.1.into(),mask.as_ptr(),mask.len(),mask_size.0.into(),mask_size.1.into(),origin.0,origin.1,span,phase)==1}
}
pub fn effect_rect(rect:&[i64;6],size:(u32,u32),pad:(i64,i64))->Option<[i64;4]> {
    let mut out=[0i64;4];
    (unsafe{redux_ass_span_effect_rect(rect.as_ptr(),4,size.0.into(),size.1.into(),pad.0,pad.1,out.as_mut_ptr(),out.len())}==1).then_some(out)
}
pub fn blurred_fill(dst:&mut [u8],size:(u32,u32),mask:&[u8],mask_size:(u32,u32),origin:(i64,i64),span:&Span,rect:&SpanBox,blur:i64,elapsed:i64)->bool {
    unsafe{redux_ass_span_blurred_fill(dst.as_mut_ptr(),dst.len(),size.0.into(),size.1.into(),mask.as_ptr(),mask.len(),mask_size.0.into(),mask_size.1.into(),origin.0,origin.1,span,rect,blur,elapsed)==1}
}

#[cfg(test)]
mod tests {
    use super::*;
    fn style(name:&str,color:i64)->Style {Style{name:name.into(),color,secondary:255,opacity:255,secondary_opacity:255,weight:400,italic:false,underline:false,size_milli:20000,outline_color:0,shadow_color:0,outline_opacity:255,shadow_opacity:255,border_milli:0,shadow_milli:0}}
    #[test]
    fn mixed_styles_and_karaoke_change_real_pixels() {
        let parsed=parse(r"{\kf100}A{\1c&H0000FF&\1a&H80&}B{\rAlt}世界",&[style("Base",0xffffff),style("Alt",0x00ff00)]).unwrap();
        assert_eq!(parsed.spans.len(),3);
        assert_eq!(parsed.text_of(&parsed.spans[2]),Some("世界"));
        assert_eq!(parsed.spans[1].opacity,127);
        assert_eq!(parsed.spans[2].color,0x00ff00);
        let (boxes,bounds)=layout(&parsed.spans,&[(2,1),(2,1),(2,1)],1).unwrap();
        assert_eq!(bounds,(6,1));
        assert_eq!((boxes[1].karaoke_x,boxes[1].karaoke_width),(2,6));
        let mut image=[0u8;24];
        blend(&mut image,(6,1),&[255,255],(2,1),(0,0),&parsed.spans[0],&boxes[0],0).unwrap();
        assert_eq!(&image[..4],&[255,0,0,255]);
        image.fill(0);
        blend(&mut image,(6,1),&[255,255],(2,1),(0,0),&parsed.spans[1],&boxes[1],500).unwrap();
        assert_eq!(&image[8..12],&[0,0,127,127]);
        assert_eq!(&image[12..16],&[255,0,0,255]);
        image.fill(0);
        blend(&mut image,(6,1),&[255,255],(2,1),(0,0),&parsed.spans[2],&boxes[2],1000).unwrap();
        assert_eq!(&image[16..20],&[0,255,0,255]);
    }
    #[test]
    fn transforms_are_not_applied_early_and_bad_buffers_fail() {
        let parsed=parse(r"{\t(0,1000,\c&H0000FF&)}X",&[style("Base",0xffffff)]).unwrap();
        assert_eq!(parsed.spans[0].color,0xffffff);
        assert!(parse("{broken",&[style("Base",0xffffff)]).is_err());
        assert!(layout(&parsed.spans,&[(9000,1)],1).is_err());
        let mut dst=[0u8;3];
        assert!(blend(&mut dst,(1,1),&[255],(1,1),(0,0),&parsed.spans[0],&SpanBox{width:1,height:1,karaoke_width:1,..SpanBox::default()},0).is_err());
    }
    #[test]
    fn font_overrides_use_original_utf8_and_reset_to_style() {
        let source=r"{\fnCourier New}A{\fnخط}ب{\r}C{\fn}D";
        let parsed=parse_timed(source,&[style("Base",0xffffff)],500,1000).unwrap();
        assert_eq!(parsed.spans.len(),4);
        assert_eq!(parsed.font_of(source,&parsed.spans[0]),Some("Courier New"));
        assert_eq!(parsed.font_of(source,&parsed.spans[1]),Some("خط"));
        assert_eq!(parsed.spans[2].font_override,2);
        assert_eq!(parsed.spans[3].font_override,2);
        assert_eq!(parsed.text_of(&parsed.spans[1]),Some("ب"));
    }
    #[test]
    fn centered_lines_and_karaoke_step_boundaries() {
        let p=parse(r"{\k100}A{\k100}B\NX",&[style("Base",0xffffff)]).unwrap();
        let (boxes,size)=layout(&p.spans,&[(2,1),(2,1),(0,0),(2,1)],2).unwrap();
        assert_eq!(size,(4,2));
        assert_eq!((boxes[3].x,boxes[3].y),(1,1));
        let mut image=[0u8;16];
        blend(&mut image,(4,1),&[255,255],(2,1),(0,0),&p.spans[1],&boxes[1],999).unwrap();
        assert_eq!(&image[8..12],&[255,0,0,255]);
        image.fill(0);
        blend(&mut image,(4,1),&[255,255],(2,1),(0,0),&p.spans[1],&boxes[1],1000).unwrap();
        assert_eq!(&image[8..12],&[255,255,255,255]);
    }
}
