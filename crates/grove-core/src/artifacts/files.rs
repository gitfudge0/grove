//! Only explicit, labeled deliverables are file artifacts. Ordinary citations stay in the transcript.
use super::{documents::readable_html, modified, FileOpening, Inventory, Target};
use markdown::mdast::Node;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

pub(super) fn format(path: &Path) -> Option<(&'static str, FileOpening)> {
    Some(
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "html" | "htm" => ("HTML", FileOpening::Browser),
            "pdf" => ("PDF", FileOpening::External),
            "md" | "markdown" => ("Markdown", FileOpening::Preview),
            "txt" => ("Text", FileOpening::Preview),
            "csv" | "tsv" => ("Spreadsheet", FileOpening::Preview),
            "xlsx" | "ods" => ("Spreadsheet", FileOpening::External),
            "docx" | "odt" => ("Document", FileOpening::External),
            "pptx" | "odp" => ("Presentation", FileOpening::External),
            "png" | "jpg" | "jpeg" | "gif" | "webp" => ("Image", FileOpening::Preview),
            _ => return None,
        },
    )
}

pub(super) fn validated_file(path: &Path, roots: &[PathBuf]) -> Result<PathBuf, String> {
    let raw = path.to_str().ok_or("Invalid artifact path")?;
    if raw.starts_with("//") || raw.starts_with(r"\\") {
        return Err("Artifact requires a local file".into());
    }
    let absolute = crate::rich_plan::safe_path(Path::new(""), raw, roots)?;
    if format(&absolute).is_none() {
        return Err("Unsupported artifact file type".into());
    }
    Ok(absolute)
}

fn deliverable(brief: &str) -> Option<(String, String)> {
    if !brief.contains("Deliverable:") {
        return None;
    }
    let doc = markdown::to_mdast(brief, &markdown::ParseOptions::gfm()).ok()?;
    let paragraphs = doc
        .children()?
        .iter()
        .filter_map(|node| match node {
            Node::Paragraph(p) => p.position.as_ref(),
            _ => None,
        })
        .flat_map(|p| p.start.line..=p.end.line)
        .collect::<std::collections::HashSet<_>>();
    let mut fields = brief
        .lines()
        .enumerate()
        .filter(|(n, _)| paragraphs.contains(&(n + 1)))
        .filter_map(|(_, line)| line.trim().strip_prefix("Deliverable:"));
    let value = fields.next()?.trim();
    if fields.next().is_some() || !value.starts_with('[') {
        return None;
    }
    let root = markdown::to_mdast(value, &markdown::ParseOptions::gfm()).ok()?;
    let [Node::Paragraph(p)] = root.children()?.as_slice() else {
        return None;
    };
    let [Node::Link(link)] = p.children.as_slice() else {
        return None;
    };
    let title = link
        .children
        .iter()
        .map(ToString::to_string)
        .collect::<String>();
    if title.trim().is_empty() {
        return None;
    }
    Some((title, link.url.clone()))
}

fn link_key(message: &str, url: &str) -> String {
    crate::visuals::digest(format!("{message}\0{url}").as_bytes())
}

/// Cache standalone link ranges per immutable transcript item. Matching against
/// the inventory can change asynchronously without parsing Markdown every frame.
#[derive(Default, Debug, Clone)]
pub struct DeliveryLinks(Vec<(std::ops::Range<usize>, String)>);
impl DeliveryLinks {
    pub fn parse(text: &str, message: &str) -> Self {
        let Ok(root) = markdown::to_mdast(text, &markdown::ParseOptions::gfm()) else {
            return Self::default();
        };
        Self(
            root.children()
                .into_iter()
                .flatten()
                .rev()
                .filter_map(|node| {
                    let Node::Paragraph(p) = node else {
                        return None;
                    };
                    let [Node::Link(link)] = p.children.as_slice() else {
                        return None;
                    };
                    let pos = p.position.as_ref()?;
                    Some((
                        pos.start.offset..pos.end.offset,
                        link_key(message, &link.url),
                    ))
                })
                .collect(),
        )
    }
    pub fn filtered(&self, text: &str, matches: impl Fn(&str) -> bool) -> Option<String> {
        let mut result = None;
        for (range, key) in &self.0 {
            if matches(key) {
                result
                    .get_or_insert_with(|| text.to_owned())
                    .replace_range(range.clone(), "");
            }
        }
        result.map(|s| s.trim_matches(['\r', '\n']).to_owned())
    }
}

// An inline publication stores the serialized DOM plus Grove's document
// layout and viewport script. Compare the same representation without
// granting any host reads to the linked file or following its resources.
fn prepared_digest(source: &[u8], mode: &crate::visuals::PresentationOptions) -> Option<String> {
    use crate::visuals::{self, Input};
    let html = std::str::from_utf8(source).ok()?;
    let input = Input {
        request_id: None,
        handoff: None,
        html: Some(html.to_owned()),
        path: None,
        title: "Artifact".into(),
        visual_id: None,
        width: None,
        height: None,
        presentation: Some(mode.mode),
        preview_region: mode.preview_region,
    };
    let prepared = visuals::prepare(&input, Path::new(""), &[], false).ok()?;
    Some(visuals::digest(prepared.as_bytes()))
}

pub(super) fn collect(out: &mut Inventory<'_>) {
    let saved = out.saved;
    let roots = Arc::new(crate::rich_plan::plan_roots(saved));
    let published_items: std::collections::HashSet<_> =
        saved.visuals.iter().map(|r| r.item_id.as_str()).collect();
    let published_paths: std::collections::HashMap<_, _> = saved
        .items
        .iter()
        .filter(|item| {
            matches!(
                item["tool"].as_str(),
                Some("render_html" | "mcp__grove_visuals__render_html")
            ) && item["id"]
                .as_str()
                .is_some_and(|id| published_items.contains(id))
        })
        .filter_map(|item| {
            let path = item["arguments"]["path"].as_str()?;
            Some((
                validated_file(&Path::new(&saved.cwd).join(path), &roots).ok()?,
                item["id"].as_str()?,
            ))
        })
        .collect();
    for item in saved
        .items
        .iter()
        .filter(|item| item["type"] == "agentMessage" && item["phase"] != "commentary")
    {
        let text = item["text"].as_str().unwrap_or_default();
        let Some((title, url)) = crate::review_brief::extract(text).and_then(deliverable) else {
            continue;
        };
        if item["id"].as_str().is_some_and(|id| {
            saved
                .visuals
                .iter()
                .any(|r| r.item_id == id && r.turn_id == super::legacy_reports::link_revision(&url))
        }) {
            continue;
        }
        let raw = if url.starts_with("file:") {
            let Ok(url) = url::Url::parse(&url) else {
                continue;
            };
            if url.host_str().is_some_and(|h| h != "localhost") {
                continue;
            }
            let Ok(path) = url.to_file_path() else {
                continue;
            };
            path
        } else {
            Path::new(&saved.cwd).join(&url)
        };
        let Ok(path) = validated_file(&raw, &roots) else {
            continue;
        };
        let Some((kind, _)) = format(&path) else {
            continue;
        };
        let html = (kind == "HTML" && (!published_items.is_empty() || out.search_content))
            .then(|| crate::visuals::read_local(&path, &roots, crate::visuals::DOCUMENT_LIMIT).ok())
            .flatten();
        // File writers often append a final line ending to inline HTML.
        let source = html.as_deref().filter(|b| !b.is_empty());
        let digest = source.map(crate::visuals::digest);
        let trimmed = source.and_then(|bytes| {
            bytes
                .strip_suffix(b"\r\n")
                .or_else(|| bytes.strip_suffix(b"\n"))
        });
        let without_eol = trimmed.map(crate::visuals::digest);
        let mut prepared = std::collections::HashMap::new();
        if let Some(publication) = saved.visuals.iter().rev().find(|r| {
            published_paths.get(&path).copied() == Some(r.item_id.as_str())
                || digest.as_ref() == Some(&r.source_digest)
                || without_eol.as_ref() == Some(&r.source_digest)
                || [source, trimmed].into_iter().flatten().any(|bytes| {
                    let mode = &r.presentation;
                    let key = (
                        mode.mode == crate::visuals::Presentation::Document,
                        mode.preview_region,
                        bytes.len(),
                    );
                    prepared
                        .entry(key)
                        .or_insert_with(|| prepared_digest(bytes, mode))
                        .as_ref()
                        == Some(&r.source_digest)
                })
        }) {
            if let Some(row) = out
                .rows
                .get_mut(&format!("visual:{}", publication.publication_id))
            {
                if let Some(id) = item["id"].as_str() {
                    row.delivery_links.push(link_key(id, &url));
                }
                continue;
            }
        }
        let content = if out.search_content
            && (matches!(kind, "HTML" | "Markdown" | "Text")
                || matches!(
                    path.extension().and_then(|e| e.to_str()),
                    Some("csv" | "tsv")
                )) {
            (if kind == "HTML" {
                html
            } else {
                crate::visuals::read_local(&path, &roots, crate::visuals::DOCUMENT_LIMIT).ok()
            })
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .map_or_default(|text| {
                if kind == "HTML" {
                    readable_html(&text)
                } else {
                    text
                }
            })
        } else {
            String::new()
        };
        let id = format!("file:{}", path.display());
        out.insert(
            id,
            title,
            kind,
            modified(&path),
            content,
            Target::File {
                item: item["id"].as_str().map(str::to_owned),
                path,
                roots: roots.clone(),
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_one_explicit_labeled_link_outside_code_qualifies() {
        assert_eq!(
            deliverable("Done\nDeliverable: [My PDF](<a b.pdf>)"),
            Some(("My PDF".into(), "a b.pdf".into()))
        );
        for brief in [
            "Look at [File](a.pdf)",
            "```\nDeliverable: [File](a.pdf)\n```",
            "Deliverable: [A](a.pdf) [B](b.pdf)",
            "Deliverable: [A](a.pdf)\nDeliverable: [B](b.pdf)",
        ] {
            assert!(deliverable(brief).is_none(), "{brief}");
        }
    }
}
