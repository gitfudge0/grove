//! The catalog follows the language codes in the pinned TinyASR web demo.
//! Only known pack names are eligible for metadata refresh. Never follow a URL
//! supplied by a browser, local settings, or the API response.
use anyhow::{ensure, Context, Result};
use grove_core::storage::config_dir;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    path::PathBuf,
    sync::{LazyLock, Mutex},
    time::Duration,
};

const ROOT: &str = "https://raw.githubusercontent.com/dkaraush/tinyasr/c2e03f26442ab2e4b9e14c3919a85eede2f86d84/models";
const API: &str = "https://api.github.com/repos/dkaraush/tinyasr";
pub(super) static DOWNLOAD: Mutex<()> = Mutex::new(());
static PINNED: LazyLock<Catalog> = LazyLock::new(|| {
    serde_json::from_str(include_str!("catalog.json"))
        .unwrap_or_else(|e| panic!("Invalid bundled speech catalog: {e}"))
});

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Catalog {
    pub languages: Vec<Lang>,
    pub files: Vec<File>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Lang {
    pub code: String,
    pub name: String,
    pub pack: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct File {
    pub name: String,
    pub size: usize,
    pub blob: String,
    pub sha256: String,
}

pub fn pinned() -> Catalog {
    PINNED.clone()
}

fn get(url: &str, kind: &str, limit: usize, seconds: u64) -> Result<Vec<u8>> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(seconds)))
        .build()
        .new_agent();
    Ok(agent
        .get(url)
        .header("User-Agent", "Grove-dictation")
        .header("Accept", kind)
        .call()?
        .body_mut()
        .with_config()
        .limit(limit as u64 + 1)
        .read_to_vec()?)
}

#[derive(Deserialize)]
struct Entry {
    name: String,
    sha: String,
    size: usize,
}

fn refresh(bytes: &[u8]) -> Result<Catalog> {
    let entries: Vec<Entry> = serde_json::from_slice(bytes)?;
    let mut catalog = pinned();
    for f in &mut catalog.files {
        let e = entries
            .iter()
            .find(|e| e.name == f.name)
            .context("Incomplete TinyASR model listing")?;
        if f.blob != e.sha {
            f.blob.clone_from(&e.sha);
            f.size = e.size;
            f.sha256.clear();
        }
        ensure!(
            f.size == e.size && f.valid_metadata(),
            "Invalid model metadata for {}",
            f.name
        );
    }
    Ok(catalog)
}

pub fn check() -> Result<Catalog> {
    refresh(&get(
        &format!("{API}/contents/models"),
        "application/vnd.github+json",
        512 * 1024,
        20,
    )?)
}

fn hex(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit())
}

impl File {
    fn valid_metadata(&self) -> bool {
        hex(&self.blob, 40)
            && (self.sha256.is_empty() || hex(&self.sha256, 64))
            && (1..=64 * 1024 * 1024).contains(&self.size)
            && PINNED.files.iter().any(|f| f.name == self.name)
    }
    fn valid(&self, bytes: &[u8]) -> bool {
        if bytes.len() != self.size || !hex(&self.blob, 40) {
            return false;
        }
        if !self.sha256.is_empty() {
            return format!("{:x}", Sha256::digest(bytes)) == self.sha256;
        }
        // For an upstream revision without a built-in SHA-256 pin, verify
        // GitHub's Git object ID from its HTTPS directory listing.
        let mut git = ring::digest::Context::new(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY);
        git.update(format!("blob {}\0", bytes.len()).as_bytes());
        git.update(bytes);
        git.finish()
            .as_ref()
            .iter()
            .zip(self.blob.as_bytes().chunks_exact(2))
            .all(|(b, pair)| {
                std::str::from_utf8(pair)
                    .ok()
                    .and_then(|s| u8::from_str_radix(s, 16).ok())
                    == Some(*b)
            })
    }
    pub(super) fn path(&self) -> Result<PathBuf> {
        ensure!(self.valid_metadata(), "Invalid speech model");
        let prefix = if self.sha256.is_empty() {
            &self.blob
        } else {
            &self.sha256[..12]
        };
        Ok(config_dir()?
            .join("speech")
            .join(format!("{prefix}-{}", self.name)))
    }
    pub fn present(&self) -> bool {
        self.path()
            .is_ok_and(|path| fs_err::metadata(path).is_ok_and(|m| m.len() == self.size as u64))
    }
    pub fn cached(&self) -> Result<Option<Vec<u8>>> {
        let path = self.path()?;
        if !self.present() {
            return Ok(None);
        }
        match fs_err::read(path) {
            Ok(bytes) => Ok(self.valid(&bytes).then_some(bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
    pub(super) fn fetch(&self) -> Result<Vec<u8>> {
        ensure!(self.valid_metadata(), "Invalid speech model");
        let url = if self.sha256.is_empty() {
            format!("{API}/git/blobs/{}", self.blob)
        } else {
            format!("{ROOT}/{}", self.name)
        };
        let bytes = get(&url, "application/vnd.github.raw+json", self.size, 120)?;
        ensure!(self.valid(&bytes), "Invalid speech model download");
        Ok(bytes)
    }
}

// A browser may request a pinned asset or an exact revision currently
// published for the same pack. Browser requests never install desktop packs.
pub fn serve_file(name: &str, blob: &str) -> Result<Vec<u8>> {
    let base = PINNED
        .files
        .iter()
        .find(|f| f.name == name)
        .context("Unknown model")?;
    ensure!(hex(blob, 40), "Invalid revision");
    let file = if base.blob == blob {
        base.clone()
    } else {
        check()?
            .files
            .into_iter()
            .find(|f| f.name == name && f.blob == blob)
            .context("Model changed. Check for updates again.")?
    };
    let _guard = DOWNLOAD
        .lock()
        .map_err(|_| anyhow::anyhow!("Model download interrupted"))?;
    match file.cached()? {
        Some(bytes) => Ok(bytes),
        None => file.fetch(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_has_unique_languages_and_known_files() {
        let catalog = pinned();
        let mut codes = std::collections::HashSet::new();
        for lang in &catalog.languages {
            assert!(codes.insert(&lang.code));
            assert!(catalog.files.iter().any(|file| file.name == lang.pack))
        }
        for file in catalog.files {
            assert!(file.valid_metadata());
            assert!(!file.valid(&[]));
        }
    }
    #[test]
    fn metadata_refresh_accepts_only_complete_known_packs() {
        let catalog = pinned();
        let mut rows: Vec<_> = catalog
            .files
            .iter()
            .map(|f| serde_json::json!({"name":f.name,"sha":f.blob,"size":f.size}))
            .collect();
        let updated = |rows: &[serde_json::Value]| refresh(&serde_json::to_vec(rows).unwrap());
        assert_eq!(updated(&rows).unwrap().files, catalog.files);
        rows[0]["sha"] = "ce013625030ba8dba906f756967f9e9ca394464a".into();
        rows[0]["size"] = 6.into();
        let changed = updated(&rows).unwrap();
        assert!(changed.files[0].valid(b"hello\n"));
        assert!(!changed.files[0].valid(b"other\n"));
        assert_eq!(changed.files[1..], catalog.files[1..]);
        rows[0]["sha"] = "../untrusted".into();
        assert!(updated(&rows).is_err());
        assert!(updated(&rows[1..]).is_err());
    }
    #[test]
    #[ignore = "requires TinyASR GitHub API access"]
    fn published_blob_matches_upstream() {
        let mut file = check()
            .unwrap()
            .files
            .into_iter()
            .find(|f| f.name == "silero_vad.onnx.gz")
            .unwrap();
        // Exercise the update download path even if today's VAD is unchanged.
        let original = file.clone();
        file.sha256.clear();
        assert!(original.valid(&file.fetch().unwrap()));
    }
}
