//! Shared menu mutations and isolated profile storage. Blood owns the transitions.
unsafe extern "C" {
    fn redux_settings_menu_view(
        id: i32,
        caption: i32,
        bars: i32,
        result: *mut i32,
        len: usize,
    ) -> i32;
    fn redux_settings_menu_flip(value: i32) -> i32;
}

pub fn view(id: u32, caption: &mut i32, bars: &mut i32) -> bool {
    let Ok(id) = i32::try_from(id) else {
        return false;
    };
    let mut next = [0; 2];
    if unsafe { redux_settings_menu_view(id, *caption, *bars, next.as_mut_ptr(), next.len()) } != 1
    {
        return false;
    }
    if *caption != next[0] {
        *caption = next[0];
        super::set("iCaptionMenuMode", *caption);
    }
    if *bars != next[1] {
        *bars = next[1];
        super::set("nCS", *bars);
    }
    true
}

pub fn clock(flag: &mut bool, milliseconds: bool) -> i32 {
    *flag = unsafe { redux_settings_menu_flip(i32::from(*flag)) } == 1;
    super::set(
        if milliseconds {
            "bShowMilliSecs"
        } else {
            "bRemainingTime"
        },
        i32::from(*flag),
    );
    i32::from(*flag)
}

pub fn pin(flag: &mut bool) {
    *flag = unsafe { redux_settings_menu_flip(i32::from(*flag)) } == 1;
    super::set("fFlybarOnTop", i32::from(*flag));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn view_clock_pin_persist_in_isolated_profile() {
        let keys = [
            ("iCaptionMenuMode", 0),
            ("nCS", 19),
            ("bShowMilliSecs", 0),
            ("bRemainingTime", 0),
            ("fFlybarOnTop", 0),
        ];
        if std::env::var_os("BLOOD_MENU_RELOAD_CHILD").is_some() {
            for (key, default) in keys {
                assert_eq!(
                    super::super::get(key, default),
                    match key {
                        "iCaptionMenuMode" => 2,
                        "nCS" => 3,
                        _ => 1,
                    }
                );
            }
            return;
        }
        let (mut caption, mut bars) = (0, 19);
        assert!(view(817, &mut caption, &mut bars));
        assert_eq!((caption, bars), (1, 19));
        assert!(view(822, &mut caption, &mut bars));
        assert_eq!((caption, bars), (1, 3));
        assert!(!view(826, &mut caption, &mut bars));
        assert_eq!((caption, bars), (1, 3));
        assert!(view(827, &mut caption, &mut bars));
        assert_eq!((caption, bars), (3, 0));
        assert!(view(828, &mut caption, &mut bars));
        assert_eq!((caption, bars), (2, 3));
        let (mut milliseconds, mut remaining, mut pinned) = (false, false, false);
        assert_eq!(clock(&mut milliseconds, true), 1);
        assert_eq!(clock(&mut milliseconds, true), 0);
        assert_eq!(clock(&mut milliseconds, true), 1);
        assert_eq!(clock(&mut remaining, false), 1);
        pin(&mut pinned);
        assert!(pinned);
        super::super::flush();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "settings::menu::tests::view_clock_pin_persist_in_isolated_profile",
            ])
            .env("BLOOD_SETTINGS_SHARED_TEST", "1")
            .env(
                "BLOOD_SETTINGS_TEST",
                super::super::path().unwrap().parent().unwrap(),
            )
            .env("BLOOD_MENU_RELOAD_CHILD", "1")
            .status()
            .unwrap();
        assert!(status.success());
    }
}
