//! Bounded storage for transport samples delivered by an eventual BDA sink.
//! This module does not create a graph or open hardware.
use std::{fs::OpenOptions, io::Write, path::Path, sync::Mutex};
unsafe extern "C" { fn redux_tuner_sink_accept(current:u64,incoming:u64,limit:u64)->u64; }
const MAX_BYTES:usize=32*1024*1024;
struct Data { bytes:Vec<u8>, truncated:bool, closed:bool }
pub struct TransportSink { limit:usize, inner:Mutex<Data> }
impl TransportSink {
    pub fn new(limit:usize)->Result<Self,String> {
        if limit==0 || limit>MAX_BYTES { return Err("Invalid transport sample limit".into()); }
        Ok(Self { limit, inner:Mutex::new(Data { bytes:Vec::new(), truncated:false, closed:false }) })
    }
    /// Called by the stream source. Returns the number of bytes actually stored.
    pub fn push(&self, sample:&[u8])->Result<usize,String> {
        let mut data=self.inner.lock().map_err(|_| "Transport sink lock poisoned")?;
        if data.closed { return Err("Transport sink is closed".into()); }
        let accepted=unsafe { redux_tuner_sink_accept(data.bytes.len() as u64,sample.len() as u64,self.limit as u64) } as usize;
        data.bytes.try_reserve(accepted).map_err(|_| "Could not allocate transport buffer")?;
        data.bytes.extend_from_slice(&sample[..accepted]);
        if accepted < sample.len() { data.truncated=true; }
        Ok(accepted)
    }
    /// Freeze the sample and write only complete TS packets to a new file.
    /// The caller chooses and owns an isolated temporary path.
    pub fn finish(&self,path:&Path)->Result<(usize,bool),String> {
        let mut data=self.inner.lock().map_err(|_| "Transport sink lock poisoned")?;
        if data.closed { return Err("Transport sink is closed".into()); }
        data.closed=true;
        let length=data.bytes.len()/188*188;
        if length<188*3 { return Err("Transport stream sample is too short".into()); }
        let mut file=OpenOptions::new().write(true).create_new(true).open(path).map_err(|e|e.to_string())?;
        if let Err(e)=file.write_all(&data.bytes[..length]).and_then(|_|file.flush()) {
            drop(file); let _=std::fs::remove_file(path); return Err(e.to_string());
        }
        Ok((length,data.truncated || length!=data.bytes.len()))
    }
    /// Start a fresh frequency capture after the graph has stopped.
    pub fn reset(&self)->Result<(),String> {
        let mut data=self.inner.lock().map_err(|_| "Transport sink lock poisoned")?;
        data.bytes.clear(); data.truncated=false; data.closed=false; Ok(())
    }
    /// Take currently buffered bytes while streaming, preserving the open state.
    pub fn take_pending(&self)->Result<(Vec<u8>,bool),String> {
        let mut data=self.inner.lock().map_err(|_| "Transport sink lock poisoned")?;
        if data.closed { return Err("Transport sink is closed".into()); }
        let truncated=std::mem::take(&mut data.truncated);
        Ok((std::mem::take(&mut data.bytes),truncated))
    }
    /// Drain a stopped graph without copying its buffer.
    pub fn drain(&self)->Result<(Vec<u8>,bool),String> {
        let mut data=self.inner.lock().map_err(|_| "Transport sink lock poisoned")?;
        data.closed=true;
        let truncated=data.truncated;
        Ok((std::mem::take(&mut data.bytes),truncated))
    }
    pub fn cancel(&self)->Result<(),String> {
        let mut data=self.inner.lock().map_err(|_| "Transport sink lock poisoned")?;
        data.closed=true; data.bytes.clear(); Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_samples_stop_and_cancellation_is_terminal() {
        let sink=TransportSink::new(564).unwrap();
        assert_eq!(sink.push(&[1;400]).unwrap(),400);
        assert_eq!(sink.push(&[2;200]).unwrap(),164);
        assert_eq!(sink.push(&[3]).unwrap(),0);
        sink.cancel().unwrap(); assert!(sink.push(&[4]).is_err());
        assert!(TransportSink::new(MAX_BYTES+1).is_err());
    }
}
