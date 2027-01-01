//! Bounded rolling DVB actual-transport SDT and now/next EIT updates.
//! Feed transport bytes from one selected source only; this module never opens it.
use std::{collections::BTreeMap,fmt};
unsafe extern "C" {
    fn redux_dvb_packet(
        b: *const u8,
        n: usize,
        buf: *mut u8,
        bn: usize,
        st: *mut u64,
        sn: usize,
        out: *mut u8,
        on: usize,
        used: *mut u64,
        un: usize,
    ) -> u32;
    fn redux_dvb_live_schedule(b:*const u8,n:usize,service:u32,transport:u32,network:u32,out:*mut u64,on:usize)->u32;
    fn redux_dvb_live_clock(b:*const u8,n:usize,out:*mut i64,on:usize)->u32;
    fn redux_dvb_live_time_rank(now:i64,start:i64,end:i64)->u32;
    fn redux_dvb_live_section(
        b: *const u8,
        n: usize,
        pid: u32,
        service: u32,
        transport: u32,
        network: u32,
        out: *mut u64,
        on: usize,
    ) -> u32;
    fn redux_dvb_live_pat(b:*const u8,n:usize,service:u32,transport:u32,out:*mut u64,on:usize)->u32;
    fn redux_dvb_live_pmt(b:*const u8,n:usize,pid:u32,service:u32,out:*mut u64,on:usize)->u32;
    fn redux_dvb_live_program_change(old:u32,new:u32)->u32;
    fn redux_dvb_live_pmt_change(old:u32,new:u32)->u32;
    fn redux_dvb_live_table_action(old:u32, old_last:u32, version:u32, number:u32, last:u32, slot:u32) -> u32;
    fn redux_dvb_live_continuity(b:*const u8, n:usize, previous:u32, out:*mut u32, on:usize) -> u32;
    fn redux_dvb_live_reset_epoch(duplicate:u32, continuity_ok:u32, discontinuity:u32) -> u32;
    fn redux_dvb_live_service_section(changed:u32, found:u32, previous:u32, number:u32) -> u32;
    fn redux_dvb_live_service_removed(complete:u32, seen:u32) -> u32;
    fn redux_dvb_live_duplicate(packet: *const u8, n: usize, previous: *const u8, pn: usize)
    -> u32;
    fn redux_dvb_service(b: *const u8, n: usize, p: u64, out: *mut u64, on: usize) -> u64;
    fn redux_dvb_event(b: *const u8, n: usize, p: u64, out: *mut u64, on: usize) -> u64;
    fn redux_dvb_text_encoding(b: *const u8, n: usize, out: *mut u64, on: usize) -> u32;
}
unsafe extern "system" {
    fn MultiByteToWideChar(
        cp: u32,
        flags: u32,
        b: *const u8,
        n: i32,
        out: *mut u16,
        capacity: i32,
    ) -> i32;
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Identity {
    pub service_id: u16,
    pub transport_stream_id: u16,
    pub original_network_id: u16,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Station {
    pub name: String,
    pub provider: String,
    pub service_type: u8,
    pub encrypted: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Programme {
    pub event_id: u16,
    pub language: Option<String>,
    pub title: String,
    pub description: String,
    pub start_utc: i64,
    pub end_utc: i64,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub identity: Identity,
    pub station: Option<Station>,
    pub now: Option<Programme>,
    pub next: Option<Programme>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeedError {
    InvalidIdentity,
    SyncLost,
}
impl fmt::Display for FeedError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}",
            match self {
                Self::InvalidIdentity => "Invalid DVB service identity",
                Self::SyncLost => "Transport stream lost packet alignment; reset the parser",
            }
        )
    }
}
impl std::error::Error for FeedError {}
struct Assembler {
    buffer: [u8; 4096],
    state: [u64; 2],
    previous: Option<[u8; 188]>,
}
impl Assembler {
    fn new() -> Self {
        Self {
            buffer: [0; 4096],
            state: [0, 16],
            previous: None,
        }
    }
}
#[derive(Clone)]
struct Table {
    version: Option<u8>,
    last: u8,
    sections: Vec<Option<Vec<u8>>>,
}
impl Table {
    fn new() -> Self {
        Self {
            version: None,
            last: 0,
            sections: Vec::new(),
        }
    }
    /// Decide before mutating so malformed sections cannot poison version state.
    fn accepts(&self, version: u8, number: usize, last: u8, section: &[u8]) -> bool {
        let slot=match self.sections.get(number).and_then(Option::as_ref) {
            None => 0,
            Some(old) if old == section => 1,
            Some(_) => 2,
        };
        unsafe { redux_dvb_live_table_action(self.version.map_or(32,u32::from), self.last.into(), version.into(), number as u32, last.into(), slot) != 0 }
    }
    /// Return true when the version was replaced.
    fn commit(&mut self, version: u8, number: usize, last: u8, section: &[u8]) -> bool {
        let changed = self.version != Some(version);
        if changed {
            self.version = Some(version);
            self.last = last;
            self.sections = vec![None; usize::from(last) + 1];
        }
        self.sections[number] = Some(section.to_vec());
        changed
    }
    fn complete(&self) -> bool {
        !self.sections.is_empty() && self.sections.iter().all(Option::is_some)
    }
}
// One bounded PAT/selected-PMT observer for a navigation-authorized source.
// Unknown PID=8192; a complete PAT without the selected service=8191.
pub(crate) struct ProgramTracker {
    identity:Identity, pat_asm:Assembler, pmt_asm:Assembler,
    pat:Table, pmt:Table, candidate:Option<(u8,u16)>, selected:u32, applied_pmt:Option<u8>, needs_pat:bool,
}
impl ProgramTracker {
    pub(crate) fn new(identity:Identity)->Self {
        Self {identity,pat_asm:Assembler::new(),pmt_asm:Assembler::new(),pat:Table::new(),pmt:Table::new(),candidate:None,selected:8192,applied_pmt:None,needs_pat:false}
    }
    pub(crate) fn reset(&mut self) { *self=Self::new(self.identity); }
    pub(crate) fn unavailable(&self)->bool { self.selected==8191 || self.needs_pat }
    /// True invalidates the current SI snapshot. All section validation and
    /// version/availability transition policy are performed by Blood.
    pub(crate) fn push_packet(&mut self,packet:&[u8;188])->bool {
        let pid=(u16::from(packet[1]&31)<<8)|u16::from(packet[2]);
        if pid!=0 && u32::from(pid)!=self.selected { return false; }
        let asm=if pid==0 { &self.pat_asm } else { &self.pmt_asm };
        let previous=asm.previous.as_ref().map_or(&[][..],|v|&v[..]);
        let duplicate=unsafe {redux_dvb_live_duplicate(packet.as_ptr(),188,previous.as_ptr(),previous.len())};
        if duplicate==2 { return false; }
        let mut continuity=[16u32,1];
        let ok=unsafe {redux_dvb_live_continuity(packet.as_ptr(),188,asm.state[1] as u32,continuity.as_mut_ptr(),2)};
        if unsafe {redux_dvb_live_reset_epoch(duplicate,ok,continuity[1])}!=0 { self.reset(); self.needs_pat=true; return true; }
        let asm=if pid==0 { &mut self.pat_asm } else { &mut self.pmt_asm };
        let mut out=[0u8;8192];let mut used=[0u64];
        let ok=unsafe {redux_dvb_packet(packet.as_ptr(),188,asm.buffer.as_mut_ptr(),4096,asm.state.as_mut_ptr(),2,out.as_mut_ptr(),8192,used.as_mut_ptr(),1)};
        if ok==0 {self.reset();self.needs_pat=true;return true;}
        let mode=(packet[3]>>4)&3;
        if mode==1 || mode==3 {asm.previous=Some(*packet);}
        let end=(used[0] as usize).min(out.len());let mut p=0usize;let mut changed=false;
        while p+2<=end {
            let n=usize::from(u16::from_be_bytes([out[p],out[p+1]]));p+=2;
            let Some(next)=p.checked_add(n).filter(|&v|v<=end) else {self.reset();self.needs_pat=true;return true;};
            changed|=self.section(pid,&out[p..next]);p=next;
        }
        changed
    }
    fn section(&mut self,pid:u16,section:&[u8])->bool {
        if pid==0 {
            let mut info=[0u64;4];
            if unsafe {redux_dvb_live_pat(section.as_ptr(),section.len(),self.identity.service_id.into(),self.identity.transport_stream_id.into(),info.as_mut_ptr(),4)}==0 {return false;}
            let (version,number,last,target)=(info[0] as u8,info[1] as usize,info[2] as u8,info[3] as u16);
            if !self.pat.accepts(version,number,last,section) {return false;}
            let changed=self.pat.version!=Some(version);
            if !changed && target<8191 && self.candidate.is_some_and(|(n,_)| usize::from(n)!=number) {return false;}
            if self.pat.commit(version,number,last,section) {self.candidate=None;}
            if target<8191 {self.candidate=Some((number as u8,target));}
            if !self.pat.complete() {return false;}
            let selected=self.candidate.map_or(8191,|(_,p)|u32::from(p));
            let invalidated=unsafe {redux_dvb_live_program_change(self.selected,selected)}!=0;
            if self.selected!=selected {self.pmt=Table::new();self.pmt_asm=Assembler::new();self.applied_pmt=None;}
            self.selected=selected;
            self.needs_pat=false;
            invalidated
        } else {
            let mut info=[0u64;3];
            if unsafe {redux_dvb_live_pmt(section.as_ptr(),section.len(),pid.into(),self.identity.service_id.into(),info.as_mut_ptr(),3)}==0 {return false;}
            let (version,number,last)=(info[0] as u8,info[1] as usize,info[2] as u8);
            if !self.pmt.accepts(version,number,last,section) {return false;}
            self.pmt.commit(version,number,last,section);
            if !self.pmt.complete() {return false;}
            let changed=unsafe {redux_dvb_live_pmt_change(self.applied_pmt.map_or(32,u32::from),version.into())}!=0;
            self.applied_pmt=Some(version);changed
        }
    }
}
struct ScheduleSegment { current:Table, previous:Option<Table> }
impl ScheduleSegment { fn new()->Self {Self {current:Table::new(),previous:None}} }
pub struct LiveParser {
    identity: Identity,
    partial: [u8; 188],
    used: usize,
    lost: bool,
    sdt_asm: Assembler,
    eit_asm: Assembler,
    clock_asm: Assembler,
    sdt: Table,
    eit: Table,
    sdt_seen_target: bool,
    sdt_target_section: Option<u8>,
    present:Option<Programme>, following:Option<Programme>, utc:Option<i64>, broadcast_clock:bool, dirty:bool,
    schedule:BTreeMap<(u8,u8),ScheduleSegment>,
    snapshot: Snapshot,
}
impl LiveParser {
    pub fn new(identity: Identity) -> Result<Self, FeedError> {
        if identity.service_id == 0 {
            return Err(FeedError::InvalidIdentity);
        }
        Ok(Self {
            identity,
            partial: [0; 188],
            used: 0,
            lost: false,
            sdt_asm: Assembler::new(),
            eit_asm: Assembler::new(),
            clock_asm: Assembler::new(),
            sdt: Table::new(),
            eit: Table::new(),
            sdt_seen_target: false,
            sdt_target_section: None,
            present:None, following:None, utc:None, broadcast_clock:false, dirty:false, schedule:BTreeMap::new(),
            snapshot: Snapshot {
                identity,
                station: None,
                now: None,
                next: None,
            },
        })
    }
    pub fn snapshot(&self) -> Snapshot {
        self.snapshot.clone()
    }
    pub fn reset(&mut self) {
        *self = Self::new(self.identity).expect("existing identity is valid");
    }
    /// Advance guide selection from an externally supplied trusted UTC clock.
    pub fn tick_utc(&mut self,now:i64)->Option<Snapshot> {
        let before=self.snapshot.clone();self.utc=Some(now);self.recompute();self.dirty=false;
        (before!=self.snapshot).then(||self.snapshot.clone())
    }
    pub(crate) fn fallback_utc(&mut self,now:i64)->Option<Snapshot> {
        if self.broadcast_clock {None} else {self.tick_utc(now)}
    }
    fn recompute(&mut self) {
        let Some(now)=self.utc else {self.snapshot.now=self.present.clone();self.snapshot.next=self.following.clone();return;};
        let rank=|p:&Programme| unsafe {redux_dvb_live_time_rank(now,p.start_utc,p.end_utc)};
        let mut current=self.present.as_ref().filter(|p|rank(p)==1).cloned();
        let mut next=self.following.as_ref().filter(|p|rank(p)==2).cloned();
        for segment in self.schedule.values() {
            let table=if segment.current.complete() {&segment.current} else {segment.previous.as_ref().unwrap_or(&segment.current)};
            for section in table.sections.iter().flatten() {
                let Some(events)=parse_schedule(section) else {continue;};
                for event in events {
                    match rank(&event) {
                        1 if current.as_ref().is_none_or(|old|old.start_utc<event.start_utc) && self.present.as_ref().is_none_or(|p|rank(p)!=1) => current=Some(event),
                        2 if next.as_ref().is_none_or(|old|old.start_utc>event.start_utc) && self.following.as_ref().is_none_or(|p|rank(p)!=2) => next=Some(event),
                        _=>(),
                    }
                }
            }
        }
        self.snapshot.now=current;self.snapshot.next=next;
    }
    /// Accept any fragmentation of an already-aligned 188-byte TS stream.
    /// Invalid SI is ignored; lost packet sync is reported and requires reset.
    /// At most the final changed snapshot for this input slice is returned.
    pub fn push(&mut self, mut bytes: &[u8]) -> Result<Option<Snapshot>, FeedError> {
        if self.lost {
            return Err(FeedError::SyncLost);
        }
        let before = self.snapshot.clone();
        while !bytes.is_empty() {
            let n = (188 - self.used).min(bytes.len());
            self.partial[self.used..self.used + n].copy_from_slice(&bytes[..n]);
            self.used += n;
            bytes = &bytes[n..];
            if self.used == 188 {
                let packet = self.partial;
                self.used = 0;
                if packet[0] != 0x47 {
                    self.lost = true;
                    return Err(FeedError::SyncLost);
                }
                self.packet(&packet);
            }
        }
        if self.dirty {self.recompute();self.dirty=false;}
        Ok((self.snapshot != before).then(|| self.snapshot.clone()))
    }
    fn clear_si(&mut self) {
        self.sdt_asm=Assembler::new(); self.eit_asm=Assembler::new(); self.clock_asm=Assembler::new();
        self.sdt=Table::new(); self.eit=Table::new();self.schedule.clear();self.utc=None;self.broadcast_clock=false;self.dirty=false;self.present=None;self.following=None;
        self.sdt_seen_target=false; self.sdt_target_section=None;
        self.snapshot.station=None; self.snapshot.now=None; self.snapshot.next=None;
    }
    fn packet(&mut self, packet: &[u8; 188]) {
        let pid = (u16::from(packet[1] & 31) << 8) | u16::from(packet[2]);
        if pid != 17 && pid != 18 && pid != 20 {
            return;
        }
        let assembler = match pid {17=>&self.sdt_asm,18=>&self.eit_asm,_=>&self.clock_asm};
        let prev=assembler.previous.as_ref().map_or(&[][..],|p| &p[..]);
        let duplicate=unsafe { redux_dvb_live_duplicate(packet.as_ptr(),188,prev.as_ptr(),prev.len()) };
        if duplicate==2 { return; }
        let mut continuity=[16u32,1];
        let ok=unsafe { redux_dvb_live_continuity(packet.as_ptr(),188,assembler.state[1] as u32,continuity.as_mut_ptr(),2) };
        if unsafe { redux_dvb_live_reset_epoch(duplicate,ok,continuity[1]) } != 0 {
            if pid==20 {self.clock_asm=Assembler::new();self.utc=None;self.broadcast_clock=false;self.dirty=true;} else {self.clear_si();}
        }
        if duplicate==0 || duplicate==3 || ok==0 { return; }
        let assembler=match pid {17=>&mut self.sdt_asm,18=>&mut self.eit_asm,_=>&mut self.clock_asm};
        let mut output = [0u8; 8192];
        let mut used = [0u64];
        let ok = unsafe {
            redux_dvb_packet(
                packet.as_ptr(),
                188,
                assembler.buffer.as_mut_ptr(),
                4096,
                assembler.state.as_mut_ptr(),
                2,
                output.as_mut_ptr(),
                output.len(),
                used.as_mut_ptr(),
                1,
            )
        };
        let mode = (packet[3] >> 4) & 3;
        if ok == 0 {
            if pid==20 {self.clock_asm=Assembler::new();self.utc=None;self.broadcast_clock=false;self.dirty=true;} else {self.clear_si();}
            return;
        }
        if (mode == 1 || mode == 3) && packet[1] & 0x80 == 0 && packet[3] & 0xc0 == 0 {
            assembler.previous = Some(*packet);
        }
        let mut pos = 0usize;
        let end = usize::try_from(used[0])
            .unwrap_or(output.len())
            .min(output.len());
        while pos + 2 <= end {
            let len = usize::from(u16::from_be_bytes([output[pos], output[pos + 1]]));
            pos += 2;
            let Some(next) = pos.checked_add(len).filter(|&v| v <= end) else {
                break;
            };
            self.section(pid, &output[pos..next]);
            pos = next;
        }
    }
    fn section(&mut self, pid: u16, section: &[u8]) {
        if pid==20 {
            let mut time=[0i64];
            if unsafe {redux_dvb_live_clock(section.as_ptr(),section.len(),time.as_mut_ptr(),1)}!=0 {self.utc=Some(time[0]);self.broadcast_clock=true;self.dirty=true;}
            return;
        }
        if pid==18 && section.first().is_some_and(|t|(0x50..=0x5f).contains(t)) {
            self.schedule_section(section);return;
        }
        let mut info = [0u64; 3];
        let kind = unsafe {
            redux_dvb_live_section(
                section.as_ptr(),
                section.len(),
                u32::from(pid),
                u32::from(self.identity.service_id),
                u32::from(self.identity.transport_stream_id),
                u32::from(self.identity.original_network_id),
                info.as_mut_ptr(),
                3,
            )
        };
        if kind == 0 {
            return;
        }
        let version = info[0] as u8;
        let number = info[1] as usize;
        let last = info[2] as u8;
        if kind == 1 {
            if !self.sdt.accepts(version, number, last, section) {
                return;
            }
            let Some(found) = parse_station(section, self.identity.service_id) else {
                return;
            };
            let changed=u32::from(self.sdt.version != Some(version));
            let previous=self.sdt_target_section.map_or(256,u32::from);
            if unsafe { redux_dvb_live_service_section(changed,u32::from(found.is_some()),previous,number as u32) }==0 { return; }
            self.dirty=true;
            if self.sdt.commit(version, number, last, section) {
                self.sdt_seen_target = false;
                self.sdt_target_section = None;
            }
            if let Some(station) = found {
                self.sdt_seen_target = true;
                self.sdt_target_section = Some(number as u8);
                self.snapshot.station = Some(station);
            }
            if unsafe { redux_dvb_live_service_removed(u32::from(self.sdt.complete()),u32::from(self.sdt_seen_target)) } != 0 {
                self.snapshot.station = None;
                self.snapshot.now = None;
                self.snapshot.next = None;
                self.present=None;self.following=None;self.schedule.clear();
                self.eit = Table::new();
            }
        } else {
            if unsafe { redux_dvb_live_service_removed(u32::from(self.sdt.complete()),u32::from(self.sdt_seen_target)) } != 0 { return; }
            if !self.eit.accepts(version, number, last, section) {
                return;
            }
            let Some(event) = parse_programme(section) else {
                return;
            };
            self.dirty=true;
            if self.eit.commit(version, number, last, section) {
                self.present=None;self.following=None;
            }
            if kind == 2 { self.present=event; } else { self.following=event; }
        }
    }
    fn schedule_section(&mut self,b:&[u8]) {
        if unsafe {redux_dvb_live_service_removed(u32::from(self.sdt.complete()),u32::from(self.sdt_seen_target))}!=0 {return;}
        let mut h=[0u64;5];
        if unsafe {redux_dvb_live_schedule(b.as_ptr(),b.len(),self.identity.service_id.into(),self.identity.transport_stream_id.into(),self.identity.original_network_id.into(),h.as_mut_ptr(),5)}==0 || parse_schedule(b).is_none() {return;}
        let key=(h[3] as u8,(h[4]/8) as u8);
        if !self.schedule.contains_key(&key) && self.schedule.len()>=64 {return;}
        let segment=self.schedule.entry(key).or_insert_with(ScheduleSegment::new);
        let version=h[0] as u8;let number=(h[1]-h[4]) as usize;let last=(h[2]-h[4]) as u8;
        if !segment.current.accepts(version,number,last,b) {return;}
        if segment.current.version!=Some(version) && segment.current.complete() {segment.previous=Some(segment.current.clone());}
        segment.current.commit(version,number,last,b);self.dirty=true;
        if segment.current.complete() {segment.previous=None;}
    }

}
fn slice(b: &[u8], p: u64, n: u64) -> Option<&[u8]> {
    let p = usize::try_from(p).ok()?;
    let n = usize::try_from(n).ok()?;
    b.get(p..p.checked_add(n)?)
}
fn language(b: &[u8], pos: u64) -> Option<String> {
    if pos == 0 {
        return None;
    }
    let bytes = slice(b, pos, 3)?;
    bytes
        .iter()
        .all(u8::is_ascii_alphabetic)
        .then(|| String::from_utf8_lossy(bytes).to_ascii_lowercase())
}
fn text(b: &[u8]) -> String {
    if b.is_empty() {
        return String::new();
    }
    let mut encoding = [0u64; 2];
    if unsafe { redux_dvb_text_encoding(b.as_ptr(), b.len(), encoding.as_mut_ptr(), 2) } == 0 {
        return String::new();
    }
    let Some(data) = b.get(encoding[1] as usize..) else {
        return String::new();
    };
    match encoding[0] {
        65001 => String::from_utf8_lossy(data).into_owned(),
        1200 => String::from_utf16_lossy(
            &data
                .chunks_exact(2)
                .map(|c| u16::from_be_bytes([c[0], c[1]]))
                .collect::<Vec<_>>(),
        ),
        cp => {
            if data.is_empty() {
                return String::new();
            }
            let mut wide = vec![0u16; data.len()];
            let n = unsafe {
                MultiByteToWideChar(
                    cp as u32,
                    0,
                    data.as_ptr(),
                    data.len() as i32,
                    wide.as_mut_ptr(),
                    wide.len() as i32,
                )
            };
            if n <= 0 {
                return String::new();
            }
            String::from_utf16_lossy(&wide[..n as usize])
                .replace('\u{0086}', "")
                .replace('\u{0087}', "")
                .replace('\u{008a}', "\n")
        }
    }
}
// Outer Option means valid section; inner Option means target is absent.
fn parse_station(b: &[u8], service: u16) -> Option<Option<Station>> {
    let mut p = 11u64;
    let end = b.len().checked_sub(4)? as u64;
    let mut result = None;
    while p < end {
        let mut out = [0u64; 7];
        let next = unsafe { redux_dvb_service(b.as_ptr(), b.len(), p, out.as_mut_ptr(), 7) };
        if next <= p || next > end {
            return None;
        }
        if out[0] == u64::from(service) {
            if result.is_some() {
                return None;
            }
            result = Some(Station {
                name: text(slice(b, out[5], out[6])?),
                provider: text(slice(b, out[3], out[4])?),
                service_type: out[2] as u8,
                encrypted: out[1] != 0,
            });
        }
        p = next;
    }
    (p == end).then_some(result)
}
fn parse_schedule(b:&[u8])->Option<Vec<Programme>> {
    let mut p=14u64;let end=b.len().checked_sub(4)? as u64;let mut result=Vec::new();
    while p<end {
        let mut out=[0u64;8];
        let next=unsafe {redux_dvb_event(b.as_ptr(),b.len(),p,out.as_mut_ptr(),8)};
        if next<=p || next>end || result.len()>=256 {return None;}
        let start=out[1] as i64;let finish=start.checked_add(i64::try_from(out[2]).ok()?)?;
        result.push(Programme {event_id:out[0] as u16,language:language(b,out[3]),title:text(slice(b,out[4],out[5])?),description:text(slice(b,out[6],out[7])?),start_utc:start,end_utc:finish});
        p=next;
    }
    (p==end).then_some(result)
}
fn parse_programme(b:&[u8])->Option<Option<Programme>> {
    let mut items=parse_schedule(b)?;
    if items.len()>1 {return None;}
    Some(items.pop())
}

#[cfg(test)]
mod tests {
    use super::*;
    const ID: Identity = Identity {
        service_id: 1,
        transport_stream_id: 1,
        original_network_id: 2,
    };
    fn section(mut b: Vec<u8>) -> Vec<u8> {
        let len = b.len() + 1;
        b[1] = 0xb0 | ((len >> 8) as u8 & 15);
        b[2] = len as u8;
        let mut crc = 0xffff_ffffu32;
        for &v in &b {
            crc ^= (v as u32) << 24;
            for _ in 0..8 {
                crc = if crc & 0x8000_0000 != 0 {
                    (crc << 1) ^ 0x04c11db7
                } else {
                    crc << 1
                };
            }
        }
        b.extend_from_slice(&crc.to_be_bytes());
        b
    }
    fn sdt(version: u8, number: u8, last: u8, sid: u8, name: &str) -> Vec<u8> {
        let mut b = vec![
            0x42,
            0,
            0,
            0,
            1,
            0xc1 | (version << 1),
            number,
            last,
            0,
            2,
            0xff,
            0,
            sid,
            3,
            0xf0,
            0,
        ];
        let n = name.len();
        b[15] = (n + 7) as u8;
        b.extend_from_slice(&[72, (n + 5) as u8, 1, 2, b'T', b'V', n as u8]);
        b.extend_from_slice(name.as_bytes());
        section(b)
    }
    fn eit(
        version: u8,
        number: u8,
        last: u8,
        network: u8,
        title: &str,
        description: &str,
    ) -> Vec<u8> {
        let mut b = vec![
            0x4e,
            0,
            0,
            0,
            1,
            0xc1 | (version << 1),
            number,
            last,
            0,
            1,
            0,
            network,
            0,
            0x4e,
            0,
            42,
            0x9e,
            0x8b,
            0x12,
            0x34,
            0x56,
            0x01,
            0x35,
            0x00,
            0xf0,
            0,
        ];
        let n = 5 + title.len() + description.len();
        let d = n + 2;
        b[24] = 0xf0 | ((d >> 8) as u8);
        b[25] = d as u8;
        b.extend_from_slice(&[77, n as u8, b'e', b'n', b'g', title.len() as u8]);
        b.extend_from_slice(title.as_bytes());
        b.push(description.len() as u8);
        b.extend_from_slice(description.as_bytes());
        section(b)
    }
    fn packets(pid: u16, section: &[u8], cc: &mut u8) -> Vec<u8> {
        let mut all = Vec::new();
        let mut pos = 0;
        while pos < section.len() {
            let first = pos == 0;
            let at = if first { 5 } else { 4 };
            let len = (188 - at).min(section.len() - pos);
            let mut packet = [0xff; 188];
            packet[0] = 0x47;
            packet[1] = ((pid >> 8) as u8 & 31) | if first { 0x40 } else { 0 };
            packet[2] = pid as u8;
            packet[3] = 0x10 | *cc;
            if first {
                packet[4] = 0;
            }
            packet[at..at + len].copy_from_slice(&section[pos..pos + len]);
            all.extend_from_slice(&packet);
            pos += len;
            *cc = (*cc + 1) & 15;
        }
        all
    }
    #[test]
    fn reordered_service_and_programme_replacements_keep_exact_identity() {
        let mut parser=LiveParser::new(ID).unwrap();
        let mut scc=0; let mut ecc=0;
        parser.push(&packets(17,&sdt(0,1,1,1,"Alpha"),&mut scc)).unwrap();
        parser.push(&packets(17,&sdt(0,0,1,2,"Other"),&mut scc)).unwrap();
        parser.push(&packets(18,&eit(0,1,1,2,"Following","Later"),&mut ecc)).unwrap();
        parser.push(&packets(18,&eit(0,0,1,2,"Present","Earlier"),&mut ecc)).unwrap();
        let snapshot=parser.snapshot();
        assert_eq!(snapshot.station.unwrap().name,"Alpha");
        assert_eq!(snapshot.now.unwrap().title,"Present");
        assert_eq!(snapshot.next.unwrap().title,"Following");
        parser.push(&packets(17,&sdt(1,0,1,1,"Beta"),&mut scc)).unwrap();
        parser.push(&packets(17,&sdt(1,1,1,2,"Other"),&mut scc)).unwrap();
        let mut corrupted=eit(1,1,1,2,"Bad","Broken"); corrupted[20]^=1;
        parser.push(&packets(18,&corrupted,&mut ecc)).unwrap();
        parser.push(&packets(18,&eit(1,1,1,2,"New following","Tomorrow"),&mut ecc)).unwrap();
        let snapshot=parser.snapshot();
        assert_eq!(snapshot.identity,ID);
        assert_eq!(snapshot.station.unwrap().name,"Beta");
        assert!(snapshot.now.is_none());
        assert_eq!(snapshot.next.unwrap().title,"New following");
        parser.push(&packets(18,&eit(1,0,1,2,"New present","Today"),&mut ecc)).unwrap();
        assert_eq!(parser.snapshot().now.unwrap().title,"New present");
    }
    #[test]
    fn continuity_gap_clears_stale_station_and_language_before_recovery() {
        let mut p=LiveParser::new(ID).unwrap(); let mut sc=0; let mut ec=0;
        p.push(&packets(17,&sdt(0,0,0,1,"Old"),&mut sc)).unwrap();
        p.push(&packets(18,&eit(0,0,1,2,"Old title","Old detail"),&mut ec)).unwrap();
        assert_eq!(p.snapshot().now.unwrap().language.as_deref(),Some("eng"));
        ec=5;
        let empty=section(vec![0x4e,0,0,0,1,0xc3,0,1,0,1,0,2,0,0x4e]);
        assert!(p.push(&packets(18,&empty,&mut ec)).unwrap().is_some());
        let cleared=p.snapshot();
        assert!(cleared.station.is_none() && cleared.now.is_none() && cleared.next.is_none());
        p.push(&packets(18,&eit(2,0,1,2,"New title","New detail"),&mut ec)).unwrap();
        assert_eq!(p.snapshot().now.unwrap().title,"New title");
    }
    #[test]
    fn schedule_versions_and_station_utc_cross_midnight_without_losing_valid_data() {
        fn schedule(version:u8,number:u8,last:u8,title:&str,mjd:u16,hour:u8,minute:u8,second:u8)->Vec<u8> {
            let raw=eit(version,number,last,2,title,"Schedule");
            let mut b=raw[..raw.len()-4].to_vec();b[0]=0x50;b[12]=last;b[13]=0x50;
            b[16]=(mjd>>8) as u8;b[17]=mjd as u8;b[18]=hour;b[19]=minute;b[20]=second;
            b[21]=0;b[22]=1;b[23]=0;
            section(b)
        }
        fn tdt(day:u16,h:u8,m:u8,s:u8)->Vec<u8> {vec![0x70,0x70,5,(day>>8) as u8,day as u8,h,m,s]}
        let mut p=LiveParser::new(ID).unwrap();let(mut ec,mut tc)=(0,0);
        p.push(&packets(18,&schedule(31,0,1,"Before",40587,0x23,0x59,0x30),&mut ec)).unwrap();
        p.push(&packets(18,&schedule(31,1,1,"After",40588,0,0,0x30),&mut ec)).unwrap();
        assert!(p.snapshot().now.is_none());
        p.push(&packets(20,&tdt(40587,0x23,0x59,0x45),&mut tc)).unwrap();
        assert_eq!(p.snapshot().now.unwrap().title,"Before");assert_eq!(p.snapshot().next.unwrap().title,"After");
        p.push(&packets(18,&schedule(0,0,1,"Updated",40587,0x23,0x59,0x30),&mut ec)).unwrap();
        assert_eq!(p.snapshot().now.unwrap().title,"Before");
        let mut bad=schedule(0,1,1,"Bad",40588,0,0,0x30);bad[20]^=1;
        p.push(&packets(18,&bad,&mut ec)).unwrap();assert_eq!(p.snapshot().next.unwrap().title,"After");
        p.push(&packets(18,&schedule(0,1,1,"Tomorrow",40588,0,0,0x30),&mut ec)).unwrap();
        assert_eq!(p.snapshot().now.unwrap().title,"Updated");assert_eq!(p.snapshot().next.unwrap().title,"Tomorrow");
        p.push(&packets(20,&tdt(40588,0,0,0x30),&mut tc)).unwrap();
        assert_eq!(p.snapshot().now.unwrap().title,"Tomorrow");assert!(p.snapshot().next.is_none());
        let wrong=schedule(1,0,0,"Wrong",40588,0,0,0x30);
        let mut wrong=wrong[..wrong.len()-4].to_vec();wrong[4]=2;
        p.push(&packets(18,&section(wrong),&mut ec)).unwrap();assert_eq!(p.snapshot().now.unwrap().title,"Tomorrow");
        assert!(p.tick_utc(86490).unwrap().now.is_none());
    }
    #[test]
    fn valid_present_event_wins_over_schedule_until_its_utc_end() {
        let mut p=LiveParser::new(ID).unwrap();let mut cc=0;
        let raw=eit(0,0,0,2,"Scheduled","schedule");
        let mut schedule=raw[..raw.len()-4].to_vec();schedule[0]=0x50;schedule[12]=0;schedule[13]=0x50;
        p.push(&packets(18,&section(schedule),&mut cc)).unwrap();
        p.tick_utc(45296);
        assert_eq!(p.snapshot().now.unwrap().title,"Scheduled");
        p.push(&packets(18,&eit(0,0,1,2,"Present","live"),&mut cc)).unwrap();
        assert_eq!(p.snapshot().now.unwrap().title,"Present");
        p.tick_utc(50996);
        assert!(p.snapshot().now.is_none());
    }
    #[test]
    fn lost_clock_packet_keeps_valid_present_information() {
        let mut p=LiveParser::new(ID).unwrap();let mut ec=0;let mut tc=0;
        p.push(&packets(18,&eit(0,0,1,2,"Present","live"),&mut ec)).unwrap();
        let clock=|second:u8|vec![0x70,0x70,5,0x9e,0x8b,0x12,0x34,second];
        p.push(&packets(20,&clock(0x56),&mut tc)).unwrap();
        assert_eq!(p.snapshot().now.unwrap().title,"Present");
        tc=3;p.push(&packets(20,&clock(0x57),&mut tc)).unwrap();
        assert_eq!(p.snapshot().now.unwrap().title,"Present");
    }
    #[test]
    fn broadcast_tot_clock_requires_valid_crc_and_keeps_last_good_time() {
        fn tot(h:u8,m:u8,s:u8)->Vec<u8> {
            let mut b=vec![0x73,0x70,11,0x9e,0x8b,h,m,s,0xf0,0];
            let mut crc=0xffff_ffffu32;
            for &v in &b {crc^=u32::from(v)<<24;for _ in 0..8 {crc=if crc&0x8000_0000!=0 {(crc<<1)^0x04c11db7} else {crc<<1};}}
            b.extend_from_slice(&crc.to_be_bytes());b
        }
        let mut p=LiveParser::new(ID).unwrap();let mut cc=0;
        p.push(&packets(20,&tot(0x23,0x59,0x59),&mut cc)).unwrap();assert_eq!(p.utc,Some(86399));
        let mut invalid=tot(0,0,0);invalid[5]=0x24;
        p.push(&packets(20,&invalid,&mut cc)).unwrap();assert_eq!(p.utc,Some(86399));
    }
    #[test]
    fn fragmented_packets_emit_station_and_now_next() {
        let mut cc_s = 0;
        let mut cc_e = 0;
        let mut stream = packets(17, &sdt(0, 0, 0, 1, "News"), &mut cc_s);
        stream.extend(packets(18, &eit(0, 0, 1, 2, "Today", "Report"), &mut cc_e));
        stream.extend(packets(18, &eit(0, 1, 1, 2, "Later", "Weather"), &mut cc_e));
        for size in [1, 2, 17, 187, 188, 189, 511] {
            let mut parser = LiveParser::new(ID).unwrap();
            let mut emitted = 0;
            for chunk in stream.chunks(size) {
                if parser.push(chunk).unwrap().is_some() {
                    emitted += 1;
                }
            }
            let state = parser.snapshot();
            assert_eq!(state.station.unwrap().name, "News");
            let now = state.now.unwrap();
            assert_eq!(
                (
                    now.title.as_str(),
                    now.description.as_str(),
                    now.language.as_deref()
                ),
                ("Today", "Report", Some("eng"))
            );
            assert_eq!((now.start_utc, now.end_utc), (45296, 50996));
            assert_eq!(state.next.unwrap().title, "Later");
            assert!(emitted > 0);
        }
    }
    #[test]
    fn bad_crc_wrong_identity_same_version_conflict_and_stale_are_ignored() {
        let mut p = LiveParser::new(ID).unwrap();
        let mut cc = 0;
        assert!(
            p.push(&packets(18, &eit(0, 0, 1, 2, "Original", "ok"), &mut cc))
                .unwrap()
                .is_some()
        );
        let mut bad = eit(1, 0, 1, 2, "Corrupt", "x");
        bad[20] ^= 1;
        assert!(p.push(&packets(18, &bad, &mut cc)).unwrap().is_none());
        assert!(
            p.push(&packets(18, &eit(1, 0, 1, 3, "Wrong", "x"), &mut cc))
                .unwrap()
                .is_none()
        );
        assert!(
            p.push(&packets(18, &eit(0, 0, 1, 2, "Conflict", "x"), &mut cc))
                .unwrap()
                .is_none()
        );
        assert!(
            p.push(&packets(18, &eit(1, 0, 1, 2, "New", "ok"), &mut cc))
                .unwrap()
                .is_some()
        );
        assert!(
            p.push(&packets(18, &eit(0, 0, 1, 2, "Stale", "x"), &mut cc))
                .unwrap()
                .is_none()
        );
        assert_eq!(p.snapshot().now.unwrap().title, "New");
    }
    #[test]
    fn sdt_removal_waits_for_complete_new_version() {
        let mut p = LiveParser::new(ID).unwrap();
        let mut cc = 0;
        p.push(&packets(17, &sdt(0, 0, 0, 1, "News"), &mut cc))
            .unwrap();
        p.push(&packets(17, &sdt(1, 0, 1, 2, "Other"), &mut cc))
            .unwrap();
        assert_eq!(p.snapshot().station.unwrap().name, "News");
        p.push(&packets(17, &sdt(1, 1, 1, 3, "Other2"), &mut cc))
            .unwrap();
        assert!(p.snapshot().station.is_none());
    }
    #[test]
    fn continuity_loss_discards_partial_section_and_resynchronizes_on_next_start() {
        let mut p = LiveParser::new(ID).unwrap();
        let mut cc = 0;
        let long = eit(0, 0, 1, 2, "Long", &"x".repeat(190));
        let mut fragmented = packets(18, &long, &mut cc);
        assert_eq!(fragmented.len(), 376);
        fragmented[188 + 3] = (fragmented[188 + 3] & 0xf0) | 5;
        p.push(&fragmented).unwrap();
        assert!(p.snapshot().now.is_none());
        cc = 6;
        p.push(&packets(18, &eit(0, 0, 1, 2, "Recovered", "ok"), &mut cc))
            .unwrap();
        assert_eq!(p.snapshot().now.unwrap().title, "Recovered");
    }
    #[test]
    fn sync_loss_requires_reset_and_fragmentation_is_bounded() {
        assert!(matches!(
            LiveParser::new(Identity {
                service_id: 0,
                ..ID
            }),
            Err(FeedError::InvalidIdentity)
        ));
        let mut p = LiveParser::new(ID).unwrap();
        assert_eq!(p.push(&[0; 188]), Err(FeedError::SyncLost));
        assert_eq!(p.push(&[]), Err(FeedError::SyncLost));
        p.reset();
        assert!(p.push(&[0x47]).unwrap().is_none());
        assert_eq!(p.used, 1);
    }
    #[test]
    fn exact_duplicate_continuation_is_safe_but_conflicting_duplicate_is_dropped() {
        let long = eit(0, 0, 1, 2, "Long", &"x".repeat(190));
        let mut cc = 0;
        let data = packets(18, &long, &mut cc);
        let first = &data[..188];
        let rest = &data[188..];
        let mut exact = LiveParser::new(ID).unwrap();
        exact.push(first).unwrap();
        exact.push(first).unwrap();
        exact.push(rest).unwrap();
        assert_eq!(exact.snapshot().now.unwrap().title, "Long");
        let mut conflict = LiveParser::new(ID).unwrap();
        conflict.push(first).unwrap();
        let mut altered = first.to_vec();
        altered[30] ^= 1;
        conflict.push(&altered).unwrap();
        conflict.push(rest).unwrap();
        assert!(conflict.snapshot().now.is_none());
    }
    #[test]
    fn malformed_new_version_cannot_poison_a_later_valid_version() {
        let mut p = LiveParser::new(ID).unwrap();
        let mut cc = 0;
        p.push(&packets(18, &eit(0, 0, 1, 2, "Old", "ok"), &mut cc))
            .unwrap();
        let source = eit(1, 0, 1, 2, "Broken", "bad");
        let mut malformed = source[..source.len() - 4].to_vec();
        malformed[18] = 0xfa;
        assert!(
            p.push(&packets(18, &section(malformed), &mut cc))
                .unwrap()
                .is_none()
        );
        assert!(
            p.push(&packets(18, &eit(1, 0, 1, 2, "Valid", "ok"), &mut cc))
                .unwrap()
                .is_some()
        );
        assert_eq!(p.snapshot().now.unwrap().title, "Valid");
    }
    #[test]
    fn new_version_clears_old_following_and_empty_present_is_reported() {
        let mut p = LiveParser::new(ID).unwrap();
        let mut cc = 0;
        p.push(&packets(18, &eit(0, 0, 1, 2, "Now", "ok"), &mut cc))
            .unwrap();
        p.push(&packets(18, &eit(0, 1, 1, 2, "Next", "ok"), &mut cc))
            .unwrap();
        p.push(&packets(18, &eit(1, 0, 1, 2, "New", "ok"), &mut cc))
            .unwrap();
        assert!(p.snapshot().next.is_none());
        let empty = section(vec![0x4e, 0, 0, 0, 1, 0xc5, 0, 1, 0, 1, 0, 2, 0, 0x4e]);
        assert!(p.push(&packets(18, &empty, &mut cc)).unwrap().is_some());
        assert!(p.snapshot().now.is_none());
    }

    #[test]
    fn version_wrap_is_accepted_and_stale_pre_wrap_rejected() {
        let mut p = LiveParser::new(ID).unwrap();
        let mut cc = 0;
        p.push(&packets(18, &eit(31, 0, 1, 2, "Before", "ok"), &mut cc))
            .unwrap();
        p.push(&packets(18, &eit(0, 0, 1, 2, "After", "ok"), &mut cc))
            .unwrap();
        p.push(&packets(18, &eit(31, 0, 1, 2, "Stale", "ok"), &mut cc))
            .unwrap();
        assert_eq!(p.snapshot().now.unwrap().title, "After");
    }
    #[test]
    fn invalid_pointer_does_not_poison_the_next_valid_same_counter_packet() {
        let mut p = LiveParser::new(ID).unwrap();
        let mut cc = 0;
        let mut invalid = packets(18, &eit(0, 0, 1, 2, "Bad", "ok"), &mut cc);
        invalid[4] = 184;
        p.push(&invalid).unwrap();
        assert!(p.snapshot().now.is_none());
        cc = 0;
        p.push(&packets(18, &eit(0, 0, 1, 2, "Good", "ok"), &mut cc))
            .unwrap();
        assert_eq!(p.snapshot().now.unwrap().title, "Good");
    }
}
