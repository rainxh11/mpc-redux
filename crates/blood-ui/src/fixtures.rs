//! Generate fresh, short media inputs with the same FFmpeg package as the decoder.
use std::{fs, path::PathBuf, process::Command};

pub struct Media(pub PathBuf);

impl Media {
    pub fn broadcast(name:&str)->Self {
        Self::new(name,&[
            "-f", "lavfi", "-i", "testsrc2=size=160x112:rate=25:duration=1",
            "-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo:d=1",
            "-c:v", "mpeg2video", "-c:a", "mp2", "-metadata", "service_name=ActualNews",
            "-metadata:s:a:0", "language=eng",
        ])
    }
    pub fn path(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("redux-{name}-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        Self(root.join(name))
    }
    pub fn new(name: &str, options: &[&str]) -> Self {
        let media = Self::path(name);
        let root = media.0.parent().unwrap();
        fs::write(root.join("cue.srt"), b"1\n00:00:00,000 --> 00:00:00,900\nTest\n").unwrap();
        let output = Command::new(std::env::var_os("REDUX_TEST_FFMPEG").expect("set REDUX_TEST_FFMPEG"))
            .current_dir(&root)
            .args(["-nostdin", "-loglevel", "error", "-filter_threads", "1"])
            .args(options)
            .args(["-threads", "1", name])
            .output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        media
    }
}

impl Drop for Media {
    fn drop(&mut self) {
        let root = self.0.parent().unwrap();
        let _ = fs::remove_file(&self.0);
        let _ = fs::remove_file(root.join("cue.srt"));
        let _ = fs::remove_dir(root);
    }
}
