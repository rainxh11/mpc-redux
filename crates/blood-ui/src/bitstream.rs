//! IEC 61937 packet framing and optional, explicitly enabled exclusive sink.
//! No device is queried unless the caller enables passthrough.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Codec { Ac3 = 1, Eac3 = 2, Dts = 3 }
unsafe extern "C" {
    fn redux_encoded_sink_plan(state: *const u64, state_len: usize, same: u32, queued: u64, pending: u32, samples: u32, rate: u32, plan: *mut u64, plan_len: usize) -> u32;
    fn redux_encoded_sink_commit(state: *mut u64, state_len: usize, plan: *const u64, plan_len: usize, outcome: u32) -> u32;
    fn redux_encoded_sink_event(state: *mut u64, state_len: usize, event: u32, value: u64) -> u32;
    fn redux_encoded_sink_queue(state: *const u64, state_len: usize, padding: u64, carrier: u64) -> u64;
    fn redux_iec61937_passthrough_allowed(codec: u32, enabled: u32, rate20: i64, muted: u32, volume: i64) -> u32;
    fn redux_iec61937_pair_frames(samples: u32, rate: u32, frames: u64) -> u32;
    fn redux_iec61937_pair_once(previous: u64, current: u64) -> u32;
    fn redux_iec61937_delivery_action(message: *const u8, len: usize, uncertain: u32) -> u32;
    fn redux_iec61937_retryable(message: *const u8, len: usize) -> u32;
    fn redux_encoded_delivery_batch(state: *mut i64, len: usize, samples: u32, pcm_len: u64, timestamp: i64, commit: u32) -> u32;
    fn redux_encoded_delivery_batch_reset(state: *mut i64, len: usize);
    fn redux_iec61937_preflight_batches(packet: *const u8, len: usize, state: *mut u64, state_len: usize) -> u32;
    fn redux_iec61937_preflight_batches_complete(state: *const u64, state_len: usize) -> u32;
    fn redux_iec61937_preflight_complete(state: *const u64, state_len: usize) -> u32;
    fn redux_iec61937_preflight(codec: u32, packet: *const u8, len: usize, state: *mut u64, state_len: usize) -> u32;
    fn redux_iec61937_packet_admit(codec: u32, rate: u32, data: *const u8, len: usize, info: *mut u32, info_len: usize) -> u32;
    fn redux_iec61937_preflight_burst_samples(batches: u32, state: *const u64, len: usize) -> u32;
    fn redux_iec61937_storage(which: u32) -> u32;
    fn redux_iec61937_burst_spec(codec: u32, rate: u32, samples: u32, out: *mut u32, len: usize) -> u32;
    fn redux_iec61937_carrier(codec: u32, rate: u32) -> u32;
    fn redux_iec61937_stream_match(old_codec: u32, old_rate: u32, old_size: u64, codec: u32, rate: u32, size: u64) -> u32;
    fn redux_iec61937_single_allowed(codec: u32) -> u32;
    fn redux_iec61937_prepared_allowed(partial: u64, pending: u32) -> u32;
    fn redux_iec61937_wave_layout(format: u32, rate: u32, out: *mut u32, len: usize) -> u32;
    fn redux_iec61937_period(frames: u64, rate: u64) -> u64;
    fn redux_iec61937_buffer_supported(expected: u32, actual: u32) -> u32;
    fn redux_iec61937_submit_ready(padding: u32, capacity: u32) -> u32;
    fn redux_iec61937_format(codec: u32, rate: u32, enabled: u32, supported: u32) -> u32;
    fn redux_iec61937_inspect(codec: u32, data: *const u8, len: usize, info: *mut u32, info_len: usize) -> u32;
    fn redux_iec61937_push(codec: u32, data: *const u8, len: usize, state: *mut u32, state_len: usize, pending: *mut u8, pending_len: usize, output: *mut u8, output_len: usize) -> i64;
}
const BACKPRESSURE: &str = "encoded output queue is full; retry packet";
/// One complete encoded frame; returns its source rate and decoded samples.
/// This validates framing and transport support, not CRC or compressed audio.
pub fn inspect(codec: Codec, packet: &[u8]) -> Option<(u32, u32)> {
    let mut info = [0; 4];
    if unsafe { redux_iec61937_inspect(codec as u32, packet.as_ptr(), packet.len(), info.as_mut_ptr(), info.len()) } == 1 { Some((info[1], info[2])) } else { None }
}
fn packet_admitted(codec: Codec, rate: u32, packet: &[u8]) -> Option<[u32; 4]> {
    let mut info = [0; 4];
    (unsafe { redux_iec61937_packet_admit(codec as u32, rate, packet.as_ptr(), packet.len(), info.as_mut_ptr(), info.len()) } == 1).then_some(info)
}
/// Only this exact backpressure error guarantees that the new packet was not consumed.
pub fn retryable(error: &str) -> bool {
    unsafe { redux_iec61937_retryable(error.as_ptr(), error.len()) == 1 }
}
/// Interpret delivery errors in Blood; ambiguous writes must never be retried.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DeliveryAction { Retry, Fallback, Uncertain }
pub(crate) fn delivery_action(error: &str, uncertain: bool) -> DeliveryAction {
    match unsafe { redux_iec61937_delivery_action(error.as_ptr(), error.len(), uncertain.into()) } {
        1 => DeliveryAction::Retry, 2 => DeliveryAction::Fallback, _ => DeliveryAction::Uncertain,
    }
}
/// Require sample-aligned PCM; at fractional rates only floor/ceil rounding is valid.
pub(crate) fn paired_frames(samples: u32, rate: u32, frames: usize) -> bool {
    unsafe { redux_iec61937_pair_frames(samples, rate, frames as u64) == 1 }
}
/// Packet rows must advance between explicit timeline resets.
pub(crate) fn pair_once(previous: Option<usize>, current: usize) -> bool {
    unsafe { redux_iec61937_pair_once(previous.map_or(u64::MAX, |v| v as u64), current as u64) == 1 }
}
/// Mute, non-unity volume or non-unity speed require the PCM path.
/// The caller must separately account for every other configured PCM effect.
pub fn passthrough_allowed(codec: Codec, enabled: bool, rate20: i64, muted: bool, volume: i64) -> bool {
    unsafe { redux_iec61937_passthrough_allowed(codec as u32, enabled.into(), rate20, muted.into(), volume) == 1 }
}
/// Result of inspecting all packets the caller supplied to a preflight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreflightSummary { pub codec: Codec, pub sample_rate: u32, pub packets: u64, pub total_samples: u64, pub samples_per_burst: u32 }
/// Accumulates an indexed stream scan. One bad packet makes failure sticky.
/// Caller must ensure all selected-stream packets were supplied and iteration completed.
pub struct Preflight { codec: Codec, state: [u64; 5], eac3_batches: bool }
impl Preflight {
    pub fn new(codec: Codec) -> Self { Self { codec, state: [0; 5], eac3_batches: false } }
    /// Opt-in scan for complete groups of uniform short E-AC3 frames.
    pub fn new_eac3_batches() -> Self { Self { codec: Codec::Eac3, state: [0; 5], eac3_batches: true } }
    pub fn push(&mut self, packet: &[u8]) -> bool {
        unsafe { if self.eac3_batches { redux_iec61937_preflight_batches(packet.as_ptr(), packet.len(), self.state.as_mut_ptr(), self.state.len()) == 1 } else { redux_iec61937_preflight(self.codec as u32, packet.as_ptr(), packet.len(), self.state.as_mut_ptr(), self.state.len()) == 1 } }
    }
    pub fn finish(&self) -> Option<PreflightSummary> {
        let ok = unsafe { if self.eac3_batches { redux_iec61937_preflight_batches_complete(self.state.as_ptr(), self.state.len()) } else { redux_iec61937_preflight_complete(self.state.as_ptr(), self.state.len()) } };
        if ok != 1 { return None; }
        Some(PreflightSummary { codec: self.codec, sample_rate: self.state[0] as u32, packets: self.state[2], total_samples: self.state[3], samples_per_burst: unsafe { redux_iec61937_preflight_burst_samples(self.eac3_batches.into(), self.state.as_ptr(), self.state.len()) } })
    }
}

/// Format 0 is PCM fallback, 1 is AC3/DTS S/PDIF, 2 is E-AC3 HDMI.
pub fn receiver_format(codec: Codec, sample_rate: u32, enabled: bool, supported: bool) -> u32 {
    unsafe { redux_iec61937_format(codec as u32, sample_rate, enabled.into(), supported.into()) }
}
// [burst bytes, carrier rate, decoded-source samples per complete burst].
fn burst_spec(codec: Codec, rate: u32, samples: u32) -> Option<[u32; 3]> {
    let mut spec = [0; 3];
    (unsafe { redux_iec61937_burst_spec(codec as u32, rate, samples, spec.as_mut_ptr(), spec.len()) } == 1).then_some(spec)
}
#[derive(Debug, Clone)]
pub struct Burst { data: Vec<u8>, codec: Codec, sample_rate: u32, samples: u32 }
impl Burst {
    pub fn as_bytes(&self) -> &[u8] { &self.data }
    pub fn codec(&self) -> Codec { self.codec }
    pub fn sample_rate(&self) -> u32 { self.sample_rate }
    /// Compressed-source samples represented by this whole burst.
    pub fn samples(&self) -> u32 { self.samples }
}
/// Push complete codec frames, not arbitrary byte chunks. E-AC3 can return
/// None while buffering independent frames until six blocks are available.
#[derive(Clone)]
pub struct Packer { codec: Codec, state: [u32; 4], pending: Vec<u8> }
impl Packer {
    pub fn new(codec: Codec) -> Self { Self { codec, state: [0; 4], pending: vec![0; unsafe { redux_iec61937_storage(0) } as usize] } }
    pub fn reset(&mut self) { self.state = [0; 4]; }
    pub fn pending(&self) -> bool { self.state[1] != 0 }
    pub fn push(&mut self, packet: &[u8]) -> Result<Option<Burst>, String> {
        let mut info = [0; 4];
        if unsafe { redux_iec61937_inspect(self.codec as u32, packet.as_ptr(), packet.len(), info.as_mut_ptr(), info.len()) } != 1 { return Err("unsupported or incomplete encoded audio frame".into()); }
        let mut data = vec![0; unsafe { redux_iec61937_storage(1) } as usize];
        let n = unsafe { redux_iec61937_push(self.codec as u32, packet.as_ptr(), packet.len(), self.state.as_mut_ptr(), self.state.len(), self.pending.as_mut_ptr(), self.pending.len(), data.as_mut_ptr(), data.len()) };
        if n < 0 { return Err("IEC 61937 burst packing failed; decode as PCM".into()); }
        if n == 0 { return Ok(None); }
        let n = usize::try_from(n).map_err(|_| "invalid burst length")?;
        if n > data.len() { return Err("invalid burst length".into()); }
        let spec = burst_spec(self.codec, info[1], info[2]).ok_or("unsupported encoded burst timing")?;
        if n != spec[0] as usize { return Err("encoded burst length does not match timing".into()); }
        data.truncate(n);
        Ok(Some(Burst { data, codec: self.codec, sample_rate: info[1], samples: spec[2] }))
    }
}

#[derive(Debug)]
pub(crate) struct FrameSubmitError { pub error: String, pub may_have_submitted: bool }

/// PCM remains owned by the batch until the caller commits an encoded write.
#[derive(Debug)]
pub struct PairedPcm { pub timestamp_ms: i64, pub samples: Vec<f32> }
#[must_use = "retain the batch until encoded acceptance or recover its PCM"]
#[derive(Debug)]
pub struct EncodedBatch { burst: Burst, pcm: Vec<PairedPcm> }
impl EncodedBatch {
    pub fn burst(&self) -> &Burst { &self.burst }
    pub fn pcm_samples(&self) -> usize { self.pcm.iter().map(|p| p.samples.len()/2).sum() }
    /// Consume the batch and recover each original PCM frame exactly once.
    pub fn into_pcm(self) -> Vec<PairedPcm> { self.pcm }
    /// A successful return consumes the batch; errors return its retained PCM.
    pub fn submit(self, sink: &mut EncodedSink, endpoint: Option<&str>) -> Result<usize, BatchSubmitError> {
        match sink.submit_batch(endpoint, &self.burst) {
            Ok(frames) => Ok(frames),
            Err(error) => Err(BatchSubmitError { may_have_submitted: sink.uncertain(), error, batch: self }),
        }
    }
}
#[must_use = "recover or retain the PCM in the returned batch"]
#[derive(Debug)]
pub struct BatchSubmitError { pub error: String, pub batch: EncodedBatch, pub may_have_submitted: bool }
#[must_use = "pending, ready, and fallback outcomes carry ownership"]
#[derive(Debug)]
pub enum BatchPush { Pending, Ready(EncodedBatch), Fallback { pcm: Vec<PairedPcm>, reason: String } }
/// Bounded E-AC3 grouping for callers that also retain decoded PCM.
/// Inputs must be independent frames with matching 48 kHz stereo PCM.
pub struct Eac3Batcher { packer: Packer, pcm: Vec<PairedPcm>, state: [i64; 4] }
impl Default for Eac3Batcher { fn default() -> Self { Self::new() } }
impl Eac3Batcher {
    pub fn new() -> Self { Self { packer: Packer::new(Codec::Eac3), pcm: Vec::new(), state: [0; 4] } }
    pub fn held_frames(&self) -> usize { self.pcm.len() }
    pub fn held_samples(&self) -> usize { self.pcm.iter().map(|p| p.samples.len()/2).sum() }
    /// Return all retained PCM on seek, EOF or any output-mode discontinuity.
    pub fn flush(&mut self) -> Vec<PairedPcm> {
        self.packer.reset(); unsafe { redux_encoded_delivery_batch_reset(self.state.as_mut_ptr(), self.state.len()) };
        std::mem::take(&mut self.pcm)
    }
    fn fallback(&mut self, current: PairedPcm, reason: &str) -> BatchPush {
        let mut pcm = self.flush(); pcm.push(current);
        BatchPush::Fallback { pcm, reason: reason.to_owned() }
    }
    /// Consumes PCM in all cases. A fallback includes previous and current PCM.
    pub fn push(&mut self, timestamp_ms: i64, packet: &[u8], samples: Vec<f32>) -> BatchPush {
        let current = PairedPcm { timestamp_ms, samples };
        let (_, count) = match inspect(Codec::Eac3, packet) {
            Some(info) => info,
            _ => return self.fallback(current, "unsupported E-AC3 frame"),
        };
        let action = unsafe { redux_encoded_delivery_batch(self.state.as_mut_ptr(), self.state.len(), count, current.samples.len() as u64, timestamp_ms, 0) };
        if action == 0 { return self.fallback(current, "E-AC3 PCM length, frame pattern or timestamp discontinuity"); }
        let result = match self.packer.push(packet) { Ok(result) => result, Err(_) => return self.fallback(current, "E-AC3 burst packing failed") };
        let committed = unsafe { redux_encoded_delivery_batch(self.state.as_mut_ptr(), self.state.len(), count, current.samples.len() as u64, timestamp_ms, 1) };
        if committed != action { return self.fallback(current, "inconsistent E-AC3 batch state"); }
        self.pcm.push(current);
        match (action, result) {
            (1, None) => BatchPush::Pending,
            (2, Some(burst)) => {
                BatchPush::Ready(EncodedBatch { burst, pcm: std::mem::take(&mut self.pcm) })
            },
            _ => BatchPush::Fallback { pcm: self.flush(), reason: "inconsistent E-AC3 batch state".into() },
        }
    }
}

#[cfg(windows)]
mod exclusive {
    use super::{receiver_format, Burst, Codec, redux_iec61937_buffer_supported, redux_iec61937_submit_ready, redux_iec61937_period, redux_iec61937_wave_layout, redux_iec61937_stream_match};
    use windows::{core::GUID, Win32::{Media::Audio::{IAudioClient, IAudioRenderClient, WAVEFORMATEX, WAVEFORMATEXTENSIBLE, WAVEFORMATEXTENSIBLE_0, AUDCLNT_SHAREMODE_EXCLUSIVE}, System::Com::CLSCTX_ALL}};
    fn wave_format(format: u32, source_rate: u32) -> Option<(WAVEFORMATEXTENSIBLE, u32)> {
        let mut layout=[0u32;7];
        if unsafe { redux_iec61937_wave_layout(format, source_rate, layout.as_mut_ptr(), layout.len()) } != 1 { return None; }
        let base = WAVEFORMATEX { wFormatTag: layout[0] as u16, nChannels: layout[2] as u16, nSamplesPerSec: layout[1], nAvgBytesPerSec: layout[1] * layout[4], nBlockAlign: layout[4] as u16, wBitsPerSample: layout[3] as u16, cbSize: layout[5] as u16 };
        let ext = WAVEFORMATEXTENSIBLE { Format: base, Samples: WAVEFORMATEXTENSIBLE_0 { wValidBitsPerSample: layout[3] as u16 }, dwChannelMask: layout[6], SubFormat: GUID::from_u128(0x0000000a_0cea_0010_8000_00aa00389b71) };
        Some((ext, layout[1]))
    }
    // All COM objects remain on the creating thread; apartment is dropped last.
    pub struct ExclusiveOutput { render: IAudioRenderClient, client: IAudioClient, capacity: u32, codec: Codec, rate: u32, burst_len: usize, started: bool, paused: bool, primed: bool, write_uncertain: bool, _not_send: std::marker::PhantomData<std::rc::Rc<()>>, _apartment: crate::endpoints::Apartment }
    impl ExclusiveOutput {
        /// Disabled/unsupported/busy endpoint => None, so caller can use PCM.
        /// `endpoint` is a Windows endpoint ID; empty selects the default.
        /// Probing or opening occurs only when `enabled` is true.
        pub fn try_open(enabled: bool, burst: &Burst, endpoint: &str) -> Result<Option<Self>, String> {
            let format = receiver_format(burst.codec, burst.sample_rate, enabled, true);
            if format == 0 { return Ok(None); }
            let apartment = match crate::endpoints::Apartment::new() { Ok(a) => a, Err(_) => return Ok(None) };
            let e = match crate::endpoints::enumerator() { Ok(v) => v, Err(_) => return Ok(None) };
            let d = match crate::endpoints::get(&e, endpoint) { Ok(v) => v, Err(_) => return Ok(None) };
            unsafe {
                let client: IAudioClient = match d.Activate(CLSCTX_ALL, None) { Ok(v) => v, Err(_) => return Ok(None) };
                let Some((ext, carrier_rate)) = wave_format(format, burst.sample_rate) else { return Ok(None); };
                let fmt: *const WAVEFORMATEX = std::ptr::addr_of!(ext.Format);
                if client.IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE, fmt, None).0 != 0 { return Ok(None); }
                let align = { let base = ext.Format; base.nBlockAlign as usize };
                if align == 0 || burst.data.len() % align != 0 { return Ok(None); }
                let frames = burst.data.len() / align;
                if frames == 0 || frames > u32::MAX as usize { return Ok(None); }
                let period = redux_iec61937_period(frames as u64, carrier_rate as u64);
                if period == 0 || period > i64::MAX as u64 { return Ok(None); }
                let period = period as i64;
                if client.Initialize(AUDCLNT_SHAREMODE_EXCLUSIVE, 0, period, period, fmt, None).is_err() { return Ok(None); }
                let capacity = match client.GetBufferSize() { Ok(v) if redux_iec61937_buffer_supported(frames as u32, v) == 1 => v, _ => return Ok(None) };
                let render = match client.GetService() { Ok(v) => v, Err(_) => return Ok(None) };
                Ok(Some(Self { render, client, capacity, codec: burst.codec, rate: burst.sample_rate, burst_len: burst.data.len(), started: false, paused: false, primed: false, write_uncertain: false, _not_send: std::marker::PhantomData, _apartment: apartment }))
            }
        }
        /// Submit one complete burst. False means retry later; no bytes were consumed.
        pub fn submit(&mut self, burst: &Burst) -> Result<bool, String> {
            self.write_uncertain = false;
            if unsafe { redux_iec61937_stream_match(self.codec as u32, self.rate, self.burst_len as u64, burst.codec as u32, burst.sample_rate, burst.data.len() as u64) } != 1 { return Err("burst does not match exclusive stream format".into()); }
            if self.paused { return Err("exclusive audio is paused".into()); }
            unsafe {
                let padding = self.client.GetCurrentPadding().map_err(|e| format!("exclusive audio padding: {e}"))?;
                if redux_iec61937_submit_ready(padding, self.capacity) == 0 { return Ok(false); }
                let data = self.render.GetBuffer(self.capacity).map_err(|e| format!("exclusive audio buffer: {e}"))?;
                std::ptr::copy_nonoverlapping(burst.data.as_ptr(), data, burst.data.len());
                self.write_uncertain = true;
                self.render.ReleaseBuffer(self.capacity, 0).map_err(|e| format!("exclusive audio release: {e}"))?;
                self.primed = true;
                if !self.started { self.client.Start().map_err(|e| format!("exclusive audio start: {e}"))?; self.started = true; }
                self.write_uncertain = false;
                Ok(true)
            }
        }
        pub(super) fn may_have_submitted(&self) -> bool { self.write_uncertain }
        pub fn queued_carrier_frames(&mut self) -> Result<u32, String> {
            unsafe { self.client.GetCurrentPadding().map_err(|e| format!("exclusive audio padding: {e}")) }
        }
        pub fn pause(&mut self) -> Result<(), String> {
            if self.started { unsafe { self.client.Stop().map_err(|e| e.to_string())?; } self.started = false; }
            self.paused = true; Ok(())
        }
        pub fn restart(&mut self) -> Result<(), String> {
            if self.paused && self.primed && self.queued_carrier_frames()? != 0 {
                unsafe { self.client.Start().map_err(|e| e.to_string())?; } self.started = true;
            }
            self.paused = false; Ok(())
        }
        pub fn stop(&mut self) -> Result<(), String> {
            if self.started { unsafe { self.client.Stop().map_err(|e| e.to_string())?; } self.started = false; }
            unsafe { self.client.Reset().map_err(|e| e.to_string())?; }
            self.primed = false; Ok(())
        }
    }
    impl Drop for ExclusiveOutput { fn drop(&mut self) { if self.started { unsafe { let _ = self.client.Stop(); } } } }
    #[cfg(test)]
    mod format_tests {
        use super::*;
        #[test]
        fn windows_receiver_formats_are_exact_without_device_access() {
            assert_eq!(std::mem::size_of::<WAVEFORMATEX>(), 18);
            assert_eq!(std::mem::size_of::<WAVEFORMATEXTENSIBLE>(), 40);
            let (spdif, rate) = wave_format(1, 44_100).unwrap();
            let base = spdif.Format;
            let (tag, channels, bits, extra) = (base.wFormatTag, base.nChannels, base.wBitsPerSample, base.cbSize);
            assert_eq!((tag, channels, bits, extra, rate), (0x92, 2, 16, 0, 44_100));
            let (hdmi, rate) = wave_format(2, 48_000).unwrap();
            let base = hdmi.Format;
            let (tag, channels, bits, extra, mask, subtype) = (base.wFormatTag, base.nChannels, base.wBitsPerSample, base.cbSize, hdmi.dwChannelMask, hdmi.SubFormat);
            assert_eq!((tag, channels, bits, extra, mask, rate), (0xfffe, 2, 16, 22, 3, 192_000));
            assert_eq!(subtype, GUID::from_u128(0x0000000a_0cea_0010_8000_00aa00389b71));
        }
    }
}
#[cfg(windows)] pub use exclusive::ExclusiveOutput;
#[cfg(not(windows))] pub struct ExclusiveOutput;
#[cfg(not(windows))]
impl ExclusiveOutput {
    pub fn try_open(_: bool, _: &Burst, _: &str) -> Result<Option<Self>, String> { Ok(None) }
    pub fn submit(&mut self, _: &Burst) -> Result<bool, String> { Err("exclusive output requires Windows".into()) }
    pub fn queued_carrier_frames(&mut self) -> Result<u32, String> { Err("exclusive output requires Windows".into()) }
    pub fn pause(&mut self) -> Result<(), String> { Err("exclusive output requires Windows".into()) }
    pub fn restart(&mut self) -> Result<(), String> { Err("exclusive output requires Windows".into()) }
    pub fn stop(&mut self) -> Result<(), String> { Err("exclusive output requires Windows".into()) }
}

trait EncodedDevice {
    fn may_have_submitted(&self) -> bool { true }
    fn submit(&mut self, burst: &Burst) -> Result<bool, String>;
    fn padding(&mut self) -> Result<u32, String>;
    fn pause(&mut self) -> Result<(), String>;
    fn restart(&mut self) -> Result<(), String>;
    fn flush(&mut self) -> Result<(), String>;
}
impl EncodedDevice for ExclusiveOutput {
    fn may_have_submitted(&self) -> bool {
        #[cfg(windows)] { ExclusiveOutput::may_have_submitted(self) }
        #[cfg(not(windows))] { false }
    }
    fn submit(&mut self, burst: &Burst) -> Result<bool, String> { ExclusiveOutput::submit(self, burst) }
    fn padding(&mut self) -> Result<u32, String> { self.queued_carrier_frames() }
    fn pause(&mut self) -> Result<(), String> { ExclusiveOutput::pause(self) }
    fn restart(&mut self) -> Result<(), String> { ExclusiveOutput::restart(self) }
    fn flush(&mut self) -> Result<(), String> { self.stop() }
}
type DeviceFactory = Box<dyn FnMut(&Burst, &str) -> Result<Box<dyn EncodedDevice>, String>>;
#[derive(Clone, PartialEq, Eq)]
struct SinkFormat { endpoint: String, codec: Codec, rate: u32, burst_len: usize }
/// Bounded exclusive output manager. Device handles and encoded bytes remain
/// in Rust; Blood owns the queue, timing and fault transitions.
pub struct EncodedSink {
    factory: DeviceFactory,
    device: Option<Box<dyn EncodedDevice>>,
    format: Option<SinkFormat>,
    packer: Option<Packer>,
    waiting: Option<Burst>,
    state: [u64; 9],
    fault: Option<String>,
}
impl Default for EncodedSink { fn default() -> Self { Self::new() } }
impl EncodedSink {
    pub fn new() -> Self {
        Self::with_factory(Box::new(|burst, endpoint| {
            ExclusiveOutput::try_open(true, burst, endpoint)?
                .map(|sink| Box::new(sink) as Box<dyn EncodedDevice>)
                .ok_or_else(|| "exclusive bitstream output unavailable; use PCM".to_string())
        }))
    }
    fn with_factory(factory: DeviceFactory) -> Self {
        Self { factory, device: None, format: None, packer: None, waiting: None, state: [0; 9], fault: None }
    }
    fn event(&mut self, event: u32, value: u64) {
        assert_eq!(unsafe { redux_encoded_sink_event(self.state.as_mut_ptr(), self.state.len(), event, value) }, 1, "invalid encoded sink transition");
    }
    fn uncertain(&self) -> bool { self.state[5] != 0 }
    fn fail(&mut self, error: String) -> String {
        let uncertain = self.device.as_ref().is_none_or(|d| d.may_have_submitted());
        self.event(3, uncertain.into()); self.fault = Some(error.clone()); error
    }
    fn check(&self) -> Result<(), String> {
        if self.state[3] != 0 { return Err("encoded output is paused".into()); }
        if self.state[4] != 0 { return Err(format!("encoded output requires flush: {}", self.fault.as_deref().unwrap_or("unknown fault"))); }
        Ok(())
    }
    fn plan(&self, same: bool, queued: u64, samples: u32, rate: u32) -> Result<[u64; 4], String> {
        let mut plan = [0; 4];
        let pending = self.packer.as_ref().is_some_and(Packer::pending);
        let result = unsafe { redux_encoded_sink_plan(self.state.as_ptr(), self.state.len(), same.into(), queued, pending.into(), samples, rate, plan.as_mut_ptr(), plan.len()) };
        match result {
            1 if plan[1] <= usize::MAX as u64 => Ok(plan),
            3 => Err(BACKPRESSURE.into()),
            4 => Err("encoded format changed with incomplete group; use PCM".into()),
            5 | 1 => Err("encoded duration overflow".into()),
            _ => Err("invalid encoded output state".into()),
        }
    }
    fn commit(&mut self, plan: &[u64; 4], outcome: u32) {
        assert_eq!(unsafe { redux_encoded_sink_commit(self.state.as_mut_ptr(), self.state.len(), plan.as_ptr(), plan.len(), outcome) }, 1, "invalid encoded sink commit");
    }
    fn open(&mut self, wanted: SinkFormat, prototype: &Burst) -> Result<(), String> {
        self.device = None; self.format = None; self.packer = None; self.waiting = None; self.event(0, 0);
        let device = (self.factory)(prototype, &wanted.endpoint)?;
        self.event(1, wanted.rate as u64);
        self.packer = Some(Packer::new(wanted.codec)); self.format = Some(wanted); self.device = Some(device);
        Ok(())
    }
    fn pump(&mut self) -> Result<(), String> {
        if self.state[3] != 0 || self.state[8] == 0 { return Ok(()); }
        let burst = self.waiting.as_ref().ok_or("encoded waiting burst missing")?;
        let accepted = self.device.as_mut().ok_or("encoded output is not open")?.submit(burst);
        match accepted {
            Ok(true) => { self.waiting = None; self.event(2, 0); Ok(()) },
            Ok(false) => Ok(()),
            Err(error) => Err(self.fail(error)),
        }
    }
    pub fn submit(&mut self, endpoint: Option<&str>, codec: Codec, rate: u32, packet: &[u8]) -> Result<usize, String> {
        self.check()?;
        let info = packet_admitted(codec, rate, packet).ok_or("unsupported encoded packet or sample rate")?;
        let spec = burst_spec(codec, rate, info[2]).ok_or("unsupported encoded burst timing")?;
        let wanted = SinkFormat { endpoint: endpoint.unwrap_or("").to_owned(), codec, rate, burst_len: spec[0] as usize };
        let same = self.format.as_ref() == Some(&wanted);
        let queued = self.queued_frames()? as u64;
        let plan = self.plan(same, queued, info[2], rate)?;
        let replacing = plan[0] == 1 || plan[0] == 2;
        let mut packer = if replacing { Packer::new(codec) } else { self.packer.as_ref().ok_or("encoded packer missing")?.clone() };
        let result = packer.push(packet)?;
        if replacing {
            let prototype = result.clone().unwrap_or_else(|| Burst { data: vec![0; spec[0] as usize], codec, sample_rate: rate, samples: spec[2] });
            self.open(wanted, &prototype)?;
        }
        let outcome = if let Some(burst) = result {
            match self.device.as_mut().ok_or("encoded output is not open")?.submit(&burst) {
                Ok(true) => 1,
                Ok(false) => { self.waiting = Some(burst); 2 },
                Err(error) => return Err(self.fail(error)),
            }
        } else { 0 };
        self.packer = Some(packer); self.commit(&plan, outcome);
        Ok(plan[1] as usize)
    }
    pub(crate) fn submit_frame_transactional(&mut self, endpoint: Option<&str>, codec: Codec, rate: u32, packet: &[u8]) -> Result<usize, FrameSubmitError> {
        let result = (|| {
            if unsafe { redux_iec61937_single_allowed(codec as u32) } != 1 { return Err("transactional single frame requires AC3 or DTS".to_string()); }
            packet_admitted(codec, rate, packet).ok_or("unsupported encoded packet or sample rate")?;
            let burst = Packer::new(codec).push(packet)?.ok_or("encoded frame did not produce a complete burst")?;
            self.submit_batch(endpoint, &burst)
        })();
        result.map_err(|error| FrameSubmitError { error, may_have_submitted: self.uncertain() })
    }
    fn submit_batch(&mut self, endpoint: Option<&str>, burst: &Burst) -> Result<usize, String> {
        self.check()?;
        if unsafe { redux_iec61937_prepared_allowed(self.state[0], self.packer.as_ref().is_some_and(Packer::pending).into()) } != 1 { return Err("encoded output has an incomplete group; flush first".into()); }
        if receiver_format(burst.codec, burst.sample_rate, true, true) == 0 { return Err("unsupported encoded burst".into()); }
        let spec = burst_spec(burst.codec, burst.sample_rate, burst.samples).ok_or("unsupported encoded burst timing")?;
        if burst.data.len() != spec[0] as usize { return Err("encoded burst length does not match timing".into()); }
        let wanted = SinkFormat { endpoint: endpoint.unwrap_or("").to_owned(), codec: burst.codec, rate: burst.sample_rate, burst_len: burst.data.len() };
        let same = self.format.as_ref() == Some(&wanted);
        let queued = self.queued_frames()? as u64;
        let plan = self.plan(same, queued, burst.samples, burst.sample_rate)?;
        if plan[0] == 1 || plan[0] == 2 { self.open(wanted, burst)?; }
        match self.device.as_mut().ok_or("encoded output is not open")?.submit(burst) {
            Ok(true) => { self.commit(&plan, 3); Ok(plan[1] as usize) },
            Ok(false) => Err(BACKPRESSURE.into()),
            Err(error) => Err(self.fail(error)),
        }
    }
    pub fn queued_frames(&mut self) -> Result<usize, String> {
        if self.state[4] != 0 { return Err(format!("encoded output requires flush: {}", self.fault.as_deref().unwrap_or("unknown fault"))); }
        self.pump()?;
        let carrier = match self.format.as_ref() { Some(f) => unsafe { redux_iec61937_carrier(f.codec as u32, f.rate) }, None => 48_000 };
        if carrier == 0 { return Err("unsupported encoded carrier rate".into()); }
        let padding = match self.device.as_mut() { Some(d) => d.padding()? as u64, None => 0 };
        let total = unsafe { redux_encoded_sink_queue(self.state.as_ptr(), self.state.len(), padding, carrier as u64) };
        if total == u64::MAX { return Err("encoded queue overflow".into()); }
        usize::try_from(total).map_err(|_| "encoded queue overflow".into())
    }
    pub fn pause(&mut self) -> Result<(), String> {
        if self.state[3] == 0 { if let Some(d) = self.device.as_mut() { d.pause()?; } self.event(4, 0); }
        Ok(())
    }
    pub fn restart(&mut self) -> Result<(), String> {
        if self.state[3] != 0 { if let Some(d) = self.device.as_mut() { d.restart()?; } self.event(5, 0); }
        Ok(())
    }
    pub fn flush(&mut self) -> Result<(), String> {
        if let Some(d) = self.device.as_mut() { d.flush()?; }
        if let Some(p) = self.packer.as_mut() { p.reset(); }
        self.waiting = None; self.fault = None; self.event(6, 0);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Write, process::{Command, Stdio}};
    pub(super) fn run_ffmpeg(args: &[&str], input: Option<&[u8]>) -> Vec<u8> {
        let mut cmd = Command::new("ffmpeg");
        cmd.args(["-hide_banner", "-loglevel", "error"]); cmd.args(args);
        cmd.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = cmd.spawn().expect("ffmpeg is required for this test");
        if let Some(data) = input { child.stdin.take().unwrap().write_all(data).unwrap(); }
        let result = child.wait_with_output().unwrap();
        assert!(result.status.success(), "ffmpeg: {}", String::from_utf8_lossy(&result.stderr));
        result.stdout
    }
    pub(super) fn silence(codec: Codec, sample_rate: &str) -> Vec<u8> {
        let (encoder, bitrate, format) = match codec { Codec::Ac3 => ("ac3", "192k", "ac3"), Codec::Eac3 => ("eac3", "192k", "eac3"), Codec::Dts => ("dca", "768k", "dts") };
        let source = format!("anullsrc=r={sample_rate}:cl=stereo");
        run_ffmpeg(&["-f", "lavfi", "-i", &source, "-frames:a", "3", "-c:a", encoder, "-strict", "-2", "-b:a", bitrate, "-f", format, "pipe:1"], None)
    }
    pub(super) fn frame_size(codec: Codec, frame: &[u8]) -> usize {
        match codec {
            Codec::Ac3 => { let rates = [32,40,48,56,64,80,96,112,128,160,192,224,256,320,384,448,512,576,640]; let code = (frame[4] & 63) as usize; let bitrate = rates[code / 2]; match frame[4] >> 6 { 0 => 4 * bitrate, 1 => 2 * (320 * bitrate / 147 + code % 2), 2 => 6 * bitrate, _ => panic!("invalid AC3 rate") } },
            Codec::Eac3 => (((((frame[2] & 7) as usize) << 8) | frame[3] as usize) + 1) * 2,
            Codec::Dts => ((((frame[5] & 3) as usize) << 12) | ((frame[6] as usize) << 4) | ((frame[7] as usize) >> 4)) + 1,
        }
    }
    #[test]
    fn ffmpeg_synthetic_silence_is_byte_identical() {
        for (codec, format, rate) in [(Codec::Ac3, "ac3", "48000"), (Codec::Ac3, "ac3", "44100"), (Codec::Ac3, "ac3", "32000"), (Codec::Eac3, "eac3", "48000"), (Codec::Dts, "dts", "48000"), (Codec::Dts, "dts", "44100"), (Codec::Dts, "dts", "32000")] {
            let frames = silence(codec, rate);
            let expected = run_ffmpeg(&["-f", format, "-i", "pipe:0", "-c:a", "copy", "-f", "spdif", "pipe:1"], Some(&frames));
            let mut p = Packer::new(codec); let mut actual = Vec::new(); let mut offset = 0; let mut count = 0;
            while offset < frames.len() {
                let n = frame_size(codec, &frames[offset..]); assert!(n >= 10 && offset + n <= frames.len());
                let burst = p.push(&frames[offset..offset + n]).unwrap().expect("full frame emits a burst");
                assert_eq!(burst.sample_rate(), rate.parse::<u32>().unwrap()); actual.extend_from_slice(burst.as_bytes()); offset += n; count += 1;
            }
            assert!(count >= 3); assert!(!p.pending()); assert_eq!(actual, expected, "{codec:?}");
        }
    }
    #[test]
    fn eac3_accumulation_and_disabled_sink_do_not_touch_devices() {
        let frames = silence(Codec::Eac3, "48000"); let n = frame_size(Codec::Eac3, &frames); let mut short_block = frames[..n].to_vec();
        short_block[4] &= !0x30; // model six one-block independent frames
        let mut p = Packer::new(Codec::Eac3);
        for _ in 0..5 { assert!(p.push(&short_block).unwrap().is_none()); }
        assert!(p.pending());
        assert!(p.push(&[0; 10]).is_err()); assert!(p.pending());
        let burst = p.push(&short_block).unwrap().unwrap();
        assert!(!p.pending()); assert_eq!(burst.samples(), 1536);
        assert_eq!(&burst.as_bytes()[..8], &[0x72, 0xf8, 0x1f, 0x4e, 0x15, 0, 0, 0x12]);
        #[cfg(windows)] assert!(ExclusiveOutput::try_open(false, &burst, "").unwrap().is_none());
        assert_eq!(receiver_format(Codec::Eac3, 48_000, true, false), 0);
        assert_eq!(receiver_format(Codec::Dts, 48_000, false, true), 0);
    }
}
#[cfg(test)]
mod sink_tests {
    use super::*;
    use std::{cell::RefCell, rc::Rc};
    #[derive(Default)]
    struct SimState { opens: usize, submissions: usize, attempts: usize, padding: u32, pauses: usize, restarts: usize, flushes: usize, drops: usize, fail: bool }
    struct SimDevice(Rc<RefCell<SimState>>);
    impl EncodedDevice for SimDevice {
        fn submit(&mut self, burst: &Burst) -> Result<bool, String> {
            let mut s = self.0.borrow_mut(); s.attempts += 1;
            if s.fail { s.fail = false; return Err("simulated release failure".into()); }
            if s.padding != 0 { return Ok(false); }
            s.submissions += 1; s.padding = (burst.data.len()/4) as u32; Ok(true)
        }
        fn padding(&mut self) -> Result<u32, String> { Ok(self.0.borrow().padding) }
        fn pause(&mut self) -> Result<(), String> { self.0.borrow_mut().pauses += 1; Ok(()) }
        fn restart(&mut self) -> Result<(), String> { self.0.borrow_mut().restarts += 1; Ok(()) }
        fn flush(&mut self) -> Result<(), String> { let mut s=self.0.borrow_mut(); s.flushes += 1; s.padding=0; Ok(()) }
    }
    impl Drop for SimDevice { fn drop(&mut self) { self.0.borrow_mut().drops += 1; } }
    fn simulated() -> (EncodedSink, Rc<RefCell<SimState>>) {
        let state = Rc::new(RefCell::new(SimState::default())); let copy = state.clone();
        let sink = EncodedSink::with_factory(Box::new(move |_, _| { copy.borrow_mut().opens += 1; Ok(Box::new(SimDevice(copy.clone()))) }));
        (sink, state)
    }
    fn eac3_block() -> [u8; 10] { [0x0b, 0x77, 0, 4, 0, 88, 0, 0, 0, 0] }
    fn ac3_44100() -> Vec<u8> { let mut b=vec![0; 834]; b[0]=0x0b; b[1]=0x77; b[4]=0x54; b[5]=0x40; b }
    fn ac3_48000() -> Vec<u8> { let mut b=vec![0; 768]; b[0]=0x0b; b[1]=0x77; b[4]=0x14; b[5]=0x40; b }
    #[test]
    fn rejects_empty_silence_and_wrong_rates_before_device_open() {
        let (mut sink, state)=simulated(); assert_eq!(sink.queued_frames().unwrap(),0);
        sink.pause().unwrap(); assert!(sink.submit(None,Codec::Ac3,48_000,&ac3_48000()).is_err()); sink.restart().unwrap();
        assert!(sink.submit(None,Codec::Ac3,48_000,&[]).is_err());
        assert!(sink.submit(None,Codec::Ac3,48_000,&[0; 768]).is_err());
        assert!(sink.submit(None,Codec::Ac3,44_100,&ac3_48000()).is_err());
        assert_eq!(state.borrow().opens,0); assert_eq!(state.borrow().submissions,0);
    }
    #[test]
    fn unavailable_factory_and_partial_flush_do_not_accept_or_leak() {
        let calls=Rc::new(RefCell::new(0usize)); let seen=calls.clone();
        let mut unavailable=EncodedSink::with_factory(Box::new(move |_, _| { *seen.borrow_mut() += 1; Err("simulated unsupported endpoint".into()) }));
        assert!(unavailable.submit(None,Codec::Eac3,48_000,&eac3_block()).is_err());
        assert_eq!(*calls.borrow(),1); assert_eq!(unavailable.queued_frames().unwrap(),0);
        let (mut sink,state)=simulated();
        assert_eq!(sink.submit(None,Codec::Eac3,48_000,&eac3_block()).unwrap(),256);
        assert!(sink.submit(None,Codec::Ac3,48_000,&ac3_48000()).is_err());
        assert_eq!(state.borrow().submissions,0);
        sink.flush().unwrap(); assert_eq!(sink.queued_frames().unwrap(),0);
        assert_eq!(sink.submit(None,Codec::Ac3,48_000,&ac3_48000()).unwrap(),1536);
        assert_eq!(state.borrow().opens,2); assert_eq!(state.borrow().drops,1);
    }
    #[test]
    fn partial_eac3_backpressure_pause_flush_and_drop() {
        let (mut sink, state)=simulated(); let frame=eac3_block();
        for _ in 0..5 { assert_eq!(sink.submit(None,Codec::Eac3,48_000,&frame).unwrap(),256); }
        assert_eq!(state.borrow().opens,1); assert_eq!(state.borrow().submissions,0); assert_eq!(sink.queued_frames().unwrap(),1280);
        assert_eq!(sink.submit(None,Codec::Eac3,48_000,&frame).unwrap(),256);
        assert_eq!(state.borrow().submissions,1); assert_eq!(sink.queued_frames().unwrap(),1536);
        for _ in 0..6 { assert_eq!(sink.submit(None,Codec::Eac3,48_000,&frame).unwrap(),256); }
        assert_eq!(sink.queued_frames().unwrap(),3072);
        let attempts = state.borrow().attempts;
        assert!(sink.submit(None,Codec::Eac3,48_000,&[0; 10]).is_err());
        assert_eq!(state.borrow().attempts, attempts); // invalid input cannot pump prior data
        let error = sink.submit(None,Codec::Eac3,48_000,&frame).unwrap_err();
        assert!(retryable(&error));
        assert_eq!(sink.queued_frames().unwrap(),3072);
        state.borrow_mut().padding=0;
        assert_eq!(sink.queued_frames().unwrap(),1536); assert_eq!(state.borrow().submissions,2);
        sink.pause().unwrap(); assert!(sink.submit(None,Codec::Eac3,48_000,&frame).is_err());
        sink.flush().unwrap(); assert_eq!(sink.queued_frames().unwrap(),0);
        assert!(sink.submit(None,Codec::Eac3,48_000,&frame).is_err());
        sink.restart().unwrap();
        assert_eq!(state.borrow().pauses,1); assert_eq!(state.borrow().restarts,1); assert_eq!(state.borrow().flushes,1);
        drop(sink); assert_eq!(state.borrow().drops,1);
    }
    #[test]
    fn fractional_timing_format_changes_and_failure_are_transactional() {
        let (mut sink, state)=simulated(); let a=ac3_44100();
        assert_eq!(sink.submit(Some("one"),Codec::Ac3,44_100,&a).unwrap(),1671);
        assert_eq!(sink.queued_frames().unwrap(),1672); // padding rounds up
        assert!(sink.submit(Some("two"),Codec::Ac3,44_100,&a).is_err());
        state.borrow_mut().padding=0;
        assert_eq!(sink.submit(Some("one"),Codec::Ac3,44_100,&a).unwrap(),1672);
        state.borrow_mut().padding=0;
        state.borrow_mut().fail=true;
        assert!(sink.submit(Some("one"),Codec::Ac3,44_100,&a).is_err());
        assert!(sink.queued_frames().is_err());
        sink.flush().unwrap();
        assert_eq!(sink.submit(Some("two"),Codec::Ac3,44_100,&a).unwrap(),1671);
        assert_eq!(state.borrow().opens,2); assert_eq!(state.borrow().drops,1);
    }
}

#[cfg(test)]
mod preflight_tests {
    use super::*;
    fn ac3(rate: u32) -> Vec<u8> {
        let (size, selector) = match rate { 48_000 => (768, 0x14), 44_100 => (834, 0x54), _ => panic!("test rate") };
        let mut data = vec![0; size]; data[0] = 0x0b; data[1] = 0x77; data[4] = selector; data[5] = 0x40; data
    }
    fn eac3(full: bool) -> [u8; 10] { [0x0b, 0x77, 0, 4, if full { 0x30 } else { 0 }, 88, 0, 0, 0, 0] }
    fn dts(samples: u32, size: usize) -> Vec<u8> {
        assert!((96..=16_384).contains(&size));
        let n=size-1; let blocks=samples/32-1; let mut data=vec![0;size];
        data[0..4].copy_from_slice(&[0x7f,0xfe,0x80,1]);
        data[4]=(blocks >> 6) as u8 & 1;
        data[5]=(((blocks & 63) << 2) as u8) | ((n >> 12) as u8 & 3);
        data[6]=(n >> 4) as u8; data[7]=((n & 15) << 4) as u8; data[8]=0x34; data
    }
    #[test]
    fn policy_changes_mute_volume_and_rate_without_any_device() {
        for codec in [Codec::Ac3, Codec::Eac3, Codec::Dts] {
            assert!(passthrough_allowed(codec,true,20,false,100));
            assert!(!passthrough_allowed(codec,false,20,false,100));
            for rate in [0, 19, 21, i64::MIN, i64::MAX] { assert!(!passthrough_allowed(codec,true,rate,false,100)); }
            assert!(!passthrough_allowed(codec,true,20,true,100));
            for volume in [-1, 0, 50, 99, 101, i64::MAX] { assert!(!passthrough_allowed(codec,true,20,false,volume)); }
        }
        assert!(retryable(BACKPRESSURE));
        assert!(!retryable("encoded output queue is full"));
        assert!(!retryable("encoded output queue is full; retry packet!"));
        assert!(!retryable("exclusive bitstream output unavailable; use PCM"));
    }
    #[test]
    fn scan_is_sticky_and_rejects_unsupported_packets() {
        let empty=Preflight::new(Codec::Ac3); assert_eq!(empty.finish(),None);
        let mut p=Preflight::new(Codec::Ac3);
        assert_eq!(inspect(Codec::Ac3,&ac3(48_000)),Some((48_000,1536)));
        assert!(p.push(&ac3(48_000))); assert!(p.push(&ac3(48_000)));
        assert_eq!(p.finish(),Some(PreflightSummary{codec:Codec::Ac3,sample_rate:48_000,packets:2,total_samples:3072,samples_per_burst:1536}));
        assert!(!p.push(&ac3(44_100))); assert!(!p.push(&ac3(48_000))); assert_eq!(p.finish(),None);
        assert_eq!(inspect(Codec::Ac3,&[0; 768]),None);
        let partial=eac3(false); assert_eq!(inspect(Codec::Eac3,&partial),Some((48_000,256)));
        let mut e=Preflight::new(Codec::Eac3); assert!(!e.push(&partial)); assert_eq!(e.finish(),None);
        let mut e=Preflight::new(Codec::Eac3); assert!(e.push(&eac3(true))); assert_eq!(e.finish().unwrap().total_samples,1536);
        let mut e=Preflight::new(Codec::Eac3); let mut dependent=eac3(true); dependent[2] |= 0x40;
        assert!(!e.push(&dependent)); assert_eq!(e.finish(),None);
    }
    #[test]
    fn dts_capacity_and_stable_burst_sizes_are_checked() {
        let first=dts(512,96); let longer_period=dts(1024,96); let too_large=dts(512,2044);
        assert_eq!(inspect(Codec::Dts,&first),Some((48_000,512)));
        assert_eq!(inspect(Codec::Dts,&too_large),None);
        let mut p=Preflight::new(Codec::Dts); assert!(p.push(&first));
        assert_eq!(p.finish().unwrap().samples_per_burst,512);
        assert!(!p.push(&longer_period)); assert_eq!(p.finish(),None);
    }
}
// A scripted device exists only in test builds. It never enumerates or opens a
// system endpoint and is intended for parent application-level tests.
#[cfg(test)]
#[derive(Debug, Clone, Copy)]
pub enum ScriptAction { Accept, Busy, Fail, FailUncertain, AcceptThenFail }
#[cfg(test)]
#[derive(Default)]
struct ScriptState {
    actions: std::collections::VecDeque<ScriptAction>, open_ok: bool,
    opens: usize, attempts: usize, writes: Vec<Vec<u8>>, padding: u32,
    pauses: usize, restarts: usize, flushes: usize, drops: usize, uncertain: bool,
}
#[cfg(test)]
#[derive(Clone, Default)]
pub struct ScriptController(std::rc::Rc<std::cell::RefCell<ScriptState>>);
#[cfg(test)]
impl ScriptController {
    pub fn opens(&self) -> usize { self.0.borrow().opens }
    pub fn attempts(&self) -> usize { self.0.borrow().attempts }
    pub fn writes(&self) -> Vec<Vec<u8>> { self.0.borrow().writes.clone() }
    pub fn drops(&self) -> usize { self.0.borrow().drops }
    pub fn flushes(&self) -> usize { self.0.borrow().flushes }
    pub fn pauses(&self) -> usize { self.0.borrow().pauses }
    pub fn restarts(&self) -> usize { self.0.borrow().restarts }
    pub fn set_open_ok(&self, open_ok: bool) { self.0.borrow_mut().open_ok = open_ok; }
    pub fn drain(&self) { self.0.borrow_mut().padding = 0; }
    pub fn push(&self, action: ScriptAction) { self.0.borrow_mut().actions.push_back(action); }
}
#[cfg(test)]
struct ScriptDevice(ScriptController);
#[cfg(test)]
impl EncodedDevice for ScriptDevice {
    fn may_have_submitted(&self) -> bool { self.0.0.borrow().uncertain }
    fn submit(&mut self, burst: &Burst) -> Result<bool, String> {
        let mut s = self.0.0.borrow_mut(); s.attempts += 1;
        s.uncertain = false;
        match s.actions.pop_front().unwrap_or(ScriptAction::Accept) {
            ScriptAction::Busy => Ok(false),
            ScriptAction::Fail => Err("scripted device failure".into()),
            ScriptAction::FailUncertain => { s.uncertain = true; Err("scripted uncertain device failure".into()) },
            ScriptAction::AcceptThenFail => { s.uncertain = true; s.writes.push(burst.data.clone()); Err("scripted post-submit device failure".into()) },
            ScriptAction::Accept if s.padding != 0 => Ok(false),
            ScriptAction::Accept => { s.padding = (burst.data.len() / 4) as u32; s.writes.push(burst.data.clone()); Ok(true) },
        }
    }
    fn padding(&mut self) -> Result<u32, String> { Ok(self.0.0.borrow().padding) }
    fn pause(&mut self) -> Result<(), String> { self.0.0.borrow_mut().pauses += 1; Ok(()) }
    fn restart(&mut self) -> Result<(), String> { self.0.0.borrow_mut().restarts += 1; Ok(()) }
    fn flush(&mut self) -> Result<(), String> { let mut s=self.0.0.borrow_mut(); s.flushes += 1; s.padding=0; Ok(()) }
}
#[cfg(test)]
impl Drop for ScriptDevice { fn drop(&mut self) { self.0.0.borrow_mut().drops += 1; } }
#[cfg(test)]
impl EncodedSink {
    pub fn scripted(open_ok: bool, actions: Vec<ScriptAction>) -> (Self, ScriptController) {
        let controller = ScriptController::default();
        { let mut s=controller.0.borrow_mut(); s.open_ok=open_ok; s.actions=actions.into(); }
        let copy=controller.clone();
        let sink=Self::with_factory(Box::new(move |_, _| {
            { let mut s=copy.0.borrow_mut(); s.opens+=1; if !s.open_ok { return Err("scripted endpoint unavailable".into()); } }
            Ok(Box::new(ScriptDevice(copy.clone())))
        }));
        (sink,controller)
    }
}
#[cfg(test)]
mod batch_tests {
    use super::*;
    fn frame(code: u8) -> [u8; 10] { [0x0b,0x77,0,4,code<<4,88,0,0,0,0] }
    fn samples(code: u8) -> usize { [256,512,768,1536][code as usize] }
    fn stamp(i: usize, code: u8) -> i64 { ((i*samples(code)+24)/48) as i64 }
    fn pcm(code: u8, marker: f32) -> Vec<f32> { vec![marker; samples(code)*2] }
    fn group(code: u8) -> EncodedBatch {
        let mut b=Eac3Batcher::new(); let count=1536/samples(code);
        for i in 0..count {
            match b.push(stamp(i,code), &frame(code), pcm(code,i as f32)) {
                BatchPush::Pending => assert!(i+1<count),
                BatchPush::Ready(ready) => { assert_eq!(i+1,count); return ready; },
                BatchPush::Fallback{reason,..} => panic!("{reason}"),
            }
        }
        panic!("missing burst")
    }
    #[test]
    fn linked_sink_trace_preserves_partial_burst_retry_and_fault_boundaries() {
        let (mut sink, control)=EncodedSink::scripted(true,vec![ScriptAction::Busy,ScriptAction::Busy,ScriptAction::Accept,ScriptAction::FailUncertain]);
        let mut payload=Vec::new();
        for i in 0..5 {
            let mut packet=frame(0); packet[8]=20+i; packet[9]=40+i; payload.extend_from_slice(&packet);
            assert_eq!(sink.submit(None,Codec::Eac3,48000,&packet).unwrap(),256);
            assert_eq!(sink.queued_frames().unwrap(),256*(i as usize+1));
        }
        let mut ac3=vec![0;768]; ac3[0]=0x0b; ac3[1]=0x77; ac3[4]=0x14; ac3[5]=0x40;
        assert!(sink.submit(None,Codec::Ac3,48000,&ac3).unwrap_err().contains("incomplete group"));
        let mut last=frame(0); last[8]=25; last[9]=45; payload.extend_from_slice(&last);
        assert_eq!(sink.submit(None,Codec::Eac3,48000,&last).unwrap(),256);
        assert_eq!(sink.queued_frames().unwrap(),1536); assert!(control.writes().is_empty());
        assert_eq!(sink.queued_frames().unwrap(),1536);
        let mut expected=vec![0;24576]; expected[..8].copy_from_slice(&[0x72,0xf8,0x1f,0x4e,0x15,0,60,0]);
        for (i,pair) in payload.chunks_exact(2).enumerate() { expected[8+2*i]=pair[1]; expected[9+2*i]=pair[0]; }
        assert_eq!(control.writes(),vec![expected]);
        assert!(retryable(&sink.submit(None,Codec::Ac3,48000,&ac3).unwrap_err()));
        control.drain();
        let failed=sink.submit_frame_transactional(None,Codec::Ac3,48000,&ac3).unwrap_err();
        assert!(failed.may_have_submitted); assert!(sink.queued_frames().is_err());
        sink.flush().unwrap(); assert_eq!(sink.queued_frames().unwrap(),0);
        assert_eq!(sink.submit_frame_transactional(None,Codec::Ac3,48000,&ac3).unwrap(),1536);
        let writes=control.writes(); assert_eq!(writes.len(),2);
        let mut expected_ac3=vec![0;6144]; expected_ac3[..8].copy_from_slice(&[0x72,0xf8,0x1f,0x4e,1,0,0,24]);
        for (i,pair) in ac3.chunks_exact(2).enumerate() { expected_ac3[8+2*i]=pair[1]; expected_ac3[9+2*i]=pair[0]; }
        assert_eq!(writes[1],expected_ac3);
    }
    #[test]
    fn synthetic_batch_preserves_bytes_and_pcm_across_retry_and_eos() {
        let mut batcher=Eac3Batcher::new(); let mut input=Vec::new(); let mut ready=None;
        for i in 0..6 {
            let mut packet=frame(0); packet[8]=i as u8+10; packet[9]=i as u8+30; input.extend_from_slice(&packet);
            match batcher.push(stamp(i,0),&packet,pcm(0,i as f32)) {
                BatchPush::Pending => assert!(i<5), BatchPush::Ready(batch) => { assert_eq!(i,5); ready=Some(batch); },
                BatchPush::Fallback{reason,..} => panic!("{reason}"),
            }
        }
        let batch=ready.unwrap(); let mut expected=vec![0;24576];
        expected[..8].copy_from_slice(&[0x72,0xf8,0x1f,0x4e,0x15,0,60,0]);
        for (i,pair) in input.chunks_exact(2).enumerate() { expected[8+i*2]=pair[1]; expected[9+i*2]=pair[0]; }
        assert_eq!(batch.burst().as_bytes(),expected);
        let (mut sink,control)=EncodedSink::scripted(true,vec![ScriptAction::Busy,ScriptAction::Accept]);
        let rejected=batch.submit(&mut sink,None).unwrap_err(); assert!(retryable(&rejected.error));
        assert_eq!(rejected.batch.pcm_samples(),1536); assert_eq!(rejected.batch.submit(&mut sink,None).unwrap(),1536);
        assert_eq!(control.writes(),vec![expected]);
        assert!(matches!(batcher.push(100,&frame(0),pcm(0,9.0)),BatchPush::Pending));
        let eos=batcher.flush(); assert_eq!(eos.len(),1); assert_eq!(eos[0].samples,pcm(0,9.0)); assert!(batcher.flush().is_empty());
    }
    #[test]
    fn partial_flush_and_discontinuities_return_all_pcm_once() {
        let mut b=Eac3Batcher::new();
        assert!(matches!(b.push(100,&frame(0),pcm(0,1.0)),BatchPush::Pending));
        assert!(matches!(b.push(105,&frame(0),pcm(0,2.0)),BatchPush::Pending));
        let held=b.flush(); assert_eq!(held.len(),2); assert_eq!(held[0].timestamp_ms,100); assert_eq!(held[1].samples[0],2.0);
        assert!(b.flush().is_empty());
        assert!(matches!(b.push(500,&frame(0),pcm(0,3.0)),BatchPush::Pending));
        match b.push(525,&frame(0),pcm(0,4.0)) {
            BatchPush::Fallback{pcm, ..} => { assert_eq!(pcm.len(),2); assert_eq!(pcm[0].samples[0],3.0); assert_eq!(pcm[1].samples[0],4.0); },
            _ => panic!("timestamp discontinuity was not rejected"),
        }
        assert_eq!(b.held_frames(),0); assert!(b.flush().is_empty());
        assert!(matches!(b.push(0,&frame(0),pcm(0,5.0)),BatchPush::Pending));
        let mut dependent=frame(0); dependent[2]|=0x40;
        match b.push(5,&dependent,pcm(0,6.0)) { BatchPush::Fallback{pcm,..} => { assert_eq!(pcm.len(),2); assert_eq!(pcm[1].samples[0],6.0); }, _=>panic!() }
        assert!(b.flush().is_empty());
        assert!(matches!(b.push(0,&frame(0),pcm(0,7.0)),BatchPush::Pending));
        match b.push(5,&frame(1),pcm(1,8.0)) { BatchPush::Fallback{pcm,..} => assert_eq!(pcm.len(),2), _=>panic!() }
        match b.push(0,&frame(0),vec![9.0; 511]) { BatchPush::Fallback{pcm,..} => assert_eq!(pcm[0].samples.len(),511), _=>panic!() }
    }
    #[test]
    fn scripted_batch_retry_open_failure_and_device_failure_keep_pcm() {
        let ready=group(0); assert_eq!(ready.burst().samples(),1536);
        let bytes=ready.burst().as_bytes().to_vec();
        let (mut sink,controller)=EncodedSink::scripted(true,vec![ScriptAction::Busy,ScriptAction::Accept]);
        let error=ready.submit(&mut sink,None).unwrap_err();
        assert!(retryable(&error.error)); assert!(!error.may_have_submitted); assert_eq!(controller.opens(),1); assert!(controller.writes().is_empty());
        assert_eq!(error.batch.submit(&mut sink,None).unwrap(),1536);
        assert_eq!(controller.writes(),vec![bytes]); assert_eq!(sink.queued_frames().unwrap(),1536);
        sink.flush().unwrap(); drop(sink); assert_eq!(controller.flushes(),1); assert_eq!(controller.drops(),1);
        let (mut unsupported,c)=EncodedSink::scripted(false,vec![]);
        let failed=group(1).submit(&mut unsupported,None).unwrap_err();
        assert!(!retryable(&failed.error)); assert!(!failed.may_have_submitted); assert_eq!(failed.batch.into_pcm().len(),3); assert_eq!(c.opens(),1); assert!(c.writes().is_empty());
        let (mut broken,c)=EncodedSink::scripted(true,vec![ScriptAction::Fail]);
        let failed=group(2).submit(&mut broken,None).unwrap_err();
        assert!(!retryable(&failed.error)); assert!(!failed.may_have_submitted); assert_eq!(failed.batch.into_pcm().len(),2); assert!(c.writes().is_empty());
        assert!(broken.queued_frames().is_err()); broken.flush().unwrap();
    }
    #[test]
    fn batch_preflight_is_opt_in_and_requires_complete_uniform_groups() {
        let mut strict=Preflight::new(Codec::Eac3); assert!(!strict.push(&frame(0)));
        for code in 0..=3 {
            let count=1536/samples(code); let mut scan=Preflight::new_eac3_batches();
            for i in 0..count { assert!(scan.push(&frame(code))); if i+1<count { assert_eq!(scan.finish(),None); } }
            let done=scan.finish().unwrap(); assert_eq!(done.packets,count as u64); assert_eq!(done.total_samples,1536); assert_eq!(done.samples_per_burst,1536);
        }
        let mut scan=Preflight::new_eac3_batches(); assert!(scan.push(&frame(0))); assert!(!scan.push(&frame(1))); assert!(scan.finish().is_none());
    }
    #[test]
    fn ffmpeg_spdif_short_frame_sequences_match_every_byte() {
        // The prefix lets FFmpeg identify the stream from valid frames before
        // the mux-only fixtures. Changing numblkscod invalidates their CRCs.
        // No altered packet is decoded for playback or sent to a device.
        let prefix = tests::silence(Codec::Eac3, "48000");
        let n = tests::frame_size(Codec::Eac3, &prefix);
        assert_eq!(prefix.len() % n, 0);
        let skip = prefix.len() / n * 24576;
        for code in 0..=2u8 {
            let mut short = prefix[..n].to_vec();
            short[4] = (short[4] & 0xcf) | (code << 4);
            let input = short.repeat(2 * 1536 / samples(code));
            let all = [prefix.as_slice(), input.as_slice()].concat();
            let reference = tests::run_ffmpeg(&["-f","eac3","-i","pipe:0","-c:a","copy","-f","spdif","pipe:1"], Some(&all));
            assert_eq!(reference.len(), skip + 2 * 24576);
            let expected = &reference[skip..];
            let mut b=Eac3Batcher::new(); let mut actual=Vec::new(); let mut total=0usize; let mut count=0;
            for frame in input.chunks_exact(n) {
                let timestamp=((total+24)/48) as i64;
                match b.push(timestamp,frame,pcm(code,0.0)) {
                    BatchPush::Pending=>{},
                    BatchPush::Ready(batch)=>{ actual.extend_from_slice(batch.burst().as_bytes()); assert!(!batch.into_pcm().is_empty()); count+=1; },
                    BatchPush::Fallback{reason,..}=>panic!("{reason}"),
                }
                total+=samples(code);
            }
            assert_eq!(count,2); assert_eq!(actual,expected,"block code {code}"); assert!(b.flush().is_empty());
        }
    }
}

#[cfg(test)]
mod pairing_policy_tests {
    use super::*;
    #[test]
    fn pairing_is_exact_except_rational_rounding_and_row_is_once() {
        assert!(paired_frames(1536,48000,1536));
        assert!(!paired_frames(1536,48000,1535));
        assert!(paired_frames(1536,44100,1671));
        assert!(paired_frames(1536,44100,1672));
        assert!(!paired_frames(1536,44100,1655));
        assert!(pair_once(None,3)); assert!(!pair_once(Some(3),3)); assert!(pair_once(Some(3),4)); assert!(!pair_once(Some(4),3));
    }
}

#[cfg(test)]
mod gapless_tests {
    use super::*;
    fn frame(codec:Codec)->Vec<u8> {
        let raw=super::tests::silence(codec,"48000"); let n=super::tests::frame_size(codec,&raw); raw[..n].to_vec()
    }
    // Independent byte model of the MPC-BE 1.9.3 DeliverBitstream path for
    // AC3 bsmod=0, EAC3 and 512-sample DTS core. No audio device is involved.
    fn mpc_burst(codec:Codec, input:&[u8])->Vec<u8> {
        let (size,kind,units)=match codec {Codec::Ac3=>(6144,1,input.len()*8),Codec::Eac3=>(24576,0x15,input.len()),Codec::Dts=>(2048,0x0b,input.len()*8)};
        let mut out=vec![0;size];out[..8].copy_from_slice(&[0x72,0xf8,0x1f,0x4e,kind,0,units as u8,(units>>8) as u8]);
        for (i,pair) in input.chunks(2).enumerate() {if pair.len()==2 {out[8+2*i]=pair[1];out[9+2*i]=pair[0];}else{out[9+2*i]=pair[0];}}
        out
    }
    #[test]
    fn synthetic_bursts_match_mpc_supported_core_packing() {
        for codec in [Codec::Ac3,Codec::Eac3,Codec::Dts] {
            let packet=frame(codec); if codec==Codec::Ac3 {assert_eq!(packet[5]&7,0);}
            let mut packer=Packer::new(codec);let burst=packer.push(&packet).unwrap().unwrap();
            assert_eq!(burst.as_bytes(),mpc_burst(codec,&packet));
            let spec=burst_spec(codec,48000,burst.samples()).unwrap();
            assert_eq!(spec[0] as usize,burst.as_bytes().len());
            assert_eq!(unsafe{redux_iec61937_period((spec[0]/4) as u64,spec[1] as u64)},(burst.samples() as u64*10_000_000+47999)/48000);
        }
        let prefix=frame(Codec::Eac3);
        for (code,count) in [(0,6),(1,3),(2,2)] {
            let mut short=prefix.clone();short[4]=(short[4]&0xcf)|(code<<4);
            let mut packer=Packer::new(Codec::Eac3);let mut last=None;
            for _ in 0..count {last=packer.push(&short).unwrap();}
            let expected=mpc_burst(Codec::Eac3,&short.repeat(count));assert_eq!(last.unwrap().as_bytes(),expected);
        }
    }
    #[test]
    fn changed_format_waits_for_accepted_audio_before_opening_replacement() {
        let ac3=frame(Codec::Ac3);let dts=frame(Codec::Dts);
        let (mut sink,ctrl)=EncodedSink::scripted(true,vec![ScriptAction::Accept,ScriptAction::Accept]);
        assert_eq!(sink.submit_frame_transactional(Some("one"),Codec::Ac3,48000,&ac3).unwrap(),1536);
        assert_eq!(ctrl.writes().len(),1); assert_eq!(ctrl.opens(),1);
        let blocked=sink.submit_frame_transactional(Some("two"),Codec::Dts,48000,&dts).unwrap_err();
        assert!(retryable(&blocked.error));assert!(!blocked.may_have_submitted);
        assert_eq!(ctrl.opens(),1);assert_eq!(ctrl.drops(),0);assert_eq!(ctrl.writes().len(),1);
        ctrl.drain();assert_eq!(sink.submit_frame_transactional(Some("two"),Codec::Dts,48000,&dts).unwrap(),512);
        assert_eq!(ctrl.opens(),2);assert_eq!(ctrl.drops(),1);assert_eq!(ctrl.writes().len(),2);
    }
    #[test]
    fn long_44100_burst_sequence_carries_fractional_clock_without_drift() {
        let raw=super::tests::silence(Codec::Ac3,"44100");let n=super::tests::frame_size(Codec::Ac3,&raw);let packet=&raw[..n];
        let (mut sink,ctrl)=EncodedSink::scripted(true,vec![]);let mut total=0usize;
        for _ in 0..147 { total+=sink.submit_frame_transactional(None,Codec::Ac3,44100,packet).unwrap();ctrl.drain(); }
        assert_eq!(total,245760);assert_eq!(ctrl.writes().len(),147);assert_eq!(ctrl.opens(),1);assert_eq!(sink.queued_frames().unwrap(),0);
    }
    #[test]
    fn dts_burst_size_change_waits_and_reopens_without_loss() {
        let short=frame(Codec::Dts);let mut long=short.clone();long[5]=(long[5]&3)|0x7c;
        assert_eq!(inspect(Codec::Dts,&short),Some((48000,512)));assert_eq!(inspect(Codec::Dts,&long),Some((48000,1024)));
        let (mut sink,ctrl)=EncodedSink::scripted(true,vec![]);
        assert_eq!(sink.submit_frame_transactional(None,Codec::Dts,48000,&short).unwrap(),512);
        let blocked=sink.submit_frame_transactional(None,Codec::Dts,48000,&long).unwrap_err();
        assert!(retryable(&blocked.error));assert_eq!(ctrl.writes().len(),1);assert_eq!(ctrl.opens(),1);
        ctrl.drain();assert_eq!(sink.submit_frame_transactional(None,Codec::Dts,48000,&long).unwrap(),1024);
        assert_eq!(ctrl.writes().len(),2);assert_eq!(ctrl.opens(),2);assert_eq!(ctrl.drops(),1);
    }
    #[test]
    fn fractional_clock_survives_same_rate_endpoint_changes() {
        let raw=super::tests::silence(Codec::Ac3,"44100");let n=super::tests::frame_size(Codec::Ac3,&raw);let packet=&raw[..n];
        let (mut sink,ctrl)=EncodedSink::scripted(true,vec![]);let mut total=0usize;
        for i in 0..147 { let endpoint=if i%2==0 {"a"} else {"b"};total+=sink.submit_frame_transactional(Some(endpoint),Codec::Ac3,44100,packet).unwrap();ctrl.drain(); }
        assert_eq!(total,245760);assert_eq!(ctrl.writes().len(),147);assert_eq!(ctrl.opens(),147);
    }
    #[test]
    fn incomplete_group_format_switch_is_rejected_without_losing_it() {
        let mut short=frame(Codec::Eac3);short[4]&=0xcf;
        let ac3=frame(Codec::Ac3);let (mut sink,ctrl)=EncodedSink::scripted(true,vec![]);
        assert_eq!(sink.submit(None,Codec::Eac3,48000,&short).unwrap(),256);
        let error=sink.submit(None,Codec::Ac3,48000,&ac3).unwrap_err();
        assert!(!retryable(&error));assert_eq!(sink.queued_frames().unwrap(),256);assert_eq!(ctrl.opens(),1);assert!(ctrl.writes().is_empty());
        for _ in 0..5 {sink.submit(None,Codec::Eac3,48000,&short).unwrap();}
        assert_eq!(ctrl.writes().len(),1);assert_eq!(sink.queued_frames().unwrap(),1536);
    }
}
