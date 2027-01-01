//! Typed adapters for the Blood playlist import dispatcher.
use super::SourceEntry;
use std::path::PathBuf;
unsafe extern "C" {
    fn redux_playlist_import_preflight(path:*const u8,n:usize,depth:u64,udp:u32)->i32;
    fn redux_playlist_import_local(path:*const u8,n:usize,allowed:u32,directory:u32)->i32;
    fn redux_playlist_import_cycle(matches:*const u8,n:usize)->u32;
    fn redux_playlist_import_size(size:u64)->u32;
    fn redux_playlist_import_encoding(bytes:*const u8,n:usize,valid_utf8:u32)->i32;
    fn redux_playlist_import_asx_reference(path:*const u8,n:usize,reference:u32)->i32;
    fn redux_playlist_import_nested(path:*const u8,n:usize)->i32;
    fn redux_playlist_import_merge(added:u64,flags:u32)->i32;
    fn redux_playlist_import_label(label:*const u8,n:usize)->u32;
    fn redux_playlist_import_entries(count:u64)->u32;
    fn redux_playlist_import_count(format:u32,count:u64)->u32;
    fn redux_playlist_import_field(kind:u64,has_source:u32)->i32;
    fn redux_playlist_import_reference(path:*const u8,n:usize)->i32;
    fn redux_playlist_import_is_playlist(kind:i32)->u32;
    fn redux_playlist_import_cue_encoding(encoding:i32)->u32;
    fn redux_playlist_import_read_limit()->u64;
}
pub(super) fn reference(path:&str)->Result<bool,String> {
    match unsafe{redux_playlist_import_reference(path.as_ptr(),path.len())} {
        0=>Ok(false),1=>Ok(true),-1=>Err("Playlist path contains NUL".into()),
        -2=>Err("Unsupported playlist URL".into()),_=>Err("Network file paths in playlists are unsupported".into()),
    }
}
pub(super) fn is_playlist(kind:i32)->bool {unsafe{redux_playlist_import_is_playlist(kind)==1}}
pub(super) fn cue_encoding(encoding:i32)->bool {unsafe{redux_playlist_import_cue_encoding(encoding)==1}}
pub(super) fn preflight(path:&str,depth:usize,udp:bool)->Result<bool,String> {
    match unsafe{redux_playlist_import_preflight(path.as_ptr(),path.len(),depth as u64,udp.into())} {
        0=>Ok(false),1=>Ok(true),-1=>Err("Playlist nesting limit exceeded".into()),-2=>Err("Empty playlist path".into()),
        -3=>Err("Playlist path contains NUL".into()),-4=>Err("Raw CD image files require a supported CUE sheet".into()),
        -5=>Err("Unsupported media URL".into()),_=>Err("Network or redirected file paths are unsupported".into()),
    }
}
pub(super) fn local(path:&str,allowed:bool,directory:bool)->Result<i32,String> {
    match unsafe{redux_playlist_import_local(path.as_ptr(),path.len(),allowed.into(),directory.into())} {
        -4=>Err("Raw CD image files require a supported CUE sheet".into()),-7=>Err("Unsupported playlist format".into()),
        -6=>Err("Network or redirected file paths are unsupported".into()),n=>Ok(n),
    }
}
pub(super) fn cycle(stack:&[PathBuf],path:&std::path::Path)->bool {
    // Path equality stays on the host because it follows native OS semantics.
    let matches:Vec<u8>=stack.iter().map(|p|u8::from(p==path)).collect();
    unsafe{redux_playlist_import_cycle(matches.as_ptr(),matches.len())!=0}
}
pub(super) fn size(size:u64)->bool {unsafe{redux_playlist_import_size(size)==1}}
pub(super) fn read_limit()->u64 {unsafe{redux_playlist_import_read_limit()}}
pub(super) fn encoding(bytes:&[u8],valid_utf8:bool)->i32 {unsafe{redux_playlist_import_encoding(bytes.as_ptr(),bytes.len(),valid_utf8.into())}}
pub(super) fn asx_reference(path:&str,reference:bool)->Result<(),String> {
    match unsafe{redux_playlist_import_asx_reference(path.as_ptr(),path.len(),reference.into())} {
        1=>Ok(()),-1=>Err("Remote ASX playlist references are unsupported".into()),_=>Err("Unsupported ASX playlist reference".into()),
    }
}
pub(super) fn nested(path:&str)->Result<bool,String> {
    match unsafe{redux_playlist_import_nested(path.as_ptr(),path.len())} {
        0=>Ok(false),1=>Ok(true),-1=>Err("Unsupported nested playlist format".into()),_=>Err("Raw CD image files require a supported CUE sheet".into()),
    }
}
pub(super) fn merge(added:usize,value:&SourceEntry)->Result<bool,String> {
    let flags=u32::from(value.label.is_some()) | (u32::from(value.duration_ms.is_some())<<1) | (u32::from(value.selected)<<2) | (u32::from(!value.audio.is_empty())<<3) | (u32::from(!value.subtitles.is_empty())<<4);
    match unsafe{redux_playlist_import_merge(added as u64,flags)} {
        0=>Ok(false),1=>Ok(true),-1=>Err("Nested playlist is empty".into()),_=>Err("Nested playlist metadata cannot be applied to multiple entries".into()),
    }
}
pub(super) fn label(label:&str)->bool {unsafe{redux_playlist_import_label(label.as_ptr(),label.len())==1}}
pub(super) fn entries(count:usize)->bool {unsafe{redux_playlist_import_entries(count as u64)==1}}
pub(super) fn count(format:u32,count:u64)->u32 {unsafe{redux_playlist_import_count(format,count)}}
pub(super) fn field(kind:u64,has_source:bool)->i32 {unsafe{redux_playlist_import_field(kind,has_source.into())}}
