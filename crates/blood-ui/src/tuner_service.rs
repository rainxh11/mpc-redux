//! Bounded selected-service transport filtering.
use std::{collections::HashMap, time::{Duration, Instant}};
use super::Broadcast;

unsafe extern "C" {
 fn redux_dvb_live_find_sync(b:*const u8,n:usize)->i32;
 fn redux_dvb_packet(b:*const u8,n:usize,buf:*mut u8,bn:usize,st:*mut u64,sn:usize,out:*mut u8,on:usize,used:*mut u64,un:usize)->u32;
 fn redux_dvb_live_pat(b:*const u8,n:usize,service:u32,transport:u32,out:*mut u64,on:usize)->u32;
 fn redux_dvb_live_duplicate(b:*const u8,n:usize,prev:*const u8,pn:usize)->u32;
 fn redux_dvb_live_continuity(b:*const u8,n:usize,previous:u32,out:*mut u32,on:usize)->u32;
 fn redux_tuner_service_pat(b:*const u8,n:usize,service:u32,transport:u32,out:*mut u8,on:usize)->u32;
 fn redux_tuner_service_pmt(b:*const u8,n:usize,pid:u32,service:u32,out:*mut u8,on:usize)->u32;
 fn redux_tuner_service_sdt(b:*const u8,n:usize,service:u32,transport:u32,network:u32,out:*mut u64,on:usize)->u32;
}
const LIMIT:usize=16*1024*1024;
const START_TIMEOUT:Duration=Duration::from_secs(15);
const PSI_TIMEOUT:Duration=Duration::from_secs(15);
const SDT_TIMEOUT:Duration=Duration::from_secs(45);

struct Continuity { cc:u32, previous:Option<[u8;188]> }
impl Continuity {
 fn new()->Self {Self{cc:16,previous:None}}
 fn check(&mut self,p:&[u8;188])->Result<bool,String> {
  let old=self.previous.as_ref().map_or(&[][..],|v|&v[..]);
  let duplicate=unsafe {redux_dvb_live_duplicate(p.as_ptr(),188,old.as_ptr(),old.len())};
  if duplicate==2 {return Ok(false)}
  if duplicate!=1 {return Err("Transport contains an invalid or conflicting packet".into())}
  let mut out=[16u32,1];
  let ok=unsafe {redux_dvb_live_continuity(p.as_ptr(),188,self.cc,out.as_mut_ptr(),2)};
  if ok==0 || out[1]!=0 {return Err("Transport continuity or packet header failed".into())}
  self.cc=out[0];
  if matches!((p[3]>>4)&3,1|3) {self.previous=Some(*p)}
  Ok(true)
 }
}
struct Assembler {buf:[u8;4096], state:[u64;2], continuity:Continuity}
impl Assembler {
 fn new()->Self {Self{buf:[0;4096],state:[0,16],continuity:Continuity::new()}}
 fn feed(&mut self,p:&[u8;188])->Result<Vec<Vec<u8>>,String> {
  if !self.continuity.check(p)? {return Ok(Vec::new())}
  let mut out=[0u8;8192];let mut used=[0u64];
  if unsafe {redux_dvb_packet(p.as_ptr(),188,self.buf.as_mut_ptr(),4096,self.state.as_mut_ptr(),2,out.as_mut_ptr(),8192,used.as_mut_ptr(),1)}==0 {return Err("Invalid PSI packet".into())}
  let end=usize::try_from(used[0]).ok().filter(|v|*v<=out.len()).ok_or("Invalid PSI output length")?;
  let mut sections=Vec::new();let mut pos=0;
  while pos<end {
   if end-pos<2 {return Err("Invalid PSI section framing".into())}
   let n=u16::from_be_bytes([out[pos],out[pos+1]]) as usize;pos+=2;
   if n>end-pos {return Err("Truncated PSI section".into())}
   sections.push(out[pos..pos+n].to_vec());pos+=n;
  }
  Ok(sections)
 }
}
pub(super) fn packetize(pid:u16,cc:&mut u8,section:&[u8],out:&mut Vec<u8>)->Result<(),String> {
 let mut pos=0usize;let mut first=true;
 while pos<section.len() {
  if out.len().checked_add(188).is_none_or(|n|n>LIMIT) {return Err("Selected transport output overflow".into())}
  let mut p=[0xffu8;188];p[0]=0x47;p[1]=((pid>>8) as u8&31)|if first {0x40}else{0};p[2]=pid as u8;p[3]=0x10|*cc;*cc=(*cc+1)&15;
  let begin=if first {p[4]=0;5}else{4};let n=(188-begin).min(section.len()-pos);
  p[begin..begin+n].copy_from_slice(&section[pos..pos+n]);out.extend_from_slice(&p);pos+=n;first=false;
 }
 Ok(())
}

pub(super) struct Selector {
 spec:Broadcast,started:Instant, partial:[u8;188],used:usize, sync:[u8;377], sync_len:usize, sync_scanned:usize, aligned:bool,
 pat:Assembler,pmt:Assembler,sdt:Assembler, selected:Option<u16>,
 pat_input:Option<Vec<u8>>,pat_output:Option<[u8;16]>,pmt_input:Option<Vec<u8>>,sdt_input:Option<Vec<u8>>,
 pids:[u8;8192],seen:HashMap<u16,Continuity>, pat_cc:u8,pmt_cc:u8,
 pat_time:Option<Instant>,pmt_time:Option<Instant>,sdt_time:Option<Instant>,
 started_output:bool,payload_seen:bool,
}
impl Selector {
 pub(super) fn new(spec:Broadcast)->Self {Self {spec,started:Instant::now(),partial:[0;188],used:0,sync:[0;377],sync_len:0,sync_scanned:0,aligned:false,
  pat:Assembler::new(),pmt:Assembler::new(),sdt:Assembler::new(),selected:None,
  pat_input:None,pat_output:None,pmt_input:None,sdt_input:None,pids:[0;8192],seen:HashMap::new(),
  pat_cc:0,pmt_cc:0,pat_time:None,pmt_time:None,sdt_time:None,started_output:false,payload_seen:false}}
 fn ready(&self)->bool {self.selected.is_some()&&self.pat_output.is_some()&&self.pmt_input.is_some()&&self.sdt_input.is_some()}
 pub(super) fn check_map_time(&self,now:Instant)->Result<(),String> {
  if !self.ready() && now.duration_since(self.started)>START_TIMEOUT {return Err("Selected service maps are missing".into())}
  if self.pat_time.is_some_and(|t|now.duration_since(t)>PSI_TIMEOUT) || self.pmt_time.is_some_and(|t|now.duration_since(t)>PSI_TIMEOUT)
    || self.sdt_time.is_some_and(|t|now.duration_since(t)>SDT_TIMEOUT) {return Err("Selected service maps are stale".into())}
  Ok(())
 }
 pub(super) fn poll(&self)->Result<(),String> {self.check_map_time(Instant::now())}
 pub(super) fn finish(&self)->Result<(),String> {
  self.poll()?;
  if !self.aligned || self.used!=0 {return Err("Transport ended with a partial packet".into())}
  if !self.ready()||!self.started_output||!self.payload_seen {return Err("Selected service has no complete transport".into())}
  Ok(())
 }
 pub(super) fn feed(&mut self,bytes:&[u8],out:&mut Vec<u8>)->Result<(),String> {
  self.poll()?;
  let mut pos=0;
  while !self.aligned && pos<bytes.len() {
   self.sync[self.sync_len]=bytes[pos];self.sync_len+=1;pos+=1;
   if self.sync_len==377 {
    if unsafe {redux_dvb_live_find_sync(self.sync.as_ptr(),self.sync_len)}==0 {
     self.aligned=true;let initial=self.sync;self.sync_len=0;self.ingest(&initial,out)?;
    } else {
     self.sync.copy_within(1..377,0);self.sync_len=376;self.sync_scanned+=1;
     if self.sync_scanned>=188 {return Err("Transport packet alignment was not found".into())}
    }
   }
  }
  if self.aligned {self.ingest(&bytes[pos..],out)?;}
  Ok(())
 }
 fn ingest(&mut self,bytes:&[u8],out:&mut Vec<u8>)->Result<(),String> {
  let mut pos=0;
  while pos<bytes.len() {
   let n=(188-self.used).min(bytes.len()-pos);self.partial[self.used..self.used+n].copy_from_slice(&bytes[pos..pos+n]);self.used+=n;pos+=n;
   if self.used==188 {let p=self.partial;self.used=0;self.packet(&p,out)?;}
  }
  Ok(())
 }
 fn emit_tables(&mut self,out:&mut Vec<u8>)->Result<(),String> {
  let pat=self.pat_output.ok_or("Missing PAT")?;
  let pmt=self.pmt_input.as_ref().ok_or("Missing PMT")?;
  packetize(0,&mut self.pat_cc,&pat,out)?;
  packetize(self.selected.ok_or("Missing PMT PID")?,&mut self.pmt_cc,pmt,out)?;
  self.started_output=true;Ok(())
 }
 fn packet(&mut self,p:&[u8;188],out:&mut Vec<u8>)->Result<(),String> {
  if p[0]!=0x47 {return Err("Transport packet alignment was lost".into())}
  let pid=(u16::from(p[1]&31)<<8)|u16::from(p[2]);let was_ready=self.ready();let now=Instant::now();
  if pid==0 {
   for section in self.pat.feed(p)? {
    let mut info=[0u64;4];let mut generated=[0u8;16];
    if unsafe {redux_dvb_live_pat(section.as_ptr(),section.len(),self.spec.service.into(),self.spec.transport.into(),info.as_mut_ptr(),4)}==0 || info[1]!=0 || info[2]!=0 || info[3]>=8191 || info[3]<32 {return Err("Invalid, unsupported or missing selected service PAT".into())}
    if unsafe {redux_tuner_service_pat(section.as_ptr(),section.len(),self.spec.service.into(),self.spec.transport.into(),generated.as_mut_ptr(),16)}==0 {return Err("Could not construct selected service PAT".into())}
    if self.pat_input.as_ref().is_some_and(|old|*old!=section) {return Err("Selected service PAT changed".into())}
    self.selected=Some(info[3] as u16);self.pat_input=Some(section);self.pat_output=Some(generated);self.pat_time=Some(now);
    if was_ready {packetize(0,&mut self.pat_cc,&generated,out)?;}
   }
  } else if Some(pid)==self.selected {
   for section in self.pmt.feed(p)? {
    if section.len()<8 || section[6]!=0 || section[7]!=0 {return Err("Unsupported multi-section PMT".into())}
    let mut map=[0u8;8192];
    if unsafe {redux_tuner_service_pmt(section.as_ptr(),section.len(),pid.into(),self.spec.service.into(),map.as_mut_ptr(),map.len())}==0 {return Err("Invalid selected service PMT".into())}
    if self.pmt_input.as_ref().is_some_and(|old|*old!=section) {return Err("Selected service PMT changed".into())}
    self.pids=map;self.pmt_input=Some(section.clone());self.pmt_time=Some(now);
    if was_ready {packetize(pid,&mut self.pmt_cc,&section,out)?;}
   }
  } else if pid==17 {
   for section in self.sdt.feed(p)? {
    if section.first().copied()!=Some(0x42) {continue}
    let mut info=[0u64;4];
    if unsafe {redux_tuner_service_sdt(section.as_ptr(),section.len(),self.spec.service.into(),self.spec.transport.into(),self.spec.network.into(),info.as_mut_ptr(),4)}==0 || info[1]!=0 || info[2]!=0 || info[3]!=1 {return Err("Service or network identity was not confirmed".into())}
    if self.sdt_input.as_ref().is_some_and(|old|*old!=section) {return Err("Service identity changed".into())}
    self.sdt_input=Some(section);self.sdt_time=Some(now);
   }
  } else if self.ready() && self.pids[pid as usize]!=0 {
   if self.seen.entry(pid).or_insert_with(Continuity::new).check(p)? {
    if out.len().checked_add(188).is_none_or(|n|n>LIMIT) {return Err("Selected transport output overflow".into())}
    out.extend_from_slice(p);
    if self.pids[pid as usize]==1 && matches!((p[3]>>4)&3,1|3) {self.payload_seen=true;}
   }
  }
  if !was_ready && self.ready() {self.emit_tables(out)?;}
  Ok(())
 }
}
