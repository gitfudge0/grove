//! A publication and its capture have separate lifetimes. Queue references, never
//! HTML, and reconstruct missing captures on demand after interruption or upgrade.
use super::{digest, publication_path, read_verified, Reference};
use base64::{engine::general_purpose::STANDARD, Engine};
use std::{
    collections::HashMap,
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{atomic::AtomicBool, mpsc, Mutex, OnceLock},
    time::{Duration, Instant},
};

pub const PREPARING: &str = "Preparing screenshot…";
const LIMIT: usize = 8 * 1024 * 1024;
const HEADER: usize = 64 * 3 + 4;

fn path(root: &Path, r: &Reference) -> Result<PathBuf, String> {
    Ok(publication_path(root, r)?.with_extension("shot"))
}

// One atomic file so readers can never see a thumbnail from another capture.
// A fixed header lets thumbnail requests skip the large image entirely.
fn store(root: &Path, r: &Reference, png: Vec<u8>) -> Result<(), String> {
    let full = crate::previews::bounded_png(png, 2048)?;
    let thumb = crate::previews::bounded_png(full.clone(), 960)?;
    let dest = path(root, r)?;
    let mut file = tempfile::Builder::new()
        .prefix(".grove-visual-stage-")
        .tempfile_in(dest.parent().ok_or("Missing publication directory")?)
        .map_err(|e| e.to_string())?;
    let identity = digest(&serde_json::to_vec(r).map_err(|e| e.to_string())?);
    write!(file, "{identity}{}{}", digest(&thumb), digest(&full))
        .and_then(|_| file.write_all(&(thumb.len() as u32).to_be_bytes()))
        .and_then(|_| file.write_all(&thumb))
        .and_then(|_| file.write_all(&full))
        .and_then(|_| file.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    file.persist(dest).map_err(|e| e.to_string())?;
    Ok(())
}

fn cached(root: &Path, r: &Reference, full: bool) -> Option<Vec<u8>> {
    let mut file = std::fs::File::open(path(root, r).ok()?).ok()?;
    let mut header = [0; HEADER];
    file.read_exact(&mut header).ok()?;
    if digest(&serde_json::to_vec(r).ok()?).as_bytes() != &header[..64] {
        return None;
    }
    let size = u32::from_be_bytes(header[192..].try_into().ok()?) as usize;
    if !(1..=LIMIT).contains(&size) {
        return None;
    }
    let (length, hash) = if full {
        let offset = (HEADER + size) as u64;
        file.seek(SeekFrom::Start(offset)).ok()?;
        (
            usize::try_from(file.metadata().ok()?.len().checked_sub(offset)?).ok()?,
            &header[128..192],
        )
    } else {
        (size, &header[64..128])
    };
    if !(1..=LIMIT).contains(&length) {
        return None;
    }
    let mut bytes = vec![0; length];
    file.read_exact(&mut bytes).ok()?;
    (digest(&bytes).as_bytes() == hash).then_some(bytes)
}

fn render(root: &Path, r: &Reference) -> Result<(), String> {
    let mut html = read_verified(root, r)?.html;
    // The document viewer's navigation and decorative cover otherwise consume
    // most of a short viewport. Preserve authored content and explicit scroll
    // coordinates. This affects only the isolated transcript capture.
    if r.presentation.mode == super::Presentation::Document
        && r.presentation.preview_region.is_none()
        && html.contains("grove-document-layout")
    {
        html.push_str(r#"<style>
            .document-shared > .document-tools,
            .document-shared > .document-hero > .document-glyph { display:none!important }
            .document-shared > .document-hero { padding-block:12px!important }
            .document-shared > .document-hero h1 { font-size:22px!important }
            .document-shared > .document-layout { padding-block:12px!important }
        </style>"#);
    }
    let (w, h) = (r.presentation.width, r.presentation.height);
    if !(240..=1600).contains(&w) || !(80..=2000).contains(&h) {
        return Err("Invalid screenshot dimensions".into());
    }
    let stop = AtomicBool::new(false);
    let png = match crate::visual_preview::capture(html.clone(), w, h, &stop, &stop) {
        Ok(value) => STANDARD
            .decode(value["png"].as_str().ok_or("Missing screenshot")?)
            .map_err(|_| "Invalid screenshot")?,
        Err(_) => crate::headless_capture::capture(&html, w, h)?,
    };
    store(root, r, png)
}

type Job = (PathBuf, Reference);
#[derive(Default)]
struct Jobs {
    active: std::collections::HashSet<PathBuf>,
    failures: HashMap<PathBuf, Instant>,
}
static JOBS: OnceLock<Mutex<Jobs>> = OnceLock::new();
static WORKER: OnceLock<mpsc::SyncSender<Job>> = OnceLock::new();

fn schedule(root: &Path, r: &Reference) -> Result<(), String> {
    let key = path(root, r)?;
    let jobs = JOBS.get_or_init(Default::default);
    let mut state = jobs.lock().map_err(|_| "Screenshot queue unavailable")?;
    state
        .failures
        .retain(|_, time| time.elapsed() < Duration::from_secs(3));
    if state.failures.contains_key(&key) {
        return Err("Screenshot unavailable".into());
    }
    if state.active.contains(&key) {
        return Ok(());
    }
    let worker = WORKER.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel::<Job>(64);
        std::thread::spawn(move || {
            for (root, r) in rx {
                let Ok(key) = path(&root, &r) else { continue };
                let result =
                    if cached(&root, &r, false).is_some() && cached(&root, &r, true).is_some() {
                        Ok(())
                    } else {
                        render(&root, &r)
                    };
                let mut state = jobs
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                state.active.remove(&key);
                if let Err(reason) = result {
                    tracing::warn!(%reason,"Could not capture published artifact");
                    state.failures.insert(key, Instant::now());
                }
            }
        });
        tx
    });
    worker
        .try_send((root.into(), r.clone()))
        .map_err(|_| "Screenshot queue busy")?;
    state.active.insert(key);
    Ok(())
}

pub(super) fn published(root: &Path, r: &Reference) {
    // Unit tests use disposable bundle roots and must not launch a browser.
    if !cfg!(test) {
        let _ = schedule(root, r);
    }
}

/// Call on a file worker. The caller must authorize the publication first.
/// Missing captures (including old sessions) start a single asynchronous job.
pub fn screenshot(r: &Reference, full: bool) -> Result<Vec<u8>, String> {
    let root = super::directory()?;
    if !publication_path(&root, r)?.is_file() {
        return Err("Publication unavailable".into());
    }
    if let Some(bytes) = cached(&root, r, full) {
        return Ok(bytes);
    }
    schedule(&root, r)?;
    Err(PREPARING.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::visuals::{publish, Input};
    fn fixture(root: &Path, item: &str) -> Reference {
        let input: Input = serde_json::from_value(
            serde_json::json!({"title":"Checkout", "width":1200,"height":400}),
        )
        .unwrap();
        publish(
            root,
            "session",
            item,
            "turn",
            &input,
            "<html><body>Checkout</body></html>".into(),
        )
        .unwrap()
    }

    #[test]
    fn thumbnail_and_inspection_share_a_revision_and_detect_corruption() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let first = fixture(root, "one");
        let next = fixture(root, "two");
        let mut png = std::io::Cursor::new(Vec::new());
        image::DynamicImage::new_rgb8(1200, 400)
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        store(root, &first, png.into_inner()).unwrap();
        for (full, w) in [(false, 960), (true, 1200)] {
            let bytes = cached(root, &first, full).unwrap();
            assert_eq!(image::load_from_memory(&bytes).unwrap().width(), w);
        }
        let file = path(root, &first).unwrap();
        std::fs::copy(&file, path(root, &next).unwrap()).unwrap();
        assert!(cached(root, &next, false).is_none());
        let mut data = std::fs::read(&file).unwrap();
        data[HEADER] ^= 1;
        data.pop();
        std::fs::write(&file, data).unwrap();
        assert!(cached(root, &first, false).is_none());
        assert!(cached(root, &first, true).is_none());
        assert!(super::super::read_in(root, &first).is_ok());
    }

    #[test]
    #[ignore = "requires an isolated headless renderer"]
    fn historical_publication_recovers_from_its_saved_html() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let r = fixture(root, "old");
        assert!(cached(root, &r, false).is_none());
        for _ in 0..4 {
            schedule(root, &r).unwrap();
        }
        let deadline = Instant::now() + Duration::from_secs(20);
        while cached(root, &r, false).is_none() {
            assert!(Instant::now() < deadline, "capture did not complete");
            std::thread::sleep(Duration::from_millis(100));
        }
        let bytes = cached(root, &r, true).unwrap();
        assert_eq!(image::load_from_memory(&bytes).unwrap().width(), 1200);
        assert_eq!(super::super::read_verified(root, &r).unwrap().reference, r);
    }
}
