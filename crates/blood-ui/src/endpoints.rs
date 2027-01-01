//! Windows rendering endpoint discovery and process-local selection.
use std::sync::{Mutex, OnceLock};
static SELECTED: OnceLock<Mutex<String>> = OnceLock::new();
fn selection() -> &'static Mutex<String> { SELECTED.get_or_init(|| Mutex::new(String::new())) }
/// Empty ID means follow the Windows default render endpoint.
pub fn selected() -> String { selection().lock().unwrap_or_else(|e| e.into_inner()).clone() }
/// Select an active endpoint, or the default when `id` is empty.
pub fn set(id: &str) -> bool {
    if !id.is_empty() && !list().iter().any(|(candidate, _)| candidate == id) { return false; }
    *selection().lock().unwrap_or_else(|e| e.into_inner()) = id.to_owned();
    true
}
#[cfg(not(windows))]
pub fn list() -> Vec<(String, String)> { Vec::new() }
#[cfg(windows)]
mod platform {
    use windows::{core::{PCWSTR, PWSTR}, Win32::{Devices::FunctionDiscovery::PKEY_Device_FriendlyName, Media::Audio::{eConsole, eRender, DEVICE_STATE_ACTIVE, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator}, System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ, StructuredStorage::PropVariantToStringAlloc}}};
    pub struct Apartment(bool);
    impl Apartment {
        pub fn new() -> Result<Self, String> {
            let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            if hr.is_ok() { Ok(Self(true)) } else if hr.0 as u32 == 0x80010106 { Ok(Self(false)) } else { Err(format!("CoInitializeEx: {hr:?}")) }
        }
    }
    impl Drop for Apartment { fn drop(&mut self) { if self.0 { unsafe { CoUninitialize() } } } }
    pub fn enumerator() -> Result<IMMDeviceEnumerator, String> { unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(|e| e.to_string()) } }
    fn owned(p: PWSTR) -> String { unsafe { let s = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0.cast())); s } }
    pub fn id(device: &IMMDevice) -> Result<String, String> { unsafe { device.GetId().map(owned).map_err(|e| e.to_string()) } }
    pub fn get(enumerator: &IMMDeviceEnumerator, id: &str) -> Result<IMMDevice, String> {
        unsafe {
            if id.is_empty() { enumerator.GetDefaultAudioEndpoint(eRender, eConsole).map_err(|e| e.to_string()) }
            else { let wide: Vec<u16> = id.encode_utf16().chain([0]).collect(); enumerator.GetDevice(PCWSTR(wide.as_ptr())).map_err(|e| e.to_string()) }
        }
    }
    pub fn list() -> Vec<(String, String)> {
        let Ok(_apt) = Apartment::new() else { return vec![] }; let Ok(e) = enumerator() else { return vec![] };
        unsafe {
            let Ok(c) = e.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else { return vec![] };
            let Ok(n) = c.GetCount() else { return vec![] };
            (0..n).filter_map(|i| {
                let d = c.Item(i).ok()?; let id = id(&d).ok()?;
                let label = d.OpenPropertyStore(STGM_READ).ok().and_then(|p| p.GetValue(&PKEY_Device_FriendlyName).ok()).and_then(|v| PropVariantToStringAlloc(&v).ok()).map(owned).filter(|s| !s.is_empty()).unwrap_or_else(|| id.clone());
                Some((id, label))
            }).collect()
        }
    }
}
#[cfg(windows)] pub fn list() -> Vec<(String, String)> { platform::list() }
#[cfg(windows)] pub(crate) use platform::{Apartment, enumerator, get, id};
