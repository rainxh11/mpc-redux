//! Initial position is a graph decision. It must not shorten the seekable
//! source, including when the manifest starts inside a segment.
use super::*;

#[test]
#[ignore = "requires local FFmpeg with HLS, MPEG-2 and H.264 encoders"]
fn player_opens_at_hls_start_and_user_seek_overrides_it() {
    const CHILD: &str = "BLOOD_PLAYER_HLS";
    if std::env::var_os(CHILD).is_none() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path();
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "engine::tests::hls_playback::player_opens_at_hls_start_and_user_seek_overrides_it",
                   "--ignored", "--nocapture"])
            .env(CHILD, "1").env("MPC_REDUX_CONFIG_DIR", home)
            .env("BLOOD_SETTINGS_TEST", home).env("BLOOD_DEVICES_TEST", home)
            .current_dir(home).status().unwrap();
        assert!(status.success(), "isolated HLS playback failed");
        return;
    }
    crate::initialize().unwrap();
    for fragmented in [false,true] {
        let dir = crate::decode::hls_media_tests::fixture(&crate::profile_dir(), fragmented, false);
        let manifest = fs::read_to_string(dir.join("index.m3u8")).unwrap();
        for (i, (offset, precise, target, first)) in [
            ("1.55","YES",1550,1600), ("1.55","NO",1000,1000), ("-1.45","YES",2550,2600)
        ].into_iter().enumerate() {
            let path = dir.join(format!("initial{i}.m3u8"));
            let text = manifest.replacen("#EXT-X-TARGETDURATION:", &format!(
                "#EXT-X-START:TIME-OFFSET={offset},PRECISE={precise}\n#EXT-X-TARGETDURATION:"), 1);
            fs::write(&path, text).unwrap();
            open(&path);
            with_player(|p| p.launch_mode = 1);
            check_start(target, first);
            assert_eq!(commands::mpc_seek(0), 1);
            check_start(0, 0);
            for request in [500, 0] {
                with_player(|p| {
                    assert!(p.load_current(request));
                    p.launch_mode = 1;
                });
                check_start(request, request);
            }
        }
    }
    crate::shutdown();
}

fn check_start(position:i64, first:i64) {
    drive("initial HLS frame", |p| p.transport.state().load == 2
        && p.presented.as_ref().is_some_and(|f| f.timestamp == first));
    with_player(|p| {
        let state=p.transport.state();
        assert_eq!(state.position,position);
        assert_eq!(state.play,1);
        assert!(state.duration >= 3900);
    });
}
