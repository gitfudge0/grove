//! Offline documents rendered by Grove from validated workflow content.
use crate::visuals::{self, Input, Presentation, Reference};

pub(crate) const STYLE: &str = include_str!("../../../vendor/workflow-document/htmlplan.css");
pub(crate) const SCRIPT: &str = include_str!("../../../vendor/workflow-document/htmlplan.js");

/// Escape text for a text node or quoted HTML attribute.
pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// The caller owns section markup and must escape all provider-supplied values.
pub fn render(kind: &str, title: &str, introduction: &str, body_html: &str) -> String {
    render_with_meta(kind, title, introduction, body_html, &[])
}

/// Render document metadata using the same header contract as the skills examples.
pub fn render_with_meta(
    kind: &str,
    title: &str,
    introduction: &str,
    body_html: &str,
    meta: &[(&str, &str)],
) -> String {
    use std::fmt::Write as _;
    let mut metadata = String::new();
    if !meta.is_empty() {
        metadata.push_str("<dl class=\"document-meta\">");
        for (label, value) in meta {
            write!(
                metadata,
                "<div><dt>{}</dt><dd>{}</dd></div>",
                escape(label),
                escape(value)
            )
            .expect("writing to String succeeds");
        }
        metadata.push_str("</dl>");
    }
    let kind = escape(kind);
    let title = escape(title);
    let introduction = escape(introduction);
    format!(
        "<!doctype html><html lang=\"en\" data-grove-document-layout=\"shared\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>{title}</title><style>{STYLE}</style></head><body><header data-document-kind=\"{kind}\"><h1>{title}</h1><p class=\"dek\">{introduction}</p>{metadata}</header><main>{body_html}</main><script>{SCRIPT}</script></body></html>"
    )
}

/// Publish under the owning session. Identical retries resolve to one snapshot.
pub fn publish(
    session: &str,
    item: &str,
    revision: &str,
    title: &str,
    html: String,
) -> Result<Reference, String> {
    publish_in_series(session, item, revision, item, title, html)
}

/// Each generation has an immutable publication ID. The visual ID groups
/// revisions of the same workflow for the conversation's artifact catalog.
pub fn publish_in_series(
    session: &str,
    item: &str,
    revision: &str,
    series: &str,
    title: &str,
    html: String,
) -> Result<Reference, String> {
    let root = visuals::directory()?;
    if let Some(reference) = visuals::existing_publication(&root, session, item, revision, true)? {
        return Ok(reference);
    }
    let input = Input {
        request_id: None,
        html: None,
        path: None,
        title: title.to_owned(),
        visual_id: None,
        width: None,
        height: None,
        presentation: Some(Presentation::Document),
        preview_region: None,
    };
    match visuals::publish_document(&root, (session, item, revision), &input, html, series) {
        Ok(reference) => Ok(reference),
        Err(error) => {
            visuals::existing_publication(&root, session, item, revision, true)?.ok_or(error)
        }
    }
}
