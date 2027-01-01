//! Rust adapters for Blood's channel catalogue policy. Paths retain native
//! platform semantics; all rows and stream identities are validated in Blood.
use super::{Channel,ChannelKey};
use std::path::{Path,PathBuf};
unsafe extern "C" {
    fn redux_channel_catalog_row(data:*const u8,n:usize,absolute:i32,allow:i32,prefs:*const i32,pn:usize,out:*mut i64,on:usize)->i32;
    fn redux_channel_catalog_audio(data:*const u8,n:usize,out:*mut i64,on:usize)->i32;
    fn redux_channel_catalog_find(rows:*const i32,n:usize,key:*const i32,kn:usize)->i32;
    fn redux_channel_catalog_audio_find(pids:*const i32,n:usize,pid:i64)->i32;
    fn redux_channel_catalog_audio_match(pids:*const i32,n:usize,index:i32,pid:i64)->i32;
    fn redux_channel_catalog_current(rows:*const i64,n:usize)->i32;
    fn redux_channel_catalog_safe(data:*const u8,n:usize)->i32;
    fn redux_channel_catalog_service(rows:*const i64,n:usize,service:i64,transport:i64,network:i64)->i32;
}
pub(super) fn safe(text:&str)->bool {unsafe{redux_channel_catalog_safe(text.as_ptr(),text.len())==1}}
fn key_values(key:ChannelKey)->[i32;5] {[key.pref,key.frequency as i32,key.service as i32,key.transport as i32,key.network as i32]}
pub(super) fn find(channels:&[Channel],key:ChannelKey)->Option<usize> {
    let rows:Vec<i32>=channels.iter().flat_map(|c|key_values(c.key)).collect();let key=key_values(key);
    usize::try_from(unsafe{redux_channel_catalog_find(rows.as_ptr(),rows.len(),key.as_ptr(),key.len())}).ok()
}
pub(super) fn audio_find(tracks:&[crate::dvb::Stream],pid:u16)->Option<usize> {
    let rows:Vec<i32>=tracks.iter().map(|a|i32::from(a.pid)).collect();
    usize::try_from(unsafe{redux_channel_catalog_audio_find(rows.as_ptr(),rows.len(),i64::from(pid))}).ok()
}
pub(super) fn audio_match(tracks:&[crate::dvb::Stream],index:i32,pid:u32)->Option<usize> {
    let rows:Vec<i32>=tracks.iter().map(|a|i32::from(a.pid)).collect();
    (unsafe{redux_channel_catalog_audio_match(rows.as_ptr(),rows.len(),index,i64::from(pid))}==1).then_some(index as usize)
}
pub(super) fn current(rows:&[i64])->i32 {unsafe{redux_channel_catalog_current(rows.as_ptr(),rows.len())}}
pub(super) fn service(cat:&crate::dvb::Catalogue,key:ChannelKey)->Option<usize> {
    let rows:Vec<i64>=cat.services.iter().flat_map(|s|[i64::from(s.id),i64::from(s.transport_stream_id),i64::from(s.original_network_id.unwrap_or(0)),i64::from(s.pmt_pid.is_some())]).collect();
    usize::try_from(unsafe{redux_channel_catalog_service(rows.as_ptr(),rows.len(),i64::from(key.service),i64::from(key.transport),i64::from(key.network))}).ok()
}
pub(super) fn parse(text:&str,allow_broadcast:bool)->Result<Vec<Channel>,String> {
    let mut channels=Vec::new();let mut prefs=Vec::new();
    for (n,line) in text.lines().enumerate() {
        if line.is_empty() || line.starts_with('#') {continue}
        // Only Windows/host path classification remains platform-specific.
        let absolute=line.split('\t').nth(9).is_some_and(|p|Path::new(p).is_absolute());
        let mut out=[0i64;32];
        let status=unsafe{redux_channel_catalog_row(line.as_ptr(),line.len(),i32::from(absolute),i32::from(allow_broadcast),prefs.as_ptr(),prefs.len(),out.as_mut_ptr(),out.len())};
        let error=match status {
            1=>None,-1=>Some("Invalid channel row"),-2=>Some("Invalid channel number on row"),
            -3=>Some("Invalid display number on row"),-4=>Some("Invalid channel fields on row"),
            -5=>Some("Invalid channel value on row"),-6=>Some("Invalid broadcast identity on row"),
            -7=>Some("Unexpected stream metadata on row"),-8=>Some("Duplicate channel number on row"),
            -9=>Some("Invalid radio flag on row"),-10=>Some("Invalid encryption flag on row"),
            _=>Some("Invalid channel row"),
        };
        if let Some(message)=error {return Err(format!("{message} {}",n+1))}
        let field=|i:usize|->Option<&str>{line.get(usize::try_from(out[i*2]).ok()?..usize::try_from(out[i*2+1]).ok()?)};
        let pref=out[22] as i32;
        let key=ChannelKey{pref,frequency:out[23] as u32,service:out[24] as u32,transport:out[25] as u32,network:out[26] as u32};
        let name=field(8).ok_or("Invalid channel fields")?.to_owned();
        let source=PathBuf::from(field(9).ok_or("Invalid channel fields")?);
        let verified=out[30]!=0;
        let audio=if verified && out[31]==11 {audio(field(10).ok_or("Invalid broadcast audio metadata")?)?}else{Vec::new()};
        channels.push(Channel{key,number:out[27] as i32,radio:out[28]!=0,encrypted:out[29]!=0,name,source,audio,events:Vec::new(),verified});
        prefs.push(pref);
    }
    Ok(channels)
}
pub(super) fn audio(text:&str)->Result<Vec<crate::dvb::Stream>,String> {
    let mut out=[0i64;1024];
    let count=unsafe{redux_channel_catalog_audio(text.as_ptr(),text.len(),out.as_mut_ptr(),out.len())};
    if count<0 {return Err(match count {-1=>"Invalid broadcast audio PID",-2=>"Invalid broadcast audio type",-3=>"Invalid broadcast audio language",-5=>"Too many broadcast audio tracks",_=>"Invalid broadcast audio metadata"}.into())}
    let mut tracks=Vec::with_capacity(count as usize);
    for row in out[..count as usize*4].chunks_exact(4) {
        let start=row[2] as usize;let end=start+row[3] as usize;
        let lang=text.get(start..end).ok_or("Invalid broadcast audio metadata")?;
        tracks.push(crate::dvb::Stream{pid:row[0] as u16,stream_type:row[1] as u8,language:(lang!="-").then(||lang.to_owned()),subtitle_type:None,composition_page:None,ancillary_page:None});
    }
    Ok(tracks)
}
