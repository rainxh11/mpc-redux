//! Persist native settings only after the entire backup has been written.
use std::{fs, os::windows::ffi::OsStrExt, path::Path};

unsafe extern "C" {
    fn mpc_export_settings(stage: *const u16, destination: *const u16, registry: i32) -> i32;
}

pub(super) fn save(path: &Path) -> Result<(), String> {
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    publish(path, |stage, registry| {
        let format = if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("toml"))
        {
            2
        } else {
            registry.into()
        };
        // SAFETY: called synchronously on the MPC-BE STA. Both buffers are
        // NUL-terminated, owned for this call, and never retained.
        match unsafe { mpc_export_settings(wide(stage).as_ptr(), wide(path).as_ptr(), format) } {
            1 => Ok(()),
            2 => {
                let config = mpc_preferences::config::config_path()
                    .ok_or("The profile location changed. Choose a new export file.")?;
                if fs::canonicalize(path)
                    .is_ok_and(|p| fs::canonicalize(&config).is_ok_and(|c| c == p))
                {
                    return Err("Choose a backup file other than the current settings file.".into());
                }
                fs::copy(config, stage)
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            }
            -1 => Err("The profile location changed. Choose a new export file.".into()),
            -2 => Err("Choose a backup file other than the current settings file.".into()),
            _ => Err("Could not export the native settings.".into()),
        }
    })
}

fn publish(
    path: &Path,
    write: impl FnOnce(&Path, bool) -> Result<(), String>,
) -> Result<(), String> {
    let registry = match path.extension() {
        Some(ext) if ext.eq_ignore_ascii_case("ini") || ext.eq_ignore_ascii_case("toml") => false,
        Some(ext) if ext.eq_ignore_ascii_case("reg") => true,
        _ => return Err("Choose a TOML, INI or registry file.".into()),
    };
    let parent = path
        .parent()
        .filter(|p| p.is_absolute())
        .ok_or("Choose a full path for the settings backup.")?;
    let stage = tempfile::Builder::new()
        .prefix(".mpc-redux-settings-")
        .tempfile_in(parent)
        .map_err(|e| format!("Could not create the settings backup. {e}"))?
        .into_temp_path();
    write(&stage, registry)?;
    let file = fs::OpenOptions::new()
        .write(true)
        .open(&stage)
        .map_err(|e| format!("Could not reopen the settings backup. {e}"))?;
    if file.metadata().map_err(|e| e.to_string())?.len() == 0 {
        return Err("The exported settings file was empty.".into());
    }
    file.sync_all()
        .map_err(|e| format!("Could not finish the settings backup. {e}"))?;
    drop(file);
    stage
        .persist(path)
        .map_err(|e| format!("Could not save the settings backup. {}", e.error))
}

#[cfg(test)]
mod tests {
    use super::publish;
    use std::{fs, os::windows::fs::OpenOptionsExt};

    #[test]
    fn native_backup_failure_or_locked_target_preserves_previous_contents() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("Réglages 日本語.ini");
        fs::write(&target, b"original").unwrap();
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&target)
            .unwrap();
        assert!(
            publish(&target, |path, _| {
                fs::write(path, b"new").unwrap();
                Ok(())
            })
            .is_err()
        );
        drop(lock);
        assert!(publish(&target, |_, _| Ok(())).is_err());
        assert!(
            publish(&target, |path, registry| {
                assert!(!registry);
                fs::write(path, b"partial").unwrap();
                Err("write failed".into())
            })
            .is_err()
        );
        assert_eq!(fs::read(target).unwrap(), b"original");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn native_backup_only_publishes_the_completed_format() {
        let dir = tempfile::tempdir().unwrap();
        for (name, is_reg) in [("sound.INI", false), ("display.reg", true)] {
            let target = dir.path().join(name);
            fs::write(&target, b"previous").unwrap();
            publish(&target, |path, registry| {
                assert_eq!(registry, is_reg);
                assert_eq!(path.parent(), target.parent());
                assert_ne!(path, target);
                fs::write(path, b"complete").unwrap();
                assert_eq!(fs::read(&target).unwrap(), b"previous");
                Ok(())
            })
            .unwrap();
            assert_eq!(fs::read(target).unwrap(), b"complete");
        }
        assert!(publish(&dir.path().join("not-settings.exe"), |_, _| unreachable!()).is_err());
    }
}
