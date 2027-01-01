//! Capture selection adapter. All calls touching devices stay on the UI thread.
use std::path::PathBuf;

unsafe extern "C" {
    fn redux_capture_ui_can_select(recording: i32, source: i32, destination: i32) -> i32;
}
#[derive(Clone, Debug)]
pub enum Source {
    Device { id: String, video: bool },
    File(PathBuf),
}
#[derive(Default)]
pub struct Selection {
    pub source: Option<Source>,
    pub destination: Option<PathBuf>,
}
impl Selection {
    pub fn devices() -> Result<Vec<(String, String, bool)>, String> {
        Ok(crate::devices::enumerate()?
            .into_iter()
            .flat_map(|d| {
                let mut v = Vec::new();
                if d.video {
                    v.push((d.id.clone(), d.name.clone(), true));
                }
                if d.audio {
                    v.push((d.id, d.name, false));
                }
                v
            })
            .collect())
    }
    pub fn apply(&self, recording: bool) -> Result<bool, String> {
        let complete = unsafe {
            redux_capture_ui_can_select(
                recording.into(),
                self.source.is_some().into(),
                self.destination.is_some().into(),
            )
        } != 0;
        if recording {
            return Err("Recording is in progress".into());
        }
        if !complete {
            crate::devices::clear_file_capture()?;
            return Ok(false);
        }
        crate::devices::clear_file_capture()?;
        let output = self.destination.as_ref().unwrap();
        match self.source.as_ref().unwrap() {
            Source::File(input) => crate::devices::select_file_capture(input, output)?,
            Source::Device { id, video } => {
                crate::devices::select_device_capture(id, *video, output)?
            }
        }
        Ok(true)
    }
}
pub fn status_error() -> Option<String> {
    crate::devices::capture_status().and_then(Result::err)
}
