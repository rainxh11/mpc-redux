#[cfg(test)]
mod independent_inband {
 use super::*;
 use std::path::Path;
 fn check(f:&Path)->Result<(),String>{
   let bytes=std::fs::read(f).unwrap();
   let expected_count=if f.file_name().unwrap().to_string_lossy().contains("-54"){56}else if f.file_name().unwrap().to_string_lossy().contains("-2."){4}else{2};
   let filename=f.file_name().unwrap().to_string_lossy().into_owned();
   let path=f.to_str().unwrap();
   let parsed=crate::demux_mkv::parse(&bytes);
   let metadata=crate::demux_mkv::direct_with_fonts(&bytes);
   let mut d=Decoder::open_media(path,&Cancel::default(),false)?;
   let via_direct=d.direct_reader();
   eprintln!("INBAND {filename} parsed={} streams={} reader={} playertracks={}",parsed.as_ref().map(|p|p.packets.len()).unwrap_or(0),metadata.as_ref().map(|(d,_)|d.streams.len()).unwrap_or(0),via_direct,d.metadata().tracks.len());
   let row=metadata.as_ref().ok_or("Direct metadata unavailable")?;
   if row.0.streams.len()!=expected_count{return Err("Lost stream".into());}
   let mut peer=Decoder::open_options(path,&Cancel::default(),false)?;
   fn run(d:&mut Decoder)->Result<(Vec<u8>,Vec<i64>,Vec<f32>),String>{
       let mut bytes=vec![];let mut ts=vec![];let mut pcm=vec![];
       while let Some(frame)=d.next_frame()?{match frame {
         Frame::Video{timestamp_ms,bgra,..}=>{ts.push(timestamp_ms);bytes.extend_from_slice(&bgra);}
         Frame::Audio{samples,..}=>pcm.extend_from_slice(&samples),
         Frame::Subtitle(_)=>{}
       }if ts.len()>40||pcm.len()>350000{return Err("Overlong fixture".into());}}
       Ok((bytes,ts,pcm))
   }
   let reference=run(&mut peer)?;
   if reference.1.len()!=36||reference.2.is_empty(){return Err("Invalid reference".into())}
   for n in 0..2 {
    if n>0{d.seek(0)?;}
    let output=run(&mut d)?;
    if output.1!=reference.1{return Err(format!("timestamp mismatch n={} {:?} versus {:?}",n,&output.1[..output.1.len().min(5)],&reference.1[..5]));}
    if output.0!=reference.0{return Err("decoded bytes differ".into())}
    if output.2!=reference.2{return Err(format!("PCM differs: {} vs {}", output.2.len(),reference.2.len()))}
   }
   if !via_direct{return Err("unannounced reader fallback".into())}
   Ok(())
 }
 #[test]
 fn compare_inband_to_container(){
  let home=std::path::PathBuf::from(std::env::var_os("REDUX_MKV_MATRIX").unwrap());
  let mut errors=0;
  for count in [0,2,54]{
    for style in ["full","inband"]{
      let name=format!("{style}-{count}.mkv");
      match check(&home.join(&name)){Ok(())=>eprintln!("VALID {name}"), Err(m)=>{errors+=1;eprintln!("MISMATCH {name}: {m}");}}
    }
  }
  assert_eq!(errors,0);
 }
}
