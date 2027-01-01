//! Thin typed adapters for Blood tuner state and schedule policies.
use super::{Channel,Schedule,TunerOptions};
use std::path::Path;
unsafe extern "C" {
    fn redux_tuner_runtime_generation(old:u64)->u64;
    fn redux_tuner_runtime_message(generation:u64,active:u64,job:i32,state:i32,cancelled:i32,discarded:i32,kind:i32)->i32;
    fn redux_tuner_runtime_completion(cancelled:i32,discarded:i32,failed:i32)->i32;
    fn redux_tuner_runtime_found(rows:*const i64,n:usize,frequency:i64,service:i64,transport:i64,network:i64,pmt:i32,encrypted:i32,ignore:i32,kind:i32)->i32;
    fn redux_tuner_schedule_add(rows:*const i64,n:usize,start:i64,end:i64,now:i64)->i32;
    fn redux_tuner_schedule_poll(rows:*const i64,n:usize,now:i64)->i64;
    fn redux_tuner_schedule_reload(state:i32)->i32;
    fn redux_tuner_runtime_frequency(first:i32,last:i32,bandwidth:i32,offset:i32,use_offset:i32,frequency:i32,progress:i32,previous:i32)->i32;
    fn redux_tuner_schedule_finish(success:i32)->i32;
}
pub(super) fn generation(old:u64)->Option<u64> {let v=unsafe{redux_tuner_runtime_generation(old)};(v!=0).then_some(v)}
pub(super) fn message(generation:u64,active:u64,job:bool,state:i32,cancelled:bool,discarded:bool,kind:i32)->bool {
    unsafe{redux_tuner_runtime_message(generation,active,job.into(),state,cancelled.into(),discarded.into(),kind)==1}
}
pub(super) fn completion(cancelled:bool,discarded:bool,failed:bool)->i32 {unsafe{redux_tuner_runtime_completion(cancelled.into(),discarded.into(),failed.into())}}
pub(super) fn frequency(options:TunerOptions,frequency:i32,progress:i32,previous:i32)->bool {
    unsafe{redux_tuner_runtime_frequency(options.first,options.last,options.bandwidth,options.offset,options.use_offset,frequency,progress,previous)==1}
}
pub(super) fn candidate(existing:&[Channel],frequency:i32,service:&crate::dvb::Service,ignore:bool)->i32 {
    let rows:Vec<i64>=existing.iter().flat_map(|c|[i64::from(c.key.frequency),i64::from(c.key.service),i64::from(c.key.transport),i64::from(c.key.network)]).collect();
    unsafe{redux_tuner_runtime_found(rows.as_ptr(),rows.len(),i64::from(frequency),i64::from(service.id),i64::from(service.transport_stream_id),i64::from(service.original_network_id.unwrap_or(0)),service.pmt_pid.is_some().into(),service.encrypted.into(),ignore.into(),service.service_type.map_or(-1,i32::from))}
}
pub(super) fn schedule_add(items:&[Schedule],start:i64,end:i64,now:i64,destination:&Path)->i32 {
    let rows:Vec<i64>=items.iter().flat_map(|s|[s.start,s.end,i64::from(s.state),i64::from(s.destination==destination)]).collect();
    unsafe{redux_tuner_schedule_add(rows.as_ptr(),rows.len(),start,end,now)}
}
pub(super) fn schedule_poll(items:&[Schedule],now:i64)->Option<(usize,i32)> {
    let rows:Vec<i64>=items.iter().flat_map(|s|[s.start,s.end,i64::from(s.state)]).collect();
    let value=unsafe{redux_tuner_schedule_poll(rows.as_ptr(),rows.len(),now)};
    (value>=0).then(||((value/8) as usize,(value%8) as i32))
}
pub(super) fn schedule_reload(state:i32)->Option<i32> {
    let value=unsafe{redux_tuner_schedule_reload(state)};(value>=0).then_some(value)
}
pub(super) fn schedule_finish(success:bool)->i32 {unsafe{redux_tuner_schedule_finish(success.into())}}
