//! Synthetic callback and recording tests without devices or windows.
use super::*;
use super::super::super::tuner_graph::SyntheticSink;
use std::io::Read;

struct MockSource(SyntheticSink);
impl SampleSource for MockSource {
 fn read_pending(&mut self)->Result<(Vec<u8>,bool),String>{self.0.take()}
 fn stop(&mut self)->Result<(Vec<u8>,bool),String>{self.0.stop()}
 fn close(self:Box<Self>)->Result<(),String>{Ok(())}
}
fn spec()->Broadcast {Broadcast::new(474000,8000,1,1,2).unwrap()}
fn section(mut b:Vec<u8>)->Vec<u8> {
 let len=b.len()+1;b[1]=0xb0|((len>>8) as u8&15);b[2]=len as u8;
 let mut crc=0xffff_ffffu32;for &v in &b {crc^=(v as u32)<<24;for _ in 0..8 {crc=if crc&0x8000_0000!=0 {(crc<<1)^0x04c11db7}else{crc<<1};}}
 b.extend_from_slice(&crc.to_be_bytes());b
}
fn psi(pid:u16,section:&[u8])->Vec<u8> {
 let mut out=Vec::new();let mut cc=0;super::super::tuner_service::packetize(pid,&mut cc,section,&mut out).unwrap();out
}
fn data(pid:u16,cc:u8)->[u8;188] {
 let mut p=[0x55;188];p[0]=0x47;p[1]=0x40|((pid>>8) as u8&31);p[2]=pid as u8;p[3]=0x10|cc;p
}
fn pcr(pid:u16)->[u8;188] {
 let mut p=[0xff;188];p[0]=0x47;p[1]=(pid>>8) as u8&31;p[2]=pid as u8;p[3]=0x20;p[4]=183;p[5]=0x10;p[6..12].copy_from_slice(&[0,0,0,0,0x7e,0]);p
}
fn fixture()->Vec<u8> {
 let pat=section(vec![0,0,0,0,1,0xc1,0,0,0,1,0xe1,0,0,2,0xe1,0x10]);
 let pmt=section(vec![2,0,0,0,1,0xc1,0,0,0xe1,4,0xf0,0,0x1b,0xe1,1,0xf0,0,0x0f,0xe1,2,0xf0,0,6,0xe1,3,0xf0,0]);
 let sdt=section(vec![0x42,0,0,0,1,0xc1,0,0,0,2,0xff,0,1,0,0,0,0,2,0,0,0]);
 let mut out=psi(0,&pat);out.extend(psi(0x100,&pmt));out.extend(psi(17,&sdt));
 for pid in [0x101,0x102,0x103,0x111] {out.extend(data(pid,0));}
 out.extend(pcr(0x104));out
}
fn callback_selected(bytes:&[u8])->Result<Vec<u8>,String> {
 let sink=SyntheticSink::new(4096)?;let mut selector=super::super::tuner_service::Selector::new(spec());let mut selected=Vec::new();
 for chunk in bytes.chunks(53) {sink.inject(chunk)?;let (sample,overflow)=sink.take()?;if overflow{return Err("overflow".into())}selector.feed(&sample,&mut selected)?;}
 selector.finish()?;Ok(selected)
}
#[test]
fn actual_callback_filters_other_program_and_keeps_all_selected_pids() {
 let selected=callback_selected(&fixture()).unwrap();assert_eq!(selected.len()%188,0);
 let ids:Vec<u16>=selected.chunks_exact(188).map(|p|(u16::from(p[1]&31)<<8)|u16::from(p[2])).collect();
 assert_eq!(ids,vec![0,0x100,0x101,0x102,0x103,0x104]);
 assert!(selected.chunks_exact(188).any(|p|p==pcr(0x104)));
}
#[test]
fn rejected_wrong_identity_bad_alignment_and_continuity_gap() {
 let mut wrong=fixture();wrong[188*2+5+9]=3;
 assert!(callback_selected(&wrong).is_err());
 let mut invalid=fixture();invalid[188*4]=0;
 assert!(callback_selected(&invalid).is_err());
 let mut gap=fixture();gap.extend(data(0x101,3));
 assert!(callback_selected(&gap).is_err());
}
#[test]
fn overflow_and_cancel_never_become_clean_eof() {
 let sink=SyntheticSink::new(188).unwrap();sink.inject(&[0x47;376]).unwrap();let (_,overflow)=sink.take().unwrap();assert!(overflow);
 let sink=SyntheticSink::new(4096).unwrap();sink.inject(&fixture()).unwrap();
 let cancel=Cancel::default();let trigger=cancel.clone();let (mut record,stop)=Recording::new(Box::new(MockSource(sink)),spec(),cancel);
 stop.request_clean_stop();trigger.cancel();let mut out=[0u8;188];assert_eq!(record.read(&mut out).unwrap_err().kind(),io::ErrorKind::Interrupted);assert!(record.finish().is_err());
}
#[test]
fn clean_stop_drains_callback_and_only_then_reports_eof() {
 let sink=SyntheticSink::new(4096).unwrap();sink.inject(&fixture()).unwrap();
 let (mut record,stop)=Recording::new(Box::new(MockSource(sink)),spec(),Cancel::default());
 stop.request_clean_stop();let mut out=[0u8;188*16];let n=record.read(&mut out).unwrap();assert_eq!(n,188*6);
 assert_eq!(record.read(&mut out).unwrap(),0);record.finish().unwrap();
}
#[test]
fn idle_read_unblocks_when_another_thread_requests_stop() {
 use std::sync::mpsc;
 let (tx,rx)=mpsc::channel();
 let worker=std::thread::spawn(move||{
  let sink=SyntheticSink::new(4096).unwrap();
  let (mut record,stop)=Recording::new(Box::new(MockSource(sink)),spec(),Cancel::default());
  tx.send(stop).unwrap();let mut buf=[0u8;188];
  assert!(record.read(&mut buf).is_err());assert!(record.finish().is_err());
 });
 let stop=rx.recv_timeout(Duration::from_secs(2)).unwrap();let now=std::time::Instant::now();stop.request_clean_stop();
 worker.join().unwrap();assert!(now.elapsed()<Duration::from_secs(2));
}
struct BrokenClose(SyntheticSink);
impl SampleSource for BrokenClose {
 fn read_pending(&mut self)->Result<(Vec<u8>,bool),String>{self.0.take()}
 fn stop(&mut self)->Result<(Vec<u8>,bool),String>{self.0.stop()}
 fn close(self:Box<Self>)->Result<(),String>{Err("simulated graph close failure".into())}
}
#[test]
fn close_failure_and_inflight_overflow_are_errors_after_stop() {
 let sink=SyntheticSink::new(4096).unwrap();sink.inject(&fixture()).unwrap();
 let (mut record,stop)=Recording::new(Box::new(BrokenClose(sink)),spec(),Cancel::default());stop.request_clean_stop();
 let mut out=[0u8;188*16];assert!(record.read(&mut out).is_err());assert!(record.finish().is_err());
 let sink=SyntheticSink::new(188).unwrap();sink.inject(&[0x47;376]).unwrap();
 let (mut record,stop)=Recording::new(Box::new(MockSource(sink)),spec(),Cancel::default());stop.request_clean_stop();
 assert!(record.read(&mut out).is_err());assert!(record.finish().is_err());
}
#[test]
fn valid_wrong_network_and_changed_pat_fail_closed() {
 let mut wrong=fixture();
 let sdt=section(vec![0x42,0,0,0,1,0xc1,0,0,0,3,0xff,0,1,0,0,0,0,2,0,0,0]);
 wrong[188*2..188*3].copy_from_slice(&psi(17,&sdt));
 assert!(callback_selected(&wrong).is_err());
 let changed=section(vec![0,0,0,0,1,0xc3,0,0,0,1,0xe1,0,0,2,0xe1,0x10]);
 let mut repeated=psi(0,&changed);repeated[3]=0x11;
 let mut original=fixture();original.extend(repeated);assert!(callback_selected(&original).is_err());
}
#[test]
fn split_section_and_unaligned_initial_sample_select_correctly() {
 let pat=section(vec![0,0,0,0,1,0xc1,0,0,0,1,0xe1,0,0,2,0xe1,0x10]);
 let mut header=vec![2,0,0,0,1,0xc1,0,0,0xe1,4,0xf0,200,0x52,198];
 header.extend(std::iter::repeat_n(0,198));header.extend([0x1b,0xe1,1,0xf0,0,0x0f,0xe1,2,0xf0,0,6,0xe1,3,0xf0,0]);
 let pmt=section(header);
 let sdt=section(vec![0x42,0,0,0,1,0xc1,0,0,0,2,0xff,0,1,0,0,0,0,2,0,0,0]);
 let mut bytes=vec![0x31;73];bytes.extend(psi(0,&pat));bytes.extend(psi(0x100,&pmt));bytes.extend(psi(17,&sdt));
 for pid in [0x101,0x102,0x103] {bytes.extend(data(pid,0));}bytes.extend(pcr(0x104));
 let result=callback_selected(&bytes).unwrap();
 let ids:Vec<u16>=result.chunks_exact(188).map(|p|(u16::from(p[1]&31)<<8)|u16::from(p[2])).collect();
 assert_eq!(ids,vec![0,0x100,0x100,0x101,0x102,0x103,0x104]);
}
#[test]
#[ignore = "requires pinned FFmpeg and an isolated generated two-program fixture"]
fn two_program_fixture_decodes_only_selected_video_and_audio() {
 use std::{ffi::OsStr,fs,os::windows::process::CommandExt,path::PathBuf,process::Command};
 let ff=PathBuf::from(std::env::var_os("REDUX_TEST_FFMPEG").expect("set pinned REDUX_TEST_FFMPEG"));
 let probe=PathBuf::from(std::env::var_os("REDUX_TEST_FFPROBE").expect("set pinned REDUX_TEST_FFPROBE"));
 let root=std::env::var_os("REDUX_TEST_TMP").map(PathBuf::from).unwrap_or_else(||PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap().join(".temp"));
 assert!(ff.is_absolute() && probe.is_absolute() && root.is_absolute());
 fs::create_dir_all(&root).unwrap();
 let dir=tempfile::Builder::new().prefix("service-fixture-").tempdir_in(root).unwrap();
 let source=dir.path().join("multiplex.ts");let target=dir.path().join("selected.ts");
 let run=|exe:&PathBuf,args:&[&OsStr]|->Vec<u8>{
  let out=Command::new(exe).args(args).stdin(std::process::Stdio::null()).creation_flags(0x08000000).output().unwrap();
  assert!(out.status.success(),"{:?}: {}",exe,String::from_utf8_lossy(&out.stderr));out.stdout
 };
 let arguments:Vec<&OsStr>=vec!["-nostdin".as_ref(),"-v".as_ref(),"error".as_ref(),
  "-f".as_ref(),"lavfi".as_ref(),"-i".as_ref(),"color=c=red:size=64x48:rate=10:duration=4".as_ref(),
  "-f".as_ref(),"lavfi".as_ref(),"-i".as_ref(),"sine=frequency=440:sample_rate=48000:duration=4".as_ref(),
  "-f".as_ref(),"lavfi".as_ref(),"-i".as_ref(),"color=c=blue:size=64x48:rate=10:duration=4".as_ref(),
  "-f".as_ref(),"lavfi".as_ref(),"-i".as_ref(),"sine=frequency=880:sample_rate=48000:duration=4".as_ref(),
  "-map".as_ref(),"0:v".as_ref(),"-map".as_ref(),"1:a".as_ref(),"-map".as_ref(),"2:v".as_ref(),"-map".as_ref(),"3:a".as_ref(),
  "-c:v".as_ref(),"mpeg2video".as_ref(),"-g".as_ref(),"10".as_ref(),"-bf".as_ref(),"0".as_ref(),"-threads".as_ref(),"1".as_ref(),"-c:a".as_ref(),"mp2".as_ref(),
  "-program".as_ref(),"program_num=1:st=0:st=1".as_ref(),"-program".as_ref(),"program_num=2:st=2:st=3".as_ref(),
  "-mpegts_transport_stream_id".as_ref(),"1".as_ref(),"-mpegts_original_network_id".as_ref(),"2".as_ref(),"-f".as_ref(),"mpegts".as_ref(),source.as_os_str()];
 run(&ff,&arguments);
 let input=fs::read(&source).unwrap();assert!(input.len()>188*10);
 let selected=callback_selected(&input).unwrap();fs::write(&target,&selected).unwrap();
 let programs=run(&probe,&["-v".as_ref(),"error".as_ref(),"-show_entries".as_ref(),"program=program_id".as_ref(),"-of".as_ref(),"csv=p=0".as_ref(),target.as_os_str()]);
 let ids:Vec<_>=std::str::from_utf8(&programs).unwrap().lines().filter_map(|s|s.trim().trim_end_matches(',').parse::<u32>().ok()).collect();
 assert_eq!(ids,vec![1]);
 let image=|path:&std::path::Path,stream:&str|run(&ff,&["-nostdin".as_ref(),"-v".as_ref(),"error".as_ref(),"-i".as_ref(),path.as_os_str(),"-map".as_ref(),stream.as_ref(),"-frames:v".as_ref(),"1".as_ref(),"-pix_fmt".as_ref(),"rgb24".as_ref(),"-f".as_ref(),"rawvideo".as_ref(),"-".as_ref()]);
 let first=image(&source,"0:p:1:v:0");let other=image(&source,"0:p:2:v:0");let output=image(&target,"0:p:1:v:0");
 assert_eq!(first.len(),64*48*3);assert_eq!(other.len(),first.len());assert_eq!(output.len(),first.len());
 let error=|a:&[u8],b:&[u8]| a.iter().zip(b).map(|(x,y)|u64::from(x.abs_diff(*y))).sum::<u64>()/a.len() as u64;
 assert!(error(&first,&output)<=2);assert!(error(&other,&output)>40);
 let audio=|path:&std::path::Path,stream:&str|run(&ff,&["-nostdin".as_ref(),"-v".as_ref(),"error".as_ref(),"-i".as_ref(),path.as_os_str(),"-map".as_ref(),stream.as_ref(),"-t".as_ref(),"0.5".as_ref(),"-ac".as_ref(),"1".as_ref(),"-ar".as_ref(),"48000".as_ref(),"-f".as_ref(),"s16le".as_ref(),"-".as_ref()]);
 let crossings=|b:&[u8]|{assert!(b.len()>=20000);let s:Vec<i16>=b.chunks_exact(2).map(|x|i16::from_le_bytes([x[0],x[1]])).collect();s.windows(2).filter(|w|w[0]<=0 && w[1]>0).count()};
 let a=audio(&source,"0:p:1:a:0");let b=audio(&source,"0:p:2:a:0");let c=audio(&target,"0:p:1:a:0");
 let ca=crossings(&a);let cb=crossings(&b);let cc=crossings(&c);
 assert!(ca.abs_diff(cc)<20,"source {ca}, selected {cc}");assert!(cb>cc*3/2,"other {cb}, selected {cc}");
}
struct BrokenRead;
impl SampleSource for BrokenRead {
 fn read_pending(&mut self)->Result<(Vec<u8>,bool),String>{Err("simulated source read failure".into())}
 fn stop(&mut self)->Result<(Vec<u8>,bool),String>{Err("simulated source stop failure".into())}
 fn close(self:Box<Self>)->Result<(),String>{Err("simulated source close failure".into())}
}
#[test]
fn read_failure_is_sticky_and_cannot_finish_successfully() {
 let (mut record,_)=Recording::new(Box::new(BrokenRead),spec(),Cancel::default());
 let mut out=[0u8;188];assert!(record.read(&mut out).is_err());assert!(record.read(&mut out).is_err());assert!(record.finish().is_err());
}
#[test]
fn missing_requested_service_is_rejected_through_callback() {
 let sink=SyntheticSink::new(4096).unwrap();sink.inject(&fixture()).unwrap();let (data,overflow)=sink.take().unwrap();assert!(!overflow);
 let missing=Broadcast::new(474000,8000,3,1,2).unwrap();let mut selector=super::super::tuner_service::Selector::new(missing);
 assert!(selector.feed(&data,&mut Vec::new()).is_err());
}
#[test]
fn idle_read_unblocks_on_external_cancellation() {
 use std::sync::mpsc;
 let (tx,rx)=mpsc::channel();let cancel=Cancel::default();let trigger=cancel.clone();
 let worker=std::thread::spawn(move||{
  let sink=SyntheticSink::new(4096).unwrap();let (mut record,_)=Recording::new(Box::new(MockSource(sink)),spec(),cancel);tx.send(()).unwrap();
  let mut out=[0u8;188];assert_eq!(record.read(&mut out).unwrap_err().kind(),io::ErrorKind::Interrupted);assert!(record.finish().is_err());
 });
 rx.recv_timeout(Duration::from_secs(2)).unwrap();let now=std::time::Instant::now();trigger.cancel();worker.join().unwrap();assert!(now.elapsed()<Duration::from_secs(2));
}
struct LateCallback(SyntheticSink);
impl SampleSource for LateCallback {
 fn read_pending(&mut self)->Result<(Vec<u8>,bool),String>{self.0.take()}
 fn stop(&mut self)->Result<(Vec<u8>,bool),String>{
  let result=self.0.stop();let _=self.0.inject(&[1]);result
 }
 fn close(self:Box<Self>)->Result<(),String>{self.0.take().map(|_|())}
}
#[test]
fn callback_arriving_after_sink_drain_cannot_be_hidden_by_stop() {
 let sink=SyntheticSink::new(4096).unwrap();sink.inject(&fixture()).unwrap();
 let (mut record,stop)=Recording::new(Box::new(LateCallback(sink)),spec(),Cancel::default());stop.request_clean_stop();
 let mut out=[0u8;188*16];assert!(record.read(&mut out).is_err());assert!(record.finish().is_err());
}
#[test]
fn stale_program_maps_fail_before_recording_can_finish() {
 let sink=SyntheticSink::new(4096).unwrap();sink.inject(&fixture()).unwrap();let (data,overflow)=sink.take().unwrap();assert!(!overflow);
 let mut selector=super::super::tuner_service::Selector::new(spec());let mut out=Vec::new();selector.feed(&data,&mut out).unwrap();
 assert!(selector.check_map_time(std::time::Instant::now()+Duration::from_secs(16)).is_err());
}
#[test]
fn duplicate_elementary_pid_map_is_rejected_through_callback() {
 let mut bytes=fixture();
 let pmt=section(vec![2,0,0,0,1,0xc1,0,0,0xe1,4,0xf0,0,0x1b,0xe1,1,0xf0,0,0x0f,0xe1,1,0xf0,0]);
 bytes[188..376].copy_from_slice(&psi(0x100,&pmt));
 assert!(callback_selected(&bytes).is_err());
}
