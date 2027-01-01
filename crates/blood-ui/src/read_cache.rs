//! Bounded, synchronous, seekable read cache. Blood owns page policy.
use std::io::{self, Read, Seek, SeekFrom};
#[cfg(test)] use std::ops::Range;
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};

unsafe extern "C" {
    fn redux_read_cache_hit(rows:*const u64,n:usize,pos:u64,out:*mut u64,out_n:usize)->u32;
    fn redux_read_cache_page(rows:*const u64,n:usize,pos:u64,demand:u64,capacity:u64,streak:u64,next:u64,valid:u32,out:*mut u64,out_len:usize)->u64;
    fn redux_read_cache_seek_plan(rows:*const u64,n:usize,pos:u64,known:u32,mode:u32,amount:u64,negative:u32,out:*mut u64,out_len:usize)->u32;
    fn redux_read_cache_source_seek(physical:u64,known:u32,target:u64)->u32;
    fn redux_read_cache_position_moved(old:u64,new:u64)->u32;
    fn redux_read_cache_replace(rows:*const u64,n:usize,used:u64,capacity:u64,incoming:u64)->u64;
    fn redux_read_cache_segment(request:u64,available:u64)->u64;
    fn redux_read_cache_advance(pos:u64,count:u64,available:u64,out:*mut u64,out_n:usize)->u32;
    fn redux_read_cache_next_age(age:u64)->u64;
    fn redux_read_cache_rebase_ages(rows:*const u64,n:usize,out:*mut u64,out_n:usize)->u64;
    fn redux_read_cache_generation_valid(planned:u64,current:u64)->u32;
    fn redux_read_cache_cancel(cancelled:u32)->u32;
    fn redux_read_cache_route(capacity:u64)->u32;
    fn redux_read_cache_fault(kind:u32,failures:u32)->u32;
    fn redux_reader_http_cache_eof(rows:*const u64,n:usize,pos:u64)->u32;
    #[cfg(test)]
    fn redux_read_cache_sparse(rows:*const u64,n:usize)->u32;
    #[cfg(test)]
    fn redux_read_cache_source_sparse(ranges:*const u64,n:usize)->u32;
}

/// Classify caller-supplied logical source extents. Overlaps and adjacency are
/// contiguous; invalid ranges are conservatively classified as sparse.
#[cfg(test)] fn source_is_sparse(ranges:&[Range<u64>])->bool {
    let mut sorted=ranges.to_vec();
    sorted.sort_unstable_by_key(|r|r.start);
    let mut flat=Vec::with_capacity(sorted.len().saturating_mul(2));
    for range in sorted { flat.push(range.start); flat.push(range.end); }
    unsafe { redux_read_cache_source_sparse(flat.as_ptr(),flat.len()) != 0 }
}

struct Window { start:u64, bytes:Box<[u8]>, age:u64 }
#[cfg(test)] const MAX_WINDOWS:usize=1024;

#[cfg(test)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats { pub seek_hits:u64, pub seek_misses:u64, pub read_hits:u64, pub pages_loaded:u64 }

pub struct Cached<R:Read+Seek> {
    reader:R,
    capacity:usize,
    windows:Vec<Window>,
    used:usize,
    pos:Option<u64>,
    physical:Option<u64>,
    generation:u64,
    tick:u64,
    streak:u64,
    last_end:Option<u64>,
    cancel:Arc<AtomicBool>,
    #[cfg(test)]
    stats:Stats,
}

impl<R:Read+Seek> Cached<R> {
    #[cfg(test)]
    pub fn new(reader:R,capacity:usize)->Self {
        Self::with_cancel(reader, capacity, Arc::new(AtomicBool::new(false)))
    }

    pub fn with_cancel(reader:R,capacity:usize,cancel:Arc<AtomicBool>)->Self {
        Self { reader,capacity,windows:Vec::new(),used:0,pos:None,physical:None,generation:0,tick:0,streak:0,last_end:None,cancel,#[cfg(test)] stats:Stats::default() }
    }

    /// Cooperative cancellation: callers may set this flag from another thread.
    #[cfg(test)] fn cancel_handle(&self)->Arc<AtomicBool> { self.cancel.clone() }
    #[cfg(test)] fn clear_cancel(&self) { self.cancel.store(false,Ordering::Release); }
    #[cfg(test)] fn stats(&self)->Stats { self.stats }
    #[cfg(test)] fn cached_bytes(&self)->usize { self.used }
    #[cfg(test)] fn capacity(&self)->usize { self.capacity }
    #[cfg(test)] fn clear(&mut self) { self.windows.clear(); self.used=0; self.streak=0; self.last_end=None; }

    fn check_cancel(&mut self)->io::Result<()> {
        if unsafe {redux_read_cache_cancel(self.cancel.load(Ordering::Acquire) as u32)}!=0 {
            let e=io::Error::new(io::ErrorKind::Interrupted,"cache read canceled");
            self.source_fault(&e,0);
            Err(e)
        } else { Ok(()) }
    }
    fn position(&mut self)->io::Result<u64> {
        if let Some(pos)=self.pos { return Ok(pos); }
        let pos=match self.reader.stream_position() { Ok(pos)=>pos, Err(e)=>{self.source_fault(&e,2); return Err(e)} };
        self.pos=Some(pos);
        self.physical=Some(pos);
        Ok(pos)
    }
    fn rows(&self)->Vec<u64> {
        let mut rows=Vec::with_capacity(self.windows.len().saturating_mul(3));
        for w in &self.windows { rows.extend_from_slice(&[w.start,w.bytes.len() as u64,w.age]); }
        rows
    }
    fn hit(&self,pos:u64)->Option<(usize,usize,usize)> {
        let rows=self.rows();
        let mut out=[0;3];
        if unsafe { redux_read_cache_hit(rows.as_ptr(),rows.len(),pos,out.as_mut_ptr(),out.len()) } == 0 { return None; }
        Some((usize::try_from(out[0]).ok()?,usize::try_from(out[1]).ok()?,usize::try_from(out[2]).ok()?))
    }
    fn advance(pos:u64,count:usize,available:usize)->io::Result<u64> {
        let mut out=[0u64;1];
        if unsafe {redux_read_cache_advance(pos,count as u64,available as u64,out.as_mut_ptr(),out.len())}==0 {
            return Err(io::Error::new(io::ErrorKind::InvalidData,"invalid reader range"));
        }
        Ok(out[0])
    }
    fn next_age(&mut self)->io::Result<u64> {
        let mut age=unsafe {redux_read_cache_next_age(self.tick)};
        if age==u64::MAX {
            let rows=self.rows(); let mut ages=vec![0u64;self.windows.len()];
            age=unsafe {redux_read_cache_rebase_ages(rows.as_ptr(),rows.len(),ages.as_mut_ptr(),ages.len())};
            if age==0 {return Err(io::Error::other("invalid cache LRU state"));}
            for (window,age) in self.windows.iter_mut().zip(ages) {window.age=age;}
        }
        self.tick=age;
        Ok(age)
    }
    fn touch(&mut self,index:usize)->io::Result<()> {
        let age=self.next_age()?;
        self.windows.get_mut(index).ok_or_else(||io::Error::other("invalid cache hit"))?.age=age;
        Ok(())
    }
    fn source_fault(&mut self,error:&io::Error,failures:u32)->bool {
        let kind=match error.kind() {
            io::ErrorKind::ConnectionReset=>1,
            io::ErrorKind::Interrupted | io::ErrorKind::ConnectionAborted=>2,
            io::ErrorKind::WouldBlock=>3,
            _=>4,
        };
        let action=unsafe { redux_read_cache_fault(kind,failures) };
        if action & 1 != 0 {
            self.windows.clear(); self.used=0; self.physical=None;
            self.generation=self.generation.wrapping_add(1);
            self.streak=0; self.last_end=None;
        }
        action & 2 != 0
    }
    fn seek_source(&mut self,from:SeekFrom)->io::Result<u64> {
        let mut failures=0;
        loop {
            self.check_cancel()?;
            match self.reader.seek(from) {
                Ok(pos)=>{self.check_cancel()?; self.physical=Some(pos); return Ok(pos)},
                Err(e)=>{
                    let retry=self.source_fault(&e,failures);
                    if !retry { return Err(e); }
                    failures+=1;
                }
            }
        }
    }
    fn read_source(&mut self,pos:u64,out:&mut [u8])->io::Result<usize> {
        let mut failures=0;
        loop {
            self.check_cancel()?;
            self.source_position(pos)?;
            self.check_cancel()?;
            match self.reader.read(out) {
                Ok(n)=>{
                    let end=match Self::advance(pos,n,out.len()) {
                        Ok(end)=>end,
                        Err(e)=>{self.source_fault(&e,failures); return Err(e)}
                    };
                    self.check_cancel()?;
                    self.physical=Some(end);
                    return Ok(n);
                },
                Err(e)=>{
                    let retry=self.source_fault(&e,failures);
                    if !retry { return Err(e); }
                    failures+=1;
                }
            }
        }
    }
    /// Cached byte ranges, sorted and coalesced for inspection.
    #[cfg(test)] fn coverage(&self)->Vec<Range<u64>> {
        let mut ranges:Vec<_>=self.windows.iter().map(|w|w.start..w.start+w.bytes.len() as u64).collect();
        ranges.sort_unstable_by_key(|r|r.start);
        let mut merged:Vec<Range<u64>>=Vec::new();
        for range in ranges {
            if let Some(last)=merged.last_mut() { if range.start <= last.end { last.end=last.end.max(range.end); continue; } }
            merged.push(range);
        }
        merged
    }
    /// True when the cache holds multiple separated source ranges; this does
    /// not claim to detect sparse filesystem allocation or physical holes.
    #[cfg(test)] fn is_sparse(&self)->bool {
        let rows=self.rows();
        unsafe { redux_read_cache_sparse(rows.as_ptr(),rows.len()) != 0 }
    }

    /// Read a page at `pos` without changing the logical cursor. The operation
    /// is cooperative; an already-blocking underlying Read cannot be aborted.
    fn prefetch(&mut self,pos:u64,demand:usize)->io::Result<usize> {
        self.check_cancel()?;
        self.position()?;
        if unsafe {redux_read_cache_segment(demand as u64,self.capacity as u64)}==0 { return Ok(0); }
        if let Some((i,_,n))=self.hit(pos) {
            self.touch(i)?;
            return Ok(unsafe {redux_read_cache_segment(demand as u64,n as u64)} as usize);
        }
        let rows=self.rows();
        let generation=self.generation;
        let mut planned=[0u64;1];
        let len=unsafe { redux_read_cache_page(rows.as_ptr(),rows.len(),pos,demand as u64,self.capacity as u64,self.streak,self.last_end.unwrap_or(0),self.last_end.is_some() as u32,planned.as_mut_ptr(),planned.len()) };
        let len=usize::try_from(len).map_err(|_|io::Error::new(io::ErrorKind::InvalidInput,"page too large"))?;
        if len==0 { return Ok(0); }
        let mut bytes=vec![0;len];
        let n=self.read_source(pos,&mut bytes)?;
        self.check_cancel()?;
        if n==0 {
            let rows=self.rows();
            if unsafe {redux_reader_http_cache_eof(rows.as_ptr(),rows.len(),pos)}!=0 {
                let error=io::Error::new(io::ErrorKind::UnexpectedEof,"source ended before previously cached data");
                self.source_fault(&error,2);
                return Err(error);
            }
            return Ok(0);
        }
        bytes.truncate(n);
        loop {
            self.check_cancel()?;
            let rows=self.rows();
            let i=unsafe { redux_read_cache_replace(rows.as_ptr(),rows.len(),self.used as u64,self.capacity as u64,n as u64) };
            if i==u64::MAX { break; }
            let i=usize::try_from(i).ok().filter(|i|*i<self.windows.len()).ok_or_else(||io::Error::other("invalid cache eviction"))?;
            self.used-=self.windows.swap_remove(i).bytes.len();
        }
        let age=self.next_age()?;
        self.check_cancel()?;
        self.windows.push(Window { start:pos,bytes:bytes.into_boxed_slice(),age });
        self.used+=n;
        if unsafe {redux_read_cache_generation_valid(generation,self.generation)}!=0 { self.streak=planned[0]; }
        #[cfg(test)] { self.stats.pages_loaded=self.stats.pages_loaded.saturating_add(1); }
        Ok(n)
    }
    fn source_position(&mut self,pos:u64)->io::Result<()> {
        if unsafe { redux_read_cache_source_seek(self.physical.unwrap_or(0),self.physical.is_some() as u32,pos) } == 0 { return Ok(()); }
        let actual=self.seek_source(SeekFrom::Start(pos))?;
        if unsafe {redux_read_cache_source_seek(actual,1,pos)}!=0 {
            let e=io::Error::new(io::ErrorKind::InvalidData,"source seek returned a different position");
            self.source_fault(&e,2);
            return Err(e);
        }
        Ok(())
    }
}

impl<R:Read+Seek> Read for Cached<R> {
    fn read(&mut self,out:&mut [u8])->io::Result<usize> {
        if out.is_empty() { return Ok(0); }
        self.check_cancel()?;
        let pos=self.position()?;
        if let Some((i,offset,available))=self.hit(pos) {
            let n=unsafe { redux_read_cache_segment(out.len() as u64,available as u64) } as usize;
            let end=Self::advance(pos,n,available)?;
            self.touch(i)?;
            self.check_cancel()?;
            out[..n].copy_from_slice(&self.windows[i].bytes[offset..offset+n]);
            self.pos=Some(end);
            self.last_end=self.pos;
            #[cfg(test)] { self.stats.read_hits=self.stats.read_hits.saturating_add(1); }
            return Ok(n);
        }
        if unsafe {redux_read_cache_route(self.capacity as u64)}==0 {
            let n=self.read_source(pos,out)?;
            self.pos=Some(Self::advance(pos,n,out.len())?);
            self.physical=self.pos;
            self.last_end=self.pos;
            return Ok(n);
        }
        if self.prefetch(pos,out.len())?==0 { return Ok(0); }
        let (i,offset,available)=self.hit(pos).ok_or_else(||io::Error::other("cache page unavailable"))?;
        let n=unsafe { redux_read_cache_segment(out.len() as u64,available as u64) } as usize;
        let end=Self::advance(pos,n,available)?;
        self.touch(i)?;
        self.check_cancel()?;
        out[..n].copy_from_slice(&self.windows[i].bytes[offset..offset+n]);
        self.pos=Some(end);
        self.last_end=self.pos;
        Ok(n)
    }
}

impl<R:Read+Seek> Seek for Cached<R> {
    fn seek(&mut self,from:SeekFrom)->io::Result<u64> {
        self.check_cancel()?;
        let (mode,amount,negative)=match from {
            SeekFrom::Start(pos)=>(0,pos,0),
            SeekFrom::Current(delta)=>(1,delta.unsigned_abs(),u32::from(delta<0)),
            SeekFrom::End(delta)=>{
                let before=self.pos.unwrap_or(0);
                let known=self.pos.is_some() as u32;
                let pos=self.seek_source(SeekFrom::End(delta))?;
                let rows=self.rows(); let mut plan=[0u64;3];
                let action=unsafe { redux_read_cache_seek_plan(rows.as_ptr(),rows.len(),before,known,0,pos,0,plan.as_mut_ptr(),plan.len()) };
                if action==2 { self.touch(plan[1] as usize)?; #[cfg(test)] { self.stats.seek_hits=self.stats.seek_hits.saturating_add(1); } }
                else if action==3 { #[cfg(test)] { self.stats.seek_misses=self.stats.seek_misses.saturating_add(1); } }
                self.check_cancel()?;
                if plan[2]!=0 { self.last_end=None; self.streak=0; }
                self.pos=Some(pos);
                return Ok(pos);
            }
        };
        let before=if mode==1 { self.position()? } else { self.pos.unwrap_or(0) };
        let known=self.pos.is_some() as u32;
        let rows=self.rows(); let mut plan=[0u64;3];
        let action=unsafe { redux_read_cache_seek_plan(rows.as_ptr(),rows.len(),before,known,mode,amount,negative,plan.as_mut_ptr(),plan.len()) };
        let actual=match action {
            0=>return Err(io::Error::new(io::ErrorKind::InvalidInput,"invalid seek")),
            1=>before,
            2=>{self.touch(plan[1] as usize)?; #[cfg(test)] { self.stats.seek_hits=self.stats.seek_hits.saturating_add(1); } plan[0]},
            3=>{
                let pos=self.seek_source(SeekFrom::Start(plan[0]))?;
                #[cfg(test)] { self.stats.seek_misses=self.stats.seek_misses.saturating_add(1); }
                pos
            },
            _=>return Err(io::Error::other("invalid cache seek plan")),
        };
        self.check_cancel()?;
        if unsafe { redux_read_cache_position_moved(before,actual) } != 0 { self.last_end=None; self.streak=0; }
        self.pos=Some(actual);
        Ok(actual)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn bytes(n:usize)->Vec<u8> { (0..n).map(|i| ((i*31+i/11)%251) as u8).collect() }

    #[test]
    fn discontinuous_reads_seek_hits_coverage_and_eviction() {
        let data=bytes(200_000);
        let mut c=Cached::new(Cursor::new(data.clone()),32_768);
        let mut expected=Cursor::new(data);
        for (pos,n) in [(0,97),(30_000,151),(5,80),(90_000,500),(30_010,30),(199_900,100),(210_000,10),(0,20)] {
            assert_eq!(c.seek(SeekFrom::Start(pos)).unwrap(),expected.seek(SeekFrom::Start(pos)).unwrap());
            let mut a=vec![0;n]; let mut b=vec![0;n];
            let x=c.read(&mut a).unwrap(); let y=expected.read(&mut b).unwrap();
            assert_eq!(x,y); assert_eq!(&a[..x],&b[..y]);
            assert!(c.cached_bytes()<=c.capacity());
        }
        assert!(c.stats().seek_hits>0);
        assert!(c.stats().pages_loaded>1);
        let mut c=Cached::new(Cursor::new(bytes(100_000)),32_768);
        c.prefetch(0,10).unwrap(); c.prefetch(30_000,10).unwrap();
        assert!(c.is_sparse());
        assert_eq!(c.coverage(),vec![0..10,30_000..30_010]);
        c.prefetch(10,1).unwrap();
        assert_eq!(c.coverage(),vec![0..11,30_000..30_010]);
        c.clear(); assert!(!c.is_sparse()); assert!(c.coverage().is_empty());
        c.read(&mut [0;1]).unwrap(); c.read(&mut [0;1]).unwrap();
        assert_eq!(c.coverage(),vec![0..4097]);
        assert!(!source_is_sparse(&[20..30,0..10,5..21]));
        assert!(source_is_sparse(&[20..30,0..10]));
        assert!(source_is_sparse(&[10..2]));
    }

    struct Limited { data:Cursor<Vec<u8>>, short:usize, fail_read:bool, fail_seek:Option<u64> }
    impl Read for Limited {
        fn read(&mut self,b:&mut [u8])->io::Result<usize> {
            if self.fail_read { return Err(io::Error::other("read fault")); }
            let n=b.len().min(self.short);
            self.data.read(&mut b[..n])
        }
    }
    impl Seek for Limited {
        fn seek(&mut self,s:SeekFrom)->io::Result<u64> {
            if matches!(s,SeekFrom::Start(p) if Some(p)==self.fail_seek) { return Err(io::Error::other("seek fault")); }
            self.data.seek(s)
        }
    }

    #[test]
    fn short_reads_and_source_failures_preserve_logical_position() {
        let src=Limited { data:Cursor::new(bytes(1000)),short:3,fail_read:false,fail_seek:Some(250) };
        let mut c=Cached::new(src,32);
        let mut buf=[0u8;11];
        c.read_exact(&mut buf).unwrap(); assert_eq!(&buf,&bytes(1000)[..11]);
        assert!(c.seek(SeekFrom::Start(250)).is_err());
        assert_eq!(c.stream_position().unwrap(),11);
        let mut fail=Cached::new(Limited {data:Cursor::new(bytes(10)),short:5,fail_read:true,fail_seek:None},32);
        assert!(fail.read(&mut buf).is_err());
        assert_eq!(fail.stream_position().unwrap(),0);
        assert!(fail.coverage().is_empty());
        assert!(c.seek(SeekFrom::Current(-100)).is_err());
        assert_eq!(c.stream_position().unwrap(),11);
        let mut existing=Cursor::new(bytes(100)); existing.set_position(17);
        let mut cached=Cached::new(existing,16);
        assert_eq!(cached.stream_position().unwrap(),17);
        assert_eq!(cached.read(&mut buf[..3]).unwrap(),3);
        assert_eq!(&buf[..3],&bytes(100)[17..20]);
    }

    struct Resettable {
        data:Arc<std::sync::Mutex<Vec<u8>>>, pos:u64,
        read_failures:Arc<std::sync::atomic::AtomicUsize>,
        seek_failures:Arc<std::sync::atomic::AtomicUsize>,
        reads:Arc<std::sync::atomic::AtomicUsize>,
    }
    impl Read for Resettable {
        fn read(&mut self,out:&mut[u8])->io::Result<usize> {
            use std::sync::atomic::Ordering;
            self.reads.fetch_add(1,Ordering::SeqCst);
            if self.read_failures.load(Ordering::SeqCst)>0 {
                self.read_failures.fetch_sub(1,Ordering::SeqCst);
                self.pos=999;
                return Err(io::Error::new(io::ErrorKind::ConnectionReset,"synthetic reset"));
            }
            let data=self.data.lock().unwrap();
            let start=(self.pos as usize).min(data.len());
            let n=out.len().min(data.len()-start);
            out[..n].copy_from_slice(&data[start..start+n]); self.pos+=n as u64; Ok(n)
        }
    }
    impl Seek for Resettable {
        fn seek(&mut self,from:SeekFrom)->io::Result<u64> {
            use std::sync::atomic::Ordering;
            if self.seek_failures.load(Ordering::SeqCst)>0 {
                self.seek_failures.fetch_sub(1,Ordering::SeqCst);
                self.pos=999;
                return Err(io::Error::new(io::ErrorKind::ConnectionReset,"synthetic seek reset"));
            }
            let value=match from {
                SeekFrom::Start(p)=>p as i128,
                SeekFrom::Current(n)=>self.pos as i128+n as i128,
                SeekFrom::End(n)=>self.data.lock().unwrap().len() as i128+n as i128,
            };
            self.pos=u64::try_from(value).map_err(|_|io::Error::new(io::ErrorKind::InvalidInput,"negative seek"))?; Ok(self.pos)
        }
    }
    #[test]
    fn reset_retries_exact_position_and_invalidates_stale_windows() {
        use std::sync::atomic::{AtomicUsize,Ordering};
        let data=Arc::new(std::sync::Mutex::new(bytes(2000)));
        let reads=Arc::new(AtomicUsize::new(0));
        let read_failures=Arc::new(AtomicUsize::new(0));
        let seek_failures=Arc::new(AtomicUsize::new(0));
        let mut c=Cached::new(Resettable {data:data.clone(),pos:0,read_failures:read_failures.clone(),seek_failures:seek_failures.clone(),reads:reads.clone()},4096);
        let mut out=[0u8;16]; c.read_exact(&mut out).unwrap();
        data.lock().unwrap()[0]=222;
        seek_failures.store(1,Ordering::SeqCst);
        assert_eq!(c.seek(SeekFrom::Start(100)).unwrap(),100);
        read_failures.store(2,Ordering::SeqCst);
        c.read_exact(&mut out).unwrap();
        assert_eq!(&out,&bytes(2000)[100..116]);
        assert_eq!(reads.load(Ordering::SeqCst),4);
        c.seek(SeekFrom::Start(0)).unwrap();
        c.read_exact(&mut out[..1]).unwrap(); assert_eq!(out[0],222);
        c.seek(SeekFrom::Start(500)).unwrap();
        read_failures.store(3,Ordering::SeqCst);
        let before=reads.load(Ordering::SeqCst);
        assert_eq!(c.read(&mut out).unwrap_err().kind(),io::ErrorKind::ConnectionReset);
        assert_eq!(reads.load(Ordering::SeqCst)-before,3);
        assert_eq!(c.stream_position().unwrap(),500);
        c.read_exact(&mut out).unwrap(); assert_eq!(&out,&bytes(2000)[500..516]);
    }
    #[test]
    fn earlier_eof_invalidates_cached_later_bytes() {
        use std::sync::atomic::AtomicUsize;
        let data=Arc::new(std::sync::Mutex::new(bytes(100)));
        let mut c=Cached::new(Resettable {data:data.clone(),pos:0,read_failures:Arc::new(AtomicUsize::new(0)),seek_failures:Arc::new(AtomicUsize::new(0)),reads:Arc::new(AtomicUsize::new(0))},128);
        c.seek(SeekFrom::Start(80)).unwrap(); let mut out=[0;8]; c.read_exact(&mut out).unwrap();
        c.seek(SeekFrom::Start(60)).unwrap(); data.lock().unwrap().truncate(50);
        assert_eq!(c.read(&mut out).unwrap_err().kind(),io::ErrorKind::UnexpectedEof);
        assert!(c.coverage().is_empty());
        c.seek(SeekFrom::Start(0)).unwrap(); c.read_exact(&mut out).unwrap(); assert_eq!(&out,&bytes(100)[..8]);
    }
    struct WouldBlockOnce { data:Cursor<Vec<u8>>, calls:usize }
    impl Read for WouldBlockOnce {
        fn read(&mut self,b:&mut[u8])->io::Result<usize> {
            self.calls+=1;
            if self.calls==1 { Err(io::Error::from(io::ErrorKind::WouldBlock)) } else { self.data.read(b) }
        }
    }
    impl Seek for WouldBlockOnce { fn seek(&mut self,f:SeekFrom)->io::Result<u64> {self.data.seek(f)} }
    #[test]
    fn would_block_is_not_treated_as_eof_or_spun_on() {
        let mut c=Cached::new(WouldBlockOnce {data:Cursor::new(vec![42]),calls:0},32);
        let mut b=[0]; assert_eq!(c.read(&mut b).unwrap_err().kind(),io::ErrorKind::WouldBlock);
        assert_eq!(c.reader.calls,1); assert_eq!(c.stream_position().unwrap(),0);
        assert_eq!(c.read(&mut b).unwrap(),1); assert_eq!(b[0],42);
    }
    struct InterruptedSource { ready:Option<std::sync::mpsc::Sender<()>>, release:std::sync::mpsc::Receiver<()>, data:Cursor<Vec<u8>> }
    impl Read for InterruptedSource {
        fn read(&mut self,out:&mut[u8])->io::Result<usize> {
            if let Some(ready)=self.ready.take() {
                ready.send(()).unwrap(); self.release.recv().unwrap();
                return Err(io::Error::new(io::ErrorKind::Interrupted,"cooperative abort"));
            }
            self.data.read(out)
        }
    }
    impl Seek for InterruptedSource { fn seek(&mut self,f:SeekFrom)->io::Result<u64> {self.data.seek(f)} }
    #[test]
    fn cooperative_source_abort_returns_promptly_then_recovers() {
        use std::{sync::mpsc, time::{Duration,Instant}};
        let (ready_tx,ready_rx)=mpsc::channel(); let (release_tx,release_rx)=mpsc::channel(); let (done_tx,done_rx)=mpsc::channel();
        let t=std::thread::spawn(move || {
            let mut c=Cached::new(InterruptedSource {ready:Some(ready_tx),release:release_rx,data:Cursor::new(vec![9,8,7])},16);
            let mut out=[0;3]; let error=c.read(&mut out).unwrap_err();
            let recovery=c.read(&mut out).unwrap();
            done_tx.send((error.kind(),recovery,out)).unwrap();
        });
        ready_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let start=Instant::now(); release_tx.send(()).unwrap();
        let (kind,n,out)=done_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let elapsed=start.elapsed(); println!("cooperative abort and recovery latency: {:?}",elapsed);
        assert_eq!(kind,io::ErrorKind::Interrupted); assert_eq!(n,3); assert_eq!(out,[9,8,7]);
        t.join().unwrap();
    }

    #[derive(Default)]
    struct Trace { seeks:Vec<SeekFrom>, reads:Vec<usize> }
    struct Traced { data:Cursor<Vec<u8>>, trace:Arc<std::sync::Mutex<Trace>> }
    impl Read for Traced {
        fn read(&mut self,out:&mut [u8])->io::Result<usize> {
            self.trace.lock().unwrap().reads.push(out.len());
            self.data.read(out)
        }
    }
    impl Seek for Traced {
        fn seek(&mut self,from:SeekFrom)->io::Result<u64> {
            self.trace.lock().unwrap().seeks.push(from);
            self.data.seek(from)
        }
    }
    #[test]
    fn random_reads_do_not_prefetch_or_repeat_source_seeks() {
        let trace=Arc::new(std::sync::Mutex::new(Trace::default()));
        let mut c=Cached::new(Traced {data:Cursor::new(bytes(50_000)),trace:trace.clone()},16_384);
        c.seek(SeekFrom::Start(1000)).unwrap();
        assert_eq!(c.read(&mut [0;1]).unwrap(),1);
        let seek_count=trace.lock().unwrap().seeks.len();
        assert_eq!(trace.lock().unwrap().reads,vec![1]);
        for _ in 0..10 { c.seek(SeekFrom::Start(1000)).unwrap(); c.read(&mut [0;1]).unwrap(); }
        assert_eq!(trace.lock().unwrap().seeks.len(),seek_count);
        assert_eq!(trace.lock().unwrap().reads,vec![1]);
        c.seek(SeekFrom::Start(10_000)).unwrap();
        assert_eq!(c.read(&mut [0;1]).unwrap(),1);
        assert_eq!(trace.lock().unwrap().reads,vec![1,1]);
        assert_eq!(c.read(&mut [0;1]).unwrap(),1);
        assert_eq!(trace.lock().unwrap().reads,vec![1,1,4096]);
    }
    struct ShiftSeek(Cursor<Vec<u8>>);
    impl Read for ShiftSeek { fn read(&mut self,b:&mut [u8])->io::Result<usize> { self.0.read(b) } }
    impl Seek for ShiftSeek {
        fn seek(&mut self,from:SeekFrom)->io::Result<u64> {
            match from { SeekFrom::Start(p)=>self.0.seek(SeekFrom::Start(p+1)), other=>self.0.seek(other) }
        }
    }
    #[test]
    fn inexact_source_seek_never_mislabels_cached_bytes() {
        let input=bytes(100);
        let mut c=Cached::new(ShiftSeek(Cursor::new(input.clone())),64);
        assert_eq!(c.read(&mut [0;1]).unwrap(),1);
        assert_eq!(c.seek(SeekFrom::Start(50)).unwrap(),51);
        let mut byte=[0]; assert_eq!(c.read(&mut byte).unwrap(),1); assert_eq!(byte[0],input[51]);
        c.seek(SeekFrom::Start(0)).unwrap();
        assert_eq!(c.read(&mut byte).unwrap(),1);
        assert_eq!(c.read(&mut byte).unwrap_err().kind(),io::ErrorKind::InvalidData);
        assert_eq!(c.stream_position().unwrap(),1);
    }
    struct NoCurrent(Cursor<Vec<u8>>);
    impl Read for NoCurrent { fn read(&mut self,b:&mut [u8])->io::Result<usize> { self.0.read(b) } }
    impl Seek for NoCurrent {
        fn seek(&mut self,from:SeekFrom)->io::Result<u64> {
            if matches!(from,SeekFrom::Current(_)) { return Err(io::Error::other("relative seek unsupported")); }
            self.0.seek(from)
        }
    }
    #[test]
    fn absolute_and_end_seek_do_not_require_relative_seek_support() {
        let mut c=Cached::new(NoCurrent(Cursor::new(bytes(100))),64);
        assert_eq!(c.seek(SeekFrom::Start(20)).unwrap(),20);
        let mut b=[0;2]; c.read_exact(&mut b).unwrap(); assert_eq!(&b,&bytes(100)[20..22]);
        let mut d=Cached::new(NoCurrent(Cursor::new(bytes(100))),64);
        assert_eq!(d.seek(SeekFrom::End(-2)).unwrap(),98);
        d.read_exact(&mut b).unwrap(); assert_eq!(&b,&bytes(100)[98..100]);
    }
    struct MovingFailure(Cursor<Vec<u8>>);
    impl Read for MovingFailure { fn read(&mut self,b:&mut [u8])->io::Result<usize> { self.0.read(b) } }
    impl Seek for MovingFailure {
        fn seek(&mut self,from:SeekFrom)->io::Result<u64> {
            if matches!(from,SeekFrom::Start(50)) {
                self.0.set_position(90);
                return Err(io::Error::other("seek moved then failed"));
            }
            self.0.seek(from)
        }
    }
    #[test]
    fn failing_seek_that_moves_source_is_repositioned_before_next_read() {
        let input=bytes(100);
        let mut c=Cached::new(MovingFailure(Cursor::new(input.clone())),1);
        let mut byte=[0]; c.read_exact(&mut byte).unwrap(); assert_eq!(byte[0],input[0]);
        assert!(c.seek(SeekFrom::Start(50)).is_err());
        c.read_exact(&mut byte).unwrap(); assert_eq!(byte[0],input[1]);
    }

    #[test]
    fn many_short_pages_keep_metadata_bounded() {
        let src=Limited {data:Cursor::new(bytes(1500)),short:1,fail_read:false,fail_seek:None};
        let mut c=Cached::new(src,1_000_000);
        let mut out=vec![0;1200];
        c.read_exact(&mut out).unwrap();
        assert_eq!(out,bytes(1200));
        assert_eq!(c.windows.len(),MAX_WINDOWS);
        assert_eq!(c.cached_bytes(),MAX_WINDOWS);
        c.tick=u64::MAX-1;
        c.seek(SeekFrom::Start(200)).unwrap();
        assert_eq!(c.tick,1025);
        let mut byte=[0]; c.read_exact(&mut byte).unwrap(); assert_eq!(byte[0],bytes(1200)[200]);
    }

    #[test]
    fn fragmented_backward_seeks_match_reference_under_small_budget() {
        let input=bytes(100_000);
        let source=Limited {data:Cursor::new(input.clone()),short:3,fail_read:false,fail_seek:None};
        let mut cached=Cached::new(source,128);
        let mut plain=Cursor::new(input);
        for i in 0..2500u64 {
            let p=if i%2==0 {(i*3571)%99_800} else {99_799-(i*1913)%99_800};
            let n=(i as usize%61)+1;
            assert_eq!(cached.seek(SeekFrom::Start(p)).unwrap(),plain.seek(SeekFrom::Start(p)).unwrap());
            let mut a=vec![0;n]; let mut b=vec![0;n];
            cached.read_exact(&mut a).unwrap(); plain.read_exact(&mut b).unwrap();
            assert_eq!(a,b); assert!(cached.cached_bytes()<=128); assert!(cached.windows.len()<=MAX_WINDOWS);
        }
    }

    #[test]
    fn lru_counter_rebases_and_still_evicts_the_oldest_window() {
        let mut c=Cached::new(Cursor::new(bytes(100)),3);
        c.prefetch(0,1).unwrap(); c.prefetch(10,1).unwrap(); c.prefetch(20,1).unwrap();
        c.tick=u64::MAX-1;
        let mut b=[0]; c.read_exact(&mut b).unwrap(); assert_eq!(b[0],bytes(100)[0]);
        assert_eq!(c.tick,4);
        c.prefetch(30,1).unwrap();
        assert_eq!(c.coverage(),vec![0..1,20..21,30..31]);
        c.seek(SeekFrom::Start(10)).unwrap(); c.read_exact(&mut b).unwrap(); assert_eq!(b[0],bytes(100)[10]);
    }

    #[test]
    fn cancellation_invalidates_fragments_and_resume_preserves_cursor() {
        let data=bytes(1000); let flag=Arc::new(AtomicBool::new(false));
        let mut c=Cached::with_cancel(Cursor::new(data.clone()),64,flag.clone());
        c.seek(SeekFrom::Start(100)).unwrap(); let mut out=[0u8;23];
        c.read_exact(&mut out).unwrap(); assert_eq!(&out,&data[100..123]);
        assert!(!c.coverage().is_empty()); flag.store(true,Ordering::Release);
        assert_eq!(c.read(&mut out).unwrap_err().kind(),io::ErrorKind::Interrupted);
        assert!(c.coverage().is_empty()); assert!(c.cached_bytes()<=64);
        flag.store(false,Ordering::Release);
        assert_eq!(c.stream_position().unwrap(),123);
        c.read_exact(&mut out).unwrap(); assert_eq!(&out,&data[123..146]);
    }

    #[test]
    fn cancellation_is_cooperative_and_zero_capacity_bypasses_cache() {
        let mut c=Cached::new(Cursor::new(bytes(100)),64);
        let flag=c.cancel_handle(); flag.store(true,Ordering::Release);
        assert_eq!(c.prefetch(0,4).unwrap_err().kind(),io::ErrorKind::Interrupted);
        assert!(c.coverage().is_empty());
        c.clear_cancel(); assert_eq!(c.prefetch(0,4).unwrap(),4);
        flag.store(true,Ordering::Release);
        assert_eq!(c.read(&mut [0;4]).unwrap_err().kind(),io::ErrorKind::Interrupted);
        c.clear_cancel(); assert_eq!(c.read(&mut [0;4]).unwrap(),4);
        let mut raw=Cached::new(Cursor::new(bytes(100)),0);
        let mut out=[0u8;12]; raw.read_exact(&mut out).unwrap();
        assert_eq!(&out,&bytes(100)[..12]); assert_eq!(raw.cached_bytes(),0);
    }

    struct CancelOnRead { data:Cursor<Vec<u8>>, flag:Arc<AtomicBool> }
    impl Read for CancelOnRead {
        fn read(&mut self,out:&mut [u8])->io::Result<usize> {
            let n=self.data.read(out)?;
            self.flag.store(true,Ordering::Release);
            Ok(n)
        }
    }
    impl Seek for CancelOnRead { fn seek(&mut self,from:SeekFrom)->io::Result<u64> { self.data.seek(from) } }

    #[test]
    fn cancellation_during_read_discards_the_page() {
        let flag=Arc::new(AtomicBool::new(false));
        let mut c=Cached::new(CancelOnRead {data:Cursor::new(bytes(100)),flag:flag.clone()},100);
        c.cancel=flag;
        assert_eq!(c.prefetch(0,10).unwrap_err().kind(),io::ErrorKind::Interrupted);
        assert_eq!(c.cached_bytes(),0);
        c.clear_cancel();
        assert_eq!(c.stream_position().unwrap(),0);
    }

    #[test]
    fn large_generated_file_matches_direct_reads() {
        let path=std::env::temp_dir().join(format!("redux-cache-{}.bin",std::process::id()));
        {
            use std::io::Write;
            let mut f=std::fs::File::create_new(&path).unwrap();
            let mut block=[0u8;8192];
            for page in 0..1024 {
                for (i, byte) in block.iter_mut().enumerate() {
                    *byte = (i.wrapping_mul(71) ^ (i/251) ^ page ^ (page/256)) as u8;
                }
                f.write_all(&block).unwrap();
            }
        }
        let mut a=Cached::new(std::fs::File::open(&path).unwrap(),131_072);
        let mut b=std::fs::File::open(&path).unwrap();
        for i in 0..180u64 {
            let pos=(i*104729)%8_000_000;
            a.seek(SeekFrom::Start(pos)).unwrap(); b.seek(SeekFrom::Start(pos)).unwrap();
            let mut x=[0u8;2031]; let mut y=[0u8;2031];
            a.read_exact(&mut x).unwrap(); b.read_exact(&mut y).unwrap();
            assert_eq!(x,y); assert!(a.cached_bytes()<=131_072);
        }
        drop((a,b));
        std::fs::remove_file(path).unwrap();
    }
}
