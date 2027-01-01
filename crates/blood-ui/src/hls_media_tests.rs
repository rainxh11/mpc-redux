//! Headless integration tests for local HLS routing into the range decoder.
use super::{Cancel, Decoder, Frame};
use std::{fs, io::{self, Write}, path::{Path, PathBuf}, process::Command};

fn scratch() -> tempfile::TempDir {
    let root=std::env::var_os("REDUX_HLS_TEST_SCRATCH").map(PathBuf::from).unwrap_or_else(||
        Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap().join(".cache/blood-hls-start-time"));
    fs::create_dir_all(&root).unwrap();
    tempfile::Builder::new().prefix("hls-integration-").tempdir_in(root).unwrap()
}
pub(crate) fn fixture(root:&Path, fragmented:bool, single:bool)->PathBuf {
    let dir=root.join(match (fragmented,single) {(true,true)=>"fmp4-single",(true,false)=>"fmp4",(false,true)=>"ts-single",(false,false)=>"ts"});
    fs::create_dir_all(&dir).unwrap();
    let ffmpeg=std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG to a local FFmpeg executable");
    let mut command=Command::new(ffmpeg);
    command.current_dir(&dir).args(["-hide_banner","-loglevel","error","-nostdin","-y","-filter_threads","1",
        "-f","lavfi","-i","testsrc2=size=128x72:rate=10:duration=4","-an"]);
    if fragmented {
        command.args(["-c:v","libx264","-threads","1","-pix_fmt","yuv420p","-g","10","-keyint_min","10","-sc_threshold","0","-bf","0",
            "-hls_segment_type","fmp4","-hls_fmp4_init_filename","init.mp4"]);
    } else {
        command.args(["-c:v","mpeg2video","-threads","1","-g","10","-bf","0"]);
    }
    let segment=match (fragmented,single) {(true,true)=>"segment.m4s",(true,false)=>"segment%03d.m4s",(false,true)=>"segment.ts",(false,false)=>"segment%03d.ts"};
    command.args(["-hls_segment_filename",segment]);
    if single {command.args(["-hls_flags","single_file"]);}
    let output=command.args(["-hls_time","1","-hls_list_size","0","-hls_playlist_type","vod","-f","hls","index.m3u8"]).output().unwrap();
    assert!(output.status.success(),"fixture generation failed: {}",String::from_utf8_lossy(&output.stderr));
    dir
}
fn manual_ranges(dir:&Path,fragmented:bool,single:bool)->Vec<(String,u64,u64)> {
    let mut entries:Vec<_>=fs::read_dir(dir).unwrap().map(|e|e.unwrap().path())
        .filter(|p|p.file_name().and_then(|v|v.to_str()).is_some_and(|s|s.starts_with("segment") && s.ends_with(if fragmented {".m4s"} else {".ts"})))
        .collect();
    entries.sort();
    if single {assert_eq!(entries.len(),1,"single-file fixture");}
    else {assert!(entries.len()>=3,"fixture must contain multiple segments");}
    if fragmented && !single {entries.insert(0,dir.join("init.mp4"));}
    entries.into_iter().map(|path|{let len=fs::metadata(&path).unwrap().len();assert!(len>0);(path.to_str().unwrap().to_owned(),0,len)}).collect()
}
fn join_ranges(dir:&Path, ranges:&[(String,u64,u64)], fragmented:bool)->PathBuf {
    let path=dir.join(if fragmented {"joined.mp4"} else {"joined.ts"});
    let mut output=fs::File::create(&path).unwrap();
    for (name,offset,length) in ranges {
        use io::{Read,Seek,SeekFrom};
        let mut source=fs::File::open(name).unwrap();source.seek(SeekFrom::Start(*offset)).unwrap();
        assert_eq!(io::copy(&mut source.take(*length),&mut output).unwrap(),*length);
    }
    output.flush().unwrap();
    path
}
type Video=(i64,u32,u32,Vec<u8>);
fn video(decoder:&mut Decoder)->Vec<Video> {
    let mut frames=Vec::new();
    while let Some(frame)=decoder.next_frame().unwrap() {
        assert!(!decoder.hardware_active(), "range decoder must use software for pixel comparison");
        if let Frame::Video{timestamp_ms,width,height,bgra}=frame {
            assert_eq!(bgra.len(),width as usize*height as usize*4);
            frames.push((timestamp_ms,width,height,bgra));
            assert!(frames.len()<=100,"unexpectedly long synthetic fixture");
        }
    }
    frames
}

#[test]
#[ignore = "requires local REDUX_TEST_FFMPEG with mpeg2video and libx264"]
fn local_vod_media_matches_manual_ranges_and_file_including_seek() {
    let _runtime=crate::BloodThread::enter().unwrap();
    let temp=scratch();
    for (fragmented,single) in [(false,false),(false,true),(true,false),(true,true)] {
        let dir=fixture(temp.path(),fragmented,single);
        let playlist=dir.join("index.m3u8");
        let ranges=manual_ranges(&dir,fragmented,single);
        let joined=join_ranges(&dir,&ranges,fragmented);
        let expected_ranges=crate::hls::resolve(playlist.to_str().unwrap()).unwrap_or_else(|e|panic!("HLS fixture fragmented={fragmented} single={single}: {e}\n{}",fs::read_to_string(&playlist).unwrap())).unwrap();
        if single {
            assert!(expected_ranges.len()>=3,"expected byte-range segments");
            let file=fs::canonicalize(&ranges[0].0).unwrap();
            let mut next=0u64;
            for (name,start,len) in &expected_ranges {assert_eq!(fs::canonicalize(name).unwrap(),file);assert_eq!(*start,next);next=next.checked_add(*len).unwrap();}
            assert_eq!(next,ranges[0].2);
        } else {
            assert_eq!(expected_ranges.iter().map(|r|(r.1,r.2)).collect::<Vec<_>>(),ranges.iter().map(|r|(r.1,r.2)).collect::<Vec<_>>());
            for (actual,expected) in expected_ranges.iter().zip(&ranges) {
                assert_eq!(fs::canonicalize(&actual.0).unwrap(),fs::canonicalize(&expected.0).unwrap());
            }
        }
        let mut hls=Decoder::open_media(playlist.to_str().unwrap(),&Cancel::default(),false).unwrap();
        let mut ranged=Decoder::open_ranges(&ranges,&Cancel::default()).unwrap();
        let mut direct=Decoder::open_options(joined.to_str().unwrap(),&Cancel::default(),false).unwrap();
        assert_eq!(hls.origin_ms(),ranged.origin_ms());
        assert_eq!(hls.origin_ms(),direct.origin_ms());
        let baseline=video(&mut hls);
        assert_eq!(baseline.len(),40,"expected four seconds of real video");
        assert_eq!((baseline[0].1,baseline[0].2),(128,72));
        assert_ne!(baseline.first().unwrap().3,baseline.last().unwrap().3,"synthetic source must move");
        assert_eq!(baseline,video(&mut ranged),"HLS routing changed video frames or times");
        assert_eq!(baseline,video(&mut direct),"joined file changed video frames or times");
        if single {
            let text=fs::read_to_string(&playlist).unwrap();
            let mut count=0;
            let lines:Vec<String>=text.lines().map(|line|{
                if line=="#EXT-X-MEDIA-SEQUENCE:0" {return "#EXT-X-MEDIA-SEQUENCE:33".into();}
                if line.starts_with("#EXT-X-BYTERANGE:") {count+=1;if count>1{return line.split('@').next().unwrap().into();}}
                line.into()
            }).collect();
            let implicit=dir.join("implicit.m3u8");fs::write(&implicit,lines.join("\n")+"\n").unwrap();
            assert_eq!(crate::hls::resolve(implicit.to_str().unwrap()).unwrap().unwrap(),expected_ranges);
            let mut decoded=Decoder::open_media(implicit.to_str().unwrap(),&Cancel::default(),false).unwrap();
            assert_eq!(baseline,video(&mut decoded),"implicit ranges or media sequence changed video");
        }
        for target in [0,1100,2300] {
            hls.seek(target).unwrap();ranged.seek(target).unwrap();direct.seek(target).unwrap();
            let seeked=video(&mut hls);
            assert!(!seeked.is_empty() && seeked.iter().any(|frame|frame.0>=target),"no video at seek {target}");
            assert_eq!(seeked,video(&mut ranged),"range seek at {target}");
            assert_eq!(seeked,video(&mut direct),"file seek at {target}");
        }
    }
    let master_dir=temp.path().join("master");
    for (source,name) in [("ts","low"),("fmp4","high")] {
        let target=master_dir.join(name);fs::create_dir_all(&target).unwrap();
        for entry in fs::read_dir(temp.path().join(source)).unwrap() {
            let entry=entry.unwrap();if entry.file_type().unwrap().is_file(){fs::copy(entry.path(),target.join(entry.file_name())).unwrap();}
        }
    }
    let master=master_dir.join("index.m3u8");
    fs::write(&master,"#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-STREAM-INF:BANDWIDTH=100\nlow/index.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=900,CODECS=\"avc1.42e01e\"\nhigh/index.m3u8\n").unwrap();
    let chosen=crate::hls::resolve(master.to_str().unwrap()).unwrap().unwrap();
    let high=fs::canonicalize(master_dir.join("high")).unwrap();
    assert!(chosen.iter().all(|entry|fs::canonicalize(&entry.0).unwrap().starts_with(&high)),"master did not select highest-bandwidth rendition");
    let mut via_master=Decoder::open_media(master.to_str().unwrap(),&Cancel::default(),false).unwrap();
    let ranges=manual_ranges(&master_dir.join("high"),true,false);
    let mut reference=Decoder::open_ranges(&ranges,&Cancel::default()).unwrap();
    assert_eq!(video(&mut via_master),video(&mut reference),"master video or times differ from selected rendition");
}

fn rejected_without_fallback(path:&Path) {
    let path=path.to_str().unwrap();
    let expected=crate::hls::resolve(path).err().expect("fixture must be rejected by HLS resolver");
    let actual=Decoder::open_media(path,&Cancel::default(),false).err().expect("unsupported HLS must not fall back");
    assert_eq!(actual,expected,"open_media must propagate HLS rejection directly");
}

#[test]
#[ignore = "requires local REDUX_TEST_FFMPEG with mpeg2video and libx264"]
fn local_hls_zero_start_and_timeline_match_seekable_ranges() {
    let _runtime=crate::BloodThread::enter().unwrap();
    let temp=scratch();
    for (fragmented,single) in [(false,false),(false,true),(true,false),(true,true)] {
        let dir=fixture(temp.path(),fragmented,single);
        let original=dir.join("index.m3u8");
        let text=fs::read_to_string(&original).unwrap();
        let with_start=text.replacen("#EXT-X-TARGETDURATION:","#EXT-X-START:TIME-OFFSET=0.000,PRECISE=YES\n#EXT-X-TARGETDURATION:",1);
        assert_ne!(with_start,text);
        let local=dir.join("zero-start.m3u8");fs::write(&local,&with_start).unwrap();
        let expected=crate::hls::resolve(original.to_str().unwrap()).unwrap().unwrap();
        assert_eq!(crate::hls::resolve(local.to_str().unwrap()).unwrap().unwrap(),expected);
        let mut actual=Decoder::open_media(local.to_str().unwrap(),&Cancel::default(),false).unwrap();
        let mut reference=Decoder::open_ranges(&expected,&Cancel::default()).unwrap();
        assert_eq!(actual.metadata().duration_ms,reference.metadata().duration_ms);
        let baseline=video(&mut reference);assert_eq!(baseline.len(),40);
        assert_eq!(video(&mut actual),baseline,"zero start changed decoded frames or times");
        for target in [0,1100,2300] {
            actual.seek(target).unwrap();reference.seek(target).unwrap();
            let got=video(&mut actual);assert!(got.iter().any(|frame|frame.0>=target));
            assert_eq!(got,video(&mut reference),"zero-start seek differs at {target}");
        }
        let invalid=dir.join("invalid-start.m3u8");
        fs::write(&invalid,with_start.replace("TIME-OFFSET=0.000","TIME-OFFSET=1.000,PRECISE=YES")).unwrap();
        rejected_without_fallback(&invalid);
        let bad_target=dir.join("short-target.m3u8");
        fs::write(&bad_target,with_start.replacen("#EXTINF:1.000000,","#EXTINF:1.600000,",1)).unwrap();
        rejected_without_fallback(&bad_target);
    }
    let master=temp.path().join("zero-master.m3u8");
    fs::write(&master,"#EXTM3U\n#EXT-X-START:TIME-OFFSET=0,PRECISE=NO\n#EXT-X-STREAM-INF:BANDWIDTH=10\nts/index.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=100\nfmp4/index.m3u8\n").unwrap();
    let chosen=crate::hls::resolve(master.to_str().unwrap()).unwrap().unwrap();
    let high=fs::canonicalize(temp.path().join("fmp4")).unwrap();
    assert!(chosen.iter().all(|entry|fs::canonicalize(&entry.0).unwrap().starts_with(&high)));
    let mut actual=Decoder::open_media(master.to_str().unwrap(),&Cancel::default(),false).unwrap();
    let mut reference=Decoder::open_ranges(&chosen,&Cancel::default()).unwrap();
    assert_eq!(video(&mut actual),video(&mut reference),"master zero-start rendition differs");
    let bad_master=temp.path().join("invalid-master.m3u8");
    fs::write(&bad_master,fs::read_to_string(&master).unwrap().replace("TIME-OFFSET=0","TIME-OFFSET=1.0.0")).unwrap();
    rejected_without_fallback(&bad_master);
}

#[test]
#[ignore = "requires local REDUX_TEST_FFMPEG with libx264"]
fn local_fmp4_padding_and_event_prefixes_preserve_master_selection_and_seeks() {
    let _runtime=crate::BloodThread::enter().unwrap();
    let temp=scratch();
    for single in [false,true] {
        let original=fixture(temp.path(),true,single);
        let source=original.join("index.m3u8");
        let original_ranges=crate::hls::resolve(source.to_str().unwrap()).unwrap().unwrap();
        assert!(original_ranges.len()>=4);
        let reference_file=join_ranges(&original,&original_ranges,true);
        let mut reference=Decoder::open_options(reference_file.to_str().unwrap(),&Cancel::default(),false).unwrap();
        let duration=reference.metadata().duration_ms;
        assert!(duration.is_some_and(|ms|(3900..=4100).contains(&ms)));
        let baseline=video(&mut reference);
        assert_eq!(baseline.len(),40);
        let padded=temp.path().join(if single {"padded-single"} else {"padded-multi"});
        fs::create_dir_all(&padded).unwrap();
        // A legal 64-bit-sized free box before the initialization segment.
        let init_prefix=[0,0,0,1,b'f',b'r',b'e',b'e',0,0,0,0,0,0,0,16];
        // A bounded version-0 event-message box and padding before each fragment.
        let mut media_prefix=Vec::new();
        media_prefix.extend_from_slice(&30u32.to_be_bytes());media_prefix.extend_from_slice(b"emsg");
        media_prefix.extend_from_slice(&[0,0,0,0,0,0]);
        media_prefix.extend_from_slice(&1000u32.to_be_bytes());
        for _ in 0..3 {media_prefix.extend_from_slice(&0u32.to_be_bytes());}
        media_prefix.extend_from_slice(&[0,0,0,8,b'f',b'r',b'e',b'e']);
        let root=fs::canonicalize(temp.path()).unwrap();
        let mut extents=Vec::new();
        let mut combined=Vec::new();
        for (index,(name,offset,length)) in original_ranges.iter().enumerate() {
            let path=fs::canonicalize(name).unwrap();
            assert!(path.starts_with(&root));
            let bytes=fs::read(path).unwrap();
            let start=usize::try_from(*offset).unwrap();let end=start.checked_add(usize::try_from(*length).unwrap()).unwrap();
            let mut part=if index==0 {init_prefix.to_vec()} else {media_prefix.clone()};
            part.extend_from_slice(&bytes[start..end]);
            if single {let start=combined.len() as u64;combined.extend_from_slice(&part);extents.push((start,part.len() as u64));}
            else {let name=if index==0 {"init.mp4".to_owned()} else {format!("fragment{:03}.m4s",index-1)};fs::write(padded.join(name),part).unwrap();}
        }
        let mut lines=vec!["#EXTM3U".to_owned(),"#EXT-X-VERSION:7".into(),"#EXT-X-TARGETDURATION:1".into(),"#EXT-X-DISCONTINUITY-SEQUENCE:19".into()];
        if single {
            fs::write(padded.join("media.m4s"),combined).unwrap();
            lines.push(format!("#EXT-X-MAP:URI=\"media.m4s\",BYTERANGE=\"{}@{}\"",extents[0].1,extents[0].0));
        } else {lines.push("#EXT-X-MAP:URI=\"init.mp4\"".into());}
        let mut discontinuous=lines.clone();
        for index in 1..original_ranges.len() {
            if index==2 {discontinuous.push("#EXT-X-DISCONTINUITY".into());}
            let mut segment=vec!["#EXTINF:1.000,".to_owned()];
            if single {segment.push(format!("#EXT-X-BYTERANGE:{}@{}",extents[index].1,extents[index].0));segment.push("media.m4s".into());}
            else {segment.push(format!("fragment{:03}.m4s",index-1));}
            lines.extend(segment.clone());discontinuous.extend(segment);
        }
        lines.push("#EXT-X-ENDLIST".into());discontinuous.push("#EXT-X-ENDLIST".into());
        let playlist=padded.join("index.m3u8");fs::write(&playlist,lines.join("\n")+"\n").unwrap();
        let mut actual=Decoder::open_media(playlist.to_str().unwrap(),&Cancel::default(),false).unwrap();
        assert_eq!(actual.metadata().duration_ms,duration);
        assert_eq!(video(&mut actual),baseline,"padded media changed decoded video or timestamps");
        for target in [0,1100,2300] {
            actual.seek(target).unwrap();reference.seek(target).unwrap();
            let got=video(&mut actual);assert!(got.iter().any(|frame|frame.0>=target));
            assert_eq!(got,video(&mut reference),"padded media seek at {target}");
        }
        let bad=padded.join("discontinuous.m3u8");fs::write(&bad,discontinuous.join("\n")+"\n").unwrap();
        rejected_without_fallback(&bad);
        let master=temp.path().join(if single {"master-single.m3u8"}else{"master-multi.m3u8"});
        let low=if single {"fmp4-single/index.m3u8"} else {"fmp4/index.m3u8"};
        let high=if single {"padded-single/index.m3u8"} else {"padded-multi/index.m3u8"};
        fs::write(&master,format!("#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=10\n{low}\n#EXT-X-STREAM-INF:BANDWIDTH=100\n{high}\n")).unwrap();
        let chosen=crate::hls::resolve(master.to_str().unwrap()).unwrap().unwrap();
        let expected=fs::canonicalize(&padded).unwrap();
        assert!(chosen.iter().all(|r|fs::canonicalize(&r.0).unwrap().starts_with(&expected)));
        let mut master_decoder=Decoder::open_media(master.to_str().unwrap(),&Cancel::default(),false).unwrap();
        assert_eq!(video(&mut master_decoder),baseline,"master selected different video");
    }
}

#[test]
#[ignore = "requires local REDUX_TEST_FFMPEG with libx264"]
fn local_fmp4_repeated_map_and_metadata_preserve_video_duration_and_seeks() {
    let _runtime=crate::BloodThread::enter().unwrap();
    let temp=scratch();
    for single in [false,true] {
        let dir=fixture(temp.path(),true,single);
        let playlist=dir.join("index.m3u8");
        let original=fs::read_to_string(&playlist).unwrap();
        let old_name=if single {"segment.m4s"} else {"init.mp4"};
        let new_name=if single {"local,media.m4s"} else {"init,video.mp4"};
        let encoded=if single {"local%2Cmedia.m4s"} else {"init%2Cvideo.mp4"};
        fs::rename(dir.join(old_name),dir.join(new_name)).unwrap();
        let localized=original.replace(old_name,new_name);
        fs::write(&playlist,&localized).unwrap();
        let original_ranges=crate::hls::resolve(playlist.to_str().unwrap()).unwrap().unwrap();
        let original_map=localized.lines().find(|s|s.starts_with("#EXT-X-MAP:")).unwrap();
        let repeat_map=if single {
            let byte_range=original_map.split("BYTERANGE=\"").nth(1).unwrap().split('"').next().unwrap();
            format!("#EXT-X-MAP:BYTERANGE=\"{byte_range}\",URI=\"{encoded}\"")
        } else {format!("#EXT-X-MAP:URI=\"{encoded}\"")};
        let mut modified=Vec::new();
        let mut emitted=false;
        for line in localized.lines() {
            modified.push(line.to_owned());
            if line.starts_with("#EXT-X-TARGETDURATION:") {
                modified.push("#EXT-X-ALLOW-CACHE:NO".into());
                modified.push("#EXT-X-DISCONTINUITY-SEQUENCE:12".into());
            }
            if !emitted && (if single {line==new_name} else {line=="segment000.m4s"}) {
                modified.push(repeat_map.clone());
                modified.push("#EXT-X-BITRATE:1200".into());
                emitted=true;
            }
        }
        assert!(emitted);
        let repeated=dir.join("repeated.m3u8");
        let text=modified.join("\n")+"\n";
        fs::write(&repeated,&text).unwrap();
        assert_eq!(crate::hls::resolve(repeated.to_str().unwrap()).unwrap().unwrap(),original_ranges,"identical map must not duplicate initialization bytes");
        let joined=join_ranges(&dir,&original_ranges,true);
        let mut actual=Decoder::open_media(repeated.to_str().unwrap(),&Cancel::default(),false).unwrap();
        let mut reference=Decoder::open_options(joined.to_str().unwrap(),&Cancel::default(),false).unwrap();
        let duration=reference.metadata().duration_ms;
        assert!(duration.is_some_and(|ms|(3900..=4100).contains(&ms)),"missing or unexpected reference duration: {duration:?}");
        assert_eq!(actual.metadata().duration_ms,duration,"reported durations differ");
        let baseline=video(&mut actual);
        assert_eq!(baseline.len(),40);
        assert_eq!(baseline.last().unwrap().0-baseline.first().unwrap().0,3900,"decoded duration span");
        assert_eq!(baseline,video(&mut reference),"map reassertion changed decoded frames or timestamps");
        for target in [0,1100,2300] {
            actual.seek(target).unwrap();reference.seek(target).unwrap();
            let got=video(&mut actual);
            assert!(got.iter().any(|frame|frame.0>=target));
            assert_eq!(got,video(&mut reference),"seek differs at {target}");
        }
        let unsupported=dir.join("discontinuity.m3u8");
        fs::write(&unsupported,text.replace("#EXT-X-DISCONTINUITY-SEQUENCE:12", "#EXT-X-DISCONTINUITY-SEQUENCE:12\n#EXT-X-DISCONTINUITY")).unwrap();
        rejected_without_fallback(&unsupported);
        let changed=dir.join("changed-map.m3u8");
        fs::write(&changed,text.replace(&repeat_map,"#EXT-X-MAP:URI=\"different.mp4\"")).unwrap();
        rejected_without_fallback(&changed);
    }
}

#[test]
#[ignore = "requires local REDUX_TEST_FFMPEG with mpeg2video"]
fn local_hls_rejects_unsafe_and_missing_without_fallback_and_cancels() {
    let _runtime=crate::BloodThread::enter().unwrap();
    let temp=scratch();
    let dir=fixture(temp.path(),false,false);
    let playlist=dir.join("index.m3u8");
    let cancelled=Cancel::default();cancelled.cancel();
    let error=Decoder::open_media(playlist.to_str().unwrap(),&cancelled,false).err().expect("cancelled HLS open succeeded");
    assert!(error.to_ascii_lowercase().contains("cancel"),"{error}");
    let token=Cancel::default();
    let mut decoder=Decoder::open_media(playlist.to_str().unwrap(),&token,false).unwrap();
    let mut saw_video=false;
    for _ in 0..128 {
        match decoder.next_frame().unwrap() {
            Some(Frame::Video{..})=>{saw_video=true;break},
            Some(_)=>{},
            None=>break,
        }
    }
    assert!(saw_video,"synthetic HLS produced no video before cancellation");
    token.cancel();
    let mut interrupted=false;
    for _ in 0..128 {
        match decoder.next_frame() {
            Err(message)=>{assert!(message.to_ascii_lowercase().contains("cancel"),"{message}");interrupted=true;break},
            Ok(Some(_))=>{},
            Ok(None)=>panic!("cancelled HLS decoder drained instead of reporting cancellation"),
        }
    }
    assert!(interrupted,"cancellation did not reach the range decoder");
    drop(decoder);
    fs::copy(dir.join("segment000.ts"),temp.path().join("outside.ts")).unwrap();
    let bad=dir.join("invalid.m3u8");
    for uri in ["../outside.ts","%2e%2e/outside.ts","missing.ts"] {
        fs::write(&bad,format!("#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXTINF:1,\n{uri}\n#EXT-X-ENDLIST\n")).unwrap();
        rejected_without_fallback(&bad);
    }
    let master=dir.join("unsafe-master.m3u8");
    fs::write(temp.path().join("outside.m3u8"),"#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXTINF:1,\noutside.ts\n#EXT-X-ENDLIST\n").unwrap();
    fs::write(&master,"#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=10\n../outside.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=100\nindex.m3u8\n").unwrap();
    rejected_without_fallback(&master);
    fs::write(&master,"#EXTM3U\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"alt\",NAME=\"alt\",URI=\"../outside.m3u8\"\n#EXT-X-STREAM-INF:BANDWIDTH=100,AUDIO=\"alt\"\nindex.m3u8\n").unwrap();
    rejected_without_fallback(&master);
}

#[test]
#[ignore = "requires local REDUX_TEST_FFMPEG with mpeg2video and libx264"]
fn local_hls_nonzero_start_uses_selected_timeline() {
    let _runtime=crate::BloodThread::enter().unwrap();
    let temp=scratch();
    for (fragmented,single) in [(false,false),(false,true),(true,false),(true,true)] {
        let dir=fixture(temp.path(),fragmented,single);
        let original=dir.join("index.m3u8");
        let source=fs::read_to_string(&original).unwrap();
        for (offset,precise,target) in [("1.5","YES",1500),("1.5","NO",1000),("-1.5","YES",2500),("-1.5","NO",2000),("-99","YES",0)] {
            let changed=source.replacen("#EXT-X-TARGETDURATION:",&format!("#EXT-X-START:TIME-OFFSET={offset},PRECISE={precise}\n#EXT-X-TARGETDURATION:"),1);
            let playlist=dir.join("start.m3u8");fs::write(&playlist,changed).unwrap();
            let parsed=crate::hls::resolve_with_start(playlist.to_str().unwrap()).unwrap().unwrap();
            assert_eq!(parsed.start_ms,Some(target));assert_eq!(parsed.precise,precise=="YES");
            let mut actual=Decoder::open_media(playlist.to_str().unwrap(),&Cancel::default(),false).unwrap();
            assert_eq!(actual.preferred_start, Some((target,precise=="YES")));
            let expected=crate::hls::resolve(original.to_str().unwrap()).unwrap().unwrap();
            let mut reference=Decoder::open_ranges(&expected,&Cancel::default()).unwrap();
            if target>0 { actual.seek(target).unwrap();reference.seek(target).unwrap(); }
            let got=video(&mut actual);assert!(got.iter().any(|frame|frame.0>=target));
            assert_eq!(got,video(&mut reference),"offset {offset}, precise {precise}");
        }
        for invalid in ["+1","--1","1x","86401"] {
            let bad=dir.join("invalid-start.m3u8");
            fs::write(&bad,source.replacen("#EXT-X-TARGETDURATION:",&format!("#EXT-X-START:TIME-OFFSET={invalid}\n#EXT-X-TARGETDURATION:"),1)).unwrap();
            assert!(crate::hls::resolve_with_start(bad.to_str().unwrap()).is_err());
        }
    }
    let master=temp.path().join("nonzero-master.m3u8");
    let high_playlist=temp.path().join("fmp4/index.m3u8");
    let high_source=fs::read_to_string(&high_playlist).unwrap();
    fs::write(&high_playlist,high_source.replacen("#EXT-X-TARGETDURATION:","#EXT-X-START:TIME-OFFSET=1,PRECISE=NO\n#EXT-X-TARGETDURATION:",1)).unwrap();
    fs::write(&master,"#EXTM3U\n#EXT-X-START:TIME-OFFSET=-1.5,PRECISE=YES\n#EXT-X-STREAM-INF:BANDWIDTH=10\nts/index.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=100\nfmp4/index.m3u8\n").unwrap();
    let parsed=crate::hls::resolve_with_start(master.to_str().unwrap()).unwrap().unwrap();
    assert_eq!(parsed.start_ms,Some(2500));assert!(parsed.precise);
    let high=fs::canonicalize(temp.path().join("fmp4")).unwrap();
    assert!(parsed.ranges.iter().all(|r|fs::canonicalize(&r.0).unwrap().starts_with(&high)));
    assert!(crate::hls::resolve(master.to_str().unwrap()).is_err());
}

#[test]
#[ignore = "requires local REDUX_TEST_FFMPEG with libx264"]
fn local_fmp4_equivalent_map_aliases_event_and_dot_segments() {
    let _runtime=crate::BloodThread::enter().unwrap();
    let temp=scratch();
    for single in [false,true] {
        let dir=fixture(temp.path(),true,single);
        let original=dir.join("index.m3u8");
        let source=fs::read_to_string(&original).unwrap();
        let expected=crate::hls::resolve(original.to_str().unwrap()).unwrap().unwrap();
        let (name,offset,length)=&expected[0];
        let bytes=fs::read(name).unwrap();
        let begin=usize::try_from(*offset).unwrap(); let end=begin+usize::try_from(*length).unwrap();
        let init=&bytes[begin..end];
        fs::write(dir.join("copy.mp4"),init).unwrap();
        let mut alternate=init.to_vec(); let last=alternate.len()-1; alternate[last]^=1;
        fs::write(dir.join("different.mp4"),alternate).unwrap();
        let mut lines=Vec::new(); let mut added=false;
        for line in source.lines() {
            if line=="#EXT-X-PLAYLIST-TYPE:VOD" {lines.push("#EXT-X-PLAYLIST-TYPE:EVENT".to_owned());continue;}
            if line.starts_with("#EXT-X-TARGETDURATION:") {
                lines.push("#EXT-X-INDEPENDENT-SEGMENTS".into());
                lines.push("#EXT-X-START:TIME-OFFSET=1.5,PRECISE=YES".into());
            }
            if line.starts_with("#EXT-X-MAP:") {lines.push(line.replace("URI=\"","URI=\"./"));continue;}
            if !line.starts_with('#') && !line.is_empty() {
                lines.push(format!("./{line}"));
                if !added {lines.push("#EXT-X-MAP:URI=\"./copy.mp4\"".into());added=true;}
            } else {lines.push(line.to_owned());}
        }
        assert!(added);
        let text=lines.join("\n")+"\n";
        let playlist=dir.join("event.m3u8");fs::write(&playlist,&text).unwrap();
        let resolved=crate::hls::resolve_with_start(playlist.to_str().unwrap()).unwrap().unwrap();
        assert_eq!(resolved.start_ms,Some(1500));assert!(resolved.precise);
        assert_eq!(resolved.ranges,expected,"equivalent MAP must not duplicate bytes");
        let master=temp.path().join(if single {"dot-master-single.m3u8"} else {"dot-master.m3u8"});
        let relative=dir.file_name().unwrap().to_str().unwrap();
        fs::write(&master,format!("#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=100\n./{relative}/./event.m3u8\n")).unwrap();
        let selected=crate::hls::resolve_with_start(master.to_str().unwrap()).unwrap().unwrap();
        assert_eq!(selected.start_ms,Some(1500));assert!(selected.precise);
        assert_eq!(selected.ranges,expected);
        let mut actual=Decoder::open_media(playlist.to_str().unwrap(),&Cancel::default(),false).unwrap();
        assert_eq!(actual.preferred_start,Some((1500,true)));
        let mut reference=Decoder::open_ranges(&expected,&Cancel::default()).unwrap();
        assert_eq!(video(&mut actual),video(&mut reference));
        for target in [0,1100,2300] {
            actual.seek(target).unwrap();reference.seek(target).unwrap();
            let got=video(&mut actual);assert!(got.iter().any(|frame|frame.0>=target));
            assert_eq!(got,video(&mut reference),"alias seek {target}");
        }
        let bad=dir.join("changed-init.m3u8");fs::write(&bad,text.replace("./copy.mp4","./different.mp4")).unwrap();
        rejected_without_fallback(&bad);
        let traversal=dir.join("traversal.m3u8");fs::write(&traversal,text.replace("./copy.mp4","./%2e%2e/copy.mp4")).unwrap();
        rejected_without_fallback(&traversal);
    }
    let ts=fixture(temp.path(),false,false);
    let original=ts.join("index.m3u8");
    let source=fs::read_to_string(&original).unwrap();
    let text=source.lines().map(|line| if line.starts_with("segment") {format!("./{line}")} else {line.to_owned()}).collect::<Vec<_>>().join("\n")+"\n";
    let local=ts.join("dots.m3u8");fs::write(&local,text).unwrap();
    let mut actual=Decoder::open_media(local.to_str().unwrap(),&Cancel::default(),false).unwrap();
    let ranges=crate::hls::resolve(original.to_str().unwrap()).unwrap().unwrap();
    let mut reference=Decoder::open_ranges(&ranges,&Cancel::default()).unwrap();
    assert_eq!(video(&mut actual),video(&mut reference));
    actual.seek(2300).unwrap();reference.seek(2300).unwrap();
    assert_eq!(video(&mut actual),video(&mut reference));
}

#[test]
#[ignore = "requires local REDUX_TEST_FFMPEG with libx264"]
fn local_fmp4_single_file_implicit_map_range_after_segment() {
    let _runtime=crate::BloodThread::enter().unwrap();
    let temp=scratch();
    let dir=fixture(temp.path(),true,true);
    let original=dir.join("index.m3u8");
    let expected=crate::hls::resolve(original.to_str().unwrap()).unwrap().unwrap();
    assert!(expected.len()>=5);
    let bytes=fs::read(&expected[0].0).unwrap();
    let mut parts=Vec::new();
    for (_,offset,length) in &expected {
        let start=usize::try_from(*offset).unwrap();let end=start+usize::try_from(*length).unwrap();
        parts.push(bytes[start..end].to_vec());
    }
    let mut combined=Vec::new();let mut ranges=Vec::new();
    combined.extend_from_slice(&parts[0]);ranges.push((0u64,parts[0].len() as u64));
    combined.extend_from_slice(&parts[1]);ranges.push((parts[0].len() as u64,parts[1].len() as u64));
    let repeated=combined.len();combined.extend_from_slice(&parts[0]);
    for part in &parts[2..] {let start=combined.len() as u64;combined.extend_from_slice(part);ranges.push((start,part.len() as u64));}
    let media=dir.join("assembled.m4s");fs::write(&media,&combined).unwrap();
    let mut lines=vec!["#EXTM3U".to_owned(),"#EXT-X-VERSION:7".into(),"#EXT-X-TARGETDURATION:1".into(),"#EXT-X-START:TIME-OFFSET=-1.5,PRECISE=YES".into(),format!("#EXT-X-MAP:URI=\"./assembled.m4s\",BYTERANGE=\"{}@0\"",ranges[0].1)];
    for (i,range) in ranges.iter().enumerate().skip(1) {
        lines.push("#EXTINF:1.000,".into());
        if i<=2 {lines.push(format!("#EXT-X-BYTERANGE:{}@{}",range.1,range.0));} else {lines.push(format!("#EXT-X-BYTERANGE:{}",range.1));}
        lines.push("./assembled.m4s".into());
        if i==1 {lines.push(format!("#EXT-X-MAP:BYTERANGE=\"{}\",URI=\"%2E/assembled.m4s\"",ranges[0].1));}
    }
    lines.push("#EXT-X-ENDLIST".into());
    let text=lines.join("\n")+"\n";
    let playlist=dir.join("implicit-map.m3u8");fs::write(&playlist,&text).unwrap();
    let result=crate::hls::resolve_with_start(playlist.to_str().unwrap()).unwrap().unwrap();
    assert_eq!(result.start_ms,Some(2500));assert!(result.precise);
    assert_eq!(result.ranges.iter().map(|r|(r.1,r.2)).collect::<Vec<_>>(),ranges);
    let mut actual=Decoder::open_media(playlist.to_str().unwrap(),&Cancel::default(),false).unwrap();
    assert_eq!(actual.preferred_start,Some((2500,true)));
    let mut reference=Decoder::open_ranges(&expected,&Cancel::default()).unwrap();
    assert_eq!(video(&mut actual),video(&mut reference));
    for target in [0,1100,2300] {
        actual.seek(target).unwrap();reference.seek(target).unwrap();
        let got=video(&mut actual);assert!(got.iter().any(|frame|frame.0>=target));
        assert_eq!(got,video(&mut reference),"implicit map seek {target}");
    }
    let mut changed=combined.clone();changed[repeated+parts[0].len()-1]^=1;
    fs::write(&media,changed).unwrap();rejected_without_fallback(&playlist);
    fs::write(&media,&combined[..combined.len()-1]).unwrap();rejected_without_fallback(&playlist);
    fs::write(&media,&combined).unwrap();
    let wrong=dir.join("wrong-resource.m3u8");
    fs::write(&wrong,text.replace("URI=\"%2E/assembled.m4s\"","URI=\"other.m4s\"")).unwrap();
    rejected_without_fallback(&wrong);
}
