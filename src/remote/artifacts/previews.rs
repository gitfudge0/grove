//! Reply snapshots use the authenticated artifact stream. The client supplies
//! only a token, never a path. Bind it to the saved capture, so streaming prose
//! and hidden review metadata cannot interrupt a transfer.
use super::{Access, SavedSession, Sha256, B64, STALE};
use base64::Engine as _;
use grove_core::previews::{parse, Preview};
use serde_json::{json, Value};
use sha2::Digest;
use std::path::{Component, Path};

pub(super) const PREFIX: &str = "preview:";
pub(crate) const LIMIT: usize = 8 * 1024 * 1024;

fn relative<'a>(saved: &SavedSession, name: &'a str) -> Option<&'a str> {
    if name.contains("://") || name.starts_with(r"\\") {
        return None;
    }
    let path = Path::new(name);
    let relative = if path.is_absolute() {
        path.strip_prefix(&saved.cwd).ok()?
    } else {
        path
    };
    (!relative.as_os_str().is_empty()
        && relative
            .components()
            .all(|part| matches!(part, Component::Normal(_) | Component::CurDir)))
    .then(|| relative.to_str())
    .flatten()
}

fn token(saved: &SavedSession, index: usize, ordinal: usize, image: &Preview) -> String {
    let row = &saved.items[index];
    let mut digest = Sha256::new();
    for field in [
        saved.key.as_str(),
        saved.cwd.as_str(),
        row["id"].as_str().unwrap_or_default(),
        row["groveTurnId"].as_str().unwrap_or_default(),
        &image.path,
        &image.source,
    ] {
        digest.update((field.len() as u64).to_be_bytes());
        digest.update(field);
    }
    format!(
        "{PREFIX}{index}:{ordinal}:{}",
        B64.encode(digest.finalize())
    )
}

fn allowed(saved: &SavedSession, access: Access) -> bool {
    access == Access::Development
        && !saved.project.is_empty()
        && saved.projectless_workspace.is_none()
}

pub(in crate::remote) fn project(
    saved: &SavedSession,
    index: usize,
    access: Access,
    row: &mut Value,
) {
    let Some(raw) = row["text"].as_str().filter(|s| s.contains("![")) else {
        return;
    };
    if row["type"] != "agentMessage" || saved.items[index]["text"] != raw {
        return;
    }
    let text = grove_core::review_brief::display_text(raw);
    let full = allowed(saved, access);
    let mut spans = Vec::new();
    let (mut last, mut units) = (0, 0);
    for (n, image) in parse(&text).into_iter().enumerate() {
        // Browser ranges count UTF-16 units. Never cut through a code point.
        let start = units + text[last..image.start].encode_utf16().count();
        units = start + text[image.start..image.end].encode_utf16().count();
        last = image.end;
        let mut span = json!({"start":start,"end":units,"alt":image.alt});
        if full {
            if relative(saved, &image.path).is_some() {
                span["id"] = json!(token(saved, index, n, &image));
            }
            span["source"] = json!(relative(saved, &image.source));
        } else {
            span["restricted"] = json!(true);
        }
        spans.push(span);
    }
    if !spans.is_empty() {
        row["grovePreviews"] = Value::Array(spans);
    }
}

fn resolve(saved: &SavedSession, id: &str) -> Option<(usize, Preview)> {
    let mut fields = id.strip_prefix(PREFIX)?.split(':');
    let index = fields.next()?.parse::<usize>().ok()?;
    let n = fields.next()?.parse::<usize>().ok()?;
    let row = saved.items.get(index)?;
    if row["type"] != "agentMessage" {
        return None;
    }
    let text = grove_core::review_brief::display_text(row["text"].as_str()?);
    let preview = parse(&text).into_iter().nth(n)?;
    if token(saved, index, n, &preview) != id {
        return None;
    }
    relative(saved, &preview.path)?;
    Some((index, preview))
}

pub(super) fn read(
    saved: &SavedSession,
    access: Access,
    id: &str,
) -> Result<Vec<u8>, &'static str> {
    if !allowed(saved, access) {
        return Err(STALE);
    }
    let (index, image) = resolve(saved, id).ok_or(STALE)?;
    let bytes = grove_core::previews::load_checkout(saved, index, &image)
        .map_err(|_| "Image unavailable on the host.")?;
    if bytes.len() > LIMIT {
        return Err(super::TOO_LARGE);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use grove_core::provider::Provider;
    #[test]
    fn preview_targets_are_scoped_and_offsets_match_browser_strings() {
        for provider in [Provider::Codex, Provider::Claude] {
            let mut saved =
                SavedSession::empty("key".into(), provider, "project".into(), "/checkout".into());
            let mut row = json!({"type":"agentMessage","text":"🌱\n[![Trail](trail.png)](trail.html)","id":"a"});
            saved.items.push(row.clone());
            project(&saved, 0, Access::Development, &mut row);
            let preview = &row["grovePreviews"][0];
            assert_eq!(preview["start"], 3);
            assert_eq!(preview["source"], "trail.html");
            let id = preview["id"].as_str().unwrap();
            assert_eq!(resolve(&saved, id).unwrap().1.path, "trail.png");
            let original = saved.items[0]["text"].as_str().unwrap().to_owned();
            for suffix in [
                "\n\nMore details",
                "\n\nMore details\n\n<grove-review-summary>Done</grove-review-summary>",
            ] {
                saved.items[0]["text"] = json!(format!("{original}{suffix}"));
                let mut updated = saved.items[0].as_ref().clone();
                project(&saved, 0, Access::Development, &mut updated);
                assert_eq!(updated["grovePreviews"][0], *preview);
                assert!(resolve(&saved, id).is_some());
            }
            saved.items[0]["text"] = json!("[![Trail](trail.png)](different.html)");
            assert!(resolve(&saved, id).is_none());
            saved.items[0]["text"] = json!(original);
            saved.items[0]["groveTurnId"] = json!("replacement");
            assert!(resolve(&saved, id).is_none());
            saved.items[0]["groveTurnId"] = Value::Null;
            for limited in [Access::View, Access::Agents] {
                let mut restricted = row.clone();
                project(&saved, 0, limited, &mut restricted);
                assert!(restricted["grovePreviews"][0]["id"].is_null());
                assert!(restricted["grovePreviews"][0]["source"].is_null());
                assert_eq!(read(&saved, limited, id), Err(STALE));
            }
            saved.projectless_workspace = Some(1);
            assert_eq!(read(&saved, Access::Development, id), Err(STALE));
            saved.items[0]["text"] = json!("![Other](other.png)");
            assert!(resolve(&saved, id).is_none());
            assert!(relative(&saved, "../other.png").is_none());
            assert!(relative(&saved, "https://example.com/a.png").is_none());
        }
    }
}
