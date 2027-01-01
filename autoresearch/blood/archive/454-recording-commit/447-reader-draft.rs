//! Independent scheduled-stream coordinator; no live adapter is connected yet.
use super::*;
use std::{fs::{self,File,OpenOptions},io::{self,Read,Write},sync::atomic::{AtomicBool,AtomicU64,Ordering as AtomicOrdering}};
unsafe extern "C" {fn redux_tuner_schedule_stream_action(state:i32,start:i64,end:i64,now:i64,previous:i64,event:i32)->i32;}
const BATCH:usize=188*256;
static TEMP_ID:AtomicU64=AtomicU64::new(0);

// Open, read and finish stay on the worker; a stop handle may cross threads.
// Read must emit whole TS packets; successful EOF follows requested clean stop.
pub(super) trait Recording:Read+'static {fn finish(self)->Result<(),String>;}
pub(super) trait Stop:Clone+Send+'static {fn request_clean_stop(&self);fn cancel(&self);}
// The coordinator and the BDA reader must observe the same cancellation flag,
// including while Graph::open_wait is still opening and no stop handle exists.
#[derive(Clone)]
pub(super) struct TunerStop {reader:tuner_live::RecordingStop,cancel:crate::decode::Cancel}
impl Stop for TunerStop {
    fn request_clean_stop(&self) {self.reader.request_clean_stop()}
    fn cancel(&self) {self.cancel.cancel()}
}
impl Recording for tuner_live::Recording {
    fn finish(self)->Result<(),String> {tuner_live::Recording::finish(self)}
}
impl Coordinator<TunerStop> {
    // This is a runtime integration point only. User-visible starts remain gated.
    pub(super) fn start_tuner(id:u64,now:i64)->Result<Self,String> {
        let cancel=crate::decode::Cancel::default();
        let flag=cancel.reader_flag();
        Self::start_with_cancel(id,now,flag,Some(cancel.clone()),move|spec,_| {
            let (reader,stop)=tuner_live::open_recording(spec,cancel.clone())?;
            Ok((reader,TunerStop{reader:stop,cancel}))
        })
    }
}
struct Temp {path:PathBuf,file:Option<File>}
impl Drop for Temp {fn drop(&mut self) {drop(self.file.take());let _=fs::remove_file(&self.path);}}
fn temp(output:&Path)->Result<Temp,String> {
    let parent=output.parent().ok_or("Missing output directory")?;
    for _ in 0..100 {
        let path=parent.join(format!(".blood-stream-{}-{}.tmp",std::process::id(),TEMP_ID.fetch_add(1,AtomicOrdering::Relaxed)));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file)=>return Ok(Temp{path,file:Some(file)}),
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
        Ok(staging)
    })();
    let _=tx.send(Event::Done(result));
}
pub(super) struct Coordinator<H:Stop> {
    row:Schedule,snapshot:Vec<Schedule>,receiver:std::sync::mpsc::Receiver<Event<H>>,handle:Option<H>,
    stop:Arc<AtomicBool>,cancelled:Arc<AtomicBool>,cancel_token:Option<crate::decode::Cancel>,previous:i64,done:bool,owner:std::marker::PhantomData<std::rc::Rc<()>>,
}
impl<H:Stop> Coordinator<H> {
    pub(super) fn start<R,F>(id:u64,now:i64,open:F)->Result<Self,String>
    where R:Recording,F:FnOnce(tuner_live::Broadcast,Arc<AtomicBool>)->Result<(R,H),String>+Send+'static {
        Self::start_with_cancel(id,now,Arc::new(AtomicBool::new(false)),None,open)
    }
    fn start_with_cancel<R,F>(id:u64,now:i64,cancelled:Arc<AtomicBool>,cancel_token:Option<crate::decode::Cancel>,open:F)->Result<Self,String>
    where R:Recording,F:FnOnce(tuner_live::Broadcast,Arc<AtomicBool>)->Result<(R,H),String>+Send+'static {
        let rows=tuner_schedule_store::checked()?;
        let row=rows.iter().find(|s|s.id==id).ok_or("Unknown schedule")?.clone();
        let spec=row.broadcast.ok_or("Not a broadcast schedule")?;
        if unsafe{redux_tuner_schedule_stream_action(row.state,row.start,row.end,now,now,0)}!=1 {return Err("Schedule is not due".into())}
        let lease=reserve_capture()?;
        if !output_available(&row.destination) {return Err("Output file already exists or is unavailable".into())}
        let staging=temp(&row.destination)?;
        let snapshot=tuner_schedule_store::transition(&rows,id,1)?;
        let stop=Arc::new(AtomicBool::new(false));
        let (tx,receiver)=std::sync::mpsc::sync_channel(2);
        let worker_stop=stop.clone();let worker_cancel=cancelled.clone();
        let spawn=std::thread::Builder::new().name("blood-scheduled-stream".into()).spawn(move||worker(spec,staging,open,worker_stop,worker_cancel,tx,lease));
        if let Err(e)=spawn {let _=tuner_schedule_store::transition(&snapshot,id,3);return Err(e.to_string())}
        Ok(Self{row,snapshot,receiver,handle:None,stop,cancelled,cancel_token,previous:now,done:false,owner:std::marker::PhantomData})
    }
    fn current(&self)->Result<(),String> {
        if tuner_schedule_store::checked()? != self.snapshot {return Err("Schedule snapshot is stale".into())}
        Ok(())
    }
    fn abort(&mut self,error:String,state:i32)->Result<bool,String> {
        self.cancelled.store(true,AtomicOrdering::Release);
        if let Some(c)=&self.cancel_token {c.cancel()}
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
                Ok(Event::Done(Ok(staging)))=>{
                    if !self.stop.load(AtomicOrdering::Acquire) || self.cancelled.load(AtomicOrdering::Acquire) {return self.abort("Unexpected stream completion".into(),3)}
                    if let Err(e)=self.current() {return self.abort(e,3)}
                    if let Err(e)=fs::hard_link(&staging.path,&self.row.destination) {return self.abort(format!("Could not publish recording: {e}"),3)}
                    if let Err(e)=tuner_schedule_store::transition(&self.snapshot,self.row.id,2) {
                        self.done=true;return Err(format!("Published output but could not persist completion: {e}"));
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
        self.cancelled.store(true,AtomicOrdering::Release);if let Some(c)=&self.cancel_token {c.cancel()}if let Some(h)=&self.handle {h.cancel()}
        tuner_schedule_store::transition(&self.snapshot,self.row.id,4)?;
        self.done=true;Ok(())
    }
}
impl<H:Stop> Drop for Coordinator<H> {fn drop(&mut self) {if !self.done {self.cancelled.store(true,AtomicOrdering::Release);if let Some(c)=&self.cancel_token {c.cancel()}if let Some(h)=&self.handle {h.cancel()}let _=tuner_schedule_store::transition(&self.snapshot,self.row.id,3);}}}
#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Clone)]
    struct UnusedStop;
    impl Stop for UnusedStop {fn request_clean_stop(&self) {} fn cancel(&self) {}}
    struct UnusedReader;
    impl Read for UnusedReader {fn read(&mut self,_:&mut [u8])->io::Result<usize> {unreachable!()}}
    impl Recording for UnusedReader {fn finish(self)->Result<(),String> {unreachable!()}}
    #[test]
    fn cancellation_during_open_reaches_native_token() {
        const CHILD:&str="BLOOD_COORDINATOR_447_OPEN_CHILD";
        if std::env::var_os(CHILD).is_none() {
            let root=PathBuf::from(std::env::var_os("TEMP").unwrap());
            let temp=tempfile::Builder::new().prefix("profile-447-").tempdir_in(root).unwrap();
            let status=std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact","devices::tuner_schedule_coordinator::tests::cancellation_during_open_reaches_native_token"])
                .env(CHILD,"1").env("MPC_REDUX_CONFIG_DIR",temp.path()).env("BLOOD_DEVICES_TEST",temp.path()).status().unwrap();
            assert!(status.success());return
        }
        let _runtime=crate::BloodThread::enter().unwrap();
        let dest=device_profile_dir().join("record.ts");
        let spec=tuner_live::Broadcast::new(474000,8000,11,1,1).unwrap();
        let id=tuner_schedule_store::add_broadcast(100,200,0,spec,&dest,"Live").unwrap();
        let cancel=crate::decode::Cancel::default();
        let flag=cancel.reader_flag();let worker_cancel=cancel.clone();
        let (entered_tx,entered_rx)=std::sync::mpsc::channel();
        let (done_tx,done_rx)=std::sync::mpsc::channel();
        let mut job=Coordinator::<UnusedStop>::start_with_cancel::<UnusedReader,_>(id,100,flag,Some(cancel.clone()),move|_,_| {
            entered_tx.send(()).unwrap();
            let limit=std::time::Instant::now()+std::time::Duration::from_secs(5);
            while !worker_cancel.cancelled() && std::time::Instant::now()<limit {std::thread::yield_now()}
            done_tx.send(worker_cancel.cancelled()).unwrap();
            Err("cancelled during open".into())
        }).unwrap();
        entered_rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
        job.cancel().unwrap();
        assert!(done_rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap());
        assert!(cancel.cancelled());assert_eq!(tuner_schedule_store::checked().unwrap()[0].state,4);
        assert!(!dest.exists());
    }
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
