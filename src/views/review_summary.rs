//! Compact completion prose and independently actionable artifacts, shared by providers.
use markdown::mdast::Node;
use std::{collections::HashMap, path::Path};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct ReviewSummary {
    pub text: String,
    pub links: Vec<ReviewLink>,
    verification: Option<String>,
    deliverable: Option<ReviewLink>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ReviewLink {
    pub label: String,
    pub url: String,
}
fn bounded(text: &str, limit: usize) -> String {
    let plain = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if plain.chars().count() <= limit {
        return plain;
    }
    let prefix: String = plain.chars().take(limit - 1).collect();
    let end = prefix.rfind(' ').unwrap_or(prefix.len());
    format!("{}…", prefix[..end].trim_end())
}
fn prose(node: &Node, include_links: bool) -> String {
    match node {
        Node::Text(text) => text.value.clone(),
        Node::InlineCode(code) => code.value.clone(),
        Node::Break(_) => " ".into(),
        Node::Link(_) | Node::LinkReference(_) if !include_links => String::new(),
        Node::Image(_) | Node::ImageReference(_) | Node::Html(_) | Node::Code(_) => String::new(),
        _ => node.children().map_or_default(|children| {
            children
                .iter()
                .map(|child| prose(child, include_links))
                .collect()
        }),
    }
}
fn destination(target: &str, cwd: &Path) -> Option<String> {
    use gpui::http_client::Url;
    let target = super::file_browser::local_link_destination(target)?;
    if target.starts_with("//") || target.starts_with('#') {
        return None;
    }
    let url = if target.starts_with('/') {
        Url::parse(&format!("file://{target}")).ok()?
    } else if let Ok(url) = Url::parse(target) {
        url
    } else {
        Url::from_directory_path(cwd).ok()?.join(target).ok()?
    };
    match url.scheme() {
        "http" | "https" | "mailto" => Some(url.to_string()),
        "file" => {
            let path = url.to_file_path().ok()?;
            let extension = path.extension()?.to_str()?.to_ascii_lowercase();
            // Source files and editor line references are not external artifacts.
            // Keep the shelf limited to documents browsers or desktop viewers open.
            (matches!(
                extension.as_str(),
                "html"
                    | "htm"
                    | "pdf"
                    | "txt"
                    | "md"
                    | "csv"
                    | "rtf"
                    | "doc"
                    | "docx"
                    | "odt"
                    | "xls"
                    | "xlsx"
                    | "ods"
                    | "ppt"
                    | "pptx"
                    | "odp"
                    | "png"
                    | "jpg"
                    | "jpeg"
                    | "gif"
                    | "webp"
                    | "svg"
                    | "bmp"
                    | "tif"
                    | "tiff"
                    | "mp3"
                    | "wav"
                    | "ogg"
                    | "flac"
                    | "m4a"
                    | "mp4"
                    | "webm"
                    | "mov"
                    | "m4v"
            ) && path.is_file())
            .then(|| url.to_string())
        }
        _ => None,
    }
}
impl ReviewSummary {
    pub fn parse(source: &str, cwd: &Path) -> Self {
        Self::parse_bounded(source, cwd, 240)
    }

    fn from_brief(source: &str, cwd: &Path) -> Self {
        if !source
            .lines()
            .map(str::trim)
            .any(|line| line.starts_with("Verification:") || line.starts_with("Deliverable:"))
        {
            return Self::parse_bounded(source, cwd, usize::MAX);
        }
        let Ok(root) = markdown::to_mdast(source, &markdown::ParseOptions::gfm()) else {
            return Self::default();
        };
        let fields: std::collections::HashSet<_> = root
            .children()
            .into_iter()
            .flatten()
            .filter_map(|node| match node {
                Node::Paragraph(paragraph) => paragraph.position.as_ref(),
                _ => None,
            })
            .flat_map(|position| position.start.line..=position.end.line)
            .collect();
        let mut outcome = Vec::new();
        let mut verification = Vec::new();
        let mut deliverables = Vec::new();
        for (index, line) in source.lines().enumerate() {
            if !fields.contains(&(index + 1)) {
                outcome.push(line);
                continue;
            }
            if let Some(value) = line.trim().strip_prefix("Verification:") {
                let value = value.trim();
                if !value.is_empty() {
                    verification.push(value);
                }
            } else if let Some(value) = line.trim().strip_prefix("Deliverable:") {
                deliverables.push(value.trim());
            } else {
                outcome.push(line);
            }
        }
        let mut summary = Self::parse_bounded(&outcome.join("\n"), cwd, usize::MAX);
        summary.links = Self::parse(source, cwd).links;
        if !verification.is_empty() {
            summary.verification = Some(verification.join(" "));
        }
        if let [value] = deliverables.as_slice() {
            let root = markdown::to_mdast(value, &markdown::ParseOptions::gfm()).ok();
            let labeled_link = root
                .as_ref()
                .and_then(Node::children)
                .is_some_and(|nodes| {
                    matches!(nodes.as_slice(), [Node::Paragraph(p)] if matches!(p.children.as_slice(), [Node::Link(_)]))
                });
            if labeled_link && value.starts_with('[') {
                summary.deliverable = Self::parse(value, cwd).links.into_iter().next();
            }
        }
        summary
    }

    pub(super) fn session_text(&self) -> String {
        match &self.verification {
            Some(verification) if self.text.is_empty() => verification.clone(),
            Some(verification) => format!("{} {}", self.text, verification),
            None => self.text.clone(),
        }
    }
    fn parse_bounded(source: &str, cwd: &Path, limit: usize) -> Self {
        fn definitions_in(node: &Node, out: &mut HashMap<String, String>) {
            if let Node::Definition(def) = node {
                out.entry(def.identifier.clone())
                    .or_insert_with(|| def.url.clone());
            }
            if let Some(children) = node.children() {
                for child in children {
                    definitions_in(child, out);
                }
            }
        }
        fn visit(
            node: &Node,
            cwd: &Path,
            definitions: &HashMap<String, String>,
            out: &mut ReviewSummary,
            limit: usize,
        ) {
            if let Node::Paragraph(_) = node {
                if out.text.is_empty() && prose(node, false).chars().any(char::is_alphanumeric) {
                    out.text = bounded(&prose(node, true), limit);
                }
            }
            let target = match node {
                Node::Link(link) => Some(link.url.as_str()),
                Node::LinkReference(link) => definitions.get(&link.identifier).map(String::as_str),
                _ => None,
            };
            if let Some(url) = target.and_then(|target| destination(target, cwd)) {
                let label = bounded(&prose(node, true), 80);
                if !label.is_empty() && !out.links.iter().any(|link| link.url == url) {
                    out.links.push(ReviewLink { label, url });
                }
            }
            // Fenced examples and HTML are never executable artifact links.
            if let Some(children) = node.children() {
                for child in children {
                    visit(child, cwd, definitions, out, limit);
                }
            }
        }
        let Ok(root) = markdown::to_mdast(source, &markdown::ParseOptions::gfm()) else {
            return Self::default();
        };
        let mut definitions = HashMap::new();
        definitions_in(&root, &mut definitions);
        let mut result = Self::default();
        visit(&root, cwd, &definitions, &mut result, limit);
        result
    }
    pub fn from_snapshot(state: &grove_core::codex::Snapshot) -> Option<Self> {
        state.review_completion()?;
        let receipt = state.saved.session_review.pending.as_ref()?;
        let period = state.saved.work_periods.get(receipt.period)?;
        let items = state.saved.items.get(
            state
                .saved
                .session_review
                .reviewed_through
                .min(period.start_item)..period.end_item?,
        )?;
        if !state.saved.session_review.summary.is_empty() {
            let mut summary = Self::from_brief(
                &state.saved.session_review.summary,
                Path::new(&state.saved.cwd),
            );
            // Keep artifacts from all unreviewed responses, independently of the brief.
            for item in items
                .iter()
                .filter(|item| item["type"] == "agentMessage" && item["phase"] != "commentary")
            {
                for link in Self::parse(
                    &grove_core::codex::item_text(item),
                    Path::new(&state.saved.cwd),
                )
                .links
                {
                    if !summary
                        .links
                        .iter()
                        .any(|existing| existing.url == link.url)
                    {
                        summary.links.push(link);
                    }
                }
            }
            return Some(summary);
        }
        let text = items.iter().rev().find(|item| {
            item["type"] == "agentMessage"
                && item["phase"] != "commentary"
                && !grove_core::codex::item_text(item).trim().is_empty()
        })?;
        let summary = Self::parse_bounded(
            &grove_core::codex::item_text(text),
            Path::new(&state.saved.cwd),
            usize::MAX,
        );
        (!summary.text.is_empty() || !summary.links.is_empty()).then_some(summary)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn artifacts() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for name in ["mock.html", "mock file.html", "notes.md"] {
            fs_err::write(dir.path().join(name), "fixture").unwrap();
        }
        dir
    }
    #[test]
    fn review_summary_separates_multiple_artifacts_from_concise_prose() {
        let dir = artifacts();
        let source = "[View mock](</tmp/Long path/mock.html>)\n\n**Added review summaries.**\nThey stay visible with tasks collapsed.\n\n[Design notes](notes.md#checks) · [Website](https://example.com)\n\n[Duplicate](notes.md#checks)\n\n[Unsafe](javascript:alert)\n\n```md\n[Example](https://ignored.example)\n```".replace("/tmp/Long path/mock.html", &dir.path().join("mock.html").to_string_lossy());
        let summary = ReviewSummary::parse(&source, dir.path());
        assert_eq!(
            summary.text,
            "Added review summaries. They stay visible with tasks collapsed."
        );
        assert_eq!(
            summary.links,
            vec![
                ReviewLink {
                    label: "View mock".into(),
                    url: gpui::http_client::Url::from_file_path(dir.path().join("mock.html"))
                        .unwrap()
                        .to_string()
                },
                ReviewLink {
                    label: "Design notes".into(),
                    url: format!(
                        "{}#checks",
                        gpui::http_client::Url::from_file_path(dir.path().join("notes.md"))
                            .unwrap()
                    )
                },
                ReviewLink {
                    label: "Website".into(),
                    url: "https://example.com/".into()
                },
            ]
        );
    }
    #[test]
    fn review_summary_handles_link_only_responses_references_and_unicode() {
        let dir = artifacts();
        let summary = ReviewSummary::parse(
            "[View **mock**][artifact]\n\n[artifact]: mock.html",
            dir.path(),
        );
        assert_eq!(summary.text, "");
        assert_eq!(summary.links[0].label, "View mock");
        assert_eq!(
            summary.links[0].url,
            gpui::http_client::Url::from_file_path(dir.path().join("mock.html"))
                .unwrap()
                .to_string()
        );
        let summary = ReviewSummary::parse(&"界 ".repeat(300), Path::new("/checkout"));
        assert!(summary.text.chars().count() <= 240);
        assert!(summary.text.ends_with('…'));
        assert_eq!(
            ReviewSummary::parse("", Path::new("/checkout")),
            ReviewSummary::default()
        );
    }
    #[test]
    fn review_links_only_include_openable_artifacts_for_codex_and_claude() {
        let dir = artifacts();
        for name in [
            "install.sh",
            "ci.yml",
            "main.rs",
            "mock.html:250",
            "image.PNG",
            "report.pdf",
            "output notes.md",
        ] {
            fs_err::write(dir.path().join(name), "fixture").unwrap();
        }
        fs_err::create_dir(dir.path().join("directory.html")).unwrap();
        let sandbox =
            gpui::http_client::Url::from_file_path(dir.path().join("output notes.md")).unwrap();
        let summary = ReviewSummary::parse(
            &format!("Done. [script](install.sh) [workflow](ci.yml) [source](main.rs) [line](mock.html:250) [missing](missing.pdf) [dir](directory.html) [image](image.PNG) [pdf](report.pdf) [html](mock.html#review) [notes](sandbox:{}) [web](https://example.com) [mail](mailto:test@example.com) [unsafe](javascript:alert) [anchor](#review)", sandbox.path()),
            dir.path(),
        );
        assert_eq!(
            summary
                .links
                .iter()
                .map(|link| link.label.as_str())
                .collect::<Vec<_>>(),
            ["image", "pdf", "html", "notes", "web", "mail"]
        );
        assert_eq!(summary.links[3].url, sandbox.as_str());
    }
}
#[test]
fn only_a_single_labeled_deliverable_is_promoted() {
    let dir = tempfile::tempdir().unwrap();
    fs_err::write(dir.path().join("demo.mp4"), "").unwrap();
    let brief = ReviewSummary::from_brief(
        "Recorded a demo.\nVerification: macOS playback is untested.\nDeliverable: [Open demo](demo.mp4)",
        dir.path(),
    );
    assert_eq!(brief.text, "Recorded a demo.");
    assert_eq!(
        brief.verification.as_deref(),
        Some("macOS playback is untested.")
    );
    assert_eq!(brief.deliverable.unwrap().label, "Open demo");
    for ambiguous in [
        "Deliverable: [Demo](demo.mp4) [Notes](https://example.com/notes)",
        "Deliverable: [Demo](demo.mp4)\nDeliverable: [Demo](demo.mp4)",
        "Deliverable: [Demo](missing.mp4)",
        "Deliverable: https://example.com/demo",
        "Example:\n\n```\nDeliverable: [Demo](demo.mp4)\n```",
    ] {
        assert!(ReviewSummary::from_brief(ambiguous, dir.path())
            .deliverable
            .is_none());
    }
}
