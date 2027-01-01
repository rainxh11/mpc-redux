//! Explicit, bounded raw-stream saving. No I/O occurs until a copy is called.
use std::{fs::{self,File,OpenOptions}, io::{self,Read,Write}, path::{Component,Path,PathBuf}, sync::atomic::{AtomicBool,AtomicU64,Ordering}, time::{Duration,Instant}};

unsafe extern "C" {
    fn redux_drive_through_init(s:*mut u64,n:usize,bytes:u64,nanos:u64)->u32;
    fn redux_drive_through_step(s:*mut u64,n:usize,now:u64,cancelled:u32,capacity:u64,out:*mut u64,out_n:usize)->u32;
    fn redux_drive_through_read(s:*mut u64,n:usize,count:u64,now:u64,cancelled:u32)->u32;
    fn redux_drive_through_written(s:*mut u64,n:usize,count:u64,now:u64,cancelled:u32)->u32;
    fn redux_drive_through_fail(s:*mut u64,n:usize,category:u64)->u32;
    fn redux_drive_through_copy(src:*const u8,src_n:usize,dst:*mut u8,dst_n:usize,n:u64)->u32;
}

#[derive(Clone,Copy,Debug)]
pub struct Limits { pub max_bytes:u64, pub max_duration:Duration }
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum StopReason { EndOfInput, ByteLimit, DurationLimit }
#[derive(Clone,Copy,Debug)]
pub struct Progress { pub bytes:u64, pub elapsed:Duration }
#[derive(Debug)]
pub struct Report { pub bytes:u64, pub elapsed:Duration, pub reason:StopReason, pub leftover_staging:Option<PathBuf> }

fn tick(start:Instant)->u64 { u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX) }
fn cancelled(flag:&AtomicBool)->u32 { flag.load(Ordering::Acquire) as u32 }
fn bad_state()->io::Error { io::Error::new(io::ErrorKind::InvalidData,"invalid Blood drive-through state") }
fn mark_failure(s:&mut [u64;8],kind:u64) { unsafe { redux_drive_through_fail(s.as_mut_ptr(),s.len(),kind); } }
fn initial_state(limits:Limits)->io::Result<[u64;8]> {
    let mut s=[0u64;8];
    let nanos=u64::try_from(limits.max_duration.as_nanos()).unwrap_or(u64::MAX);
    if unsafe { redux_drive_through_init(s.as_mut_ptr(),s.len(),limits.max_bytes,nanos) } == 0 {
        return Err(io::Error::new(io::ErrorKind::InvalidInput,"byte and duration limits must be positive"));
    }
    Ok(s)
}

/// Copy a reader into an already supplied sink. This function does not open
/// paths; the caller owns the sink and its rollback or publication semantics.
pub fn copy_stream<R:Read,W:Write,F:FnMut(Progress)>(source:&mut R,sink:&mut W,limits:Limits,cancel:&AtomicBool,mut progress:F)->io::Result<Report> {
    let mut s=initial_state(limits)?;
    let start=Instant::now();
    let mut source_buf=vec![0u8;65536];
    let mut sink_buf=vec![0u8;65536];
    let mut offset=0usize;
    let mut plan=[0u64;1];
    loop {
        let action=unsafe { redux_drive_through_step(s.as_mut_ptr(),s.len(),tick(start),cancelled(cancel),source_buf.len() as u64,plan.as_mut_ptr(),plan.len()) };
        match action {
            0=>break,
            1=>{
                let want=usize::try_from(plan[0]).ok().filter(|n|*n<=source_buf.len()).ok_or_else(bad_state)?;
                let n=match source.read(&mut source_buf[..want]) {
                    Ok(n) if n<=want=>n,
                    Ok(_)=>{mark_failure(&mut s,2); return Err(bad_state());},
                    Err(e) if e.kind()==io::ErrorKind::Interrupted=>continue,
                    Err(e)=>{mark_failure(&mut s,2); return Err(e);}
                };
                if unsafe { redux_drive_through_read(s.as_mut_ptr(),s.len(),n as u64,tick(start),cancelled(cancel)) } == 0 { return Err(bad_state()); }
                if s[6]!=0 { continue; }
                if unsafe { redux_drive_through_copy(source_buf.as_ptr(),n,sink_buf.as_mut_ptr(),sink_buf.len(),n as u64) } == 0 { mark_failure(&mut s,4); return Err(bad_state()); }
                offset=0;
            },
            2=>{
                let remaining=usize::try_from(plan[0]).ok().filter(|n|*n<=sink_buf.len().saturating_sub(offset)).ok_or_else(bad_state)?;
                let n=match sink.write(&sink_buf[offset..offset+remaining]) {
                    Ok(0)=>{mark_failure(&mut s,3); return Err(io::Error::new(io::ErrorKind::WriteZero,"stream sink wrote zero bytes"));},
                    Ok(n) if n<=remaining=>n,
                    Ok(_)=>{mark_failure(&mut s,3); return Err(bad_state());},
                    Err(e) if e.kind()==io::ErrorKind::Interrupted=>continue,
                    Err(e)=>{mark_failure(&mut s,3); return Err(e);}
                };
                if unsafe { redux_drive_through_written(s.as_mut_ptr(),s.len(),n as u64,tick(start),cancelled(cancel)) } == 0 { return Err(bad_state()); }
                offset+=n;
                progress(Progress { bytes:s[0],elapsed:Duration::from_nanos(s[3]) });
            },
            _=>{mark_failure(&mut s,4); return Err(bad_state());}
        }
    }
    let reason=match s[6] {
        1=>StopReason::EndOfInput, 2=>StopReason::ByteLimit, 3=>StopReason::DurationLimit,
        4=>return Err(io::Error::new(io::ErrorKind::Interrupted,"stream copy cancelled")),
        _=>return Err(bad_state()),
    };
    if let Err(e)=sink.flush() { mark_failure(&mut s,5); return Err(e); }
    Ok(Report { bytes:s[0],elapsed:Duration::from_nanos(s[3]),reason,leftover_staging:None })
}

static NEXT_STAGE:AtomicU64=AtomicU64::new(0);
struct Stage { path:PathBuf, file:Option<File>, armed:bool }
impl Drop for Stage {
    fn drop(&mut self) { self.file.take(); if self.armed { let _=fs::remove_file(&self.path); } }
}

// Reject network/device namespaces, Windows reserved devices, and existing
// reparse components before opening. No URLs or implicit network access.
fn local_path(path:&Path,allow_missing_leaf:bool)->io::Result<PathBuf> {
    if path.as_os_str().is_empty() { return Err(io::Error::new(io::ErrorKind::InvalidInput,"empty path")); }
    let full=if path.is_absolute() { path.to_path_buf() } else { std::env::current_dir()?.join(path) };
    let mut current=PathBuf::new();
    let parts:Vec<_>=full.components().collect();
    for (i,part) in parts.iter().enumerate() {
        match part {
            Component::Prefix(prefix)=>{
                #[cfg(windows)]
                if !matches!(prefix.kind(),std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_)) { return Err(io::Error::new(io::ErrorKind::InvalidInput,"non-local path namespace")); }
                current.push(part.as_os_str());
            },
            Component::RootDir | Component::CurDir | Component::ParentDir=>current.push(part.as_os_str()),
            Component::Normal(name)=>{
                #[cfg(windows)] {
                    let text=name.to_string_lossy();
                    if text.contains(':') { return Err(io::Error::new(io::ErrorKind::InvalidInput,"alternate streams are unsupported")); }
                    let base=text.trim_end_matches([' ','.']).split('.').next().unwrap_or("").trim_end_matches(' ').to_ascii_uppercase();
                    if matches!(base.as_str(),"CON"|"PRN"|"AUX"|"NUL"|"COM1"|"COM2"|"COM3"|"COM4"|"COM5"|"COM6"|"COM7"|"COM8"|"COM9"|"LPT1"|"LPT2"|"LPT3"|"LPT4"|"LPT5"|"LPT6"|"LPT7"|"LPT8"|"LPT9") { return Err(io::Error::new(io::ErrorKind::InvalidInput,"reserved device path")); }
                }
                current.push(name);
                match fs::symlink_metadata(&current) {
                    Ok(meta)=>{
                        if meta.file_type().is_symlink() { return Err(io::Error::new(io::ErrorKind::InvalidInput,"symlink component")); }
                        #[cfg(windows)] { use std::os::windows::fs::MetadataExt; if meta.file_attributes() & 0x400 != 0 { return Err(io::Error::new(io::ErrorKind::InvalidInput,"reparse component")); } }
                    },
                    Err(e) if e.kind()==io::ErrorKind::NotFound && allow_missing_leaf && i+1==parts.len()=>{},
                    Err(e)=>return Err(e),
                }
            }
        }
    }
    Ok(full)
}

/// Save a local source to a new output. Existing outputs are never replaced.
/// Publication uses a same-directory hard link; unsupported filesystems fail.
pub fn copy_local<F:FnMut(Progress)>(input:&Path,output:&Path,limits:Limits,cancel:&AtomicBool,progress:F)->io::Result<Report> {
    if cancel.load(Ordering::Acquire) { return Err(io::Error::new(io::ErrorKind::Interrupted,"stream copy cancelled")); }
    initial_state(limits)?;
    let input=local_path(input,false)?;
    let output=local_path(output,true)?;
    if output.file_name().is_none() { return Err(io::Error::new(io::ErrorKind::InvalidInput,"output requires a filename")); }
    match fs::symlink_metadata(&output) {
        Ok(_)=>return Err(io::Error::new(io::ErrorKind::AlreadyExists,"output already exists")),
        Err(e) if e.kind()==io::ErrorKind::NotFound=>{},
        Err(e)=>return Err(e),
    }
    let mut source=File::open(input)?;
    if !source.metadata()?.is_file() { return Err(io::Error::new(io::ErrorKind::InvalidInput,"input is not a regular file")); }
    let parent=output.parent().ok_or_else(||io::Error::new(io::ErrorKind::InvalidInput,"output has no parent"))?;
    let mut created=None;
    for _ in 0..64 {
        let id=NEXT_STAGE.fetch_add(1,Ordering::Relaxed);
        let path=parent.join(format!(".blood-save-{}-{id}.tmp",std::process::id()));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file)=>{created=Some(Stage {path,file:Some(file),armed:true}); break;},
            Err(e) if e.kind()==io::ErrorKind::AlreadyExists=>continue,
            Err(e)=>return Err(e),
        }
    }
    let mut stage=created.ok_or_else(||io::Error::new(io::ErrorKind::AlreadyExists,"cannot allocate a staging file"))?;
    let mut report=copy_stream(&mut source,stage.file.as_mut().ok_or_else(bad_state)?,limits,cancel,progress)?;
    if cancel.load(Ordering::Acquire) { return Err(io::Error::new(io::ErrorKind::Interrupted,"stream copy cancelled")); }
    stage.file.as_ref().ok_or_else(bad_state)?.sync_all()?;
    stage.file.take();
    if cancel.load(Ordering::Acquire) { return Err(io::Error::new(io::ErrorKind::Interrupted,"stream copy cancelled")); }
    fs::hard_link(&stage.path,&output)?;
    if fs::remove_file(&stage.path).is_err() { report.leftover_staging=Some(stage.path.clone()); }
    stage.armed=false;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn limits(n:u64)->Limits { Limits { max_bytes:n,max_duration:Duration::from_secs(30) } }
    fn bytes(n:usize)->Vec<u8> { (0..n).map(|i|((i*71+i/127)%251) as u8).collect() }
    fn directory()->PathBuf {
        let root=std::env::temp_dir();
        let dir=root.join(format!("drive-test-{}-{}",std::process::id(),NEXT_STAGE.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir(&dir).unwrap(); dir
    }
    fn cleanup(dir:&Path) {
        for e in fs::read_dir(dir).unwrap() { fs::remove_file(e.unwrap().path()).unwrap(); }
        fs::remove_dir(dir).unwrap();
    }
    fn no_staging(dir:&Path) { assert!(!fs::read_dir(dir).unwrap().any(|e|e.unwrap().file_name().to_string_lossy().starts_with(".blood-save-"))); }
    struct ShortRead { inner:Cursor<Vec<u8>>, size:usize }
    impl Read for ShortRead { fn read(&mut self,b:&mut[u8])->io::Result<usize> { let n=b.len().min(self.size); self.inner.read(&mut b[..n]) } }
    struct ShortWrite { bytes:Vec<u8>, size:usize }
    impl Write for ShortWrite {
        fn write(&mut self,b:&[u8])->io::Result<usize> { let n=b.len().min(self.size); self.bytes.extend_from_slice(&b[..n]); Ok(n) }
        fn flush(&mut self)->io::Result<()> { Ok(()) }
    }

    #[test]
    fn multi_megabyte_short_reads_and_short_writes_are_exact() {
        let data=bytes(3*1024*1024+123);
        let mut source=ShortRead {inner:Cursor::new(data.clone()),size:307};
        let mut sink=ShortWrite {bytes:Vec::new(),size:113};
        let cancel=AtomicBool::new(false);
        let mut last=0;
        let result=copy_stream(&mut source,&mut sink,limits(data.len() as u64+1),&cancel,|p|{assert!(p.bytes>=last);last=p.bytes;}).unwrap();
        assert_eq!(result.reason,StopReason::EndOfInput);
        assert_eq!(result.bytes,data.len() as u64);
        assert_eq!(last,result.bytes);
        assert_eq!(sink.bytes,data);
    }

    #[test]
    fn byte_limit_and_cancel_preserve_stream_progress() {
        let data=bytes(200_000);
        let mut out=Vec::new();
        let flag=AtomicBool::new(false);
        let r=copy_stream(&mut Cursor::new(&data),&mut out,limits(19_999),&flag,|_|{}).unwrap();
        assert_eq!(r.reason,StopReason::ByteLimit); assert_eq!(r.bytes,19_999); assert_eq!(out,&data[..19_999]);
        out.clear();
        let e=copy_stream(&mut Cursor::new(&data),&mut out,limits(data.len() as u64+1),&flag,|p|if p.bytes>=65536 {flag.store(true,Ordering::Release)}).unwrap_err();
        assert_eq!(e.kind(),io::ErrorKind::Interrupted);
        assert_eq!(out,&data[..65536]);
    }

    struct Slow;
    impl Read for Slow { fn read(&mut self,b:&mut[u8])->io::Result<usize> { std::thread::sleep(Duration::from_millis(4)); if !b.is_empty() { b[0]=9; Ok(1) } else { Ok(0) } } }
    struct FailingSink { zero:bool }
    impl Write for FailingSink {
        fn write(&mut self,_:&[u8])->io::Result<usize> { if self.zero { Ok(0) } else { Err(io::Error::from_raw_os_error(112)) } }
        fn flush(&mut self)->io::Result<()> { Ok(()) }
    }
    struct FailRead;
    impl Read for FailRead { fn read(&mut self,_:&mut[u8])->io::Result<usize> { Err(io::Error::from_raw_os_error(1117)) } }
    struct FailFlush;
    impl Write for FailFlush {
        fn write(&mut self,b:&[u8])->io::Result<usize> { Ok(b.len()) }
        fn flush(&mut self)->io::Result<()> { Err(io::Error::from_raw_os_error(112)) }
    }
    #[test]
    fn deadline_and_sink_failures_are_reported() {
        let flag=AtomicBool::new(false);
        let mut out=Vec::new();
        let r=copy_stream(&mut Slow,&mut out,Limits {max_bytes:10,max_duration:Duration::from_millis(1)},&flag,|_|{}).unwrap();
        assert_eq!(r.reason,StopReason::DurationLimit); assert_eq!(r.bytes,0); assert!(out.is_empty());
        for zero in [true,false] {
            let e=copy_stream(&mut Cursor::new([1,2]),&mut FailingSink{zero},limits(10),&flag,|_|{}).unwrap_err();
            if zero {assert_eq!(e.kind(),io::ErrorKind::WriteZero);} else {assert_eq!(e.raw_os_error(),Some(112));}
        }
        assert_eq!(copy_stream(&mut FailRead,&mut Vec::new(),limits(10),&flag,|_|{}).unwrap_err().raw_os_error(),Some(1117));
        assert_eq!(copy_stream(&mut Cursor::new([1,2]),&mut FailFlush,limits(10),&flag,|_|{}).unwrap_err().raw_os_error(),Some(112));
    }

    #[test]
    fn local_copy_is_exact_and_does_not_overwrite_or_alias_input() {
        let dir=directory(); let input=dir.join("input.bin"); let output=dir.join("output.bin");
        let data=bytes(5*1024*1024+99); fs::write(&input,&data).unwrap();
        let flag=AtomicBool::new(false);
        let r=copy_local(&input,&output,limits(data.len() as u64+1),&flag,|_|{}).unwrap();
        assert_eq!(r.reason,StopReason::EndOfInput); assert_eq!(r.bytes,data.len() as u64);
        assert!(r.leftover_staging.is_none()); assert_eq!(fs::read(&output).unwrap(),data);
        assert_eq!(copy_local(&input,&output,limits(10),&flag,|_|{}).unwrap_err().kind(),io::ErrorKind::AlreadyExists);
        assert_eq!(copy_local(&input,&input,limits(10),&flag,|_|{}).unwrap_err().kind(),io::ErrorKind::AlreadyExists);
        let alias=dir.join("alias.bin"); fs::hard_link(&input,&alias).unwrap();
        assert_eq!(copy_local(&input,&alias,limits(10),&flag,|_|{}).unwrap_err().kind(),io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&input).unwrap(),data); no_staging(&dir); cleanup(&dir);
    }

    #[test]
    fn local_cancel_collision_and_io_failures_remove_staging() {
        let dir=directory(); let input=dir.join("input.bin"); let output=dir.join("output.bin");
        fs::write(&input,bytes(200_000)).unwrap(); let flag=AtomicBool::new(false);
        flag.store(true,Ordering::Release);
        assert_eq!(copy_local(&input,&output,limits(300_000),&flag,|_|{}).unwrap_err().kind(),io::ErrorKind::Interrupted);
        assert!(!output.exists()); no_staging(&dir);
        flag.store(false,Ordering::Release);
        let e=copy_local(&input,&output,limits(300_000),&flag,|_|flag.store(true,Ordering::Release)).unwrap_err();
        assert_eq!(e.kind(),io::ErrorKind::Interrupted); assert!(!output.exists()); no_staging(&dir);
        flag.store(false,Ordering::Release);
        let mut created=false;
        let e=copy_local(&input,&output,limits(300_000),&flag,|_|if !created {fs::write(&output,b"keep").unwrap(); created=true;}).unwrap_err();
        assert_eq!(e.kind(),io::ErrorKind::AlreadyExists); assert_eq!(fs::read(&output).unwrap(),b"keep"); no_staging(&dir);
        let missing=dir.join("missing").join("out.bin");
        assert!(copy_local(&input,&missing,limits(10),&flag,|_|{}).is_err()); assert!(!missing.exists()); no_staging(&dir);
        cleanup(&dir);
    }
    #[test]
    fn local_limit_commits_bounded_prefix_and_invalid_limits_do_not_create_files() {
        let dir=directory(); let input=dir.join("input.bin"); let output=dir.join("output.bin");
        let data=bytes(1000); fs::write(&input,&data).unwrap(); let flag=AtomicBool::new(false);
        let invalid=Limits {max_bytes:0,max_duration:Duration::from_secs(1)};
        assert_eq!(copy_local(&input,&output,invalid,&flag,|_|{}).unwrap_err().kind(),io::ErrorKind::InvalidInput);
        assert!(!output.exists()); no_staging(&dir);
        let r=copy_local(&input,&output,limits(31),&flag,|_|{}).unwrap();
        assert_eq!(r.reason,StopReason::ByteLimit); assert_eq!(r.bytes,31);
        assert_eq!(fs::read(&output).unwrap(),&data[..31]); no_staging(&dir); cleanup(&dir);
    }
}
