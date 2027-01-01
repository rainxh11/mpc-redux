//! Bounded, explicitly opened 48 kHz stereo PCM16 waveOut queue.
/// Clock counters are in 48 kHz frames, and are reset only by creating Output.
/// `device_position` and `device_frequency` are the sink's raw clock units;
/// WASAPI qpc is in 100ns units, waveOut has no QPC or reported latency.
#[derive(Debug, Clone, Copy)]
pub struct ClockSnapshot {
    pub accepted_frames: u64, pub played_frames: u64, pub dropped_frames: u64,
    pub queued_frames: u64, pub discontinuities: u64,
    pub device_position: u64, pub device_frequency: u64,
    pub device_qpc_100ns: Option<u64>, pub stream_latency_100ns: Option<u64>,
}

/// An unacknowledged device write must never be replayed on another endpoint.
#[derive(Debug, PartialEq, Eq)]
pub enum WriteError {
    Rejected(String),
    Unconfirmed,
}

#[cfg(windows)]
mod platform {
    use std::{collections::VecDeque, ffi::c_void, mem::size_of, ptr};
    type Handle = *mut c_void;
    const MAPPER: u32 = u32::MAX;
    const DONE: u32 = 1;
    const MAX_FRAMES: usize = 12_000; // 250 ms at 48 kHz
    #[repr(C)]
    struct Format { tag: u16, channels: u16, rate: u32, avg: u32, align: u16, bits: u16, extra: u16 }
    #[repr(C)]
    struct Header { data: *mut u8, length: u32, recorded: u32, user: usize, flags: u32, loops: u32, next: *mut Header, reserved: usize }
    #[link(name = "winmm")]
    unsafe extern "system" {
        fn waveOutOpen(out: *mut Handle, device: u32, format: *const Format, callback: usize, instance: usize, flags: u32) -> u32;
        fn waveOutPrepareHeader(handle: Handle, header: *mut Header, size: u32) -> u32;
        fn waveOutUnprepareHeader(handle: Handle, header: *mut Header, size: u32) -> u32;
        fn waveOutWrite(handle: Handle, header: *mut Header, size: u32) -> u32;
        fn waveOutReset(handle: Handle) -> u32;
        fn waveOutPause(handle: Handle) -> u32;
        fn waveOutRestart(handle: Handle) -> u32;
        fn waveOutClose(handle: Handle) -> u32;
        fn waveOutGetNumDevs() -> u32;
        fn waveOutGetPosition(handle: Handle, time: *mut MmTime, size: u32) -> u32;
    }
    #[repr(C)]
    struct MmTime { kind: u32, value: [u8; 8] }
    unsafe extern "C" {
        fn redux_endpoints_admit(queued: u64, incoming: u64, capacity: u64) -> u32;
        fn redux_pcm_renderer_wave_position(clock: *mut u64, len: usize, raw: u32, submitted: u64) -> u64;
    }
    fn checked(code: u32, operation: &str) -> Result<(), String> { if code == 0 { Ok(()) } else { Err(format!("{operation} failed: waveOut error {code}")) } }
    struct Buffer { header: Box<Header>, _samples: Box<[i16]> }
    pub struct WaveOutput { handle: Handle, queue: VecDeque<Buffer>, frames: usize, submitted: u64, clock: [u64; 2] }
    impl WaveOutput {
        pub fn device_count() -> u32 { unsafe { waveOutGetNumDevs() } }
        pub fn open(device_id: Option<u32>) -> Result<Self, String> {
            let fmt = Format { tag: 1, channels: 2, rate: 48_000, avg: 192_000, align: 4, bits: 16, extra: 0 };
            let mut handle = ptr::null_mut();
            checked(unsafe { waveOutOpen(&mut handle, device_id.unwrap_or(MAPPER), &fmt, 0, 0, 0) }, "waveOutOpen")?;
            Ok(Self { handle, queue: VecDeque::new(), frames: 0, submitted: 0, clock: [0; 2] })
        }
        fn reap(&mut self) -> Result<(), String> {
            while self.queue.front().is_some_and(|b| unsafe { ptr::addr_of!(b.header.flags).read_volatile() } & DONE != 0) {
                let b = self.queue.front_mut().unwrap();
                checked(unsafe { waveOutUnprepareHeader(self.handle, &mut *b.header, size_of::<Header>() as u32) }, "waveOutUnprepareHeader")?;
                self.frames -= b._samples.len() / 2;
                self.queue.pop_front();
            }
            Ok(())
        }
        /// Returns an error when the bounded queue is full; retry after playback advances.
        pub fn write(&mut self, samples: &[i16]) -> Result<(), String> {
            if samples.len() % 2 != 0 { return Err("stereo PCM requires an even sample count".into()); }
            self.reap()?;
            if samples.is_empty() { return Ok(()); }
            if unsafe { redux_endpoints_admit(self.frames as u64, (samples.len()/2) as u64, MAX_FRAMES as u64) } == 0 { return Err("audio output queue is full".into()); }
            let mut data: Box<[i16]> = samples.into();
            let mut header = Box::new(Header { data: data.as_mut_ptr().cast(), length: (data.len() * 2) as u32, recorded: 0, user: 0, flags: 0, loops: 0, next: ptr::null_mut(), reserved: 0 });
            let size = size_of::<Header>() as u32;
            checked(unsafe { waveOutPrepareHeader(self.handle, &mut *header, size) }, "waveOutPrepareHeader")?;
            let result = unsafe { waveOutWrite(self.handle, &mut *header, size) };
            if result != 0 {
                if unsafe { waveOutUnprepareHeader(self.handle, &mut *header, size) } != 0 { std::mem::forget(header); std::mem::forget(data); }
                return checked(result, "waveOutWrite");
            }
            self.frames += samples.len() / 2;
            self.submitted += (samples.len() / 2) as u64;
            self.queue.push_back(Buffer { header, _samples: data });
            Ok(())
        }
        pub fn position(&mut self) -> Result<u64, String> {
            let mut t = MmTime { kind: 2, value: [0; 8] }; // TIME_SAMPLES
            checked(unsafe { waveOutGetPosition(self.handle, &mut t, size_of::<MmTime>() as u32) }, "waveOutGetPosition")?;
            if t.kind != 2 { return Err("waveOut did not report sample-frame position".into()); }
            let raw = u32::from_ne_bytes(t.value[..4].try_into().unwrap());
            Ok(unsafe { redux_pcm_renderer_wave_position(self.clock.as_mut_ptr(), self.clock.len(), raw, self.submitted) })
        }
        pub fn queued_frames(&mut self) -> Result<usize, String> {
            self.reap()?;
            Ok(self.submitted.saturating_sub(self.position()?) as usize)
        }
        pub fn pause(&mut self) -> Result<(), String> { checked(unsafe { waveOutPause(self.handle) }, "waveOutPause") }
        pub fn restart(&mut self) -> Result<(), String> { checked(unsafe { waveOutRestart(self.handle) }, "waveOutRestart") }
        pub fn flush(&mut self) -> Result<(), String> { checked(unsafe { waveOutReset(self.handle) }, "waveOutReset")?; self.reap()?; self.submitted = 0; self.clock = [0; 2]; Ok(()) }
    }
    impl Drop for WaveOutput {
        fn drop(&mut self) {
            // Preserve buffers and the device handle if the driver refuses to release them.
            if self.flush().is_err() || !self.queue.is_empty() {
                for b in self.queue.drain(..) { std::mem::forget(b); }
                return;
            }
            unsafe { waveOutClose(self.handle); }
        }
    }
}
#[cfg(not(windows))]
pub struct Output;
#[cfg(not(windows))]
impl Output {
    pub fn device_count() -> u32 { 0 }
    pub fn open(_: Option<u32>) -> Result<Self, String> { Err("waveOut is only available on Windows".into()) }
    pub fn write(&mut self, _: &[i16]) -> Result<(), WriteError> { Err(WriteError::Rejected("waveOut is only available on Windows".into())) }
    pub fn queued_frames(&mut self) -> Result<usize, String> { Err("waveOut is only available on Windows".into()) }
    pub fn pause(&mut self) -> Result<(), String> { Err("waveOut is only available on Windows".into()) }
    pub fn restart(&mut self) -> Result<(), String> { Err("waveOut is only available on Windows".into()) }
    pub fn flush(&mut self) -> Result<(), String> { Err("waveOut is only available on Windows".into()) }
    pub fn clock(&mut self) -> Result<ClockSnapshot, String> { Err("audio output is only available on Windows".into()) }
}





#[cfg(windows)]
mod wasapi {
    use super::{platform::WaveOutput, ClockSnapshot, WriteError};
    use std::{collections::VecDeque, ffi::c_void, sync::{Arc, mpsc}, thread};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateEventW(attributes: *mut c_void, manual: i32, initial: i32, name: *const u16) -> *mut c_void;
        fn SetEvent(handle: *mut c_void) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
        fn WaitForMultipleObjects(count: u32, handles: *const *mut c_void, all: i32, timeout: u32) -> u32;
    }
    // Kernel events are process handles and may be signalled/waited across threads.
    struct Event(usize);
    impl Event {
        fn new() -> Result<Self, String> {
            let h = unsafe { CreateEventW(std::ptr::null_mut(), 0, 0, std::ptr::null()) };
            if h.is_null() { Err(format!("CreateEventW: {}", std::io::Error::last_os_error())) } else { Ok(Self(h as usize)) }
        }
        fn signal(&self) { unsafe { SetEvent(self.0 as *mut c_void); } }
    }
    impl Drop for Event { fn drop(&mut self) { unsafe { CloseHandle(self.0 as *mut c_void); } } }
    use windows::{core::GUID, Win32::{Media::Audio::{IAudioClient, IAudioRenderClient, IAudioClock, WAVEFORMATEX, WAVEFORMATEXTENSIBLE, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY}, System::Com::{CLSCTX_ALL, CoTaskMemFree}}};
    unsafe extern "C" {
        fn redux_endpoints_retry_io(attempt: u32) -> u32;
        fn redux_endpoints_admit(queued: u64, incoming: u64, capacity: u64) -> u32;
        fn redux_endpoints_fallback(follows_default: u32, existing_wave: u32, selection_changed: u32) -> u32;
        fn redux_endpoints_format_valid(rate: u32, channels: u32, bits: u32) -> u32;
        fn redux_pcm_renderer_step(state: *mut u64, len: usize, event: u32, a: u64, b: u64, c: u64) -> u64;
        fn redux_pcm_mix_format_valid(rate: u32, channels: u32, bits: u32, valid: u32, kind: u32, mask: u32, align: u32, avg: u32) -> u32;
        fn redux_pcm_mix_convert(src: *const u8, src_len: usize, dst: *mut u8, dst_len: usize, channels: u32, bits: u32, valid: u32, kind: u32, mask: u32) -> u32;
    }
    const MAX_FRAMES: usize = 12_000;
    fn step(state: &mut [u64; 7], event: u32, a: u64, b: u64, c: u64) -> u64 {
        unsafe { redux_pcm_renderer_step(state.as_mut_ptr(), state.len(), event, a, b, c) }
    }
    // The operation marks failures after ReleaseBuffer was attempted as
    // uncertain. Those frames cannot safely be replayed on another endpoint.
    fn submit_pending(queue: &mut VecDeque<i16>, frames: usize,
        operation: impl FnOnce(&[i16]) -> Result<(), (String, bool)>) -> Result<(), (String, usize)> {
        let result = operation(&queue.make_contiguous()[..frames * 2]);
        match result {
            Ok(()) => { queue.drain(..frames * 2); Ok(()) },
            Err((error, true)) => { queue.drain(..frames * 2); Err((error, frames)) },
            Err((error, false)) => Err((error, 0)),
        }
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct PcmFormat { channels: u32, bits: u32, valid: u32, kind: u32, mask: u32, align: u32 }
    impl PcmFormat {
        fn stereo16() -> Self { Self { channels: 2, bits: 16, valid: 16, kind: 1, mask: 3, align: 4 } }
        // The pointer is supplied by GetMixFormat or a synthetic test and must
        // point to at least WAVEFORMATEX + its declared extension.
        unsafe fn from_wave(ptr: *const WAVEFORMATEX) -> Result<Self, String> {
            if ptr.is_null() { return Err("WASAPI returned a null mix format".into()); }
            let base = unsafe { ptr.read_unaligned() };
            let (kind, valid, mask) = match base.wFormatTag {
                1 | 3 => (base.wFormatTag as u32, base.wBitsPerSample as u32, 0),
                0xfffe if base.cbSize >= 22 => {
                    let ext = unsafe { ptr.cast::<WAVEFORMATEXTENSIBLE>().read_unaligned() };
                    if ext.dwChannelMask == 0 { return Err("unspecified WASAPI speaker layout".into()); }
                    let guid = ext.SubFormat;
                    let kind = if guid == GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71) { 1 }
                        else if guid == GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71) { 3 }
                        else { return Err("unsupported WASAPI mix subtype".into()); };
                    (kind, unsafe { ext.Samples.wValidBitsPerSample } as u32, ext.dwChannelMask)
                },
                _ => return Err("unsupported WASAPI mix format".into()),
            };
            let result = Self { channels: base.nChannels as u32, bits: base.wBitsPerSample as u32,
                valid, kind, mask, align: base.nBlockAlign as u32 };
            if unsafe { redux_pcm_mix_format_valid(base.nSamplesPerSec, result.channels, result.bits, result.valid,
                result.kind, result.mask, result.align, base.nAvgBytesPerSec) } != 1 {
                return Err("unsupported WASAPI mix layout or sample rate".into());
            }
            Ok(result)
        }
        unsafe fn convert(&self, samples: &[i16], dst: *mut u8, frames: usize) -> bool {
            let Some(bytes) = frames.checked_mul(self.align as usize) else { return false; };
            samples.len() == frames * 2 && unsafe { redux_pcm_mix_convert(samples.as_ptr().cast(), samples.len() * 2,
                dst, bytes, self.channels, self.bits, self.valid, self.kind, self.mask) == 1 }
        }
    }
    struct MixAllocation(*mut WAVEFORMATEX);
    impl Drop for MixAllocation { fn drop(&mut self) { unsafe { CoTaskMemFree(Some(self.0.cast())); } } }
    struct Stream { render: IAudioRenderClient, clock: IAudioClock, client: IAudioClient, capacity: u32, id: String, event: Option<Event>, format: PcmFormat }
    impl Stream {
        fn open(selection: &str) -> Result<Self, String> {
            // A fresh client is required after a failed Initialize/SetEventHandle.
            Self::open_mode(selection, true).or_else(|_| Self::open_mode(selection, false))
        }
        fn open_mode(selection: &str, event_mode: bool) -> Result<Self, String> {
            unsafe {
                let e = crate::endpoints::enumerator()?;
                let d = crate::endpoints::get(&e, selection)?;
                let id = crate::endpoints::id(&d)?;
                let mut client: IAudioClient = d.Activate(CLSCTX_ALL, None).map_err(|e| e.to_string())?;
                let fmt = WAVEFORMATEX { wFormatTag: 1, nChannels: 2, nSamplesPerSec: 48_000, nAvgBytesPerSec: 192_000, nBlockAlign: 4, wBitsPerSample: 16, cbSize: 0 };
                let event = if event_mode { Some(Event::new()?) } else { None };
                let event_flag = if event_mode { AUDCLNT_STREAMFLAGS_EVENTCALLBACK } else { 0 };
                let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY | event_flag;
                let format = if client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 1_000_000, 0, &fmt, None).is_ok() {
                    PcmFormat::stereo16()
                } else {
                    // Initialize failure consumes the client; negotiate on a fresh activation.
                    client = d.Activate(CLSCTX_ALL, None).map_err(|e| e.to_string())?;
                    let mix = MixAllocation(client.GetMixFormat().map_err(|e| format!("WASAPI GetMixFormat: {e}"))?);
                    let format = PcmFormat::from_wave(mix.0)?;
                    let mut closest: *mut WAVEFORMATEX = std::ptr::null_mut();
                    let support = client.IsFormatSupported(AUDCLNT_SHAREMODE_SHARED, mix.0, Some(&mut closest));
                    if !closest.is_null() { CoTaskMemFree(Some(closest.cast())); }
                    if support.0 != 0 { return Err(format!("WASAPI mix format unsupported: {support:?}")); }
                    client.Initialize(AUDCLNT_SHAREMODE_SHARED, event_flag, 1_000_000, 0, mix.0, None)
                        .map_err(|e| format!("WASAPI mix Initialize: {e}"))?;
                    format
                };
                if let Some(event) = &event { client.SetEventHandle(windows::Win32::Foundation::HANDLE(event.0 as *mut c_void)).map_err(|e| format!("WASAPI SetEventHandle: {e}"))?; }
                let capacity = client.GetBufferSize().map_err(|e| e.to_string())?;
                let render = client.GetService().map_err(|e| e.to_string())?;
                let clock = client.GetService().map_err(|e| e.to_string())?;
                Ok(Self { render, clock, client, capacity, id, event, format })
            }
        }
        fn padding(&self) -> Result<usize, String> { unsafe { self.client.GetCurrentPadding().map(|n| n as usize).map_err(|e| format!("WASAPI padding: {e}")) } }
        fn pump(&mut self, queue: &mut VecDeque<i16>, state: &mut [u64; 7]) -> Result<(), String> {
            let padding = self.padding()?;
            let count = step(state, 8, self.capacity as u64, padding as u64, (queue.len()/2) as u64)
                .checked_sub(1).ok_or("invalid audio pump state")? as usize;
            if count == 0 { return Ok(()); }
            let result = submit_pending(queue, count, |samples| unsafe {
                let ptr = self.render.GetBuffer(count as u32)
                    .map_err(|e| (format!("WASAPI GetBuffer: {e}"), false))?;
                if ptr.is_null() {
                    let _ = self.render.ReleaseBuffer(0, 0);
                    return Err(("WASAPI GetBuffer returned null".into(), false));
                }
                if !self.format.convert(samples, ptr, count) {
                    let _ = self.render.ReleaseBuffer(0, 0);
                    return Err(("invalid audio sample buffer".into(), false));
                }
                self.render.ReleaseBuffer(count as u32, 0)
                    .map_err(|e| (format!("WASAPI ReleaseBuffer: {e}"), true))
            });
            if let Err((error, uncertain)) = result {
                if uncertain != 0 && step(state, 10, uncertain as u64, 0, 0) != 1 {
                    return Err("audio clock uncertainty accounting failed".into());
                }
                return Err(error);
            }
            Ok(())
        }
    }
    impl Drop for Stream { fn drop(&mut self) { unsafe { let _ = self.client.Stop(); } } }
    enum Backend { Wasapi(Stream), Wave(WaveOutput) }
    struct Sink { clock_state: [u64; 7], backend: Option<Backend>, apartment: Option<crate::endpoints::Apartment>, selection: String, queue: VecDeque<i16>, legacy_device: Option<u32> }
    impl Sink {
        pub fn device_count() -> u32 { WaveOutput::device_count() }
        #[cfg(test)] pub fn actual_endpoint(&self) -> Option<&str> { match self.backend.as_ref() { Some(Backend::Wasapi(s)) => Some(&s.id), _ => None } }
        pub fn open(device_id: Option<u32>) -> Result<Self, String> {
            if unsafe { redux_endpoints_format_valid(48_000, 2, 16) } != 1 { return Err("unsupported audio output format".into()); }
            let selection = crate::endpoints::selected();
            let apartment = match crate::endpoints::Apartment::new() {
                Ok(a) => Some(a),
                Err(e) if device_id.is_some() || selection.is_empty() => {
                    let backend = Backend::Wave(WaveOutput::open(device_id).map_err(|wave| format!("{e}; {wave}"))?);
                    return Ok(Self { clock_state: [0; 7], backend: Some(backend), apartment: None, selection, queue: VecDeque::new(), legacy_device: device_id });
                },
                Err(e) => return Err(e),
            };
            let backend = if device_id.is_some() { Backend::Wave(WaveOutput::open(device_id)?) } else {
                match Stream::open(&selection).and_then(|s| { unsafe { s.client.Start().map_err(|e| e.to_string())?; } Ok(s) }) {
                    Ok(s) => Backend::Wasapi(s),
                    Err(_) if selection.is_empty() => Backend::Wave(WaveOutput::open(None)?),
                    Err(e) => return Err(e),
                }
            };
            Ok(Self { clock_state: [0; 7], backend: Some(backend), apartment, selection, queue: VecDeque::new(), legacy_device: device_id })
        }
        fn refresh(&mut self) -> Result<(), String> {
            if self.legacy_device.is_some() { return Ok(()); }
            let wanted = crate::endpoints::selected();
            if self.apartment.is_none() {
                match crate::endpoints::Apartment::new() {
                    Ok(apartment) => self.apartment = Some(apartment),
                    Err(_) if wanted.is_empty() && matches!(self.backend, Some(Backend::Wave(_))) => return Ok(()),
                    Err(error) => return Err(error),
                }
            }
            let changed = wanted != self.selection;
            let current = match self.backend.as_ref() { Some(Backend::Wasapi(s)) => Some(s.id.as_str()), _ => None };
            let actual = if wanted.is_empty() { crate::endpoints::enumerator().and_then(|e| crate::endpoints::get(&e, "")).and_then(|d| crate::endpoints::id(&d)).ok() } else { None };
            let default_state = match actual.as_deref() { None => 0, Some(id) if current.is_some_and(|old| old != id) => 2, Some(_) => 1 };
            let invalidated = if self.clock_state[5] != 0 { false } else {
                match self.backend.as_ref() { Some(Backend::Wasapi(s)) => s.padding().is_err(), _ => wanted.is_empty() && actual.is_some() }
            };
            let action = step(&mut self.clock_state, 4, changed as u64, default_state as u64, u64::from(wanted.is_empty()) | (u64::from(invalidated) << 1)).saturating_sub(1);
            if action == 2 { return Err("default render endpoint unavailable".into()); }
            if action == 1 {
                // A failed device may no longer provide padding; in that case the
                // unobserved tail is conservatively counted as dropped.
                let _ = self.observe(false);
                let replacement = match Stream::open(&wanted).and_then(|stream| {
                    if self.clock_state[6] == 0 { unsafe { stream.client.Start().map_err(|e| e.to_string())?; } }
                    Ok(stream)
                }) {
                    Ok(stream) => Backend::Wasapi(stream),
                    Err(e) => match unsafe { redux_endpoints_fallback(wanted.is_empty().into(), matches!(self.backend, Some(Backend::Wave(_))).into(), changed.into()) } {
                        2 => return Ok(()),
                        1 => {
                            let mut wave = WaveOutput::open(None)?;
                            if self.clock_state[6] != 0 { wave.pause()?; }
                            Backend::Wave(wave)
                        },
                        _ => return Err(e),
                    },
                };
                let retained = (self.queue.len() / 2) as u64;
                if step(&mut self.clock_state, 3, retained, 0, 0) != 1 { return Err("audio clock discontinuity failed".into()); }
                self.backend = Some(replacement); self.selection = wanted;
            }
            Ok(())
        }
        pub fn write(&mut self, samples: &[i16]) -> Result<(), String> {
            if samples.len() % 2 != 0 { return Err("stereo PCM requires an even sample count".into()); }
            let _ = self.queued_frames()?;
            let mut next = self.clock_state;
            let limit = if matches!(self.backend, Some(Backend::Wasapi(_))) { MAX_FRAMES as u64 } else { u64::MAX };
            match step(&mut next, 1, (samples.len()/2) as u64, limit, 0) {
                1 => {},
                2 => return Err("audio output queue is full".into()),
                _ => return Err("audio clock overflow".into()),
            }
            match self.backend.as_mut().unwrap() {
                Backend::Wave(w) => w.write(samples)?,
                Backend::Wasapi(_s) => {
                    self.queue.extend(samples);
                }
            }
            self.clock_state = next;
            // Once accepted, keep pending data on a sink failure; the worker
            // retries after wakeup and the caller must not enqueue it twice.
            if self.observe(true).is_err() { step(&mut self.clock_state, 5, 0, 0, 0); }
            Ok(())
        }
        fn observe(&mut self, pump: bool) -> Result<usize, String> {
            let queued = match self.backend.as_mut().unwrap() {
                Backend::Wave(w) => {
                    if pump && !self.queue.is_empty() {
                        let samples: Vec<i16> = self.queue.iter().copied().collect();
                        w.write(&samples)?;
                        self.queue.clear();
                    }
                    w.queued_frames()? + self.queue.len()/2
                },
                Backend::Wasapi(s) => { if pump { s.pump(&mut self.queue, &mut self.clock_state)?; } s.padding()? + self.queue.len()/2 },
            };
            if step(&mut self.clock_state, 2, queued as u64, 0, 0) != 1 { return Err("audio clock observed inconsistent queue".into()); }
            Ok(queued)
        }
        pub fn queued_frames(&mut self) -> Result<usize, String> {
            self.refresh()?;
            match self.observe(true) {
                Ok(frames) => Ok(frames),
                Err(first) => {
                    step(&mut self.clock_state, 5, 0, 0, 0);
                    if unsafe { redux_endpoints_retry_io(0) } == 0 { return Err(first); }
                    self.refresh()?;
                    self.observe(true)
                },
            }
        }
        fn stop_sink(&mut self) -> Result<(), String> {
            match self.backend.as_mut().unwrap() { Backend::Wave(w) => w.pause(), Backend::Wasapi(s) => unsafe { s.client.Stop().map_err(|e| e.to_string()) } }
        }
        fn start_sink(&mut self) -> Result<(), String> {
            match self.backend.as_mut().unwrap() { Backend::Wave(w) => w.restart(), Backend::Wasapi(s) => unsafe { s.client.Start().map_err(|e| e.to_string()) } }
        }
        pub fn pause(&mut self) -> Result<(), String> {
            let _ = self.queued_frames()?;
            if let Err(first) = self.stop_sink() {
                step(&mut self.clock_state, 5, 0, 0, 0);
                if unsafe { redux_endpoints_retry_io(0) } == 0 { return Err(first); }
                self.refresh()?;
                self.stop_sink()?;
            }
            step(&mut self.clock_state, 6, 0, 0, 0); Ok(())
        }
        pub fn restart(&mut self) -> Result<(), String> {
            self.refresh()?;
            if let Err(first) = self.start_sink() {
                step(&mut self.clock_state, 5, 0, 0, 0);
                if unsafe { redux_endpoints_retry_io(0) } == 0 { return Err(first); }
                self.refresh()?;
                self.start_sink()?;
            }
            step(&mut self.clock_state, 7, 0, 0, 0); Ok(())
        }
        pub fn flush(&mut self) -> Result<(), String> {
            let _ = self.refresh();
            let _ = self.observe(false);
            let restart_error = match self.backend.as_mut().unwrap() {
                Backend::Wave(w) => { w.flush()?; None },
                Backend::Wasapi(s) => unsafe {
                    s.client.Stop().map_err(|e| e.to_string())?;
                    s.client.Reset().map_err(|e| e.to_string())?;
                    if self.clock_state[6] == 0 { s.client.Start().err().map(|e| e.to_string()) } else { None }
                },
            };
            self.queue.clear();
            if step(&mut self.clock_state, 11, 0, 0, 0) != 1 { return Err("audio clock discontinuity failed".into()); }
            if let Some(error) = restart_error { return Err(error); }
            Ok(())
        }
        pub fn clock(&mut self) -> Result<ClockSnapshot, String> {
            self.queued_frames()?;
            let (position, frequency, qpc, latency) = match self.backend.as_mut().unwrap() {
                Backend::Wave(w) => (w.position()?, 48_000, None, None),
                Backend::Wasapi(s) => unsafe {
                    let mut pos = 0; let mut qpc = 0;
                    s.clock.GetPosition(&mut pos, Some(&mut qpc)).map_err(|e| format!("WASAPI clock: {e}"))?;
                    let freq = s.clock.GetFrequency().map_err(|e| format!("WASAPI clock frequency: {e}"))?;
                    let latency = s.client.GetStreamLatency().map_err(|e| format!("WASAPI latency: {e}"))?;
                    (pos, freq, Some(qpc), u64::try_from(latency).ok())
                },
            };
            let s = self.clock_state;
            Ok(ClockSnapshot { accepted_frames: s[0], played_frames: s[1], dropped_frames: s[2], queued_frames: s[3], discontinuities: s[4], device_position: position, device_frequency: frequency, device_qpc_100ns: qpc, stream_latency_100ns: latency })
        }
    }
    impl Drop for Sink { fn drop(&mut self) { self.backend.take(); self.apartment.take(); } }

    enum Command {
        Write(Vec<i16>, mpsc::SyncSender<Result<(), String>>),
        Queued(mpsc::SyncSender<Result<usize, String>>),
        Pause(mpsc::SyncSender<Result<(), String>>),
        Restart(mpsc::SyncSender<Result<(), String>>),
        Flush(mpsc::SyncSender<Result<(), String>>),
        Clock(mpsc::SyncSender<Result<ClockSnapshot, String>>),
        #[cfg(test)] Endpoint(mpsc::SyncSender<Option<String>>),
        #[cfg(test)] EventMode(mpsc::SyncSender<bool>),
        #[cfg(test)] Events(mpsc::SyncSender<u64>),
        #[cfg(test)] Capacity(mpsc::SyncSender<usize>),
        Quit,
    }
    pub struct Output { commands: mpsc::Sender<Command>, wake: Arc<Event> }
    impl Output {
        pub fn device_count() -> u32 { Sink::device_count() }
        pub fn open(device_id: Option<u32>) -> Result<Self, String> {
            let wake = Arc::new(Event::new()?);
            let worker_wake = wake.clone();
            let (commands, input) = mpsc::channel();
            let (ready_tx, ready_rx) = mpsc::sync_channel(1);
            thread::Builder::new().name("blood-audio-output".into()).spawn(move || {
                let mut sink = match Sink::open(device_id) {
                    Ok(s) => { let _ = ready_tx.send(Ok(())); s },
                    Err(e) => { let _ = ready_tx.send(Err(e)); return; },
                };
                #[cfg(test)] let mut events = 0u64;
                let mut next_check = std::time::Instant::now();
                loop {
                    while let Ok(command) = input.try_recv() {
                        match command {
                            Command::Write(v, r) => { let _ = r.send(sink.write(&v)); },
                            Command::Queued(r) => { let _ = r.send(sink.queued_frames()); },
                            Command::Pause(r) => { let _ = r.send(sink.pause()); },
                            Command::Restart(r) => { let _ = r.send(sink.restart()); },
                            Command::Flush(r) => { let _ = r.send(sink.flush()); },
                            Command::Clock(r) => { let _ = r.send(sink.clock()); },
                            #[cfg(test)] Command::Endpoint(r) => { let _ = r.send(sink.actual_endpoint().map(str::to_owned)); },
                            #[cfg(test)] Command::EventMode(r) => { let _ = r.send(matches!(sink.backend.as_ref(), Some(Backend::Wasapi(s)) if s.event.is_some())); },
                            #[cfg(test)] Command::Events(r) => { let _ = r.send(events); },
                            #[cfg(test)] Command::Capacity(r) => { let _ = r.send(match sink.backend.as_ref() { Some(Backend::Wasapi(s)) => s.capacity as usize, _ => 0 }); },
                            Command::Quit => return,
                        }
                    }
                    // Device discovery is periodic, while actual queued samples
                    // are pumped on audio events. Recovery is bounded by the
                    // Blood-selected retry interval when a device is absent.
                    let now = std::time::Instant::now();
                    let has_event = matches!(sink.backend.as_ref(), Some(Backend::Wasapi(s)) if s.event.is_some());
                    let mode = if sink.clock_state[5] != 0 { 2 } else if has_event { 1 } else { 0 };
                    let interval = std::time::Duration::from_millis(step(&mut sink.clock_state, 9, mode, 0, 0));
                    next_check = next_check.min(now + interval);
                    if now >= next_check {
                        if sink.queued_frames().is_err() { step(&mut sink.clock_state, 5, 0, 0, 0); }
                        next_check = std::time::Instant::now() + interval;
                    } else if sink.clock_state[5] == 0 && sink.observe(true).is_err() {
                        step(&mut sink.clock_state, 5, 0, 0, 0);
                        next_check = std::time::Instant::now();
                    }
                    let audio = if sink.clock_state[5] != 0 { None } else { match sink.backend.as_ref() { Some(Backend::Wasapi(s)) => s.event.as_ref().map(|e| e.0), _ => None } };
                    let mut handles = [worker_wake.0 as *mut c_void, std::ptr::null_mut()];
                    let count = if let Some(event) = audio { handles[1] = event as *mut c_void; 2 } else { 1 };
                    let timeout = next_check.saturating_duration_since(std::time::Instant::now()).as_millis().min(u32::MAX as u128) as u32;
                    let result = unsafe { WaitForMultipleObjects(count, handles.as_ptr(), 0, timeout) };
                    #[cfg(test)] if count == 2 && result == 1 { events += 1; }
                    if result == u32::MAX { thread::sleep(interval); }
                }
            }).map_err(|e| format!("audio worker: {e}"))?;
            ready_rx.recv().map_err(|_| "audio worker exited during open".to_string())??;
            Ok(Self { commands, wake })
        }
        fn call<T>(&self, make: impl FnOnce(mpsc::SyncSender<T>) -> Command) -> Result<T, String> {
            let (reply, response) = mpsc::sync_channel(1);
            self.commands.send(make(reply)).map_err(|_| "audio worker stopped".to_string())?;
            self.wake.signal();
            response.recv().map_err(|_| "audio worker stopped".to_string())
        }
        pub fn write(&mut self, samples: &[i16]) -> Result<(), WriteError> {
            if samples.len() % 2 != 0 {
                return Err(WriteError::Rejected("stereo PCM requires an even sample count".into()));
            }
            if unsafe { redux_endpoints_admit(0, (samples.len()/2) as u64, MAX_FRAMES as u64) } == 0 {
                return Err(WriteError::Rejected("audio output queue is full".into()));
            }
            let (reply, response) = mpsc::sync_channel(1);
            self.commands.send(Command::Write(samples.to_vec(), reply))
                .map_err(|_| WriteError::Rejected("audio worker stopped before write".into()))?;
            self.wake.signal();
            // Sink::write only returns Err before acceptance. Losing the reply
            // after sending the command leaves ownership indeterminate.
            response.recv().map_err(|_| WriteError::Unconfirmed)?.map_err(WriteError::Rejected)
        }
        pub fn queued_frames(&mut self) -> Result<usize, String> { self.call(Command::Queued)? }
        pub fn pause(&mut self) -> Result<(), String> { self.call(Command::Pause)? }
        pub fn restart(&mut self) -> Result<(), String> { self.call(Command::Restart)? }
        pub fn flush(&mut self) -> Result<(), String> { self.call(Command::Flush)? }
        pub fn clock(&mut self) -> Result<ClockSnapshot, String> { self.call(Command::Clock)? }
        #[cfg(test)] pub fn actual_endpoint(&self) -> Option<String> { self.call(Command::Endpoint).ok().flatten() }
        #[cfg(test)] pub fn event_mode(&self) -> bool { self.call(Command::EventMode).unwrap_or(false) }
        #[cfg(test)] pub fn events(&self) -> u64 { self.call(Command::Events).unwrap_or(0) }
        #[cfg(test)] pub fn capacity(&self) -> usize { self.call(Command::Capacity).unwrap_or(0) }
    }
    impl Drop for Output {
        fn drop(&mut self) { let _ = self.commands.send(Command::Quit); self.wake.signal(); }
    }
    #[cfg(test)]
    mod synthetic_pcm_tests {
        use super::*;
        #[test]
        fn pcm_renderer_trace_preserves_bytes_and_never_replays_uncertain_write() {
            let mut state = [0u64; 7];
            let mut queue = VecDeque::from(vec![-32768i16, 32767, -2, 3, 4, -5]);
            assert_eq!(step(&mut state, 1, 3, 12000, 0), 1);
            let before = queue.clone();
            let acquire_error = submit_pending(&mut queue, 2, |_| Err(("GetBuffer failed".into(), false))).unwrap_err();
            assert_eq!(acquire_error.1, 0);
            assert_eq!(queue, before);
            let mut device = [0i16; 4];
            let err = submit_pending(&mut queue, 2, |samples| {
                assert!(unsafe { PcmFormat::stereo16().convert(samples, device.as_mut_ptr().cast::<u8>(), 2) });
                Err(("uncertain release".into(), true))
            }).unwrap_err();
            assert_eq!(device, [-32768, 32767, -2, 3]);
            assert_eq!(err.1, 2);
            assert_eq!(step(&mut state, 10, err.1 as u64, 0, 0), 1);
            assert_eq!(queue, VecDeque::from(vec![4, -5]));
            assert_eq!(state, [3, 0, 2, 1, 0, 1, 0]);
            assert_eq!(step(&mut state, 4, 0, 1, 1), 2);
            assert_eq!(step(&mut state, 3, 1, 0, 0), 1);
            assert_eq!(state, [3, 0, 2, 1, 1, 0, 0]);
            assert!(submit_pending(&mut queue, 1, |_| Ok(())).is_ok());
            assert!(queue.is_empty());
            assert_eq!(step(&mut state, 2, 0, 0, 0), 1);
            assert_eq!(state, [3, 1, 2, 0, 1, 0, 0]);
        }
        fn fake_wave(channels: u16, bits: u16, valid: u16, kind: u32, mask: u32, rate: u32) -> WAVEFORMATEXTENSIBLE {
            use windows::Win32::Media::Audio::WAVEFORMATEXTENSIBLE_0;
            let align = channels * (bits / 8);
            WAVEFORMATEXTENSIBLE {
                Format: WAVEFORMATEX { wFormatTag: 0xfffe, nChannels: channels, nSamplesPerSec: rate,
                    nAvgBytesPerSec: rate * u32::from(align), nBlockAlign: align, wBitsPerSample: bits, cbSize: 22 },
                Samples: WAVEFORMATEXTENSIBLE_0 { wValidBitsPerSample: valid }, dwChannelMask: mask,
                SubFormat: GUID::from_u128(((kind as u128) << 96) | 0x0000_0010_8000_00aa00389b71),
            }
        }
        fn parsed(wave: &WAVEFORMATEXTENSIBLE) -> Result<PcmFormat, String> {
            unsafe { PcmFormat::from_wave(std::ptr::addr_of!(wave.Format)) }
        }
        #[test]
        fn pcm_negotiation_exact_vectors_and_rejects_unsupported() {
            let input = [-32768i16,32767,-1,0];
            let cases: &[(u16,u16,u32,&[u8])] = &[
                (16,16,1,&[0,128,255,127,255,255,0,0]),
                (24,24,1,&[0,0,128,0,255,127,0,255,255,0,0,0]),
                (32,24,1,&[0,0,0,128,0,0,255,127,0,0,255,255,0,0,0,0]),
                (32,32,3,&[0,0,128,191,0,254,127,63,0,0,0,184,0,0,0,0]),
            ];
            for &(bits,valid,kind,expected) in cases {
                let wave=fake_wave(2,bits,valid,kind,3,48000);
                let fmt=parsed(&wave).unwrap();
                let mut bytes=vec![0u8; expected.len()];
                assert!(unsafe { fmt.convert(&input,bytes.as_mut_ptr(),2) });
                assert_eq!(bytes,expected,"bits={bits} kind={kind}");
            }
            assert!(parsed(&fake_wave(2,16,16,1,3,44100)).is_err());
            assert!(parsed(&fake_wave(6,32,32,3,0,48000)).is_err());
            assert!(parsed(&fake_wave(2,32,32,3,0,48000)).is_err());
            assert!(parsed(&fake_wave(2,32,24,3,3,48000)).is_err());
            assert!(parsed(&fake_wave(2,16,16,99,3,48000)).is_err());
        }
        #[test]
        fn pcm_negotiation_device_switch_preserves_frames_and_speaker_order() {
            let mut state=[0u64;7];
            let mut queue=VecDeque::from(vec![-32768i16,32767, 123,-123]);
            assert_eq!(step(&mut state,1,2,12000,0),1);
            let first=parsed(&fake_wave(2,24,24,1,3,48000)).unwrap();
            let mut a=[0u8;6];
            assert!(submit_pending(&mut queue,1,|samples| {
                assert!(unsafe { first.convert(samples,a.as_mut_ptr(),1) }); Ok(())
            }).is_ok());
            assert_eq!(a,[0,0,128,0,255,127]);
            assert_eq!(step(&mut state,2,1,0,0),1);
            assert_eq!(step(&mut state,5,0,0,0),1);
            assert_eq!(step(&mut state,3,1,0,0),1);
            let second=parsed(&fake_wave(6,32,32,3,63,48000)).unwrap();
            let mut b=[0u8;24];
            assert!(submit_pending(&mut queue,1,|samples| {
                assert!(unsafe { second.convert(samples,b.as_mut_ptr(),1) }); Ok(())
            }).is_ok());
            assert_eq!(f32::from_le_bytes(b[0..4].try_into().unwrap()),123.0/32768.0);
            assert_eq!(f32::from_le_bytes(b[4..8].try_into().unwrap()),-123.0/32768.0);
            assert!(b[8..].iter().all(|x| *x == 0));
            assert_eq!(step(&mut state,2,0,0,0),1);
            assert_eq!(state,[2,2,0,0,1,0,0]);
        }
        #[test]
        fn pcm_negotiation_uncertain_write_is_not_replayed_after_format_change() {
            let mut state=[0u64;7];
            let mut queue=VecDeque::from(vec![1i16,2,3,4]);
            assert_eq!(step(&mut state,1,2,12000,0),1);
            let old=parsed(&fake_wave(2,24,24,1,3,48000)).unwrap();
            let mut old_buffer=[0u8;6];
            let failure=submit_pending(&mut queue,1,|samples| {
                assert!(unsafe { old.convert(samples,old_buffer.as_mut_ptr(),1) });
                Err(("release failed".into(),true))
            }).unwrap_err();
            assert_eq!(step(&mut state,10,failure.1 as u64,0,0),1);
            assert_eq!(queue,VecDeque::from(vec![3,4]));
            assert_eq!(step(&mut state,3,1,0,0),1);
            let new=parsed(&fake_wave(2,32,32,3,3,48000)).unwrap();
            let mut output=[0u8;8];
            assert!(submit_pending(&mut queue,1,|samples| {
                assert!(unsafe { new.convert(samples,output.as_mut_ptr(),1) }); Ok(())
            }).is_ok());
            assert_eq!(f32::from_le_bytes(output[0..4].try_into().unwrap()),3.0/32768.0);
            assert_eq!(f32::from_le_bytes(output[4..8].try_into().unwrap()),4.0/32768.0);
            assert_eq!(step(&mut state,2,0,0,0),1);
            assert_eq!(state,[2,1,1,0,1,0,0]);
        }
        #[test]
        fn pcm_renderer_differential_trace_matches_reference_model() {
            let mut actual = [0u64; 7];
            let mut expected = [0u64; 7];
            for i in 0..500u64 {
                let incoming = i % 11 + 1;
                let allowed = expected[3] + incoming <= 120;
                let result = step(&mut actual, 1, incoming, 120, 0);
                assert_eq!(result, if allowed { 1 } else { 2 });
                if allowed { expected[0] += incoming; expected[3] += incoming; }
                let remaining = expected[3].saturating_sub(i % 7);
                assert_eq!(step(&mut actual, 2, remaining, 0, 0), 1);
                expected[1] += expected[3] - remaining;
                expected[3] = remaining;
                if i % 31 == 0 {
                    assert_eq!(step(&mut actual, 5, 0, 0, 0), 1);
                    expected[5] = 1;
                    let retained = expected[3] / 2;
                    assert_eq!(step(&mut actual, 3, retained, 0, 0), 1);
                    expected[2] += expected[3] - retained;
                    expected[3] = retained; expected[4] += 1; expected[5] = 0;
                }
                assert_eq!(actual, expected, "trace step {i}");
                assert_eq!(actual[0], actual[1] + actual[2] + actual[3]);
            }
        }
        #[test]
        fn pcm_renderer_queue_reset_pause_and_error_trace() {
            let mut s = [0u64; 7];
            assert_eq!(step(&mut s, 1, 12000, 12000, 0), 1);
            assert_eq!(step(&mut s, 1, 1, 12000, 0), 2);
            assert_eq!(step(&mut s, 6, 0, 0, 0), 1);
            assert_eq!(step(&mut s, 5, 0, 0, 0), 1);
            assert_eq!(step(&mut s, 11, 0, 0, 0), 1);
            assert_eq!(s, [12000, 0, 12000, 0, 1, 1, 1]);
            assert_eq!(step(&mut s, 7, 0, 0, 0), 1);
            assert_eq!(step(&mut s, 4, 0, 0, 1), 3);
            assert_eq!(s[0], s[1] + s[2] + s[3]);
        }
    }
    #[cfg(test)]
    mod polling_tests {
        use super::*;
        #[test]
        fn default_silent_polling_stream_drains() {
            let _apartment = crate::endpoints::Apartment::new().unwrap();
            let mut stream = Stream::open_mode("", false).unwrap();
            assert!(stream.event.is_none());
            unsafe { stream.client.Start().unwrap(); }
            let mut queue = VecDeque::from(vec![0i16; 960]);
            let mut state = [480, 0, 0, 480, 0, 0, 0];
            stream.pump(&mut queue, &mut state).unwrap();
            assert!(queue.is_empty());
            thread::sleep(std::time::Duration::from_millis(100));
            assert!(stream.padding().unwrap() < 480);
        }
    }
}
#[cfg(windows)] pub use wasapi::Output;

#[cfg(all(test, windows))]
mod tests {
    use super::Output;
    use std::{thread, time::Duration};
    #[test]
    fn real_endpoints_render_silence_and_control_queue() {
        let list = crate::endpoints::list();
        assert!(!list.is_empty(), "no active rendering endpoint");
        assert!(!crate::endpoints::set("not an endpoint"));
        if Output::device_count() > 0 {
            let mut wave = Output::open(Some(0)).unwrap();
            wave.pause().unwrap();
            wave.write(&vec![0; 960]).unwrap();
            assert_eq!(wave.queued_frames().unwrap(), 480);
            let paused = wave.clock().unwrap();
            assert_eq!(paused.accepted_frames, 480);
            assert_eq!(paused.queued_frames, 480);
            wave.restart().unwrap();
            thread::sleep(Duration::from_millis(80));
            let clock = wave.clock().unwrap();
            assert!(clock.played_frames > 0);
            assert_eq!(clock.accepted_frames, clock.played_frames + clock.dropped_frames + clock.queued_frames);
            wave.flush().unwrap();
            assert_eq!(wave.clock().unwrap().discontinuities, 1);
        }
        for (id, label) in &list {
            assert!(!id.is_empty() && !label.is_empty());
            assert!(crate::endpoints::set(id));
            let mut out = Output::open(None).unwrap();
            assert_eq!(out.actual_endpoint().as_deref(), Some(id.as_str()));
            out.pause().unwrap();
            out.write(&vec![0; 960]).unwrap();
            let paused = out.clock().unwrap();
            assert_eq!(paused.accepted_frames, 480);
            assert_eq!(paused.queued_frames, 480);
            assert_eq!(paused.played_frames, 0);
            assert!(paused.device_frequency > 0);
            assert!(paused.stream_latency_100ns.is_some());
            thread::sleep(Duration::from_millis(25));
            assert_eq!(out.clock().unwrap().queued_frames, 480);
            assert_eq!(out.queued_frames().unwrap(), 480);
            assert!(out.write(&[0]).is_err());
            assert!(out.write(&vec![0; 24_000]).is_err());
            out.restart().unwrap();
            thread::sleep(Duration::from_millis(80));
            let before = out.clock().unwrap();
            assert!(before.queued_frames < 480);
            assert!(before.played_frames > 0);
            assert_eq!(before.accepted_frames, before.played_frames + before.dropped_frames + before.queued_frames);
            out.flush().unwrap();
            let after = out.clock().unwrap();
            assert_eq!(after.queued_frames, 0);
            assert_eq!(after.discontinuities, 1);
            assert_eq!(after.accepted_frames, after.played_frames + after.dropped_frames);
        }
        assert!(crate::endpoints::set(&list[0].0));
        let mut reset = Output::open(None).unwrap();
        reset.pause().unwrap();
        reset.write(&vec![0; 960]).unwrap();
        reset.flush().unwrap();
        let discarded = reset.clock().unwrap();
        assert_eq!(discarded.accepted_frames, 480);
        assert_eq!(discarded.played_frames, 0);
        assert_eq!(discarded.dropped_frames, 480);
        assert_eq!(discarded.queued_frames, 0);
        assert_eq!(discarded.discontinuities, 1);
        drop(reset);
        if list.len() > 1 {
            assert!(crate::endpoints::set(&list[0].0));
            let mut moving = Output::open(None).unwrap();
            moving.write(&vec![0; 960]).unwrap();
            assert!(crate::endpoints::set(&list[1].0));
            moving.write(&vec![0; 960]).unwrap();
            assert_eq!(moving.actual_endpoint().as_deref(), Some(list[1].0.as_str()));
            let moved = moving.clock().unwrap();
            assert_eq!(moved.discontinuities, 1);
            assert_eq!(moved.accepted_frames, moved.played_frames + moved.dropped_frames + moved.queued_frames);
            assert!(moving.queued_frames().unwrap() <= 960);
            moving.flush().unwrap();
        }
        assert!(crate::endpoints::set(""));
        let mut out = Output::open(None).unwrap();
        out.write(&vec![0; 960]).unwrap();
        out.flush().unwrap();
    }
}






#[cfg(all(test, windows))]
mod event_tests {
    use super::Output;
    use std::{thread, time::Duration};
    #[test]
    fn default_silent_event_driven_render_and_reset() {
        assert!(crate::endpoints::set(""));
        let mut output = Output::open(None).unwrap();
        assert!(output.actual_endpoint().is_some(), "default WASAPI stream unavailable");
        let event_mode = output.event_mode();
        let capacity = output.capacity();
        assert!(capacity > 0 && capacity < 12_000, "test requires queued frames exceeding the device buffer: {capacity}");
        output.pause().unwrap();
        output.write(&vec![0; 24_000]).unwrap();
        let paused = output.clock().unwrap();
        assert_eq!(paused.queued_frames, 12_000);
        assert_eq!(paused.played_frames, 0);
        let before_events = output.events();
        output.restart().unwrap();
        thread::sleep(Duration::from_millis(1000));
        let after = output.clock().unwrap();
        assert!(after.played_frames > 0);
        assert_eq!(after.queued_frames, 0, "the worker did not drain the software queue without caller polling");
        assert_eq!(after.accepted_frames, after.played_frames + after.dropped_frames + after.queued_frames);
        if event_mode { assert!(output.events() > before_events, "WASAPI signalled no audio events"); }
        eprintln!("WASAPI event mode: {event_mode}, device capacity: {capacity}, audio event wakes: {}", output.events() - before_events);
        output.pause().unwrap();
        output.flush().unwrap();
        let flushed = output.clock().unwrap();
        assert_eq!(flushed.queued_frames, 0);
        assert_eq!(flushed.discontinuities, 1);
    }
}

