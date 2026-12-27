//! Current-user Windows shortcuts, including redirected/OneDrive desktops.
use anyhow::{Context, Result, ensure};
use std::{
    ffi::OsStr,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree, CoUninitialize, IPersistFile,
        },
        UI::Shell::{
            FOLDERID_Desktop, IShellLinkW, KF_FLAG_DEFAULT, SHGetKnownFolderPath, ShellLink,
        },
    },
    core::{Interface, PCWSTR},
};

struct Apartment;
impl Apartment {
    fn new() -> Result<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        }
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe {
            CoUninitialize();
        }
    }
}
fn wide(value: &OsStr) -> Result<Vec<u16>> {
    let mut text: Vec<u16> = value.encode_wide().collect();
    ensure!(!text.contains(&0), "Invalid shortcut path");
    // canonicalize() adds a verbatim prefix; use ordinary paths in Shell links.
    let unc: Vec<u16> = "\\\\?\\UNC\\".encode_utf16().collect();
    let verbatim: Vec<u16> = "\\\\?\\".encode_utf16().collect();
    if text.starts_with(&unc) {
        text = [vec![92, 92], text[unc.len()..].to_vec()].concat();
    } else if text.starts_with(&verbatim) {
        text.drain(..verbatim.len());
    }
    text.push(0);
    Ok(text)
}

pub fn create_desktop_shortcut(enabled: bool, installation: &Path) -> Result<Option<PathBuf>> {
    if !enabled {
        return Ok(None);
    }
    let _apartment = Apartment::new()?;
    let desktop = unsafe {
        let value = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None)?;
        let path = value.to_string();
        CoTaskMemFree(Some(value.0.cast()));
        PathBuf::from(path?)
    };
    create_shortcut_in(true, installation, &desktop)
}

/// The explicit folder also lets tests exercise real Shell Link files without
/// writing to the user's Desktop. Disabled means no lookup or filesystem writes.
pub fn create_shortcut_in(
    enabled: bool,
    installation: &Path,
    desktop: &Path,
) -> Result<Option<PathBuf>> {
    if !enabled {
        return Ok(None);
    }
    let installation = installation.canonicalize()?;
    let executable = installation.join(crate::EXECUTABLE);
    ensure!(
        executable.is_file(),
        "Installed player executable is missing"
    );
    ensure!(desktop.is_dir(), "The Desktop folder is unavailable");
    let _apartment = Apartment::new()?;
    let link: IShellLinkW = unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)? };
    let executable = wide(executable.as_os_str())?;
    let directory = wide(installation.as_os_str())?;
    unsafe {
        link.SetPath(PCWSTR(executable.as_ptr()))?;
        link.SetWorkingDirectory(PCWSTR(directory.as_ptr()))?;
        link.SetIconLocation(PCWSTR(executable.as_ptr()), 0)?;
        link.SetDescription(windows::core::w!("MPC-REDUX"))?;
    }
    let pending = tempfile::Builder::new()
        .prefix(".mpc-redux-shortcut-")
        .suffix(".lnk")
        .tempfile_in(desktop)?
        .into_temp_path();
    let temporary = wide(pending.as_os_str())?;
    let persist: IPersistFile = link.cast()?;
    unsafe {
        persist.Save(PCWSTR(temporary.as_ptr()), true)?;
    }
    let destination = desktop.join("MPC-REDUX.lnk");
    pending
        .persist_noclobber(&destination)
        .context("Unable to save the desktop shortcut")?;
    Ok(Some(destination))
}
