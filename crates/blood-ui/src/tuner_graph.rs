//! DirectShow BDA graph adapter. Graph objects stay on the thread that opened them.
use std::{ffi::c_void, marker::PhantomData, rc::Rc, sync::atomic::{AtomicBool,Ordering}};
use super::tuner_sink::TransportSink;
struct CallbackContext { sink:TransportSink, failed:AtomicBool }
type SampleFn=extern "C" fn(*mut c_void,*const u8,usize);
unsafe extern "C" {
 fn redux_tuner_graph_open(callback:Option<SampleFn>,context:*mut c_void,error:*mut i32)->*mut c_void;
 fn redux_tuner_graph_close(graph:*mut c_void)->i32;
 fn redux_tuner_graph_tune(graph:*mut c_void,frequency_khz:u32,bandwidth_mhz:u32)->i32;
 fn redux_tuner_graph_run(graph:*mut c_void)->i32;
 fn redux_tuner_graph_stop(graph:*mut c_void)->i32;
 #[cfg(test)] fn redux_tuner_callback_test(callback:SampleFn,context:*mut c_void,bytes:*const u8,len:usize)->i32;
}
extern "C" fn receive(context:*mut c_void,data:*const u8,len:usize) {
    if context.is_null() { return; }
    // The graph owns the stable context until it detaches the callback.
    let ctx=unsafe { &*context.cast::<CallbackContext>() };
    if len==0 {return;}
    if data.is_null() || len>isize::MAX as usize {ctx.failed.store(true,Ordering::Release);return;}
    let result=std::panic::catch_unwind(|| {
        let bytes=unsafe { std::slice::from_raw_parts(data,len) };
        ctx.sink.push(bytes)
    });
    if !matches!(result,Ok(Ok(_))) { ctx.failed.store(true,Ordering::Release); }
}
fn checked(hr:i32, stage:&str)->Result<(),String> {
    if hr<0 { Err(format!("{stage} failed (0x{:08X})",hr as u32)) } else { Ok(()) }
}
pub struct Graph { raw:*mut c_void, context:std::mem::ManuallyDrop<Box<CallbackContext>>, running:bool, _guard:super::tuner_bda::RuntimeGuard, _same_thread:PhantomData<Rc<()>> }
impl Graph {
    /// Opens hardware and constructs a graph. Invoke only after explicit user action.
    pub fn open(limit:usize)->Result<Self,String> {
        let guard=super::tuner_bda::RuntimeGuard::acquire()?;
        Self::open_with_guard(limit,guard)
    }
    /// Wait briefly for a previously cancelled stream to release the tuner.
    pub fn open_wait(limit:usize,cancelled:impl Fn()->bool)->Result<Self,String> {
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(7);
        loop {
            if cancelled() {return Err("Broadcast opening cancelled".into());}
            match super::tuner_bda::RuntimeGuard::acquire() {
                Ok(guard)=>return Self::open_with_guard(limit,guard),
                Err(error) if error=="The tuner is already in use" && std::time::Instant::now()<deadline => std::thread::sleep(std::time::Duration::from_millis(25)),
                Err(error)=>return Err(error),
            }
        }
    }
    fn open_with_guard(limit:usize,guard:super::tuner_bda::RuntimeGuard)->Result<Self,String> {
        let mut context=Box::new(CallbackContext { sink:TransportSink::new(limit)?, failed:AtomicBool::new(false) });
        let mut hr=0;
        let raw=unsafe { redux_tuner_graph_open(Some(receive),(&raw mut *context).cast(),&mut hr) };
        if raw.is_null() { return Err(format!("BDA graph initialization failed (0x{:08X})",hr as u32)); }
        Ok(Self { raw,context:std::mem::ManuallyDrop::new(context),running:false,_guard:guard,_same_thread:PhantomData })
    }
    pub fn start(&mut self,frequency_khz:u32,bandwidth_khz:u32)->Result<(),String> {
        if self.running { return Err("The tuner graph is already running".into()); }
        if bandwidth_khz==0 || bandwidth_khz%1000!=0 { return Err("Bandwidth must be a whole number of MHz".into()); }
        self.context.sink.reset()?; self.context.failed.store(false,Ordering::Release);
        checked(unsafe { redux_tuner_graph_tune(self.raw,frequency_khz,bandwidth_khz/1000) },"BDA tuning")?;
        checked(unsafe { redux_tuner_graph_run(self.raw) },"BDA graph start")?;
        self.running=true; Ok(())
    }
    /// Read bytes accumulated so far; the graph remains running.
    pub fn read_pending(&self)->Result<(Vec<u8>,bool),String> {
        if !self.running { return Err("The tuner graph is not running".into()); }
        if self.context.failed.load(Ordering::Acquire) { return Err("The transport sample sink failed".into()); }
        self.context.sink.take_pending()
    }
    pub fn stop(&mut self)->Result<(Vec<u8>,bool),String> {
        if !self.running { return Err("The tuner graph is not running".into()); }
        let result=checked(unsafe { redux_tuner_graph_stop(self.raw) },"BDA graph stop");
        result?; self.running=false;
        if self.context.failed.load(Ordering::Acquire) { return Err("The transport sample sink failed".into()); }
        self.context.sink.drain()
    }
    /// Close on the owning thread and report callback detachment failure.
    pub fn close(mut self)->Result<(),String> {
        if self.running {return Err("The tuner graph is still running".into());}
        let ok=unsafe { redux_tuner_graph_close(self.raw) };
        self.raw=std::ptr::null_mut();
        if ok!=0 {
            let failed=self.context.failed.load(Ordering::Acquire);
            unsafe {std::mem::ManuallyDrop::drop(&mut self.context)};
            if failed {Err("The transport sample sink failed during graph shutdown".into())} else {Ok(())}
        } else {super::tuner_bda::poison();Err("BDA graph close or callback detachment failed".into())}
    }
}
impl Drop for Graph {
    fn drop(&mut self) {
        if self.raw.is_null() {return;}
        // If a broken driver cannot stop or detach its callback, keep the
        // context alive rather than allow a late callback to use freed memory.
        if unsafe { redux_tuner_graph_close(self.raw) } != 0 {
            unsafe { std::mem::ManuallyDrop::drop(&mut self.context) };
        } else { super::tuner_bda::poison(); }
    }
}
#[cfg(test)]
mod tests {
 use super::*;
 #[test] fn actual_com_callback_forwards_bytes_to_bounded_sink() {
  let mut ctx=Box::new(CallbackContext{sink:TransportSink::new(564).unwrap(),failed:AtomicBool::new(false)});
  let data=[0x47;800];
  assert_eq!(unsafe { redux_tuner_callback_test(receive,(&raw mut *ctx).cast(),data.as_ptr(),data.len()) },1);
  let (actual,truncated)=ctx.sink.drain().unwrap();assert_eq!(actual.len(),564);assert!(truncated);assert!(!ctx.failed.load(Ordering::Acquire));
 }
 #[test] fn missing_callback_rejected_before_any_device_access() { let mut hr=0; let graph=unsafe { redux_tuner_graph_open(None,std::ptr::null_mut(),&mut hr) }; assert!(graph.is_null()); assert!(hr<0); }
 #[test]
 #[ignore = "requires an isolated MPEG-TS fixture"]
 fn generated_transport_through_real_callback_and_sink() {
  let source=crate::fixtures::Media::broadcast("graph.ts");
  let bytes=std::fs::read(&source.0).unwrap();
  let output=source.0.with_file_name("callback-fixture.ts");
  let mut ctx=Box::new(CallbackContext{sink:TransportSink::new(1024*1024).unwrap(),failed:AtomicBool::new(false)});
  for sample in bytes.chunks(353) { assert_eq!(unsafe { redux_tuner_callback_test(receive,(&raw mut *ctx).cast(),sample.as_ptr(),sample.len()) },1); }
  let (written,truncated)=ctx.sink.finish(&output).unwrap();assert_eq!(written,bytes.len());assert!(!truncated);
  let cat=crate::dvb::catalogue(output.to_str().unwrap()).unwrap();
  assert!(cat.services.iter().any(|s|s.name=="ActualNews"));
  std::fs::remove_file(output).unwrap();
 }
 #[test] fn empty_graph_cleanup_and_operations_fail_closed() {
  let null=std::ptr::null_mut();
  assert_eq!(unsafe { redux_tuner_graph_close(null) },1);
  assert!(unsafe { redux_tuner_graph_tune(null,474000,8) }<0);
  assert!(unsafe { redux_tuner_graph_run(null) }<0);
  assert!(unsafe { redux_tuner_graph_stop(null) }<0);
 }
 #[test] fn hresult_errors_are_not_success() { assert!(checked(-1,"open").is_err());assert!(checked(0,"open").is_ok()); }
}

// Test-only wrapper around the production callback and bounded sink.
#[cfg(test)]
#[derive(Clone)]
pub(super) struct SyntheticSink(std::sync::Arc<CallbackContext>);
#[cfg(test)]
impl SyntheticSink {
 pub(super) fn new(limit:usize)->Result<Self,String> {
  Ok(Self(std::sync::Arc::new(CallbackContext{sink:TransportSink::new(limit)?,failed:AtomicBool::new(false)})))
 }
 pub(super) fn inject(&self,bytes:&[u8])->Result<(),String> {
  let result=unsafe {redux_tuner_callback_test(receive,std::sync::Arc::as_ptr(&self.0).cast_mut().cast(),bytes.as_ptr(),bytes.len())};
  if result!=1 || self.0.failed.load(Ordering::Acquire) {return Err("Synthetic callback failed".into())}
  Ok(())
 }
 pub(super) fn take(&self)->Result<(Vec<u8>,bool),String> {
  if self.0.failed.load(Ordering::Acquire) {return Err("Synthetic callback failed".into())}
  self.0.sink.take_pending()
 }
 pub(super) fn stop(&self)->Result<(Vec<u8>,bool),String> {
  if self.0.failed.load(Ordering::Acquire) {return Err("Synthetic callback failed".into())}
  self.0.sink.drain()
 }
}
