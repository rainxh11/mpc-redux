#[path = "audio_output.rs"] mod audio_output;
pub use audio_output::{ClockSnapshot, Output, WriteError};
unsafe extern "C" {
    fn redux_audio_process(input: *const f32, input_len: usize, output: *mut f32, output_len: usize, state: *mut i32, state_len: usize, volume: u32, gain: f32, balance: f32, auto: u32, target: f32, boost: u32, release: u32) -> u32;
    fn redux_audio_resample(input: *const f32, input_len: usize, output: *mut f32, output_len: usize, state: *mut f64, state_len: usize, rate: f64) -> u64;
    fn redux_audio_pcm16_batch(input: *const f32, input_len: usize, output: *mut i16, output_len: usize) -> u32;
    fn redux_audio_timestamp(timestamp: i64, shift: i64) -> i64;
    fn redux_tempo_hop(input: *const f32, input_len: usize, tail: *mut f32, tail_len: usize, output: *mut f32, output_len: usize, expected: u64, initialized: u32) -> u64;
    fn redux_tempo_valid_rate(rate: f64) -> u32;
    fn redux_tempo_target(input_frames: u64, rate: f64) -> u64;
    fn redux_tempo_advance(position: f64, rate: f64) -> f64;
    fn redux_tempo_retain(position: f64) -> u64;
    fn blood_last_trap_code() -> i32;
}
/// 48 kHz stereo processing and streaming playback-rate conversion.
#[derive(Debug, Clone)]
pub struct Audio {
    pub volume: u8,
    dither: Option<crate::audio_dither::Dither>,
    pub gain_db: f32,
    pub balance: f32,
    pub auto_gain: bool,
    pub target_peak: f32,
    pub allow_boost: bool,
    pub release: u32,
    pub time_shift_ms: i64,
    normalizer: Vec<i32>,
    pending: Vec<f32>,
    resample_state: [f64; 1],
    pitch_preserving: bool,
    requested_pitch_preserving: bool,
    active_rate: Option<f64>,
    tempo_tail: Vec<f32>,
    tempo_initialized: bool,
    tempo_position: f64,
    tempo_base: u64,
    tempo_input: u64,
    tempo_emitted: u64,
}
impl Default for Audio {
    fn default() -> Self {
        let mut state = vec![7; 4100]; state[0] = 256; state[1] = 0; state[2] = 0; state[4099] = 8;
        Self { volume: 100, dither: None, gain_db: 0.0, balance: 0.0, auto_gain: false, target_peak: 0.75, allow_boost: true, release: 8, time_shift_ms: 0, normalizer: state, pending: Vec::new(), resample_state: [0.0], pitch_preserving: false, requested_pitch_preserving: false, active_rate: None, tempo_tail: vec![0.0; 960], tempo_initialized: false, tempo_position: 0.0, tempo_base: 0, tempo_input: 0, tempo_emitted: 0 }
    }
}
impl Audio {
    pub fn set_dither(&mut self, enabled: bool) {
        if self.dither.is_some() != enabled {
            self.dither = enabled.then(crate::audio_dither::Dither::new);
        }
    }
    pub fn reset(&mut self) {
        if let Some(dither) = &mut self.dither { dither.reset(); }
        self.normalizer.fill(7); self.normalizer[0] = 256; self.normalizer[1] = 0; self.normalizer[2] = 0; self.normalizer[4099] = 8; self.reset_rate(); self.pitch_preserving = self.requested_pitch_preserving; }
    fn reset_rate(&mut self) { self.pending.clear(); self.resample_state = [0.0]; self.tempo_tail.fill(0.0); self.tempo_initialized = false; self.tempo_position = 0.0; self.tempo_base = 0; self.tempo_input = 0; self.tempo_emitted = 0; self.active_rate = None; }
    /// Select pitch-preserving tempo or the original sample-rate converter.
    /// The buffered tail is emitted on the next process or drain call.
    pub fn set_pitch_preserving(&mut self, enabled: bool) {
        self.requested_pitch_preserving = enabled;
    }
    /// Set manual gain in dB without changing mode or clearing buffered audio.
    pub fn set_gain_db(&mut self, gain_db: f32) -> Result<(), String> {
        if !gain_db.is_finite() || !(-120.0..=60.0).contains(&gain_db) { return Err("gain must be finite and between -120 and 60 dB".into()); }
        self.gain_db = gain_db;
        Ok(())
    }
    pub fn timestamp(&self, timestamp_ms: i64) -> Result<i64, String> {
        timestamp_ms.checked_add(self.time_shift_ms).ok_or("timestamp overflow")?;
        let value = unsafe { redux_audio_timestamp(timestamp_ms, self.time_shift_ms) };
        if unsafe { blood_last_trap_code() } != 0 { return Err("Blood timestamp failed".into()); }
        Ok(value)
    }
    pub fn process(&mut self, samples: &[f32]) -> Result<Vec<f32>, String> {
        if samples.len() % 2 != 0 { return Err("stereo audio requires an even number of samples".into()); }
        if !self.gain_db.is_finite() || !self.balance.is_finite() || !self.target_peak.is_finite() || self.release > 16 { return Err("non-finite audio configuration".into()); }
        let mut out = vec![0.0; samples.len()];
        let ok = unsafe { redux_audio_process(samples.as_ptr(), samples.len(), out.as_mut_ptr(), out.len(), self.normalizer.as_mut_ptr(), self.normalizer.len(), self.volume.into(), self.gain_db, self.balance, self.auto_gain.into(), self.target_peak, self.allow_boost.into(), self.release) };
        if ok != 1 { return Err("Blood audio processing failed".into()); }
        Ok(out)
    }
    pub fn process_pcm16(&mut self, samples: &[f32]) -> Result<Vec<i16>, String> {
        let mixed = self.process(samples)?;
        self.pcm16(&mixed)
    }
    fn pcm16(&mut self, samples: &[f32]) -> Result<Vec<i16>, String> {
        if self.volume == 0 { return Ok(vec![0; samples.len()]); }
        if let Some(dither) = &mut self.dither {
            return dither.pcm16(samples);
        }
        let mut out = vec![0; samples.len()];
        if unsafe { redux_audio_pcm16_batch(samples.as_ptr(), samples.len(), out.as_mut_ptr(), out.len()) } != 1 { return Err("Blood PCM conversion failed".into()); }
        Ok(out)
    }
    pub fn process_rate_pcm16(&mut self, samples: &[f32], rate: f64) -> Result<Vec<i16>, String> {
        let mixed = self.process_rate(samples, rate)?;
        self.pcm16(&mixed)
    }
    pub fn drain_rate_pcm16(&mut self, rate: f64) -> Result<Vec<i16>, String> {
        let tail = self.drain_rate(rate)?;
        self.pcm16(&tail)
    }
    /// Process and resample. A final frame is retained for interpolation across packets.
    pub fn process_rate(&mut self, samples: &[f32], rate: f64) -> Result<Vec<f32>, String> {
        if unsafe { redux_tempo_valid_rate(rate) } != 1 { return Err("rate must be between 0.15 and 4".into()); }
        if samples.len() % 2 != 0 { return Err("stereo audio requires an even number of samples".into()); }
        if !self.gain_db.is_finite() || !self.balance.is_finite() || !self.target_peak.is_finite() || self.release > 16 { return Err("non-finite audio configuration".into()); }
        let mut prefix = Vec::new();
        if let Some(previous_rate) = self.active_rate {
            if previous_rate != rate || self.pitch_preserving != self.requested_pitch_preserving {
                prefix = self.drain_active(previous_rate)?;
            }
        }
        self.pitch_preserving = self.requested_pitch_preserving;
        self.active_rate = Some(rate);
        let processed = self.process(samples)?;
        if rate == 1.0 { prefix.extend(processed); return Ok(prefix); }
        if self.pitch_preserving { self.tempo_input = self.tempo_input.checked_add((processed.len() / 2) as u64).ok_or("audio buffer too large")?; }
        self.pending.extend_from_slice(&processed);
        let next = if self.pitch_preserving { self.tempo_pending(rate, false)? } else { self.resample_pending(rate)? };
        prefix.extend(next);
        Ok(prefix)
    }
    fn tempo_pending(&mut self, rate: f64, draining: bool) -> Result<Vec<f32>, String> {
        const HOP: usize = 480;
        let target = unsafe { redux_tempo_target(self.tempo_input, rate) };
        let mut result = Vec::new();
        while self.tempo_emitted < target {
            let remaining = target - self.tempo_emitted;
            if !draining && remaining < HOP as u64 { break; }
            let absolute = self.tempo_position.floor() as u64;
            let expected = absolute.checked_sub(self.tempo_base).ok_or("invalid tempo position")? as usize;
            let needed = expected.checked_add(960 + if draining { 0 } else { 120 }).ok_or("audio buffer too large")?;
            if self.pending.len() / 2 < needed {
                if !draining { break; }
                self.pending.resize(needed.checked_mul(2).ok_or("audio buffer too large")?, 0.0);
            }
            let mut hop = [0.0_f32; HOP * 2];
            let found = unsafe { redux_tempo_hop(self.pending.as_ptr(), self.pending.len(), self.tempo_tail.as_mut_ptr(), self.tempo_tail.len(), hop.as_mut_ptr(), hop.len(), expected as u64, self.tempo_initialized.into()) };
            if found == 0 || unsafe { blood_last_trap_code() } != 0 { return Err("Blood tempo processing failed".into()); }
            let count = (remaining as usize).min(HOP);
            result.extend_from_slice(&hop[..count * 2]);
            self.tempo_emitted += count as u64;
            self.tempo_initialized = true;
            self.tempo_position = unsafe { redux_tempo_advance(self.tempo_position, rate) };
            let retain_from = unsafe { redux_tempo_retain(self.tempo_position) };
            let remove = retain_from.saturating_sub(self.tempo_base).min((self.pending.len() / 2) as u64) as usize;
            self.pending.drain(..remove * 2);
            self.tempo_base += remove as u64;
        }
        Ok(result)
    }
    fn resample_pending(&mut self, rate: f64) -> Result<Vec<f32>, String> {
        let capacity = self.pending.len().checked_mul(7).and_then(|n| n.checked_add(8)).ok_or("audio buffer too large")?;
        if capacity > u32::MAX as usize || self.pending.len() / 2 > u32::MAX as usize { return Err("audio buffer too large".into()); }
        let mut out = vec![0.0; capacity];
        let packed = unsafe { redux_audio_resample(self.pending.as_ptr(), self.pending.len(), out.as_mut_ptr(), out.len(), self.resample_state.as_mut_ptr(), 1, rate) };
        if unsafe { blood_last_trap_code() } != 0 { return Err("Blood resampling failed".into()); }
        let produced = packed as u32 as usize;
        let consumed = (packed >> 32) as usize;
        if produced > out.len() || consumed > self.pending.len() / 2 { return Err("Blood resampler returned invalid lengths".into()); }
        out.truncate(produced);
        self.pending.drain(..consumed * 2);
        Ok(out)
    }
    /// Emit the held tail, then reset the rate converter. Call before changing streams.
    pub fn drain_rate(&mut self, rate: f64) -> Result<Vec<f32>, String> {
        if unsafe { redux_tempo_valid_rate(rate) } != 1 { return Err("rate must be between 0.15 and 4".into()); }
        let result = if let Some(active_rate) = self.active_rate { self.drain_active(active_rate) } else { Ok(Vec::new()) };
        self.pitch_preserving = self.requested_pitch_preserving;
        result
    }
    fn drain_active(&mut self, rate: f64) -> Result<Vec<f32>, String> {
        if rate == 1.0 { self.reset_rate(); return Ok(Vec::new()); }
        if self.pitch_preserving {
            let result = self.tempo_pending(rate, true);
            self.reset_rate();
            return result;
        }
        if self.pending.is_empty() { self.reset_rate(); return Ok(Vec::new()); }
        let end = self.pending.len();
        self.pending.extend_from_within(end - 2..end);
        let result = self.resample_pending(rate);
        self.reset_rate();
        result
    }
}



