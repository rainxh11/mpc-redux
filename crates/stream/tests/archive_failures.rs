#[path = "../src/archive_reader.rs"]
mod archive_reader;

use std::{
    fs,
    io::{Cursor, Write},
    path::Path,
};
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

fn stored_zip() -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    writer
        .start_file(
            "video.mkv",
            SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
        )
        .unwrap();
    writer.write_all(b"original synthetic media bytes").unwrap();
    writer.finish().unwrap().into_inner()
}

#[test]
fn damaged_stored_member_reports_crc_failure() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("damaged.zip");
    let mut bytes = stored_zip();
    let offset = ZipArchive::new(Cursor::new(&bytes))
        .unwrap()
        .by_index(0)
        .unwrap()
        .data_start() as usize;
    bytes[offset] ^= 0xff;
    fs::write(&path, bytes).unwrap();

    let members = archive_reader::list_exact(&path).unwrap();
    assert_eq!(members.len(), 1);
    let mut received = Vec::new();
    let error = archive_reader::decompress_exact(&path, members[0].id, |chunk| {
        received.extend_from_slice(chunk);
        true
    })
    .unwrap_err();
    assert!(
        format!("{error:#}").to_lowercase().contains("checksum"),
        "{error:#}"
    );
    assert_ne!(received, b"original synthetic media bytes");
}

#[test]
fn truncated_central_directory_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("truncated.zip");
    let mut bytes = stored_zip();
    bytes.truncate(bytes.len() - 12);
    fs::write(&path, bytes).unwrap();
    assert!(archive_reader::list_exact(&path).is_err());
}

#[test]
fn unsupported_zip_compression_is_rejected_when_opening_member() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("unsupported.zip");
    let mut bytes = stored_zip();
    // Change both ZIP headers to method 12 (Bzip2, disabled in this crate), without changing the synthetic payload.
    for (signature, method_offset) in [(b"PK\x03\x04", 8usize), (b"PK\x01\x02", 10usize)] {
        let position = bytes
            .windows(4)
            .position(|window| window == signature)
            .unwrap();
        bytes[position + method_offset..position + method_offset + 2]
            .copy_from_slice(&12u16.to_le_bytes());
    }
    fs::write(&path, bytes).unwrap();
    let members = archive_reader::list_exact(&path).unwrap();
    assert_eq!(members.len(), 1);
    let mut calls = 0;
    let error = archive_reader::decompress_exact(&path, members[0].id, |_| {
        calls += 1;
        true
    })
    .unwrap_err();
    assert!(
        format!("{error:#}").to_lowercase().contains("unsupported"),
        "{error:#}"
    );
    assert_eq!(calls, 0);
}

#[test]
fn missing_first_rar_volume_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let continuation = dir.path().join("movie.part2.rar");
    // A valid synthetic RAR under a continuation name isolates first-volume resolution.
    fs::write(&continuation, include_bytes!("fixtures/synthetic.rar")).unwrap();
    assert_eq!(archive_reader::list_exact(&continuation).unwrap().len(), 1);
    assert!(!Path::new(&dir.path().join("movie.part1.rar")).exists());
    assert!(archive_reader::list(&continuation).is_err());
    let mut calls = 0;
    assert!(
        archive_reader::decompress(&continuation, 0, |_| {
            calls += 1;
            true
        })
        .is_err()
    );
    assert_eq!(calls, 0);
}
