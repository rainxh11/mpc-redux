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

// Opt in with MPC_TEST_RAR pointing to the first volume of a stored RAR4 set.
#[test]
fn supplied_rar_missing_later_volume_reports_error() -> anyhow::Result<()> {
    use std::{io::Read, sync::mpsc, time::Duration};
    let Some(source) = std::env::var_os("MPC_TEST_RAR") else {
        eprintln!("MPC_TEST_RAR not set; skipping missing later volume test");
        return Ok(());
    };
    let source = std::path::PathBuf::from(source);
    let size = fs::metadata(&source)?.len();
    anyhow::ensure!(
        size > 0 && size <= 128 * 1024 * 1024,
        "first volume exceeds test size limit"
    );
    let mut file = fs::File::open(&source)?;
    let mut signature = [0; 7];
    file.read_exact(&mut signature)?;
    anyhow::ensure!(&signature == b"Rar!\x1a\x07\x00", "test requires RAR4");
    let boundary = loop {
        let mut header = [0; 7];
        file.read_exact(&mut header)?;
        let flags = u16::from_le_bytes([header[3], header[4]]);
        let length = u16::from_le_bytes([header[5], header[6]]) as usize;
        anyhow::ensure!(length >= 7, "invalid RAR header");
        let mut rest = vec![0; length - 7];
        file.read_exact(&mut rest)?;
        if header[2] == 0x74 {
            anyhow::ensure!(
                rest.len() >= 25 && flags & 2 != 0 && rest[18] == 0x30,
                "first member must be stored and split after this volume"
            );
            let low = u32::from_le_bytes(rest[0..4].try_into()?) as u64;
            let high = if flags & 0x100 != 0 {
                anyhow::ensure!(rest.len() >= 29, "short large-file header");
                u32::from_le_bytes(rest[25..29].try_into()?) as u64
            } else {
                0
            };
            break low | (high << 32);
        }
        anyhow::ensure!(flags & 0x8000 == 0, "unexpected data before first member");
    };
    let members = archive_reader::list(&source)?;
    let member = members
        .first()
        .ok_or_else(|| anyhow::anyhow!("no first member"))?;
    anyhow::ensure!(
        member.id == 0 && boundary > 0 && boundary < size && member.bytes > boundary,
        "member must extend beyond first volume"
    );
    let expected_size = member.bytes;
    let dir = tempfile::tempdir()?;
    let copy = dir.path().join(
        source
            .file_name()
            .ok_or_else(|| anyhow::anyhow!("missing volume filename"))?,
    );
    anyhow::ensure!(fs::copy(&source, &copy)? == size, "short first-volume copy");
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        // Keep the private copy alive until decompression finishes, including on timeout.
        let _dir = dir;
        let mut received = 0u64;
        let result = archive_reader::decompress(&copy, 0, |bytes| {
            received += bytes.len() as u64;
            true
        });
        let _ = send.send((received, result));
    });
    let (received, result) = receive.recv_timeout(Duration::from_secs(60))?;
    let error = result.expect_err("missing later volume must fail decompression");
    assert_eq!(
        received, boundary,
        "did not reach the first volume boundary"
    );
    assert!(received < expected_size);
    eprintln!("missing later volume: {received} of {expected_size} bytes; {error:#}");
    Ok(())
}
