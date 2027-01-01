//! Single pending complete reset snapshot. The decoder owns the receiver.
use std::sync::{Arc,Condvar,Mutex};

unsafe extern "C" {
    fn redux_buffer_reset_offer(consumer_alive:u32,pending:u32)->u32;
    fn redux_buffer_reset_take(producer_alive:u32,pending:u32)->u32;
}

struct State<T> { pending:Option<T>, producer_alive:bool, consumer_alive:bool }
struct Shared<T> { state:Mutex<State<T>>, changed:Condvar }
pub(super) struct ResetSender<T> { shared:Arc<Shared<T>> }
pub(super) struct ResetReceiver<T> { shared:Arc<Shared<T>> }
pub(super) enum Poll<T> { Item(T), Empty, Closed }

pub(super) fn channel<T>()->(ResetSender<T>,ResetReceiver<T>) {
    let shared=Arc::new(Shared {state:Mutex::new(State {pending:None,producer_alive:true,consumer_alive:true}),changed:Condvar::new()});
    (ResetSender {shared:shared.clone()},ResetReceiver {shared})
}
impl<T> ResetSender<T> {
    pub(super) fn send(&self,value:T)->bool {
        let mut state=self.shared.state.lock().unwrap_or_else(|e|e.into_inner());
        let action=unsafe {redux_buffer_reset_offer(state.consumer_alive as u32,state.pending.is_some() as u32)};
        let old=match action {
            1 if state.pending.is_none()=>{state.pending=Some(value); None},
            2 if state.pending.is_some()=>state.pending.replace(value),
            _=>{drop(state); drop(value); return false;},
        };
        drop(state);
        self.shared.changed.notify_one();
        drop(old);
        true
    }
}
impl<T> Drop for ResetSender<T> {
    fn drop(&mut self) {
        let mut state=self.shared.state.lock().unwrap_or_else(|e|e.into_inner());
        state.producer_alive=false;
        let old=state.pending.take();
        drop(state);
        self.shared.changed.notify_all();
        drop(old);
    }
}
impl<T> ResetReceiver<T> {
    pub(super) fn try_recv(&self)->Poll<T> {
        let mut state=self.shared.state.lock().unwrap_or_else(|e|e.into_inner());
        match unsafe {redux_buffer_reset_take(state.producer_alive as u32,state.pending.is_some() as u32)} {
            1=>match state.pending.take() {Some(v)=>Poll::Item(v),None=>Poll::Closed},
            0=>Poll::Empty,
            _=>Poll::Closed,
        }
    }
    pub(super) fn recv(&self)->Result<T,()> {
        let mut state=self.shared.state.lock().unwrap_or_else(|e|e.into_inner());
        loop {
            match unsafe {redux_buffer_reset_take(state.producer_alive as u32,state.pending.is_some() as u32)} {
                1=>return state.pending.take().ok_or(()),
                0=>state=self.shared.changed.wait(state).unwrap_or_else(|e|e.into_inner()),
                _=>return Err(()),
            }
        }
    }
}
impl<T> Drop for ResetReceiver<T> {
    fn drop(&mut self) {
        let mut state=self.shared.state.lock().unwrap_or_else(|e|e.into_inner());
        state.consumer_alive=false;
        let old=state.pending.take();
        drop(state);
        self.shared.changed.notify_all();
        drop(old);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc,thread,time::Duration};
    unsafe extern "C" {fn blood_thread_enter()->i32;fn blood_thread_leave();}
    struct Scope;
    impl Scope {fn enter()->Self {assert_eq!(unsafe{blood_thread_enter()},0);Self}}
    impl Drop for Scope {fn drop(&mut self){unsafe{blood_thread_leave()}}}
    #[derive(Debug,Clone,PartialEq,Eq)]
    struct Snapshot {serial:i64,generation:u64,position:i64,video:Option<i32>,audio:Option<i32>,subtitle:Option<i32>}
    fn snapshot(n:i64,g:u64)->Snapshot {
        Snapshot {serial:n,generation:g,position:n*13,video:Some((n%5) as i32),audio:Some((n%7) as i32),subtitle:if n%2==0 {None} else {Some((n%3) as i32)}}
    }

    #[test]
    fn dense_seek_and_selection_burst_has_one_pending_complete_snapshot() {
        let _scope=Scope::enter(); let (tx,rx)=channel();
        for i in 0..50_000 {assert!(tx.send(snapshot(i,i as u64)));}
        {let state=rx.shared.state.lock().unwrap(); assert!(state.pending.is_some());}
        match rx.try_recv() {Poll::Item(v)=>assert_eq!(v,snapshot(49_999,49_999)),_=>panic!("missing latest reset")}
        assert!(matches!(rx.try_recv(),Poll::Empty));
    }
    #[test]
    fn arrival_order_wins_even_for_reused_or_decreasing_serials() {
        let _scope=Scope::enter(); let (tx,rx)=channel();
        for (i,serial) in [80,7,40,7,1].into_iter().enumerate() {
            assert!(tx.send(snapshot(serial,i as u64)));
        }
        match rx.try_recv() {Poll::Item(v)=>assert_eq!(v,snapshot(1,4)),_=>panic!("missing last arrival")}
        assert!(matches!(rx.try_recv(),Poll::Empty));
    }

    #[test]
    fn busy_decoder_gets_newest_whole_snapshot_after_current_work() {
        let _scope=Scope::enter(); let (tx,rx)=channel(); let (ready,wait)=mpsc::channel(); let (resume,gate)=mpsc::channel(); let (result,done)=mpsc::channel();
        let worker=thread::spawn(move || {
            let _scope=Scope::enter();
            let first=rx.recv().unwrap(); ready.send(first).unwrap(); gate.recv_timeout(Duration::from_secs(2)).unwrap();
            let last=rx.recv().unwrap(); result.send(last).unwrap();
        });
        assert!(tx.send(snapshot(1,1))); assert_eq!(wait.recv_timeout(Duration::from_secs(2)).unwrap(),snapshot(1,1));
        for i in 2..10_000 {assert!(tx.send(snapshot(i,i as u64)));}
        resume.send(()).unwrap();
        assert_eq!(done.recv_timeout(Duration::from_secs(2)).unwrap(),snapshot(9_999,9_999));
        worker.join().unwrap();
    }

    #[test]
    fn eof_wait_and_shutdown_cancel_pending_then_terminate() {
        let _scope=Scope::enter(); let (tx,rx)=channel(); let (result,done)=mpsc::channel();
        let worker=thread::spawn(move || {
            let _scope=Scope::enter();
            let first=rx.recv().unwrap(); result.send(Some(first)).unwrap();
            result.send(rx.recv().ok()).unwrap();
        });
        assert!(tx.send(snapshot(8,2))); assert_eq!(done.recv_timeout(Duration::from_secs(2)).unwrap(),Some(snapshot(8,2)));
        drop(tx); assert_eq!(done.recv_timeout(Duration::from_secs(2)).unwrap(),None); worker.join().unwrap();
        let (tx,rx)=channel(); assert!(tx.send(snapshot(9,3))); drop(tx);
        assert!(rx.recv().is_err());
        let (tx,rx)=channel::<Snapshot>(); drop(rx); assert!(!tx.send(snapshot(2,1)));
    }

    #[test]
    fn concurrent_burst_has_monotonic_delivery_and_keeps_final_command() {
        let _scope=Scope::enter(); let (tx,rx)=channel::<Snapshot>(); let (result,done)=mpsc::channel(); let (reached,wait)=mpsc::channel();
        let worker=thread::spawn(move || {
            let _scope=Scope::enter(); let mut observed=Vec::new();
            while let Ok(s)=rx.recv() {if s.serial==19_999 {reached.send(()).unwrap();} observed.push(s);}
            result.send(observed).unwrap();
        });
        for i in 0..20_000 {assert!(tx.send(snapshot(i,i as u64)));}
        wait.recv_timeout(Duration::from_secs(2)).unwrap(); drop(tx);
        let observed=done.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(observed.last(),Some(&snapshot(19_999,19_999)));
        assert!(observed.windows(2).all(|pair|pair[0].serial<pair[1].serial));
        assert!(observed.iter().all(|s|*s==snapshot(s.serial,s.generation)));
        worker.join().unwrap();
    }

    #[test]
    fn event_flush_and_command_coalescing_share_generation_order() {
        let _scope=Scope::enter();
        let (events_tx,events_rx)=super::super::buffer_filter::channel(0,4);
        let (commands,requests)=channel(); let (ready,started)=mpsc::channel(); let (release,wait)=mpsc::channel();
        let worker=thread::spawn(move || {
            let _scope=Scope::enter();
            for i in 0..4 {events_tx.send(Some((0,0)),i).unwrap();}
            ready.send(()).unwrap();
            events_tx.send(Some((0,0)),9).unwrap();
            wait.recv_timeout(Duration::from_secs(2)).unwrap();
        });
        started.recv_timeout(Duration::from_secs(2)).unwrap();
        for n in 1..=5000 {
            assert!(events_rx.reset(n,|generation|commands.send(snapshot(n,generation))));
        }
        match requests.try_recv() {Poll::Item(v)=>assert_eq!(v,snapshot(5000,5000)),_=>panic!("missing latest")}
        assert!(matches!(requests.try_recv(),Poll::Empty));
        assert_eq!(events_rx.try_recv(),None);
        release.send(()).unwrap(); worker.join().unwrap();
    }

    #[test]
    fn failed_reset_dispatch_keeps_queued_events_and_generation() {
        let _scope=Scope::enter();
        let (events_tx,events_rx)=super::super::buffer_filter::channel(5,4);
        let (commands,requests)=channel();
        events_tx.send(Some((5,0)),77).unwrap(); drop(requests);
        assert!(!events_rx.reset(6,|g|commands.send(snapshot(6,g))));
        assert_eq!(events_rx.try_recv(),Some(77));
        events_tx.send(Some((5,0)),78).unwrap(); assert_eq!(events_rx.try_recv(),Some(78));
    }
    #[test]
    fn restart_has_no_pending_reset_from_the_previous_worker() {
        let _scope=Scope::enter();
        let (old_tx,old_rx)=channel(); assert!(old_tx.send(snapshot(8,4))); drop(old_tx);
        assert!(old_rx.recv().is_err());
        let (fresh_tx,fresh_rx)=channel(); assert!(fresh_tx.send(snapshot(2,1)));
        assert_eq!(fresh_rx.recv().unwrap(),snapshot(2,1));
        assert!(matches!(fresh_rx.try_recv(),Poll::Empty));
    }
}
