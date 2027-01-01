
    #[cfg(test)]
    mod real_mix_experiment {
        use super::*;
        #[test]
        fn default_negotiated_shared_output_drains_both_modes(){
            let _blood=crate::BloodThread::enter().expect("Blood initialization");
            let _apartment=crate::endpoints::Apartment::new().unwrap();
            for mode in [false,true] {
                for cycle in 0..2 {
                    let mut stream=Stream::open_mode("",mode).expect("hardware mix format negotiation");
                    assert_eq!(stream.event.is_some(),mode);
                    assert!(stream.capacity>=480);
                    let fmt=stream.format;
                    assert!(fmt.channels>0 && fmt.bits>=16 && fmt.align>0);
                    let mut converted=vec![0xA5u8;480*fmt.align as usize+2];
                    let stereo=[0i16;960];
                    assert!(unsafe{fmt.convert(&stereo,converted.as_mut_ptr().add(1),480)});
                    assert_eq!(converted[0],0xA5);
                    assert_eq!(converted[converted.len()-1],0xA5);
                    assert!(converted[1..converted.len()-1].iter().all(|x|*x==0),"nonzero conversion for digital silence");
                    let mut queue=VecDeque::from(vec![0i16;960]);
                    let mut state=[480,0,0,480,0,0,0];
                    stream.pump(&mut queue,&mut state).unwrap();
                    assert!(queue.is_empty());
                    assert_eq!(stream.padding().unwrap(),480);
                    let before=unsafe{stream.clock.GetFrequency().unwrap()};
                    assert!(before>0);
                    unsafe{stream.client.Start().unwrap()};
                    let start=std::time::Instant::now();
                    while stream.padding().unwrap()>0 && start.elapsed()<std::time::Duration::from_secs(1) {
                        thread::sleep(std::time::Duration::from_millis(10));
                    }
                    assert_eq!(stream.padding().unwrap(),0);
                    unsafe {stream.client.Stop().unwrap();stream.client.Reset().unwrap();}
                    assert_eq!(stream.padding().unwrap(),0);
                    eprintln!("NEGOTIATED|event={mode}|cycle={cycle}|format={fmt:?}|capacity={}|device_frequency={before}|drained=480",stream.capacity);
                }
            }
        }
    }
