use std::ffi::c_void;
use windows::{core::PCWSTR, Win32::{Foundation::{HWND, ERROR_CANCELLED}, System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED}, UI::{Shell::{FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH, FOS_DONTADDTORECENT, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS}, WindowsAndMessaging::{IsWindow, GetAncestor, GetWindowThreadProcessId, GA_ROOT}}}};

#[link(name = "kernel32")]
unsafe extern "system" { fn GetCurrentThreadId() -> u32; }
#[link(name = "user32")]
unsafe extern "system" { fn IsWindowEnabled(hwnd: *mut c_void) -> i32; }
fn valid_owner(hwnd: HWND) -> bool {
    unsafe { IsWindow(Some(hwnd)).as_bool() && IsWindowEnabled(hwnd.0) != 0
        && GetWindowThreadProcessId(hwnd, None) == GetCurrentThreadId()
        && GetAncestor(hwnd, GA_ROOT) == hwnd }
}
struct Apartment;
impl Drop for Apartment { fn drop(&mut self) { unsafe { CoUninitialize() } } }

pub(super) fn pick(owner: isize, initial: &str) -> Result<Option<String>, String> {
    unsafe {
        let hwnd = HWND(owner as *mut c_void);
        if !valid_owner(hwnd) { return Err("The Settings window is no longer available.".into()); }
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().map_err(|e| e.to_string())?;
        let _apartment = Apartment;
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?;
        dialog.SetOptions(dialog.GetOptions().map_err(|e| e.to_string())? | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR | FOS_DONTADDTORECENT).map_err(|e| e.to_string())?;
        dialog.SetTitle(windows::core::w!("Choose DVD folder")).map_err(|e| e.to_string())?;
        if !initial.is_empty() {
            let wide = crate::wide(initial);
            let folder: windows::core::Result<IShellItem> = SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None);
            if let Ok(folder) = folder { let _ = dialog.SetFolder(&folder); }
        }
        if let Err(e) = dialog.Show(Some(hwnd)) {
            if e.code().0 == (0x80070000u32 | ERROR_CANCELLED.0) as i32 { return Ok(None); }
            return Err(e.to_string());
        }
        if !valid_owner(hwnd) { return Err("Could not read the selected path.".into()); }
        let name = dialog.GetResult().and_then(|v| v.GetDisplayName(SIGDN_FILESYSPATH)).map_err(|e| e.to_string())?;
        let mut len = 0;
        while *name.0.add(len) != 0 { len += 1; }
        let result = String::from_utf16(std::slice::from_raw_parts(name.0, len)).map_err(|e| e.to_string());
        CoTaskMemFree(Some(name.0.cast()));
        result.map(Some)
    }
}
