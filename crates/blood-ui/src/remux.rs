//! Local, lossless remux. Enter Blood without starting GPUI or opening a profile.
//! The file writer receives only packets validated by the selected Blood reader.
use crate::{BloodThread, decode::Decoder};
#[cfg(test)]
#[path="remux_tests.rs"]
mod media_tests;
use std::{io::{self,BufWriter,Write},path::Path};

pub fn remux_file(input:&Path,output:&Path)->io::Result<()> {
    let input=std::path::absolute(input)?;
    let output=std::path::absolute(output)?;
    let invalid=|message|io::Error::new(io::ErrorKind::InvalidInput,message);
    let directory=output.parent().ok_or_else(||invalid("Expected a file name"))?;
    let extension=output.extension().and_then(|s|s.to_str()).unwrap_or("").to_ascii_lowercase();
    if !matches!(extension.as_str(),"mkv"|"dsm"|"wav") {
        return Err(invalid("Expected a .mkv, .dsm or .wav destination"));
    }
    if !crate::sidecar::valid_local(&input) || !crate::sidecar::valid_local(directory)
        || output.file_name().is_none_or(|n|n.to_string_lossy().contains(':')) {
        return Err(invalid("Expected local files in existing directories"));
    }
    if output.try_exists()? {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists,"Output already exists"));
    }
    let _runtime=BloodThread::enter().map_err(io::Error::other)?;
    let name=input.to_str().ok_or_else(||invalid("Invalid source name"))?;
    let (description,backing)=Decoder::remux_input(name, extension == "mkv" || extension == "dsm").ok_or_else(||
        io::Error::new(io::ErrorKind::InvalidData,"No complete Blood packet index for this source"))?;
    if extension == "wav" && description.index.format == "dsm" &&
        !crate::demux_dsm::metadata(&backing).ok_or_else(||invalid("Invalid DSM metadata"))?.resources.is_empty() {
        return Err(invalid("WAV cannot preserve DSM resources"));
    }
    let mut temporary=tempfile::Builder::new().prefix(".redux-remux-").tempfile_in(directory)?;
    {
        let mut writer=BufWriter::with_capacity(256*1024,temporary.as_file_mut());
        match extension.as_str() {
            "mkv"=>crate::mux_mkv::remux(&mut writer,&description,&backing)?,
            "dsm"=>crate::mux_dsm::remux(&mut writer,&description,&backing)?,
            "wav"=>crate::mux_wave::remux(&mut writer,&description,&backing)?,
            _=>unreachable!(),
        }
        writer.flush()?;
    }
    temporary.as_file().sync_all()?;
    temporary.persist_noclobber(&output).map_err(|error|error.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::{Cancel,Frame};
    use std::fs;

    fn wave()->(Vec<u8>,Vec<i16>){
        // Alternating, distinctive channel data. No output device is opened.
        let samples:Vec<i16>=(0..48_000i32).flat_map(|n|[(n%953) as i16,-(n%419) as i16]).collect();
        let count=(samples.len()*2) as u32;
        let mut bytes=b"RIFF".to_vec();
        bytes.extend((count+36).to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16u32.to_le_bytes());
        bytes.extend(1u16.to_le_bytes());
        bytes.extend(2u16.to_le_bytes());
        bytes.extend(48000u32.to_le_bytes());
        bytes.extend(192000u32.to_le_bytes());
        bytes.extend(4u16.to_le_bytes());
        bytes.extend(16u16.to_le_bytes());
        bytes.extend(b"data");
        bytes.extend(count.to_le_bytes());
        for sample in &samples { bytes.extend(sample.to_le_bytes()); }
        (bytes,samples)
    }

    #[test]
    fn round_trip_pcm_and_protect_existing_files() {
        let root=tempfile::tempdir().unwrap();
        let source=root.path().join("recording-ج.wav");
        let (bytes,samples)=wave();
        fs::write(&source,&bytes).unwrap();
        for ext in ["mkv","dsm","wav"] {
            let destination=root.path().join(format!("output.{ext}"));
            remux_file(&source,&destination).unwrap();
            let sum=fs::read(&destination).unwrap();
            assert_eq!(remux_file(&source,&destination).unwrap_err().kind(),io::ErrorKind::AlreadyExists);
            assert_eq!(fs::read(&destination).unwrap(),sum);
            let _runtime=BloodThread::enter().unwrap();
            let mut decoder=Decoder::open_media(destination.to_str().unwrap(),&Cancel::default(),false).unwrap();
            assert!(decoder.direct_reader(),"expected a Blood {ext} reader");
            let mut actual=Vec::new();
            while let Some(frame)=decoder.next_frame().unwrap() {
                let Frame::Audio{samples,..}=frame else {panic!("unexpected track")};
                actual.extend(samples);
            }
            assert_eq!(samples.len(),actual.len(),"duration of {ext}");
            assert!(samples.iter().zip(actual).all(|(&a,b)| f32::from(a)/32768.0==b),
                "{ext} round trip changed the audio");
            decoder.seek(500).unwrap();
            assert!(matches!(decoder.next_frame().unwrap(),Some(Frame::Audio{..})));
        }
        assert_eq!(fs::read(&source).unwrap(),bytes);
        let invalid=root.path().join("bad.mkv");
        fs::write(&invalid,b"not a file").unwrap();
        let destination=root.path().join("invalid.dsm");
        assert!(remux_file(&invalid,&destination).is_err());
        assert!(!destination.exists());
        assert!(remux_file(&source,&source.with_extension("txt")).is_err());
        assert_eq!(fs::read_dir(root.path()).unwrap().count(),5);
    }
}
