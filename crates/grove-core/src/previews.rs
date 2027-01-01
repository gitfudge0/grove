//! Agent-selected screenshots. The screenshot belongs to a response. The link
//! under it deliberately resolves the current source only on user activation.
use crate::{provider::SavedSession, rich_plan, visuals};
use markdown::mdast::Node;
use std::{
    io::{Cursor, Write},
    path::{Path, PathBuf},
    sync::{mpsc, OnceLock},
};

const MAX_INPUT: usize = 16 * 1024 * 1024;
const MAX_PNG: usize = 8 * 1024 * 1024;
const EDGE: u32 = 2048;
const MAX_IMAGES: usize = 24;

#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct Preview {
    pub start: usize,
    pub end: usize,
    pub path: String,
    pub source: String,
    pub alt: String,
}

/// Optional caption conventions affect layout only. They do not change the
/// original Markdown, image target, transfer token or source authorization.
pub fn layout(alt: &str) -> (&str, &str, &str) {
    let alt = alt.trim();
    if let Some(title) = alt
        .strip_prefix("Related · ")
        .map(str::trim)
        .filter(|t| !t.is_empty())
    {
        return ("related", title, "");
    }
    if let Some((title, finding)) = alt
        .strip_prefix("Chart · ")
        .and_then(|s| s.split_once(" | "))
    {
        let (title, finding) = (title.trim(), finding.trim());
        if !title.is_empty() && !finding.is_empty() {
            return ("chart", title, finding);
        }
    }
    ("image", alt, "")
}

/// Only root paragraph images on their own lines. In particular a fenced
/// example, quoted prompt, text link or inline emoji is never a file request.
pub fn parse(text: &str) -> Vec<Preview> {
    if !text.contains("![") || text.len() > 512 * 1024 {
        return vec![];
    }
    let Ok(Node::Root(doc)) = markdown::to_mdast(text, &markdown::ParseOptions::gfm()) else {
        return vec![];
    };
    let mut previews = Vec::new();
    for block in doc.children {
        let Node::Paragraph(p) = block else { continue };
        for node in p.children {
            let Some(pos) = node.position() else { continue };
            if pos.start.line != pos.end.line || pos.start.column > 4 {
                continue;
            }
            let start = pos.start.offset;
            let end = pos.end.offset;
            if !text[..start]
                .rsplit('\n')
                .next()
                .unwrap_or_default()
                .trim()
                .is_empty()
                || !text[end..]
                    .split('\n')
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .is_empty()
            {
                continue;
            }
            let (image, link) = match &node {
                Node::Image(i) => (i, &i.url),
                Node::Link(l) => {
                    let [Node::Image(i)] = l.children.as_slice() else {
                        continue;
                    };
                    (i, &l.url)
                }
                _ => continue,
            };
            let decode = |s: &str| {
                rich_plan::decode_plan_destination(s.strip_prefix("sandbox:").unwrap_or(s))
                    .ok()
                    .filter(|s| !s.is_empty() && s.len() <= 4096 && !s.contains(char::is_control))
            };
            let (Some(path), Some(source)) = (decode(&image.url), decode(link)) else {
                continue;
            };
            previews.push(Preview {
                start,
                end,
                path,
                source,
                alt: image.alt.clone(),
            });
            if previews.len() == MAX_IMAGES {
                return previews;
            }
        }
    }
    previews
}

fn local(saved: &SavedSession, raw: &str) -> Result<PathBuf, String> {
    let root = Path::new(&saved.cwd);
    if !root.is_absolute()
        || raw.starts_with("//")
        || raw.starts_with(r"\\")
        || raw.contains("://")
        || raw.contains(':') && !(cfg!(windows) && raw.as_bytes().get(1) == Some(&b':'))
    {
        return Err("Only local files in this workspace can be previewed.".into());
    }
    Ok(root.join(raw))
}

/// This can touch the filesystem. Call off the UI thread.
pub fn source_path(saved: &SavedSession, preview: &Preview) -> Result<PathBuf, String> {
    let path = local(saved, &preview.source)?;
    crate::artifacts::validated_file(&path, &rich_plan::plan_roots(saved))
        .map_err(|_| "Source unavailable or outside the workspace.".into())
}

fn png(bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    bounded_png(bytes, EDGE)
}

pub(crate) fn bounded_png(bytes: Vec<u8>, max_edge: u32) -> Result<Vec<u8>, String> {
    let format = image::guess_format(&bytes).map_err(|_| "Invalid image.")?;
    if !matches!(
        format,
        image::ImageFormat::Png | image::ImageFormat::Jpeg | image::ImageFormat::WebP
    ) {
        return Err("Use a PNG, JPEG or WebP screenshot.".into());
    }
    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let mut image = reader.decode().map_err(|_| "Invalid or oversized image.")?;
    for edge in [max_edge.min(EDGE), 1440, 1024] {
        if image.width().max(image.height()) > edge {
            image = image.thumbnail(edge, edge);
        }
        let mut out = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(image.to_rgba8())
            .write_to(&mut out, image::ImageFormat::Png)
            .map_err(|_| "Cannot encode image.")?;
        if out.get_ref().len() <= MAX_PNG {
            return Ok(out.into_inner());
        }
    }
    Err("Preview exceeds the size limit.".into())
}

/// Scoped filenames and atomic first-writer-wins keep both clients on the
/// same revision, even if the original is replaced while a viewer is open.
fn capture(dir: &Path, saved: &SavedSession, index: usize, p: &Preview) -> Result<Vec<u8>, String> {
    let item = saved.items.get(index).ok_or("Reply unavailable.")?;
    let path = local(saved, &p.path)?;
    let id = visuals::digest(
        &serde_json::to_vec(&(
            &saved.key,
            &saved.cwd,
            index,
            &item["id"],
            &item["groveTurnId"],
            &p.path,
            &p.source,
        ))
        .map_err(|e| e.to_string())?,
    );
    if let Some(token) = p
        .path
        .strip_prefix("grove-capture-")
        .and_then(|s| s.strip_suffix(".png"))
        .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        let bytes = visuals::read_local(
            &dir.join(format!("{token}.preview.png")),
            &[dir.to_owned()],
            MAX_PNG,
        )
        .map_err(|_| "HTML screenshot unavailable.")?;
        if visuals::digest(&bytes) != token {
            return Err("Invalid HTML screenshot.".into());
        }
        return Ok(bytes);
    }
    let dest = dir.join(format!("{id}.preview.png"));
    let cached = || {
        visuals::read_local(&dest, &[dir.to_owned()], MAX_PNG)
            .map_err(|_| "Saved preview is unavailable.".to_owned())
    };
    if dest.exists() {
        return cached();
    }
    let roots = [PathBuf::from(&saved.cwd)];
    let allowed = crate::artifacts::validated_file(&path, &roots)
        .map_err(|_| "Image unavailable or outside the workspace.")?;
    if !allowed
        .extension()
        .and_then(|v| v.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "jpg" | "jpeg" | "png" | "webp"
            )
        })
    {
        return Err("Use a PNG, JPEG or WebP screenshot.".into());
    }
    let bytes = visuals::read_local(&allowed, &roots, MAX_INPUT)
        .map_err(|_| "Could not read image. Check permissions and size.")?;
    let bytes = png(bytes)?;
    fs_err::create_dir_all(dir).map_err(|_| "Cannot create preview storage.")?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|_| "Cannot save preview.")?;
    tmp.write_all(&bytes).map_err(|_| "Cannot write preview.")?;
    match tmp.persist_noclobber(&dest) {
        Ok(_) => Ok(bytes),
        Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => cached(),
        Err(_) => Err("Cannot save preview.".into()),
    }
}

/// Only an explicit preview_html request can retain its rendered screenshot.
/// Return a session-local reference, never a path to the private config tree.
pub(crate) fn html_capture(key: &str, encoded: &str) -> Result<String, String> {
    retain_html(&directory(key)?, encoded)
}

fn retain_html(dir: &Path, encoded: &str) -> Result<String, String> {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    if encoded.len() > MAX_INPUT * 2 {
        return Err("Capture too large".into());
    }
    let bytes = png(STANDARD.decode(encoded).map_err(|_| "Invalid screenshot")?)?;
    let token = visuals::digest(&bytes);
    fs_err::create_dir_all(dir).map_err(|e| e.to_string())?;
    crate::storage::write_atomic_private(&dir.join(format!("{token}.preview.png")), &bytes)
        .map_err(|e| e.to_string())?;
    Ok(format!("grove-capture-{token}.png"))
}

fn directory(key: &str) -> Result<PathBuf, String> {
    Ok(visuals::directory()?.join(visuals::digest(key.as_bytes())))
}

/// Remote callers must separately authenticate their Development grant.
/// Image reads (including native ones) are always scoped to the checkout.
pub fn load_checkout(
    saved: &SavedSession,
    index: usize,
    preview: &Preview,
) -> Result<Vec<u8>, String> {
    if saved.project.is_empty() || saved.projectless_workspace.is_some() {
        return Err("Preview requires a checkout.".into());
    }
    load(saved, index, preview)
}

/// Never authorize a path supplied by a remote caller from the path alone.
pub fn load(saved: &SavedSession, index: usize, preview: &Preview) -> Result<Vec<u8>, String> {
    let item = saved.items.get(index).ok_or("Reply unavailable.")?;
    if item["type"] != "agentMessage"
        || !parse(&crate::review_brief::display_text(
            item["text"].as_str().unwrap_or_default(),
        ))
        .iter()
        .any(|p| p.path == preview.path && p.source == preview.source && p.alt == preview.alt)
    {
        return Err("Preview is not part of this reply.".into());
    }
    capture(&directory(&saved.key)?, saved, index, preview)
}

// Warm even when the conversation is closed. Bound queued work and keep the
// provider and persistence threads free of decoding and storage latency.
pub(crate) fn capture_turn(saved: &SavedSession, range: std::ops::Range<usize>) {
    type Job = (SavedSession, std::ops::Range<usize>);
    static QUEUE: OnceLock<mpsc::SyncSender<Job>> = OnceLock::new();
    if !saved.items[range.clone()].iter().any(|i| {
        i["type"] == "agentMessage" && i["text"].as_str().is_some_and(|s| s.contains("!["))
    }) {
        return;
    }
    let tx = QUEUE.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel::<Job>(8);
        let _ = std::thread::Builder::new()
            .name("grove-preview".into())
            .spawn(move || {
                for (saved, range) in rx {
                    let Ok(dir) = directory(&saved.key) else {
                        continue;
                    };
                    for index in range {
                        let item = &saved.items[index];
                        if item["type"] == "agentMessage" {
                            for preview in parse(&crate::review_brief::display_text(
                                item["text"].as_str().unwrap_or_default(),
                            )) {
                                let _ = capture(&dir, &saved, index, &preview);
                            }
                        }
                    }
                }
            });
        tx
    });
    let _ = tx.try_send((saved.clone(), range));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::Provider;
    use serde_json::json;

    #[test]
    fn layout_hints_preserve_plain_captions_and_access_targets() {
        let rows =
            parse("![Chart · Load time | Down 12%](time.png)\n![Related · Details](details.png)");
        assert_eq!(rows.len(), 2);
        assert_eq!(layout(&rows[0].alt), ("chart", "Load time", "Down 12%"));
        assert_eq!(layout(&rows[1].alt), ("related", "Details", ""));
        assert_eq!(rows[1].source, "details.png");
        for alt in ["Chart · Load time", "Related ·", "Chart · A |", "A | B"] {
            assert_eq!(layout(alt), ("image", alt, ""));
        }
    }

    #[test]
    fn markup_preserves_unicode_ranges_links_and_literal_examples() {
        let text="Å 🎨\n![First](a%20b.png)\n[![Page 2](page.png)](notes.pdf)\n\nInline ![x](bad.png)\n\n```md\n![x](bad.png)\n```\n\n> ![x](bad.png)\n";
        let images = parse(text);
        assert_eq!(images.len(), 2);
        assert_eq!(images[0].source, "a b.png");
        assert_eq!(images[1].source, "notes.pdf");
        assert_eq!(
            &text[images[1].start..images[1].end],
            "[![Page 2](page.png)](notes.pdf)"
        );
        assert!(parse("ordinary [link](a.png)").is_empty());
    }

    #[test]
    fn same_path_keeps_per_reply_snapshots_for_both_providers() {
        for provider in [Provider::Codex, Provider::Claude] {
            let dir = tempfile::tempdir().unwrap();
            let cache = tempfile::tempdir().unwrap();
            let mut s = SavedSession::empty(
                "qa".into(),
                provider,
                "a".into(),
                dir.path().display().to_string(),
            );
            let text = "[![result](a.png)](a.html)";
            let preview = &parse(text)[0];
            let path = dir.path().join("a.png");
            let mut results = Vec::new();
            for i in 0..2 {
                s.items
                    .push(json!({"type":"agentMessage","id":i,"text":text}));
                assert!(capture(cache.path(), &s, i, preview).is_err());
                image::RgbImage::from_pixel(10, 10, image::Rgb([i as u8, 22, 45]))
                    .save(&path)
                    .unwrap();
                results.push(capture(cache.path(), &s, i, preview).unwrap());
                fs_err::remove_file(&path).unwrap();
            }
            assert_ne!(results[0], results[1]);
            assert_eq!(capture(cache.path(), &s, 0, preview).unwrap(), results[0]);
            assert!(source_path(&s, preview).is_err());
            fs_err::write(dir.path().join("a.html"), "updated").unwrap();
            assert!(source_path(&s, preview).is_ok());
            assert!(load(&s, 0, &parse("![fake](x.png)")[0]).is_err());
        }
    }

    #[test]
    fn html_capture_resolves_only_in_its_session_and_detects_corruption() {
        use base64::{engine::general_purpose::STANDARD, Engine as _};
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let mut encoded = Cursor::new(Vec::new());
        image::RgbImage::new(24, 12)
            .write_to(&mut encoded, image::ImageFormat::Png)
            .unwrap();
        let token = retain_html(root.path(), &STANDARD.encode(encoded.into_inner())).unwrap();
        let text = format!("[![Page]({token})](page.html)");
        let mut saved = SavedSession::empty(
            "qa".into(),
            Provider::Codex,
            "test".into(),
            root.path().display().to_string(),
        );
        saved.items.push(json!({"type":"agentMessage","text":text}));
        let preview = &parse(&text)[0];
        let bytes = capture(root.path(), &saved, 0, preview).unwrap();
        assert_eq!(image::load_from_memory(&bytes).unwrap().width(), 24);
        assert!(capture(other.path(), &saved, 0, preview).is_err());
        fs_err::write(
            root.path()
                .join(format!("{}.preview.png", visuals::digest(&bytes))),
            b"bad",
        )
        .unwrap();
        assert!(capture(root.path(), &saved, 0, preview).is_err());
    }

    #[test]
    fn refuses_unsafe_or_malformed_previews() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let mut s = SavedSession::empty(
            "test".into(),
            Provider::Claude,
            "".into(),
            root.path().display().to_string(),
        );
        s.items
            .push(json!({"type":"agentMessage","id":"a","text":"![test](bad.png)"}));
        image::RgbImage::new(1, 1)
            .save(outside.path().join("test.png"))
            .unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(
            outside.path().join("test.png"),
            root.path().join("escape.png"),
        )
        .unwrap();
        fs_err::write(root.path().join("bad.png"), "not a screenshot").unwrap();
        for path in [
            "https://example.org/a.png",
            "../x.png",
            "bad.png",
            "escape.png",
            "//host/a.png",
        ] {
            let p = &parse(&format!("![test]({path})"))[0];
            assert!(capture(outside.path(), &s, 0, p).is_err());
            assert!(load_checkout(&s, 0, p).is_err());
        }
    }
}
