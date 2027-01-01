//! Optical-disc source adapter for authored titles and the supported DVD menu VM subset.
use std::{cell::{Cell,RefCell}, ffi::c_void, fs, path::{Path, PathBuf}};


unsafe extern "C" { fn redux_disc_clock_part(start:u64, duration:u64, position:u64)->u64; fn redux_disc_clock_index(ranges:*const u64, len:usize, position:u64)->u64; }
unsafe extern "C" { fn redux_frame_step_authored_video(rows:*const i64,n:usize)->i64; }
unsafe extern "C" { fn redux_frame_step_bluray_times(start:u64,end:u64,offset:u64,out:*mut i64,n:usize)->i32; fn redux_frame_step_bluray_ms(ticks:u64,round_up:u32)->u64; }

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLogicalDrives() -> u32;
    fn GetDriveTypeW(root: *const u16) -> u32;
}


fn child(parent: &Path, name: &str) -> Option<PathBuf> {
    fs::read_dir(parent).ok()?.filter_map(Result::ok)
        .find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(name))
        .map(|e| e.path())
}

pub fn active(source: &str) -> bool {
    if source.is_empty() { return false; }
    if nav::active_source(source) {return true;}
    SESSION.with_borrow(|slot| {
        let Some(s) = slot.as_ref() else { return false; };
        match s.titles.get(s.selected) {
            Some(DiscTitle::Blu(t)) => t.segments.get(s.index).and_then(|item| angle_path(item,s.angle)).is_some_and(|path|path == source),
            Some(DiscTitle::Dvd(t)) => t.files.first().is_some_and(|path| path.to_str() == Some(source)),
            None => false,
        }
    })
}
pub fn is_dvd() -> bool {
    SESSION.with_borrow(|slot| slot.as_ref().is_some_and(|s| matches!(s.titles.get(s.selected),Some(DiscTitle::Dvd(_)))))
}
pub fn in_menu() -> bool { nav::is_active() }
/// Original VMG declared title count, including unavailable entries.
pub fn dvd_declared_title_count() -> Option<usize> { if is_dvd() {menu::declared_count()} else {None} }
pub fn command(p: &mut crate::engine::Player, id: u32) -> bool {
    if id==923 || id==924 {return nav::open(p,id);}
    if (929..=932).contains(&id) {
        let changed = menu::command(id);
        if changed { p.refresh_video(); }
        return changed;
    }
    if id==933 {return nav::activate(p);}
    if id==935 {return nav::resume(p);}
    if (4400..=4699).contains(&id) { return select_chapter(p, (id - 4400) as usize); }
    false
}

#[unsafe(no_mangle)]
pub extern "C" fn mpc_disc_options(folder: *mut c_void, masks: *mut c_void, visit: extern "C" fn(*mut c_void, *const u16, usize)) -> i32 {
    let empty = [0u16];
    let configured = crate::wide(&crate::settings::dvd_path());
    visit(folder, configured.as_ptr(), configured.len() - 1);
    visit(masks, empty.as_ptr(), 0);
    1
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_optical_drives(ctx: *mut c_void, visit: extern "C" fn(*mut c_void, u16, *const u16, usize)) -> i32 {
    let drives = unsafe { GetLogicalDrives() };
    if drives == 0 { return 0; }
    for letter in b'C'..=b'Z' {
        if drives & (1 << (letter - b'A')) == 0 { continue; }
        let root = [letter as u16, b':' as u16, b'\\' as u16, 0];
        if unsafe { GetDriveTypeW(root.as_ptr()) } != 5 { continue; }
        let path = PathBuf::from(format!("{}:\\", letter as char));
        let kind = if child(&path,"VIDEO_TS").and_then(|p|child(&p,"VIDEO_TS.IFO")).is_some() { "DVD-Video" }
            else if child(&path,"BDMV").and_then(|p|child(&p,"index.bdmv")).is_some() { "Blu-ray Disc" }
            else { continue };
        let label: Vec<u16> = format!("{} ({}:)", kind, letter as char).encode_utf16().collect();
        visit(ctx, letter as u16, label.as_ptr(), label.len());
    }
    1
}
/// A normal Open can point at a disc folder or its startup file. Do not
/// expand VOBs into a queue, which would bypass the authored cell order.
pub(crate) fn try_authored(source: &str) -> Option<i32> {
    if source.contains("://") || source.starts_with(r"\\") { return None; }
    let path = std::path::absolute(source).ok()?;
    let marker = |p: &Path| p.file_name().is_some_and(|name| {
        name.eq_ignore_ascii_case("VIDEO_TS.IFO") || name.eq_ignore_ascii_case("index.bdmv")
    });
    let root = if marker(&path) && path.is_file() {
        path.parent()?
    } else if path.is_dir() && ["VIDEO_TS.IFO", "VIDEO_TS/VIDEO_TS.IFO",
        "index.bdmv", "BDMV/index.bdmv"].iter().any(|name| path.join(name).is_file()) {
        &path
    } else { return None; };
    let wide = crate::wide(root.to_str()?);
    Some(i32::from(unsafe { mpc_open_disc(wide.as_ptr(), 0, 0) } == 1))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn mpc_open_disc(source: *const u16, image: i32, drive: u16) -> i32 {
    if image != 0 { return -3; }
    let path = if drive != 0 {
        if !(u16::from(b'C')..=u16::from(b'Z')).contains(&drive) { return -4; }
        let root = [drive, b':' as u16, b'\\' as u16, 0];
        if unsafe { GetDriveTypeW(root.as_ptr()) } != 5 { return -4; }
        PathBuf::from(format!("{}:\\", char::from_u32(drive as u32).unwrap()))
    } else {
        if source.is_null() { return -2; }
        PathBuf::from(unsafe { crate::wide_string(source) })
    };
    let nav_library=nav::discover(&path);
    let declared=menu::read_declared(&path);
    let catalog = dvd::catalog(&path);
    let bluray_titles = bluray::discover(&path);
    let bluray_main = bluray::main_title(&bluray_titles);
    let bluray_count = bluray_titles.len();
    let mut titles: Vec<DiscTitle> = bluray_titles.into_iter().map(DiscTitle::Blu).collect();
    titles.extend(dvd::discover(&path).into_iter().filter(|t| !t.cells.is_empty() && (0..t.cells.len()).all(|i| dvd_ranges(t, i).is_some())).map(DiscTitle::Dvd));
    if titles.is_empty() { return if drive != 0 { -4 } else { -2 }; }
    let selected = titles.iter().enumerate().max_by_key(|(_,t)|match t {
        DiscTitle::Blu(t)=>t.duration_ticks / 45,
        DiscTitle::Dvd(t)=>t.cells.iter().map(|c|c.duration_ms).sum(),
    }).map(|(i,_)|i).unwrap_or(0);
    // Preserve the existing mixed-format and no-eligible-playlist fallback.
    let selected = if titles.len() == bluray_count { bluray_main.unwrap_or(selected) } else { selected };
    crate::with_player(|p| {
        if p.transport.state().load == 1 { return -1; }
        if drive == 0 {
            if let Some(source) = path.to_str().and_then(crate::settings::dvd_source_folder) {
                if let Err(error) = crate::settings::set_dvd_path(source) { crate::set_error(&error); return 0; }
            } else { return -2; }
        }
        let mut catalog=catalog;
        for row in &mut catalog {
            row.session_index=titles.iter().position(|t|matches!(t,DiscTitle::Dvd(d) if d.number==row.number));
        }
        menu::clear_highlight();
        nav::set_library(nav_library);
        menu::set_declared(declared);
        DVD_CATALOG.with_borrow_mut(|slot|*slot=catalog);
        DISC_EPOCH.with(|epoch|epoch.set(epoch.get().wrapping_add(1)));
        SESSION.with_borrow_mut(|slot|*slot=Some(Session {titles,selected,index:0,angle:0}));
        // MPC-BE's bStartMainTitle requests DVD_MENU_Title on normal open.
        if crate::settings::dvd_start_main_title()
            && let Some(started)=nav::first_play(p,dvd_vm::Action::JumpVmgmTitleMenu)
        {
            return i32::from(started);
        }
        if let Some(started)=start_first_play(p,&path) {return i32::from(started)}
        if select_title(p, selected) { 1 } else { 0 }
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_dvd_pointer(hwnd: *mut c_void, x: i32, y: i32, activate: i32) -> i32 {
    let old = menu::highlight();
    if menu::pointer(hwnd,x,y,0)==0 {return 0}
    let changed = old != menu::highlight();
    crate::with_player(|p| {
        if changed { p.refresh_video(); }
        i32::from(activate == 0 || nav::activate(p))
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn mpc_dvd_commands() -> u32 { nav::commands() }

#[path = "dvd_vm.rs"]
pub mod dvd_vm;

#[path = "disc_nav.rs"]
pub mod nav;

#[path = "disc_menu.rs"]
pub mod menu;

#[path = "disc_blu.rs"]
pub mod bluray;


#[path = "disc_dvd.rs"]
pub mod dvd;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Segment {
    pub ranges: Vec<(String, u64, u64)>,
    /// Absolute MPEG clock for Blu-ray. DVD ranges begin at the source start.
    pub start_ms: i64,
    /// Absolute MPEG clock for Blu-ray; -1 when not bounded by a clock.
    pub end_ms: i64,
    /// Authored duration of this logical segment, in milliseconds.
    pub duration_ms: i64,
}
fn bluray_step_segment(item:&bluray::Segment)->Option<(Segment,i64)> {
    let mut times=[0i64;4];
    if unsafe{redux_frame_step_bluray_times(item.in_ticks,item.out_ticks,item.offset_ticks,times.as_mut_ptr(),times.len())}!=1 {return None}
    Some((Segment{ranges:vec![],start_ms:times[0],end_ms:times[1],duration_ms:times[2]},times[3]))
}
#[derive(Clone)]
enum DiscTitle { Blu(bluray::Title), Dvd(dvd::Title) }
#[derive(Clone)]
struct Session { titles: Vec<DiscTitle>, selected: usize, index: usize, angle: usize }
thread_local! { static SESSION: RefCell<Option<Session>> = const { RefCell::new(None) }; static DVD_CATALOG: RefCell<Vec<dvd::TitleInfo>> = const {RefCell::new(Vec::new())}; static DISC_EPOCH: Cell<u64> = const {Cell::new(0)}; }
/// Identity changes on disc reopen or title selection, not on cell transitions.
pub(crate) fn title_key() -> Option<(u64,usize)> {
    if nav::is_active() { return None; }
    SESSION.with_borrow(|s|s.as_ref().map(|s|(DISC_EPOCH.get(),s.selected)))
}

fn title_paths(title: &DiscTitle) -> Option<Vec<String>> { title_paths_angle(title,0) }
fn title_paths_angle(title: &DiscTitle, angle: usize) -> Option<Vec<String>> {
    match title {
        DiscTitle::Blu(t) => t.segments.iter().map(|s|angle_path(s,angle).map(str::to_owned)).collect(),
        DiscTitle::Dvd(t) => Some(vec![t.files.first()?.to_str()?.to_owned(); t.cells.len()]),
    }
}
fn angle_path(s: &bluray::Segment, angle: usize) -> Option<&str> {
    if angle == 0 || !s.multi { Some(&s.path) } else { s.angles.get(angle - 1).map(String::as_str) }
}
fn title_angle_count(t: &DiscTitle) -> usize {
    match t {
        DiscTitle::Blu(t) => t.segments.iter().filter(|s|s.multi).map(|s|1+s.angles.len()).min().unwrap_or(1),
        DiscTitle::Dvd(_) => 1,
    }
}
// Map the authored DVD virtual VOB sectors to bounded ranges of existing files.
fn dvd_ranges(t: &dvd::Title, index: usize) -> Option<Vec<(String,u64,u64)>> {
    let cell = t.cells.get(index)?;
    let mut files = Vec::new(); let mut total = 0u64;
    for path in &t.files {
        let size = fs::metadata(path).ok()?.len();
        if size == 0 || size % 2048 != 0 { return None; }
        let end = total.checked_add(size)?;
        files.push((path.to_str()?.to_owned(),total,end)); total=end;
    }
    let mut ranges=Vec::new();
    for c in std::iter::once(cell) {
        let mut start = c.first_sector.checked_mul(2048)?;
        let end = c.last_sector.checked_add(1)?.checked_mul(2048)?;
        if start >= end || end > total { return None; }
        for (name,lo,hi) in &files {
            let begin = start.max(*lo); let stop=end.min(*hi);
            if begin < stop { ranges.push((name.clone(),begin-*lo,stop-begin)); start=stop; }
            if start == end { break; }
        }
        if start != end { return None; }
    }
    (!ranges.is_empty()).then_some(ranges)
}
/// Snapshot for the currently selected source. Repeated clip paths are resolved by session index.
pub fn segment(path:&str)->Option<Segment> {
    if let Some(segment)=nav::segment(path){return Some(segment)}
    SESSION.with_borrow(|slot| {
        let s=slot.as_ref()?;
        match s.titles.get(s.selected)? {
            DiscTitle::Blu(t) => {
                let item=t.segments.get(s.index)?;
                if angle_path(item,s.angle)? != path { return None; }
                Some(bluray_step_segment(item)?.0)
            }
            DiscTitle::Dvd(t) => {
                if t.files.first()?.to_str()? != path { return None; }
                Some(Segment { ranges:dvd_ranges(t,s.index)?, start_ms:0, end_ms:-1, duration_ms:i64::try_from(t.cells.get(s.index)?.duration_ms).ok()? })
            }
        }
    })
}
/// Advance the session before the player switches to the next playlist entry.
pub fn advance(path:&str)->bool {
    if nav::is_active(){return nav::advance(path)}
    SESSION.with_borrow_mut(|slot| {
        let Some(s)=slot.as_mut() else{return false};
        match s.titles.get(s.selected) {
            Some(DiscTitle::Blu(t)) if t.segments.get(s.index).and_then(|x|angle_path(x,s.angle)).is_some_and(|x|x==path) && s.index+1<t.segments.len() => { s.index+=1; true },
            Some(DiscTitle::Dvd(t)) if t.files.first().is_some_and(|p|p.to_str()==Some(path)) && s.index+1<t.cells.len() => { s.index+=1; true },
            _ => false,
        }
    })
}
/// Stable title/chapter snapshot; chapter times are logical title milliseconds.
pub fn titles() -> Vec<(String,Vec<u64>)> {
    SESSION.with_borrow(|slot| slot.as_ref().map(|s| s.titles.iter().map(|t| match t {
        DiscTitle::Blu(t)=>(t.name.clone(), t.chapters.iter().map(|x|x/45).collect()),
        DiscTitle::Dvd(t)=>(format!("Title set {} title {}",t.set,t.number),t.chapters.clone()),
    }).collect()).unwrap_or_default())
}
/// Select a title by zero-based index. Loading remains on the player thread.
pub fn select_title(p:&mut crate::engine::Player, index:usize)->bool {
    let pre=SESSION.with_borrow(|slot| {
        let s=slot.as_ref()?;
        match s.titles.get(index)? {
            DiscTitle::Dvd(t)=>Some(title_action(t,dvd_vm::Phase::Pre)),
            DiscTitle::Blu(_)=>Some(Some(dvd_vm::Action::Continue)),
        }
    }).flatten();
    let Some(pre)=pre else{return false};
    if pre!=dvd_vm::Action::Continue {return nav::title_action(p,index,pre)}
    let paths=SESSION.with_borrow(|slot|slot.as_ref().and_then(|s|s.titles.get(index)).and_then(title_paths));
    let Some(paths)=paths else{return false};
    if !p.playlist.open(&paths){return false}
    nav::leave();
    SESSION.with_borrow_mut(|slot|if let Some(s)=slot {s.selected=index;s.index=0;s.angle=0});
    if p.load_current(0){p.disc_ab_on_seek(0);true}else{SESSION.with_borrow_mut(|slot|*slot=None);false}
}


/// Select a zero-based chapter, starting DVD input at its authored cell boundary.
pub fn select_chapter(p:&mut crate::engine::Player, chapter:usize)->bool {
    if nav::is_active() {return current_title().is_some_and(|title|select_title_chapter(p,title,chapter));}
    let dest=SESSION.with_borrow(|slot| {
        let s=slot.as_ref()?;
        match s.titles.get(s.selected)? {
            DiscTitle::Blu(t) => {
                let target=t.chapter_target(chapter,s.angle)?;
                Some((target.item,target.item,i64::try_from(target.relative_ticks/45).ok()?))
            },
            DiscTitle::Dvd(t) => { let time=*t.chapters.get(chapter)?; let index=t.cells.iter().position(|c|c.start_ms==time)?; dvd_ranges(t,index)?; Some((index,index,0)) }
        }
    });
    let Some((session_index,playlist_index,relative_ms))=dest else{return false};
    let Some(id)=p.playlist.entries().get(playlist_index).map(|e|e.id) else{return false};
    if !p.playlist.play(id){return false}
    SESSION.with_borrow_mut(|slot|if let Some(s)=slot{s.index=session_index});
    let target=timeline_offset_ms().and_then(|v|i64::try_from(v).ok()).and_then(|v|v.checked_add(relative_ms));
    let ok=p.load_current(relative_ms);
    if ok && let Some(target)=target {p.disc_ab_on_seek(target);}
    ok
}
/// Logical title offset for the selected segment or DVD chapter.
pub fn timeline_offset_ms()->Option<u64> {
    SESSION.with_borrow(|slot| {
        let s=slot.as_ref()?;
        match s.titles.get(s.selected)? {
            DiscTitle::Blu(t)=>{let value=unsafe{redux_frame_step_bluray_ms(t.segments.get(s.index)?.offset_ticks,0)};(value!=u64::MAX).then_some(value)},
            DiscTitle::Dvd(t)=>t.cells.get(s.index).map(|c| c.start_ms),
        }
    })
}
/// Forget disc context when switching to an unrelated source. Do not call from
/// Player::close during a disc segment transition or a title/chapter switch.
pub fn clear() { SESSION.with_borrow_mut(|s| *s=None); DVD_CATALOG.with_borrow_mut(Vec::clear); menu::clear(); nav::clear(); }

#[cfg(test)]
mod range_tests {
    use super::*;
    #[test]
    fn dvd_cell_ranges_cross_vob_boundaries_and_reject_truncation() {
        let base=PathBuf::from(".cache/blood-disc-navigation").join(format!("ranges-{}",std::process::id()));
        fs::create_dir_all(&base).unwrap();
        let a=base.join("one.vob"); let b=base.join("two.vob");
        fs::write(&a,vec![0u8;4096]).unwrap(); fs::write(&b,vec![0u8;4096]).unwrap();
        let title=dvd::Title { pgc:1, tracks:vec![], set:1,number:1,chapters:vec![0,1000],files:vec![a.clone(),b.clone()],cells:vec![dvd::Cell {first_sector:1,last_sector:2,start_ms:0,duration_ms:1000},dvd::Cell {first_sector:3,last_sector:3,start_ms:1000,duration_ms:1000}] };
        let ranges=dvd_ranges(&title,0).unwrap();
        assert_eq!(ranges,vec![(a.to_str().unwrap().to_owned(),2048,2048),(b.to_str().unwrap().to_owned(),0,2048)]);
        assert_eq!(dvd_ranges(&title,1).unwrap(),vec![(b.to_str().unwrap().to_owned(),2048,2048)]);
        let mut bad=title; bad.cells[0].last_sector=4; assert!(dvd_ranges(&bad,0).is_none());
        fs::remove_dir_all(base).unwrap();
    }
}



pub fn current_title() -> Option<usize> { SESSION.with_borrow(|s| s.as_ref().map(|s|s.selected)) }

#[cfg(test)]
mod session_tests {
    use super::*;
    #[test]
    fn repeated_bluray_clip_uses_current_item_not_the_path_alone() {
        let title=bluray::Title {name:"00001.mpls".into(),duration_ticks:90_000,chapters:vec![0,45_000],segments:vec![
            bluray::Segment{path:"same.m2ts".into(),angles:vec![],multi:false,tracks:vec![],in_ticks:45_000,out_ticks:90_000,offset_ticks:0},
            bluray::Segment{path:"same.m2ts".into(),angles:vec![],multi:false,tracks:vec![],in_ticks:135_000,out_ticks:180_000,offset_ticks:45_000},
        ]};
        SESSION.with_borrow_mut(|s|*s=Some(Session{titles:vec![DiscTitle::Blu(title)],selected:0,index:0,angle:0}));
        assert_eq!(segment("same.m2ts").unwrap().start_ms,1000);
        assert!(!advance("other.m2ts")); assert!(advance("same.m2ts"));
        assert_eq!(segment("same.m2ts").unwrap().start_ms,3000);
        assert!(!advance("same.m2ts"));
        assert!(!is_dvd()); assert!(active("same.m2ts")); assert!(!active("other.m2ts"));
        assert!(can_select_chapter(0)); assert!(can_select_chapter(1)); assert!(!can_select_chapter(2));
        clear(); assert!(segment("same.m2ts").is_none());
        let dvd=dvd::Title {pgc:1,tracks:vec![],set:1,number:1,chapters:vec![0],cells:vec![],files:vec![PathBuf::from("missing.vob")]};
        SESSION.with_borrow_mut(|s|*s=Some(Session{titles:vec![DiscTitle::Dvd(dvd)],selected:0,index:0,angle:0}));
        assert!(is_dvd()); assert!(active("missing.vob"));
        clear(); assert!(!is_dvd());
    }
}






/// Check a chapter in the current title without changing player state.
pub fn can_select_chapter(chapter: usize) -> bool {
    SESSION.with_borrow(|slot| {
        let Some(s) = slot.as_ref() else { return false; };
        match s.titles.get(s.selected) {
            Some(DiscTitle::Blu(t)) => t.chapters.get(chapter).is_some_and(|time| t.locate(*time).is_some()),
            Some(DiscTitle::Dvd(t)) => t.chapters.get(chapter).and_then(|time| t.cells.iter().position(|c|c.start_ms==*time)).is_some_and(|i|dvd_ranges(t,i).is_some()),
            None => false,
        }
    })
}

/// Start a chapter of another title with one load. Invalid destinations do not
/// change the session or playlist; both indices are zero based.
pub fn select_title_chapter(p: &mut crate::engine::Player, title: usize, chapter: usize) -> bool {
    // A chapter jump into another title enters its PGC; same-title seeks and
    // menu resume paths must not re-run the title's precommands.
    if current_title()!=Some(title) {
        let pre=SESSION.with_borrow(|slot| {
            let s=slot.as_ref()?;
            match s.titles.get(title)? {
                DiscTitle::Dvd(t)=>{let time=*t.chapters.get(chapter)?;let cell=t.cells.iter().position(|c|c.start_ms==time)?;dvd_ranges(t,cell)?;title_action(t,dvd_vm::Phase::Pre)},
                DiscTitle::Blu(t)=>{t.chapters.get(chapter)?;Some(dvd_vm::Action::Continue)},
            }
        });
        let Some(pre)=pre else{return false};
        if pre!=dvd_vm::Action::Continue {return nav::title_action(p,title,pre)}
    }
    let target = SESSION.with_borrow(|slot| {
        let s = slot.as_ref()?;
        let t = s.titles.get(title)?;
        let angle = if s.selected == title { s.angle } else { 0 };
        let paths = title_paths_angle(t, angle)?;
        let (session_index, playlist_index, start) = match t {
            DiscTitle::Blu(t) => {
                let target = t.chapter_target(chapter, angle)?;
                (target.item, target.item, i64::try_from(target.relative_ticks / 45).ok()?)
            }
            DiscTitle::Dvd(t) => { let time=*t.chapters.get(chapter)?; let index=t.cells.iter().position(|c|c.start_ms==time)?; dvd_ranges(t,index)?; (index, index, 0) }
        };
        Some((paths, session_index, playlist_index, start, angle))
    });
    let Some((paths, session_index, playlist_index, start, angle)) = target else { return false };
    if !p.playlist.open(&paths) { return false; }
    let Some(id) = p.playlist.entries().get(playlist_index).map(|e| e.id) else { return false };
    if !p.playlist.play(id) { return false; }
    nav::leave();
    SESSION.with_borrow_mut(|slot| if let Some(s) = slot { s.selected = title; s.index = session_index; s.angle = angle; });
    let target=timeline_offset_ms().and_then(|v|i64::try_from(v).ok()).and_then(|v|v.checked_add(start));
    if p.load_current(start) { if let Some(target)=target {p.disc_ab_on_seek(target);} true } else { clear(); false }
}


/// A title-relative destination resolves to one playlist item and an offset
/// inside its independently decoded segment. Exact title end is excluded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TitleLocation { pub index: usize, pub local_ms: i64 }

fn locate_in_title(title: &DiscTitle, time_ms: u64) -> Option<TitleLocation> {
    let (position, ranges): (u64, Vec<u64>) = match title {
        DiscTitle::Blu(t) => {
            let mut pairs=Vec::with_capacity(t.segments.len().checked_mul(2)?);
            for s in &t.segments { pairs.push(s.offset_ticks); pairs.push(s.out_ticks.checked_sub(s.in_ticks)?); }
            (time_ms.checked_mul(45)?,pairs)
        },
        DiscTitle::Dvd(t) => (time_ms,t.cells.iter().flat_map(|c|[c.start_ms,c.duration_ms]).collect()),
    };
    let selected=unsafe{redux_disc_clock_index(ranges.as_ptr(),ranges.len(),position)};
    let index=usize::try_from(selected.checked_sub(1)?).ok()?;
    let local=unsafe{redux_disc_clock_part(*ranges.get(index*2)?,*ranges.get(index*2+1)?,position)};
    if local==u64::MAX {return None;}
    Some(TitleLocation{index,local_ms:i64::try_from(if matches!(title,DiscTitle::Blu(_)) {local/45} else {local}).ok()?})
}
/// Resolve a title-clock seek without modifying the player.
pub fn locate_title(time_ms: i64) -> Option<TitleLocation> {
    let time_ms=u64::try_from(time_ms).ok()?;
    SESSION.with_borrow(|slot| {
        let s=slot.as_ref()?;
        locate_in_title(s.titles.get(s.selected)?,time_ms)
    })
}
/// Total authored length; Blu-ray ticks are rounded up to the next millisecond.
pub fn title_duration_ms() -> Option<u64> {
    SESSION.with_borrow(|slot| {
        let s=slot.as_ref()?;
        match s.titles.get(s.selected)? {
            DiscTitle::Blu(t)=>{let value=unsafe{redux_frame_step_bluray_ms(t.duration_ticks,1)};(value!=u64::MAX).then_some(value)},
            DiscTitle::Dvd(t)=>{let c=t.cells.last()?;c.start_ms.checked_add(c.duration_ms)}
        }
    })
}
/// Perform a title-clock seek using exactly one player load. The caller should
/// preserve paused state and discard stale frames as with any other seek.
pub fn seek_title(p: &mut crate::engine::Player, time_ms: i64) -> bool {
    if nav::is_active() {return current_title().is_some_and(|title|select_title_time(p,title,time_ms));}
    let Some(location)=locate_title(time_ms) else{return false};
    if SESSION.with_borrow(|slot|slot.as_ref().is_some_and(|s|s.index==location.index)) &&
            p.transport.state().load==2 && active(&p.source) {
        let ok=p.transport.seek(location.local_ms,p.now());
        if ok {p.disc_ab_on_seek(time_ms);p.sync_transport();}
        return ok;
    }
    let Some(id)=p.playlist.entries().get(location.index).map(|entry|entry.id) else{return false};
    if !p.playlist.play(id){return false}
    SESSION.with_borrow_mut(|slot|if let Some(s)=slot{s.index=location.index});
    let ok=p.load_current(location.local_ms);
    if ok {p.disc_ab_on_seek(time_ms);}
    ok
}



#[cfg(test)]
mod clock_tests {
    use super::*;
    fn dvd_title() -> dvd::Title {
        dvd::Title{pgc:1,tracks:vec![],set:1,number:1,chapters:vec![0,2000],files:vec![PathBuf::from("repeat.vob")],cells:vec![
            dvd::Cell{first_sector:0,last_sector:1,start_ms:0,duration_ms:1000},
            dvd::Cell{first_sector:2,last_sector:3,start_ms:1000,duration_ms:1000},
            dvd::Cell{first_sector:4,last_sector:5,start_ms:2000,duration_ms:500},
        ]}
    }
    #[test]
    fn title_clock_maps_boundaries_for_dvd_cells_and_repeated_m2ts() {
        let dvd=DiscTitle::Dvd(dvd_title());
        assert_eq!(locate_in_title(&dvd,999),Some(TitleLocation{index:0,local_ms:999}));
        assert_eq!(locate_in_title(&dvd,1000),Some(TitleLocation{index:1,local_ms:0}));
        assert_eq!(locate_in_title(&dvd,2499),Some(TitleLocation{index:2,local_ms:499}));
        assert_eq!(locate_in_title(&dvd,2500),None);
        let bluray=DiscTitle::Blu(bluray::Title{name:"t".into(),chapters:vec![0],duration_ticks:90_000,segments:vec![
            bluray::Segment{path:"x.m2ts".into(),angles:vec![],multi:false,tracks:vec![],in_ticks:64_800,out_ticks:109_800,offset_ticks:0},
            bluray::Segment{path:"x.m2ts".into(),angles:vec![],multi:false,tracks:vec![],in_ticks:109_800,out_ticks:154_800,offset_ticks:45_000},
        ]});
        assert_eq!(locate_in_title(&bluray,999),Some(TitleLocation{index:0,local_ms:999}));
        assert_eq!(locate_in_title(&bluray,1000),Some(TitleLocation{index:1,local_ms:0}));
        assert_eq!(locate_in_title(&bluray,2000),None);
        assert_eq!(locate_in_title(&bluray,u64::MAX),None);
        SESSION.with_borrow_mut(|s|*s=Some(Session{titles:vec![dvd],selected:0,index:0,angle:0}));
        assert_eq!(title_duration_ms(),Some(2500)); assert_eq!(timeline_offset_ms(),Some(0));
        assert_eq!(title_paths(&SESSION.with_borrow(|s|s.as_ref().unwrap().titles[0].clone())).unwrap().len(),3);
        assert!(advance("repeat.vob")); assert_eq!(timeline_offset_ms(),Some(1000));
        assert!(advance("repeat.vob")); assert_eq!(timeline_offset_ms(),Some(2000));
        assert!(!advance("repeat.vob")); assert!(locate_title(-1).is_none()); clear();
    }
}


/// Zero-based selected angle and number of safely selectable authored angles.
pub fn angles() -> Option<(usize,usize)> {
    SESSION.with_borrow(|slot| {let s=slot.as_ref()?;Some((s.angle,title_angle_count(s.titles.get(s.selected)?)))})
}
/// Switch a Blu-ray angle at a title-relative timestamp. This replaces the title
/// playlist once and restarts its decoder; the engine preserves pause and speed.
pub fn select_angle(p: &mut crate::engine::Player, angle: usize, title_ms: i64) -> bool {
    let target=SESSION.with_borrow(|slot| {
        let s=slot.as_ref()?; let title=s.titles.get(s.selected)?;
        if !matches!(title,DiscTitle::Blu(_)) || angle>=title_angle_count(title) {return None;}
        let location=locate_in_title(title,u64::try_from(title_ms).ok()?)?;
        Some((title_paths_angle(title,angle)?,location))
    });
    let Some((paths,location))=target else{return false};
    if !p.playlist.open(&paths){return false;}
    let Some(id)=p.playlist.entries().get(location.index).map(|e|e.id) else {return false};
    if !p.playlist.play(id){return false;}
    SESSION.with_borrow_mut(|slot|if let Some(s)=slot{s.angle=angle;s.index=location.index});
    if p.load_current(location.local_ms){true}else{clear();false}
}



/// Authored stream declarations for the current item. IDs are not decoder
/// stream indices: Blu-ray PIDs and DVD PGC physical stream numbers need an
/// explicit demuxer mapping before they can be selected.
#[derive(Clone,Debug,PartialEq,Eq)]
pub enum AuthoredTrack {
    BluRay(bluray::TrackMap),
    Dvd(dvd::TrackMap),
}
pub fn authored_tracks() -> Vec<AuthoredTrack> {
    SESSION.with_borrow(|slot| {
        let Some(s)=slot.as_ref() else {return vec![]};
        match s.titles.get(s.selected) {
            Some(DiscTitle::Blu(t))=>t.segments.get(s.index).and_then(|x|x.tracks_for_angle(s.angle)).map(|tracks|tracks.into_iter().map(AuthoredTrack::BluRay).collect()).unwrap_or_default(),
            Some(DiscTitle::Dvd(t))=>t.tracks.iter().cloned().map(AuthoredTrack::Dvd).collect(),
            None=>vec![],
        }
    })
}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct TitleChoice { pub index:usize, pub label:String, pub authored_dvd_number:Option<u32>, pub chapter_count:usize, pub angle_count:usize }
/// Available choices use stable session indices; DVD numbers retain their
/// original VMG numbers even when unsupported earlier titles are skipped.
pub fn title_choices() -> Vec<TitleChoice> {
    SESSION.with_borrow(|slot| {
        let Some(s)=slot.as_ref() else {return vec![]};
        s.titles.iter().enumerate().map(|(index,t)|match t {
            DiscTitle::Blu(b)=>TitleChoice{index,label:b.name.clone(),authored_dvd_number:None,chapter_count:b.chapters.len(),angle_count:title_angle_count(t)},
            DiscTitle::Dvd(d)=>TitleChoice{index,label:format!("Title {}",d.number),authored_dvd_number:Some(d.number),chapter_count:d.chapters.len(),angle_count:1},
        }).collect()
    })
}

#[cfg(test)]
mod authored_navigation_tests {
    use super::*;
    #[test]
    fn title_choices_keep_numbering_and_angles_use_real_authored_paths() {
        let first=bluray::Segment {path:"a.m2ts".into(),angles:vec!["b.m2ts".into()],multi:true,tracks:vec![],in_ticks:0,out_ticks:45_000,offset_ticks:0};
        let shared=bluray::Segment {path:"shared.m2ts".into(),angles:vec![],multi:false,tracks:vec![],in_ticks:0,out_ticks:45_000,offset_ticks:45_000};
        let title=DiscTitle::Blu(bluray::Title{name:"00008.mpls".into(),segments:vec![first,shared],chapters:vec![0,45_000],duration_ticks:90_000});
        assert_eq!(title_angle_count(&title),2);
        assert_eq!(title_paths_angle(&title,1).unwrap(),vec!["b.m2ts","shared.m2ts"]);
        assert!(title_paths_angle(&title,2).is_none());
        let dvd=DiscTitle::Dvd(dvd::Title{pgc:1,tracks:vec![],set:2,number:7,chapters:vec![0],cells:vec![],files:vec![]});
        SESSION.with_borrow_mut(|s|*s=Some(Session{titles:vec![title,dvd],selected:0,index:0,angle:1}));
        assert_eq!(angles(),Some((1,2)));assert!(active("b.m2ts"));assert!(!active("a.m2ts"));
        assert_eq!(segment("b.m2ts").unwrap().start_ms,0);assert!(advance("b.m2ts"));assert!(active("shared.m2ts"));
        let choices=title_choices();assert_eq!(choices[0].label,"00008.mpls");assert_eq!(choices[1].authored_dvd_number,Some(7));
        assert_eq!(choices[0].angle_count,2);assert_eq!(choices[0].chapter_count,2);clear();
    }
}

/// Complete VMG declarations for the open DVD. A missing session_index means
/// this implementation cannot open that title; expose it disabled in the UI.
pub fn dvd_title_catalog() -> Vec<dvd::TitleInfo> { if SESSION.with_borrow(|s|s.is_none()) {return vec![];} DVD_CATALOG.with_borrow(Clone::clone) }

/// Select a supported DVD title by its original one-based VMG number.
pub fn select_dvd_title(p:&mut crate::engine::Player, number:u32)->bool {
    let index=DVD_CATALOG.with_borrow(|catalog|catalog.iter().find(|row|row.number==number).and_then(|row|row.session_index));
    index.is_some_and(|index|select_title(p,index))
}
/// Select an available playlist by its MPLS filename (not its sorted ordinal).
pub fn select_bluray_playlist(p:&mut crate::engine::Player, name:&str)->bool {
    let index=SESSION.with_borrow(|slot|slot.as_ref()?.titles.iter().position(|t|matches!(t,DiscTitle::Blu(b) if b.name.eq_ignore_ascii_case(name))));
    index.is_some_and(|index|select_title(p,index))
}


/// Authored VTS language for a PGC logical audio (1) or subpicture (2) track.
pub fn dvd_track_language(kind:u32,logical:u32)->Option<String> {
    SESSION.with_borrow(|slot| {let s=slot.as_ref()?;let DiscTitle::Dvd(t)=s.titles.get(s.selected)? else{return None};t.tracks.iter().find(|t|t.kind==kind && t.logical==logical)?.language.clone()})
}
/// Raw three-bit DVD VTS audio coding mode for a zero-based PGC logical track.
pub fn dvd_audio_coding(logical:u32)->Option<u32> {
    SESSION.with_borrow(|slot| {let s=slot.as_ref()?;let DiscTitle::Dvd(t)=s.titles.get(s.selected)? else{return None};t.tracks.iter().find(|t|t.kind==1 && t.logical==logical)?.coding})
}

/// Call with the presented menu cell's segment-relative position in ms.
pub fn present_menu(p:&mut crate::engine::Player,timestamp_ms:i64)->bool {nav::present_menu(p,timestamp_ms)}

/// Start an existing title at a title-relative offset with one decoder load.
pub fn select_title_time(p:&mut crate::engine::Player,title:usize,time_ms:i64)->bool {
    let target=SESSION.with_borrow(|slot|{
        let s=slot.as_ref()?;let t=s.titles.get(title)?;
        let location=locate_in_title(t,u64::try_from(time_ms).ok()?)?;
        let angle=if s.selected==title {s.angle} else {0};
        Some((title_paths_angle(t,angle)?,location,angle))
    });
    let Some((paths,location,angle))=target else{return false};
    if !p.playlist.open(&paths){return false}
    let Some(id)=p.playlist.entries().get(location.index).map(|e|e.id) else{return false};
    if !p.playlist.play(id){return false}
    nav::leave();
    SESSION.with_borrow_mut(|slot|if let Some(s)=slot{s.selected=title;s.index=location.index;s.angle=angle});
    if p.load_current(location.local_ms){p.disc_ab_on_seek(time_ms);true}else{clear();false}
}

/// IFO and 1-based PGC for the active title, excluding menu playback.
pub fn current_title_pgc()->Option<(PathBuf,u32)> {
    if nav::is_active(){return None}
    SESSION.with_borrow(|slot|{
        let s=slot.as_ref()?;let DiscTitle::Dvd(t)=s.titles.get(s.selected)? else{return None};
        Some((t.files.first()?.parent()?.join(format!("VTS_{:02}_0.IFO",t.set)),t.pgc))
    })
}

/// Snapshot selected-angle title ranges and the authored video identity on
/// the session thread. Decoder stream indices are resolved on the worker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepSnapshot {
    pub title:usize, pub index:usize, pub angle:usize,
    pub segments:Vec<crate::frame_step::DiscStepSegment>,
}
pub fn step_snapshot(path:&str, selected_id:i32, selected_stream:i32)->Option<StepSnapshot> {
    if nav::is_active() || segment(path).is_none() || selected_id<0 || selected_stream<0 {return None}
    SESSION.with_borrow(|slot| {
        let s=slot.as_ref()?;let title=s.titles.get(s.selected)?;
        let count=match title {DiscTitle::Blu(t)=>t.segments.len(),DiscTitle::Dvd(t)=>t.cells.len()};
        if count==0 || count>32 || s.index>=count {return None}
        let mut segments=Vec::with_capacity(count);
        for i in 0..count {
            let (source,segment,title_start_ms,video_id)=match title {
                DiscTitle::Blu(t)=>{
                    let clip=t.segments.get(i)?;
                    let rows=clip.tracks_for_angle(s.angle)?;
                    let fields:Vec<i64>=rows.iter().flat_map(|r|[i64::from(r.kind),i64::from(r.stream_type),i64::from(r.pid)]).collect();
                    let id=i32::try_from(unsafe{redux_frame_step_authored_video(fields.as_ptr(),fields.len())}).ok()?;
                    if id<0 {return None}
                    let (segment,title_start_ms)=bluray_step_segment(clip)?;
                    (angle_path(clip,s.angle)?.to_owned(),segment,title_start_ms,id)
                },
                DiscTitle::Dvd(t)=>{
                    let cell=t.cells.get(i)?;
                    (t.files.first()?.to_str()?.to_owned(),Segment{ranges:dvd_ranges(t,i)?,start_ms:0,end_ms:-1,duration_ms:i64::try_from(cell.duration_ms).ok()?},i64::try_from(cell.start_ms).ok()?,selected_id)
                },
            };
            if i==s.index && video_id!=selected_id {return None}
            segments.push(crate::frame_step::DiscStepSegment{source,segment,title_start_ms,video_id,video_stream:if i==s.index {selected_stream}else{-1}});
        }
        Some(StepSnapshot{title:s.selected,index:s.index,angle:s.angle,segments})
    })
}
fn title_action(t:&dvd::Title,phase:dvd_vm::Phase)->Option<dvd_vm::Action> {
    let path=t.files.first()?.parent()?.join(format!("VTS_{:02}_0.IFO",t.set));
    if fs::metadata(&path).ok()?.len()>16*1024*1024{return None}
    dvd_vm::sequence(&fs::read(path).ok()?,t.pgc,phase).ok()
}
/// Called on DVD cell EOF before the generic playlist/end policy.
/// None leaves the generic policy in charge; Some(false) is a failed command.
pub fn on_title_end(p:&mut crate::engine::Player)->Option<bool> {
    if nav::is_active(){return None}
    let (index,action)=SESSION.with_borrow(|slot|{
        let s=slot.as_ref()?;let DiscTitle::Dvd(t)=s.titles.get(s.selected)? else{return None};
        if t.files.first()?.to_str()!=Some(p.source.as_str()) || s.index+1!=t.cells.len(){return None}
        Some((s.selected,title_action(t,dvd_vm::Phase::Post)))
    })?;
    let Some(action)=action else{return Some(false)};
    if action==dvd_vm::Action::Continue {return None}
    Some(nav::title_action(p,index,action))
}
fn start_first_play(p:&mut crate::engine::Player,root:&Path)->Option<bool> {
    let dir=if child(root,"VIDEO_TS.IFO").is_some(){root.to_owned()}else{child(root,"VIDEO_TS")?};
    let ifo=child(&dir,"VIDEO_TS.IFO")?;
    if fs::metadata(&ifo).ok()?.len()>16*1024*1024{return None}
    let data=fs::read(ifo).ok()?;
    let pre=dvd_vm::sequence(&data,0,dvd_vm::Phase::Pre).ok()?;
    let post=dvd_vm::sequence(&data,0,dvd_vm::Phase::Post).ok()?;
    let action=if pre==dvd_vm::Action::Continue {post}else{pre};
    nav::first_play(p,action)
}
