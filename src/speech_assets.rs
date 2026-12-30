//! Local speech preferences and the model catalog shared with the standalone host.
use anyhow::{Context, Result};
use grove_core::storage::{config_dir, write_atomic_private};

pub mod desktop;
mod shared;
pub use shared::*;

pub fn decompress(bytes: &[u8]) -> anyhow::Result<Vec<u8>> {
    use std::io::Read;
    const LIMIT: u64 = 192 * 1024 * 1024;
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(bytes)
        .take(LIMIT + 1)
        .read_to_end(&mut out)?;
    anyhow::ensure!(out.len() as u64 <= LIMIT, "Speech model too large");
    Ok(out)
}

pub const VAD: &str = "silero_vad.onnx.gz";
impl File {
    pub fn download(&self) -> Result<Vec<u8>> {
        let _guard = shared::DOWNLOAD
            .lock()
            .map_err(|_| anyhow::anyhow!("Model download interrupted"))?;
        if let Some(bytes) = self.cached()? {
            return Ok(bytes);
        }
        let bytes = self.fetch()?;
        let path = self.path()?;
        fs_err::create_dir_all(config_dir()?.join("speech"))?;
        write_atomic_private(&path, &bytes).context("Saving speech model")?;
        Ok(bytes)
    }
    pub fn remove(&self) -> Result<()> {
        match fs_err::remove_file(self.path()?) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        }
    }
}
