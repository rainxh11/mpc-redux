//! Differential import-policy and real nested playlist fixtures.
use super::*;
fn old_preflight(path:&str,depth:usize,udp:bool)->Result<bool,String> {
    if depth>=16{return Err("Playlist nesting limit exceeded".into())}
    if path.is_empty(){return Err("Empty playlist path".into())}
    if path.contains('\0'){return Err("Playlist path contains NUL".into())}
    let kind=unsafe{redux_playlist_input_kind(path.as_ptr(),path.len(),0)};
    if kind==9{return Err("Raw CD image files require a supported CUE sheet".into())}
    if kind==1 {
        unsafe extern "C" {fn redux_playlist_http_ref(p:*const u8,n:usize)->u32;}
        if !(depth==0 && udp) && unsafe{redux_playlist_http_ref(path.as_ptr(),path.len())}!=1 {return Err("Unsupported media URL".into())}
        return Ok(true)
    }
    if path_kind(path)==2 {return Err("Network or redirected file paths are unsupported".into())}
    Ok(false)
}
#[test]
fn dispatch_matches_previous_decisions_at_boundaries() {
    let _runtime=crate::BloodThread::enter().unwrap();
    for path in ["","clip.mkv","list.m3u","disc.bin","bad\0.mkv","https://example.invalid/a.m3u8","file://server/a","udp://239.0.0.1:1234","\\\\host\\share\\x.mkv"] {
        for depth in [0,1,15,16,17] {for udp in [false,true] {
            assert_eq!(playlist_import_dispatch::preflight(path,depth,udp),old_preflight(path,depth,udp),"{path:?}, depth {depth}, udp {udp}");
        }}
        let kind=unsafe{redux_playlist_input_kind(path.as_ptr(),path.len(),0)};
        let expected=match kind {7=>Err("Unsupported nested playlist format".to_owned()),9=>Err("Raw CD image files require a supported CUE sheet".to_owned()),n=>Ok((3..=6).contains(&n)||n==8||n==10||n==11||n==12)};
        assert_eq!(playlist_import_dispatch::nested(path),expected);
    }
    for added in [0usize,1,2,100000] {for flags in 0..32 {
        let value=SourceEntry{path:"x".into(),label:(flags&1!=0).then(||"label".into()),duration_ms:(flags&2!=0).then_some(10),selected:flags&4!=0,audio:if flags&8!=0 {vec!["a".into()]}else{vec![]},subtitles:if flags&16!=0 {vec!["s".into()]}else{vec![]},chapters:vec![]};
        let expected=if added==0 {Err("Nested playlist is empty".to_owned())}else if flags!=0 && added!=1 {Err("Nested playlist metadata cannot be applied to multiple entries".to_owned())}else{Ok(flags!=0)};
        assert_eq!(playlist_import_dispatch::merge(added,&value),expected);
    }}
    for bytes in [&b"plain"[..],&[0xff,0xfe,0x41,0x00],&[0xfe,0xff,0x00,0x41],&[0xff,0xfe,0],&[0xff,0x80]] {
        let old=if bytes.starts_with(&[0xff,0xfe]) || bytes.starts_with(&[0xfe,0xff]) {if bytes.len()%2!=0 {-1}else if bytes[0]==0xff {1}else{2}} else if std::str::from_utf8(bytes).is_ok(){3}else{4};
        assert_eq!(playlist_import_dispatch::encoding(bytes,std::str::from_utf8(bytes).is_ok()),old);
    }
}
#[test]
fn nested_mixed_formats_preserve_unicode_duplicates_metadata_and_state() {
    let _runtime=crate::BloodThread::enter().unwrap();
    let workspace=Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();
    let base=workspace.join(".cache").join("blood-playlist-dispatch");fs::create_dir_all(&base).unwrap();
    let resolved_base=fs::canonicalize(&base).unwrap();let resolved_cache=fs::canonicalize(workspace.join(".cache")).unwrap();
    assert!(resolved_base.starts_with(resolved_cache));
    let fixture=tempfile::Builder::new().prefix("fixture-").tempdir_in(&base).unwrap();
    let root=fixture.path().to_owned();
    fs::create_dir_all(root.join("nested")).unwrap();fs::create_dir_all(root.join("media")).unwrap();
    let inner=root.join("nested/inner.pls");let parent=root.join("parent.mpcpl");let top=root.join("top.m3u");
    fs::write(&inner,"[playlist]\nFile1=../media/مقطع.mkv\nTitle1=Inner\nNumberOfEntries=1\nVersion=2\n").unwrap();
    fs::write(&parent,"MPCPLAYLIST\n1,type,0\n1,label,العنوان\n1,filename,nested/inner.pls\n1,filename,media/audio.aac\n1,subtitle,media/sub.srt\n").unwrap();
    fs::write(&top,"#EXTM3U\nparent.mpcpl\nparent.mpcpl\nhttps://example.invalid/media.mp4\n").unwrap();
    let mut pl=Playlist::default();assert!(pl.open(&[top.to_string_lossy().into_owned()]));
    assert_eq!(pl.entries().len(),3);let a=&pl.entries()[0];let b=&pl.entries()[1];
    assert_eq!(Path::new(&a.path),root.join("media/مقطع.mkv"));assert_eq!(a.path,b.path);assert_ne!(a.id,b.id);
    assert_eq!(a.label,"العنوان");assert_eq!(Path::new(&a.audio[0]),root.join("media/audio.aac"));assert_eq!(a.audio.len(),1);
    assert_eq!(Path::new(&a.subtitles[0]),root.join("media/sub.srt"));assert_eq!(a.subtitles.len(),1);
    assert_eq!(pl.entries()[2].path,"https://example.invalid/media.mp4");
    let original=pl.current_id();let paths=pl.entries().iter().map(|e|e.path.clone()).collect::<Vec<_>>();
    fs::write(&inner,"[playlist]\nFile1=../top.m3u\nNumberOfEntries=1\nVersion=2\n").unwrap();
    assert!(!pl.open(&[top.to_string_lossy().into_owned()]));assert_eq!(pl.current_id(),original);assert_eq!(pl.entries().iter().map(|e|e.path.clone()).collect::<Vec<_>>(),paths);
    fs::write(&inner,"[playlist]\nFile1=missing.pls\nNumberOfEntries=1\nVersion=2\n").unwrap();
    assert!(!pl.open(&[top.to_string_lossy().into_owned()]));assert_eq!(pl.current_id(),original);
    fs::write(&inner,"[playlist]\nFile1=\nNumberOfEntries=1\nVersion=2\n").unwrap();
    assert!(!pl.open(&[top.to_string_lossy().into_owned()]));assert_eq!(pl.current_id(),original);
    let huge=root.join("huge.m3u");let file=fs::File::create(&huge).unwrap();file.set_len(10*1024*1024+1).unwrap();drop(file);
    assert!(!pl.open(&[huge.to_string_lossy().into_owned()]));assert_eq!(pl.current_id(),original);
    assert!(!playlist_import_dispatch::size(10*1024*1024+1));
    assert_eq!(playlist_import_dispatch::read_limit(),10*1024*1024+1);
    #[cfg(windows)] {
        let raw=b"#EXTM3U\nx\xe9.mkv\n";let decoded=decode_ansi(raw).unwrap();
        let name=decoded.lines().nth(1).unwrap();let file=root.join("ansi.m3u");fs::write(&file,raw).unwrap();
        let mut ansi=Playlist::default();assert!(ansi.open(&[file.to_string_lossy().into_owned()]));
        assert_eq!(Path::new(ansi.path().unwrap()),root.join(name));
    }
}

#[test]
fn dpl_linked_import_groups_nested_duplicates_and_preserves_state() {
    let _runtime=crate::BloodThread::enter().unwrap();
    let base=std::env::temp_dir().join("dpl-fixtures");
    fs::create_dir_all(&base).unwrap();
    let fixture=tempfile::Builder::new().prefix("fixture-").tempdir_in(base).unwrap();
    let root=fixture.path();
    fs::create_dir_all(root.join("nested")).unwrap();
    fs::write(root.join("nested/inner.m3u"), "#EXTM3U\n../雪.mkv\n").unwrap();
    let dpl=root.join("list.dpl");
    fs::write(&dpl, "DAUMPLAYLIST\n1*file*bad.mkv\n1*file*nested/inner.m3u\nignored\n4294967296*file*bad.mkv\n1*title*العنوان\n2*file*雪.mkv\n3*file*雪.mkv\n").unwrap();
    let mut pl=Playlist::default();
    assert!(pl.open(&[dpl.to_string_lossy().into_owned()]));
    assert_eq!(pl.entries().len(),3);
    for e in pl.entries() { assert_eq!(Path::new(&e.path), root.join("雪.mkv")); }
    assert_eq!(pl.entries()[0].label,"العنوان");
    assert_ne!(pl.entries()[1].id,pl.entries()[2].id);
    let current=pl.current_id();
    let ids=pl.entries().iter().map(|e|e.id).collect::<Vec<_>>();
    fs::write(&dpl,"DAUMPLAYLIST\n1*file*list.dpl\n").unwrap();
    assert!(!pl.open(&[dpl.to_string_lossy().into_owned()]));
    assert_eq!(pl.current_id(),current);
    assert_eq!(pl.entries().iter().map(|e|e.id).collect::<Vec<_>>(),ids);
    fs::write(&dpl,"WRONG\n1*file*雪.mkv\n").unwrap();
    assert!(!pl.open(&[dpl.to_string_lossy().into_owned()]));
    assert_eq!(pl.current_id(),current);
}

#[test]
fn dpl_plan_matches_legacy_record_grouping() {
    let _runtime=crate::BloodThread::enter().unwrap();
    let records=["0*file*zero.mkv", "1*file*雪.mkv", "1*title*عنوان", "broken", "4294967296*file*overflow", "2*other*ignored", "2*file*two.mkv", "2*title*last", "3*FILE*ignored", "1*file*again.mkv", "3*title*", "  3*file* spaced.mkv  ", "\u{b}4*file*vt.mkv\u{c}"];
    for seed in 0..128usize {
        let mut text=String::from("DAUMPLAYLIST\n");
        let mut current=0u32; let mut file=None::<String>; let mut title=None::<String>;
        let mut expected=Vec::new();
        for i in 0..20 {
            let line=records[(seed.wrapping_mul(17)+i*i+3*i)%records.len()];
            text.push_str(line); text.push('\n');
            let line=line.trim_matches(|c| c==' ' || c=='\t' || c=='\r' || c=='\u{b}' || c=='\u{c}');
            let mut parts=line.splitn(3,'*');
            let (Some(index),Some(key),Some(value))=(parts.next(),parts.next(),parts.next()) else {continue};
            if index.is_empty() || !index.bytes().all(|c| c.is_ascii_digit()) || key.is_empty() || !key.bytes().all(|c| c.is_ascii_lowercase()) || value.is_empty() {continue}
            let Ok(index)=index.parse::<u32>() else {continue};
            if index!=current { if let Some(path)=file.take() {expected.push((path,title.take()));} title=None; current=index; }
            if key=="file" {file=Some(value.to_owned())} else if key=="title" {title=Some(value.to_owned())}
        }
        if let Some(path)=file { expected.push((path,title)); }
        let bytes=text.as_bytes();
        let count=unsafe {redux_playlist_dpl_plan(bytes.as_ptr(),bytes.len(),std::ptr::NonNull::<u64>::dangling().as_ptr(),0)} as usize;
        assert_eq!(count,expected.len(),"seed {seed}");
        let mut plan=vec![0u64;count*5];
        assert_eq!(unsafe {redux_playlist_dpl_plan(bytes.as_ptr(),bytes.len(),plan.as_mut_ptr(),plan.len())} as usize,count);
        for (row,(path,title)) in plan.chunks_exact(5).zip(expected) {
            let field=|start:u64,len:u64| std::str::from_utf8(&bytes[start as usize..(start+len) as usize]).unwrap();
            assert_eq!(field(row[0],row[1]),path);
            assert_eq!((row[4]!=0).then(||field(row[2],row[3])),title.as_deref());
        }
    }
}

#[test]
fn dpl_player_abi_append_and_enumeration() {
    let _runtime=crate::BloodThread::enter().unwrap();
    let base=std::env::temp_dir().join("dpl-fixtures");
    fs::create_dir_all(&base).unwrap();
    let fixture=tempfile::Builder::new().prefix("abi-").tempdir_in(base).unwrap();
    let dpl=fixture.path().join("list.dpl");
    fs::write(&dpl,"DAUMPLAYLIST\n1*file*雪.mkv\n1*title*عنوان\n2*file*雪.mkv\n").unwrap();
    let path=crate::wide(&dpl.to_string_lossy());
    let ptr=path.as_ptr();
    assert_eq!(unsafe {mpc_files(&ptr,1,1,-1)},1);
    unsafe extern "C" fn visit(ctx:*mut std::ffi::c_void,_id:u32,label:*const u16,_duration:*const u16,_folder:i32,path:*const u16) {
        let rows=unsafe {&mut *(ctx as *mut Vec<(String,String)>)};
        rows.push((unsafe {crate::wide_string(label)},unsafe {crate::wide_string(path)}));
    }
    let mut rows=Vec::<(String,String)>::new();
    unsafe {mpc_playlist((&mut rows as *mut Vec<(String,String)>).cast(),Some(visit))};
    assert_eq!(rows.len(),2);
    assert_eq!(rows[0].0,"عنوان");
    assert_eq!(Path::new(&rows[0].1),fixture.path().join("雪.mkv"));
    assert_eq!(rows[0].1,rows[1].1);
}

#[test]
fn legacy_xml_player_abi_import_and_atomic_rejection() {
    let _runtime=crate::BloodThread::enter().unwrap();
    let fixture=tempfile::Builder::new().prefix("legacy-xml-").tempdir_in(std::env::temp_dir()).unwrap();
    let root=fixture.path();
    let nested=root.join("nested.dpl");
    fs::write(&nested,"DAUMPLAYLIST\n1*file*雪.mkv\n").unwrap();
    let media=root.join("space 雪.mkv");
    let raw=media.to_string_lossy().replace('\\',"/");
    let encoded=raw.as_bytes().iter().map(|c| if c.is_ascii_alphanumeric() || b"-._~/:".contains(c) {(*c as char).to_string()} else {format!("%{c:02X}")}).collect::<String>();
    let file_uri=format!("file:///{encoded}");
    let wpl=root.join("list.wpl");
    fs::write(&wpl,format!("<?xml version='1.0'?><smil><body><seq><media src='list.wpl'/><media src='nested.dpl'/><media src='{file_uri}'/><media src='rock&amp;roll.mkv'/><media src='rock&amp;roll.mkv'/></seq></body></smil>")).unwrap();
    let xspf=root.join("list.xspf");
    fs::write(&xspf,format!("<playlist xmlns='http://xspf.org/ns/0/'><trackList><track><location>list.xspf</location></track><track><location>nested.dpl</location></track><track><location>{file_uri}</location></track><track><location>relative%20%E9%9B%AA.mkv</location></track><track><location>relative%20%E9%9B%AA.mkv</location></track></trackList></playlist>")).unwrap();
    unsafe extern "C" fn visit(ctx:*mut std::ffi::c_void,_id:u32,label:*const u16,_duration:*const u16,_folder:i32,path:*const u16) {
        let rows=unsafe {&mut *(ctx as *mut Vec<(String,String)>)};
        rows.push((unsafe {crate::wide_string(label)},unsafe {crate::wide_string(path)}));
    }
    let rows=|| { let mut v=Vec::<(String,String)>::new(); unsafe {mpc_playlist((&mut v as *mut Vec<(String,String)>).cast(),Some(visit))}; v };
    let append=|p:&Path| {let w=crate::wide(&p.to_string_lossy());let ptr=w.as_ptr();unsafe {mpc_files(&ptr,1,1,-1)}};
    assert_eq!(append(&wpl),1);
    let a=rows();assert_eq!(a.len(),4);
    assert_eq!(Path::new(&a[0].1),root.join("雪.mkv"));assert_eq!(Path::new(&a[1].1),media);
    assert_eq!(Path::new(&a[2].1),root.join("rock&roll.mkv"));assert_eq!(a[2].1,a[3].1);
    assert_eq!(append(&xspf),1);
    let b=rows();assert_eq!(b.len(),8);
    assert_eq!(Path::new(&b[4].1),root.join("雪.mkv"));assert_eq!(Path::new(&b[5].1),media);
    assert_eq!(Path::new(&b[6].1),root.join("relative 雪.mkv"));assert_eq!(b[6].1,b[7].1);
    for (i,body) in [
        "<smil><media src='good.mkv'/><media src='&unknown;'/></smil>",
        "<!DOCTYPE smil [<!ENTITY x SYSTEM 'file:///C:/bad'>]><smil><media src='&x;'/></smil>",
        "<smil><media src='good.mkv'/></wrong>",
        "<smil><media src='file://server/share/a.mkv'/></smil>",
        "<smil><media src='a' src='b'/></smil>",
    ].iter().enumerate() {
        let path=root.join(format!("bad{i}.wpl"));fs::write(&path,body).unwrap();assert_eq!(append(&path),0,"{i}");assert_eq!(rows(),b);
    }
    for (i,body) in [
        "<playlist><location>ok.mkv</location><location>bad%ZZ.mkv</location></playlist>",
        "<playlist><location>&#xD800;</location></playlist>",
        "<playlist><location>ok.mkv</location>",
        "<!DOCTYPE playlist SYSTEM 'http://example.invalid/x'><playlist><location>a</location></playlist>",
    ].iter().enumerate() {
        let path=root.join(format!("bad{i}.xspf"));fs::write(&path,body).unwrap();assert_eq!(append(&path),0,"{i}");assert_eq!(rows(),b);
    }
    let huge=root.join("huge.wpl");let f=fs::File::create(&huge).unwrap();f.set_len(10485761).unwrap();drop(f);
    assert_eq!(append(&huge),0);assert_eq!(rows(),b);
    let self_only=root.join("self.wpl");fs::write(&self_only,"<smil><media src='self.wpl'/></smil>").unwrap();
    assert_eq!(append(&self_only),0);assert_eq!(rows(),b);
}


#[test]
fn collection_player_abi_mixed_nested_depth_and_rollback() {
    let _runtime=crate::BloodThread::enter().unwrap();
    let fixture=tempfile::Builder::new().prefix("collection-457-").tempdir_in(std::env::temp_dir()).unwrap();
    let root=fixture.path();
    fs::write(root.join("album.cue"), "TITLE \"Album\"\nFILE \"音.wav\" WAVE\nTRACK 01 AUDIO\nINDEX 01 00:00:00\nTRACK 02 AUDIO\nINDEX 01 00:01:00\n").unwrap();
    fs::write(root.join("inner.pls"), "[playlist]\nFile1=album.cue\nNumberOfEntries=1\nVersion=2\n").unwrap();
    fs::write(root.join("list.dpl"), "DAUMPLAYLIST\n1*file*inner.pls\n2*file*plain.mkv\n2*title*Plain\n").unwrap();
    fs::write(root.join("outer.xspf"), "<playlist><trackList><track><location>list.dpl</location></track><track><location>list.dpl</location></track></trackList></playlist>").unwrap();
    let top=root.join("top.wpl");
    fs::write(&top,"<smil><body><seq><media src='outer.xspf'/></seq></body></smil>").unwrap();
    unsafe extern "C" fn visit(ctx:*mut std::ffi::c_void,id:u32,label:*const u16,_duration:*const u16,_folder:i32,path:*const u16) {
        let rows=unsafe {&mut *(ctx as *mut Vec<(u32,String,String)>)};
        rows.push((id,unsafe {crate::wide_string(label)},unsafe {crate::wide_string(path)}));
    }
    let rows=|| {let mut v=Vec::<(u32,String,String)>::new();unsafe {mpc_playlist((&mut v as *mut Vec<(u32,String,String)>).cast(),Some(visit))};v};
    let open=|p:&Path| {let wide=crate::wide(&p.to_string_lossy());let ptr=wide.as_ptr();unsafe {mpc_files(&ptr,1,1,-1)}};
    assert_eq!(open(&top),1);
    let before=rows();
    assert_eq!(before.len(),4);
    assert_eq!(Path::new(&before[0].2),root.join("音.wav"));
    assert_eq!(before[1].1,"Plain");
    assert_eq!(before[0].2,before[2].2);
    assert_ne!(before[0].0,before[2].0);
    crate::with_player(|p| { assert!(p.playlist.play(before[0].0)); p.playlist.selected=Some(before[1].0); });
    let playback=|| crate::with_player(|p| (p.playlist.current_id(),p.playlist.selected_id(),p.playlist.path().map(str::to_owned)));
    let original_playback=playback();
    fs::write(root.join("inner.pls"), "[playlist]\nFile1=../missing.pls\nNumberOfEntries=1\nVersion=2\n").unwrap();
    assert_eq!(open(&top),0);
    assert_eq!(rows(),before);
    assert_eq!(playback(),original_playback);
    fs::write(root.join("inner.pls"), "[playlist]\nFile1=top.wpl\nNumberOfEntries=1\nVersion=2\n").unwrap();
    assert_eq!(open(&top),0);
    assert_eq!(rows(),before);
    assert_eq!(playback(),original_playback);
    for i in 0..17 {
        let next=if i==16 {"plain.mkv".to_owned()} else {format!("depth{}.m3u",i+1)};
        fs::write(root.join(format!("depth{i}.m3u")),format!("#EXTM3U\n{next}\n")).unwrap();
    }
    assert_eq!(open(&root.join("depth0.m3u")),0);
    assert_eq!(rows(),before);
    assert_eq!(playback(),original_playback);
    fs::write(root.join("depth15.m3u"),"#EXTM3U\nplain.mkv\n").unwrap();
    assert_eq!(open(&root.join("depth0.m3u")),1);
    let after=rows();
    assert_eq!(after.len(),5);
    assert_eq!(&after[..4], before.as_slice());
    assert_eq!(Path::new(&after[4].2),root.join("plain.mkv"));
}
