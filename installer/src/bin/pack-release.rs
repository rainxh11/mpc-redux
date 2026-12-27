use anyhow::{Context, Result};
use std::path::Path;
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    anyhow::ensure!(args.len() == 3, "pack-release RELEASE ARCHIVE MANIFEST");
    std::fs::create_dir_all(Path::new(&args[1]).parent().context("Archive parent")?)?;
    let m = mpc_redux_setup::pack(
        Path::new(&args[0]),
        Path::new(&args[1]),
        Path::new(&args[2]),
    )?;
    mpc_redux_setup::verify_payload(&std::fs::read(&args[1])?, &m)?;
    println!(
        "Packed {} entries, {} bytes, zstd level {}",
        m.items.len(),
        m.total_bytes,
        m.compression_level
    );
    Ok(())
}
