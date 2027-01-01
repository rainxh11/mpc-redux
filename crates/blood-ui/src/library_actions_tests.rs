use super::*;
use std::{fs,process::Command};

#[derive(Default)]
struct Capture { tabs:[Vec<(String,String,String)>;3] }
unsafe extern "C" fn visit(ctx:*mut c_void,tab:i32,title:*const u16,path:*const u16,pos:*const u16) {
    if (0..3).contains(&tab) {
        let capture=unsafe { &mut *ctx.cast::<Capture>() };
        capture.tabs[tab as usize].push((unsafe { crate::wide_string(title) },unsafe { crate::wide_string(path) },unsafe { crate::wide_string(pos) }));
    }
}
fn load()->(Capture,u64) {
    let mut c=Capture::default();
    let (mut remember,mut relative,mut can,mut revision)=(0,0,0,0);
    unsafe { canopy_library_load((&mut c as *mut Capture).cast(),Some(visit),&mut remember,&mut relative,&mut can,&mut revision,0) };
    assert_ne!(revision,0);
    (c,revision)
}
fn change(op:i32,tab:i32,c:&Capture,selected:&[usize],name:&str,path:&str,down:bool,revision:u64)->i32 {
    let words:Vec<_>=c.tabs[tab as usize].iter().map(|(a,b,p)|(crate::wide(a),crate::wide(b),crate::wide(p))).collect();
    let rows:Vec<_>=words.iter().map(|(a,b,p)|NativeRow {title:a.as_ptr(),path:b.as_ptr(),position:p.as_ptr()}).collect();
    let name=crate::wide(name); let path=crate::wide(path);
    unsafe { canopy_library_change(op,tab,rows.as_ptr(),rows.len(),selected.as_ptr(),selected.len(),name.as_ptr(),path.as_ptr(),down.into(),0,revision) }
}
fn row(title:&str,path:&str,position:i64)->Row { Row {title:title.into(),path:path.into(),position} }

#[test]
fn recent_limit_and_normalized_revisit_preserve_resume() {
    let _runtime=crate::BloodThread::enter().expect("Blood runtime");
    let mut data=Data::default();
    for i in 0..105 { assert!(data.remember(&format!(r"D:\Mock\{i}.mkv"),&format!("Item {i}"))); }
    assert_eq!(data.history.len(),100);
    assert_eq!(data.history.first().unwrap().title,"Item 104");
    assert_eq!(data.history.last().unwrap().title,"Item 5");
    assert!(data.save_position(r"d:/mock/5.mkv",4500,60000));
    assert!(data.remember(r"d:/mock/5.mkv","Renamed"));
    assert_eq!(data.history.len(),100);
    assert_eq!(data.history[0].title,"Renamed");
    assert_eq!(data.resume(r"D:\MOCK\5.mkv"),Some(4500));
}

#[test]
fn change_plans_match_native_selection_reference() {
    let _runtime=crate::BloodThread::enter().expect("Blood runtime");
    for count in 1..=8usize {
        let rows:Vec<Row>=(0..count).map(|i|row(&format!("同名 {i}"),&format!(r"D:\mock\{i}.mkv"),i as i64*1000)).collect();
        let present=vec![1u8;count];
        for bits in 1usize..(1usize<<count) {
            let selected:Vec<usize>=(0..count).filter(|i|bits & (1<<i)!=0).collect();
            let expected:Vec<usize>=(0..count).filter(|i|bits & (1<<i)==0).collect();
            assert_eq!(store::change_plan(&rows,&rows,count,&selected,&present,1,1,0,false),Some(expected));
            for down in [false,true] {
                let mut order:Vec<usize>=(0..count).collect();
                let mut chosen:Vec<bool>=(0..count).map(|i|bits & (1<<i)!=0).collect();
                if down { for i in (1..count).rev() { if chosen[i-1] && !chosen[i] {order.swap(i-1,i);chosen.swap(i-1,i);} } }
                else { for i in 1..count { if chosen[i] && !chosen[i-1] {order.swap(i-1,i);chosen.swap(i-1,i);} } }
                assert_eq!(store::change_plan(&rows,&rows,count,&selected,&present,5,1,0,down),Some(order));
            }
        }
        assert!(store::change_plan(&rows,&rows,count,&[count],&present,1,1,0,false).is_none());
        let mut stale=rows.clone(); stale[0].position+=1;
        assert!(store::change_plan(&rows,&stale,count,&[0],&present,1,1,0,false).is_none());
    }
    let rows=vec![row("remote","https://example.invalid/path",0),row("missing",r"D:\mock\missing.mkv",0)];
    assert_eq!(store::change_plan(&rows,&rows,2,&[],&[0,0],3,0,0,false),Some(vec![0]));
    assert_eq!(store::change_plan(&rows,&rows[..1],1,&[],&[1,1],2,0,1,false),Some(vec![]));
    assert!(store::change_plan(&[],&[],0,&[],&[],2,0,1,false).is_none());
}

#[test]
fn abi_mutations_resume_stale_selection_and_atomic_failure() {
    let _runtime=crate::BloodThread::enter().expect("Blood runtime");
    const CHILD:&str="BLOOD_LIBRARY_ACTION_421_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let root=Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap().join(".cache/blood-library-actions");
        fs::create_dir_all(&root).unwrap();
        let dir=tempfile::Builder::new().prefix("abi-").tempdir_in(root).unwrap();
        let mut data=Data::default();
        data.history.push(row("Recent",r"D:\Media\雪.mkv",5500));
        data.files=vec![row("同名",r"D:\Media\a.mkv",1200),row("同名",r"D:\Media\b.mkv",2500),row("Third",r"D:\Media\c.mkv",0)];
        data.dvds=vec![row("Duplicate",r"D:\same.mkv",1501),row("Duplicate",r"D:\same.mkv",1999)];
        store::save(dir.path(),&data).unwrap();
        let result=Command::new(std::env::current_exe().unwrap())
            .args(["--exact","library::action_tests::abi_mutations_resume_stale_selection_and_atomic_failure","--nocapture"])
            .env(CHILD,"1").env("MPC_REDUX_CONFIG_DIR",dir.path())
            .env("BLOOD_SETTINGS_TEST",dir.path()).env("BLOOD_DEVICES_TEST",dir.path())
            .current_dir(dir.path()).status().unwrap();
        assert!(result.success());
        return;
    }
    let profile=crate::profile_dir();
    let (c,rev)=load();
    assert_eq!(c.tabs[1].iter().map(|r|r.0.as_str()).collect::<Vec<_>>(),["同名","同名","Third"]);
    assert_eq!(resume(r"d:/media/雪.mkv"),Some(5500));
    assert_eq!(change(5,1,&c,&[0,1],"","",true,rev),1);
    assert_eq!(store::load(&profile).unwrap().files.iter().map(|r|r.path.as_str()).collect::<Vec<_>>(),[r"D:\Media\c.mkv",r"D:\Media\a.mkv",r"D:\Media\b.mkv"]);
    assert_eq!(change(5,1,&c,&[0],"","",true,rev),0);
    let (c,rev)=load();
    assert_eq!(change(1,1,&c,&[usize::MAX],"","",false,rev),0);
    assert_eq!(change(1,1,&c,&[0],"","",false,rev.wrapping_add(999)),0);
    assert_eq!(change(1,2,&c,&[0],"","",false,rev),0);
    assert_eq!(change(1,1,&c,&[1,1],"","",false,rev),1);
    let (c,rev)=load();
    assert_eq!(c.tabs[1].len(),2);
    assert_eq!(change(4,1,&c,&[0],"عنوان ✨",r"d:/media/renamed.mkv",false,rev),1);
    let after=store::load(&profile).unwrap();
    assert_eq!((after.files[0].title.as_str(),after.files[0].path.as_str(),after.files[0].position),("عنوان ✨",r"d:/media/renamed.mkv",0));
    let path=crate::wide(r"d:/media/雪.mkv"); let title=crate::wide("Updated");
    unsafe { canopy_remember_stream(path.as_ptr(),title.as_ptr()) };
    assert_eq!(resume(r"D:\MEDIA\雪.mkv"),Some(5500));
    assert_eq!(store::load(&profile).unwrap().history.len(),1);

    let (c,rev)=load();
    let file=profile.join("blood-library-v1.dat");
    let before=fs::read(&file).unwrap();
    let backup=profile.join("blood-library-v1.bak");
    if backup.is_file() { fs::remove_file(&backup).unwrap(); }
    fs::create_dir(&backup).unwrap();
    fs::write(backup.join("sentinel"),b"keep").unwrap();
    assert_eq!(change(5,1,&c,&[0],"","",true,rev),0);
    assert_eq!(fs::read(&file).unwrap(),before);
    assert_eq!(fs::read(backup.join("sentinel")).unwrap(),b"keep");
    assert!(!fs::read_dir(&profile).unwrap().any(|e|e.unwrap().file_name().to_string_lossy().ends_with(".tmp")));
    let (c2,_)=load();
    assert_eq!(c.tabs[1],c2.tabs[1]);
}
