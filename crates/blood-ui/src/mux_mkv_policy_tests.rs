//! Differential checks against the independent pre-port codec validators.
use super::*;
fn admitted(params: &[u64;13], codec: &[u8], extra: &[u8]) -> bool {
    let mut out = [0i64;4];
    unsafe { redux_mux_mkv_stream_policy(params.as_ptr(),params.len(),codec.as_ptr(),codec.len(),extra.as_ptr(),extra.len(),b"eng".as_ptr(),3,out.as_mut_ptr(),out.len()) != 0 }
}
#[test]
fn stream_codec_checks_match_independent_reference() {
    let _scope = crate::BloodThread::enter().unwrap();
    let video=[1,64,48,0,0,0,0,0,0,25,1,1,1];
    let seed=[1,100,0,10,255,225,0,1,0x67,1,0,1,0x68];
    for len in 0..=seed.len() {
        assert_eq!(admitted(&video,b"h264",&seed[..len]),valid_avcc(&seed[..len]),"length {len}");
    }
    for i in 0..seed.len() {
        for value in [0,1,2,127,255] {
            let mut data=seed; data[i]=value;
            assert_eq!(admitted(&video,b"h264",&data),valid_avcc(&data),"byte {i}={value}");
        }
    }
    for rate in [44100,48000] {
        for channels in [1,2] {
            let audio=[2,0,0,rate,channels,0,0,0,0,0,0,0,0];
            for first in 0u8..=255 {
                for second in [0,8,16,24,128,136,144,152,255] {
                    let config=[first,second];
                    assert_eq!(admitted(&audio,b"aac",&config),valid_aac(&config,rate as u32,channels as u32),"{config:?}, {rate}, {channels}");
                }
            }
        }
    }
}

// Independent reference from the pre-port packet_info behavior.
fn reference_packet(p:[i64;9], s:[i64;5], codec:&[u8], extra:&[u8], data:&[u8], mut state:[i64;4]) -> Option<([i64;5],[i64;4])> {
    let [_,pts,dts,duration,key,restart,skip,discard,origin]=p;
    if restart!=0 || pts==i64::MIN || duration<0 || state[1]!=0 {return None;}
    if dts!=i64::MIN && state[3]!=0 && dts<state[2] {return None;}
    if state[0]==0 && s[0]==1 && key==0 {return None;}
    if skip!=0 && (state[0]!=0 || s[4]!=skip) {return None;}
    let aac=codec==b"aac";
    let discard_ns=if discard==0 {0} else {if !aac || s[3]==0 || discard>1024 {return None;} discard.checked_mul(1_000_000_000)? / s[3]};
    let delay=if s[4]==0 {0} else {(s[4]*1_000_000+s[3]-1)/s[3]};
    let pts_ms=pts.checked_sub(origin)?.checked_add(delay)?;
    if pts_ms<0 || pts_ms/1000>9_000_000_000_000 {return None;}
    let dts_ms=if dts==i64::MIN {-1} else {dts.checked_sub(origin)?.checked_add(delay)?/1000};
    if data.is_empty() || data.len()>64*1024*1024 {return None;}
    if codec.starts_with(b"pcm_") {let block=s[1] as usize*(s[2] as usize/8);if block==0 || data.len()%block!=0{return None;}}
    if codec==b"h264" {
        let width=usize::from((extra[4]&3)+1);let mut i=0usize;
        while i<data.len() {if data.len()-i<width{return None;}let mut n=0usize;for &b in &data[i..i+width]{n=n.checked_mul(256)?.checked_add(b as usize)?;}i+=width;if n==0 || n>data.len()-i{return None;}i+=n;}
    }
    if aac && data.len()>=2 && data[0]==255 && data[1]&240==240{return None;}
    if s[0]==3 && (duration<=0 || std::str::from_utf8(data).is_err() || data.contains(&0)){return None;}
    let dur=if s[0]==3 || (aac && duration>0) {duration.checked_add(999)?/1000} else {0};
    let end=pts.checked_sub(origin)?.checked_add(duration)?.max(0).saturating_add(999)/1000;
    state[0]=1;if discard!=0 {state[1]=1;}if dts!=i64::MIN {state[2]=dts;state[3]=1;}
    Some(([pts_ms/1000,dts_ms,dur,discard_ns,end],state))
}
#[test]
fn packet_policy_matches_pre_port_reference() {
    let _scope=crate::BloodThread::enter().unwrap();
    let cases:Vec<(&[u8],[i64;5],&[u8],&[u8])>=vec![
        (b"pcm_s16le",[2,2,16,48000,0],&[],&[1,2,3,4]),
        (b"aac",[2,2,0,48000,1024],&[],&[17,34]),
        (b"aac",[2,2,0,48000,1024],&[],&[255,241]),
        (b"h264",[1,0,0,0,0],&[1,0,0,0,255],&[0,0,0,2,101,1]),
        (b"subrip",[3,0,0,0,0],&[],b"text"),
        (b"subrip",[3,0,0,0,0],&[],&[255]),
    ];
    for (codec,stream,extra,data) in cases {
        for pts in [i64::MIN,-1,0,999,1_000_000,i64::MAX] {
            for origin in [-1,0,1000] { for duration in [-1,0,1,1001,i64::MAX] {
                for key in [0,1] { for discard in [0,1,1025] {
                    let packet=[0,pts,0,duration,key,0,0,discard,origin];
                    let original=[0i64;4];let mut actual_state=original;let mut actual=[0i64;5];
                    let ok=unsafe {redux_mux_mkv_packet_policy(packet.as_ptr(),packet.len(),stream.as_ptr(),stream.len(),codec.as_ptr(),codec.len(),extra.as_ptr(),extra.len(),data.as_ptr(),data.len(),actual_state.as_mut_ptr(),actual_state.len(),actual.as_mut_ptr(),actual.len())};
                    let expected=reference_packet(packet,stream,codec,extra,data,original);
                    assert_eq!(ok==1,expected.is_some(),"{codec:?} {packet:?}");
                    if let Some((out,state))=expected {assert_eq!(actual,out);assert_eq!(actual_state,state);}
                }}
            }}
        }
    }
}
