
#[cfg(test)]
mod independent_packet_pairing {
    use super::*;
    use crate::decode::{Cancel,Decoder,Frame};
    #[test]
    fn encoded_timeline_matches_source() {
        let _rt=crate::BloodThread::enter().unwrap();
        let mut failures=Vec::new();
        let mut attempted=0;
        for (ext,encoder,codec) in [("ac3","ac3",Codec::Ac3),("eac3","eac3",Codec::Eac3),("dts","dca",Codec::Dts)] {
            let name=format!("nonperiodic.{ext}");
            let media=crate::fixtures::Media::new(&name,&["-f","lavfi","-i","anoisesrc=r=48000:seed=72129:d=2.2:amplitude=0.2","-ac","2","-threads","1","-c:a",encoder,"-strict","-2","-b:a",if codec==Codec::Dts{"768k"}else{"192k"}]);
            let mut decoder=Decoder::open_media(media.0.to_str().unwrap(),&Cancel::default(),false).unwrap();
            assert!(decoder.direct_reader());
            assert!(Route::plan(&decoder,Options::default()).is_none());
            let route=Route::plan(&decoder,Options{ac3:true,eac3:true,dts:true}).unwrap();
            let mut ref_data=Vec::new();let mut full=Vec::new();
            while let Some(Frame::Audio{timestamp_ms,samples})=decoder.next_frame().unwrap(){
                let f=route.frame(&decoder,timestamp_ms,samples.len()/2).expect("full packet for linear input");
                assert_eq!(f.codec,codec);assert_eq!(f.rate,48000);
                assert!(route.frame(&decoder,timestamp_ms,samples.len()/2).is_none());
                full.extend_from_slice(&f.data);
                ref_data.push((timestamp_ms,samples,f.data));
            }
            assert!(std::fs::read(&media.0).unwrap()==full);
            for seek in [600,0,1,31,32,33,517,776,777,1139,1799,600,0] {
                attempted+=1;
                decoder.seek(seek).unwrap();route.reset();
                let mut seen=0;let mut last=None;let mut exact=true;let mut exact_pcm=true;
                while seen<16 {
                    let Some(Frame::Audio{timestamp_ms,samples})=decoder.next_frame().unwrap() else{break};
                    let Some(p)=route.frame(&decoder,timestamp_ms,samples.len()/2) else{
                        eprintln!("UNPAIRED|{ext}|target={seek}|pts={timestamp_ms}|frames={}",samples.len()/2);
                        exact=false;break
                    };
                    assert!(route.frame(&decoder,timestamp_ms,samples.len()/2).is_none(),"row replay");
                    let Some(i)=ref_data.iter().position(|(t,_,b)|*t==timestamp_ms && *b==p.data) else {exact=false;break};
                    if last.is_some_and(|j:usize|j+1!=i)||ref_data[i].1.len()!=samples.len(){exact=false;break}
                    exact_pcm&=ref_data[i].1==samples;
                    last=Some(i);seen+=1;
                }
                eprintln!("PAIR_CHECK|{ext}|target={seek}|count={seen}|packets_exact={exact}|pcm_same={exact_pcm}");
                if !exact||seen<2 {failures.push((ext,seek));}
            }
        }
        eprintln!("PAIR_RESULT|total={attempted}|failed={}",failures.len());
        assert_eq!(attempted,39);assert!(failures.is_empty(),"unmatched {failures:?}");
    }
}
