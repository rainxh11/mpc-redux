use super::*;
use gpui::{Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, size};
use rail::{clock, fraction, markers, readout, spans, target};

#[test]
fn artwork_and_clamped_rounding() {
    assert!((1000. * fraction(797000, 2068000) - 385.4).abs() < 0.05);
    assert!((1000. * fraction(1241000, 2068000) - 600.1).abs() < 0.05);
    assert_eq!(target(624.1, 24., 1000., 2068000), 1241007);
    assert_eq!(target(24.5, 24., 1., 3), 2);
    assert_eq!(target(20., 24., 100., 700), 0);
    assert_eq!(target(135., 24., 100., 700), 700);
    assert_eq!(target(30., 24., 0., 100), 0);
    assert_eq!(fraction(1, 0), 0.);
}

#[test]
fn clock_floors_seconds_and_reserves_hours_for_the_entire_file() {
    assert_eq!(clock(3_599_999, 3_599_999), "59:59");
    assert_eq!(clock(1_999, 3_600_000), "00:00:01");
    assert_eq!(clock(3_600_000, 3_600_000), "01:00:00");
    assert_eq!(clock(360_000_000, 360_000_000), "100:00:00");
    assert_eq!(clock(0, 360_000_000), "000:00:00");
    let mut m = Model::default();
    assert_eq!(readout(&m), "00:00 / --:--");
    m.live = true;
    m.duration_ms = Some(0);
    assert_eq!(readout(&m), "LIVE");
}

#[test]
fn clustered_ticks_preserve_labels_and_do_not_snap_targets() {
    let mut m = Model {
        duration_ms: Some(1000),
        chapter_markers: true,
        chapters: [1000, 1001, 0, 501, 500, 900, 505, 101]
            .into_iter()
            .map(|t| (t, t.to_string()))
            .collect(),
        ..Default::default()
    };
    assert_eq!(markers(&m, 1000.), [101., 500., 900.]);
    assert_eq!(preview::chapter(&m, 504, 1000.), Some("505"));
    assert_eq!(preview::chapter(&m, 515, 1000.), None);
    assert_eq!(target(504., 0., 1000., 1000), 504);
    m.chapter_markers = false;
    assert!(markers(&m, 1000.).is_empty());
    assert_eq!(preview::chapter(&m, 501, 1000.), Some("501"));
}

#[test]
fn verified_coverage_clips_and_merges_without_bridging_gaps() {
    assert_eq!(
        spans(
            &[
                (0.8, 1.1),
                (-0.1, 0.1),
                (0.5, 0.4),
                (0.5, 0.6),
                (0.1, 0.2),
                (0.42, 0.55),
                (f64::NAN, 0.3)
            ],
            100.,
            false
        ),
        vec![(0., 20.), (42., 60.), (80., 100.)]
    );
}

#[test]
fn archive_coverage_clears_the_hover_thumb_and_keeps_short_windows_visible() {
    let bounds = gpui::Bounds::new(point(px(24.), px(100.)), size(px(100.), px(28.)));
    let [(start, end)] = spans(&[(0.2, 0.6)], 100., true)[..] else {
        panic!("expected one continuous archive buffer");
    };
    let line = rail::archive_strip(bounds, start, end);
    assert_eq!(line.left(), px(44.));
    assert_eq!(line.right(), px(84.));
    assert!(line.top() >= bounds.center().y - px(10.));
    assert!(line.bottom() < bounds.center().y - px(8.));
    let tiny = [(0.2, 0.2001), (0.9999, 1.), (0.5, 0.5)];
    assert_eq!(spans(&tiny, 100., true), [(20., 21.), (99., 100.)]);
    assert!(spans(&tiny, 100., false).is_empty());
}

#[test]
fn hover_cancel_release_and_stale_progress() {
    let now = Instant::now();
    let rail = Rail {
        track: Track::Time,
        width: 1000.,
        value: 100,
        max: 1000,
    };
    let m = Model {
        position_ms: 100,
        ..Default::default()
    };
    let mut s = Interaction {
        hover: Some((600, now)),
        ..Default::default()
    };
    assert_eq!(s.position(&m, now), 100);
    assert_eq!(rail.release(&mut s, 600, now, true), None);
    s.dragging = Some(Track::Time);
    s.target = 730;
    assert_eq!(s.position(&m, now), 730);
    assert!(s.cancel());
    assert_eq!(rail.release(&mut s, 740, now, true), None);
    assert_eq!(s.position(&m, now), 100);
    s.dragging = Some(Track::Time);
    assert_eq!(
        rail.release(&mut s, 780, now, false),
        Some(Action::Seek(780))
    );
    assert_eq!(rail.release(&mut s, 790, now, false), None);
    assert_eq!(s.position(&m, now + Duration::from_millis(1499)), 780);
    assert_eq!(s.position(&m, now + Duration::from_millis(1500)), 100);
}

#[test]
fn thumb_and_preview_geometry_stay_inside_small_windows() {
    for width in [360., 479., 480., 639., 640., 799., 800., 1120.] {
        let l = Layout::new(width, 216.);
        let center = (width - l.group_width()) / 2.;
        let left = if width >= 800. { 148. } else { 36. };
        let right = if width < 480. { 36. } else { 108. + 2. * l.gap };
        assert!(center >= l.inset + left && center >= l.inset + right);
        assert_eq!(l.track, 54.);
        for x in [l.inset, width / 2., width - l.inset] {
            let (edge, caret) = preview::anchor(width, x, 160.);
            assert!(edge >= 12. && edge + 160. <= width - 12.);
            assert!((edge + caret - x).abs() <= 1.);
        }
    }
}

#[test]
fn interrupted_fade_continues_from_current_opacity() {
    let start = Instant::now();
    let enter = Fade {
        start,
        from: 0.,
        visible: true,
    };
    let halfway = start + Duration::from_millis(70);
    let from = enter.sample(halfway);
    assert!(from > 0.5 && from < 1.);
    let exit = Fade {
        start: halfway,
        from,
        visible: false,
    };
    assert_eq!(exit.sample(halfway), from);
    assert_eq!(exit.sample(halfway + Duration::from_millis(181)), 0.);
}

#[derive(Default)]
struct Player {
    overlay: Overlay,
    model: Model,
    commands: Rc<RefCell<Vec<Action>>>,
    film: Rc<std::cell::Cell<usize>>,
    middle: Rc<RefCell<Vec<&'static str>>>,
    global_scrolls: Rc<std::cell::Cell<usize>>,
    global_presses: Rc<std::cell::Cell<usize>>,
}

impl Render for Player {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let film = self.film.clone();
        let commands = self.commands.clone();
        let down = self.middle.clone();
        let up = self.middle.clone();
        let scrolls = self.global_scrolls.clone();
        let mut root = div()
            .relative()
            .size_full()
            .on_scroll(move |_, _, _| scrolls.set(scrolls.get() + 1))
            .on_mouse_down(MouseButton::Middle, move |_, _, _| {
                down.borrow_mut().push("down")
            })
            .on_mouse_up(MouseButton::Middle, move |_, _, _| {
                up.borrow_mut().push("up")
            });
        for button in [MouseButton::Left, MouseButton::Right] {
            let down = self.global_presses.clone();
            let up = self.global_presses.clone();
            root = root
                .on_mouse_down(button, move |_, _, _| down.set(down.get() + 1))
                .on_mouse_up(button, move |_, _, _| up.set(up.get() + 1));
        }
        root.child(
            div()
                .absolute()
                .size_full()
                .id("film")
                .on_click(move |_, _, _| film.set(film.get() + 1)),
        )
        .child(
            self.overlay
                .render(self.model.clone(), window, cx, move |a, _, _| {
                    commands.borrow_mut().push(a)
                }),
        )
    }
}

fn player() -> Player {
    Player {
        model: Model {
            loaded: true,
            visible: true,
            seekable: true,
            duration_ms: Some(1000),
            position_ms: 250,
            reduce_motion: true,
            volume: 50,
            title: "Original.mkv".into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

fn pos(x: f32, y: f32) -> Point<Pixels> {
    point(px(x), px(y))
}

#[test]
fn repeat_points_reserve_space_only_for_valid_visible_markers() {
    let mut m = Model {
        repeat_a: Some(0),
        repeat_b: Some(1000),
        ..Default::default()
    };
    for duration in [None, Some(0)] {
        m.duration_ms = duration;
        assert_eq!(m.repeat_points(), [None, None]);
        assert_eq!(m.footer_height(360., 216.), 84.);
    }
    m.duration_ms = Some(1000);
    assert_eq!(m.repeat_points(), [Some(0), Some(1000)]);
    assert_eq!(m.footer_height(360., 216.), 84. + rail::REPEAT_GAP);
    m.duration_ms = Some(999);
    assert_eq!(m.repeat_points(), [Some(0), None]);
    m.hide_status = true;
    assert_eq!(m.footer_height(360., 216.), 54. + 16. + rail::REPEAT_GAP);
    m.hide_seekbar = true;
    assert_eq!(Layout::new(360., 216.).for_model(&m).repeat_gap, 0.);
}

#[test]
#[cfg(debug_assertions)]
fn repeat_labels_clear_each_other_and_leave_compact_seek_targets_intact() {
    let mut app = TestAppContext::single();
    let mut player = player();
    player.model.archive_buffer = true;
    player.model.availability = vec![(0.25, 0.75)];
    player.model.chapter_markers = true;
    player.model.chapters = vec![(500, "Halfway".into())];
    let actions = player.commands.clone();
    let (view, cx) = app.add_window_view(move |_, _| player);
    cx.simulate_resize(size(px(360.), px(216.)));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    draw(cx);
    let seek = cx.debug_bounds("transport-seek").unwrap();
    let set = |cx: &mut VisualTestContext, a, b| {
        view.update(cx, |p, cx| {
            p.model.repeat_a = a;
            p.model.repeat_b = b;
            cx.notify();
        });
        draw(cx);
        assert_eq!(cx.debug_bounds("transport-seek"), Some(seek));
        (
            cx.debug_bounds("transport-repeat-a"),
            cx.debug_bounds("transport-repeat-b"),
        )
    };
    let (a, b) = set(cx, Some(0), None);
    assert_eq!(a.unwrap().center().x, seek.left());
    assert!(b.is_none());
    let (a, b) = set(cx, None, Some(1000));
    assert!(a.is_none());
    assert_eq!(b.unwrap().center().x, seek.right());
    for (start, end) in [(0, 0), (0, 1000), (999, 1000), (500, 501)] {
        let (a, b) = set(cx, Some(start), Some(end));
        let (a, b) = (a.unwrap(), b.unwrap());
        assert!(a.left() >= px(0.) && b.right() <= px(360.));
        assert!(a.right() < b.left() && a.bottom() < seek.top());
    }
    cx.simulate_click(seek.center() + point(px(1.), px(0.)), Modifiers::default());
    assert_eq!(actions.take(), [Action::Seek(503)]);
    assert_eq!(set(cx, None, None), (None, None));
}

#[test]
fn actual_window_routes_only_control_clicks_to_the_overlay() {
    let mut app = TestAppContext::single();
    let player = player();
    let actions = player.commands.clone();
    let film = player.film.clone();
    let (view, cx) = app.add_window_view(move |_, _| player);
    for (width, height) in [
        (1120., 630.),
        (800., 450.),
        (640., 360.),
        (480., 270.),
        (360., 216.),
    ] {
        cx.simulate_resize(size(px(width), px(height)));
        draw(cx);
        let layout = Layout::new(width, height);
        let click = |cx: &mut VisualTestContext, x: f32| {
            cx.simulate_click(pos(x, height - layout.controls), Modifiers::default())
        };
        click(cx, width / 2.);
        click(cx, layout.inset + 18.);
        click(cx, width - layout.inset - 18.);
        assert_eq!(
            actions.take(),
            [
                Action::TogglePlay,
                Action::ToggleMute,
                if width < 480. {
                    Action::More
                } else {
                    Action::Fullscreen
                }
            ],
            "{width}"
        );
        assert_eq!(film.replace(0), 0);
        cx.simulate_click(pos(width / 2., height / 2.), Modifiers::default());
        assert_eq!(film.replace(0), 1);
    }
    view.update(cx, |root, cx| {
        root.model.visible = false;
        cx.notify();
    });
    draw(cx);
    cx.simulate_click(pos(180., 194.), Modifiers::default());
    assert_eq!(film.get(), 1);
    assert!(actions.borrow().is_empty());
}

#[test]
fn toolbar_steps_preserve_center_and_side_clearance() {
    for toolbar_size in [0, 24, 27, 28, 32, 36, 40, 44, 48, 64] {
        let model = Model {
            toolbar_size,
            ..Default::default()
        };
        for width in 360..=1120 {
            let l = Layout::new(width as f32, 216.).for_model(&model);
            let side = (l.width - l.group_width()) / 2. - l.inset;
            let audio = l.button + if width >= 800 { l.gap + 104. } else { 0. };
            let gpu = if width >= 640 { 52. + l.gap } else { 0. };
            let right = gpu
                + l.button
                + if l.settings {
                    2. * (l.button + l.gap)
                } else {
                    0.
                };
            assert!(
                side >= audio.max(right) + l.gap,
                "{toolbar_size} at {width}"
            );
            if toolbar_size < 28 {
                assert_eq!(l.button, 36.);
                assert_eq!(l.track, 54.);
                assert_eq!(l.full, width >= 640);
                assert_eq!(l.settings, width >= 480);
            } else {
                assert_eq!(l.button, toolbar_size.min(48) as f32 + 12.);
                assert!(l.track - 14. >= l.controls + l.play_size() / 2.);
            }
        }
    }
}

#[test]
#[cfg(debug_assertions)]
fn enabled_controls_request_a_pointing_hand() {
    let mut app = TestAppContext::single();
    let (_, cx) = app.add_window_view(|_, _| player());
    cx.simulate_resize(size(px(1120.), px(630.)));
    draw(cx);
    for id in [
        "transport-play",
        "transport-mute",
        "transport-volume",
        "transport-time",
        "transport-seek",
        "transport-subtitles",
        "transport-settings",
        "transport-fullscreen",
    ] {
        let bounds = cx
            .debug_bounds(id)
            .unwrap_or_else(|| panic!("missing {id}"));
        cx.simulate_mouse_move(bounds.center(), None, Modifiers::default());
        draw(cx);
        let debug = cx.cx.update(|app| app.debug_state());
        assert_eq!(debug["windows"][0]["cursor_style"], "PointingHand", "{id}");
    }
}

#[test]
#[cfg(debug_assertions)]
fn large_toolbar_keeps_play_centered_and_volume_operable() {
    let mut app = TestAppContext::single();
    let mut player = player();
    player.model.toolbar_size = 48;
    player.model.gpu_decoding = true;
    let actions = player.commands.clone();
    let state = player.overlay.state.clone();
    let (_, cx) = app.add_window_view(move |_, _| player);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let mods = Modifiers::default();
    for (width, height) in [(1120., 630.), (800., 450.), (640., 360.), (360., 216.)] {
        cx.simulate_resize(size(px(width), px(height)));
        draw(cx);
        let play = cx.debug_bounds("transport-play").unwrap();
        let mute = cx.debug_bounds("transport-mute").unwrap();
        let seek = cx.debug_bounds("transport-seek").unwrap();
        assert_eq!(play.size, size(px(68.), px(68.)));
        assert_eq!(mute.size, size(px(60.), px(60.)));
        assert_eq!(play.center().x, px(width / 2.));
        assert!(seek.bottom() <= play.top() && play.bottom() <= px(height));
        let close = cx.debug_bounds("transport-close").unwrap();
        assert_eq!(close.size, size(px(46.), px(48.)));
        assert_eq!(close.top(), px(0.));
        assert_eq!(close.right(), px(width));
        let last = cx
            .debug_bounds("transport-next")
            .or_else(|| cx.debug_bounds("transport-forward-10"))
            .unwrap();
        let first = cx
            .debug_bounds("transport-gpu")
            .or_else(|| cx.debug_bounds("transport-more"))
            .unwrap();
        assert!(first.left() > last.right());
        assert_eq!(cx.debug_bounds("transport-gpu").is_some(), width >= 640.);
        let target = point(play.left() + px(2.), play.center().y);
        cx.simulate_mouse_down(target, MouseButton::Left, mods);
        assert_eq!(actions.take(), [Action::TogglePlay]);
        cx.simulate_mouse_up(target, MouseButton::Left, mods);
        assert!(actions.take().is_empty());
        if width < 800. {
            cx.simulate_mouse_move(mute.center(), None, mods);
            draw(cx);
            assert!(state.borrow().flyout);
        }
        let volume = cx.debug_bounds("transport-volume").unwrap();
        if width < 800. {
            assert!(volume.bottom() < mute.top());
        } else {
            assert_eq!(volume.center().y, mute.center().y);
        }
        cx.simulate_mouse_move(volume.center(), None, mods);
        cx.simulate_click(volume.center(), mods);
        assert_eq!(actions.take(), [Action::SetVolume(50)]);
        cx.simulate_mouse_move(pos(width / 2., 60.), None, mods);
        assert!(!state.borrow().flyout);
    }
}

#[test]
#[cfg(debug_assertions)]
fn gpu_chip_tracks_active_decoding_without_moving_subtitles() {
    let mut app = TestAppContext::single();
    let player = player();
    let actions = player.commands.clone();
    let (view, cx) = app.add_window_view(move |_, _| player);
    let set_gpu = |cx: &mut VisualTestContext, active| {
        view.update(cx, |root, cx| {
            root.model.gpu_decoding = active;
            cx.notify();
        });
        draw(cx);
    };
    for (width, height) in [(640., 216.), (800., 450.), (1120., 630.)] {
        cx.simulate_resize(size(px(width), px(height)));
        draw(cx);
        let cc = cx.debug_bounds("transport-subtitles").unwrap();
        assert!(cx.debug_bounds("transport-gpu").is_none());
        set_gpu(cx, true);
        let chip = cx.debug_bounds("transport-gpu").unwrap();
        assert_eq!(cx.debug_bounds("transport-subtitles"), Some(cc));
        assert_eq!(chip.center().y, cc.center().y);
        assert_eq!(chip.right() + px(8.), cc.left());
        assert!(chip.left() >= cx.debug_bounds("transport-next").unwrap().right() + px(8.));
        cx.simulate_click(cc.center(), Modifiers::default());
        assert_eq!(actions.take(), [Action::Subtitles]);
        set_gpu(cx, false);
        assert!(cx.debug_bounds("transport-gpu").is_none());
    }
    set_gpu(cx, true);
    cx.simulate_resize(size(px(639.), px(360.)));
    draw(cx);
    assert!(cx.debug_bounds("transport-gpu").is_none());
    assert!(cx.debug_bounds("transport-subtitles").is_none());
    assert!(cx.debug_bounds("transport-more").is_some());
}

#[test]
fn off_track_release_commits_once_and_capture_loss_does_not_seek() {
    let mut app = TestAppContext::single();
    let player = player();
    let actions = player.commands.clone();
    let state = player.overlay.state.clone();
    let (_, cx) = app.add_window_view(move |_, _| player);
    cx.simulate_resize(size(px(1048.), px(630.)));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    draw(cx);
    assert!(cx.update(|window, _| window.is_window_active()));
    #[cfg(debug_assertions)]
    assert_eq!(
        cx.debug_bounds("transport-seek"),
        Some(gpui::Bounds::new(pos(24., 540.), size(px(1000.), px(28.))))
    );
    let mods = Modifiers::default();
    cx.simulate_mouse_move(pos(220., 554.), None, mods);
    cx.simulate_mouse_down(pos(220., 554.), MouseButton::Left, mods);
    assert_eq!(state.borrow().dragging, Some(Track::Time));
    cx.simulate_mouse_move(pos(508., 300.), MouseButton::Left, mods);
    assert_eq!(state.borrow().target, 484);
    assert!(actions.borrow().is_empty());
    cx.simulate_mouse_up(pos(924., 300.), MouseButton::Left, mods);
    assert_eq!(actions.take(), [Action::Seek(900)]);
    cx.simulate_mouse_down(pos(500., 554.), MouseButton::Left, mods);
    cx.simulate_mouse_move(pos(280., 400.), None, mods);
    cx.simulate_mouse_up(pos(650., 540.), MouseButton::Left, mods);
    assert!(actions.borrow().is_empty());
}

#[test]
fn volume_rail_wheel_and_flyout_do_not_seek() {
    let mut app = TestAppContext::single();
    let player = player();
    let actions = player.commands.clone();
    let state = player.overlay.state.clone();
    let (_, cx) = app.add_window_view(move |_, _| player);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let mods = Modifiers::default();
    cx.simulate_resize(size(px(1120.), px(630.)));
    draw(cx);
    cx.simulate_event(gpui::ScrollEvent {
        position: pos(120., 594.),
        delta: gpui::ScrollDelta::Lines(point(0., 1.)),
        ..Default::default()
    });
    cx.simulate_click(pos(94., 594.), mods);
    assert_eq!(
        actions.take(),
        [Action::VolumeWheel(1), Action::SetVolume(25)]
    );
    cx.simulate_resize(size(px(640.), px(360.)));
    draw(cx);
    cx.simulate_mouse_move(pos(34., 324.), None, mods);
    draw(cx);
    assert!(state.borrow().flyout);
    cx.simulate_mouse_move(pos(80., 287.), None, mods);
    cx.simulate_click(pos(80., 287.), mods);
    assert_eq!(actions.take(), [Action::SetVolume(50)]);
    cx.simulate_mouse_move(pos(300., 120.), None, mods);
    assert!(!state.borrow().flyout);
}

#[test]
fn volume_wheel_forwards_each_direction_once_without_a_model_refresh() {
    use gpui::ScrollDelta::{Lines, Pixels};
    let mut app = TestAppContext::single();
    let mut player = player();
    player.model.volume = 53;
    let actions = player.commands.clone();
    let global = player.global_scrolls.clone();
    let (_, cx) = app.add_window_view(move |_, _| player);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    cx.simulate_resize(size(px(1120.), px(630.)));
    draw(cx);
    let scroll = |cx: &mut VisualTestContext, position, delta, shift| {
        cx.simulate_event(gpui::ScrollEvent {
            position,
            delta,
            modifiers: Modifiers {
                shift,
                ..Default::default()
            },
            ..Default::default()
        });
    };
    let mute = pos(42., 594.);
    let rail = pos(120., 594.);
    for target in [mute, rail] {
        for dy in [1., 1., 3., -0.25] {
            scroll(cx, target, Lines(point(0., dy)), false);
        }
        assert_eq!(actions.take(), [1, 1, 1, -1].map(Action::VolumeWheel));
    }
    scroll(cx, rail, Lines(point(-3., 0.)), true);
    scroll(cx, rail, Lines(point(3., 0.)), true);
    scroll(cx, rail, Lines(point(3., 0.)), false);
    scroll(cx, mute, Lines(point(0., 0.)), false);
    scroll(cx, mute, Pixels(pos(2., -0.5)), true);
    scroll(cx, mute, Pixels(pos(1., 0.)), true);
    assert_eq!(
        actions.take(),
        [-1, 1, 0, 0, -1, 0].map(Action::VolumeWheel)
    );
    cx.simulate_resize(size(px(640.), px(360.)));
    draw(cx);
    cx.simulate_mouse_move(pos(34., 324.), None, Modifiers::default());
    draw(cx);
    for target in [pos(34., 324.), pos(80., 287.), pos(20., 287.)] {
        scroll(cx, target, Lines(point(0., -1.)), false);
        assert_eq!(actions.take(), [Action::VolumeWheel(-1)]);
    }
    assert_eq!(global.get(), 0);
    scroll(cx, pos(320., 160.), Lines(point(0., 1.)), false);
    assert_eq!(global.get(), 1);
    assert!(actions.borrow().is_empty());
}

#[test]
fn caption_clicks_and_fullscreen_header() {
    let mut app = TestAppContext::single();
    let mut player = player();
    player.model.reduce_motion = false;
    let actions = player.commands.clone();
    let film = player.film.clone();
    let (view, cx) = app.add_window_view(move |_, _| player);
    cx.simulate_resize(size(px(800.), px(450.)));
    draw(cx);
    for x in [685., 731., 777.] {
        cx.simulate_mouse_move(pos(x, 24.), None, Modifiers::default());
        cx.simulate_click(pos(x, 24.), Modifiers::default());
    }
    assert_eq!(
        actions.take(),
        [Action::Minimize, Action::Maximize, Action::Close]
    );
    assert_eq!(film.get(), 0);
    view.update(cx, |root, cx| {
        root.model.fullscreen = true;
        cx.notify();
    });
    draw(cx);
    cx.simulate_click(pos(777., 24.), Modifiers::default());
    assert!(actions.borrow().is_empty());
    assert_eq!(film.get(), 1);
}

#[test]
fn flybar_routes_client_clicks_even_when_the_other_controls_are_hidden() {
    let mut app = TestAppContext::single();
    let mut player = player();
    player.model.visible = false;
    player.model.hide_caption = true;
    player.model.hide_seekbar = true;
    player.model.hide_transport = true;
    player.model.hide_status = true;
    player.model.hide_backdrop = true;
    player.model.flybar_visible = true;
    player.model.flybar_pinned = true;
    player.model.toolbar_size = 48;
    let actions = player.commands.clone();
    let film = player.film.clone();
    let (view, cx) = app.add_window_view(move |_, _| player);
    cx.simulate_resize(size(px(360.), px(216.)));
    draw(cx);
    let click = |cx: &mut VisualTestContext, x| {
        cx.simulate_click(pos(x, 26.), Modifiers::default());
    };
    for x in [94., 138., 174., 218., 254., 290., 326.] {
        click(cx, x);
    }
    // Neither the dividers nor the outer padding belong to the movie.
    for x in [74., 116., 196., 346.] {
        click(cx, x);
    }
    assert_eq!(
        actions.take(),
        [
            Action::ToggleFlybarPin,
            Action::Settings,
            Action::Properties,
            Action::Fullscreen,
            Action::Minimize,
            Action::Maximize,
            Action::Close,
        ]
    );
    assert_eq!(film.get(), 0);
    view.update(cx, |root, cx| {
        root.model.loaded = false;
        cx.notify();
    });
    draw(cx);
    click(cx, 174.);
    assert!(actions.take().is_empty());
    assert_eq!(film.get(), 0);
    view.update(cx, |root, cx| {
        root.model.flybar_visible = false;
        cx.notify();
    });
    draw(cx);
    click(cx, 94.);
    assert!(actions.take().is_empty());
    assert_eq!(film.get(), 1);
}

#[test]
fn toolbar_colors_are_independent_of_caption_and_flybar_colors() {
    use controls::icon_colors;
    use gpui::{Hsla, white};
    let mut m = Model::default();
    assert_eq!(
        icon_colors(&m, Action::TogglePlay, false, false),
        (white(), None)
    );
    m.icon_face = Some(0xfacb67);
    let face = Hsla::from(rgb(0xfacb67));
    assert_eq!(
        icon_colors(&m, Action::ToggleMute, false, false),
        (face, None)
    );
    m.icon_outline = Some(0x102030);
    m.light_title = Some((0xf8f8fa, 0x141418));
    let outline = Hsla::from(rgb(0x102030));
    let caption = Hsla::from(rgb(0x141418));
    assert_eq!(
        icon_colors(&m, Action::Subtitles, false, false),
        (face, Some(outline))
    );
    let (dim, edge) = icon_colors(&m, Action::Previous, false, true);
    assert_eq!(dim, face.opacity(0.45));
    assert!(edge.is_some_and(|c| c.a > 0. && c.a < dim.a));
    for action in [Action::Minimize, Action::Maximize, Action::Close] {
        assert_eq!(icon_colors(&m, action, false, false), (caption, None));
        assert_eq!(icon_colors(&m, action, true, false), (white(), None));
    }
    m.flybar_pinned = true;
    m.accent = 0x71efbf;
    assert_eq!(
        icon_colors(&m, Action::ToggleFlybarPin, true, false),
        (Hsla::from(rgb(m.accent)), None)
    );
    assert_eq!(
        icon_colors(&m, Action::Properties, true, true),
        (white().opacity(0.45), None)
    );
    m.hide_backdrop = true;
    m.icon_face = None;
    assert_eq!(m.title_colors(), None);
    assert_eq!(
        icon_colors(&m, Action::Close, false, false),
        (white(), None)
    );
    assert_eq!(
        icon_colors(&m, Action::TogglePlay, false, false),
        (white(), Some(outline))
    );
}

#[test]
#[cfg(debug_assertions)]
fn loading_shows_inert_playback_controls_and_an_active_caption() {
    let mut app = TestAppContext::single();
    let mut player = player();
    player.model.loading = true;
    player.model.loaded = false;
    let actions = player.commands.clone();
    let (_, cx) = app.add_window_view(move |_, _| player);
    cx.simulate_resize(size(px(1120.), px(630.)));
    draw(cx);
    for id in ["transport-play", "transport-subtitles", "transport-time", "transport-close"] {
        let target = cx.debug_bounds(id).unwrap().center();
        cx.simulate_mouse_move(target, None, Modifiers::default());
        cx.simulate_click(target, Modifiers::default());
    }
    assert_eq!(actions.take(), [Action::Close]);
}

#[test]
#[cfg(debug_assertions)]
fn custom_toolbar_and_light_header_keep_bounds_and_click_targets() {
    let mut app = TestAppContext::single();
    let mut player = player();
    player.model.media_title = "Episode one".into();
    let actions = player.commands.clone();
    let (view, cx) = app.add_window_view(move |_, _| player);
    cx.simulate_resize(size(px(1120.), px(630.)));
    draw(cx);
    let ids = [
        "transport-title",
        "transport-media-title",
        "transport-close",
        "transport-play",
        "transport-previous",
        "transport-subtitles",
    ];
    let before = ids.map(|id| cx.debug_bounds(id).unwrap());
    view.update(cx, |p, cx| {
        p.model.icon_face = Some(0xeed08e);
        p.model.icon_outline = Some(0x213354);
        p.model.light_title = Some((0xf9f9ff, 0x101219));
        cx.notify();
    });
    draw(cx);
    assert_eq!(ids.map(|id| cx.debug_bounds(id).unwrap()), before);
    let [_, _, close, play, previous, subtitles] = before;
    for target in [previous, play, subtitles, close] {
        cx.simulate_mouse_move(target.center(), None, Modifiers::default());
        draw(cx);
        cx.simulate_click(target.center(), Modifiers::default());
    }
    assert_eq!(
        actions.take(),
        [Action::TogglePlay, Action::Subtitles, Action::Close]
    );
}

#[test]
#[cfg(debug_assertions)]
fn playback_header_stacks_metadata_without_moving_the_window_buttons() {
    let mut app = TestAppContext::single();
    let mut player = player();
    player.model.title = format!("S02E02 {}.mkv", "An episode ".repeat(20));
    player.model.media_title = "The second season ".repeat(20);
    let (view, cx) = app.add_window_view(move |_, _| player);
    for width in [360., 640., 1120.] {
        cx.simulate_resize(size(px(width), px(360.)));
        draw(cx);
        let primary = cx.debug_bounds("transport-title").unwrap();
        let detail = cx.debug_bounds("transport-media-title").unwrap();
        let minimize = cx.debug_bounds("transport-minimize").unwrap();
        assert_eq!(primary.left(), detail.left());
        assert!(primary.bottom() <= detail.top());
        assert!(primary.size.height > detail.size.height);
        assert!(primary.top() >= px(0.) && detail.bottom() <= px(48.));
        assert!(primary.right() <= minimize.left() && detail.right() <= minimize.left());
        assert!(primary.size.width > px(100.));
    }
    view.update(cx, |root, cx| {
        root.model.media_title.clear();
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds("transport-media-title").is_none());
    assert_eq!(
        cx.debug_bounds("transport-title").unwrap().center().y,
        px(24.)
    );
}

#[test]
#[cfg(debug_assertions)]
fn fullscreen_flybar_keeps_its_bounds_and_clears_the_title() {
    let mut app = TestAppContext::single();
    let mut player = player();
    player.model.title = "A very long title ".repeat(20);
    player.model.media_title = "A long season name ".repeat(20);
    player.model.fullscreen = true;
    player.model.flybar_visible = true;
    let (view, cx) = app.add_window_view(move |_, _| player);
    for width in [360., 640., 1120.] {
        cx.simulate_resize(size(px(width), px(360.)));
        draw(cx);
        let bar = cx.debug_bounds("flybar").unwrap();
        assert_eq!(bar.origin, pos(width - 288., 4.));
        assert_eq!(bar.size, size(px(276.), px(44.)));
        assert!(cx.debug_bounds("transport-title").unwrap().right() + px(8.) <= bar.left());
        assert!(cx.debug_bounds("transport-media-title").unwrap().right() + px(8.) <= bar.left());
        assert!(cx.debug_bounds("transport-close").is_none());
        let fs = cx.debug_bounds("flybar-fullscreen").unwrap();
        assert_eq!(fs.center(), pos(width - 142., 26.));
        assert_eq!(fs.size, size(px(36.), px(36.)));
    }
    let bar = cx.debug_bounds("flybar").unwrap();
    view.update(cx, |root, cx| {
        root.model.visible = false;
        cx.notify();
    });
    draw(cx);
    assert_eq!(cx.debug_bounds("flybar"), Some(bar));
    assert!(cx.debug_bounds("transport-title").is_none());
    assert!(cx.debug_bounds("transport-play").is_none());
}

#[test]
fn flybar_keyboard_focus_is_independent_of_transport_visibility() {
    let mut app = TestAppContext::single();
    let mut player = player();
    player.model.visible = false;
    player.model.fullscreen = true;
    player.model.flybar_visible = true;
    let actions = player.commands.clone();
    let (view, cx) = app.add_window_view(move |_, _| player);
    draw(cx);
    let scope = view.update(cx, |root, _| root.overlay.flybar_focus.clone().unwrap());
    cx.update(|window, cx| {
        window.focus(&scope, cx);
        window.focus_next(cx);
    });
    draw(cx);
    assert!(view.update(cx, |root, _| root.overlay.flybar_focused()));
    assert!(!view.update(cx, |root, _| root.overlay.busy()));
    for key in ["space", "enter"] {
        cx.simulate_keystrokes(key);
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: gpui::Keystroke::parse(key).unwrap(),
        });
        assert_eq!(actions.take(), [Action::ToggleFlybarPin]);
        view.update(cx, |root, cx| {
            root.model.flybar_pinned = !root.model.flybar_pinned;
            cx.notify();
        });
        draw(cx);
    }
}

#[test]
fn focused_button_is_keyboard_operable_and_pins_visibility() {
    let mut app = TestAppContext::single();
    let player = player();
    let actions = player.commands.clone();
    let (view, cx) = app.add_window_view(move |_, _| player);
    draw(cx);
    let scope = view.update(cx, |root, _| root.overlay.focus.clone().unwrap());
    cx.update(|window, cx| {
        window.focus(&scope, cx);
        window.focus_next(cx);
    });
    draw(cx);
    assert!(view.update(cx, |root, _| root.overlay.busy()));
    cx.simulate_keystrokes("space");
    // simulate_keystrokes delivers only key-down. Buttons click on release.
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("space").unwrap(),
    });
    assert_eq!(actions.take(), [Action::Minimize]);
}

#[test]
fn seekbar_owns_middle_press_and_release_even_after_dragging_onto_video() {
    let mut app = TestAppContext::single();
    let player = player();
    let actions = player.commands.clone();
    let global = player.middle.clone();
    let state = player.overlay.state.clone();
    let (view, cx) = app.add_window_view(move |_, _| player);
    cx.simulate_resize(size(px(1048.), px(630.)));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    draw(cx);
    let mods = Modifiers::default();
    let seek = pos(524., 554.);
    let video = pos(524., 300.);
    let volume = pos(94., 594.);
    for end in [seek, video] {
        cx.simulate_mouse_down(seek, MouseButton::Middle, mods);
        assert_eq!(actions.take(), [Action::TogglePreview]);
        cx.simulate_mouse_move(end, MouseButton::Middle, mods);
        draw(cx);
        cx.simulate_mouse_up(end, MouseButton::Middle, mods);
        assert!(state.borrow().consumed_buttons.is_empty());
        assert!(global.borrow().is_empty());
        assert!(actions.borrow().is_empty());
    }
    // The volume rail already occludes the movie. Only a gesture on the
    // video itself should reach the player's configured middle binding.
    cx.simulate_mouse_down(volume, MouseButton::Middle, mods);
    cx.simulate_mouse_up(volume, MouseButton::Middle, mods);
    assert!(global.borrow().is_empty());
    assert!(actions.borrow().is_empty());
    cx.simulate_mouse_down(video, MouseButton::Middle, mods);
    cx.simulate_mouse_up(video, MouseButton::Middle, mods);
    assert_eq!(global.take(), ["down", "up"]);
    assert!(actions.borrow().is_empty());
    cx.simulate_mouse_down(seek, MouseButton::Middle, mods);
    view.update(cx, |p, cx| {
        p.model.visible = false;
        cx.notify();
    });
    draw(cx);
    cx.simulate_mouse_up(video, MouseButton::Middle, mods);
    assert!(state.borrow().consumed_buttons.is_empty());
    assert!(global.borrow().is_empty());
    assert_eq!(actions.take(), [Action::TogglePreview]);
}

#[test]
fn middle_toggle_requests_the_stationary_target_each_time_previews_are_enabled() {
    let mut app = TestAppContext::single();
    let mut player = player();
    player.model.hide_tooltip = true;
    let state = player.overlay.state.clone();
    let actions = player.commands.clone();
    let (view, cx) = app.add_window_view(move |_, _| player);
    cx.simulate_resize(size(px(1048.), px(630.)));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    draw(cx);
    let at = pos(324., 554.);
    for enabled in [true, false, true] {
        cx.simulate_mouse_down(at, MouseButton::Middle, Modifiers::default());
        view.update(cx, |p, cx| {
            p.model.seek_previews = enabled;
            cx.notify();
        });
        draw(cx);
        cx.simulate_mouse_up(at, MouseButton::Middle, Modifiers::default());
        let s = state.borrow();
        assert_eq!(s.preview_sent.map(|(ms, _)| ms), enabled.then_some(300));
        assert!(s.pending.is_none() && s.dragging.is_none());
    }
    let actions = actions.borrow();
    assert_eq!(
        actions
            .iter()
            .filter(|a| **a == Action::TogglePreview)
            .count(),
        3
    );
    assert!(
        actions
            .iter()
            .all(|a| matches!(a, Action::TogglePreview | Action::Preview(_)))
    );
}

#[test]
fn hover_preview_never_seeks_and_media_change_cancels_a_drag() {
    let mut app = TestAppContext::single();
    let mut player = player();
    player.model.seek_previews = true;
    player.model.chapters = vec![(500, "Chapter".into())];
    let actions = player.commands.clone();
    let state = player.overlay.state.clone();
    let (view, cx) = app.add_window_view(move |_, _| player);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    cx.simulate_resize(size(px(1048.), px(630.)));
    draw(cx);
    let mods = Modifiers::default();
    cx.simulate_mouse_move(pos(524., 554.), None, mods);
    assert_eq!(state.borrow().hover.map(|(at, _)| at), Some(500));
    state.borrow_mut().hover = Some((500, Instant::now() - Duration::from_millis(111)));
    draw(cx);
    assert_eq!(state.borrow().preview_sent.map(|(at, _)| at), Some(500));
    view.update(cx, |root, cx| {
        assert!(
            !root.overlay.cancel(),
            "A passive preview must let Escape reach the player"
        );
        cx.notify();
    });
    assert!(state.borrow().hover.is_none());
    draw(cx);
    assert!(state.borrow().preview_sent.is_none());
    cx.simulate_mouse_down(pos(524., 554.), MouseButton::Left, mods);
    view.update(cx, |root, cx| {
        assert!(root.overlay.cancel(), "A drag must consume Escape");
        cx.notify();
    });
    cx.simulate_mouse_up(pos(700., 554.), MouseButton::Left, mods);
    assert!(state.borrow().pending.is_none());
    cx.simulate_mouse_down(pos(524., 554.), MouseButton::Left, mods);
    assert_eq!(state.borrow().dragging, Some(Track::Time));
    view.update(cx, |root, cx| {
        root.model.generation += 1;
        cx.notify();
    });
    draw(cx);
    cx.simulate_mouse_up(pos(700., 554.), MouseButton::Left, mods);
    assert!(
        actions
            .borrow()
            .iter()
            .all(|a| matches!(a, Action::Preview(_)))
    );
    assert!(state.borrow().pending.is_none());
    assert!(state.borrow().preview_sent.is_none());
}

#[test]
fn time_chip_clears_both_readouts_at_full_and_compact_widths() {
    use preview::readout_gap;
    assert_eq!(readout_gap(1120., 24., 788., 56., 105., 268.), 42.);
    assert_eq!(readout_gap(1120., 24., 788., 56., 105., 0.), 16.);
    assert_eq!(readout_gap(360., 16., 260., 56., 105., 225.), 64.);
    assert_eq!(readout_gap(1120., 24., 12., 160., 105., 225.), 42.);
}

#[test]
fn native_bar_presets_reflow_without_hidden_click_targets() {
    let mut app = TestAppContext::single();
    let mut player = player();
    player.model.hide_caption = true;
    player.model.hide_transport = true;
    player.model.hide_status = true;
    player.model.availability = vec![(0.2, 0.4)];
    let actions = player.commands.clone();
    let film = player.film.clone();
    let state = player.overlay.state.clone();
    let (view, cx) = app.add_window_view(move |_, _| player);
    cx.simulate_resize(size(px(1048.), px(630.)));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    draw(cx);
    let mods = Modifiers::default();
    cx.simulate_click(pos(1025., 24.), mods);
    cx.simulate_click(pos(524., 554.), mods);
    assert_eq!(film.replace(0), 2);
    // The verified piece rail remains interactive at the bottom edge.
    cx.simulate_click(pos(524., 610.), mods);
    assert_eq!(actions.take(), [Action::Seek(500)]);
    cx.simulate_mouse_down(pos(305., 610.), MouseButton::Left, mods);
    assert_eq!(state.borrow().dragging, Some(Track::Time));
    view.update(cx, |p, cx| {
        p.model.hide_seekbar = true;
        cx.notify()
    });
    draw(cx);
    assert!(state.borrow().dragging.is_none());
    cx.simulate_mouse_up(pos(890., 610.), MouseButton::Left, mods);
    for y in [554., 594., 610.] {
        cx.simulate_click(pos(524., y), mods);
    }
    assert_eq!(film.get(), 3);
    assert!(actions.take().is_empty());
    view.update(cx, |p, cx| {
        p.model.hide_transport = false;
        cx.notify()
    });
    draw(cx);
    cx.simulate_click(pos(524., 594.), mods);
    assert_eq!(actions.take(), [Action::TogglePlay]);
}

#[test]
fn hidden_rows_shrink_the_scrim_and_preserve_compact_rail_bounds() {
    for (width, height, normal) in [(1120., 630., 116.), (360., 216., 84.)] {
        let layout = Layout::new(width, height);
        let mut m = Model::default();
        assert_eq!(layout.footer_height(&m), normal);
        assert_eq!(m.footer_height(width, height), normal);
        m.transfer = "1.5 MB/s".into();
        assert_eq!(
            m.footer_height(width, height),
            normal + if width < 520. { 22. } else { 0. }
        );
        m.hide_status = true;
        assert!(layout.footer_height(&m) < normal);
        m.hide_transport = true;
        let rail = layout.for_model(&m);
        assert!(rail.track >= 14. && rail.track < layout.track);
        assert!(rail.footer_height(&m) < layout.footer_height(&m));
        m.hide_seekbar = true;
        assert_eq!(rail.footer_height(&m), 0.);
        assert_eq!(m.footer_height(width, height), 0.);
        m.hide_status = false;
        assert_eq!(rail.status_bottom(&m), 8.);
    }
}

#[test]
fn status_clock_cache_tracks_displayed_precision_and_countdown_boundaries() {
    let mut app = TestAppContext::single();
    let (_, cx) = app.add_window_view(|_, _| player());
    cx.update(|window, _| {
        let mut label = ClockLabel::default();
        let mut model = Model {
            duration_ms: Some(9500),
            position_ms: 1500,
            remaining_time: true,
            ..Default::default()
        };
        let mut check = |m: &Model, expected: &str| {
            label.update(m, window);
            assert_eq!(readout(m), expected);
            assert_eq!(&*label.text, format!("\u{2066}{expected}\u{2069}"));
            assert_eq!(&*label.name, format!("Playback time {expected}"));
            label.width
        };
        check(&model, "- 00:08 / 00:09");
        model.position_ms += 1;
        check(&model, "- 00:07 / 00:09");
        model.show_milliseconds = true;
        let width = check(&model, "- 00:07.999 / 00:09.500");
        model.position_ms += 1;
        assert_eq!(check(&model, "- 00:07.998 / 00:09.500"), width);
        model.duration_ms = None;
        check(&model, "00:01.502 / --:--");
        model.live = true;
        check(&model, "LIVE");
    });
}

#[test]
#[cfg(debug_assertions)]
fn clock_owns_mouse_gestures_and_keyboard_activation() {
    let mut app = TestAppContext::single();
    let mut player = player();
    player.model.hide_caption = true;
    player.model.hide_transport = true;
    player.model.hide_seekbar = true;
    let actions = player.commands.clone();
    let film = player.film.clone();
    let presses = player.global_presses.clone();
    let (view, cx) = app.add_window_view(move |_, _| player);
    cx.simulate_resize(size(px(360.), px(216.)));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    draw(cx);
    let at = cx.debug_bounds("transport-time").unwrap().center();
    let mods = Modifiers::default();
    for (button, action) in [
        (MouseButton::Left, Action::ToggleRemainingTime),
        (MouseButton::Right, Action::TimeMenu),
    ] {
        for end in [at, pos(180., 80.)] {
            cx.simulate_mouse_down(at, button, mods);
            assert_eq!(actions.take(), [action]);
            draw(cx);
            cx.simulate_mouse_up(end, button, mods);
            assert!(actions.borrow().is_empty());
            assert_eq!(film.get(), 0);
            assert_eq!(presses.get(), 0);
        }
    }
    let scope = view.update(cx, |root, _| root.overlay.focus.clone().unwrap());
    cx.update(|window, cx| {
        window.focus(&scope, cx);
        window.focus_next(cx);
    });
    draw(cx);
    for key in ["space", "enter"] {
        cx.simulate_keystrokes(key);
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: gpui::Keystroke::parse(key).unwrap(),
        });
        assert_eq!(actions.take(), [Action::ToggleRemainingTime]);
    }
    view.update(cx, |p, cx| {
        p.model.hide_status = true;
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds("transport-time").is_none());
    cx.simulate_click(at, mods);
    assert_eq!(film.get(), 1);
    assert!(actions.borrow().is_empty());
}

#[test]
#[cfg(debug_assertions)]
fn precise_clock_and_transfer_keep_separate_bounds() {
    let mut app = TestAppContext::single();
    let mut player = player();
    player.model.duration_ms = Some(360_000_999);
    player.model.show_milliseconds = true;
    player.model.zero_hours = true;
    player.model.remaining_time = true;
    player.model.transfer = "Downloading at 1234 KB/s ".repeat(4);
    let (_, cx) = app.add_window_view(move |_, _| player);
    for width in [360., 519., 520., 800.] {
        cx.simulate_resize(size(px(width), px(216.)));
        draw(cx);
        let clock = cx.debug_bounds("transport-time").unwrap();
        let transfer = cx.debug_bounds("transport-transfer").unwrap();
        let rail = cx.debug_bounds("transport-seek").unwrap();
        assert!(clock.bottom() <= rail.top());
        assert!(clock.left() == rail.left() && clock.right() <= rail.right());
        assert!(transfer.bottom() <= clock.top() || transfer.left() >= clock.right() + px(12.));
    }
}

#[test]
#[cfg(debug_assertions)]
fn quality_picker_opens_above_the_status_row_without_clicking_the_movie() {
    let mut app = TestAppContext::single();
    let mut player = player();
    let actions = player.commands.clone();
    let film = player.film.clone();
    player.model.quality = "DASH AV1 2160p".into();
    let model = player.model.clone();
    let (_, cx) = app.add_window_view(move |_, _| player);
    for width in [360., 539., 540., 1120.] {
        cx.simulate_resize(size(px(width), px(360.)));
        draw(cx);
        let clock = cx.debug_bounds("transport-time").unwrap();
        let button = cx.debug_bounds("quality-button").unwrap();
        let seek = cx.debug_bounds("transport-seek").unwrap();
        let (right, bottom) = model.quality_anchor(width, 360.);
        assert!(button.bottom() <= clock.top() || button.left() >= clock.right());
        assert!(button.bottom() <= seek.top());
        assert_eq!(button.right(), px(width - right));
        assert!(px(360. - bottom) < button.top());
        cx.simulate_click(button.center(), Modifiers::default());
        assert_eq!(actions.take(), [Action::Quality]);
        assert_eq!(film.get(), 0);
    }
}

#[test]
#[cfg(debug_assertions)]
fn torrent_limit_reflows_and_never_clicks_the_movie() {
    for limit in [None, Some("512 KiB/s".into())] {
        let mut app = TestAppContext::single();
        let mut player = player();
        let actions = player.commands.clone();
        let film = player.film.clone();
        player.model.transfer = "154.8 MiB / 1.5 GiB".into();
        player.model.torrent = Some(TorrentStatus {
            download: "944.5 KiB/s".into(),
            upload: "172.5 KiB/s".into(),
            connections: "12 S | 6 P".into(),
            limit,
        });
        let (_, cx) = app.add_window_view(move |_, _| player);
        for width in [360., 539., 540., 849., 850., 1120.] {
            cx.simulate_resize(size(px(width), px(360.)));
            draw(cx);
            let clock = cx.debug_bounds("transport-time").unwrap();
            let transfer = cx.debug_bounds("transport-transfer").unwrap();
            let button = cx.debug_bounds("torrent-limit-button").unwrap();
            let seek = cx.debug_bounds("transport-seek").unwrap();
            assert!(transfer.left() >= px(0.), "{width} {transfer:?}");
            assert!(transfer.bottom() <= clock.top() || transfer.left() >= clock.right());
            assert!(button.right() <= seek.right() && button.bottom() <= seek.top(), "{width} {button:?} {seek:?}");
            cx.simulate_click(button.center(), Modifiers::default());
            assert_eq!(actions.take(), [Action::TorrentLimit], "{width} {transfer:?} {button:?}");
            assert_eq!(film.get(), 0);
        }
    }
}

#[test]
fn status_timer_uses_native_countdown_and_zero_hour_preferences() {
    let mut m = Model {
        position_ms: 1500,
        duration_ms: Some(3600500),
        ..Default::default()
    };
    assert_eq!(readout(&m), "00:01 / 01:00:00");
    m.zero_hours = true;
    assert_eq!(readout(&m), "00:00:01 / 01:00:00");
    m.remaining_time = true;
    assert_eq!(readout(&m), "- 00:59:59 / 01:00:00");
    m.duration_ms = Some(9500);
    assert_eq!(readout(&m), "- 00:08 / 00:09");
    m.duration_ms = None;
    assert_eq!(readout(&m), "00:01 / --:--");
    m.live = true;
    assert_eq!(readout(&m), "LIVE");
}
