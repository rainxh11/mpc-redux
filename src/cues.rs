//! Synchronous access to MPC-BE's subtitle timing model on the player STA.
use super::{Backend, label, wide};
use std::{collections::BTreeMap, ffi::c_void, marker::PhantomData, ptr, rc::Rc};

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
    pub font: String,
    pub charset: i32,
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
    charset: i32,
    text: *const u16,
    style: *const u16,
    actor: *const u16,
    effect: *const u16,
    font: *const u16,
}

unsafe extern "C" {
    fn mpc_cue_session(begin: i32);
    fn mpc_cues(
        ctx: *mut c_void,
        visit: Option<unsafe extern "C" fn(*mut c_void, *const NativeCue)>,
    ) -> u64;
    fn mpc_cue_styles(
        revision: u64,
        since: u64,
        ctx: *mut c_void,
        visit: unsafe extern "C" fn(*mut c_void, *const u16, *const u16, i32),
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

type Fonts = BTreeMap<String, (String, i32)>;

fn styles(revision: u64, since: u64) -> (u64, Fonts) {
    unsafe extern "C" fn collect(
        ctx: *mut c_void,
        name: *const u16,
        font: *const u16,
        charset: i32,
    ) {
        // The native iterator owns both strings only for the callback.
        unsafe { (*ctx.cast::<Fonts>()).insert(label(name), (label(font), charset)) };
    }
    let mut fonts = Fonts::new();
    // SAFETY: the iterator calls collect synchronously under the subtitle lock.
    let version =
        unsafe { mpc_cue_styles(revision, since, ptr::from_mut(&mut fonts).cast(), collect) };
    (version, fonts)
}

fn update_fonts(cues: &mut [Cue], fonts: &Fonts) -> bool {
    let mut changed = false;
    for cue in cues {
        // Match CSimpleTextSubtitle::GetStyle for an undefined style.
        if !cue.bitmap
            && let Some((font, charset)) = fonts.get(&cue.style).or_else(|| fonts.get("Default"))
            && (cue.font != *font || cue.charset != *charset)
        {
            cue.font.clone_from(font);
            cue.charset = *charset;
            changed = true;
        }
    }
    changed
}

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
                    font: label(c.font),
                    charset: c.charset,
                });
            }
        }
        let mut rows = Vec::new();
        let revision = unsafe { mpc_cues(ptr::from_mut(&mut rows).cast(), Some(visit)) };
        (revision, rows)
    }

    pub fn cue_styles(&self, revision: u64) -> Vec<String> {
        styles(revision, 0).1.into_keys().collect()
    }

    pub fn refresh_cue_fonts(&self, revision: u64, since: &mut u64, cues: &mut [Cue]) -> bool {
        if revision == 0 || cues.is_empty() || cues[0].bitmap {
            return false;
        }
        let (version, fonts) = styles(revision, *since);
        if version == 0 || version == *since {
            return false;
        }
        *since = version;
        update_fonts(cues, &fonts)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn font_updates_preserve_edits_and_resolve_ass_names_case_sensitively() {
        let mut cues = ["Main", "main", "missing", "Main"].map(|style| Cue {
            start: 400,
            end: 500,
            preview_start: 1300,
            preview_end: 1400,
            flags: 3,
            layer: 5,
            bitmap: false,
            text: "Hello".into(),
            style: style.into(),
            actor: "Narrator".into(),
            effect: String::new(),
            font: String::new(),
            charset: -1,
        });
        cues[3].bitmap = true;
        let mut fonts = Fonts::from([
            ("Default".into(), ("Arial".into(), 1)),
            ("Main".into(), ("Tahoma".into(), 178)),
            ("main".into(), ("Calibri".into(), 161)),
        ]);
        assert!(update_fonts(&mut cues, &fonts));
        assert!(!update_fonts(&mut cues, &fonts));
        assert_eq!(cues.each_ref().map(|c| c.charset), [178, 161, 1, -1]);
        assert_eq!(cues[2].font, "Arial");
        fonts.get_mut("Main").unwrap().1 = 204;
        assert!(update_fonts(&mut cues, &fonts));
        let main = &cues[0];
        assert_eq!(main.font, "Tahoma");
        assert_eq!(main.charset, 204);
        assert_eq!(
            (main.preview_start, main.preview_end, main.flags),
            (1300, 1400, 3)
        );
        assert_eq!(main.actor, "Narrator");
    }
}
