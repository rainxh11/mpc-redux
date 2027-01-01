#[cfg(test)]
mod independent_containers {
 use super::*;
 struct Values { times: Vec<i64>, frames: Vec<Vec<u8>>, audio: Vec<f32>, config: (usize,usize), first_audio: Option<i64> }
 fn sample(d:&mut Decoder)->Result<Values,String>{
   let mut result=Values{times:vec![],frames:vec![],audio:vec![],config:(d.metadata().tracks.len(), d.metadata().chapters.len()), first_audio:None};
   for _ in 0..1024 {
     match d.next_frame()? {
      Some(Frame::Video{width,height,timestamp_ms,bgra})=>{
       if width!=160 || height!=96 || bgra.len()!=160*96*4 {return Err("unexpected dimensions".into())}
       result.times.push(timestamp_ms);
       result.frames.push(bgra);
      },
      Some(Frame::Audio{samples,timestamp_ms})=>{result.first_audio.get_or_insert(timestamp_ms);result.audio.extend(samples);},
      Some(Frame::Subtitle(_))=>return Err("unexpected subtitle".into()),
      None=>return Ok(result)
     }
     if result.audio.len()>2*48000*5 || result.frames.len()>100{return Err("oversized output".into())}
   }
   Err("limit".into())
 }
 fn compare(name:&str,phase:&str,a:&Values,b:&Values)->(bool,bool,bool,bool) {
   let video=a.frames==b.frames;
   let audio=a.audio==b.audio;
   let timestamps=a.times==b.times && a.first_audio==b.first_audio;
   let info=a.config==b.config;
   let diff=a.audio.iter().zip(&b.audio).fold(0f32,|p,(&v,&w)|p.max((v-w).abs()));
   let first_delta=a.times.iter().zip(&b.times).find(|(a,b)|a!=b);
   eprintln!("MEDIA|{name}|{phase}|{video}|{audio}|{timestamps}|{info}|{}|{}|{}|{}|{diff:.9}|{first_delta:?}|{:?}|{:?}",a.frames.len(),b.frames.len(),a.audio.len(),b.audio.len(),a.first_audio,b.first_audio);
   (video,audio,timestamps,info)
 }
 fn case(root:&std::path::Path,file:&str)->Result<(),String>{
   let input=root.join(file);
   let path=input.to_str().unwrap();
   let mut original=Decoder::open_options(path,&Cancel::default(),false)?;
   let expected=sample(&mut original)?;
   if expected.times.len()!=36 || expected.audio.is_empty() {return Err(format!("control {} {}",expected.times.len(),expected.audio.len()));}
   let mut decoder=Decoder::open_media(path,&Cancel::default(),false)?;
   let direct=decoder.direct_reader();
   eprintln!("ROUTE|{file}|{direct}|{}",decoder.native_audio().unwrap_or("libav"));
   let initial=sample(&mut decoder)?;
   let full=compare(file,"start",&initial,&expected);
   decoder.seek(0)?;
   let second=sample(&mut decoder)?;
   let rewind=compare(file,"rewind",&second,&expected);
   if !direct{return Err("reader fallback".into())}
   if full!=(true,true,true,true)||rewind!=(true,true,true,true){return Err("output differences".into())}
   Ok(())
 }
 #[test] fn comparison(){
   let dir=std::path::PathBuf::from(std::env::var_os("CONTAINER_CONTROLS").unwrap());
   let names=std::fs::read_to_string(dir.join("files.txt")).unwrap();
   let mut matched=0;
   for name in names.lines(){
    match case(&dir,name){
      Ok(())=>{matched+=1;eprintln!("VALID|{name}");}
      Err(e)=>eprintln!("DIFF|{name}|{e}"),
    }
   }
   eprintln!("Containers strict pass {matched} / {}",names.lines().count());
   assert_eq!(names.lines().count(),44);
   assert_eq!(matched,44);
 }
}
