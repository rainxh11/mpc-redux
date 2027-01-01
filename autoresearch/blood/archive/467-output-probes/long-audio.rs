
#[cfg(test)]
mod independent_long_eac3 {
    use super::*;
    use std::time::{Instant,Duration};
    fn input()->String {std::env::var("REDUX_LONG_AUDIO").unwrap()}
    fn active(cancel:&Cancel)->Decoder {
        let d=Decoder::open_media(&input(),cancel,false).unwrap();
        assert!(d.direct_reader(),"Blood reader required");
        d
    }
    #[test]
    fn long_seek_reference() {
        let _blood=crate::BloodThread::enter().unwrap();
        let mut ref_d=Decoder::open_options(&input(),&Cancel::default(),false).unwrap();
        let mut audio=vec![]; let mut video=vec![];
        while let Some(f)=ref_d.next_frame().unwrap() {
            match f {
                Frame::Audio{timestamp_ms,samples}=>audio.push((timestamp_ms,samples)),
                Frame::Video{timestamp_ms,bgra,..}=>video.push((timestamp_ms,bgra)),
                _=>{}
            }
        }
        assert_eq!(video.len(),1800);
        assert_eq!(audio.len(),5625);
        assert!(audio.iter().all(|(_,p)|p.iter().all(|s|s.is_finite())));
        let mut d=active(&Cancel::default());
        let mut bad=vec![];
        for target in [500, 1089, 20000, 112823, 179500, 0, 179500, 1709, 0] {
            let aim_a=audio.partition_point(|(t,_)| *t<target);
            let aim_v=video.partition_point(|(t,_)| *t<target);
            let now=Instant::now(); d.seek(target).unwrap();
            let mut na=0; let mut nv=0; let mut first=None;
            let mut ok_a=true;let mut ok_v=true;
            loop {
                let Some(f)=d.next_frame().unwrap() else {break};
                match f {
                    Frame::Audio{timestamp_ms,samples} if timestamp_ms>=target && na<5=>{
                        first.get_or_insert(now.elapsed().as_millis());
                        ok_a &= audio.get(aim_a+na)==Some(&(timestamp_ms,samples));na+=1;
                    },
                    Frame::Video{timestamp_ms,bgra,..} if timestamp_ms>=target && nv<3=>{
                        ok_v &= video.get(aim_v+nv)==Some(&(timestamp_ms,bgra));nv+=1;
                    },
                    _=>{}
                }
                if na>=5 && nv>=3 {break;}
                assert!(now.elapsed()<Duration::from_secs(15));
            }
            eprintln!("REPLAY|target={target}|audio={na}|video={nv}|audio_exact={ok_a}|video_exact={ok_v}|audio_wait_ms={first:?}|total_ms={}",now.elapsed().as_millis());
            if !ok_a||!ok_v||na!=5||nv!=3{bad.push(target);}
        }
        assert!(bad.is_empty(),"bad targets {bad:?}");
    }
    #[test]
    fn cancel_long_replay(){
        let _blood=crate::BloodThread::enter().unwrap();
        let stop=Cancel::default();let mut d=active(&stop);
        d.seek(179500).unwrap();
        let task=std::thread::spawn(move || {std::thread::sleep(Duration::from_millis(6));stop.cancel();Instant::now()});
        let mut status="limit";let mut count=0;
        for _ in 0..256 {
            match d.next_frame(){
                Ok(Some(_))=>count+=1,
                Ok(None)=>{status="eos";break},
                Err(_)=>{status="interrupted";break}
            }
        }
        let done=Instant::now();let canceled=task.join().unwrap();
        eprintln!("CANCEL|result={status}|frames={count}|elapsed_ms={}",done.saturating_duration_since(canceled).as_millis());
        assert!(done>=canceled || status=="interrupted");
        assert_eq!(status,"interrupted");
        assert!(done.saturating_duration_since(canceled)<Duration::from_secs(2));
    }
}
