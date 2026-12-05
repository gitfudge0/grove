//! Upgrade historical documents to immutable report artifacts, retaining original messages.
use crate::provider::SavedSession;
use crate::visuals::{self, HtmlPolicy, Input, Presentation, Reference};
use markdown::mdast::Node;
use std::path::{Path, PathBuf};

const PREFIX: &str = "legacy-report-";
pub fn fence_revision(offset: usize) -> String {
    format!("{PREFIX}fence-{offset}")
}
pub fn link_revision(target: &str) -> String {
    format!("{PREFIX}link-{}", visuals::digest(target.as_bytes()))
}
pub fn is_link(reference: &Reference) -> bool {
    reference.turn_id.starts_with("legacy-report-link-")
}
pub fn is_report(reference: &Reference) -> bool {
    reference.turn_id.starts_with(PREFIX)
}

enum Source<'a> {
    Inline(&'a str),
    File(&'a str),
}

fn local_path(cwd: &Path, source: &str) -> Option<PathBuf> {
    if source.starts_with("//") {
        return None;
    }
    let url = url::Url::from_directory_path(cwd)
        .ok()?
        .join(source.strip_prefix("sandbox:").unwrap_or(source))
        .ok()?;
    if url.scheme() != "file" || url.host_str().is_some_and(|h| h != "localhost") {
        return None;
    }
    let path = url.to_file_path().ok()?;
    let extension = path.extension()?.to_str()?;
    if !extension.eq_ignore_ascii_case("html") && !extension.eq_ignore_ascii_case("htm") {
        return None;
    }
    Some(path)
}

fn convert(
    root: &Path,
    session: &str,
    cwd: &Path,
    item: &str,
    revision: &str,
    source: Source<'_>,
    roots: &[PathBuf],
) -> Result<Option<Reference>, String> {
    if let Some(reference) = visuals::existing_publication(root, session, item, revision, false)? {
        return Ok(Some(reference));
    }
    let html = match source {
        Source::Inline(text) => text.to_owned(),
        Source::File(target) => {
            let Some(path) = local_path(cwd, target) else {
                return Ok(None);
            };
            let raw = visuals::read_local(&path, roots, visuals::DOCUMENT_LIMIT)?;
            let source = String::from_utf8(raw).map_err(|_| "Historical HTML must be UTF-8")?;
            if !source.contains("<!-- grove:integrated-report -->") {
                return Ok(None);
            }
            source
        }
    };
    let (title, _) = super::documents::html_identity(&html);
    let title = title
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| "Historical report".into());
    // Remove the compatibility marker from the new document. Preserve the original transcript bytes.
    let source = html.replace("<!-- grove:integrated-report -->", "");
    let input = Input {
        html: Some(source),
        path: None,
        title,
        request_id: None,
        visual_id: None,
        width: None,
        height: None,
        presentation: Some(Presentation::Document),
        preview_region: None,
    };
    let html = visuals::prepare(&input, cwd, roots, false)?;
    match visuals::publish(root, session, item, revision, &input, html) {
        Ok(reference) => Ok(Some(reference)),
        Err(error) => visuals::existing_publication(root, session, item, revision, false)?
            .map(Some)
            .ok_or(error),
    }
}

pub(super) fn publish_fence(
    session: &str,
    item: &str,
    revision: &str,
    html: &str,
) -> Result<Reference, String> {
    convert(
        &visuals::directory()?,
        session,
        Path::new("."),
        item,
        revision,
        Source::Inline(html),
        &[],
    )?
    .ok_or_else(|| "Missing historical report".into())
}

pub(crate) fn migrate(saved: &mut SavedSession) {
    if saved.html_policy != HtmlPolicy::Legacy {
        return;
    }
    let Ok(root) = visuals::directory() else {
        return;
    };
    migrate_in(saved, &root);
}

fn migrate_in(saved: &mut SavedSession, root: &Path) {
    let roots = crate::rich_plan::plan_roots(saved);
    for index in 0..saved.items.len() {
        let item = &saved.items[index];
        if item["type"] != "agentMessage" {
            continue;
        }
        let Some(text) = item["text"].as_str() else {
            continue;
        };
        let lower = text.to_ascii_lowercase();
        if !lower.contains("</html>") && !lower.contains(".htm") {
            continue;
        }
        let Ok(doc) = markdown::to_mdast(text, &markdown::ParseOptions::gfm()) else {
            continue;
        };
        let id = item["id"]
            .as_str()
            .map_or_else(|| format!("message-{index}"), str::to_owned);
        let mut stack = vec![&doc];
        let mut errors = Vec::new();
        while let Some(node) = stack.pop() {
            if let Some(children) = node.children() {
                stack.extend(children.iter().rev());
            }
            let (revision, source) = match node {
                Node::Code(code)
                    if code
                        .lang
                        .as_deref()
                        .is_none_or(|l| l.eq_ignore_ascii_case("html") || l.is_empty())
                        && super::legacy::complete_document(&code.value) =>
                {
                    let Some(pos) = &code.position else {
                        continue;
                    };
                    if !text
                        .get(pos.start.offset..pos.end.offset)
                        .is_some_and(super::legacy::closed_fence)
                    {
                        continue;
                    }
                    (
                        fence_revision(pos.start.offset),
                        Source::Inline(&code.value),
                    )
                }
                Node::Link(link) if local_path(Path::new(&saved.cwd), &link.url).is_some() => {
                    (link_revision(&link.url), Source::File(&link.url))
                }
                _ => continue,
            };
            if saved
                .visuals
                .iter()
                .any(|r| r.item_id == id && r.turn_id == revision)
            {
                continue;
            }
            match convert(
                root,
                &saved.key,
                Path::new(&saved.cwd),
                &id,
                &revision,
                source,
                &roots,
            ) {
                Ok(Some(reference)) => saved.visuals.push(reference),
                Ok(None) => {}
                Err(error) => {
                    errors.push(format!("Couldn’t convert the historical report: {error}"))
                }
            }
        }
        if !errors.is_empty() {
            saved.items[index]["groveReportConversionErrors"] = serde_json::json!(errors);
        } else if saved.items[index]
            .get("groveReportConversionErrors")
            .is_some()
        {
            saved.items[index]
                .as_object_mut()
                .unwrap()
                .remove("groveReportConversionErrors");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn historical_fences_and_links_reopen_after_source_removal() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("visuals");
        let mut saved = SavedSession::empty(
            "owner".into(),
            crate::provider::Provider::Codex,
            "QA".into(),
            dir.path().display().to_string(),
        );
        saved.html_policy = HtmlPolicy::Legacy;
        let html = "<!doctype html><html><head><title>Snapshot</title></head><body><!-- grove:integrated-report --><h1>Snapshot</h1></body></html>";
        let source = dir.path().join("report.html");
        fs_err::write(&source, html).unwrap();
        let text = format!("Report\n\n```html\n{html}\n```\n\n[Report](report.html)");
        saved
            .items
            .push(json!({"id":"message","type":"agentMessage","text":text}));
        migrate_in(&mut saved, &root);
        assert_eq!(saved.visuals.len(), 2);
        let originals = saved.visuals.clone();
        assert!(originals
            .iter()
            .all(|r| r.title == "Snapshot" && r.item_id == "message"));
        fs_err::remove_file(source).unwrap();
        saved.visuals.clear(); // interrupted session save after successful publication
        migrate_in(&mut saved, &root);
        assert_eq!(saved.visuals, originals);
        assert_eq!(saved.items[0]["text"], text);
        assert!(saved.items[0]["groveReportConversionErrors"].is_null());
        migrate_in(&mut saved, &root);
        assert_eq!(saved.visuals, originals);
    }

    #[test]
    fn failed_conversion_retains_source_and_recovers_on_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("visuals");
        let mut saved = SavedSession::empty(
            "owner".into(),
            crate::provider::Provider::Claude,
            "QA".into(),
            dir.path().display().to_string(),
        );
        saved.html_policy = HtmlPolicy::Legacy;
        let text = "[Report](missing.html)";
        saved
            .items
            .push(json!({"id":"message","type":"agentMessage","text":text}));
        migrate_in(&mut saved, &root);
        assert!(saved.visuals.is_empty());
        assert_eq!(saved.items[0]["text"], text);
        assert_eq!(
            saved.items[0]["groveReportConversionErrors"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        fs_err::write(dir.path().join("missing.html"),"<!doctype html><html><!-- grove:integrated-report --><body>Recovered report</body></html>").unwrap();
        migrate_in(&mut saved, &root);
        assert_eq!(saved.visuals.len(), 1);
        assert!(saved.items[0]["groveReportConversionErrors"].is_null());
    }
}
