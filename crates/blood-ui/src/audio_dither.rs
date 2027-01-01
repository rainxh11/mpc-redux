//! Stateful scalar MPC-BE-style high-pass TPDF dither for interleaved stereo.
// SPDX-License-Identifier: GPL-3.0-or-later
unsafe extern "C" {
    fn redux_audio_dither_reset(rng:*mut u32,rng_len:usize,previous:*mut f32,previous_len:usize,seed:u32)->u32;
    fn redux_audio_dither_output(input:*const f32,input_len:usize,output:*mut i16,output_len:usize,rng:*mut u32,rng_len:usize,previous:*mut f32,previous_len:usize)->u32;
    #[cfg(test)] fn redux_audio_dither_saturate(sample:f32)->i32;
}

/// Independent per-channel state. Use one instance per stereo output stream.
#[derive(Clone, Debug)]
pub struct Dither { rng:[u32;2], previous:[f32;2], seed:u32 }
impl Dither {
    /// MPC-BE's default channel seeds are 12345 and 12346.
    pub fn new()->Self {Self::with_seed(12345)}
    /// Deterministic alternative. Channel two uses seed.wrapping_add(1).
    pub fn with_seed(seed:u32)->Self {
        let mut s=Self{rng:[0;2],previous:[0.0;2],seed};
        s.reset();s
    }
    /// Restore this instance's original seed and clear its channel history.
    pub fn reset(&mut self) {
        let ok=unsafe{redux_audio_dither_reset(self.rng.as_mut_ptr(),self.rng.len(),self.previous.as_mut_ptr(),self.previous.len(),self.seed)};
        assert_eq!(ok,1,"invalid internal dither state");
    }
    /// Quantize interleaved stereo samples. Odd lengths fail without advancing state.
    pub fn pcm16(&mut self,stereo:&[f32])->Result<Vec<i16>,String> {
        if stereo.len()%2 != 0 {return Err("stereo input must contain complete frames".into());}
        let mut out=Vec::new();out.try_reserve_exact(stereo.len()).map_err(|_|"dither output allocation failed".to_string())?;
        out.resize(stereo.len(),0i16);
        if unsafe{redux_audio_dither_output(stereo.as_ptr(),stereo.len(),out.as_mut_ptr(),out.len(),self.rng.as_mut_ptr(),self.rng.len(),self.previous.as_mut_ptr(),self.previous.len())}!=1 {return Err("invalid dither state or buffer".into());}
        Ok(out)
    }
}
impl Default for Dither {fn default()->Self {Self::new()}}

/// AudioHelper's non-dithered scalar float-to-i16 saturation behavior.
#[cfg(test)] fn saturate_sample(sample:f32)->i16 { unsafe{redux_audio_dither_saturate(sample) as i16} }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::Audio;

    #[test]
    fn dither_runs_after_mixing_preserves_silence_and_resets_on_seek() {
        let mut a=Audio::default();
        let input:Vec<f32>=(0..130).flat_map(|i|[0.25,i as f32/130.0]).collect();
        let plain=a.process_pcm16(&input).unwrap();
        a.set_dither(true);
        let one=a.process_pcm16(&input).unwrap();
        assert_ne!(one, plain);
        assert_eq!(one,Dither::new().pcm16(&a.process(&input).unwrap()).unwrap());
        a.reset();
        let split:Vec<_>=input.chunks(18).flat_map(|samples|{
            a.set_dither(true);
            a.process_pcm16(samples).unwrap()
        }).collect();
        assert_eq!(one,split);
        a.reset();
        let mut rate=a.process_rate_pcm16(&input,1.0).unwrap();
        rate.extend(a.drain_rate_pcm16(1.0).unwrap());
        assert_eq!(one,rate);
        assert_eq!(a.process_pcm16(&[0.0;512]).unwrap(),vec![0;512]);
        a.volume=0;
        assert_eq!(a.process_pcm16(&input).unwrap(),vec![0;input.len()]);
        a.volume=100;
        a.set_dither(false);
        assert_eq!(a.process_pcm16(&input).unwrap(),plain);
        assert_eq!([saturate_sample(-2.0),saturate_sample(0.5),saturate_sample(2.0)],[-32768,16384,32767]);
    }
}
