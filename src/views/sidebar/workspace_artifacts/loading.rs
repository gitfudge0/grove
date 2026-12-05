//! Collect workspace-owned live and retained artifacts off the UI thread.
use super::*;
use crate::views::sidebar::global_navigation::Destination;
use grove_core::storage::Store;
use std::hash::{DefaultHasher, Hash, Hasher};

fn ownership_key(store: &Store) -> u64 {
    let mut key = DefaultHasher::new();
    for project in &store.projects {
        (
            &project.path,
            &project.name,
            &project.worktree_dir,
            store.project_workspace_id(&project.path),
        )
            .hash(&mut key);
    }
    key.finish()
}

fn session_key(session: &crate::entities::codex_session::CodexSession) -> u64 {
    let mut key = DefaultHasher::new();
    let saved = &session.state.saved;
    (
        &saved.title,
        &saved.cwd,
        &saved.project,
        session.awaiting_restore(),
    )
        .hash(&mut key);
    // Artifact files are delivered with completed responses. Avoid rescanning history
    // for each streamed token; structured publications can arrive mid-response.
    if session.state.status == grove_core::codex::Status::Working {
        for visual in &saved.visuals {
            visual.publication_id.hash(&mut key);
        }
        for plan in &saved.rich_plans.revisions {
            plan.document.revision_id.hash(&mut key);
        }
    } else {
        grove_core::artifacts::conversation_artifact_key(saved).hash(&mut key);
    }
    key.finish()
}

impl Sidebar {
    pub(in crate::views::sidebar) fn displaying_workspace_artifacts(&self) -> bool {
        self.destination == Destination::Artifacts
            || (self.destination == Destination::History
                && self.history_canvas_destination == Destination::Artifacts
                && self.session_history_selected.is_none())
    }
    pub(in crate::views::sidebar) fn sync_artifact_subscriptions(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        if !self.displaying_workspace_artifacts() {
            self.workspace_artifacts.observers.clear();
            self.workspace_artifacts.refresh = None;
            return;
        }
        let ownership = ownership_key(&cx.global::<SettingsState>().store);
        if self.workspace_artifacts.ownership_key != ownership {
            self.workspace_artifacts.rows.clear();
            self.workspace_artifacts.results.clear();
            self.load_workspace_artifacts(cx);
        } else if self.workspace_artifacts.registry_revision
            != self.runtime.read(cx).registry.read(cx).revision()
        {
            self.load_workspace_artifacts(cx);
        }
    }

    fn schedule_artifact_refresh(&mut self, cx: &mut Context<Self>) {
        if self.workspace_artifacts.refresh.is_some() || !self.displaying_workspace_artifacts() {
            return;
        }
        self.workspace_artifacts.refresh = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            let _ = this.update(cx, |this, cx| {
                this.workspace_artifacts.refresh = None;
                if this.displaying_workspace_artifacts() {
                    this.load_workspace_artifacts(cx);
                }
            });
        }));
    }

    pub(in crate::views::sidebar) fn load_workspace_artifacts(&mut self, cx: &mut Context<Self>) {
        let workspace = self.active_workspace;
        let store = cx.global::<SettingsState>().store.clone();
        self.workspace_artifacts.ownership_key = ownership_key(&store);
        let registry = self.runtime.read(cx).registry.read(cx);
        self.workspace_artifacts.registry_revision = registry.revision();
        let sessions: Vec<_> = registry
            .all()
            .iter()
            .filter_map(|meta| registry.codex(meta.id).cloned())
            .collect();
        let live = sessions
            .iter()
            .map(|entity| entity.read(cx))
            .filter(|s| !s.awaiting_restore())
            .map(|s| s.state.saved.clone())
            .collect();
        self.workspace_artifacts.observers = sessions
            .iter()
            .map(|entity| {
                let mut last = session_key(entity.read(cx));
                cx.observe(entity, move |this, entity, cx| {
                    let next = session_key(entity.read(cx));
                    if next != last {
                        last = next;
                        this.schedule_artifact_refresh(cx);
                    }
                })
            })
            .collect();
        let checkout_names: HashMap<_, _> = self
            .snapshot
            .projects
            .iter()
            .flat_map(|project| {
                project.worktrees.iter().map(|wt| {
                    (
                        wt.path.clone(),
                        sidebar_worktree_name(&wt.name, wt.is_main).to_owned(),
                    )
                })
            })
            .collect();
        self.workspace_artifacts.generation += 1;
        let generation = self.workspace_artifacts.generation;
        self.workspace_artifacts.loading = true;
        self.workspace_artifacts.error = None;
        let task = cx.background_spawn(async move {
            // Git worktrees may live anywhere. Resolve their registered paths before
            // falling back to Grove's retained ownership for removed checkouts.
            let mut linked: HashMap<String, Option<usize>> = HashMap::new();
            for (index, project) in store.projects.iter().enumerate() {
                for path in
                    grove_core::git::list_worktree_paths(&project.path, Duration::from_secs(10))
                        .unwrap_or_default()
                {
                    let entry = linked.entry(path).or_insert(Some(index));
                    if *entry != Some(index) {
                        *entry = None;
                    }
                }
            }
            let owner = |cwd: &str| match linked.get(crate::paths::normalize_wt_path(cwd)) {
                Some(index) => index.and_then(|i| store.projects.get(i)),
                None => grove_core::session_meta::project_owner(&store.projects, cwd).ok(),
            };
            // Grove's projectless session history is accessible in every workspace.
            let in_scope = |project: &str, cwd: &str| {
                project.is_empty()
                    || owner(cwd).is_some_and(|p| store.project_workspace_id(&p.path) == workspace)
            };
            grove_core::artifacts::load_workspace_artifacts(live, in_scope).map(|artifacts| {
                artifacts
                    .into_iter()
                    .map(|mut artifact| {
                        let project_path = if artifact.project.is_empty() {
                            String::new()
                        } else if let Some(project) = owner(&artifact.worktree) {
                            artifact.project.clone_from(&project.name);
                            project.path.clone()
                        } else {
                            String::new()
                        };
                        let checkout_name = checkout_names
                            .get(&artifact.worktree)
                            .cloned()
                            .unwrap_or_else(|| {
                                if artifact.worktree == project_path {
                                    "main".to_string()
                                } else {
                                    crate::paths::path_basename(&artifact.worktree)
                                }
                            });
                        let search_text = SearchText::new(&artifact.content);
                        CatalogRow {
                            artifact,
                            project_path,
                            checkout_name,
                            search_text,
                        }
                    })
                    .collect()
            })
        });
        cx.spawn(async move |this, cx| {
            let rows = task.await;
            let _ = this.update(cx, |this, cx| {
                let state = &mut this.workspace_artifacts;
                if state.generation != generation || this.active_workspace != workspace {
                    return;
                }
                state.loading = false;
                match rows {
                    Ok(rows) => {
                        state.rows = rows;
                        if state
                            .project
                            .as_ref()
                            .is_some_and(|p| !state.choices(true).contains_key(p))
                        {
                            state.project = None;
                        }
                        if state
                            .checkout
                            .as_ref()
                            .is_some_and(|p| !state.choices(false).contains_key(p))
                        {
                            state.checkout = None;
                        }
                        let offset = state.scroll.offset();
                        state.filter(cx);
                        state.scroll.set_offset(offset);
                    }
                    Err(error) => {
                        state.error = Some(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(in crate::views::sidebar) fn open_workspace_artifact(
        &self,
        id: &str,
        cx: &mut Context<Self>,
    ) {
        if let Some(row) = self
            .workspace_artifacts
            .rows
            .iter()
            .find(|row| row.artifact.id == id)
        {
            crate::views::artifact_open::open_artifact(
                row.artifact.clone(),
                self.runtime.read(cx).toast.clone(),
                cx,
            );
        }
    }
}
