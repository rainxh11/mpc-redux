//! Bounded station response policy and PLS entries, reusing playlist and ICY parsers.
use crate::icy::FallbackEncoding;
#[path="icy_station_net.rs"]
mod net;
unsafe extern "C" {
    fn redux_icy_station_route(status:u32,mime:*const u8,mime_len:usize,hint:u32)->u32;
    fn redux_icy_station_canonical(data:*const u8,data_len:usize,out:*mut u8,out_len:usize)->u64;
    fn redux_icy_station_pls(data:*const u8,data_len:usize,out:*mut u64,out_len:usize)->u64;
    fn redux_icy_station_title(data:*const u8,data_len:usize,encoding:u32,out:*mut u8,out_len:usize)->u64;
    fn redux_icy_station_safe_url(data:*const u8,data_len:usize)->u32;
    fn redux_icy_station_playlist_url(data:*const u8,data_len:usize,redirect:u32)->u32;
}
pub(crate) fn explicit(url:&str)->bool {net::explicit(url)}
pub(crate) fn fetch(url:&str,cancel:std::sync::Arc<std::sync::atomic::AtomicBool>)->Result<Station,String> {net::fetch(url,cancel)}
fn safe_url(url:&str)->bool {(unsafe{redux_icy_station_safe_url(url.as_ptr(),url.len())})==1}
fn playlist_url(url:&str,redirect:bool)->bool {(unsafe{redux_icy_station_playlist_url(url.as_ptr(),url.len(),redirect.into())})==1}

#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub enum Response { Mpeg,Aac,Pls,M3u,Xspf,Unsupported }
/// Classify a completed response; `has_icy_hint` means a validated station
/// name, bitrate or metadata interval from the existing ICY header parser.
pub fn response(status:u16,content_type:&[u8],has_icy_hint:bool)->Response {
    match unsafe{redux_icy_station_route(status.into(),content_type.as_ptr(),content_type.len(),u32::from(has_icy_hint))} {
        1=>Response::Mpeg,2=>Response::Aac,3=>Response::Pls,4=>Response::M3u,5=>Response::Xspf,_=>Response::Unsupported,
    }
}
#[derive(Debug,Clone,PartialEq,Eq)]
pub struct Station {pub index:u32,pub url:String,pub title:Option<String>,pub duration_ms:Option<u64>,source_offset:u64}
/// Accumulate an HTTP playlist body without interpreting partial code units or
/// lines. A failed oversized push leaves the prior bytes unchanged.
pub struct PlsReader { bytes:Vec<u8>, fallback:FallbackEncoding }
impl PlsReader {
    pub fn new(fallback:FallbackEncoding)->Self{Self{bytes:Vec::new(),fallback}}
    pub fn push(&mut self,chunk:&[u8])->Result<(),String>{
        if chunk.len()>262144usize.saturating_sub(self.bytes.len()){return Err("Station playlist exceeds 256 KiB".into())}
        self.bytes.extend_from_slice(chunk);Ok(())
    }
    pub fn finish(self)->Result<Vec<Station>,String>{pls(&self.bytes,self.fallback)}
}
/// Parse supplied PLS bytes only; no URL is opened. Uses the same indexed
/// parser as the playlist module; unknown/invalid station titles are omitted.
pub fn pls(data:&[u8],fallback:FallbackEncoding)->Result<Vec<Station>,String> {
    if data.len()>262144{return Err("Station playlist exceeds 256 KiB".into())}
    let mut normalized=vec![0u8;data.len()];
    let n=unsafe{redux_icy_station_canonical(data.as_ptr(),data.len(),normalized.as_mut_ptr(),normalized.len())};
    let n=usize::try_from(n).ok().filter(|&n|n<=normalized.len()).ok_or("Invalid station playlist")?;
    let data=&normalized[..n];
    let count=unsafe{redux_icy_station_pls(data.as_ptr(),data.len(),std::ptr::NonNull::<u64>::dangling().as_ptr(),0)};
    if count==u64::MAX{return Err("Malformed or unsupported station playlist".into())}
    let count=usize::try_from(count).map_err(|_|"Invalid station count")?;
    let mut rows=vec![0u64;count.checked_mul(7).ok_or("Station count overflow")?];
    if count>0 && unsafe{redux_icy_station_pls(data.as_ptr(),data.len(),rows.as_mut_ptr(),rows.len())}!=count as u64{return Err("Invalid station playlist plan".into())}
    let field=|off:u64,len:u64|->Result<&[u8],String>{let a=usize::try_from(off).map_err(|_|"Invalid station offset")?;let n=usize::try_from(len).map_err(|_|"Invalid station length")?;data.get(a..a.checked_add(n).ok_or("Invalid station range")?).ok_or_else(||"Invalid station range".into())};
    let mut stations=Vec::with_capacity(count);
    for row in rows.chunks_exact(7){
        let url=std::str::from_utf8(field(row[1],row[2])?).map_err(|_|"Invalid station URL")?.to_owned();
        let raw=field(row[3],row[4])?;let mut buf=[0u8;4096];
        let n=unsafe{redux_icy_station_title(raw.as_ptr(),raw.len(),fallback as u32,buf.as_mut_ptr(),buf.len())};
        let title=if row[4]==0||n==0||n>4097{None}else{std::str::from_utf8(&buf[..n as usize-1]).ok().map(str::to_owned)};
        stations.push(Station{index:u32::try_from(row[0]).map_err(|_|"Invalid station index")?,url,title,duration_ms:row[5].checked_sub(1),source_offset:row[6]});
    }
    Ok(stations)
}
/// Native redirect selection is based on first occurrence in the response,
/// not the PLS numeric sort order. The returned URL remains untrusted data.
pub fn first_redirect(stations:&[Station])->Option<&Station>{stations.iter().min_by_key(|s|s.source_offset)}
#[cfg(test)]
#[path="icy_station_integration_tests.rs"]
mod integration_tests;
#[cfg(test)] mod tests {
    use super::*;
    #[test] fn upstream_mime_and_hints(){
        assert_eq!(response(200,b"AUDIO/MPEG",true),Response::Mpeg);
        assert_eq!(response(200,b"audio/aacp",true),Response::Aac);
        assert_eq!(response(200,b"audio/x-scpls; charset=utf-8",false),Response::Pls);
        assert_eq!(response(200,b"audio/x-mpegurl",false),Response::M3u);
        assert_eq!(response(200,b"application/xspf+xml",false),Response::Xspf);
        assert_eq!(response(302,b"audio/x-scpls",false),Response::Unsupported);
        assert_eq!(response(200,b"audio/mpeg",false),Response::Unsupported);
    }
    #[test] fn pls_indices_titles_fallback_and_source_order(){
        let src=b"\xef\xbb\xbf[playlist]\r\nFile2 \t= \"https://two.invalid/a\"\r\nTitle2 = caf\xe9\r\nLength2=-1\r\nFile1=http://one.invalid/\r\nTitle1=\xe2\x82\xac\r\nLength1=12\r\nNumberOfEntries=2\r\n";
        let s=pls(src,FallbackEncoding::Windows1252).unwrap();assert_eq!(s.len(),2);assert_eq!(s[0].index,1);assert_eq!(s[0].title.as_deref(),Some("€"));assert_eq!(s[0].duration_ms,Some(12000));assert_eq!(s[1].title.as_deref(),Some("café"));assert_eq!(s[1].duration_ms,None);assert_eq!(first_redirect(&s).unwrap().index,2);
        let strict=pls(src,FallbackEncoding::Utf8).unwrap();assert!(strict[1].title.is_none());
    }
    #[test] fn bounded_malformed_and_local_refs(){
        assert!(pls(&vec![0;262145],FallbackEncoding::default()).is_err());
        assert!(pls(b"[playlist]\nFile1=http://x.invalid\nFile1=http://y.invalid\n",FallbackEncoding::default()).is_err());
        assert!(pls(b"File1=http://example.invalid\n",FallbackEncoding::default()).is_err());
        let s=pls(b"[playlist]\nFile1=file:///local\nNumberOfEntries=1\n",FallbackEncoding::default()).unwrap();assert!(s.is_empty());
    }
    #[test] fn fallback_does_not_replace_real_station_name(){
        let _blood=crate::BloodThread::enter().unwrap();
        let fallback=crate::icy::StationFallback::new("Playlist Name").unwrap();
        let mut tracker=crate::icy::MetadataTracker::default();tracker.set_station_fallback(Some(fallback.clone()));
        assert!(tracker.update(b"icy-metaint: 4096\r\n",b"").contains(&("name".into(),"Playlist Name".into())));
        tracker.reset();tracker.set_station_fallback(Some(fallback.clone()));
        assert!(tracker.update(b"icy-name: Real Station\r\n",b"").contains(&("name".into(),"Real Station".into())));
        tracker.reset();tracker.set_station_fallback(Some(fallback));
        assert!(tracker.update(b"icy-name: \r\n",b"").contains(&("name".into(),"Playlist Name".into())));
        assert!(crate::icy::StationFallback::new("evil\r\ninjected").is_err());
    }
    #[test] fn streaming_chunks_preserve_legacy_and_utf8_sequences(){
        let src=b"[playlist]\r\nFile1 = http://example.invalid/\r\nTitle1 = caf\xe9\r\nFile2=http://two.invalid/\r\nTitle2=\xe2\x82\xac\r\nNumberOfEntries=2\r\n";
        let expected=pls(src,FallbackEncoding::Windows1252).unwrap();
        for size in 1..=src.len(){let mut r=PlsReader::new(FallbackEncoding::Windows1252);for chunk in src.chunks(size){r.push(chunk).unwrap();}assert_eq!(r.finish().unwrap(),expected);}
        let mut r=PlsReader::new(FallbackEncoding::Windows1252);r.push(src).unwrap();assert!(r.push(&vec![0;262144]).is_err());assert_eq!(r.finish().unwrap(),expected);
    }
}
