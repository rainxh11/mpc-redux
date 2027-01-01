
#[cfg(test)]
mod independent_container_seeks {
    use super::*;
    type Images=Vec<(i64, Vec<u8>)>;
    fn images(d:&mut Decoder,min:i64)->Result<Images,String>{
        let mut pics=vec![];
        for _ in 0..900 {
            match d.next_frame()? {
                Some(Frame::Video{width,height,timestamp_ms,bgra})=>{
                    if (width,height,bgra.len())!=(160,96,160*96*4){return Err("shape".into());}
                    if timestamp_ms>=min {pics.push((timestamp_ms,bgra));}
                }
                Some(Frame::Audio{samples,..})=>{
                    if samples.is_empty()||samples.len()%2!=0||!samples.iter().all(|n|n.is_finite()){return Err("audio".into());}
                }
                Some(_)=>return Err("unexpected track".into()),
                None=>return Ok(pics)
            }
        }
        Err("drain".into())
    }
    fn case(path:&str,file:&str,hw:bool)->Result<(bool,bool,bool),String>{
        let cancel=Cancel::default();
        let mut reference=Decoder::open_options(path,&cancel,hw)?;
        let pictures=images(&mut reference,i64::MIN)?;
        if pictures.len()!=36||pictures.windows(2).any(|w|w[0].0>w[1].0){return Err("reference sequence".into())}
        let mut direct=Decoder::open_media(path,&cancel,hw)?;
        let native=direct.direct_reader();
        let mut ok=true;
        let begin=pictures[0].0;
        let mut used_hw=false;
        for ms in [517,1131,97,0]{
            let target=ms+begin;
            direct.seek(target.max(0))?;
            let tail=images(&mut direct,target)?;
            used_hw|=direct.hardware_active();
            let expected=&pictures[pictures.partition_point(|(at,_)|*at<target)..];
            if expected.is_empty(){return Err("bad reference target".into());}
            if tail!=expected {
                let first=tail.iter().zip(expected).position(|(a,b)|a!=b).unwrap_or(tail.len().min(expected.len()));
                eprintln!("SEEK_DIFF|{file}|{hw}|{native}|{target}|{}|{}|{first}|{:?}|{:?}",tail.len(),expected.len(),tail.get(first).map(|v|v.0),expected.get(first).map(|v|v.0));
                ok=false;
            }
        }
        Ok((native,ok,used_hw))
    }
    #[test]
    fn frame_suffix_after_seeking(){
        let _blood=crate::BloodThread::enter().unwrap();
        let dir=std::path::PathBuf::from(std::env::var_os("CONTAINER_CONTROLS").unwrap());
        let names=std::fs::read_to_string(dir.join("files.txt")).unwrap();
        let mut passed=0; let mut count=0;let mut decodes=0;
        for hw in [false,true] {
            for file in names.lines(){
                if hw && !(file.contains("avc")||file.contains("hevc")) {continue}
                count+=1;
                match case(dir.join(file).to_str().unwrap(),file,hw){
                    Ok((native,ok,used_hw))=>{
                        eprintln!("VIDEO_SEEK|{file}|hw_request={hw}|direct={native}|exact={ok}|hw_active={used_hw}");
                        if native&&ok&&(!hw||used_hw){passed+=1}
                        if ok{decodes+=1}
                    }
                    Err(e)=>eprintln!("VIDEO_FAIL|{file}|hw_request={hw}|{e}"),
                }
            }
        }
        eprintln!("VIDEO_SUMMARY|direct_exact={passed}|decoded_exact={decodes}|total={count}");
        assert_eq!(names.lines().count(),44);
        assert_eq!(passed,count);
    }
}
