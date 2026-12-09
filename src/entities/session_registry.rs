//! Many [`TerminalSession`]s under one owner, keyed by a stable [`SessionId`].
//! Unlike iced's index-based `Vec<Session>` (`src/gui/update/sessions.rs:270-280,109-113`), the id is monotonic and never reused, so removal moves nothing.
//! Home terminals live outside the map (`src/app/mod.rs:85-101`) and never appear as tree/activity rows or in cycling/kill machinery; they keep a positional index instead (`src/app/terminals.rs:61-84`).
//! Deviates from the plan's `IndexMap` sketch since `indexmap` isn't a workspace dependency; uses a `Vec<SessionMeta>` (`order`) beside a `HashMap` of live entities instead.

use std::collections::HashMap;
use std::time::Instant;

use gpui::{AppContext as _, Context, Entity, Subscription};
use grove_core::agent::Agent;
use grove_core::attention::{self, AttentionFiles};
use grove_core::session_meta;
use grove_core::tmux;

use crate::entities::terminal_session::TerminalSession;

fn tmux_teardown_enabled() -> bool {
    !cfg!(test)
}

/// Opaque, stable, monotonic session key. Never reused within a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SessionId(u64);

impl SessionId {
    /// Production ids only come from [`SessionRegistry::next_id`]; this is a test/fixture constructor.
    #[allow(dead_code)]
    #[must_use]
    pub const fn from_raw(raw: u64) -> Self {
        Self(raw)
    }

    #[must_use]
    pub const fn raw(self) -> u64 {
        self.0
    }
}

/// What the sidebar needs to know about a session without touching its PTY.
#[derive(Clone, Debug)]
pub struct SessionMeta {
    pub id: SessionId,
    /// `Project::name`, not index — indices move when a project is added or archived.
    pub project: String,
    pub wt_path: String,
    pub agent: Agent,
    pub context_roots: Vec<grove_core::session_meta::ContextRoot>,
    pub temp_bundle_path: Option<String>,
    /// Internal label (`claude 1`, …); stripped from the OSC title to make the context text (`src/gui/rows.rs:778`).
    pub label: String,
    /// Tmux pane title captured during reattach discovery, available before the PTY emits OSC output.
    pub restored_title: Option<String>,
    pub spawned_at: Instant,
    /// File name is `{our pid}-{our SessionId}.state`; the pid prefix, not the id, is what makes cross-run collision safe (`crates/grove-core/src/attention.rs:110-121`).
    pub attention: Option<AttentionFiles>,
    /// Recorded by [`SessionRegistry::attach`], since the spawn (not the metadata) decides the backend.
    pub tmux: bool,
    /// [`crate::reattach`]'s dedup key, shared by the startup scan and the tmux-toggle re-scan.
    pub tmux_name: Option<String>,
}

fn closed_cli_record(
    meta: &SessionMeta,
    native: bool,
    closed_at: std::time::SystemTime,
) -> Option<session_meta::ClosedCliSession> {
    // Home and panel shells have their own collections. Managed agent
    // sessions retain History even when they have no project.
    if native || (meta.project.is_empty() && meta.agent == Agent::Terminal) {
        return None;
    }
    let elapsed = closed_at
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    Some(session_meta::ClosedCliSession {
        key: format!(
            "cli-{}-{}-{}",
            std::process::id(),
            meta.id.raw(),
            elapsed.as_nanos()
        ),
        agent: meta.agent,
        label: meta.label.clone(),
        title: meta.restored_title.clone(),
        project: meta.project.clone(),
        cwd: meta.wt_path.clone(),
        closed_at: u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX),
        context_roots: meta.context_roots.clone(),
        tmux_name: meta.tmux_name.clone(),
    })
}

/// Where a new session opens. Replaces [`TerminalSession::spawn`]'s hardcoded single target.
#[derive(Clone, Debug)]
pub struct SpawnTarget {
    pub cwd: String,
    pub agent: Agent,
    /// Empty for home terminals, which belong to no project.
    pub project: String,
    pub label: String,
    /// Built the same way iced does (`src/app/spawn.rs:26-32`); chained before the attention `extra_args` on both backends (`crates/grove-core/src/session.rs:190,254-259`).
    pub args: Vec<String>,
    pub context_roots: Vec<grove_core::session_meta::ContextRoot>,
    pub temp_bundle_path: Option<String>,
    /// Home terminals and panel shells must never be tmux-backed, or the next launch's discovery reimports them as agent sessions (`crates/grove-core/src/session.rs:149-175`).
    pub use_tmux: bool,
}

impl SpawnTarget {
    /// A native shell at `~` (`src/app/terminals.rs:7-10,86-95`).
    #[must_use]
    pub fn home(label: String) -> Self {
        Self {
            cwd: home_dir(),
            agent: Agent::Terminal,
            project: String::new(),
            label,
            args: Vec::new(),
            context_roots: Vec::new(),
            temp_bundle_path: None,
            use_tmux: false,
        }
    }
}

/// Falls back to `/`, mirroring `src/app/terminals.rs:7-10`.
#[must_use]
pub fn home_dir() -> String {
    std::env::var("HOME")
        .ok()
        .filter(|h| !h.is_empty())
        .unwrap_or_else(|| "/".to_string())
}

#[derive(Default)]
pub struct SessionRegistry {
    /// Insertion order is the tree's within-worktree order.
    order: Vec<SessionMeta>,
    order_index: HashMap<SessionId, usize>,
    revision: u64,
    term_observers: HashMap<SessionId, Subscription>,
    /// Registry removal must cancel pending startup even while a cached view retains the entity.
    startup_cancellations: HashMap<SessionId, std::sync::Arc<std::sync::atomic::AtomicBool>>,
    terms: HashMap<SessionId, Entity<TerminalSession>>,
    codex: HashMap<
        SessionId,
        (
            Entity<super::codex_session::CodexSession>,
            grove_core::codex::Handle,
        ),
    >,
    home: Vec<SessionMeta>,
    home_terms: Vec<Entity<TerminalSession>>,
    /// Keyed by absolute worktree path, with an active index per path.
    wt: HashMap<String, Vec<SessionMeta>>,
    wt_terms: HashMap<SessionId, Entity<TerminalSession>>,
    wt_active: HashMap<String, usize>,
    /// Awaiting the spawn call that consumes them ([`Self::take_attention_args`]).
    attention_args: HashMap<SessionId, Vec<String>>,
    stopped_codex: Vec<std::sync::mpsc::Receiver<()>>,
    pending_cleanup: Vec<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    cleanup_errors: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    history_outcomes: Vec<std::sync::mpsc::Receiver<Result<(), String>>>,
    pending_cli_history: Vec<session_meta::ClosedCliSession>,
    history_warnings: Vec<String>,
    next_id: u64,
    home_terminal_seq: usize,
}

impl SessionRegistry {
    pub fn unpersisted_cli_history(&self) -> &[session_meta::ClosedCliSession] {
        &self.pending_cli_history
    }

    pub fn take_history_warnings(&mut self) -> Vec<String> {
        std::mem::take(&mut self.history_warnings)
    }

    fn retain_cli_history(
        &mut self,
        record: session_meta::ClosedCliSession,
        archive: impl FnOnce(&session_meta::ClosedCliSession) -> Result<(), String>,
    ) {
        if let Err(error) = archive(&record) {
            self.history_warnings.push(format!("Could not save History for {}: {error}. Its metadata is retained in this window. Open History and retry before quitting Grove.", record.title.as_deref().unwrap_or(&record.label)));
            self.pending_cli_history.push(record);
        }
    }

    pub fn retry_cli_history(&mut self) -> Vec<String> {
        self.retry_cli_history_with(session_meta::archive_cli_session)
    }

    fn retry_cli_history_with(
        &mut self,
        archive: impl Fn(&session_meta::ClosedCliSession) -> Result<(), String>,
    ) -> Vec<String> {
        let mut errors = Vec::new();
        self.pending_cli_history
            .retain(|record| match archive(record) {
                Ok(()) => false,
                Err(error) => {
                    errors.push(error);
                    true
                }
            });
        errors
    }

    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Never reused, including across removals — this is what makes [`SessionId`] a safe map key.
    fn next_id(&mut self) -> SessionId {
        self.next_id += 1;
        SessionId(self.next_id)
    }

    /// The live entity is attached separately by [`Self::attach`], so ordering stays testable without spawning anything.
    #[allow(dead_code)]
    pub fn insert_meta(&mut self, project: String, wt_path: String, agent: Agent) -> SessionId {
        self.insert_meta_with_context(project, wt_path, agent, Vec::new(), None)
    }

    pub fn insert_meta_with_context(
        &mut self,
        project: String,
        wt_path: String,
        agent: Agent,
        context_roots: Vec<grove_core::session_meta::ContextRoot>,
        temp_bundle_path: Option<String>,
    ) -> SessionId {
        let id = self.next_id();
        let label = self.next_agent_label(agent);
        // Skipped under test: `prepare` writes a real file under the user's config dir, which pure bookkeeping tests must not litter.
        let prepared = if cfg!(test) {
            None
        } else {
            attention::prepare(agent, id.0)
        };
        let (args, attention) = match prepared {
            Some((args, files)) => (args, Some(files)),
            None => (Vec::new(), None),
        };
        self.attention_args.insert(id, args);
        self.revision = self.revision.wrapping_add(1);
        self.order_index.insert(id, self.order.len());
        self.order.push(SessionMeta {
            id,
            project,
            wt_path,
            agent,
            context_roots,
            temp_bundle_path,
            label,
            restored_title: None,
            spawned_at: Instant::now(),
            attention,
            tmux: false,
            tmux_name: None,
        });
        id
    }

    /// No `attention::prepare`: the process predates this run and its hook files are keyed to the prior pid, so the classifier falls through to the screen-scrape (`crates/grove-core/src/session.rs:344`).
    pub fn insert_reattached(&mut self, at: usize, d: &tmux::DiscoveredSession) -> SessionId {
        let id = self.next_id();
        let at = at.min(self.order.len());
        self.order.insert(
            at,
            SessionMeta {
                id,
                project: d.project.clone(),
                wt_path: d.wt_path.clone(),
                agent: d.agent,
                context_roots: d.context_roots.clone(),
                temp_bundle_path: d.temp_bundle_path.clone(),
                label: d.label.clone(),
                restored_title: d.pane_title.clone(),
                spawned_at: Instant::now(),
                attention: None,
                tmux: true,
                tmux_name: Some(d.name.clone()),
            },
        );
        self.reindex();
        id
    }

    fn reindex(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        self.order_index = self
            .order
            .iter()
            .enumerate()
            .map(|(index, meta)| (meta.id, index))
            .collect();
    }

    /// Taken, not borrowed: used exactly once, by the spawn that follows [`Self::insert_meta`].
    pub fn take_attention_args(&mut self, id: SessionId) -> Vec<String> {
        self.attention_args.remove(&id).unwrap_or_default()
    }

    /// Same shape as the home terminals' `terminal N`.
    fn next_agent_label(&self, agent: Agent) -> String {
        let n = self.order.iter().filter(|m| m.agent == agent).count() + 1;
        format!("{} {n}", agent.label().to_lowercase())
    }

    /// `tmux_name` is the actual backend; the requested one can differ (missing `$PATH` falls back to native).
    pub fn attach_observed(
        &mut self,
        id: SessionId,
        term: Entity<TerminalSession>,
        tmux_name: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if let Some(previous) = self
            .startup_cancellations
            .insert(id, term.read(cx).startup_cancellation())
        {
            previous.store(true, std::sync::atomic::Ordering::Release);
        }
        self.term_observers.insert(
            id,
            cx.observe(&term, move |this, term, cx| {
                let name = match term.read(cx).backend() {
                    super::terminal_session::Backend::Tmux { name } => Some(name.clone()),
                    super::terminal_session::Backend::Native => None,
                };
                if let Some(index) = this.order_index.get(&id).copied() {
                    let meta = &mut this.order[index];
                    if meta.tmux_name != name {
                        meta.tmux = name.is_some();
                        meta.tmux_name = name;
                        this.revision = this.revision.wrapping_add(1);
                        cx.notify();
                    }
                }
            }),
        );
        self.attach(id, term, tmux_name);
    }

    pub fn attach(
        &mut self,
        id: SessionId,
        term: Entity<TerminalSession>,
        tmux_name: Option<String>,
    ) {
        self.revision = self.revision.wrapping_add(1);
        self.terms.insert(id, term);
        if let Some(m) = self.order.iter_mut().find(|m| m.id == id) {
            m.tmux = tmux_name.is_some();
            m.tmux_name = tmux_name;
        }
    }

    pub fn take_history_outcomes(&mut self) -> Vec<std::sync::mpsc::Receiver<Result<(), String>>> {
        std::mem::take(&mut self.history_outcomes)
    }
    pub fn stop_codex_sessions(&mut self) -> Vec<std::sync::mpsc::Receiver<()>> {
        let mut pending = std::mem::take(&mut self.stopped_codex);
        pending.extend(
            self.codex
                .values()
                .map(|(_, handle)| handle.stop_completion(false)),
        );
        pending
    }
    pub fn attach_codex(
        &mut self,
        id: SessionId,
        session: Entity<super::codex_session::CodexSession>,
        handle: grove_core::codex::Handle,
    ) {
        self.revision = self.revision.wrapping_add(1);
        self.codex.insert(id, (session, handle));
    }
    #[cfg(test)]
    pub(crate) fn track_stopping_for_test(&mut self, completion: std::sync::mpsc::Receiver<()>) {
        self.stopped_codex.push(completion);
    }

    /// Removal requests stop asynchronously; maintenance waits for process exit.
    pub fn has_stopping_provider_sessions(&self) -> bool {
        self.stopped_codex.iter().any(|completion| {
            matches!(
                completion.try_recv(),
                Err(std::sync::mpsc::TryRecvError::Empty)
            )
        })
    }

    /// Destructive checkout operations wait for both provider stops and PTY cleanup.
    pub fn session_cleanup_error(&self) -> Option<String> {
        let errors = self
            .cleanup_errors
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        (!errors.is_empty()).then(|| errors.join("; "))
    }

    pub fn has_pending_session_cleanup(&self) -> bool {
        self.has_stopping_provider_sessions()
            || self
                .pending_cleanup
                .iter()
                .any(|done| !done.load(std::sync::atomic::Ordering::Acquire))
    }

    pub fn codex(&self, id: SessionId) -> Option<&Entity<super::codex_session::CodexSession>> {
        self.codex.get(&id).map(|(session, _)| session)
    }

    pub fn set_restored_title(&mut self, id: SessionId, title: Option<String>) -> bool {
        let Some(meta) = self.order.iter_mut().find(|meta| meta.id == id) else {
            return false;
        };
        if meta.restored_title == title {
            return false;
        }
        meta.restored_title = title;
        self.revision = self.revision.wrapping_add(1);
        true
    }

    /// Also cleans up attention files, so a killed session leaves no `.state` for the next GC to guess at (`session.rs:530-535`).
    pub fn remove(&mut self, id: SessionId) -> Option<SessionMeta> {
        self.remove_impl(id, true)
    }

    pub fn remove_background(
        &mut self,
        id: SessionId,
        cx: &mut Context<Self>,
    ) -> Option<SessionMeta> {
        self.remove_async(id, !cfg!(test), cx)
    }

    #[cfg(test)]
    pub(crate) fn remove_background_for_test(
        &mut self,
        id: SessionId,
        cx: &mut Context<Self>,
    ) -> Option<SessionMeta> {
        self.remove_async(id, false, cx)
    }

    fn remove_async(
        &mut self,
        id: SessionId,
        persist_history: bool,
        cx: &mut Context<Self>,
    ) -> Option<SessionMeta> {
        let record = self.meta(id).filter(|_| persist_history).and_then(|meta| {
            closed_cli_record(
                meta,
                self.codex.contains_key(&id),
                std::time::SystemTime::now(),
            )
        });
        let terminal = self.terms.get(&id).cloned();
        let meta = self.remove_impl(id, false)?;
        let cleanup = meta.clone();
        self.queue_cleanup(terminal, cleanup, record, persist_history, cx);
        Some(meta)
    }

    fn queue_cleanup(
        &mut self,
        terminal: Option<Entity<TerminalSession>>,
        cleanup: SessionMeta,
        record: Option<session_meta::ClosedCliSession>,
        persist_history: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(terminal) = &terminal {
            terminal
                .read(cx)
                .startup_cancellation()
                .store(true, std::sync::atomic::Ordering::Release);
        }
        self.pending_cleanup
            .retain(|done| !done.load(std::sync::atomic::Ordering::Acquire));
        let finished = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.pending_cleanup.push(finished.clone());
        let cleanup_errors = self.cleanup_errors.clone();
        let (done, outcome) = std::sync::mpsc::channel();
        self.history_outcomes.push(outcome);
        cx.spawn(async move |this, cx| {
            if let Some(terminal) = &terminal {
                while terminal.read_with(cx, |terminal, _| terminal.is_starting()) {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(10))
                        .await;
                }
            }
            let earlier_error = terminal.as_ref().and_then(|terminal| {
                terminal.read_with(cx, |terminal, _| {
                    terminal
                        .spawn_error()
                        .filter(|error| error.starts_with("Terminal cleanup failed:"))
                        .map(str::to_owned)
                })
            });
            let owned = terminal
                .map(|terminal| terminal.update(cx, |terminal, _| terminal.take_for_removal()));
            let result = cx
                .background_spawn(async move {
                    let (pty, actual_name) = match owned {
                        Some((pty, super::terminal_session::Backend::Tmux { name })) => {
                            (pty, Some(name))
                        }
                        Some((pty, super::terminal_session::Backend::Native)) => (pty, None),
                        None => (None, cleanup.tmux_name.clone()),
                    };
                    if let Some(name) = actual_name.as_deref().filter(|_| tmux_teardown_enabled()) {
                        tmux::with_lifecycle_lock(|| {
                            tmux::kill_session(name);
                            session_meta::delete(name);
                        });
                    }
                    let stopped = pty
                        .map_or(Ok(()), |pty| {
                            pty.terminate_and_wait()
                                .map_err(|error| format!("Terminal cleanup failed: {error}"))
                        })
                        .and_then(|()| earlier_error.map_or(Ok(()), Err));
                    if let Err(error) = &stopped {
                        cleanup_errors
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .push(error.clone());
                    }
                    let stopped_ok = stopped.is_ok();
                    let result = stopped.and_then(|()| {
                        record
                            .as_ref()
                            .map_or(Ok(()), session_meta::archive_cli_session)
                    });
                    if let Some(files) = cleanup
                        .attention
                        .as_ref()
                        .filter(|_| persist_history && stopped_ok)
                    {
                        attention::cleanup(files);
                    }
                    if let Some(path) = cleanup
                        .temp_bundle_path
                        .as_deref()
                        .filter(|_| persist_history && stopped_ok)
                    {
                        grove_core::multi_root::cleanup_path(std::path::Path::new(path));
                    }
                    finished.store(true, std::sync::atomic::Ordering::Release);
                    let _ = done.send(result.clone());
                    (record, result)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    (Some(record), Err(error)) => this.retain_cli_history(record, |_| Err(error)),
                    (None, Err(error)) => this.history_warnings.push(error),
                    (_, Ok(())) => return,
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn remove_impl(&mut self, id: SessionId, teardown: bool) -> Option<SessionMeta> {
        if let Some(cancel) = self.startup_cancellations.remove(&id) {
            cancel.store(true, std::sync::atomic::Ordering::Release);
        }
        if teardown && !cfg!(test) {
            if let Some(record) = self.meta(id).and_then(|meta| {
                closed_cli_record(
                    meta,
                    self.codex.contains_key(&id),
                    std::time::SystemTime::now(),
                )
            }) {
                self.retain_cli_history(record, session_meta::archive_cli_session);
            }
        }
        self.term_observers.remove(&id);
        self.terms.remove(&id);
        if let Some((session, handle)) = self.codex.remove(&id) {
            let (done, outcome) = handle.stop_archiving();
            self.stopped_codex.push(done);
            self.history_outcomes.push(outcome);
            // Queue explicit close before the entity's Drop queues app-shutdown
            // preservation; the actor must archive rather than keep it active.
            drop(session);
        }
        self.attention_args.remove(&id);
        let pos = self.order_index.get(&id).copied()?;
        let meta = self.order.remove(pos);
        self.reindex();
        // Reported here so no kill path can miss it (`src/gui/update/sessions.rs:261-269`).
        crate::telemetry::track(
            "session_ended",
            vec![
                ("agent", meta.agent.label().into()),
                (
                    "duration_min",
                    (meta.spawned_at.elapsed().as_secs() / 60).into(),
                ),
                ("tmux", meta.tmux.into()),
            ],
        );
        if teardown {
            if let Some(files) = meta.attention.as_ref() {
                attention::cleanup(files);
            }
            if let Some(path) = meta.temp_bundle_path.as_deref() {
                grove_core::multi_root::cleanup_path(std::path::Path::new(path));
            }
            // Without this the tmux session outlives grove and gets reattached on the next launch (`crates/grove-core/src/session.rs:522-534`); unlike iced, native children are not killpg'd here.
            if let Some(name) = meta
                .tmux_name
                .as_deref()
                .filter(|_| tmux_teardown_enabled())
            {
                tmux::with_lifecycle_lock(|| {
                    tmux::kill_session(name);
                    session_meta::delete(name);
                });
            }
        }
        Some(meta)
    }

    /// The state file to truncate when the user acknowledges this session.
    #[must_use]
    pub fn attention_files(&self, id: SessionId) -> Option<&AttentionFiles> {
        self.meta(id).and_then(|m| m.attention.as_ref())
    }

    #[must_use]
    pub fn meta(&self, id: SessionId) -> Option<&SessionMeta> {
        self.order_index
            .get(&id)
            .and_then(|index| self.order.get(*index))
    }

    #[must_use]
    pub fn session(&self, id: SessionId) -> Option<&Entity<TerminalSession>> {
        self.terms.get(&id)
    }

    /// A hidden terminal retains scrollback/model state, but not shaped GPU rows.
    pub fn release_hidden_scenes(
        &self,
        visible: &std::collections::HashSet<SessionId>,
        cx: &mut gpui::App,
    ) {
        for (id, term) in self.terms.iter().chain(&self.wt_terms) {
            if !visible.contains(id) {
                term.update(cx, |term, _| term.release_scene_cache());
            }
        }
        for (meta, term) in self.home.iter().zip(&self.home_terms) {
            if !visible.contains(&meta.id) {
                term.update(cx, |term, _| term.release_scene_cache());
            }
        }
    }

    /// Cheap reconciliation key even when a caller batches mutation notifications.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn all(&self) -> &[SessionMeta] {
        &self.order
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.order.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    /// In insertion order, matching how the tree renders them (`src/gui/view/sidebar.rs:338-355`).
    #[must_use]
    pub fn sessions_in_worktree(&self, path: &str) -> Vec<SessionId> {
        self.order
            .iter()
            .filter(|m| m.wt_path == path)
            .map(|m| m.id)
            .collect()
    }

    /// The project row's count/roll-up input (`sidebar.rs:243-248`).
    #[must_use]
    pub fn by_project(&self, name: &str) -> Vec<SessionId> {
        self.order
            .iter()
            .filter(|m| m.project == name)
            .map(|m| m.id)
            .collect()
    }

    /// The live half of a rename; the on-disk sidecar rename is a separate call (`grove_core::session_meta::rename_project`). Returns sessions updated.
    pub fn rename_project(&mut self, from: &str, to: &str) -> usize {
        if from == to {
            return 0;
        }
        let mut count = 0;
        for m in &mut self.order {
            if m.project == from {
                m.project = to.to_string();
                count += 1;
            }
            for root in &mut m.context_roots {
                if root.project == from {
                    root.project = to.to_string();
                }
            }
        }
        for meta in &self.order {
            if let Some((_, handle)) = self.codex.get(&meta.id) {
                let _ = handle.send(grove_core::codex::Action::Metadata {
                    project: meta.project.clone(),
                    roots: meta.context_roots.clone(),
                });
            }
        }
        count
    }

    /// Relabel independently only after all live primary/context paths resolve.
    pub fn rename_project_by_path(
        &mut self,
        projects: &[grove_core::storage::Project],
        path: &str,
        to: &str,
    ) -> Result<usize, String> {
        for meta in &self.order {
            grove_core::session_meta::project_owner(projects, &meta.wt_path)?;
            for root in &meta.context_roots {
                grove_core::session_meta::project_owner(projects, &root.wt_path)?;
            }
        }
        let owns = |wt: &str| {
            grove_core::session_meta::project_owner(projects, wt)
                .is_ok_and(|project| project.path == path)
        };
        let mut count = 0;
        for meta in &mut self.order {
            let mut changed = false;
            if owns(&meta.wt_path) && meta.project != to {
                meta.project = to.to_string();
                changed = true;
            }
            for root in &mut meta.context_roots {
                if owns(&root.wt_path) && root.project != to {
                    root.project = to.to_string();
                    changed = true;
                }
            }
            count += usize::from(changed);
        }
        for meta in &self.order {
            if let Some((_, handle)) = self.codex.get(&meta.id) {
                let _ = handle.send(grove_core::codex::Action::Metadata {
                    project: meta.project.clone(),
                    roots: meta.context_roots.clone(),
                });
            }
        }
        Ok(count)
    }

    #[must_use]
    pub fn home_terminals(&self) -> &[SessionMeta] {
        &self.home
    }

    #[must_use]
    pub fn home_terminal_count(&self) -> usize {
        self.home.len()
    }

    #[must_use]
    pub fn home_terminal(&self, i: usize) -> Option<&Entity<TerminalSession>> {
        self.home_terms.get(i)
    }

    /// Advancing the sequence is the caller's commitment to spawn (`src/app/terminals.rs:78-81`).
    pub fn next_home_label(&mut self) -> String {
        self.home_terminal_seq += 1;
        format!("terminal {}", self.home_terminal_seq)
    }

    /// The id space is shared with `order` so nothing can ever collide.
    pub fn next_home_id(&mut self) -> SessionId {
        self.next_id()
    }

    pub fn push_home(&mut self, meta: SessionMeta, term: Entity<TerminalSession>) {
        self.home.push(meta);
        self.home_terms.push(term);
    }

    /// The restart path (`src/app/terminals.rs:38-53`); caller must only call this after the replacement spawned successfully.
    pub fn replace_home(
        &mut self,
        i: usize,
        term: Entity<TerminalSession>,
    ) -> Option<Entity<TerminalSession>> {
        if i >= self.home_terms.len() {
            return None;
        }
        Some(std::mem::replace(&mut self.home_terms[i], term))
    }

    pub fn replace_home_background(
        &mut self,
        i: usize,
        term: Entity<TerminalSession>,
        cx: &mut Context<Self>,
    ) -> Option<Entity<TerminalSession>> {
        let meta = self.home.get(i)?.clone();
        let old = self.replace_home(i, term)?;
        self.queue_cleanup(Some(old.clone()), meta, None, false, cx);
        Some(old)
    }

    pub fn close_home_background(
        &mut self,
        i: usize,
        cx: &mut Context<Self>,
    ) -> Option<Entity<TerminalSession>> {
        let meta = self.home.get(i)?.clone();
        let old = self.close_home(i);
        self.queue_cleanup(old.clone(), meta, None, false, cx);
        old
    }

    /// Closing the last terminal leaves the home panel empty.
    pub fn close_home(&mut self, i: usize) -> Option<Entity<TerminalSession>> {
        if i >= self.home.len() {
            return None;
        }
        self.home.remove(i);
        // Pure tests record metadata only, so a missing entity here is not an error.
        (i < self.home_terms.len()).then(|| self.home_terms.remove(i))
    }

    // Shells are ported in shape from `App::wt_terminals`/`wt_active_terminal` (`src/app/terminals.rs:110-176`); native, not tmux, like home terminals (`sidebar.rs:297-301`).

    #[must_use]
    pub fn wt_shells(&self, wt_path: &str) -> &[SessionMeta] {
        self.wt.get(wt_path).map_or(&[][..], Vec::as_slice)
    }

    #[must_use]
    pub fn active_wt_shell_idx(&self, wt_path: &str) -> Option<usize> {
        self.wt_active.get(wt_path).copied()
    }

    #[must_use]
    pub fn wt_shell(&self, wt_path: &str, idx: usize) -> Option<&Entity<TerminalSession>> {
        let id = self.wt.get(wt_path)?.get(idx)?.id;
        self.wt_terms.get(&id)
    }

    pub fn worktree_shells(&self) -> impl Iterator<Item = &SessionMeta> {
        self.wt.values().flat_map(|shells| shells.iter())
    }

    pub fn remove_worktree_shells_matching_background(
        &mut self,
        matches: impl Fn(&SessionMeta) -> bool,
        cx: &mut Context<Self>,
    ) {
        let targets: Vec<_> = self
            .wt
            .iter()
            .flat_map(|(path, shells)| {
                shells
                    .iter()
                    .enumerate()
                    .rev()
                    .filter(|(_, meta)| matches(meta))
                    .map(|(idx, _)| (path.clone(), idx))
                    .collect::<Vec<_>>()
            })
            .collect();
        for (path, idx) in targets {
            self.close_wt_shell_background(&path, idx, cx);
        }
    }

    pub fn close_wt_shell_background(
        &mut self,
        wt_path: &str,
        idx: usize,
        cx: &mut Context<Self>,
    ) -> Option<Entity<TerminalSession>> {
        let meta = self.wt.get(wt_path)?.get(idx)?.clone();
        let old = self.close_wt_shell(wt_path, idx);
        self.queue_cleanup(old.clone(), meta, None, false, cx);
        old
    }

    /// Project/worktree removal also owns shells that are hidden in the UI.
    pub fn remove_worktree_shells_matching(&mut self, matches: impl Fn(&SessionMeta) -> bool) {
        let targets: Vec<_> = self
            .wt
            .iter()
            .flat_map(|(path, shells)| {
                shells
                    .iter()
                    .enumerate()
                    .rev()
                    .filter(|(_, meta)| matches(meta))
                    .map(|(idx, _)| (path.clone(), idx))
                    .collect::<Vec<_>>()
            })
            .collect();
        for (path, idx) in targets {
            self.close_wt_shell(&path, idx);
        }
    }

    /// Panel shells share the home terminals' label sequence.
    pub fn next_wt_label(&mut self) -> String {
        self.next_home_label()
    }

    pub fn push_wt_shell(
        &mut self,
        wt_path: &str,
        meta: SessionMeta,
        term: Option<Entity<TerminalSession>>,
    ) {
        let id = meta.id;
        let shells = self.wt.entry(wt_path.to_string()).or_default();
        shells.push(meta);
        let idx = shells.len() - 1;
        if let Some(term) = term {
            self.wt_terms.insert(id, term);
        }
        self.wt_active.insert(wt_path.to_string(), idx);
    }

    /// The spawn itself needs a `Context`, so it stays the caller's job (`src/app/terminals.rs:133-149`).
    #[must_use]
    pub fn wt_shells_need_spawn(&self, wt_path: &str) -> bool {
        self.wt_shells(wt_path).is_empty()
    }

    /// Out of range is a no-op, never a clamp.
    pub fn select_wt_shell(&mut self, wt_path: &str, idx: usize) {
        if idx < self.wt_shells(wt_path).len() {
            self.wt_active.insert(wt_path.to_string(), idx);
        }
    }

    /// Like the home terminal, does not respawn when the last shell closes — an empty panel is valid (`src/app/terminals.rs:172-201`).
    pub fn close_wt_shell(&mut self, wt_path: &str, idx: usize) -> Option<Entity<TerminalSession>> {
        let shells = self.wt.get_mut(wt_path)?;
        if idx >= shells.len() {
            return None;
        }
        let meta = shells.remove(idx);
        let removed = self.wt_terms.remove(&meta.id);
        let len = shells.len();
        let new_active = match self.wt_active.get(wt_path).copied() {
            Some(a) if a == idx => (len > 0).then(|| idx.min(len - 1)),
            Some(a) if a > idx => Some(a - 1),
            other => other,
        };
        match new_active {
            Some(a) => {
                self.wt_active.insert(wt_path.to_string(), a);
            }
            None => {
                self.wt_active.remove(wt_path);
            }
        }
        removed
    }

    #[cfg(test)]
    fn push_wt_meta(&mut self, wt_path: &str) {
        let id = self.next_id();
        let label = self.next_wt_label();
        self.push_wt_shell(
            wt_path,
            SessionMeta {
                id,
                project: String::new(),
                wt_path: wt_path.to_string(),
                agent: Agent::Terminal,
                context_roots: Vec::new(),
                temp_bundle_path: None,
                label,
                restored_title: None,
                spawned_at: Instant::now(),
                attention: None,
                tmux: false,
                tmux_name: None,
            },
            None,
        );
    }

    #[cfg(test)]
    fn push_home_meta(&mut self, label: String) {
        let id = self.next_id();
        self.home.push(SessionMeta {
            id,
            project: String::new(),
            wt_path: home_dir(),
            agent: Agent::Terminal,
            context_roots: Vec::new(),
            temp_bundle_path: None,
            label,
            restored_title: None,
            spawned_at: Instant::now(),
            attention: None,
            tmux: false,
            tmux_name: None,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[gpui::test]
    fn removal_cancels_pending_startup_even_when_a_view_retains_the_terminal(
        cx: &mut gpui::TestAppContext,
    ) {
        let directory = tempfile::tempdir().unwrap();
        cx.update(|cx| cx.set_global(crate::zoom::CurrentPtyDims::default()));
        let mut target = SpawnTarget::home("cancelled pending terminal".into());
        target.cwd = directory.path().to_str().unwrap().into();
        target.use_tmux = false;
        target.args = vec!["-c".into(), "printf executed > forbidden.txt".into()];
        let terminal = cx
            .new(|cx| TerminalSession::spawn_checked(&target, &[], None, Box::new(|| Ok(())), cx));
        let registry = cx.new(|_| SessionRegistry::new());
        let id = registry.update(cx, |registry, cx| {
            let id = registry.insert_meta("test".into(), target.cwd.clone(), Agent::Terminal);
            registry.attach_observed(id, terminal.clone(), None, cx);
            id
        });
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        registry.update(cx, |registry, cx| {
            registry.remove_background_for_test(id, cx);
        });
        assert!(registry.read_with(cx, |registry, _| registry.has_pending_session_cleanup()));
        // This strong handle models a cached TerminalView surviving registry removal.
        assert!(terminal.read_with(cx, |terminal, _| terminal
            .startup_cancellation()
            .load(std::sync::atomic::Ordering::Acquire)));
        while terminal.read_with(cx, |terminal, _| terminal.is_starting()) {
            assert!(std::time::Instant::now() < deadline);
            cx.run_until_parked();
            cx.executor()
                .advance_clock(std::time::Duration::from_millis(10));
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        while registry.read_with(cx, |registry, _| registry.has_pending_session_cleanup()) {
            assert!(std::time::Instant::now() < deadline);
            cx.run_until_parked();
            cx.executor()
                .advance_clock(std::time::Duration::from_millis(10));
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(!directory.path().join("forbidden.txt").exists());
        assert!(terminal.read_with(cx, |terminal, _| terminal.has_exited()));
        assert!(terminal.read_with(cx, |terminal, _| terminal.spawn_error().is_none()));
    }

    #[test]
    fn cli_history_write_failure_preserves_record_after_close_until_retry_succeeds() {
        let mut registry = SessionRegistry::new();
        let id = registry.insert_meta("Project".into(), "/project".into(), Agent::Codex);
        let record = closed_cli_record(
            registry.meta(id).unwrap(),
            false,
            std::time::SystemTime::now(),
        )
        .unwrap();
        registry.retain_cli_history(record.clone(), |_| Err("disk full".into()));
        registry.remove(id);
        assert!(registry.meta(id).is_none());
        assert_eq!(
            registry.unpersisted_cli_history(),
            std::slice::from_ref(&record)
        );
        assert!(registry.take_history_warnings()[0].contains("retained in this window"));
        assert_eq!(
            registry.retry_cli_history_with(|_| Err("disk full".into())),
            vec!["disk full"]
        );
        assert_eq!(registry.unpersisted_cli_history(), &[record]);
        assert_eq!(
            registry.retry_cli_history_with(|_| Ok(())),
            [] as [String; 0]
        );
        assert_eq!(registry.unpersisted_cli_history(), []);
    }

    #[test]
    fn cli_history_capture_excludes_native_and_standalone_terminals() {
        let mut registry = SessionRegistry::new();
        for agent in [
            Agent::Codex,
            Agent::Claude,
            Agent::OpenCode,
            Agent::Terminal,
        ] {
            let id = registry.insert_meta("Project".into(), "/project/topic".into(), agent);
            let meta = registry.meta(id).unwrap();
            let when = std::time::UNIX_EPOCH + std::time::Duration::from_secs(123);
            assert!(closed_cli_record(meta, true, when).is_none());
            let record = closed_cli_record(meta, false, when).unwrap();
            assert_eq!(record.agent, agent);
            assert_eq!(record.closed_at, 123_000);
            assert!(record
                .key
                .starts_with(&format!("cli-{}-{}-", std::process::id(), id.raw())));
            let mut standalone = meta.clone();
            standalone.project.clear();
            assert_eq!(
                closed_cli_record(&standalone, false, when).is_some(),
                agent != Agent::Terminal
            );
        }
    }

    #[test]
    fn root_binary_tests_do_not_kill_production_tmux_from_registry() {
        assert!(!tmux_teardown_enabled());
    }

    #[test]
    fn removing_test_reattach_keeps_registry_semantics_without_tmux_teardown() {
        let discovered = tmux::DiscoveredSession {
            name: "grove__registry_test_only".into(),
            pane_title: Some("Continue work".into()),
            wt_path: "/unused".into(),
            project: "unused".into(),
            label: "Terminal 1".into(),
            agent: Agent::Terminal,
            context_roots: Vec::new(),
            temp_bundle_path: None,
        };
        let mut registry = SessionRegistry::new();
        let id = registry.insert_reattached(0, &discovered);
        assert_eq!(
            registry
                .meta(id)
                .and_then(|meta| meta.restored_title.as_deref()),
            Some("Continue work")
        );
        assert_eq!(
            registry.remove(id).and_then(|meta| meta.tmux_name),
            Some(discovered.name)
        );
        assert!(registry.meta(id).is_none());
    }

    #[test]
    fn ids_are_monotonic_and_stable_across_removals() {
        let mut r = SessionRegistry::new();
        let a = r.insert_meta("p".into(), "/a".into(), Agent::Claude);
        let b = r.insert_meta("p".into(), "/a".into(), Agent::Claude);
        assert!(b > a);
        r.remove(a);
        let c = r.insert_meta("p".into(), "/a".into(), Agent::Claude);
        // The freed id is never handed out again, and `b` still means `b`.
        assert!(c > b);
        assert!(r.meta(b).is_some());
        assert!(r.meta(a).is_none());
    }

    #[test]
    fn sessions_in_worktree_keeps_insertion_order() {
        let mut r = SessionRegistry::new();
        let a = r.insert_meta("p".into(), "/a".into(), Agent::Claude);
        let other = r.insert_meta("p".into(), "/b".into(), Agent::Claude);
        let b = r.insert_meta("p".into(), "/a".into(), Agent::Codex);
        assert_eq!(r.sessions_in_worktree("/a"), vec![a, b]);
        assert_eq!(r.sessions_in_worktree("/b"), vec![other]);
        assert_eq!(
            r.sessions_in_worktree("/nope"),
            [] as [crate::entities::session_registry::SessionId; 0]
        );
    }

    #[test]
    fn removal_does_not_disturb_the_remaining_order() {
        let mut r = SessionRegistry::new();
        let a = r.insert_meta("p".into(), "/a".into(), Agent::Claude);
        let b = r.insert_meta("p".into(), "/a".into(), Agent::Claude);
        let c = r.insert_meta("p".into(), "/a".into(), Agent::Claude);
        r.remove(b);
        assert_eq!(r.sessions_in_worktree("/a"), vec![a, c]);
    }

    #[test]
    fn by_project_groups_by_name() {
        let mut r = SessionRegistry::new();
        let a = r.insert_meta("alpha".into(), "/a".into(), Agent::Claude);
        let _ = r.insert_meta("gamma".into(), "/g".into(), Agent::Claude);
        let b = r.insert_meta("alpha".into(), "/a-x".into(), Agent::Codex);
        assert_eq!(r.by_project("alpha"), vec![a, b]);
        assert_eq!(r.by_project("nope"), Vec::<SessionId>::new());
    }

    #[test]
    fn rename_project_relabels_matching_sessions_only() {
        let mut r = SessionRegistry::new();
        let a = r.insert_meta("alpha".into(), "/a".into(), Agent::Claude);
        let g = r.insert_meta("gamma".into(), "/g".into(), Agent::Claude);
        let b = r.insert_meta("alpha".into(), "/a-x".into(), Agent::Codex);

        let count = r.rename_project("alpha", "alpha-renamed");
        assert_eq!(count, 2);
        assert_eq!(r.by_project("alpha"), Vec::<SessionId>::new());
        assert_eq!(r.by_project("alpha-renamed"), vec![a, b]);
        assert_eq!(r.meta(g).map(|m| m.project.as_str()), Some("gamma"));
    }

    #[test]
    fn rename_project_is_a_noop_when_names_match() {
        let mut r = SessionRegistry::new();
        r.insert_meta("alpha".into(), "/a".into(), Agent::Claude);
        assert_eq!(r.rename_project("alpha", "alpha"), 0);
    }

    /// The label sequence never rewinds (`src/app/terminals.rs:78-81`).
    #[test]
    fn home_terminal_labels_are_sequential_and_never_reused() {
        let mut r = SessionRegistry::new();
        let first = r.next_home_label();
        r.push_home_meta(first.clone());
        let second = r.next_home_label();
        r.push_home_meta(second.clone());
        assert_eq!(first, "terminal 1");
        assert_eq!(second, "terminal 2");

        r.close_home(0);
        let third = r.next_home_label();
        assert_eq!(third, "terminal 3");
    }

    #[test]
    fn closing_the_last_home_terminal_leaves_an_empty_panel() {
        let mut r = SessionRegistry::new();
        assert_eq!(r.home_terminal_count(), 0);
        let label = r.next_home_label();
        r.push_home_meta(label);
        assert_eq!(r.home_terminal_count(), 1);
        r.close_home(0);
        assert_eq!(r.home_terminal_count(), 0);
        // Out-of-range closes are no-ops, not panics.
        assert!(r.close_home(7).is_none());
    }

    #[test]
    fn agent_labels_are_per_kind_sequences() {
        let mut r = SessionRegistry::new();
        let a = r.insert_meta("p".into(), "/a".into(), Agent::Claude);
        let b = r.insert_meta("p".into(), "/a".into(), Agent::Codex);
        let c = r.insert_meta("p".into(), "/a".into(), Agent::Claude);
        let label = |id| r.meta(id).map(|m| m.label.clone());
        assert_eq!(label(a).as_deref(), Some("claude 1"));
        assert_eq!(label(b).as_deref(), Some("codex 1"));
        assert_eq!(label(c).as_deref(), Some("claude 2"));
    }

    #[test]
    fn reattached_session_keeps_its_persisted_multi_root_context() {
        let roots = vec![
            grove_core::session_meta::ContextRoot {
                project: "portfolio".into(),
                wt_path: "/portfolio".into(),
            },
            grove_core::session_meta::ContextRoot {
                project: "api".into(),
                wt_path: "/api".into(),
            },
        ];
        let discovered = grove_core::tmux::DiscoveredSession {
            name: "grove-portfolio-claude-1".into(),
            pane_title: None,
            wt_path: "/portfolio".into(),
            project: "portfolio".into(),
            label: "claude 1".into(),
            agent: Agent::Claude,
            context_roots: roots.clone(),
            temp_bundle_path: None,
        };
        let mut registry = SessionRegistry::new();
        let id = registry.insert_reattached(0, &discovered);
        assert_eq!(
            registry.meta(id).map(|meta| &meta.context_roots),
            Some(&roots)
        );
    }

    /// The first shell is spawned on demand, and something is always selected afterward (`src/app/terminals.rs:133-149`).
    #[test]
    fn a_worktree_starts_with_no_shell_and_selects_the_first_one_added() {
        let mut r = SessionRegistry::new();
        assert!(r.wt_shells_need_spawn("/a"));
        assert_eq!(r.active_wt_shell_idx("/a"), None);

        r.push_wt_meta("/a");
        assert!(!r.wt_shells_need_spawn("/a"));
        assert_eq!(r.wt_shells("/a").len(), 1);
        assert_eq!(r.active_wt_shell_idx("/a"), Some(0));
    }

    #[test]
    fn removal_clears_only_matching_worktree_shells_and_active_indices() {
        let mut r = SessionRegistry::new();
        r.push_wt_meta("/one");
        r.push_wt_meta("/one");
        r.push_wt_meta("/two");
        r.remove_worktree_shells_matching(|meta| meta.wt_path == "/one");
        assert!(r.wt_shells("/one").is_empty());
        assert_eq!(r.active_wt_shell_idx("/one"), None);
        assert_eq!(r.wt_shells("/two").len(), 1);
        assert_eq!(r.active_wt_shell_idx("/two"), Some(0));
    }

    #[test]
    fn adding_a_shell_focuses_it_and_selection_is_bounds_checked() {
        let mut r = SessionRegistry::new();
        r.push_wt_meta("/a");
        r.push_wt_meta("/a");
        assert_eq!(r.active_wt_shell_idx("/a"), Some(1));

        r.select_wt_shell("/a", 0);
        assert_eq!(r.active_wt_shell_idx("/a"), Some(0));
        r.select_wt_shell("/a", 9);
        assert_eq!(r.active_wt_shell_idx("/a"), Some(0));
    }

    #[test]
    fn closing_shells_shifts_the_active_index_and_may_empty_the_panel() {
        let mut r = SessionRegistry::new();
        for _ in 0..3 {
            r.push_wt_meta("/a");
        }
        // Closing a shell *before* the active one shifts it down.
        r.select_wt_shell("/a", 2);
        r.close_wt_shell("/a", 0);
        assert_eq!(r.active_wt_shell_idx("/a"), Some(1));
        assert_eq!(r.wt_shells("/a").len(), 2);

        // Closing the active one refocuses whatever filled its slot.
        r.select_wt_shell("/a", 0);
        r.close_wt_shell("/a", 0);
        assert_eq!(r.active_wt_shell_idx("/a"), Some(0));

        // Closing the last one leaves an empty panel — no respawn.
        r.close_wt_shell("/a", 0);
        assert!(r.wt_shells("/a").is_empty());
        assert_eq!(r.active_wt_shell_idx("/a"), None);
        assert!(r.wt_shells_need_spawn("/a"));
        // Out-of-range closes are no-ops, not panics.
        assert!(r.close_wt_shell("/a", 4).is_none());
        assert!(r.close_wt_shell("/nope", 0).is_none());
    }

    #[test]
    fn closing_the_last_shell_clamps_the_focus_back() {
        let mut r = SessionRegistry::new();
        r.push_wt_meta("/a");
        r.push_wt_meta("/a");
        assert_eq!(r.active_wt_shell_idx("/a"), Some(1));
        r.close_wt_shell("/a", 1);
        assert_eq!(r.active_wt_shell_idx("/a"), Some(0));
    }

    /// Panels are per worktree: one path's shells never move another's.
    #[test]
    fn panels_are_keyed_per_worktree() {
        let mut r = SessionRegistry::new();
        r.push_wt_meta("/a");
        r.push_wt_meta("/b");
        r.push_wt_meta("/b");
        assert_eq!(r.wt_shells("/a").len(), 1);
        assert_eq!(r.wt_shells("/b").len(), 2);
        r.close_wt_shell("/b", 0);
        assert_eq!(r.wt_shells("/a").len(), 1);
        assert_eq!(r.active_wt_shell_idx("/a"), Some(0));
    }
}

#[cfg(test)]
mod hidden_scene_tests {
    use super::*;
    use crate::terminal_element::{GeomKey, TermScene, TermSceneKey};
    use std::rc::Rc;

    #[gpui::test]
    fn hidden_scene_release_covers_agent_home_and_worktree_terminals(
        cx: &mut gpui::TestAppContext,
    ) {
        let mut registry = SessionRegistry::new();
        let mut entries = Vec::new();
        for index in 0..6 {
            let id = registry.insert_meta("fixture".into(), "/fixture".into(), Agent::Terminal);
            let terminal = cx.new(TerminalSession::native_for_test);
            let scene = Rc::new(TermScene { rows: Vec::new() });
            terminal.update(cx, |terminal, _| {
                terminal.set_scene_cache(
                    TermSceneKey {
                        geom: GeomKey {
                            width_bits: 0,
                            height_bits: 0,
                            zoom_bits: 0,
                            theme: "fixture".into(),
                            theme_generation: 0,
                            background_bits: [0; 4],
                        },
                        damage_gen: 0,
                        display_offset: 0,
                    },
                    scene.clone(),
                );
            });
            match index {
                0 | 1 => {
                    registry.terms.insert(id, terminal.clone());
                }
                2 | 3 => {
                    registry.wt_terms.insert(id, terminal.clone());
                }
                _ => {
                    registry.home.push(registry.meta(id).unwrap().clone());
                    registry.home_terms.push(terminal.clone());
                }
            }
            entries.push((id, terminal, scene));
        }
        let visible = [entries[0].0, entries[2].0, entries[4].0]
            .into_iter()
            .collect();
        cx.update(|cx| registry.release_hidden_scenes(&visible, cx));
        for (index, (_, terminal, scene)) in entries.iter().enumerate() {
            terminal.read_with(cx, |terminal, _| {
                if index % 2 == 0 {
                    assert!(
                        Rc::ptr_eq(&terminal.scene_cache().unwrap().1, scene),
                        "visible scene is retained for every terminal owner"
                    );
                } else {
                    assert!(
                        terminal.scene_cache().is_none(),
                        "hidden scene is released for every terminal owner"
                    );
                }
                assert!(
                    !terminal.has_exited(),
                    "cache release never ends the process/model lifetime"
                );
            });
        }
        cx.update(|cx| registry.release_hidden_scenes(&std::collections::HashSet::new(), cx));
        assert!(entries.iter().all(|(_, terminal, _)| terminal
            .read_with(cx, |terminal, _| terminal.scene_cache().is_none())));
    }
}
