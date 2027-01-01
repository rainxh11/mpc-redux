use super::*;
fn snapshot(id: &str) {
    CATALOG.with(|c| *c.borrow_mut() = vec![CatalogRow { id: crate::wide(id), group: crate::wide("DVD"), name: crate::wide("browse"), help: crate::wide(""), disabled: crate::wide(""), value: crate::wide(""), factory: crate::wide(""), kind: 5, choices: vec![], choice_ids: vec![] }]);
    CATALOG_EPOCH.with(|e| e.set(e.get().wrapping_add(1)));
}
#[test]
fn dvd_dialog_abi_transitions_and_persistence() {
    let id = crate::wide("network.dvd.browse");
    CATALOG.with(|c| c.borrow_mut().clear());
    assert_eq!(unsafe { mpc_catalog_is_dialog(id.as_ptr()) }, 0);
    assert_eq!(apply_dvd_dialog("network.dvd.browse", 1, |_, _| panic!("stale picker")), 0);
    snapshot("network.dvd.browse");
    assert_eq!(unsafe { mpc_catalog_is_dialog(id.as_ptr()) }, 1);
    assert_eq!(unsafe { mpc_catalog_is_dialog(std::ptr::null()) }, 0);
    assert_eq!(unsafe { mpc_catalog_set(id.as_ptr(), crate::wide("x").as_ptr()) }, 0);
    assert_eq!(unsafe { mpc_catalog_dialog(id.as_ptr(), 0) }, 0);
    assert_eq!(apply_dvd_dialog("network.dvd.browse", 0, |_, _| panic!("owner")), 0);
    DVD_TEST_PICKER.with(|p| *p.borrow_mut() = Some(Ok(Some("C:\\映画\\disc".into()))));
    assert_eq!(unsafe { mpc_catalog_dialog(id.as_ptr(), 1) }, 1);
    assert_eq!(dvd_path(), "C:\\映画\\disc");
    assert_eq!(initial().dvd_path, dvd_path());
    extern "C" fn capture(ctx: *mut c_void, value: *const u16, len: usize) {
        let output = unsafe { &mut *ctx.cast::<String>() };
        *output = String::from_utf16(unsafe { std::slice::from_raw_parts(value, len) }).unwrap();
    }
    let (mut folder, mut masks) = (String::new(), String::new());
    assert_eq!(crate::disc::mpc_disc_options((&mut folder as *mut String).cast(), (&mut masks as *mut String).cast(), capture), 1);
    assert_eq!(folder, dvd_path());
    assert!(masks.is_empty());
    assert_eq!(apply_dvd_dialog("network.dvd.browse", 1, |_, prior| { assert_eq!(prior, "C:\\映画\\disc"); Ok(None) }), 1);
    assert_eq!(apply_dvd_dialog("network.dvd.browse", 1, |_, _| Ok(Some("bad\0path".into()))), 0);
    assert_eq!(apply_dvd_dialog("network.dvd.browse", 1, |_, _| Ok(Some(String::new()))), 0);
    STATE.with(|s| s.borrow_mut().profile_error = Some("test profile failure".into()));
    assert_eq!(apply_dvd_dialog("network.dvd.browse", 1, |_, _| Ok(Some("C:\\other".into()))), 0);
    STATE.with(|s| s.borrow_mut().profile_error = None);
    assert_eq!(apply_dvd_dialog("network.dvd.browse", 1, |_, _| { snapshot("network.dvd.browse"); Ok(Some("stale".into())) }), 0);
    assert_eq!(dvd_path(), "C:\\映画\\disc");
    let mut output = [0u8; 16];
    assert_eq!(unsafe { redux_settings_dvd_decode(b"d\t00".as_ptr(), 4, output.as_mut_ptr(), output.len()) }, -1);
    assert_eq!(unsafe { redux_settings_dvd_decode(b"d\tzz".as_ptr(), 4, output.as_mut_ptr(), output.len()) }, -1);
    assert_eq!(unsafe { redux_settings_dvd_decode(b"d\t1".as_ptr(), 3, output.as_mut_ptr(), output.len()) }, -1);
    assert_eq!(dvd_source_folder(r"C:\disc\VIDEO_TS.IFO"), Some(r"C:\disc"));
    assert_eq!(dvd_source_folder(r"C:\disc"), Some("C:\\"));
    assert_eq!(dvd_source_folder("C:\\disc\\"), Some(r"C:\disc"));
    assert_eq!(dvd_source_folder("relative"), Some(""));
    assert_eq!(dvd_source_folder(r"\\server\share\disc"), Some(r"\\server\share"));
    assert_eq!(dvd_source_folder("C:\\"), Some("C:\\"));
}
