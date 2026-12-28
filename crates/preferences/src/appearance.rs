use super::*;

#[test]
fn ordered_color_tokens_are_complete() {
    assert_eq!(
        THEMES.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
        [
            "canopy",
            "slate",
            "fjord",
            "ember",
            "porcelain",
            "orbit",
            "iris",
            "signal",
            "mist",
            "tide"
        ]
    );
    assert_eq!(THEMES[0].accent, 0x91f5bd);
    assert_eq!(THEMES[4].video_accent, 0x86c1ff);
    assert_eq!(THEMES[8].video_accent, 0xffb9d0);
    for theme in THEMES.iter() {
        assert_eq!(theme.light, matches!(&*theme.id, "porcelain" | "mist"));
        assert_ne!(theme.panel, theme.text);
        assert_ne!(theme.accent, theme.on_accent);
        assert_eq!(theme.video_text, 0xffffff);
    }
}

#[test]
fn every_palette_has_two_distinct_readable_variants() {
    fn luminance(color: u32) -> f64 {
        let channel = |shift: u32| {
            let v = f64::from((color >> shift) & 255) / 255.;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
    }
    let contrast = |a, b| {
        let (x, y) = (luminance(a), luminance(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    };
    assert_eq!(VARIANTS.len(), THEMES.len());
    for palette in THEMES.iter() {
        for light in [false, true] {
            let t = Theme::palette(&palette.id, light);
            assert_eq!(t.light, light);
            assert_eq!(t.name, palette.name);
            assert_eq!(t.video_accent, palette.video_accent);
            assert_eq!(luminance(t.panel) > 0.5, light);
            for surface in [t.base, t.panel, t.raised] {
                for ink in [t.text, t.muted, t.accent] {
                    assert!(
                        contrast(surface, ink) >= 4.5,
                        "{} {surface:x} {ink:x}",
                        t.name
                    );
                }
            }
            assert!(contrast(t.accent, t.on_accent) >= 4.5, "{}", t.name);
            let prefs = Appearance {
                palette: t.id.clone(),
                ..Default::default()
            };
            let resolved = InterfaceStyle {
                dark: 0,
                dialogs: 0,
                title: 0,
                menus: 0,
                ..Default::default()
            }
            .resolve(&prefs, light);
            assert_eq!(
                (&resolved.player, &resolved.dialog, &resolved.menu),
                (t, t, t)
            );
        }
    }
}

#[cfg(debug_assertions)]
#[test]
fn each_preview_paints_the_selected_palette_including_both_system_halves() {
    let (_dir, store, mut cx) = show(Snapshot::default());
    for palette in THEMES.iter() {
        store.update(&mut cx, |s, cx| {
            s.prefs.appearance.palette.clone_from(&palette.id);
            s.changed(cx);
        });
        draw(&mut cx);
        let light = Theme::palette(&palette.id, true);
        let dark = Theme::palette(&palette.id, false);
        let (quads, scale) = cx.update(|w, _| (w.painted_quads(), w.scale_factor()));
        for (card, x, color) in [
            ("Color mode Light", 0.6, light.panel),
            ("Color mode Dark", 0.6, dark.panel),
            ("Color mode System", 0.3, dark.panel),
            ("Color mode System", 0.75, light.panel),
        ] {
            let bounds = cx.debug_bounds(card).unwrap();
            let sample = gpui::point(
                bounds.left() + bounds.size.width * x,
                bounds.top() + px(55.),
            )
            .scale(scale);
            let surface = quads.iter().filter(|q| {
                q.bounds.contains(&sample)
                    && q.content_mask.bounds.contains(&sample)
                    && q.bounds.size.height.0 < 94. * scale
                    && q.background.as_solid() == Some(gpui::rgb(color).into())
            });
            assert!(surface.count() > 0, "{} {card} {x}", palette.id);
        }
    }
}

#[cfg(debug_assertions)]
#[test]
fn color_mode_previews_follow_the_palette_and_system_without_overwriting_the_user_choice() {
    use gpui::WindowAppearance::*;
    let (dir, store, mut cx) = show(Snapshot::default());
    let system = |cx: &mut VisualTestContext, appearance| {
        store.update(cx, |s, cx| s.set_system_appearance(appearance, cx));
        draw(cx);
    };
    let check = |cx: &VisualTestContext, mode, palette, light| {
        store.read_with(cx, |s, _| {
            assert_eq!(s.appearance().color_mode, mode);
            let t = Theme::palette(palette, light);
            let all = s.themes();
            assert_eq!((&all.player, &all.dialog, &all.menu), (t, t, t));
        });
    };
    check(&cx, ColorMode::System, "canopy", false);
    system(&mut cx, Light);
    check(&cx, ColorMode::System, "canopy", true);
    click(&mut cx, "Color mode Dark");
    click(&mut cx, "Ember");
    system(&mut cx, Dark);
    system(&mut cx, VibrantLight);
    check(&cx, ColorMode::Dark, "ember", false);
    click(&mut cx, "Color mode Light");
    system(&mut cx, VibrantDark);
    check(&cx, ColorMode::Light, "ember", true);
    cx.executor().advance_clock(Duration::from_millis(310));
    cx.run_until_parked();
    let saved = Preferences::load(&dir.path().join("settings.json"));
    assert_eq!(saved.appearance.color_mode, ColorMode::Light);
    assert_eq!(saved.appearance.palette, "ember");
    cx.simulate_keystrokes("right");
    draw(&mut cx);
    check(&cx, ColorMode::Dark, "ember", false);
    cx.simulate_resize(size(px(420.), px(420.)));
    draw(&mut cx);
    let cards = ["Color mode Light", "Color mode Dark", "Color mode System"]
        .map(|id| cx.debug_bounds(id).unwrap());
    for pair in cards.windows(2) {
        assert_eq!(pair[0].top(), pair[1].top());
        assert!(pair[0].right() < pair[1].left());
        assert!(pair[0].size.width >= px(96.));
    }
    assert!(cards[2].right() < px(420.));
    click(&mut cx, "Color mode System");
    check(&cx, ColorMode::System, "ember", false);
    system(&mut cx, Light);
    check(&cx, ColorMode::System, "ember", true);
}

#[test]
fn first_launch_and_invalid_preferences_are_safe() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let defaults = Appearance::default();
    assert_eq!(defaults.palette, "canopy");
    assert_eq!(defaults.acrylic_opacity, 0.78);
    assert!(defaults.chapter_markers && defaults.seek_previews);
    assert!(!defaults.reduce_motion && !defaults.reduce_transparency);
    assert_eq!(Preferences::load(&path).appearance, defaults);
    fs::write(&path, b"{").unwrap();
    assert_eq!(Preferences::load(&path).appearance, defaults);
    fs::write(
        &path,
        r#"{"appearance":{"palette":"missing","acrylic_opacity":0.05,"chapter_markers":false}}"#,
    )
    .unwrap();
    let prefs = Preferences::load(&path);
    assert_eq!(prefs.appearance.palette, "canopy");
    assert_eq!(prefs.appearance.acrylic_opacity, 0.60);
    assert!(!prefs.appearance.chapter_markers);
    assert!(prefs.appearance.seek_previews);
}

#[test]
fn atomic_replacements_restore_every_palette_page_and_switch() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("subfolder/appearance.json");
    for theme in THEMES.iter() {
        let mut prefs = Preferences {
            page: Page::Chapters,
            ..Default::default()
        };
        prefs.appearance = Appearance {
            color_mode: if theme.light {
                ColorMode::Light
            } else {
                ColorMode::Dark
            },
            use_interface_overrides: false,
            overlay: OverlayMode::Always,
            palette: theme.id.clone(),
            acrylic_opacity: 0.96,
            chapter_markers: false,
            seek_previews: false,
            reduce_motion: true,
            reduce_transparency: true,
        };
        prefs.save(&path).unwrap();
        let s = Store::new(path.clone(), Snapshot::default(), |_, _| Ok(()));
        assert_eq!(s.theme(), theme);
        assert_eq!(s.prefs.page, Page::Chapters);
        assert_eq!(s.appearance(), &prefs.appearance);
    }
    assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
}

#[test]
fn failed_save_keeps_session_state_and_retry_succeeds() {
    let dir = tempfile::tempdir().unwrap();
    let block = dir.path().join("not-a-directory");
    fs::write(&block, "").unwrap();
    let mut store = Store::new(block.join("settings.json"), Snapshot::default(), |_, _| {
        Ok(())
    });
    store.prefs.appearance.palette = "fjord".into();
    store.dirty = true;
    assert!(store.flush().is_err());
    assert_eq!(store.theme().id, "fjord");
    assert!(store.dirty && store.save_error.is_some());
    fs::remove_file(&block).unwrap();
    store.flush().unwrap();
    assert!(!store.dirty && store.save_error.is_none());
    assert_eq!(Preferences::load(&store.path).appearance.palette, "fjord");
}

#[test]
fn editor_preserves_text_and_rejects_invalid_numbers() {
    assert_eq!(Value::Int(0).parse(" -23 "), Ok(Value::Int(-23)));
    assert!(Value::Int(0).parse("1.5").is_err());
    assert!(Value::Int(0).parse("9223372036854775808").is_err());
    assert_eq!(Value::Float(0.).parse("1.25"), Ok(Value::Float(1.25)));
    for bad in ["NaN", "-inf", "1e9999", ""] {
        assert!(Value::Float(0.).parse(bad).is_err());
    }
    let text = " 字幕 🎞 ";
    assert_eq!(
        Value::Text(String::new()).parse(text),
        Ok(Value::Text(text.into()))
    );
}

#[test]
fn shortcut_conflicts_exclude_self_and_unbound_and_clear_every_colliding_command() {
    let mut snapshot = Snapshot::default();
    for (id, key) in [("a", "space"), ("b", "CTRL-k"), ("c", "ctrl-k"), ("d", "")] {
        snapshot.shortcuts.push(Shortcut {
            id: id.into(),
            label: id.into(),
            key: key.into(),
            default: key.into(),
        });
    }
    assert!(snapshot.conflicts("a", "space").is_empty());
    assert!(snapshot.conflicts("a", "").is_empty());
    let clear = snapshot.conflicts("a", "ctrl-k");
    assert_eq!(clear, ["b", "c"]);
    snapshot.accept(Change::Bind {
        id: "a".into(),
        key: "ctrl-k".into(),
        clear,
    });
    assert_eq!(
        snapshot
            .shortcuts
            .iter()
            .map(|s| s.key.as_str())
            .collect::<Vec<_>>(),
        ["ctrl-k", "", "", ""]
    );
    assert_eq!(snapshot.shortcuts[0].default, "space");
}

#[test]
fn track_selection_is_scoped_by_kind() {
    let mut snapshot = Snapshot::default();
    for (kind, id, selected) in [
        (TrackKind::Audio, 1, true),
        (TrackKind::Subtitle, 1, true),
        (TrackKind::Subtitle, -1, false),
    ] {
        snapshot.tracks.push(Track {
            kind,
            id,
            label: "track".into(),
            selected,
            path: None,
        });
    }
    snapshot.accept(Change::SelectTrack {
        kind: TrackKind::Subtitle,
        id: -1,
    });
    assert_eq!(
        snapshot
            .tracks
            .iter()
            .map(|t| t.selected)
            .collect::<Vec<_>>(),
        [true, false, true]
    );
}

#[test]
fn chapter_times_floor_without_wrapping_hours() {
    use window::editor::timestamp;
    assert_eq!(timestamp(3_599_999, false), "59:59");
    assert_eq!(timestamp(3_600_000, true), "01:00:00");
    assert_eq!(timestamp(360_000_999, true), "100:00:00");
    assert_eq!(timestamp(1_234, true), "00:00:01");
}

#[cfg(debug_assertions)]
use gpui::{AppContext, Entity, Modifiers, TestAppContext, VisualTestContext, px, size};

#[cfg(debug_assertions)]
fn show(data: Snapshot) -> (tempfile::TempDir, Entity<Store>, VisualTestContext) {
    show_with(data, |_, _| Ok(()))
}

#[cfg(debug_assertions)]
pub(super) fn option(page: Page, group: &str, label: &str, value: Value) -> Setting {
    Setting {
        page,
        id: label.into(),
        group: group.into(),
        label: label.into(),
        description: String::new(),
        value: value.clone(),
        default: value,
        choices: vec![],
        unavailable: None,
    }
}

#[cfg(debug_assertions)]
#[test]
fn picture_adjustments_stay_in_the_editor_until_saved() {
    let data = Snapshot {
        options: vec![option(
            Page::Video,
            "Color correction",
            "Hue",
            Value::Int(0),
        )],
        ..Snapshot::default()
    };
    let (_dir, store, mut cx) = show(data);
    click(&mut cx, "Video");
    click(&mut cx, "Hue · 0");
    click(&mut cx, "Adjust Hue");
    cx.simulate_keystrokes("home pageup");
    draw(&mut cx);
    assert_eq!(
        cx.update(|_, cx| store.read(cx).snapshot.options[0].value.clone()),
        Value::Int(0)
    );
    click(&mut cx, "Save");
    assert_eq!(
        cx.update(|_, cx| store.read(cx).snapshot.options[0].value.clone()),
        Value::Int(-175)
    );
    click(&mut cx, "Hue · -175");
    click(&mut cx, "Adjust Hue");
    cx.simulate_keystrokes("end");
    click(&mut cx, "Cancel");
    assert_eq!(
        cx.update(|_, cx| store.read(cx).snapshot.options[0].value.clone()),
        Value::Int(-175)
    );
}

#[cfg(debug_assertions)]
#[test]
fn playlist_font_slider_matches_native_bounds() {
    let data = Snapshot {
        options: vec![Setting {
            id: "catalog.general.playlistfont".into(),
            ..option(
                Page::Player,
                "Interface",
                "Playlist font size (%)",
                Value::Int(125),
            )
        }],
        ..Snapshot::default()
    };
    let (_dir, store, mut cx) = show(data);
    click(&mut cx, "Player");
    for (label, key, expected) in [
        ("Playlist font size (%) · 125", "end", 200),
        ("Playlist font size (%) · 200", "home", 100),
    ] {
        click(&mut cx, label);
        click(&mut cx, "Adjust Playlist font size (%)");
        cx.simulate_keystrokes(key);
        click(&mut cx, "Save");
        assert_eq!(
            cx.update(|_, cx| store.read(cx).snapshot.options[0].value.clone()),
            Value::Int(expected)
        );
    }
}

#[cfg(debug_assertions)]
#[test]
fn external_logo_preview_stays_local_until_saved() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    static REQUESTS: AtomicUsize = AtomicUsize::new(0);
    fn preview(path: &str) -> Option<Arc<gpui::RenderImage>> {
        REQUESTS.fetch_add(1, Ordering::Relaxed);
        if path == "bad" {
            return None;
        }
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="20"><rect width="48" height="20"/></svg>"#;
        gpui::Image::from_bytes(gpui::ImageFormat::Svg, svg.to_vec())
            .to_image_data(gpui::SvgRenderer::new(Arc::new(())))
            .ok()
    }
    let data = Snapshot {
        options: vec![Setting {
            id: "catalog.general.logopath".into(),
            ..option(
                Page::Player,
                "Logo",
                "External logo file",
                Value::Text("first.png".into()),
            )
        }],
        ..Snapshot::default()
    };
    let (_dir, store, mut cx) = show_with(data, |change, _| {
        if matches!(change, Change::Set { value: Value::Text(path), .. } if path == "bad") {
            Err("Invalid image".into())
        } else {
            Ok(())
        }
    });
    cx.update(|_, cx| store.update(cx, |s, _| s.logo_preview = Some(preview)));
    let saved = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| store.read(cx).snapshot.options[0].value.clone())
    };
    click(&mut cx, "Player");
    click(&mut cx, "External logo file · first.png");
    draw(&mut cx);
    assert!(cx.debug_bounds("Logo preview").is_some());
    cx.simulate_keystrokes("ctrl-a b a d");
    draw(&mut cx);
    assert!(cx.debug_bounds("Logo preview").is_none());
    assert_eq!(REQUESTS.load(Ordering::Relaxed), 1);
    click(&mut cx, "Preview logo");
    assert_eq!(REQUESTS.load(Ordering::Relaxed), 2);
    assert!(cx.debug_bounds("Logo preview").is_none());
    click(&mut cx, "Save");
    assert_eq!(saved(&mut cx), Value::Text("first.png".into()));
    click(&mut cx, "Choose logo image");
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.directories && !options.multiple);
        Some(vec!["new logo.png".into()])
    });
    cx.run_until_parked();
    draw(&mut cx);
    assert!(cx.debug_bounds("Logo preview").is_some());
    click(&mut cx, "Choose logo image");
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();
    draw(&mut cx);
    assert_eq!(REQUESTS.load(Ordering::Relaxed), 3);
    assert!(cx.debug_bounds("Logo preview").is_some());
    assert_eq!(saved(&mut cx), Value::Text("first.png".into()));
    click(&mut cx, "Save");
    assert_eq!(saved(&mut cx), Value::Text("new logo.png".into()));
}

#[cfg(debug_assertions)]
#[test]
fn subtitle_preview_preserves_the_frame_and_refreshes_only_on_accepted_changes() {
    use std::{cell::RefCell, rc::Rc};
    let data = Snapshot {
        options: vec![
            option(
                Page::Subtitles,
                "Subtitle font",
                "Italic",
                Value::Bool(false),
            ),
            option(
                Page::Subtitles,
                "Subtitle font",
                "Font family",
                Value::Text("Arial".into()),
            ),
            option(
                Page::Subtitles,
                "Rendering",
                "Override placement",
                Value::Bool(false),
            ),
            option(Page::Video, "Video", "Zoom", Value::Int(0)),
        ],
        ..Snapshot::default()
    };
    let mut reject = true;
    let (_dir, store, mut cx) = show_with(data, move |_, _| {
        if std::mem::take(&mut reject) {
            Err("Not applied".into())
        } else {
            Ok(())
        }
    });
    let samples = Rc::new(RefCell::new(Vec::new()));
    let rendered = samples.clone();
    cx.update(|_, cx| {
        store.update(cx, |s, cx| {
            let renderer = cx.svg_renderer();
            let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="160" height="90">
                <rect width="160" height="90"/></svg>"#;
            let image = gpui::Image::from_bytes(gpui::ImageFormat::Svg, svg.to_vec());
            s.subtitle_sample = Some(Box::new(move || {
                let frame = image.to_image_data(renderer.clone()).unwrap();
                rendered.borrow_mut().push(frame.clone());
                Some(frame)
            }));
        })
    });
    draw(&mut cx);
    assert!(samples.borrow().is_empty());
    click(&mut cx, "Subtitles");
    let normal = cx.debug_bounds("Subtitle preview").unwrap();
    assert_eq!(normal.size, size(px(352.), px(198.)));
    assert!(normal.bottom() < cx.debug_bounds("Italic").unwrap().top());
    assert_eq!(samples.borrow().len(), 1);
    assert!(cx.update(|w, _| w.has_image_atlas_entry(&samples.borrow()[0])));
    click(&mut cx, "Italic");
    assert_eq!(samples.borrow().len(), 1);
    click(&mut cx, "Dismiss");
    click(&mut cx, "Italic");
    assert_eq!(samples.borrow().len(), 2);
    draw(&mut cx);
    assert!(!cx.update(|w, _| w.has_image_atlas_entry(&samples.borrow()[0])));
    click(&mut cx, "Reset subtitle style");
    click(&mut cx, "Reset subtitle style");
    assert_eq!(samples.borrow().len(), 4);
    for (index, value) in [(2, Value::Bool(true)), (3, Value::Int(1))] {
        cx.update(|_, cx| {
            store.update(cx, |s, cx| {
                let mut next = s.snapshot.clone();
                next.options[index].value = value;
                s.replace(next, cx);
            })
        });
        draw(&mut cx);
        assert_eq!(samples.borrow().len(), 5);
    }
    click(&mut cx, "Choose section");
    click(&mut cx, "Subtitle style");
    cx.simulate_resize(size(px(420.), px(420.)));
    draw(&mut cx);
    let compact = cx.debug_bounds("Subtitle preview").unwrap();
    assert_eq!(compact.size.width, px(200.));
    assert!((compact.size.height - px(112.5)).abs() <= px(0.5));
    assert!(compact.bottom() <= px(395.), "{compact:?}");
    assert!(cx.debug_bounds("Reset subtitle style").unwrap().right() < compact.left());
    click(&mut cx, "Search subtitle style");
    cx.simulate_keystrokes("p r e v i e w");
    draw(&mut cx);
    assert!(cx.debug_bounds("Subtitle preview").is_some());
    assert!(cx.debug_bounds("Italic").is_none());
    assert_eq!(samples.borrow().len(), 5);
}

#[cfg(debug_assertions)]
#[test]
fn subtitle_style_swatches_validate_input_and_reset_all_style_groups() {
    let data = Snapshot {
        options: vec![
            option(
                Page::Subtitles,
                "Subtitle colors",
                "Primary color",
                Value::Text("#FFFFFF".into()),
            ),
            option(
                Page::Subtitles,
                "Subtitle font",
                "Font family",
                Value::Text("Arial".into()),
            ),
        ],
        ..Snapshot::default()
    };
    let (_dir, store, mut cx) = show(data);
    click(&mut cx, "Subtitles");
    click(&mut cx, "Primary color · #FFFFFF");
    cx.simulate_keystrokes("x enter");
    draw(&mut cx);
    assert!(cx.debug_bounds("Dismiss").is_some());
    click(&mut cx, "#FF8800");
    click(&mut cx, "Save");
    assert_eq!(
        cx.update(|_, cx| store.read(cx).snapshot.options[0].value.clone()),
        Value::Text("#FF8800".into())
    );
    click(&mut cx, "Font family · Arial");
    cx.simulate_keystrokes("c u s t o m enter");
    draw(&mut cx);
    assert_eq!(
        cx.update(|_, cx| store.read(cx).snapshot.options[1].value.clone()),
        Value::Text("custom".into())
    );
    click(&mut cx, "Reset subtitle style");
    assert!(cx.update(|_, cx| {
        store
            .read(cx)
            .snapshot
            .options
            .iter()
            .all(|s| s.value == s.default)
    }));
}

#[cfg(debug_assertions)]
#[test]
fn dropdown_keeps_the_page_and_supports_arrows_enter_and_outside_dismissal() {
    let mut device = option(Page::Audio, "Audio", "Device", Value::Choice(1));
    device.choices = vec!["Default".into(), "Monitor".into(), "Headphones".into()];
    let (_dir, store, mut cx) = show(Snapshot {
        options: vec![
            device,
            option(Page::Audio, "Audio", "Mute", Value::Bool(false)),
        ],
        ..Snapshot::default()
    });
    click(&mut cx, "Audio");
    let before = cx.debug_bounds("Mute").unwrap();
    click(&mut cx, "Device · Monitor");
    assert_eq!(cx.debug_bounds("Mute").unwrap().size, before.size);
    assert!(cx.debug_bounds("Back to settings").is_none());
    cx.simulate_keystrokes("down enter");
    draw(&mut cx);
    assert_eq!(
        cx.update(|_, cx| store.read(cx).snapshot.options[0].value.clone()),
        Value::Choice(2)
    );
    click(&mut cx, "Device · Headphones");
    click(&mut cx, "Player");
    assert!(cx.debug_bounds("Monitor").is_none());
    assert_eq!(cx.debug_bounds("Mute").unwrap().size, before.size);
}

#[cfg(debug_assertions)]
#[test]
fn numeric_arrows_commit_in_the_row_and_keep_editor_changes_local() {
    let (_dir, store, mut cx) = show(Snapshot {
        options: vec![option(
            Page::Audio,
            "Audio",
            "Audio time shift (ms)",
            Value::Int(12),
        )],
        ..Snapshot::default()
    });
    click(&mut cx, "Audio");
    click(&mut cx, "Increase Audio time shift (ms)");
    click(&mut cx, "Audio time shift (ms) · 13");
    cx.simulate_keystrokes("up up");
    click(&mut cx, "Cancel");
    click(&mut cx, "Audio time shift (ms) · 13");
    cx.simulate_keystrokes("down enter");
    draw(&mut cx);
    assert_eq!(
        cx.update(|_, cx| store.read(cx).snapshot.options[0].value.clone()),
        Value::Int(12)
    );
}

#[cfg(debug_assertions)]
#[test]
fn section_filter_and_choice_search_preserve_dynamic_option_indices() {
    let mut item = option(
        Page::Player,
        "Formats › Video",
        "File handler",
        Value::Choice(0),
    );
    item.choices = (0..300).map(|n| format!("Handler {n}")).collect();
    let data = Snapshot {
        options: vec![
            option(
                Page::Player,
                "Interface",
                "Dark dialogs",
                Value::Bool(false),
            ),
            item,
        ],
        ..Snapshot::default()
    };
    let (_dir, store, mut cx) = show(data);
    click(&mut cx, "Player");
    click(&mut cx, "Choose section");
    click(&mut cx, "Formats");
    assert!(cx.debug_bounds("Dark dialogs").is_none());
    click(&mut cx, "File handler · Handler 0");
    let field = cx.debug_bounds("Filter choices").unwrap();
    cx.simulate_keystrokes("pagedown pagedown");
    draw(&mut cx);
    assert_eq!(field, cx.debug_bounds("Filter choices").unwrap());
    cx.simulate_keystrokes("2 9 7");
    draw(&mut cx);
    assert!(cx.debug_bounds("Handler 0").is_none());
    click(&mut cx, "Handler 297");
    assert_eq!(
        cx.update(|_, cx| store.read(cx).snapshot.options[1].value.clone()),
        Value::Choice(297)
    );
    click(&mut cx, "Choose section");
    click(&mut cx, "All sections");
    assert!(cx.debug_bounds("Dark dialogs").is_some());
}

#[cfg(debug_assertions)]
#[test]
fn standalone_formats_limits_search_and_discards_edits_without_writing_appearance() {
    let app = TestAppContext::single();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("appearance.json");
    let original = r#"{"page":"audio","appearance":{"palette":"fjord"}}"#;
    fs::write(&path, original).unwrap();
    let data = Snapshot {
        options: vec![
            option(
                Page::Player,
                "Interface",
                "Dark dialogs",
                Value::Bool(false),
            ),
            option(Page::Audio, "Audio", "Audio renderer", Value::Bool(false)),
            option(
                Page::Player,
                "Formats › Matroska",
                "Extensions",
                Value::Text("mkv".into()),
            ),
            option(
                Page::Player,
                "Formats › Matroska",
                "Show in Open with",
                Value::Bool(false),
            ),
            option(
                Page::Player,
                "Formats",
                "Autoplay music",
                Value::Bool(false),
            ),
        ],
        ..Snapshot::default()
    };
    let store = app.update(|cx| {
        let store = cx.new(|_| Store::new(path.clone(), data, |_, _| Ok(())));
        let root = store.clone();
        cx.spawn(async move |cx| open_formats(root, None, cx).await.unwrap())
            .detach();
        store
    });
    app.run_until_parked();
    assert_eq!(app.windows().len(), 1);
    app.update(|cx| {
        assert_eq!(store.read(cx).prefs.page, Page::Audio);
        assert_eq!(store.read(cx).theme().id, "fjord");
    });
    let mut cx = VisualTestContext::from_window(app.windows()[0], &app);
    for width in [420., 660.] {
        cx.simulate_resize(size(px(width), px(680.)));
        draw(&mut cx);
        assert!(cx.debug_bounds("Search formats").is_some());
        assert!(cx.debug_bounds("Autoplay music").is_some());
        for hidden in [
            "Settings page",
            "Player",
            "Choose section",
            "Search all settings",
            "Dark dialogs",
            "Audio renderer",
        ] {
            assert!(cx.debug_bounds(hidden).is_none(), "{hidden} at {width}");
        }
    }
    search_all(&mut cx, "dark dialogs");
    assert!(
        cx.debug_bounds("No matches. Try a different search.")
            .is_some()
    );
    search_all(&mut cx, "mkv");
    assert!(cx.debug_bounds("Autoplay music").is_none());
    click(&mut cx, "Extensions · mkv");
    cx.simulate_keystrokes("m p 4 escape");
    draw(&mut cx);
    assert!(cx.debug_bounds("Extensions · mkv").is_some());
    click(&mut cx, "Show in Open with");
    assert_eq!(
        cx.update(|_, cx| store.read(cx).snapshot.options[3].value.clone()),
        Value::Bool(true)
    );
    cx.simulate_keystrokes("escape");
    draw(&mut cx);
    assert!(cx.debug_bounds("Autoplay music").is_some());
    assert!(cx.debug_bounds("Dark dialogs").is_none());
    click(&mut cx, "Extensions · mkv");
    cx.simulate_keystrokes("m p 4");
    cx.update(|_, cx| {
        store.update(cx, |s, cx| {
            let mut updated = s.snapshot.clone();
            updated.options.remove(2);
            s.replace(updated, cx);
        })
    });
    draw(&mut cx);
    assert!(cx.debug_bounds("Save").is_none());
    assert!(cx.debug_bounds("Search formats").is_some());
    cx.simulate_keystrokes("escape");
    app.run_until_parked();
    assert!(app.windows().is_empty());
    assert_eq!(fs::read_to_string(path).unwrap(), original);
}

#[cfg(debug_assertions)]
#[test]
fn standalone_formats_confirms_actions_and_stays_scoped_on_reload() {
    use std::{cell::Cell, rc::Rc};
    let app = TestAppContext::single();
    let dir = tempfile::tempdir().unwrap();
    let calls = Rc::new(Cell::new(0));
    let mut action = option(
        Page::Player,
        "Formats",
        "Register all media formats",
        Value::Action { confirm: true },
    );
    action.id = "catalog.formats.bulk.0".into();
    let data = Snapshot {
        options: vec![action],
        ..Snapshot::default()
    };
    app.update(|cx| {
        let log = calls.clone();
        let store = cx.new(|_| {
            Store::new(
                dir.path().join("appearance.json"),
                data,
                move |change, _| {
                    assert_eq!(
                        change,
                        Change::Set {
                            id: "catalog.formats.bulk.0".into(),
                            value: Value::Action { confirm: true }
                        }
                    );
                    log.set(log.get() + 1);
                    Ok(())
                },
            )
            .with_reload(|| Snapshot {
                options: vec![option(
                    Page::Player,
                    "Interface",
                    "Dark dialogs",
                    Value::Bool(false),
                )],
                ..Snapshot::default()
            })
        });
        cx.spawn(async move |cx| open_formats(store, None, cx).await.unwrap())
            .detach();
    });
    app.run_until_parked();
    let mut cx = VisualTestContext::from_window(app.windows()[0], &app);
    cx.simulate_resize(size(px(420.), px(420.)));
    click(&mut cx, "Register all media formats");
    click(&mut cx, "Cancel");
    assert_eq!(calls.get(), 0);
    click(&mut cx, "Register all media formats");
    click(&mut cx, "Confirm");
    assert_eq!(calls.get(), 1);
    assert!(cx.debug_bounds("Dark dialogs").is_none());
    assert!(cx.debug_bounds("Search formats").is_some());
    assert!(
        cx.debug_bounds("No settings available in this section.")
            .is_some()
    );
    assert!(!dir.path().join("appearance.json").exists());
}

#[cfg(debug_assertions)]
#[test]
fn scrollbar_reaches_last_format_and_extension_search_keeps_its_actions() {
    use gpui::{MouseButton, point};
    let mut data = Snapshot::default();
    for i in 0..90 {
        let group = format!("Formats › File type {i}");
        let suffix = if i == 89 {
            "mkv".to_owned()
        } else {
            format!("file{i}")
        };
        data.options.push(option(
            Page::Player,
            &group,
            &format!("Extensions {i}"),
            Value::Text(suffix),
        ));
        data.options.push(option(
            Page::Player,
            &group,
            &format!("Associate {i}"),
            Value::Bool(false),
        ));
    }
    let (_dir, store, mut cx) = show(data);
    click(&mut cx, "Player");
    let bar = cx.debug_bounds("Scroll settings").unwrap();
    assert!(bar.size.height > px(350.));
    assert!(bar.right() < px(660.));
    let start = point(bar.center().x, bar.top() + px(8.));
    let finish = point(bar.center().x, bar.bottom() - px(1.));
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(finish, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(finish, MouseButton::Left, Modifiers::default());
    draw(&mut cx);
    let last = cx.debug_bounds("Associate 89").unwrap();
    assert!(last.bottom() <= bar.bottom(), "{last:?} vs {bar:?}");
    click(&mut cx, "Associate 89");
    assert_eq!(
        cx.update(|_, cx| store.read(cx).snapshot.options[179].value.clone()),
        Value::Bool(true)
    );
    click(&mut cx, "Search player");
    cx.simulate_keystrokes("m k v");
    draw(&mut cx);
    assert!(cx.debug_bounds("Associate 89").is_some());
    assert!(cx.debug_bounds("Associate 88").is_none());
    assert!(cx.debug_bounds("Extensions 89 · mkv").is_some());
}

#[cfg(debug_assertions)]
#[test]
fn compact_mouse_editor_finds_and_updates_only_the_requested_modifier_and_direction() {
    let mut data = Snapshot::default();
    data.options.push(option(
        Page::Player,
        "Player",
        "Tray icon",
        Value::Bool(true),
    ));
    let mut commands: Vec<_> = (0..255).map(|i| format!("Command {i}")).collect();
    commands[0] = "None".into();
    commands[193] = "Seek forward".into();
    for (id, name) in [
        ("middle", "Middle click"),
        ("x1", "Back button"),
        ("x2", "Forward button"),
        ("up", "Wheel up"),
        ("down", "Wheel down"),
        ("leftward", "Wheel left"),
        ("rightward", "Wheel right"),
    ] {
        for (modifier, prefix) in [
            ("normal", ""),
            ("ctrl", "Ctrl + "),
            ("shift", "Shift + "),
            ("right", "Right button + "),
        ] {
            let mut mapping = option(
                Page::Player,
                &format!("Mouse › {name}"),
                &format!("{prefix}{name}"),
                Value::Choice(0),
            );
            mapping.id = format!("catalog.mouse.{id}.{modifier}");
            mapping.choices = commands.clone();
            data.options.push(mapping);
        }
    }
    let (_dir, store, mut cx) = show(data);
    cx.simulate_resize(size(px(420.), px(420.)));
    click(&mut cx, "Settings page");
    click(&mut cx, "Player");
    click(&mut cx, "Choose section");
    click(&mut cx, "Mouse");
    click(&mut cx, "Search mouse");
    cx.simulate_keystrokes("c t r l space w h e e l space r i g h t");
    draw(&mut cx);
    assert!(cx.debug_bounds("Shift + Wheel right · None").is_none());
    click(&mut cx, "Ctrl + Wheel right · None");
    cx.simulate_keystrokes("s e e k enter");
    draw(&mut cx);
    let changes = cx.update(|_, cx| {
        store
            .read(cx)
            .snapshot
            .options
            .iter()
            .filter(|s| s.value != s.default)
            .map(|s| (s.id.clone(), s.value.clone()))
            .collect::<Vec<_>>()
    });
    assert_eq!(
        changes,
        [(
            "catalog.mouse.rightward.ctrl".to_owned(),
            Value::Choice(193)
        )]
    );
    assert!(
        cx.debug_bounds("Ctrl + Wheel right · Seek forward")
            .is_some()
    );
    click(&mut cx, "Reset Ctrl + Wheel right");
    assert!(cx.update(|_, cx| {
        store
            .read(cx)
            .snapshot
            .options
            .iter()
            .all(|s| s.value == s.default)
    }));
}

#[cfg(debug_assertions)]
#[test]
fn native_actions_require_confirmation_when_marked_and_reject_recycled_rows() {
    use std::{cell::RefCell, rc::Rc};
    let data = Snapshot {
        options: vec![
            option(
                Page::Filters,
                "External filters › One",
                "Move up",
                Value::Action { confirm: false },
            ),
            option(
                Page::Filters,
                "External filters › One",
                "Remove filter",
                Value::Action { confirm: true },
            ),
        ],
        ..Snapshot::default()
    };
    let changes = Rc::new(RefCell::new(Vec::new()));
    let log = changes.clone();
    let (_dir, store, mut cx) = show_with(data, move |change, _| {
        log.borrow_mut().push(change);
        Ok(())
    });
    click(&mut cx, "Filters");
    click(&mut cx, "Remove filter");
    click(&mut cx, "Cancel");
    click(&mut cx, "Remove filter");
    cx.update(|_, cx| {
        store.update(cx, |s, cx| {
            let mut next = s.snapshot.clone();
            next.options[1].group = "External filters › Two".into();
            s.replace(next, cx);
        })
    });
    draw(&mut cx);
    assert!(cx.debug_bounds("Confirm").is_none());
    assert!(changes.borrow().is_empty());
    click(&mut cx, "Move up");
    click(&mut cx, "Remove filter");
    click(&mut cx, "Confirm");
    assert_eq!(
        changes.take(),
        [
            Change::Set {
                id: "Move up".into(),
                value: Value::Action { confirm: false }
            },
            Change::Set {
                id: "Remove filter".into(),
                value: Value::Action { confirm: true }
            },
        ]
    );
    click(&mut cx, "Advanced");
    assert!(cx.debug_bounds("All player options").is_none());
}

#[cfg(debug_assertions)]
fn show_with(
    data: Snapshot,
    handler: impl FnMut(Change, &mut App) -> Result<(), String> + 'static,
) -> (tempfile::TempDir, Entity<Store>, VisualTestContext) {
    show_store(|path| Store::new(path, data, handler))
}

#[cfg(debug_assertions)]
pub(super) fn show_store(
    build: impl FnOnce(PathBuf) -> Store,
) -> (tempfile::TempDir, Entity<Store>, VisualTestContext) {
    let app = TestAppContext::single();
    let dir = tempfile::tempdir().unwrap();
    let store = app.update(|cx| {
        let s = cx.new(|_| build(dir.path().join("settings.json")));
        open(s.clone(), cx).unwrap();
        open(s.clone(), cx).unwrap();
        s
    });
    app.run_until_parked();
    assert_eq!(app.windows().len(), 1);
    let mut visual = VisualTestContext::from_window(app.windows()[0], &app);
    visual.simulate_resize(size(px(660.), px(680.)));
    draw(&mut visual);
    (dir, store, visual)
}

#[cfg(debug_assertions)]
fn draw(cx: &mut VisualTestContext) {
    cx.update(|w, cx| w.draw(cx).clear(cx));
}

#[cfg(debug_assertions)]
pub(super) fn click(cx: &mut VisualTestContext, label: &'static str) {
    draw(cx);
    let bounds = cx
        .debug_bounds(label)
        .unwrap_or_else(|| panic!("Missing {label}"));
    cx.simulate_click(bounds.center(), Modifiers::default());
    draw(cx);
}

#[cfg(debug_assertions)]
#[test]
fn specified_window_size_enables_capture_and_refreshes_both_dimensions() {
    use std::{cell::RefCell, rc::Rc};
    let row = |name, value| option(Page::Player, "Window size", name, value);
    let data = Snapshot {
        options: vec![
            Setting {
                choices: vec![
                    "Default".into(),
                    "Remember last".into(),
                    "Specified size".into(),
                ],
                ..row("Startup window size", Value::Choice(0))
            },
            row("Specified window width", Value::Int(460)),
            row("Specified window height", Value::Int(390)),
            Setting {
                id: "catalog.general.currentsize".into(),
                ..row("Use current window size", Value::Action { confirm: false })
            },
        ],
        ..Snapshot::default()
    };
    let sent = Rc::new(RefCell::new(Vec::new()));
    let changes = sent.clone();
    let (_dir, store, mut cx) = show_with(data, move |change, _| {
        changes.borrow_mut().push(change);
        Ok(())
    });
    click(&mut cx, "Player");
    click(&mut cx, "Specified window width · 460");
    assert!(cx.debug_bounds("Save").is_none());
    click(&mut cx, "Use current window size");
    assert!(sent.borrow().is_empty());
    click(&mut cx, "Startup window size · Default");
    click(&mut cx, "Remember last");
    click(&mut cx, "Specified window height · 390");
    assert!(cx.debug_bounds("Save").is_none());
    click(&mut cx, "Use current window size");
    assert_eq!(sent.take().len(), 1);
    click(&mut cx, "Startup window size · Remember last");
    click(&mut cx, "Specified size");
    sent.take();
    cx.update(|_, cx| {
        store.update(cx, |s, _| {
            let mut next = s.snapshot.clone();
            next.options[1].value = Value::Int(1280);
            next.options[2].value = Value::Int(720);
            s.reload = Some(Box::new(move || next.clone()));
        });
    });
    click(&mut cx, "Use current window size");
    assert_eq!(
        sent.take(),
        [Change::Set {
            id: "catalog.general.currentsize".into(),
            value: Value::Action { confirm: false },
        }]
    );
    assert!(cx.debug_bounds("Specified window width · 1280").is_some());
    assert!(cx.debug_bounds("Specified window height · 720").is_some());
}

#[cfg(debug_assertions)]
#[test]
fn audio_processing_dependencies_follow_the_current_output_and_mixer() {
    let output = |name, value| option(Page::Audio, "Audio", name, value);
    let row = |name, value| option(Page::Audio, "Processing", name, value);
    let mut data = Snapshot {
        options: vec![
            output("Dual audio output", Value::Bool(false)),
            output("Audio renderer", Value::Choice(0)),
            output("Second audio renderer", Value::Choice(1)),
            row("Channel mixer", Value::Bool(false)),
            row("Channel layout", Value::Choice(1)),
            row("Decode to stereo", Value::Bool(true)),
            row("Redirect bass", Value::Bool(true)),
            row("Center level (dB)", Value::Float(2.0)),
            row("Surround level (dB)", Value::Float(-2.0)),
            row("Automatic volume control", Value::Bool(false)),
            row("Gain (dB)", Value::Float(1.5)),
            row("Boost quiet audio", Value::Bool(true)),
            row("Normalization level", Value::Int(75)),
            row("Release time", Value::Int(8)),
            row("Enable audio time shift", Value::Bool(false)),
            row("Audio time shift (ms)", Value::Int(125)),
            row("Compand filter preset", Value::Action { confirm: false }),
        ],
        ..Snapshot::default()
    };
    let disabled = |data: &Snapshot| {
        data.options
            .iter()
            .filter(|s| data.disabled_reason(s).is_some())
            .map(|s| s.label.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        disabled(&data),
        [
            "Second audio renderer",
            "Channel layout",
            "Decode to stereo",
            "Boost quiet audio",
            "Normalization level",
            "Release time",
            "Audio time shift (ms)"
        ]
    );
    for id in [
        "Dual audio output",
        "Channel mixer",
        "Automatic volume control",
        "Enable audio time shift",
    ] {
        data.accept(Change::Set {
            id: id.into(),
            value: Value::Bool(true),
        });
    }
    assert_eq!(disabled(&data), ["Gain (dB)"]);
    data.accept(Change::Set {
        id: "Channel layout".into(),
        value: Value::Choice(4),
    });
    assert_eq!(disabled(&data), ["Decode to stereo", "Gain (dB)"]);
}

#[cfg(debug_assertions)]
#[test]
fn audio_processing_search_preserves_availability_and_reset() {
    let row = |name, value| option(Page::Audio, "Processing", name, value);
    let action = |name| row(name, Value::Action { confirm: false });
    let data = Snapshot {
        options: vec![
            Setting {
                id: "12".into(),
                ..row("Automatic volume control", Value::Bool(true))
            },
            Setting {
                id: "catalog.av.gain".into(),
                default: Value::Float(0.0),
                ..row("Gain (dB)", Value::Float(1.5))
            },
            Setting {
                choices: vec!["None".into(), "compand".into()],
                ..row("Audio filter", Value::Choice(0))
            },
            row("Filter arguments", Value::Text(String::new())),
            action("Compand filter preset"),
            action("Reset processing defaults"),
            action("Stereo speakers preset"),
        ],
        ..Snapshot::default()
    };
    let (_dir, store, mut cx) = show(data);
    search_all(&mut cx, "volume normalization");
    click(&mut cx, "Gain (dB) · 1.5");
    assert!(cx.debug_bounds("Save").is_none());
    assert!(cx.debug_bounds("Reset Gain (dB)").is_none());
    click(&mut cx, "Automatic volume control");
    search_all(&mut cx, "gain");
    click(&mut cx, "Reset Gain (dB)");
    assert_eq!(
        cx.update(|_, cx| store.read(cx).snapshot.options[1].value.clone()),
        Value::Float(0.0)
    );
    click(&mut cx, "Gain (dB) · 0");
    assert!(cx.debug_bounds("Save").is_some());
    click(&mut cx, "Cancel");
    search_all(&mut cx, "audio filters");
    assert!(cx.debug_bounds("Audio filter · None").is_some());
    assert!(cx.debug_bounds("Filter arguments · Empty").is_some());
    assert!(cx.debug_bounds("Compand filter preset").is_some());
    search_all(&mut cx, "processing presets");
    assert!(cx.debug_bounds("Stereo speakers preset").is_some());
    assert!(cx.debug_bounds("Reset processing defaults").is_some());
}

#[cfg(debug_assertions)]
#[test]
fn update_interval_requires_automatic_checks_even_in_search_results() {
    let data = Snapshot {
        options: vec![
            option(
                Page::Advanced,
                "Advanced",
                "Check for updates automatically",
                Value::Bool(false),
            ),
            option(
                Page::Advanced,
                "Advanced",
                "Update check interval (days)",
                Value::Int(7),
            ),
        ],
        ..Snapshot::default()
    };
    let (_dir, store, mut cx) = show(data);
    search_all(&mut cx, "interval");
    click(&mut cx, "Update check interval (days) · 7");
    assert!(cx.debug_bounds("Save").is_none());
    search_all(&mut cx, "automatic");
    click(&mut cx, "Check for updates automatically");
    search_all(&mut cx, "interval");
    click(&mut cx, "Update check interval (days) · 7");
    cx.simulate_keystrokes("ctrl-a 1 4");
    click(&mut cx, "Save");
    assert_eq!(
        cx.update(|_, cx| store.read(cx).snapshot.options[1].value.clone()),
        Value::Int(14)
    );
}

#[cfg(debug_assertions)]
#[test]
fn linked_subtitle_opacity_survives_catalog_and_player_refresh_until_reset() {
    let mut data = Snapshot::default();
    for (label, alpha) in [
        ("Primary opacity", 255),
        ("Secondary opacity", 200),
        ("Outline opacity", 100),
        ("Shadow opacity", 0),
    ] {
        data.options.push(option(
            Page::Subtitles,
            "Subtitle colors",
            label,
            Value::Int(alpha),
        ));
    }
    data.options.push(Setting {
        id: "subtitle.link".into(),
        ..option(
            Page::Subtitles,
            "Subtitle colors",
            "Link opacity controls",
            Value::Bool(false),
        )
    });
    data.options.push(Setting {
        id: "catalog.general.resetjumps".into(),
        ..option(
            Page::Advanced,
            "Advanced",
            "Reset seek distances",
            Value::Action { confirm: false },
        )
    });
    let sent = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let events = sent.clone();
    let (_dir, store, mut cx) = show_with(data.clone(), move |change, _| {
        events.borrow_mut().push(change);
        Ok(())
    });
    search_all(&mut cx, "link opacity");
    click(&mut cx, "Link opacity controls");
    assert_eq!(sent.borrow()[0], Change::SetSubtitleOpacity(138));
    data.accept(Change::SetSubtitleOpacity(138));
    cx.update(|_, cx| {
        store.update(cx, |s, cx| {
            s.replace(data.clone(), cx);
            assert_eq!(s.snapshot.options[4].value, Value::Bool(true));
            s.reload = Some(Box::new(move || data.clone()));
        });
    });
    search_all(&mut cx, "reset seek distances");
    click(&mut cx, "Reset seek distances");
    search_all(&mut cx, "primary opacity");
    click(&mut cx, "Primary opacity · 138");
    cx.simulate_keystrokes("ctrl-a 4 2");
    click(&mut cx, "Save");
    assert_eq!(sent.borrow()[2], Change::SetSubtitleOpacity(42));
    cx.update(|_, cx| {
        assert!(
            store.read(cx).snapshot.options[..4]
                .iter()
                .all(|s| s.value == Value::Int(42))
        );
    });
    search_all(&mut cx, "reset subtitle style");
    click(&mut cx, "Reset subtitle style");
    cx.update(|_, cx| {
        let rows = &store.read(cx).snapshot.options;
        assert_eq!(rows[4].value, Value::Bool(false));
        assert!(rows[..4].iter().all(|s| s.value == s.default));
    });
}

#[cfg(debug_assertions)]
#[test]
fn global_search_ranks_literal_labels_before_related_commands_and_retains_group_actions() {
    let data = Snapshot {
        options: vec![
            Setting {
                choices: vec!["None".into(), "Small jump".into()],
                ..option(
                    Page::Player,
                    "Mouse › Buttons",
                    "Wheel up",
                    Value::Choice(0),
                )
            },
            option(
                Page::Hotkeys,
                "WinLIRC",
                "Jump Forward (small)",
                Value::Text(String::new()),
            ),
            option(
                Page::Advanced,
                "Advanced",
                "Small jump (ms)",
                Value::Int(500),
            ),
            option(Page::Filters, "Audio decoders", "AAC", Value::Bool(true)),
            option(
                Page::Subtitles,
                "Subtitle font",
                "Italic",
                Value::Bool(true),
            ),
        ],
        ..Snapshot::default()
    };
    let (_dir, _store, mut cx) = show(data);
    search_all(&mut cx, "small jump");
    let first = cx.debug_bounds("Small jump (ms) · 500").unwrap();
    let related = cx.debug_bounds("Jump Forward (small) · Empty").unwrap();
    let choice = cx.debug_bounds("Wheel up · None").unwrap();
    assert!(first.bottom() < related.top() && related.bottom() < choice.top());
    search_all(&mut cx, "reset subtitle style");
    assert!(cx.debug_bounds("Reset subtitle style").is_some());
    search_all(&mut cx, "disable all audio decoders");
    click(&mut cx, "Disable all audio decoders");
    click(&mut cx, "Cancel");
    assert!(cx.debug_bounds("Disable all audio decoders").is_some());
}

#[cfg(debug_assertions)]
fn search_all(cx: &mut VisualTestContext, query: &str) {
    cx.update(|_, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(query.into())));
    cx.simulate_keystrokes("ctrl-f ctrl-v");
    draw(cx);
}

#[cfg(debug_assertions)]
#[test]
fn global_search_edits_other_pages_and_restores_the_section_and_local_filter() {
    let data = Snapshot {
        options: vec![
            option(
                Page::Advanced,
                "Advanced",
                "Show zero hours",
                Value::Bool(false),
            ),
            option(
                Page::Player,
                "Mouse › Buttons",
                "Hold delay",
                Value::Int(500),
            ),
            option(
                Page::Player,
                "Mouse › Buttons",
                "Other action",
                Value::Bool(true),
            ),
            option(
                Page::Player,
                "Interface",
                "Other interface",
                Value::Bool(true),
            ),
            option(Page::Video, "Color correction", "Hue", Value::Int(0)),
        ],
        ..Snapshot::default()
    };
    let (_dir, store, mut cx) = show(data);
    search_all(&mut cx, "  ZeRo HoUr  ");
    assert!(cx.debug_bounds("Chapter markers").is_none());
    click(&mut cx, "Show zero hours");
    assert_eq!(
        cx.update(|_, cx| store.read(cx).snapshot.options[0].value.clone()),
        Value::Bool(true)
    );
    search_all(&mut cx, "hue");
    click(&mut cx, "Hue · 0");
    click(&mut cx, "Adjust Hue");
    cx.simulate_keystrokes("home pageup");
    click(&mut cx, "Save");
    assert!(cx.debug_bounds("Hue · -175").is_some());
    assert_eq!(
        cx.update(|_, cx| store.read(cx).appearance().acrylic_opacity),
        0.78
    );
    cx.simulate_keystrokes("escape");
    draw(&mut cx);
    assert!(cx.debug_bounds("Chapter markers").is_some());
    click(&mut cx, "Player");
    click(&mut cx, "Choose section");
    click(&mut cx, "Mouse");
    click(&mut cx, "Search mouse");
    cx.simulate_keystrokes("d e l a y");
    search_all(&mut cx, "other");
    assert!(cx.debug_bounds("Other interface").is_some());
    assert!(cx.debug_bounds("Other action").is_some());
    search_all(&mut cx, "nowheretobefound");
    assert!(
        cx.debug_bounds("No matches. Try a different search.")
            .is_some()
    );
    click(&mut cx, "Clear global search");
    assert!(cx.debug_bounds("Search mouse").is_some());
    assert!(cx.debug_bounds("Hold delay · 500").is_some());
    assert!(cx.debug_bounds("Other action").is_none());
    assert!(cx.debug_bounds("Other interface").is_none());
}

#[cfg(debug_assertions)]
#[test]
fn global_search_includes_appearance_bindings_and_live_options_in_compact_windows() {
    let mut data = Snapshot {
        options: vec![
            option(
                Page::Hotkeys,
                "WinLIRC",
                "Play remotely",
                Value::Text("Démarrer".into()),
            ),
            option(Page::Network, "Web server", "Index", Value::Choice(0)),
        ],
        shortcuts: vec![Shortcut {
            id: "905".into(),
            label: "Start".into(),
            key: "ctrl-p".into(),
            default: String::new(),
        }],
        tracks: vec![Track {
            kind: TrackKind::Audio,
            id: 1,
            label: "Film commentary".into(),
            selected: false,
            path: None,
        }],
        chapters: vec![Chapter {
            start_ms: 1000,
            title: "Prologue".into(),
        }],
        ..Snapshot::default()
    };
    data.options[1].choices = vec!["First".into(), "Alternate".into()];
    data.options.push(Setting {
        id: "media.905".into(),
        ..option(Page::Hotkeys, "Media keys", "Start", Value::Choice(0))
    });
    data.media_keys = vec!["Launch".into()];
    let (_dir, store, mut cx) = show(data);
    click(&mut cx, "Video");
    cx.simulate_resize(size(px(420.), px(420.)));
    click(&mut cx, "Search all settings");
    cx.simulate_keystrokes("m o t i o n");
    click(&mut cx, "Reduce motion");
    assert!(cx.update(|_, cx| store.read(cx).appearance().reduce_motion));
    for (query, label) in [
        ("appearance fjord", "Fjord"),
        ("seek preview", "Seek previews"),
        ("acrylic opacity", "opacity"),
        ("gradient", "Control background · Always"),
        ("ctrl+p", "Change Start · Ctrl+P"),
        ("DÉMARR", "Play remotely · Démarrer"),
        ("launch", "Start · Launch"),
        ("commentary", "Film commentary"),
        ("prologue", "Seek to Prologue at 00:01"),
        ("alternate", "Index · First"),
    ] {
        search_all(&mut cx, query);
        assert!(cx.debug_bounds(label).is_some(), "Missing {label}");
    }
    click(&mut cx, "Index · First");
    click(&mut cx, "Alternate");
    assert!(cx.debug_bounds("Index · Alternate").is_some());
    cx.update(|_, cx| {
        store.update(cx, |s, cx| {
            let mut data = Snapshot::default();
            let mut setting = option(
                Page::Devices,
                "Capture",
                "Alternative device",
                Value::Bool(false),
            );
            setting.unavailable = Some("Disconnected".into());
            data.options.push(setting);
            s.replace(data, cx);
        })
    });
    search_all(&mut cx, "disconnected");
    click(&mut cx, "Alternative device");
    assert_eq!(
        cx.update(|_, cx| store.read(cx).snapshot.options[0].value.clone()),
        Value::Bool(false)
    );
}

#[cfg(debug_assertions)]
#[test]
fn theme_editor_saves_once_and_keeps_the_reloaded_profile() {
    use std::{cell::RefCell, rc::Rc};
    let mut data = Snapshot::default();
    data.options.push(Setting {
        id: "catalog.general.red".into(),
        ..option(Page::Player, "Interface", "Theme red", Value::Int(255))
    });
    let backend = Rc::new(RefCell::new(data));
    let updates = backend.clone();
    let initial = backend.borrow().clone();
    let (_dir, store, mut cx) = show_with(initial, move |change, _| {
        let mut snapshot = updates.borrow_mut();
        assert_eq!(snapshot.interface.red, 255);
        assert_eq!(
            change,
            Change::Set {
                id: "catalog.general.red".into(),
                value: Value::Int(0)
            }
        );
        snapshot.interface.red = 0;
        snapshot.accept(change);
        Ok(())
    });
    store.update(&mut cx, |s, _| {
        s.reload = Some(Box::new(move || backend.borrow().clone()))
    });
    click(&mut cx, "Player");
    click(&mut cx, "Theme red · 255");
    cx.simulate_keystrokes("0");
    draw(&mut cx);
    store.read_with(&cx, |s, _| {
        assert_eq!(s.snapshot().interface.red, 255);
        assert_eq!(s.themes().player.base, 0x001710);
    });
    cx.simulate_keystrokes("enter");
    draw(&mut cx);
    store.read_with(&cx, |s, _| {
        assert!(s.interface_preview.is_none());
        assert_eq!(s.snapshot().interface.red, 0);
        assert_eq!(s.themes().player.base, 0x001710);
        assert_eq!(s.theme().base, 0x021710);
    });
}

#[cfg(debug_assertions)]
#[test]
fn theme_preview_rolls_back_without_writing_native_settings() {
    let mut data = Snapshot::default();
    data.options.push(Setting {
        id: "catalog.general.brightness".into(),
        ..option(
            Page::Player,
            "Interface",
            "Theme brightness",
            Value::Int(15),
        )
    });
    let (_dir, store, mut cx) = show_with(data, |_, _| panic!("Unexpected native write"));
    click(&mut cx, "Player");
    for close in [false, true] {
        click(&mut cx, "Theme brightness · 15");
        cx.simulate_keystrokes("3 5");
        draw(&mut cx);
        cx.update(|_, cx| {
            let store = store.read(cx);
            assert_eq!(store.snapshot().interface.brightness, 15);
            assert_eq!(store.themes().player.base, 0x1f2b24);
            assert_eq!(store.theme().base, 0x1f2b24);
        });
        if close {
            cx.update(|w, _| w.remove_window());
            cx.run_until_parked();
        } else {
            cx.simulate_keystrokes("escape");
            draw(&mut cx);
        }
        store.read_with(&cx, |s, _| assert_eq!(s.themes().player, THEMES[0]));
    }
}

#[cfg(debug_assertions)]
#[test]
fn legacy_overrides_are_opt_in_and_keep_the_selected_palette() {
    let mut snapshot = Snapshot::default();
    snapshot.interface.dialogs = 0;
    let (_dir, store, mut cx) = show(snapshot.clone());
    click(&mut cx, "Ember");
    cx.update(|_, cx| {
        let store = store.read(cx);
        assert_eq!(store.theme().id, "ember");
        assert!(!store.theme().light);
        assert_eq!(store.appearance().palette, "ember");
        assert_eq!(store.themes().player.id, "ember");
        assert_eq!(store.themes().menu.id, "ember");
    });
    store.update(&mut cx, |s, cx| {
        s.prefs.appearance.use_interface_overrides = true;
        s.changed(cx);
    });
    store.read_with(&cx, |s, _| {
        assert_eq!(s.theme(), Theme::palette("ember", true))
    });
    snapshot.interface.dialogs = 1;
    snapshot.interface.menus = 0;
    snapshot.interface.brightness = 35;
    store.update(&mut cx, |s, cx| s.replace(snapshot.clone(), cx));
    draw(&mut cx);
    cx.update(|_, cx| {
        let store = store.read(cx);
        assert_eq!(store.theme().id, "ember");
        assert_eq!(store.theme().base, 0x342723);
        assert_eq!(store.themes().player.base, 0x342723);
        assert_eq!(store.themes().menu, *Theme::palette("ember", true));
    });
    store.update(&mut cx, |s, cx| s.replace(Snapshot::default(), cx));
    draw(&mut cx);
    cx.update(|_, cx| {
        let t = store.read(cx).themes();
        assert_eq!(t.player.base, 0x20130f);
        assert_eq!(t.player, t.dialog);
        assert_eq!(t.player, t.menu);
    });
}

#[cfg(debug_assertions)]
#[test]
fn rendered_palette_and_key_navigation_update_shared_state_after_idle() {
    let (dir, store, mut cx) = show(Snapshot::default());
    let canopy = cx.debug_bounds("Canopy").unwrap();
    let slate = cx.debug_bounds("Slate").unwrap();
    assert_eq!(canopy.size.height, px(52.));
    assert_eq!(canopy.top(), slate.top());
    assert_eq!(slate.left() - canopy.right(), px(10.));
    click(&mut cx, "Slate");
    assert_eq!(
        cx.update(|_, cx| store.read(cx).theme().id.clone()),
        "slate"
    );
    cx.simulate_keystrokes("down");
    draw(&mut cx);
    assert_eq!(
        cx.update(|_, cx| store.read(cx).theme().id.clone()),
        "ember"
    );
    cx.simulate_keystrokes("pagedown");
    draw(&mut cx);
    click(&mut cx, "Chapter markers");
    assert!(!cx.update(|_, cx| store.read(cx).appearance().chapter_markers));
    let path = dir.path().join("settings.json");
    cx.executor().advance_clock(Duration::from_millis(299));
    assert!(!path.exists());
    cx.executor().advance_clock(Duration::from_millis(2));
    cx.run_until_parked();
    let saved = Preferences::load(&path);
    assert_eq!(saved.appearance.palette, "ember");
    assert!(!saved.appearance.chapter_markers);
    cx.simulate_resize(size(px(420.), px(420.)));
    draw(&mut cx);
    assert!(cx.debug_bounds("Settings page").is_some());
    click(&mut cx, "Settings page");
    click(&mut cx, "Playback");
    assert!(cx.debug_bounds("Search playback").is_some());
}

#[cfg(debug_assertions)]
#[test]
fn rendered_editor_filters_edits_resets_and_handles_binding_conflicts() {
    let mut data = Snapshot::default();
    data.options.push(Setting {
        id: "seconds".into(),
        label: "Skip".into(),
        page: Page::Playback,
        description: String::new(),
        group: "Seeking".into(),
        value: Value::Int(10),
        default: Value::Int(10),
        choices: vec![],
        unavailable: None,
    });
    for (id, key) in [("Play", "space"), ("Mute", "m")] {
        data.shortcuts.push(Shortcut {
            id: id.into(),
            label: id.into(),
            key: key.into(),
            default: key.into(),
        });
    }
    let (_dir, store, mut cx) = show(data);
    click(&mut cx, "Playback");
    click(&mut cx, "Search playback");
    cx.simulate_keystrokes("z");
    draw(&mut cx);
    assert!(cx.debug_bounds("Skip · 10").is_none());
    click(&mut cx, "Clear search");
    click(&mut cx, "Skip · 10");
    cx.simulate_keystrokes("2 5 enter");
    draw(&mut cx);
    assert_eq!(
        cx.update(|_, cx| store.read(cx).snapshot.options[0].value.clone()),
        Value::Int(25)
    );
    click(&mut cx, "Reset Skip");
    assert_eq!(
        cx.update(|_, cx| store.read(cx).snapshot.options[0].value.clone()),
        Value::Int(10)
    );
    click(&mut cx, "Hotkeys");
    click(&mut cx, "Change Play · SPACE");
    cx.simulate_keystrokes("m");
    draw(&mut cx);
    assert_eq!(
        cx.update(|_, cx| store.read(cx).snapshot.shortcuts[0].key.clone()),
        "space"
    );
    click(&mut cx, "Reassign shortcut");
    assert_eq!(
        cx.update(|_, cx| store.read(cx).snapshot.shortcuts[0].key.clone()),
        "m"
    );
    assert_eq!(
        cx.update(|_, cx| store.read(cx).snapshot.shortcuts[1].key.clone()),
        ""
    );
}

#[cfg(debug_assertions)]
#[test]
fn shortcut_capture_assigns_special_keys_and_preserves_keyboard_controls() {
    let mut data = Snapshot::default();
    for (id, label, key) in [
        ("889", "Play", "space"),
        ("890", "Stop", "escape"),
        ("831", "Fullscreen", "enter"),
    ] {
        data.shortcuts.push(Shortcut {
            id: id.into(),
            label: label.into(),
            key: key.into(),
            default: key.into(),
        });
    }
    let (_dir, store, mut cx) = show(data);
    let keys = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            store
                .read(cx)
                .snapshot
                .shortcuts
                .iter()
                .map(|s| s.key.clone())
                .collect::<Vec<_>>()
        })
    };
    click(&mut cx, "Hotkeys");
    click(&mut cx, "Change Play · SPACE");
    click(&mut cx, "Assign Escape");
    assert_eq!(keys(&mut cx), ["space", "escape", "enter"]);
    click(&mut cx, "Cancel");
    click(&mut cx, "Change Play · SPACE");
    click(&mut cx, "Assign Escape");
    click(&mut cx, "Reassign shortcut");
    assert_eq!(keys(&mut cx), ["escape", "", "enter"]);
    click(&mut cx, "Change Play · Escape");
    click(&mut cx, "Assign Delete");
    click(&mut cx, "Change Play · Delete");
    click(&mut cx, "Assign Backspace");
    click(&mut cx, "Change Play · Backspace");
    click(&mut cx, "Clear binding");
    assert_eq!(keys(&mut cx), ["", "", "enter"]);

    for (label, stroke, expected) in [
        ("Change Play · Unbound", "ctrl-escape", "ctrl-escape"),
        ("Change Play · Ctrl+Escape", "escape", "ctrl-escape"),
        ("Change Play · Ctrl+Escape", "delete", ""),
        ("Change Play · Unbound", "shift-delete", "shift-delete"),
        ("Change Play · Shift+Delete", "backspace", ""),
        ("Change Play · Unbound", "ctrl-backspace", "ctrl-backspace"),
        ("Change Play · Ctrl+Backspace", "enter", "ctrl-backspace"),
        (
            "Change Play · Ctrl+Backspace",
            "alt-enter",
            "ctrl-backspace",
        ),
        ("Change Play · Ctrl+Backspace", "ctrl-enter", "ctrl-enter"),
    ] {
        click(&mut cx, label);
        cx.simulate_keystrokes(stroke);
        draw(&mut cx);
        assert!(cx.debug_bounds("Reassign shortcut").is_none(), "{stroke}");
        assert_eq!(keys(&mut cx), [expected, "", "enter"], "{stroke}");
    }
}

#[cfg(debug_assertions)]
#[test]
fn shortcut_reset_warns_about_hidden_commands_and_keeps_both_bindings() {
    let mut data = Snapshot::default();
    for (id, label, key) in [("889", "Play", "p"), ("890", "Stop", "space")] {
        data.shortcuts.push(Shortcut {
            id: id.into(),
            label: label.into(),
            key: key.into(),
            default: "space".into(),
        });
    }
    let (_dir, store, mut cx) = show(data);
    click(&mut cx, "Hotkeys");
    click(&mut cx, "Search hotkeys");
    cx.simulate_keystrokes("p l a y");
    click(&mut cx, "Select commands");
    click(&mut cx, "Select Play");
    click(&mut cx, "Reset selected");
    assert!(cx.debug_bounds("SPACE · Play, Stop").is_some());
    click(&mut cx, "Reset bindings");
    assert!(cx.update(|_, cx| {
        store
            .read(cx)
            .snapshot
            .shortcuts
            .iter()
            .all(|s| s.key == "space")
    }));
    assert!(cx.debug_bounds("Also assigned to Stop").is_some());
    assert!(cx.debug_bounds("Change Stop · SPACE").is_none());
    click(&mut cx, "Search all settings");
    cx.simulate_keystrokes("s t o p");
    draw(&mut cx);
    assert!(cx.debug_bounds("Also assigned to Play").is_some());
    assert!(cx.debug_bounds("Change Play · SPACE").is_none());
}

#[cfg(debug_assertions)]
#[test]
fn track_search_distinguishes_audio_folders_without_exposing_subtitle_cache_paths() {
    let audio = |id, name: &str, path: Option<&str>| Track {
        kind: TrackKind::Audio,
        id,
        label: name.into(),
        selected: false,
        path: path.map(Into::into),
    };
    let data = Snapshot {
        tracks: vec![
            audio(1, "Main / Commentary", None),
            audio(2, "voice.mka", Some("Dubs/voice.mka")),
            audio(3, "voice.mka", Some("Extras/voice.mka")),
            Track {
                kind: TrackKind::Subtitle,
                ..audio(1, "French", Some("privatecache/secret.srt"))
            },
        ],
        ..Default::default()
    };
    let (_dir, store, mut cx) = show(data);
    click(&mut cx, "Audio");
    assert!(cx.debug_bounds("Main / Commentary").is_some());
    assert!(cx.debug_bounds("voice.mka · Dubs").is_some());
    assert!(cx.debug_bounds("voice.mka · Extras").is_some());
    click(&mut cx, "Search audio");
    cx.simulate_keystrokes("d u b s");
    draw(&mut cx);
    assert!(cx.debug_bounds("voice.mka · Extras").is_none());
    click(&mut cx, "voice.mka · Dubs");
    assert!(cx.update(|_, cx| store.read(cx).snapshot.tracks[1].selected));
    search_all(&mut cx, "audio extras voice");
    assert!(cx.debug_bounds("voice.mka · Extras").is_some());
    assert!(cx.debug_bounds("voice.mka · Dubs").is_none());
    search_all(&mut cx, "French");
    assert!(cx.debug_bounds("French").is_some());
    for query in ["privatecache", "secret.srt"] {
        search_all(&mut cx, query);
        assert!(
            cx.debug_bounds("No matches. Try a different search.")
                .is_some()
        );
    }
}

#[cfg(debug_assertions)]
#[test]
fn track_clicks_survive_selection_changes_but_reject_reused_streams() {
    use gpui::MouseButton;
    for (kind, page, initial) in [
        (TrackKind::Audio, "Audio", "French · First"),
        (TrackKind::Subtitle, "Subtitles", "French"),
    ] {
        let mut data = Snapshot {
            tracks: vec![Track {
                kind,
                id: 7,
                label: "French".into(),
                selected: false,
                path: Some("First/track".into()),
            }],
            ..Default::default()
        };
        let changes = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let log = changes.clone();
        let (_dir, store, mut cx) = show_with(data.clone(), move |change, _| {
            log.borrow_mut().push(change);
            Ok(())
        });
        click(&mut cx, page);
        let point = cx.debug_bounds(initial).unwrap().center();
        let press_and_refresh = |cx: &mut VisualTestContext, data: &Snapshot, redraw| {
            cx.simulate_mouse_down(point, MouseButton::Left, Modifiers::default());
            store.update(cx, |s, cx| s.replace(data.clone(), cx));
            if redraw {
                draw(cx);
            }
            cx.simulate_mouse_up(point, MouseButton::Left, Modifiers::default());
            draw(cx);
        };
        data.tracks[0].path = Some("Second/track".into());
        press_and_refresh(&mut cx, &data, true);
        assert!(changes.take().is_empty());
        data.tracks[0].label = "Spanish".into();
        press_and_refresh(&mut cx, &data, false);
        assert!(changes.take().is_empty());
        data.tracks[0].selected = true;
        press_and_refresh(&mut cx, &data, true);
        assert_eq!(changes.take(), [Change::SelectTrack { kind, id: 7 }]);
    }
}

#[cfg(debug_assertions)]
#[test]
fn rejected_track_selection_keeps_the_previous_track_and_reports_the_provider_error() {
    use TrackKind::{Audio, Subtitle};
    let track = |kind, id, label: &str| Track {
        kind,
        id,
        label: label.into(),
        selected: id == 1,
        path: None,
    };
    let data = Snapshot {
        tracks: vec![
            track(Audio, 1, "Main audio"),
            track(Audio, 2, "Commentary"),
            track(Subtitle, 1, "English"),
            track(Subtitle, 2, "French"),
            track(Subtitle, -1, "Off"),
        ],
        ..Default::default()
    };
    for (kind, page, id, label, message) in [
        (Audio, "Audio", 2, "Commentary", "Audio stream unavailable."),
        (
            Subtitle,
            "Subtitles",
            2,
            "French",
            "Subtitle stream unavailable.",
        ),
        (
            Subtitle,
            "Subtitles",
            -1,
            "Off",
            "Could not turn subtitles off.",
        ),
    ] {
        let mut first = true;
        let (_dir, store, mut cx) = show_with(data.clone(), move |change, _| {
            assert_eq!(change, Change::SelectTrack { kind, id });
            if std::mem::take(&mut first) {
                Err(message.into())
            } else {
                Ok(())
            }
        });
        click(&mut cx, page);
        click(&mut cx, label);
        assert!(cx.debug_bounds(message).is_some());
        assert!(cx.debug_bounds("Dismiss").is_some());
        assert_eq!(cx.update(|_, cx| store.read(cx).snapshot.clone()), data);

        click(&mut cx, label);
        assert!(cx.debug_bounds(message).is_none());
        assert!(cx.debug_bounds("Dismiss").is_none());
        cx.update(|_, cx| {
            for row in &store.read(cx).snapshot.tracks {
                assert_eq!(
                    row.selected,
                    row.id == if row.kind == kind { id } else { 1 }
                );
            }
        });
    }
}

#[cfg(debug_assertions)]
#[test]
fn rendered_media_callbacks_and_backend_veto_are_exact() {
    use std::{cell::RefCell, rc::Rc};
    let mut data = Snapshot::default();
    data.chapters.push(Chapter {
        start_ms: 61_439,
        title: "Second".into(),
    });
    data.tracks.push(Track {
        id: 42,
        label: "Commentary".into(),
        selected: false,
        kind: TrackKind::Audio,
        path: None,
    });
    data.options.push(Setting {
        id: "mode".into(),
        page: Page::Audio,
        group: "Output".into(),
        label: "Channels".into(),
        description: String::new(),
        value: Value::Choice(0),
        default: Value::Choice(0),
        choices: vec!["Auto".into(), "Stereo".into()],
        unavailable: None,
    });
    data.options.push(Setting {
        id: "exclusive".into(),
        page: Page::Audio,
        group: "Output".into(),
        label: "Exclusive".into(),
        description: String::new(),
        value: Value::Bool(false),
        default: Value::Bool(false),
        choices: vec![],
        unavailable: None,
    });
    let changes = Rc::new(RefCell::new(Vec::new()));
    let log = changes.clone();
    let (_dir, store, mut cx) = show_with(data, move |change, _| {
        let reject = matches!(
            change,
            Change::Set {
                value: Value::Bool(_),
                ..
            }
        );
        log.borrow_mut().push(change);
        if reject {
            Err("Device busy".into())
        } else {
            Ok(())
        }
    });
    click(&mut cx, "Chapters");
    click(&mut cx, "Seek to Second at 01:01");
    click(&mut cx, "Audio");
    click(&mut cx, "Commentary");
    click(&mut cx, "Channels · Auto");
    click(&mut cx, "Stereo");
    click(&mut cx, "Exclusive");
    assert_eq!(
        changes.take(),
        [
            Change::Seek(61_439),
            Change::SelectTrack {
                kind: TrackKind::Audio,
                id: 42
            },
            Change::Set {
                id: "mode".into(),
                value: Value::Choice(1)
            },
            Change::Set {
                id: "exclusive".into(),
                value: Value::Bool(true)
            },
        ]
    );
    assert!(cx.debug_bounds("Dismiss").is_some());
    let saved = cx.update(|_, cx| store.read(cx).snapshot().clone());
    assert_eq!(saved.options[0].value, Value::Choice(1));
    assert_eq!(saved.options[1].value, Value::Bool(false));
    assert!(saved.tracks[0].selected);
}

#[cfg(debug_assertions)]
#[test]
fn opacity_drag_keyboard_and_reset_preserve_one_store() {
    use gpui::{MouseButton, point};
    let (_dir, store, mut cx) = show(Snapshot::default());
    cx.simulate_resize(size(px(660.), px(1280.)));
    draw(&mut cx);
    let bounds = cx.debug_bounds("opacity").unwrap();
    cx.simulate_mouse_down(bounds.center(), MouseButton::Left, Modifiers::default());
    assert_eq!(
        cx.update(|_, cx| store.read(cx).appearance().acrylic_opacity),
        0.8
    );
    let outside = point(bounds.right() + px(30.), bounds.center().y + px(60.));
    cx.simulate_mouse_move(outside, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_up(outside, MouseButton::Left, Modifiers::default());
    draw(&mut cx);
    assert_eq!(
        cx.update(|_, cx| store.read(cx).appearance().acrylic_opacity),
        1.
    );
    cx.simulate_keystrokes("pagedown");
    draw(&mut cx);
    assert_eq!(
        cx.update(|_, cx| store.read(cx).appearance().acrylic_opacity),
        0.95
    );
    click(&mut cx, "Reduce motion");
    click(&mut cx, "Reduce transparency");
    for (label, expected) in [
        ("Control background · Always", OverlayMode::Always),
        ("Control background · Windowed only", OverlayMode::Windowed),
        ("Control background · Never", OverlayMode::Never),
    ] {
        click(&mut cx, label);
        assert_eq!(
            cx.update(|_, cx| store.read(cx).appearance().overlay),
            expected
        );
    }
    click(&mut cx, "Mist");
    cx.simulate_keystrokes("pagedown");
    draw(&mut cx);
    click(&mut cx, "Reset appearance");
    assert_eq!(
        cx.update(|_, cx| store.read(cx).appearance().clone()),
        Appearance::default()
    );
}

#[cfg(debug_assertions)]
#[test]
fn switch_rows_have_one_hit_target_with_independent_reset_and_disabled_state() {
    use gpui::point;
    use std::{cell::RefCell, rc::Rc};
    let mut data = Snapshot::default();
    for (label, disabled) in [("Fast seek", false), ("Loop forever", true)] {
        data.options.push(Setting {
            id: label.into(),
            page: Page::Playback,
            group: "Playback".into(),
            label: label.into(),
            description: "Helper text".into(),
            value: Value::Bool(false),
            default: Value::Bool(false),
            choices: vec![],
            unavailable: disabled.then(|| "Unavailable".into()),
        });
    }
    let changes = Rc::new(RefCell::new(Vec::new()));
    let log = changes.clone();
    let (_dir, store, mut cx) = show_with(data, move |change, _| {
        log.borrow_mut().push(change);
        Ok(())
    });
    cx.simulate_keystrokes("pagedown");
    draw(&mut cx);
    let row = cx.debug_bounds("Chapter markers").unwrap();
    cx.simulate_click(
        point(row.left() + px(20.), row.center().y),
        Modifiers::default(),
    );
    assert!(!cx.update(|_, cx| store.read(cx).appearance().chapter_markers));
    click(&mut cx, "Playback");
    let row = cx.debug_bounds("Fast seek").unwrap();
    assert!(row.size.width > px(380.));
    let track = point(row.right() - px(62.), row.center().y);
    for position in [
        point(row.left() + px(18.), row.bottom() - px(16.)),
        track,
        row.center(),
    ] {
        cx.simulate_click(position, Modifiers::default());
        draw(&mut cx);
    }
    click(&mut cx, "Reset Fast seek");
    click(&mut cx, "Loop forever");
    assert_eq!(
        changes.take(),
        [true, false, true, false].map(|on| Change::Set {
            id: "Fast seek".into(),
            value: Value::Bool(on)
        })
    );
    click(&mut cx, "Search playback");
    cx.simulate_keystrokes("s p e e d");
    draw(&mut cx);
    assert!(cx.debug_bounds("Fast seek").is_some());
    assert!(cx.debug_bounds("Loop forever").is_none());
}

#[test]
fn reusable_input_accepts_unicode_paste_and_tracks_grapheme_deletion() {
    use gpui::{ClipboardItem, TestAppContext};
    let mut app = TestAppContext::single();
    let (input, cx) = app.add_window_view(|window, cx| {
        let mut field = Input::new(cx);
        field.set_placeholder("Paste a magnet or URL", cx);
        field.set_theme(&THEMES[0], cx);
        window.focus(&field.focus, cx);
        field
    });
    cx.update(|w, cx| {
        cx.write_to_clipboard(ClipboardItem::new_string("magnet:?dn=字幕🎞️".into()));
        w.draw(cx).clear(cx);
    });
    cx.simulate_keystrokes("ctrl-v");
    assert_eq!(
        cx.update(|_, cx| input.read(cx).content.clone()),
        "magnet:?dn=字幕🎞️"
    );
    cx.simulate_keystrokes("backspace");
    assert_eq!(
        cx.update(|_, cx| input.read(cx).content.clone()),
        "magnet:?dn=字幕"
    );
    cx.simulate_keystrokes("ctrl-a backspace");
    assert!(cx.update(|_, cx| input.read(cx).content.is_empty()));
}

#[cfg(debug_assertions)]
#[test]
fn winlirc_polls_only_the_visible_connection_and_keeps_alias_search() {
    use std::{cell::Cell, rc::Rc};
    let status = Rc::new(Cell::new(WinLircStatus::Off));
    let reads = Rc::new(Cell::new(0));
    let attempts = Rc::new(Cell::new(0));
    let mut alias = option(
        Page::Hotkeys,
        "WinLIRC",
        "Toggle",
        Value::Text("PLAY".into()),
    );
    alias.id = "alias.889".into();
    let data = Snapshot {
        options: vec![
            option(
                Page::Hotkeys,
                "WinLIRC",
                "Server address",
                Value::Text("localhost:8765".into()),
            ),
            alias,
        ],
        ..Snapshot::default()
    };
    let (_dir, _, mut cx) = show_store(|path| {
        let source = status.clone();
        let count = reads.clone();
        let retries = attempts.clone();
        Store::new(path, data, |_, _| panic!("Unexpected edit"))
            .with_reload(|| panic!("Polling must not reload the settings catalog"))
            .with_winlirc(
                move || {
                    count.set(count.get() + 1);
                    source.get()
                },
                move || {
                    retries.set(retries.get() + 1);
                    Err("Retry failed".into())
                },
            )
    });
    let tick = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
    };
    click(&mut cx, "Hotkeys");
    tick(&mut cx);
    assert_eq!(reads.get(), 0);
    click(&mut cx, "WinLIRC");
    assert!(cx.debug_bounds("WinLIRC · Off").is_some());
    click(&mut cx, "Reconnect to WinLIRC");
    tick(&mut cx);
    for (next, label) in [
        (WinLircStatus::Connecting, "WinLIRC · Connecting"),
        (WinLircStatus::Connected, "WinLIRC · Connected"),
    ] {
        status.set(next);
        let before = reads.get();
        tick(&mut cx);
        assert!(reads.get() > before);
        draw(&mut cx);
        assert!(cx.debug_bounds(label).is_some());
        if next == WinLircStatus::Connecting {
            click(&mut cx, "Reconnect to WinLIRC");
        }
    }
    assert_eq!(attempts.get(), 0);
    status.set(WinLircStatus::Disconnected);
    cx.executor().advance_clock(Duration::from_millis(999));
    cx.run_until_parked();
    assert_eq!(attempts.get(), 0);
    cx.executor().advance_clock(Duration::from_millis(1));
    cx.run_until_parked();
    assert_eq!(attempts.get(), 1);
    tick(&mut cx);
    draw(&mut cx);
    assert_eq!(attempts.get(), 2);
    assert!(cx.debug_bounds("WinLIRC · Disconnected").is_some());
    assert!(cx.debug_bounds("Retry failed").is_none());
    cx.simulate_visibility_change(gpui::WindowVisibility::Hidden);
    tick(&mut cx);
    assert_eq!(attempts.get(), 2);
    cx.simulate_visibility_change(gpui::WindowVisibility::Visible);
    click(&mut cx, "Search hotkeys");
    cx.simulate_keystrokes("p l a y");
    draw(&mut cx);
    assert!(cx.debug_bounds("Toggle · PLAY").is_some());
    assert!(cx.debug_bounds("Reconnect to WinLIRC").is_none());
    let before = reads.get();
    tick(&mut cx);
    assert_eq!(reads.get(), before);
    cx.simulate_keystrokes("escape");
    draw(&mut cx);
    assert!(cx.debug_bounds("WinLIRC · Disconnected").is_some());
    search_all(&mut cx, "winlirc play");
    assert!(cx.debug_bounds("Toggle · PLAY").is_some());
    assert!(cx.debug_bounds("Reconnect to WinLIRC").is_none());
    cx.simulate_keystrokes("escape");
    click(&mut cx, "Keyboard");
    let before = reads.get();
    tick(&mut cx);
    assert_eq!(reads.get(), before);
    assert_eq!(attempts.get(), 2);
    click(&mut cx, "WinLIRC");
    tick(&mut cx);
    assert_eq!(attempts.get(), 3);
    cx.update(|window, _| window.remove_window());
    tick(&mut cx);
    assert_eq!(attempts.get(), 3);
}

#[cfg(debug_assertions)]
#[test]
fn winlirc_async_refusal_stays_visible_across_automatic_retries() {
    use std::{cell::Cell, rc::Rc};
    let status = Rc::new(Cell::new(WinLircStatus::Disconnected));
    let (_dir, _, mut cx) = show_store(|path| {
        let source = status.clone();
        let client = status.clone();
        Store::new(path, Snapshot::default(), |_, _| panic!("Unexpected edit")).with_winlirc(
            move || source.get(),
            move || {
                client.set(WinLircStatus::Connecting);
                Ok(())
            },
        )
    });
    click(&mut cx, "Hotkeys");
    click(&mut cx, "WinLIRC");
    click(&mut cx, "Reconnect to WinLIRC");
    assert!(cx.debug_bounds("WinLIRC · Connecting").is_some());
    for _ in 0..2 {
        // A closed local port refuses the socket just after Connect returns.
        cx.executor().advance_clock(Duration::from_millis(1));
        status.set(WinLircStatus::Disconnected);
        cx.executor().advance_clock(Duration::from_millis(999));
        cx.run_until_parked();
        draw(&mut cx);
        assert_eq!(status.get(), WinLircStatus::Connecting);
        assert!(cx.debug_bounds("WinLIRC · Disconnected").is_some());
    }
    status.set(WinLircStatus::Connected);
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    draw(&mut cx);
    assert!(cx.debug_bounds("WinLIRC · Connected").is_some());
}

#[cfg(debug_assertions)]
#[test]
fn winlirc_reconnect_reports_errors_and_accepts_keyboard_retry() {
    use std::{cell::Cell, rc::Rc};
    let attempts = Rc::new(Cell::new(0));
    let status = Rc::new(Cell::new(WinLircStatus::Disconnected));
    let (_dir, _, mut cx) = show_store(|path| {
        let source = status.clone();
        let count = attempts.clone();
        Store::new(path, Snapshot::default(), |_, _| panic!("Unexpected edit")).with_winlirc(
            move || source.get(),
            move || {
                count.set(count.get() + 1);
                if count.get() == 1 {
                    return Err("Server unavailable".into());
                }
                status.set(WinLircStatus::Connecting);
                Ok(())
            },
        )
    });
    click(&mut cx, "Hotkeys");
    click(&mut cx, "WinLIRC");
    click(&mut cx, "Reconnect to WinLIRC");
    assert_eq!(attempts.get(), 1);
    assert!(cx.debug_bounds("Server unavailable").is_some());
    cx.simulate_keystrokes("enter");
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("enter").unwrap(),
    });
    draw(&mut cx);
    assert_eq!(attempts.get(), 2);
    assert!(cx.debug_bounds("Server unavailable").is_none());
    assert!(cx.debug_bounds("WinLIRC · Connecting").is_some());
}

#[cfg(debug_assertions)]
#[test]
fn hotkeys_media_and_winlirc_bindings_use_separate_controls() {
    let mut data = Snapshot {
        media_keys: vec!["Unbound".into(), "Play".into(), "Pause".into()],
        ..Snapshot::default()
    };
    for (id, group, label, value) in [
        ("media.889", "Media keys", "Toggle", Value::Choice(0)),
        ("media.890", "Media keys", "Stop", Value::Choice(2)),
        ("alias.889", "WinLIRC", "Toggle", Value::Text(String::new())),
        ("repeat.889", "WinLIRC", "Repeat", Value::Int(5)),
    ] {
        data.options.push(Setting {
            id: id.into(),
            group: group.into(),
            label: label.into(),
            value: value.clone(),
            default: value,
            page: Page::Hotkeys,
            description: String::new(),
            unavailable: None,
            choices: vec![],
        });
    }
    let (_dir, store, mut cx) = show(data);
    click(&mut cx, "Hotkeys");
    click(&mut cx, "Media keys");
    click(&mut cx, "Toggle · Unbound");
    assert!(cx.debug_bounds("Pause · Stop").is_some());
    click(&mut cx, "Play");
    assert_eq!(
        cx.update(|_, cx| store.read(cx).snapshot.options[0].value.clone()),
        Value::Choice(1)
    );
    click(&mut cx, "WinLIRC");
    click(&mut cx, "Toggle · Empty");
    cx.simulate_keystrokes("x space y enter");
    draw(&mut cx);
    assert_eq!(
        cx.update(|_, cx| store.read(cx).snapshot.options[2].value.clone()),
        Value::Text("x_y".into())
    );
    click(&mut cx, "Repeat · 5");
    cx.simulate_keystrokes("0 enter");
    draw(&mut cx);
    assert_eq!(
        cx.update(|_, cx| store.read(cx).snapshot.options[3].value.clone()),
        Value::Int(0)
    );
    click(&mut cx, "Media keys");
    click(&mut cx, "Reset Toggle");
    assert_eq!(
        cx.update(|_, cx| store.read(cx).snapshot.options[0].value.clone()),
        Value::Choice(0)
    );
}

#[cfg(debug_assertions)]
#[test]
fn selected_shortcut_resets_respect_filter_cancellation_and_reserved_commands() {
    use std::{cell::RefCell, rc::Rc};
    let mut data = Snapshot::default();
    for (id, label) in [
        ("889", "Play"),
        ("890", "Play next"),
        ("891", "Stop"),
        ("831", "Fullscreen"),
    ] {
        data.shortcuts.push(Shortcut {
            id: id.into(),
            label: label.into(),
            key: "a".into(),
            default: "b".into(),
        });
    }
    let changes = Rc::new(RefCell::new(Vec::new()));
    let log = changes.clone();
    let (_dir, store, mut cx) = show_with(data, move |change, _| {
        log.borrow_mut().push(change);
        Ok(())
    });
    click(&mut cx, "Hotkeys");
    click(&mut cx, "Select commands");
    assert!(cx.debug_bounds("Select Fullscreen").is_none());
    click(&mut cx, "Select all");
    click(&mut cx, "Select Stop");
    click(&mut cx, "Reset selected");
    click(&mut cx, "Cancel");
    assert!(changes.borrow().is_empty());
    click(&mut cx, "Search hotkeys");
    cx.simulate_keystrokes("p l a y");
    click(&mut cx, "Deselect matches");
    click(&mut cx, "Reset selected");
    assert!(cx.debug_bounds("Reset bindings").is_none());
    click(&mut cx, "Select matches");
    click(&mut cx, "Reset selected");
    click(&mut cx, "Reset bindings");
    assert_eq!(
        changes.take(),
        [Change::ResetBindings(vec!["889".into(), "890".into()])]
    );
    let keys = cx.update(|_, cx| {
        store
            .read(cx)
            .snapshot
            .shortcuts
            .iter()
            .map(|s| s.key.clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(keys, ["b", "b", "a", "a"]);
    assert!(cx.debug_bounds("Media keys").is_some());
}

#[cfg(debug_assertions)]
#[test]
fn filter_group_actions_are_confirmed_and_confined_to_the_requested_group() {
    let data = Snapshot {
        options: vec![
            option(Page::Filters, "Audio decoders", "AC3", Value::Bool(true)),
            option(Page::Filters, "Audio decoders", "AAC", Value::Bool(true)),
            option(Page::Filters, "Video decoders", "AV1", Value::Bool(true)),
        ],
        ..Snapshot::default()
    };
    let (_dir, store, mut cx) = show(data);
    click(&mut cx, "Filters");
    click(&mut cx, "Search filters");
    cx.simulate_keystrokes("a a c");
    draw(&mut cx);
    assert!(cx.debug_bounds("Disable all audio decoders").is_none());
    click(&mut cx, "Clear search");
    click(&mut cx, "Disable all audio decoders");
    click(&mut cx, "Cancel");
    assert!(cx.update(|_, cx| {
        store
            .read(cx)
            .snapshot
            .options
            .iter()
            .all(|s| s.value == Value::Bool(true))
    }));
    click(&mut cx, "Disable all audio decoders");
    click(&mut cx, "Confirm");
    let values = cx.update(|_, cx| {
        store
            .read(cx)
            .snapshot
            .options
            .iter()
            .map(|s| s.value.clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(
        values,
        [Value::Bool(false), Value::Bool(false), Value::Bool(true)]
    );
    click(&mut cx, "Enable all audio decoders");
    click(&mut cx, "Confirm");
    assert!(cx.update(|_, cx| {
        store
            .read(cx)
            .snapshot
            .options
            .iter()
            .all(|s| s.value == Value::Bool(true))
    }));
}

#[cfg(debug_assertions)]
fn export_options(registry: bool) -> Snapshot {
    Snapshot {
        options: vec![
            Setting {
                id: "catalog.general.profile_registry".into(),
                unavailable: registry.then(|| "Current location".into()),
                ..option(
                    Page::Player,
                    "Player",
                    "Store settings in the registry",
                    Value::Action { confirm: true },
                )
            },
            Setting {
                id: "catalog.general.export".into(),
                ..option(
                    Page::Player,
                    "Player",
                    "Export settings",
                    Value::Action { confirm: false },
                )
            },
        ],
        ..Snapshot::default()
    }
}

#[cfg(debug_assertions)]
#[test]
fn export_settings_uses_the_current_profile_and_only_dispatches_after_save() {
    for (registry, selected, expected) in [
        (false, "Réglages", "Réglages.ini"),
        (true, "Backup.ini", "Backup.reg"),
        (true, "Backup.REG", "Backup.REG"),
    ] {
        let changes = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let log = changes.clone();
        let (dir, _store, mut cx) = show_with(export_options(registry), move |change, _| {
            log.borrow_mut().push(change);
            Ok(())
        });
        click(&mut cx, "Search all settings");
        cx.simulate_keystrokes("e x p o r t");
        click(&mut cx, "Export settings");
        cx.simulate_new_path_selection(|_| None);
        cx.run_until_parked();
        assert!(changes.borrow().is_empty());
        assert!(cx.debug_bounds("Settings exported").is_none());
        click(&mut cx, "Export settings");
        cx.simulate_new_path_selection(|_| Some(dir.path().join(selected)));
        cx.run_until_parked();
        draw(&mut cx);
        assert_eq!(
            changes.take(),
            [Change::ExportSettings(dir.path().join(expected))]
        );
        assert!(cx.debug_bounds("Settings exported").is_some());
    }
}

#[cfg(debug_assertions)]
#[test]
fn export_settings_confirms_corrected_destination_and_reports_provider_failure() {
    let changes = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let log = changes.clone();
    let (dir, _store, mut cx) = show_with(export_options(false), move |change, _| {
        log.borrow_mut().push(change);
        Err("Cannot write settings.".into())
    });
    let existing = dir.path().join("backup.ini");
    fs::write(&existing, b"original").unwrap();
    click(&mut cx, "Player");
    for answer in ["Cancel", "Replace file"] {
        click(&mut cx, "Export settings");
        cx.simulate_new_path_selection(|_| Some(dir.path().join("backup")));
        cx.run_until_parked();
        assert!(changes.borrow().is_empty());
        click(&mut cx, answer);
    }
    assert_eq!(changes.take(), [Change::ExportSettings(existing.clone())]);
    assert_eq!(fs::read(existing).unwrap(), b"original");
    assert!(cx.debug_bounds("Dismiss").is_some());
    assert!(cx.debug_bounds("Settings exported").is_none());
}

#[cfg(debug_assertions)]
#[test]
fn path_picker_selection_stays_in_the_draft_and_respects_manual_edits() {
    let data = Snapshot {
        options: vec![
            Setting {
                id: "http.folder".into(),
                ..option(
                    Page::Playback,
                    "Downloads",
                    "Download folder",
                    Value::Text("initial".into()),
                )
            },
            option(
                Page::Advanced,
                "Advanced",
                "FFmpeg executable",
                Value::Text("ffmpeg.exe".into()),
            ),
            option(
                Page::Audio,
                "Audio",
                "External audio search paths",
                Value::Text("Audio;".into()),
            ),
            option(
                Page::Subtitles,
                "Subtitles",
                "External subtitle search paths",
                Value::Text(".;Subs".into()),
            ),
        ],
        ..Snapshot::default()
    };
    let (_dir, store, mut cx) = show(data);
    let saved = |cx: &mut VisualTestContext, i: usize| {
        cx.update(|_, cx| store.read(cx).snapshot.options[i].value.clone())
    };
    click(&mut cx, "Playback");
    click(&mut cx, "Download folder · initial");
    click(&mut cx, "Browse for Download folder");
    cx.simulate_path_prompt_response(|options| {
        assert!(!options.files && options.directories && !options.multiple);
        Some(vec![r"D:\Vidéos 2026".into()])
    });
    cx.run_until_parked();
    assert_eq!(saved(&mut cx, 0), Value::Text("initial".into()));
    click(&mut cx, "Browse for Download folder");
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();
    click(&mut cx, "Save");
    assert_eq!(saved(&mut cx, 0), Value::Text(r"D:\Vidéos 2026".into()));

    click(&mut cx, "Advanced");
    click(&mut cx, "FFmpeg executable · ffmpeg.exe");
    click(&mut cx, "Browse for FFmpeg executable");
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.directories && !options.multiple);
        Some(vec![r"D:\Tools\ffmpeg.exe".into()])
    });
    cx.run_until_parked();
    click(&mut cx, "Cancel");
    assert_eq!(saved(&mut cx, 1), Value::Text("ffmpeg.exe".into()));

    click(&mut cx, "Audio");
    click(&mut cx, "External audio search paths · Audio;");
    click(&mut cx, "Browse for External audio search paths");
    cx.simulate_path_prompt_response(|options| {
        assert!(!options.files && options.directories && options.multiple);
        Some(vec![
            r"D:\Audio".into(),
            r"E:\Tracks".into(),
            r"d:\audio".into(),
        ])
    });
    cx.run_until_parked();
    click(&mut cx, "Save");
    assert_eq!(
        saved(&mut cx, 2),
        Value::Text(r"Audio;D:\Audio;E:\Tracks".into())
    );

    click(&mut cx, "Subtitles");
    click(&mut cx, "External subtitle search paths · .;Subs");
    click(&mut cx, "Browse for External subtitle search paths");
    cx.simulate_path_prompt_response(|_| Some(vec![r"D:\Subtitles".into()]));
    cx.run_until_parked();
    cx.simulate_keystrokes("ctrl-a s u b s");
    click(&mut cx, "Save");
    assert_eq!(saved(&mut cx, 3), Value::Text("subs".into()));
}

#[cfg(debug_assertions)]
#[test]
fn path_picker_keeps_native_browse_actions_beside_their_values() {
    let data = Snapshot {
        options: vec![
            option(
                Page::Playback,
                "DVD",
                "DVD path",
                Value::Text("D:\\".into()),
            ),
            Setting {
                id: "catalog.network.dvd.browse".into(),
                ..option(
                    Page::Playback,
                    "DVD",
                    "Browse for DVD path",
                    Value::Action { confirm: false },
                )
            },
        ],
        ..Snapshot::default()
    };
    let changes = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let log = changes.clone();
    let (_dir, _store, mut cx) = show_with(data, move |change, _| {
        log.borrow_mut().push(change);
        Ok(())
    });
    click(&mut cx, "Playback");
    let value = cx.debug_bounds("DVD path · D:\\").unwrap();
    let browse = cx.debug_bounds("Browse for DVD path").unwrap();
    assert_eq!(value.center().y, browse.center().y);
    assert!(browse.left() >= value.right());
    click(&mut cx, "Browse for DVD path");
    assert_eq!(
        changes.take(),
        [Change::Set {
            id: "catalog.network.dvd.browse".into(),
            value: Value::Action { confirm: false }
        }]
    );
}
