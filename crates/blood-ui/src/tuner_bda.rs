//! Read-only BDA category discovery. This never binds or opens a filter.
use std::{ffi::c_void, ptr};

#[repr(C)]
#[derive(Copy, Clone)]
struct Guid { a: u32, b: u16, c: u16, d: [u8; 8] }
const SYSTEM_DEVICE_ENUM: Guid = Guid { a:0x62be5d10,b:0x60eb,c:0x11d0,d:[0xbd,0x3b,0,0xa0,0xc9,0x11,0xce,0x86] };
const CREATE_DEV_ENUM: Guid = Guid { a:0x29840822,b:0x5b84,c:0x11d0,d:[0xbd,0x3b,0,0xa0,0xc9,0x11,0xce,0x86] };
const BDA_TUNER: Guid = Guid { a:0x71985f48,b:0x1ca1,c:0x11d3,d:[0x9c,0xc8,0,0xc0,0x4f,0x79,0x71,0xe0] };
const BDA_RECEIVER: Guid = Guid { a:0xfd0a5af4,b:0xb41d,c:0x11d2,d:[0x9c,0x95,0,0xc0,0x4f,0x79,0x71,0xe0] };
#[repr(C)]
struct UnknownVtable { query: usize, add_ref: usize, release: unsafe extern "system" fn(*mut c_void)->u32 }
#[repr(C)]
struct CreateDevEnumVtable { base: UnknownVtable, create: unsafe extern "system" fn(*mut c_void,*const Guid,*mut *mut c_void,u32)->i32 }
#[repr(C)]
struct EnumMonikerVtable { base: UnknownVtable, next: unsafe extern "system" fn(*mut c_void,u32,*mut *mut c_void,*mut u32)->i32 }
#[link(name="ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved:*mut c_void, flags:u32)->i32;
    fn CoUninitialize();
    fn CoCreateInstance(class:*const Guid, outer:*mut c_void, context:u32, interface:*const Guid, out:*mut *mut c_void)->i32;
}
struct Com(*mut c_void);
impl Drop for Com {
    fn drop(&mut self) { if !self.0.is_null() { unsafe { let table=*(self.0 as *mut *const UnknownVtable); ((*table).release)(self.0); } } }
}
struct Apartment(bool);
impl Drop for Apartment { fn drop(&mut self) { if self.0 { unsafe { CoUninitialize() } } } }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capability { pub network_tuners: u32, pub receiver_components: u32 }
fn category(system:&Com, category:&Guid) -> Result<u32,String> {
    unsafe {
        let table=*(system.0 as *mut *const CreateDevEnumVtable);
        let mut object=ptr::null_mut();
        let hr=((*table).create)(system.0,category,&mut object,0);
        if hr==1 { return Ok(0); }
        if hr<0 || object.is_null() { return Err(format!("BDA category enumeration failed (0x{:08X})",hr as u32)); }
        let enumerator=Com(object);
        let table=*(enumerator.0 as *mut *const EnumMonikerVtable);
        let mut count=0;
        loop {
            let mut item=ptr::null_mut(); let mut fetched=0;
            let hr=((*table).next)(enumerator.0,1,&mut item,&mut fetched);
            if hr==1 { break; }
            if hr<0 || fetched!=1 || item.is_null() { return Err(format!("BDA moniker enumeration failed (0x{:08X})",hr as u32)); }
            let _item=Com(item);
            count+=1;
            if count>4096 { return Err("Too many BDA devices".into()); }
        }
        Ok(count)
    }
}
/// Counts registered BDA tuner and receiver monikers, without binding a moniker.
/// The result identifies registered categories, not device health or graph support.
pub fn discover() -> Result<Capability,String> {
    unsafe {
        let hr=CoInitializeEx(ptr::null_mut(),0);
        if hr<0 && hr != 0x80010106u32 as i32 { return Err(format!("COM initialization failed (0x{:08X})",hr as u32)); }
        let _apartment=Apartment(hr>=0);
        let mut object=ptr::null_mut();
        let hr=CoCreateInstance(&SYSTEM_DEVICE_ENUM,ptr::null_mut(),1,&CREATE_DEV_ENUM,&mut object);
        if hr<0 || object.is_null() { return Err(format!("DirectShow enumeration unavailable (0x{:08X})",hr as u32)); }
        let system=Com(object);
        Ok(Capability { network_tuners:category(&system,&BDA_TUNER)?, receiver_components:category(&system,&BDA_RECEIVER)? })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bda_category_identifiers_match_windows_sdk() {
        assert_eq!(BDA_TUNER.a,0x71985f48); assert_eq!(BDA_RECEIVER.a,0xfd0a5af4);
        assert_eq!(BDA_TUNER.d,[0x9c,0xc8,0,0xc0,0x4f,0x79,0x71,0xe0]);
    }
}

// One process-wide owner prevents a scan and live playback from opening the same tuner concurrently.
static BUSY:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
static POISONED:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
pub(super) struct RuntimeGuard;
impl RuntimeGuard {
    pub fn acquire()->Result<Self,String> {
        use std::sync::atomic::Ordering;
        if POISONED.load(Ordering::Acquire) {return Err("A tuner driver did not shut down; restart the application".into());}
        BUSY.compare_exchange(false,true,Ordering::AcqRel,Ordering::Acquire).map_err(|_|"The tuner is already in use".to_string())?;
        if POISONED.load(Ordering::Acquire) { BUSY.store(true,Ordering::Release);return Err("A tuner driver did not shut down; restart the application".into()); }
        Ok(Self)
    }
}
pub(super) fn poison() {POISONED.store(true,std::sync::atomic::Ordering::Release);}
impl Drop for RuntimeGuard { fn drop(&mut self) { if !POISONED.load(std::sync::atomic::Ordering::Acquire) { BUSY.store(false,std::sync::atomic::Ordering::Release); } } }
