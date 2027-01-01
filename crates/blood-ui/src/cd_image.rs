//! Local CUE/BIN audio images, described as one owned direct PCM stream.
use std::{fs::{File,Metadata}, io::{Read,Seek,SeekFrom}, path::{Component,Path,PathBuf,Prefix}};
use crate::splitter_api::{Direct,Index,Stream};

unsafe extern "C" {
    fn redux_cd_image_parse(data:*const u8, len:usize, out:*mut u64, out_len:usize)->u64;
    fn redux_cd_image_plan(records:*const u64, record_len:usize, sizes:*const u64, sizes_len:usize, ops:*mut u64, ops_len:usize, tracks:*mut u64, tracks_len:usize, result:*mut u64, result_len:usize)->u32;
    fn redux_cd_image_reader_plan(records:*const u64, record_len:usize, sizes:*const u64, sizes_len:usize, ops:*mut u64, ops_len:usize, tracks:*mut u64, tracks_len:usize, result:*mut u64, result_len:usize)->u32;
    fn redux_cd_image_wave_header(bytes:u64, out:*mut u8, out_len:usize)->u32;
    fn redux_cd_image_span(spans:*const u64, len:usize, pos:u64, out:*mut u64, out_len:usize)->u32;
    fn redux_cd_image_reader_time(sectors:u64)->i64;
    fn redux_cd_image_packet(cursor:u64, sectors:u64, out:*mut u64, out_len:usize)->u32;
    fn redux_cd_image_time(sectors:u64)->i64;
    fn redux_cd_image_copy(src:*const u8, src_len:usize, dst:*mut u8, dst_len:usize, motorola:u32)->u32;
}
unsafe extern "system" { fn GetDriveTypeW(root:*const u16)->u32; }

#[derive(Clone,Debug,PartialEq,Eq)]
pub struct IndexPoint { pub number:u8, pub source_sector:u64, pub time_us:i64 }
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct Track {
    pub number:u8, pub title:String, pub source:PathBuf, pub index00:Option<u64>,
    pub index01:u64, pub pregap_sectors:u64, pub file_pregap_sectors:u64, pub start_us:i64, pub end_us:i64,
    pub indexes:Vec<IndexPoint>,
}
pub struct Image { pub direct:Direct, pub backing:Vec<u8>, pub tracks:Vec<Track> }

fn local_disk(path:&Path)->bool {
    let letter=match path.components().next() {
        Some(Component::Prefix(p))=>match p.kind(){Prefix::Disk(c)|Prefix::VerbatimDisk(c)=>c,_=>return false},
        _=>return false,
    };
    if !path.has_root(){return false}
    let root=[letter as u16,b':' as u16,b'\\' as u16,0];
    matches!(unsafe {GetDriveTypeW(root.as_ptr())},2|3|6)
}
fn no_reparse(path:&Path)->bool {
    use std::os::windows::fs::MetadataExt;
    let mut current=PathBuf::new();
    for part in path.components(){
        match part {
            Component::Prefix(_) | Component::RootDir=>current.push(part.as_os_str()),
            Component::Normal(name)=>{current.push(name); let Ok(m)=std::fs::symlink_metadata(&current) else{return false}; if m.file_attributes()&0x400!=0{return false}},
            _=>return false,
        }
    }
    true
}
fn local_path(input:&Path)->Option<PathBuf>{
    let full=if input.is_absolute(){input.to_owned()}else{std::env::current_dir().ok()?.join(input)};
    if !local_disk(&full)||!no_reparse(&full){return None}
    let canonical=std::fs::canonicalize(full).ok()?;
    local_disk(&canonical).then_some(canonical)
}
fn same(a:&Metadata,b:&Metadata)->bool {a.len()==b.len() && a.modified().ok()==b.modified().ok()}
fn cue_text(bytes:&[u8])->Option<String>{
    if bytes.starts_with(&[0xff,0xfe]) || bytes.starts_with(&[0xfe,0xff]) {
        if (bytes.len()-2)%2!=0{return None}
        let le=bytes[0]==0xff;
        let units:Vec<_>=bytes[2..].chunks_exact(2).map(|x|if le {u16::from_le_bytes([x[0],x[1]])}else{u16::from_be_bytes([x[0],x[1]])}).collect();
        String::from_utf16(&units).ok()
    }else{std::str::from_utf8(bytes.strip_prefix(&[0xef,0xbb,0xbf]).unwrap_or(bytes)).ok().map(str::to_owned)}
}
fn slice(b:&[u8],p:u64,n:u64)->Option<&str>{
    let p=usize::try_from(p).ok()?; let n=usize::try_from(n).ok()?;
    std::str::from_utf8(b.get(p..p.checked_add(n)?)?).ok()
}
struct Source {path:PathBuf,meta:Metadata,kind:u32}
struct Sheet {text:String,records:Vec<u64>,sources:Vec<Source>}

/// Recognize local audio-image CUE sheets only; WAVE/FLAC and other ordinary
/// media CUE sheets return `None` for the playlist owner to handle.
fn sheet(path:&str,source_limit:u64)->Option<Sheet>{
    let p=Path::new(path);
    if !p.extension()?.to_str()?.eq_ignore_ascii_case("cue"){return None}
    let cue=local_path(p)?;
    let mut f=File::open(&cue).ok()?;
    let before=f.metadata().ok()?;
    if !before.is_file()||before.len()==0||before.len()>1048576{return None}
    let mut data=Vec::new();
    f.by_ref().take(1048577).read_to_end(&mut data).ok()?;
    if data.len()>1048576||!same(&before,&f.metadata().ok()?){return None}
    let text=cue_text(&data)?;
    if text.len()>1048576{return None}
    let b=text.as_bytes();
    let mut records=vec![0u64;12*12000];
    let count=unsafe{redux_cd_image_parse(b.as_ptr(),b.len(),records.as_mut_ptr(),records.len())};
    if count==0{return None}
    records.truncate(usize::try_from(count).ok()?.checked_mul(12)?);
    let parent=cue.parent()?;
    let mut sources=Vec::new();
    for row in records.chunks_exact(12).filter(|r|r[0]==1){
        if row[1] as usize!=sources.len(){return None}
        let name=slice(b,row[2],row[3])?;
        let child=Path::new(name);
        if child.is_absolute()||child.components().any(|p|!matches!(p,Component::Normal(_))){return None}
        let ext=child.extension()?.to_str()?;
        if !["bin","img","raw"].iter().any(|x|ext.eq_ignore_ascii_case(x)){return None}
        let full=local_path(&parent.join(child))?;
        if !full.starts_with(parent){return None}
        let file=File::open(&full).ok()?; let meta=file.metadata().ok()?;
        if !meta.is_file()||meta.len()==0||meta.len()>source_limit{return None}
        sources.push(Source{path:full,meta,kind:u32::try_from(row[4]).ok()?});
    }
    Some(Sheet{text,records,sources})
}

pub fn image(path:&str)->Option<Image>{
    let Sheet{text,records,sources}=sheet(path,536870912)?;
    let b=text.as_bytes();
    let sizes:Vec<u64>=sources.iter().map(|s|s.meta.len()).collect();
    let mut ops=vec![0u64;4*400]; let mut tracks=vec![0u64;8*99]; let mut result=[0u64;3];
    if unsafe{redux_cd_image_plan(records.as_ptr(),records.len(),sizes.as_ptr(),sizes.len(),ops.as_mut_ptr(),ops.len(),tracks.as_mut_ptr(),tracks.len(),result.as_mut_ptr(),3)}==0{return None}
    let total=usize::try_from(result[2]).ok()?;
    let mut backing=Vec::new(); backing.try_reserve_exact(total).ok()?; backing.resize(total,0);
    let mut dest=0usize;
    let mut buffer=vec![0u8;64*1024];
    for op in ops.chunks_exact(4).take(usize::try_from(result[0]).ok()?){
        let size=usize::try_from(op[3]).ok()?; let end=dest.checked_add(size)?;
        if end>backing.len(){return None}
        if op[0]==1 {
            let source=sources.get(usize::try_from(op[1]).ok()?)?;
            let mut f=File::open(&source.path).ok()?;
            if !same(&source.meta,&f.metadata().ok()?){return None}
            f.seek(SeekFrom::Start(op[2])).ok()?;
            let mut pos=dest;
            while pos<end {
                let n=(end-pos).min(buffer.len());
                f.read_exact(&mut buffer[..n]).ok()?;
                if unsafe{redux_cd_image_copy(buffer.as_ptr(),n,backing[pos..pos+n].as_mut_ptr(),n,source.kind-1)}==0{return None}
                pos+=n;
            }
            if !same(&source.meta,&f.metadata().ok()?){return None}
        } else if op[0]!=2 {return None}
        dest=end;
    }
    if dest!=backing.len(){return None}
    let sectors=result[2]/2352;
    let mut index=Index::new("cd_image"); let mut cursor=0u64;
    while cursor<sectors {
        let mut packet=[0u64;4];
        if unsafe{redux_cd_image_packet(cursor,sectors,packet.as_mut_ptr(),4)}==0{return None}
        let pts=i64::try_from(packet[2]).ok()?;
        index.push(0,usize::try_from(packet[0]).ok()?,usize::try_from(packet[1]).ok()?,pts,pts,i64::try_from(packet[3]).ok()?,true)?;
        cursor=cursor.checked_add(packet[1]/2352)?;
    }
    let duration=unsafe{redux_cd_image_time(sectors)};
    if duration<=0{return None}
    let mut direct=Direct::new(index,vec![Stream {kind:2,codec:"pcm_s16le".into(),sample_rate:44100,channels:2,bits:16,block_align:4,time_base:(1,1_000_000),..Stream::default()}]);
    direct.duration_us=duration;
    let mut result_tracks=Vec::new();
    for row in tracks.chunks_exact(8).take(usize::try_from(result[1]).ok()?){
        let source=sources.get(usize::try_from(row[1]).ok()?)?;
        let rec=records.get(usize::try_from(row[7]).ok()?..)?.get(..12)?;
        let title=if rec[7]>0{slice(b,rec[6],rec[7])?.to_owned()}else{format!("Track {:02}",row[0])};
        let start_us=unsafe{redux_cd_image_time(row[5])}; if start_us<0{return None}
        let mut indexes=Vec::new();
        for r in records.chunks_exact(12).filter(|r|r[0]==3 && r[1]==row[0]){
            let sector=r[3].checked_add(row[6])?; let time_us=unsafe{redux_cd_image_time(sector)}; if time_us<0{return None}
            indexes.push(IndexPoint {number:u8::try_from(r[2]).ok()?,source_sector:r[3],time_us});
        }
        direct.chapters.push((start_us,title.clone()));
        let index00=row[2].checked_sub(1);
        result_tracks.push(Track {number:u8::try_from(row[0]).ok()?,title,source:source.path.clone(),index00,index01:row[3],pregap_sectors:row[4],file_pregap_sectors:index00.map_or(0,|p|row[3]-p),start_us,end_us:duration,indexes});
    }
    for i in 1..result_tracks.len(){result_tracks[i-1].end_us=result_tracks[i].start_us;}
    Some(Image {direct,backing,tracks:result_tracks})
}

struct ReaderSource {file:File,meta:Metadata,kind:u32}
struct WaveReader {
    header:[u8;44], spans:Vec<u64>, sources:Vec<ReaderSource>,
    position:u64, length:u64, scratch:Vec<u8>, swapped:Vec<u8>,
}

impl Read for WaveReader {
    fn read(&mut self,out:&mut [u8])->std::io::Result<usize>{
        use std::io::{Error,ErrorKind};
        if out.is_empty()||self.position>=self.length{return Ok(0)}
        if self.position<44 {
            let start=self.position as usize;
            let n=out.len().min(44-start);
            out[..n].copy_from_slice(&self.header[start..start+n]);
            self.position+=n as u64;
            return Ok(n)
        }
        let mut row=[0u64;4];
        if unsafe{redux_cd_image_span(self.spans.as_ptr(),self.spans.len(),self.position-44,row.as_mut_ptr(),4)}==0 {
            return Err(Error::new(ErrorKind::InvalidData,"invalid CD image span"))
        }
        let n=out.len().min(usize::try_from(row[3]).unwrap_or(usize::MAX)).min(65536);
        if row[0]==2 {out[..n].fill(0); self.position+=n as u64; return Ok(n)}
        if row[0]!=1{return Err(Error::new(ErrorKind::InvalidData,"invalid CD image operation"))}
        let source=self.sources.get_mut(usize::try_from(row[1]).map_err(|_|ErrorKind::InvalidData)?).ok_or_else(||Error::new(ErrorKind::InvalidData,"invalid CD image source"))?;
        if !same(&source.meta,&source.file.metadata()?){return Err(Error::new(ErrorKind::InvalidData,"CD image source changed"))}
        let prefix=if source.kind==2 {(row[2]&1) as usize}else{0};
        let start=row[2]-(prefix as u64);
        let amount=if source.kind==2 {(prefix+n+1)&!1}else{n};
        source.file.seek(SeekFrom::Start(start))?;
        source.file.read_exact(&mut self.scratch[..amount])?;
        if !same(&source.meta,&source.file.metadata()?){return Err(Error::new(ErrorKind::InvalidData,"CD image source changed"))}
        if source.kind==2 {
            if unsafe{redux_cd_image_copy(self.scratch.as_ptr(),amount,self.swapped.as_mut_ptr(),amount,1)}==0{return Err(Error::new(ErrorKind::InvalidData,"invalid PCM sample span"))}
            out[..n].copy_from_slice(&self.swapped[prefix..prefix+n]);
        } else {out[..n].copy_from_slice(&self.scratch[..n]);}
        self.position+=n as u64;
        Ok(n)
    }
}
impl Seek for WaveReader {
    fn seek(&mut self,from:SeekFrom)->std::io::Result<u64>{
        let pos=match from {SeekFrom::Start(p)=>p as i128,SeekFrom::End(p)=>self.length as i128+p as i128,SeekFrom::Current(p)=>self.position as i128+p as i128};
        if !(0..=u64::MAX as i128).contains(&pos){return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput,"invalid CD image seek"))}
        self.position=pos as u64;
        Ok(self.position)
    }
}

/// Construct a seekable virtual PCM WAVE stream and its track chapters without
/// loading the source images into memory. Returns None for non-image CUEs.
pub fn reader(path:&str)->Option<(impl Read+Seek+Send+'static,Vec<crate::decode::Chapter>)>{
    use std::os::windows::fs::OpenOptionsExt;
    let Sheet{text,records,sources}=sheet(path,4294967259)?;
    let b=text.as_bytes();
    let sizes:Vec<u64>=sources.iter().map(|s|s.meta.len()).collect();
    let mut ops=vec![0u64;4*400]; let mut tracks=vec![0u64;8*99]; let mut result=[0u64;3];
    if unsafe{redux_cd_image_reader_plan(records.as_ptr(),records.len(),sizes.as_ptr(),sizes.len(),ops.as_mut_ptr(),ops.len(),tracks.as_mut_ptr(),tracks.len(),result.as_mut_ptr(),3)}==0{return None}
    let mut header=[0u8;44];
    if unsafe{redux_cd_image_wave_header(result[2],header.as_mut_ptr(),header.len())}==0{return None}
    let duration=unsafe{redux_cd_image_reader_time(result[2]/2352)};
    if duration<=0{return None}
    let mut chapters:Vec<crate::decode::Chapter>=Vec::new();
    for row in tracks.chunks_exact(8).take(usize::try_from(result[1]).ok()?){
        let rec=records.get(usize::try_from(row[7]).ok()?..)?.get(..12)?;
        let title=if rec[7]>0{slice(b,rec[6],rec[7])?.to_owned()}else{format!("Track {:02}",row[0])};
        let start=unsafe{redux_cd_image_reader_time(row[5])};
        if start<0{return None}
        if let Some(previous)=chapters.last_mut(){previous.end_ms=start/1000;}
        chapters.push(crate::decode::Chapter{start_ms:start/1000,end_ms:duration/1000,title:Some(title)});
    }
    let mut handles=Vec::new();
    for source in sources {
        let file=std::fs::OpenOptions::new().read(true).share_mode(1).open(&source.path).ok()?;
        if !same(&source.meta,&file.metadata().ok()?){return None}
        handles.push(ReaderSource{file,meta:source.meta,kind:source.kind});
    }
    let mut spans=Vec::new();
    let mut position=0u64;
    for op in ops.chunks_exact(4).take(usize::try_from(result[0]).ok()?){
        if op[3]==0||!(op[0]==1||op[0]==2){return None}
        if op[0]==1 {
            let size=*sizes.get(usize::try_from(op[1]).ok()?)?;
            if op[2].checked_add(op[3])?>size{return None}
        }
        spans.extend_from_slice(&[op[0],op[1],op[2],op[3],position]);
        position=position.checked_add(op[3])?;
    }
    if position!=result[2]{return None}
    let reader=WaveReader{header,spans,sources:handles,position:0,length:result[2].checked_add(44)?,scratch:vec![0;65538],swapped:vec![0;65538]};
    Some((reader,chapters))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn directory(name:&str)->PathBuf {
        let dir=std::env::temp_dir().join(format!("blood-cue-{}-{name}",std::process::id()));
        std::fs::create_dir_all(&dir).unwrap(); dir
    }
    #[test]
    fn unicode_multifile_audio_timeline_and_pcm_backing() {
        let dir=directory("multi");
        let mut a=Vec::new();
        for n in 0..10u8 {for _ in 0..(2352/2){a.extend_from_slice(&[n,n+1]);}}
        let mut b=Vec::new();
        for n in 0..5u8 {for _ in 0..(2352/2){b.extend_from_slice(&[0x80+n,0x10+n]);}}
        std::fs::write(dir.join("音.bin"),&a).unwrap(); std::fs::write(dir.join("second.bin"),&b).unwrap();
        let cue="TITLE \"Album\"\nFILE \"音.bin\" BINARY\n TRACK 01 AUDIO\n TITLE \"夜曲\"\n INDEX 01 00:00:00\n INDEX 02 00:00:02\n TRACK 02 AUDIO\n INDEX 00 00:00:04\n INDEX 01 00:00:06\nFILE \"second.bin\" MOTOROLA\n TRACK 03 AUDIO\n PREGAP 00:00:02\n INDEX 01 00:00:00\n";
        std::fs::write(dir.join("album.cue"),cue).unwrap();
        let img=image(dir.join("album.cue").to_str().unwrap()).unwrap();
        assert_eq!(img.tracks.len(),3);
        assert_eq!(img.tracks[0].title,"夜曲");
        assert_eq!((img.tracks[1].index00,img.tracks[1].index01,img.tracks[1].file_pregap_sectors,img.tracks[1].start_us),(Some(4),6,2,80000));
        assert_eq!((img.tracks[2].pregap_sectors,img.tracks[2].start_us),(2,160000));
        assert_eq!(img.tracks[0].indexes[1].time_us,26666);
        let mut expected=a; expected.extend(vec![0;2352*2]);
        for pair in b.chunks_exact(2){expected.extend_from_slice(&[pair[1],pair[0]]);}
        assert_eq!(img.backing,expected);
        assert_eq!(img.direct.duration_us,226666);
        assert_eq!(img.direct.streams[0].codec,"pcm_s16le");
        assert_eq!(img.direct.chapters.iter().map(|c|c.0).collect::<Vec<_>>(),[0,80000,160000]);
        assert_eq!(img.direct.index.packets.len(),1);
        assert_eq!(img.direct.index.packets[0].size,17*2352);
        let (mut wave,chapters)=reader(dir.join("album.cue").to_str().unwrap()).unwrap();
        let mut bytes=Vec::new(); wave.read_to_end(&mut bytes).unwrap();
        assert_eq!(&bytes[..4],b"RIFF"); assert_eq!(&bytes[8..12],b"WAVE"); assert_eq!(&bytes[44..],img.backing);
        assert_eq!(chapters.iter().map(|c|c.start_ms).collect::<Vec<_>>(),[0,80,160]);
        drop(wave);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn rejects_ordinary_media_cues_and_invalid_image_boundaries() {
        let dir=directory("bad");
        std::fs::write(dir.join("s.bin"),vec![0u8;2352*3]).unwrap();
        let cue=dir.join("bad.cue");
        std::fs::write(&cue,"FILE \"s.wav\" WAVE\nTRACK 01 AUDIO\nINDEX 01 00:00:00\n").unwrap();
        assert!(image(cue.to_str().unwrap()).is_none());
        std::fs::write(&cue,"FILE \"s.bin\" BINARY\nTRACK 01 AUDIO\nINDEX 01 00:00:03\n").unwrap();
        assert!(image(cue.to_str().unwrap()).is_none());
        std::fs::write(&cue,"FILE \"../s.bin\" BINARY\nTRACK 01 AUDIO\nINDEX 01 00:00:00\n").unwrap();
        assert!(image(cue.to_str().unwrap()).is_none());
        assert!(image(r"\\example.invalid\album.cue").is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn one_second_audio_has_gapless_packets_and_timestamps() {
        let dir=directory("timing");
        std::fs::write(dir.join("one.bin"),vec![42u8;75*2352]).unwrap();
        let cue=dir.join("one.cue");
        std::fs::write(&cue,"FILE one.bin BINARY\n TRACK 01 AUDIO\n INDEX 01 00:00:00\n").unwrap();
        let img=image(cue.to_str().unwrap()).unwrap();
        assert_eq!(img.direct.duration_us,1_000_000);
        assert_eq!(img.direct.index.packets.len(),3);
        let p=&img.direct.index.packets;
        assert_eq!((p[0].pts,p[0].duration),(0,426666));
        assert_eq!((p[1].pts,p[1].duration),(426666,426667));
        assert_eq!((p[2].pts,p[2].duration),(853333,146667));
        assert_eq!(p[2].offset+p[2].size,img.backing.len());
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn sparse_full_disc_has_exact_seek_gap_motorola_and_chapters() {
        use std::{ffi::c_void, io::Write, os::windows::{fs::MetadataExt,io::AsRawHandle,ffi::OsStrExt}, ptr};
        unsafe extern "system" {
            fn DeviceIoControl(h:*mut c_void,code:u32,input:*mut c_void,input_len:u32,output:*mut c_void,output_len:u32,bytes:*mut u32,overlapped:*mut c_void)->i32;
            fn GetCompressedFileSizeW(path:*const u16,high:*mut u32)->u32;
        }
        let dir=directory("sparse-large");
        let path=dir.join("large.bin");
        let mut f=std::fs::OpenOptions::new().write(true).create_new(true).open(&path).unwrap();
        let mut returned=0u32;
        assert_ne!(unsafe{DeviceIoControl(f.as_raw_handle() as *mut c_void,0x900c4,ptr::null_mut(),0,ptr::null_mut(),0,&mut returned,ptr::null_mut())},0,"FSCTL_SET_SPARSE failed: {}",std::io::Error::last_os_error());
        let sectors=360000u64;
        let len=sectors*2352;
        assert!(len>800*1024*1024);
        f.set_len(len).unwrap();
        f.seek(SeekFrom::Start(0)).unwrap(); f.write_all(&[1,2,3,4]).unwrap();
        f.seek(SeekFrom::Start(2*2352)).unwrap(); f.write_all(&[5,6,7,8]).unwrap();
        f.seek(SeekFrom::Start(len-4)).unwrap(); f.write_all(&[9,10,11,12]).unwrap();
        drop(f);
        assert_ne!(std::fs::metadata(&path).unwrap().file_attributes()&0x200,0);
        let wide:Vec<u16>=path.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut high=0u32; let low=unsafe{GetCompressedFileSizeW(wide.as_ptr(),&mut high)};
        assert!((((high as u64)<<32)|(low as u64))<1024*1024,"sparse fixture unexpectedly allocated too much disk");
        let mut other=vec![0u8;3*2352]; other[..4].copy_from_slice(&[0x12,0x34,0x56,0x78]);
        std::fs::write(dir.join("motorola.bin"),&other).unwrap();
        let cue=dir.join("full.cue");
        std::fs::write(&cue,"FILE large.bin BINARY\n TRACK 01 AUDIO\n TITLE \"First\"\n INDEX 01 00:00:00\n TRACK 02 AUDIO\n TITLE \"Next\"\n INDEX 00 00:00:01\n INDEX 01 00:00:02\nFILE motorola.bin MOTOROLA\n TRACK 03 AUDIO\n PREGAP 00:00:02\n INDEX 01 00:00:00\n").unwrap();
        assert!(image(cue.to_str().unwrap()).is_none());
        let (mut wave,chapters)=reader(cue.to_str().unwrap()).unwrap();
        assert_eq!(chapters.len(),3);
        assert_eq!((chapters[0].start_ms,chapters[0].end_ms,chapters[0].title.as_deref()),(0,26,Some("First")));
        assert_eq!(chapters[1].start_ms,26);
        assert_eq!(chapters[2].start_ms,((sectors+2)*1000/75) as i64);
        assert_eq!(chapters[2].end_ms,((sectors+5)*1000/75) as i64);
        let mut hdr=[0u8;44]; wave.read_exact(&mut hdr).unwrap();
        assert_eq!(&hdr[..4],b"RIFF"); assert_eq!(u32::from_le_bytes(hdr[40..44].try_into().unwrap()) as u64,(sectors+5)*2352);
        let mut first=[0u8;4]; wave.read_exact(&mut first).unwrap(); assert_eq!(first,[1,2,3,4]);
        wave.seek(SeekFrom::Start(44+2*2352-2)).unwrap(); let mut cross=[0u8;6]; wave.read_exact(&mut cross).unwrap(); assert_eq!(cross,[0,0,5,6,7,8]);
        wave.seek(SeekFrom::Start(44+len-4)).unwrap(); let mut boundary=vec![0xff;4+2*2352+4]; wave.read_exact(&mut boundary).unwrap();
        assert_eq!(&boundary[..4],&[9,10,11,12]); assert!(boundary[4..4+2*2352].iter().all(|b|*b==0)); assert_eq!(&boundary[4+2*2352..],&[0x34,0x12,0x78,0x56]);
        wave.seek(SeekFrom::Start(44+len+2*2352+1)).unwrap(); let mut odd=[0u8;3]; wave.read_exact(&mut odd).unwrap(); assert_eq!(odd,[0x12,0x78,0x56]);
        let end=wave.seek(SeekFrom::End(0)).unwrap(); assert_eq!(end,44+(sectors+5)*2352); assert_eq!(wave.read(&mut first).unwrap(),0);
        wave.seek(SeekFrom::Start(0)).unwrap();
        let mut scan=vec![0u8;65536]; let mut scanned=0u64;
        loop {let n=wave.read(&mut scan).unwrap(); if n==0 {break} scanned+=n as u64;}
        assert_eq!(scanned,end);
        assert!(std::fs::OpenOptions::new().write(true).open(&path).is_err());
        drop(wave); std::fs::remove_dir_all(dir).unwrap();
    }
}
