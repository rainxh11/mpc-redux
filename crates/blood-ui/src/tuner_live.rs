//! Navigation-authorized live DVB-T transport and bounded decoder reader.
use std::{collections::HashMap, io::{self,Read}, sync::{Arc,Mutex,OnceLock,atomic::{AtomicBool,AtomicI64,AtomicU64,Ordering},mpsc::{self,SyncSender,TrySendError,RecvTimeoutError}}, time::Duration};
use crate::decode::Cancel;
use super::tuner_graph::Graph;
#[path = "tuner_service.rs"]
mod tuner_service;
#[path = "tuner_record.rs"]
mod tuner_record;
pub(super) use tuner_record::{open_recording,Recording,RecordingStop};

unsafe extern "C" { fn redux_tuner_broadcast_valid(frequency:u32,bandwidth:u32,service:u32,transport:u32,network:u32)->i32; }
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(super) struct Broadcast { pub frequency:u32,pub bandwidth:u32,pub service:u16,pub transport:u16,pub network:u16 }
impl Broadcast {
    pub fn new(frequency:u32,bandwidth:u32,service:u32,transport:u32,network:u32)->Option<Self> {
        if unsafe { redux_tuner_broadcast_valid(frequency,bandwidth,service,transport,network) }==0 { return None; }
        Some(Self { frequency,bandwidth,service:service as u16,transport:transport as u16,network:network as u16 })
    }
    pub fn stored(self)->String { format!("bda-dvbt:{}:{}:{}:{}:{}",self.frequency,self.bandwidth,self.service,self.transport,self.network) }
    pub fn parse(s:&str)->Option<Self> {
        let tail=s.strip_prefix("bda-dvbt:")?; let mut parts=tail.split(':');
        let f=parts.next()?.parse().ok()?;let b=parts.next()?.parse().ok()?;let s=parts.next()?.parse().ok()?;let t=parts.next()?.parse().ok()?;let n=parts.next()?.parse().ok()?;
        if parts.next().is_some() { return None; }
        let result=Self::new(f,b,s,t,n)?;
        (result.stored()==format!("bda-dvbt:{tail}")).then_some(result)
    }
}
static NEXT:AtomicU64=AtomicU64::new(1);
static PENDING:OnceLock<Mutex<HashMap<String,(Broadcast,std::time::Instant)>>>=OnceLock::new();
fn pending()->&'static Mutex<HashMap<String,(Broadcast,std::time::Instant)>> { PENDING.get_or_init(||Mutex::new(HashMap::new())) }
/// A handoff is minted only from an explicit, validated navigation action.
pub(super) fn issue(spec:Broadcast)->Result<String,String> {
    let mut map=pending().lock().map_err(|_| "Broadcast handoff is unavailable")?;
    map.retain(|_,(_,issued)| issued.elapsed()<Duration::from_secs(120));
    if map.len()>=32 { return Err("Too many pending broadcast requests".into()); }
    let mut id=NEXT.load(Ordering::Relaxed);
    loop {
        let next=id.checked_add(1).ok_or("Broadcast handoff sequence exhausted")?;
        match NEXT.compare_exchange_weak(id,next,Ordering::Relaxed,Ordering::Relaxed) { Ok(_)=>break, Err(actual)=>id=actual }
    }
    let path=format!("bda-live:{}:{id}",std::process::id());
    map.insert(path.clone(),(spec,std::time::Instant::now())); Ok(path)
}
pub fn revoke(path:&str) { if let Ok(mut map)=pending().lock() { map.remove(path); } }
pub fn is_broadcast(path:&str)->bool { path.get(..9).is_some_and(|p|p.eq_ignore_ascii_case("bda-live:")) || path.get(..9).is_some_and(|p|p.eq_ignore_ascii_case("bda-dvbt:")) }
fn consume(path:&str)->Result<Broadcast,String> {
    if !path.starts_with("bda-live:") { return Err("Broadcast path was not issued by navigation".into()); }
    let (spec,issued)=pending().lock().map_err(|_|"Broadcast handoff is unavailable")?.remove(path).ok_or("Broadcast request is missing or expired")?;
    if issued.elapsed()>=Duration::from_secs(120) { return Err("Broadcast request is missing or expired".into()); }
    Ok(spec)
}

type Item=Result<Vec<u8>,String>;
struct LiveReader { receiver:mpsc::Receiver<Item>, cancel:Cancel, stop:Arc<AtomicBool>, current:Vec<u8>, offset:usize, terminal:bool }
impl Drop for LiveReader { fn drop(&mut self) { self.stop.store(true,Ordering::Release); } }
impl Read for LiveReader {
    fn read(&mut self,out:&mut [u8])->io::Result<usize> {
        if out.is_empty() {return Ok(0)}
        loop {
            if self.cancel.cancelled() || self.stop.load(Ordering::Acquire) { return Err(io::Error::new(io::ErrorKind::Interrupted,"Broadcast cancelled")); }
            if self.offset<self.current.len() {
                let n=(self.current.len()-self.offset).min(out.len());
                out[..n].copy_from_slice(&self.current[self.offset..self.offset+n]);self.offset+=n;return Ok(n);
            }
            if self.terminal {return Ok(0)}
            let received=self.receiver.recv_timeout(Duration::from_millis(50));
            if self.cancel.cancelled() || self.stop.load(Ordering::Acquire) { return Err(io::Error::new(io::ErrorKind::Interrupted,"Broadcast cancelled")); }
            match received {
                Ok(Ok(bytes)) if !bytes.is_empty() => {self.current=bytes;self.offset=0;}
                Ok(Ok(_)) => (),
                Ok(Err(error)) => {self.terminal=true;return Err(io::Error::other(error));}
                Err(RecvTimeoutError::Timeout)=>(),
                Err(RecvTimeoutError::Disconnected)=>{self.terminal=true;return Err(io::Error::new(io::ErrorKind::UnexpectedEof,"Broadcast source stopped"));},
            }
        }
    }
}
fn send(tx:&SyncSender<Item>, mut item:Item, stop:&AtomicBool, cancel:&Cancel)->bool {
    loop {
        if stop.load(Ordering::Acquire)||cancel.cancelled(){return false;}
        match tx.try_send(item) {
            Ok(())=>return true,
            Err(TrySendError::Disconnected(_))=>return false,
            Err(TrySendError::Full(returned))=>{item=returned;std::thread::sleep(Duration::from_millis(20));}
        }
    }
}
fn spawn_reader<F>(cancel:&Cancel, work:F)->Result<LiveReader,String>
where F:FnOnce(SyncSender<Item>,Arc<AtomicBool>,Cancel)+Send+'static {
    if cancel.cancelled(){return Err("Broadcast opening cancelled".into())}
    let (tx,receiver)=mpsc::sync_channel(2);
    let stop=Arc::new(AtomicBool::new(false));let thread_stop=stop.clone();let thread_cancel=cancel.clone();
    std::thread::Builder::new().name("blood-bda-live".into()).spawn(move||work(tx,thread_stop,thread_cancel)).map_err(|e|e.to_string())?;
    Ok(LiveReader {receiver,cancel:cancel.clone(),stop,current:Vec::new(),offset:0,terminal:false})
}
/// Consumes a one-use navigation handoff and opens BDA on its own COM thread.
fn open_reader(path:&str,cancel:&Cancel)->Result<(LiveReader,Broadcast),String> {
    let spec=consume(path)?;
    let reader=spawn_reader(cancel,move|tx,stop,cancel| {
        if cancel.cancelled()||stop.load(Ordering::Acquire){return;}
        if cfg!(test) {let _=send(&tx,Err("BDA hardware is disabled in unit tests".into()),&stop,&cancel);return;}
        let result=(||->Result<(),String>{
            let mut graph=Graph::open_wait(4*1024*1024,||cancel.cancelled()||stop.load(Ordering::Acquire))?;
            if cancel.cancelled()||stop.load(Ordering::Acquire){return Ok(());}
            graph.start(spec.frequency,spec.bandwidth)?;
            while !cancel.cancelled()&&!stop.load(Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(20));
                let (data,truncated)=graph.read_pending()?;
                if truncated {return Err("Broadcast input overflowed while the decoder was reading".into());}
                if !data.is_empty() && !send(&tx,Ok(data),&stop,&cancel){break;}
            }
            let _=graph.stop()?;
            Ok(())
        })();
        if let Err(error)=result {let _=send(&tx,Err(error),&stop,&cancel);}
    })?;
    Ok((reader,spec))
}
/// The existing path returns an unobserved reader and retains its one-use semantics.
pub fn open_broadcast(path:&str,cancel:&Cancel)->Result<impl Read+Send+'static,String> {
    let (reader,_)=open_reader(path,cancel)?;
    Ok(reader)
}
/// Open the same stream and obtain a one-slot, coalesced metadata handle.
pub fn open_broadcast_with_updates(path:&str,cancel:&Cancel)->Result<(impl Read+Send+'static,BroadcastUpdates),String> {
    let (reader,spec)=open_reader(path,cancel)?;
    observed(reader,spec,path)
}
#[cfg(test)]
mod tests {
 use super::*;
 #[test] fn stored_identifiers_and_handoffs_fail_closed() {
  let spec=Broadcast::new(474000,8000,27,5,1).unwrap();assert_eq!(Broadcast::parse(&spec.stored()),Some(spec));
  assert!(Broadcast::parse("bda-dvbt:474000:8000:0:5:1").is_none());assert!(Broadcast::parse("bda-dvbt:0474000:8000:27:5:1").is_none());
  assert!(is_broadcast("BDA-LIVE:forged"));assert!(is_broadcast(&spec.stored()));
  assert!(consume(&spec.stored()).is_err());assert!(consume("bda-live:forged").is_err());
  let cancel=Cancel::default();assert!(open_broadcast("bda-live:forged",&cancel).is_err());
  let path=issue(spec).unwrap();assert_eq!(consume(&path).unwrap(),spec);assert!(consume(&path).is_err());
  let path=issue(spec).unwrap();cancel.cancel();assert!(open_broadcast(&path,&cancel).is_err());assert!(consume(&path).is_err());
 }
 #[test]
 #[ignore = "requires an isolated synthetic MPEG-TS fixture"]
 fn synthetic_transport_crosses_same_live_reader_without_hardware() {
  let fixture=crate::fixtures::Media::broadcast("live-input.ts");
  let expected=std::fs::read(&fixture.0).unwrap();let input=expected.clone();
  let cancel=Cancel::default();
  let mut reader=spawn_reader(&cancel,move|tx,stop,cancel| {for chunk in input.chunks(353) {if !send(&tx,Ok(chunk.to_vec()),&stop,&cancel){return;}}}).unwrap();
  let mut actual=vec![0u8;expected.len()];reader.read_exact(&mut actual).unwrap();assert_eq!(actual,expected);
  let mut byte=[0];assert_eq!(reader.read(&mut byte).unwrap_err().kind(),io::ErrorKind::UnexpectedEof);
  // Exercise the actual decoder callbacks from the same bounded stream,
  // including short reads that end in the middle of a TS packet.
  let input=expected;
  let reader=spawn_reader(&cancel,move|tx,stop,cancel| {
   for chunk in input.chunks(353) {
    if !send(&tx,Ok(chunk.to_vec()),&stop,&cancel) {return}
   }
  }).unwrap();
  let mut decoder=crate::decode::Decoder::open_live(reader,&cancel).unwrap();
  assert!(!decoder.seekable());
  assert!(decoder.programs().0.iter().any(|r|r[3]==1));
  assert!(decoder.programs().0.iter().any(|r|r[3]==2));
  let mut audio=false;
  let mut video=false;
  for _ in 0..64 {
    match decoder.next_frame().unwrap() {
     Some(crate::decode::Frame::Audio{..})=>audio=true,
     Some(crate::decode::Frame::Video{..})=>video=true,
     None=>break,
     _=>{}
    }
    if audio && video {break}
  }
  assert!(audio && video);
 }
 #[test] fn cancelling_a_blocked_read_wakes_it() {
  let cancel=Cancel::default();let trigger=cancel.clone();
  let mut reader=spawn_reader(&cancel,move|_tx,stop,cancel| {while !stop.load(Ordering::Acquire)&&!cancel.cancelled(){std::thread::sleep(Duration::from_millis(5));}}).unwrap();
  let thread=std::thread::spawn(move||{std::thread::sleep(Duration::from_millis(25));trigger.cancel();});
  let now=std::time::Instant::now();let mut byte=[0];assert_eq!(reader.read(&mut byte).unwrap_err().kind(),io::ErrorKind::Interrupted);
  assert!(now.elapsed()<Duration::from_secs(2));thread.join().unwrap();
 }
 #[test] fn injected_stream_uses_reader_partial_reads_and_cancel() {
  let cancel=Cancel::default(); let c=cancel.clone();
  let mut reader=spawn_reader(&cancel,move|tx,stop,cancel| {let _=send(&tx,Ok(vec![1,2,3,4,5]),&stop,&cancel); while !stop.load(Ordering::Acquire)&&!cancel.cancelled() {std::thread::sleep(Duration::from_millis(5));} }).unwrap();
  let mut a=[0;3];assert_eq!(reader.read(&mut a).unwrap(),3);assert_eq!(a,[1,2,3]);
  let mut b=[0;3];assert_eq!(reader.read(&mut b).unwrap(),2);assert_eq!(&b[..2],&[4,5]);
  c.cancel();assert_eq!(reader.read(&mut b).unwrap_err().kind(),io::ErrorKind::Interrupted);
 }
}

// Metadata is coalesced independently of the decoder's bounded byte queue.
#[derive(Clone,Debug,PartialEq,Eq)]
pub enum BroadcastUpdate {
    Snapshot(crate::dvb_live::Snapshot),
    Discontinuity(crate::dvb_live::Identity),
}
struct UpdateSlot(std::sync::atomic::AtomicPtr<BroadcastUpdate>);
impl UpdateSlot {
    fn new()->Self {Self(std::sync::atomic::AtomicPtr::new(std::ptr::null_mut()))}
    fn publish(&self,value:BroadcastUpdate) {
        let pointer=Box::into_raw(Box::new(value));
        let old=self.0.swap(pointer,Ordering::AcqRel);
        // Each atomic swap takes exclusive ownership of the pointer it returns.
        if !old.is_null() {unsafe {drop(Box::from_raw(old))}}
    }
    fn take(&self)->Option<BroadcastUpdate> {
        let pointer=self.0.swap(std::ptr::null_mut(),Ordering::AcqRel);
        if pointer.is_null() {None} else {Some(*unsafe {Box::from_raw(pointer)})}
    }
}
impl Drop for UpdateSlot {fn drop(&mut self){let _=self.take();}}

// Separate coalescing slots let navigation inspect a stable snapshot without
// consuming the pipeline's updates. The registry keeps only a weak reference
// to a bounded set of currently open live sources.
struct DisplayCache {
    pending:UpdateSlot, current:Mutex<Option<BroadcastUpdate>>,
    identity:crate::dvb_live::Identity, cancel:Cancel, stop:Arc<AtomicBool>,
    program_stale:Arc<AtomicBool>,
}
impl DisplayCache {
    fn snapshot(&self)->Option<crate::dvb_live::Snapshot> {
        if self.cancel.cancelled() || self.stop.load(Ordering::Acquire) {return None;}
        let mut current=match self.current.try_lock() {
            Ok(value)=>value,
            Err(std::sync::TryLockError::WouldBlock)=>return None,
            Err(std::sync::TryLockError::Poisoned(error))=>error.into_inner(),
        };
        if let Some(update)=self.pending.take() {*current=Some(update);}
        let result=match current.as_ref() {Some(BroadcastUpdate::Snapshot(s)) if s.identity==self.identity=>Some(s.clone()),_=>None};
        if self.cancel.cancelled() || self.stop.load(Ordering::Acquire) {None} else {result}
    }
}
static DISPLAY:OnceLock<Mutex<HashMap<String,std::sync::Weak<DisplayCache>>>>=OnceLock::new();
fn display()->&'static Mutex<HashMap<String,std::sync::Weak<DisplayCache>>> {DISPLAY.get_or_init(||Mutex::new(HashMap::new()))}
/// Fetch only the currently registered source and exact service identity.
pub(super) fn current_snapshot(path:&str,identity:crate::dvb_live::Identity)->Option<crate::dvb_live::Snapshot> {
    let cache={
        let registry=match display().try_lock() {Ok(v)=>v,Err(std::sync::TryLockError::WouldBlock)=>return None,Err(std::sync::TryLockError::Poisoned(e))=>e.into_inner()};
        registry.get(path)?.upgrade()?
    };
    if cache.identity!=identity {return None;}
    cache.snapshot()
}
/// Cached scan audio is no longer authoritative after a program epoch change.
pub(super) fn audio_catalogue_current(path:&str,identity:crate::dvb_live::Identity)->bool {
    let registry=match display().try_lock() {Ok(v)=>v,Err(std::sync::TryLockError::WouldBlock)=>return false,Err(std::sync::TryLockError::Poisoned(e))=>e.into_inner()};
    registry.get(path).and_then(|entry|entry.upgrade()).is_some_and(|cache|unsafe {redux_tuner_program_audio((cache.identity==identity).into(),cache.cancel.cancelled().into(),cache.stop.load(Ordering::Acquire).into(),cache.program_stale.load(Ordering::Acquire).into())==1})
}
#[derive(Clone)]
pub struct BroadcastUpdates {
    pub identity: crate::dvb_live::Identity,
    slot:Arc<UpdateSlot>, source:Arc<str>, cancel:Cancel, stop:Arc<AtomicBool>, fallback_utc:Arc<AtomicI64>,
}
impl BroadcastUpdates {
    /// Identifier for matching against the current active source before applying updates.
    pub fn source(&self)->&str {&self.source}
    /// Set a coalesced fallback UTC second; an established broadcast clock wins.
    /// The reader applies this request when it next consumes transport data.
    pub fn request_fallback_utc(&self,utc:i64) {
        if utc!=i64::MIN && !self.cancel.cancelled() && !self.stop.load(Ordering::Acquire) {self.fallback_utc.store(utc,Ordering::Release);}
    }
    /// Nonblocking, single-slot consume. Clones share the same coalescing slot.
    pub fn take_latest(&self)->Option<BroadcastUpdate> {
        if self.cancel.cancelled() || self.stop.load(Ordering::Acquire) {let _=self.slot.take();return None;}
        let value=self.slot.take();
        if self.cancel.cancelled() || self.stop.load(Ordering::Acquire) {None} else {value}
    }
}
unsafe extern "C" {
    fn redux_dvb_live_text_char(value:u32)->u32;
    fn redux_dvb_live_text_limit(kind:u32)->u64;
    fn redux_dvb_live_find_sync(data:*const u8,n:usize)->i32;
    fn redux_dvb_live_duplicate(packet:*const u8,n:usize,previous:*const u8,pn:usize)->u32;
    fn redux_dvb_live_continuity(data:*const u8,n:usize,previous:u32,out:*mut u32,on:usize)->u32;
    fn redux_tuner_program_epoch(stale:i32,changed:i32)->i32;
    fn redux_tuner_program_audio(identity:i32,cancelled:i32,stopped:i32,stale:i32)->i32;
}
fn clean_text(value:&str,kind:u32)->String {
    let limit=unsafe {redux_dvb_live_text_limit(kind)} as usize;
    let mut result=String::new();let mut count=0;
    for c in value.chars() {
        if count>=limit {break;}
        match unsafe {redux_dvb_live_text_char(c as u32)} {
            1=>{result.push(c);count+=1;}
            2=>{result.push(' ');count+=1;}
            _=>(),
        }
    }
    result
}
fn sanitize(mut snapshot:crate::dvb_live::Snapshot)->crate::dvb_live::Snapshot {
    if let Some(station)=&mut snapshot.station {
        station.name=clean_text(&station.name,0);station.provider=clean_text(&station.provider,0);
    }
    for programme in [&mut snapshot.now,&mut snapshot.next].into_iter().flatten() {
        programme.title=clean_text(&programme.title,0);
        programme.description=clean_text(&programme.description,1);
        if let Some(language)=&mut programme.language { *language=clean_text(language,0); }
    }
    snapshot
}
struct Aligner {
    buffer:Vec<u8>, aligned:bool, identity:crate::dvb_live::Identity,
    parser:crate::dvb_live::LiveParser, programs:crate::dvb_live::ProgramTracker, had_metadata:bool, continuity:[u32;2], previous:[Option<[u8;188]>;2],
    program_stale:Arc<AtomicBool>,
}
impl Aligner {
    fn new(identity:crate::dvb_live::Identity,program_stale:Arc<AtomicBool>)->Result<Self,String> {
        let parser=crate::dvb_live::LiveParser::new(identity).map_err(|e|e.to_string())?;
        Ok(Self {buffer:Vec::with_capacity(752),aligned:false,identity,parser,programs:crate::dvb_live::ProgramTracker::new(identity),had_metadata:false,continuity:[16;2],previous:[None,None],program_stale})
    }
    fn invalidate_program(&self) {let old=self.program_stale.load(Ordering::Acquire);let next=unsafe{redux_tuner_program_epoch(old.into(),1)};self.program_stale.store(next!=0,Ordering::Release);}
    fn reset(&mut self)->BroadcastUpdate {
        self.invalidate_program();
        self.programs.reset();self.reset_si()
    }
    fn reset_si(&mut self)->BroadcastUpdate {
        self.parser.reset();self.had_metadata=false;self.continuity=[16;2];self.previous=[None,None];
        BroadcastUpdate::Discontinuity(self.identity)
    }
    /// The input is copied only into a small rolling alignment buffer.
    fn feed(&mut self,mut bytes:&[u8],cancel:&Cancel,stop:&AtomicBool)->io::Result<Option<BroadcastUpdate>> {
        let mut latest=None;
        while !bytes.is_empty() {
            if cancel.cancelled() || stop.load(Ordering::Acquire) {return Err(io::Error::new(io::ErrorKind::Interrupted,"Broadcast cancelled"));}
            let n=bytes.len().min(188);self.buffer.extend_from_slice(&bytes[..n]);bytes=&bytes[n..];
            loop {
                if !self.aligned {
                    let at=unsafe {redux_dvb_live_find_sync(self.buffer.as_ptr(),self.buffer.len())};
                    if at<0 {
                        if self.buffer.len()>376 {let remove=self.buffer.len()-376;self.buffer.drain(..remove);}
                        break;
                    }
                    self.buffer.drain(..at as usize);self.aligned=true;
                }
                if self.buffer.len()<188 {break;}
                if self.buffer[0]!=0x47 {
                    self.buffer.drain(..1);self.aligned=false;latest=Some(self.reset());continue;
                }
                let mut packet=[0u8;188];packet.copy_from_slice(&self.buffer[..188]);self.buffer.drain(..188);
                let pid=(u16::from(packet[1]&31)<<8)|u16::from(packet[2]);
                if self.programs.push_packet(&packet) {
                    self.invalidate_program();
                    let had_metadata=self.had_metadata;
                    let cleared=self.reset_si();
                    if had_metadata {latest=Some(cleared);}
                }
                if self.programs.unavailable() {continue;}
                if pid==20 {
                    match self.parser.push(&packet) {
                        Ok(Some(snapshot))=>{self.had_metadata=true;latest=Some(BroadcastUpdate::Snapshot(sanitize(snapshot)));},
                        Ok(None)=>(),
                        Err(_)=>{self.aligned=false;latest=Some(self.reset());},
                    }
                    continue;
                }
                if let Some(index)=match pid {17=>Some(0),18=>Some(1),_=>None} {
                    let previous=self.previous[index].as_ref().map_or(&[][..],|p|&p[..]);
                    let duplicate=unsafe {redux_dvb_live_duplicate(packet.as_ptr(),188,previous.as_ptr(),previous.len())};
                    if duplicate==3 {latest=Some(self.reset());continue;}
                    let mut state=[16u32,1];
                    let ok=unsafe {redux_dvb_live_continuity(packet.as_ptr(),188,self.continuity[index],state.as_mut_ptr(),2)};
                    if ok==0 || state[1]!=0 {latest=Some(self.reset());}
                    self.continuity[index]=state[0];
                    let mode=(packet[3]>>4)&3;
                    if state[0]!=16 && (mode==1 || mode==3) {self.previous[index]=Some(packet);} else if state[0]==16 {self.previous[index]=None;}
                    match self.parser.push(&packet) {
                        Ok(Some(snapshot))=>{self.had_metadata=true;latest=Some(BroadcastUpdate::Snapshot(sanitize(snapshot)));},
                        Ok(None)=>(),
                        Err(_)=>{self.aligned=false;latest=Some(self.reset());},
                    }
                }
            }
        }
        Ok(latest)
    }
}
struct UpdateReader { inner:LiveReader, aligner:Aligner, slot:Arc<UpdateSlot>, display:Arc<DisplayCache>, fallback_utc:Arc<AtomicI64> }
impl Read for UpdateReader {
    fn read(&mut self,out:&mut [u8])->io::Result<usize> {
        let n=match self.inner.read(out) {
            Ok(n)=>n,
            Err(error)=>{self.inner.stop.store(true,Ordering::Release);let _=self.slot.take();return Err(error);}
        };
        if n==0 {return Ok(0);}
        let clock=self.fallback_utc.swap(i64::MIN,Ordering::AcqRel);
        let fallback=if clock!=i64::MIN {self.aligner.parser.fallback_utc(clock).map(|s|BroadcastUpdate::Snapshot(sanitize(s)))} else {None};
        if fallback.is_some() {self.aligner.had_metadata=true;}
        let latest=self.aligner.feed(&out[..n],&self.inner.cancel,&self.inner.stop)?.or(fallback);
        if let Some(update)=latest {
            if !self.inner.cancel.cancelled() && !self.inner.stop.load(Ordering::Acquire) {
                self.display.pending.publish(update.clone());
                self.slot.publish(update);
            }
        }
        Ok(n)
    }
}
fn observed(reader:LiveReader,spec:Broadcast,path:&str)->Result<(UpdateReader,BroadcastUpdates),String> {
    let identity=crate::dvb_live::Identity {service_id:spec.service,transport_stream_id:spec.transport,original_network_id:spec.network};
    let program_stale=Arc::new(AtomicBool::new(false));
    let aligner=Aligner::new(identity,program_stale.clone())?;let slot=Arc::new(UpdateSlot::new());let fallback_utc=Arc::new(AtomicI64::new(i64::MIN));
    let source:Arc<str>=Arc::from(path);
    let display_cache=Arc::new(DisplayCache {pending:UpdateSlot::new(),current:Mutex::new(None),identity,cancel:reader.cancel.clone(),stop:reader.stop.clone(),program_stale});
    {
        let mut registry=display().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        registry.retain(|_,weak|weak.upgrade().is_some_and(|entry|!entry.cancel.cancelled() && !entry.stop.load(Ordering::Acquire)));
        if registry.len()>=32 {return Err("Too many live metadata consumers".into());}
        registry.insert(path.to_owned(),Arc::downgrade(&display_cache));
    }
    let handle=BroadcastUpdates {identity:aligner.identity,slot:slot.clone(),source,cancel:reader.cancel.clone(),stop:reader.stop.clone(),fallback_utc:fallback_utc.clone()};
    Ok((UpdateReader {inner:reader,aligner,slot,display:display_cache,fallback_utc},handle))
}

#[cfg(test)]
mod update_tests {
    use super::*;
    fn section(mut b:Vec<u8>)->Vec<u8> {
        let len=b.len()+1;b[1]=0xb0|((len>>8) as u8&15);b[2]=len as u8;
        let mut crc=0xffff_ffffu32;
        for &v in &b {crc^=(v as u32)<<24;for _ in 0..8 {crc=if crc&0x8000_0000!=0 {(crc<<1)^0x04c11db7} else {crc<<1};}}
        b.extend_from_slice(&crc.to_be_bytes());b
    }
    fn packet(pid:u16,cc:u8,section:&[u8])->Vec<u8> {
        assert!(section.len()<=183);let mut p=vec![0xff;188];p[0]=0x47;p[1]=0x40|((pid>>8) as u8&31);p[2]=pid as u8;p[3]=0x10|cc;p[4]=0;p[5..5+section.len()].copy_from_slice(section);p
    }
    fn sdt()->Vec<u8> {
        let name="N\u{200f}ews".as_bytes();let mut encoded=vec![0x15];encoded.extend_from_slice(name);
        let n=encoded.len();let mut b=vec![0x42,0,0,0,1,0xc1,0,0,0,2,0xff,0,1,3,0xf0,(n+7) as u8];
        b.extend_from_slice(&[72,(n+5) as u8,1,2,b'T',b'V',n as u8]);b.extend(encoded);section(b)
    }
    fn eit(number:u8,title:&str,description:&str)->Vec<u8> {
        let mut name=vec![0x15];name.extend_from_slice(title.as_bytes());let mut desc=vec![0x15];desc.extend_from_slice(description.as_bytes());
        let mut b=vec![0x4e,0,0,0,1,0xc1,number,1,0,1,0,2,0,0x4e,0,42,0x9e,0x8b,0x12,0x34,0x56,0x01,0x35,0,0xf0,0];
        let n=5+name.len()+desc.len();b[25]=(n+2) as u8;
        b.extend_from_slice(&[77,n as u8,b'e',b'n',b'g',name.len() as u8]);b.extend(name);b.push(desc.len() as u8);b.extend(desc);section(b)
    }
    fn wire()->Vec<u8> {
        let pat=section(vec![0,0,0,0,1,0xc1,0,0,0,1,0xe1,0]);
        let pmt=section(vec![2,0,0,0,1,0xc1,0,0,0xe1,1,0xf0,0,3,0xe1,1,0xf0,6,10,4,b'e',b'n',b'g',0]);
        let mut out=packet(0,0,&pat);out.extend(packet(0x100,0,&pmt));out.extend(packet(17,0,&sdt()));
        out.extend(packet(18,0,&eit(0,"He\u{202e}llo\nworld","Line\tOne\u{0007}!")));
        out.extend(packet(18,1,&eit(1,"Next","Later")));out
    }
    fn inject(data:Vec<u8>,spec:Broadcast)->(UpdateReader,BroadcastUpdates,Cancel) { inject_path(data,spec,"bda-live:test") }
    fn inject_path(data:Vec<u8>,spec:Broadcast,path:&str)->(UpdateReader,BroadcastUpdates,Cancel) {
        let cancel=Cancel::default();
        let reader=spawn_reader(&cancel,move|tx,stop,cancel| {
            for chunk in data.chunks(53) {if !send(&tx,Ok(chunk.to_vec()),&stop,&cancel){return;}}
            while !stop.load(Ordering::Acquire) && !cancel.cancelled() {std::thread::sleep(Duration::from_millis(2));}
        }).unwrap();
        let (reader,updates)=observed(reader,spec,path).unwrap();(reader,updates,cancel)
    }
    fn spec(id:u32)->Broadcast {Broadcast::new(474000,8000,id,1,2).unwrap()}
    #[test]
    fn fragmented_pat_pmt_sdt_eit_flow_through_the_actual_reader_and_sanitize() {
        let bytes=wire();let (mut reader,updates,cancel)=inject(bytes.clone(),spec(1));
        let mut actual=vec![0;bytes.len()];reader.read_exact(&mut actual).unwrap();assert_eq!(actual,bytes);
        assert_eq!(updates.source(),"bda-live:test");
        let BroadcastUpdate::Snapshot(snapshot)=updates.take_latest().unwrap() else {panic!("expected snapshot")};
        assert_eq!(snapshot.identity.service_id,1);assert_eq!(snapshot.station.unwrap().name,"News");
        let now=snapshot.now.unwrap();assert_eq!(now.title,"Hello world");assert_eq!(now.description,"Line One!");
        assert_eq!(now.language.as_deref(),Some("eng"));assert_eq!((now.start_utc,now.end_utc),(45296,50996));assert_eq!(snapshot.next.unwrap().title,"Next");
        assert!(updates.take_latest().is_none());cancel.cancel();assert!(updates.take_latest().is_none());
    }
    #[test]
    fn wrong_selected_service_emits_nothing_and_cancel_suppresses_old_update() {
        let bytes=wire();let (mut reader,updates,_)=inject(bytes.clone(),spec(2));let mut copy=vec![0;bytes.len()];reader.read_exact(&mut copy).unwrap();assert!(updates.take_latest().is_none());
        let (mut reader,updates,cancel)=inject(bytes.clone(),spec(1));reader.read_exact(&mut copy).unwrap();cancel.cancel();assert!(updates.take_latest().is_none());
    }
    #[test]
    fn metadata_realigns_after_leading_bytes_and_reports_loss_before_recovery() {
        let base=wire();let mut input=vec![0,1,2];input.extend_from_slice(&base);
        let (mut reader,updates,_)=inject(input.clone(),spec(1));let mut got=vec![0;input.len()];reader.read_exact(&mut got).unwrap();assert_eq!(got,input);assert!(matches!(updates.take_latest(),Some(BroadcastUpdate::Snapshot(_))));
        let mut input=base.clone();input.push(0);input.extend_from_slice(&base);
        let (mut reader,updates,_)=inject(input,spec(1));let mut first=vec![0;base.len()];reader.read_exact(&mut first).unwrap();assert!(matches!(updates.take_latest(),Some(BroadcastUpdate::Snapshot(_))));
        let mut gap=[0;188];reader.read_exact(&mut gap).unwrap();assert!(matches!(updates.take_latest(),Some(BroadcastUpdate::Discontinuity(_))));
        let mut rest=vec![0;base.len()-187];reader.read_exact(&mut rest).unwrap();assert!(matches!(updates.take_latest(),Some(BroadcastUpdate::Snapshot(_))));
    }
    #[test]
    fn si_continuity_gap_clears_old_station_and_programme() {
        let mut bytes=wire();bytes[4*188+3]=0x13;
        let (mut reader,updates,_)=inject(bytes,spec(1));let mut first=vec![0;4*188];reader.read_exact(&mut first).unwrap();assert!(matches!(updates.take_latest(),Some(BroadcastUpdate::Snapshot(_))));
        let mut last=[0;188];reader.read_exact(&mut last).unwrap();
        let BroadcastUpdate::Snapshot(state)=updates.take_latest().unwrap() else {panic!("expected fresh state")};
        assert!(state.station.is_none());assert!(state.now.is_none());assert_eq!(state.next.unwrap().title,"Next");
    }
    #[test]
    fn program_changes_clear_guide_and_block_removed_service_until_pat_returns() {
        fn pat(version:u8,number:u8,last:u8,service:u8,pid:u8)->Vec<u8> {
            section(vec![0,0,0,0,1,0xc1|(version<<1),number,last,0,service,0xe1,pid])
        }
        fn pmt(version:u8)->Vec<u8> {
            section(vec![2,0,0,0,1,0xc1|(version<<1),0,0,0xe1,1,0xf0,0,3,0xe1,1,0xf0,6,10,4,b'e',b'n',b'g',0])
        }
        let initial=wire();let mut bad=pmt(1);bad[10]^=1;
        let mut chunks=Vec::new();
        chunks.push(packet(0x100,1,&bad));
        chunks.push(packet(0x100,2,&pmt(1)));
        chunks.push(packet(17,1,&sdt()));
        chunks.push(packet(18,2,&eit(0,"Fresh","after PMT")));
        chunks.push(packet(0,1,&pat(1,0,1,2,1)));
        chunks.push(packet(0,2,&pat(1,1,1,3,2)));
        chunks.push(packet(18,3,&eit(0,"Stale","must not appear")));
        chunks.push(packet(0,3,&pat(2,0,0,1,0)));
        chunks.push(packet(0x100,0,&pmt(0)));
        chunks.push(packet(17,2,&sdt()));
        chunks.push(packet(18,4,&eit(0,"Returned","valid")));
        let mut data=initial.clone();for c in &chunks {data.extend(c);}
        let path="bda-live:synthetic-program-change";
        let (mut reader,updates,_)=inject_path(data,spec(1),path);
        let identity=updates.identity;let mut initial_out=vec![0;initial.len()];reader.read_exact(&mut initial_out).unwrap();
        assert!(matches!(updates.take_latest(),Some(BroadcastUpdate::Snapshot(_))));
        assert!(audio_catalogue_current(path,identity));
        let key=super::super::ChannelKey{pref:1,frequency:474000,service:1,transport:1,network:2};
        let channel=super::super::Channel{key,number:1,radio:false,encrypted:false,name:"Synthetic".into(),source:std::path::PathBuf::from(spec(1).stored()),audio:vec![],events:vec![],verified:true};
        let binding=Some((path.to_owned(),key));let active=Some((path.to_owned(),1,None));
        assert!(super::super::live_audio_current(&channel,&binding,&active));
        assert!(current_snapshot(path,identity).unwrap().now.is_some());
        let mut out=[0;188];
        reader.read_exact(&mut out).unwrap();assert!(updates.take_latest().is_none());
        reader.read_exact(&mut out).unwrap();assert!(matches!(updates.take_latest(),Some(BroadcastUpdate::Discontinuity(_))));
        assert!(!audio_catalogue_current(path,identity));
        assert!(!super::super::live_audio_current(&channel,&binding,&active));
        assert!(current_snapshot(path,identity).is_none());
        reader.read_exact(&mut out).unwrap();reader.read_exact(&mut out).unwrap();
        let BroadcastUpdate::Snapshot(current)=updates.take_latest().unwrap() else {panic!("expected replacement SI")};
        assert_eq!(current.now.unwrap().title,"Fresh");
        reader.read_exact(&mut out).unwrap();assert!(updates.take_latest().is_none());
        reader.read_exact(&mut out).unwrap();assert!(matches!(updates.take_latest(),Some(BroadcastUpdate::Discontinuity(_))));
        assert!(current_snapshot(path,identity).is_none());
        reader.read_exact(&mut out).unwrap();assert!(updates.take_latest().is_none());
        for _ in 0..4 {reader.read_exact(&mut out).unwrap();}
        let BroadcastUpdate::Snapshot(current)=updates.take_latest().unwrap() else {panic!("expected returned service")};
        assert_eq!(current.now.unwrap().title,"Returned");
        assert!(!audio_catalogue_current(path,identity));
    }
    #[test]
    fn pat_remap_and_continuity_gap_revalidate_before_guide_recovery() {
        let initial=wire();
        let pat=section(vec![0,0,0,0,1,0xc3,0,0,0,1,0xe1,1]);
        let pmt=section(vec![2,0,0,0,1,0xc1,0,0,0xe1,1,0xf0,0,3,0xe1,1,0xf0,6,10,4,b'f',b'r',b'a',0]);
        let packets=vec![packet(0,1,&pat),packet(0x101,0,&pmt),packet(17,1,&sdt()),packet(18,2,&eit(0,"Remapped","ok")),packet(0,5,&pat),packet(18,3,&eit(0,"Stale","skip")),packet(0,6,&pat),packet(17,2,&sdt()),packet(18,4,&eit(0,"Recovered","ok"))];
        let mut data=initial.clone();for packet in &packets {data.extend(packet);}
        let (mut reader,updates,_)=inject_path(data,spec(1),"bda-live:pat-remap");
        let mut first=vec![0;initial.len()];reader.read_exact(&mut first).unwrap();
        assert!(matches!(updates.take_latest(),Some(BroadcastUpdate::Snapshot(_))));
        let mut out=[0;188];reader.read_exact(&mut out).unwrap();
        assert!(matches!(updates.take_latest(),Some(BroadcastUpdate::Discontinuity(_))));
        for _ in 0..3 {reader.read_exact(&mut out).unwrap();}
        let BroadcastUpdate::Snapshot(snapshot)=updates.take_latest().unwrap() else {panic!("expected remapped programme")};
        assert_eq!(snapshot.now.unwrap().title,"Remapped");
        reader.read_exact(&mut out).unwrap();assert!(matches!(updates.take_latest(),Some(BroadcastUpdate::Discontinuity(_))));
        reader.read_exact(&mut out).unwrap();assert!(updates.take_latest().is_none());
        for _ in 0..3 {reader.read_exact(&mut out).unwrap();}
        let BroadcastUpdate::Snapshot(snapshot)=updates.take_latest().unwrap() else {panic!("expected recovered programme")};
        assert_eq!(snapshot.now.unwrap().title,"Recovered");
    }
    #[test]
    fn scheduled_programme_uses_broadcast_clock_and_fallback_never_overrides_it() {
        let raw=eit(0,"Midnight","Across midnight");
        let mut event=raw[..raw.len()-4].to_vec();event[0]=0x50;event[12]=0;event[13]=0x50;
        event[16]=0x9e;event[17]=0x8b;event[18]=0x23;event[19]=0x59;event[20]=0x30;
        event[21]=0;event[22]=1;event[23]=0;
        let event=section(event);let tdt=vec![0x70,0x70,5,0x9e,0x8b,0x23,0x59,0x45];
        let wire=wire();let prefix=&wire[..3*188];let mut data=prefix.to_vec();
        data.extend(packet(18,0,&event));data.extend(packet(20,0,&tdt));
        let filler=packet(0x1fff,0,&[0]);data.extend(filler);
        let (mut reader,updates,_)=inject_path(data,spec(1),"bda-live:clock-schedule");
        let mut bytes=vec![0;5*188];reader.read_exact(&mut bytes).unwrap();
        let BroadcastUpdate::Snapshot(snapshot)=updates.take_latest().unwrap() else {panic!("expected scheduled programme")};
        assert_eq!(snapshot.now.unwrap().title,"Midnight");
        updates.request_fallback_utc(86490);
        let mut out=[0;188];reader.read_exact(&mut out).unwrap();
        assert!(updates.take_latest().is_none());
        assert_eq!(current_snapshot("bda-live:clock-schedule",updates.identity).unwrap().now.unwrap().title,"Midnight");
    }
    #[test]
    fn requested_fallback_clock_advances_schedule_on_the_next_transport_read() {
        let raw=eit(0,"At noon","fallback");let mut event=raw[..raw.len()-4].to_vec();
        event[0]=0x50;event[12]=0;event[13]=0x50;let event=section(event);
        let wire=wire();let mut data=wire[..3*188].to_vec();data.extend(packet(18,0,&event));data.extend(packet(0x1fff,0,&[0]));
        let (mut reader,updates,_)=inject_path(data,spec(1),"bda-live:fallback-clock");
        let mut first=vec![0;4*188];reader.read_exact(&mut first).unwrap();let _=updates.take_latest();
        updates.request_fallback_utc(45296);let mut out=[0;188];reader.read_exact(&mut out).unwrap();
        let BroadcastUpdate::Snapshot(snapshot)=updates.take_latest().unwrap() else {panic!("expected clocked schedule")};
        assert_eq!(snapshot.now.unwrap().title,"At noon");
    }
    #[test]
    fn fallback_tick_cannot_publish_stale_guide_when_same_read_removes_service() {
        let raw=eit(0,"Old","obsolete");let mut event=raw[..raw.len()-4].to_vec();event[0]=0x50;event[12]=0;event[13]=0x50;
        let wire=wire();let mut data=wire[..3*188].to_vec();data.extend(packet(18,0,&section(event)));
        let removed=section(vec![0,0,0,0,1,0xc3,0,0,0,2,0xe1,1]);data.extend(packet(0,1,&removed));
        let (mut reader,updates,_)=inject_path(data,spec(1),"bda-live:fallback-removal");
        let mut first=vec![0;4*188];reader.read_exact(&mut first).unwrap();let _=updates.take_latest();
        updates.request_fallback_utc(45296);let mut out=[0;188];reader.read_exact(&mut out).unwrap();
        assert!(matches!(updates.take_latest(),Some(BroadcastUpdate::Discontinuity(_))));
        assert!(current_snapshot("bda-live:fallback-removal",updates.identity).is_none());
    }
    #[test]
    fn clock_continuity_gap_does_not_clear_a_valid_present_event() {
        let mut data=wire();
        data.extend(packet(20,0,&[0x70,0x70,5,0x9e,0x8b,0x12,0x34,0x56]));
        data.extend(packet(20,3,&[0x70,0x70,5,0x9e,0x8b,0x12,0x34,0x57]));
        let (mut reader,updates,_)=inject_path(data,spec(1),"bda-live:clock-gap");
        let mut first=vec![0;6*188];reader.read_exact(&mut first).unwrap();let _=updates.take_latest();
        let mut out=[0;188];reader.read_exact(&mut out).unwrap();
        assert!(!matches!(updates.take_latest(),Some(BroadcastUpdate::Discontinuity(_))));
        assert_eq!(current_snapshot("bda-live:clock-gap",updates.identity).unwrap().now.unwrap().title,"Hello world");
    }
    #[test]
    fn forged_or_revoked_requests_never_open_a_graph() {
        let cancel=Cancel::default();
        assert!(open_broadcast_with_updates("bda-live:forged",&cancel).is_err());
        let path=issue(spec(1)).unwrap();revoke(&path);
        assert!(open_broadcast_with_updates(&path,&cancel).is_err());
    }
    #[test]
    fn channel_replacement_does_not_leak_the_previous_source_update() {
        let data=wire();let (mut first,old,cancel)=inject_path(data.clone(),spec(1),"bda-live:first");
        let mut output=vec![0;data.len()];first.read_exact(&mut output).unwrap();cancel.cancel();
        let (mut second,current,_)=inject_path(data,spec(1),"bda-live:second");second.read_exact(&mut output).unwrap();
        assert!(old.take_latest().is_none());assert_eq!(current.source(),"bda-live:second");
        assert!(matches!(current.take_latest(),Some(BroadcastUpdate::Snapshot(_))));
    }
    #[test]
    fn public_wrapper_consumes_one_use_request_without_hardware_in_tests() {
        let cancel=Cancel::default();let path=issue(spec(1)).unwrap();
        let (mut reader,updates)=open_broadcast_with_updates(&path,&cancel).unwrap();
        assert_eq!(updates.source(),path);let mut byte=[0];assert!(reader.read(&mut byte).is_err());
        assert!(updates.take_latest().is_none());assert!(open_broadcast_with_updates(&path,&cancel).is_err());
    }
    #[test]
    fn field_sanitization_is_bounded() {
        let input=format!("A\u{202e}\n{}", "é".repeat(200));
        let output=clean_text(&input,0);
        assert_eq!(output.chars().count(),128);assert!(!output.contains('\u{202e}'));assert!(output.starts_with("A "));
        assert_eq!(clean_text("anything",2),"");
    }
    #[test]
    fn generated_live_guide_survives_pipeline_consumption_and_retries_busy_cache() {
        let data=wire();let path="bda-live:synthetic-epg";
        let (mut reader,updates,cancel)=inject_path(data.clone(),spec(1),path);
        let mut bytes=vec![0;data.len()];reader.read_exact(&mut bytes).unwrap();
        assert!(matches!(updates.take_latest(),Some(BroadcastUpdate::Snapshot(_))));
        let identity=crate::dvb_live::Identity {service_id:1,transport_stream_id:1,original_network_id:2};
        let cache={let registry=display().lock().unwrap();registry.get(path).unwrap().upgrade().unwrap()};
        let held=cache.current.lock().unwrap();assert!(current_snapshot(path,identity).is_none());drop(held);
        let snap=current_snapshot(path,identity).unwrap();assert_eq!(snap.station.as_ref().unwrap().name,"News");
        assert_eq!(current_snapshot(path,identity).unwrap(),snap);
        assert!(current_snapshot("bda-live:wrong",identity).is_none());
        assert!(current_snapshot(path,crate::dvb_live::Identity {service_id:2,..identity}).is_none());
        let key=super::super::ChannelKey {pref:1,frequency:474000,service:1,transport:1,network:2};
        let channel=super::super::Channel {key,number:1,radio:false,encrypted:false,name:"old".into(),source:std::path::PathBuf::from(spec(1).stored()),audio:Vec::new(),events:Vec::new(),verified:true};
        let binding=Some((path.to_owned(),key));let active=Some((path.to_owned(),1,None));
        let visible=super::super::live_broadcast_snapshot(&channel,&binding,&active).unwrap().unwrap();
        let fields=super::super::live_guide_fields(&visible).unwrap();
        assert_eq!(&fields[..4],&["Hello world","1970-01-01 12:34 UTC","95 min","Line One!"]);
        assert!(fields[4].contains("Next"));
        assert!(super::super::live_broadcast_snapshot(&channel,&binding,&Some(("other".into(),1,None))).is_none());
        cancel.cancel();assert!(current_snapshot(path,identity).is_none());
        assert!(super::super::live_broadcast_snapshot(&channel,&binding,&active).unwrap().is_none());
    }
    #[test]
    fn live_guide_cache_clears_on_transport_discontinuity() {
        let base=wire();let mut data=base.clone();data.push(0);data.extend_from_slice(&base);
        let path="bda-live:synthetic-clear";let (mut reader,_,_)=inject_path(data,spec(1),path);
        let mut first=vec![0;base.len()];reader.read_exact(&mut first).unwrap();
        let identity=crate::dvb_live::Identity {service_id:1,transport_stream_id:1,original_network_id:2};
        assert!(current_snapshot(path,identity).unwrap().now.is_some());
        let mut gap=[0;188];reader.read_exact(&mut gap).unwrap();assert!(current_snapshot(path,identity).is_none());
        let mut rest=vec![0;base.len()-187];reader.read_exact(&mut rest).unwrap();
        assert!(current_snapshot(path,identity).unwrap().now.is_some());
    }
    #[test]
    fn coalesced_slot_is_bounded_and_concurrent_consumption_is_safe() {
        let id=crate::dvb_live::Identity {service_id:1,transport_stream_id:1,original_network_id:2};
        let slot=Arc::new(UpdateSlot::new());let writer=slot.clone();
        let thread=std::thread::spawn(move||for _ in 0..1000 {writer.publish(BroadcastUpdate::Discontinuity(id));});
        while !thread.is_finished() {let _=slot.take();}
        thread.join().unwrap();let _=slot.take();assert!(slot.take().is_none());
    }
}
