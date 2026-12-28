//! Use a separate executable because the window station is process-wide.
#![cfg(windows)]

use canopy::media::read_clipboard;
use gpui::ClipboardItem;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use windows_sys::Win32::System::{
    DataExchange::*, Memory::*, Ole::CF_HDROP, StationsAndDesktops::*,
};
use windows_sys::core::w;

fn station_name() -> String {
    let mut name = [0u16; 128];
    unsafe {
        assert_ne!(
            GetUserObjectInformationW(
                GetProcessWindowStation(),
                UOI_NAME,
                name.as_mut_ptr().cast(),
                size_of_val(&name) as u32,
                null_mut()
            ),
            0
        );
    }
    let len = name.iter().position(|&c| c == 0).unwrap();
    String::from_utf16(&name[..len]).unwrap()
}

struct TestClipboard;

impl Drop for TestClipboard {
    fn drop(&mut self) {
        unsafe {
            if OpenClipboard(null_mut()) != 0 {
                EmptyClipboard();
                CloseClipboard();
            }
        }
    }
}

fn isolate_clipboard() -> TestClipboard {
    const MAXIMUM_ALLOWED: u32 = 0x02000000;
    let original = station_name();
    // An unnamed station gives an unprivileged process the noninteractive
    // station for its logon session. Never switch the visible desktop.
    unsafe {
        let station = CreateWindowStationW(null(), 0, MAXIMUM_ALLOWED, null());
        assert!(!station.is_null(), "{}", std::io::Error::last_os_error());
        assert_ne!(SetProcessWindowStation(station), 0);
        let desktop = CreateDesktopW(
            w!("MpcReduxTest"),
            null(),
            null(),
            0,
            MAXIMUM_ALLOWED,
            null(),
        );
        assert!(!desktop.is_null());
        assert_ne!(SetThreadDesktop(desktop), 0);
        let name = station_name();
        assert!(!name.eq_ignore_ascii_case(&original));
        assert!(name.starts_with("Service-"));
        assert_eq!(CountClipboardFormats(), 0);
    }
    TestClipboard
}

fn copy_files(files: &[&str]) {
    // Unicode DROPFILES header followed by a double-NUL-terminated file list.
    let mut bytes: Vec<_> = [20u32, 0, 0, 0, 1]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    bytes.extend(
        files
            .join("\0")
            .encode_utf16()
            .chain([0, 0])
            .flat_map(u16::to_le_bytes),
    );
    unsafe {
        let handle = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
        assert!(!handle.is_null());
        let dst = GlobalLock(handle);
        assert!(!dst.is_null());
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), dst.cast(), bytes.len());
        GlobalUnlock(handle);
        assert_ne!(OpenClipboard(null_mut()), 0);
        assert_ne!(EmptyClipboard(), 0);
        assert!(!SetClipboardData(CF_HDROP.into(), handle).is_null());
        assert_ne!(CloseClipboard(), 0);
    }
}

#[test]
fn gpui_reads_windows_links_and_explorer_selections() {
    let _clipboard = isolate_clipboard();
    let platform = gpui_platform::current_platform(true);
    gpui::Application::with_platform(platform).run(|cx| {
        assert!(read_clipboard(cx).is_none());
        for link in [
            "https://example.invalid/clip.mp4?token=%2F&n=2#start",
            "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Demo%20clip",
            "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Demo clip (2026)&tr=udp://localhost",
        ] {
            cx.write_to_clipboard(ClipboardItem::new_string(format!(" \"{link}\"\r\n")));
            assert_eq!(read_clipboard(cx).unwrap(), [PathBuf::from(link)]);
        }
        let files = [r"C:\試験 #1.TORRENT", r"C:\Subtitles\Français.srt"];
        copy_files(&files);
        assert_eq!(read_clipboard(cx).unwrap(), files.map(PathBuf::from));
        cx.quit();
    });
}
