//! Persistent local-file schedules. File access stays here; Blood chooses IDs,
//! overlap, transitions and eligibility. No recording starts during loading.
use super::*;
use std::{fs,io::{Read,Write},sync::atomic::{AtomicU64,Ordering as AtomicOrdering}};
#[path = "tuner_schedule_recovery.rs"]
mod recovery;

unsafe extern "C" {
    fn redux_tuner_schedule_ids(ids:*mut u64,len:usize)->u32;
    fn redux_tuner_schedule_next_id(ids:*const u64,len:usize)->u64;
    fn redux_tuner_schedule_row(start:i64,end:i64,state:i32,id:u64,legacy:u32)->u32;
}

#[derive(Clone,Debug,PartialEq,Eq)]
pub struct Schedule { pub id:u64,pub start:i64,pub end:i64,pub source:PathBuf,pub destination:PathBuf,pub state:i32,pub channel:String, pub(super) broadcast:Option<tuner_live::Broadcast> }
pub(super) fn schedule_file()->PathBuf { device_profile_dir().join("blood-recording-schedules-v1.tsv") }
pub(super) fn local_path(path:&Path)->bool {
    #[cfg(windows)]
    { matches!(path.components().next(),Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_))) && path.is_absolute() }
    #[cfg(not(windows))]
    {path.is_absolute() && !path.to_string_lossy().starts_with("//")}
}

fn parse(text:&str)->Result<Vec<Schedule>,String> {parse_inner(text,true)}
fn parse_inner(text:&str,reload:bool)->Result<Vec<Schedule>,String> {
    if text.len()>16*1024*1024 {return Err("Schedule file is too large".into())}
    let mut rows=Vec::new();
    for line in text.lines() {
        if rows.len()>=10000 {return Err("Too many schedules".into())}
        let p:Vec<_>=line.split('\t').collect();
        if p.len()!=5 && p.len()!=7 && p.len()!=8 {return Err("Invalid schedule file".into())}
        let start=p[0].parse::<i64>().map_err(|_|"Invalid schedule start")?;
        let end=p[1].parse::<i64>().map_err(|_|"Invalid schedule end")?;
        let persisted=p[2].parse::<i32>().map_err(|_|"Invalid schedule state")?;
        let state=if reload {tuner_scan_policy::schedule_reload(persisted).ok_or("Invalid schedule state")?} else {persisted};
        let source=PathBuf::from(p[3]);let destination=PathBuf::from(p[4]);
        if !destination.is_absolute() || !safe_field(p[3]) || !safe_field(p[4]) {return Err("Invalid schedule row".into())}
        let (id,channel)=if p.len()>=7 {
            let id=p[5].parse::<u64>().map_err(|_|"Invalid schedule ID")?;
            if !safe_field(p[6]) {return Err("Invalid schedule identity".into())}
            (id,p[6].to_owned())
        } else {
            (0,source.file_name().and_then(|s|s.to_str()).filter(|s|safe_field(s)).unwrap_or("Local source").to_owned())
        };
        let broadcast=if p.len()==8 {
            if p[7]!="bda-dvbt" {return Err("Invalid schedule source type".into())}
            Some(tuner_live::Broadcast::parse(p[3]).ok_or("Invalid broadcast identity")?)
        } else {
            if !source.is_absolute() {return Err("Invalid local schedule source".into())}
            None
        };
        if unsafe{redux_tuner_schedule_row(start,end,state,id,u32::from(p.len()==5))}!=1 {return Err("Invalid schedule row".into())}
        rows.push(Schedule{id,start,end,source,destination,state,channel,broadcast});
    }
    let mut ids:Vec<u64>=rows.iter().map(|s|s.id).collect();
    if unsafe{redux_tuner_schedule_ids(ids.as_mut_ptr(),ids.len())}!=1 {return Err("Invalid or exhausted schedule IDs".into())}
    for (row,id) in rows.iter_mut().zip(ids) {row.id=id;}
    Ok(rows)
}
fn read_raw()->Result<Option<String>,String> {
    let file=match fs::File::open(schedule_file()) {Ok(f)=>f,Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(None),Err(e)=>return Err(e.to_string())};
    let mut bytes=Vec::new();
    file.take(16*1024*1024+1).read_to_end(&mut bytes).map_err(|e|e.to_string())?;
    if bytes.len()>16*1024*1024 {return Err("Schedule file is too large".into())}
    String::from_utf8(bytes).map(Some).map_err(|_|"Invalid UTF-8 schedule file".into())
}
#[cfg(test)]
pub(super) fn load_schedules()->Vec<Schedule> { read_raw().ok().flatten().and_then(|s|parse(&s).ok()).unwrap_or_default() }
fn encode(items:&[Schedule])->Result<String,String> {
    let mut text=String::new();
    for s in items {
        let src=s.source.to_str().ok_or("Invalid source path")?;
        let dst=s.destination.to_str().ok_or("Invalid destination path")?;
        if unsafe{redux_tuner_schedule_row(s.start,s.end,s.state,s.id,0)}!=1 || !s.destination.is_absolute() || !safe_field(src) || !safe_field(dst) || !safe_field(&s.channel) {return Err("Invalid schedule row".into())}
        match s.broadcast {
            Some(spec) if spec.stored()==src && tuner_live::Broadcast::parse(src)==Some(spec) => text.push_str(&format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\tbda-dvbt\n",s.start,s.end,s.state,src,dst,s.id,s.channel)),
            None if s.source.is_absolute() => text.push_str(&format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\n",s.start,s.end,s.state,src,dst,s.id,s.channel)),
            _=>return Err("Invalid schedule source identity".into()),
        }
    }
    if text.len()>16*1024*1024 {return Err("Schedule file is too large".into())}
    Ok(text)
}
struct Book { rows:Vec<Schedule>,raw:Option<String>,error:Option<String> }
impl Book {
    fn load()->Self {
        match recovery::load().and_then(|recovered|{let raw=match recovered {Some(book)=>book.raw,None=>read_raw()?};let rows=match &raw {Some(s)=>parse(s)?,None=>Vec::new()};Ok((rows,raw))}) {
            Ok((rows,raw))=>Self{rows,raw,error:None},
            Err(error)=>Self{rows:Vec::new(),raw:None,error:Some(error)},
        }
    }
    fn check(&self)->Result<(),String> {
        if let Some(error)=&self.error {return Err(format!("Schedules preserved: {error}"))}
        if read_raw()? != self.raw {return Err("Schedules changed outside the player; restart to reload".into())}
        Ok(())
    }
    fn commit(&mut self,rows:Vec<Schedule>)->Result<(),String> {
        self.check()?;
        let text=encode(&rows)?;
        let path=schedule_file();let parent=path.parent().ok_or("Invalid schedule directory")?;
        fs::create_dir_all(parent).map_err(|e|e.to_string())?;
        static NEXT:AtomicU64=AtomicU64::new(0);
        let tmp=parent.join(format!(".blood-schedules-{}-{}.tmp",std::process::id(),NEXT.fetch_add(1,AtomicOrdering::Relaxed)));
        let result=(||->std::io::Result<()> {
            let mut f=fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
            f.write_all(text.as_bytes())?;f.sync_all()?;drop(f);
            fs::rename(&tmp,&path)
        })();
        if let Err(e)=result {let _=fs::remove_file(&tmp);return Err(e.to_string())}
        self.rows=rows;self.raw=Some(text);Ok(())
    }
}
thread_local! {static BOOK:RefCell<Book>=RefCell::new(Book::load());}
pub(super) fn checked()->Result<Vec<Schedule>,String> {BOOK.with(|b|{let b=b.borrow();b.check()?;Ok(b.rows.clone())})}
pub(super) use recovery::{Identity,PublishError};
pub(super) fn stage_identity(file:&fs::File)->Result<Identity,String> {recovery::handle_identity(file)}
pub(super) fn discard_open(file:&fs::File)->Result<(),String> {recovery::discard_open(file)}
pub(super) fn discard_stage(path:&Path,id:Identity)->Result<(),String> {recovery::discard_stage(path,id)}
pub(super) fn publish(snapshot:&[Schedule],id:u64,stage:&Path,identity:Identity)->Result<(),PublishError> {
    BOOK.with(|b|recovery::publish(&mut b.borrow_mut(),snapshot,id,stage,identity))
}
fn commit(rows:Vec<Schedule>)->Result<(),String> {BOOK.with(|b|b.borrow_mut().commit(rows))}

pub fn add_schedule(start:i64,end:i64,now:i64,source:&Path,destination:&Path)->Result<(),String> {
    let name=source.file_name().and_then(|s|s.to_str()).filter(|s|safe_field(s)).unwrap_or("Local source");
    add_named(start,end,now,source,destination,name).map(|_|())
}
pub(super) fn add_named(start:i64,end:i64,now:i64,source:&Path,destination:&Path,channel:&str)->Result<u64,String> {
    if unsafe {redux_devices_schedule_valid(start,end,now)}==0 || !safe_field(channel) {return Err("Invalid schedule time or channel".into())}
    if !local_path(source) || !local_path(destination) || !source.is_file() || !output_available(destination) {return Err("Choose an existing local source and a new local output".into())}
    let mut rows=checked()?;
    match tuner_scan_policy::schedule_add(&rows,start,end,now,destination) {
        0=>(),1=>return Err("A schedule already uses this destination".into()),
        2=>return Err("A schedule already overlaps this recording".into()),_=>return Err("Invalid schedule time range".into()),
    }
    let ids:Vec<u64>=rows.iter().map(|s|s.id).collect();
    let id=unsafe{redux_tuner_schedule_next_id(ids.as_ptr(),ids.len())};
    if id==0 {return Err("Schedule IDs are exhausted".into())}
    rows.push(Schedule{id,start,end,source:source.to_owned(),destination:destination.to_owned(),state:0,channel:channel.to_owned(),broadcast:None});
    commit(rows)?;Ok(id)
}
// Coordinator-only preparation. The UI ABI never calls this while live capture is unavailable.
pub(super) fn add_broadcast(start:i64,end:i64,now:i64,spec:tuner_live::Broadcast,destination:&Path,channel:&str)->Result<u64,String> {
    if unsafe{redux_devices_schedule_valid(start,end,now)}==0 || !safe_field(channel) || tuner_live::Broadcast::parse(&spec.stored())!=Some(spec) {return Err("Invalid schedule time, channel or broadcast identity".into())}
    if !local_path(destination) || !output_available(destination) {return Err("Choose a new local output".into())}
    let mut rows=checked()?;
    match tuner_scan_policy::schedule_add(&rows,start,end,now,destination) {
        0=>(),1=>return Err("A schedule already uses this destination".into()),
        2=>return Err("A schedule already overlaps this recording".into()),_=>return Err("Invalid schedule time range".into()),
    }
    let ids:Vec<u64>=rows.iter().map(|s|s.id).collect();
    let id=unsafe{redux_tuner_schedule_next_id(ids.as_ptr(),ids.len())};
    if id==0 {return Err("Schedule IDs are exhausted".into())}
    rows.push(Schedule{id,start,end,source:PathBuf::from(spec.stored()),destination:destination.to_owned(),state:0,channel:channel.to_owned(),broadcast:Some(spec)});
    commit(rows)?;Ok(id)
}
// Compare the complete snapshot before persisting any coordinator transition.
pub(super) fn transition(snapshot:&[Schedule],id:u64,state:i32)->Result<Vec<Schedule>,String> {
    let mut rows=checked()?;
    if rows!=snapshot {return Err("Schedule snapshot is stale".into())}
    let row=rows.iter_mut().find(|s|s.id==id).ok_or("Unknown schedule")?;
    unsafe extern "C" {fn redux_tuner_schedule_stream_transition(old:i32,next:i32)->u32;}
    if unsafe{redux_tuner_schedule_stream_transition(row.state,state)}!=1 {return Err("Invalid schedule transition".into())}
    row.state=state;commit(rows.clone())?;Ok(rows)
}
pub(super) fn cancel_at(id:u64,view:u64,current:u64,snapshot:&[Schedule])->Result<(),String> {
    unsafe extern "C" {fn redux_tuner_schedule_cancel(ids:*const u64,ids_len:usize,states:*const i32,states_len:usize,id:u64,view:u64,current:u64)->u64;}
    let mut rows=checked()?;
    if rows!=snapshot {return Err("Schedule view is stale".into())}
    let ids:Vec<u64>=rows.iter().map(|s|s.id).collect();let states:Vec<i32>=rows.iter().map(|s|s.state).collect();
    let index=unsafe{redux_tuner_schedule_cancel(ids.as_ptr(),ids.len(),states.as_ptr(),states.len(),id,view,current)};
    let i=usize::try_from(index.checked_sub(1).ok_or("Schedule cannot be cancelled")?).map_err(|_|"Invalid schedule")?;
    rows[i].state=4;commit(rows)
}
pub fn schedules()->Vec<Schedule> {checked().unwrap_or_default()}
pub fn poll_schedules(now:i64)->Result<(),String> {
    let mut rows=checked()?;
    if let Some((i,action @ (1|2)))=tuner_scan_policy::schedule_poll(&rows,now) {
        if action==2 {CAPTURE.with(|c|if let Some(j)=&c.borrow().job {j.cancel.store(1,Ordering::Relaxed)});}
        if let Some(result)=capture_status() {
            rows[i].state=tuner_scan_policy::schedule_finish(result.is_ok());
            commit(rows)?;result?;
        }
        return Ok(());
    }
    if let Some((i,action @ (3|4)))=tuner_scan_policy::schedule_poll(&rows,now) {
        if action==4 {rows[i].state=3;commit(rows)?;return Err("Scheduled recording window elapsed".into())}
        let item=rows[i].clone();
        if item.broadcast.is_some() {
            rows[i].state=3;commit(rows)?;
            return Err("Scheduled live tuner recording is not supported yet".into());
        }
        select_file_capture(&item.source,&item.destination)?;
        rows[i].state=1;commit(rows.clone())?;
        if let Err(e)=start_capture() {rows[i].state=3;commit(rows)?;return Err(e)}
    }
    Ok(())
}
