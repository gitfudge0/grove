//! Historical sessions could deliver complete HTML documents in Markdown fences.
use super::{Inventory, Target};
use markdown::mdast::Node;
pub fn closed_fence(source: &str) -> bool {
    let mut lines = source.lines();
    let Some(open) = lines.next().map(str::trim_start) else {
        return false;
    };
    let Some(marker @ ('`' | '~')) = open.chars().next() else {
        return false;
    };
    let length = open.chars().take_while(|ch| *ch == marker).count();
    length >= 3
        && lines.last().is_some_and(|line| {
            let close = line.trim();
            close.len() >= length && close.chars().all(|ch| ch == marker)
        })
}

/// Agents often lead with the report marker, so a BOM and comments may precede
/// the doctype.
pub fn complete_document(source: &str) -> bool {
    let lower = source.to_ascii_lowercase();
    let mut start = lower.trim_start_matches('\u{feff}').trim_start();
    while let Some(rest) = start.strip_prefix("<!--") {
        let Some(end) = rest.find("-->") else {
            return false;
        };
        start = rest[end + 3..].trim_start();
    }
    source.len() <= crate::visuals::DOCUMENT_LIMIT
        && (start.starts_with("<!doctype html") || start.starts_with("<html"))
        && lower.contains("</html>")
}

pub(super) fn collect(out: &mut Inventory<'_>) {
    let saved = out.saved;
    if saved.html_policy != crate::visuals::HtmlPolicy::Legacy {
        return;
    }
    for (index, item) in saved
        .items
        .iter()
        .enumerate()
        .filter(|(_, item)| item["type"] == "agentMessage")
    {
        let Some(message) = item["text"].as_str() else {
            continue;
        };
        if !message.to_ascii_lowercase().contains("</html>") {
            continue;
        }
        let Ok(doc) = markdown::to_mdast(message, &markdown::ParseOptions::gfm()) else {
            continue;
        };
        let mut stack = vec![&doc];
        while let Some(node) = stack.pop() {
            if let Some(children) = node.children() {
                stack.extend(children.iter().rev());
            }
            let Node::Code(code) = node else {
                continue;
            };
            if !code
                .lang
                .as_deref()
                .is_none_or(|l| l.is_empty() || l.eq_ignore_ascii_case("html"))
                || !complete_document(&code.value)
            {
                continue;
            }
            let Some(pos) = code.position.as_ref() else {
                continue;
            };
            if !message
                .get(pos.start.offset..pos.end.offset)
                .is_some_and(closed_fence)
            {
                continue;
            }
            let id = item["id"]
                .as_str()
                .map_or_else(|| format!("message-{index}"), str::to_owned);
            let revision = super::legacy_reports::fence_revision(pos.start.offset);
            if saved
                .visuals
                .iter()
                .any(|r| r.item_id == id && r.turn_id == revision)
            {
                continue;
            }
            let (title, text) = super::documents::html_identity(&code.value);
            out.insert(
                format!("inline:{index}:{}", pos.start.offset),
                title.unwrap_or_else(|| "HTML document".into()),
                "HTML",
                item["groveReceivedAt"].as_u64().unwrap_or(0),
                text,
                Target::HistoricalReport {
                    item: id,
                    revision,
                    html: code.value.clone().into(),
                },
            );
        }
    }
}
