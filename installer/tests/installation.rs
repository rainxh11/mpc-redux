use mpc_redux_setup::*;
use std::{
    fs,
    sync::atomic::{AtomicBool, Ordering},
};

fn fixture() -> (tempfile::TempDir, Vec<u8>, Manifest) {
    let work = tempfile::tempdir().unwrap();
    let release = work.path().join("release");
    for &name in FILES {
        let path = release.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, name).unwrap();
    }
    fs::write(release.join(EXECUTABLE), vec![42u8; 300000]).unwrap();
    fs::write(release.join("MPC-REDUX.ini"), "settings").unwrap();
    fs::write(release.join("another.exe"), "never ship").unwrap();
    let payload = work.path().join("release.tar.zstd");
    let manifest = pack(&release, &payload, &work.path().join("manifest.json")).unwrap();
    let bytes = fs::read(payload).unwrap();
    (work, bytes, manifest)
}

#[test]
fn fresh_install_packages_only_the_player_and_licenses() {
    let (work, bytes, manifest) = fixture();
    let target = work.path().join("custom destination");
    let mut last = 0;
    install(
        &bytes,
        &manifest,
        &target,
        &AtomicBool::new(false),
        |n, total| {
            assert!(n >= last && n <= total);
            last = n;
        },
    )
    .unwrap();
    verify_tree(&target, &manifest).unwrap();
    assert!(!target.join("MPC-REDUX.ini").exists());
    assert!(!target.join("another.exe").exists());
    assert_eq!(manifest.items.len(), 5);
    assert_eq!(last, manifest.total_bytes);
    assert_eq!(manifest.compression_level, 9);
}

#[test]
fn missing_destination_and_parent_folders_are_created() {
    let (work, bytes, manifest) = fixture();
    let target = work
        .path()
        .join("new parent")
        .join("nested")
        .join("MPC-REDUX");
    assert!(!target.parent().unwrap().exists());
    install(
        &bytes,
        &manifest,
        &target,
        &AtomicBool::new(false),
        |_, _| {},
    )
    .unwrap();
    verify_tree(&target, &manifest).unwrap();
    assert!(target.join(EXECUTABLE).is_file());
}

#[test]
fn nonempty_destination_is_preserved() {
    let (work, bytes, manifest) = fixture();
    let target = work.path().join("existing");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("player-data"), "keep").unwrap();
    assert!(
        install(
            &bytes,
            &manifest,
            &target,
            &AtomicBool::new(false),
            |_, _| {}
        )
        .is_err()
    );
    assert_eq!(
        fs::read_to_string(target.join("player-data")).unwrap(),
        "keep"
    );
}

#[test]
fn cancel_rolls_back_staging_and_does_not_create_destination() {
    let (work, bytes, manifest) = fixture();
    let target = work.path().join("cancelled");
    let cancel = AtomicBool::new(false);
    assert!(
        install(&bytes, &manifest, &target, &cancel, |_, _| cancel
            .store(true, Ordering::Relaxed))
        .is_err()
    );
    assert!(!target.exists());
    assert!(!fs::read_dir(work.path()).unwrap().any(|e| {
        e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".mpc-redux-setup-")
    }));
}

#[test]
fn corrupted_payload_and_wrong_file_hash_never_commit() {
    let (work, mut bytes, mut manifest) = fixture();
    let target = work.path().join("bad");
    bytes[8] ^= 1;
    assert!(
        install(
            &bytes,
            &manifest,
            &target,
            &AtomicBool::new(false),
            |_, _| {}
        )
        .is_err()
    );
    assert!(!target.exists());
    bytes[8] ^= 1;
    manifest.items.first_mut().unwrap().sha256 = "00".repeat(32);
    assert!(
        install(
            &bytes,
            &manifest,
            &target,
            &AtomicBool::new(false),
            |_, _| {}
        )
        .is_err()
    );
    assert!(!target.exists());
}

#[test]
fn windows_traversal_ads_and_device_names_are_rejected() {
    for path in [
        "../evil",
        "/evil",
        "C:/evil",
        "a\\b",
        "a:ads",
        "CON",
        "a/NUL.txt",
        "trailing.",
        "a/../b",
        "",
        "a//b",
        "file?",
        "a/./b",
    ] {
        let (work, bytes, mut manifest) = fixture();
        manifest.items[0].path = path.to_owned();
        let target = work.path().join("bad");
        assert!(
            install(
                &bytes,
                &manifest,
                &target,
                &AtomicBool::new(false),
                |_, _| {}
            )
            .is_err()
        );
        assert!(!target.exists());
    }
}

#[test]
fn incomplete_manifest_never_commits() {
    let (work, bytes, mut manifest) = fixture();
    manifest.items.push(Item {
        path: "missing".into(),
        size: 0,
        sha256: String::new(),
    });
    let target = work.path().join("incomplete");
    assert!(
        install(
            &bytes,
            &manifest,
            &target,
            &AtomicBool::new(false),
            |_, _| {}
        )
        .is_err()
    );
    assert!(!target.exists());
}

#[test]
fn archive_links_cannot_escape_staging() {
    for kind in [tar::EntryType::Symlink, tar::EntryType::Link] {
        let (work, _, mut manifest) = fixture();
        let mut header = tar::Header::new_gnu();
        header.set_path(EXECUTABLE).unwrap();
        header.set_entry_type(kind);
        header.set_size(0);
        header.set_mode(0o644);
        header.set_link_name("../outside").unwrap();
        header.set_cksum();
        let mut archive = tar::Builder::new(Vec::new());
        archive.append(&header, std::io::empty()).unwrap();
        let bytes = zstd::encode_all(archive.into_inner().unwrap().as_slice(), 9).unwrap();
        manifest.archive_sha256 = digest(&bytes);
        let target = work.path().join("linked");
        assert!(
            install(
                &bytes,
                &manifest,
                &target,
                &AtomicBool::new(false),
                |_, _| {}
            )
            .is_err()
        );
        assert!(!target.exists());
        assert!(!work.path().join("outside").exists());
    }
}

#[test]
fn empty_selected_destination_survives_cancel() {
    let (work, bytes, manifest) = fixture();
    let target = work.path().join("selected");
    fs::create_dir(&target).unwrap();
    assert!(
        install(
            &bytes,
            &manifest,
            &target,
            &AtomicBool::new(true),
            |_, _| {}
        )
        .is_err()
    );
    assert!(target.is_dir());
    assert!(fs::read_dir(&target).unwrap().next().is_none());
}

#[test]
fn incomplete_release_fails_packaging() {
    let (work, _, _) = fixture();
    let release = work.path().join("release");
    fs::remove_file(release.join("fonts/Geist/OFL.txt")).unwrap();
    assert!(
        pack(
            &release,
            &work.path().join("bad.tar.zstd"),
            &work.path().join("bad.json")
        )
        .is_err()
    );
}

#[test]
fn an_empty_destination_accepts_a_verified_install() {
    let (work, bytes, manifest) = fixture();
    let target = work.path().join("Existing empty folder");
    fs::create_dir(&target).unwrap();
    install(
        &bytes,
        &manifest,
        &target,
        &AtomicBool::new(false),
        |_, _| {},
    )
    .unwrap();
    verify_tree(&target, &manifest).unwrap();
}
