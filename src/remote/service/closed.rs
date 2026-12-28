//! Read-only workspace history. Resolve ownership on the runtime thread and
//! hydrate transcripts on a worker. Reopen always goes through sessions::archive.
use super::*;
use crate::remote::worktrees::ReviewedWorktree;
use base64::{engine::general_purpose::STANDARD, Engine};
use std::collections::{HashMap, HashSet};

// A removed checkout drops out of Runtime::trees. Bind its closed sessions to
// the authorizing workspace and project, never to whoever reuses the path.
// Keep this alongside the archive so we need not rewrite provider journals.
#[derive(Serialize, Deserialize)]
struct RemovedCheckout {
    workspace: u64,
    project: String,
    checkout: ReviewedWorktree,
}

fn marker(key: &str) -> Result<std::path::PathBuf> {
    Ok(provider::session_history_dir()
        .map_err(anyhow::Error::msg)?
        .join(format!(
            "{}.removed",
            grove_core::visuals::digest(key.as_bytes())
        )))
}

pub(super) fn remember_checkout(
    saved: &SavedSession,
    workspace: u64,
    t: &Target,
    checkout: &ReviewedWorktree,
) -> Result<()> {
    let record = RemovedCheckout {
        workspace,
        project: t.project.clone(),
        checkout: checkout.clone(),
    };
    write_atomic_private(&marker(&saved.key)?, &serde_json::to_vec(&record)?)?;
    Ok(())
}

// We archive before Git runs. A failed or interrupted deletion must still
// permit reopening if the reviewed worktree (not a replacement) survives.
fn removed_record(key: &str) -> Result<Option<RemovedCheckout>> {
    let path = marker(key)?;
    if !path.try_exists()? {
        return Ok(None);
    }
    let record: RemovedCheckout = serde_json::from_slice(&fs_err::read(path)?)?;
    if std::path::Path::new(record.checkout.path()).is_dir()
        && record.checkout.verify(&record.project).is_ok()
    {
        return Ok(None);
    }
    Ok(Some(record))
}

pub(super) fn removed_checkout(key: &str) -> bool {
    !matches!(removed_record(key), Ok(None))
}

pub(super) struct Scope {
    workspace: u64,
    generation: String,
    home: Option<String>,
    projects: HashMap<String, (String, bool)>,
    active: HashSet<String>,
}

impl Scope {
    pub(super) fn new(rt: &Runtime, workspace: u64, generation: String) -> Self {
        let mut projects = HashMap::new();
        for p in &rt.store.projects {
            if rt.store.project_workspace_id(&p.path) != workspace {
                continue;
            }
            projects.insert(p.path.clone(), (p.path.clone(), !p.archived));
            for tree in rt.trees.get(&p.path).into_iter().flatten() {
                if rt
                    .owner(workspace, &tree.path)
                    .is_some_and(|owner| owner.path == p.path)
                {
                    projects.insert(tree.path.clone(), (p.path.clone(), true));
                }
            }
        }
        let active = rt
            .sessions
            .values()
            .filter_map(|s| match &s.process {
                Process::Agent(a) => Some(a.state.saved.key.clone()),
                Process::Terminal(_) => None,
            })
            .collect();
        Self {
            workspace,
            generation,
            home: sessions::home(rt, workspace),
            projects,
            active,
        }
    }

    fn destination(&self, saved: &SavedSession) -> Option<(Target, bool)> {
        if self.active.contains(&saved.key) {
            return None;
        }
        if let Some(record) = removed_record(&saved.key).ok()? {
            return self.removed_destination(saved, record);
        }
        let (project, mut reopen) = if saved.project.is_empty() {
            if saved.projectless_workspace != Some(self.workspace)
                || self.home.as_ref() != Some(&saved.cwd)
                || !saved.roots.is_empty()
            {
                return None;
            }
            (String::new(), true)
        } else {
            self.projects.get(&saved.cwd)?.clone()
        };
        for root in &saved.roots {
            reopen &= self.projects.get(&root.wt_path)?.1;
        }
        Some((
            Target {
                generation: self.generation.clone(),
                checkout: saved.cwd.clone(),
                project,
                ..Default::default()
            },
            reopen,
        ))
    }

    fn removed_destination(
        &self,
        saved: &SavedSession,
        record: RemovedCheckout,
    ) -> Option<(Target, bool)> {
        if self.workspace != record.workspace
            || saved.cwd != record.checkout.path()
            || saved.project.is_empty()
            || !saved.roots.iter().all(|root| root.wt_path == saved.cwd)
            || self.projects.get(&record.project)?.0 != record.project
        {
            return None;
        }
        Some((
            Target {
                generation: self.generation.clone(),
                checkout: record.checkout.path,
                project: record.project,
                ..Target::default()
            },
            false,
        ))
    }

    pub(super) fn read(
        &self,
        c: &Connection,
        access: Access,
        request: archive::Request,
    ) -> Result<Response> {
        let (query, offset, preview) = match request {
            archive::Request::Search(query, offset) => (query.trim().to_lowercase(), offset, None),
            archive::Request::Preview(token, offset) => (String::new(), offset, Some(token)),
            _ => bail!("Invalid history request"),
        };
        ensure!(query.len() <= 1024, "Search is too long");
        let records = provider::load_session_history_metadata()
            .map_err(|_| anyhow::anyhow!("History unavailable"))?;
        let mut rows = vec![];
        let mut skipped = 0;
        for record in records.sessions {
            ensure!(c.active(), "Disconnected");
            let Some((target, reopen)) = self.destination(&record) else {
                continue;
            };
            let token = archive::token(self.workspace, &target, &record.key);
            if preview.as_ref().is_some_and(|id| id != &token) {
                continue;
            }
            let title: String = record
                .title
                .as_ref()
                .unwrap_or(&record.label)
                .chars()
                .take(240)
                .collect();
            let mut excerpt = None;
            if preview.is_some() || !query.is_empty() {
                let Ok(saved) = provider::load_history_session(&record.key) else {
                    continue;
                };
                if self.destination(&saved).as_ref().map(|v| &v.0) != Some(&target) {
                    continue;
                }
                let mut projected = saved
                    .items
                    .iter()
                    .filter(|item| !grove_core::activity::is_internal(item))
                    .map(|item| history::project(item, access, false))
                    .filter(|v| !v.is_null());
                if preview.is_some() {
                    let data = serde_json::to_vec(&projected.collect::<Vec<_>>())?;
                    ensure!(
                        offset < data.len() && data.len() <= 128 * 1024 * 1024,
                        "History preview unavailable"
                    );
                    let end = data.len().min(offset + 1024 * 1024);
                    return Ok(Response::History(
                        STANDARD.encode(&data[offset..end]),
                        end < data.len(),
                    ));
                }
                excerpt = projected.find_map(|item| {
                    excerpt_for(
                        &grove_core::review_brief::display_text(&provider::item_text(&item)),
                        &query,
                    )
                });
                if excerpt.is_none() && !title.to_lowercase().contains(&query) {
                    continue;
                }
            }
            if skipped < offset {
                skipped += 1;
                continue;
            }
            if rows.len() == archive::PAGE {
                return Ok(Response::Closed(rows, true));
            }
            rows.push(archive::Entry {
                token,
                title,
                provider: record.provider.label().into(),
                excerpt,
                target,
                reopen,
            });
        }
        ensure!(preview.is_none(), "Closed session is no longer available");
        Ok(Response::Closed(rows, false))
    }
}

fn excerpt_for(text: &str, query: &str) -> Option<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let folded = text.to_lowercase();
    let at = folded.find(query)?;
    let start = folded[..at].chars().count().saturating_sub(24);
    let excerpt: String = text.chars().skip(start).take(240).collect();
    Some(if start > 0 {
        format!("…{excerpt}")
    } else {
        excerpt
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_filters_active_and_foreign_roots_and_marks_archived_entries_read_only() {
        let mut scope = Scope {
            workspace: 7,
            generation: "host".into(),
            projects: HashMap::from([
                ("/repo".into(), ("/repo".into(), true)),
                ("/archive".into(), ("/archive".into(), false)),
            ]),
            active: HashSet::new(),
            home: Some("/home".into()),
        };
        for provider in [Provider::Codex, Provider::Claude] {
            let mut saved =
                SavedSession::empty("closed".into(), provider, "Repo".into(), "/repo".into());
            assert!(scope.destination(&saved).unwrap().1);
            scope.active.insert(saved.key.clone());
            assert!(scope.destination(&saved).is_none());
            scope.active.clear();
            saved.roots.push(grove_core::session_meta::ContextRoot {
                project: "Other".into(),
                wt_path: "/foreign".into(),
            });
            assert!(scope.destination(&saved).is_none());
            saved.roots[0].wt_path = "/archive".into();
            assert!(!scope.destination(&saved).unwrap().1);
            saved.project.clear();
            saved.cwd = "/home".into();
            saved.projectless_workspace = Some(7);
            assert!(scope.destination(&saved).is_none());
            saved.roots.clear();
            assert!(scope.destination(&saved).unwrap().1);
            saved.projectless_workspace = Some(8);
            assert!(scope.destination(&saved).is_none());
        }
    }
}
