//! Pinned English model assets shared by desktop and the authenticated web client.
//! No microphone data passes through this module.
use anyhow::{ensure, Context, Result};
use grove_core::storage::{config_dir, write_atomic_private};
use sha2::{Digest, Sha256};
use std::{io::Read, sync::Mutex, time::Duration};

const ROOT: &str = "https://raw.githubusercontent.com/dkaraush/tinyasr/c2e03f26442ab2e4b9e14c3919a85eede2f86d84/models";
static DOWNLOAD: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy)]
pub enum Asset {
    English,
    Vad,
}

impl Asset {
    fn file(self) -> (&'static str, usize, &'static str) {
        match self {
            Self::English => (
                "en-ru-uk.tzf.gz",
                33_400_935,
                "5215d4e6c90b9c119f1267862d83833ba5b6ea9c28c5df4ebefe4265e26f2f53",
            ),
            Self::Vad => (
                "silero_vad.onnx.gz",
                1_936_861,
                "4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13",
            ),
        }
    }

    fn valid(self, data: &[u8]) -> bool {
        let (_, size, hash) = self.file();
        data.len() == size && format!("{:x}", Sha256::digest(data)) == hash
    }

    pub fn compressed(self, allow_download: impl FnOnce() -> bool) -> Result<Vec<u8>> {
        let (name, size, hash) = self.file();
        let dir = config_dir()?.join("speech");
        let path = dir.join(format!("{}-{name}", &hash[..12]));
        let cached = || {
            if fs_err::metadata(&path).is_ok_and(|m| m.len() == size as u64) {
                return fs_err::read(&path).ok().filter(|bytes| self.valid(bytes));
            }
            None
        };
        if let Some(bytes) = cached() {
            return Ok(bytes);
        }
        // Never hold the shared download lock while waiting for a UI decision.
        ensure!(allow_download(), "Model download cancelled");
        let _guard = DOWNLOAD
            .lock()
            .map_err(|_| anyhow::anyhow!("Model download interrupted"))?;
        if let Some(bytes) = cached() {
            return Ok(bytes);
        }
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(120)))
            .build()
            .new_agent();
        let bytes = agent
            .get(format!("{ROOT}/{name}"))
            .call()?
            .body_mut()
            .with_config()
            // ureq needs one more byte to observe EOF at the expected length.
            .limit(size as u64 + 1)
            .read_to_vec()?;
        ensure!(self.valid(&bytes), "Invalid speech model download");
        fs_err::create_dir_all(&dir)?;
        write_atomic_private(&path, &bytes).context("Saving speech model")?;
        Ok(bytes)
    }

    pub fn load(self, allow_download: impl FnOnce() -> bool) -> Result<Vec<u8>> {
        let data = self.compressed(allow_download)?;
        let mut out = Vec::new();
        flate2::read::GzDecoder::new(&data[..]).read_to_end(&mut out)?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_incomplete_or_changed_speech_assets() {
        for asset in [Asset::English, Asset::Vad] {
            assert!(!asset.valid(&[]));
            assert!(!asset.valid(&vec![0; asset.file().1]));
        }
    }
}
