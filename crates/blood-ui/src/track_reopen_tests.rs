//! Real playback persistence regression, isolated in fresh processes and a synthetic profile.
use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

const STAGE: &str = "BLOOD_TRACK_REOPEN_STAGE";
const TEST: &str = "engine::tests::reopen::track_selection_reopen_across_processes";
const AUDIO: &str = "Francais Descriptif";
const SUBTITLE: &str = "French captions";

fn ready(label: &str) {
    drive(label, |p| {
        p.transport.state().load == 2 && p.track_baseline.is_some() && p.restore_tracks.is_none()
    });
}
fn audio_ordinal(title: &str) -> i32 {
    with_player(|p| {
        p.metadata
            .as_ref()
            .unwrap()
            .tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Audio)
            .position(|t| t.title.as_deref() == Some(title))
            .unwrap() as i32
    })
}
fn subtitle_ordinal(title: &str) -> i32 {
    with_player(|p| {
        p.metadata
            .as_ref()
            .unwrap()
            .tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Subtitle)
            .position(|t| t.title.as_deref() == Some(title))
            .unwrap() as i32
    })
}
fn audio_title(p: &Player) -> Option<&str> {
    p.metadata
        .as_ref()?
        .tracks
        .iter()
        .find(|t| {
            t.kind == TrackKind::Audio && i64::from(t.stream_index) == p.transport.state().audio
        })?
        .title
        .as_deref()
}
fn subtitle_title(p: &Player) -> Option<&str> {
    let index = p.subtitles.selected_index()?;
    p.metadata
        .as_ref()?
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Subtitle)
        .nth(index)?
        .title
        .as_deref()
}
fn close() {
    with_player(|p| p.close());
}
fn path(root: &Path, name: &str) -> String {
    root.join(name).to_str().unwrap().to_owned()
}
fn group(root: &Path, clip: &str, audio: &str, subtitle: &str) {
    with_player(|p| {
        assert!(p.playlist.open_group(
            path(root, clip),
            vec![path(root, audio)],
            vec![path(root, subtitle)]
        ));
        assert!(p.load_current(0));
    });
}
fn select_remembered(root: &Path, name: &str, off: bool) -> i32 {
    open(&root.join(name));
    ready("open before selecting tracks");
    let audio = audio_ordinal(AUDIO);
    let subtitle = subtitle_ordinal(SUBTITLE);
    assert_eq!(crate::tracks::mpc_select_audio_track(audio), 1);
    assert_eq!(crate::subtitles::mpc_select_subtitle_track(subtitle), 1);
    if off {
        assert_eq!(crate::subtitles::mpc_subtitle_off(), 1);
    }
    let stream = with_player(|p| p.transport.state().audio as i32);
    close();
    stream
}

#[test]
#[ignore = "requires REDUX_TEST_FFMPEG, FFmpeg encoders and a Windows render endpoint"]
fn track_selection_reopen_across_processes() {
    if let Ok(stage) = std::env::var(STAGE) {
        let root = std::env::current_dir().unwrap();
        crate::initialize().unwrap();
        match stage.as_str() {
            "write" => {
                crate::settings::set("bRememberSelectedTracks", 1);
                let original = select_remembered(&root, "main.mkv", false);
                fs::write(root.join("original-stream.txt"), original.to_string()).unwrap();
                select_remembered(&root, "available.mkv", true);
                select_remembered(&root, "missing.mkv", true);
                assert!(
                    crate::profile_dir()
                        .join("blood-track-selections-v1.dat")
                        .exists()
                );
            }
            "read" => {
                assert_eq!(crate::settings::get("bRememberSelectedTracks", 0), 1);
                open(&root.join("main.mkv"));
                ready("restored reordered tracks");
                with_player(|p| {
                    assert_eq!(audio_title(p), Some(AUDIO));
                    assert_eq!(subtitle_title(p), Some(SUBTITLE));
                    let old: i64 = fs::read_to_string(root.join("original-stream.txt"))
                        .unwrap()
                        .parse()
                        .unwrap();
                    assert_ne!(
                        p.transport.state().audio,
                        old,
                        "fixture must actually reorder streams"
                    );
                    assert_eq!(
                        p.metadata
                            .as_ref()
                            .unwrap()
                            .tracks
                            .iter()
                            .filter(|t| t.kind == TrackKind::Audio
                                && t.language.as_deref() == Some("fra"))
                            .count(),
                        2
                    );
                });
                assert_eq!(crate::subtitles::mpc_subtitle_off(), 1);
                close();
            }
            "off" => {
                open(&root.join("main.mkv"));
                ready("restored subtitle off");
                with_player(|p| {
                    assert_eq!(audio_title(p), Some(AUDIO));
                    assert_eq!(p.subtitles.selected_index(), None);
                });
                crate::settings::set("bRememberSelectedTracks", 0);
                close();
            }
            "disabled" => {
                assert_eq!(crate::settings::get("bRememberSelectedTracks", 1), 0);
                let store = crate::profile_dir().join("blood-track-selections-v1.dat");
                let before = fs::read(&store).unwrap();
                open(&root.join("main.mkv"));
                ready("disabled preference");
                with_player(|p| assert_ne!(audio_title(p), Some(AUDIO)));
                close();
                assert_eq!(
                    fs::read(store).unwrap(),
                    before,
                    "disabled preference must not rewrite stored selections"
                );
            }
            "groups" => {
                crate::settings::set("bRememberSelectedTracks", 1);
                open(&root.join("main.mkv"));
                ready("reenabled preference");
                with_player(|p| {
                    assert_eq!(audio_title(p), Some(AUDIO));
                    assert_eq!(p.subtitles.selected_index(), None);
                });
                close();
                group(&root, "missing.mkv", "absent.wav", "absent.srt");
                drive("missing companions", |p| {
                    p.transport.state().load == 2
                        && p.track_baseline.is_some()
                        && p.selected_external.is_none()
                        && p.second.is_none()
                });
                with_player(|p| {
                    assert_eq!(p.selected_external, None);
                    assert_ne!(
                        audio_title(p),
                        Some(AUDIO),
                        "explicit missing audio suppresses remembered choice"
                    );
                    assert!(!p.subtitles.track_descriptors().iter().any(|row| row.3));
                });
                close();
                group(&root, "available.mkv", "companion.wav", "companion.srt");
                drive("available companions", |p| {
                    p.transport.state().load == 2
                        && p.track_baseline.is_some()
                        && p.selected_external == Some(0)
                        && p.secondary_stream.is_some()
                });
                with_player(|p| {
                    assert!(
                        p.subtitles
                            .track_descriptors()
                            .iter()
                            .any(|row| row.2 && row.3 && row.4 == path(&root, "companion.srt"))
                    );
                    assert_eq!(p.subtitles.visible_text(500).trim(), "Companion subtitle");
                });
                close();
            }
            _ => panic!("unknown stage {stage}"),
        }
        crate::shutdown();
        return;
    }
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.cache/blood-track-restore-tests");
    fs::create_dir_all(&base).unwrap();
    let base = fs::canonicalize(base).unwrap();
    let root = base.join(format!(
        "run-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let profile = root.join(".cache/blood-settings-compat/profiles/track-reopen");
    fs::create_dir_all(&profile).unwrap();
    fs::write(
        root.join("en.srt"),
        "1\n00:00:00,000 --> 00:00:02,500\nEnglish caption\n",
    )
    .unwrap();
    fs::write(
        root.join("fr.srt"),
        "1\n00:00:00,000 --> 00:00:02,500\nFrench caption\n",
    )
    .unwrap();
    fs::write(
        root.join("companion.srt"),
        "1\n00:00:00,000 --> 00:00:02,500\nCompanion subtitle\n",
    )
    .unwrap();
    let en = path(&root, "en.srt");
    let fr = path(&root, "fr.srt");
    fixture(
        &root.join("main.mkv"),
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=160x112:rate=12:duration=3",
            "-f",
            "lavfi",
            "-i",
            "anullsrc=r=48000:cl=stereo:d=3",
            "-i",
            &en,
            "-i",
            &fr,
            "-map",
            "0:v",
            "-map",
            "1:a",
            "-map",
            "1:a",
            "-map",
            "1:a",
            "-map",
            "2:s",
            "-map",
            "3:s",
            "-c:v",
            "mpeg4",
            "-q:v",
            "4",
            "-c:a",
            "aac",
            "-c:s",
            "srt",
            "-metadata:s:a:0",
            "language=eng",
            "-metadata:s:a:0",
            "title=Main",
            "-metadata:s:a:1",
            "language=fra",
            "-metadata:s:a:1",
            "title=Francais Commentaire",
            "-metadata:s:a:2",
            "language=fra",
            "-metadata:s:a:2",
            "title=Francais Descriptif",
            "-metadata:s:s:0",
            "language=eng",
            "-metadata:s:s:0",
            "title=English captions",
            "-metadata:s:s:1",
            "language=fra",
            "-metadata:s:s:1",
            "title=French captions",
            "-disposition:a:0",
            "default",
            "-disposition:a:1",
            "0",
            "-disposition:a:2",
            "0",
            "-disposition:s:0",
            "default",
            "-disposition:s:1",
            "0",
        ],
    );
    fixture(
        &root.join("companion.wav"),
        &[
            "-f",
            "lavfi",
            "-i",
            "anullsrc=r=48000:cl=stereo:d=3",
            "-c:a",
            "pcm_s16le",
        ],
    );
    fs::copy(root.join("main.mkv"), root.join("available.mkv")).unwrap();
    fs::copy(root.join("main.mkv"), root.join("missing.mkv")).unwrap();
    let run = |stage: &str| {
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", TEST, "--ignored", "--nocapture"])
            .env(STAGE, stage)
            .env("MPC_REDUX_CONFIG_DIR", &profile)
            .env("BLOOD_SETTINGS_TEST", &profile)
            .env("BLOOD_SETTINGS_SHARED_TEST","1")
            .env("BLOOD_DEVICES_TEST", &profile)
            .current_dir(&root)
            .status()
            .unwrap();
        assert!(
            status.success(),
            "stage {stage} failed; fixtures retained at {root:?}"
        );
    };
    run("write");
    let main = path(&root, "main.mkv");
    fixture(
        &root.join("reordered.mkv"),
        &[
            "-i", &main, "-map", "0:v:0", "-map", "0:a:2", "-map", "0:a:0", "-map", "0:a:1",
            "-map", "0:s:1", "-map", "0:s:0", "-c", "copy",
        ],
    );
    fs::copy(root.join("reordered.mkv"), root.join("main.mkv")).unwrap();
    for stage in ["read", "off", "disabled", "groups"] {
        run(stage);
    }
}
