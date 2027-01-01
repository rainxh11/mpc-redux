//! Bounded ICY metadata and incremental audio/metadata demultiplexing.
unsafe extern "C" {
    fn redux_icy_step_positioned(input:*const u8,input_len:usize,audio:*mut u8,audio_len:usize,block:*mut u8,block_len:usize,state:*mut u64,state_len:usize,counts:*mut u64,counts_len:usize)->u32;
    fn redux_icy_packet_boundary(boundary:u64,pos:u64,size:u64,previous_end:u64,seen:u32,highwater:u64)->u32;
    fn redux_icy_clock_admit(count:u64,last:u64,due:u64,header_len:u64,packet_len:u64)->u32;
    fn redux_icy_clock_ready(due:u64,played:u64)->u32;
    fn redux_icy_normalize(headers:*const u8,headers_len:usize,packet:*const u8,packet_len:usize,fallback:u32,out:*mut u8,out_len:usize,sizes:*mut u32,sizes_len:usize,flags:*mut u32,flags_len:usize)->u32;
    fn redux_icy_tracker_update(headers:*const u8,headers_len:usize,packet:*const u8,packet_len:usize,fallback:u32,stored:*mut u8,stored_len:usize,saved:*mut u32,saved_len:usize)->u32;
    fn redux_icy_tracker_reset(stored:*mut u8,stored_len:usize,saved:*mut u32,saved_len:usize)->u32;
    fn redux_icy_fallback_valid(value:*const u8,len:usize)->u32;
    fn redux_icy_init(interval:u64,state:*mut u64,state_len:usize)->u32;
    fn redux_icy_interval(headers:*const u8,headers_len:usize)->u64;
    fn redux_icy_step_bounded(input:*const u8,input_len:usize,audio:*mut u8,audio_len:usize,block:*mut u8,block_len:usize,state:*mut u64,state_len:usize,counts:*mut u64,counts_len:usize,emitted:u64)->u32;
    fn redux_icy_finish(state:*const u64,state_len:usize)->u32;
}
const MAX_INPUT:usize=1_048_576;
#[cfg(test)] const MAX_EVENTS:usize=4096;
const VALUE_SIZE:usize=4096;
const SLOT_COUNT:usize=14;
const KEYS:[&str;SLOT_COUNT]=["title","name","url","genre","bitrate","description","stream_url","sample_rate","public","audio_info","logo","notice1","notice2",""];
/// Legacy code page used only when bytes are not valid UTF-8 and no supported
/// charset was announced. An announced UTF-8 charset is strict.
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)]
#[repr(u32)]
pub enum FallbackEncoding {
    #[default] Windows1252=1, Windows1251=2, Latin1=3, Koi8R=4,
    Iso8859_5=5, Iso8859_15=6, Utf8=7,
}
fn collect(values:&[u8],lengths:&[u32;SLOT_COUNT])->Vec<(String,String)> {
    lengths.iter().enumerate().filter_map(|(i,&n)|{
        if KEYS[i].is_empty() || n==0 || n>VALUE_SIZE as u32+1{return None}
        let bytes=&values[i*VALUE_SIZE..i*VALUE_SIZE+(n as usize-1)];
        std::str::from_utf8(bytes).ok().map(|s|(KEYS[i].to_owned(),s.to_owned()))
    }).collect()
}
/// Parse libavformat ICY headers and packet into normalized owned text fields.
/// Malformed and overlong fields are omitted; keys and order are unchanged.
pub fn metadata(headers:&[u8],packet:&[u8])->Vec<(String,String)> {
    metadata_with_fallback(headers,packet,FallbackEncoding::default())
}
pub fn metadata_with_fallback(headers:&[u8],packet:&[u8],fallback:FallbackEncoding)->Vec<(String,String)> {
    let mut values=vec![0u8;SLOT_COUNT*VALUE_SIZE];let mut lengths=[0u32;SLOT_COUNT];let mut flags=[0u32;1];
    let ok=unsafe{redux_icy_normalize(headers.as_ptr(),headers.len(),packet.as_ptr(),packet.len(),fallback as u32,values.as_mut_ptr(),values.len(),lengths.as_mut_ptr(),lengths.len(),flags.as_mut_ptr(),flags.len())};
    if ok!=1{return Vec::new()}collect(&values,&lengths)
}
/// Per-stream metadata that retains previously valid values on bad updates.
#[derive(Clone,Debug,PartialEq,Eq)]
pub(crate) struct StationFallback(std::sync::Arc<str>);
impl StationFallback {
    pub(crate) fn new(value:&str)->Result<Self,String> {
        if unsafe{redux_icy_fallback_valid(value.as_ptr(),value.len())}!=1 {return Err("Invalid station fallback title".into())}
        Ok(Self(std::sync::Arc::from(value)))
    }
    pub(crate) fn as_str(&self)->&str {&self.0}
}
struct PendingMetadata { due:u64, headers:Vec<u8>, packet:Vec<u8> }
pub struct MetadataTracker { values:Vec<u8>, lengths:[u32;SLOT_COUNT], fallback:FallbackEncoding, station_fallback:Option<StationFallback>, pending:std::collections::VecDeque<PendingMetadata> }
impl Default for MetadataTracker {fn default()->Self{Self::new(FallbackEncoding::default())}}
impl MetadataTracker {
    pub fn new(fallback:FallbackEncoding)->Self {Self{values:vec![0;SLOT_COUNT*VALUE_SIZE],lengths:[0;SLOT_COUNT],fallback,station_fallback:None,pending:std::collections::VecDeque::new()}}
    pub fn reset(&mut self){self.pending.clear();self.station_fallback=None;unsafe{redux_icy_tracker_reset(self.values.as_mut_ptr(),self.values.len(),self.lengths.as_mut_ptr(),self.lengths.len());}}
    pub fn update(&mut self,headers:&[u8],packet:&[u8])->Vec<(String,String)> {
        unsafe{redux_icy_tracker_update(headers.as_ptr(),headers.len(),packet.as_ptr(),packet.len(),self.fallback as u32,self.values.as_mut_ptr(),self.values.len(),self.lengths.as_mut_ptr(),self.lengths.len());}
        self.tags()
    }
    pub(crate) fn set_station_fallback(&mut self,value:Option<StationFallback>) {self.station_fallback=value;}
    pub fn tags(&self)->Vec<(String,String)>{
        let mut tags=collect(&self.values,&self.lengths);
        if let Some(fallback)=&self.station_fallback {
            if let Some((_,name))=tags.iter_mut().find(|(key,_)|key=="name") {
                if name.is_empty() {*name=fallback.as_str().to_owned();}
            } else {
                let at=usize::from(tags.first().is_some_and(|(key,_)|key=="title"));
                tags.insert(at,("name".into(),fallback.as_str().to_owned()));
            }
        }
        tags
    }
    /// Associate a complete metadata block with the first affected audio frame's
    /// monotonically ordered media position. Retry a rejected block unchanged.
    pub fn schedule(&mut self,headers:&[u8],packet:&[u8],due:u64)->Result<(),String>{
        let last=self.pending.back().map_or(0,|p|p.due);
        match unsafe{redux_icy_clock_admit(self.pending.len() as u64,last,due,headers.len() as u64,packet.len() as u64)} {
            1=>{self.pending.push_back(PendingMetadata{due,headers:headers.to_vec(),packet:packet.to_vec()});Ok(())},
            2=>Err("ICY metadata queue is full; advance before retrying".into()),
            3=>Err("ICY metadata positions must be ordered".into()),
            _=>Err("ICY headers or metadata exceed their limits".into()),
        }
    }
    /// Apply due updates in order and return each changed snapshot.
    pub fn advance(&mut self,played:u64)->Vec<Vec<(String,String)>>{
        let mut changed=Vec::new();
        while self.pending.front().is_some_and(|p|unsafe{redux_icy_clock_ready(p.due,played)}==1){
            let p=self.pending.pop_front().unwrap();let before=self.tags();let after=self.update(&p.headers,&p.packet);
            if before!=after {changed.push(after);}
        }
        changed
    }
    /// Discard metadata attached to discarded audio after a discontinuity.
    pub fn discard_pending(&mut self){self.pending.clear();}
    pub fn pending_len(&self)->usize{self.pending.len()}
}
/// Read the first `icy-metaint` header; reject malformed or out-of-range values.
pub fn interval(headers:&[u8])->Option<u32>{
    let n=unsafe{redux_icy_interval(headers.as_ptr(),headers.len())};
    u32::try_from(n).ok().filter(|n|*n!=0)
}
#[derive(Debug,Clone,PartialEq,Eq)]
pub enum Event { Audio(Vec<u8>), Metadata(Vec<u8>) }
/// `consumed` may be smaller than input if this batch hits the event cap.
#[derive(Debug,Clone,PartialEq,Eq)]
pub struct Feed { pub consumed:usize, pub events:Vec<Event> }

/// Offsets refer only to the continuous ICY-stripped audio byte stream.
#[derive(Debug,Clone,PartialEq,Eq)]
pub enum PositionedEvent { Audio{offset:u64,bytes:Vec<u8>}, Metadata{offset:u64,bytes:Vec<u8>} }
#[derive(Debug,Clone,PartialEq,Eq)]
pub struct PositionedFeed { pub consumed:usize, pub events:Vec<PositionedEvent> }
/// Demuxes raw ICY bytes while preserving metadata boundaries across AVIO read-ahead.
pub struct PositionedDemux { state:[u64;6],block:[u8;4080] }
impl PositionedDemux {
    pub fn new(interval:u32)->Result<Self,String>{let mut state=[0;6];if unsafe{redux_icy_init(interval.into(),state.as_mut_ptr(),state.len())}!=1{return Err("ICY interval must be 1..=16777216 bytes".into())}Ok(Self{state,block:[0;4080]})}
    pub fn audio_offset(&self)->u64{self.state[5]}
    pub fn feed(&mut self,input:&[u8])->Result<PositionedFeed,String>{
        if input.len()>MAX_INPUT{return Err("ICY input batch exceeds 1 MiB".into())}
        let mut consumed=0;let mut events=Vec::new();let mut audio=vec![0u8;input.len()];
        while consumed<input.len() && events.len()<4095 {
            let rest=&input[consumed..];let mut counts=[0u64;4];
            let status=unsafe{redux_icy_step_positioned(rest.as_ptr(),rest.len(),audio.as_mut_ptr(),audio.len(),self.block.as_mut_ptr(),self.block.len(),self.state.as_mut_ptr(),self.state.len(),counts.as_mut_ptr(),counts.len())};
            let n=usize::try_from(counts[0]).map_err(|_|"invalid ICY count")?;let a=usize::try_from(counts[1]).map_err(|_|"invalid ICY count")?;let m=usize::try_from(counts[2]).map_err(|_|"invalid ICY count")?;
            if !(1..=2).contains(&status)||n==0||n>rest.len()||a>n||a>audio.len()||m>self.block.len()||counts[3]<a as u64{return Err("Blood positioned ICY demultiplexer failed".into())}
            if a!=0 {events.push(PositionedEvent::Audio{offset:counts[3]-a as u64,bytes:audio[..a].to_vec()});}
            if status==2 {events.push(PositionedEvent::Metadata{offset:counts[3],bytes:self.block[..m].to_vec()});}
            consumed+=n;
        }
        Ok(PositionedFeed{consumed,events})
    }
    pub fn finish(&self)->Result<(),String>{if unsafe{redux_icy_finish(self.state.as_ptr(),self.state.len())}==1{Ok(())}else{Err("truncated ICY metadata framing".into())}}
}

/// A boundary exactly at a packet start or delayed to the next complete packet.
#[derive(Debug,Clone,Copy,PartialEq,Eq)]
pub enum PacketAlignment { ExactStart, LaterPacket }
#[derive(Debug,Clone,PartialEq,Eq)]
pub struct PacketMetadata { pub boundary:u64,pub alignment:PacketAlignment,pub bytes:Vec<u8> }
pub struct PacketBoundaries { queued:std::collections::VecDeque<(u64,Vec<u8>)>,previous_end:Option<u64> }
impl Default for PacketBoundaries {fn default()->Self{Self{queued:std::collections::VecDeque::new(),previous_end:None}}}
impl PacketBoundaries {
    /// Queue a complete block before observing packets from its audio range.
    pub fn push(&mut self,offset:u64,bytes:&[u8],highwater:u64)->Result<(),String>{
        if bytes.len()>4080||offset>highwater||self.queued.len()>=32||self.queued.back().is_some_and(|p|p.0>offset)||self.previous_end.is_some_and(|p|offset<p){return Err("invalid, late, unordered, or full ICY boundary queue".into())}
        self.queued.push_back((offset,bytes.to_vec()));Ok(())
    }
    /// Packet positions MUST be independently verified stripped-byte offsets.
    /// A packet overlapping a boundary belongs to the earlier metadata.
    pub fn packet(&mut self,pos:Option<i64>,size:u64,highwater:u64)->Result<Vec<PacketMetadata>,String>{
        let pos=pos.and_then(|x|u64::try_from(x).ok()).ok_or("missing or negative AVPacket.pos")?;
        let last=self.previous_end.unwrap_or(0);let seen=u32::from(self.previous_end.is_some());
        let greatest=self.queued.back().map_or(0,|p|p.0);
        if unsafe{redux_icy_packet_boundary(greatest,pos,size,last,seen,highwater)}==0{return Err("unusable ICY packet byte position".into())}
        let mut ready=Vec::new();
        while let Some((boundary,_))=self.queued.front(){let relation=unsafe{redux_icy_packet_boundary(*boundary,pos,size,last,seen,highwater)};if relation==1{break}let (boundary,bytes)=self.queued.pop_front().unwrap();ready.push(PacketMetadata{boundary,alignment:if relation==2{PacketAlignment::ExactStart}else{PacketAlignment::LaterPacket},bytes});}
        self.previous_end=Some(pos+size);Ok(ready)
    }
    pub fn pending_len(&self)->usize{self.queued.len()}
}
/// Owns partial ICY metadata; no network I/O or audio decoding occurs here.
pub struct Demux { state:[u64;5], block:[u8;4080] }
impl Demux {
    pub fn new(interval:u32)->Result<Self,String>{let mut state=[0u64;5];if unsafe{redux_icy_init(interval.into(),state.as_mut_ptr(),state.len())}!=1{return Err("ICY interval must be 1..=16777216 bytes".into())}Ok(Self{state,block:[0;4080]})}
    /// Feed at most 1 MiB; pass any unconsumed suffix again in a later call.
    pub fn feed(&mut self,input:&[u8])->Result<Feed,String>{
        if input.len()>MAX_INPUT{return Err("ICY input batch exceeds 1 MiB".into())}
        let mut consumed=0;let mut events=Vec::new();let mut audio=vec![0u8;input.len()];
        while consumed<input.len() {
            let rest=&input[consumed..];let mut counts=[0u64;3];
            let status=unsafe{redux_icy_step_bounded(rest.as_ptr(),rest.len(),audio.as_mut_ptr(),audio.len(),self.block.as_mut_ptr(),self.block.len(),self.state.as_mut_ptr(),self.state.len(),counts.as_mut_ptr(),counts.len(),events.len() as u64)};
            if status==3 {break}
            let n=usize::try_from(counts[0]).map_err(|_|"invalid ICY count")?;let a=usize::try_from(counts[1]).map_err(|_|"invalid ICY count")?;let m=usize::try_from(counts[2]).map_err(|_|"invalid ICY count")?;
            if !(1..=2).contains(&status) || n==0 || n>rest.len() || a>n || a>audio.len() || m>self.block.len(){return Err("Blood ICY demultiplexer failed".into())}
            if a!=0 {events.push(Event::Audio(audio[..a].to_vec()));}
            if status==2 {events.push(Event::Metadata(self.block[..m].to_vec()));}
            consumed+=n;
        }
        Ok(Feed{consumed,events})
    }
    /// Accept EOF during audio; reject an incomplete length byte or metadata block.
    pub fn finish(&self)->Result<(),String>{if unsafe{redux_icy_finish(self.state.as_ptr(),self.state.len())}==1 {Ok(())}else{Err("truncated ICY metadata framing".into())}}
}

#[cfg(test)] mod tests {
    use super::*;
    fn value<'a>(m:&'a[(String,String)],key:&str)->Option<&'a str>{m.iter().find(|x|x.0==key).map(|x|x.1.as_str())}
    #[test] fn metadata_decoding_bounds_and_smuggling() {
        let headers=b"ICY 200 OK\r\nIcY-NaMe: Station \x80\r\nicy-name: spoof\r\nicy-genre: Jazz\r\nicy-br: 128\r\nicy-description: alpha &amp; beta\r\nicy-url: https://station.invalid/\r\n\r\nicy-genre: hidden\r\n";
        let packet=b"StreamTitle='A; B &amp; C';StreamUrl='https://track.invalid/';StreamTitle='spoof';";
        let m=metadata(headers,packet);
        assert_eq!(value(&m,"name"),Some("Station €"));assert_eq!(value(&m,"title"),Some("A; B & C"));assert_eq!(value(&m,"description"),Some("alpha & beta"));
        assert_eq!(value(&m,"bitrate"),Some("128"));assert_eq!(value(&m,"genre"),Some("Jazz"));assert_eq!(value(&m,"url"),Some("https://station.invalid/"));assert_eq!(value(&m,"stream_url"),Some("https://track.invalid/"));
        assert!(metadata(&vec![b'x';16385],b"").is_empty());assert!(metadata(b"",&vec![b'x';4081]).is_empty());
        assert_eq!(value(&metadata(b"icy-description: bad\rsmuggled: x\r\n",b"StreamTitle='bad\nname';"),"title"),None);
        assert_eq!(value(&metadata(b"icy-br: 12x\r\n",b""),"bitrate"),None);
        assert_eq!(value(&metadata(b"", "StreamTitle='a\u{202e}b';".as_bytes()),"title"),Some("ab"));
        assert_eq!(value(&metadata(b"", b"StreamTitle='it\\'s';\0StreamTitle='hidden';"),"title"),Some("it's"));
    }
    fn fixture()->Vec<u8>{let mut data=vec![1,2,3,4,5,2];let mut block=b"StreamTitle='Generated';".to_vec();block.resize(32,0);data.extend(block);data.extend([6,7,8,9,10,0,11,12]);data}
    fn read_fixture(chunk:usize)->(Vec<u8>,Vec<Vec<u8>>) {
        let input=fixture();let mut d=Demux::new(5).unwrap();let mut audio=Vec::new();let mut meta=Vec::new();
        for part in input.chunks(chunk){let mut at=0;while at<part.len(){let got=d.feed(&part[at..]).unwrap();assert!(got.consumed>0);at+=got.consumed;for e in got.events {match e {Event::Audio(b)=>audio.extend(b),Event::Metadata(m)=>meta.push(m)}}}}
        d.finish().unwrap();(audio,meta)
    }
    #[test] fn generated_stream_is_chunk_invariant(){for chunk in 1..=64{let (a,m)=read_fixture(chunk);assert_eq!(a,vec![1,2,3,4,5,6,7,8,9,10,11,12]);assert_eq!(m,vec![b"StreamTitle='Generated';".to_vec(),Vec::new()]);assert_eq!(value(&metadata(b"",&m[0]),"title"),Some("Generated"));}}
    #[test] fn truncation_and_length_boundaries(){
        assert_eq!(interval(b"Icy-MetaInt: 16000\r\n"),Some(16000));assert_eq!(interval(b"icy-metaint: 1\rX: 9\r\n"),None);assert_eq!(interval(b"icy-metaint: 16777217\r\n"),None);
        assert!(Demux::new(0).is_err());assert!(Demux::new(16_777_217).is_err());assert!(Demux::new(16_777_216).is_ok());
        let mut d=Demux::new(3).unwrap();d.feed(&[1,2,3]).unwrap();assert!(d.finish().is_err());d.feed(&[1,65]).unwrap();assert!(d.finish().is_err());d.feed(&[0;15]).unwrap();assert!(d.finish().is_ok());
        let mut d=Demux::new(1).unwrap();let mut bytes=vec![9,255];bytes.extend(vec![b'A';4080]);let r=d.feed(&bytes).unwrap();assert_eq!(r.consumed,bytes.len());assert_eq!(r.events,vec![Event::Audio(vec![9]),Event::Metadata(vec![b'A';4080])]);
        assert!(d.feed(&vec![0;MAX_INPUT+1]).is_err());
    }
    #[test] fn event_cap_reports_exact_remaining_input(){let input=vec![0u8;20000];let mut d=Demux::new(1).unwrap();let mut at=0;let mut audio=0;let mut blocks=0;while at<input.len(){let result=d.feed(&input[at..]).unwrap();assert!(result.consumed>0);assert!(result.events.len()<=MAX_EVENTS);at+=result.consumed;for e in result.events {match e{Event::Audio(x)=>audio+=x.len(),Event::Metadata(x)=>{assert!(x.is_empty());blocks+=1}}}}assert_eq!(audio,10000);assert_eq!(blocks,10000);assert!(d.finish().is_ok());}
}

#[cfg(test)] mod generated_stream_tests {
    use super::*;
    #[test] fn random_chunking_preserves_hundreds_of_intervals(){
        let mut input=Vec::new();let mut expected_audio=Vec::new();let mut expected_meta=Vec::new();let mut seed=0x1234_5678u32;
        for block in 0..200u32 {for _ in 0..17 {seed=seed.wrapping_mul(1664525).wrapping_add(1013904223);let b=(seed>>24) as u8;input.push(b);expected_audio.push(b);}
            let n=(block%4) as usize;input.push(n as u8);let mut meta=vec![0;n*16];if n>0{for (i,b) in meta.iter_mut().take(n*16-3).enumerate(){*b=b'A'+(i%26) as u8;}expected_meta.push(meta[..n*16-3].to_vec());}else{expected_meta.push(Vec::new());}input.extend(meta);
        }
        input.extend([99,100]);expected_audio.extend([99,100]);
        let mut decoder=Demux::new(17).unwrap();let mut pos=0;let mut actual_audio=Vec::new();let mut actual_meta=Vec::new();
        while pos<input.len(){seed=seed.wrapping_mul(1664525).wrapping_add(1013904223);let limit=(pos+1+(seed%73) as usize).min(input.len());let result=decoder.feed(&input[pos..limit]).unwrap();assert!(result.consumed>0);pos+=result.consumed;for event in result.events{match event{Event::Audio(v)=>actual_audio.extend(v),Event::Metadata(v)=>actual_meta.push(v)}}}
        decoder.finish().unwrap();assert_eq!(actual_audio,expected_audio);assert_eq!(actual_meta,expected_meta);
    }
}




#[cfg(test)] mod streaming_metadata_tests {
    use super::*;
    fn get<'a>(v:&'a[(String,String)],key:&str)->Option<&'a str>{v.iter().find(|x|x.0==key).map(|x|x.1.as_str())}
    #[test] fn legacy_charsets_numeric_entities_and_case(){
        let cp1251=b"Content-Type: audio/mpeg; ChArSeT = \"WINDOWS-1251\"\r\nIcY-NaMe : \xcf\xf0\xe8\xe2\xe5\xf2\r\n";
        let tags=metadata(cp1251,b"StreamTitle='\xcf\xf0\xe8\xe2\xe5\xf2';");assert_eq!(get(&tags,"name"),Some("Привет"));assert_eq!(get(&tags,"title"),Some("Привет"));
        let cp=b"StreamTitle='\xcf\xf0\xe8\xe2\xe5\xf2';";assert_eq!(get(&metadata_with_fallback(b"",cp,FallbackEncoding::Windows1251),"title"),Some("Привет"));
        assert_eq!(get(&metadata_with_fallback(b"",b"StreamTitle='\xa4';",FallbackEncoding::Iso8859_15),"title"),Some("€"));
        assert_eq!(get(&metadata(b"icy-charset: ISO-8859-1\r\n",b"StreamTitle='caf\xe9';"),"title"),Some("café"));
        assert_eq!(get(&metadata(b"icy-charset: koi8-r\r\n",b"StreamTitle='\xf0\xd2\xc9\xd7\xc5\xd4';"),"title"),Some("Привет"));
        assert_eq!(get(&metadata(b"icy-charset: iso-8859-5\r\n",b"StreamTitle='\xbf\xe0\xd8\xd2\xd5\xe2';"),"title"),Some("Привет"));
        assert_eq!(get(&metadata(b"icy-charset: windows-1251\r\n","StreamTitle='café';".as_bytes()),"title"),Some("café"));
        assert_eq!(get(&metadata(b"",b"StreamTitle='A&#x20AC;&#233;&#10;B';"),"title"),Some("A€éB"));
        assert_eq!(interval(b"iCy-MeTaInT \t: 4096\r\n"),Some(4096));
    }
    #[test] fn tracker_retains_last_good_on_invalid_and_json_updates(){
        let mut t=MetadataTracker::default();let h=b"icy-name: Station\r\nContent-Type: audio/mpeg; charset=utf-8\r\n";
        assert_eq!(get(&t.update(h,b"StreamTitle='First';"),"title"),Some("First"));
        assert_eq!(get(&t.update(h,b"StreamTitle='bad"),"title"),Some("First"));
        assert_eq!(get(&t.update(b"icy-name: spoof\r",b"StreamTitle='Spoof';"),"title"),Some("First"));
        assert_eq!(get(&t.update(b"Content-Type: audio/mpeg; charset=\"utf-8\r\n",b"StreamTitle='Broken';"),"title"),Some("First"));
        assert_eq!(get(&t.update(h,b"StreamTitle='\xc3';"),"title"),Some("First"));
        assert_eq!(get(&t.update(h,b"StreamTitle='';"),"title"),Some("First"));
        assert_eq!(get(&t.update(h,b"StreamTitle='{\"t\":\"bad\",broken}';"),"title"),Some("First"));
        assert_eq!(get(&t.update(h,b"StreamTitle='{\"t\":\"Second\"}';"),"title"),Some("Second"));
        assert_eq!(get(&t.update(h,b"StreamTitle='{\"title\":\"Third\"}';"),"title"),Some("Third"));
        let tags=t.update(h,b"StreamTitle='{\"status\":0}';");assert_eq!(get(&tags,"title"),Some(""));assert_eq!(get(&tags,"name"),Some("Station"));
        t.reset();assert!(t.tags().is_empty());
    }
    #[test] fn fragmented_raw_response_preserves_title_and_url(){
        let headers=b"HTTP/1.1 200 OK\r\nIcY-NaMe : Test\r\nIcY-MeTaInT : 7\r\nicy-url : https://station.invalid/?a=1&b=2\r\nContent-Type: audio/mpeg; charset=UTF-8\r\n\r\n";
        for chunk in 1..=37 {let mut bytes=Vec::new();let packets:[&[u8];4]=[b"StreamTitle='Good';",b"StreamTitle='broken",b"StreamTitle='{\"t\":\"Next\"}';",b"StreamTitle='{\"status\":1}';"];
            for p in packets {bytes.extend([1,2,3,4,5,6,7]);let len=p.len().div_ceil(16);bytes.push(len as u8);bytes.extend(p);bytes.resize(bytes.len()+len*16-p.len(),0);}
            bytes.extend([8,9]);let mut d=Demux::new(interval(headers).unwrap()).unwrap();let mut t=MetadataTracker::default();let mut names=Vec::new();let mut audio=Vec::new();
            for part in bytes.chunks(chunk){let mut i=0;while i<part.len(){let got=d.feed(&part[i..]).unwrap();i+=got.consumed;for event in got.events {match event {Event::Audio(a)=>audio.extend(a),Event::Metadata(p)=>{let tags=t.update(headers,&p);names.push(get(&tags,"title").unwrap_or("missing").to_owned());assert_eq!(get(&tags,"url"),Some("https://station.invalid/?a=1&b=2"));}}}}}
            d.finish().unwrap();assert_eq!(names,["Good","Good","Next",""]);assert_eq!(audio.len(),30);
        }
    }
}


#[cfg(test)] mod extra_safety_tests {
    use super::*;
    fn get<'a>(v:&'a[(String,String)],key:&str)->Option<&'a str>{v.iter().find(|x|x.0==key).map(|x|x.1.as_str())}
    #[test] fn station_extra_fields_and_quoted_urls(){
        let h=b"iCy-Sr : 44100\r\nICY-PUB: 1\r\nicy-audio-info: bitrate=128;samplerate=44100\r\nicy-logo: 'https://station.invalid/logo'\r\nicy-url: \"https://station.invalid/\"\r\nicy-notice1: Notice\r\n";
        let m=metadata(h,b"");assert_eq!(get(&m,"sample_rate"),Some("44100"));assert_eq!(get(&m,"public"),Some("1"));assert_eq!(get(&m,"audio_info"),Some("bitrate=128;samplerate=44100"));assert_eq!(get(&m,"logo"),Some("https://station.invalid/logo"));assert_eq!(get(&m,"url"),Some("https://station.invalid/"));assert_eq!(get(&m,"notice1"),Some("Notice"));
        assert_eq!(get(&metadata(b"icy-pub: 2\r\nicy-sr: NaN\r\n",b""),"public"),None);
    }
    #[test] fn malformed_packet_is_atomic_and_invalid_surrogate_preserves_title(){
        let mut t=MetadataTracker::default();let h=b"icy-name: Good\r\n";t.update(h,b"StreamTitle='First';");
        assert_eq!(get(&t.update(h,b"StreamTitle='Spoof';StreamUrl='unfinished"),"title"),Some("First"));
        assert_eq!(get(&t.update(h,b"StreamTitle='Broken\n';StreamUrl='ok';"),"title"),Some("First"));
        assert_eq!(get(&t.update(h,b"StreamTitle='{\"t\":\"\\uD800\"}';"),"title"),Some("First"));
        assert_eq!(get(&t.update(h,b"StreamTitle='{\"t\":\"\\u041f\\u0440\\u0438\\u0432\\u0435\\u0442\"}';"),"title"),Some("Привет"));
    }
    #[test] fn raw_response_header_and_body_fragment_across_every_boundary(){
        let mut raw=b"ICY 200 OK\r\nIcY-nAmE : Synthetic\r\nIcY-MeTaInT : 4\r\n\r\n".to_vec();raw.extend([1,2,3,4,2]);let mut packet=b"StreamTitle='Station';".to_vec();packet.resize(32,0);raw.extend(packet);raw.extend([5,6]);
        for n in 1..=29 {let mut header=Vec::new();let mut demux:Option<Demux>=None;let mut tracker=MetadataTracker::default();let mut audio=Vec::new();let mut title=None;
            for fragment in raw.chunks(n){let mut i=0;while i<fragment.len(){if demux.is_none(){header.push(fragment[i]);i+=1;if header.ends_with(b"\r\n\r\n"){demux=Some(Demux::new(interval(&header).unwrap()).unwrap());}continue}
                let got=demux.as_mut().unwrap().feed(&fragment[i..]).unwrap();assert!(got.consumed>0);i+=got.consumed;for e in got.events {match e{Event::Audio(x)=>audio.extend(x),Event::Metadata(x)=>{let tags=tracker.update(&header,&x);assert_eq!(get(&tags,"name"),Some("Synthetic"));title=get(&tags,"title").map(str::to_owned);}}}}
            }
            demux.unwrap().finish().unwrap();assert_eq!(audio,[1,2,3,4,5,6]);assert_eq!(title.as_deref(),Some("Station"));
        }
    }
}




#[cfg(test)] mod long_radio_tests {
    use super::*;
    fn title(tags:&[(String,String)])->Option<&str>{tags.iter().find(|p|p.0=="title").map(|p|p.1.as_str())}
    #[test] fn long_fragmented_rebuffer_and_metadata_change_sequence(){
        let headers=b"ICY 200 OK\r\nIcy-Name: Synthetic\r\nIcy-MetaInt: 5\r\nContent-Type: audio/mpeg; charset=utf-8\r\n\r\n";
        let mut stream=Vec::new();let mut expected_audio=Vec::new();let mut expected_titles=Vec::new();let mut current=String::new();
        for n in 0..1200usize {
            let sound=[(n%251) as u8,1,2,3,4];stream.extend(sound);expected_audio.extend(sound);
            let packet:Vec<u8>=match n%8 {
                0=>{current=format!("Item {n}");format!("StreamTitle='{current}';").into_bytes()},
                1=>b"StreamTitle='Spoof';StreamUrl='broken".to_vec(),
                2=>Vec::new(),
                3=>{current=format!("Live {n}");format!("StreamTitle='{{\"t\":\"{current}\"}}';").into_bytes()},
                4=>b"StreamTitle='\xc3';".to_vec(),
                5=>{current.clear();b"StreamTitle='{\"status\":1}';".to_vec()},
                6=>b"StreamTitle='';".to_vec(),
                _=>{current=format!("Final {n}");format!("StreamTitle='{current}';").into_bytes()},
            };
            let blocks=packet.len().div_ceil(16);stream.push(blocks as u8);let len=packet.len();stream.extend(packet);stream.resize(stream.len()+blocks*16-len,0);expected_titles.push(current.clone());
        }
        stream.extend([9,8]);expected_audio.extend([9,8]);
        let mut demux=Demux::new(interval(headers).unwrap()).unwrap();let mut tracker=MetadataTracker::default();let mut actual_audio=Vec::new();let mut titles=Vec::new();let mut pos=0usize;let mut seed=0x93a5_81efu32;
        while pos<stream.len(){
            // Rebuffering yields an empty input repeatedly without resetting state.
            if pos%11==0 {let empty=demux.feed(&[]).unwrap();assert_eq!(empty.consumed,0);assert!(empty.events.is_empty());}
            seed=seed.wrapping_mul(1664525).wrapping_add(1013904223);let end=(pos+1+(seed as usize%23)).min(stream.len());let result=demux.feed(&stream[pos..end]).unwrap();assert!(result.consumed>0);pos+=result.consumed;
            for event in result.events {match event {Event::Audio(v)=>actual_audio.extend(v),Event::Metadata(v)=>{let tags=tracker.update(headers,&v);titles.push(title(&tags).unwrap_or("").to_owned());}}}
        }
        demux.finish().unwrap();assert_eq!(actual_audio,expected_audio);assert_eq!(titles,expected_titles);assert_eq!(titles.len(),1200);
    }
}

#[cfg(test)] mod clock_tests {
    use super::*;
    fn title(v:&[(String,String)])->Option<&str>{v.iter().find(|p|p.0=="title").map(|p|p.1.as_str())}
    #[test] fn fragmented_legacy_utf8_repeats_clear_and_reconnection(){
        let h=b"icy-name: Synthetic\r\nicy-metaint: 3\r\n";
        let packets:[&[u8];7]=[b"StreamTitle='caf\xe9';", "StreamTitle='café';".as_bytes(), b"", b"StreamTitle='broken", b"StreamTitle='';", b"StreamTitle='{\"status\":1}';", b"StreamTitle='Final';"];
        let mut wire=Vec::new();for p in packets {wire.extend([7,8,9]);let n=p.len().div_ceil(16);wire.push(n as u8);wire.extend(p);wire.resize(wire.len()+n*16-p.len(),0);}wire.push(42);
        for chunk in 1..=67 {
            let mut tracker=MetadataTracker::default();let mut demux=Demux::new(3).unwrap();let mut n=0;let mut audio=Vec::new();
            for fragment in wire.chunks(chunk){let mut offset=0;while offset<fragment.len(){let got=demux.feed(&fragment[offset..]).unwrap();assert!(got.consumed>0);offset+=got.consumed;for event in got.events{match event{Event::Audio(bytes)=>audio.extend(bytes),Event::Metadata(packet)=>{n+=1;tracker.schedule(h,&packet,n*10).unwrap();}}}}}
            assert_eq!(audio.len(),22);assert_eq!(tracker.pending_len(),7);assert!(tracker.advance(9).is_empty());
            assert_eq!(title(&tracker.advance(10)[0]),Some("café"));assert!(tracker.advance(50).is_empty());
            assert_eq!(title(&tracker.advance(60)[0]),Some(""));assert_eq!(title(&tracker.advance(70)[0]),Some("Final"));
            // New connection framing does not discard already buffered title events.
            tracker.schedule(h,b"StreamTitle='Buffered';",80).unwrap();let _new_connection=Demux::new(3).unwrap();
            tracker.schedule(h,b"StreamTitle='Reconnected';",90).unwrap();
            assert_eq!(title(&tracker.advance(80)[0]),Some("Buffered"));assert_eq!(title(&tracker.advance(90)[0]),Some("Reconnected"));
        }
    }
    #[test] fn backpressure_discontinuity_and_reset_are_bounded(){
        let mut t=MetadataTracker::default();for i in 0..32 {t.schedule(b"",b"StreamTitle='A';",i).unwrap();}
        assert!(t.schedule(b"",b"",32).is_err());assert_eq!(t.pending_len(),32);
        assert_eq!(t.advance(0).len(),1);assert_eq!(t.pending_len(),31);
        assert!(t.schedule(b"",b"",1).is_err());assert!(t.schedule(&vec![0;16385],b"",32).is_err());
        t.schedule(b"",b"StreamTitle='B';",32).unwrap();t.discard_pending();assert_eq!(title(&t.tags()),Some("A"));
        t.schedule(b"",b"StreamTitle='C';",1).unwrap();t.reset();assert!(t.tags().is_empty());assert_eq!(t.pending_len(),0);
    }
}

#[cfg(test)] mod packet_clock_tests {
    use super::*;
    #[test] fn read_ahead_fragmentation_and_complete_frame_alignment(){
        let mut wire=Vec::new();let mut expected=Vec::new();
        for n in 0..4u8 {for j in 0..6u8{wire.push(n*6+j);expected.push(n*6+j);}let text=format!("StreamTitle='{n}';");let data=text.as_bytes();let k=data.len().div_ceil(16);wire.push(k as u8);wire.extend(data);wire.resize(wire.len()+16*k-data.len(),0);}
        for chunk in 1..=73 {let mut demux=PositionedDemux::new(6).unwrap();let mut q=PacketBoundaries::default();let mut audio=Vec::new();let mut off=0;
            while off<wire.len(){let end=(off+chunk).min(wire.len());let feed=demux.feed(&wire[off..end]).unwrap();assert!(feed.consumed>0);off+=feed.consumed;for ev in feed.events{match ev{PositionedEvent::Audio{offset,bytes}=>{assert_eq!(offset,audio.len() as u64);audio.extend(bytes)},PositionedEvent::Metadata{offset,bytes}=>q.push(offset,&bytes,demux.audio_offset()).unwrap()}}}
            demux.finish().unwrap();assert_eq!(audio,expected);assert_eq!(demux.audio_offset(),24);
            let mut results=Vec::new();for pos in (0..24).step_by(4){for m in q.packet(Some(pos),4,24).unwrap(){results.push((pos,m.boundary,m.alignment));}}
            assert_eq!(results,vec![(8,6,PacketAlignment::LaterPacket),(12,12,PacketAlignment::ExactStart),(20,18,PacketAlignment::LaterPacket)]);assert_eq!(q.pending_len(),1);
        }
    }
    #[test] fn rejects_unverified_missing_late_and_invalid_positions(){
        let mut q=PacketBoundaries::default();q.push(4,b"x",20).unwrap();assert!(q.packet(None,4,20).is_err());assert!(q.packet(Some(-1),4,20).is_err());assert!(q.packet(Some(0),0,20).is_err());assert_eq!(q.pending_len(),1);
        assert!(q.packet(Some(0),4,20).unwrap().is_empty());assert!(q.push(3,b"late",20).is_err());assert!(q.packet(Some(3),4,20).is_err());assert!(q.packet(Some(19),4,20).is_err());
        assert_eq!(q.packet(Some(4),4,20).unwrap()[0].alignment,PacketAlignment::ExactStart);
        for i in 0..32 {q.push(8+i,b"x",40).unwrap();}assert!(q.push(40,b"x",40).is_err());assert_eq!(q.pending_len(),32);
    }
}


#[cfg(test)] mod typed_station_fallback_tests {
    use super::*;
    fn name(tags:&[(String,String)])->Option<&str>{tags.iter().find(|(k,_)|k=="name").map(|(_,v)|v.as_str())}
    fn title(tags:&[(String,String)])->Option<&str>{tags.iter().find(|(k,_)|k=="title").map(|(_,v)|v.as_str())}
    #[test] fn long_fallback_is_typed_and_real_headers_win() {
        let _blood=crate::BloodThread::enter().unwrap();
        let long="é".repeat(700);assert!(long.len()>1024);
        let fallback=StationFallback::new(&long).unwrap();
        assert!(StationFallback::new("bad\nname").is_err());
        let mut tracker=MetadataTracker::default();tracker.set_station_fallback(Some(fallback.clone()));
        assert_eq!(name(&tracker.update(b"",b"")),Some(long.as_str()));
        let real=tracker.update(b"icy-name: Real\r\n",b"StreamTitle='Before';");
        assert_eq!(name(&real),Some("Real"));assert_eq!(title(&real),Some("Before"));
        let malformed=tracker.update(b"icy-name: Spoof\rinjected: bad\r\n",b"StreamTitle='broken");
        assert_eq!(name(&malformed),Some("Real"));assert_eq!(title(&malformed),Some("Before"));
        tracker.reset();tracker.set_station_fallback(Some(fallback));
        tracker.schedule(b"icy-name: \r\n",b"StreamTitle='First';",100).unwrap();
        tracker.schedule(b"",b"StreamTitle='Second';",200).unwrap();
        tracker.schedule(b"icy-name: Spoof\rinjected: bad\r\n",b"StreamTitle='broken",300).unwrap();
        assert!(tracker.advance(99).is_empty());
        let updates=tracker.advance(100);assert_eq!(name(&updates[0]),Some(long.as_str()));assert_eq!(title(&updates[0]),Some("First"));
        assert!(tracker.advance(199).is_empty());
        let updates=tracker.advance(200);assert_eq!(name(&updates[0]),Some(long.as_str()));assert_eq!(title(&updates[0]),Some("Second"));
        assert!(tracker.advance(300).is_empty());
        tracker.reset();assert!(tracker.tags().is_empty());
    }
}
