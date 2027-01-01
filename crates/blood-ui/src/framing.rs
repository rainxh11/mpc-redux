//! Framing ABI, preset persistence and adapter to Blood layout policy.
use crate::{abi::{VideoFraming, RendererControls}, engine::Player, video::Rect};
use std::{ffi::c_void, path::PathBuf};

#[path = "renderer_stats.rs"] mod renderer_stats;
unsafe extern "C" { fn redux_renderer_stats_action(id:u32)->u32; }
pub fn overlay_stats(p:&Player,width:u32,height:u32,pixels:&mut [u8])->Result<(),String> {renderer_stats::overlay(p,width,height,pixels)}

unsafe extern "C" {
    fn redux_framing_layout(w:u32,h:u32,vw:u32,vh:u32,par:f64,rotation:u32,size:u32,keep:u32,zx:f64,zy:f64,px:f64,py:f64,out:*mut i32,len:usize)->u32;
    fn redux_framing_adjust(id:u32,v:*mut f64,len:usize)->u32;
    fn redux_framing_metadata(w:u32,h:u32,sn:u32,sd:u32,dn:u32,dd:u32,out:*mut u32,len:usize)->u32;
}
fn has_video(p:&Player)->bool { p.transport.state().load == 2 && p.metadata.as_ref().is_some_and(|m| m.width>0 && m.height>0) }
fn ratio(id:u32)->Option<f64> { match id { 851=>Some(4.0/3.0),852=>Some(5.0/4.0),853=>Some(16.0/9.0),854=>Some(2.35),855=>Some(1.85),_=>None } }

/// Source dimensions must be unrotated, even when the rendered pixels are rotated.
pub fn layout(p:&Player,width:u32,height:u32,viewport_width:u32,viewport_height:u32)->Rect {
    let empty=Rect{x:0,y:0,width:0,height:0};
    if width==0 || height==0 || viewport_width==0 || viewport_height==0 || [width,height,viewport_width,viewport_height].iter().any(|n|*n>1_000_000) { return empty }
    let sar=p.metadata.as_ref().and_then(|m|m.sample_aspect_ratio).filter(|(a,b)|*a>0 && *b>0).map_or(1.0,|(a,b)|a as f64/b as f64);
    let keep=crate::settings::get("fKeepAspectRatio",1)!=0;
    let par=if keep {ratio(p.aspect).map_or(sar,|r|r*height as f64/width as f64)} else {1.0};
    if !par.is_finite() || !(0.01..=100.0).contains(&par) { return empty }
    let v=&p.video;
    if !matches!(v.rotation,0|90|180|270) || ![v.zoom_x,v.zoom_y,v.position_x,v.position_y].iter().all(|n|n.is_finite()) || !(0.2..=5.0).contains(&v.zoom_x) || !(0.2..=5.0).contains(&v.zoom_y) || !(0.0..=1.0).contains(&v.position_x) || !(0.0..=1.0).contains(&v.position_y) { return empty }
    let aspect=width as f64*par/height as f64;
    if !(0.0001..=10000.0).contains(&aspect) || (viewport_width.max(viewport_height) as f64)*aspect.max(1.0/aspect)*v.zoom_x.max(v.zoom_y)>1_000_000_000.0 { return empty }
    let mut o=[0;4];
    let ok=unsafe { redux_framing_layout(width,height,viewport_width,viewport_height,par,v.rotation,p.size,keep as u32,v.zoom_x,v.zoom_y,v.position_x,v.position_y,o.as_mut_ptr(),o.len()) };
    if ok==0 || o[2]<0 || o[3]<0 { empty } else { Rect{x:o[0],y:o[1],width:o[2] as u32,height:o[3] as u32} }
}
/// Apply decoded sample and/or display aspect metadata to the current video.
/// Explicit sample aspect takes precedence; display aspect is converted using
/// the unrotated coded dimensions. Passing neither clears the sample aspect.
/// Rotation is optional and only right angles are accepted. Call once when new
/// metadata arrives, before applying user rotation commands.
pub fn apply_video_metadata(p:&mut Player,sample_aspect:Option<(u32,u32)>,display_aspect:Option<(u32,u32)>,rotation:Option<u32>)->bool {
    if rotation.is_some_and(|v|!matches!(v,0|90|180|270)) {return false}
    if sample_aspect.is_some_and(|(n,d)|n==0 || d==0) || display_aspect.is_some_and(|(n,d)|n==0 || d==0) {return false}
    let Some(meta)=p.metadata.as_ref() else {return false};
    let (sn,sd)=sample_aspect.unwrap_or((0,0));
    let (dn,dd)=display_aspect.unwrap_or((0,0));
    let mut result=[0;2];
    if unsafe {redux_framing_metadata(meta.width,meta.height,sn,sd,dn,dd,result.as_mut_ptr(),result.len())}==0 {return false}
    let sar=(result[0]!=0).then_some((result[0],result[1]));
    let changed=meta.sample_aspect_ratio!=sar || rotation.is_some_and(|r|p.video.rotation!=r);
    if changed {
        p.metadata.as_mut().unwrap().sample_aspect_ratio=sar;
        if let Some(r)=rotation {p.video.rotation=r;}
        p.refresh_video();
    }
    true
}
fn reset_geometry(p:&mut Player) { p.video.zoom_x=1.0; p.video.zoom_y=1.0; p.video.position_x=0.5; p.video.position_y=0.5; }

/// Return true only when this subsystem executed a supported command.
pub fn command(p:&mut Player,id:u32)->bool {
    if !has_video(p) { return false }
    match id {
        835..=842 => { p.size=id; reset_geometry(p); }
        843 => { p.size=match p.size {835..=837|840=>838,839=>841,842=>840,other=>other+1}; reset_geometry(p); }
        844 => { let v=crate::settings::get("fKeepAspectRatio",1); crate::settings::set("fKeepAspectRatio",(v==0) as i32); }
        850..=855 => p.aspect=id,
        859 => p.aspect=if (850..855).contains(&p.aspect) {p.aspect+1} else {850},
        861..=876 => {
            let v=&mut p.video;
            let mut a=[v.zoom_x,v.zoom_y,v.position_x,v.position_y];
            if unsafe { redux_framing_adjust(id,a.as_mut_ptr(),a.len()) }==0 { return false }
            v.zoom_x=a[0]; v.zoom_y=a[1]; v.position_x=a[2]; v.position_y=a[3];
            if id==861 {v.rotation=0; v.flip_x=false; v.flip_y=false;}
        }
        880 => p.video.flip_y=!p.video.flip_y,
        881 => p.video.rotation=(p.video.rotation+270)%360,
        882 => p.video.rotation=(p.video.rotation+90)%360,
        4100..=4198 => return activate(p,(id-4100) as usize),
        1040 | 1042 => match unsafe {redux_renderer_stats_action(id)} {1=>{p.rendered=0; p.dropped=0; p.audio_frames=0;},2=>p.stats=!p.stats,_=>return false},
        _ => return false,
    }
    p.refresh_video();
    true
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_get_video_framing(out:*mut VideoFraming)->i32 {
    if out.is_null() { return 0 }
    crate::with_player(|p| { if !has_video(p) {return 0} unsafe {*out=VideoFraming{size:p.size,aspect:p.aspect,keep_aspect:crate::settings::get("fKeepAspectRatio",1),compensate:0,can_transform:1,can_flip:1,flipped:p.video.flip_y as i32,rotation:p.video.rotation as i32}}; 1 })
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_get_renderer_controls(out:*mut RendererControls)->i32 {
    if out.is_null() {return 0}
    crate::with_player(|p| { if !has_video(p) {return 0} unsafe {*out=RendererControls{can_stats:1,can_reset_stats:1,stats_enabled:p.stats as i32,stats:-1,..RendererControls::default()}}; 1 })
}
fn preset_path()->PathBuf { crate::profile_dir().join("pan-scan.txt") }
fn defaults()->Vec<String> { vec!["Scale to 16:9,0.500,0.500,1.000,1.333".into(),"Scale to widescreen,0.500,0.500,1.333,1.333".into(),"Scale to ultrawide,0.500,0.500,1.763,1.763".into()] }
fn parse(row:&str)->Option<[f64;4]> {
    let mut f=row.split(','); let name=f.next()?;
    if name.trim().is_empty() || name.chars().any(char::is_control) {return None}
    let mut a=[0.;4];
    for (i,v) in a.iter_mut().enumerate() { *v=f.next()?.trim().parse::<f64>().ok()?; if !v.is_finite() || if i<2 {!(0.0..=1.0).contains(v)} else {!(0.2..=5.0).contains(v)} {return None} }
    if f.next().is_some() {return None} Some(a)
}
fn read_presets()->Result<Vec<String>,String> {
    match std::fs::read_to_string(preset_path()) {
        Ok(s)=> {let rows:Vec<_>=s.lines().map(str::to_owned).collect(); if rows.len()>99 || rows.iter().any(|s|parse(s).is_none()) {Err("Invalid pan and scan presets".into())} else {Ok(rows)}},
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(defaults()), Err(e)=>Err(e.to_string())
    }
}
fn save_presets(rows:&[String])->Result<(),String> {
    if rows.len()>99 || rows.iter().any(|r|parse(r).is_none()) {return Err("Invalid pan and scan presets".into())}
    let dir=crate::profile_dir(); std::fs::create_dir_all(&dir).map_err(|e|e.to_string())?;
    let path=preset_path(); let temp=dir.join("pan-scan.tmp");
    std::fs::write(&temp,rows.join("\n")).map_err(|e|e.to_string())?;
    use std::os::windows::ffi::OsStrExt;
    #[link(name="kernel32")]
    unsafe extern "system" { fn MoveFileExW(from:*const u16,to:*const u16,flags:u32)->i32; }
    let from:Vec<u16>=temp.as_os_str().encode_wide().chain([0]).collect();
    let to:Vec<u16>=path.as_os_str().encode_wide().chain([0]).collect();
    if unsafe {MoveFileExW(from.as_ptr(),to.as_ptr(),1|8)}==0 {
        let e=std::io::Error::last_os_error(); let _=std::fs::remove_file(temp); return Err(e.to_string())
    }
    Ok(())
}
fn activate(p:&mut Player,index:usize)->bool {
    if !has_video(p) {return false}
    let Some(a)=read_presets().ok().and_then(|r|r.get(index).and_then(|s|parse(s))) else {return false};
    p.video.position_x=a[0]; p.video.position_y=a[1]; p.video.zoom_x=a[2]; p.video.zoom_y=a[3]; p.refresh_video(); true
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_pan_scan_list(ctx:*mut c_void,visit:Option<unsafe extern "C" fn(*mut c_void,*const u16,usize)>)->i32 {
    let Some(visit)=visit else {return 0}; let Ok(rows)=read_presets() else {return 0};
    for row in rows {let w=crate::wide(&row); unsafe {visit(ctx,w.as_ptr(),w.len()-1)};} 1
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_pan_scan_save(rows:*const *const u16,count:usize)->i32 {
    if count>99 || (count>0 && rows.is_null()) {return 0}
    let mut values=Vec::with_capacity(count);
    for i in 0..count {let p=unsafe {*rows.add(i)}; if p.is_null() {return 0} values.push(unsafe {crate::wide_string(p)});}
    match save_presets(&values) {Ok(())=>1,Err(e)=>{crate::set_error(&e);0}}
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_pan_scan_activate(index:usize)->i32 {crate::with_player(|p|activate(p,index) as i32)}

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn preset_validation() { assert_eq!(parse("wide,0.5,0.5,1.25,2"),Some([0.5,0.5,1.25,2.])); for s in ["x,NaN,0.5,1,1","x,0.5,0.5,0.1,1","x,0.5,0.5,1,1,2","x\ny,0.5,0.5,1,1"] { assert!(parse(s).is_none(),"{s}"); } }
    #[test] fn geometry_and_command_policy() {
        let mut p=Player::default();
        let generation=p.transport.open();
        assert!(p.transport.ready(generation,1000,0));
        p.metadata=Some(crate::decode::Metadata{duration_ms:Some(1000),width:720,height:576,fps:25.0,sample_aspect_ratio:Some((16,15)),frame_rate:Some((25,1)),tracks:vec![],chapters:vec![]});
        assert_eq!(layout(&p,720,576,1920,1080),Rect{x:240,y:0,width:1440,height:1080});
        assert!(command(&mut p,853));
        assert_eq!(layout(&p,720,576,1920,1080),Rect{x:0,y:0,width:1920,height:1080});
        assert!(command(&mut p,862)); assert_eq!(p.video.zoom_x,1.02);
        assert!(command(&mut p,872)); assert_eq!(p.video.position_x,0.495);
        assert!(command(&mut p,882)); assert_eq!(p.video.rotation,90);
        assert!(command(&mut p,861)); assert_eq!(p.video.zoom_x,1.0); assert_eq!(p.video.rotation,0);
        p.rendered=12; p.dropped=3; p.audio_frames=500;
        assert!(command(&mut p,1042)); assert!(p.stats);
        assert!(command(&mut p,1040)); assert_eq!((p.rendered,p.dropped,p.audio_frames),(0,0,0)); assert!(p.stats);
        assert!(command(&mut p,1042)); assert!(!p.stats);
        assert!(!command(&mut p,1041));
    }
    #[test] fn apply_metadata_and_rotated_anamorphic_layout() {
        let mut p=Player::default();
        let generation=p.transport.open(); assert!(p.transport.ready(generation,1000,0));
        p.metadata=Some(crate::decode::Metadata{duration_ms:Some(1000),width:720,height:576,fps:25.0,sample_aspect_ratio:None,frame_rate:Some((25,1)),tracks:vec![],chapters:vec![]});
        assert!(apply_video_metadata(&mut p,None,Some((16,9)),Some(90)));
        assert_eq!(p.metadata.as_ref().unwrap().sample_aspect_ratio,Some((64,45)));
        assert_eq!(p.video.rotation,90);
        assert_eq!(layout(&p,720,576,1920,1080),Rect{x:656,y:0,width:608,height:1080});
        crate::settings::set("fKeepAspectRatio",0);
        assert_eq!(layout(&p,720,576,1920,1080),Rect{x:528,y:0,width:864,height:1080});
        crate::settings::set("fKeepAspectRatio",1);
        let revision=p.revision;
        assert!(!apply_video_metadata(&mut p,Some((0,1)),None,Some(180)));
        assert!(!apply_video_metadata(&mut p,None,Some((4,3)),Some(45)));
        assert_eq!(p.revision,revision);assert_eq!(p.video.rotation,90);
        assert!(apply_video_metadata(&mut p,Some((16,15)),Some((16,9)),None));
        assert_eq!(p.metadata.as_ref().unwrap().sample_aspect_ratio,Some((16,15)));
        assert!(apply_video_metadata(&mut p,None,None,None));
        assert_eq!(p.metadata.as_ref().unwrap().sample_aspect_ratio,None);
    }
    #[test] fn command_routing_without_video() {let mut p=Player::default(); assert!(!command(&mut p,839)); assert!(!command(&mut p,1041)); assert!(!activate(&mut p,0));}
}







