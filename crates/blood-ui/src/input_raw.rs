//! Preserve host registrations while handling foreground MCE raw HID input.
use std::{
    cell::RefCell,
    ffi::c_void,
    mem::{size_of, zeroed},
    ptr,
};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::{
    GetRawInputData, GetRawInputDeviceInfoW, GetRegisteredRawInputDevices, RAWINPUTDEVICE,
    RAWINPUTHEADER, RID_DEVICE_INFO, RID_INPUT, RIDEV_REMOVE, RIDI_DEVICEINFO, RIM_TYPEHID,
    RegisterRawInputDevices,
};

unsafe extern "C" {
    fn redux_input_mce_choice(index: i32) -> i32;
    fn redux_input_raw_missing(
        pages: *const i32,
        pages_len: usize,
        usages: *const i32,
        usages_len: usize,
        page: i32,
        usage: i32,
    ) -> i32;
    fn redux_input_mce_reports(
        data: *const u8,
        data_len: usize,
        size: usize,
        vendor: i32,
        product: i32,
        page: i32,
        usage: i32,
        ids: *const i32,
        ids_len: usize,
        media: *const i32,
        media_len: usize,
        out: *mut i32,
        out_len: usize,
    ) -> i32;
}
/// Additional remote catalog rows for the settings owner. Existing mpc_set_remote
/// accepts these IDs; the settings UI must expose these choices to users.
pub fn mce_choice(index: i32) -> Option<(i32, &'static str)> {
    const LABELS: [&str; 21] = [
        "MCE_DETAILS",
        "MCE_GUIDE",
        "MCE_TVJUMP",
        "MCE_STANDBY",
        "MCE_OEM1",
        "MCE_OEM2",
        "MCE_MYTV",
        "MCE_MYVIDEOS",
        "MCE_MYPICTURES",
        "MCE_MYMUSIC",
        "MCE_RECORDEDTV",
        "MCE_DVDANGLE",
        "MCE_DVDAUDIO",
        "MCE_DVDMENU",
        "MCE_DVDSUBTITLE",
        "MCE_RED",
        "MCE_GREEN",
        "MCE_YELLOW",
        "MCE_BLUE",
        "MCE_MEDIA_NEXTTRACK",
        "MCE_MEDIA_PREVIOUSTRACK",
    ];
    let label = *LABELS.get(usize::try_from(index).ok()?)?;
    let code = unsafe { redux_input_mce_choice(index) };
    (code != 0).then_some((code, label))
}
const MAX_INPUT: usize = 1024 * 1024;
thread_local! {static OWNED:RefCell<Vec<(u16,u16,HWND)>>=const {RefCell::new(Vec::new())};}
/// Snapshot process-owned registrations. A failed snapshot must not be treated
/// as an empty list, otherwise registering could replace a host's target.
fn registrations() -> Option<Vec<RAWINPUTDEVICE>> {
    let mut count = 0u32;
    let size = size_of::<RAWINPUTDEVICE>() as u32;
    if unsafe { GetRegisteredRawInputDevices(ptr::null_mut(), &mut count, size) } == u32::MAX {
        return None;
    }
    if count == 0 {
        return Some(Vec::new());
    }
    if count > 4096 {
        return None;
    }
    let mut rows = vec![RAWINPUTDEVICE::default(); count as usize];
    let n = unsafe { GetRegisteredRawInputDevices(rows.as_mut_ptr(), &mut count, size) };
    if n == u32::MAX || n as usize > rows.len() {
        return None;
    }
    rows.truncate(n as usize);
    Some(rows)
}
/// Register only MCE collections without an existing process target. Flags are
/// zero, so this is foreground input and leaves legacy messages enabled.
pub fn attach(hwnd: HWND) -> Result<(), String> {
    let Some(mut rows) = registrations() else {
        return Err("Could not inspect existing raw input registrations".into());
    };
    let mut failed = false;
    for (page, usage) in [(0xffbcu16, 0x88u16), (0x0c, 1), (0x0c, 0x80)] {
        let pages: Vec<i32> = rows.iter().map(|r| r.usUsagePage as i32).collect();
        let usages: Vec<i32> = rows.iter().map(|r| r.usUsage as i32).collect();
        if unsafe {
            redux_input_raw_missing(
                pages.as_ptr(),
                pages.len(),
                usages.as_ptr(),
                usages.len(),
                page as i32,
                usage as i32,
            )
        } == 0
        {
            continue;
        }
        let entry = RAWINPUTDEVICE {
            usUsagePage: page,
            usUsage: usage,
            dwFlags: 0,
            hwndTarget: hwnd,
        };
        if unsafe { RegisterRawInputDevices(&entry, 1, size_of::<RAWINPUTDEVICE>() as u32) } == 0 {
            failed = true;
            continue;
        }
        rows.push(entry);
        OWNED.with_borrow_mut(|o| o.push((page, usage, hwnd)));
    }
    if failed {
        Err("One or more MCE raw input collections could not be registered".into())
    } else {
        Ok(())
    }
}
/// Remove only registrations this module created and which still target this
/// HWND. Snapshot failure leaves them intact rather than touching host state.
pub fn detach(hwnd: HWND) {
    let Some(rows) = registrations() else {
        return;
    };
    let entries = OWNED.with_borrow_mut(|o| std::mem::take(o));
    let mut remaining = Vec::new();
    for (page, usage, target) in entries {
        if target != hwnd {
            remaining.push((page, usage, target));
            continue;
        }
        if rows
            .iter()
            .any(|r| r.usUsagePage == page && r.usUsage == usage && r.hwndTarget == target)
        {
            let entry = RAWINPUTDEVICE {
                usUsagePage: page,
                usUsage: usage,
                dwFlags: RIDEV_REMOVE,
                hwndTarget: ptr::null_mut(),
            };
            if unsafe { RegisterRawInputDevices(&entry, 1, size_of::<RAWINPUTDEVICE>() as u32) }
                == 0
            {
                remaining.push((page, usage, target));
            }
        }
    }
    OWNED.with_borrow_mut(|o| o.extend(remaining));
}
/// Validate RAWINPUTHEADER + RAWHID dimensions before taking any report slice.
fn hid_payload(bytes: &[u8]) -> Option<(RAWINPUTHEADER, &[u8], usize)> {
    let h = size_of::<RAWINPUTHEADER>();
    if bytes.len() < h + 8 {
        return None;
    }
    let header = unsafe { ptr::read_unaligned(bytes.as_ptr().cast::<RAWINPUTHEADER>()) };
    let total = header.dwSize as usize;
    if header.dwType != RIM_TYPEHID || total < h + 8 || total > bytes.len() || total > MAX_INPUT {
        return None;
    }
    let report_size = u32::from_le_bytes(bytes[h..h + 4].try_into().ok()?) as usize;
    let count = u32::from_le_bytes(bytes[h + 4..h + 8].try_into().ok()?) as usize;
    if report_size == 0 || count == 0 {
        return None;
    }
    let size = report_size.checked_mul(count)?;
    let end = (h + 8).checked_add(size)?;
    if end > total {
        return None;
    }
    Some((header, &bytes[h + 8..end], report_size))
}
fn map_reports(
    data: &[u8],
    size: usize,
    vendor: i32,
    product: i32,
    page: i32,
    usage: i32,
    ids: &[i32],
    media: &[i32],
) -> Vec<i32> {
    if size == 0 || data.len() % size != 0 {
        return Vec::new();
    }
    let mut commands = vec![0; data.len() / size];
    let count = unsafe {
        redux_input_mce_reports(
            data.as_ptr(),
            data.len(),
            size,
            vendor,
            product,
            page,
            usage,
            ids.as_ptr(),
            ids.len(),
            media.as_ptr(),
            media.len(),
            commands.as_mut_ptr(),
            commands.len(),
        )
    };
    if count < 0 {
        return Vec::new();
    }
    commands.truncate(count as usize);
    commands
}
/// Read this WM_INPUT handle immediately, before passing it down the subclass
/// chain. Caller still forwards WM_INPUT for normal Windows cleanup.
pub unsafe fn handle(raw: *mut c_void) -> Vec<i32> {
    if raw.is_null() {
        return Vec::new();
    }
    let h = size_of::<RAWINPUTHEADER>() as u32;
    let mut bytes = 0u32;
    if unsafe { GetRawInputData(raw, RID_INPUT, ptr::null_mut(), &mut bytes, h) } != 0
        || bytes as usize > MAX_INPUT
        || (bytes as usize) < size_of::<RAWINPUTHEADER>() + 8
    {
        return Vec::new();
    }
    // DWORD-aligned for GetRawInputData; all later reads are bounded.
    let mut words = vec![0u32; (bytes as usize + 3) / 4];
    let got = unsafe { GetRawInputData(raw, RID_INPUT, words.as_mut_ptr().cast(), &mut bytes, h) };
    if got == u32::MAX || got != bytes {
        return Vec::new();
    }
    let data = unsafe { std::slice::from_raw_parts(words.as_ptr().cast::<u8>(), got as usize) };
    let Some((header, payload, report_size)) = hid_payload(data) else {
        return Vec::new();
    };
    if header.hDevice.is_null() {
        return Vec::new();
    }
    let mut info: RID_DEVICE_INFO = unsafe { zeroed() };
    info.cbSize = size_of::<RID_DEVICE_INFO>() as u32;
    let mut info_size = info.cbSize;
    if unsafe {
        GetRawInputDeviceInfoW(
            header.hDevice,
            RIDI_DEVICEINFO,
            (&mut info as *mut RID_DEVICE_INFO).cast(),
            &mut info_size,
        )
    } == u32::MAX
        || info.dwType != RIM_TYPEHID
    {
        return Vec::new();
    }
    let hid = unsafe { info.Anonymous.hid };
    let (ids, media) = super::settings_media_bindings();
    map_reports(
        payload,
        report_size,
        hid.dwVendorId as i32,
        hid.dwProductId as i32,
        hid.usUsagePage as i32,
        hid.usUsage as i32,
        &ids,
        &media,
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    fn packet(report_size: u32, count: u32, reports: &[u8]) -> Vec<u8> {
        let h = size_of::<RAWINPUTHEADER>();
        let mut header = RAWINPUTHEADER::default();
        header.dwType = RIM_TYPEHID;
        header.dwSize = (h + 8 + reports.len()) as u32;
        let mut bytes = vec![0; h + 8 + reports.len()];
        unsafe {
            ptr::copy_nonoverlapping(
                (&header as *const RAWINPUTHEADER).cast::<u8>(),
                bytes.as_mut_ptr(),
                h,
            );
        }
        bytes[h..h + 4].copy_from_slice(&report_size.to_le_bytes());
        bytes[h + 4..h + 8].copy_from_slice(&count.to_le_bytes());
        bytes[h + 8..].copy_from_slice(reports);
        bytes
    }
    #[test]
    fn synthetic_mce_catalog_exposes_remote_binding_ids() {
        assert_eq!(mce_choice(0), Some((0x10209, "MCE_DETAILS")));
        assert_eq!(mce_choice(19), Some((0x100b5, "MCE_MEDIA_NEXTTRACK")));
        assert_eq!(mce_choice(21), None);
    }
    #[test]
    fn synthetic_hid_packet_maps_each_report_to_first_binding() {
        let b = packet(3, 2, &[1, 0xb5, 0, 1, 0xb6, 0]);
        let (_, data, size) = hid_payload(&b).unwrap();
        assert_eq!(
            map_reports(
                data,
                size,
                0,
                0,
                0x0c,
                1,
                &[921, 922, 923],
                &[0x100b5, 0x100b5, 0x100b6]
            ),
            vec![921, 923]
        );
        assert!(map_reports(data, size, 0, 0, 1, 6, &[921], &[0x100b5]).is_empty());
    }
    #[test]
    fn synthetic_mce_batch_preserves_duplicates_and_filters_unbound() {
        let data = [1, 0xb5, 0, 1, 0xff, 0, 1, 0xb6, 0, 1, 0xb5, 0];
        assert_eq!(
            map_reports(
                &data,
                3,
                0,
                0,
                12,
                1,
                &[921, 922, 923],
                &[0x100b5, 0x100b5, 0x100b6]
            ),
            vec![921, 923, 921]
        );
        assert!(map_reports(&data, 3, 0, 0, 12, 1, &[921], &[]).is_empty());
        assert!(map_reports(&data, 5, 0, 0, 12, 1, &[921], &[0x100b5]).is_empty());
        let mut philips = [0u8; 44];
        philips[20] = 0x4a;
        philips[21] = 1;
        philips[42] = 0x4a;
        assert_eq!(
            map_reports(&philips, 22, 0x471, 0x617, 0, 0, &[921], &[0x100b5]),
            vec![921]
        );
    }
    #[test]
    fn synthetic_hid_rejects_invalid_lengths_and_types() {
        let mut b = packet(3, 2, &[1, 0xb5, 0]);
        assert!(hid_payload(&b).is_none());
        b = packet(0, 1, &[]);
        assert!(hid_payload(&b).is_none());
        b = packet(3, u32::MAX, &[1, 0xb5, 0]);
        assert!(hid_payload(&b).is_none());
        b = packet(3, 1, &[1, 0xb5, 0]);
        b[0..4].copy_from_slice(&1u32.to_le_bytes());
        assert!(hid_payload(&b).is_none());
    }
}
