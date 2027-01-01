use super::*;

// Reference is the previous Rust-owned update rule, kept independent of Blood.
fn reference(kind: i32, consumed: bool, menu: bool, change: i32, mark: i32, scan: bool) -> (bool, bool, bool) {
    match kind {
        0 => (if change < 0 { consumed } else { change != 0 }, menu || (mark != 0 && scan), false),
        1 => (false, if scan { false } else { menu }, consumed),
        2 => (consumed || (change == 1 && scan), menu, change == 1 || change == 2),
        _ => unreachable!(),
    }
}

#[test]
fn synthetic_press_state_matches_reference_across_repeats_and_release() {
    for kind in 0..=2 {
        for consumed in [false, true] {
            for menu in [false, true] {
                for change in [-1, 0, 1, 2] {
                    for mark in [0, 1] {
                        for scan in [false, true] {
                            let index = if scan { 33 } else { 0 };
                            let slot = if scan { 33 } else { 513 };
                            INPUT.with_borrow_mut(|s| {
                                *s = Input::default();
                                s.consumed[slot] = consumed;
                                s.menu_press[index] = menu;
                            });
                            let handled = press_transition(kind, Some(slot), index, change, mark);
                            let actual = INPUT.with_borrow(|s| (s.consumed[slot], s.menu_press[index], handled));
                            assert_eq!(actual, reference(kind, consumed, menu, change, mark, scan),
                                "kind={kind} consumed={consumed} menu={menu} change={change} mark={mark} scan={scan}");
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn synthetic_key_trace_respects_editor_menu_release_and_focus() {
    INPUT.with_borrow_mut(|s| *s = Input::default());
    let index = 30;
    let (consume, effects) = key_step(65, 0, false, false, false, false, false, false, false, false, 889);
    assert!(consume);
    press_transition(0, Some(index), index, effects[0], effects[1]);
    push(effects[2]);
    let (consume, repeat) = key_step(65, 0, false, true, true, false, false, false, false, false, 889);
    assert!(consume);
    press_transition(0, Some(index), index, repeat[0], repeat[1]);
    push(repeat[2]);
    let (consume, disabled) = key_step(66, 0, false, false, false, false, false, false, false, false, 0);
    assert!(!consume);
    assert_eq!(disabled[2], 0);
    press_transition(0, Some(31), 31, disabled[0], disabled[1]);
    mpc_editing(1, 0, 0, 0);
    let (consume, effects) = key_step(65, 0, true, true, true, false, false, false, false, false, 0);
    assert!(consume);
    press_transition(0, Some(index), index, effects[0], effects[1]);
    assert!(INPUT.with_borrow(|s| s.consumed[index]));
    assert!(press_transition(2, Some(index), index, 2, 0));
    assert!(press_transition(1, Some(index), index, 0, 0));
    assert!(!press_transition(1, Some(index), index, 0, 0));
    mpc_editing(0, 0, 0, 0);
    mpc_menu_keys(1);
    let (consume, effects) = key_step(37, 0, false, false, false, true, false, false, false, false, 900);
    assert!(!consume);
    press_transition(0, Some(index), index, effects[0], effects[1]);
    assert!(INPUT.with_borrow(|s| s.menu_press[index]));
    assert_eq!(unsafe { redux_input_focus_effects(1) }, 7);
    INPUT.with_borrow_mut(reset_focus);
    assert!(INPUT.with_borrow(|s| !s.consumed[index] && !s.menu_press[index]));
    mpc_menu_keys(0);
    remote::suspend();
    assert_eq!(mpc_next_command(), 889);
    assert_eq!(mpc_next_command(), 889);
    assert_eq!(mpc_next_command(), 0);
    remote::resume();
}

#[test]
fn synthetic_queue_priority_capacity_and_disabled_remote_match_reference() {
    for local in 0..=1 {
        for player in 0..=1 {
            for remote in 0..=1 {
                let expected = if local != 0 { 1 } else if player != 0 { 2 } else if remote != 0 { 3 } else { 0 };
                assert_eq!(unsafe { redux_input_queue_select(local, player, remote) }, expected);
            }
        }
    }
    for count in [0, 1023, 1024, 1025, u64::MAX] {
        assert_eq!(unsafe { redux_input_remote_admission(1, count) }, if count < 1024 { 1 } else { 0 });
        assert_eq!(unsafe { redux_input_remote_admission(0, count) }, -1);
    }
    assert_eq!(unsafe { redux_input_mode_cancel(0, 1) }, 1);
    assert_eq!(unsafe { redux_input_mode_cancel(1, 1) }, 0);
    assert_eq!(unsafe { redux_input_focus_effects(2) }, 3);
    assert_eq!(unsafe { redux_input_focus_effects(3) }, 3);
    assert_eq!(unsafe { redux_input_focus_effects(4) }, 2);
    INPUT.with_borrow_mut(|s| { *s = Input::default(); s.remote_pending.push_back(777); });
    push(111);
    push(112);
    crate::with_player(|p| p.queued.push_back(113));
    remote::suspend();
    assert_eq!(mpc_next_command(), 111);
    assert_eq!(mpc_next_command(), 112);
    assert_eq!(mpc_next_command(), 113);
    assert_eq!(mpc_next_command(), 0);
    assert!(INPUT.with_borrow(|s| s.remote_pending.is_empty()));
    remote::resume();
}
