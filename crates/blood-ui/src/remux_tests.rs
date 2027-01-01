//! End-to-end remux checks. Fixtures are generated locally by REDUX_TEST_FFMPEG.
use super::remux_file;
use crate::{
    BloodThread,
    decode::{Cancel, Decoder, Frame},
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn ffmpeg(args: &[&str]) -> Vec<u8> {
    let executable =
        std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG to ffmpeg");
    let output = Command::new(executable)
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-nostdin",
            "-y",
            "-filter_threads",
            "1",
            "-threads",
            "1",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "ffmpeg {:?}: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
    output.stdout
}
fn name(path: &Path) -> &str {
    path.to_str().unwrap()
}
fn reference(path: &Path, stream: &str, format: &str) -> Vec<u8> {
    let mut args = vec!["-i", name(path), "-map", stream];
    if format == "rawvideo" {
        args.extend(["-pix_fmt", "bgra"]);
    }
    if format == "f32le" {
        args.extend(["-ac", "2", "-ar", "48000"]);
    }
    args.extend(["-f", format, "pipe:1"]);
    ffmpeg(&args)
}
#[derive(Default)]
struct Decoded {
    video: Vec<Vec<u8>>,
    audio: Vec<f32>,
    chapters: Vec<(i64, Option<String>)>,
}
fn decode(path: &Path) -> Decoded {
    let _runtime = BloodThread::enter().unwrap();
    let mut decoder = Decoder::open_media(name(path), &Cancel::default(), false).unwrap();
    assert!(
        decoder.direct_reader(),
        "{} did not use the Blood reader",
        path.display()
    );
    let mut result = Decoded::default();
    result.chapters = decoder
        .metadata()
        .chapters
        .iter()
        .map(|c| (c.start_ms, c.title.clone()))
        .collect();
    while let Some(frame) = decoder.next_frame().unwrap() {
        match frame {
            Frame::Video {
                width,
                height,
                bgra,
                ..
            } => {
                assert_eq!((width, height), (64, 48));
                assert_eq!(bgra.len(), 64 * 48 * 4);
                result.video.push(bgra);
            }
            Frame::Audio { samples, .. } => result.audio.extend(samples),
            Frame::Subtitle(_) => panic!("unexpected subtitle"),
        }
    }
    decoder.seek(500).unwrap();
    assert!(
        decoder.next_frame().unwrap().is_some(),
        "seek yielded no frame"
    );
    result
}
fn fixture(root: &Path, codec: &str, audio: &str) -> PathBuf {
    let metadata = root.join("chapters.txt");
    fs::write(&metadata, ";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=0\nEND=500\ntitle=First\n[CHAPTER]\nTIMEBASE=1/1000\nSTART=500\nEND=1000\ntitle=Second\n").unwrap();
    let path = root.join(format!("source-{codec}-{audio}.mkv"));
    let mut args = vec![
        "-f",
        "lavfi",
        "-i",
        "testsrc=size=64x48:rate=10:duration=1",
        "-f",
        "lavfi",
        "-i",
        "sine=frequency=430:sample_rate=48000:duration=1",
        "-i",
        name(&metadata),
        "-map",
        "0:v",
        "-map",
        "1:a",
        "-map_metadata",
        "2",
        "-map_chapters",
        "2",
        "-c:v",
        codec,
        "-pix_fmt",
        "yuv420p",
        "-g",
        "5",
    ];
    if codec == "ffv1" {
        args.extend(["-level", "3"]);
    }
    if codec == "libx264" {
        args.extend(["-bf", "0", "-x264-params", "threads=1"]);
    }
    args.extend(["-c:a", audio, "-shortest", name(&path)]);
    ffmpeg(&args);
    path
}
fn assert_no_output(root: &Path, input: &Path, destination: &Path) {
    assert!(remux_file(input, destination).is_err());
    assert!(!destination.exists());
    assert!(
        !fs::read_dir(root).unwrap().any(|e| e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".redux-remux-")),
        "temporary output leaked"
    );
}

#[test]
#[ignore = "requires REDUX_TEST_FFMPEG with FFV1 and PCM encoders"]
fn ffv1_pcm_mkv_chapters_and_unsupported_dsm() {
    let root = tempfile::tempdir().unwrap();
    let source = fixture(root.path(), "ffv1", "pcm_s16le");
    let output = root.path().join("roundtrip.mkv");
    remux_file(&source, &output).unwrap();
    let before = decode(&source);
    let after = decode(&output);
    assert_eq!(before.video.len(), 10);
    assert_eq!(before.video, after.video);
    assert!(!before.audio.is_empty());
    assert_eq!(before.audio, after.audio);
    assert_eq!(
        before.chapters,
        vec![(0, Some("First".into())), (500, Some("Second".into()))]
    );
    assert_eq!(before.chapters, after.chapters);
    assert_eq!(
        reference(&source, "0:v:0", "rawvideo"),
        reference(&output, "0:v:0", "rawvideo")
    );
    assert_eq!(
        reference(&source, "0:a:0", "f32le"),
        reference(&output, "0:a:0", "f32le")
    );
    assert_no_output(root.path(), &source, &root.path().join("unsupported.dsm"));
}

#[test]
#[ignore = "requires REDUX_TEST_FFMPEG with PCM encoder and RF64 support"]
fn rf64_pcm_to_wave() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source-rf64.wav");
    let output = root.path().join("output.wav");
    ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "anoisesrc=sample_rate=48000:duration=1:seed=17",
        "-ac",
        "2",
        "-c:a",
        "pcm_s24le",
        "-rf64",
        "always",
        name(&source),
    ]);
    assert_eq!(&fs::read(&source).unwrap()[..4], b"RF64");
    remux_file(&source, &output).unwrap();
    let before = decode(&source);
    let after = decode(&output);
    assert!(!before.audio.is_empty());
    assert_eq!(before.audio, after.audio);
    assert_eq!(
        reference(&source, "0:a:0", "f32le"),
        reference(&output, "0:a:0", "f32le")
    );
}

#[test]
#[ignore = "requires REDUX_TEST_FFMPEG with libx264 and PCM encoders"]
fn h264_pcm_dsm_round_trip() {
    let root = tempfile::tempdir().unwrap();
    let source = fixture(root.path(), "libx264", "pcm_s16le");
    let output = root.path().join("roundtrip.dsm");
    remux_file(&source, &output).unwrap();
    let before = decode(&source);
    let after = decode(&output);
    assert_eq!(before.video.len(), 10);
    assert_eq!(before.video, after.video);
    assert!(!before.audio.is_empty());
    assert_eq!(before.audio, after.audio);
    assert_eq!(before.chapters, after.chapters);
    assert!(!reference(&source, "0:v:0", "rawvideo").is_empty());
    assert!(!reference(&source, "0:a:0", "f32le").is_empty());
    let reverse = root.path().join("reverse.mkv");
    remux_file(&output, &reverse).unwrap();
    let reopened = decode(&reverse);
    assert_eq!(before.video,reopened.video);
    assert_eq!(before.audio,reopened.audio);
    assert_eq!(reference(&source,"0:v:0","rawvideo"),reference(&reverse,"0:v:0","rawvideo"));
    assert_eq!(reference(&source,"0:a:0","f32le"),reference(&reverse,"0:a:0","f32le"));
    let left=fs::read(&source).unwrap(); let right=fs::read(&reverse).unwrap();
    let _scope=BloodThread::enter().unwrap();
    let a=crate::demux_mkv::direct(&left).unwrap(); let b=crate::demux_mkv::direct(&right).unwrap();
    let av=a.streams.iter().position(|s|s.kind==1).unwrap() as i32;
    let bv=b.streams.iter().position(|s|s.kind==1).unwrap() as i32;
    let ap:Vec<_>=a.index.packets.iter().filter(|p|p.stream==av).collect();
    let bp:Vec<_>=b.index.packets.iter().filter(|p|p.stream==bv).collect();
    assert_eq!(ap.len(),bp.len());
    for (x,y) in ap.iter().zip(bp.iter()) {
        assert_eq!((x.pts,x.key),(y.pts,y.key));
        assert_eq!(&left[x.offset..x.offset+x.size],&right[y.offset..y.offset+y.size]);
    }
}

#[test]
#[ignore = "requires REDUX_TEST_FFMPEG with libx264 and AAC encoders"]
fn h264_aac_mkv_and_reject_wave() {
    let root = tempfile::tempdir().unwrap();
    let source = fixture(root.path(), "libx264", "aac");
    let output = root.path().join("roundtrip.mkv");
    remux_file(&source, &output).unwrap();
    let before = decode(&source);
    let after = decode(&output);
    assert_eq!(before.video.len(), 10);
    assert_eq!(before.video, after.video);
    assert!(!before.audio.is_empty());
    assert_eq!(before.audio, after.audio);
    assert_eq!(
        reference(&source, "0:v:0", "rawvideo"),
        reference(&output, "0:v:0", "rawvideo")
    );
    assert_eq!(
        reference(&source, "0:a:0", "f32le"),
        reference(&output, "0:a:0", "f32le")
    );
    assert_no_output(root.path(), &source, &root.path().join("unsupported.wav"));
}

#[test]
#[ignore = "requires REDUX_TEST_FFMPEG with PCM encoder"]
fn reject_late_pcm_timeline_gap_without_destination() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("gap.mkv");
    let destination = root.path().join("gap.wav");
    ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "sine=sample_rate=48000:duration=1",
        "-af",
        r"asetpts=PTS+if(gte(T\,0.5)\,0.3/TB\,0)",
        "-c:a",
        "pcm_s16le",
        name(&source),
    ]);
    {
        let _runtime = BloodThread::enter().unwrap();
        let (description, _) = Decoder::remux_input(name(&source), false).expect("complete Blood index");
        assert_eq!(description.streams.len(), 1);
        assert_eq!(description.streams[0].codec, "pcm_s16le");
        let packets = &description.index.packets;
        assert!(packets.len() > 10);
        assert!(packets.windows(2).any(|p| p[1].pts - p[0].pts > 200_000));
    }
    assert_no_output(root.path(), &source, &destination);
}

fn dsm_with_font(extra_resource: bool, extra_tag: bool) -> Vec<u8> {
    let _scope=BloodThread::enter().unwrap();
    use crate::demux_dsm::{Chapter, Metadata, Resource, Tag};
    use crate::splitter_api::{Packet, Stream, UNKNOWN};
    let streams=vec![
        Stream {kind:2,codec:"pcm_s16le".into(),sample_rate:48000,channels:1,bits:16,language:"eng".into(),title:"Audio".into(),..Stream::default()},
        Stream {kind:3,codec:"subrip".into(),language:"fra".into(),title:"Captions".into(),..Stream::default()},
    ];
    let mut metadata=Metadata {tags:vec![Tag {stream:None,key:"TITL".into(),value:"Example".into()}],
        resources:vec![Resource {name:"synthetic.ttf".into(),description:String::new(),mime:"font/ttf".into(),data:crate::embedded_fonts::tests::TTF.to_vec()}],
        chapters:vec![Chapter {time:0,title:"Start".into()}],sync_points:vec![]};
    if extra_resource {metadata.resources.push(Resource {name:"data.bin".into(),description:String::new(),mime:"application/octet-stream".into(),data:vec![1,2,3]});}
    if extra_tag {metadata.tags.push(Tag {stream:None,key:"NOTE".into(),value:"not representable".into()});}
    let audio=vec![0u8;9600]; let text=b"caption";
    let packet=|stream,pts,duration,size| Packet {stream,offset:0,size,pts,dts:UNKNOWN,duration,key:true,restart_audio:false,payload:None,skip:0,discard:0};
    let mut writer=crate::mux_dsm::MediaWriter::new(Vec::new(),&streams,&metadata).unwrap();
    writer.write_packet(&packet(0,0,100_000,audio.len()),&audio).unwrap();
    writer.write_packet(&packet(1,50_000,100_000,text.len()),text).unwrap();
    writer.write_packet(&packet(0,100_000,100_000,audio.len()),&audio).unwrap();
    writer.finish().unwrap()
}

#[test]
fn dsm_mkv_font_metadata_and_packets_survive_both_remux_routes() {
    let root=tempfile::tempdir().unwrap();
    let input=root.path().join("input.dsm"); let mkv=root.path().join("output.mkv"); let dsm=root.path().join("again.dsm");
    fs::write(&input,dsm_with_font(false,false)).unwrap();
    let dsm_copy=root.path().join("same.dsm");
    remux_file(&input,&dsm_copy).unwrap();
    remux_file(&input,&mkv).unwrap();
    let mkv_copy=root.path().join("same.mkv");
    remux_file(&mkv,&mkv_copy).unwrap();
    let source=fs::read(&input).unwrap(); let mid=fs::read(&mkv).unwrap();
    let _scope=BloodThread::enter().unwrap();
    let in_meta=crate::demux_dsm::metadata(&source).unwrap();
    let same_dsm=crate::demux_dsm::metadata(&fs::read(&dsm_copy).unwrap()).unwrap();
    assert_eq!(same_dsm.resources,in_meta.resources); assert_eq!(same_dsm.tags,in_meta.tags);
    let same_mkv=fs::read(&mkv_copy).unwrap();
    let same_fonts=crate::demux_mkv::font_attachments(&same_mkv).unwrap();
    assert_eq!(&same_mkv[same_fonts[0].offset..same_fonts[0].offset+same_fonts[0].size],crate::embedded_fonts::tests::TTF);
    let fonts=crate::demux_mkv::font_attachments(&mid).unwrap();
    assert_eq!(fonts.len(),1); assert_eq!(fonts[0].name,"synthetic.ttf");
    assert_eq!(&mid[fonts[0].offset..fonts[0].offset+fonts[0].size],crate::embedded_fonts::tests::TTF);
    let description=crate::demux_mkv::direct_with_fonts(&mid).unwrap().0;
    assert_eq!(description.streams[0].language,"eng"); assert_eq!(description.streams[1].title,"Captions");
    assert_eq!(description.chapters,vec![(0,"Start".into())]);
    drop(_scope);
    remux_file(&mkv,&dsm).unwrap();
    let back=fs::read(&dsm).unwrap(); let _scope=BloodThread::enter().unwrap();
    let output=crate::demux_dsm::read(&back,true).unwrap();
    assert_eq!(output.metadata.resources,in_meta.resources);
    assert_eq!(output.metadata.tags,in_meta.tags);
    assert_eq!(output.metadata.chapters,in_meta.chapters);
    let original=crate::demux_dsm::read(&source,true).unwrap();
    let rows=|p:&crate::demux_dsm::Parsed| p.packets.packets.iter().map(|p|(p.stream,p.pts,p.duration)).collect::<Vec<_>>();
    assert_eq!(rows(&output),rows(&original));
    for (a,b) in original.packets.packets.iter().zip(&output.packets.packets) {
        assert_eq!(&source[a.offset..a.offset+a.size],&back[b.offset..b.offset+b.size]);
    }
    drop(_scope);
    let before=fs::read(&dsm).unwrap(); assert!(remux_file(&mkv,&dsm).is_err()); assert_eq!(fs::read(&dsm).unwrap(),before);
    let bad=root.path().join("bad.dsm"); let rejected=root.path().join("rejected.mkv");
    fs::write(&bad,dsm_with_font(true,false)).unwrap(); assert!(remux_file(&bad,&rejected).is_err()); assert!(!rejected.exists());
    fs::write(&bad,dsm_with_font(false,true)).unwrap(); assert!(remux_file(&bad,&rejected).is_err()); assert!(!rejected.exists());
    let tagged=root.path().join("tagged.mkv"); let rejected_dsm=root.path().join("rejected.dsm");
    let mut attachment_tag=mid.clone();
    attachment_tag.extend_from_slice(&[0x12,0x54,0xc3,0x67,0x8a,0x73,0x73,0x87,0x63,0xc0,0x84,0x63,0xc6,0x81,0x01]);
    let targeted=root.path().join("targeted.mkv"); let rejected_mkv=root.path().join("rejected-tag.mkv");
    fs::write(&targeted,attachment_tag).unwrap(); assert!(remux_file(&targeted,&rejected_mkv).is_err()); assert!(!rejected_mkv.exists());
    let mut unsupported=mid; unsupported.extend_from_slice(&[0x12,0x54,0xc3,0x67,0x82,0xec,0x80]);
    fs::write(&tagged,unsupported).unwrap(); assert!(remux_file(&tagged,&rejected_dsm).is_err()); assert!(!rejected_dsm.exists());
}

#[test]
#[ignore = "requires REDUX_TEST_FFMPEG with libx264 and PCM encoders"]
fn generated_dsm_h264_reopens_and_decodes_identically() {
    let root=tempfile::tempdir().unwrap();
    let (input,original)=match (std::env::var_os("REDUX_TEST_DSM_H264"),std::env::var_os("REDUX_TEST_DSM_H264_SOURCE")) {
        (Some(input),Some(source)) => (PathBuf::from(input),PathBuf::from(source)),
        _ => {
            let source=fixture(root.path(),"libx264","pcm_s16le");
            let input=root.path().join("generated.dsm");
            remux_file(&source,&input).unwrap();
            (input,source)
        }
    };
    let output=root.path().join("reverse.mkv");
    remux_file(&input,&output).unwrap();
    assert_eq!(reference(&original,"0:v:0","rawvideo"),reference(&output,"0:v:0","rawvideo"));
    assert_eq!(reference(&original,"0:a:0","f32le"),reference(&output,"0:a:0","f32le"));
    let before=fs::read(&original).unwrap();let after=fs::read(&output).unwrap();
    let _scope=BloodThread::enter().unwrap();
    let a=crate::demux_mkv::direct(&before).unwrap();let b=crate::demux_mkv::direct(&after).unwrap();
    let av=a.streams.iter().position(|s|s.kind==1).unwrap() as i32;
    let bv=b.streams.iter().position(|s|s.kind==1).unwrap() as i32;
    let packets_a:Vec<_>=a.index.packets.iter().filter(|p|p.stream==av).collect();
    let packets_b:Vec<_>=b.index.packets.iter().filter(|p|p.stream==bv).collect();
    assert_eq!(packets_a.len(),packets_b.len());
    for (x,y) in packets_a.iter().zip(packets_b.iter()) {
        assert_eq!((x.pts,x.key),(y.pts,y.key));
        assert_eq!(&before[x.offset..x.offset+x.size],&after[y.offset..y.offset+y.size]);
    }
}


#[test]
#[ignore = "requires REDUX_TEST_FFMPEG with libx264"]
fn dsm_h264_in_band_parameter_sets_remux_without_codec_private() {
    use crate::splitter_api::{Packet,Stream,UNKNOWN};
    let root=tempfile::tempdir().unwrap(); let raw=root.path().join("input.h264");
    ffmpeg(&["-f","lavfi","-i","testsrc=size=64x48:rate=10","-frames:v","1","-c:v","libx264","-pix_fmt","yuv420p","-x264-params","keyint=1:repeat-headers=1:threads=1","-f","h264",name(&raw)]);
    let payload=fs::read(&raw).unwrap();
    let stream=Stream {kind:1,codec:"h264".into(),width:64,height:48,frame_rate:(10,1),..Stream::default()};
    let packet=Packet {stream:0,offset:0,size:payload.len(),pts:0,dts:UNKNOWN,duration:100_000,key:true,restart_audio:false,payload:None,skip:0,discard:0};
    let _scope=BloodThread::enter().unwrap();
    let mut writer=crate::mux_dsm::MediaWriter::new(Vec::new(),&[stream],&crate::demux_dsm::Metadata::default()).unwrap();
    writer.write_packet(&packet,&payload).unwrap();let dsm=writer.finish().unwrap();
    drop(_scope);
    let input=root.path().join("input.dsm");let output=root.path().join("output.mkv");
    fs::write(&input,dsm).unwrap();remux_file(&input,&output).unwrap();
    assert_eq!(reference(&raw,"0:v:0","rawvideo"),reference(&output,"0:v:0","rawvideo"));
}

