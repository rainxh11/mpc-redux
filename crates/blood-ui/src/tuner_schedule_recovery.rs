//! Durable publication intent. Never infer ownership from a destination name.
use super::*;
use std::{fs::{File,OpenOptions},io,os::windows::{fs::{MetadataExt,OpenOptionsExt},io::AsRawHandle}};

unsafe extern "C" {fn redux_tuner_schedule_recovery_action(snapshot:i32,stage:i32,destination:i32)->i32;}
#[repr(C)]
struct FileTime {low:u32,high:u32}
#[repr(C)]
struct FileInfo {attributes:u32,created:FileTime,accessed:FileTime,written:FileTime,volume:u32,size_high:u32,size_low:u32,links:u32,index_high:u32,index_low:u32}
#[link(name="kernel32")]
unsafe extern "system" {
    fn GetFileInformationByHandle(handle:*mut std::ffi::c_void,info:*mut FileInfo)->i32;
    fn SetFileInformationByHandle(handle:*mut std::ffi::c_void,class:i32,info:*const std::ffi::c_void,size:u32)->i32;
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(in crate::devices) struct Identity {volume:u32,index:u64,size:u64,written:u64}
pub(super) fn handle_identity(f:&File)->Result<Identity,String> {
    let mut info=std::mem::MaybeUninit::<FileInfo>::uninit();
    if unsafe {GetFileInformationByHandle(f.as_raw_handle().cast(),info.as_mut_ptr())}==0 {return Err(io::Error::last_os_error().to_string())}
    let i=unsafe {info.assume_init()};
    if i.attributes&0x400!=0 {return Err("Recording path is a reparse point".into())}
    Ok(Identity{volume:i.volume,index:(u64::from(i.index_high)<<32)|u64::from(i.index_low),size:(u64::from(i.size_high)<<32)|u64::from(i.size_low),written:(u64::from(i.written.high)<<32)|u64::from(i.written.low)})
}
fn locked(path:&Path,stage:bool)->Result<(File,Identity),String> {
    let meta=fs::symlink_metadata(path).map_err(|e|e.to_string())?;
    if !meta.is_file() || meta.file_attributes()&0x400!=0 {return Err("Recording path is not a regular file".into())}
    // The staging handle denies concurrent writes and deletion until the
    // schedule is committed. The output handle permits the existing staging
    // handle's DELETE access while the staging handle continues denying it.
    let access=if stage {0x80000000|0x00010000} else {0x80000000};
    let share=if stage {1} else {1|4};
    let f=OpenOptions::new().read(true).access_mode(access).share_mode(share).custom_flags(0x00200000).open(path).map_err(|e|e.to_string())?;
    let id=handle_identity(&f)?;
    Ok((f,id))
}
fn identity(path:&Path)->Result<Identity,String> {locked(path,false).map(|(_,id)|id)}
fn marker()->PathBuf {device_profile_dir().join("blood-recording-pending-v1")}
struct Intent {id:u64,stage:PathBuf,identity:Identity,snapshot:String}
fn encode_intent(i:&Intent)->Result<String,String> {
    let path=i.stage.to_str().ok_or("Invalid staging path")?;
    if !safe_field(path) {return Err("Invalid staging path".into())}
    Ok(format!("1\t{}\t{}\t{}\t{}\t{}\t{}\n{}",i.id,i.identity.volume,i.identity.index,i.identity.size,i.identity.written,path,i.snapshot))
}
fn decode_intent(text:&str)->Result<Intent,String> {
    let (header,snapshot)=text.split_once('\n').ok_or("Corrupt recording transaction")?;
    let p:Vec<_>=header.split('\t').collect();
    if p.len()!=7 || p[0]!="1" || !safe_field(p[6]) || snapshot.is_empty() {return Err("Corrupt recording transaction".into())}
    let bad=||"Corrupt recording transaction".to_string();
    let id=p[1].parse().map_err(|_|bad())?;
    let volume=p[2].parse().map_err(|_|bad())?;
    let index=p[3].parse().map_err(|_|bad())?;
    let size=p[4].parse().map_err(|_|bad())?;
    let written=p[5].parse().map_err(|_|bad())?;
    if id==0 || index==0 || size==0 || size%188!=0 {return Err(bad())}
    Ok(Intent{id,stage:PathBuf::from(p[6]),identity:Identity{volume,index,size,written},snapshot:snapshot.into()})
}
fn read_marker()->Result<Option<(Intent,File)>,String> {
    let path=marker();
    let meta=match fs::symlink_metadata(&path) {Ok(m)=>m,Err(e) if e.kind()==io::ErrorKind::NotFound=>return Ok(None),Err(e)=>return Err(e.to_string())};
    if !meta.is_file() || meta.file_attributes()&0x400!=0 || meta.len()>16*1024*1024+32768 {return Err("Corrupt recording transaction".into())}
    let (mut file,_)=locked(&path,true)?;
    if file.metadata().map_err(|e|e.to_string())?.len()>16*1024*1024+32768 {return Err("Corrupt recording transaction".into())}
    let mut text=String::new();(&mut file).take(16*1024*1024+32769).read_to_string(&mut text).map_err(|e|e.to_string())?;
    Ok(Some((decode_intent(&text)?,file)))
}
fn validate(i:&Intent)->Result<(Vec<Schedule>,Vec<Schedule>),String> {
    let rows=parse_inner(&i.snapshot,false)?;
    if encode(&rows)?!=i.snapshot {return Err("Recording schedule snapshot is invalid".into())}
    let row=rows.iter().find(|r|r.id==i.id).ok_or("Recording schedule disappeared")?;
    if row.state!=1 || row.broadcast.is_none() || i.stage.parent()!=row.destination.parent() || !local_path(&i.stage) ||
       !i.stage.file_name().and_then(|s|s.to_str()).is_some_and(|s|s.starts_with(".blood-stream-") && s.ends_with(".tmp")) || i.stage==row.destination {
        return Err("Recording transaction identity is invalid".into())
    }
    let mut complete=rows.clone();complete.iter_mut().find(|r|r.id==i.id).unwrap().state=2;
    Ok((rows,complete))
}
#[cfg(test)]
fn fault(point:&str) {if std::env::var_os("BLOOD_454_CRASH").is_some_and(|v|v==point) {std::process::exit(86)}}
#[cfg(not(test))]
fn fault(_point:&str) {}
fn delete_handle(file:&File)->Result<(),String> {
    let disposition:i32=1;
    if unsafe {SetFileInformationByHandle(file.as_raw_handle().cast(),4,(&disposition as *const i32).cast(),4)}==0 {return Err(io::Error::last_os_error().to_string())}
    Ok(())
}
pub(super) fn discard_open(file:&File)->Result<(),String> {delete_handle(file)}
pub(super) fn discard_stage(path:&Path,expected:Identity)->Result<(),String> {
    let (file,actual)=locked(path,true)?;
    if actual!=expected {return Err("Staging file changed; file preserved".into())}
    delete_handle(&file)
}
fn finish(book:&mut Book,i:&Intent,marker_handle:File)->Result<(),String> {
    let (pending,complete)=validate(i)?;
    let current=read_raw()?.ok_or("Recording schedule file disappeared")?;
    let completed=encode(&complete)?;
    let snapshot=if current==i.snapshot {1}else if current==completed {2}else{0};
    let (stage_handle,stage_id)=locked(&i.stage,true)?;
    let stage=i32::from(stage_id==i.identity);
    let row=pending.iter().find(|r|r.id==i.id).unwrap();
    let mut output_handle=None;
    let mut dest=match fs::symlink_metadata(&row.destination) {
        Err(e) if e.kind()==io::ErrorKind::NotFound=>0,
        Err(e)=>return Err(e.to_string()),
        Ok(_)=>{let (file,id)=locked(&row.destination,false)?;output_handle=Some(file);if id==i.identity {1}else{2}}
    };
    let mut action=unsafe{redux_tuner_schedule_recovery_action(snapshot,stage,dest)};
    if action==1 {
        fs::hard_link(&i.stage,&row.destination).map_err(|e|format!("Could not publish recording: {e}"))?;
        fault("linked");
        let (file,id)=locked(&row.destination,false)?;output_handle=Some(file);
        dest=if id==i.identity {1}else{2};
        let unchanged=i32::from(stage_id==i.identity);
        action=unsafe{redux_tuner_schedule_recovery_action(snapshot,unchanged,dest)};
    }
    if action==2 {
        book.check()?;
        if book.raw.as_deref()!=Some(i.snapshot.as_str()) {return Err("Recording schedule changed".into())}
        book.commit(complete)?;
        fault("committed");
        action=3;
    }
    if action!=3 {return Err("Recording transaction is ambiguous; files preserved".into())}
    if stage_id!=i.identity || dest!=1 {return Err("Recording files changed; transaction preserved".into())}
    delete_handle(&marker_handle)?;
    fault("marker-removed");
    // Delete the verified staging link by handle, not by a replaceable path.
    delete_handle(&stage_handle)?;
    drop(output_handle);drop(stage_handle);drop(marker_handle);
    Ok(())
}
pub(in crate::devices) struct PublishError {pub message:String,pub pending:bool}
pub(super) fn publish(book:&mut Book,snapshot:&[Schedule],id:u64,stage:&Path,expected:Identity)->Result<(),PublishError> {
    let before=||->Result<Intent,String> {
        book.check()?;
        if book.rows!=snapshot {return Err("Schedule snapshot is stale".into())}
        let row=book.rows.iter().find(|r|r.id==id).ok_or("Unknown schedule")?;
        if !output_available(&row.destination) {return Err("Output file already exists or is unavailable".into())}
        let i=Intent{id,stage:stage.to_owned(),identity:expected,snapshot:book.raw.clone().ok_or("Schedule file missing")?};
        validate(&i)?;
        Ok(i)
    };
    let intent=before().map_err(|message|PublishError{message,pending:false})?;
    if identity(stage).ok()!=Some(expected) {return Err(PublishError{message:"Staging file changed; file preserved".into(),pending:true})}
    let text=encode_intent(&intent).map_err(|message|PublishError{message,pending:false})?;
    let mut file=OpenOptions::new().read(true).write(true).access_mode(0x80000000|0x40000000|0x00010000).share_mode(1).custom_flags(0x00200000).create_new(true).open(marker()).map_err(|e|PublishError{message:e.to_string(),pending:false})?;
    file.write_all(text.as_bytes()).and_then(|_|file.sync_all()).map_err(|e|PublishError{message:e.to_string(),pending:true})?;
    fault("prepared");
    finish(book,&intent,file).map_err(|message|PublishError{message,pending:true})
}
pub(super) fn load()->Result<Option<Book>,String> {
    let Some((intent,marker_handle))=read_marker()? else {return Ok(None)};
    let raw=read_raw()?.ok_or("Recording schedule file disappeared")?;
    let rows=parse_inner(&raw,false)?;
    let mut book=Book{rows,raw:Some(raw),error:None};
    finish(&mut book,&intent,marker_handle)?;
    Ok(Some(book))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn verified_stage_handle_blocks_writes_and_path_deletion() {
        let root=tempfile::Builder::new().prefix("recovery-lock-454-").tempdir_in(std::env::var_os("TEMP").unwrap()).unwrap();
        let stage=root.path().join("stage.ts");let dest=root.path().join("output.ts");
        fs::write(&stage,[0x47u8;188]).unwrap();
        let (handle,id)=locked(&stage,true).unwrap();
        assert!(fs::write(&stage,b"changed").is_err());
        assert!(fs::remove_file(&stage).is_err());
        fs::hard_link(&stage,&dest).unwrap();
        let (output,output_id)=locked(&dest,false).unwrap();assert_eq!(id,output_id);
        assert!(fs::write(&dest,b"changed").is_err());
        let disposition:i32=1;
        assert_ne!(unsafe{SetFileInformationByHandle(handle.as_raw_handle().cast(),4,(&disposition as *const i32).cast(),4)},0);
        drop(output);drop(handle);
        assert!(!stage.exists());assert_eq!(fs::read(dest).unwrap(),[0x47u8;188]);
    }
}
