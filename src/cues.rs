//! Synchronous access to MPC-BE's subtitle timing model on the player STA.
use super::{Backend, label, wide};
use std::{ffi::c_void, marker::PhantomData, ptr, rc::Rc};

#[derive(Clone, Debug)]
pub struct Cue {
    pub start: i32,
    pub end: i32,
    pub preview_start: i32,
    pub preview_end: i32,
    pub flags: u32,
    pub layer: i32,
    pub bitmap: bool,
    pub text: String,
    pub style: String,
    pub actor: String,
    pub effect: String,
}

#[repr(C)]
struct NativeCue {
    start: i32,
    end: i32,
    preview_start: i32,
    preview_end: i32,
    flags: u32,
    layer: i32,
    bitmap: i32,
    text: *const u16,
    style: *const u16,
    actor: *const u16,
    effect: *const u16,
}

unsafe extern "C" {
    fn mpc_cue_session(begin: i32);
    fn mpc_cues(
        ctx: *mut c_void,
        visit: Option<unsafe extern "C" fn(*mut c_void, *const NativeCue)>,
    ) -> u64;
    fn mpc_cue_edit(
        revision: u64,
        indices: *const usize,
        count: usize,
        action: i32,
        value: *const u16,
    ) -> i32;
}

pub struct CueSession(PhantomData<Rc<()>>);

impl Drop for CueSession {
    fn drop(&mut self) {
        // SAFETY: a session never leaves the UI thread.
        unsafe { mpc_cue_session(0) }
    }
}

impl Backend {
    pub fn cue_session(&self) -> CueSession {
        unsafe { mpc_cue_session(1) }
        CueSession(PhantomData)
    }

    pub fn cue_revision(&self) -> u64 {
        unsafe { mpc_cues(ptr::null_mut(), None) }
    }

    pub fn cues(&self) -> (u64, Vec<Cue>) {
        unsafe extern "C" fn visit(ctx: *mut c_void, cue: *const NativeCue) {
            // SAFETY: the visitor receives the stack borrow below and copies
            // the temporary native strings before returning to the caller.
            unsafe {
                let c = &*cue;
                (*ctx.cast::<Vec<Cue>>()).push(Cue {
                    start: c.start,
                    end: c.end,
                    preview_start: c.preview_start,
                    preview_end: c.preview_end,
                    flags: c.flags,
                    layer: c.layer,
                    bitmap: c.bitmap != 0,
                    text: label(c.text),
                    style: label(c.style),
                    actor: label(c.actor),
                    effect: label(c.effect),
                });
            }
        }
        let mut rows = Vec::new();
        let revision = unsafe { mpc_cues(ptr::from_mut(&mut rows).cast(), Some(visit)) };
        (revision, rows)
    }

    pub fn cue_edit(&self, revision: u64, indices: &[usize], action: i32, value: &str) -> bool {
        if indices.is_empty() || value.contains('\0') {
            return false;
        }
        // SAFETY: the synchronous STA call borrows both buffers for its duration
        // and validates all indices against the same revision before editing.
        unsafe {
            mpc_cue_edit(
                revision,
                indices.as_ptr(),
                indices.len(),
                action,
                wide(value).as_ptr(),
            ) != 0
        }
    }
}
