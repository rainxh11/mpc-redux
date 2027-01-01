//! Differential coverage against the previous Rust catalogue semantics.
use super::*;
use std::path::PathBuf;
fn legacy_audio(text:&str)->Result<Vec<crate::dvb::Stream>,String> {
    if text=="-" {return Ok(Vec::new())}
    let mut result:Vec<crate::dvb::Stream>=Vec::new();
    for part in text.split(';') {
        if result.len()>=256 {return Err("Too many broadcast audio tracks".into())}
        let mut fields=part.split(',');
        let pid=fields.next().and_then(|v|v.parse::<u16>().ok()).filter(|v|*v<8191).ok_or("Invalid broadcast audio PID")?;
        let kind=fields.next().and_then(|v|v.parse::<u8>().ok()).ok_or("Invalid broadcast audio type")?;
        let lang=fields.next().ok_or("Invalid broadcast audio language")?;
        if fields.next().is_some() || !(lang=="-" || (!lang.is_empty() && lang.len()<=8 && lang.bytes().all(|b|b.is_ascii_alphanumeric()))) || result.iter().any(|s|s.pid==pid) {return Err("Invalid broadcast audio metadata".into())}
        result.push(crate::dvb::Stream{pid,stream_type:kind,language:(lang!="-").then(||lang.to_owned()),subtitle_type:None,composition_page:None,ancillary_page:None});
    }
    Ok(result)
}
fn legacy(text:&str,allow:bool)->Result<Vec<Channel>,String> {
    let mut channels=Vec::new();
    for (n,line) in text.lines().enumerate() {
        if line.is_empty() || line.starts_with('#') {continue}
        let parts:Vec<_>=line.split('\t').collect();if parts.len()!=10 && parts.len()!=11 {return Err(format!("Invalid channel row {}",n+1))}
        let parse=|i:usize|parts[i].parse::<u32>().map_err(|_|format!("Invalid channel value on row {}",n+1));
        let pref=parts[0].parse::<i32>().map_err(|_|format!("Invalid channel number on row {}",n+1))?;
        let number=parts[5].parse::<i32>().map_err(|_|format!("Invalid display number on row {}",n+1))?;
        let safe=|s:&str|!s.is_empty() && !s.contains(['\r','\n','\t','\0']);
        if pref<0 || number<0 || !safe(parts[8]) || !safe(parts[9]) || parts[9].contains("://") || (!Path::new(parts[9]).is_absolute() && !(allow && tuner_live::Broadcast::parse(parts[9]).is_some())) {return Err(format!("Invalid channel fields on row {}",n+1))}
        let key=ChannelKey{pref,frequency:parse(1)?,service:parse(2)?,transport:parse(3)?,network:parse(4)?};
        let broadcast=tuner_live::Broadcast::parse(parts[9]);
        if let Some(spec)=broadcast {if !allow || spec.frequency!=key.frequency || u32::from(spec.service)!=key.service || u32::from(spec.transport)!=key.transport || u32::from(spec.network)!=key.network {return Err(format!("Invalid broadcast identity on row {}",n+1))}}
        else if parts.len()==11 {return Err(format!("Unexpected stream metadata on row {}",n+1))}
        if channels.iter().any(|c:&Channel|c.key.pref==pref) {return Err(format!("Duplicate channel number on row {}",n+1))}
        let radio=match parts[6] {"0"=>false,"1"=>true,_=>return Err(format!("Invalid radio flag on row {}",n+1))};
        let encrypted=match parts[7] {"0"=>false,"1"=>true,_=>return Err(format!("Invalid encryption flag on row {}",n+1))};
        channels.push(Channel{key,number,radio,encrypted,name:parts[8].into(),source:PathBuf::from(parts[9]),audio:if broadcast.is_some() && parts.len()==11 {legacy_audio(parts[10])?}else{Vec::new()},events:vec![],verified:broadcast.is_some()});
    }
    Ok(channels)
}
fn signature(result:Result<Vec<Channel>,String>)->Result<Vec<(ChannelKey,i32,bool,bool,String,PathBuf,Vec<(u16,u8,Option<String>)>,bool)>,String> {
    result.map(|rows|rows.into_iter().map(|c|(c.key,c.number,c.radio,c.encrypted,c.name,c.source,c.audio.into_iter().map(|a|(a.pid,a.stream_type,a.language)).collect(),c.verified)).collect())
}
#[test]
fn differential_rows_encoding_boundaries_audio_and_error_precedence() {
    let _runtime=crate::BloodThread::enter().unwrap();
    let path=std::env::current_dir().unwrap().join("local-source.ts").display().to_string();
    let base=format!("7\t474000\t27\t5\t1\t7\t0\t0\tمحطة é\t{path}");
    let broadcast="8\t474000\t27\t5\t1\t8\t1\t0\tStation\tbda-dvbt:474000:8000:27:5:1\t101,3,eng;102,4,-";
    let mut cases=vec![String::new(),format!("# comment\r\n\r\n{base}\r\n{broadcast}\n"),base.clone(),broadcast.into(),format!("{base}\n{base}\n")];
    for (field,values) in [(0,vec!["-0","+0","-0000","+0000","-1","2147483647","2147483648","", " 7"]),(1,vec!["+0","0004294967295","4294967295","4294967296","-1"]),(2,vec!["0","65536","4294967295"]),(5,vec!["-0","-1","2147483648"]),(6,vec!["0","1","+1",""]),(7,vec!["0","1","2"]),(8,vec!["","name\0x","الجزائر"]),(9,vec!["relative.ts","https://x","bda-dvbt:0474000:8000:27:5:1"]) ] {
        for value in values {let mut row=base.split('\t').map(str::to_owned).collect::<Vec<_>>();row[field]=value.into();cases.push(row.join("\t"));}
    }
    for suffix in ["-","0,0,-","8190,255,AB12","8191,3,eng","1,256,eng","1,3","1,3,","1,3,é","1,3,eng,extra","1,3,eng;1,4,fra", "1,3,eng;"] {
        cases.push(format!("{}\t{suffix}",broadcast.rsplit_once('\t').unwrap().0));
    }
    cases.push(format!("{base}\n{}",base.replace("\t0\t0\t", "\t2\t0\t")));
    for allow in [false,true] {for (i,text) in cases.iter().enumerate() {
        assert_eq!(signature(devices_channels::parse(text,allow)),signature(legacy(text,allow)),"case {i}, allow={allow}, {text:?}");
    }}
}
#[test]
fn abi_catalogue_order_and_stale_keys_are_checked_without_devices() {
    const CHILD:&str="BLOOD_CHANNEL_CATALOG_ABI_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let profile=std::env::current_dir().unwrap().join(".cache/blood-tuner-channel-blood").join(format!("abi-profile-{}",std::process::id()));
        std::fs::create_dir_all(&profile).unwrap();
        let status=std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact","devices::channel_catalog_tests::abi_catalogue_order_and_stale_keys_are_checked_without_devices","--test-threads=1"])
            .env(CHILD,"1").env("BLOOD_DEVICES_TEST",&profile).env("MPC_REDUX_CONFIG_DIR",&profile)
            .status().unwrap();
        assert!(status.success(),"isolated catalogue ABI test failed in {profile:?}");
        return;
    }
    let _runtime=crate::BloodThread::enter().unwrap();
    let root=device_profile_dir().join("catalogue-abi");std::fs::create_dir_all(&root).unwrap();
    let path=root.join("channels.tsv");let source=root.join("not-opened.ts");
    std::fs::write(&path,format!("2\t1\t2\t3\t4\t8\t0\t0\tTwo\t{}\n1\t5\t6\t7\t8\t9\t1\t1\tOne\t{}\n",source.display(),source.display())).unwrap();
    assert_eq!(import_channels(&path).unwrap(),2);assert_eq!(mpc_tuner_save(),1);
    extern "C" fn visit(ctx:*mut c_void,row:*const RawStation) {let rows=unsafe{&mut *ctx.cast::<Vec<ChannelKey>>()};rows.push(unsafe{(*row).key});}
    let mut rows=Vec::<ChannelKey>::new();unsafe{mpc_navigation_read(std::ptr::null_mut(),(&raw mut rows).cast(),Some(visit));}
    assert_eq!(rows.iter().map(|v|v.pref).collect::<Vec<_>>(),vec![2,1]);
    let mut stale=rows[0];stale.network+=1;
    assert_eq!(unsafe{mpc_navigation_tune(&stale)},0);
    assert_eq!(unsafe{mpc_navigation_audio(&rows[0],-1,8191)},0);
    assert_eq!(unsafe{mpc_navigation_tune(std::ptr::null())},0);
}
