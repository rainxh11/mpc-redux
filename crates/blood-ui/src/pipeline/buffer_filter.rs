//! Bounded FIFO carrying owned decoder events across the worker boundary.
use std::{collections::VecDeque, sync::{Arc,Condvar,Mutex}};

unsafe extern "C" {
    fn redux_buffer_filter_admit(alive:u32,tagged:u32,serial:i64,current:i64,generation:u64,current_generation:u64,count:u64,capacity:u64)->u32;
    fn redux_buffer_filter_keep(tagged:u32,serial:i64,current:i64,generation:u64,current_generation:u64)->u32;
    fn redux_buffer_filter_next(generation:u64)->u64;
}

struct Item<T> { tag:Option<(i64,u64)>, value:T }
struct State<T> { queue:VecDeque<Item<T>>, serial:i64, generation:u64, receiver_alive:bool, producer_alive:bool }
struct Shared<T> { state:Mutex<State<T>>, changed:Condvar, capacity:usize }
pub(super) struct QueueSender<T> { shared:Arc<Shared<T>> }
pub(super) struct QueueReceiver<T> { shared:Arc<Shared<T>> }

pub(super) fn channel<T>(serial:i64,capacity:usize)->(QueueSender<T>,QueueReceiver<T>) {
    assert!(capacity>0);
    let shared=Arc::new(Shared {state:Mutex::new(State {queue:VecDeque::new(),serial,generation:0,receiver_alive:true,producer_alive:true}),changed:Condvar::new(),capacity});
    (QueueSender {shared:shared.clone()},QueueReceiver {shared})
}

impl<T> QueueSender<T> {
    // Used only if the worker cannot initialize Blood at all. Its queue is
    // still empty at startup, so no normal admission policy can be called.
    pub(super) fn startup_failure(&self,value:T) {
        let mut state=self.shared.state.lock().unwrap_or_else(|e|e.into_inner());
        if state.receiver_alive && state.queue.len()<self.shared.capacity {
            state.queue.push_back(Item {tag:None,value});
        }
        drop(state);
        self.shared.changed.notify_all();
    }
    pub(super) fn send(&self,tag:Option<(i64,u64)>,value:T)->Result<(),()> {
        let mut state=self.shared.state.lock().unwrap_or_else(|e|e.into_inner());
        loop {
            let (serial,generation)=tag.unwrap_or((0,0));
            let action=unsafe { redux_buffer_filter_admit(state.receiver_alive as u32,tag.is_some() as u32,serial,state.serial,generation,state.generation,state.queue.len() as u64,self.shared.capacity as u64) };
            match action {
                0=>{
                    state.queue.push_back(Item {tag,value});
                    drop(state);
                    self.shared.changed.notify_all();
                    return Ok(());
                },
                1=>state=self.shared.changed.wait(state).unwrap_or_else(|e|e.into_inner()),
                2=>{drop(state); drop(value); return Ok(());},
                _=>{drop(state); drop(value); return Err(());},
            }
        }
    }
}
impl<T> Drop for QueueSender<T> {
    fn drop(&mut self) {
        let mut state=self.shared.state.lock().unwrap_or_else(|e|e.into_inner());
        state.producer_alive=false;
        drop(state);
        self.shared.changed.notify_all();
    }
}
impl<T> QueueReceiver<T> {
    pub(super) fn try_recv(&self)->Option<T> {
        let mut state=self.shared.state.lock().unwrap_or_else(|e|e.into_inner());
        let item=state.queue.pop_front();
        drop(state);
        if item.is_some() {self.shared.changed.notify_all();}
        item.map(|entry|entry.value)
    }
    // The bounded reset snapshot is dispatched while holding the queue lock: a
    // producer cannot publish the new generation before the flush completes.
    pub(super) fn reset(&self,serial:i64,dispatch:impl FnOnce(u64)->bool)->bool {
        let mut state=self.shared.state.lock().unwrap_or_else(|e|e.into_inner());
        let generation=unsafe { redux_buffer_filter_next(state.generation) };
        if !state.producer_alive || generation==u64::MAX || !dispatch(generation) { return false; }
        state.serial=serial;
        state.generation=generation;
        let mut kept=VecDeque::new();
        let mut discarded=VecDeque::new();
        while let Some(item)=state.queue.pop_front() {
            let (item_serial,item_generation)=item.tag.unwrap_or((0,0));
            let keep=unsafe { redux_buffer_filter_keep(item.tag.is_some() as u32,item_serial,serial,item_generation,generation) };
            if keep!=0 {kept.push_back(item);} else {discarded.push_back(item);}
        }
        state.queue=kept;
        drop(state);
        self.shared.changed.notify_all();
        drop(discarded);
        true
    }
}
impl<T> Drop for QueueReceiver<T> {
    fn drop(&mut self) {
        let mut state=self.shared.state.lock().unwrap_or_else(|e|e.into_inner());
        state.receiver_alive=false;
        let discarded=std::mem::take(&mut state.queue);
        drop(state);
        self.shared.changed.notify_all();
        drop(discarded);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::{mpsc,atomic::{AtomicUsize,Ordering}},thread,time::Duration};
    unsafe extern "C" { fn blood_thread_enter()->i32; fn blood_thread_leave(); }
    struct Scope;
    impl Scope { fn enter()->Self { assert_eq!(unsafe{blood_thread_enter()},0); Self } }
    impl Drop for Scope { fn drop(&mut self) { unsafe{blood_thread_leave()} } }

    #[test]
    fn paused_consumer_keeps_queue_bounded_and_resumes() {
        let _scope=Scope::enter();
        let (tx,rx)=channel(1,4); let (sent,done)=mpsc::channel();
        let worker=thread::spawn(move || {
            let _scope=Scope::enter();
            for i in 0..5 { tx.send(Some((1,0)),i).unwrap(); sent.send(i).unwrap(); }
        });
        for i in 0..4 { assert_eq!(done.recv_timeout(Duration::from_secs(2)).unwrap(),i); }
        assert!(done.recv_timeout(Duration::from_millis(40)).is_err());
        assert_eq!(rx.shared.state.lock().unwrap().queue.len(),4);
        assert_eq!(rx.try_recv(),Some(0));
        assert_eq!(done.recv_timeout(Duration::from_secs(2)).unwrap(),4);
        for i in 1..5 { assert_eq!(rx.try_recv(),Some(i)); }
        worker.join().unwrap();
    }

    #[test]
    fn superseding_seek_flushes_and_unblocks_full_producer() {
        let _scope=Scope::enter();
        let (tx,rx)=channel(10,4); let (sent,done)=mpsc::channel(); let (cmd,requests)=mpsc::channel();
        let worker=thread::spawn(move || {
            let _scope=Scope::enter();
            for i in 0..4 {tx.send(Some((10,0)),i).unwrap();}
            sent.send(0).unwrap();
            tx.send(Some((10,0)),9).unwrap();
            sent.send(1).unwrap();
            assert_eq!(requests.recv_timeout(Duration::from_secs(2)).unwrap(),11);
            tx.send(Some((11,1)),99).unwrap();
            sent.send(2).unwrap();
        });
        assert_eq!(done.recv_timeout(Duration::from_secs(2)).unwrap(),0);
        assert!(done.recv_timeout(Duration::from_millis(40)).is_err());
        assert!(rx.reset(11,|g|g==1 && cmd.send(11).is_ok()));
        assert_eq!(done.recv_timeout(Duration::from_secs(2)).unwrap(),1);
        assert_eq!(done.recv_timeout(Duration::from_secs(2)).unwrap(),2);
        assert_eq!(rx.try_recv(),Some(99)); assert_eq!(rx.try_recv(),None);
        worker.join().unwrap();
    }

    #[test]
    fn lifecycle_events_survive_flush_and_failed_dispatch_changes_nothing() {
        let _scope=Scope::enter(); let (tx,rx)=channel(3,4);
        tx.send(None,"ready").unwrap(); tx.send(Some((3,0)),"old").unwrap();
        assert!(!rx.reset(4,|_|false));
        assert_eq!(rx.shared.state.lock().unwrap().serial,3);
        assert!(rx.reset(4,|_|true));
        tx.send(Some((3,0)),"late").unwrap(); tx.send(Some((4,1)),"new").unwrap();
        tx.send(None,"error").unwrap();
        assert_eq!(rx.try_recv(),Some("ready")); assert_eq!(rx.try_recv(),Some("new"));
        assert_eq!(rx.try_recv(),Some("error")); assert_eq!(rx.try_recv(),None);
    }
    #[test]
    fn startup_failure_is_delivered_even_without_a_blood_policy_call() {
        let _scope=Scope::enter(); let (tx,rx)=channel(1,4);
        tx.startup_failure("initialization failed");
        assert_eq!(rx.try_recv(),Some("initialization failed"));
    }
    #[test]
    fn successive_seek_serials_discard_intermediate_generation() {
        let _scope=Scope::enter(); let (tx,rx)=channel(1,4); let (commands,requests)=mpsc::channel();
        tx.send(None,"ready").unwrap(); tx.send(Some((1,0)),"first").unwrap();
        assert!(rx.reset(2,|_|commands.send(2).is_ok()));
        tx.send(Some((2,1)),"intermediate").unwrap();
        assert!(rx.reset(3,|_|commands.send(3).is_ok()));
        tx.send(Some((2,1)),"late").unwrap(); tx.send(Some((3,2)),"latest").unwrap();
        assert_eq!(requests.try_recv().unwrap(),2); assert_eq!(requests.try_recv().unwrap(),3);
        assert_eq!(rx.try_recv(),Some("ready")); assert_eq!(rx.try_recv(),Some("latest"));
        assert_eq!(rx.try_recv(),None);
    }
    #[test]
    fn repeated_serial_still_flushes_the_previous_generation() {
        let _scope=Scope::enter(); let (tx,rx)=channel(7,4);
        tx.send(Some((7,0)),"old").unwrap();
        assert!(rx.reset(7,|g|g==1));
        tx.send(Some((7,0)),"late old").unwrap();
        tx.send(Some((7,1)),"new").unwrap();
        assert_eq!(rx.try_recv(),Some("new")); assert_eq!(rx.try_recv(),None);
    }
    #[test]
    fn repeated_serial_wakes_and_discards_a_blocked_old_generation() {
        let _scope=Scope::enter(); let (tx,rx)=channel(7,1); let (sent,done)=mpsc::channel();
        let worker=thread::spawn(move || {
            let _scope=Scope::enter(); tx.send(Some((7,0)),1).unwrap(); sent.send(0).unwrap();
            tx.send(Some((7,0)),2).unwrap(); tx.send(Some((7,1)),3).unwrap(); sent.send(1).unwrap();
        });
        done.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(done.recv_timeout(Duration::from_millis(40)).is_err());
        assert!(rx.reset(7,|g|g==1)); done.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(rx.try_recv(),Some(3)); assert_eq!(rx.try_recv(),None);
        worker.join().unwrap();
    }

    #[test]
    fn dropping_consumer_wakes_a_blocked_producer() {
        let _scope=Scope::enter(); let (tx,rx)=channel(1,1); let (ready,wait)=mpsc::channel();
        let worker=thread::spawn(move || {
            let _scope=Scope::enter(); tx.send(Some((1,0)),1).unwrap(); ready.send(()).unwrap();
            tx.send(Some((1,0)),2).is_err()
        });
        wait.recv_timeout(Duration::from_secs(2)).unwrap();
        drop(rx); assert!(worker.join().unwrap());
    }

    struct Owned {id:u8,dropped:Arc<AtomicUsize>}
    impl Drop for Owned { fn drop(&mut self) { self.dropped.fetch_add(1,Ordering::SeqCst); } }
    #[test]
    fn flush_releases_owned_events_once_without_cloning() {
        let _scope=Scope::enter(); let count=Arc::new(AtomicUsize::new(0)); let (tx,rx)=channel(1,4);
        tx.send(Some((1,0)),Owned{id:1,dropped:count.clone()}).ok().unwrap();
        tx.send(Some((1,0)),Owned{id:2,dropped:count.clone()}).ok().unwrap();
        assert!(rx.reset(2,|_|true)); assert_eq!(count.load(Ordering::SeqCst),2);
        tx.send(Some((2,1)),Owned{id:3,dropped:count.clone()}).ok().unwrap();
        let item=rx.try_recv().unwrap(); assert_eq!(item.id,3); drop(item);
        assert_eq!(count.load(Ordering::SeqCst),3);
    }
}
