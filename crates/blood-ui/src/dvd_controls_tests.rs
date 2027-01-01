//! Real demux, decode, time, highlight, command routing and playlist transitions
//! using synthetic VMG/VTS files. No drive or native window is opened.
use super::{drive, fs, commands, with_player, Path, Player};
use crate::disc::{self, menu};

fn fixture(root: &Path, packed: &[u8]) {
    // The regeneration recipe lives in scripts/blood-dvd-fixture.py.
    let bytes = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(packed, 1 << 20).unwrap();
    let mut data = bytes.as_slice();
    let dir = root.join("VIDEO_TS");
    fs::create_dir_all(&dir).unwrap();
    for name in ["VIDEO_TS.IFO","VIDEO_TS.VOB","VTS_01_0.IFO","VTS_01_0.VOB","VTS_01_1.VOB"] {
        let n = u32::from_le_bytes(data[..4].try_into().unwrap()) as usize;
        let (asset, rest) = data[4..].split_at(n);
        fs::write(dir.join(name), asset).unwrap();
        data = rest;
    }
    assert!(data.is_empty());
}

fn red_title(p: &Player) -> bool {
    !disc::in_menu() && p.presented.as_ref().is_some_and(|f| f.bgra[0]<60 && f.bgra[2]>200)
}

fn menu_frame(p: &Player) -> bool {
    disc::in_menu() && menu::highlight().is_some() &&
        p.presented.as_ref().is_some_and(|f| f.bgra[0]>200 && f.bgra[2]<60)
}

fn verify_button(n: u32) {
    with_player(|p| {
        assert!(p.direct_reader, "expected the Blood VOB reader for the menu");
        assert_eq!(menu::highlight().unwrap().button, n);
        let f = p.presented.as_ref().unwrap();
        let mut pixels = f.bgra.clone();
        assert!(menu::overlay(f.timestamp,f.width,f.height,&mut pixels));
        for (button,y) in [(1,100),(2,190)] {
            let i = (y * f.width as usize + 100) * 4;
            let color = &pixels[i..i+3];
            if n == button {
                assert!(color[0]<50 && color[1]>200 && color[2]>200,"expected yellow, got {color:?}");
            } else {
                assert_eq!(color,&f.bgra[i..i+3]);
            }
        }
    });
}

fn authored_tracks() {
    type TrackRows = Vec<(i32,bool)>;
    unsafe extern "C" fn visit(ctx:*mut std::ffi::c_void, id:i32, _name:*const u16, selected:i32,
                               external:i32, _path:*const u16) {
        if external == 0 { unsafe { (*ctx.cast::<TrackRows>()).push((id, selected != 0)); } }
    }
    let mut audio = TrackRows::new();
    assert_eq!(unsafe {crate::tracks::mpc_audio_tracks((&mut audio as *mut TrackRows).cast(),Some(visit))},1);
    assert_eq!(audio.len(),2,"authored audio tracks");
    let sub=with_player(|p|crate::tracks::disc_subtitle_rows(p).unwrap());
    assert_eq!(sub.len(),2,"authored subpicture tracks");
    for i in [1,0] {
        assert_eq!(crate::tracks::mpc_select_audio_track(audio[i].0),1);
        assert_eq!(crate::subtitles::mpc_select_subtitle_track(sub[i].0),1);
        assert_eq!(commands::mpc_seek(560),1);
        drive("DVD subpicture after language change",|p| {
            if p.queue.priming || !red_title(p) { return false; }
            let mut image=vec![0u8;720*576*4];
            p.subtitles.overlay(560,720,576,&mut image).unwrap();
            let pixel=(500*720+180+232*i)*4;
            image[pixel+1]>230
        });
        with_player(|p| {
            assert_eq!(p.transport.state().play,1);
            assert_eq!(p.timeline().0,560);
            assert!(crate::tracks::disc_subtitle_rows(p).unwrap()[i].2);
            let mut image=vec![0u8;720*576*4];
            p.subtitles.overlay(560,720,576,&mut image).unwrap();
            for track in 0..2 {
                let pixel=(500*720+180+232*track)*4;
                let bgr=&image[pixel..pixel+3];
                let expected=if track!=i {[0,0,0]}else if i==0 {[0,255,255]}else{[255,255,0]};
                assert!(bgr.iter().zip(expected).all(|(v,e)|v.abs_diff(e)<=3),"track {track}, selected {i}, BGR {bgr:?}");
            }
        });
        let mut selected=TrackRows::new();
        assert_eq!(unsafe {crate::tracks::mpc_audio_tracks((&mut selected as *mut TrackRows).cast(),Some(visit))},1);
        assert!(selected[i].1 && !selected[1-i].1);
    }
}

pub(super) fn exercise_menu(root: &Path) {
    let dir = root.join("menu");
    fixture(&dir, include_bytes!("../tests/fixtures/dvd-menu.zlib"));
    crate::settings::set("bStartMainTitle",1);
    // Open the same way as a launch or file selection in the Rust GUI.
    super::open(&dir.join("VIDEO_TS/VIDEO_TS.IFO"));
    let viewport = menu::Geometry { hwnd:42, left:0, top:0, width:720, height:576,
        source_width:720,source_height:576, ..Default::default() };
    assert!(menu::set_geometry(viewport));
    drive("title menu on normal DVD open", menu_frame);
    verify_button(1);
    assert_eq!(commands::mpc_command(933),1);
    drive("authored DVD title", red_title);
    assert_eq!(commands::mpc_toggle_playback(),2);
    assert_eq!(commands::mpc_seek(560),1);
    drive("paused DVD title seek", |p| red_title(p) && p.presented.as_ref().unwrap().timestamp>=520);
    authored_tracks();
    // The title occupies a sector range, not the entire backing VOB.
    // Keep stepping local to that range, with the selected tracks retained.
    let start = with_player(|p| p.presented.as_ref().unwrap().timestamp);
    for (id, expected) in [(891, start + 40), (892, start)] {
        assert_eq!(commands::mpc_command(id), 1);
        drive("DVD exact PAL frame step", |p| {
            p.key_seek.is_none() && !p.queue.priming && red_title(p)
                && p.presented.as_ref().unwrap().timestamp == expected
        });
        with_player(|p| {
            assert_eq!(p.transport.state().play, 1);
            assert_eq!(p.transport.state().position, expected);
        });
    }
    // ffprobe reports key pictures at .540, 1.020, 1.500, 1.980 and
    // 2.460 seconds. The earliest audio PTS is .534667 seconds.
    for (id, expected) in [(898, start + 440), (897, start - 40)] {
        assert_eq!(commands::mpc_command(id), 1);
        drive("DVD keyframe lookup", |p| p.key_seek.is_none() && !p.queue.priming && red_title(p));
        with_player(|p| {
            assert_eq!(p.transport.state().play, 1);
            assert_eq!(p.transport.state().position, expected, "keyframe {id}");
            assert_eq!(p.presented.as_ref().unwrap().timestamp, expected);
            assert!(p.keyframes.contains(&expected));
        });
    }
    assert_eq!(commands::mpc_seek(560), 1);
    drive("restore DVD position after stepping", |p| !p.queue.priming && red_title(p));
    assert_ne!(disc::mpc_dvd_commands() & 1,0);
    let pointer = |y,activate| disc::mpc_dvd_pointer(42usize as *mut _,100,y,activate);
    assert_eq!(commands::mpc_command(923),1);
    drive("VMG menu",menu_frame);
    assert_eq!(with_player(|p| p.transport.state().play),2);
    assert_eq!(commands::mpc_seek(100),0);
    verify_button(1);
    assert_eq!(commands::mpc_command(932),1);
    verify_button(2);
    assert_eq!(commands::mpc_command(933),1);
    drive("VTS root menu", |p| menu_frame(p) && p.source.ends_with("VTS_01_0.VOB"));
    verify_button(1);
    assert_eq!(pointer(190,0),1);
    verify_button(2);
    // Clockwise rotation plus horizontal flip displays (100, y) at (y, 100).
    // Exercise both axes in a half-scale, offset viewport.
    assert!(menu::set_geometry(menu::Geometry { width:288, height:360, left:17, top:30,
        rotation:90, flip_x:true, ..viewport }));
    assert_eq!(disc::mpc_dvd_pointer(42usize as *mut _,67,80,0),1);
    verify_button(1);
    assert_eq!(disc::mpc_dvd_pointer(42usize as *mut _,112,80,0),1);
    verify_button(2);
    assert!(menu::set_geometry(viewport));
    assert_eq!(pointer(190,1),1);
    drive("DVD resume", red_title);
    assert!(menu::highlight().is_none());
    with_player(|p| {
        assert_eq!(p.timeline().0,560);
        assert_eq!(p.transport.state().play,1);
    });
    assert_eq!(commands::mpc_command(924),1);
    drive("DVD infinite still", |p| menu_frame(p) && p.end_handled && p.transport.state().play==1);
    verify_button(1);
    assert_eq!(pointer(100,1),1);
    drive("DVD jump to title",red_title);
    assert_eq!(with_player(|p|p.transport.state().play),2);
    assert_eq!(pointer(100,1),0);
    crate::settings::set("bStartMainTitle",0);
    exercise_menu_links(root);
}

fn exercise_menu_links(root: &Path) {
    let dir = root.join("links");
    fixture(&dir, include_bytes!("../tests/fixtures/dvd-links.zlib"));
    super::open(&dir.join("VIDEO_TS/VIDEO_TS.IFO"));
    // FPC -> title menu, PGC 1 -> 2 -> 3, program 2, button 2.
    drive("linked first-play menu", menu_frame);
    verify_button(2);
    let offset = |p: &Player| disc::segment(&p.source).unwrap().ranges[0].1;
    let second = with_player(|p| offset(p));
    assert_eq!(commands::mpc_command(933), 1);
    drive("button jumps to cell 1", |p| menu_frame(p) && offset(p) < second);
    let first = with_player(|p| offset(p));
    // Access the alternative button regardless of the linked cell's
    // authored initial selection.
    if menu::highlight().unwrap().button == 2 {
        assert_eq!(commands::mpc_command(931), 1);
    }
    verify_button(1);
    assert_eq!(commands::mpc_command(933), 1);
    drive("button jumps to program 2", |p| menu_frame(p) && offset(p) == second);
    assert_eq!(commands::mpc_command(932), 1);
    verify_button(2);
    drive("postcommand selects button 1 and returns to cell 1", |p| {
        menu_frame(p) && offset(p) == first
    });
    verify_button(1);
}

#[test]
fn continuation_packets_replay_in_the_real_menu_player() {
    crate::initialize().unwrap();
    let root=crate::profile_dir().join("hli-continuation");
    fixture(&root,include_bytes!("../tests/fixtures/dvd-links.zlib"));
    let path=root.join("VIDEO_TS/VIDEO_TS.VOB");
    let mut vob=fs::read(&path).unwrap();
    let nav:Vec<usize>=vob.chunks_exact(2048).enumerate().filter_map(|(i,s)|
        (s[1024..1031]==[0,0,1,191,3,250,1] && s[1058]==2).then_some(i*2048)).collect();
    assert!(nav.len()>=3);
    // Make the predecessor's second button link to program 2. The status-3
    // packet retains its authored link to cell 1, so activation proves the
    // command delta was applied, rather than merely showing the old geometry.
    let previous=vob[..nav[0]].chunks_exact(2048).enumerate().filter_map(|(i,s)|
        (s[1024..1031]==[0,0,1,191,3,250,1] && s[1058]==1).then_some(i*2048)).last().unwrap();
    let replacement:Vec<u8>=vob[previous+45+152..previous+45+160].to_vec();
    vob[previous+45+170..previous+45+178].copy_from_slice(&replacement);
    // The first packet in cell 2 repeats the preceding cell's full HLI;
    // the next packet updates commands. Keep the authored PCI and DSI clocks.
    for (n,status) in [(0,2u16),(1,3u16),(2,2u16)] {
        vob[nav[n]+45+96..nav[n]+45+98].copy_from_slice(&status.to_be_bytes());
    }
    fs::write(&path,&vob).unwrap();
    super::open(&root.join("VIDEO_TS/VIDEO_TS.IFO"));
    let geometry=menu::Geometry{hwnd:42,left:0,top:0,width:720,height:576,source_width:720,source_height:576,..Default::default()};
    assert!(menu::set_geometry(geometry));
    drive("cross-cell repeated highlight",menu_frame);
    verify_button(2);
    // Jump over the status-3 packet: its changed command must survive the
    // following repeat and be used when the selected button is activated.
    with_player(|p| assert!(disc::nav::present_menu(p,960)));
    verify_button(2);
    // A source-geometry reset and a backwards seek both rebuild from the
    // verified predecessor rather than trusting the now-cleared state.
    assert!(menu::set_geometry(menu::Geometry{hwnd:43,..geometry}));
    with_player(|p| assert!(disc::nav::present_menu(p,960)));
    with_player(|p| assert!(disc::nav::present_menu(p,0)));
    verify_button(2);
    with_player(|p| assert!(disc::nav::present_menu(p,960)));
    assert_eq!(commands::mpc_command(933),1);
    drive("continuation button activation",|p| menu_frame(p) && disc::segment(&p.source).unwrap().ranges[0].1<(nav[0] as u64));
    crate::shutdown();
}

#[test]
fn broken_cross_cell_predecessor_cannot_activate_menu() {
    crate::initialize().unwrap();
    let root=crate::profile_dir().join("hli-broken");
    fixture(&root,include_bytes!("../tests/fixtures/dvd-links.zlib"));
    let path=root.join("VIDEO_TS/VIDEO_TS.VOB");let mut vob=fs::read(&path).unwrap();
    let nav:Vec<usize>=vob.chunks_exact(2048).enumerate().filter_map(|(i,s)|
        (s[1024..1031]==[0,0,1,191,3,250,1] && s[1058]==2).then_some(i*2048)).collect();
    assert!(!nav.is_empty());
    for &at in &nav {vob[at+45+96..at+45+98].copy_from_slice(&2u16.to_be_bytes());}
    vob[nav[0]+1031+4]^=1; // mismatch the first DSI LBN against its PCI and predecessor
    fs::write(&path,&vob).unwrap();
    super::open(&root.join("VIDEO_TS/VIDEO_TS.IFO"));
    assert!(menu::set_geometry(menu::Geometry{hwnd:42,left:0,top:0,width:720,height:576,source_width:720,source_height:576,..Default::default()}));
    drive("broken continuation video",|p|p.presented.is_some() && p.source.ends_with("VIDEO_TS.VOB"));
    with_player(|p|assert!(!disc::nav::present_menu(p,0)));
    assert!(menu::highlight().is_none());
    assert_eq!(commands::mpc_command(933),0);
    crate::shutdown();
}
