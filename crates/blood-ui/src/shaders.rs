//! Shader ABI and isolated profile I/O.
#[path = "shader_gpu.rs"] pub(crate) mod shader_gpu;
use std::{collections::{BTreeMap,HashMap}, ffi::c_void, fs, io::{Read,Write}, path::{Path,PathBuf}, sync::{Arc, Mutex, OnceLock, atomic::{AtomicU64, Ordering}}};

unsafe extern "C" {
 fn redux_shaders_frame_valid(w:u32,h:u32,bytes:u64)->u32;
 fn redux_shaders_frame_plan(w:u32,h:u32,bytes:u64,vw:u32,vh:u32,scaler:u32,pre:u64,post:u64,out:*mut u64,out_len:usize)->u32;
 fn redux_shaders_prepared_action(present:u32,cached:u64,current:u64)->u32;
 fn redux_shaders_edit_match(stage:u32,dx:u32,label:*const u8,label_len:usize,name:*const u8,name_len:usize)->u32;
 fn redux_shaders_apply_frame(effects:*const u32,count:usize,pixels:*mut u8,len:usize,width:u32,height:u32)->u32;
 fn redux_shaders_translate_dx9(source:*const u8,len:usize,output:*mut u8,capacity:usize)->u64;
 fn redux_shaders_source_equal(a:*const u8,an:usize,b:*const u8,bn:usize)->u32;
 fn redux_shaders_source_normalize(source:*const u8,len:usize,out:*mut u8,capacity:usize)->u64;
 fn redux_shaders_catalog_lookup(src:*const u8,sn:usize,fields:*const u8,flen:usize,descriptors:*const u64,dlen:usize)->u32;
 fn redux_shaders_backend_plan(count:u64,status:u32)->u32;
 fn redux_shaders_execution_order(flags:u32,renderer:u32,output:*mut u32,out_len:usize)->u32;
 fn redux_shaders_valid_name(name:*const u8,len:usize)->u32;
 fn redux_shaders_stage_profile(stage:u32)->u32;
 fn redux_shaders_stage_active(stage:u32,flags:u32,renderer:u32)->u32;
 fn redux_shaders_snapshot_flags(flags:u32,renderer:u32,available:u32)->u32;
 fn redux_shaders_profile_accept(flags:u32,count:u64,bytes:u64)->u32;
 fn redux_shaders_profile_decode(data:*const u8,len:usize,out:*mut u64,out_len:usize)->u32;
 fn redux_shaders_profile_encode(flags:u32,counts:*const u64,counts_len:usize,fields:*const u8,fields_len:usize,descriptors:*const u64,descriptors_len:usize,out:*mut u8,out_len:usize)->u32;
 fn redux_shaders_selector_plan(op:i32,flags:i32,count:u64)->u32;
 fn redux_shaders_preview_plan(dx:i32,flags:u32)->u32;
 fn redux_shaders_source_priority(user:u32,bundled:u32)->u32;
 fn redux_shaders_resize(src:*const u8,src_len:usize,dst:*mut u8,dst_len:usize,sw:u32,sh:u32,dw:u32,dh:u32,mode:u32)->u32;
}
#[repr(C)]
pub struct ShaderEntry { stage:i32, label:*const u16, source:*const u16 }
type Receiver = unsafe extern "C" fn(*mut c_void, *const u16, usize);
#[derive(Clone, Default)]
struct Chain { stages:[Vec<(String,String)>;3], flags:i32 }
#[derive(Default)]
struct State { committed:Chain, active:Chain, prepared:Option<(u64,Arc<(Vec<String>,Vec<String>)>)>, load_error:Option<String> }
static STATE:OnceLock<Mutex<State>> = OnceLock::new();
static REV:AtomicU64 = AtomicU64::new(0);
#[cfg(test)] static TEST_LOCK:Mutex<()> = Mutex::new(());
fn state()-> &'static Mutex<State> {
    STATE.get_or_init(|| {
        let mut load_error=None;
        let c=match load_chain() {
            Some(c)=>match installed_root().and_then(|root|reconcile(&c,&crate::profile_dir(),&root)) {
                Ok(reconciled)=>reconciled,Err(e)=>{eprintln!("Could not reconcile shader sources: {e}");c}
            },
            None=>{let path=crate::profile_dir().join("shader-chains.bin");if fs::symlink_metadata(&path).is_ok(){let message=format!("Blood shader chain profile is corrupt, unavailable, or contains an unsupported enabled shader: {}",path.display());eprintln!("{message}");load_error=Some(message)}Chain::default()}
        };
        Mutex::new(State{active:c.clone(),committed:c,prepared:None,load_error})
    })
}
pub fn revision()->u64 { REV.load(Ordering::Acquire) }
fn changed() { REV.fetch_add(1,Ordering::Release); }
fn folder(dx:i32)->Result<PathBuf,String> { match dx { 9=>Ok(crate::profile_dir().join("Shaders")),11=>Ok(crate::profile_dir().join("Shaders11")),_=>Err("Unsupported shader profile.".into()) } }
fn valid_name(n:&str)->bool {unsafe{redux_shaders_valid_name(n.as_ptr(),n.len())==1}}
fn stage_profile(stage:usize)->Result<i32,String> {match unsafe{redux_shaders_stage_profile(stage as u32)} {9=>Ok(9),11=>Ok(11),_=>Err("Invalid shader stage.".into())}}
fn stage_active(stage:usize,flags:i32)->Result<bool,String> {match unsafe{redux_shaders_stage_active(stage as u32,flags as u32,11)} {0=>Ok(false),1=>Ok(true),_=>Err("Invalid shader stage or flags.".into())}}
fn file(dx:i32,n:&str)->Result<PathBuf,String> { if !valid_name(n) { return Err("Invalid shader name.".into()); } Ok(folder(dx)?.join(format!("{n}.hlsl"))) }
fn normalize(s:&str)->Result<String,String> {
    let mut out=vec![0u8;s.len()];let result=unsafe{redux_shaders_source_normalize(s.as_ptr(),s.len(),out.as_mut_ptr(),out.len())};
    if result==0 || result-1>out.len() as u64 {return Err("Shader source normalization failed.".into())}
    out.truncate((result-1) as usize);String::from_utf8(out).map_err(|_|"Shader source contains invalid UTF-8.".into())
}
fn stock(dx:i32,id:u32)->&'static [u8] { match (dx,id) {
(9,1)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Invert.hlsl"),
(9,2)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Grayscale.hlsl"),
(9,3)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/0-255 to 16-235.hlsl"),
(9,4)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/16-235 to 0-255.hlsl"),
(11,1)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders11/Invert.hlsl"),
(11,2)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders11/Grayscale.hlsl"),
(11,3)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders11/0-255 to 16-235.hlsl"),
(11,4)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders11/16-235 to 0-255.hlsl"),
(9,5)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Gamma.hlsl"),
(11,5)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders11/Gamma.hlsl"),
(11,6)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders11/Threshold.hlsl"),
(9,7)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Threshold.hlsl"),
(9,8)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/16-235 to 0-255 [SD].hlsl"),
(11,8)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders11/16-235 to 0-255 [SD].hlsl"),
(9,9)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Deinterlace (blend).hlsl"),
(11,9)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders11/Deinterlace (blend).hlsl"),
(9,10)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Sharpen.hlsl"),
(11,10)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders11/Sharpen.hlsl"),
(9,11)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Emboss.hlsl"),
(11,11)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders11/Emboss.hlsl"),
(9,12)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Letterbox.hlsl"),
(11,12)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders11/Letterbox.hlsl"),
(9,13)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Contour.hlsl"),
(11,13)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders11/Contour.hlsl"),
(9,14)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Nightvision.hlsl"),
(11,14)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders11/Nightvision.hlsl"),
(9,15)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/BT.601 to BT.709 [HD].hlsl"),
(11,15)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders11/BT.601 to BT.709 [HD].hlsl"),
(9,16)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Procamp.hlsl"),
(11,16)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders11/Procamp.hlsl"),
(9,17)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Edge sharpen.hlsl"),
(11,17)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders11/Edge sharpen.hlsl"),
(9,18)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Denoise.hlsl"),
(11,18)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders11/Denoise.hlsl"),
(9,19)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Sharpen complex.hlsl"),
(11,19)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders11/Sharpen complex.hlsl"),
(9,20)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Sharpen complex 2.hlsl"),
(11,20)=>include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders11/Sharpen complex 2.hlsl"),_=>&[] } }
fn source_equal(a:&str,b:&[u8])->bool {unsafe{redux_shaders_source_equal(a.as_ptr(),a.len(),b.as_ptr(),b.len())==1}}
fn translate_dx9(source:&str)->Result<String,String> {
    if source.len()>4*1024*1024 {return Err("DX9 shader source is too large.".into())}
    let capacity=source.len().saturating_mul(2).saturating_add(1024).min(16*1024*1024);
    let mut output=vec![0u8;capacity];let mut result=unsafe{redux_shaders_translate_dx9(source.as_ptr(),source.len(),output.as_mut_ptr(),output.len())};
    if result==0 {return Err("Unsupported DX9 shader syntax or sampler declaration.".into())}
    let needed=usize::try_from(result-1).map_err(|_|"DX9 translation is too large.")?;
    if needed>output.len() {if needed>16*1024*1024{return Err("DX9 translation is too large.".into())}output.resize(needed,0);result=unsafe{redux_shaders_translate_dx9(source.as_ptr(),source.len(),output.as_mut_ptr(),output.len())};if result!=needed as u64+1 {return Err("DX9 shader translation failed.".into())}}
    output.truncate(needed);String::from_utf8(output).map_err(|_|"DX9 shader translation produced invalid UTF-8.".into())
}
fn chain_sources(c:&Chain,stage:usize)->Result<Vec<String>,String> {
    if !stage_active(stage,c.flags)? {return Ok(Vec::new())}
    if stage_profile(stage)?==9 {c.stages[stage].iter().map(|(name,s)|translate_dx9(s).map_err(|e|format!("{name}: {e}"))).collect()}
    else {Ok(c.stages[stage].iter().map(|(_,s)|s.clone()).collect())}
}
fn prepared()->Result<Arc<(Vec<String>,Vec<String>)>,String> {
    let mut s=state().lock().unwrap_or_else(|e|e.into_inner());
    let current=revision();
    if let Some((cached,v))=&s.prepared {
        match unsafe{redux_shaders_prepared_action(1,*cached,current)} {1=>return Ok(v.clone()),0=>{},_=>return Err("Invalid prepared shader state.".into())}
    }
    let mut order=[0u32;2];let count=unsafe{redux_shaders_execution_order(s.active.flags as u32,11,order.as_mut_ptr(),order.len())};
    if count>2 {return Err("Invalid shader execution order.".into())}
    let mut pre=Vec::new();let mut post=Vec::new();for stage in &order[..count as usize] {match *stage {0=>pre=chain_sources(&s.active,0)?,2=>post=chain_sources(&s.active,2)?,_=>return Err("Unsupported shader execution stage.".into())}}
    let pair=Arc::new((pre,post));
    s.prepared=Some((current,pair.clone()));Ok(pair)
}
fn validate_chain(c:&Chain)->Result<(),String> { if c.stages.iter().any(|stage|stage.len()>1024) {return Err("Too many shaders.".into())} for stage in [0,2] {for ((name,_),src) in c.stages[stage].iter().zip(chain_sources(c,stage)?) {shader_gpu::validate(&src).map_err(|e|format!("{name}: {e}"))?;}} Ok(()) }
struct StockCatalog {fields:Vec<u8>,descriptors:Vec<u64>}
fn stock_catalog()->Result<&'static StockCatalog,String> {
    static CATALOG:OnceLock<Result<StockCatalog,String>>=OnceLock::new();
    CATALOG.get_or_init(|| {
        const NATIVE:[u32;19]=[1,2,3,4,5,6,8,9,10,11,12,13,14,15,16,17,18,19,20];
        const LEGACY:[u32;19]=[1,2,3,4,5,7,8,9,10,11,12,13,14,15,16,17,18,19,20];
        let mut catalog=StockCatalog{fields:Vec::new(),descriptors:Vec::new()};
        for (dx,ids) in [(11,&NATIVE),(9,&LEGACY)] {for &id in ids {
            let raw=stock(dx,id).iter().map(|&b|char::from(b)).collect::<String>();
            let source=if dx==9 {translate_dx9(&raw)?} else {raw};
            catalog.descriptors.extend_from_slice(&[catalog.fields.len() as u64,source.len() as u64,id as u64]);catalog.fields.extend_from_slice(source.as_bytes());
        }}Ok(catalog)
    }).as_ref().map_err(Clone::clone)
}
fn fallback_stage(width:u32,height:u32,sources:&[String],bgra:&mut [u8])->Result<(),String> {
    let catalog=stock_catalog()?;
    let effects:Vec<u32>=sources.iter().map(|source|unsafe{redux_shaders_catalog_lookup(source.as_ptr(),source.len(),catalog.fields.as_ptr(),catalog.fields.len(),catalog.descriptors.as_ptr(),catalog.descriptors.len())}).collect();
    if unsafe{redux_shaders_apply_frame(effects.as_ptr(),effects.len(),bgra.as_mut_ptr(),bgra.len(),width,height)}!=1 {return Err("Unsupported software shader chain or dimensions.".into())}Ok(())
}
fn apply_stage(width:u32,height:u32,bgra:&mut [u8],sources:&[String])->Result<(),String> {
    match unsafe{redux_shaders_backend_plan(sources.len() as u64,0)} {0=>return Ok(()),1=>{},_=>return Err("Invalid shader pass list.".into())}
    let gpu=shader_gpu::process(width,height,bgra,sources);let status=if gpu.is_ok(){1}else{2};
    match unsafe{redux_shaders_backend_plan(sources.len() as u64,status)} {2=>Ok(()),3=>fallback_stage(width,height,sources,bgra).map_err(|_|gpu.err().unwrap_or_else(||"Shader renderer failed.".into())),_=>Err("Invalid shader renderer state.".into())}
}
fn valid_frame(w:u32,h:u32,n:usize)->Result<(),String> {
    if unsafe{redux_shaders_frame_valid(w,h,n as u64)}!=1 {return Err("Invalid or oversized BGRA frame.".into())} Ok(())
}
fn apply_transactional<F>(bgra:&mut [u8],pre:&[String],post:&[String],mut apply:F)->Result<(),String>
where F:FnMut(&[String],&mut [u8])->Result<(),String> {
    if pre.is_empty() && post.is_empty() {return Ok(())}
    let mut working=bgra.to_vec();apply(pre,&mut working)?;apply(post,&mut working)?;bgra.copy_from_slice(&working);Ok(())
}
pub(crate) fn shutdown_gpu() { shader_gpu::shutdown(); }
pub fn process(width:u32,height:u32,bgra:&mut [u8])->Result<(),String> {
    valid_frame(width,height,bgra.len())?;
    let stages=prepared()?;let (pre,post)=(&stages.0,&stages.1);
    apply_transactional(bgra,pre,post,|sources,pixels|apply_stage(width,height,pixels,sources))
}
/// Applies pre-resize shaders, optional Blood scaling, then DX11 post shaders.
pub fn process_view(width:u32,height:u32,bgra:Vec<u8>,vw:u32,vh:u32)->Result<(u32,u32,Vec<u8>),String> {
    process_view_scaled(width,height,bgra,vw,vh,crate::settings::output_value("video_scaler",0))
}
fn process_view_scaled(width:u32,height:u32,mut bgra:Vec<u8>,vw:u32,vh:u32,scaler:i32)->Result<(u32,u32,Vec<u8>),String> {
    valid_frame(width,height,bgra.len())?;
    let scaler=u32::try_from(scaler).map_err(|_|"Unknown video scaler.")?;
    let stages=prepared()?; let (pre,post)=(&stages.0,&stages.1);
    let mut plan=[0u64;4];
    if unsafe{redux_shaders_frame_plan(width,height,bgra.len() as u64,vw,vh,scaler,pre.len() as u64,post.len() as u64,plan.as_mut_ptr(),plan.len())}!=1 {return Err("Invalid scaler or output dimensions.".into())}
    let (ow,oh,bytes)=(plan[0] as u32,plan[1] as u32,plan[2] as usize);
    if plan[3]&1 != 0 {apply_stage(width,height,&mut bgra,pre)?;}
    if plan[3]&2 != 0 {
        let mut resized=vec![0u8;bytes];
        if unsafe {redux_shaders_resize(bgra.as_ptr(),bgra.len(),resized.as_mut_ptr(),resized.len(),width,height,ow,oh,scaler)}!=1 {return Err("Blood resizer failed.".into())}
        bgra=resized;
    }
    if plan[3]&4 != 0 {apply_stage(ow,oh,&mut bgra,post)?;}Ok((ow,oh,bgra))
}
fn store_chain(c:&Chain)->Result<(),String> { store_chain_at(&crate::profile_dir(),c) }
fn store_chain_at(dir:&std::path::Path,c:&Chain)->Result<(),String> {
    fs::create_dir_all(dir).map_err(|e|e.to_string())?;
    let count=c.stages.iter().map(Vec::len).sum::<usize>();
    let mut required=20usize;for stage in &c.stages {for (name,src) in stage {required=required.checked_add(8).and_then(|v|v.checked_add(name.len())).and_then(|v|v.checked_add(src.len())).ok_or("Shader profile too large")?;}}
    if unsafe{redux_shaders_profile_accept(c.flags as u32,count as u64,required as u64)}!=1 {return Err("Invalid shader profile flags, count, or size.".into())}
    let counts=c.stages.each_ref().map(|stage|stage.len() as u64);let mut fields=Vec::new();let mut descriptors=Vec::with_capacity(count*4);
    for stage in &c.stages {for (name,source) in stage {for value in [name,source] {descriptors.push(fields.len() as u64);descriptors.push(value.len() as u64);fields.extend_from_slice(value.as_bytes());}}}
    let mut b=vec![0;required];
    if unsafe{redux_shaders_profile_encode(c.flags as u32,counts.as_ptr(),counts.len(),fields.as_ptr(),fields.len(),descriptors.as_ptr(),descriptors.len(),b.as_mut_ptr(),b.len())}!=1 {return Err("Blood rejected the shader profile fields.".into())}
    let path=dir.join("shader-chains.bin"); regular_file(&path)?;
    static SEQUENCE:AtomicU64=AtomicU64::new(0);
    let temp=dir.join(format!(".shader-chains-{}-{}.tmp",std::process::id(),SEQUENCE.fetch_add(1,Ordering::Relaxed)));
    {let mut f=fs::OpenOptions::new().write(true).create_new(true).open(&temp).map_err(|e|e.to_string())?;if let Err(e)=f.write_all(&b){let _=fs::remove_file(&temp);return Err(e.to_string())}}
    if let Err(e)=replace_file(&temp,&path){let _=fs::remove_file(&temp);return Err(e.to_string())} Ok(())
}
#[cfg(windows)]
fn replace_file(from:&std::path::Path,to:&std::path::Path)->std::io::Result<()> { use std::os::windows::ffi::OsStrExt; #[link(name="kernel32")] unsafe extern "system" { fn MoveFileExW(a:*const u16,b:*const u16,flags:u32)->i32; } let a:Vec<u16>=from.as_os_str().encode_wide().chain([0]).collect(); let b:Vec<u16>=to.as_os_str().encode_wide().chain([0]).collect(); if unsafe {MoveFileExW(a.as_ptr(),b.as_ptr(),9)}==0 {Err(std::io::Error::last_os_error())} else {Ok(())} }
#[cfg(not(windows))] fn replace_file(from:&std::path::Path,to:&std::path::Path)->std::io::Result<()> { fs::rename(from,to) }
fn load_chain()->Option<Chain> { load_chain_at(&crate::profile_dir()) }
fn load_chain_at(dir:&std::path::Path)->Option<Chain> {
    let path=dir.join("shader-chains.bin");if !regular_file(&path).ok()? {return None}
    let mut b=Vec::new();fs::File::open(path).ok()?.take(16*1024*1024+1).read_to_end(&mut b).ok()?;
    let mut decoded=vec![0u64;4+1024*4];
    if unsafe{redux_shaders_profile_decode(b.as_ptr(),b.len(),decoded.as_mut_ptr(),decoded.len())}!=1{return None}
    let mut c=Chain{flags:i32::try_from(decoded[0]).ok()?,..Default::default()};let mut item=0usize;
    for (stage,entries) in c.stages.iter_mut().enumerate() {for _ in 0..usize::try_from(decoded[1+stage]).ok()? {
        let get=|offset:u64,length:u64|->Option<String>{let start=usize::try_from(offset).ok()?;let end=start.checked_add(usize::try_from(length).ok()?)?;Some(std::str::from_utf8(b.get(start..end)?).ok()?.to_owned())};
        let d=4+item*4;entries.push((get(decoded[d],decoded[d+1])?,get(decoded[d+2],decoded[d+3])?));item+=1;
    }}
    if validate_chain(&c).is_err(){return None}Some(c)
}
unsafe fn reply(ctx:*mut c_void, cb:Receiver, text:&str) { let w:Vec<u16>=text.encode_utf16().collect(); unsafe {cb(ctx,w.as_ptr(),w.len())}; }
fn installed_root()->Result<PathBuf,String> { std::env::current_exe().map_err(|e|format!("Cannot locate executable: {e}"))?.parent().map(Path::to_path_buf).ok_or_else(||"Executable has no parent directory.".into()) }
fn subfolder(dx:i32)->Result<&'static str,String> {match dx {9=>Ok("Shaders"),11=>Ok("Shaders11"),_=>Err("Unsupported shader profile.".into())}}
#[cfg(windows)] fn is_reparse(m:&fs::Metadata)->bool { use std::os::windows::fs::MetadataExt; m.file_attributes() & 0x400 != 0 }
#[cfg(not(windows))] fn is_reparse(m:&fs::Metadata)->bool { m.file_type().is_symlink() }
fn regular_file(path:&Path)->Result<bool,String> {
    match fs::symlink_metadata(path) {
        Ok(m)=>{if is_reparse(&m) {return Err(format!("Shader path is a reparse point: {}",path.display()))} if !m.is_file(){return Err(format!("Shader path is not a regular file: {}",path.display()))} Ok(true)},
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(false), Err(e)=>Err(format!("Cannot inspect shader {}: {e}",path.display()))
    }
}
#[derive(Clone,PartialEq,Eq)]
struct SourceBaseline { user:Option<Vec<u8>>, bundled:Option<Vec<u8>> }
static OBSERVED:OnceLock<Mutex<HashMap<(i32,String),SourceBaseline>>>=OnceLock::new();
fn observations()-> &'static Mutex<HashMap<(i32,String),SourceBaseline>> {OBSERVED.get_or_init(||Mutex::new(HashMap::new()))}
fn read_side(root:&Path,sub:&str,name:&str)->Result<Option<Vec<u8>>,String> {
    let dir=root.join(sub);if !safe_dir(&dir,false)? {return Ok(None)}let path=dir.join(format!("{name}.hlsl"));if !regular_file(&path)? {return Ok(None)}
    let f=fs::File::open(&path).map_err(|e|format!("Cannot read shader {}: {e}",path.display()))?;let mut bytes=Vec::new();f.take(4*1024*1024+1).read_to_end(&mut bytes).map_err(|e|format!("Cannot read shader {}: {e}",path.display()))?;
    if bytes.len()>4*1024*1024 {return Err(format!("Shader {} is too large.",path.display()))}Ok(Some(bytes))
}
fn observe_at(profile:&Path,installed:&Path,dx:i32,name:&str)->Result<SourceBaseline,String> {
    if !valid_name(name){return Err("Invalid shader name.".into())}let sub=subfolder(dx)?;let user=read_side(profile,sub,name)?;let bundled=if user.is_none(){read_side(installed,sub,name)?}else{None};Ok(SourceBaseline{user,bundled})
}
fn observation_text(baseline:&SourceBaseline)->Result<Option<String>,String> {
    let choice=unsafe{redux_shaders_source_priority(baseline.user.is_some().into(),baseline.bundled.is_some().into())};
    let bytes=match choice {0=>return Ok(None),1=>baseline.user.as_ref(),2=>baseline.bundled.as_ref(),_=>return Err("Invalid shader source policy.".into())}.ok_or("Inconsistent shader source")?.clone();
    let text=match String::from_utf8(bytes) {Ok(s)=>s,Err(e)=>e.into_bytes().into_iter().map(char::from).collect()};Ok(Some(normalize(&text)?))
}
fn shader_source_at(profile:&Path,installed:&Path,dx:i32,n:&str)->Result<Option<String>,String> {observation_text(&observe_at(profile,installed,dx,n)?)}
fn read_shader(dx:i32,n:&str)->Result<String,String> { shader_source_at(&crate::profile_dir(),&installed_root()?,dx,n)?.ok_or_else(||format!("Cannot find {n}.hlsl.")) }
fn read_for_editor(dx:i32,n:&str)->Result<String,String> {let baseline=observe_at(&crate::profile_dir(),&installed_root()?,dx,n)?;let text=observation_text(&baseline)?.ok_or_else(||format!("Cannot find {n}.hlsl."))?;observations().lock().unwrap_or_else(|e|e.into_inner()).insert((dx,n.to_lowercase()),baseline);Ok(text)}

const CATALOG_MARKER:&[u8]=b"MPC-REDUX Blood shader catalog marker\n";
fn is_catalog_marker(path:&Path)->bool {regular_file(path).unwrap_or(false) && fs::metadata(path).is_ok_and(|m|m.len()==CATALOG_MARKER.len() as u64) && fs::read(path).ok().as_deref()==Some(CATALOG_MARKER)}
fn safe_dir(path:&Path,create:bool)->Result<bool,String> {
    match fs::symlink_metadata(path) {Ok(m)=>{if is_reparse(&m) || !m.is_dir(){return Err(format!("Unsafe shader directory: {}",path.display()))}Ok(true)},Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{if create {fs::create_dir(path).map_err(|e|e.to_string())?;Ok(true)}else{Ok(false)}},Err(e)=>Err(e.to_string())}
}
fn catalog_at(profile:&Path,installed:&Path,dx:i32)->Result<PathBuf,String> {
    let sub=subfolder(dx)?;fs::create_dir_all(profile).map_err(|e|e.to_string())?;
    let catalog=profile.join(".shader-catalog");safe_dir(&catalog,true)?;let dest=catalog.join(sub);safe_dir(&dest,true)?;
    let mut names=BTreeMap::<String,String>::new();
    for root in [installed,profile] {let dir=root.join(sub);if !safe_dir(&dir,false)? {continue} for entry in fs::read_dir(&dir).map_err(|e|e.to_string())? {let entry=entry.map_err(|e|e.to_string())?;let path=entry.path();let Some(filename)=path.file_name().and_then(|v|v.to_str()) else{continue};let Some((name,ext))=filename.rsplit_once('.') else{continue};if !ext.eq_ignore_ascii_case("hlsl") || !valid_name(name) || !regular_file(&path).unwrap_or(false) {continue} names.insert(name.to_lowercase(),name.to_owned());}}
    // Delete only marker files generated by this catalog, never arbitrary files.
    for entry in fs::read_dir(&dest).map_err(|e|e.to_string())? {let entry=entry.map_err(|e|e.to_string())?;let path=entry.path();let Some(name)=path.file_stem().and_then(|n|n.to_str()) else{continue};if path.extension().and_then(|x|x.to_str()).is_some_and(|x|x.eq_ignore_ascii_case("hlsl")) && !names.contains_key(&name.to_lowercase()) && is_catalog_marker(&path) {fs::remove_file(path).map_err(|e|e.to_string())?;}}
    for name in names.values() {let path=dest.join(format!("{name}.hlsl"));match fs::OpenOptions::new().write(true).create_new(true).open(&path) {Ok(mut f)=>f.write_all(CATALOG_MARKER).map_err(|e|e.to_string())?,Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>{if !is_catalog_marker(&path) {return Err(format!("Shader catalog contains an unmanaged file: {}",path.display()))}},Err(e)=>return Err(e.to_string())}}
    Ok(dest)
}
fn reconcile(c:&Chain,profile:&Path,installed:&Path)->Result<Chain,String> {
    let updated=c.clone();for stage in 0..3 {let dx=stage_profile(stage)?;for (name,source) in &updated.stages[stage] {if let Some(new)=shader_source_at(profile,installed,dx,name)? {if !source_equal(source,new.as_bytes()) {return Err(format!("Shader {name} changed externally; reopen and reapply the chain before using the new source."))}}}}validate_chain(&updated)?;Ok(updated)
}
/// Reloads committed configuration and reconciles external sources atomically.
pub fn restore()->Result<(),String> { restore_at(&crate::profile_dir(),&installed_root()?) }
fn restore_at(profile:&Path,installed:&Path)->Result<(),String> {
    let path=profile.join("shader-chains.bin");let mut s=state().lock().unwrap_or_else(|e|e.into_inner());
    let loaded=if regular_file(&path)? {load_chain_at(profile).ok_or("Invalid shader chain profile.")?}else{Chain::default()};
    let next=reconcile(&loaded,profile,installed)?;s.committed=next.clone();s.active=next;s.prepared=None;s.load_error=None;changed();Ok(())
}
/// Saves the committed chain; editor previews never become persistent here.
pub fn save()->Result<(),String> { save_at(&crate::profile_dir()) }
fn save_at(profile:&Path)->Result<(),String> { let s=state().lock().unwrap_or_else(|e|e.into_inner());if let Some(e)=&s.load_error{return Err(format!("Refusing to overwrite unreadable shader profile: {e}"))}store_chain_at(profile,&s.committed) }

fn save_shader_at(profile:&Path,dx:i32,name:&str,source:&str,replace:bool)->Result<(),String> {
    if !valid_name(name) {return Err("Invalid shader name.".into())}
    if source.len()>4*1024*1024 || source.contains('\0') {return Err("Invalid shader source size or null character.".into())}
    let sub=subfolder(dx)?;fs::create_dir_all(profile).map_err(|e|e.to_string())?;let dir=profile.join(sub);safe_dir(&dir,true)?;
    let observed=observations().lock().unwrap_or_else(|e|e.into_inner()).get(&(dx,name.to_lowercase())).cloned();
    if replace {if let Some(baseline)=observed {if observe_at(profile,&installed_root()?,dx,name)?!=baseline {return Err("Shader file changed externally since it was opened; reload before saving.".into())}}}
    let path=dir.join(format!("{name}.hlsl"));if regular_file(&path)? && !replace {return Err("Shader file already exists.".into())}
    let mut state=state().lock().unwrap_or_else(|e|e.into_inner());let mut candidate=state.committed.clone();let mut updated=false;
    for stage in 0..3 {for (label,code) in &mut candidate.stages[stage] {
        match unsafe{redux_shaders_edit_match(stage as u32,dx as u32,label.as_ptr(),label.len(),name.as_ptr(),name.len())} {
            1=>{*code=source.to_owned();updated=true},0=>{},_=>return Err("Invalid shader editing state.".into())
        }
    }}
    if updated {validate_chain(&candidate)?;}
    static NEXT:AtomicU64=AtomicU64::new(0);
    if replace {let temp=dir.join(format!(".shader-{}-{}.tmp",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));{let mut f=fs::OpenOptions::new().write(true).create_new(true).open(&temp).map_err(|e|e.to_string())?;if let Err(e)=f.write_all(source.as_bytes()){let _=fs::remove_file(&temp);return Err(e.to_string())}}if let Err(e)=replace_file(&temp,&path){let _=fs::remove_file(&temp);return Err(e.to_string())}}
    else {let mut f=fs::OpenOptions::new().write(true).create_new(true).open(&path).map_err(|e|e.to_string())?;if let Err(e)=f.write_all(source.as_bytes()){drop(f);let _=fs::remove_file(&path);return Err(e.to_string())}}
    observations().lock().unwrap_or_else(|e|e.into_inner()).remove(&(dx,name.to_lowercase()));
    state.committed=candidate.clone();state.active=candidate;state.prepared=None;changed();
    if updated {store_chain_at(profile,&state.committed).map_err(|e|format!("Shader source was saved, but the chain profile could not be saved: {e}"))?;}
    Ok(())
}

// Preview and commit always start with a fully validated candidate. The
// caller chooses the profile path so tests can remain entirely isolated.
fn install_chain_at(profile:&Path,c:Chain,commit:bool)->Result<(),String> {
    validate_chain(&c)?;let mut s=state().lock().unwrap_or_else(|e|e.into_inner());
    if commit {store_chain_at(profile,&c)?;s.committed=c.clone();s.load_error=None}
    s.active=c;s.prepared=None;changed();Ok(())
}
fn revert_preview_at(profile:&Path,installed:&Path)->Result<(),String> {
    let mut s=state().lock().unwrap_or_else(|e|e.into_inner());let candidate=reconcile(&s.committed,profile,installed);
    s.active=s.committed.clone();s.prepared=None;changed();
    match candidate {Ok(c)=>{s.committed=c.clone();s.active=c;Ok(())},Err(e)=>Err(e)}
}

#[unsafe(no_mangle)] pub extern "C" fn mpc_shader_mode()->i32 { 11 }
#[unsafe(no_mangle)] pub unsafe extern "C" fn mpc_shader_chains(op:i32,items:*const ShaderEntry,count:usize,flags:i32,ctx:*mut c_void,cb:Receiver)->i32 {
    let result=(||->Result<(i32,String),String> {
        let plan=unsafe{redux_shaders_selector_plan(op,flags,count as u64)};
        if plan==0 {return Err("Invalid shader chain operation or size.".into())}
        if plan&255==1 { let s=state().lock().unwrap_or_else(|e|e.into_inner()); let c=&s.committed; let lines=c.stages.iter().map(|v|v.iter().map(|(n,_)|format!("{n}|")).collect::<String>()).collect::<Vec<_>>().join("\n"); return Ok((unsafe{redux_shaders_snapshot_flags(c.flags as u32,11,1)} as i32,lines)); }
        if count>0 && items.is_null() {return Err("Invalid shader chain.".into())}
        let mut c=Chain{flags:((plan>>8)&3) as i32,..Default::default()}; let entries=if count==0 {&[][..]} else {unsafe{std::slice::from_raw_parts(items,count)}};
        for item in entries { let stage=usize::try_from(item.stage).map_err(|_|"Invalid shader stage")?; if stage>2 {return Err("Invalid shader stage.".into())} let n=unsafe{crate::wide_string(item.label)}; if !valid_name(&n) {return Err("Invalid shader name.".into())} let dx=stage_profile(stage)?; let src=if item.source.is_null(){read_shader(dx,&n)?}else{unsafe{crate::wide_string(item.source)}}; c.stages[stage].push((n,src)); }
        install_chain_at(&crate::profile_dir(),c,plan&255==3)?;Ok((11,String::new()))
    })(); match result {Ok((status,text))=>{unsafe{reply(ctx,cb,&text)};status},Err(e)=>{unsafe{reply(ctx,cb,&e)};-1}}
}
#[unsafe(no_mangle)] pub unsafe extern "C" fn mpc_shader(op:i32,dx:i32,name:*const u16,source:*const u16,ctx:*mut c_void,cb:Receiver)->i32 {
    let n=unsafe{crate::wide_string(name)}; let code=unsafe{crate::wide_string(source)};
    let result=(||->Result<(i32,String),String>{ match op {
        0=>Ok((0,catalog_at(&crate::profile_dir(),&installed_root()?,dx)?.to_string_lossy().into_owned())),
        1=>Ok((0,read_for_editor(dx,&n)?)),
        2=>{ let compiled=if dx==11 {code.clone()} else if dx==9 {translate_dx9(&code)?} else {return Err("Unsupported shader profile.".into())}; shader_gpu::validate(&compiled)?; let mut s=state().lock().unwrap_or_else(|e|e.into_inner()); let mut c=s.committed.clone();let plan=unsafe{redux_shaders_preview_plan(dx,c.flags as u32)};if plan==u32::MAX{return Err("Unsupported shader preview profile.".into())} c.flags=((plan>>8)&3) as i32;c.stages[(plan&255) as usize].push((n.clone(),code.clone()));s.active=c; s.prepared=None; changed(); Ok((1,"Compiled. Preview active on the player.".into())) },
        3|4=>{save_shader_at(&crate::profile_dir(),dx,&n,&code,op==3)?;Ok((0,String::new()))},
        5=>{revert_preview_at(&crate::profile_dir(),&installed_root()?)?;Ok((0,String::new()))},
        6=>{if dx==9 {return Ok((0,"sampler s0 : register(s0);\nfloat4 main(float2 tex : TEXCOORD0) : COLOR { return tex2D(s0, tex); }\n".into()))} if dx!=11 {return Err("Unsupported shader profile.".into())} Ok((0,"Texture2D tex : register(t0);
SamplerState samp : register(s0);
float4 main(float4 pos : SV_POSITION, float2 coord : TEXCOORD) : SV_Target { return tex.Sample(samp, coord); }
".into()))},
        7=>{let path=file(dx,&n)?;safe_dir(&folder(dx)?,false)?;if !regular_file(&path)? {return Err("Shader file does not exist.".into())}let mut s=state().lock().unwrap_or_else(|e|e.into_inner());if let Some(e)=&s.load_error{return Err(format!("Refusing deletion while the shader profile is unreadable: {e}"))}fs::remove_file(path).map_err(|e|e.to_string())?;let result=reconcile(&s.committed,&crate::profile_dir(),&installed_root()?);s.active=s.committed.clone();s.prepared=None;changed();let candidate=result.map_err(|e|format!("Shader was deleted, but the remaining chain could not be reloaded: {e}"))?;s.committed=candidate.clone();s.active=candidate;store_chain(&s.committed).map_err(|e|format!("Shader was deleted, but the chain profile could not be saved: {e}"))?;Ok((0,String::new()))},
        _=>Err("Unknown shader operation.".into())
    }})(); match result {Ok((status,text))=>{unsafe{reply(ctx,cb,&text)};status},Err(e)=>{unsafe{reply(ctx,cb,&e)};-1}}
}

#[cfg(test)] mod tests {
    use super::*;
    unsafe extern "C" { fn blood_thread_enter()->i32; fn blood_thread_leave(); }
    unsafe extern "C" fn receive(ctx:*mut c_void,p:*const u16,n:usize) { unsafe { *ctx.cast::<String>()=String::from_utf16_lossy(std::slice::from_raw_parts(p,n)); } }
    fn invoke(op:i32,entries:&[ShaderEntry],flags:i32)->(i32,String) { let mut out=String::new(); let result=unsafe {mpc_shader_chains(op,entries.as_ptr(),entries.len(),flags,(&raw mut out).cast(),receive)}; (result,out) }
    #[test] fn persistence_roundtrip_and_corruption_rejection() {
        assert_eq!(unsafe{blood_thread_enter()},0);
        let dir=std::env::temp_dir().join(format!("blood-shader-chain-persistence-{}",std::process::id()));
        let mut c=Chain::default();c.flags=2;c.stages[2].push(("Invert".into(),stock(11,1).iter().map(|&b|char::from(b)).collect()));
        store_chain_at(&dir,&c).unwrap();let restored=load_chain_at(&dir).unwrap();assert_eq!(restored.flags,2);assert_eq!(restored.stages[2],c.stages[2]);
        std::fs::write(dir.join("shader-chains.bin"),b"SHD1broken").unwrap();assert!(load_chain_at(&dir).is_none());
        std::fs::remove_file(dir.join("shader-chains.bin")).unwrap();std::fs::remove_dir(dir).unwrap();
        unsafe{blood_thread_leave()};
    }
    #[test] fn profile_external_edits_preview_isolation_and_warp() {
        let _lock=TEST_LOCK.lock().unwrap_or_else(|e|e.into_inner());assert_eq!(unsafe{blood_thread_enter()},0);
        let root=std::env::temp_dir().join(format!("blood-shader-integration-{}",std::process::id()));
        std::fs::create_dir(&root).unwrap();let profile=root.join("profile");let installed=root.join("install");std::fs::create_dir(&installed).unwrap();std::fs::create_dir(installed.join("Shaders11")).unwrap();
        let invert=stock(11,1).iter().map(|&b|char::from(b)).collect::<String>();let gray=stock(11,2).iter().map(|&b|char::from(b)).collect::<String>();
        std::fs::write(installed.join("Shaders11/Invert.hlsl"),&invert).unwrap();std::fs::write(installed.join("Shaders11/Extra.hlsl"),&gray).unwrap();
        let mut c=Chain::default();c.flags=2;c.stages[2].push(("Invert".into(),invert.clone()));store_chain_at(&profile,&c).unwrap();
        let catalog=catalog_at(&profile,&installed,11).unwrap();assert!(catalog.join("Invert.hlsl").is_file() && catalog.join("Extra.hlsl").is_file());
        assert!(shader_source_at(&profile,&installed,11,"../escape").is_err());
        let old={let s=state().lock().unwrap_or_else(|e|e.into_inner());(s.committed.clone(),s.active.clone(),s.load_error.clone())};
        {let mut s=state().lock().unwrap_or_else(|e|e.into_inner());s.load_error=Some("corrupt".into());}assert!(save_at(&profile).is_err());
        restore_at(&profile,&installed).unwrap();let mut pixels=[10,20,30,255];shader_gpu::test_warp(1,1,&mut pixels,&prepared().unwrap().1).unwrap();assert_eq!(pixels,[245,235,225,0]);
        {let mut s=state().lock().unwrap_or_else(|e|e.into_inner());s.active.stages[2][0].1=gray.clone();s.prepared=None;}
        save_at(&profile).unwrap();assert_eq!(normalize(&load_chain_at(&profile).unwrap().stages[2][0].1).unwrap(),normalize(&invert).unwrap());restore_at(&profile,&installed).unwrap();
        std::fs::create_dir(profile.join("Shaders11")).unwrap();std::fs::write(profile.join("Shaders11/Invert.hlsl"),&gray).unwrap();
        assert!(restore_at(&profile,&installed).unwrap_err().contains("changed externally"));
        let mut pixels=[10,20,30,255];shader_gpu::test_warp(1,1,&mut pixels,&prepared().unwrap().1).unwrap();assert_eq!(pixels,[245,235,225,0]);
        let mut explicitly_accepted=c.clone();explicitly_accepted.stages[2][0].1=normalize(&gray).unwrap();store_chain_at(&profile,&explicitly_accepted).unwrap();restore_at(&profile,&installed).unwrap();
        let mut pixels=[10,20,30,255];shader_gpu::test_warp(1,1,&mut pixels,&prepared().unwrap().1).unwrap();assert_eq!(pixels,[21,21,21,21]);
        let observed=observe_at(&profile,&installed,11,"Invert").unwrap();observations().lock().unwrap().insert((11,"invert".into()),observed);
        std::fs::write(profile.join("Shaders11/Invert.hlsl"),"invalid shader").unwrap();
        assert!(save_shader_at(&profile,11,"Invert",&invert,true).unwrap_err().contains("changed externally"));assert_eq!(std::fs::read(profile.join("Shaders11/Invert.hlsl")).unwrap(),b"invalid shader");
        observations().lock().unwrap().remove(&(11,"invert".into()));
        assert!(restore_at(&profile,&installed).is_err());let mut pixels=[10,20,30,255];shader_gpu::test_warp(1,1,&mut pixels,&prepared().unwrap().1).unwrap();assert_eq!(pixels,[21,21,21,21]);
        assert!(save_shader_at(&profile,11,"Invert","invalid shader",true).is_err());
        save_shader_at(&profile,11,"Invert",&invert,true).unwrap();let saved=load_chain_at(&profile).unwrap();assert_eq!(saved.stages[2][0].1,invert);
        std::fs::remove_file(installed.join("Shaders11/Extra.hlsl")).unwrap();catalog_at(&profile,&installed,11).unwrap();assert!(!catalog.join("Extra.hlsl").exists());
        {let mut s=state().lock().unwrap_or_else(|e|e.into_inner());s.committed=old.0;s.active=old.1;s.load_error=old.2;s.prepared=None;}
        std::fs::remove_dir_all(root).unwrap();unsafe{blood_thread_leave()};
    }
    #[test] fn legacy_profiles_repeated_edits_toggles_and_cancel() {
        let _lock=TEST_LOCK.lock().unwrap_or_else(|e|e.into_inner());assert_eq!(unsafe{blood_thread_enter()},0);
        let root=std::env::temp_dir().join(format!("blood-shader-sequence-{}",std::process::id()));std::fs::create_dir(&root).unwrap();let profile=root.join("profile");let installed=root.join("install");std::fs::create_dir(&installed).unwrap();
        // A separately constructed SHD1 fixture preserves all three profile
        // lists, order, duplicates and disabled text from older releases.
        let mut bytes=b"SHD1".to_vec();bytes.extend_from_slice(&0u32.to_le_bytes());
        for entries in [&[("A","old"),("A","other")][..],&[("B","legacy")][..],&[("éclair","third")][..]] {
            bytes.extend_from_slice(&(entries.len() as u32).to_le_bytes());for (name,source) in entries {for text in [name,source] {bytes.extend_from_slice(&(text.len() as u32).to_le_bytes());bytes.extend_from_slice(text.as_bytes());}}
        }
        std::fs::create_dir(&profile).unwrap();store_chain_at(&profile,&Chain::default()).unwrap();assert_eq!(std::fs::read(profile.join("shader-chains.bin")).unwrap().len(),20);assert_eq!(load_chain_at(&profile).unwrap().flags,0);std::fs::write(profile.join("shader-chains.bin"),&bytes).unwrap();let decoded=load_chain_at(&profile).unwrap();assert_eq!(decoded.stages[0][0].0,"A");assert_eq!(decoded.stages[0][1].1,"other");assert_eq!(decoded.stages[1][0].0,"B");assert_eq!(decoded.stages[2][0].0,"éclair");store_chain_at(&profile,&decoded).unwrap();assert_eq!(std::fs::read(profile.join("shader-chains.bin")).unwrap(),bytes);
        let old={let s=state().lock().unwrap_or_else(|e|e.into_inner());(s.committed.clone(),s.active.clone(),s.load_error.clone())};
        let inv=normalize(&stock(11,1).iter().map(|&b|char::from(b)).collect::<String>()).unwrap();let gray=normalize(&stock(11,2).iter().map(|&b|char::from(b)).collect::<String>()).unwrap();
        let mut committed=Chain::default();committed.flags=2;committed.stages[2]=vec![("Invert".into(),inv.clone()),("Grayscale".into(),gray.clone())];install_chain_at(&profile,committed.clone(),true).unwrap();
        let mut draft=committed.clone();draft.stages[2].reverse();install_chain_at(&profile,draft.clone(),false).unwrap();let mut px=[20,40,60,255];shader_gpu::test_warp(1,1,&mut px,&prepared().unwrap().1).unwrap();assert_eq!(px,[212,212,212,212]);
        draft.flags=0;install_chain_at(&profile,draft.clone(),false).unwrap();assert!(prepared().unwrap().1.is_empty());save_at(&profile).unwrap();assert_eq!(load_chain_at(&profile).unwrap().flags,2);
        revert_preview_at(&profile,&installed).unwrap();assert_eq!(prepared().unwrap().1[0],inv);
        let mut invalid=committed.clone();invalid.stages[2][0].1="invalid HLSL".into();assert!(install_chain_at(&profile,invalid.clone(),false).is_err());assert_eq!(prepared().unwrap().1[0],inv);
        invalid.flags=0;install_chain_at(&profile,invalid.clone(),true).unwrap();assert_eq!(load_chain_at(&profile).unwrap().stages[2][0].1,"invalid HLSL");invalid.flags=2;assert!(install_chain_at(&profile,invalid,false).is_err());assert!(prepared().unwrap().1.is_empty());
        {let mut s=state().lock().unwrap_or_else(|e|e.into_inner());s.committed=old.0;s.active=old.1;s.load_error=old.2;s.prepared=None;}std::fs::remove_dir_all(root).unwrap();unsafe{blood_thread_leave()};
    }
    #[test] fn chain_preview_failure_restore_and_pixels() {
        let _lock=TEST_LOCK.lock().unwrap_or_else(|e|e.into_inner());
        assert_eq!(unsafe{blood_thread_enter()},0);
        let name:Vec<u16>="Invert\0".encode_utf16().collect();
        let text=normalize(&stock(11,1).iter().map(|&b|char::from(b)).collect::<String>()).unwrap();
        let source:Vec<u16>=text.encode_utf16().chain([0]).collect();
        let e=ShaderEntry{stage:2,label:name.as_ptr(),source:source.as_ptr()};
        let rev=revision(); assert_eq!(invoke(1,&[e],2).0,11); assert!(revision()>rev);
        let a=prepared().unwrap();let b=prepared().unwrap();assert!(Arc::ptr_eq(&a,&b));
        let mut px=[1,2,3,255]; process(1,1,&mut px).unwrap(); assert_eq!(px,[254,253,252,0]);
        let bad:Vec<u16>="invalid shader source\0".encode_utf16().collect();
        let e=ShaderEntry{stage:2,label:name.as_ptr(),source:bad.as_ptr()};
        assert_eq!(invoke(1,&[e],2).0,-1); let mut px=[0,1,2,3]; process(1,1,&mut px).unwrap(); assert_eq!(px,[255,254,253,252]);
        let mut msg=String::new(); assert_eq!(unsafe{mpc_shader(5,0,std::ptr::null(),std::ptr::null(),(&raw mut msg).cast(),receive)},0); assert!(!Arc::ptr_eq(&a,&prepared().unwrap()));
        let mut px=[1,2,3,4]; process(1,1,&mut px).unwrap(); assert_eq!(px,[1,2,3,4]);
        assert!(process(2,1,&mut px).is_err()); unsafe{blood_thread_leave()};
    }
}

#[cfg(test)] mod resize_tests {
    use super::*;
    unsafe extern "C" { fn blood_thread_enter()->i32; fn blood_thread_leave(); }
    #[test] fn reduction_uses_widened_filter_in_presentation_path() {
        let _lock=TEST_LOCK.lock().unwrap_or_else(|e|e.into_inner());
        assert_eq!(unsafe { blood_thread_enter() },0);
        let old={let mut s=state().lock().unwrap_or_else(|e|e.into_inner());let old=s.active.clone();s.active=Chain::default();s.prepared=None;old};
        let mut src=Vec::new();
        for value in [0,0,0,255,255,0,0,0] { src.extend_from_slice(&[value,value,value,255]); }
        let result=process_view_scaled(8,1,src,1,1,1);
        {let mut s=state().lock().unwrap_or_else(|e|e.into_inner());s.active=old;s.prepared=None;}
        let (w,h,pixels)=result.unwrap();
        assert_eq!((w,h),(1,1));
        assert_eq!(pixels,[60,60,60,255]);
        unsafe { blood_thread_leave() };
    }
    #[test] fn scale_and_translate_stock_dx9() {
        let _lock=TEST_LOCK.lock().unwrap_or_else(|e|e.into_inner());
        assert_eq!(unsafe{blood_thread_enter()},0);
        for file in [include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Invert.hlsl").as_slice(),include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Sharpen.hlsl").as_slice()] {
            let source=file.iter().map(|&b|char::from(b)).collect::<String>();
            let translated=translate_dx9(&source).unwrap(); shader_gpu::validate(&translated).unwrap();
        }
        let sharp=include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Sharpen.hlsl").iter().map(|&b|char::from(b)).collect::<String>();
        let mut sample=vec![40u8;5*5*4]; for p in sample.chunks_exact_mut(4){p[3]=255;} sample[(2*5+2)*4]=150;let before=sample.clone();
        shader_gpu::process(5,5,&mut sample,&[translate_dx9(&sharp).unwrap()]).unwrap();assert_ne!(sample,before);
        for asset in [include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Debanding.hlsl").as_slice(),include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/LumaSharpen.hlsl").as_slice(),include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/LCD angle correction.hlsl").as_slice()] {
            let source=asset.iter().map(|&b|char::from(b)).collect::<String>();let mut pixels=vec![80u8; 5*5*4];for p in pixels.chunks_exact_mut(4){p[3]=255;}pixels[(2*5+2)*4+2]=230;let original=pixels.clone();
            shader_gpu::process(5,5,&mut pixels,&[translate_dx9(&source).unwrap()]).unwrap();assert_ne!(pixels,original);
        }
        let source=stock(9,1).iter().map(|&b|char::from(b)).collect::<String>();
        let old={let mut s=state().lock().unwrap_or_else(|e|e.into_inner());let old=s.active.clone();s.active=Chain::default();s.active.flags=1;s.active.stages[0].push(("Invert".into(),source.clone()));s.prepared=None;old};
        let mut raw=[0u8;12]; let input=[0u8,0,0,255,200,200,200,255]; assert_eq!(unsafe{redux_shaders_resize(input.as_ptr(),input.len(),raw.as_mut_ptr(),raw.len(),2,1,3,1,1)},1); assert_eq!(raw,[0,0,0,255,100,100,100,255,200,200,200,255]);
        let translated=translate_dx9(&source).unwrap(); let mut gpu=input; shader_gpu::process(2,1,&mut gpu,&[translated]).unwrap(); assert_eq!(gpu,[255,255,255,0,55,55,55,0]);
        let (w,h,p)=process_view_scaled(2,1,vec![0,0,0,255, 200,200,200,255],3,1,1).unwrap();assert_eq!((w,h),(3,1));assert_eq!(p,[255,255,255,0, 155,155,155,0, 55,55,55,0]);
        assert!(process_view_scaled(1,1,vec![0;4],u32::MAX,2,1).is_err());
        for mode in [2,3] {let (w,h,p)=process_view_scaled(1,1,vec![20,40,60,255],2,2,mode).unwrap(); assert_eq!((w,h),(2,2));assert!(p.chunks_exact(4).all(|p|p==[235,215,195,0]));}
        let (w,h,_)=process_view_scaled(1,1,vec![1,2,3,255],100,100,0).unwrap();assert_eq!((w,h),(1,1));
        {let mut st=state().lock().unwrap_or_else(|e|e.into_inner());st.active.flags=3;st.active.stages[1].push(("inactive DX9 post".into(),"invalid HLSL".into()));st.active.stages[2].push(("Grayscale".into(),stock(11,2).iter().map(|&b|char::from(b)).collect()));st.prepared=None;}
        let (w,h,p)=process_view_scaled(1,1,vec![20,40,60,255],2,2,1).unwrap();assert_eq!((w,h),(2,2));assert!(p.chunks_exact(4).all(|v|v==[212,212,212,212]));
        {let mut s=state().lock().unwrap_or_else(|e|e.into_inner());s.active=old;s.prepared=None;}
        unsafe{blood_thread_leave()};
    }
}


#[cfg(test)] mod blood_graph_tests {
    use super::*;
    unsafe extern "C" {fn blood_thread_enter()->i32;fn blood_thread_leave();}
    fn legacy_translation(source:&str)->Result<String,String> {
    if source.contains("tex2Dlod") || source.contains("tex2Dgrad") || source.contains("register(c2)") {return Err("Unsupported DX9 shader syntax.".into())}
    let mut body=String::new(); let mut sampler=false;
    for line in source.lines() { let t=line.trim();
        if t=="sampler s0;" || (t.starts_with("sampler s0") && t.contains("register(s0)")) {sampler=true;continue}
        if t.starts_with("sampler ") || t.starts_with("sampler2D ") {return Err("Only one DX9 texture sampler is supported.".into())}
        if t.starts_with("float4 p0") && t.contains("register(c0)") {continue}
        if t.starts_with("float4 p1") && t.contains("register(c1)") {continue}
        body.push_str(line);body.push('\n');
    }
    if !sampler {return Err("Unsupported DX9 sampler declaration.".into())}
    let sampler_alias=if body.contains("sampler2D") {"#define s0 0\n"} else {""};
    let body=body.replace("sampler2D", "int").replace("main(","main(float4 redux_pos : SV_POSITION, ").replace(": COLOR",": SV_Target").replace(":COLOR",":SV_Target").replace(": TEXCOORD0",": TEXCOORD").replace(":TEXCOORD0",":TEXCOORD");
    Ok(format!("Texture2D redux_tex : register(t0);\nSamplerState redux_samp : register(s0);\ncbuffer redux_constants : register(b0) {{ float redux_px; float redux_py; float2 redux_wh; uint redux_counter; float redux_clock; }};\n#define p0 float4(redux_wh.x, redux_wh.y, (float)redux_counter, redux_clock)\n#define p1 float4(redux_px, redux_py, 0, 0)\n{sampler_alias}#define tex2D(s, uv) redux_tex.Sample(redux_samp, uv)\n{body}"))
}
    #[test] fn stock_translation_matches_previous_adapter() {
        assert_eq!(unsafe{blood_thread_enter()},0);
        let assets:&[&[u8]]=&[
            include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/0-255 to 16-235.hlsl").as_slice(),
            include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/16-235 to 0-255 [SD].hlsl").as_slice(),
            include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/16-235 to 0-255.hlsl").as_slice(),
            include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Adaptive sharpen.hlsl").as_slice(),
            include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/BT.601 to BT.709 [HD].hlsl").as_slice(),
            include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Contour.hlsl").as_slice(),
            include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Debanding.hlsl").as_slice(),
            include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Deinterlace (blend).hlsl").as_slice(),
            include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Denoise.hlsl").as_slice(),
            include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Edge sharpen.hlsl").as_slice(),
            include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Emboss.hlsl").as_slice(),
            include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Gamma.hlsl").as_slice(),
            include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Grayscale.hlsl").as_slice(),
            include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Invert.hlsl").as_slice(),
            include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/LCD angle correction.hlsl").as_slice(),
            include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Letterbox.hlsl").as_slice(),
            include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/LumaSharpen.hlsl").as_slice(),
            include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Nightvision.hlsl").as_slice(),
            include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Procamp.hlsl").as_slice(),
            include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Sharpen complex 2.hlsl").as_slice(),
            include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Sharpen complex.hlsl").as_slice(),
            include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Sharpen.hlsl").as_slice(),
            include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Sphere.hlsl").as_slice(),
            include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Spotlight.hlsl").as_slice(),
            include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Stereo3D side-by-side to red-cyan anaglyph.hlsl").as_slice(),
            include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Stereo3D top-and-bottom to red-cyan anaglyph.hlsl").as_slice(),
            include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Threshold.hlsl").as_slice(),
            include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/Wave.hlsl").as_slice(),
            include_bytes!("../../../MPC-BE-1.9.3/distrib/Shaders/YV12 Chroma Upsampling.hlsl").as_slice()
        ];
        for asset in assets {let source=asset.iter().map(|&b|char::from(b)).collect::<String>();assert_eq!(translate_dx9(&source),legacy_translation(&source));}
        for source in ["sampler s0;\nfloat4 main(float2 tex:TEXCOORD0):COLOR{return tex2D(s0,tex);}","sampler s0;\r\nfloat4 main(float2 tex:TEXCOORD0):COLOR{return tex2D(s0,tex);}\r\n"] {assert_eq!(translate_dx9(source),legacy_translation(source));}
        let expanded=format!("sampler s0;\n{}","main(".repeat(1000));assert_eq!(translate_dx9(&expanded),legacy_translation(&expanded));
        assert!(translate_dx9("sampler s0; tex2Dlod(s0,0)").is_err());unsafe{blood_thread_leave()};
    }
    #[test] fn source_normalization_matches_previous_behavior() {
        assert_eq!(unsafe{blood_thread_enter()},0);
        let legacy=|s:&str|{let s=s.trim_start_matches('\u{feff}').replace('\r',"");if s.starts_with("// $MinimumShaderProfile:"){s.split_once('\n').map_or("",|(_,tail)|tail).to_owned()}else{s}};
        for source in ["", "a\r\nb\n", "\u{feff}\u{feff}// $MinimumShaderProfile: ps_4_0\r\nbody\r\n", "// $MinimumShaderProfile: ps_2_0", "éclair\r\n", "\n\n"] {assert_eq!(normalize(source).unwrap(),legacy(source));}
        unsafe{blood_thread_leave()};
    }
    #[test] fn software_stage_selection_and_atomic_fallback() {
        let _lock=TEST_LOCK.lock().unwrap_or_else(|e|e.into_inner());assert_eq!(unsafe{blood_thread_enter()},0);
        let source=stock(11,1).iter().map(|&b|char::from(b)).collect::<String>();
        let gray=stock(9,2).iter().map(|&b|char::from(b)).collect::<String>();let translated=translate_dx9(&gray).unwrap();
        let mut px=[20,40,60,255];assert!(fallback_stage(1,1,&[source.clone(),"unsupported shader".into()],&mut px).is_err());assert_eq!(px,[20,40,60,255]);
        fallback_stage(1,1,&[translated.clone(),source.clone()],&mut px).unwrap();assert_eq!(px,[212,212,212,212]);
        let mut px=[20,40,60,255];assert!(apply_transactional(&mut px,&[translated.clone()],&["unsupported shader".into()],|s,p|fallback_stage(1,1,s,p)).is_err());assert_eq!(px,[20,40,60,255]);
        apply_transactional(&mut px,&[translated],&[source.clone()],|s,p|fallback_stage(1,1,s,p)).unwrap();assert_eq!(px,[212,212,212,212]);
        let old={let mut s=state().lock().unwrap_or_else(|e|e.into_inner());let old=s.active.clone();s.active=Chain::default();s.active.flags=3;s.active.stages[0].push(("Grayscale".into(),gray));s.active.stages[2].push(("Invert".into(),source));s.prepared=None;old};
        let p=prepared().unwrap();assert_eq!(p.0.len(),1);assert_eq!(p.1.len(),1);let mut pixel=[20,40,60,255];apply_transactional(&mut pixel,&p.0,&p.1,|s,p|fallback_stage(1,1,s,p)).unwrap();assert_eq!(pixel,[212,212,212,212]);drop(p);
        {let mut s=state().lock().unwrap_or_else(|e|e.into_inner());s.active.flags=0;s.prepared=None;}let p=prepared().unwrap();assert!(p.0.is_empty() && p.1.is_empty());drop(p);
        {let mut s=state().lock().unwrap_or_else(|e|e.into_inner());s.active.flags=4;s.prepared=None;}assert!(prepared().is_err());
        {let mut s=state().lock().unwrap_or_else(|e|e.into_inner());s.active=old;s.prepared=None;}unsafe{blood_thread_leave()};
    }
}
#[cfg(test)] mod software_stock_tests {
    use super::*;
    unsafe extern "C" {fn blood_thread_enter()->i32;fn blood_thread_leave();}
    #[test] fn all_added_effects_match_both_stock_profiles() {
        assert_eq!(unsafe{blood_thread_enter()},0);
        let input=[3,9,15,33, 76,40,112,70, 20,100,60,92, 210,131,242,200];
        for (native,legacy) in [(5,5),(6,7),(8,8),(9,9),(10,10),(11,11),(12,12),(13,13),(14,14),(15,15),(16,16),(17,17),(18,18),(19,19),(20,20)] {
            let a=stock(11,native).iter().map(|&b|char::from(b)).collect::<String>();
            let source=stock(9,legacy).iter().map(|&b|char::from(b)).collect::<String>();let b=translate_dx9(&source).unwrap();
            let mut out11=input;let mut out9=input;fallback_stage(2,2,&[a],&mut out11).unwrap();fallback_stage(2,2,&[b],&mut out9).unwrap();assert_eq!(out11,out9,"native effect {native}");
        }
        unsafe{blood_thread_leave()};
    }
    #[test] fn recognizes_only_exact_stocks_and_profile_specific_threshold() {
        assert_eq!(unsafe{blood_thread_enter()},0);
        let dx11=stock(11,6).iter().map(|&b|char::from(b)).collect::<String>();
        let dx9=translate_dx9(&stock(9,7).iter().map(|&b|char::from(b)).collect::<String>()).unwrap();
        let input=[113,163,13,255];let mut a=input;let mut b=input;
        fallback_stage(1,1,&[dx11.clone()],&mut a).unwrap();fallback_stage(1,1,&[dx9],&mut b).unwrap();
        assert_eq!(a,[255,255,255,255]);assert_eq!(b,[0,0,0,0]);
        let mut c=input;assert!(fallback_stage(1,1,&[format!("{dx11}\\n// edited")],&mut c).is_err());assert_eq!(c,input);
        let source=stock(11,5).iter().map(|&v|char::from(v)).collect::<String>();let mut gamma=[16,64,128,255];fallback_stage(1,1,&[source],&mut gamma).unwrap();assert!(gamma[0]>16 && gamma[1]>64 && gamma[2]>128 && gamma[3]==255);
        unsafe{blood_thread_leave()};
    }
}
#[cfg(test)] mod warp_differential_tests {
    use super::*;
    unsafe extern "C" {fn blood_thread_enter()->i32;fn blood_thread_leave();}
    fn pixels(w:u32,h:u32)->Vec<u8> {let mut a=Vec::new();for y in 0..h {for x in 0..w {a.extend_from_slice(&[((x*73+y*17+3)%256) as u8,((x*31+y*91+9)%256) as u8,((x*97+y*41+15)%256) as u8,((x*37+y*59+33)%256) as u8]);}}a}
    #[test] fn warp_threshold_and_extent_probe() {
        assert_eq!(unsafe{blood_thread_enter()},0);
        let triples=[(13,163,113),(0,0,0),(255,255,255),(128,128,128),(127,127,127),(255,0,0),(0,255,0),(0,0,255)];let mut input=Vec::new();for (r,g,b) in triples {input.extend_from_slice(&[b,g,r,255]);}
        for (dx,id) in [(11,6),(9,7)] {let raw=stock(dx,id).iter().map(|&b|char::from(b)).collect::<String>();let src=if dx==9{translate_dx9(&raw).unwrap()}else{raw};let mut cpu=input.clone();let mut gpu=input.clone();fallback_stage(8,1,&[src.clone()],&mut cpu).unwrap();shader_gpu::test_warp(8,1,&mut gpu,&[src]).unwrap();assert_eq!(cpu,gpu,"threshold profile {dx}");}
        for dx in [9,11] {let raw=stock(dx,8).iter().map(|&b|char::from(b)).collect::<String>();let src=if dx==9{translate_dx9(&raw).unwrap()}else{raw};for (w,h) in [(1024,1),(1025,1),(1,576),(1,577)] {let input=pixels(w,h);let mut cpu=input.clone();let mut gpu=input;fallback_stage(w,h,&[src.clone()],&mut cpu).unwrap();shader_gpu::test_warp(w,h,&mut gpu,&[src.clone()]).unwrap();let diff=cpu.iter().zip(&gpu).map(|(&a,&b)|a.abs_diff(b)).max().unwrap();assert!(diff<=1,"SD dx{dx} {w}x{h} max={diff}");}}
        unsafe{blood_thread_leave()};
    }
    #[test] fn warp_hd_matrix_and_chain_probe() {
        assert_eq!(unsafe{blood_thread_enter()},0);
        for dx in [9,11] {let raw=stock(dx,15).iter().map(|&b|char::from(b)).collect::<String>();let src=if dx==9{translate_dx9(&raw).unwrap()}else{raw};for (w,h) in [(1024,1),(1025,1),(1,576),(1,577)] {let input=pixels(w,h);let mut cpu=input.clone();let mut gpu=input;fallback_stage(w,h,&[src.clone()],&mut cpu).unwrap();shader_gpu::test_warp(w,h,&mut gpu,&[src.clone()]).unwrap();let diff=cpu.iter().zip(&gpu).map(|(&a,&b)|a.abs_diff(b)).max().unwrap();assert!(diff<=1,"HD matrix dx{dx} {w}x{h} max={diff}");}}
        let sources:Vec<String>=[9,10,5,11,14,16].into_iter().map(|id|stock(11,id).iter().map(|&b|char::from(b)).collect()).collect();let input=pixels(5,4);let mut cpu=input.clone();let mut gpu=input;fallback_stage(5,4,&sources,&mut cpu).unwrap();shader_gpu::test_warp(5,4,&mut gpu,&sources).unwrap();let diff=cpu.iter().zip(&gpu).map(|(&a,&b)|a.abs_diff(b)).max().unwrap();assert!(diff<=2,"chain max={diff}");
        let h1="Texture2D t:register(t0); SamplerState s:register(s0); float4 main(float4 p:SV_POSITION,float2 uv:TEXCOORD):SV_Target {float4 c=t.Sample(s,uv);return float4(c.r*.5,c.g,c.b,c.a);}".to_string();
        let h2="Texture2D t:register(t0); SamplerState s:register(s0); float4 main(float4 p:SV_POSITION,float2 uv:TEXCOORD):SV_Target {return 1-t.Sample(s,uv);}".to_string();
        let mut px=[16,32,64,255];shader_gpu::test_warp(1,1,&mut px,&[h1.clone(),h2.clone()]).unwrap();assert_eq!(px,[239,223,223,0]);let mut other=[16,32,64,255];assert!(fallback_stage(1,1,&[h1,h2],&mut other).is_err());assert_eq!(other,[16,32,64,255]);
        unsafe{blood_thread_leave()};
    }
    #[test] fn warp_wide_synthetic_probe() {
        assert_eq!(unsafe{blood_thread_enter()},0);
        for (native,legacy) in [(1,1),(2,2),(3,3),(4,4),(5,5),(6,7),(8,8),(9,9),(10,10),(11,11),(12,12),(13,13),(14,14),(15,15),(16,16),(17,17),(18,18),(19,19),(20,20)] {
            for (dx,id) in [(11,native),(9,legacy)] {let raw=stock(dx,id).iter().map(|&b|char::from(b)).collect::<String>();let src=if dx==9 {translate_dx9(&raw).unwrap()}else{raw};let input=pixels(64,32);let mut cpu=input.clone();let mut gpu=input;fallback_stage(64,32,&[src.clone()],&mut cpu).unwrap();shader_gpu::test_warp(64,32,&mut gpu,&[src]).unwrap();let max=cpu.iter().zip(&gpu).map(|(&a,&b)|a.abs_diff(b)).max().unwrap();let over=cpu.iter().zip(&gpu).filter(|&(&a,&b)|a.abs_diff(b)>1).count();assert_eq!(over,0,"effect {native} dx{dx}, max difference {max}");}
        }unsafe{blood_thread_leave()};
    }
    #[test] fn warp_player_process_order_and_failure_atomicity() {
        let _lock=TEST_LOCK.lock().unwrap_or_else(|e|e.into_inner());assert_eq!(unsafe{blood_thread_enter()},0);
        STATE.get_or_init(||Mutex::new(State::default()));
        let inv9=stock(9,1).iter().map(|&b|char::from(b)).collect::<String>();let gray11=stock(11,2).iter().map(|&b|char::from(b)).collect::<String>();
        let saved={let mut s=state().lock().unwrap_or_else(|e|e.into_inner());let saved=s.active.clone();s.active=Chain::default();s.active.flags=3;s.active.stages[0].push(("Invert".into(),inv9.clone()));s.active.stages[2].push(("Grayscale".into(),gray11.clone()));s.prepared=None;saved};
        shader_gpu::force_warp_for_test().unwrap();let input=pixels(5,4);let mut actual=input.clone();process(5,4,&mut actual).unwrap();
        let mut expected=input.clone();shader_gpu::test_warp(5,4,&mut expected,&[translate_dx9(&inv9).unwrap()]).unwrap();shader_gpu::test_warp(5,4,&mut expected,&[gray11]).unwrap();assert_eq!(actual,expected);
        let mut cpu=input.clone();let stages=prepared().unwrap();apply_transactional(&mut cpu,&stages.0,&stages.1,|s,p|fallback_stage(5,4,s,p)).unwrap();assert!(cpu.iter().zip(&actual).all(|(&a,&b)|a.abs_diff(b)<=1));
        shader_gpu::force_failure_for_test(true);let mut routed=input.clone();process(5,4,&mut routed).unwrap();assert_eq!(routed,cpu);shader_gpu::force_failure_for_test(false);
        let (w,h,scaled)=process_view_scaled(5,4,input.clone(),7,6,1).unwrap();assert_eq!((w,h),(7,6));
        let mut intermediate=input.clone();shader_gpu::test_warp(5,4,&mut intermediate,&stages.0).unwrap();let mut resized=vec![0u8;7*6*4];assert_eq!(unsafe{redux_shaders_resize(intermediate.as_ptr(),intermediate.len(),resized.as_mut_ptr(),resized.len(),5,4,7,6,1)},1);shader_gpu::test_warp(7,6,&mut resized,&stages.1).unwrap();assert_eq!(scaled,resized);
        shader_gpu::force_failure_for_test(true);let (_,_,soft_scaled)=process_view_scaled(5,4,input.clone(),7,6,1).unwrap();assert!(soft_scaled.iter().zip(&scaled).all(|(&a,&b)|a.abs_diff(b)<=1));shader_gpu::force_failure_for_test(false);
        {let mut s=state().lock().unwrap_or_else(|e|e.into_inner());s.active.stages[2][0].1="invalid HLSL".into();s.prepared=None;}
        let mut failed=input.clone();assert!(process(5,4,&mut failed).is_err());assert_eq!(failed,input);
        let half="Texture2D t:register(t0); SamplerState s:register(s0); float4 main(float4 p:SV_POSITION,float2 uv:TEXCOORD):SV_Target {float4 c=t.Sample(s,uv);return float4(c.r*.5,c.g,c.b,c.a);}".to_string();
        let invert="Texture2D t:register(t0); SamplerState s:register(s0); float4 main(float4 p:SV_POSITION,float2 uv:TEXCOORD):SV_Target {return 1-t.Sample(s,uv);}".to_string();
        {let mut s=state().lock().unwrap_or_else(|e|e.into_inner());s.active=Chain::default();s.active.flags=2;s.active.stages[2]=vec![("Half".into(),half),("Invert".into(),invert)];s.prepared=None;}
        shader_gpu::force_warp_for_test().unwrap();let mut custom=[16,32,64,255];process(1,1,&mut custom).unwrap();assert_eq!(custom,[239,223,223,0]);
        shader_gpu::force_failure_for_test(true);let mut failed=[16,32,64,255];assert!(process(1,1,&mut failed).is_err());assert_eq!(failed,[16,32,64,255]);shader_gpu::force_failure_for_test(false);
        {let mut s=state().lock().unwrap_or_else(|e|e.into_inner());s.active=saved;s.prepared=None;}unsafe{blood_thread_leave()};
    }
    #[test] fn warp_advanced_edges_chain_and_live_fallback() {
        assert_eq!(unsafe{blood_thread_enter()},0);
        for id in [17,18,19,20] {for dx in [9,11] {
            let raw=stock(dx,id).iter().map(|&b|char::from(b)).collect::<String>();let source=if dx==9{translate_dx9(&raw).unwrap()}else{raw};
            for channel in 0..4 {for delta in [0u8,12,13,19,20,63,127] {
                let mut input=vec![128u8;3*3*4];for y in 0..3 {for x in 0..3 {if x==2 {input[(y*3+x)*4+channel]=128u8.saturating_add(delta);}}}
                let mut cpu=input.clone();let mut gpu=input;fallback_stage(3,3,&[source.clone()],&mut cpu).unwrap();shader_gpu::test_warp(3,3,&mut gpu,&[source.clone()]).unwrap();
                let max=cpu.iter().zip(&gpu).map(|(&a,&b)|a.abs_diff(b)).max().unwrap();assert!(max<=1,"effect {id} dx{dx} channel {channel} delta {delta}: max {max}");
            }}
        }}
        let sources:Vec<String>=[20,17,18,19].into_iter().map(|id|stock(11,id).iter().map(|&b|char::from(b)).collect()).collect();
        let input=pixels(5,4);let mut cpu=input.clone();let mut gpu=input.clone();fallback_stage(5,4,&sources,&mut cpu).unwrap();shader_gpu::test_warp(5,4,&mut gpu,&sources).unwrap();
        let max=cpu.iter().zip(&gpu).map(|(&a,&b)|a.abs_diff(b)).max().unwrap();assert!(max<=2,"advanced chain max difference {max}");
        shader_gpu::force_warp_for_test().unwrap();shader_gpu::force_failure_for_test(true);let mut routed=input;apply_stage(5,4,&mut routed,&sources).unwrap();shader_gpu::force_failure_for_test(false);assert_eq!(routed,cpu);
        unsafe{blood_thread_leave()};
    }
    #[test] fn warp_stock_software_probe() {
        assert_eq!(unsafe{blood_thread_enter()},0);
        for (native,legacy) in [(1,1),(2,2),(3,3),(4,4),(5,5),(6,7),(8,8),(9,9),(10,10),(11,11),(12,12),(13,13),(14,14),(15,15),(16,16),(17,17),(18,18),(19,19),(20,20)] {
            for (dx,id) in [(11,native),(9,legacy)] {let raw=stock(dx,id).iter().map(|&b|char::from(b)).collect::<String>();let src=if dx==9 {translate_dx9(&raw).unwrap()}else{raw};
                let mut maximum=0u8;let mut mismatches=0usize;let mut example=String::new();
                for (w,h) in [(1,1),(2,2),(5,4),(9,7)] {let input=pixels(w,h);let mut cpu=input.clone();let mut gpu=input;fallback_stage(w,h,&[src.clone()],&mut cpu).unwrap();shader_gpu::test_warp(w,h,&mut gpu,&[src.clone()]).unwrap();
                    for (i,(&a,&b)) in cpu.iter().zip(&gpu).enumerate(){let d=a.abs_diff(b);if d>0 {mismatches+=1} if d>maximum {maximum=d;example=format!("{w}x{h} byte={i} cpu={a} warp={b}");}}
                }assert!(maximum<=1,"effect {native} dx{dx}: max={maximum} mismatches={mismatches} {example}");
            }
        }
        unsafe{blood_thread_leave()};
    }
}
#[cfg(test)]
#[path = "shaders_chain_tests.rs"]
mod chain_state_tests;
