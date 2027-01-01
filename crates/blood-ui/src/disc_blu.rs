//! MPLS metadata storage and filesystem access; all binary interpretation is in Blood.
use std::{fs, io::Read, path::{Path, PathBuf}};
use super::child;

unsafe extern "C" {
    fn redux_disc_timeline_map(start: u64, end: u64, offset: u64, position: u64) -> u64;
    fn redux_disc_mpls_angles(data: *const u8, len: usize, item: u32) -> u32;
    fn redux_disc_mpls_angle_field(data: *const u8, len: usize, item: u32, angle: u32, field: u32) -> u64;
    fn redux_disc_mpls_track_count(data:*const u8,len:usize,item:u32)->u32;
    fn redux_disc_mpls_track(data:*const u8,len:usize,item:u32,index:u32,field:u32)->u64;
    fn redux_disc_mpls_count(data: *const u8, len: usize) -> u32;
    fn redux_disc_mpls_field(data: *const u8, len: usize, index: u32, field: u32) -> u64;
    fn redux_disc_mpls_mark_count(data: *const u8, len: usize) -> u32;
    fn redux_disc_mpls_mark(data: *const u8, len: usize, index: u32, field: u32) -> u64;
    fn redux_bluray_clpi_language(data: *const u8, len: usize, pid: u32, coding: u32) -> u64;
    fn redux_bluray_clpi_coding(data: *const u8, len: usize, pid: u32) -> u64;
    fn redux_bluray_language_choice(mpls: u64, clpi: u64, stream_type: u32) -> u64;
    fn redux_bluray_mpls_language(data: *const u8, len: usize, item: u32, index: u32) -> u64;
    fn redux_bluray_chapter_tick(start:u64,end:u64,offset:u64,mark:u64,duration:u64)->u64;
    fn redux_bluray_locate(items:*const u64,len:usize,duration:u64,position:u64)->u64;
    fn redux_bluray_angle_path(counts:*const u64,len:usize,item:u64,angle:u64)->u64;
    fn redux_bluray_main_choice(rows:*const u64,len:usize)->u64;
    fn redux_bluray_repeated_item(items:*const u64,len:usize)->u32;
    fn redux_bluray_video_height(data:*const u8,len:usize,item:u32,index:u32)->u64;
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackMap { pub kind:u8, pub pid:u16, pub coding:u8, pub language:Option<String>, pub stream_type:u8 }
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment { pub path: String, pub angles: Vec<String>, pub multi: bool, pub tracks:Vec<TrackMap>, pub in_ticks: u64, pub out_ticks: u64, pub offset_ticks: u64 }
impl Segment {
    /// Resolve a requested angle against that clip's own CLPI. `None` means
    /// the alternate's stream mapping cannot be established safely.
    pub fn tracks_for_angle(&self, angle: usize) -> Option<Vec<TrackMap>> {
        if angle==0 || !self.multi {return Some(self.tracks.clone());}
        let path=Path::new(self.angles.get(angle.checked_sub(1)?)?);
        let clip=path.file_stem()?.to_str()?.parse::<u64>().ok()?;
        let data=clipinfo(path.parent()?,clip)?;
        let mut tracks=self.tracks.clone();
        for track in &mut tracks {
            if track.stream_type!=1 {continue;}
            let coding=unsafe{redux_bluray_clpi_coding(data.as_ptr(),data.len(),u32::from(track.pid))};
            if coding!=u64::from(track.coding) {return None;}
            if track.kind==2 || track.kind==3 {
                track.language=clpi_language(&data,track.pid,track.coding).filter(|s|s!="und");
            }
        }
        Some(tracks)
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Title { pub name: String, pub segments: Vec<Segment>, pub chapters: Vec<u64>, pub duration_ticks: u64 }
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipTarget { pub item:usize, pub path:String, pub clip_ticks:u64, pub relative_ticks:u64 }
impl Title {
    /// Return segment index and clip timestamp for a logical title clock, in 45 kHz ticks.
    pub fn locate(&self, ticks: u64) -> Option<(usize, u64)> {
        let ranges:Vec<u64>=self.segments.iter().flat_map(|s|[s.in_ticks,s.out_ticks,s.offset_ticks]).collect();
        let i=usize::try_from(unsafe{redux_bluray_locate(ranges.as_ptr(),ranges.len(),self.duration_ticks,ticks)}.checked_sub(1)?).ok()?;
        let s = &self.segments[i];
        let mapped = unsafe { redux_disc_timeline_map(s.in_ticks, s.out_ticks, s.offset_ticks, ticks) };
        (mapped != u64::MAX).then_some((i, mapped))
    }
    /// Resolve an exact title tick to a clip and its active authored angle.
    /// Non-angle items are shared, but the requested angle must exist across
    /// every multi-angle item in this title.
    pub fn target(&self, ticks:u64, angle:usize) -> Option<ClipTarget> {
        let (item,clip_ticks)=self.locate(ticks)?;
        let segment=&self.segments[item];
        let counts:Vec<u64>=self.segments.iter().map(|s|if s.multi {s.angles.len() as u64+1}else{0}).collect();
        let chosen=unsafe{redux_bluray_angle_path(counts.as_ptr(),counts.len(),item as u64,angle as u64)};
        if chosen==u64::MAX {return None;}
        let path=if chosen==0 {&segment.path} else {segment.angles.get(usize::try_from(chosen.checked_sub(1)?).ok()?)?};
        Some(ClipTarget{item,path:path.clone(),clip_ticks,relative_ticks:clip_ticks.checked_sub(segment.in_ticks)?})
    }
    pub fn chapter_target(&self, chapter:usize, angle:usize) -> Option<ClipTarget> {
        self.target(*self.chapters.get(chapter)?,angle)
    }
}
fn field(b: &[u8], i: u32, n: u32) -> Option<u64> {
    let v = unsafe { redux_disc_mpls_field(b.as_ptr(), b.len(), i, n) };
    (v != u64::MAX).then_some(v)
}
fn mark(b: &[u8], i: u32, n: u32) -> Option<u64> {
    let v = unsafe { redux_disc_mpls_mark(b.as_ptr(), b.len(), i, n) };
    (v != u64::MAX).then_some(v)
}
// CLPI supplies additional coding metadata, never an independently selectable
// stream: the playlist's STN remains authoritative for PIDs and stream types.
fn clpi_language(data: &[u8], pid: u16, coding: u8) -> Option<String> {
    let value = unsafe { redux_bluray_clpi_language(data.as_ptr(), data.len(), u32::from(pid), u32::from(coding)) };
    if value == u64::MAX { return None; }
    let bytes = [(value >> 16) as u8, (value >> 8) as u8, value as u8];
    bytes.iter().all(u8::is_ascii_alphabetic).then(|| String::from_utf8_lossy(&bytes).to_ascii_lowercase())
}
fn clipinfo(stream: &Path, clip: u64) -> Option<Vec<u8>> {
    let dir = child(stream.parent()?, "CLIPINF")?;
    let path = child(&dir, &format!("{clip:05}.clpi"))?;
    if !path.is_file() || fs::metadata(&path).ok()?.len() > 4 * 1024 * 1024 { return None; }
    let mut bytes = Vec::new();
    fs::File::open(path).ok()?.take(4 * 1024 * 1024 + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() <= 4 * 1024 * 1024).then_some(bytes)
}
fn parse(b: &[u8], stream: &Path, name: String) -> Option<Title> {
    let n = unsafe { redux_disc_mpls_count(b.as_ptr(), b.len()) }.checked_sub(1)?;
    if n == 0 || n > 4096 { return None; }
    let mut segments = Vec::with_capacity(n as usize);
    let mut duration_ticks = 0u64;
    for i in 0..n {
        let clip = field(b, i, 0)?;
        let start = field(b, i, 1)?;
        let end = field(b, i, 2)?;
        let path = child(stream, &format!("{clip:05}.m2ts"))?;
        if !path.is_file() { return None; }
        let count=unsafe{redux_disc_mpls_angles(b.as_ptr(),b.len(),i)};
        if count==0 {return None;}
        let stc=unsafe{redux_disc_mpls_angle_field(b.as_ptr(),b.len(),i,0,1)};
        if stc==u64::MAX {return None;}
        let mut angles=Vec::new();
        for angle in 1..count {
            let number=unsafe{redux_disc_mpls_angle_field(b.as_ptr(),b.len(),i,angle,0)};
            let other_stc=unsafe{redux_disc_mpls_angle_field(b.as_ptr(),b.len(),i,angle,1)};
            if number==u64::MAX || other_stc!=stc {break;}
            let Some(alt)=child(stream,&format!("{number:05}.m2ts")) else {break};
            if !alt.is_file() {break;}
            let Some(alt)=alt.to_str() else {break};
            angles.push(alt.to_owned());
        }
        // A missing/unmatched alternative is not silently represented as the
        // primary clip; preserve this item's authored multi-angle status.
        let multi=field(b,i,3)?!=0;
        let track_count=unsafe{redux_disc_mpls_track_count(b.as_ptr(),b.len(),i)}.checked_sub(1)?;
        let clpi = clipinfo(stream, clip);
        let mut tracks=Vec::new();
        for j in 0..track_count {
            let get=|f|unsafe{redux_disc_mpls_track(b.as_ptr(),b.len(),i,j,f)};
            let kind=u8::try_from(get(0)).ok()?;
            let pid=u16::try_from(get(1)).ok()?;
            let coding=u8::try_from(get(2)).ok()?;
            let stream_type=u8::try_from(get(4)).ok()?;
            let lang=unsafe{redux_bluray_mpls_language(b.as_ptr(),b.len(),i,j)}; if lang==u64::MAX {return None;}
            let clip_lang=if stream_type==1 {clpi.as_deref().and_then(|b| clpi_language(b,pid,coding))} else {None};
            let packed=clip_lang.as_deref().map_or(0,|s|s.as_bytes().iter().fold(0u64,|n,b|(n<<8)|u64::from(*b)));
            let chosen=unsafe{redux_bluray_language_choice(lang,packed,u32::from(stream_type))};
            let bytes=[(chosen>>16) as u8,(chosen>>8) as u8,chosen as u8];
            let language=bytes.iter().all(u8::is_ascii_alphabetic).then(||String::from_utf8_lossy(&bytes).to_ascii_lowercase());
            tracks.push(TrackMap{kind,pid,coding,language,stream_type});
        }
        segments.push(Segment { path: path.to_str()?.to_owned(), angles, multi, tracks, in_ticks: start, out_ticks: end, offset_ticks: duration_ticks });
        duration_ticks = duration_ticks.checked_add(end.checked_sub(start)?)?;
    }
    let count = unsafe { redux_disc_mpls_mark_count(b.as_ptr(), b.len()) }.checked_sub(1)?;
    if count > 65535 { return None; }
    let mut chapters = vec![0];
    for i in 0..count {
        if mark(b, i, 0)? != 1 { continue; }
        let index = usize::try_from(mark(b, i, 1)?).ok()?;
        let s = segments.get(index)?;
        let time = mark(b, i, 2)?;
        let pos=unsafe{redux_bluray_chapter_tick(s.in_ticks,s.out_ticks,s.offset_ticks,time,duration_ticks)};
        if pos==u64::MAX {return None;}
        if pos!=u64::MAX-1 {chapters.push(pos);}
    }
    chapters.sort_unstable(); chapters.dedup();
    Some(Title { name, segments, chapters, duration_ticks })
}
pub fn discover(root: &Path) -> Vec<Title> {
    let bdmv: PathBuf = if child(root, "index.bdmv").is_some() { root.to_owned() }
        else if let Some(dir) = child(root, "BDMV") { dir } else { return vec![] };
    if !child(&bdmv, "index.bdmv").is_some_and(|p| p.is_file()) { return vec![]; }
    let Some(playlist) = child(&bdmv, "PLAYLIST") else { return vec![] };
    let Some(stream) = child(&bdmv, "STREAM") else { return vec![] };
    let Ok(dir) = fs::read_dir(playlist) else { return vec![] };
    let mut files: Vec<_> = dir.filter_map(Result::ok).map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("mpls"))).collect();
    files.sort();
    files.into_iter().filter_map(|p| {
        if fs::metadata(&p).ok()?.len() > 16 * 1024 * 1024 { return None; }
        let data = fs::read(&p).ok()?;
        parse(&data, &stream, p.file_name()?.to_str()?.to_owned())
    }).collect()
}

/// Main-movie policy for already discovered playlists. Individual playlist
/// entries remain available even when they cannot be automatic main choices.
pub(crate) fn main_title(titles:&[Title])->Option<usize> {
    let mut rows=Vec::with_capacity(titles.len().checked_mul(4)?);
    for title in titles {
        let candidate=(|| {
            let stream=Path::new(&title.segments.first()?.path).parent()?;
            let playlist=child(stream.parent()?,"PLAYLIST")?;
            let path=child(&playlist,&title.name)?;
            let mut data=Vec::new();
            fs::File::open(path).ok()?.take(16*1024*1024+1).read_to_end(&mut data).ok()?;
            if data.len()>16*1024*1024 || parse(&data,stream,title.name.clone()).as_ref()!=Some(title) {return None;}
            if title.target(0,0).is_none() || title.segments.iter().any(|s|!Path::new(&s.path).is_file()) {return None;}
            let mut ids=std::collections::HashMap::<String,u64>::new();
            let mut pairs=Vec::with_capacity(title.segments.len()*2);
            for item in &title.segments {
                let key=item.path.to_ascii_lowercase();
                let next=ids.len() as u64+1;
                let id=*ids.entry(key).or_insert(next);
                let count=item.tracks.iter().filter(|t|(1..=3).contains(&t.kind)).count() as u64;
                pairs.extend_from_slice(&[id,count]);
            }
            let repeated=unsafe{redux_bluray_repeated_item(pairs.as_ptr(),pairs.len())};
            let mut height=0u64;
            let mut seen=std::collections::HashSet::<u16>::new();
            for (item,segment) in title.segments.iter().enumerate() {
                for (track,descriptor) in segment.tracks.iter().enumerate() {
                    if seen.insert(descriptor.pid) {
                        height=height.max(unsafe{redux_bluray_video_height(data.as_ptr(),data.len(),item as u32,track as u32)});
                    }
                }
            }
            Some([title.duration_ticks,data.len() as u64,height,u64::from(repeated==0)])
        })();
        rows.extend_from_slice(&candidate.unwrap_or([0;4]));
    }
    usize::try_from(unsafe{redux_bluray_main_choice(rows.as_ptr(),rows.len())}.checked_sub(1)?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    unsafe extern "C" { fn blood_thread_enter() -> i32; fn blood_thread_leave(); }
    fn be16(a: &mut [u8], p: usize, v: u16) { a[p..p+2].copy_from_slice(&v.to_be_bytes()); }
    fn be32(a: &mut [u8], p: usize, v: u32) { a[p..p+4].copy_from_slice(&v.to_be_bytes()); }
    fn fixture() -> Vec<u8> {
        let mut a = vec![0; 146];
        a[..8].copy_from_slice(b"MPLS0200"); be32(&mut a, 8, 20); be32(&mut a, 12, 126);
        be32(&mut a, 20, 102); be16(&mut a, 26, 2);
        for (p, name, start, end) in [(30,b"00001",64_800,109_800),(78,b"00002",109_800,154_800)] {
            be16(&mut a, p, 46); a[p+2..p+7].copy_from_slice(name); a[p+7..p+11].copy_from_slice(b"M2TS");
            be32(&mut a, p+14, start); be32(&mut a, p+18, end);
        }
        be32(&mut a, 126, 16); be16(&mut a, 130, 1);
        a[133] = 1; be16(&mut a, 134, 1); be32(&mut a, 136, 132_300);
        a
    }
    fn clpi() -> Vec<u8> {
        let mut b=vec![0;42]; b[..8].copy_from_slice(b"HDMV0200"); be32(&mut b,12,20);
        be32(&mut b,20,18); b[25]=1; b[32]=1;
        be16(&mut b,34,0x1100); b[36]=5; b[37..42].copy_from_slice(&[0x81,0x31,b'e',b'n',b'g']); b
    }
    fn timeline_item(primary:&[u8;5], alt:Option<&[u8;5]>, start:u32, end:u32)->Vec<u8> {
        let stn=if alt.is_some(){46}else{34};let size=stn+26;let mut x=vec![0;size];
        be16(&mut x,0,(size-2) as u16);x[2..7].copy_from_slice(primary);x[7..11].copy_from_slice(b"M2TS");
        be32(&mut x,14,start);be32(&mut x,18,end);
        if let Some(alt)=alt {x[12]=0x10;x[13]=7;x[34]=2;x[36..41].copy_from_slice(alt);x[41..45].copy_from_slice(b"M2TS");x[45]=7;}
        be16(&mut x,stn,24);x[stn+5]=1;x[stn+16..stn+26].copy_from_slice(&[3,1,0x11,0,5,0x81,0x31,b'u',b'n',b'd']);x
    }
    fn main_movie_fixture(spec:&[(&[u8;5],u32,u8)],padding:usize)->Vec<u8> {
        let items:Vec<Vec<u8>>=spec.iter().map(|(clip,duration,format)| {
            let mut x=vec![0u8;67];be16(&mut x,0,65);x[2..7].copy_from_slice(*clip);x[7..11].copy_from_slice(b"M2TS");
            be32(&mut x,14,45_000);be32(&mut x,18,45_000+duration);
            let stn=34;be16(&mut x,stn,31);x[stn+4]=1;x[stn+5]=1;
            x[stn+16..stn+33].copy_from_slice(&[3,1,0x10,0x11,2,0x02,*format<<4,3,1,0x11,0x00,5,0x81,0x31,b'u',b'n',b'd']);x
        }).collect();
        let mark=30+items.iter().map(Vec::len).sum::<usize>();let mut b=vec![0;mark+6+padding];b[..8].copy_from_slice(b"MPLS0200");
        be32(&mut b,8,20);be32(&mut b,12,mark as u32);be32(&mut b,20,(mark-24) as u32);be16(&mut b,26,items.len() as u16);
        let mut pos=30;for x in &items {b[pos..pos+x.len()].copy_from_slice(x);pos+=x.len();}be32(&mut b,mark,2);b
    }
    #[test]
    #[ignore = "requires REDUX_TEST_FFMPEG for generated synthetic MPEG-TS"]
    fn main_movie_selection_uses_real_parsed_playlists_and_stable_order() {
        use std::process::Command;
        assert_eq!(unsafe { blood_thread_enter() },0);
        let root=PathBuf::from(".cache/blood-bluray-movieobject").join(format!("movie-{}",std::process::id()));
        let bdmv=root.join("BDMV");let stream=bdmv.join("STREAM");let info=bdmv.join("CLIPINF");let list=bdmv.join("PLAYLIST");
        fs::create_dir_all(&stream).unwrap();fs::create_dir_all(&info).unwrap();fs::create_dir_all(&list).unwrap();fs::write(bdmv.join("index.bdmv"),b"synthetic").unwrap();
        let source=stream.join("00001.m2ts");let ffmpeg=std::env::var_os("REDUX_TEST_FFMPEG").expect("absolute FFmpeg path");
        let result=Command::new(ffmpeg).args(["-nostdin","-y","-loglevel","error","-f","lavfi","-i","color=black:size=96x64:rate=10:duration=1","-f","lavfi","-i","anullsrc=r=48000:cl=stereo:d=1","-map","0:v","-map","1:a","-c:v","mpeg2video","-c:a","ac3","-streamid","0:4113","-streamid","1:4352","-mpegts_m2ts_mode","1","-threads","1"]).arg(&source).output().unwrap();
        assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
        for i in 1..=6 {if i!=1 {fs::copy(&source,stream.join(format!("{i:05}.m2ts"))).unwrap();}fs::write(info.join(format!("{i:05}.clpi")),clpi()).unwrap();}
        let cases=[
            ("00001.mpls",main_movie_fixture(&[(b"00001",9_000_000,6),(b"00001",9_000_000,6)],0)),
            ("00002.mpls",main_movie_fixture(&[(b"00002",2_700_000,5)],0)),
            ("00003.mpls",main_movie_fixture(&[(b"00003",4_500_000,6)],0)),
            ("00004.mpls",main_movie_fixture(&[(b"00003",4_500_000,6)],20)),
            ("00005.mpls",main_movie_fixture(&[(b"00005",4_050_000,8)],0)),
            ("00006.mpls",main_movie_fixture(&[(b"00006",9_000_000,5)],0)),
        ];
        for (name,data) in cases {fs::write(list.join(name),data).unwrap();}
        let angle=timeline_item(b"00001",Some(b"00007"),45_000,90_000);
        let mark=30+angle.len();let mut missing_alt=vec![0;mark+6];missing_alt[..8].copy_from_slice(b"MPLS0200");
        be32(&mut missing_alt,8,20);be32(&mut missing_alt,12,mark as u32);be32(&mut missing_alt,20,(mark-24) as u32);be16(&mut missing_alt,26,1);missing_alt[30..mark].copy_from_slice(&angle);be32(&mut missing_alt,mark,2);
        fs::write(list.join("00007.mpls"),missing_alt).unwrap();
        let titles=discover(&root);assert_eq!(titles.len(),7);assert_eq!(titles[0].name,"00001.mpls");
        assert_eq!(titles[4].segments[0].tracks[1].language.as_deref(),Some("eng"));
        assert_eq!(main_title(&titles),Some(4));
        assert_eq!(main_title(&titles[..1]),None); // repeated clip+stream count
        assert_eq!(main_title(&titles[2..4]),Some(1)); // equal duration, larger MPLS
        assert!(titles[6].segments[0].multi && titles[6].segments[0].angles.is_empty());
        assert_eq!(main_title(&titles[6..]),Some(0)); // missing alternate does not invalidate primary
        fs::remove_file(stream.join("00005.m2ts")).unwrap();
        assert_eq!(main_title(&titles),Some(3)); // stale missing primary fails closed
        unsafe { blood_thread_leave() };
    }
    #[test]
    fn parsed_fractional_chapters_choose_authored_item_and_active_angle() {
        assert_eq!(unsafe { blood_thread_enter() },0);
        let root=PathBuf::from(".cache/blood-bluray-chapter-timeline").join(format!("multi-{}",std::process::id()));
        let stream=root.join("STREAM");let info=root.join("CLIPINF");fs::create_dir_all(&stream).unwrap();fs::create_dir_all(&info).unwrap();
        for (i,lang) in [(1,b"eng"),(2,b"fra"),(3,b"jpn")] {
            fs::write(stream.join(format!("{i:05}.m2ts")),b"synthetic").unwrap();
            let mut c=clpi();c[39..42].copy_from_slice(lang);fs::write(info.join(format!("{i:05}.clpi")),c).unwrap();
        }
        let items=[timeline_item(b"00001",None,67_501,112_502),timeline_item(b"00002",Some(b"00003"),180_011,225_014),timeline_item(b"00001",None,67_501,112_502)];
        let mark=30+items.iter().map(Vec::len).sum::<usize>();let mut b=vec![0;mark+48];b[..8].copy_from_slice(b"MPLS0200");
        be32(&mut b,8,20);be32(&mut b,12,mark as u32);be32(&mut b,20,(mark-24) as u32);be16(&mut b,26,3);
        let mut pos=30;for item in &items {b[pos..pos+item.len()].copy_from_slice(item);pos+=item.len();}
        be32(&mut b,mark,44);be16(&mut b,mark+4,3);
        for (n,item,time) in [(0,0,112_502),(1,1,180_056),(2,2,67_501)] {let p=mark+6+n*14;b[p+1]=1;be16(&mut b,p+2,item);be32(&mut b,p+4,time);}
        let t=parse(&b,&stream,"multi.mpls".into()).unwrap();
        assert_eq!(t.duration_ticks,135_005);assert_eq!(t.chapters,vec![0,45_001,45_046,90_004]);
        let boundary=t.chapter_target(1,1).unwrap();assert_eq!(boundary.item,1);assert_eq!(boundary.clip_ticks,180_011);assert_eq!(boundary.relative_ticks,0);assert!(boundary.path.ends_with("00003.m2ts"));
        let inner=t.chapter_target(2,1).unwrap();assert_eq!(inner.item,1);assert_eq!(inner.clip_ticks,180_056);assert_eq!(inner.relative_ticks,45);assert!(inner.path.ends_with("00003.m2ts"));
        let repeated=t.chapter_target(3,1).unwrap();assert_eq!(repeated.item,2);assert_eq!(repeated.clip_ticks,67_501);assert_eq!(repeated.relative_ticks,0);assert!(repeated.path.ends_with("00001.m2ts"));
        assert_eq!(t.segments[1].tracks_for_angle(1).unwrap()[0].language.as_deref(),Some("jpn"));
        assert!(t.chapter_target(4,1).is_none());assert!(t.chapter_target(1,2).is_none());assert!(t.target(t.duration_ticks,0).is_none());
        let mut corrupt=t.clone();corrupt.segments[2].offset_ticks+=1;assert!(corrupt.target(1,0).is_none());
        unsafe { blood_thread_leave() };
    }
    // One trimmed clip with one audio STN record and one entry mark.
    fn language_playlist(stream_type: u8) -> Vec<u8> {
        let mut rec=match stream_type {
            1=>vec![3,1,0x11,0x00],
            2=>vec![5,2,0,1,0x11,0x00],
            3=>vec![4,3,0,0x11,0x00],
            _=>panic!("unsupported test stream type"),
        };
        rec.extend_from_slice(&[5,0x81,0x31,b'u',b'n',b'd']);
        let p=30usize; let stn=p+34; let end=stn+16+rec.len();
        let mut b=vec![0;end+20]; b[..8].copy_from_slice(b"MPLS0200");
        be32(&mut b,8,20);be32(&mut b,12,end as u32);be32(&mut b,20,(end-24) as u32);
        be16(&mut b,26,1);be16(&mut b,p,(end-p-2) as u16);
        b[p+2..p+7].copy_from_slice(b"00001");b[p+7..p+11].copy_from_slice(b"M2TS");
        be32(&mut b,p+14,45_000);be32(&mut b,p+18,90_000);
        be16(&mut b,stn,(14+rec.len()) as u16);b[stn+5]=1;b[stn+16..end].copy_from_slice(&rec);
        be32(&mut b,end,16);be16(&mut b,end+4,1);b[end+7]=1;
        be16(&mut b,end+8,0);be32(&mut b,end+10,50_000);
        b
    }
    #[test]
    fn indexed_playlist_metadata_stays_with_its_authored_branch() {
        assert_eq!(unsafe { blood_thread_enter() },0);
        let root=PathBuf::from(".cache/blood-bdmv-metadata").join(format!("indexed-{}",std::process::id()));
        let bdmv=root.join("BDMV"); let stream=bdmv.join("STREAM"); let info=bdmv.join("CLIPINF");
        fs::create_dir_all(&stream).unwrap();fs::create_dir_all(&info).unwrap();fs::create_dir_all(bdmv.join("PLAYLIST")).unwrap();
        fs::write(bdmv.join("index.bdmv"),b"synthetic").unwrap();
        fs::write(stream.join("00001.m2ts"),b"synthetic").unwrap();
        fs::write(info.join("00001.clpi"),clpi()).unwrap();
        for kind in 1..=3 { fs::write(bdmv.join(format!("PLAYLIST/{kind:05}.mpls")),language_playlist(kind)).unwrap(); }
        let mut unrelated=language_playlist(1);
        let mark=u32::from_be_bytes(unrelated[12..16].try_into().unwrap()) as usize;
        be16(&mut unrelated,mark+8,1); // no such play item
        fs::write(bdmv.join("PLAYLIST/00004.mpls"),unrelated).unwrap();
        let mut text=language_playlist(1);let stn=30+34;
        text[stn+5]=0;text[stn+6]=1;text[stn+21]=0x92;text[stn+22]=1;
        text[stn+23..stn+26].copy_from_slice(b"jpn");
        let mut short_text=text.clone(); short_text[stn+20]=4;
        fs::write(bdmv.join("PLAYLIST/00006.mpls"),short_text).unwrap();
        fs::write(bdmv.join("PLAYLIST/00005.mpls"),text).unwrap();
        let titles=discover(&root); assert_eq!(titles.len(),4);
        assert_eq!(titles[0].segments[0].tracks[0].language.as_deref(),Some("eng"));
        assert_eq!(titles[1].segments[0].tracks[0].language,None);
        assert_eq!(titles[2].segments[0].tracks[0].language,None);
        for (i,t) in titles.iter().take(3).enumerate() {
            assert_eq!(t.segments[0].tracks[0].stream_type,(i+1) as u8);
            assert_eq!(t.chapters,vec![0,5000]);assert_eq!(t.duration_ticks,45_000);
            assert_eq!(t.locate(t.chapters[1]),Some((0,50_000)));
        }
        assert_eq!(titles[3].segments[0].tracks[0].kind,3);
        assert_eq!(titles[3].segments[0].tracks[0].coding,0x92);
        assert_eq!(titles[3].segments[0].tracks[0].language.as_deref(),Some("jpn"));
        unsafe { blood_thread_leave() };
    }
    #[test]
    fn clpi_language_enriches_only_the_matching_playlist_stream() {
        assert_eq!(unsafe { blood_thread_enter() },0);
        let root=PathBuf::from(".cache/blood-bluray-navigation").join(format!("parse-{}",std::process::id()));
        let stream=root.join("STREAM"); let info=root.join("CLIPINF");
        fs::create_dir_all(&stream).unwrap(); fs::create_dir_all(&info).unwrap();
        fs::write(stream.join("00001.m2ts"),b"synthetic").unwrap();
        let mut b=vec![0u8;96]; b[..8].copy_from_slice(b"MPLS0200");be32(&mut b,8,20);be32(&mut b,12,90);
        be32(&mut b,20,66);be16(&mut b,26,1);let p=30;be16(&mut b,p,58);
        b[p+2..p+7].copy_from_slice(b"00001");b[p+7..p+11].copy_from_slice(b"M2TS");
        be32(&mut b,p+14,45_000);be32(&mut b,p+18,90_000);
        let stn=p+34;be16(&mut b,stn,24);b[stn+5]=1;
        b[stn+16..stn+25].copy_from_slice(&[3,1,0x11,0x00,5,0x81,0x31,0,0]);
        // Complete the audio attribute language with one more zero byte.
        b[stn+25]=0; be32(&mut b,90,2);
        let data=clpi(); fs::write(info.join("00001.clpi"),&data).unwrap();
        assert_eq!(clpi_language(&data,0x1100,0x81).as_deref(),Some("eng"));
        assert_eq!(clpi_language(&data,0x1101,0x81),None);
        assert_eq!(clpi_language(&data,0x1100,0x82),None);
        let title=parse(&b,&stream,"test.mpls".into()).unwrap();
        assert_eq!(title.segments[0].tracks.len(),1);
        assert_eq!(title.segments[0].tracks[0].language.as_deref(),Some("eng"));
        // Explicit MPLS metadata wins over a conflicting CLPI description.
        let mut explicit=b.clone(); explicit[stn+23..stn+26].copy_from_slice(b"fra");
        assert_eq!(parse(&explicit,&stream,"explicit.mpls".into()).unwrap().segments[0].tracks[0].language.as_deref(),Some("fra"));
        let mut bad=data.clone(); bad[36]=20;
        fs::write(info.join("00001.clpi"),bad).unwrap();
        assert_eq!(parse(&b,&stream,"test.mpls".into()).unwrap().segments[0].tracks[0].language,None);
        for end in 0..data.len() { assert!(clpi_language(&data[..end],0x1100,0x81).is_none()); }
        unsafe { blood_thread_leave() };
    }
    #[test]
    fn repeated_clip_keeps_each_authored_time_range_and_mark() {
        assert_eq!(unsafe { blood_thread_enter() },0);
        let root=PathBuf::from(".cache/blood-bluray-navigation").join(format!("repeat-{}",std::process::id()));
        let stream=root.join("STREAM"); fs::create_dir_all(&stream).unwrap();
        fs::write(stream.join("00001.m2ts"),b"synthetic").unwrap();
        let mut b=fixture(); b[80..85].copy_from_slice(b"00001");
        let t=parse(&b,&stream,"repeat.mpls".into()).unwrap();
        assert_eq!(t.segments[0].path,t.segments[1].path);
        assert_eq!(t.chapters,vec![0,67_500]);
        assert_eq!(t.locate(44_999),Some((0,109_799)));
        assert_eq!(t.locate(45_000),Some((1,109_800)));
        assert_eq!(t.locate(90_000),None);
        let mut boundary=b.clone();be16(&mut boundary,134,0);be32(&mut boundary,136,109_800);
        let t=parse(&boundary,&stream,"boundary.mpls".into()).unwrap();
        assert_eq!(t.chapters,vec![0,45_000]);
        assert_eq!(t.locate(t.chapters[1]),Some((1,109_800)));
        let mut terminal=b.clone();be32(&mut terminal,136,154_800);
        assert_eq!(parse(&terminal,&stream,"terminal.mpls".into()).unwrap().chapters,vec![0]);
        unsafe { blood_thread_leave() };
    }
    #[test]
    fn angle_paths_require_existing_clips_and_matching_stc() {
        assert_eq!(unsafe { blood_thread_enter() },0);
        let root=PathBuf::from(".cache/blood-bluray-navigation").join(format!("angles-{}",std::process::id()));
        let stream=root.join("STREAM"); fs::create_dir_all(&stream).unwrap();
        fs::write(stream.join("00001.m2ts"),b"synthetic primary").unwrap();
        fs::write(stream.join("00002.m2ts"),b"synthetic alternate").unwrap();
        let mut b=vec![0u8;124]; b[..8].copy_from_slice(b"MPLS0200");be32(&mut b,8,20);be32(&mut b,12,118);
        be32(&mut b,20,94);be16(&mut b,26,1);let p=30;be16(&mut b,p,86);
        b[p+2..p+7].copy_from_slice(b"00001");b[p+7..p+11].copy_from_slice(b"M2TS");
        b[p+12]=0x10;b[p+13]=7;be32(&mut b,p+14,45_000);be32(&mut b,p+18,90_000);
        b[p+34]=2;b[p+36..p+41].copy_from_slice(b"00002");b[p+41..p+45].copy_from_slice(b"M2TS");b[p+45]=7;
        be32(&mut b,118,2);
        let title=parse(&b,&stream,"angle.mpls".into()).unwrap();
        assert!(title.segments[0].multi);
        assert_eq!(title.segments[0].angles.len(),1);
        assert!(title.segments[0].angles[0].ends_with("00002.m2ts"));
        b[p+45]=8;
        assert!(parse(&b,&stream,"mismatch.mpls".into()).unwrap().segments[0].angles.is_empty());
        b[p+45]=7;b[p+36..p+41].copy_from_slice(b"00003");
        assert!(parse(&b,&stream,"missing.mpls".into()).unwrap().segments[0].angles.is_empty());
        unsafe { blood_thread_leave() };
    }
    #[test]
    #[ignore = "requires REDUX_TEST_FFMPEG and REDUX_TEST_FFPROBE"]
    fn generated_multiitem_media_tracks_angles_and_boundaries() {
        use std::process::Command;
        assert_eq!(unsafe { blood_thread_enter() },0);
        let root=PathBuf::from(".cache/blood-bdmv-segments").join(format!("media-{}",std::process::id()));
        let stream=root.join("STREAM");let info=root.join("CLIPINF");
        fs::create_dir_all(&stream).unwrap();fs::create_dir_all(&info).unwrap();
        let ffmpeg=std::env::var_os("REDUX_TEST_FFMPEG").expect("absolute FFmpeg path");
        let ffprobe=std::env::var_os("REDUX_TEST_FFPROBE").expect("absolute ffprobe path");
        for (number,color,lang) in [(1,"black",b"eng"),(2,"blue",b"fra"),(3,"red",b"jpn")] {
            let file=stream.join(format!("{number:05}.m2ts"));
            let video=format!("color={color}:size=96x64:rate=10:duration=2");
            let output=Command::new(&ffmpeg).args(["-nostdin","-y","-loglevel","error","-f","lavfi","-i",&video,"-f","lavfi","-i","anullsrc=r=48000:cl=stereo:d=2","-map","0:v","-map","1:a","-c:v","mpeg2video","-c:a","ac3","-streamid","0:4113","-streamid","1:4352","-mpegts_m2ts_mode","1","-threads","1"]).arg(&file).output().unwrap();
            assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
            let probe=Command::new(&ffprobe).args(["-v","error","-show_entries","stream=codec_name,id","-of","compact"]).arg(&file).output().unwrap();
            assert!(probe.status.success());let text=String::from_utf8(probe.stdout).unwrap();
            assert!(text.contains("codec_name=ac3") && text.contains("id=0x1100"));
            let mut c=clpi();c[39..42].copy_from_slice(lang);
            fs::write(info.join(format!("{number:05}.clpi")),c).unwrap();
        }
        fn item(primary:&[u8;5],alt:Option<&[u8;5]>)->Vec<u8> {
            let stn=if alt.is_some(){46}else{34};let end=stn+26;let mut x=vec![0;end];
            be16(&mut x,0,(end-2) as u16);x[2..7].copy_from_slice(primary);x[7..11].copy_from_slice(b"M2TS");
            be32(&mut x,14,67_500);be32(&mut x,18,112_500);
            if let Some(alt)=alt {x[12]=0x10;x[13]=7;x[34]=2;x[36..41].copy_from_slice(alt);x[41..45].copy_from_slice(b"M2TS");x[45]=7;}
            be16(&mut x,stn,24);x[stn+5]=1;x[stn+16..stn+26].copy_from_slice(&[3,1,0x11,0x00,5,0x81,0x31,b'u',b'n',b'd']);x
        }
        let items=[item(b"00001",None),item(b"00002",Some(b"00003")),item(b"00001",None)];
        let mark=30+items.iter().map(Vec::len).sum::<usize>();let mut m=vec![0;mark+48];
        m[..8].copy_from_slice(b"MPLS0200");be32(&mut m,8,20);be32(&mut m,12,mark as u32);be32(&mut m,20,(mark-24) as u32);be16(&mut m,26,3);
        let mut pos=30;for x in &items {m[pos..pos+x.len()].copy_from_slice(x);pos+=x.len();}
        be32(&mut m,mark,44);be16(&mut m,mark+4,3);
        for (n,idx,time) in [(0,0,112_500),(1,1,90_000),(2,2,112_500)] {
            let at=mark+6+n*14;m[at+1]=1;be16(&mut m,at+2,idx);be32(&mut m,at+4,time);
        }
        let t=parse(&m,&stream,"generated.mpls".into()).unwrap();
        assert_eq!(t.duration_ticks,135_000);assert_eq!(t.chapters,vec![0,45_000,67_500]);
        assert_eq!(t.locate(45_000),Some((1,67_500)));assert_eq!(t.locate(90_000),Some((2,67_500)));
        assert_eq!(t.segments[0].path,t.segments[2].path);
        assert_eq!(t.segments[1].tracks[0].language.as_deref(),Some("fra"));
        assert_eq!(t.segments[1].tracks_for_angle(1).unwrap()[0].language.as_deref(),Some("jpn"));
        assert!(t.segments[1].tracks_for_angle(2).is_none());
        let mut unknown=clpi();unknown[39..42].copy_from_slice(b"und");fs::write(info.join("00003.clpi"),unknown).unwrap();
        assert_eq!(t.segments[1].tracks_for_angle(1).unwrap()[0].language,None);
        let mut mismatch=clpi();mismatch[37]=0x82;fs::write(info.join("00003.clpi"),mismatch).unwrap();
        assert!(t.segments[1].tracks_for_angle(1).is_none());
        unsafe { blood_thread_leave() };
    }
    #[test]
    fn authored_angles_and_stream_table_are_discovered_and_checked() {
        let root=PathBuf::from(".cache/blood-disc-navigation").join(format!("angle-{}",std::process::id()));
        let stream=root.join("STREAM");fs::create_dir_all(&stream).unwrap();
        fs::write(stream.join("00001.m2ts"),b"one").unwrap();fs::write(stream.join("00002.m2ts"),b"two").unwrap();
        let mut b=vec![0u8;124]; b[..8].copy_from_slice(b"MPLS0200");be32(&mut b,8,20);be32(&mut b,12,118);
        be32(&mut b,20,94);be16(&mut b,26,1);let p=30;be16(&mut b,p,86);
        b[p+2..p+7].copy_from_slice(b"00001");b[p+7..p+11].copy_from_slice(b"M2TS");b[p+12]=0x10;b[p+13]=7;
        be32(&mut b,p+14,45_000);be32(&mut b,p+18,90_000);b[p+34]=2;b[p+36..p+41].copy_from_slice(b"00002");b[p+41..p+45].copy_from_slice(b"M2TS");b[p+45]=7;
        let stn=p+46;be16(&mut b,stn,40);b[stn+4]=1;b[stn+5]=1;b[stn+6]=1;
        let records:[u8;26]=[3,1,0x10,0x11,2,0x1b,0x64,3,1,0x11,0x00,5,0x81,0x31,b'e',b'n',b'g',3,1,0x12,0x00,4,0x90,b'f',b'r',b'a'];
        b[stn+16..stn+42].copy_from_slice(&records);be32(&mut b,118,2);
        let t=parse(&b,&stream,"00001.mpls".into()).unwrap();let item=&t.segments[0];
        assert!(item.multi);assert_eq!(item.angles.len(),1);assert!(item.angles[0].ends_with("00002.m2ts"));
        assert_eq!(item.tracks.len(),3);assert_eq!(item.tracks[0].pid,0x1011);assert_eq!(item.tracks[1].pid,0x1100);
        assert_eq!(item.tracks[1].language.as_deref(),Some("eng"));assert_eq!(item.tracks[2].language.as_deref(),Some("fra"));
        let mut bad=b.clone();bad[stn+16]=255;assert!(parse(&bad,&stream,"x".into()).is_none());
        bad=b.clone();bad[p+45]=8;assert!(parse(&bad,&stream,"x".into()).unwrap().segments[0].angles.is_empty());
        bad=b.clone();bad[p+34]=3;assert!(parse(&bad,&stream,"x".into()).is_none());
        for end in 0..b.len() { assert!(parse(&b[..end],&stream,"x".into()).is_none()); }
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn discovery_and_timeline_handle_trimmed_multi_clip_playlist() {
        let root = PathBuf::from(".cache/blood-disc-navigation").join(format!("bluray-{}", std::process::id()));
        let b = root.join("BDMV"); fs::create_dir_all(b.join("PLAYLIST")).unwrap(); fs::create_dir_all(b.join("STREAM")).unwrap();
        fs::write(b.join("index.bdmv"), b"INDX").unwrap();
        fs::write(b.join("PLAYLIST/00001.mpls"), fixture()).unwrap();
        fs::write(b.join("PLAYLIST/00005.mpls"), fixture()).unwrap();
        let media=PathBuf::from(".cache/blood-disc-navigation/media/00001.m2ts");
        if media.is_file() {
            fs::copy(&media,b.join("STREAM/00001.m2ts")).unwrap();
            fs::copy(&media,b.join("STREAM/00002.m2ts")).unwrap();
        } else {
            fs::write(b.join("STREAM/00001.m2ts"), b"clip").unwrap();
            fs::write(b.join("STREAM/00002.m2ts"), b"clip").unwrap();
        }
        let titles = discover(&root); assert_eq!(titles.len(), 2);
        assert_eq!(titles.iter().map(|t|t.name.as_str()).collect::<Vec<_>>(),vec!["00001.mpls","00005.mpls"]);
        let t = &titles[0]; assert_eq!(t.duration_ticks, 90_000); assert_eq!(t.chapters, vec![0,67_500]);
        assert_eq!(t.locate(0), Some((0,64_800))); assert_eq!(t.locate(45_000), Some((1,109_800)));
        assert_eq!(t.locate(90_000), None);
        let mut bad = fixture(); bad[90] = 0x10; assert!(parse(&bad, &b.join("STREAM"), "bad".into()).is_none());
        assert!(parse(&fixture()[..127], &b.join("STREAM"), "short".into()).is_none());
        fs::remove_dir_all(root).unwrap();
    }
}



