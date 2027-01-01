//! Explicit PLS fetches only. The caller remains on the decoder worker.
use super::{FallbackEncoding,PlsReader,Station,first_redirect,playlist_url,safe_url};
use std::{future::Future,sync::{Arc,atomic::{AtomicBool,Ordering}},time::Duration};

const LIMIT:usize=256*1024;
const HEADER_LIMIT:usize=16*1024;
const REDIRECTS:usize=5;
unsafe extern "C" {fn avformat_version()->u32;}

/// Recognize an explicit HTTP(S) .pls request even when it will be rejected
/// by the stricter URL policy; never hand an unsafe request to FFmpeg.
pub(super) fn explicit(path:&str)->bool {
    let Some((scheme,rest))=path.split_once("://") else {return false};
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {return false}
    let before=rest.split(['?','#']).next().unwrap_or("");
    before.rsplit('/').next().is_some_and(|name|name.as_bytes().get(name.len().saturating_sub(4)..).is_some_and(|ext|ext.eq_ignore_ascii_case(b".pls")))
}

async fn cancellable<F:Future>(future:F,cancel:&AtomicBool)->Result<F::Output,String> {
    tokio::pin!(future);
    loop {
        if cancel.load(Ordering::Acquire) {return Err("Station opening cancelled".into())}
        tokio::select! {
            value=&mut future=>return Ok(value),
            _=tokio::time::sleep(Duration::from_millis(50))=>{},
        }
    }
}

pub(super) fn fetch(path:&str,cancel:Arc<AtomicBool>)->Result<Station,String> {
    if !playlist_url(path,false) {return Err("Unsafe station playlist URL".into())}
    if cancel.load(Ordering::Acquire) {return Err("Station opening cancelled".into())}
    if tokio::runtime::Handle::try_current().is_ok() {return Err("Station fetch requires a decoder worker".into())}
    let runtime=tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e|e.to_string())?;
    runtime.block_on(fetch_async(path,&cancel))
}

async fn fetch_async(path:&str,cancel:&AtomicBool)->Result<Station,String> {
    let version=unsafe{avformat_version()};
    let agent=format!("Lavf/{}.{}.{}",version>>16,(version>>8)&255,version&255);
    let client=reqwest::Client::builder().http1_only().http1_max_headers(128)
        .redirect(reqwest::redirect::Policy::none()).timeout(Duration::from_secs(15))
        .connect_timeout(Duration::from_secs(15)).no_gzip().no_brotli().no_deflate().no_zstd()
        .user_agent(agent)
        .build().map_err(|e|e.to_string())?;
    let mut url=reqwest::Url::parse(path).map_err(|_|"Invalid station playlist URL")?;
    for redirects in 0..=REDIRECTS {
        if !playlist_url(url.as_str(),redirects!=0) {return Err("Unsafe station playlist redirect".into())}
        let request=client.get(url.clone()).header(reqwest::header::ACCEPT_ENCODING,"identity").header("Icy-MetaData","1");
        let mut response=cancellable(request.send(),cancel).await?.map_err(|e|format!("Station playlist request failed: {}",e.without_url()))?;
        let mut size=0usize;
        for (name,value) in response.headers() {
            size=size.checked_add(name.as_str().len()).and_then(|n|n.checked_add(value.as_bytes().len()+4)).ok_or("Station headers too large")?;
            if size>HEADER_LIMIT {return Err("Station headers too large".into())}
        }
        let status=response.status();
        if matches!(status.as_u16(),301|302|303|307|308) {
            if redirects==REDIRECTS {return Err("Station playlist redirect limit exceeded".into())}
            let mut locations=response.headers().get_all(reqwest::header::LOCATION).iter();
            let value=locations.next().ok_or("Station redirect lacks Location")?;
            if locations.next().is_some(){return Err("Ambiguous station redirect".into())}
            let location=value.to_str().map_err(|_|"Invalid station redirect")?;
            let next=url.join(location).map_err(|_|"Invalid station redirect")?;
            if !playlist_url(next.as_str(),true) {return Err("Unsafe station playlist redirect".into())}
            url=next;continue;
        }
        if status!=reqwest::StatusCode::OK {return Err(format!("Station playlist HTTP status {}",status.as_u16()))}
        if response.headers().keys().any(|name|name.as_str().starts_with("icy-")) {return Err("Station playlist response is an ICY stream".into())}
        let mut types=response.headers().get_all(reqwest::header::CONTENT_TYPE).iter();
        if let Some(value)=types.next() {
            if types.next().is_some(){return Err("Ambiguous station content type".into())}
            let raw=value.to_str().map_err(|_|"Invalid station content type")?;
            let generic=raw.split(';').next().unwrap_or("").trim();
            if super::response(status.as_u16(),raw.as_bytes(),false)!=super::Response::Pls
                && !generic.eq_ignore_ascii_case("text/plain") && !generic.eq_ignore_ascii_case("application/octet-stream") {
                return Err("Unsupported station playlist content type".into())
            }
        }
        let mut lengths=response.headers().get_all(reqwest::header::CONTENT_LENGTH).iter();
        let declared=match lengths.next() {
            Some(v)=>Some(v.to_str().map_err(|_|"Invalid station body length")?.parse::<u64>().map_err(|_|"Invalid station body length")?),
            None=>None,
        };
        if lengths.next().is_some() || declared.is_some_and(|n|n>LIMIT as u64) {return Err("Station playlist body too large or ambiguous".into())}
        if response.headers().get(reqwest::header::CONTENT_ENCODING).is_some_and(|v|!v.as_bytes().eq_ignore_ascii_case(b"identity")) {return Err("Unsupported station content encoding".into())}
        let mut reader=PlsReader::new(FallbackEncoding::default());let mut received=0usize;
        while let Some(chunk)=cancellable(response.chunk(),cancel).await?.map_err(|e|format!("Station playlist read failed: {}",e.without_url()))? {
            received=received.checked_add(chunk.len()).ok_or("Station playlist body too large")?;
            if received>LIMIT {return Err("Station playlist exceeds 256 KiB".into())}
            reader.push(&chunk)?;
        }
        if declared.is_some_and(|n|n!=received as u64) {return Err("Truncated station playlist".into())}
        if cancel.load(Ordering::Acquire) {return Err("Station opening cancelled".into())}
        let stations=reader.finish()?;
        let selected=first_redirect(&stations).ok_or("Station playlist contains no HTTP(S) entry")?;
        if !safe_url(&selected.url) {return Err("Unsafe station playlist entry".into())}
        return Ok(selected.clone());
    }
    Err("Station playlist redirect limit exceeded".into())
}
