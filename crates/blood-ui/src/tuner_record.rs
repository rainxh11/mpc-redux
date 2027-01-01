//! Guarded selected-service recording reader.
use std::{io::{self,Read},sync::{Arc,atomic::{AtomicBool,Ordering}},time::Duration};
use super::{Broadcast,super::tuner_graph::Graph};
use crate::decode::Cancel;
use super::tuner_service::Selector;

trait SampleSource {
 fn read_pending(&mut self)->Result<(Vec<u8>,bool),String>;
 fn stop(&mut self)->Result<(Vec<u8>,bool),String>;
 fn close(self:Box<Self>)->Result<(),String>;
}
impl SampleSource for Graph {
 fn read_pending(&mut self)->Result<(Vec<u8>,bool),String> {Graph::read_pending(self)}
 fn stop(&mut self)->Result<(Vec<u8>,bool),String> {Graph::stop(self)}
 fn close(self:Box<Self>)->Result<(),String> {Graph::close(*self)}
}
#[derive(Clone)]
pub(in crate::devices) struct RecordingStop(Arc<AtomicBool>);
impl RecordingStop {pub(in crate::devices) fn request_clean_stop(&self) {self.0.store(true,Ordering::Release)}}

pub(in crate::devices) struct Recording {
 source:Option<Box<dyn SampleSource>>, selector:Selector, stop:RecordingStop,cancel:Cancel,
 pending:Vec<u8>,offset:usize,stopped:bool,eof_observed:bool,failure:Option<(io::ErrorKind,String)>,
}
impl Recording {
 fn new(source:Box<dyn SampleSource>,spec:Broadcast,cancel:Cancel)->(Self,RecordingStop) {
  let stop=RecordingStop(Arc::new(AtomicBool::new(false)));
  (Self {source:Some(source),selector:Selector::new(spec),stop:stop.clone(),cancel,pending:Vec::new(),offset:0,stopped:false,eof_observed:false,failure:None},stop)
 }
 fn error(&mut self,kind:io::ErrorKind,message:impl Into<String>)->io::Error {
  let message=message.into();self.failure=Some((kind,message.clone()));self.pending.clear();self.offset=0;self.source.take();io::Error::new(kind,message)
 }
 pub(in crate::devices) fn finish(self)->Result<(),String> {
  if let Some((_,error))=&self.failure {return Err(error.clone())}
  if !self.stopped || !self.eof_observed || self.source.is_some() {return Err("Capture did not complete a clean stop and drain".into())}
  if self.cancel.cancelled() {return Err("Capture cancelled".into())}
  Ok(())
 }
}
impl Read for Recording {
 fn read(&mut self,out:&mut [u8])->io::Result<usize> {
  if out.is_empty() {return Ok(0)}
  if out.len()<188 {return Err(io::Error::new(io::ErrorKind::InvalidInput,"Capture reads require room for at least one TS packet"))}
  loop {
   if self.cancel.cancelled() {return Err(self.error(io::ErrorKind::Interrupted,"Capture cancelled"))}
   if let Some((kind,message))=&self.failure {return Err(io::Error::new(*kind,message.clone()))}
   if self.offset<self.pending.len() {
    let n=(out.len()/188*188).min(self.pending.len()-self.offset);
    out[..n].copy_from_slice(&self.pending[self.offset..self.offset+n]);self.offset+=n;return Ok(n)
   }
   self.pending.clear();self.offset=0;
   if self.stopped {self.eof_observed=true;return Ok(0)}
   if self.stop.0.load(Ordering::Acquire) {
    let stopped=match self.source.as_mut() {Some(source)=>source.stop(),None=>Err("Capture source is unavailable".into())};
    let (data,truncated)=match stopped {Ok(x)=>x,Err(e)=>return Err(self.error(io::ErrorKind::Other,e))};
    if self.cancel.cancelled() {return Err(self.error(io::ErrorKind::Interrupted,"Capture cancelled"))}
    if truncated {return Err(self.error(io::ErrorKind::Other,"Transport sink overflow"))}
    if let Err(e)=self.selector.feed(&data,&mut self.pending).and_then(|_|self.selector.finish()) {return Err(self.error(io::ErrorKind::Other,e))}
    let source=match self.source.take() {Some(source)=>source,None=>return Err(self.error(io::ErrorKind::Other,"Capture source is unavailable"))};
    if let Err(e)=source.close() {return Err(self.error(io::ErrorKind::Other,e))}
    if self.cancel.cancelled() {return Err(self.error(io::ErrorKind::Interrupted,"Capture cancelled"))}
    self.stopped=true;
    continue
   }
   let result=match self.source.as_mut() {Some(source)=>source.read_pending(),None=>Err("Capture source is unavailable".into())};
   let (data,truncated)=match result {Ok(x)=>x,Err(e)=>return Err(self.error(io::ErrorKind::Other,e))};
   if truncated {return Err(self.error(io::ErrorKind::Other,"Transport sink overflow"))}
   if let Err(e)=self.selector.feed(&data,&mut self.pending) {return Err(self.error(io::ErrorKind::Other,e))}
   if data.is_empty() {std::thread::sleep(Duration::from_millis(20));}
  }
 }
}
pub(in crate::devices) fn open_recording(spec:Broadcast,cancel:Cancel)->Result<(Recording,RecordingStop),String> {
 if cancel.cancelled() {return Err("Capture cancelled".into())}
 if cfg!(test) {return Err("BDA hardware is disabled in unit tests".into())}
 let mut graph=Graph::open_wait(4*1024*1024,||cancel.cancelled())?;
 if cancel.cancelled() {return Err("Capture cancelled".into())}
 graph.start(spec.frequency,spec.bandwidth)?;
 if cancel.cancelled() {return Err("Capture cancelled".into())}
 Ok(Recording::new(Box::new(graph),spec,cancel))
}

#[cfg(test)]
#[path = "tuner_record_tests.rs"]
mod tests;
