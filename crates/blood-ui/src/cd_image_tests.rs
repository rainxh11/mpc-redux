//! Integration coverage for CUE image routing through the actual decoder.
use super::{Cancel, Decoder, Frame, TrackKind};
use std::{fs, path::{Path,PathBuf}};

const SECTOR: usize = 2352;

struct Fixture {
    dir: tempfile::TempDir,
    cue: PathBuf,
    wav: PathBuf,
}

fn wav(data:&[u8])->Vec<u8> {
    let size=u32::try_from(data.len()).unwrap();
    let mut bytes=b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x02\0".to_vec();
    bytes[4..8].copy_from_slice(&(size+36).to_le_bytes());
    bytes.extend_from_slice(&44100u32.to_le_bytes());
    bytes.extend_from_slice(&176400u32.to_le_bytes());
    bytes.extend_from_slice(b"\x04\0\x10\0data");
    bytes.extend_from_slice(&size.to_le_bytes());
    bytes.extend_from_slice(data);
    bytes
}

fn fixture()->Fixture {
    let dir=tempfile::tempdir().unwrap();
    let mut first=Vec::with_capacity(150*SECTOR);
    let mut second_le=Vec::with_capacity(75*SECTOR);
    let mut second_be=Vec::with_capacity(75*SECTOR);
    // Distinct synthetic stereo samples per sector make ordering, gaps and
    // endianness observable without using external or copyrighted media.
    for sector in 0..225i32 {
        let l=((sector*113)%30000-15000) as i16;
        let r=((sector*173)%28000-14000) as i16;
        for _ in 0..588 {
            if sector<150 {
                first.extend_from_slice(&l.to_le_bytes()); first.extend_from_slice(&r.to_le_bytes());
            } else {
                second_le.extend_from_slice(&l.to_le_bytes()); second_le.extend_from_slice(&r.to_le_bytes());
                second_be.extend_from_slice(&l.to_be_bytes()); second_be.extend_from_slice(&r.to_be_bytes());
            }
        }
    }
    fs::write(dir.path().join("音.bin"),&first).unwrap();
    fs::write(dir.path().join("second.bin"),&second_be).unwrap();
    let cue=dir.path().join("disc.cue");
    fs::write(&cue,"TITLE \"Album\"\nFILE \"音.bin\" BINARY\n TRACK 01 AUDIO\n TITLE \"First\"\n INDEX 01 00:00:00\n INDEX 02 00:00:30\n TRACK 02 AUDIO\n TITLE \"Second\"\n INDEX 00 00:00:70\n INDEX 01 00:01:00\nFILE \"second.bin\" MOTOROLA\n TRACK 03 AUDIO\n TITLE \"第三\"\n PREGAP 00:00:15\n INDEX 01 00:00:00\n").unwrap();
    let mut expected=first;
    expected.resize(expected.len()+15*SECTOR,0);
    expected.extend_from_slice(&second_le);
    let reference=dir.path().join("independent-reference.wav");
    fs::write(&reference,wav(&expected)).unwrap();
    Fixture {dir,cue,wav:reference}
}

fn open(path:&Path)->Decoder {
    Decoder::open_media(path.to_str().unwrap(),&Cancel::default(),false).unwrap()
}
fn collect(decoder:&mut Decoder)->Vec<f32> {
    let mut output=Vec::new();
    while let Some(frame)=decoder.next_frame().unwrap() {
        match frame {
            Frame::Audio {samples,..}=>output.extend(samples),
            _=>panic!("CD audio image unexpectedly contained a non-audio frame"),
        }
        assert!(output.len()<=500_000,"decoder failed to terminate within fixture bound");
    }
    output
}

#[test]
fn cue_image_audio_chapters_and_discontinuous_seek_match_reference() {
    let fixture=fixture();
    let mut cue=open(&fixture.cue);
    let mut reference=Decoder::open(fixture.wav.to_str().unwrap()).unwrap();
    assert!(cue.seekable());
    let metadata=cue.metadata();
    assert_eq!(metadata.duration_ms,Some(3200));
    assert_eq!(metadata.tracks.iter().filter(|t|t.kind==TrackKind::Audio).count(),1);
    let chapters:Vec<_>=metadata.chapters.iter().map(|c|(c.start_ms,c.end_ms,c.title.as_deref())).collect();
    assert_eq!(chapters,[(0,1000,Some("First")),(1000,2200,Some("Second")),(2200,3200,Some("第三"))]);
    let actual=collect(&mut cue);
    let expected=collect(&mut reference);
    assert!(!actual.is_empty());
    assert_eq!(actual,expected,"full cue output differs from independently assembled WAVE");
    assert!(cue.next_frame().unwrap().is_none());
    // Deliberately jump forward and backward, including both sides of the
    // cross-file virtual pregap and the last 200 ms.
    for ms in [2200,400,1980,3000,1000,2100,0] {
        cue.seek(ms).unwrap(); reference.seek(ms).unwrap();
        let actual=collect(&mut cue); let expected=collect(&mut reference);
        assert!(!actual.is_empty(),"no audio after seek to {ms} ms");
        assert_eq!(actual,expected,"cue output differs after seek to {ms} ms");
    }
    drop((cue,reference));
    assert!(fixture.dir.path().exists());
}

#[test]
fn cue_image_rejects_invalid_sector_lengths_and_out_of_range_indexes() {
    let dir=tempfile::tempdir().unwrap();
    let cue=dir.path().join("invalid.cue");
    let source=dir.path().join("bad.bin");
    fs::write(&source,vec![0u8;SECTOR+1]).unwrap();
    fs::write(&cue,"FILE bad.bin BINARY\n TRACK 01 AUDIO\n INDEX 01 00:00:00\n").unwrap();
    assert!(Decoder::open_media(cue.to_str().unwrap(),&Cancel::default(),false).is_err(),"partial CD sector was accepted");
    fs::write(&source,vec![0u8;2*SECTOR]).unwrap();
    fs::write(&cue,"FILE bad.bin BINARY\n TRACK 01 AUDIO\n INDEX 01 00:00:02\n").unwrap();
    assert!(Decoder::open_media(cue.to_str().unwrap(),&Cancel::default(),false).is_err(),"index at end of file was accepted");
}
