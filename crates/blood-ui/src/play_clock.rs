//! Bounded audio-reference correction and device-retry policy.
use crate::audio::ClockSnapshot;
unsafe extern "C" {
    fn redux_play_clock_reset(state:*mut u64,len:usize)->u32;
    fn redux_play_clock_update(state:*mut u64,len:usize,position:i64,now:i64,rate:i64,device:u64,frequency:u64,accepted:u64,played:u64,dropped:u64,queued:u64,epoch:u64,end:i64,playing:u32)->i64;
    fn redux_play_clock_retry_reset(state:*mut i64,len:usize)->u32;
    fn redux_play_clock_retry_ready(state:*const i64,len:usize,now:i64)->u32;
    fn redux_play_clock_retry_failed(state:*mut i64,len:usize,now:i64)->i64;
    fn blood_last_trap_code()->i32;
}
/// Slow, bounded corrections in media milliseconds. Reset after seeks and
/// playback discontinuities; call only with a timestamp that corresponds to
/// the end of the last PCM accepted by the same output instance.
#[derive(Debug,Default)]
pub struct ReferenceClock { state:[u64;12] }
impl ReferenceClock {
    pub fn reset(&mut self){unsafe{redux_play_clock_reset(self.state.as_mut_ptr(),self.state.len());}}
    /// Returns a correction in -10..=10 ms. `rate20=20` is 1x; `now_ms`
    /// must be from the same monotonic epoch on every call. Valid rates are 3..=80. `playing` is false
    /// during pause/stop. The caller applies the correction without seeking.
    pub fn correction(&mut self,position_ms:i64,now_ms:i64,rate20:i64,snapshot:&ClockSnapshot,last_end_ms:i64,playing:bool)->i64{
        let result=unsafe{redux_play_clock_update(self.state.as_mut_ptr(),self.state.len(),position_ms,now_ms,rate20,snapshot.device_position,snapshot.device_frequency,snapshot.accepted_frames,snapshot.played_frames,snapshot.dropped_frames,snapshot.queued_frames,snapshot.discontinuities,last_end_ms,playing.into())};
        if unsafe{blood_last_trap_code()}!=0 {self.state=[0;12];0}else{result}
    }
}
/// Exponential delay for opening a lost audio device. A successful open calls reset.
#[derive(Debug,Default)]
pub struct Retry { state:[i64;2] }
impl Retry {
    pub fn ready(&self,now_ms:i64)->bool{unsafe{redux_play_clock_retry_ready(self.state.as_ptr(),self.state.len(),now_ms)==1}}
    /// Record a failed attempt when ready and return its next deadline, or None for invalid time.
    pub fn failed(&mut self,now_ms:i64)->Option<i64>{let n=unsafe{redux_play_clock_retry_failed(self.state.as_mut_ptr(),self.state.len(),now_ms)};(n>=0).then_some(n)}
    pub fn reset(&mut self){unsafe{redux_play_clock_retry_reset(self.state.as_mut_ptr(),self.state.len());}}
}

#[cfg(test)] mod tests {
    use super::*;
    fn snapshot(accepted:u64,played:u64,queued:u64,device:u64,epoch:u64)->ClockSnapshot {
        ClockSnapshot{accepted_frames:accepted,played_frames:played,dropped_frames:0,queued_frames:queued,discontinuities:epoch,device_position:device,device_frequency:48000,device_qpc_100ns:None,stream_latency_100ns:None}
    }
    #[test] fn jitter_slew_and_no_backward_correction(){
        let mut c=ReferenceClock::default();let a=snapshot(12000,0,12000,0,0);assert_eq!(c.correction(1000,0,20,&a,1300,true),0);
        let b=snapshot(12000,4800,7200,4800,0);assert_eq!(c.correction(1100,100,20,&b,1300,true),10);
        let d=snapshot(12000,9600,2400,9600,0);assert_eq!(c.correction(1200,200,20,&d,1300,true),10);
        c.reset();let a=snapshot(9600,0,9600,0,0);let b=snapshot(9600,4800,4800,4800,0);assert_eq!(c.correction(1000,0,20,&a,1230,true),0);assert_eq!(c.correction(1150,100,20,&b,1230,true),-10);
    }
    #[test] fn paused_underrun_stall_discontinuity_and_bad_samples_are_ignored(){
        let mut c=ReferenceClock::default();let a=snapshot(12000,0,12000,0,0);assert_eq!(c.correction(1000,0,20,&a,1300,true),0);
        assert_eq!(c.correction(1100,100,20,&a,1300,true),0);
        let b=snapshot(12000,4800,7200,4800,1);assert_eq!(c.correction(1200,200,20,&b,1300,true),0);
        assert_eq!(c.correction(1200,300,20,&b,1300,false),0);
        let d=snapshot(12000,12000,0,12000,1);assert_eq!(c.correction(1300,400,20,&d,1300,true),0);
        let mut bad=a;bad.device_frequency=0;assert_eq!(c.correction(1000,500,20,&bad,1300,true),0);
        let mut bad=a;bad.queued_frames+=1;assert_eq!(c.correction(1000,600,20,&bad,1300,true),0);
        assert_eq!(c.correction(1000,700,2,&a,1300,true),0);assert_eq!(c.correction(1000,800,81,&a,1300,true),0);
    }
    #[test] fn retry_backoff_is_bounded_and_resettable(){
        let mut r=Retry::default();assert!(r.ready(0));assert_eq!(r.failed(0),Some(250));assert!(!r.ready(249));assert_eq!(r.failed(249),Some(250));
        let mut now=250;for delay in [500,1000,2000,4000,8000,8000] {let due=r.failed(now).unwrap();assert_eq!(due-now,delay);now=due;}
        r.reset();assert!(r.ready(0));assert_eq!(r.failed(-1),None);
    }
}

#[cfg(test)] mod sequence_tests {
    use super::*;
    fn sample(played:u64,queued:u64,raw:u64,freq:u64,epoch:u64)->ClockSnapshot{ClockSnapshot{accepted_frames:played+queued,played_frames:played,dropped_frames:0,queued_frames:queued,discontinuities:epoch,device_position:raw,device_frequency:freq,device_qpc_100ns:None,stream_latency_100ns:None}}
    #[test] fn device_and_wall_clocks_converge_without_backward_steps(){
        let mut c=ReferenceClock::default();let mut corrected=0i64;let mut previous=0i64;let queue=4800u64;
        for tick in 0..=200i64 {let played=tick as u64*4805;let sample=sample(played,queue,played,48000,0);let end=((played+queue)*1000/48000) as i64;
            let position=if tick==0{0}else{corrected+100};let adjust=c.correction(position,tick*100,20,&sample,end,true);assert!((-10..=10).contains(&adjust));corrected=position+adjust;assert!(corrected>=previous);previous=corrected;}
        let audio=(200u64*4805*1000/48000) as i64;assert!((corrected-audio).abs()<=2,"corrected={corrected}, audio={audio}");
    }
    #[test] fn rate_changes_rebase_and_non_48000_device_units_work(){
        let mut c=ReferenceClock::default();let a=sample(0,9600,0,10_000_000,0);let b=sample(4800,4800,1_000_000,10_000_000,0);
        assert_eq!(c.correction(1000,0,40,&a,1450,true),0);assert_eq!(c.correction(1200,100,40,&b,1450,true),10);
        let d=sample(5000,4600,1_050_000,10_000_000,0);assert_eq!(c.correction(1210,105,20,&d,1450,true),0);
    }
    #[test] fn explicit_reset_seek_and_inconsistent_drops_are_safe(){
        let mut c=ReferenceClock::default();let a=sample(0,12000,0,48000,0);let b=sample(4800,7200,4800,48000,0);
        c.correction(5000,0,20,&a,5300,true);c.reset();assert_eq!(c.correction(1000,100,20,&b,1300,true),0);
        let mut bad=b;bad.dropped_frames=1;assert_eq!(c.correction(1100,200,20,&bad,1300,true),0);
        let mut bad=b;bad.device_position=u64::MAX;assert_eq!(c.correction(1100,300,20,&bad,1300,true),0);
        assert_eq!(c.correction(i64::MAX,400,20,&b,1300,true),0);
    }
}

