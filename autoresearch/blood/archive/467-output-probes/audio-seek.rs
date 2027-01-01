#[cfg(test)]
mod independent_audio_reference {
 use super::*;
 fn all(d:&mut Decoder)->Result<(Vec<f32>,Option<i64>),String>{
    let mut pcm=Vec::new();let mut start=None;
    while let Some(f)=d.next_frame()?{
        if let Frame::Audio{samples,timestamp_ms}=f {
            if samples.len()%2!=0 || !samples.iter().all(|s|s.is_finite()){return Err("invalid stereo samples".into())}
            if start.is_none(){start=Some(timestamp_ms);}
            pcm.extend(samples);
            if pcm.len()>800_000{return Err("unexpected duration".into())}
        }
    }
    Ok((pcm,start))
 }
 fn mismatch(x:&[f32],y:&[f32])->(i64,usize,f32) {
   let first=x.iter().zip(y).position(|(a,b)|a!=b).unwrap_or(x.len().min(y.len()));
   let peak=x.iter().zip(y).map(|(a,b)|(a-b).abs()).fold(0.0f32,f32::max);
   ((x.len() as i64-y.len() as i64)/2,first/2,peak)
 }
 fn one(root:&std::path::Path,name:&str)->Result<(),String>{
    let path=root.join(name);
    let raw=std::fs::read(root.join(format!("{name}.pcm"))).unwrap();
    let expected:Vec<f32>=raw.chunks_exact(4).map(|x|f32::from_le_bytes(x.try_into().unwrap())).collect();
    let mut d=Decoder::open_media(path.to_str().unwrap(),&Cancel::default(),false)?;
    let (full,ts)=all(&mut d)?;
    let (delta,at,peak)=mismatch(&full,&expected);
    eprintln!("AUDIO|{name}|{}|{}|{}|{delta}|{at}|{peak:.9}|{ts:?}",d.direct_reader(),d.native_audio().unwrap_or("libav"),expected.len()/2);
    let mut bad=vec![];
    if delta!=0||peak>0.000002 {bad.push("linear".to_owned());}
    for ms in [1000,1,777,0]{
        if let Err(e)=d.seek(ms){bad.push(format!("{ms}: {e}"));continue}
        let (tail,first)=all(&mut d)?;
        let target=&full[(ms as usize*96).min(full.len())..];
        let (dif,off,maxerr)=mismatch(&tail,target);
        eprintln!("SEEK|{name}|{ms}|{dif}|{off}|{maxerr:.9}|{first:?}");
        if dif!=0 || maxerr>0.000002 {bad.push(ms.to_string());}
    }
    if bad.is_empty(){Ok(())}else{Err(bad.join(","))}
 }
 #[test]
 fn pcm_and_seek_probe(){
    let p=std::path::PathBuf::from(std::env::var_os("REDUX_VERIFY_AUDIO").unwrap());
    let names=std::fs::read_to_string(p.join("matrix.txt")).unwrap();let mut bad=0;
    for name in names.lines(){
        match one(&p,name){Ok(())=>eprintln!("VALID {name}"),Err(e)=>{bad+=1;eprintln!("MISMATCH {name} {e}");}}
    }
    assert_eq!(names.lines().count(),32);assert_eq!(bad,0)
 }
}
