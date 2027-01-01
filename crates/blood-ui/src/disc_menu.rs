//! Unencrypted DVD menu metadata and player-thread presentation state.
//! All PCI/IFO parsing and coordinate arithmetic are implemented in Blood.
#[path = "disc_spu.rs"]
pub(super) mod spu;

use std::{cell::{Cell,RefCell},ffi::c_void,fs,path::Path};

unsafe extern "C" {
    fn redux_disc_hli_merge(previous:*const u8,previous_len:usize,next:*const u8,next_len:usize,previous_pts:u32,next_pts:u32,out:*mut u8,out_len:usize)->u32;
    fn redux_disc_hli_forward(previous:u32,next:u32)->u32;
    fn redux_disc_menu_pci_count(data:*const u8,len:usize)->u32;
    fn redux_disc_menu_pci_button(data:*const u8,len:usize,button:u32,field:u32)->u64;
    fn redux_disc_menu_pci_active(data:*const u8,len:usize,pts:u32)->u32;
    fn redux_disc_menu_map(point:i32,begin:i32,span:i32,source:i32)->i32;
    fn redux_video_coordinate(x:u32, y:u32, width:u32, height:u32, rotation:u32, flip_x:u32, flip_y:u32)->u64;
    fn redux_disc_menu_ifo_languages(data:*const u8,len:usize,domain:u32)->u32;
    fn redux_disc_menu_ifo_count(data:*const u8,len:usize,domain:u32,lang:u32)->u32;
    fn redux_disc_menu_ifo_field(data:*const u8,len:usize,domain:u32,lang:u32,pgc:u32,cell:u32,field:u32)->u64;
    fn redux_disc_vmg_title_count(data:*const u8,len:usize)->u32;
}
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
pub struct Geometry {
    pub hwnd:usize, pub left:i32, pub top:i32, pub width:i32, pub height:i32,
    pub source_width:i32, pub source_height:i32,
    pub rotation:u32, pub flip_x:bool, pub flip_y:bool,
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub struct Highlight { pub button:u32, pub left:u32, pub top:u32, pub right:u32, pub bottom:u32, pub color_group:u32, pub color_control:u32 }
struct Menu { pci:Vec<u8>, selected:u32, pts:u32 }
thread_local! {
    static GEOMETRY:Cell<Option<Geometry>> = const {Cell::new(None)};
    static MENU:RefCell<Option<Menu>> = const {RefCell::new(None)};
    static DECLARED:Cell<Option<usize>> = const {Cell::new(None)};
}
fn count(data:&[u8])->u32 {unsafe{redux_disc_menu_pci_count(data.as_ptr(),data.len())}}
fn active(menu:&Menu)->bool {unsafe{redux_disc_menu_pci_active(menu.pci.as_ptr(),menu.pci.len(),menu.pts)!=0}}
fn button(data:&[u8],id:u32,field:u32)->Option<u32> {u32::try_from(unsafe{redux_disc_menu_pci_button(data.as_ptr(),data.len(),id,field)}).ok()}
fn declared_from(data:&[u8])->Option<usize> {let n=unsafe{redux_disc_vmg_title_count(data.as_ptr(),data.len())};usize::try_from(n.checked_sub(1)?).ok()}
pub(super) fn read_declared(root:&Path)->Option<usize> {
    (|| {
        let dir=if super::child(root,"VIDEO_TS.IFO").is_some(){root.to_owned()}else{super::child(root,"VIDEO_TS")?};
        let p=super::child(&dir,"VIDEO_TS.IFO")?;
        if fs::metadata(&p).ok()?.len()>16*1024*1024{return None}
        declared_from(&fs::read(p).ok()?)
    })()
}
pub(super) fn set_declared(count:Option<usize>) {DECLARED.with(|s|s.set(count));}
pub(super) fn declared_count()->Option<usize> {DECLARED.with(Cell::get)}
pub fn clear() {MENU.with_borrow_mut(|s|*s=None);GEOMETRY.with(|g|g.set(None));DECLARED.with(|s|s.set(None));}
/// Invalidate only the presented HLI on seek, discontinuity, or leaving menu.
pub fn clear_highlight() {MENU.with_borrow_mut(|s|*s=None);}
/// Supply the displayed video rectangle in *client* physical pixels.
pub fn set_geometry(g:Geometry)->bool {
    if g.hwnd==0 || !matches!(g.rotation,0|90|180|270) || !(1..=32768).contains(&g.width) || !(1..=32768).contains(&g.height)
        || !(1..=4096).contains(&g.source_width) || !(1..=4096).contains(&g.source_height) {clear_highlight(); GEOMETRY.with(|s|s.set(None));return false}
    let changed=GEOMETRY.with(|s|s.get().is_some_and(|old|old.hwnd!=g.hwnd || old.source_width!=g.source_width || old.source_height!=g.source_height));
    if changed {clear_highlight();}
    GEOMETRY.with(|s|s.set(Some(g)));true
}
/// Publish a 979-byte PCI payload at the currently presented raw 90 kHz PTS.
/// Full NAV-sector framing and the private-stream substream id are excluded.
/// The caller must feed only the menu actually being presented.
pub fn present_pci(data:&[u8],pts:u32)->bool {
    let Some(g)=GEOMETRY.with(Cell::get) else {clear_highlight();return false};
    MENU.with_borrow_mut(|slot| {
        let previous=slot.as_ref().map_or(&[][..],|m|m.pci.as_slice());
        let previous_pts=slot.as_ref().map_or(pts,|m|m.pts);
        let mut merged=vec![0u8;979];
        let status=unsafe{redux_disc_hli_merge(previous.as_ptr(),previous.len(),data.as_ptr(),data.len(),previous_pts,pts,merged.as_mut_ptr(),merged.len())};
        let n=count(&merged);
        if status==0 || n==0 || unsafe{redux_disc_menu_pci_active(merged.as_ptr(),merged.len(),pts)}==0 {*slot=None;return false}
        for id in 1..=n {
            if button(&merged,id,2).is_none_or(|x|x>=g.source_width as u32) || button(&merged,id,3).is_none_or(|y|y>=g.source_height as u32) {*slot=None;return false}
        }
        let forced=u32::from(merged[116]%64).max(1);
        let selected=slot.as_ref().filter(|old|old.selected<=n && (status!=1 || old.pci[96..790]==merged[96..790])).map_or(forced,|old|old.selected);
        *slot=Some(Menu{pci:merged,selected,pts});true
    })
}
/// Advance the presentation clock. A backwards discontinuity drops HLI state.
pub fn set_pts(pts:u32) {MENU.with_borrow_mut(|slot| {
    if let Some(m)=slot.as_mut() {
        if unsafe{redux_disc_hli_forward(m.pts,pts)}==0 {*slot=None}else{m.pts=pts}
    }
});}
pub fn in_menu()->bool {MENU.with_borrow(|m|m.as_ref().is_some_and(active))}
/// Current source-pixel button rectangle plus raw selected color-control word.
/// The SPU renderer owns the subpicture bitmap and interprets this control.
pub fn highlight()->Option<Highlight> {
    MENU.with_borrow(|slot| {
        let m=slot.as_ref()?;if !active(m){return None}
        let group=button(&m.pci,m.selected,8)?;
        let color_control=if group==0 {0} else {
            let p=118+(group as usize-1)*8;
            u32::from_be_bytes(m.pci.get(p..p+4)?.try_into().ok()?)
        };
        Some(Highlight{button:m.selected,left:button(&m.pci,m.selected,0)?,top:button(&m.pci,m.selected,1)?,right:button(&m.pci,m.selected,2)?,bottom:button(&m.pci,m.selected,3)?,color_group:group,color_control})
    })
}
fn direction(id:u32)->Option<u32> { match id {929=>Some(4),930=>Some(5),931=>Some(6),932=>Some(7),_=>None} }
/// Select an authored neighbour; action/VM/menu calls are intentionally denied.
pub fn command(id:u32)->bool {
    let Some(field)=direction(id) else{return false};
    MENU.with_borrow_mut(|slot| {
        let Some(m)=slot.as_mut() else{return false};if !active(m){return false}
        let Some(next)=button(&m.pci,m.selected,field) else{return false};
        if next==0 || next==m.selected || next>count(&m.pci){return false}
        m.selected=next;true
    })
}
pub fn commands()->u32 {
    MENU.with_borrow(|slot| {
        let Some(m)=slot.as_ref() else{return 0};if !active(m){return 0}
        let mut mask=0;
        for id in 929..=932 {
            if button(&m.pci,m.selected,direction(id).unwrap()).is_some_and(|v|v>0 && v!=m.selected && v<=count(&m.pci)) {mask|=1u32<<(id-923);}
        }
        mask
    })
}
/// `activate` is rejected because arbitrary DVD VM execution is unavailable.
pub fn pointer(hwnd:*mut c_void,x:i32,y:i32,activate:i32)->i32 {
    if activate!=0{return 0}
    let Some(g)=GEOMETRY.with(Cell::get) else{return 0};
    if hwnd as usize!=g.hwnd{return 0}
    // Map to displayed pixels first. Reuse the renderer's identical inverse
    // transform to hit-test buttons in the original, authored coordinate space.
    let (w,h) = if matches!(g.rotation,90|270) {
        (g.source_height,g.source_width)
    } else { (g.source_width,g.source_height) };
    let dx=unsafe{redux_disc_menu_map(x,g.left,g.width,w)};
    let dy=unsafe{redux_disc_menu_map(y,g.top,g.height,h)};
    if dx<0 || dy<0{return 0}
    let point=unsafe{redux_video_coordinate(dx as u32,dy as u32,g.source_width as u32,
        g.source_height as u32,g.rotation,g.flip_x.into(),g.flip_y.into())};
    let (sx,sy)=(point as u32, (point>>32) as u32);
    MENU.with_borrow_mut(|slot| {
        let Some(m)=slot.as_mut() else{return 0};if !active(m){return 0}
        for id in 1..=count(&m.pci) {
            let bounds=(button(&m.pci,id,0),button(&m.pci,id,1),button(&m.pci,id,2),button(&m.pci,id,3));
            if let (Some(x0),Some(y0),Some(x1),Some(y1))=bounds {
                if (x0..=x1).contains(&sx) && (y0..=y1).contains(&sy) {m.selected=id;return 1}
            }
        }
        0
    })
}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct MenuCell {pub first_sector:u64,pub last_sector:u64,pub flags:u32}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct MenuPgc {pub language:u16,pub category:u8,pub vm_table_offset:u16,pub cells:Vec<MenuCell>}
/// Decode VMG/VTS language-unit menu PGC cell metadata without executing VM.
pub fn parse_ifo(data:&[u8],domain:u32)->Option<Vec<MenuPgc>> {
    let langs=unsafe{redux_disc_menu_ifo_languages(data.as_ptr(),data.len(),domain)};
    if langs==0 || langs>99{return None}
    let mut out=Vec::new();
    for lang in 0..langs {
        let n=unsafe{redux_disc_menu_ifo_count(data.as_ptr(),data.len(),domain,lang)};
        if n==0 || n>999{return None}
        for pgc in 0..n {
            let get=|cell,field|unsafe{redux_disc_menu_ifo_field(data.as_ptr(),data.len(),domain,lang,pgc,cell,field)};
            let language=u16::try_from(get(0,1)).ok()?;let category=u8::try_from(get(0,0)).ok()?;
            let vm_table_offset=u16::try_from(get(0,6)).ok()?;
            let cells_n=u32::try_from(get(0,2)).ok()?;if cells_n>255{return None}
            let mut cells=Vec::new();
            for i in 1..=cells_n {
                let first=get(i,3);let last=get(i,4);let flags=u32::try_from(get(i,5)).ok()?;
                if first==u64::MAX || last==u64::MAX || last<first{return None}
                cells.push(MenuCell{first_sector:first,last_sector:last,flags});
            }
            out.push(MenuPgc{language,category,vm_table_offset,cells});
        }
    }
    Some(out)
}


#[cfg(test)]
mod tests {
    use super::*;
    fn b2(b:&mut [u8],p:usize,v:u16){b[p..p+2].copy_from_slice(&v.to_be_bytes())}
    fn b4(b:&mut [u8],p:usize,v:u32){b[p..p+4].copy_from_slice(&v.to_be_bytes())}
    fn put_button(b:&mut[u8],i:usize,x0:u16,y0:u16,x1:u16,y1:u16,left:u8,right:u8) {
        let p=142+i*18;b[p]=0x40|((x0>>4) as u8);b[p+1]=((x0 as u8&15)<<4)|((x1>>8) as u8&3);b[p+2]=x1 as u8;
        b[p+3]=(y0>>4) as u8;b[p+4]=((y0 as u8&15)<<4)|((y1>>8) as u8&3);b[p+5]=y1 as u8;b[p+8]=left;b[p+9]=right;
    }
    fn pci()->Vec<u8>{
        let mut b=vec![0u8;979];b2(&mut b,96,1);b4(&mut b,98,1000);b4(&mut b,102,10_000);b[110]=0x10;b[113]=2;b[114]=2;b[116]=1;
        b4(&mut b,118,0x12345678);put_button(&mut b,0,10,10,49,49,0,2);put_button(&mut b,1,100,10,149,49,1,0);b
    }
    fn ifo(domain:u32)->Vec<u8>{
        let mut b=vec![0u8;4096];b[..12].copy_from_slice(if domain==0 {b"DVDVIDEO-VMG"}else{b"DVDVIDEO-VTS"});
        b4(&mut b,if domain==0 {200}else{208},1);let ut=2048;b2(&mut b,ut,1);b4(&mut b,ut+4,291);
        b[ut+8..ut+10].copy_from_slice(b"en");b4(&mut b,ut+12,16);let lu=ut+16;b2(&mut b,lu,1);b4(&mut b,lu+4,275);
        b[lu+8]=0x83;b4(&mut b,lu+12,16);let p=lu+16;b[p+3]=1;b2(&mut b,p+232,236);
        b4(&mut b,p+236+8,7);b4(&mut b,p+236+20,12);b
    }
    #[test]
    fn pci_navigation_hover_geometry_expiry_and_unsupported_vm() {
        clear();let geom=Geometry{hwnd:42,left:100,top:50,width:720,height:480,source_width:720,source_height:480,..Default::default()};
        let data=pci();assert!(!present_pci(&data,1000));assert!(set_geometry(geom));assert!(present_pci(&data,1000));
        assert!(in_menu());assert_eq!(highlight().unwrap().color_control,0x12345678);assert_eq!(commands(),1<<(930-923));
        assert!(command(930));assert_eq!(highlight().unwrap().button,2);assert_eq!(commands(),1<<(929-923));
        assert!(present_pci(&data,2000));assert_eq!(highlight().unwrap().button,2);
        assert_eq!(pointer(42usize as *mut c_void,125,65,0),1);assert_eq!(highlight().unwrap().button,1);
        assert_eq!(pointer(42usize as *mut c_void,100,50,0),0);assert_eq!(pointer(43usize as *mut c_void,125,65,0),0);
        assert_eq!(pointer(42usize as *mut c_void,125,65,1),0);assert!(!command(933));
        set_pts(10_000);assert!(!in_menu());assert_eq!(commands(),0);assert!(highlight().is_none());
        let mut bad=pci();bad[117]=1;assert!(!present_pci(&bad,1000));
        bad=pci();bad[145]=0x40;assert!(!present_pci(&bad,1000));
        bad=pci();bad[11]=1;assert!(!present_pci(&bad,1000));
        bad=pci();bad[110]=0x20;assert!(!present_pci(&bad,1000));
        let mut wrapped=pci();b4(&mut wrapped,98,u32::MAX-99);b4(&mut wrapped,102,100);
        assert!(present_pci(&wrapped,u32::MAX-50));set_pts(50);assert!(in_menu());set_pts(100);assert!(!in_menu());
        assert!(present_pci(&data,1000));let mut invalid=geom;invalid.width=0;assert!(!set_geometry(invalid));assert!(!in_menu());assert_eq!(pointer(42usize as *mut c_void,125,65,0),0);
        assert!(set_geometry(geom));
        for i in 0..979 {assert!(!present_pci(&data[..i],1000));}clear();
    }
    #[test]
    fn continuation_delta_requires_sync_and_clears_on_geometry_change() {
        clear();let geom=Geometry{hwnd:42,left:0,top:0,width:720,height:480,source_width:720,source_height:480,..Default::default()};assert!(set_geometry(geom));
        let mut first=pci();b4(&mut first,0,10);b4(&mut first,12,1000);b4(&mut first,16,2000);
        first[152..160].copy_from_slice(&[0x30,2,0,0,0,1,0,0]);
        assert!(present_pci(&first,1100));assert!(select_button(2));
        let mut repeat=first.clone();b2(&mut repeat,96,2);b4(&mut repeat,0,20);b4(&mut repeat,12,2000);b4(&mut repeat,16,3000);
        repeat[110..790].fill(0);assert!(present_pci(&repeat,2100));assert_eq!(highlight().unwrap().button,2);
        assert!(present_pci(&repeat,2200));assert_eq!(highlight().unwrap().button,2);
        let mut delta=repeat.clone();b2(&mut delta,96,3);b4(&mut delta,0,30);b4(&mut delta,12,3000);b4(&mut delta,16,4000);
        delta[170..178].copy_from_slice(&[0x20,7,0,0,0,0,0,2]);
        assert!(present_pci(&delta,3100));assert_eq!(highlight().unwrap().button,2);
        assert_eq!(selected_vm().unwrap(),[0x20,7,0,0,0,0,0,2]);
        let mut gap=delta.clone();b2(&mut gap,96,2);b4(&mut gap,0,50);b4(&mut gap,12,5000);b4(&mut gap,16,6000);
        assert!(!present_pci(&gap,5100));assert!(!in_menu());assert!(!present_pci(&delta,3200));
        assert!(present_pci(&first,1100));let mut wrong_interval=repeat.clone();wrong_interval[105]^=1;
        assert!(!present_pci(&wrong_interval,2100));assert!(!in_menu());
        assert!(present_pci(&first,1100));let mut changed=geom;changed.source_width=640;assert!(set_geometry(changed));assert!(!present_pci(&repeat,2100));
        assert!(present_pci(&first,1100));set_pts(1099);assert!(!in_menu());assert!(!present_pci(&repeat,2100));
        let mut wrap=pci();b4(&mut wrap,0,10);b4(&mut wrap,12,u32::MAX-900);b4(&mut wrap,16,300);b4(&mut wrap,98,u32::MAX-1000);b4(&mut wrap,102,5000);
        assert!(present_pci(&wrap,u32::MAX-100));let mut wrap_repeat=wrap.clone();b2(&mut wrap_repeat,96,2);b4(&mut wrap_repeat,0,20);b4(&mut wrap_repeat,12,300);b4(&mut wrap_repeat,16,1200);
        assert!(present_pci(&wrap_repeat,400));assert!(in_menu());clear();
    }
    #[test]
    fn menu_ifo_pgc_cells_and_truncated_tables_fail_closed() {
        for domain in 0..=1 {
            let data=ifo(domain);let rows=parse_ifo(&data,domain).unwrap();assert_eq!(rows.len(),1);
            assert_eq!(rows[0].language,u16::from_be_bytes(*b"en"));assert_eq!(rows[0].category,0x83);
            assert_eq!(rows[0].cells,vec![MenuCell{first_sector:7,last_sector:12,flags:0}]);
            for n in 0..2340 {assert!(parse_ifo(&data[..n],domain).is_none());}
            let mut bad=data.clone();b4(&mut bad,2048+12,u32::MAX);assert!(parse_ifo(&bad,domain).is_none());
        }
    }
    #[test]
    fn declared_title_count_does_not_filter_invalid_title_records() {
        let mut vmg=vec![0u8;4096];vmg[..12].copy_from_slice(b"DVDVIDEO-VMG");b4(&mut vmg,196,1);
        b2(&mut vmg,2048,3);b4(&mut vmg,2052,43);assert_eq!(declared_from(&vmg),Some(3));
        assert!(declared_from(&vmg[..2055]).is_none());
    }
    #[test]
    fn exposed_title_count_uses_original_vmg_count() {
        use super::super::{DiscTitle,Session,SESSION,dvd};
        let title=dvd::Title{tracks:vec![],set:1,number:3,pgc:1,chapters:vec![0],cells:vec![],files:vec![]};
        SESSION.with_borrow_mut(|s|*s=Some(Session{titles:vec![DiscTitle::Dvd(title)],selected:0,index:0,angle:0}));
        set_declared(Some(3));assert_eq!(super::super::dvd_declared_title_count(),Some(3));
        super::super::clear();assert_eq!(super::super::dvd_declared_title_count(),None);
    }
    #[test]
    fn logical_dvd_attributes_are_scoped_to_active_title() {
        use super::super::{DiscTitle,Session,SESSION,dvd};
        let tracks=vec![dvd::TrackMap{native_id:None,kind:1,logical:0,physical:[Some(2),None,None,None],language:Some("en".into()),coding:Some(5)},dvd::TrackMap{native_id:None,kind:2,logical:3,physical:[Some(3),Some(4),None,None],language:Some("fr".into()),coding:None}];
        let title=dvd::Title{tracks,set:1,number:3,pgc:1,chapters:vec![0],cells:vec![],files:vec![]};
        SESSION.with_borrow_mut(|s|*s=Some(Session{titles:vec![DiscTitle::Dvd(title)],selected:0,index:0,angle:0}));
        assert_eq!(super::super::dvd_track_language(1,0).as_deref(),Some("en"));
        assert_eq!(super::super::dvd_track_language(2,3).as_deref(),Some("fr"));
        assert_eq!(super::super::dvd_audio_coding(0),Some(5));assert_eq!(super::super::dvd_audio_coding(3),None);
        super::super::clear();assert_eq!(super::super::dvd_track_language(1,0),None);
    }
}




pub(super) fn valid_pci(data:&[u8])->bool {count(data)>0}
pub(super) fn pci_has_button(data:&[u8],id:u32)->bool {id>0 && id<=count(data)}
pub(super) fn button_available(id:u32)->bool {
    MENU.with_borrow(|slot|slot.as_ref().is_some_and(|m|active(m) && id>0 && id<=count(&m.pci)))
}
pub(super) fn select_button(id:u32)->bool {
    MENU.with_borrow_mut(|slot|{let Some(m)=slot.as_mut() else{return false};if !active(m)||id==0||id>count(&m.pci){return false}m.selected=id;true})
}
pub(super) fn selected_vm()->Option<[u8;8]> {
    MENU.with_borrow(|slot|{let m=slot.as_ref()?;if !active(m){return None}let mut out=[0u8;8];for i in 0..8 {out[i]=u8::try_from(button(&m.pci,m.selected,9+i as u32)?).ok()?;}Some(out)})
}

/// Composite the authored menu SPU for the currently presented menu cell.
pub fn overlay(pts_ms:i64,width:u32,height:u32,bgra:&mut [u8])->bool {spu::overlay(pts_ms,width,height,bgra)}
