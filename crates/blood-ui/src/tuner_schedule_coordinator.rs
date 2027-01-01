//! Independent scheduled-stream coordinator; no live adapter is connected yet.
use super::*;
use std::{fs::{File,OpenOptions},io::{self,Read,Write},sync::atomic::{AtomicBool,AtomicU64,Ordering as AtomicOrdering}};
use std::os::windows::fs::OpenOptionsExt;
unsafe extern "C" {fn redux_tuner_schedule_stream_action(state:i32,start:i64,end:i64,now:i64,previous:i64,event:i32)->i32;}
const BATCH:usize=188*256;
static TEMP_ID:AtomicU64=AtomicU64::new(0);

// Open, read and finish stay on the worker; a stop handle may cross threads.
// Read must emit whole TS packets; successful EOF follows requested clean stop.
pub(super) trait Recording:Read+Send+'static {fn finish(self)->Result<(),String>;}
pub(super) trait Stop:Clone+Send+'static {fn request_clean_stop(&self);fn cancel(&self);}
struct Temp {path:PathBuf,file:Option<File>,keep:bool,identity:Option<tuner_schedule_store::Identity>}
impl Drop for Temp {fn drop(&mut self) {
    if !self.keep {
        if let Some(file)=&self.file {let _=tuner_schedule_store::discard_open(file);}
        else if let Some(id)=self.identity {let _=tuner_schedule_store::discard_stage(&self.path,id);}
    }
    drop(self.file.take());
}}
fn temp(output:&Path)->Result<Temp,String> {
    let parent=output.parent().ok_or("Missing output directory")?;
    for _ in 0..100 {
        let path=parent.join(format!(".blood-stream-{}-{}.tmp",std::process::id(),TEMP_ID.fetch_add(1,AtomicOrdering::Relaxed)));
        match OpenOptions::new().write(true).access_mode(0x40000000|0x00010000).share_mode(1).create_new(true).open(&path) {
            Ok(file)=>return Ok(Temp{path,file:Some(file),keep:false,identity:None}),
            Err(e) if e.kind()==io::ErrorKind::AlreadyExists=>continue,
            Err(e)=>return Err(e.to_string()),
        }
    }
    Err("Could not allocate stream staging file".into())
}
fn write_packets<W:Write>(writer:&mut W,data:&[u8])->Result<usize,String> {
    if data.len()>BATCH || data.len()%188!=0 || data.chunks_exact(188).any(|p|p[0]!=0x47) {return Err("Invalid transport packet batch".into())}
    writer.write_all(data).map_err(|e|format!("Could not write recording: {e}"))?;
    Ok(data.len())
}
enum Event<H> {Opened(H),Done(Result<Temp,String>)}
fn worker<R,H,F>(spec:tuner_live::Broadcast,mut staging:Temp,open:F,stop:Arc<AtomicBool>,cancel:Arc<AtomicBool>,tx:std::sync::mpsc::SyncSender<Event<H>>,lease:CaptureLease)
where R:Recording,H:Stop,F:FnOnce(tuner_live::Broadcast,Arc<AtomicBool>)->Result<(R,H),String> {
    let _lease=lease;
    let result=(|| {
        let (mut reader,handle)=open(spec,cancel.clone())?;
        tx.send(Event::Opened(handle)).map_err(|_|"Schedule coordinator stopped")?;
        let mut buf=[0u8;BATCH];let mut bytes=0u64;
        loop {
            if cancel.load(AtomicOrdering::Acquire) {return Err("Recording cancelled".into())}
            let n=reader.read(&mut buf).map_err(|e|format!("Stream read failed: {e}"))?;
            if n==0 {break}
            let written=write_packets(staging.file.as_mut().ok_or("Missing staging file")?,&buf[..n])?;
            bytes=bytes.checked_add(written as u64).ok_or("Recording size overflow")?;
        }
        if cancel.load(AtomicOrdering::Acquire) || !stop.load(AtomicOrdering::Acquire) {return Err("Unexpected stream end or cancellation".into())}
        reader.finish()?;
        if cancel.load(AtomicOrdering::Acquire) {return Err("Recording cancelled".into())}
        if bytes==0 {return Err("No transport packets recorded".into())}
        staging.file.as_ref().ok_or("Missing staging file")?.sync_all().map_err(|e|e.to_string())?;
        staging.identity=Some(tuner_schedule_store::stage_identity(staging.file.as_ref().ok_or("Missing staging file")?)?);
        Ok(staging)
    })();
    let _=tx.send(Event::Done(result));
}
pub(super) struct Coordinator<H:Stop> {
    row:Schedule,snapshot:Vec<Schedule>,receiver:std::sync::mpsc::Receiver<Event<H>>,handle:Option<H>,
    stop:Arc<AtomicBool>,cancelled:Arc<AtomicBool>,previous:i64,done:bool,owner:std::marker::PhantomData<std::rc::Rc<()>>,
}
impl<H:Stop> Coordinator<H> {
    pub(super) fn start<R,F>(id:u64,now:i64,open:F)->Result<Self,String>
    where R:Recording,F:FnOnce(tuner_live::Broadcast,Arc<AtomicBool>)->Result<(R,H),String>+Send+'static {
        let rows=tuner_schedule_store::checked()?;
        let row=rows.iter().find(|s|s.id==id).ok_or("Unknown schedule")?.clone();
        let spec=row.broadcast.ok_or("Not a broadcast schedule")?;
        if unsafe{redux_tuner_schedule_stream_action(row.state,row.start,row.end,now,now,0)}!=1 {return Err("Schedule is not due".into())}
        let lease=reserve_capture()?;
        if !output_available(&row.destination) {return Err("Output file already exists or is unavailable".into())}
        let staging=temp(&row.destination)?;
        let snapshot=tuner_schedule_store::transition(&rows,id,1)?;
        let stop=Arc::new(AtomicBool::new(false));let cancelled=Arc::new(AtomicBool::new(false));
        let (tx,receiver)=std::sync::mpsc::sync_channel(2);
        let worker_stop=stop.clone();let worker_cancel=cancelled.clone();
        let spawn=std::thread::Builder::new().name("blood-scheduled-stream".into()).spawn(move||worker(spec,staging,open,worker_stop,worker_cancel,tx,lease));
        if let Err(e)=spawn {let _=tuner_schedule_store::transition(&snapshot,id,3);return Err(e.to_string())}
        Ok(Self{row,snapshot,receiver,handle:None,stop,cancelled,previous:now,done:false,owner:std::marker::PhantomData})
    }
    fn current(&self)->Result<(),String> {
        if tuner_schedule_store::checked()? != self.snapshot {return Err("Schedule snapshot is stale".into())}
        Ok(())
    }
    fn abort(&mut self,error:String,state:i32)->Result<bool,String> {
        self.cancelled.store(true,AtomicOrdering::Release);
        if let Some(h)=&self.handle {h.cancel()}
        let _=tuner_schedule_store::transition(&self.snapshot,self.row.id,state);
        self.done=true;Err(error)
    }
    pub(super) fn step(&mut self,now:i64)->Result<bool,String> {
        if self.done {return Err("Schedule already finished".into())}
        if let Err(e)=self.current() {return self.abort(e,3)}
        let action=unsafe{redux_tuner_schedule_stream_action(1,self.row.start,self.row.end,now,self.previous,1)};
        self.previous=now;
        if action==4 {return self.abort("Schedule clock is invalid".into(),3)}
        if action==3 {self.stop.store(true,AtomicOrdering::Release);if let Some(h)=&self.handle {h.request_clean_stop()}}
        loop {
            match self.receiver.try_recv() {
                Ok(Event::Opened(h))=>{
                    if self.cancelled.load(AtomicOrdering::Acquire) {h.cancel()}
                    else if self.stop.load(AtomicOrdering::Acquire) {h.request_clean_stop()}
                    self.handle=Some(h);
                },
                Ok(Event::Done(Err(e)))=>return self.abort(e,3),
                Ok(Event::Done(Ok(mut staging)))=>{
                    if !self.stop.load(AtomicOrdering::Acquire) || self.cancelled.load(AtomicOrdering::Acquire) {return self.abort("Unexpected stream completion".into(),3)}
                    if let Err(e)=self.current() {return self.abort(e,3)}
                    let Some(identity)=staging.identity else {return self.abort("Missing staging identity".into(),3)};
                    drop(staging.file.take());
                    if let Err(e)=tuner_schedule_store::publish(&self.snapshot,self.row.id,&staging.path,identity) {
                        if e.pending {staging.keep=true;self.done=true;return Err(format!("Recording recovery required: {}",e.message))}
                        return self.abort(e.message,3)
                    }
                    self.done=true;return Ok(true)
                },
                Err(std::sync::mpsc::TryRecvError::Empty)=>return Ok(false),
                Err(std::sync::mpsc::TryRecvError::Disconnected)=>return self.abort("Recording worker stopped unexpectedly".into(),3),
            }
        }
    }
    pub(super) fn cancel(&mut self)->Result<(),String> {
        if self.done {return Err("Schedule already finished".into())}
        if let Err(e)=self.current() {let _=self.abort(e.clone(),3);return Err(e)}
        if unsafe{redux_tuner_schedule_stream_action(1,self.row.start,self.row.end,self.row.start,self.row.start,2)}!=5 {return Err("Cannot cancel schedule".into())}
        self.cancelled.store(true,AtomicOrdering::Release);if let Some(h)=&self.handle {h.cancel()}
        tuner_schedule_store::transition(&self.snapshot,self.row.id,4)?;
        self.done=true;Ok(())
    }
}
impl<H:Stop> Drop for Coordinator<H> {fn drop(&mut self) {if !self.done {self.cancelled.store(true,AtomicOrdering::Release);if let Some(h)=&self.handle {h.cancel()}let _=tuner_schedule_store::transition(&self.snapshot,self.row.id,3);}}}
#[cfg(test)]
mod tests {
    use super::*;
    struct Short {bytes:Vec<u8>,limit:usize,stop:bool}
    impl Write for Short {
        fn write(&mut self,data:&[u8])->io::Result<usize> {if self.stop {return Ok(0)}let n=data.len().min(self.limit);self.bytes.extend_from_slice(&data[..n]);Ok(n)}
        fn flush(&mut self)->io::Result<()> {Ok(())}
    }
    #[test]
    fn packet_writer_handles_short_writes_and_rejects_write_zero() {
        let mut packet=vec![0u8;188];packet[0]=0x47;
        let mut short=Short{bytes:Vec::new(),limit:3,stop:false};
        assert_eq!(write_packets(&mut short,&packet).unwrap(),188);assert_eq!(short.bytes,packet);
        let mut zero=Short{bytes:Vec::new(),limit:3,stop:true};assert!(write_packets(&mut zero,&packet).is_err());
        assert!(write_packets(&mut short,&packet[..187]).is_err());
    }
}
