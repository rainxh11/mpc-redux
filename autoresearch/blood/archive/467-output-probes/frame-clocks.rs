#[cfg(test)]
mod independent_clocks {
 use super::*;
 #[test] fn decoded_video_motion_sequence() {
  let dir=std::path::PathBuf::from(std::env::var_os("MOTION_REFERENCE_DIR").unwrap());
  for name in ["sdr","hevc709","pq","hlg"]{
    let file=dir.join(format!("motion-1080-{name}.mp4"));
    let mut d=Decoder::open_media(file.to_str().unwrap(),&Cancel::default(),true).unwrap();
    d.set_raw_video_enabled(true);
    let mut lag=Vec::new();
    let mut ordinal=Vec::new();
    let mut pts=Vec::new();
    for n in 0..8{
     let now=std::time::Instant::now();
     let Some(Frame::Video{width,height,timestamp_ms,bgra})=d.next_frame().unwrap()else{panic!("missing video {name} at {n}")};
     lag.push(now.elapsed().as_micros() as u64);
     assert_eq!((width,height),(1920,1080));
     pts.push(timestamp_ms);
     let raw=d.take_raw_video_frame().unwrap();
     let y=&raw.planes[0];
     let v=|x:usize|->u16{let at=(540*y.row_bytes as usize)+(x*if raw.bit_depth==8{1}else{2});
       if raw.bit_depth==8{y.data[at] as u16}else{let value=u16::from_le_bytes([y.data[at],y.data[at+1]]);
         if raw.pixel_format.starts_with("p010"){value>>8}else{value>>(raw.bit_depth-8)}}
     };
     let mut code=0u32;
     for i in 0..9 {
      let x=630+60*(i+1)+30;
      if v(x)>128{code|=1<<i;}
      let at=(540*1920+x)*4;
      assert_eq!(bgra[at+1]>128,v(x)>128,"{name} counter at {i}");
     }
     let mut index=0u32;while code>0 {index^=code;code>>=1;}ordinal.push(index);
    }
    let per=lag[1..].iter().sum::<u64>() as f64/7000.0;
    eprintln!("CLOCK {name} direct={} active={} mean_ms={per:.3} time={lag:?} pts={pts:?} frames={ordinal:?}",d.direct_reader(),d.hardware_active());
    assert_eq!(ordinal,vec![0,1,2,3,4,5,6,7]);
  }
 }
}
