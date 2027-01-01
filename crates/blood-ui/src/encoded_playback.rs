//! Ownership of paired PCM while an E-AC-3 burst is assembled and submitted.
use crate::bitstream::{self, BatchPush, Codec, DeliveryAction, Eac3Batcher, EncodedBatch, EncodedSink, PairedPcm};

pub(crate) enum Intake { Pending, Ready, Fallback(Vec<PairedPcm>, String) }
pub(crate) enum SingleSubmission { Accepted(usize), Retry, Fallback(String), Uncertain(String) }

pub(crate) fn submit_single(sink: &mut EncodedSink, endpoint: Option<&str>, codec: Codec, rate: u32, packet: &[u8]) -> SingleSubmission {
    match sink.submit_frame_transactional(endpoint, codec, rate, packet) {
        Ok(n) => SingleSubmission::Accepted(n),
        Err(e) => match bitstream::delivery_action(&e.error, e.may_have_submitted) {
            DeliveryAction::Retry => SingleSubmission::Retry,
            DeliveryAction::Fallback => SingleSubmission::Fallback(e.error),
            DeliveryAction::Uncertain => SingleSubmission::Uncertain(e.error),
        },
    }
}

pub(crate) enum Submission { Empty, Accepted(usize), Retry, Fallback(Vec<PairedPcm>, String), Uncertain(String) }
#[derive(Default)]
pub(crate) struct State {
    batcher: Eac3Batcher,
    ready: Option<EncodedBatch>,
    // A driver failure after ReleaseBuffer cannot establish whether audio was
    // consumed. Retain the PCM but never replay it automatically.
    uncertain: Option<Vec<PairedPcm>>,
}
impl State {
    pub fn building(&self) -> bool { self.batcher.held_frames() != 0 }
    pub fn ready(&self) -> bool { self.ready.is_some() }
    pub fn uncertain(&self) -> bool { self.uncertain.is_some() }
    pub fn held_samples(&self) -> usize {
        self.batcher.held_samples()
            + self.ready.as_ref().map_or(0, EncodedBatch::pcm_samples)
            + self.uncertain.as_ref().map_or(0, |pcm| pcm.iter().map(|p| p.samples.len()/2).sum())
    }
    pub fn push(&mut self, ts: i64, packet: &[u8], pcm: Vec<f32>) -> Intake {
        if self.ready.is_some() || self.uncertain.is_some() {
            return Intake::Fallback(vec![PairedPcm { timestamp_ms: ts, samples: pcm }], "encoded batch is still pending".into());
        }
        match self.batcher.push(ts, packet, pcm) {
            BatchPush::Pending => Intake::Pending,
            BatchPush::Ready(batch) => { self.ready = Some(batch); Intake::Ready },
            BatchPush::Fallback { pcm, reason } => Intake::Fallback(pcm, reason),
        }
    }
    pub fn submit(&mut self, sink: &mut EncodedSink, endpoint: Option<&str>) -> Submission {
        let Some(batch) = self.ready.take() else { return Submission::Empty };
        match batch.submit(sink, endpoint) {
            Ok(n) => Submission::Accepted(n),
            Err(failure) => match bitstream::delivery_action(&failure.error, failure.may_have_submitted) {
                DeliveryAction::Retry => { self.ready = Some(failure.batch); Submission::Retry },
                DeliveryAction::Uncertain => { self.uncertain = Some(failure.batch.into_pcm()); Submission::Uncertain(failure.error) },
                DeliveryAction::Fallback => Submission::Fallback(failure.batch.into_pcm(), failure.error),
            },
        }
    }
    /// Return only PCM known not to have been submitted. Uncertain output is
    /// retained until a new timeline invalidates it or the caller resolves it.
    pub fn recover(&mut self) -> Vec<PairedPcm> {
        let mut pcm = self.ready.take().map_or_else(Vec::new, EncodedBatch::into_pcm);
        pcm.extend(self.batcher.flush()); pcm
    }
    /// Quarantine the original PCM of one ambiguously delivered AC3/DTS frame.
    pub fn quarantine_single(&mut self, timestamp_ms: i64, samples: Vec<f32>) {
        self.uncertain.get_or_insert_with(Vec::new).push(PairedPcm { timestamp_ms, samples });
    }
    pub fn discard_uncertain(&mut self) { self.uncertain.take(); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bitstream::{EncodedSink, ScriptAction};
    fn frame() -> [u8;10] { [0x0b,0x77,0,4,0,88,0,0,0,0] }
    fn feed(state:&mut State, n:usize) {
        for i in 0..n {
            let outcome=state.push(((i*256+24)/48) as i64,&frame(),vec![i as f32;512]);
            assert!(matches!(outcome,Intake::Pending|Intake::Ready));
        }
    }
    #[test]
    fn player_coordinator_retries_without_pcm_loss_or_duplicate_output() {
        let mut state=State::default(); feed(&mut state,6); assert!(state.ready()); assert_eq!(state.held_samples(),1536);
        let (mut sink,ctrl)=EncodedSink::scripted(true,vec![ScriptAction::Busy,ScriptAction::Accept]);
        assert!(matches!(state.submit(&mut sink,None),Submission::Retry)); assert_eq!(state.held_samples(),1536); assert!(ctrl.writes().is_empty());
        assert!(matches!(state.submit(&mut sink,None),Submission::Accepted(1536))); assert_eq!(state.held_samples(),0); assert_eq!(ctrl.writes().len(),1);
        assert!(state.recover().is_empty());
    }
    #[test]
    fn linked_fallback_returns_every_pcm_sample_in_order_after_retry_and_flush() {
        let mut state=State::default();
        let expected: Vec<Vec<f32>>=(0..6).map(|i| (0..512).map(|j| (i*512+j) as f32 / 3072.0).collect()).collect();
        for (i,pcm) in expected.iter().enumerate() {
            let result=state.push(((i*256+24)/48) as i64,&frame(),pcm.clone());
            if i<5 { assert!(matches!(result,Intake::Pending)); } else { assert!(matches!(result,Intake::Ready)); }
        }
        let (mut sink,ctrl)=EncodedSink::scripted(true,vec![ScriptAction::Busy,ScriptAction::Fail]);
        assert!(matches!(state.submit(&mut sink,None),Submission::Retry));
        let recovered=match state.submit(&mut sink,None) { Submission::Fallback(pcm,_) => pcm, _=>panic!("expected recoverable failure") };
        assert_eq!(recovered.len(),6);
        for (i,pcm) in recovered.iter().enumerate() { assert_eq!(pcm.timestamp_ms,((i*256+24)/48) as i64); assert_eq!(pcm.samples,expected[i]); }
        assert!(ctrl.writes().is_empty()); assert!(state.recover().is_empty());
        sink.flush().unwrap(); feed(&mut state,2); let tail=state.recover();
        assert_eq!(tail.len(),2); assert_eq!(tail[0].samples,vec![0.0;512]); assert_eq!(tail[1].samples,vec![1.0;512]);
    }
    #[test]
    fn eof_mute_unsupported_and_safe_failure_restore_in_order_once() {
        let mut state=State::default(); feed(&mut state,3);
        let pcm=state.recover(); assert_eq!(pcm.len(),3); assert_eq!(pcm.iter().map(|p|p.samples[0] as usize).collect::<Vec<_>>(),vec![0,1,2]); assert!(state.recover().is_empty());
        feed(&mut state,2);
        let mut bad=frame(); bad[2]|=0x40;
        match state.push(11,&bad,vec![2.0;512]) { Intake::Fallback(pcm,_) => { assert_eq!(pcm.len(),3); assert_eq!(pcm[2].samples[0],2.0); }, _=>panic!() }
        assert!(state.recover().is_empty());
        feed(&mut state,6); let (mut sink,ctrl)=EncodedSink::scripted(true,vec![ScriptAction::Fail]);
        match state.submit(&mut sink,None) { Submission::Fallback(pcm,_) => assert_eq!(pcm.len(),6), _=>panic!() }
        assert!(ctrl.writes().is_empty()); assert!(state.recover().is_empty());
    }
    #[test]
    fn uncertain_device_delivery_is_retained_without_automatic_replay() {
        let mut state=State::default(); feed(&mut state,6);
        let (mut sink,_)=EncodedSink::scripted(true,vec![ScriptAction::FailUncertain]);
        assert!(matches!(state.submit(&mut sink,None),Submission::Uncertain(_)));
        assert!(state.uncertain()); assert_eq!(state.held_samples(),1536); assert!(state.recover().is_empty());
        state.discard_uncertain(); assert_eq!(state.held_samples(),0);
    }
    fn single_packets() -> Vec<(Codec, Vec<u8>, usize)> {
        let mut ac3=vec![0;768]; ac3[0]=0x0b;ac3[1]=0x77;ac3[4]=0x14;ac3[5]=0x40;
        let mut dts=vec![0;96];dts[..4].copy_from_slice(&[0x7f,0xfe,0x80,1]);dts[5]=60;dts[6]=5;dts[7]=0xf0;dts[8]=0x34;
        vec![(Codec::Ac3,ac3,1536),(Codec::Dts,dts,512)]
    }
    #[test]
    fn single_frames_retry_reject_and_quarantine_without_replay() {
        for (codec,packet,frames) in single_packets() {
            let (mut sink,ctrl)=EncodedSink::scripted(true,vec![ScriptAction::Busy,ScriptAction::Accept]);
            assert!(matches!(submit_single(&mut sink,None,codec,48000,&packet),SingleSubmission::Retry));
            assert!(ctrl.writes().is_empty());
            assert!(matches!(submit_single(&mut sink,None,codec,48000,&packet),SingleSubmission::Accepted(n) if n==frames));
            assert_eq!(ctrl.writes().len(),1);
            let (mut unavailable,ctl)=EncodedSink::scripted(false,vec![]);
            assert!(matches!(submit_single(&mut unavailable,None,codec,48000,&packet),SingleSubmission::Fallback(_)));
            assert_eq!(ctl.opens(),1); assert!(ctl.writes().is_empty());
            let (mut invalid,ctl)=EncodedSink::scripted(true,vec![]);
            assert!(matches!(submit_single(&mut invalid,None,codec,48000,&[0;10]),SingleSubmission::Fallback(_)));
            assert_eq!(ctl.opens(),0);
            let (mut sink,ctrl)=EncodedSink::scripted(true,vec![ScriptAction::Fail]);
            assert!(matches!(submit_single(&mut sink,None,codec,48000,&packet),SingleSubmission::Fallback(_)));
            assert!(ctrl.writes().is_empty());
            let (mut sink,ctrl)=EncodedSink::scripted(true,vec![ScriptAction::FailUncertain]);
            assert!(matches!(submit_single(&mut sink,None,codec,48000,&packet),SingleSubmission::Uncertain(_)));
            let mut state=State::default();state.quarantine_single(20,vec![1.;frames*2]);
            assert!(state.uncertain());assert_eq!(state.held_samples(),frames);assert!(state.recover().is_empty());
            assert!(matches!(submit_single(&mut sink,None,codec,48000,&packet),SingleSubmission::Uncertain(_)));
            assert!(ctrl.writes().is_empty());state.discard_uncertain();assert_eq!(state.held_samples(),0);
        }
        assert_eq!(bitstream::delivery_action("encoded output queue is full; retry packet",true),DeliveryAction::Uncertain);
    }

}
