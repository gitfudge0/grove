//! Desktop preferences and installed speech packs. The checked catalog is
//! separate from the active files so checking never replaces working models.
use super::{check, decompress, pinned, Catalog, File, VAD};
use anyhow::{anyhow, Context, Result};
use grove_core::storage::{config_dir, write_atomic_private};
use serde::{Deserialize, Serialize};
use std::{path::PathBuf, sync::Mutex, time::SystemTime};
use tinyasr::{Files, Models, Session};

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub languages: Vec<Language>,
    pub storage_mib: usize,
    pub detector_mib: usize,
    pub selected: String,
    pub auto: bool,
    pub checked: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct Language {
    pub code: String,
    pub name: String,
    pub pack: String,
    pub mib: u64,
    pub installed_pack_mib: usize,
    pub installed: bool,
    pub update: bool,
}

#[derive(Clone, Debug)]
pub enum Action {
    Select(String),
    Install(String),
    Remove(String),
    Auto(bool),
    Check,
    CheckIfDue,
}

/// Each pack retains the detector revision it was tested with. Matching
/// detector revisions still share a single content-addressed file on disk.
#[derive(Clone, Serialize, Deserialize)]
struct Pair {
    asr: File,
    vad: File,
}

impl Pair {
    fn files(&self) -> [&File; 2] {
        [&self.asr, &self.vad]
    }

    fn present(&self) -> bool {
        self.asr.present() && self.vad.present()
    }
}

#[derive(Serialize, Deserialize)]
struct State {
    catalog: Catalog,
    installed: Vec<Pair>,
    selected: String,
    auto: bool,
    checked: Option<u64>,
    #[serde(default)]
    attempted: Option<u64>,
}

fn path() -> Result<PathBuf> {
    Ok(config_dir()?.join("speech").join("desktop.json"))
}

fn file<'a>(files: &'a [File], name: &str) -> Option<&'a File> {
    files.iter().find(|f| f.name == name)
}

impl State {
    fn read() -> Result<Self> {
        match fs_err::read(path()?) {
            Ok(bytes) => {
                return serde_json::from_slice(&bytes).context("Reading dictation settings")
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        // The English-only client stored verified assets without a manifest.
        let catalog = pinned();
        let mut installed = Vec::new();
        if let Some(vad) = file(&catalog.files, VAD).filter(|f| f.present()) {
            for asr in catalog
                .files
                .iter()
                .filter(|f| f.name != VAD && f.present())
            {
                installed.push(Pair {
                    asr: asr.clone(),
                    vad: vad.clone(),
                });
            }
        }
        Ok(Self {
            catalog,
            installed,
            selected: "en".into(),
            auto: false,
            checked: None,
            attempted: None,
        })
    }

    fn save(&self) -> Result<()> {
        let path = path()?;
        fs_err::create_dir_all(path.parent().context("Missing speech directory")?)?;
        write_atomic_private(&path, &serde_json::to_vec(self)?).context("Saving dictation settings")
    }

    fn pack(&self, code: &str) -> Result<&str> {
        self.catalog
            .languages
            .iter()
            .find(|l| l.code == code)
            .map(|l| l.pack.as_str())
            .context("Unknown dictation language")
    }

    fn available(&self, name: &str) -> Result<&File> {
        file(&self.catalog.files, name).context("Missing speech pack in catalog")
    }

    fn snapshot(&self) -> Result<Snapshot> {
        let vad = self.available(VAD)?;
        let present: Vec<_> = self
            .installed
            .iter()
            .filter(|pair| pair.present())
            .collect();
        self.snapshot_for(vad, &present)
    }

    fn snapshot_for(&self, vad: &File, present: &[&Pair]) -> Result<Snapshot> {
        let mut languages = Vec::new();
        for lang in &self.catalog.languages {
            let pack = self.available(&lang.pack)?;
            let installed = present.iter().find(|pair| pair.asr.name == lang.pack);
            let update = installed
                .is_some_and(|pair| pair.asr.blob != pack.blob || pair.vad.blob != vad.blob);
            languages.push(Language {
                code: lang.code.clone(),
                name: lang.name.clone(),
                pack: lang.pack.clone(),
                mib: pack.size.saturating_add(vad.size).div_ceil(1024 * 1024) as u64,
                installed_pack_mib: installed.map_or(0, |pair| pair.asr.size.div_ceil(1024 * 1024)),
                installed: installed.is_some(),
                update,
            });
        }
        // Count the installed revisions, not the latest catalog. An update may
        // leave two different speech detectors on disk until all packs move.
        let mut detectors = std::collections::HashSet::new();
        let mut detector_bytes = 0usize;
        let mut pack_bytes = 0usize;
        for pair in present {
            if detectors.insert(&pair.vad.blob) {
                detector_bytes = detector_bytes.saturating_add(pair.vad.size);
            }
            pack_bytes = pack_bytes.saturating_add(pair.asr.size);
        }
        Ok(Snapshot {
            storage_mib: pack_bytes
                .saturating_add(detector_bytes)
                .div_ceil(1024 * 1024),
            detector_mib: detector_bytes.div_ceil(1024 * 1024),
            languages,
            selected: self.selected.clone(),
            auto: self.auto,
            checked: self.checked,
        })
    }

    fn due(&self, now: u64) -> bool {
        self.auto
            && self.installed.iter().any(Pair::present)
            && self
                .checked
                .max(self.attempted)
                .is_none_or(|t| t > now || now - t >= 86_400)
    }

    fn install(&mut self, code: &str) -> Result<()> {
        let pack = self.available(self.pack(code)?)?.clone();
        let vad = self.available(VAD)?.clone();
        // Download to content-addressed paths and test the pair before committing
        // the settings file. Other readers continue to use the previous pair.
        let models = load(&pack.download()?, &vad.download()?)?;
        for language in self
            .catalog
            .languages
            .iter()
            .filter(|l| l.pack == pack.name)
        {
            Session::new(&models, &language.code, tinyasr::Options::default())
                .map_err(|error| anyhow!("Unsupported speech pack: {error}"))?;
        }
        self.installed.retain(|pair| pair.asr.name != pack.name);
        self.installed.push(Pair { asr: pack, vad });
        Ok(())
    }
}

fn load(pack: &[u8], vad: &[u8]) -> Result<Models> {
    Models::load(Files {
        asr: &decompress(pack)?,
        vad: &decompress(vad)?,
    })
    .map_err(|e| anyhow!("Cannot load speech pack: {e}"))
}

/// Recording is always offline. A missing or damaged file must be repairable
/// from Settings even when the damaged file still has the expected length.
pub(crate) fn selected_model() -> Result<Option<(String, Models)>> {
    let state = State::read()?;
    let pack = state.pack(&state.selected)?;
    let Some(pair) = state.installed.iter().find(|pair| pair.asr.name == pack) else {
        return Ok(None);
    };
    let read = |asset: &File| -> Result<Option<Vec<u8>>> {
        let data = asset.cached()?;
        if data.is_none() && asset.present() {
            asset.remove()?;
        }
        Ok(data)
    };
    let Some(asr) = read(&pair.asr)? else {
        return Ok(None);
    };
    let Some(vad) = read(&pair.vad)? else {
        return Ok(None);
    };
    Ok(Some((state.selected, load(&asr, &vad)?)))
}

pub fn snapshot() -> Result<Snapshot> {
    State::read()?.snapshot()
}

pub fn apply(action: Action) -> Result<Snapshot> {
    static EDIT: Mutex<()> = Mutex::new(());
    let _edit = EDIT
        .lock()
        .map_err(|_| anyhow!("Dictation settings interrupted"))?;
    let mut state = State::read()?;
    let previous = state.installed.clone();
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)?
        .as_secs();
    match action {
        Action::Select(code) => {
            state.pack(&code)?;
            state.selected = code;
        }
        Action::Install(code) => {
            // Pin the old set even on first use, before writing any new bytes.
            state.save()?;
            state.install(&code)?;
        }
        Action::Remove(code) => {
            let pack = state.pack(&code)?.to_owned();
            state.installed.retain(|pair| pair.asr.name != pack);
        }
        Action::Auto(enabled) => state.auto = enabled,
        Action::CheckIfDue if !state.due(now) => return state.snapshot(),
        Action::Check | Action::CheckIfDue => {
            // Limit automatic requests even while offline or rate limited.
            // Only a completed check advances the date shown in Settings.
            state.attempted = Some(now);
            state.save()?;
            state.catalog = check()?;
            state.checked = Some(now);
        }
    }
    let snapshot = state.snapshot()?;
    state.save()?;
    for old in previous.iter().flat_map(Pair::files) {
        if !state
            .installed
            .iter()
            .flat_map(Pair::files)
            .any(|f| f.name == old.name && f.blob == old.blob)
        {
            old.remove()?;
        }
    }
    Ok(snapshot)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn language<'a>(s: &'a Snapshot, code: &str) -> &'a Language {
        s.languages.iter().find(|l| l.code == code).unwrap()
    }

    #[test]
    fn disabled_or_empty_device_never_checks_automatically() {
        let mut state = State {
            catalog: pinned(),
            installed: vec![],
            selected: "en".into(),
            auto: false,
            checked: None,
            attempted: None,
        };
        assert!(!state.due(100_000));
        state.auto = true;
        assert!(!state.due(100_000));
        assert!(state.pack("unknown").is_err());
        assert_eq!(state.pack("en").unwrap(), state.pack("ru").unwrap());
        let vad = state.available(VAD).unwrap();
        let english = state.available(state.pack("en").unwrap()).unwrap();
        let mut pair = Pair {
            asr: english.clone(),
            vad: vad.clone(),
        };
        let ready = state.snapshot_for(vad, &[&pair]).unwrap();
        assert!(language(&ready, "en").installed && !language(&ready, "en").update);
        assert!(!language(&ready, "hi").installed);
        let hindi = state.available(state.pack("hi").unwrap()).unwrap();
        let second = Pair {
            asr: hindi.clone(),
            vad: vad.clone(),
        };
        let both = state.snapshot_for(vad, &[&pair, &second]).unwrap();
        let total = english.size + hindi.size + vad.size;
        assert_eq!(both.storage_mib, total.div_ceil(1024 * 1024));
        assert_eq!(both.detector_mib, vad.size.div_ceil(1024 * 1024));
        pair.vad.blob.clear();
        let mixed = state.snapshot_for(vad, &[&pair, &second]).unwrap();
        assert_eq!(mixed.storage_mib, (total + vad.size).div_ceil(1024 * 1024));
        let outdated = state.snapshot_for(vad, &[&pair]).unwrap();
        assert!(language(&outdated, "ru").update);
        assert!(!language(&outdated, "hi").update);
    }

    #[test]
    #[ignore = "requires an empty isolated GROVE_CONFIG_DIR and live speech catalog access"]
    fn desktop_packs_live() {
        assert!(std::env::var_os("GROVE_CONFIG_DIR").is_some_and(|s| !s.is_empty()));
        assert!(!config_dir().unwrap().join("speech").exists());
        let cold = snapshot().unwrap();
        assert_eq!(cold.selected, "en");
        assert!(!cold.auto);
        assert!(selected_model().unwrap().is_none());
        let english = apply(Action::Install("en".into())).unwrap();
        assert!(language(&english, "en").installed && language(&english, "ru").installed);
        // Reopen without the manifest to exercise legacy English discovery.
        fs_err::remove_file(path().unwrap()).unwrap();
        assert_eq!(selected_model().unwrap().unwrap().0, "en");
        apply(Action::Select("ru".into())).unwrap();
        assert_eq!(selected_model().unwrap().unwrap().0, "ru");
        apply(Action::Auto(true)).unwrap();
        let checked = apply(Action::CheckIfDue).unwrap().checked.unwrap();
        assert!(!State::read().unwrap().due(checked + 86_399));
        assert!(State::read().unwrap().due(checked + 86_400));
        assert_eq!(apply(Action::CheckIfDue).unwrap().checked, Some(checked));
        apply(Action::Check).unwrap();
        apply(Action::Select("hi".into())).unwrap();
        assert_eq!(snapshot().unwrap().selected, "hi");
        assert!(selected_model().unwrap().is_none());
        let both = apply(Action::Install("hi".into())).unwrap();
        assert!(language(&both, "en").installed && language(&both, "hi").installed);
        assert_eq!(selected_model().unwrap().unwrap().0, "hi");
        let remaining = apply(Action::Remove("ru".into())).unwrap();
        assert!(!language(&remaining, "en").installed && language(&remaining, "hi").installed);
        assert_eq!(selected_model().unwrap().unwrap().0, "hi");
        apply(Action::Remove("hi".into())).unwrap();
        assert!(State::read().unwrap().installed.is_empty());
        assert!(selected_model().unwrap().is_none());
    }

    #[test]
    #[ignore = "requires an empty isolated GROVE_CONFIG_DIR and live model downloads"]
    fn desktop_upgrades_an_older_english_pack() {
        assert!(std::env::var_os("GROVE_CONFIG_DIR").is_some_and(|s| !s.is_empty()));
        assert!(!config_dir().unwrap().join("speech").exists());
        // Actual English pack from dkaraush/tinyasr at d5736610baae.
        let mut state = State::read().unwrap();
        let old = state
            .catalog
            .files
            .iter_mut()
            .find(|f| f.name == "en-ru-uk.tzf.gz")
            .unwrap();
        old.size = 33_400_924;
        old.blob = "6684f96b598826ae93f6c375b3e73d7151a11344".into();
        old.sha256.clear();
        let old = old.clone();
        state.save().unwrap();
        apply(Action::Install("en".into())).unwrap();
        assert!(old.present());
        assert!(selected_model().unwrap().is_some());
        let checked = apply(Action::Check).unwrap();
        assert!(language(&checked, "en").update);
        assert!(old.present());
        assert!(selected_model().unwrap().is_some());
        let updated = apply(Action::Install("en".into())).unwrap();
        assert!(!old.present());
        assert!(!language(&updated, "en").update);
        assert!(selected_model().unwrap().is_some());
    }
}
