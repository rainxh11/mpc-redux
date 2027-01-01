//! Optional compressed packets for exclusive IEC 61937 output.
//! Index validation precedes the first device probe. A matching decoded
//! frame remains in the queue until the encoded write has been accepted.
use super::{Decoder,TrackKind};
use std::cell::Cell;
use crate::{bitstream::{self,Codec,Preflight},settings,splitter_api::UNKNOWN};
unsafe extern "C" {
    fn redux_bitstream_route_rate(rate:u32)->i32;
    fn redux_codec_encoded_acquire(handle:u64,stream:i32,codec:u32,rows:u64,count:u64)->u64;
    fn redux_codec_encoded_release(token:u64);
    fn redux_codec_encoded_row(handle:u64,token:u64,time:i64,samples:*const f32,count:u64)->u64;
}

#[derive(Clone,Copy,Default)]
pub(crate) struct Options {
    ac3:bool,
    eac3:bool,
    dts:bool,
}
impl Options {
    pub fn from_settings()->Self {
        Self {
            ac3:settings::output_value("bBitstreamAC3",0)!=0,
            eac3:settings::output_value("bBitstreamEAC3",0)!=0,
            dts:settings::output_value("bBitstreamDTS",0)!=0,
        }
    }
    pub fn enabled(self,codec:Codec)->bool {
        match codec { Codec::Ac3=>self.ac3,Codec::Eac3=>self.eac3,Codec::Dts=>self.dts }
    }
}

pub(crate) struct Encoded {
    pub codec:Codec,
    pub rate:u32,
    pub data:Vec<u8>,
}
pub(crate) struct Route {
    stream:i32,
    codec:Codec,
    rate:u32,
    lease:u64,
    // Match by source presentation time, even after a discontinuous seek.
    packets:Vec<(i64,usize)>,
    last_row:Cell<Option<usize>>,
}

impl Route {
    pub fn plan(decoder:&Decoder,options:Options)->Option<Self> {
        let stream=decoder.selected_track(TrackKind::Audio)?;
        let track=decoder.metadata().tracks.iter().find(|s|s.stream_index==stream)?;
        let codec=match track.codec.as_str() {
            "ac3"=>Codec::Ac3,"eac3"=>Codec::Eac3,"dts"|"dca"=>Codec::Dts,
            _=>return None,
        };
        if !options.enabled(codec) || !decoder.direct_reader(){return None}
        let index=decoder.index.as_ref()?;
        let origin=decoder.origin_ms();
        let mut check=if codec==Codec::Eac3 {Preflight::new_eac3_batches()} else {Preflight::new(codec)};
        let mut packets=Vec::<(i64,usize)>::new();
        for (row,time,untrimmed) in index.audio_rows(stream) {
            if (packets.len()&255)==0 && decoder._cancel.cancelled(){return None}
            if !untrimmed || time==UNKNOWN {return None}
            let packet=index.audio_packet(row)?;
            if !check.push(packet) {return None}
            let pts=time.checked_add(500)?.div_euclid(1000).checked_sub(origin)?;
            if packets.last().is_some_and(|&(prev,_)|prev>=pts){return None}
            packets.try_reserve(1).ok()?;
            packets.push((pts,row));
        }
        let result=check.finish()?;
        if result.packets!=packets.len() as u64 || result.codec!=codec || result.total_samples==0 || unsafe{redux_bitstream_route_rate(result.sample_rate)}!=1 {return None}
        let (rows,count)=index.table();
        let lease=unsafe{redux_codec_encoded_acquire(decoder.handle,stream,codec as u32,rows,count)};
        if lease==0 {return None}
        Some(Self{stream,codec,rate:result.sample_rate,lease,packets,last_row:Cell::new(None)})
    }

    /// Called after every successful seek, even if the target timestamp is unchanged.
    pub fn reset(&self) { self.last_row.set(None); }

    pub fn frame(&self,decoder:&Decoder,time:i64,samples:&[f32])->Option<Encoded>{
        if decoder.selected_track(TrackKind::Audio)!=Some(self.stream) || samples.len()%2!=0 {return None}
        let frames=samples.len()/2;
        let actual=unsafe{redux_codec_encoded_row(decoder.handle,self.lease,time,samples.as_ptr(),samples.len() as u64)};
        if actual==0 {return None}
        let i=self.packets.partition_point(|&(pts,_)|pts<time.saturating_sub(1));
        let &(pts,row)=self.packets.get(i)?;
        if pts.abs_diff(time)>1 || actual-1!=row as u64 {return None}
        let data=decoder.index.as_ref()?.audio_packet(row)?;
        let (_,samples)=bitstream::inspect(self.codec,data)?;
        if !bitstream::paired_frames(samples,self.rate,frames) || !bitstream::pair_once(self.last_row.get(),row) {return None}
        self.last_row.set(Some(row));
        Some(Encoded{codec:self.codec,rate:self.rate,data:data.to_vec()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::{Cancel,Frame};

    #[test]
    #[ignore="requires FFmpeg encoders; decodes to memory only"]
    fn coded_audio_remains_paired_with_decoded_pcm_across_seek() {
        let _rt=crate::BloodThread::enter().unwrap();
        for (name,encoder,codec) in [("paired.ac3","ac3",Codec::Ac3),("paired.eac3","eac3",Codec::Eac3),("paired.dts","dca",Codec::Dts)] {
            let media=crate::fixtures::Media::new(name,&["-f","lavfi","-i","anullsrc=r=48000:cl=stereo:d=1","-c:a",encoder,"-strict","-2","-b:a",if codec==Codec::Dts {"768k"} else {"192k"}]);
            let mut decoder=Decoder::open_media(media.0.to_str().unwrap(),&Cancel::default(),false).unwrap();
            assert!(decoder.direct_reader(),"{name}");
            assert!(Route::plan(&decoder,Options::default()).is_none());
            let route=Route::plan(&decoder,Options{ac3:true,eac3:true,dts:true}).unwrap_or_else(||panic!("invalid route for {name}"));
            assert_eq!(route.codec,codec);
            let mut bytes=Vec::new();
            while let Some(Frame::Audio{timestamp_ms,samples})=decoder.next_frame().unwrap() {
                let packet=route.frame(&decoder,timestamp_ms,&samples).unwrap_or_else(||panic!("{name}: {timestamp_ms}"));
                assert!(route.frame(&decoder,timestamp_ms,&samples).is_none(), "duplicate packet row must fall back");
                bytes.extend(packet.data);
            }
            let expected=std::fs::read(&media.0).unwrap();
            assert!(bytes==expected,"{name}: recovered {} of {} bytes",bytes.len(),expected.len());
            decoder.seek(600).unwrap();
            route.reset();
            let Some(Frame::Audio{timestamp_ms,samples})=decoder.next_frame().unwrap() else {panic!()};
            assert!(route.frame(&decoder,timestamp_ms,&samples).is_some());
        }
    }
}

impl Drop for Route {
    fn drop(&mut self) { unsafe { redux_codec_encoded_release(self.lease) } }
}


#[cfg(test)]
mod lease_tests {
    use super::*;
    use crate::decode::{Cancel,Decoder,Frame};
    fn next(d:&mut Decoder)->(i64,Vec<f32>) {
        loop {match d.next_frame().unwrap(){Some(Frame::Audio{timestamp_ms,samples})=>return(timestamp_ms,samples),Some(_)=>(),None=>panic!("missing audio")}}
    }
    fn decode_all(d:&mut Decoder)->Vec<f32> {
        let mut out=Vec::new();while let Some(frame)=d.next_frame().unwrap(){if let Frame::Audio{samples,..}=frame{out.extend(samples)}}out
    }
    #[test]
    #[ignore="requires FFmpeg AC-3 encoder"]
    fn encoded_route_lifetime_preflight_replacement_and_pcm_fallback() {
        let _rt=crate::BloodThread::enter().unwrap();
        let media=crate::fixtures::Media::new("lease.ac3",&["-f","lavfi","-i","anoisesrc=r=48000:seed=573:d=2.2","-ac","2","-threads","1","-c:a","ac3","-b:a","192k"]);
        let path=media.0.to_str().unwrap();let enabled=Options{ac3:true,eac3:true,dts:true};
        let mut reference=Decoder::open_media(path,&Cancel::default(),false).unwrap();let linear=decode_all(&mut reference);
        let mut a=Decoder::open_media(path,&Cancel::default(),false).unwrap();
        let mut b=Decoder::open_media(path,&Cancel::default(),false).unwrap();
        let stale=Route::plan(&a,enabled).unwrap();let live=Route::plan(&a,enabled).unwrap();
        let other=Route::plan(&b,enabled).unwrap();
        let (tb,pb)=next(&mut b);assert!(live.frame(&b,tb,&pb).is_none(),"foreign decoder accepted");assert!(other.frame(&b,tb,&pb).is_some());
        let (ta,pa)=next(&mut a);assert!(stale.frame(&a,ta,&pa).is_none(),"replaced plan accepted");
        assert!(live.frame(&a,ta+3,&pa).is_none(),"wrong timestamp accepted");
        assert!(live.frame(&a,ta,&pa[..pa.len()-2]).is_none(),"partial PCM accepted");
        let mut altered=pa.clone();altered[0]=f32::from_bits(altered[0].to_bits()^1);
        assert!(live.frame(&a,ta,&altered).is_none(),"altered PCM accepted");
        assert!(live.frame(&a,ta,&pa).is_some());
        live.reset();assert!(live.frame(&a,ta,&pa).is_none(),"reset without seek reused a frame");
        let (old_t,old_pcm)=next(&mut a);let (new_t,new_pcm)=next(&mut a);
        assert!(live.frame(&a,old_t,&old_pcm).is_none(),"stale PCM accepted");
        assert!(live.frame(&a,new_t,&new_pcm).is_some());
        assert!(Route::plan(&a,Options::default()).is_none(),"disabled plan unexpectedly succeeded");
        drop(stale);let (ta,pa)=next(&mut a);assert!(live.frame(&a,ta,&pa).is_some(),"failed plan or old drop disabled live plan");
        a.seek(600).unwrap();live.reset();let (ta,pa)=next(&mut a);assert!(live.frame(&a,ta,&pa).is_some());assert!(live.frame(&a,ta,&pa).is_none(),"duplicate accepted");
        // When the encoded sink is unavailable, the same whole-packet PCM
        // must still reach the graph without duplicated or missing samples.
        unsafe extern "C" {fn redux_graph_audio_limit(pts:i64,position:i64,target:i64,frames:i64,buffered:i64,rate:i64,limit:i64)->i64;}
        a.seek(600).unwrap();live.reset();let mut fallback=Vec::new();
        while let Some(frame)=a.next_frame().unwrap(){if let Frame::Audio{timestamp_ms,samples}=frame {
            let encoded=live.frame(&a,timestamp_ms,&samples).expect("unpaired complete packet");
            assert_eq!(encoded.codec,Codec::Ac3);
            let skip=if timestamp_ms<600 {unsafe{redux_graph_audio_limit(timestamp_ms,600,600,(samples.len()/2) as i64,0,20,12000)}} else {0};
            assert!(skip>=0 && skip<=samples.len() as i64/2);
            fallback.extend_from_slice(&samples[skip as usize*2..]);
        }}
        assert_eq!(fallback,linear[600*96..],"planned-route PCM fallback differs");
        drop(live);a.seek(600).unwrap();let actual=decode_all(&mut a);assert_eq!(actual,linear[600*96..],"dropping route did not restore exact PCM seek");
        drop(b);drop(other); // lease remains valid without its decoder
        let cancel=Cancel::default();let mut interrupted=Decoder::open_media(path,&cancel,false).unwrap();
        let pending=Route::plan(&interrupted,enabled).unwrap();interrupted.seek(600).unwrap();
        cancel.cancel();assert!(interrupted.next_frame().is_err(),"planned replay ignored cancellation");
        drop(interrupted);drop(pending);
        for rate in [32000,44100] {
            let name=format!("rate-{rate}.ac3");let source=format!("anoisesrc=r={rate}:seed=921:d=1.2");
            let m=crate::fixtures::Media::new(&name,&["-f","lavfi","-i",&source,"-ac","2","-c:a","ac3","-b:a","192k"]);
            let mut d=Decoder::open_media(m.0.to_str().unwrap(),&Cancel::default(),false).unwrap();
            assert!(d.direct_reader());assert!(Route::plan(&d,enabled).is_none(),"unproven resampled route admitted");
            let full=decode_all(&mut d);d.seek(600).unwrap();assert_eq!(decode_all(&mut d),full[600*96..],"PCM fallback lost exact seek");
        }
    }
}

