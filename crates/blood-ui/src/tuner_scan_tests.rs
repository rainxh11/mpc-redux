use super::*;

#[test]
fn tuner_worker_messages_handle_cancellation_and_broadcast_metadata() {
    use std::sync::{Arc, atomic::AtomicBool, mpsc};
    let (tx,rx)=mpsc::channel();
    NAV.with(|n| { let mut n=n.borrow_mut();n.pending.clear();n.scan_state=1;n.scan_job=Some(TunerJob { cancel:Arc::new(AtomicBool::new(false)),messages:rx,discard:false }); });
    let mut cat=crate::dvb::Catalogue::default();
    let mut service=crate::dvb::Service::default();
    service.id=27;service.transport_stream_id=5;service.pmt_pid=Some(100);service.name="Real stream service".into();
    cat.services.push(service);
    tx.send(TunerMessage::Frequency(474000,11)).unwrap();
    tx.send(TunerMessage::Found(474000,cat)).unwrap();
    tx.send(TunerMessage::Done(Ok(false))).unwrap();
    tuner_poll();
    NAV.with(|n| {let n=n.borrow();assert_eq!(n.scan_state,4);assert_eq!(n.scan_progress,100);assert_eq!(n.pending.len(),1);assert_eq!(n.pending[0].key.service,27);});
    NAV.with(|n| {let n=n.borrow();assert!(tuner_live::Broadcast::parse(&n.pending[0].source.to_string_lossy()).is_some());});
    let (tx,rx)=mpsc::channel();
    NAV.with(|n| {let mut n=n.borrow_mut();n.scan_state=1;n.scan_job=Some(TunerJob {cancel:Arc::new(AtomicBool::new(false)),messages:rx,discard:false});});
    mpc_tuner_stop(1);
    // Cancellation also wins if completion was queued just before the stop request.
    tx.send(TunerMessage::Done(Ok(false))).unwrap();
    tuner_poll();
    NAV.with(|n| {let n=n.borrow();assert_eq!(n.scan_state,0);assert!(n.pending.is_empty());});
}
#[test]
fn tuner_worker_failure_reports_failed_and_releases_job() {
    use std::sync::{Arc, atomic::AtomicBool, mpsc};
    let (tx,rx)=mpsc::channel();
    NAV.with(|n| {let mut n=n.borrow_mut();n.scan_state=1;n.scan_job=Some(TunerJob {cancel:Arc::new(AtomicBool::new(false)),messages:rx,discard:false});});
    tx.send(TunerMessage::Done(Err("No compatible tuner".into()))).unwrap();
    tuner_poll();
    NAV.with(|n| {let n=n.borrow();assert_eq!(n.scan_state,5);assert!(n.scan_job.is_none());assert_eq!(n.scan_error.as_deref(),Some("No compatible tuner"));});
}

#[test]
fn tuner_temporary_sample_is_removed_on_error_unwind() {
    let root=device_profile_dir(); std::fs::create_dir_all(&root).unwrap();
    let path=root.join(format!("tuner-cleanup-{}.ts",std::process::id()));
    let file=std::fs::OpenOptions::new().create_new(true).write(true).open(&path).unwrap();
    let guard=TunerTemp(path.clone()); drop(file); drop(guard);
    assert!(!path.exists());
}

#[test]
#[ignore = "requires an isolated MPEG-TS fixture"]
fn generated_stream_flows_through_sink_parser_and_scan_schedule() {
    use std::sync::{Arc, atomic::AtomicBool, mpsc};
    let source=crate::fixtures::Media::broadcast("scan.ts");
    let bytes=std::fs::read(&source.0).unwrap();
    let sink=tuner_sink::TransportSink::new(1024*1024).unwrap();
    for chunk in bytes.chunks(353) { assert_eq!(sink.push(chunk).unwrap(),chunk.len()); }
    let path=source.0.with_file_name("scan-fixture.ts");
    let (length,truncated)=sink.finish(&path).unwrap();
    let guard=TunerTemp(path.clone()); assert_eq!(length,bytes.len()); assert!(!truncated);
    let cat=crate::dvb::catalogue(path.to_str().unwrap()).unwrap(); drop(guard);
    let (tx,rx)=mpsc::channel();
    NAV.with(|n| {let mut n=n.borrow_mut();n.pending.clear();n.scan_state=1;n.options.ignore_encrypted=0;n.scan_job=Some(TunerJob {cancel:Arc::new(AtomicBool::new(false)),messages:rx,discard:false});});
    tx.send(TunerMessage::Found(474000,cat)).unwrap(); tx.send(TunerMessage::Done(Ok(false))).unwrap();
    tuner_poll();
    NAV.with(|n| { let n=n.borrow(); assert_eq!(n.scan_state,4); assert!(n.pending.iter().any(|c|c.name=="ActualNews" && c.audio.iter().any(|a|a.language.as_deref()==Some("eng")))); });
}

#[test]
fn late_results_cannot_revive_cancelled_or_discarded_scans() {
    use std::sync::{Arc,atomic::AtomicBool,mpsc};
    let _runtime=crate::BloodThread::enter().unwrap();
    let (tx,rx)=mpsc::channel();
    NAV.with(|n|{let mut n=n.borrow_mut();n.pending.clear();n.options=TunerOptions::default();n.scan_generation=9;n.scan_state=1;n.scan_progress=0;n.scan_job=Some(TunerJob{cancel:Arc::new(AtomicBool::new(false)),messages:rx,discard:false});});
    tx.send(TunerMessage::Frequency(474000,10)).unwrap();tuner_poll();
    NAV.with(|n|assert_eq!(n.borrow().scan_frequency,474000));
    assert!(!tuner_scan_policy::message(8,9,true,1,false,false,1));
    mpc_tuner_stop(1);mpc_tuner_stop(0);
    let mut cat=crate::dvb::Catalogue::default();let mut service=crate::dvb::Service::default();
    service.id=27;service.transport_stream_id=5;service.pmt_pid=Some(100);cat.services.push(service);
    tx.send(TunerMessage::Frequency(482000,50)).unwrap();tx.send(TunerMessage::Found(482000,cat)).unwrap();
    tx.send(TunerMessage::Done(Err("stopped".into()))).unwrap();tuner_poll();
    NAV.with(|n|{let n=n.borrow();assert_eq!(n.scan_state,0);assert!(n.pending.is_empty());assert!(n.scan_error.is_none());});
    let (tx,rx)=mpsc::channel();
    NAV.with(|n|{let mut n=n.borrow_mut();n.scan_state=1;n.scan_job=Some(TunerJob{cancel:Arc::new(AtomicBool::new(false)),messages:rx,discard:false});});
    mpc_tuner_stop(0);drop(tx);tuner_poll();
    NAV.with(|n|{let n=n.borrow();assert_eq!(n.scan_state,3);assert!(n.scan_error.is_none());});
}
#[test]
fn abi_rejects_unrepresentable_plans_and_out_of_range_updates() {
    use std::sync::{Arc,atomic::AtomicBool,mpsc};
    let _runtime=crate::BloodThread::enter().unwrap();
    let invalid=TunerOptions{first:1,last:i32::MAX,bandwidth:8000,offset:1,use_offset:1,ignore_encrypted:0};
    assert_eq!(unsafe{mpc_tuner_start(&invalid)},0);
    assert_eq!(unsafe{mpc_tuner_start(std::ptr::null())},0);
    let (tx,rx)=mpsc::channel();
    NAV.with(|n|{let mut n=n.borrow_mut();n.options=TunerOptions{first:474000,last:490001,bandwidth:8000,offset:166,use_offset:1,ignore_encrypted:0};n.scan_state=1;n.scan_progress=0;n.scan_frequency=0;n.scan_job=Some(TunerJob{cancel:Arc::new(AtomicBool::new(false)),messages:rx,discard:false});});
    tx.send(TunerMessage::Frequency(498000,50)).unwrap();tuner_poll();NAV.with(|n|assert_eq!(n.borrow().scan_frequency,0));
    tx.send(TunerMessage::Frequency(490166,90)).unwrap();tuner_poll();NAV.with(|n|assert_eq!(n.borrow().scan_frequency,490166));
    tx.send(TunerMessage::Frequency(474000,89)).unwrap();tuner_poll();NAV.with(|n|assert_eq!(n.borrow().scan_frequency,490166));
    tx.send(TunerMessage::Done(Ok(false))).unwrap();tuner_poll();
}

#[test]
fn scan_plan_and_frequency_policy_match_native_step_arithmetic() {
    let _runtime=crate::BloodThread::enter().unwrap();
    for first in [1_000i32,474_000,2_147_460_000] {
        for span in [0,1,7_999,8_000,16_001] {
            let Some(last)=first.checked_add(span) else {continue};
            for offset in [-166,0,166] {for use_offset in [false,true] {
                let opts=TunerOptions{first,last,bandwidth:8000,offset,use_offset:use_offset.into(),ignore_encrypted:0};
                let delta=if use_offset {i64::from(offset).abs()}else{0};
                let valid=i64::from(first)>delta && i64::from(last)+delta<=i64::from(i32::MAX);
                let plan=tuner_plan::Plan{first,last,bandwidth:8000,offset,use_offset};
                if !valid {assert_eq!(plan.len(),0);continue}
                let phases:Vec<i64>=if use_offset && offset!=0 {vec![0,i64::from(offset),-i64::from(offset)]}else{vec![0]};
                let steps=(i64::from(last)-i64::from(first))/8000+1;
                assert_eq!(plan.len(),steps as u64*phases.len() as u64);
                for step in 0..steps {for (phase,shift) in phases.iter().enumerate() {
                    let index=step as u64*phases.len() as u64+phase as u64;
                    let expected=(i64::from(first)+step*8000+shift) as i32;
                    assert_eq!(plan.frequency(index),Some(expected));
                    assert!(tuner_scan_policy::frequency(opts,expected,0,0));
                }}
                assert_eq!(plan.frequency(plan.len()),None);
            }}
        }
    }
}
