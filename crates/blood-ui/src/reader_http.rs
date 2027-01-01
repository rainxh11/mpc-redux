//! Bounded HTTP byte-range state. This module performs no networking.
use std::{io::{self,Read,Seek,SeekFrom},sync::{Arc,atomic::{AtomicBool,Ordering}}};
#[path="reader_http_net.rs"]
pub(crate) mod net;

unsafe extern "C" {
    fn redux_reader_http_init(state:*mut u64,n:usize)->u32;
    fn redux_reader_http_plan(state:*mut u64,n:usize,demand:u64,cancelled:u32,out:*mut u64,out_n:usize)->u32;
    fn redux_reader_http_seek(state:*mut u64,n:usize,mode:u32,amount:u64,negative:u32,cancelled:u32,out:*mut u64,out_n:usize)->u32;
    fn redux_reader_http_validate(state:*mut u64,n:usize,id:u64,status:u32,headers:*const u8,headers_n:usize,previous:*const u8,previous_n:usize,cancelled:u32,out:*mut u64,out_n:usize)->u32;
    fn redux_reader_http_commit(state:*mut u64,n:usize,id:u64,actual:u64,cancelled:u32)->u32;
    fn redux_reader_http_fault(state:*mut u64,n:usize,failed:u32)->u32;
}

/// A single inclusive range and exact strong If-Range entity tag, if known.
#[derive(Debug)]
pub struct Request<'a> {pub id:u64,pub first:u64,pub last:u64,pub if_range:Option<&'a [u8]>}
/// The body must be framed to this response and return EOF at its boundary.
pub struct Response<B:Read> {pub id:u64,pub status:u32,pub headers:Vec<u8>,pub body:B}
/// The implementation must cap header allocation at 16 KiB and body framing;
/// it may not silently follow redirects or substitute a different resource.
pub trait Transport {type Body:Read; fn get(&mut self,request:Request<'_>)->io::Result<Response<Self::Body>>;}

pub struct RangeReader<T:Transport> {transport:T,state:[u64;15],etag:Vec<u8>,cancel:Arc<AtomicBool>,first:Option<u8>}

impl<T:Transport> RangeReader<T> {
    pub fn new(transport:T,cancel:Arc<AtomicBool>)->io::Result<Self> {
        let mut state=[0u64;15];
        if unsafe{redux_reader_http_init(state.as_mut_ptr(),state.len())}!=1{return Err(invalid("range state"));}
        Ok(Self{transport,state,etag:Vec::new(),cancel,first:None})
    }
    pub fn length(&self)->Option<u64>{(self.state[2]!=0).then_some(self.state[1])}
    pub fn is_poisoned(&self)->bool{self.state[7]!=0}
    /// Establish a known length before passing this reader to `open_reader`.
    pub fn prime(&mut self)->io::Result<u64> {
        self.seek(SeekFrom::Start(0))?;
        let mut first=[0u8;1];
        if self.read(&mut first)?!=1 {return Err(io::Error::new(io::ErrorKind::Unsupported,"empty HTTP media"))}
        self.seek(SeekFrom::Start(0))?;
        let length=self.length().ok_or_else(||io::Error::new(io::ErrorKind::Unsupported,"server did not report a total length"))?;
        self.first=Some(first[0]);
        Ok(length)
    }
    fn cancelled(&self)->u32{self.cancel.load(Ordering::Acquire) as u32}
    fn check_cancel(&self)->io::Result<()> {if self.cancelled()!=0 {Err(io::Error::new(io::ErrorKind::Interrupted,"range read cancelled"))}else{Ok(())}}
}
fn invalid(message:&'static str)->io::Error{io::Error::new(io::ErrorKind::InvalidData,message)}

impl<T:Transport> RangeReader<T> {
    fn read_inner(&mut self,out:&mut[u8])->io::Result<usize>{
        if out.is_empty(){return Ok(0)}
        let mut plan=[0u64;3]; let cancelled=self.cancelled();
        let action=unsafe{redux_reader_http_plan(self.state.as_mut_ptr(),self.state.len(),out.len() as u64,cancelled,plan.as_mut_ptr(),plan.len())};
        match action {0=>return Ok(0),2=>return Err(io::Error::new(io::ErrorKind::Interrupted,"range read cancelled")),1=>{},_=>return Err(invalid("range state is unavailable"))}
        self.check_cancel()?;
        let request=Request{id:plan[0],first:plan[1],last:plan[2],if_range:(!self.etag.is_empty()).then_some(self.etag.as_slice())};
        let mut response=self.transport.get(request)?;
        self.check_cancel()?;
        let mut info=[0u64;3]; let cancelled=self.cancelled();
        let kind=unsafe{redux_reader_http_validate(self.state.as_mut_ptr(),self.state.len(),response.id,response.status,response.headers.as_ptr(),response.headers.len(),self.etag.as_ptr(),self.etag.len(),cancelled,info.as_mut_ptr(),info.len())};
        match kind {
            1|2=>{},
            3=>return Err(io::Error::new(io::ErrorKind::Interrupted,"range read cancelled")),
            4=>return Err(invalid("stale range response")),
            6=>return Err(invalid("remote representation changed")),
            _=>return Err(invalid("invalid or unsupported range response")),
        }
        let n=usize::try_from(info[0]).ok().filter(|n|*n<=out.len() && *n<=65536).ok_or_else(||invalid("invalid response length"))?;
        let next_etag=if info[1]==0 {None} else {
            let start=usize::try_from(info[1]-1).map_err(|_|invalid("invalid ETag offset"))?;
            let len=usize::try_from(info[2]).map_err(|_|invalid("invalid ETag length"))?;
            Some(response.headers.get(start..start.checked_add(len).ok_or_else(||invalid("invalid ETag bounds"))?).ok_or_else(||invalid("invalid ETag bounds"))?.to_vec())
        };
        let mut data=Vec::new(); data.try_reserve_exact(n).map_err(|_|io::Error::other("range buffer allocation failed"))?; data.resize(n,0);
        if !(kind==2 && response.status==416) {
            let mut filled=0usize;
            while filled<n {
                self.check_cancel()?;
                let got=response.body.read(&mut data[filled..])?;
                self.check_cancel()?;
                if got==0{return Err(io::Error::new(io::ErrorKind::UnexpectedEof,"truncated range body"))}
                if got>n-filled{return Err(invalid("invalid body read length"))}
                filled+=got;
            }
            self.check_cancel()?;
            let mut extra=[0u8;1];
            let got=response.body.read(&mut extra)?;
            self.check_cancel()?;
            if got!=0{return Err(invalid("range body exceeds declared size"))}
        }
        let cancelled=self.cancelled();
        if unsafe{redux_reader_http_commit(self.state.as_mut_ptr(),self.state.len(),plan[0],n as u64,cancelled)}!=1 {
            if cancelled!=0{return Err(io::Error::new(io::ErrorKind::Interrupted,"range read cancelled"))}
            return Err(invalid("range commit rejected"));
        }
        if let Some(tag)=next_etag {self.etag=tag;}
        out[..n].copy_from_slice(&data);
        Ok(n)
    }
}
impl<T:Transport> Read for RangeReader<T> {
    fn read(&mut self,out:&mut[u8])->io::Result<usize>{
        if out.is_empty(){return Ok(0)}
        if self.is_poisoned() {return Err(invalid("range reader is no longer valid"))}
        self.check_cancel()?;
        if self.state[0]==0 && let Some(first)=self.first {
            self.seek(SeekFrom::Start(1))?;
            self.check_cancel()?;
            out[0]=first;
            return Ok(1);
        }
        let result=self.read_inner(out);
        if let Err(e)=&result {
            let poisoned=unsafe{redux_reader_http_fault(self.state.as_mut_ptr(),self.state.len(),1)}!=0;
            if poisoned && e.kind()!=io::ErrorKind::Interrupted {return Err(io::Error::new(io::ErrorKind::InvalidData,format!("HTTP range failed after admission: {e}")))}
        }
        result
    }
}
impl<T:Transport> Seek for RangeReader<T> {
    fn seek(&mut self,from:SeekFrom)->io::Result<u64>{
        if self.is_poisoned(){return Err(invalid("range reader is no longer valid"))}
        let (mode,amount,negative)=match from {SeekFrom::Start(p)=>(0,p,0),SeekFrom::Current(d)=>(1,d.unsigned_abs(),u32::from(d<0)),SeekFrom::End(d)=>(2,d.unsigned_abs(),u32::from(d<0))};
        let mut out=[0u64;1]; let cancelled=self.cancelled();
        let action=unsafe{redux_reader_http_seek(self.state.as_mut_ptr(),self.state.len(),mode,amount,negative,cancelled,out.as_mut_ptr(),out.len())};
        match action {1=>Ok(out[0]),2=>Err(io::Error::new(io::ErrorKind::Interrupted,"range seek cancelled")),_ if self.state[7]!=0=>Err(invalid("remote representation changed")),_=>Err(io::Error::new(io::ErrorKind::InvalidInput,"invalid seek or unknown representation length"))}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::VecDeque,io::Cursor,sync::Mutex};
    fn flag()->Arc<AtomicBool>{Arc::new(AtomicBool::new(false))}
    struct ChunkBody {inner:Cursor<Vec<u8>>,chunk:usize,cancel:Option<Arc<AtomicBool>>}
    impl Read for ChunkBody {
        fn read(&mut self,out:&mut[u8])->io::Result<usize>{
            let limit=out.len().min(self.chunk); let n=self.inner.read(&mut out[..limit])?;
            if n>0 {if let Some(flag)=self.cancel.take(){flag.store(true,Ordering::Release);}}
            Ok(n)
        }
    }
    struct Fixture {status:u32,headers:Vec<u8>,body:Vec<u8>,stale:bool,cancel:Option<Arc<AtomicBool>>}
    struct Script {responses:VecDeque<Fixture>,requests:Arc<Mutex<Vec<(u64,u64,Option<Vec<u8>>)>> >}
    impl Transport for Script {
        type Body=ChunkBody;
        fn get(&mut self,r:Request<'_>)->io::Result<Response<Self::Body>>{
            self.requests.lock().unwrap().push((r.first,r.last,r.if_range.map(|x|x.to_vec())));
            let f=self.responses.pop_front().ok_or_else(||io::Error::other("fixture exhausted"))?;
            Ok(Response{id:if f.stale {r.id+1}else{r.id},status:f.status,headers:f.headers,body:ChunkBody{inner:Cursor::new(f.body),chunk:2,cancel:f.cancel}})
        }
    }
    fn fixture(status:u32,h:&str,body:&[u8])->Fixture{Fixture{status,headers:h.as_bytes().to_vec(),body:body.to_vec(),stale:false,cancel:None}}
    fn script(items:Vec<Fixture>)->(Script,Arc<Mutex<Vec<(u64,u64,Option<Vec<u8>>)>>>){
        let requests=Arc::new(Mutex::new(Vec::new())); (Script{responses:items.into(),requests:requests.clone()},requests)
    }
    struct Version {data:Vec<u8>,etag:String}
    struct Memory {version:Arc<Mutex<Version>>,maximum:usize}
    impl Transport for Memory {
        type Body=ChunkBody;
        fn get(&mut self,r:Request<'_>)->io::Result<Response<Self::Body>>{
            let v=self.version.lock().unwrap();
            if r.first>=v.data.len() as u64 {
                let h=format!("Content-Range: bytes */{}\r\nETag: {}\r\n",v.data.len(),v.etag);
                return Ok(Response{id:r.id,status:416,headers:h.into_bytes(),body:ChunkBody{inner:Cursor::new(vec![]),chunk:3,cancel:None}})
            }
            let end=r.last.min(v.data.len() as u64-1).min(r.first+self.maximum as u64-1);
            let body=v.data[r.first as usize..=end as usize].to_vec();
            let h=format!("Content-Range: bytes {}-{}/{}\r\nContent-Length: {}\r\nETag: {}\r\n",r.first,end,v.data.len(),body.len(),v.etag);
            Ok(Response{id:r.id,status:206,headers:h.into_bytes(),body:ChunkBody{inner:Cursor::new(body),chunk:3,cancel:None}})
        }
    }
    fn bytes(n:usize)->Vec<u8>{(0..n).map(|i|((i*29+i/11)%251) as u8).collect()}

    #[test]
    fn fragmented_ranges_and_backward_seeks_match_a_byte_reference(){
        let data=bytes(100_000); let version=Arc::new(Mutex::new(Version{data:data.clone(),etag:"\"v1\"".into()}));
        let token=flag(); let mut reader=RangeReader::new(Memory{version,maximum:37},token.clone()).unwrap();
        assert_eq!(reader.prime().unwrap(),100_000);
        let mut cached=crate::read_cache::Cached::with_cancel(reader,128,token);
        let mut expected=Cursor::new(data);
        for i in 0..800u64 {
            let p=if i%2==0 {(i*1669)%99_800}else{99_799-(i*947)%99_800};
            cached.seek(SeekFrom::Start(p)).unwrap(); expected.seek(SeekFrom::Start(p)).unwrap();
            let mut a=[0u8;61]; let mut b=[0u8;61]; cached.read_exact(&mut a).unwrap(); expected.read_exact(&mut b).unwrap(); assert_eq!(a,b);
        }
    }
    #[test]
    fn truncated_extra_and_stale_responses_do_not_commit(){
        let mut stale=fixture(206,"Content-Range: bytes 0-3/4\r\nContent-Length: 4\r\nETag: \"x\"\r\n",b"abcd"); stale.stale=true;
        let (transport,requests)=script(vec![stale,fixture(206,"Content-Range: bytes 0-3/4\r\nContent-Length: 4\r\nETag: \"x\"\r\n",b"abc"),fixture(206,"Content-Range: bytes 0-3/4\r\nContent-Length: 4\r\nETag: \"x\"\r\n",b"abcde"),fixture(206,"Content-Range: bytes 0-3/4\r\nContent-Length: 4\r\nETag: \"x\"\r\n",b"abcd")]);
        let mut r=RangeReader::new(transport,flag()).unwrap(); let mut out=[77;4];
        assert_eq!(r.read(&mut out).unwrap_err().kind(),io::ErrorKind::InvalidData); assert_eq!(out,[77;4]);
        assert_eq!(r.read(&mut out).unwrap_err().kind(),io::ErrorKind::UnexpectedEof); assert_eq!(out,[77;4]);
        assert_eq!(r.read(&mut out).unwrap_err().kind(),io::ErrorKind::InvalidData); assert_eq!(out,[77;4]);
        assert_eq!(r.read(&mut out).unwrap(),4); assert_eq!(&out,b"abcd");
        assert!(requests.lock().unwrap().iter().all(|r|r.0==0 && r.1==3));
    }
    #[test]
    fn validator_change_poisoning_invalidates_the_outer_read_cache(){
        let version=Arc::new(Mutex::new(Version{data:bytes(1000),etag:"\"old\"".into()}));
        let token=flag(); let mut reader=RangeReader::new(Memory{version:version.clone(),maximum:64},token.clone()).unwrap();
        reader.prime().unwrap(); let mut cache=crate::read_cache::Cached::with_cancel(reader,128,token);
        let mut b=[0;8]; cache.read_exact(&mut b).unwrap(); assert_eq!(&b,&bytes(1000)[..8]);
        {let mut v=version.lock().unwrap();v.data[0]=201;v.etag="\"new\"".into();}
        cache.seek(SeekFrom::Start(500)).unwrap();
        assert_eq!(cache.read(&mut b).unwrap_err().kind(),io::ErrorKind::InvalidData);
        assert!(cache.seek(SeekFrom::Start(0)).is_err());
        assert_eq!(cache.read(&mut b).unwrap_err().kind(),io::ErrorKind::InvalidData);
    }
    #[test]
    fn changed_length_even_with_same_etag_poisoned_and_if_range_is_exact(){
        let (t,requests)=script(vec![fixture(206,"Content-Range: bytes 0-1/6\r\nContent-Length: 2\r\nETag: \"same\"\r\n",b"ab"),fixture(206,"Content-Range: bytes 2-3/7\r\nContent-Length: 2\r\nETag: \"same\"\r\n",b"cd")]);
        let mut r=RangeReader::new(t,flag()).unwrap(); let mut b=[0;2];
        assert_eq!(r.read(&mut b).unwrap(),2); assert_eq!(&b,b"ab");
        assert_eq!(r.read(&mut b).unwrap_err().kind(),io::ErrorKind::InvalidData); assert!(r.is_poisoned());
        assert!(r.seek(SeekFrom::Start(0)).is_err());
        let req=requests.lock().unwrap(); assert_eq!(req[0].2,None); assert_eq!(req[1].2,Some(b"\"same\"".to_vec()));
    }
    #[test]
    fn two_hundred_and_unsatisfied_range_handling(){
        let (t,_)=script(vec![fixture(200,"Content-Length: 3\r\nETag: \"a\"\r\n",b"abc")]);
        let mut r=RangeReader::new(t,flag()).unwrap(); let mut b=[0;8]; assert_eq!(r.read(&mut b).unwrap(),3); assert_eq!(&b[..3],b"abc");
        assert_eq!(r.seek(SeekFrom::End(-1)).unwrap(),2);
        let (t,_)=script(vec![fixture(416,"Content-Range: bytes */5\r\n",b"ignored error body")]);
        let mut r=RangeReader::new(t,flag()).unwrap(); r.seek(SeekFrom::Start(10)).unwrap();
        assert_eq!(r.read(&mut b).unwrap(),0); assert_eq!(r.length(),Some(5)); assert_eq!(r.seek(SeekFrom::End(0)).unwrap(),5);
        let (t,_)=script(vec![fixture(200,"Content-Length: 2\r\nETag: \"a\"\r\n",b"ab")]);
        let mut r=RangeReader::new(t,flag()).unwrap(); r.seek(SeekFrom::Start(5)).unwrap();
        assert_eq!(r.read(&mut b[..2]).unwrap_err().kind(),io::ErrorKind::InvalidData);
    }
    #[test]
    fn body_cancellation_does_not_commit_and_retry_is_exact(){
        let token=flag(); let mut f=fixture(206,"Content-Range: bytes 0-3/4\r\nContent-Length: 4\r\nETag: \"x\"\r\n",b"abcd"); f.cancel=Some(token.clone());
        let (t,_)=script(vec![f,fixture(206,"Content-Range: bytes 0-3/4\r\nContent-Length: 4\r\nETag: \"x\"\r\n",b"abcd")]);
        let mut r=RangeReader::new(t,token.clone()).unwrap(); let mut b=[7;4];
        assert_eq!(r.read(&mut b).unwrap_err().kind(),io::ErrorKind::Interrupted); assert_eq!(b,[7;4]);
        token.store(false,Ordering::Release); assert_eq!(r.stream_position().unwrap(),0); assert_eq!(r.read(&mut b).unwrap(),4); assert_eq!(&b,b"abcd");
    }
}
