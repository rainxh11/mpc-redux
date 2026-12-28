//! Windows Credential Manager owns the key. Settings snapshots only contain a status label.
use windows_sys::Win32::{
    Foundation::{ERROR_NOT_FOUND, GetLastError},
    Security::Credentials::*,
};

const TARGET: &str = "MPC-REDUX/SubSource";

pub(crate) fn read() -> Result<Option<String>, String> {
    read_from(TARGET)
}

fn read_from(name: &str) -> Result<Option<String>, String> {
    let target: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let mut raw = std::ptr::null_mut();
    // SAFETY: the target is NUL terminated. CredReadW lends a single allocation
    // containing the blob until CredFree, so copy the bytes before freeing it.
    unsafe {
        if CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut raw) == 0 {
            return if GetLastError() == ERROR_NOT_FOUND {
                Ok(None)
            } else {
                Err("Could not read Windows Credential Manager.".into())
            };
        }
        let entry = &*raw;
        let key = if entry.CredentialBlob.is_null() || entry.CredentialBlobSize == 0 {
            None
        } else {
            std::str::from_utf8(std::slice::from_raw_parts(
                entry.CredentialBlob,
                entry.CredentialBlobSize as usize,
            ))
            .ok()
            .map(str::to_owned)
        };
        CredFree(raw.cast());
        Ok(key)
    }
}

pub(crate) fn save(value: &str) -> Result<(), String> {
    save_to(TARGET, value.trim())
}

fn save_to(name: &str, value: &str) -> Result<(), String> {
    let mut target: Vec<u16> = name.encode_utf16().chain([0]).collect();
    if value.len() > 2560 || !value.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("Enter the API key without spaces.".into());
    }
    // SAFETY: CredWriteW copies the provided buffer synchronously. No pointer escapes.
    let ok = unsafe {
        if value.is_empty() {
            CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) != 0
                || GetLastError() == ERROR_NOT_FOUND
        } else {
            let entry = CREDENTIALW {
                Type: CRED_TYPE_GENERIC,
                TargetName: target.as_mut_ptr(),
                CredentialBlobSize: value.len() as u32,
                CredentialBlob: value.as_ptr().cast_mut(),
                Persist: CRED_PERSIST_LOCAL_MACHINE,
                ..Default::default()
            };
            CredWriteW(&entry, 0) != 0
        }
    };
    ok.then_some(())
        .ok_or_else(|| "Could not update Windows Credential Manager.".into())
}

#[cfg(test)]
#[test]
fn test_credential_round_trip() {
    let name = format!("MPC-REDUX/Test-SubSource-{}", std::process::id());
    assert!(read_from(&name).unwrap().is_none());
    save_to(&name, "test-only").unwrap();
    let saved = read_from(&name);
    save_to(&name, "").unwrap();
    assert_eq!(saved.unwrap().as_deref(), Some("test-only"));
    assert!(read_from(&name).unwrap().is_none());
}
