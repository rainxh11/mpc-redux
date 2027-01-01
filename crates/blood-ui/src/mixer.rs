//! Thin in-place bridge to Blood stereo processing at 48 kHz.
unsafe extern "C" {
    fn redux_mixer_process(samples: *mut f32, samples_len: usize, state: *mut f32, state_len: usize, width: i32, bass: i32, treble: i32, crossfeed: i32) -> u32;
}
#[derive(Default)]
pub struct Mixer { state: [f32; 15] }
impl Mixer {
    pub fn reset(&mut self) { self.state.fill(0.0); }
    pub fn process(&mut self, samples: &mut [f32]) -> Result<(), String> {
        let width = crate::settings::output_value("audio_width", 100);
        let bass = crate::settings::output_value("audio_bass", 0);
        let treble = crate::settings::output_value("audio_treble", 0);
        let crossfeed = crate::settings::output_value("audio_crossfeed", 0);
        let ok = unsafe { redux_mixer_process(samples.as_mut_ptr(), samples.len(), self.state.as_mut_ptr(), self.state.len(), width, bass, treble, crossfeed) };
        if ok == 1 { Ok(()) } else { Err("invalid stereo mixer block or settings".into()) }
    }
}
