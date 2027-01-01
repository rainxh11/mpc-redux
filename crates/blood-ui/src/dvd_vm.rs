//! Narrow DVD PGC VM adapter. Blood validates authored commands and bounds;
//! the caller must validate targets and apply transitions in the player.
unsafe extern "C" {
    fn redux_dvd_vm_cell_field(data:*const u8,len:usize,pgc:u32,cell:u32,field:u32)->u64;
    fn redux_dvd_vm_branch_cell(data:*const u8,len:usize,pgc:u32,kind:u32,target:u32)->u32;
    fn redux_dvd_vm_title_allowed(pre:u64,post:u64)->u32;
    fn redux_dvd_vm_command(data:*const u8,len:usize)->u64;
    fn redux_dvd_vm_sequence(data:*const u8,len:usize,pgc:u32,phase:u32)->u64;
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Action {
    Continue,
    Exit,
    JumpTitle(u8),
    JumpVtsTitle(u8),
    LinkPgc(u8),
    LinkCell(u8),
    LinkProgram(u8),
    Resume,
    JumpVmgmTitleMenu,
    JumpVmgmPgc(u16),
    CallVmgmPgc { pgc:u16, resume_cell:u8 },
    JumpVtsRootMenu { set:u8 },
    CallVmgmTitleMenu { resume_cell:u8 },
    CallVtsRootMenu { resume_cell:u8 },
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Phase { Pre, Post }
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Error { Unsupported, Rejected }
fn action(encoded:u64)->Option<Action> {
    if encoded==1 {return Some(Action::Continue)}
    let kind=encoded>>32;let target=(encoded>>16)&0xffff;let resume=encoded&0xffff;
    match (kind,target,resume) {
        (2,0,0)=>Some(Action::Exit),
        (3,1..=99,0)=>Some(Action::JumpTitle(target as u8)),
        (4,1..=99,0)=>Some(Action::JumpVtsTitle(target as u8)),
        (5,1..=255,0)=>Some(Action::LinkPgc(target as u8)),
        (6,0,0)=>Some(Action::Resume),
        (7,0,0)=>Some(Action::JumpVmgmTitleMenu),
        (8,1..=99,0)=>Some(Action::JumpVtsRootMenu{set:target as u8}),
        (9,0,0..=255)=>Some(Action::CallVmgmTitleMenu{resume_cell:resume as u8}),
        (10,0,0..=255)=>Some(Action::CallVtsRootMenu{resume_cell:resume as u8}),
        (11,1..=255,0)=>Some(Action::LinkCell(target as u8)),
        (12,1..=255,0)=>Some(Action::LinkProgram(target as u8)),
        (13,1..=32767,0)=>Some(Action::JumpVmgmPgc(target as u16)),
        (14,1..=32767,0..=255)=>Some(Action::CallVmgmPgc{pgc:target as u16,resume_cell:resume as u8}),
        _=>None,
    }
}
/// Classify one unconditional eight-byte command. Unsupported returns None.
pub fn classify(bytes:&[u8])->Option<Action> {
    action(unsafe{redux_dvd_vm_command(bytes.as_ptr(),bytes.len())})
}
/// Interpret a title PGC's pre/post commands; PGC number 0 means VMGI first-play.
/// The IFO must remain unchanged until this function returns.
pub fn sequence(ifo:&[u8],pgc:u32,phase:Phase)->Result<Action,Error> {
    let phase=match phase {Phase::Pre=>0,Phase::Post=>1};
    action(unsafe{redux_dvd_vm_sequence(ifo.as_ptr(),ifo.len(),pgc,phase)}).ok_or(Error::Unsupported)
}
/// Both phases must belong to the player-supported title-domain subset.
pub(super) fn title_allowed(ifo:&[u8],pgc:u32)->bool {
    let pre=unsafe{redux_dvd_vm_sequence(ifo.as_ptr(),ifo.len(),pgc,0)};
    let post=unsafe{redux_dvd_vm_sequence(ifo.as_ptr(),ifo.len(),pgc,1)};
    unsafe{redux_dvd_vm_title_allowed(pre,post)!=0}
}
/// Authored cell and containing program, with 1-based DVD numbering.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct CellMetadata {
    pub programs:u32,pub cells:u32,pub program:u32,pub program_first_cell:u32,
    pub flags:u32,pub raw_time:u32,pub first_sector:u32,pub last_sector:u32,
    pub vob_id:u16,pub cell_id:u8,
}
pub fn cell_metadata(ifo:&[u8],pgc:u32,cell:u32)->Option<CellMetadata> {
    let field=|i|{let n=unsafe{redux_dvd_vm_cell_field(ifo.as_ptr(),ifo.len(),pgc,cell,i)};(n!=u64::MAX).then_some(n)};
    Some(CellMetadata{programs:u32::try_from(field(0)?).ok()?,cells:u32::try_from(field(1)?).ok()?,
        program:u32::try_from(field(2)?).ok()?,program_first_cell:u32::try_from(field(3)?).ok()?,
        flags:u32::try_from(field(4)?).ok()?,raw_time:u32::try_from(field(5)?).ok()?,
        first_sector:u32::try_from(field(6)?).ok()?,last_sector:u32::try_from(field(7)?).ok()?,
        vob_id:u16::try_from(field(8)?).ok()?,cell_id:u8::try_from(field(9)?).ok()?})
}
/// Resolve a LinkCell/LinkProgram command to its validated 1-based PGC cell.
pub fn branch_cell(ifo:&[u8],pgc:u32,action:Action)->Option<u32> {
    let (kind,target)=match action {Action::LinkCell(n)=>(11,u32::from(n)),Action::LinkProgram(n)=>(12,u32::from(n)),_=>return None};
    let cell=unsafe{redux_dvd_vm_branch_cell(ifo.as_ptr(),ifo.len(),pgc,kind,target)};
    (cell!=0).then_some(cell)
}
/// Execute a supported transition only through the caller's checked dispatcher.
/// `apply` must reject invalid domains, unavailable targets, bad resume cells,
/// absent resume state and any transition it cannot perform atomically.
pub fn execute(ifo:&[u8],pgc:u32,phase:Phase,apply:impl FnOnce(Action)->bool)->Result<(),Error> {
    let value=sequence(ifo,pgc,phase)?;
    if value==Action::Continue || apply(value) {Ok(())} else {Err(Error::Rejected)}
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn malformed_cell_map_never_resolves_a_branch() {
        let mut b=vec![0u8;4096];b[..12].copy_from_slice(b"DVDVIDEO-VTS");
        b[204..208].copy_from_slice(&1u32.to_be_bytes());
        let t=2048;b[t..t+2].copy_from_slice(&1u16.to_be_bytes());b[t+4..t+8].copy_from_slice(&319u32.to_be_bytes());b[t+12..t+16].copy_from_slice(&16u32.to_be_bytes());
        let p=t+16;b[p+2]=2;b[p+3]=2;
        for (off,val) in [(230,236u16),(232,238),(234,286)] {b[p+off..p+off+2].copy_from_slice(&val.to_be_bytes());}
        b[p+236]=1;b[p+237]=2;
        for i in 0..2 {let at=p+238+i*24;let first=i as u32*10;b[at+8..at+12].copy_from_slice(&first.to_be_bytes());b[at+16..at+20].copy_from_slice(&first.to_be_bytes());b[at+20..at+24].copy_from_slice(&(first+9).to_be_bytes());let id=p+286+i*4;b[id+1]=1;b[id+3]=i as u8+1;}
        assert_eq!(branch_cell(&b,1,Action::LinkProgram(2)),Some(2));
        assert_eq!(cell_metadata(&b,1,2).unwrap().first_sector,10);
        b[p+237]=1;assert_eq!(branch_cell(&b,1,Action::LinkCell(2)),None);
        assert_eq!(cell_metadata(&b[..2100],1,1),None);
    }
    #[test]
    fn strict_command_and_dispatch_contract() {
        assert_eq!(classify(&[0x30,8,0,0,1,0x42,0,0]),Some(Action::CallVmgmTitleMenu{resume_cell:1}));
        assert_eq!(classify(&[0x30,6,0,0,0,0x42,0,0]),Some(Action::JumpVmgmTitleMenu));
        assert_eq!(classify(&[0x30,2,0,0,0,1,0,0]),Some(Action::JumpTitle(1)));
        assert_eq!(classify(&[0x20,4,0,0,0,0,0,1]),Some(Action::LinkPgc(1)));
        assert_eq!(classify(&[0x20,6,0,0,0,0,0,2]),Some(Action::LinkProgram(2)));
        assert_eq!(classify(&[0x20,7,0,0,0,0,0,2]),Some(Action::LinkCell(2)));
        assert_eq!(classify(&[0x20,1,0,0,0,0,0,16]),Some(Action::Resume));
        assert_eq!(classify(&[0x30,1,0,0,0,0,0,0]),Some(Action::Exit));
        assert_eq!(classify(&[0x30,3,0,0,0,2,0,0]),Some(Action::JumpVtsTitle(2)));
        assert_eq!(classify(&[0x30,8,0,0,3,0x83,0,0]),Some(Action::CallVtsRootMenu{resume_cell:3}));
        assert_eq!(classify(&[0x30,2,0,0,0,100,0,0]),None);
        assert_eq!(classify(&[0x30,6,0,1,0,0xc0,0,0]),Some(Action::JumpVmgmPgc(1)));
        assert_eq!(classify(&[0x30,8,1,2,3,0xc0,0,0]),Some(Action::CallVmgmPgc{pgc:258,resume_cell:3}));
        for invalid in [[0x30,6,0,0,0,0xc0,0,0],[0x30,6,0,1,1,0xc0,0,0],[0x30,8,128,0,0,0xc0,0,0]] {
            assert_eq!(classify(&invalid), None);
        }
        assert_eq!(classify(&[0;8]),Some(Action::Continue));
        assert_eq!(classify(&[0x30,8,1,0,1,0x42,0,0]),None);
        assert_eq!(classify(&[0;7]),None);
        assert_eq!(sequence(&[0;16],1,Phase::Post),Err(Error::Unsupported));
    }
}
