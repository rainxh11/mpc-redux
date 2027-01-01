//! Independent still-image export and hover previews. No playback transport mutation.
use std::{collections::VecDeque,ffi::c_void, fs::{self,File,OpenOptions}, io::{BufWriter,Write}, path::{Path,PathBuf}, sync::{Arc,Mutex,OnceLock,Weak,atomic::{AtomicBool,AtomicI32,AtomicU64,Ordering}}, thread, time::{SystemTime,UNIX_EPOCH}};
use image::{ImageEncoder,ExtendedColorType};
use crate::decode::{Cancel,Decoder,Frame,TrackKind};
use crate::video::Video;
#[path="stills_text.rs"] mod text;
#[path="stills_overlay.rs"] mod overlay;
#[path="stills_decode.rs"] mod decode_subtitles;

unsafe extern "C" {
    fn redux_stills_validate(rows:i32,cols:i32,width:i32,quality:i32,compression:i32,format:i32)->i32;
    fn redux_stills_target(duration:i64,index:i64,count:i64)->i64;
    fn redux_stills_frame_choice(timestamp:i64,target:i64,have_previous:u32)->u32;
    fn redux_stills_geometry(width:u32,rows:u32,cols:u32,sw:u32,sh:u32,out:*mut u32,len:usize)->u32;
    fn redux_stills_background(dst:*mut u8,len:usize,w:u32,h:u32)->u32;
    fn redux_stills_blit(src:*const u8,sl:usize,sw:u32,sh:u32,dst:*mut u8,dl:usize,dw:u32,dh:u32,x:u32,y:u32,w:u32,h:u32)->u32;
    fn redux_stills_fit(sw:u32,sh:u32,dw:u32,dh:u32,out:*mut u32,len:usize)->u32;
    fn redux_stills_aspect(w:u32,h:u32,num:u32,den:u32,rotation:u32,out:*mut u32,len:usize)->u32;
    fn redux_stills_rgb(src:*const u8,sl:usize,dst:*mut u8,dl:usize,channels:u32)->u32;
}
#[link(name="kernel32")]
unsafe extern "system" { fn MoveFileExW(from:*const u16,to:*const u16,flags:u32)->i32; }
const COMPLETE:i32=32767;
const MAX_BYTES:usize=128*1024*1024;
static NONCE:AtomicU64=AtomicU64::new(0);
#[repr(C)]
#[derive(Clone,Copy,Debug,Default)]
pub struct ExportOptions { pub epoch:u64,pub sheet:i32,pub rows:i32,pub columns:i32,pub width:i32,pub quality:i32,pub compression:i32,pub format:i32,pub subtitles:i32,pub can_draw:i32 }
#[derive(Clone)]
struct Capture { source:String,generation:i64,duration:i64,position:i64,video:Video,video_track:Option<i32>,deinterlace:i32,shader_revision:u64,presented:Option<(u32,u32,Vec<u8>)>, captions:Vec<Option<Arc<overlay::Snapshot>>>, subtitle_config:Option<crate::subtitles::RenderSnapshot>, subtitle_delay:i64 }
fn capture(include_presented:bool)->Result<Capture,String> {
    let capture=crate::with_player(|p| {
        let source=p.source.clone();
        if source.is_empty(){return Err("Open a video before saving images.".to_owned())}
        Ok(Capture {source,generation:p.transport.state().generation,duration:p.transport.state().duration,position:p.transport.state().position,video:p.video.clone(),video_track:i32::try_from(p.transport.state().video).ok().filter(|n|*n>=0),deinterlace:crate::settings::output_value("video_deinterlace",0),shader_revision:crate::shaders::revision(),presented:if include_presented {p.presented.as_ref().map(|v|(v.width,v.height,v.bgra.clone()))} else {None},captions:Vec::new(),subtitle_config:None,subtitle_delay:0})
    })?;
    if !generation_is(capture.generation,&capture.source){return Err("The video is not ready or has changed.".into())}
    Ok(capture)
}
fn generation_is(generation:i64,source:&str)->bool { crate::with_source(|current,epoch|epoch==generation && current==source) }
fn write_text(ptr:*mut u16,cap:usize,text:&str) {
    if ptr.is_null() || cap==0{return} let chars:Vec<u16>=text.encode_utf16().take(cap-1).collect();
    unsafe { std::ptr::copy_nonoverlapping(chars.as_ptr(),ptr,chars.len()); *ptr.add(chars.len())=0; }
}
fn suggested(c:&Capture,sheet:bool)->PathBuf {
    let source=Path::new(&c.source);
    let parent=source.parent().filter(|p|!p.as_os_str().is_empty() && p.is_dir()).map(Path::to_path_buf).unwrap_or_else(||std::env::current_dir().unwrap_or_else(|_|PathBuf::from(".")));
    let stem=source.file_stem().and_then(|s|s.to_str()).filter(|s|!s.is_empty()).unwrap_or("snapshot");
    let stem:String=stem.chars().take(100).map(|c|if c.is_control() || "<>:\"/\\|?*".contains(c) {'_'} else {c}).collect();
    let stem=stem.trim_matches([' ', '.']);
    let stem=if stem.is_empty(){"snapshot"}else{stem};
    let time=SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
    let id=NONCE.fetch_add(1,Ordering::Relaxed);
    parent.join(format!("{stem}{}{time}_{id}.png",if sheet {"_thumbs_"} else {"_"}))
}
fn default_options(c:&Capture,sheet:bool)->ExportOptions { ExportOptions{epoch:c.generation as u64,sheet:sheet as i32,rows:4,columns:4,width:1024,quality:90,compression:6,format:2,subtitles:0,can_draw:1} }
fn validate(opts:ExportOptions,path:&Path,c:&Capture)->Result<(),String> {
    if opts.epoch!=c.generation as u64 {return Err("The video changed before export.".into())}
    if c.video_track.is_none(){return Err("No video track is selected.".into())}
    if opts.sheet!=0 && opts.sheet!=1 {return Err("Invalid export type.".into())}
    if opts.sheet!=0 && c.duration<=0 {return Err("The video has no known duration.".into())}
    if unsafe{redux_stills_validate(opts.rows,opts.columns,opts.width,opts.quality,opts.compression,opts.format)}!=1 {return Err("Invalid image export settings.".into())}
    if opts.subtitles!=0 && opts.subtitles!=1 {return Err("Invalid subtitle option.".into())}
    let ext=match opts.format {0=>"bmp",1=>"jpg",_=>"png"};
    if !path.extension().and_then(|e|e.to_str()).is_some_and(|e|e.eq_ignore_ascii_case(ext)) {return Err("Image extension does not match the selected format.".into())}
    if path.file_name().is_none() {return Err("Invalid output path.".into())}
    Ok(())
}
// Compare file identities as well as canonical names so aliases and hard links cannot
// cause an export to replace the media being decoded.
#[repr(C)]
struct FileInfo { attributes:u32,created:[u32;2],accessed:[u32;2],written:[u32;2],volume:u32,size_high:u32,size_low:u32,links:u32,index_high:u32,index_low:u32 }
#[link(name="kernel32")]
unsafe extern "system" { fn GetFileInformationByHandle(file:*mut c_void,info:*mut FileInfo)->i32; }
fn file_identity(path:&Path)->Option<(u32,u64)> {
    use std::os::windows::io::AsRawHandle;
    let f=File::open(path).ok()?;
    let mut info=std::mem::MaybeUninit::<FileInfo>::uninit();
    if unsafe{GetFileInformationByHandle(f.as_raw_handle(),info.as_mut_ptr())}==0{return None}
    let info=unsafe{info.assume_init()};Some((info.volume,(u64::from(info.index_high)<<32)|u64::from(info.index_low)))
}
fn reject_source_destination(source:&str,path:&Path)->Result<(),String>{
    let src=Path::new(source);
    if let (Ok(a),Ok(b))=(fs::canonicalize(src),fs::canonicalize(path)) {
        if a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy()) {return Err("The destination is the currently open media file.".into())}
    }
    if let (Some(a),Some(b))=(file_identity(src),file_identity(path)) {
        if a==b{return Err("The destination is the currently open media file.".into())}
    }
    Ok(())
}
struct Shared { progress:AtomicI32,error:Mutex<String>,stop:AtomicBool,cancel:Cancel,commit:Mutex<()> }
impl Shared { fn cancelled(&self)->bool{self.stop.load(Ordering::Acquire)} fn cancel(&self){let _guard=self.commit.lock().unwrap_or_else(|e|e.into_inner());self.stop.store(true,Ordering::Release);self.cancel.cancel();} }
struct Job {shared:Arc<Shared>,cancel_on_drop:bool}
impl Drop for Job {fn drop(&mut self){if self.cancel_on_drop {self.shared.cancel();}}}
static ACTIVE:OnceLock<Mutex<Option<Weak<Shared>>>>=OnceLock::new();
fn active()->&'static Mutex<Option<Weak<Shared>>>{ACTIVE.get_or_init(||Mutex::new(None))}
fn begin(opts:ExportOptions,path:PathBuf,replace:bool,mut c:Capture)->Result<Job,String> {
    validate(opts,&path,&c)?;
    if opts.subtitles!=0 {
        let (config,delay)=subtitle_config(&c)?;
        if config.stream().is_some() && (opts.sheet!=0 || c.presented.is_none()) {
            c.subtitle_config=Some(config);c.subtitle_delay=delay;
        } else {
            let count=if opts.sheet==0 {1} else {i64::from(opts.rows)*i64::from(opts.columns)};
            let times:Vec<i64>=(1..=count).map(|i|if opts.sheet==0 {c.position}else{unsafe{redux_stills_target(c.duration,i,count)}}).collect();
            c.captions=capture_overlays(&c,&times)?;
        }
    }
    reject_source_destination(&c.source,&path)?;
    if !replace && path.exists(){return Err("The destination already exists.".into())}
    let mut slot=active().lock().map_err(|_|"Export state unavailable")?;
    if slot.as_ref().and_then(Weak::upgrade).is_some(){return Err("An export is already in progress.".into())}
    let shared=Arc::new(Shared{progress:AtomicI32::new(0),error:Mutex::new(String::new()),stop:AtomicBool::new(false),cancel:Cancel::default(),commit:Mutex::new(())});
    *slot=Some(Arc::downgrade(&shared));
    let worker=shared.clone();
    thread::Builder::new().name("blood-stills-export".into()).spawn(move||{
        let result=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||{let _blood=crate::BloodThread::enter()?;export(&worker,opts,&path,replace,&c)})).unwrap_or_else(|_|Err("Image export failed unexpectedly.".into()));
        match result {Ok(())=>worker.progress.store(COMPLETE,Ordering::Release),Err(e)=>{if let Ok(mut text)=worker.error.lock(){*text=e;} worker.progress.store(-2,Ordering::Release);}}
    }).map_err(|e|format!("Could not start export: {e}"))?;
    Ok(Job{shared,cancel_on_drop:true})
}
fn subtitle_config(c:&Capture)->Result<(crate::subtitles::RenderSnapshot,i64),String>{
    crate::with_player(|p|{
        if p.transport.state().generation!=c.generation || p.source!=c.source {return Err("The video changed before capturing subtitle settings.".into())}
        let config=p.subtitles.render_snapshot();
        if let Some(stream)=config.stream() {
            if let Some(track)=p.metadata.as_ref().and_then(|m|m.tracks.iter().find(|t|t.kind==TrackKind::Subtitle && t.stream_index==stream)) {
                if !decode_subtitles::supported(&track.codec){return Err(format!("Embedded subtitle format {} is not supported.",track.codec))}
            }
        }
        Ok((config,i64::from(p.subtitles.delay_ms())))
    })
}
fn capture_overlays(c:&Capture,times:&[i64])->Result<Vec<Option<Arc<overlay::Snapshot>>>,String>{
    crate::with_player(|p|{
        if p.transport.state().generation!=c.generation || p.source!=c.source {return Err("The video changed before capturing subtitles.".into())}
        let (mut w,mut h)=c.presented.as_ref().map(|f|(f.0,f.1)).or_else(||p.metadata.as_ref().map(|m|(m.width,m.height))).unwrap_or((0,0));
        if c.video.rotation==90 || c.video.rotation==270 {std::mem::swap(&mut w,&mut h)}
        overlay::capture(&p.subtitles,w,h,times)
    })
}
fn checked_len(w:u32,h:u32)->Result<usize,String>{let n=(w as usize).checked_mul(h as usize).and_then(|n|n.checked_mul(4)).ok_or("Image is too large.")?;if n==0||n>MAX_BYTES{Err("Image is too large.".into())}else{Ok(n)}}
fn check(shared:&Shared,c:&Capture)->Result<(),String>{if shared.cancelled(){Err("Export cancelled.".into())}else if !generation_is(c.generation,&c.source){Err("The video changed during export.".into())}else{Ok(())}}
fn open_decoder(source:&str,cancel:&Cancel,video:Option<i32>,deinterlace:i32)->Result<Decoder,String>{let mut d=Decoder::open_media(source,cancel,false)?;d.deinterlace=deinterlace;d.select_track(TrackKind::Video,video)?;d.select_track(TrackKind::Audio,None)?;d.select_track(TrackKind::Subtitle,None)?;Ok(d)}
fn frame_at(decoder:&mut Decoder,ms:i64)->Result<(u32,u32,Vec<u8>),String>{
    decoder.seek(ms.max(0))?;
    let mut last=None;
    while let Some(frame)=decoder.next_frame()? {if let Frame::Video{timestamp_ms,width,height,bgra}=frame {
        checked_len(width,height)?;
        match unsafe{redux_stills_frame_choice(timestamp_ms,ms,last.is_some() as u32)} {
            0=>last=Some((width,height,bgra)),
            1=>return Ok(last.unwrap()),
            _=>return Ok((width,height,bgra)),
        }
    }}
    last.ok_or_else(||"No video frame was available at the requested time.".into())
}
fn transform(c:&Capture,frame:(u32,u32,Vec<u8>))->Result<(u32,u32,Vec<u8>),String>{
    if crate::shaders::revision()!=c.shader_revision{return Err("Shader settings changed while preparing the image.".into())}
    let mut f=c.video.transform(frame.0,frame.1,&frame.2)?;
    crate::shaders::process(f.0,f.1,&mut f.2)?;
    if crate::shaders::revision()!=c.shader_revision{return Err("Shader settings changed while preparing the image.".into())}
    Ok(f)
}
fn aspect(w:u32,h:u32,sar:Option<(u32,u32)>,rotation:u32)->Result<(u32,u32),String>{
    let (num,den)=sar.unwrap_or((1,1));let mut out=[0u32;2];
    if unsafe{redux_stills_aspect(w,h,num,den,rotation,out.as_mut_ptr(),2)}!=1{return Err("Invalid image aspect ratio.".into())}Ok((out[0],out[1]))
}
fn preview_pixels(frame:(u32,u32,Vec<u8>),sar:Option<(u32,u32)>,rotation:u32)->Result<Vec<u8>,String>{
    let (w,h,pixels)=frame;let mut rect=[0u32;4];let (aw,ah)=aspect(w,h,sar,rotation)?;
    if unsafe{redux_stills_fit(aw,ah,320,180,rect.as_mut_ptr(),4)}!=1{return Err("Invalid preview frame.".into())}
    let mut output=vec![0;320*180*4];
    if unsafe{redux_stills_blit(pixels.as_ptr(),pixels.len(),w,h,output.as_mut_ptr(),output.len(),320,180,rect[0],rect[1],rect[2],rect[3])}!=1{return Err("Could not resize preview.".into())}
    Ok(output)
}
fn export(shared:&Shared,opts:ExportOptions,path:&Path,replace:bool,c:&Capture)->Result<(),String>{
    check(shared,c)?;
    if opts.sheet==0 {
        let raw=if let Some(f)=c.presented.clone(){f}else{let mut decoder=open_decoder(&c.source,&shared.cancel,c.video_track,c.deinterlace)?;frame_at(&mut decoder,c.position)?};
        let mut frame=transform(c,raw)?;
        if opts.subtitles!=0 {
            if let Some(config)=c.subtitle_config.clone() {let mut subs=decode_subtitles::Reader::new(&c.source,&shared.cancel,config,c.subtitle_delay)?;subs.overlay(c.position,frame.0,frame.1,&mut frame.2)?;}
            else if let Some(layer)=&c.captions[0] {layer.apply(frame.0,frame.1,&mut frame.2)?;}
        }
        check(shared,c)?;return save(shared,c,path,replace,opts,frame.0,frame.1,&frame.2)
    }
    let mut decoder=open_decoder(&c.source,&shared.cancel,c.video_track,c.deinterlace)?;
    let mut subs=c.subtitle_config.clone().map(|config|decode_subtitles::Reader::new(&c.source,&shared.cancel,config,c.subtitle_delay)).transpose()?;
    let sar=decoder.metadata().sample_aspect_ratio;
    let count=i64::from(opts.rows)*i64::from(opts.columns);
    let first_ms=unsafe{redux_stills_target(c.duration,1,count)};
    let first=transform(c,frame_at(&mut decoder,first_ms)?)?;
    check(shared,c)?;
    let mut geo=[0u32;3];let (aw,ah)=aspect(first.0,first.1,sar,c.video.rotation)?;
    if unsafe{redux_stills_geometry(opts.width as u32,opts.rows as u32,opts.columns as u32,aw,ah,geo.as_mut_ptr(),3)}!=1 {return Err("Thumbnail sheet dimensions are too large.".into())}
    let dw=opts.width as u32; let dh=geo[2];let mut sheet=vec![0;checked_len(dw,dh)?];
    if unsafe{redux_stills_background(sheet.as_mut_ptr(),sheet.len(),dw,dh)}!=1{return Err("Could not create thumbnail sheet.".into())}
    let name=Path::new(&c.source).file_name().and_then(|s|s.to_str()).unwrap_or("VIDEO");
    let seconds=c.duration.max(0)/1000;
    let size=fs::metadata(&c.source).ok().map(|m|format!("{} bytes",m.len())).unwrap_or_default();
    let details=format!("{}\n{}\n{} x {}\n{:02}:{:02}:{:02}",name,size,first.0,first.1,seconds/3600,(seconds/60)%60,seconds%60);
    text::draw(&mut sheet,dw,dh,0,[0;4],&details)?;
    text::draw(&mut sheet,dw,dh,1,[0;4],if dw>=550{"MPC-BE"}else{"MPC"})?;
    shared.progress.store(1,Ordering::Release);
    for i in 1..=count {
        check(shared,c)?;
        let ms=unsafe{redux_stills_target(c.duration,i,count)};
        let mut frame=if i==1 {first.clone()}else{transform(c,frame_at(&mut decoder,ms)?)?};
        if opts.subtitles!=0 {
            if let Some(subs)=subs.as_mut(){subs.overlay(ms,frame.0,frame.1,&mut frame.2)?;}
            else if let Some(layer)=&c.captions[(i-1) as usize] {layer.apply(frame.0,frame.1,&mut frame.2)?;}
        }
        check(shared,c)?;
        let x=10+((i-1) as u32%opts.columns as u32)*(geo[0]+10);
        let y=80+((i-1) as u32/opts.columns as u32)*(geo[1]+10);
        if unsafe{redux_stills_blit(frame.2.as_ptr(),frame.2.len(),frame.0,frame.1,sheet.as_mut_ptr(),sheet.len(),dw,dh,x,y,geo[0],geo[1])}!=1{return Err("Could not draw thumbnail.".into())}
        let seconds=ms/1000;let stamp=format!("{:02}:{:02}:{:02}",seconds/3600,(seconds/60)%60,seconds%60);
        text::draw(&mut sheet,dw,dh,2,[x,y,geo[0],geo[1]],&stamp)?;
        shared.progress.store(i as i32+1,Ordering::Release);
    }
    check(shared,c)?;save(shared,c,path,replace,opts,dw,dh,&sheet)
}
struct TempFile {path:PathBuf,keep:bool}
impl Drop for TempFile {fn drop(&mut self){if !self.keep {let _=fs::remove_file(&self.path);}}}
fn temporary(path:&Path)->Result<(TempFile,File),String>{
    let dir=path.parent().filter(|p|!p.as_os_str().is_empty()).unwrap_or_else(||Path::new("."));
    for _ in 0..64 {
        let nonce=NONCE.fetch_add(1,Ordering::Relaxed); let name=format!(".mpc-stills-{}-{nonce}.tmp",std::process::id());let p=dir.join(name);
        match OpenOptions::new().write(true).create_new(true).open(&p) {Ok(f)=>return Ok((TempFile{path:p,keep:false},f)),Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>continue,Err(e)=>return Err(format!("Could not create image file: {e}"))}
    }
    Err("Could not allocate a unique image file.".into())
}
fn move_file(src:&Path,dst:&Path,replace:bool)->Result<(),String>{
    use std::os::windows::ffi::OsStrExt;
    let from:Vec<u16>=src.as_os_str().encode_wide().chain([0]).collect();let to:Vec<u16>=dst.as_os_str().encode_wide().chain([0]).collect();
    let flags=if replace{0x1|0x8}else{0x8};
    if unsafe{MoveFileExW(from.as_ptr(),to.as_ptr(),flags)}==0 {return Err(format!("Could not commit image: {}",std::io::Error::last_os_error()))} Ok(())
}
fn save(shared:&Shared,c:&Capture,path:&Path,replace:bool,opts:ExportOptions,w:u32,h:u32,bgra:&[u8])->Result<(),String>{
    if bgra.len()!=checked_len(w,h)? {return Err("Invalid image buffer.".into())}
    let channels=if opts.format==1 {3}else{4};
    let len=(w as usize).checked_mul(h as usize).and_then(|n|n.checked_mul(channels)).ok_or("Image is too large.")?;
    let mut rgb=vec![0u8;len];
    if unsafe{redux_stills_rgb(bgra.as_ptr(),bgra.len(),rgb.as_mut_ptr(),rgb.len(),channels as u32)}!=1{return Err("Image conversion failed.".into())}
    check(shared,c)?;
    let (mut temp,file)=temporary(path)?;let mut writer=BufWriter::new(file);
    match opts.format {
        0=>image::codecs::bmp::BmpEncoder::new(&mut writer).write_image(&rgb,w,h,ExtendedColorType::Rgba8),
        1=>image::codecs::jpeg::JpegEncoder::new_with_quality(&mut writer,opts.quality as u8).write_image(&rgb,w,h,ExtendedColorType::Rgb8),
        2=>{
            use image::codecs::png::{CompressionType,FilterType,PngEncoder};
            let level=CompressionType::Level(opts.compression as u8);
            PngEncoder::new_with_quality(&mut writer,level,FilterType::Adaptive).write_image(&rgb,w,h,ExtendedColorType::Rgba8)
        },
        _=>return Err("Invalid image format.".into())
    }.map_err(|e|format!("Could not encode image: {e}"))?;
    writer.flush().map_err(|e|format!("Could not flush image: {e}"))?;
    writer.get_ref().sync_all().map_err(|e|format!("Could not sync image: {e}"))?;drop(writer);
    let _commit=shared.commit.lock().map_err(|_|"Export state unavailable")?;
    // Source lock makes the generation check and commit one indivisible operation
    // relative to playback source changes; no player mutation is performed here.
    crate::with_source(|source,generation|{
        if shared.cancelled(){return Err("Export cancelled.".into())}
        if generation!=c.generation || source!=c.source{return Err("The video changed during export.".into())}
        reject_source_destination(source,path)?;
        move_file(&temp.path,path,replace)
    })?;
    temp.keep=true;Ok(())
}

#[derive(Clone,PartialEq,Eq)]
struct PreviewKey {generation:i64,source:String,video:Option<i32>,deinterlace:i32,ms:i64}
struct CachedFrame {key:PreviewKey,frame:(u32,u32,Vec<u8>),sar:Option<(u32,u32)>}
struct Preview {serial:u64,cancel:Option<Cancel>,frame:Option<Vec<u8>>,generation:i64,source:String,cache:VecDeque<CachedFrame>,cache_bytes:usize}
static PREVIEW:OnceLock<Mutex<Preview>>=OnceLock::new();
fn previews()->&'static Mutex<Preview>{PREVIEW.get_or_init(||Mutex::new(Preview{serial:0,cancel:None,frame:None,generation:0,source:String::new(),cache:VecDeque::new(),cache_bytes:0}))}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_export_defaults(sheet:i32,opts:*mut ExportOptions,text:*mut u16,cap:usize)->i32 {
    if opts.is_null(){write_text(text,cap,"Invalid export options.");return 0}
    match capture(false){Ok(c)=>{
        if sheet!=0 && c.duration<=0 {write_text(text,cap,"The video has no known duration.");return 0}
        unsafe{*opts=default_options(&c,sheet!=0)};write_text(text,cap,&suggested(&c,sheet!=0).to_string_lossy());1
    },Err(e)=>{write_text(text,cap,&e);0}}
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_export_begin(opts:*const ExportOptions,path:*const u16,replace:i32,error:*mut u16,cap:usize)->*mut c_void {
    if opts.is_null()||path.is_null(){write_text(error,cap,"Invalid export arguments.");return std::ptr::null_mut()}
    let o=unsafe{*opts};let path=PathBuf::from(unsafe{crate::wide_string(path)});
    let result=capture(o.sheet==0).and_then(|c|begin(o,path,replace!=0,c));
    match result{Ok(job)=>Box::into_raw(Box::new(job)).cast(),Err(e)=>{write_text(error,cap,&e);std::ptr::null_mut()}}
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_export_poll(job:*mut c_void,error:*mut u16,cap:usize)->i32 {
    if job.is_null(){write_text(error,cap,"Invalid export job.");return -2}
    let shared=&unsafe{&*job.cast::<Job>()}.shared;
    let progress=shared.progress.load(Ordering::Acquire);
    if progress<0 {let msg=shared.error.lock().map(|e|e.clone()).unwrap_or_else(|_|"Image export failed.".into());write_text(error,cap,&msg);}
    progress
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_export_close(job:*mut c_void){if !job.is_null(){drop(unsafe{Box::from_raw(job.cast::<Job>())});}}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_end_preview(){if let Ok(mut p)=previews().lock(){if let Some(c)=p.cancel.take(){c.cancel()}p.serial=p.serial.wrapping_add(1);p.frame=None;}}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_preview_seek(ms:i64)->i32 {
    if !crate::with_player(|p| crate::host::preview_available(p)) { mpc_end_preview(); return 0 }
    let Ok(c)=capture(false)else{return 0};
    if ms<0 || c.duration<=0 || ms>c.duration || c.video_track.is_none(){return 0}
    let (config,delay)=match subtitle_config(&c){Ok(value)=>value,Err(error)=>{crate::set_error(&error);return 0}};
    let (config,caption)=if config.stream().is_some(){(Some(config),None)}else{
        match capture_overlays(&c,&[ms]) {Ok(mut snapshots)=>(None,snapshots.pop().unwrap()),Err(error)=>{crate::set_error(&error);return 0}}
    };
    let cancel=Cancel::default();
    let key=PreviewKey{generation:c.generation,source:c.source.clone(),video:c.video_track,deinterlace:c.deinterlace,ms};
    let (serial,cached)={let Ok(mut p)=previews().lock()else{return 0};
        if let Some(old)=p.cancel.take(){old.cancel()}
        p.serial=p.serial.wrapping_add(1);p.cancel=Some(cancel.clone());p.frame=None;p.generation=c.generation;p.source=c.source.clone();
        if p.cache.front().is_some_and(|v|v.key.generation!=c.generation || v.key.source!=c.source){p.cache.clear();p.cache_bytes=0;}
        let cached=p.cache.iter().position(|entry|entry.key==key).and_then(|i|p.cache.remove(i));
        if let Some(ref entry)=cached {p.cache_bytes-=entry.frame.2.len();}
        (p.serial,cached)
    };
    let spawn=thread::Builder::new().name("blood-stills-preview".into()).spawn(move||{
        let result=(||{
            let _blood=crate::BloodThread::enter()?;
            let entry=if let Some(entry)=cached {entry}else{let mut d=open_decoder(&c.source,&cancel,c.video_track,c.deinterlace)?;let sar=d.metadata().sample_aspect_ratio;CachedFrame{key,frame:frame_at(&mut d,ms)?,sar}};
            let mut frame=transform(&c,entry.frame.clone())?;
            if let Some(config)=config {let mut subs=decode_subtitles::Reader::new(&c.source,&cancel,config,delay)?;subs.overlay(ms,frame.0,frame.1,&mut frame.2)?;}
            else if let Some(layer)=caption {layer.apply(frame.0,frame.1,&mut frame.2)?;}
            let pixels=preview_pixels(frame,entry.sar,c.video.rotation)?;
            Ok::<_,String>((entry,pixels))
        })();
        if !generation_is(c.generation,&c.source){return}
        if let Ok(mut p)=previews().lock(){if p.serial==serial && p.generation==c.generation && p.source==c.source {
            p.cancel=None;
            if let Ok((entry,pixels))=result {
                const CACHE_LIMIT:usize=32*1024*1024;
                let n=entry.frame.2.len();
                if n<=CACHE_LIMIT {while p.cache_bytes+n>CACHE_LIMIT || p.cache.len()>=8 {if let Some(old)=p.cache.pop_front(){p.cache_bytes-=old.frame.2.len()}else{break}}p.cache_bytes+=n;p.cache.push_back(entry);}
                p.frame=Some(pixels);
            }
        }}
    });
    if spawn.is_err(){mpc_end_preview();return 0}1
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_preview_frame(out:*mut u8,size:usize)->i32 {
    if out.is_null()||size<320*180*4{return 0}
    if !crate::with_player(|p| crate::host::preview_available(p)) { mpc_end_preview(); return 0 }
    let Ok(c)=capture(false)else{return 0};
    let Ok(p)=previews().lock()else{return 0};
    let Some(frame)=p.frame.as_ref().filter(|_|p.generation==c.generation && p.source==c.source)else{return 0};
    unsafe{std::ptr::copy_nonoverlapping(frame.as_ptr(),out,frame.len())};1
}
/// Start an asynchronous unique PNG snapshot; errors are reported through the player error channel.
pub fn snapshot_default()->bool {
    let result=(||{let c=capture(true)?;let o=default_options(&c,false);let path=suggested(&c,false);begin(o,path,false,c)})();
    match result {Ok(mut job)=>{job.cancel_on_drop=false;drop(job);true},Err(e)=>{crate::set_error(&e);false}}
}
/// Cancel outstanding exports and previews. Workers own no player transport state.
pub fn shutdown(){if let Ok(slot)=active().lock(){if let Some(s)=slot.as_ref().and_then(Weak::upgrade){s.cancel()}}mpc_end_preview();if let Ok(mut p)=previews().lock(){p.cache.clear();p.cache_bytes=0;}}









#[cfg(test)] mod compositor_stills_tests {
    use super::*;
    #[test] fn preview_uses_same_caption_pixels_as_snapshot_when_unscaled() {
        let style=crate::subtitles::SubtitleRenderStyle{face:"Arial".into(),size:24.0,color:0x00ff00,opacity:180};
        let mut frame=[12,30,45,255].repeat(320*180);
        crate::compositor::overlay(320,180,&mut frame,"字幕 Hello",&style).unwrap();
        let preview=preview_pixels((320,180,frame.clone()),None,0).unwrap();
        assert_eq!(preview,frame);
        assert!(preview.chunks_exact(4).any(|p|p[1]>30));
    }
}
#[cfg(test)] mod stills_path_tests {
    use super::*;
    #[test] fn source_path_and_hard_link_are_never_output() {
        let root=std::env::var_os("STILLS_ROOT").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let base=root.join(format!("redux-still-path-{}-{}",std::process::id(),NONCE.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir(&base).unwrap();let source=base.join("source.png");let alias=base.join("alias.png");
        fs::write(&source,b"source").unwrap();fs::hard_link(&source,&alias).unwrap();
        assert!(reject_source_destination(source.to_str().unwrap(),&source).is_err());
        assert!(reject_source_destination(source.to_str().unwrap(),&alias).is_err());
        assert!(reject_source_destination(source.to_str().unwrap(),&base.join("new.png")).is_ok());
        assert_eq!(fs::read(&source).unwrap(),b"source");fs::remove_file(alias).unwrap();fs::remove_file(source).unwrap();fs::remove_dir(base).unwrap();
    }
}
#[cfg(test)] mod stills_annotation_tests {
    use super::*;
    #[test] fn unicode_headers_and_time_labels_change_only_their_bounds() {
        let mut a=[220,220,220,255].repeat(320*180);let mut b=a.clone();
        text::draw(&mut a,320,180,0,[0;4],"Movie 世界\n1920 x 1080\n00:01:15").unwrap();
        text::draw(&mut b,320,180,0,[0;4],"Movie xx\n1920 x 1080\n00:01:15").unwrap();
        assert_ne!(a,b);assert_eq!(&a[(80*320*4)..],&b[(80*320*4)..]);
        let original=a.clone();text::draw(&mut a,320,180,2,[10,90,200,70],"00:12:34").unwrap();
        assert!(a.chunks_exact(4).zip(original.chunks_exact(4)).any(|(x,y)|x!=y));
        assert_eq!(&a[..(90*320*4)],&original[..(90*320*4)]);
    }
}


#[cfg(test)] mod stills_animation_tests {
    use super::*;
    use std::process::Command;
    #[test]
    #[ignore = "requires REDUX_TEST_FFMPEG"]
    fn variable_delay_gif_capture_and_preview_show_the_presented_frame() {
        let _blood=crate::BloodThread::enter().unwrap();
        let dir=tempfile::tempdir().unwrap();
        for (name,rgb) in [("red.ppm",[255,0,0]),("green.ppm",[0,255,0]),("blue.ppm",[0,0,255])] {
            let mut ppm=b"P6\n16 16\n255\n".to_vec();for _ in 0..256 {ppm.extend_from_slice(&rgb)}
            fs::write(dir.path().join(name),ppm).unwrap();
        }
        fs::write(dir.path().join("list.txt"),"file 'red.ppm'\nduration 0.20\nfile 'green.ppm'\nduration 0.80\nfile 'blue.ppm'\nduration 0.40\nfile 'blue.ppm'\n").unwrap();
        let output=Command::new(std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG"))
            .current_dir(dir.path()).args(["-nostdin","-loglevel","error","-f","concat","-safe","0","-i","list.txt","-vsync","vfr","-loop","0","-threads","1","-y","variable.gif"]).output().unwrap();
        assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
        let cancel=Cancel::default();let mut decoder=open_decoder(dir.path().join("variable.gif").to_str().unwrap(),&cancel,Some(0),0).unwrap();
        let mut actual=Vec::new();while let Some(frame)=decoder.next_frame().unwrap(){if let Frame::Video{timestamp_ms,..}=frame{actual.push(timestamp_ms)}}
        assert_eq!(actual,[0,200,1000,1400]);decoder.seek(0).unwrap();
        for (ms,channel) in [(0,2),(100,2),(199,2),(200,1),(500,1),(999,1),(1000,0),(1200,0)] {
            let frame=frame_at(&mut decoder,ms).unwrap();let p=&frame.2[..4];assert!(p[channel]>200 && p[(channel+1)%3]<50 && p[(channel+2)%3]<50,"{ms}ms: {p:?}");
            let preview=preview_pixels(frame,None,0).unwrap();let center=(90*320+160)*4;let p=&preview[center..center+4];assert!(p[channel]>200 && p[(channel+1)%3]<50 && p[(channel+2)%3]<50,"preview {ms}ms: {p:?}");
        }
        let output=Command::new(std::env::var_os("REDUX_TEST_FFMPEG").unwrap()).current_dir(dir.path()).args(["-nostdin","-loglevel","error","-i","red.ppm","-frames:v","1","-threads","1","-y","single.png"]).output().unwrap();
        assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
        let mut image=open_decoder(dir.path().join("single.png").to_str().unwrap(),&cancel,Some(0),0).unwrap();
        for time in [0,250] {let frame=frame_at(&mut image,time).unwrap();assert!(frame.2[2]>200 && frame.2[0]<50 && frame.2[1]<50,"still at {time}ms");}
    }
}
