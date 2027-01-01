use std::path::Path;
unsafe extern "C" { fn redux_navigation_hidden_record(data:*const u8,len:usize)->i32; }
pub(super) fn read(root: &Path) -> bool {
    let data = match std::fs::read(root.join("blood-navigation-v1.txt")) {
        Ok(data) => data,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return false,
        Err(e) => { crate::set_error(&format!("Could not read navigation preference: {e}")); return false; }
    };
    match unsafe { redux_navigation_hidden_record(data.as_ptr(),data.len()) } {
        0 => false, 1 => true,
        _ => { crate::set_error("Invalid navigation preference."); false }
    }
}
pub(super) fn write(root: &Path, hidden: bool) -> Result<(), String> {
    use std::io::Write;
    std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let file=root.join("blood-navigation-v1.txt");
    for n in 0..1000 {
        let temporary=root.join(format!("blood-navigation-{}-{n}.tmp",std::process::id()));
        let mut f=match std::fs::OpenOptions::new().write(true).create_new(true).open(&temporary) {
            Ok(f)=>f, Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>continue,
            Err(e)=>return Err(e.to_string()),
        };
        let result=(|| { f.write_all(if hidden {b"1\n"} else {b"0\n"})?; f.sync_all()?; drop(f); std::fs::rename(&temporary,&file) })();
        if result.is_err() { let _=std::fs::remove_file(&temporary); }
        return result.map_err(|e|e.to_string());
    }
    Err("Could not reserve a navigation preference file".into())
}
