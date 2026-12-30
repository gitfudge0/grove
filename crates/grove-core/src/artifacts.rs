//! Conversation-owned outputs. Saved session keys bind the checkout list and workspace catalog
//! to the same records. Inventory and file reads belong on a background executor.
mod documents;
pub use documents::current_change;
mod downloaded;
mod files;
pub(crate) use files::validated_file;
pub use files::DeliveryLinks;
pub mod legacy;
pub mod legacy_reports;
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
    pub session_key: String,
    pub updated_at: u64,
    pub content: Arc<str>,
    /// Opaque message and URL pairs for standalone links to this publication.
    pub delivery_links: Vec<String>,
    target: Target,
    series: Option<String>,
    sequence: (usize, usize),
}
#[derive(Clone, Debug)]
enum Target {
    Visual(visuals::Reference),
    SavedPlan {
        session: String,
        revision: Arc<crate::rich_plan::PlanRevision>,
    },
    Change {
        session: String,
        anchor: String,
        document: crate::change_artifacts::ResultDocument,
    },
    HistoricalReport {
        item: String,
        revision: String,
        html: Arc<str>,
    },
    File {
        item: Option<String>,
        path: PathBuf,
        roots: Arc<Vec<PathBuf>>,
    },
}
/// Opening revalidates live file paths and immutable publication integrity.
pub enum OpenDocument {
    Html(String),
    Local(PathBuf),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileOpening {
    Preview,
    Browser,
    External,
}

/// Index the supplied catalog without copying document bodies or changing revision targets.
/// Transcript order wins over file timestamps within each history, including restored bundles.
pub fn artifact_groups<'a>(rows: impl IntoIterator<Item = &'a Artifact>) -> Vec<Vec<usize>> {
    let rows: Vec<_> = rows.into_iter().collect();
    let mut by_id: HashMap<&str, Vec<usize>> = HashMap::new();
    for (index, row) in rows.iter().enumerate() {
        by_id.entry(row.group_id()).or_default().push(index);
    }
    let mut groups: Vec<_> = by_id.into_values().collect();
    for group in &mut groups {
        group.sort_by_key(|&index| std::cmp::Reverse(rows[index].sequence));
    }
    groups.sort_by(|a, b| recent_first(rows[a[0]], rows[b[0]]));
    groups
}

impl Artifact {
    /// Display metadata for session rows. File routing and publication access
    /// continue to depend exclusively on the underlying target.
    pub fn session_kind(&self) -> &'static str {
        use crate::change_artifacts::ResultDocument;
        match &self.target {
            Target::SavedPlan { .. } => "Plan",
            Target::HistoricalReport { .. } => "Report",
            Target::Change { document, .. } => match document {
                ResultDocument::Review(_) => "Review",
                ResultDocument::Description(_) => "Description",
            },
            Target::File { .. } => self.kind,
            Target::Visual(reference) => {
                // A published plan retains its plan series while its open
                // target becomes the immutable visual receipt.
                if self
                    .group_id()
                    .strip_prefix(&self.session_key)
                    .is_some_and(|s| s.starts_with(":plan:"))
                {
                    "Plan"
                } else if reference.turn_id.starts_with("grove-review-") {
                    "Review"
                } else if reference.turn_id.starts_with("grove-description-") {
                    "Description"
                } else if legacy_reports::is_link(reference) {
                    self.kind
                } else if legacy_reports::is_report(reference) {
                    "Report"
                } else {
                    match reference.presentation.mode {
                        visuals::Presentation::Document => "Report",
                        visuals::Presentation::Dashboard => "Dashboard",
                        visuals::Presentation::Inline => "Visual",
                        visuals::Presentation::Canvas => "Canvas",
                    }
                }
            }
        }
    }

    pub fn published_reference(&self) -> Option<&visuals::Reference> {
        if let Target::Visual(reference) = &self.target {
            Some(reference)
        } else {
            None
        }
    }

    /// The originating transcript item, without opening the publication or
    /// triggering migration of a saved workflow document.
    pub fn transcript_item(&self) -> Option<&str> {
        match &self.target {
            Target::Visual(reference) => Some(&reference.item_id),
            Target::SavedPlan { revision, .. } => Some(&revision.message_id),
            Target::Change { anchor, .. } => Some(anchor),
            Target::HistoricalReport { item, .. } => Some(item),
            Target::File { item, .. } => item.as_deref(),
        }
    }

    /// Stable across revisions, scoped to this conversation even for inherited publications.
    pub fn group_id(&self) -> &str {
        self.series.as_deref().unwrap_or(&self.id)
    }

    pub fn file_opening(&self) -> Option<FileOpening> {
        let Target::File { path, .. } = &self.target else {
            return None;
        };
        files::format(path).map(|(_, opening)| opening)
    }

    /// Read a linked deliverable through the same root and handle checks used for
    /// visual inputs. Do not reopen a path received from a remote peer.
    pub fn read_linked_file(&self, limit: usize) -> Result<Vec<u8>, String> {
        match &self.target {
            Target::File { path, roots, .. } => {
                let path = files::validated_file(path, roots)?;
                visuals::read_local(&path, roots, limit)
            }
            _ => Err("Artifact is not a linked file".into()),
        }
    }

    pub fn local_file(&self) -> Result<PathBuf, String> {
        match &self.target {
            Target::File { path, roots, .. } => files::validated_file(path, roots),
            _ => Err("Artifact is not a local file".into()),
        }
    }

    /// Resolve a durable reference, converting a retained workflow result on first open.
    pub fn publication(&self) -> Result<Option<visuals::Reference>, String> {
        match &self.target {
            Target::Visual(reference) => Ok(Some(reference.clone())),
            Target::HistoricalReport {
                item,
                revision,
                html,
            } => legacy_reports::publish_fence(&self.session_key, item, revision, html).map(Some),
            Target::SavedPlan { session, revision } => revision.publish_artifact(session).map(Some),
            Target::Change {
                session,
                anchor,
                document,
            } => document.publish(session, anchor).map(Some),
            Target::File { .. } => Ok(None),
        }
    }
    pub fn open_document(&self) -> Result<OpenDocument, String> {
        match &self.target {
            Target::Visual(reference) => visuals::read(reference).map(OpenDocument::Html),
            Target::HistoricalReport {
                item,
                revision,
                html,
            } => {
                let reference =
                    legacy_reports::publish_fence(&self.session_key, item, revision, html)?;
                visuals::read(&reference).map(OpenDocument::Html)
            }
            Target::Change {
                session,
                anchor,
                document,
            } => visuals::read(&document.publish(session, anchor)?).map(OpenDocument::Html),
            Target::SavedPlan { session, revision } => {
                visuals::read(&revision.publish_artifact(session)?).map(OpenDocument::Html)
            }
            Target::File { .. } => self.local_file().map(OpenDocument::Local),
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
        plan.publication
            .as_ref()
            .map(|reference| &reference.publication_id)
            .hash(&mut key);
    }
    key.finish()
}

fn modified(path: &Path) -> u64 {
    fs_err::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |t| t.as_millis().try_into().unwrap_or(u64::MAX))
}

struct Inventory<'a> {
    saved: &'a SavedSession,
    search_content: bool,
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
    ) -> &mut Artifact {
        self.rows
            .entry(id.clone())
            .insert_entry(Artifact {
                id: format!("{}:{id}", self.saved.key),
                title,
                kind,
                updated_at,
                content: content.into(),
                target,
                delivery_links: Vec::new(),
                series: None,
                sequence: (0, 0),
                project: self.saved.project.clone(),
                worktree: self.saved.cwd.clone(),
                session_key: self.saved.key.clone(),
                conversation: self
                    .saved
                    .title
                    .clone()
                    .filter(|title| !title.is_empty())
                    .unwrap_or_else(|| self.saved.label.clone()),
            })
            .into_mut()
    }
}
pub fn conversation_artifacts(saved: &SavedSession) -> Vec<Artifact> {
    collect(saved, true, true)
}

/// Remote lists need only metadata. Never inspect deliverable links for a
/// publication-only grant or upgrade unpublished historical content on its behalf.
pub fn remote_artifacts(saved: &SavedSession, allow_files: bool) -> Vec<Artifact> {
    collect(saved, false, allow_files)
}

fn collect(saved: &SavedSession, search_content: bool, allow_files: bool) -> Vec<Artifact> {
    let mut inventory = Inventory {
        saved,
        search_content,
        rows: HashMap::new(),
    };
    documents::collect(&mut inventory, allow_files);
    if allow_files {
        legacy::collect(&mut inventory);
        files::collect(&mut inventory);
    } else {
        // Legacy HTML links were automatically imported into bundles. They
        // remain file deliveries, even when no longer read from a live path.
        inventory.rows.retain(|_, a| {
            matches!(&a.target, Target::Visual(reference) if !legacy_reports::is_link(reference))
        });
    }
    let mut rows: Vec<_> = inventory.rows.into_values().collect();
    order(&mut rows);
    rows
}
fn order(rows: &mut [Artifact]) {
    rows.sort_by(recent_first);
}

fn recent_first(a: &Artifact, b: &Artifact) -> std::cmp::Ordering {
    b.updated_at
        .cmp(&a.updated_at)
        .then_with(|| a.title.cmp(&b.title))
        .then_with(|| a.id.cmp(&b.id))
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
