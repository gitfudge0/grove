//! Conversation-owned outputs. Saved session keys bind the checkout list and workspace catalog
//! to the same records. Inventory and file reads belong on a background executor.
mod documents;
mod files;
pub mod legacy;
use crate::{
    codex::{self, SavedSession},
    visuals,
};
use std::{
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone, Debug)]
pub struct Artifact {
    pub id: String,
    pub title: String,
    pub kind: &'static str,
    pub project: String,
    /// Full checkout identity; basenames are for presentation only.
    pub worktree: String,
    pub conversation: String,
    pub updated_at: u64,
    pub content: Arc<str>,
    target: Target,
}
#[derive(Clone, Debug)]
enum Target {
    Visual(visuals::Reference),
    Markdown(Arc<str>),
    InlineHtml(Arc<str>),
    File {
        path: PathBuf,
        roots: Arc<Vec<PathBuf>>,
    },
}
/// Opening revalidates live file paths and immutable publication integrity.
pub enum OpenDocument {
    Html(String),
    Local(PathBuf),
}
impl Artifact {
    pub fn open_document(&self) -> Result<OpenDocument, String> {
        match &self.target {
            Target::Visual(reference) => visuals::read(reference).map(OpenDocument::Html),
            Target::InlineHtml(html) => Ok(OpenDocument::Html(html.to_string())),
            Target::Markdown(markdown) => {
                let escaped = self
                    .title
                    .replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;");
                let body = markdown::to_html(markdown);
                Ok(OpenDocument::Html(format!("<html><head><meta charset=utf-8><title>{escaped}</title><style>body{{font:16px/1.55 system-ui;max-width:76ch;margin:3em auto;padding:0 1em}}pre{{overflow:auto}}</style></head><body>{body}</body></html>")))
            }
            Target::File { path, roots } => {
                files::validated_file(path, roots).map(OpenDocument::Local)
            }
        }
    }
}

/// Invalidate on completed turns and structured publications. Streaming deltas and unrelated
/// tool updates do not force a catalog scan. A rewind changes the retained completion boundary.
pub fn conversation_artifact_key(saved: &SavedSession) -> u64 {
    let mut key = DefaultHasher::new();
    saved.key.hash(&mut key);
    saved.session_review.sequence.hash(&mut key);
    saved.thread_id.hash(&mut key);
    if let Some(end) = saved
        .work_periods
        .iter()
        .rev()
        .find_map(|period| period.end_item)
    {
        end.hash(&mut key);
        if let Some(last) = end.checked_sub(1).and_then(|i| saved.items.get(i)) {
            last["id"].as_str().hash(&mut key);
        }
    }
    for reference in &saved.visuals {
        reference.publication_id.hash(&mut key);
    }
    for plan in &saved.rich_plans.revisions {
        plan.document.plan_id.hash(&mut key);
        plan.document.revision_id.hash(&mut key);
    }
    key.finish()
}

fn modified(path: &Path) -> u64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |t| t.as_millis().try_into().unwrap_or(u64::MAX))
}

struct Inventory<'a> {
    saved: &'a SavedSession,
    rows: HashMap<String, Artifact>,
}
impl Inventory<'_> {
    fn insert(
        &mut self,
        id: String,
        title: String,
        kind: &'static str,
        updated_at: u64,
        content: String,
        target: Target,
    ) {
        self.rows.insert(
            id.clone(),
            Artifact {
                id: format!("{}:{id}", self.saved.key),
                title,
                kind,
                updated_at,
                content: content.into(),
                target,
                project: self.saved.project.clone(),
                worktree: self.saved.cwd.clone(),
                conversation: self
                    .saved
                    .title
                    .clone()
                    .filter(|title| !title.is_empty())
                    .unwrap_or_else(|| self.saved.label.clone()),
            },
        );
    }
}
pub fn conversation_artifacts(saved: &SavedSession) -> Vec<Artifact> {
    let mut inventory = Inventory {
        saved,
        rows: HashMap::new(),
    };
    documents::collect(&mut inventory);
    legacy::collect(&mut inventory);
    files::collect(&mut inventory);
    let mut rows: Vec<_> = inventory.rows.into_values().collect();
    order(&mut rows);
    rows
}
fn order(rows: &mut [Artifact]) {
    rows.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then_with(|| a.title.cmp(&b.title))
            .then_with(|| a.id.cmp(&b.id))
    });
}

/// Prefer live snapshots during persistence, and hydrate retained records only after applying
/// workspace ownership. Dormant sessions can remain present in the active recovery inventory.
pub fn load_workspace_artifacts(
    live: Vec<SavedSession>,
    in_scope: impl Fn(&str, &str) -> bool,
) -> Result<Vec<Artifact>, String> {
    load_workspace_in(
        live,
        in_scope,
        &[codex::recovery_dir()?, codex::session_history_dir()?],
    )
}
fn load_workspace_in(
    live: Vec<SavedSession>,
    in_scope: impl Fn(&str, &str) -> bool,
    directories: &[PathBuf],
) -> Result<Vec<Artifact>, String> {
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    for saved in live {
        if seen.insert(saved.key.clone()) && in_scope(&saved.project, &saved.cwd) {
            rows.extend(conversation_artifacts(&saved));
        }
    }
    for directory in directories {
        let metadata = crate::provider::load_metadata_from_dir(directory)?;
        for meta in metadata.sessions {
            if !in_scope(&meta.project, &meta.cwd) || !seen.insert(meta.key.clone()) {
                continue;
            }
            let loaded = codex::load_saved_session(&directory.join(format!("{}.json", meta.key)));
            if let Ok(saved) = loaded {
                if saved.key == meta.key && in_scope(&saved.project, &saved.cwd) {
                    rows.extend(conversation_artifacts(&saved));
                }
            }
        }
    }
    order(&mut rows);
    Ok(rows)
}

#[cfg(test)]
mod tests;
