//! MPC-BE owns the destination numbers and the selection command. They may
//! include gaps when the splitter fails to return an individual chapter.
use super::{Panel, Player, State};
use crate::backend::label;
use std::{
    ffi::c_void,
    ptr,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(i32)]
pub(super) enum JumpKind {
    BluRay = 1,
    Online,
    Chapter,
    DvdTitle,
    DvdChapter,
    Channel,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct JumpTarget {
    pub(super) kind: JumpKind,
    pub(super) id: u32,
    pub(super) name: String,
    pub(super) ms: Option<u64>,
    pub(super) selected: bool,
    pub(super) enabled: bool,
}

type Visitor = unsafe extern "C" fn(*mut c_void, i32, u32, *const u16, i64, i32, i32);
unsafe extern "C" {
    fn mpc_jump_targets(context: *mut c_void, visit: Option<Visitor>) -> i32;
    fn mpc_jump_select(kind: i32, id: u32) -> i32;
    fn mpc_jump_chapter() -> i32;
}

unsafe extern "C" fn visit(
    context: *mut c_void,
    kind: i32,
    id: u32,
    name: *const u16,
    ms: i64,
    selected: i32,
    enabled: i32,
) {
    let kind = match kind {
        1 => JumpKind::BluRay,
        2 => JumpKind::Online,
        3 => JumpKind::Chapter,
        4 => JumpKind::DvdTitle,
        5 => JumpKind::DvdChapter,
        6 => JumpKind::Channel,
        _ => return,
    };
    // SAFETY: The visitor runs synchronously and copies the borrowed UTF-16
    // string before returning to the frame's GUI thread.
    let (targets, name) = unsafe { (&mut *context.cast::<Vec<JumpTarget>>(), label(name)) };
    targets.push(JumpTarget {
        kind,
        id,
        name,
        ms: ms.try_into().ok(),
        selected: selected != 0,
        enabled: enabled != 0,
    });
}

#[derive(Default)]
pub(super) struct Destinations {
    pub(super) targets: Vec<JumpTarget>,
    graph: Option<(u64, u32)>,
    next_read: Option<Instant>,
}

impl Destinations {
    pub(super) fn clear(&mut self) {
        // A null visitor also drops the native copy of the source paths.
        unsafe {
            mpc_jump_targets(ptr::null_mut(), None);
        }
        *self = Self::default();
    }

    fn choice(&self, generation: u64, state: &State, index: usize) -> Option<&JumpTarget> {
        if state.load != 2 || self.graph != Some((generation, state.playlist_id)) {
            return None;
        }
        self.targets.get(index).filter(|target| target.enabled)
    }

    fn mark_chapter(&mut self, id: i32) -> bool {
        let mut changed = false;
        for row in &mut self.targets {
            if row.kind == JumpKind::Chapter {
                let selected = u32::try_from(id).ok() == Some(row.id);
                changed |= row.selected != selected;
                row.selected = selected;
            }
        }
        changed
    }
}

impl Player {
    pub(super) fn refresh_jump(&mut self, opening: bool) -> bool {
        let now = Instant::now();
        let list = &mut self.destinations;
        if !opening && list.next_read.is_some_and(|t| t > now) {
            return false;
        }
        list.next_read = Some(now + Duration::from_millis(350));
        if !opening
            && matches!(
                list.targets.first().map(|row| row.kind),
                Some(JumpKind::BluRay | JumpKind::Online | JumpKind::Chapter)
            )
        {
            // File chapters can be numerous. Ask the native bag for only its
            // current index while playback advances, leaving other groups alone.
            return list.mark_chapter(unsafe { mpc_jump_chapter() });
        }
        let mut rows = Vec::<JumpTarget>::new();
        // SAFETY: the frame calls visit only during this synchronous query.
        let complete = unsafe { mpc_jump_targets(ptr::from_mut(&mut rows).cast(), Some(visit)) };
        if complete == 0 {
            rows.clear();
        }
        list.graph = self
            .session
            .track_target(&self.state)
            .map(|id| (self.session.generation, id));
        if list.targets == rows {
            return false;
        }
        if list.targets.len() != rows.len()
            || list.targets.iter().zip(&rows).any(|(a, b)| {
                (a.kind, a.id, &a.name, a.enabled) != (b.kind, b.id, &b.name, b.enabled)
            })
        {
            self.menu_keys.clear_focus();
        }
        list.targets = rows;
        true
    }

    pub(super) fn jump_to(&mut self, index: usize) -> bool {
        if !matches!(self.panel, Panel::JumpTo | Panel::Quality) {
            return false;
        }
        let state = self.services.engine.state();
        let Some(row) = self
            .destinations
            .choice(self.session.generation, &state, index)
        else {
            return false;
        };
        if self.panel == Panel::Quality && !self.web_video.is_quality(row) {
            return false;
        }
        // The native side rechecks graph, source, destination and DVD user
        // operation flags before handing the offset to OnNavigateChapters.
        let changed = unsafe { mpc_jump_select(row.kind as i32, row.id) != 0 };
        if changed && row.kind == JumpKind::Online && !row.selected {
            // A synchronous format switch can keep the same playlist ID.
            self.session.opening = super::Opening::Native(Instant::now());
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Destinations {
        let mut list = Destinations {
            graph: Some((12, 54)),
            ..Default::default()
        };
        let ctx = ptr::from_mut(&mut list.targets).cast();
        for (kind, id, name, ms, active, enabled) in [
            (1, 0, "00001.mpls", 235_000, 1, 1),
            (3, 4, "Partie 一", 0, 1, 1),
            (3, 6, "Partie 二", 90_000, 0, 1),
            (5, 8, "Chapter", -1, 0, 0),
            (99, 9, "Unknown", -1, 0, 1),
        ] {
            let name = name.encode_utf16().chain([0]).collect::<Vec<_>>();
            unsafe {
                visit(ctx, kind, id, name.as_ptr(), ms, active, enabled);
            }
        }
        list
    }

    #[test]
    fn chapter_changes_preserve_playlist_selection_and_sparse_native_numbers() {
        let mut list = sample();
        assert_eq!(list.targets.len(), 4);
        assert_eq!(list.targets[2].name, "Partie 二");
        assert_eq!(list.targets[2].ms, Some(90_000));
        assert_eq!(list.targets[3].ms, None);
        assert!(list.mark_chapter(6));
        assert!(!list.mark_chapter(6));
        assert!(list.targets[0].selected && list.targets[2].selected && !list.targets[1].selected);
        assert!(list.mark_chapter(-1));
        assert!(!list.targets[2].selected);
    }

    #[test]
    fn disabled_and_stale_choices_cannot_reuse_a_native_command() {
        let list = sample();
        let mut state = State {
            load: 2,
            playlist_id: 54,
            ..Default::default()
        };
        assert_eq!(list.choice(12, &state, 2).unwrap().id, 6);
        assert!(list.choice(12, &state, 3).is_none());
        assert!(list.choice(12, &state, 4).is_none());
        assert!(list.choice(13, &state, 2).is_none());
        state.playlist_id = 56;
        assert!(list.choice(12, &state, 2).is_none());
        state.playlist_id = 54;
        state.load = 1;
        assert!(list.choice(12, &state, 2).is_none());
    }
}
