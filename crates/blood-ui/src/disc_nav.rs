//! Bounded DVD menu playback orchestration for unencrypted directory sources.
//! DVD VM decoding and NAV-sector framing are implemented in Blood.
use std::{cell::RefCell,fs::{self,File},io::{Read,Seek,SeekFrom},path::{Path,PathBuf}};
use super::{menu,Segment};
use crate::engine::Player;

unsafe extern "C" {
    fn redux_disc_menu_program_cell(p:*const u8,n:usize,domain:u32,lang:u32,pgc:u32,program:u32)->u32;
    fn redux_disc_menu_sequence(p:*const u32,n:usize,phase:u32)->u64;
    fn redux_disc_menu_ifo_clut(p:*const u8,n:usize,domain:u32,lang:u32,pgc:u32,index:u32)->u64;
    fn redux_disc_menu_ifo_languages(p:*const u8,n:usize,domain:u32)->u32;
    fn redux_disc_menu_ifo_count(p:*const u8,n:usize,domain:u32,lang:u32)->u32;
    fn redux_disc_menu_ifo_field(p:*const u8,n:usize,domain:u32,lang:u32,pgc:u32,cell:u32,field:u32)->u64;
    fn redux_disc_menu_vm_count(p:*const u8,n:usize,domain:u32,lang:u32,pgc:u32,class:u32)->u32;
    fn redux_disc_menu_vm_byte(p:*const u8,n:usize,domain:u32,lang:u32,pgc:u32,class:u32,index:u32,byte:u32)->u32;
    fn redux_disc_menu_vm(p:*const u8,n:usize)->u32;
    fn redux_disc_menu_register_sequence(p:*const u8,n:usize,regs:*const u32,rn:usize,phase:u32,out:*mut u32,on:usize)->u32;
    fn redux_disc_menu_nav_offset(p:*const u8,n:usize)->u32;
    fn redux_disc_menu_nav_kind(p:*const u8,n:usize)->i32;
    fn redux_disc_menu_nav_start(p:*const u8,n:usize)->u64;
    fn redux_disc_menu_nav_index(p:*const u64,n:usize,elapsed:u64)->u64;
    fn redux_disc_menu_hli_transition(a:*const u8,an:usize,b:*const u8,bn:usize,distance:u64,cross_cell:u32)->u32;
    fn redux_disc_menu_hli_adjacent(a:*const u8,an:usize,b:*const u8,bn:usize,distance:u64,cross_cell:u32)->u32;
    fn redux_disc_hli_previous_cell(cells:*const u64,n:usize,index:u64,used:u64)->i64;
    fn redux_disc_menu_spu_chain_step(a:*const u8,an:usize,b:*const u8,bn:usize,distance:u64,cross_cell:u32,normalized:*mut u8,nn:usize)->u32;
    fn redux_disc_menu_pci_active(p:*const u8,n:usize,pts:u32)->u32;
    fn redux_disc_dvd_time_ms(time:u64)->u64;
}
#[derive(Clone,Debug)]
struct CellSpec {first:u64,last:u64,duration:i64,still:u8}
#[derive(Clone,Debug)]
struct Pgc {domain:u32,set:u32,lang:u32,number:u32,category:u8,path:String,cells:Vec<CellSpec>,programs:Vec<usize>,initial_button:u32,pre:Vec<u8>,post:Vec<u8>,clut:Option<[u32;16]>}
#[derive(Clone,Default)]
pub(super) struct Library {programs:Vec<Pgc>}
#[derive(Clone)]
struct Resume {title:usize,position:i64,paused:bool,rate:i64}
#[derive(Clone)]
struct NavPacket {elapsed:u64,pts:u32,pci:Vec<u8>,sector:Vec<u8>,lba:u64,cell:usize}
#[derive(Clone)]
struct Playing {pgc:Pgc,cell:usize,packets:Vec<NavPacket>,prefix:Vec<NavPacket>,base:u32,initial_button:u32,last_ms:i64,last_packet:Option<usize>,spu:Option<menu::spu::Frame>}
struct Pending {playing:Playing,resume:Option<Resume>,regs:[u32;16],session:Option<(usize,usize,usize)>,clear_resume:bool}
#[derive(Default)]
struct State {lib:Library,playing:Option<Playing>,resume:Option<Resume>,regs:[u32;16],pending:Option<Pending>}
thread_local! {static STATE:RefCell<State> = RefCell::new(State::default());}
fn vm(cmd:&[u8])->u32 {unsafe{redux_disc_menu_vm(cmd.as_ptr(),cmd.len())}}
fn execute(rows:&[u8],regs:[u32;16],phase:u32)->Option<([u32;16],u32)> {
    let mut out=[0u32;18];
    if unsafe{redux_disc_menu_register_sequence(rows.as_ptr(),rows.len(),regs.as_ptr(),regs.len(),phase,out.as_mut_ptr(),out.len())}!=1{return None}
    let mut next=[0;16];next.copy_from_slice(&out[..16]);
    Some((next,out[16]*65536+out[17]))
}
fn vm_raw(data:&[u8],domain:u32,lang:u32,pgc:u32,class:u32)->Option<Vec<u8>> {
    let n=unsafe{redux_disc_menu_vm_count(data.as_ptr(),data.len(),domain,lang,pgc,class)}.checked_sub(1)?;
    if n>128{return None}
    let mut rows=Vec::with_capacity(n as usize*8);
    for index in 0..n {for byte in 0..8 {rows.push(u8::try_from(unsafe{redux_disc_menu_vm_byte(data.as_ptr(),data.len(),domain,lang,pgc,class,index,byte)}).ok()?);}}
    Some(rows)
}
fn vm_rows(data:&[u8],domain:u32,lang:u32,pgc:u32,class:u32)->Option<Vec<u32>> {
    let n=unsafe{redux_disc_menu_vm_count(data.as_ptr(),data.len(),domain,lang,pgc,class)}.checked_sub(1)?;
    if n>128{return None}
    let mut rows=Vec::new();
    for index in 0..n {let mut bytes=[0u8;8];for byte in 0..8 {bytes[byte as usize]=u8::try_from(unsafe{redux_disc_menu_vm_byte(data.as_ptr(),data.len(),domain,lang,pgc,class,index,byte)}).ok()?;}
        let op=vm(&bytes);if op==0{return None}rows.push(op);
    }
    Some(rows)
}
fn chain(ops:&[u32],phase:u32)->Option<(u32,u32)> {
    let n=unsafe{redux_disc_menu_sequence(ops.as_ptr(),ops.len(),phase)}.checked_sub(1)?;
    Some(((n/65536) as u32,(n%65536) as u32))
}
fn programs(dir:&Path,domain:u32,set:u32)->Vec<Pgc> {
    let ifo=if domain==0 {"VIDEO_TS.IFO".to_owned()}else{format!("VTS_{set:02}_0.IFO")};
    let vob=if domain==0 {"VIDEO_TS.VOB".to_owned()}else{format!("VTS_{set:02}_0.VOB")};
    let Some(ifo)=super::child(dir,&ifo) else{return vec![]};
    let Some(vob)=super::child(dir,&vob) else{return vec![]};
    let Ok(meta)=fs::metadata(&ifo) else{return vec![]};if meta.len()>16*1024*1024{return vec![]}
    let Ok(bytes)=fs::read(ifo) else{return vec![]};let Ok(vmeta)=fs::metadata(&vob) else{return vec![]};
    let Some(path)=vob.to_str().map(str::to_owned) else{return vec![]};
    if !vmeta.is_file() || vmeta.len()==0 || vmeta.len()%2048!=0{return vec![]}
    let langs=unsafe{redux_disc_menu_ifo_languages(bytes.as_ptr(),bytes.len(),domain)};
    if langs==0 || langs>99{return vec![]}
    let mut out=Vec::new();
    for lang in 0..langs {
        let n=unsafe{redux_disc_menu_ifo_count(bytes.as_ptr(),bytes.len(),domain,lang)};
        if n==0 || n>999{continue}
        for pgc in 0..n {
            let get=|cell,field|unsafe{redux_disc_menu_ifo_field(bytes.as_ptr(),bytes.len(),domain,lang,pgc,cell,field)};
            let Ok(category)=u8::try_from(get(0,0)) else{continue};
            let Ok(ncells)=u32::try_from(get(0,2)) else{continue};if ncells==0 || ncells>255{continue}
            let Some(pre)=vm_raw(&bytes,domain,lang,pgc,0) else{continue};
            if execute(&pre,[0;16],0).is_none(){continue}
            let Some(post)=vm_raw(&bytes,domain,lang,pgc,1) else{continue};
            if execute(&post,[0;16],1).is_none(){continue}
            if vm_raw(&bytes,domain,lang,pgc,2).is_none_or(|v|!v.is_empty()){continue}
            let Ok(nprograms)=u32::try_from(get(0,8)) else{continue};
            if nprograms==0 || nprograms>ncells {continue}
            let mut programs=Vec::new();
            for n in 1..=nprograms {
                let cell=unsafe{redux_disc_menu_program_cell(bytes.as_ptr(),bytes.len(),domain,lang,pgc,n)};
                if cell==0 || cell>ncells {programs.clear();break}
                programs.push((cell-1) as usize);
            }
            if programs.len()!=nprograms as usize {continue}
            let mut cells=Vec::new();
            for i in 1..=ncells {
                let first=get(i,3);let last=get(i,4);let flags=get(i,5);let raw=get(i,7);
                let duration=unsafe{redux_disc_dvd_time_ms(raw)};
                let still=((flags>>8)&255) as u8;
                let valid=first!=u64::MAX && last>=first && flags!=u64::MAX && (flags>>24)&0xf0==0 && flags&255==0
                    && (still==0 || still==255) && duration>0 && duration!=u64::MAX && i64::try_from(duration).is_ok()
                    && last.checked_add(1).and_then(|x|x.checked_mul(2048)).is_some_and(|end|end<=vmeta.len());
                if !valid {cells.clear();break}
                cells.push(CellSpec{first,last,duration:duration as i64,still});
            }
            let mut clut=[0u32;16];
            let valid_clut=(0..16).all(|i|match u32::try_from(unsafe{redux_disc_menu_ifo_clut(bytes.as_ptr(),bytes.len(),domain,lang,pgc,i as u32)}) {Ok(c)=>{clut[i]=c;true},Err(_)=>false});
            if !cells.is_empty(){out.push(Pgc{domain,set,lang,number:pgc+1,category,path:path.clone(),cells,programs,initial_button:0,pre,post,clut:valid_clut.then_some(clut)});}
        }
    }
    out
}
pub(super) fn discover(root:&Path)->Library {
    let dir=if super::child(root,"VIDEO_TS.IFO").is_some(){root.to_owned()} else if let Some(dir)=super::child(root,"VIDEO_TS"){dir}else{return Library::default()};
    let mut all=programs(&dir,0,0);
    for set in 1..=99 {if super::child(&dir,&format!("VTS_{set:02}_0.IFO")).is_some(){all.extend(programs(&dir,1,set));}}
    Library{programs:all}
}
pub(super) fn set_library(lib:Library) {STATE.with_borrow_mut(|s|*s=State{lib,..Default::default()});}
pub(super) fn clear() {STATE.with_borrow_mut(|s|*s=State::default());}
pub fn is_active()->bool {STATE.with_borrow(|s|s.playing.is_some())}
/// Leave the menu before an explicit title transition; retain its library.
pub(super) fn leave() {STATE.with_borrow_mut(|s|s.playing=None);menu::clear_highlight();}
pub(super) fn active_source(path:&str)->bool {STATE.with_borrow(|s|s.playing.as_ref().is_some_and(|m|m.pgc.path==path))}
pub(super) fn segment(path:&str)->Option<Segment> {STATE.with_borrow(|s| {
    let m=s.playing.as_ref()?;if m.pgc.path!=path{return None}let c=m.pgc.cells.get(m.cell)?;
    Some(Segment{ranges:vec![(m.pgc.path.clone(),c.first.checked_mul(2048)?,c.last.checked_sub(c.first)?.checked_add(1)?.checked_mul(2048)?)],start_ms:0,end_ms:-1,duration_ms:c.duration})
})}
fn index_cell(pgc:&Pgc,index:usize)->Option<Playing> {
    let cell=pgc.cells.get(index)?;let sectors=cell.last.checked_sub(cell.first)?.checked_add(1)?;
    if sectors>8192{return None} // 16 MiB and bounded synchronous work
    let mut f=File::open(&pgc.path).ok()?;f.seek(SeekFrom::Start(cell.first.checked_mul(2048)?)).ok()?;
    let mut bytes=Vec::with_capacity(usize::try_from(sectors.checked_mul(2048)?).ok()?);
    let mut sector=[0u8;2048];let mut packets=Vec::new();let mut base=None;let mut last=None;
    for ordinal in 0..sectors {
        f.read_exact(&mut sector).ok()?;bytes.extend_from_slice(&sector);
        let kind=unsafe{redux_disc_menu_nav_kind(sector.as_ptr(),sector.len())};if kind<0{return None}if kind==0{continue}
        let encoded=unsafe{redux_disc_menu_nav_offset(sector.as_ptr(),sector.len())};
        let offset=usize::try_from(encoded-1).ok()?;let pci=sector.get(offset..offset+979)?;
        let pts=u32::try_from(unsafe{redux_disc_menu_nav_start(pci.as_ptr(),pci.len())}).ok()?;
        let initial=*base.get_or_insert(pts);let elapsed=u64::from(pts.wrapping_sub(initial));
        if elapsed>24*60*60*90_000 || last.is_some_and(|old|elapsed<=old) || packets.len()>=4096 {return None}
        last=Some(elapsed);packets.push(NavPacket{elapsed,pts,pci:pci.to_vec(),sector:sector.to_vec(),lba:cell.first+ordinal,cell:index});
    }
    if packets.is_empty(){return None}
    let base=base?;
    // Load only physically contiguous predecessors in this exact PGC. Blood
    // plans each bounded read; each cross-cell NAV edge must also be proven.
    let rows:Vec<u64>=pgc.cells.iter().flat_map(|c|[c.first,c.last]).collect();
    let mut groups:Vec<Vec<NavPacket>>=Vec::new();let mut used=sectors;let mut cursor=index;let mut prefix_count=0usize;
    let mut head=packets.first()?.clone();let mut hli=menu::valid_pci(&head.pci);
    let status=menu::spu::status(&bytes);
    let mut parts=vec![(index,bytes)];
    let mut candidate=if status==1 {Some(index)} else {None};
    let mut find_spu=status==0;
    while cursor>0 && (!hli || (find_spu && candidate.is_none())) {
        let prior=unsafe{redux_disc_hli_previous_cell(rows.as_ptr(),rows.len(),cursor as u64,used)};
        if prior<0 {break}
        let prior=usize::try_from(prior).ok()?;let spec=pgc.cells.get(prior)?;
        let count=spec.last.checked_sub(spec.first)?.checked_add(1)?;
        let mut part=vec![0u8;usize::try_from(count.checked_mul(2048)?).ok()?];
        f.seek(SeekFrom::Start(spec.first.checked_mul(2048)?)).ok()?;f.read_exact(&mut part).ok()?;
        let mut nav=Vec::new();let mut malformed=false;
        for (ordinal,sector) in part.chunks_exact(2048).enumerate() {
            let kind=unsafe{redux_disc_menu_nav_kind(sector.as_ptr(),sector.len())};
            if kind<0 {malformed=true;break}if kind==0 {continue}
            let encoded=unsafe{redux_disc_menu_nav_offset(sector.as_ptr(),sector.len())};
            let offset=usize::try_from(encoded-1).ok()?;let pci=sector.get(offset..offset+979)?;
            let pts=u32::try_from(unsafe{redux_disc_menu_nav_start(pci.as_ptr(),pci.len())}).ok()?;
            if nav.len()+packets.len()+prefix_count>=4096 {return None}
            nav.push(NavPacket{elapsed:0,pts,pci:pci.to_vec(),sector:sector.to_vec(),lba:spec.first+ordinal as u64,cell:prior});
        }
        if malformed {break}
        let Some(tail)=nav.last() else{break};
        let valid=head.lba.checked_sub(tail.lba).is_some_and(|distance|unsafe{
            redux_disc_menu_hli_adjacent(tail.sector.as_ptr(),tail.sector.len(),head.sector.as_ptr(),head.sector.len(),distance,1)==1
        });
        // Retain the immediate NAV evidence so a broken continuation can
        // still open its video. Presentation will clear HLI at this edge;
        // the SPU candidate is never taken from the unproven cell.
        if !valid {groups.push(nav);break}
        if find_spu && candidate.is_none() {
            match menu::spu::status(&part) {1=>candidate=Some(prior),0=>{},_=>find_spu=false}
        }
        parts.push((prior,part));
        hli|=nav.iter().any(|p|menu::valid_pci(&p.pci));
        head=nav.first()?.clone();used+=count;cursor=prior;prefix_count+=nav.len();groups.push(nav);
    }
    let prefix:Vec<NavPacket>=groups.into_iter().rev().flatten().collect();
    if !packets.iter().chain(prefix.iter()).any(|x|menu::valid_pci(&x.pci)){return None}
    let spu=candidate.and_then(|source| {
        let source_data=&parts.iter().find(|(cell,_)|*cell==source)?.1;
        let local=menu::spu::decode(source_data,base);
        let mut joined=Vec::new();
        let mut end_lba=packets.first()?.lba;
        if local.is_none() && source<index {
            let mut selected=parts.into_iter().rev().filter(|(cell,_)|*cell>=source);
            joined=selected.next()?.1;
            for (_,part) in selected {joined.extend_from_slice(&part)}
            let end=menu::spu::fragment_end(&joined)?;
            end_lba=end_lba.max(pgc.cells.get(source)?.first.checked_add((end as u64-1)/2048)?);
        }
        if source==index {return local}
        let chain:Vec<&NavPacket>=prefix.iter().chain(packets.iter().take_while(|p|p.lba<=end_lba)).collect();
        let anchor=chain.iter().rposition(|p|p.cell<=source && menu::valid_pci(&p.pci))?;
        let mut normalized=chain[anchor].pci.clone();
        for pair in chain[anchor..].windows(2) {
            let distance=pair[1].lba.checked_sub(pair[0].lba)?;
            let cross=if pair[0].cell==pair[1].cell {0} else if pair[0].cell.checked_add(1)==Some(pair[1].cell) {1} else {return None};
            if unsafe{redux_disc_menu_spu_chain_step(pair[0].sector.as_ptr(),pair[0].sector.len(),pair[1].sector.as_ptr(),pair[1].sector.len(),distance,cross,normalized.as_mut_ptr(),normalized.len())}!=1 {return None}
            if pair[1].cell==index && unsafe{redux_disc_menu_pci_active(normalized.as_ptr(),normalized.len(),pair[1].pts)}==0 {return None}
        }
        local.or_else(||menu::spu::decode(&joined,base))
    });
    Some(Playing{pgc:pgc.clone(),cell:index,packets,prefix,base,initial_button:pgc.initial_button,last_ms:-1,last_packet:None,spu})
}
pub(super) fn with_spu<R>(f:impl FnOnce(&menu::spu::Frame,&[u32;16])->R)->Option<R> {
    STATE.with_borrow(|s|{let m=s.playing.as_ref()?;Some(f(m.spu.as_ref()?,m.pgc.clut.as_ref()?))})
}
fn current_vts()->Option<u32> {super::SESSION.with_borrow(|s|{let s=s.as_ref()?;let super::DiscTitle::Dvd(t)=s.titles.get(s.selected)? else{return None};Some(t.set)})}
fn entry(lib:&Library,id:u32,set:u32)->Option<Pgc> {
    let (domain,category)=match id {923=>(0,2),924=>(1,3),_=>return None};
    let matched=|p:&&Pgc|p.domain==domain && (domain==0 || p.set==set) && p.category&0x80!=0 && u32::from(p.category&15)==category;
    let first=lib.programs.iter().filter(matched).next()?;
    if lib.programs.iter().filter(matched).filter(|p|p.lang==first.lang).count()!=1{return None}
    Some(first.clone())
}
fn menu_target(lib:&Library, action:super::dvd_vm::Action, id:u32, set:u32)->Option<Pgc> {
    use super::dvd_vm::Action;
    let number = match action {
        Action::JumpVmgmPgc(n) | Action::CallVmgmPgc { pgc:n, .. } => u32::from(n),
        _ => return entry(lib,id,set),
    };
    // Use the current VMGM language unit. A missing PGC in that
    // language must not silently jump into a different language unit.
    let lang = lib.programs.iter().find(|p| p.domain == 0)?.lang;
    let mut candidates = lib.programs.iter().filter(|p| {
        p.domain == 0 && p.lang == lang && p.number == number
    });
    let target = candidates.next()?;
    candidates.next().is_none().then(|| target.clone())
}
// Pre-command links execute before loading any PGC cell. A visited-set and
// transition budget reject loops or invalid targets without changing playback.
fn resolve_pre(lib:&Library,mut pgc:Pgc,mut cell:usize,mut selected:u32,mut regs:[u32;16])->Option<(Pgc,usize,u32,[u32;16],bool)> {
    let mut visited=Vec::new();
    let mut register_command=false;
    for _ in 0..64 {
        let key=(pgc.domain,pgc.set,pgc.lang,pgc.number);
        if visited.contains(&key){return None}visited.push(key);
        register_command|=pgc.pre.chunks_exact(8).any(|cmd|vm(cmd)==0);
        let (next,raw)=execute(&pgc.pre,regs,0)?;regs=next;
        let button=raw/65536;let op=raw%65536;if button!=0 {selected=button}
        match op/256 {
            0=>{if cell>=pgc.cells.len(){return None}return Some((pgc,cell,selected,regs,register_command))},
            4=>{
                let target=op%256;
                pgc=lib.programs.iter().find(|next|next.domain==pgc.domain && next.set==pgc.set && next.lang==pgc.lang && next.number==target)?.clone();
                cell=0;
            },
            7=>{cell=usize::try_from((op%256).checked_sub(1)?).ok()?;if cell>=pgc.cells.len(){return None}return Some((pgc,cell,selected,regs,register_command))},
            10=>{cell=*pgc.programs.get(usize::try_from((op%256).checked_sub(1)?).ok()?)?;return Some((pgc,cell,selected,regs,register_command))},
            _=>return None,
        }
    }
    None
}
fn start_cell(p:&mut Player,mut pgc:Pgc,cell:usize,resume:Option<Resume>,selected:u32)->bool {
    pgc.initial_button=selected;
    let Some(playing)=index_cell(&pgc,cell) else{return false};
    if selected!=0 && playing.packets.iter().chain(playing.prefix.iter()).find(|packet|menu::valid_pci(&packet.pci)).is_none_or(|packet|!menu::pci_has_button(&packet.pci,selected)){return false}
    let paths=vec![pgc.path.clone();pgc.cells.len()];
    if !p.playlist.open(&paths){return false}
    let Some(id)=p.playlist.entries().get(cell).map(|e|e.id) else{return false};
    if !p.playlist.play(id){return false}
    menu::clear_highlight();
    STATE.with_borrow_mut(|s|{s.playing=Some(playing);if resume.is_some(){s.resume=resume;}});
    if p.load_current(0){true}else{STATE.with_borrow_mut(|s|s.playing=None);false}
}
fn start_program_selected(p:&mut Player,pgc:Pgc,cell:usize,resume:Option<Resume>,selected:u32)->bool {
    let regs=STATE.with_borrow(|s|s.regs);
    start_program_with_regs(p,pgc,cell,resume,selected,regs,false)
}
fn start_program_with_regs(p:&mut Player,pgc:Pgc,cell:usize,resume:Option<Resume>,selected:u32,regs:[u32;16],staged:bool)->bool {
    let Some((pgc,cell,selected,regs,has_regs))=STATE.with_borrow(|s|resolve_pre(&s.lib,pgc,cell,selected,regs)) else{return false};
    if staged || has_regs {return prepare_cell(p,pgc,cell,resume,selected,regs)}
    if !start_cell(p,pgc,cell,resume,selected){return false}
    STATE.with_borrow_mut(|s|s.regs=regs);true
}
fn prepare_cell(p:&mut Player,mut pgc:Pgc,cell:usize,resume:Option<Resume>,selected:u32,regs:[u32;16])->bool {
    pgc.initial_button=selected;
    let Some(playing)=index_cell(&pgc,cell) else{return false};
    if selected!=0 && playing.packets.iter().chain(playing.prefix.iter()).find(|packet|menu::valid_pci(&packet.pci)).is_none_or(|packet|!menu::pci_has_button(&packet.pci,selected)){return false}
    let paths=vec![pgc.path.clone();pgc.cells.len()];
    let mut trial=crate::playlist::Playlist::default();
    if !trial.open(&paths) || trial.entries().get(cell).is_none(){return false}
    let spec=&pgc.cells[cell];
    let Some(start)=spec.first.checked_mul(2048) else{return false};
    let Some(length)=spec.last.checked_sub(spec.first).and_then(|n|n.checked_add(1)).and_then(|n|n.checked_mul(2048)) else{return false};
    let segment=Segment{ranges:vec![(pgc.path.clone(),start,length)],start_ms:0,end_ms:-1,duration_ms:spec.duration};
    if !p.prepare_menu(pgc.path.clone(),segment){return false}
    STATE.with_borrow_mut(|s|s.pending=Some(Pending{playing,resume,regs,session:None,clear_resume:false}));true
}
pub(crate) fn cancel_preparation() {STATE.with_borrow_mut(|s|s.pending=None);}
pub(crate) fn commit_preparation(p:&mut Player,pipe:crate::pipeline::Pipeline,serial:i64) {
    let Some(pending)=STATE.with_borrow_mut(|s|s.pending.take()) else{pipe.cancel_preparation();return};
    if !p.matches_menu_serial(serial){pipe.cancel_preparation();return}
    let pgc=&pending.playing.pgc;let cell=pending.playing.cell;
    let paths=vec![pgc.path.clone();pgc.cells.len()];
    if !p.playlist.open(&paths){pipe.cancel_preparation();return}
    let Some(id)=p.playlist.entries().get(cell).map(|e|e.id) else{pipe.cancel_preparation();return};
    if !p.playlist.play(id){pipe.cancel_preparation();return}
    if let Some((selected,index,angle))=pending.session {
        super::SESSION.with_borrow_mut(|slot|if let Some(s)=slot{s.selected=selected;s.index=index;s.angle=angle});
    }
    STATE.with_borrow_mut(|s|{s.playing=Some(pending.playing);if pending.clear_resume{s.resume=None}else if pending.resume.is_some(){s.resume=pending.resume;}s.regs=pending.regs;});
    let _=p.load_prepared_menu(pipe,serial);
}
fn start_program(p:&mut Player,pgc:Pgc,cell:usize,resume:Option<Resume>)->bool {
    start_program_selected(p,pgc,cell,resume,0)
}
pub fn open(p:&mut Player,id:u32)->bool {
    let Some(set)=current_vts() else{return false};
    let pgc=STATE.with_borrow(|s|entry(&s.lib,id,set));let Some(pgc)=pgc else{return false};
    let resume=if is_active(){None}else{super::current_title().and_then(|title|{
        let offset=i64::try_from(super::timeline_offset_ms()?).ok()?;
        let state = p.transport.state();
        Some(Resume { title, position: offset.checked_add(state.position.max(0))?,
            paused: state.play == 1, rate: state.rate })
    })};
    start_program(p,pgc,0,resume)
}
/// Apply a supported title pre/post command. Resolve its target and resume
/// position before changing the session; never substitute a different cell.
pub(super) fn title_action(p:&mut Player,index:usize,action:super::dvd_vm::Action)->bool {
    use super::dvd_vm::Action;
    if matches!(action,Action::LinkCell(_)|Action::LinkProgram(_)) {
        let location=super::SESSION.with_borrow(|slot|{
            let s=slot.as_ref()?;let super::DiscTitle::Dvd(t)=s.titles.get(index)? else{return None};
            let ifo=t.files.first()?.parent()?.join(format!("VTS_{:02}_0.IFO",t.set));
            if fs::metadata(&ifo).ok()?.len()>16*1024*1024{return None}
            let bytes=fs::read(ifo).ok()?;
            let cell=super::dvd_vm::branch_cell(&bytes,t.pgc,action)?;
            let meta=super::dvd_vm::cell_metadata(&bytes,t.pgc,cell)?;
            let cached=t.cells.get(usize::try_from(cell.checked_sub(1)?).ok()?)?;
            let duration=unsafe{redux_disc_dvd_time_ms(u64::from(meta.raw_time))};
            if usize::try_from(meta.cells).ok()?!=t.cells.len() || usize::try_from(meta.programs).ok()?!=t.chapters.len()
                || (meta.flags>>24)&0xf0!=0 || meta.flags&0xffff!=0 || duration!=cached.duration_ms
                || cached.first_sector!=u64::from(meta.first_sector) || cached.last_sector!=u64::from(meta.last_sector) {return None}
            if meta.program_first_cell==cell && t.chapters.get(usize::try_from(meta.program.checked_sub(1)?).ok()?)!=Some(&cached.start_ms) {return None}
            i64::try_from(cached.start_ms).ok()
        });
        return location.is_some_and(|time|super::select_title_time(p,index,time))
    }
    if action==Action::Exit {
        let now=p.now();let ok=p.transport.stop(now);if ok{p.sync_transport();}return ok
    }
    let Some((set,current,resume_position))=super::SESSION.with_borrow(|slot|{
        let s=slot.as_ref()?;let super::DiscTitle::Dvd(t)=s.titles.get(index)? else{return None};
        let cell=match action {
            Action::CallVmgmTitleMenu{resume_cell}|Action::CallVmgmPgc{resume_cell,..}|Action::CallVtsRootMenu{resume_cell}=>{
                if resume_cell==0 {if s.selected==index {s.index}else{0}} else {usize::from(resume_cell)-1}
            },
            _=>0,
        };
        Some((t.set,cell,i64::try_from(t.cells.get(cell)?.start_ms).ok()?))
    }) else{return false};
    let (menu_id,set_target,is_call)=match action {
        Action::JumpVmgmTitleMenu | Action::JumpVmgmPgc(_)=>(923,set,false),
        Action::JumpVtsRootMenu{set:target}=>(924,u32::from(target),false),
        Action::CallVmgmTitleMenu{..} | Action::CallVmgmPgc{..}=>(923,set,true),
        Action::CallVtsRootMenu{..}=>(924,set,true),
        _=>return false,
    };
    let Some(pgc)=STATE.with_borrow(|s|menu_target(&s.lib,action,menu_id,set_target)) else{return false};
    // Current VTS cannot be switched by a title-domain JumpSS.
    if menu_id==924 && set_target!=set{return false}
    let state=p.transport.state();
    let saved=is_call.then_some(Resume{title:index,position:resume_position,paused:state.play==1,rate:state.rate});
    let ok=start_program(p,pgc,0,saved);
    if ok {
        let pending=STATE.with_borrow_mut(|s|if let Some(p)=s.pending.as_mut(){p.session=Some((index,current,0));p.clear_resume=!is_call;true}else{false});
        if !pending {
            super::SESSION.with_borrow_mut(|slot|if let Some(s)=slot{s.selected=index;s.index=current;s.angle=0});
            if !is_call {STATE.with_borrow_mut(|s|s.resume=None)}
        }
    }
    ok
}
/// First-play may select an authored VMGM/VTS entry or a global title.
/// None means no identifiable usable entry, so normal title startup remains.
pub(super) fn first_play(p:&mut Player,action:super::dvd_vm::Action)->Option<bool> {
    use super::dvd_vm::Action;
    if let Action::JumpTitle(n)=action {
        let index=super::dvd_title_catalog().into_iter().find(|x|x.number==u32::from(n))?.session_index?;
        return Some(super::select_title(p,index))
    }
    let (id,set)=match action {
        Action::JumpVmgmTitleMenu | Action::JumpVmgmPgc(_)=>(923,current_vts()?),
        Action::JumpVtsRootMenu{set}=>(924,u32::from(set)),
        _=>return None,
    };
    let pgc=STATE.with_borrow(|s|menu_target(&s.lib,action,id,set))?;
    let index=super::SESSION.with_borrow(|slot|{
        let s=slot.as_ref()?;
        if id==923 {return Some(s.selected)}
        s.titles.iter().position(|t|matches!(t,super::DiscTitle::Dvd(d) if d.set==set))
    })?;
    let ok=start_program(p,pgc,0,None);
    if ok {
        let pending=STATE.with_borrow_mut(|s|if let Some(p)=s.pending.as_mut(){p.session=Some((index,0,0));true}else{false});
        if !pending {super::SESSION.with_borrow_mut(|slot|if let Some(s)=slot{s.selected=index;s.index=0;s.angle=0});}
    }
    Some(ok)
}
/// Present the current menu cell's NAV record at a segment-relative media time.
pub fn present_menu(p:&mut Player,timestamp_ms:i64)->bool {
    if timestamp_ms<0{return false}
    let hli_active=menu::in_menu();
    let selected=STATE.with_borrow_mut(|s| {
        let m=s.playing.as_mut()?;if m.pgc.path!=p.source{return None}
        if m.last_ms>=0 && timestamp_ms<m.last_ms {menu::clear_highlight();m.initial_button=m.pgc.initial_button;m.last_packet=None;}
        if !hli_active {m.last_packet=None}
        m.last_ms=timestamp_ms;
        let cell=m.pgc.cells.get(m.cell)?;
        if timestamp_ms>=cell.duration && cell.still!=255 {return None}
        let elapsed=u64::try_from(timestamp_ms).ok()?.checked_mul(90)?;
        let times:Vec<u64>=m.packets.iter().map(|p|p.elapsed).collect();
        let ix=usize::try_from(unsafe{redux_disc_menu_nav_index(times.as_ptr(),times.len(),elapsed)}.checked_sub(1)?).ok()?;
        let first=match m.last_packet {Some(last) if last<ix=>last+1,Some(last) if last==ix=>ix,_=>0};
        let prior=m.last_packet.filter(|&last|last<ix).and_then(|last|m.packets.get(last)).cloned();
        let mut packets=if m.last_packet.is_none() {m.prefix.clone()} else {Vec::new()};
        packets.extend_from_slice(m.packets.get(first..=ix)?);m.last_packet=Some(ix);
        let pts=m.base.wrapping_add(u32::try_from(elapsed).ok()?);
        Some((packets,prior,pts,m.initial_button))
    });
    let Some((packets,prior,pts,initial))=selected else{menu::clear_highlight();return false};
    let mut presented=false;let last=packets.len().saturating_sub(1);
    for (index,packet) in packets.iter().enumerate(){
        if let Some(prev)=if index>0 {packets.get(index-1)} else {prior.as_ref()} {
            let adjacent=packet.lba.checked_sub(prev.lba).is_some_and(|distance| unsafe {
                redux_disc_menu_hli_transition(prev.sector.as_ptr(),prev.sector.len(),packet.sector.as_ptr(),packet.sector.len(),distance,(packet.cell!=prev.cell) as u32)!=0
            });
            if !adjacent {menu::clear_highlight();}
        }
        let time=if index==last {pts} else {packet.pts};
        presented=menu::present_pci(&packet.pci,time);
    }
    if !presented{return false}
    if initial!=0 {
        if !menu::select_button(initial) {menu::clear_highlight();return false}
        STATE.with_borrow_mut(|s|if let Some(m)=s.playing.as_mut(){m.initial_button=0;});
    }
    true
}
fn action()->Option<(u32,[u32;16],bool)> {
    let bytes=menu::selected_vm()?;let regs=STATE.with_borrow(|s|s.regs);
    let (next,raw)=execute(&bytes,regs,2)?;
    if raw==0 && bytes[0]!=113 {return None}
    Some((raw,next,vm(&bytes)==0))
}
fn can_apply(raw:u32)->bool {
    let op=raw%65536;let selected=raw/65536;
    if selected>36{return false}
    let code=op/256;let n=op%256;
    STATE.with_borrow(|s| {
        let Some(m)=s.playing.as_ref() else{return false};
        match code {
            0=>selected==0 || menu::button_available(selected),
            2=>m.pgc.domain==0 && super::dvd_title_catalog().iter().any(|x|x.number==n && x.session_index.is_some()),
            3=>m.pgc.domain==1 && super::dvd_title_catalog().iter().any(|x|x.set==m.pgc.set && x.set_title==n && x.session_index.is_some()),
            4=>s.lib.programs.iter().any(|p|p.domain==m.pgc.domain && p.set==m.pgc.set && p.lang==m.pgc.lang && p.number==n),
            6=>selected==0 && menu::button_available(n),
            7=>usize::try_from(n).ok().is_some_and(|i|i>0 && i<=m.pgc.cells.len()),
            10=>usize::try_from(n).ok().is_some_and(|i|i>0 && i<=m.pgc.programs.len()),
            5=>s.resume.is_some(),
            9=>m.pgc.domain==0 && entry(&s.lib,924,n).is_some(),
            _=>false,
        }
    })
}
fn can_apply_staged(raw:u32,staged:bool)->bool {
    !(staged && matches!((raw%65536)/256,2|3|5)) && can_apply(raw)
}
pub fn activate(p:&mut Player)->bool {
    p.cancel_menu_preparation();
    let Some((op,regs,staged))=action().filter(|(op,_,staged)|can_apply_staged(*op,*staged)) else{return false};
    apply(p,op,regs,staged)
}
fn apply(p:&mut Player,raw:u32,regs:[u32;16],staged:bool)->bool {
    let op=raw%65536;let code=op/256;let n=op%256;
    if staged && matches!(code,2|3|5) {return false}
    let button=if raw/65536!=0 {raw/65536} else {menu::highlight().map_or(0,|h|h.button)};
    let ok=match code {
        0=>{if raw/65536==0 {true}else{let ok=menu::select_button(raw/65536);if ok{p.refresh_video()}ok}},
        2|3=>{
            let target=STATE.with_borrow(|s| {let m=s.playing.as_ref()?;super::dvd_title_catalog().into_iter().find(|x|if code==2{x.number==n}else{x.set==m.pgc.set && x.set_title==n})?.session_index});
            let Some(target)=target else{return false};STATE.with_borrow_mut(|s|s.playing=None);menu::clear_highlight();super::select_title(p,target)
        },
        4=>{
            let pgc=STATE.with_borrow(|s| {let m=s.playing.as_ref()?;s.lib.programs.iter().find(|x|x.domain==m.pgc.domain && x.set==m.pgc.set && x.lang==m.pgc.lang && x.number==n).cloned()});
            return pgc.is_some_and(|pgc|start_program_with_regs(p,pgc,0,None,button,regs,staged))
        },
        6=>{let ok=menu::select_button(n);if ok{p.refresh_video()}ok},
        7|10=>{
            let target=STATE.with_borrow(|s| {let m=s.playing.as_ref()?;
                let index=usize::try_from(n.checked_sub(1)?).ok()?;
                let cell=if code==10 {*m.pgc.programs.get(index)?}else{index};
                (cell<m.pgc.cells.len()).then(||(m.pgc.clone(),cell))
            });
            if staged {return target.is_some_and(|(pgc,cell)|prepare_cell(p,pgc,cell,None,button,regs))}
            target.is_some_and(|(pgc,cell)|start_cell(p,pgc,cell,None,button))
        },
        5=>resume(p),
        9=>{let pgc=STATE.with_borrow(|s|entry(&s.lib,924,n));return pgc.is_some_and(|pgc|start_program_with_regs(p,pgc,0,None,button,regs,staged))},
        _=>false,
    };
    if ok {STATE.with_borrow_mut(|s|s.regs=regs)}ok
}
pub fn resume(p:&mut Player)->bool {
    let saved=STATE.with_borrow(|s|s.resume.clone());let Some(saved)=saved else{return false};
    STATE.with_borrow_mut(|s|s.playing=None);menu::clear_highlight();
    if !super::select_title_time(p,saved.title,saved.position) { return false; }
    p.restore_title_mode(saved.paused, saved.rate);
    true
}
/// UI mask; only actions valid in the currently parsed menu are advertised.
pub fn commands()->u32 {
    let mut mask=menu::commands();
    if let Some(set)=current_vts(){STATE.with_borrow(|s|{for id in [923,924] {if entry(&s.lib,id,set).is_some(){mask|=1<<(id-923);}}});}
    if action().is_some_and(|(raw,_,staged)|can_apply_staged(raw,staged)){mask|=1<<(933-923)}
    if is_active() && STATE.with_borrow(|s|s.resume.is_some()){mask|=1<<(935-923)}
    mask
}
/// Parent calls on actual menu-cell EOF before generic playlist handling.
/// Infinite still pauses and retains the last displayed frame/PCI.
pub fn on_end(p:&mut Player)->bool {
    if STATE.with_borrow(|s|s.pending.is_some()){return true}
    let state=STATE.with_borrow(|s|s.playing.as_ref().map(|m|(m.pgc.clone(),m.cell)));
    let Some((pgc,index))=state else{return false};
    if pgc.cells[index].still==255 {let now=p.now();let ok=p.transport.pause(now);if ok {p.sync_transport();}return ok}
    if index+1<pgc.cells.len(){let button=menu::highlight().map_or(0,|h|h.button);return start_cell(p,pgc,index+1,None,button)}
    let regs=STATE.with_borrow(|s|s.regs);
    let Some((next,raw))=execute(&pgc.post,regs,1) else{return false};
    let op=raw%65536;
    if op==1792 {let now=p.now();let ok=p.transport.stop(now);if ok {p.sync_transport();STATE.with_borrow_mut(|s|{s.playing=None;s.regs=next});menu::clear_highlight();}return ok}
    if op==0{return false}
    let staged=pgc.post.chunks_exact(8).any(|cmd|vm(cmd)==0);
    if !can_apply(raw){return false}apply(p,raw,next,staged)
}

/// Advance the internal menu-cell index after the playlist advances.
pub(super) fn advance(path:&str)->bool {
    let next=STATE.with_borrow(|s|{let m=s.playing.as_ref()?;if m.pgc.path!=path{return None}Some((m.pgc.clone(),m.cell+1))});
    let Some((pgc,index))=next else{return false};let Some(playing)=index_cell(&pgc,index) else{return false};
    menu::clear_highlight();STATE.with_borrow_mut(|s|s.playing=Some(playing));true
}


#[cfg(test)]
mod tests {
    use super::*;
    fn three_cell_fixture(name:&str)->(Pgc,Vec<u8>) {
        let assets=miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(include_bytes!("../tests/fixtures/dvd-links.zlib"),1<<20).unwrap();
        let dir=std::env::temp_dir().join("blood-dvb-subtitle-pes").join(format!("{}-{name}",std::process::id()));
        fs::create_dir_all(&dir).unwrap();let mut input=assets.as_slice();
        let mut parts=Vec::new();
        for _ in 0..2 {let n=u32::from_le_bytes(input[..4].try_into().unwrap()) as usize;parts.push(input[4..4+n].to_vec());input=&input[4+n..];}
        let mut vob=parts.pop().unwrap();
        for (lba,cell,status) in [(73usize,2u8,2u16),(80,3,2),(87,3,3),(94,3,2)] {
            let at=lba*2048;assert_eq!(&vob[at+1024..at+1031],&[0,0,1,191,3,250,1]);
            vob[at+1031+27]=cell;vob[at+45+96..at+45+98].copy_from_slice(&status.to_be_bytes());
        }
        let delta=87*2048+45;
        let command:Vec<u8>=vob[delta+152..delta+160].to_vec();
        vob[delta+170..delta+178].copy_from_slice(&command);
        fs::write(dir.join("VIDEO_TS.IFO"),parts.pop().unwrap()).unwrap();
        fs::write(dir.join("VIDEO_TS.VOB"),&vob).unwrap();
        let mut pgc=programs(&dir,0,0).into_iter().find(|p|p.cells.iter().any(|c|c.first==66)).expect("authored menu PGC");
        pgc.cells=vec![CellSpec{first:66,last:72,duration:400,still:0},CellSpec{first:73,last:79,duration:480,still:0},CellSpec{first:80,last:98,duration:1120,still:0}];
        (pgc,vob)
    }
    fn await_menu(label:&str) {
        let end=std::time::Instant::now()+std::time::Duration::from_secs(15);
        loop {
            crate::host::service();
            if crate::with_player(|p|p.presented.is_some()) && menu::highlight().is_some() {return}
            assert!(std::time::Instant::now()<end,"{label}: menu did not appear");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    fn split_menu_spu(vob:&mut [u8]) {
        let at=72*2048;let pes=at+14;
        assert_eq!(&vob[pes..pes+4],&[0,0,1,189]);
        let sub=pes+9+vob[pes+8] as usize;
        assert_eq!(vob[sub],32);
        let size=u16::from_be_bytes(vob[sub+1..sub+3].try_into().unwrap()) as usize;
        let payload=vob[sub+1..sub+1+size].to_vec();
        let header=vob[pes+6..sub+1].to_vec();
        let pack0=vob[at..at+14].to_vec();let pack1=vob[79*2048..79*2048+14].to_vec();
        let sector=|pack:&[u8],header:&[u8],fragment:&[u8]| {
            let mut out=pack.to_vec();out.extend_from_slice(&[0,0,1,189]);
            out.extend_from_slice(&u16::try_from(header.len()+fragment.len()).unwrap().to_be_bytes());
            out.extend_from_slice(header);out.extend_from_slice(fragment);
            let padding=2048-out.len();assert!(padding>=6);
            out.extend_from_slice(&[0,0,1,190]);out.extend_from_slice(&u16::try_from(padding-6).unwrap().to_be_bytes());out.resize(2048,255);out
        };
        let split=size/2;
        let first=sector(&pack0,&header,&payload[..split]);
        let second=sector(&pack1,&[128,0,0,32],&payload[split..]);
        vob[at..at+2048].copy_from_slice(&first);
        vob[79*2048..80*2048].copy_from_slice(&second);
    }
    #[test]
    fn fragmented_spu_reconstructs_through_real_player_and_seek() {
        crate::initialize().unwrap();let (pgc,mut vob)=three_cell_fixture("fragmented");
        let reference=index_cell(&pgc,2).unwrap().spu.unwrap();
        split_menu_spu(&mut vob);fs::write(&pgc.path,&vob).unwrap();
        let indexed=index_cell(&pgc,2).expect("fragmented menu");
        assert!(indexed.spu.as_ref()==Some(&reference),"SPU pixels, palette indices and timing must match the original");
        assert!(menu::set_geometry(menu::Geometry{hwnd:42,left:0,top:0,width:720,height:576,source_width:720,source_height:576,..Default::default()}));
        assert!(crate::with_player(|p|start_cell(p,pgc,2,None,2)));
        await_menu("fragmented menu");
        let render=||crate::with_player(|p|{
            let f=p.presented.as_ref().unwrap();let mut pixels=f.bgra.clone();
            assert!(menu::overlay(f.timestamp,f.width,f.height,&mut pixels));
            let i=(190*f.width as usize+100)*4;
            assert!(pixels[i]<50 && pixels[i+1]>200 && pixels[i+2]>200);
            pixels
        });
        let initial=render();let command=menu::selected_vm().unwrap();
        crate::with_player(|p|assert!(present_menu(p,960)));
        assert_ne!(menu::selected_vm().unwrap(),command);
        crate::with_player(|p|assert!(present_menu(p,0)));
        assert_eq!(menu::selected_vm().unwrap(),command);assert_eq!(render(),initial);
        crate::shutdown();clear();menu::clear();
    }
    #[test]
    fn fragmented_spu_rejects_broken_segments_and_cell_edges() {
        let _blood=crate::BloodThread::enter().unwrap();let (mut pgc,mut valid)=three_cell_fixture("fragmented-invalid");
        let reference=index_cell(&pgc,2).unwrap().spu.unwrap();let original=valid.clone();
        split_menu_spu(&mut valid);
        let mut later=valid.clone();let continuation=later[79*2048..80*2048].to_vec();
        later[79*2048..80*2048].copy_from_slice(&original[79*2048..80*2048]);
        later[93*2048..94*2048].copy_from_slice(&continuation);
        fs::write(&pgc.path,&later).unwrap();
        assert!(index_cell(&pgc,2).and_then(|p|p.spu).as_ref()==Some(&reference),"fragment after another NAV packet");
        later[87*2048+45+105]^=1;fs::write(&pgc.path,&later).unwrap();
        assert!(index_cell(&pgc,2).is_none_or(|p|p.spu.is_none()),"invalid intermediate HLI");
        for (name,offset,value) in [("stream",79*2048+23,33u8),("truncated",79*2048+19,3),("scrambled",79*2048+20,144),("missing PTS",72*2048+21,0),("invalid PTS",72*2048+23,0),("cell identity",73*2048+1031+25,0)] {
            let mut bad=valid.clone();bad[offset]=value;fs::write(&pgc.path,&bad).unwrap();
            assert!(index_cell(&pgc,2).is_none_or(|playing|playing.spu.is_none()),"{name}");
        }
        let mut duplicate=valid.clone();let first=72*2048+23;let second=79*2048;
        let pts=duplicate[first..first+5].to_vec();duplicate[second+21]=128;duplicate[second+22]=5;
        duplicate[second+23..second+28].copy_from_slice(&pts);duplicate[second+28]=32;
        fs::write(&pgc.path,&duplicate).unwrap();
        assert!(index_cell(&pgc,2).is_none_or(|playing|playing.spu.is_none()),"duplicate timestamp");
        fs::write(&pgc.path,&valid).unwrap();pgc.cells[1].first+=1;
        assert!(index_cell(&pgc,2).is_none_or(|playing|playing.spu.is_none()));
        clear();menu::clear();
    }
    #[test]
    fn multi_cell_hli_and_spu_replay_index_and_player_render() {
        crate::initialize().unwrap();let (pgc,_)=three_cell_fixture("valid");
        let indexed=index_cell(&pgc,2).expect("three-cell continuation");
        assert_eq!(indexed.prefix.iter().map(|p|p.cell).collect::<Vec<_>>(),vec![0,1]);
        assert!(indexed.spu.is_some(),"SPU must come from the first cell");
        assert!(menu::set_geometry(menu::Geometry{hwnd:42,left:0,top:0,width:720,height:576,source_width:720,source_height:576,..Default::default()}));
        assert!(crate::with_player(|p|start_cell(p,pgc.clone(),2,None,2)));
        await_menu("three-cell menu");
        let render=||crate::with_player(|p|{
            assert_eq!(menu::highlight().unwrap().button,2);
            let f=p.presented.as_ref().unwrap();let mut pixels=f.bgra.clone();
            assert!(menu::overlay(f.timestamp,f.width,f.height,&mut pixels));
            let i=(190*f.width as usize+100)*4;assert!(pixels[i]<50 && pixels[i+1]>200 && pixels[i+2]>200,"selected pixel {:?}",&pixels[i..i+4]);
            pixels
        });
        let initial=render();
        let initial_command=menu::selected_vm().unwrap();
        assert!(menu::set_geometry(menu::Geometry{hwnd:43,left:0,top:0,width:720,height:576,source_width:720,source_height:576,..Default::default()}));
        crate::with_player(|p|assert!(present_menu(p,960)));
        let changed_command=menu::selected_vm().unwrap();assert_ne!(changed_command,initial_command);
        crate::with_player(|p|assert!(present_menu(p,0)));
        assert_eq!(menu::selected_vm().unwrap(),initial_command);
        assert_eq!(render(),initial);
        crate::shutdown();clear();menu::clear();
    }
    #[test]
    fn multi_cell_hli_rejects_malformed_discontinuous_and_cross_branch_chains() {
        let _blood=crate::BloodThread::enter().unwrap();let (mut pgc,original)=three_cell_fixture("invalid");
        for (name,offset) in [("lbn",73*2048+1031+4),("vob",73*2048+1031+25),("clock",73*2048+45+12),("hli",73*2048+45+105),("pci framing",73*2048+38),("dsi framing",73*2048+1029)] {
            let mut bad=original.clone();bad[offset]^=1;fs::write(&pgc.path,&bad).unwrap();
            let found=index_cell(&pgc,2);
            if let Some(playing)=found {
                assert!(playing.spu.is_none(),"{name}: reused bitmap");
                menu::clear_highlight();
                assert!(menu::set_geometry(menu::Geometry{hwnd:42,left:0,top:0,width:720,height:576,source_width:720,source_height:576,..Default::default()}));
                STATE.with_borrow_mut(|s|s.playing=Some(playing));
                assert!(!crate::with_player(|p|{p.source=pgc.path.clone();present_menu(p,0)}),"{name}: reused highlight");
            }
        }
        let mut bad=original.clone();let pes=72*2048+14;
        assert_eq!(&bad[pes..pes+4],&[0,0,1,189]);bad[pes+4]=255;bad[pes+5]=255;
        fs::write(&pgc.path,&bad).unwrap();
        assert!(index_cell(&pgc,2).is_some_and(|playing|playing.spu.is_none()),"malformed source SPU must not be reused");
        fs::write(&pgc.path,&original).unwrap();pgc.cells[1].first+=1;
        assert!(index_cell(&pgc,2).is_none(),"physical cell gap must not reuse a predecessor");
        clear();menu::clear();
    }
    #[test]
    fn authored_hli_transition_requires_physical_identity_and_clocks() {
        let assets=miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(include_bytes!("../tests/fixtures/dvd-links.zlib"),1<<20).unwrap();
        let ifo=u32::from_le_bytes(assets[..4].try_into().unwrap()) as usize;
        let vob=&assets[ifo+8..];
        let nav:Vec<(usize,&[u8])>=vob.chunks_exact(2048).enumerate().filter(|(_,s)|s[1024..1031]==[0,0,1,191,3,250,1]).collect();
        let index=nav.iter().position(|(_,s)|s[1058]==2).unwrap();
        let (a,previous)=nav[index-1];let (b,current)=nav[index];
        let mut current=current.to_vec();current[45+96..45+98].copy_from_slice(&2u16.to_be_bytes());
        let check=|prev:&[u8],next:&[u8],distance:u64,cross:u32|unsafe{redux_disc_menu_hli_transition(prev.as_ptr(),prev.len(),next.as_ptr(),next.len(),distance,cross)};
        assert_eq!(check(previous,&current,(b-a) as u64,1),1);
        assert_eq!(check(previous,&current,(b-a) as u64,0),0);
        assert_eq!(check(previous,&current,(b-a+1) as u64,1),0);
        for offset in [45,45+12,1024+5,1031+4,1031+25,1031+27] {
            let mut bad=current.clone();bad[offset]^=1;
            assert_eq!(check(previous,&bad,(b-a) as u64,1),0,"field {offset}");
        }
        let mut bad=previous.to_vec();bad[1031+8]^=1;
        assert_eq!(check(&bad,&current,(b-a) as u64,1),0);
    }
    #[test]
    fn menu_link_chains_validate_selection_and_terminal_order() {
        assert_eq!(vm(&[0x56,4,0,0,8,0,0,3]),2*65536+4*256+3);
        assert_eq!(vm(&[0x20,6,0,0,0,0,8,2]),2*65536+10*256+2);
        assert_eq!(vm(&[0x20,7,0,0,0,0,4,1]),65536+7*256+1);
        assert_eq!(vm(&[0x20,7,0,0,0,0,5,1]),0);
        assert_eq!(chain(&[1537,2*65536+1027],0),Some((2,1027)));
        assert_eq!(chain(&[1026,1027],0),None);
        assert_eq!(chain(&[1026,1537],0),None);
        assert_eq!(chain(&[1792],0),None);
        assert_eq!(chain(&[1792],1),Some((0,1792)));
    }
    #[test]
    fn authored_gprm_commands_stage_condition_and_reject_invalid_state() {
        let set=[0x71,0,0,0,0,2,0,0];let equal=[0x20,0xa4,0,0,0,2,0,2];
        let alternate=[0x20,4,0,0,0,0,0,3];
        let rows=[set,equal,alternate].concat();
        let (regs,raw)=execute(&rows,[0;16],0).unwrap();assert_eq!(regs[0],2);assert_eq!(raw,1026);
        let mut rows=rows;rows[13]=3;
        let (_,raw)=execute(&rows,[0;16],0).unwrap();assert_eq!(raw,1027);
        rows[9]=0xb4;let (_,raw)=execute(&rows,[0;16],0).unwrap();assert_eq!(raw,1026);
        let combined=[0x71,4,0,0,0,6,8,3];
        let (regs,raw)=execute(&combined,regs,2).unwrap();assert_eq!(regs[0],6);assert_eq!(raw,2*65536+1027);
        let mut bad=combined;bad[2]=1;assert!(execute(&bad,regs,2).is_none());
        let mut bad=combined;bad[3]=16;assert!(execute(&bad,regs,2).is_none());
        let mut stale=regs;stale[0]=65536;assert!(execute(&combined,stale,2).is_none());
        assert!(execute(&[alternate,alternate].concat(),regs,0).is_none());
    }
    #[test]
    fn authored_gprm_pre_and_button_commands_reach_real_player() {
        crate::initialize().unwrap();let (pgc,mut vob)=three_cell_fixture("registers-player");
        let command=66*2048+45+170;
        vob[command..command+8].copy_from_slice(&[0x71,4,0,0,0,3,8,2]);
        fs::write(&pgc.path,&vob).unwrap();
        let mut first=pgc.clone();first.number=1;first.pre=[
            [0x71,0,0,0,0,2,0,0],[0x20,0xa4,0,0,0,2,0,3],[0x20,4,0,0,0,0,0,2]].concat();
        let mut second=pgc.clone();second.number=2;second.pre=[0x20,0xa4,0,0,0,3,0,3].to_vec();
        let mut third=pgc;third.number=3;third.pre.clear();
        set_library(Library{programs:vec![first.clone(),second,third]});
        assert!(menu::set_geometry(menu::Geometry{hwnd:42,left:0,top:0,width:720,height:576,source_width:720,source_height:576,..Default::default()}));
        assert!(crate::with_player(|p|start_program_selected(p,first,0,None,2)));
        await_menu("register precommands");
        STATE.with_borrow(|s|{assert_eq!(s.regs[0],2);assert_eq!(s.playing.as_ref().unwrap().pgc.number,3)});
        assert!(crate::with_player(activate));
        let limit=std::time::Instant::now()+std::time::Duration::from_secs(15);
        while STATE.with_borrow(|s|s.regs[0]!=3) {
            crate::host::service();assert!(std::time::Instant::now()<limit,"register button preparation");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        await_menu("register button command");
        STATE.with_borrow(|s|{assert_eq!(s.regs[0],3);assert_eq!(s.playing.as_ref().unwrap().pgc.number,3)});
        STATE.with_borrow_mut(|s|{let m=s.playing.as_mut().unwrap();m.pgc.cells.truncate(1);
            m.pgc.post=[0x71,4,0,1,0,6,8,2].to_vec();});
        assert!(crate::with_player(on_end));
        let limit=std::time::Instant::now()+std::time::Duration::from_secs(15);
        while STATE.with_borrow(|s|s.regs[1]!=6) {
            crate::host::service();assert!(std::time::Instant::now()<limit,"register postcommand preparation");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        STATE.with_borrow(|s|{assert_eq!(s.regs[0],3);assert_eq!(s.playing.as_ref().unwrap().pgc.number,3)});
        clear();STATE.with_borrow(|s|assert_eq!(s.regs,[0;16]));
        crate::shutdown();menu::clear();
    }
    #[test]
    fn failed_and_superseded_menu_preparations_preserve_player_and_registers() {
        crate::initialize().unwrap();let (pgc,_)=three_cell_fixture("registers-cancel");
        set_library(Library{programs:vec![pgc.clone()]});
        assert!(menu::set_geometry(menu::Geometry{hwnd:42,left:0,top:0,width:720,height:576,source_width:720,source_height:576,..Default::default()}));
        assert!(crate::with_player(|p|start_cell(p,pgc.clone(),0,None,2)));
        await_menu("original menu");
        let (source,serial,playlist)=crate::with_player(|p|(p.source.clone(),p.transport.state().serial,
            p.playlist.entries().iter().map(|e|(e.id,e.path.clone())).collect::<Vec<_>>()));
        let original=STATE.with_borrow(|s|s.playing.clone().unwrap());
        let missing=Path::new(&pgc.path).with_file_name("missing-menu.vob").to_string_lossy().into_owned();
        let segment=Segment{ranges:vec![(missing.clone(),0,2048)],start_ms:0,end_ms:-1,duration_ms:1000};
        assert!(crate::with_player(|p|p.prepare_menu(missing.clone(),segment.clone())));
        STATE.with_borrow_mut(|s|{let mut regs=s.regs;regs[0]=99;s.pending=Some(Pending{playing:original.clone(),resume:None,regs,session:None,clear_resume:false});});
        let limit=std::time::Instant::now()+std::time::Duration::from_secs(15);
        while STATE.with_borrow(|s|s.pending.is_some()) {
            crate::host::service();assert!(std::time::Instant::now()<limit,"failed preparation did not finish");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        STATE.with_borrow(|s|{assert_eq!(s.regs[0],0);assert_eq!(s.playing.as_ref().unwrap().cell,0)});
        crate::with_player(|p|{assert_eq!(p.source,source);assert_eq!(p.transport.state().serial,serial);
            assert_eq!(p.playlist.entries().iter().map(|e|(e.id,e.path.clone())).collect::<Vec<_>>(),playlist);});
        assert!(crate::with_player(|p|prepare_cell(p,pgc.clone(),0,None,2,[7;16])));
        assert!(crate::with_player(|p|p.prepare_menu(missing,segment)));
        assert!(STATE.with_borrow(|s|s.pending.is_none()));
        crate::with_player(|p|{p.cancel_menu_preparation();assert_eq!(p.source,source);assert_eq!(p.transport.state().serial,serial)});
        STATE.with_borrow(|s|assert_eq!(s.regs[0],0));
        assert!(crate::with_player(|p|prepare_cell(p,pgc,0,None,2,[8;16])));
        assert!(crate::with_player(|p|p.load_current(0)));
        assert!(STATE.with_borrow(|s|s.pending.is_none() && s.regs[0]==0));
        await_menu("subsequent open");
        STATE.with_borrow(|s|assert_eq!(s.regs[0],0));
        crate::shutdown();clear();menu::clear();
    }
    #[test]
    fn dvd_vm_subset_is_strict_and_matches_authored_opcodes() {
        assert_eq!(vm(&[0x30,0x02,0,0,0,1,0,0]),513);
        assert_eq!(vm(&[0x30,0x03,0,0,0,1,0,0]),769);
        assert_eq!(vm(&[0x20,0x04,0,0,0,0,0,1]),1025);
        assert_eq!(vm(&[0x20,0x07,0,0,0,0,0,1]),1793);
        assert_eq!(vm(&[0x20,0x01,0,0,0,0,0,0x10]),1280);
        assert_eq!(vm(&[0x56,0,0,0,4,0,0,0]),1537);
        assert_eq!(vm(&[0x30,0x02,1,0,0,1,0,0]),0);
        assert_eq!(vm(&[0x30,0x06,0,1,1,0x83,0,0]),2305);
        assert_eq!(vm(&[0x30,0x06,1,1,1,0x83,0,0]),0);
        assert_eq!(vm(&[0x30,0x02,0,0,0,0,0,0]),0);
    }
    #[test]
    fn pgc_vm_tables_validate_bounds_and_reject_unknown_commands() {
        let mut b=vec![0u8;4096];b[..12].copy_from_slice(b"DVDVIDEO-VMG");
        let b2=|b:&mut[u8],p:usize,v:u16|b[p..p+2].copy_from_slice(&v.to_be_bytes());
        let b4=|b:&mut[u8],p:usize,v:u32|b[p..p+4].copy_from_slice(&v.to_be_bytes());
        b4(&mut b,200,1);let ut=2048;b2(&mut b,ut,1);b4(&mut b,ut+4,307);b4(&mut b,ut+12,16);
        let lu=ut+16;b2(&mut b,lu,1);b4(&mut b,lu+4,291);b4(&mut b,lu+12,16);let p=lu+16;b2(&mut b,p+228,236);
        let c=p+236;b2(&mut b,c,1);b2(&mut b,c+6,15);b[c+8..c+16].copy_from_slice(&[0x56,0,0,0,4,0,0,0]);
        assert_eq!(vm_rows(&b,0,0,0,0),Some(vec![1537]));assert_eq!(vm_rows(&b,0,0,0,1),Some(vec![]));
        b[c+8]=0xff;assert_eq!(vm_rows(&b,0,0,0,0),None);
        assert_eq!(vm_rows(&b[..c+15],0,0,0,0),None);
        b2(&mut b,c,3);b2(&mut b,c+6,31);
        let authored=[[0x71,0,0,0,0,2,0,0],[0x20,0xa4,0,0,0,2,0,2],[0x20,4,0,0,0,0,0,3]].concat();
        b[c+8..c+32].copy_from_slice(&authored);
        let rows=vm_raw(&b,0,0,0,0).unwrap();assert_eq!(rows,authored);
        let (regs,target)=execute(&rows,[0;16],0).unwrap();assert_eq!((regs[0],target),(2,1026));
    }
    #[test]
    fn nav_sector_framing_and_clock_lookup_fail_closed() {
        let mut sector=vec![0u8;2048];sector[..4].copy_from_slice(&[0,0,1,0xba]);
        sector[38..45].copy_from_slice(&[0,0,1,0xbf,3,0xd4,0]);
        assert_eq!(unsafe{redux_disc_menu_nav_offset(sector.as_ptr(),sector.len())},46);
        assert_eq!(unsafe{redux_disc_menu_nav_offset(sector.as_ptr(),2047)},0);
        sector[44]=1;assert_eq!(unsafe{redux_disc_menu_nav_offset(sector.as_ptr(),sector.len())},0);
        let times=[0u64,54_054,108_108];
        assert_eq!(unsafe{redux_disc_menu_nav_index(times.as_ptr(),times.len(),54_053)},1);
        assert_eq!(unsafe{redux_disc_menu_nav_index(times.as_ptr(),times.len(),54_054)},2);
        let bad=[0u64,50,49];assert_eq!(unsafe{redux_disc_menu_nav_index(bad.as_ptr(),bad.len(),0)},0);
    }
}


