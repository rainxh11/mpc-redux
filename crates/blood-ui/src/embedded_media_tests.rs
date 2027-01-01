//! Exercise the real graph's attachment and overlapping-cue lifetime.
use super::*;
use crate::{
    demux_dsm::{Metadata, Resource},
    embedded_fonts::tests::TTF,
    mux_dsm::MediaWriter,
    splitter_api::{Packet, Stream, UNKNOWN},
};

fn write_dsm(path: &Path) {
    let streams = [
        Stream { kind: 2, codec: "pcm_s16le".into(), channels: 1, bits: 16,
            sample_rate: 48000, ..Stream::default() },
        Stream { kind: 3, codec: "subrip".into(), language: "eng".into(), ..Stream::default() },
    ];
    let metadata = Metadata {
        resources: vec![Resource {
            name: "synthetic.ttf".into(), mime: "font/ttf".into(),
            description: "Synthetic test font".into(), data: TTF.to_vec(),
        }],
        ..Metadata::default()
    };
    let mut writer = MediaWriter::new(Vec::new(), &streams, &metadata).unwrap();
    let mut emit = |stream, pts, duration, data: &[u8]| {
        writer.write_packet(&Packet {
            stream, offset: 0, size: data.len(), pts, dts: UNKNOWN, duration,
            key: true, restart_audio: false, payload: None, skip: 0, discard: 0,
        }, data).unwrap();
    };
    // A new audio packet every 100 ms ensures that a seek has plenty of
    // sync points after both captions have already started.
    for tick in 0..60 {
        if tick == 3 { emit(1, 300_000, 4_200_000, b"First"); }
        if tick == 24 { emit(1, 2_400_000, 3_100_000, b"Second"); }
        emit(0, tick * 100_000, 100_000, &[0; 9600]);
    }
    fs::write(path, writer.finish().unwrap()).unwrap();
}

fn write_mkv(root: &Path, path: &Path) {
    let file = root.join("source-cues.srt");
    let font = root.join("synthetic.ttf");
    fs::write(&file, "1\n00:00:00,300 --> 00:00:04,500\nFirst\n\n2\n00:00:02,400 --> 00:00:05,500\nSecond\n").unwrap();
    fs::write(&font, TTF).unwrap();
    fixture(path, &[
        "-f", "lavfi", "-i", "color=black:size=320x180:rate=10:duration=6",
        "-i", file.to_str().unwrap(), "-map", "0:v", "-map", "1:s",
        "-c:v", "ffv1", "-level", "3", "-g", "5", "-c:s", "srt", "-disposition:s:0", "default",
        "-attach", font.to_str().unwrap(), "-metadata:s:t:0", "mimetype=font/ttf",
        "-metadata:s:t:0", "filename=synthetic.ttf",
    ]);
    // Only the container owns these resources during playback.
    fs::remove_file(file).unwrap();
    fs::remove_file(font).unwrap();
}

fn check_overlaps(path: &Path) {
    open(path);
    drive("open captions and fonts", |p| p.transport.state().load == 2);
    with_player(|p| {
        assert!(p.direct_reader, "{path:?} did not use Blood");
        assert_eq!(p.fonts.as_ref().map(|f| f.len()), Some(1), "{path:?}");
    });
    assert_eq!(commands::mpc_toggle_playback(), 2);
    assert_eq!(crate::subtitles::mpc_select_subtitle_track(0), 1);
    for (ms, expected) in [(4000, "First\nSecond"), (1300, "First"), (5100, "Second"),
                            (3900, "First\nSecond")] {
        assert_eq!(commands::mpc_seek(ms), 1);
        drive(&format!("captions at {ms} in {path:?}"), |p| {
            p.transport.state().position == ms && p.subtitles.visible_text(ms) == expected
        });
    }
    assert_eq!(crate::subtitles::mpc_subtitle_off(), 1);
    with_player(|p| {
        assert!(p.subtitles.visible_text(3900).is_empty());
        assert_eq!(p.fonts.as_ref().map(|f| f.len()), Some(1));
    });
}

#[test]
#[ignore = "uses FFmpeg, process-private fonts and the isolated playback graph"]
fn fonts_and_overlaps_follow_the_active_container() {
    const CHILD: &str = "BLOOD_PLAYER_EMBEDDED";
    if std::env::var_os(CHILD).is_none() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "engine::tests::embedded_media::fonts_and_overlaps_follow_the_active_container",
                   "--ignored", "--nocapture"])
            .env(CHILD, "1").env("MPC_REDUX_CONFIG_DIR", home)
            .env("BLOOD_SETTINGS_TEST", home).env("BLOOD_DEVICES_TEST", home)
            .current_dir(home).status().unwrap();
        assert!(status.success(), "isolated font and caption playback failed");
        return;
    }
    crate::initialize().unwrap();
    let root = crate::profile_dir();
    let mkv = root.join("fonts.mkv");
    let dsm = root.join("attached.dsm");
    write_mkv(&root, &mkv);
    write_dsm(&dsm);
    let remuxed = root.join("copy.mkv");
    crate::remux_file(&mkv, &remuxed).unwrap();
    let bytes = fs::read(&remuxed).unwrap();
    let fonts = crate::demux_mkv::font_attachments(&bytes).unwrap();
    assert_eq!(fonts.len(), 1);
    let font = &fonts[0];
    assert_eq!(font.name, "synthetic.ttf");
    assert_eq!(&bytes[font.offset..font.offset+font.size], TTF);
    for path in [&mkv, &remuxed, &dsm] {
        check_overlaps(path);
        let bad = root.join("invalid.mkv");
        fs::write(&bad, b"broken container").unwrap();
        open(&bad);
        drive("release resources after source replacement", |p| p.transport.state().load == 3);
        with_player(|p| assert!(p.fonts.is_none()));
    }
    crate::shutdown();
    with_player(|p| assert!(p.fonts.is_none()));
}
