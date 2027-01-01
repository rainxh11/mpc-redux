//! Data-owning DVD IFO adapter. Byte-range playback must be provided by the engine.
use std::{fs, path::{Path, PathBuf}};
use super::child;
unsafe extern "C" {
    fn redux_disc_vmg_title_count(p:*const u8,n:usize)->u32;
    fn redux_disc_vmg_title(p:*const u8,n:usize,t:u32,f:u32)->u32;
    fn redux_disc_vts_track(p:*const u8,n:usize,pgc:u32,kind:u32,logical:u32,field:u32)->u64;
    fn redux_disc_vts_attribute(p:*const u8,n:usize,kind:u32,physical:u32,field:u32)->u64;
    fn redux_disc_vts_title_count(p:*const u8, n:usize)->u32;
    fn redux_disc_vts_chapter_count(p:*const u8,n:usize,t:u32)->u32;
    fn redux_disc_vts_chapter(p:*const u8,n:usize,t:u32,c:u32,f:u32)->u32;
    fn redux_disc_vts_program_cell(p:*const u8,n:usize,pgc:u32,program:u32)->u32;
    fn redux_disc_vts_mode_linear(p:*const u8,n:usize,pgc:u32)->u32;
    fn redux_disc_vts_program_count(p:*const u8,n:usize,pgc:u32)->u32;
    fn redux_disc_vts_cell_count(p:*const u8,n:usize,pgc:u32)->u32;
    fn redux_disc_vts_cell(p:*const u8,n:usize,pgc:u32,cell:u32,f:u32)->u64;
    fn redux_disc_dvd_time_ms(v:u64)->u64;
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell { pub first_sector:u64, pub last_sector:u64, pub start_ms:u64, pub duration_ms:u64 }
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackMap { pub kind:u32, pub logical:u32, pub physical:[Option<u8>;4], pub native_id:Option<u8>, pub language:Option<String>, pub coding:Option<u32> }
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Title { pub pgc:u32, pub tracks:Vec<TrackMap>, pub set:u32, pub number:u32, pub chapters:Vec<u64>, pub cells:Vec<Cell>, pub files:Vec<PathBuf> }
fn get(b:&[u8],pgc:u32,cell:u32,f:u32)->Option<u64> {
    let v=unsafe { redux_disc_vts_cell(b.as_ptr(),b.len(),pgc,cell,f) }; (v!=u64::MAX).then_some(v)
}
fn parse(b:&[u8], set:u32, files:&[PathBuf]) -> Vec<Title> {
    let count=unsafe { redux_disc_vts_title_count(b.as_ptr(),b.len()) }.saturating_sub(1);
    let mut titles=Vec::new();
    for t in 0..count.min(99) {
        let n=unsafe { redux_disc_vts_chapter_count(b.as_ptr(),b.len(),t) }.saturating_sub(1);
        if n==0 || n>999 { continue; }
        let mut starts=Vec::new(); let mut pgc=0;
        for c in 0..n {
            let chain=unsafe { redux_disc_vts_chapter(b.as_ptr(),b.len(),t,c,0) };
            let program=unsafe { redux_disc_vts_chapter(b.as_ptr(),b.len(),t,c,1) };
            let first=unsafe { redux_disc_vts_program_cell(b.as_ptr(),b.len(),chain,program) };
            if chain==0 || program!=c+1 || first==0 || (pgc!=0 && chain!=pgc) || starts.last().is_some_and(|p| *p>=first) { starts.clear(); break; }
            pgc=chain; starts.push(first);
        }
        if starts.len()!=n as usize || starts.first()!=Some(&1) || unsafe { redux_disc_vts_mode_linear(b.as_ptr(),b.len(),pgc) }==0 || !super::dvd_vm::title_allowed(b,pgc) || unsafe { redux_disc_vts_program_count(b.as_ptr(),b.len(),pgc) }!=n { continue; }
        let last=unsafe { redux_disc_vts_cell_count(b.as_ptr(),b.len(),pgc) };
        if last==0 || last>255 { continue; }
        let mut chapters=Vec::new(); let mut cells=Vec::new(); let mut time=0u64;
        for c in starts[0]..=last {
            if starts.contains(&c) { chapters.push(time); }
            let Some((first,end,raw,flags)) = get(b,pgc,c,0).zip(get(b,pgc,c,1)).zip(get(b,pgc,c,2)).zip(get(b,pgc,c,3)).map(|(((a,b),c),d)|(a,b,c,d)) else { cells.clear(); break };
            // Branching angles, cell commands and stills need a DVD VM.
            if end<first || (flags>>24)&0xf0 != 0 || flags&0xffff != 0 { cells.clear(); break; }
            let duration=unsafe { redux_disc_dvd_time_ms(raw) };
            let Some(next)=time.checked_add(duration).filter(|_| duration!=u64::MAX && duration!=0) else { cells.clear(); break };
            cells.push(Cell { first_sector:first,last_sector:end,start_ms:time,duration_ms:duration }); time=next;
        }
        if !cells.is_empty() && chapters.len()==starts.len() {
            let mut tracks=Vec::new();
            for (kind,count) in [(1,8),(2,32)] {
                for logical in 0..count {
                    let mut physical=[None;4];
                    for field in 0..if kind==1 {1} else {4} {
                        let v=unsafe{redux_disc_vts_track(b.as_ptr(),b.len(),pgc,kind,logical,field)};
                        physical[field as usize]=u8::try_from(v).ok();
                    }
                    let native_id=if kind==1 {physical[0]} else {
                        u8::try_from(unsafe{redux_disc_vts_track(b.as_ptr(),b.len(),pgc,kind,logical,4)}).ok()
                    };
                    if let Some(primary)=native_id.or(physical[0]) {
                        let raw=unsafe{redux_disc_vts_attribute(b.as_ptr(),b.len(),kind,u32::from(primary),1)};
                        let language=u16::try_from(raw).ok().and_then(|v|String::from_utf8(v.to_be_bytes().to_vec()).ok()).map(|s|s.to_ascii_lowercase());
                        let coding=if kind==1 {u32::try_from(unsafe{redux_disc_vts_attribute(b.as_ptr(),b.len(),kind,u32::from(primary),0)}).ok()} else {None};
                        tracks.push(TrackMap{kind,logical,physical,native_id,language,coding});
                    }
                }
            }
            titles.push(Title{pgc,tracks,set,number:t+1,chapters,cells,files:files.to_vec()});
        }
    }
    titles
}
pub fn discover(root:&Path)->Vec<Title> {
    let dir=if child(root,"VIDEO_TS.IFO").is_some(){root.to_owned()} else if let Some(p)=child(root,"VIDEO_TS"){p}else{return vec![]};
    let Some(vmg)=child(&dir,"VIDEO_TS.IFO") else {return vec![]};
    if fs::metadata(&vmg).map_or(true,|m|m.len()>16*1024*1024) {return vec![]}
    let Ok(vmg)=fs::read(vmg) else {return vec![]};
    let count=unsafe{redux_disc_vmg_title_count(vmg.as_ptr(),vmg.len())}.saturating_sub(1);
    let mut sets:Vec<Vec<Title>>=vec![Vec::new();100];
    for set in 1..=99 {
        let Some(ifo)=child(&dir,&format!("VTS_{set:02}_0.IFO")) else {continue};
        if fs::metadata(&ifo).map_or(true,|m|m.len()>16*1024*1024){continue}
        let Ok(data)=fs::read(ifo) else {continue};
        let mut files=Vec::new(); let mut gap=false; let mut invalid=false;
        for segment in 1..=9 {
            if let Some(p)=child(&dir,&format!("VTS_{set:02}_{segment}.VOB")) {
                if gap || !p.is_file() {invalid=true;break} files.push(p);
            } else {gap=true;}
        }
        if !files.is_empty() && !invalid {sets[set as usize]=parse(&data,set,&files);}
    }
    let mut out=Vec::new();
    for index in 0..count.min(999) {
        let get=|field|unsafe{redux_disc_vmg_title(vmg.as_ptr(),vmg.len(),index,field)};
        let (set,local,chapters,angles)=(get(0),get(1),get(2),get(3));
        if set==0 || set>99 || local==0 || angles!=1 {continue}
        if let Some(title)=sets[set as usize].iter().find(|t|t.number==local && t.chapters.len()==chapters as usize) {
            let mut title=title.clone(); title.number=index+1; out.push(title);
        }
    }
    out
}
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    fn be16(a:&mut [u8],p:usize,v:u16){a[p..p+2].copy_from_slice(&v.to_be_bytes())}
    fn be32(a:&mut [u8],p:usize,v:u32){a[p..p+4].copy_from_slice(&v.to_be_bytes())}
    fn fixture()->Vec<u8>{
        let mut a=vec![0;6144]; a[..12].copy_from_slice(b"DVDVIDEO-VTS");
        be32(&mut a,200,1); be32(&mut a,204,2);
        let t=2048; be16(&mut a,t,1); be32(&mut a,t+4,19); be32(&mut a,t+8,12);
        be16(&mut a,t+12,1);be16(&mut a,t+14,1);be16(&mut a,t+16,1);be16(&mut a,t+18,2);
        be16(&mut a,514,3);let aa=516+2*8;a[aa]=0xa4;a[aa+2..aa+4].copy_from_slice(b"en");
        be16(&mut a,596,4);let sp=598+3*6;a[sp]=1;a[sp+2..sp+4].copy_from_slice(b"fr");
        let table=4096;be16(&mut a,table,1);be32(&mut a,table+4,301);be32(&mut a,table+12,16);
        let p=table+16; a[p+2]=2;a[p+3]=2; a[p+12]=0x82; a[p+28]=0x83; a[p+29]=4; a[p+30]=5; a[p+31]=6;be16(&mut a,p+230,236);be16(&mut a,p+232,238);a[p+236]=1;a[p+237]=2;
        for (c,first,last) in [(0,0,10),(1,11,20)] { let q=p+238+c*24; be32(&mut a,q+4,0x00000140); be32(&mut a,q+8,first);be32(&mut a,q+20,last); }
        a
    }
    pub(crate) fn authored_pair(dir:&Path, first:&[u8], second:&[u8]) {
        let dir=dir.join("VIDEO_TS");
        fs::create_dir_all(&dir).unwrap();
        let mut vmg=vec![0u8;4096];vmg[..12].copy_from_slice(b"DVDVIDEO-VMG");be32(&mut vmg,196,1);
        be16(&mut vmg,2048,1);be32(&mut vmg,2052,19);vmg[2057]=1;be16(&mut vmg,2058,2);vmg[2062]=1;vmg[2063]=1;
        let mut vts=fixture();
        let mut stream=Vec::new();
        for (i,data) in [first,second].iter().enumerate() {
            assert!(!data.is_empty() && data.len()%2048==0);
            let q=4096+16+238+i*24;
            be32(&mut vts,q+8,(stream.len()/2048) as u32);
            stream.extend_from_slice(data);
            be32(&mut vts,q+20,(stream.len()/2048-1) as u32);
        }
        fs::write(dir.join("VIDEO_TS.IFO"),vmg).unwrap();
        fs::write(dir.join("VTS_01_0.IFO"),vts).unwrap();
        fs::write(dir.join("VTS_01_1.VOB"),stream).unwrap();
    }
    #[test]
    fn title_commands_accept_supported_call_and_reject_unknown_control() {
        let mut data=fixture();let table=4096;let pgc=table+16;
        be32(&mut data,table+4,325);be16(&mut data,pgc+228,286);be16(&mut data,pgc+234,302);
        let cmd=pgc+286;be16(&mut data,cmd+2,1);be16(&mut data,cmd+6,15);
        data[cmd+8..cmd+16].copy_from_slice(&[0x30,0x08,0,0,1,0x42,0,0]);
        let files=vec![PathBuf::from("one.vob")];
        let titles=parse(&data,1,&files);assert_eq!(titles.len(),1);assert_eq!(titles[0].pgc,1);
        data[cmd+10]=1;assert!(parse(&data,1,&files).is_empty());
        data[cmd+10]=0;data[cmd+9]=2;data[cmd+12]=0;data[cmd+13]=1;
        assert!(parse(&data,1,&files).is_empty());
    }
    #[test]
    fn truncated_and_invalid_ifo_offsets_fail_closed() {
        let data=fixture();
        for n in 0..4096+302 {
            let count=unsafe{redux_disc_vts_chapter_count(data.as_ptr(),n,0)};
            if n<2068 {assert_eq!(count,0);}
            let v=unsafe{redux_disc_vts_cell(data.as_ptr(),n,1,1,0)};
            assert_eq!(v,u64::MAX);
        }
        let mut bad=fixture();be32(&mut bad,204,u32::MAX);
        assert_eq!(unsafe{redux_disc_vts_cell(bad.as_ptr(),bad.len(),1,1,0)},u64::MAX);
    }    #[test]
    fn vmg_title_reference_discovers_vts_and_real_vob() {
        let root=PathBuf::from(".cache/blood-disc-navigation").join(format!("dvd-{}",std::process::id()));
        let dir=root.join("VIDEO_TS");fs::create_dir_all(&dir).unwrap();
        let mut vmg=vec![0u8;4096];vmg[..12].copy_from_slice(b"DVDVIDEO-VMG");be32(&mut vmg,196,1);
        be16(&mut vmg,2048,1);be32(&mut vmg,2052,19);vmg[2057]=1;be16(&mut vmg,2058,2);vmg[2062]=1;vmg[2063]=1;
        fs::write(dir.join("VIDEO_TS.IFO"),&vmg).unwrap();fs::write(dir.join("VTS_01_0.IFO"),fixture()).unwrap();
        let media=PathBuf::from(".cache/blood-disc-navigation/media/title.vob");
        if media.is_file() {fs::copy(media,dir.join("VTS_01_1.VOB")).unwrap();}
        else {fs::write(dir.join("VTS_01_1.VOB"),vec![0u8;45056]).unwrap();}
        let titles=discover(&root);assert_eq!(titles.len(),1);assert_eq!(titles[0].number,1);assert_eq!(titles[0].chapters,vec![0,1000]);
        vmg[2057]=2; fs::write(dir.join("VIDEO_TS.IFO"),&vmg).unwrap();assert!(discover(&root).is_empty());
        let c=catalog(&root);assert_eq!(c.len(),1);assert_eq!(c[0].number,1);assert_eq!(c[0].angles,2);assert!(c[0].session_index.is_none());
        be16(&mut vmg,2048,2);be32(&mut vmg,2052,31);vmg[2069]=1;be16(&mut vmg,2070,2);vmg[2074]=1;vmg[2075]=1;
        fs::write(dir.join("VIDEO_TS.IFO"),vmg).unwrap();let c=catalog(&root);assert_eq!(c.len(),2);
        let playable=discover(&root);assert_eq!(playable.len(),1);assert_eq!(playable[0].number,2);
        fs::remove_dir_all(root).unwrap();
    }    #[test]
    fn vts_attributes_reject_bad_types_and_truncation() {
        let data=fixture();let get=|kind,physical,field|unsafe{redux_disc_vts_attribute(data.as_ptr(),data.len(),kind,physical,field)};
        assert_eq!(get(1,2,0),5);assert_eq!(get(1,2,1),0x656e);assert_eq!(get(2,3,1),0x6672);
        assert_eq!(get(1,3,0),u64::MAX);assert_eq!(get(2,3,0),u64::MAX);assert_eq!(get(3,0,1),u64::MAX);
        assert_eq!(unsafe{redux_disc_vts_attribute(data.as_ptr(),520,1,2,1)},u64::MAX);
        let mut zero_mode=data.clone();zero_mode[516+2*8]=0x04;
        assert_eq!(unsafe{redux_disc_vts_attribute(zero_mode.as_ptr(),zero_mode.len(),1,2,0)},0);
        let mut invalid=data.clone();invalid[516+2*8]=0xa0;
        assert_eq!(unsafe{redux_disc_vts_attribute(invalid.as_ptr(),invalid.len(),1,2,1)},u64::MAX);
    }
    #[test]
    fn vts_tables_create_real_cell_and_chapter_map(){
        let files=vec![PathBuf::from("one.vob")];let data=fixture();let titles=parse(&data,1,&files);
        assert_eq!(titles.len(),1);assert_eq!(titles[0].chapters,vec![0,1000]);
        assert_eq!(titles[0].tracks[0].physical[0],Some(2)); assert_eq!(titles[0].tracks[0].language.as_deref(),Some("en")); assert_eq!(titles[0].tracks[0].coding,Some(5)); assert_eq!(titles[0].tracks[1].physical,[Some(3),Some(4),Some(5),Some(6)]); assert_eq!(titles[0].tracks[1].language.as_deref(),Some("fr"));
        assert_eq!(titles[0].cells[1].first_sector,11);assert_eq!(titles[0].cells[1].last_sector,20);
        let mut bad=fixture();bad[4096+16+238]=0x40;assert!(parse(&bad,1,&files).is_empty());
        assert!(parse(&data[..4097],1,&files).is_empty());
    }
}







/// VMG title declarations, including unsupported entries. A declaration is
/// not proof that the title or any angle can be played by this backend.
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct TitleInfo { pub number:u32, pub set:u32, pub set_title:u32, pub chapters:u32, pub angles:u32, pub session_index:Option<usize> }
pub fn catalog(root:&Path)->Vec<TitleInfo> {
    let dir=if child(root,"VIDEO_TS.IFO").is_some(){root.to_owned()} else if let Some(p)=child(root,"VIDEO_TS"){p}else{return vec![]};
    let Some(file)=child(&dir,"VIDEO_TS.IFO") else{return vec![]};
    if fs::metadata(&file).map_or(true,|m|m.len()>16*1024*1024){return vec![]}
    let Ok(bytes)=fs::read(file) else{return vec![]};
    let count=unsafe{redux_disc_vmg_title_count(bytes.as_ptr(),bytes.len())}.saturating_sub(1);
    (0..count.min(999)).filter_map(|i| {
        let field=|n|unsafe{redux_disc_vmg_title(bytes.as_ptr(),bytes.len(),i,n)};
        let (set,set_title,chapters,angles)=(field(0),field(1),field(2),field(3));
        if set==0 || set>99 || set_title==0 || chapters==0 || angles==0{return None;}
        Some(TitleInfo{number:i+1,set,set_title,chapters,angles,session_index:None})
    }).collect()
}
