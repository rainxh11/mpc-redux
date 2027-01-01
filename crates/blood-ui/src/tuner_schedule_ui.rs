//! Schedule UI ABI. Snapshots prevent stale channel and schedule actions.
use super::*;

#[derive(Default)]
struct Sources { revision:u64, scan_generation:u64, rows:Vec<Channel> }
#[derive(Default)]
struct View { revision:u64, rows:Vec<Schedule> }
thread_local! {
    static SOURCES:RefCell<Sources>=RefCell::new(Sources::default());
    static VIEW:RefCell<View>=RefCell::new(View::default());
}
unsafe extern "C" {
    fn redux_tuner_schedule_identity(f:u32,s:u32,t:u32,n:u32,kf:u32,ks:u32,kt:u32,kn:u32,verified:u32)->u32;
    fn redux_tuner_schedule_source(index:u64,count:u64,view:u64,current:u64,eligible:u32,unchanged:u32)->u32;
    fn redux_tuner_schedule_capability(broadcast:u32,verified:u32,absolute:u32,exists:u32)->u32;
}
fn eligibility(c:&Channel)->Result<(),&'static str> {
    let broadcast=tuner_live::Broadcast::parse(&c.source.to_string_lossy()).is_some();
    let local=tuner_schedule_store::local_path(&c.source) && c.source.to_str().is_some();
    let exists=if broadcast || !local {false} else {c.source.is_file()};
    match unsafe{redux_tuner_schedule_capability(broadcast.into(),c.verified.into(),local.into(),exists.into())} {
        0=>Ok(()),1=>Err("Live tuner recording is not supported yet"),_=>Err("Local channel source is unavailable or unverified")
    }
}
#[repr(C)]
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(super) struct BroadcastIdentity {pub frequency:u32,pub bandwidth:u32,pub service:u32,pub transport:u32,pub network:u32}
impl From<tuner_live::Broadcast> for BroadcastIdentity {
    fn from(s:tuner_live::Broadcast)->Self {Self{frequency:s.frequency,bandwidth:s.bandwidth,service:s.service.into(),transport:s.transport.into(),network:s.network.into()}}
}
// This is a read-only identity query, not permission to schedule or tune.
pub(super) fn selected_broadcast(index:u64,revision:u64)->Option<tuner_live::Broadcast> {
    SOURCES.with(|s| {
        let s=s.borrow();let snapshot=s.rows.get(usize::try_from(index.checked_sub(1)?).ok()?)?;
        let spec=tuner_live::Broadcast::parse(snapshot.source.to_str()?)?;
        let k=snapshot.key;
        if unsafe{redux_tuner_schedule_identity(spec.frequency,spec.service.into(),spec.transport.into(),spec.network.into(),k.frequency,k.service,k.transport,k.network,snapshot.verified.into())}!=1 {return None}
        let current=NAV.with(|n|n.borrow().saved.iter().filter(|c|equal(c.key,k)).cloned().collect::<Vec<_>>());
        let same=NAV.with(|n|n.borrow().scan_generation==s.scan_generation) && current.len()==1 && current[0].source==snapshot.source && current[0].name==snapshot.name && current[0].verified==snapshot.verified;
        if unsafe{redux_tuner_schedule_source(index,s.rows.len() as u64,revision,s.revision,1,same.into())}!=1 {return None}
        Some(spec)
    })
}
// Private coordinator entry point; no user ABI enables live scheduling yet.
pub(super) fn prepare_broadcast(index:u64,revision:u64,start:i64,end:i64,now:i64,destination:&Path)->Result<u64,String> {
    let spec=selected_broadcast(index,revision).ok_or("Broadcast source is stale or invalid")?;
    let name=SOURCES.with(|s|s.borrow().rows.get((index-1) as usize).map(|c|c.name.clone())).ok_or("Broadcast source is stale")?;
    tuner_schedule_store::add_broadcast(start,end,now,spec,destination,&name)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_tuner_schedule_broadcast_identity(index:u64,revision:u64,out:*mut BroadcastIdentity)->i32 {
    let Some(out)=(unsafe{out.as_mut()}) else{return 0};
    let Some(spec)=selected_broadcast(index,revision) else{return 0};
    *out=spec.into();1
}
type SourceVisit=extern "C" fn(*mut c_void,u64,*const u16,*const u16,i32,*const u16,i32,u32,u32,u32,u32);
type ScheduleVisit=extern "C" fn(*mut c_void,u64,i64,i64,i32,*const u16,*const u16);

#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_tuner_schedule_sources(ctx:*mut c_void,visit:Option<SourceVisit>,revision:*mut u64)->i32 {
    let Some(visit)=visit else{return 0};
    let Some(revision)=(unsafe{revision.as_mut()}) else{return 0};
    let (rows,scan_generation)=NAV.with(|n|{let n=n.borrow();(n.saved.clone(),n.scan_generation)});
    let version=SOURCES.with(|s| {
        let mut s=s.borrow_mut();
        let next=tuner_scan_policy::generation(s.revision)?;
        s.revision=next;s.scan_generation=scan_generation;s.rows=rows.clone();Some(next)
    });
    let Some(version)=version else{return 0};
    *revision=version;
    for (i,c) in rows.iter().enumerate() {
        let (eligible,reason)=match eligibility(c) {Ok(())=>(1,""),Err(reason)=>(0,reason)};
        let name=crate::wide(&c.name);
        let source=crate::wide(&c.source.to_string_lossy());
        let reason=crate::wide(reason);
        visit(ctx,i as u64+1,name.as_ptr(),source.as_ptr(),eligible,reason.as_ptr(),c.key.pref,c.key.frequency,c.key.service,c.key.transport,c.key.network);
    }
    1
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_tuner_schedule_add(index:u64,revision:u64,start:i64,end:i64,destination:*const u16)->u64 {
    if destination.is_null(){crate::set_error("Choose a destination file");return 0}
    let dest=PathBuf::from(unsafe{crate::wide_string(destination)});
    let selected=SOURCES.with(|s| {
        let s=s.borrow();
        let snapshot=usize::try_from(index.checked_sub(1)?).ok().and_then(|i|s.rows.get(i))?;
        let current=NAV.with(|n|n.borrow().saved.iter().filter(|c|equal(c.key,snapshot.key)).cloned().collect::<Vec<_>>());
        let same=NAV.with(|n|n.borrow().scan_generation==s.scan_generation) && current.len()==1 && current[0].source==snapshot.source && current[0].name==snapshot.name && current[0].verified==snapshot.verified;
        let eligible=eligibility(snapshot).is_ok();
        if unsafe{redux_tuner_schedule_source(index,s.rows.len() as u64,revision,s.revision,eligible.into(),same.into())}!=1 {return None}
        Some(snapshot.clone())
    });
    let Some(source)=selected else{crate::set_error("Channel is unavailable, unsupported or the view is stale");return 0};
    let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok().and_then(|d|i64::try_from(d.as_secs()).ok());
    let Some(now)=now else{crate::set_error("The system clock is unavailable");return 0};
    match tuner_schedule_store::add_named(start,end,now,&source.source,&dest,&source.name) {
        Ok(id)=>id,Err(e)=>{crate::set_error(&e);0}
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_tuner_schedule_read(ctx:*mut c_void,visit:Option<ScheduleVisit>,revision:*mut u64)->i32 {
    let Some(visit)=visit else{return 0};
    let Some(revision)=(unsafe{revision.as_mut()}) else{return 0};
    let rows=match tuner_schedule_store::checked(){Ok(rows)=>rows,Err(e)=>{crate::set_error(&e);return 0}};
    let version=VIEW.with(|v| {
        let mut v=v.borrow_mut();let next=tuner_scan_policy::generation(v.revision)?;
        v.revision=next;v.rows=rows.clone();Some(next)
    });
    let Some(version)=version else{return 0};
    *revision=version;
    for s in rows {
        let name=crate::wide(&s.channel);let destination=crate::wide(&s.destination.to_string_lossy());
        visit(ctx,s.id,s.start,s.end,s.state,name.as_ptr(),destination.as_ptr());
    }
    1
}
// 1 = broadcast identity, 2 = local source, 0 = stale/invalid view.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_tuner_schedule_read_identity(id:u64,revision:u64,out:*mut BroadcastIdentity)->i32 {
    let Some(out)=(unsafe{out.as_mut()}) else{return 0};
    VIEW.with(|v| {
        let v=v.borrow();
        if revision==0 || revision!=v.revision {return 0}
        let Ok(rows)=tuner_schedule_store::checked() else{return 0};
        if rows!=v.rows {return 0}
        let Some(row)=rows.iter().find(|row|row.id==id) else{return 0};
        match row.broadcast {Some(spec)=>{*out=spec.into();1},None=>2}
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_tuner_schedule_cancel(id:u64,revision:u64)->i32 {
    let result=VIEW.with(|v|{let v=v.borrow();tuner_schedule_store::cancel_at(id,revision,v.revision,&v.rows)});
    match result {Ok(())=>1,Err(e)=>{crate::set_error(&e);0}}
}
