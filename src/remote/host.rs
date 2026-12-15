use super::*;
use crate::{runtime::Runtime, settings::SettingsState};
use gpui::{App, Entity};
use grove_core::{
    agent::Agent,
    provider::{self, Action},
};

fn can_finish(access: Access, native: bool) -> bool {
    access == Access::Development || (native && access == Access::Agents)
}

#[test]
fn finish_session_requires_control_and_development_for_terminals() {
    assert_eq!(Op::FinishSession.access(), Access::Agents);
    for native in [false, true] {
        assert!(!can_finish(Access::View, native));
        assert_eq!(can_finish(Access::Agents, native), native);
        assert!(can_finish(Access::Development, native));
    }
}

// Linked worktrees can live outside both the project and Grove's managed
// directory. Resolve against *all* registered roots before applying a grant.
pub(super) fn checkout_owner(
    projects: &[grove_core::storage::Project],
    path: &str,
    mut registered: impl FnMut(usize) -> bool,
) -> Option<usize> {
    if let Some(idx) = projects.iter().position(|p| p.path == path) {
        return Some(idx);
    }
    let mut matches = (0..projects.len()).filter(|i| registered(*i));
    if let Some(idx) = matches.next() {
        return matches.next().is_none().then_some(idx);
    }
    grove_core::storage::project_for_worktree_path(projects, path).map(|(idx, _)| idx)
}

#[test]
fn external_worktree_uses_unique_owner_and_respects_registered_roots() {
    let projects: Vec<grove_core::storage::Project> =
        serde_json::from_str(r#"[{"name":"a","path":"/a"},{"name":"b","path":"/b"}]"#).unwrap();
    assert_eq!(checkout_owner(&projects, "/outside", |i| i == 1), Some(1));
    assert_eq!(checkout_owner(&projects, "/outside", |_| true), None);
    assert_eq!(checkout_owner(&projects, "/outside", |_| false), None);
    assert_eq!(checkout_owner(&projects, "/b", |_| true), Some(1));
}
impl Host {
    fn finish(&mut self, peer: &str, id: &str, success: bool) {
        if let Some(r) = self
            .receipts
            .iter_mut()
            .find(|r| r.peer == peer && r.id == id)
        {
            r.outcome = if success { "Dispatched" } else { "Rejected" }.into();
        }
    }
    pub fn persist_activity(records: &std::collections::VecDeque<Receipt>) -> Result<()> {
        write_atomic_private(
            &config_dir()?.join("machine-activity.json"),
            &serde_json::to_vec(records)?,
        )?;
        Ok(())
    }
    pub fn handle(&mut self, runtime: &Entity<Runtime>, event: Event, cx: &mut App) {
        match event {
            Event::CodeAttempt(_, _) => {}
            Event::Nearby(request) => {
                let _ = request.reply.send(false);
            }
            Event::Finished(peer, id, ok) => self.finish(&peer, &id, ok),
            Event::Join(peer, code, connection, reply) => {
                let grant = if connection.active() {
                    self.join(&peer, &code)
                } else {
                    None
                };
                if grant.is_some() {
                    let flags = self.connections.entry(peer).or_default();
                    flags.retain(|flag| flag.strong_count() > 0);
                    flags.push(Arc::downgrade(&connection.enabled));
                }
                let _ = reply.send(grant);
            }
            Event::Call(peer, connection, req, reply) => {
                let req = *req;
                if !connection.active()
                    || !self.book.grants.contains_key(&peer)
                    || self.listener.is_none()
                {
                    let _ = reply.send(Response::Denied);
                    return;
                }
                let grant = match self.authorize(&peer, &connection.id, &req) {
                    Ok(g) => g,
                    Err(e) => {
                        let _ = reply.send(Response::Error(e.to_string()));
                        return;
                    }
                };
                if let Op::Receipt(id) = &req.op {
                    if let Some(sid) = self.launches.get(&(peer.clone(), id.clone())) {
                        let _ = reply.send(Response::Started(
                            self.generation.clone(),
                            *sid,
                            id.clone(),
                        ));
                        return;
                    }
                    let outcome = self
                        .receipts
                        .iter()
                        .find(|r| r.peer == peer && r.id == *id)
                        .map_or("Outcome unknown", |r| r.outcome.as_str());
                    let _ = reply.send(Response::Done(format!(
                        "Previous action · {outcome}. Check host state before repeating."
                    )));
                    return;
                }
                let id = if req.op.passive() {
                    String::new()
                } else {
                    req.id.clone()
                };
                let response = self.dispatch(runtime, &grant, connection, req, reply.clone(), cx);
                if !id.is_empty() && !matches!(response, Ok(None)) {
                    if let Ok(Some(Response::Started(_, sid, _))) = &response {
                        self.launches.insert((peer.clone(), id.clone()), *sid);
                        if self.launches.len() > 512 {
                            self.launches.retain(|(p, i), _| {
                                self.receipts.iter().any(|r| r.peer == *p && r.id == *i)
                            });
                        }
                    }
                    self.finish(&peer, &id, response.is_ok());
                }
                match response {
                    Ok(None) => (),
                    Ok(Some(value)) => {
                        let _ = reply.send(value);
                    }
                    Err(e) => {
                        let _ = reply.send(Response::Error(e.to_string()));
                    }
                }
            }
        }
    }
    fn dispatch(
        &self,
        runtime: &Entity<Runtime>,
        grant: &Grant,
        connection: Connection,
        req: Request,
        reply: mpsc::Sender<Response>,
        cx: &mut App,
    ) -> Result<Option<Response>> {
        let store = &cx.global::<SettingsState>().store;
        let workspace = store
            .workspaces
            .rows
            .iter()
            .find(|w| w.id == grant.workspace)
            .context("Workspace removed")?;
        let projects = store
            .workspace_projects(grant.workspace)
            .map(|(_, p)| p)
            .collect::<Vec<_>>();
        let reg = runtime.read(cx).registry.read(cx);
        let mut t = req.target;
        if let Op::Catalog {
            project, checkout, ..
        } = &req.op
        {
            t.project = project.clone();
            t.checkout = checkout.clone();
            t.session = 0;
        }
        let rt = runtime.read(cx);
        let tree = rt.tree.read(cx);
        let active = rt.state.read(cx).proj_idx();
        let owner_of = |path: &str| {
            checkout_owner(&store.projects, path, |idx| {
                tree.worktrees_for_project(idx, active)
                    .iter()
                    .any(|wt| wt.path == path)
            })
            .map(|idx| &store.projects[idx])
        };
        let visible = reg
            .all()
            .iter()
            .filter(|m| {
                let Some(owner) = owner_of(&m.wt_path) else {
                    return false;
                };
                projects.iter().any(|p| p.path == owner.path)
                    && m.context_roots.iter().all(|root| {
                        owner_of(&root.wt_path)
                            .is_some_and(|owner| projects.iter().any(|p| p.path == owner.path))
                    })
            })
            .collect::<Vec<_>>();
        let selected = visible
            .iter()
            .find(|m| m.id.raw() == t.session && t.generation == self.generation)
            .copied();
        if let Some(selected) = selected {
            ensure!(selected.wt_path == t.checkout, "Session checkout changed");
        }
        let native = selected.and_then(|m| reg.codex(m.id)).cloned();
        let runs = runtime
            .read(cx)
            .script_runs
            .iter()
            .filter(|run| projects.iter().any(|p| p.path == run.project_path))
            .collect::<Vec<_>>();
        let terminal = selected
            .and_then(|m| reg.session(m.id))
            .cloned()
            .or_else(|| {
                runs.iter()
                    .find(|run| t.generation == self.generation && u64::MAX - run.id == t.session)
                    .map(|run| run.terminal.clone())
            });
        let project = projects.iter().find(|p| p.path == t.project).copied();
        if matches!(req.op, Op::Inspect | Op::InspectDelta) {
            let delta = matches!(req.op, Op::InspectDelta);
            let mut s = State {
                parity: true,
                history_support: grant.access == Access::Development,
                artifact_support: true,
                attachment_support: grant.access >= Access::Agents,
                generation: self.generation.clone(),
                workspace: workspace.name.clone(),
                detailed_catalogs: true,
                projects: projects.iter().map(|p| p.path.clone()).collect(),
                ..Default::default()
            };
            s.computer = computer_name();
            let rt = runtime.read(cx);
            let active = rt.state.read(cx).proj_idx();
            for (idx, p) in store.workspace_projects(grant.workspace) {
                let mut trees = vec![(p.path.clone(), "Main checkout".to_owned())];
                for wt in rt.tree.read(cx).worktrees_for_project(idx, active) {
                    if wt.path == p.path {
                        if !wt.branch.is_empty() {
                            trees[0].1 = wt.branch.clone()
                        }
                    } else {
                        trees.push((wt.path.clone(), wt.branch.clone()))
                    }
                }
                s.checkouts.insert(p.path.clone(), trees);
                if grant.access == Access::Development {
                    let scripts: Vec<_> = p
                        .scripts
                        .effective_entries()
                        .into_iter()
                        .filter(|entry| {
                            matches!(
                                entry.kind,
                                grove_core::storage::ProjectActionKind::Shell { .. }
                            )
                        })
                        .map(|entry| (entry.id, entry.name))
                        .collect();
                    if !scripts.is_empty() {
                        s.project_scripts.insert(p.path.clone(), scripts);
                    }
                }
                if grant.access >= Access::Agents {
                    if let Some(selected) = &p.dashboard_model {
                        s.dashboard_models.insert(p.path.clone(), selected.clone());
                    }
                }
            }
            if grant.access >= Access::Agents && crate::runtime::native_codex_enabled(store, None) {
                for (agent, name) in [(Agent::Codex, "Codex"), (Agent::Claude, "Claude")] {
                    if agent.available() && !rt.provider_updates.read(cx).is_updating(agent) {
                        s.agents.push(name.into())
                    }
                }
            }
            if let Ok(catalogs) = self.catalogs.lock() {
                for (path, _) in s.checkouts.values().flatten() {
                    for agent in &s.agents {
                        let key = format!("{agent}:{path}");
                        if let Some(names) = catalogs.get(&key) {
                            s.models.insert(key, names.clone());
                        }
                    }
                }
            }
            for m in visible.iter().take(512) {
                let session = reg.codex(m.id).map(|e| &e.read(cx).state);
                if session.is_none() && grant.access < Access::Development {
                    continue;
                }
                if let Some(native) = session {
                    s.activity.insert(m.id.raw(), native.status.label().into());
                    if grant.access >= Access::Agents {
                        let models = s
                            .models
                            .entry(format!(
                                "{}:{}",
                                if native.saved.provider.label() == "Claude Code" {
                                    "Claude"
                                } else {
                                    "Codex"
                                },
                                m.wt_path
                            ))
                            .or_default();
                        for name in native
                            .models
                            .iter()
                            .filter_map(|v| v["model"].as_str())
                            .take(100)
                        {
                            if !models.iter().any(|v| v == name) {
                                models.push(name.to_owned())
                            }
                        }
                    }
                }
                let title = session
                    .and_then(|s| s.saved.title.clone())
                    .unwrap_or_else(|| m.label.clone());
                let project = owner_of(&m.wt_path)
                    .map(|p| p.path.clone())
                    .unwrap_or_default();
                let branch = s
                    .checkouts
                    .get(&project)
                    .and_then(|trees| trees.iter().find(|(path, _)| path == &m.wt_path))
                    .map(|(_, branch)| branch.clone())
                    .filter(|branch| !branch.is_empty())
                    .unwrap_or_else(|| crate::paths::path_basename(&m.wt_path));
                // A card needs only counts. Do not reconstruct task history for every
                // session on every poll or transmit task descriptions in the inventory.
                let tasks = session
                    .and_then(|snap| {
                        snap.saved
                            .items
                            .iter()
                            .rev()
                            .find(|item| grove_core::tasks::is_checklist(item))
                    })
                    .and_then(|item| grove_core::tasks::current(std::slice::from_ref(item)))
                    .map(|list| (list.done(), list.total()));
                if can_finish(grant.access, session.is_some()) {
                    s.finishable_sessions.push(m.id.raw());
                }
                s.session_cards.insert(
                    m.id.raw(),
                    SessionCard {
                        project: m.project.clone(),
                        identity: store.project_appearance(&project).current(),
                        title: title.clone(),
                        branch,
                        agent: m.agent,
                        status: session
                            .map_or("Terminal", |snap| snap.session_status())
                            .into(),
                        tasks,
                    },
                );
                s.sessions.push((
                    m.id.raw(),
                    format!(
                        "{} · {} · {}",
                        m.project,
                        session.map_or("Terminal", |s| s.saved.provider.label()),
                        title
                    ),
                    m.wt_path.clone(),
                    project,
                ));
            }
            s.selected = t.session;
            if grant.access == Access::Development {
                for run in &runs {
                    s.sessions.push((
                        u64::MAX - run.id,
                        format!("Script · {}", run.name),
                        run.checkout_path.clone(),
                        run.project_path.clone(),
                    ));
                }
            }
            if let Some(p) = project {
                s.scripts = s.project_scripts.get(&p.path).cloned().unwrap_or_default();
            }
            if let Some(native) = native {
                let history_allowed = owner_of(&t.checkout).is_some_and(|p| p.path == t.project)
                    && native.read(cx).state.saved.cwd == t.checkout;
                if history_allowed && !native.read(cx).history_ready() {
                    native.update(cx, |session, cx| session.load_remote_history(cx));
                }
                let session = native.read(cx);
                let snap = &session.state;
                if grant.access >= Access::Agents {
                    let key =
                        side_chat::Key::new(&connection.peer, grant.workspace, &t, &snap.saved);
                    s.draft_identity = key.identity();
                    s.side_chat = Some(self.side_chats.borrow_mut().snapshot(&key));
                    s.prompt_receipts = self.submissions.observe(&connection.peer, t.session, snap);
                }
                s.artifact_revision = artifacts::revision(snap);
                s.turn = snap.turn_id.clone();
                let mut conversation = if delta {
                    ConversationState::capture_for_poll(snap, grant.access, false)
                } else {
                    ConversationState::capture(snap, grant.access)
                };
                if grant.access >= Access::Agents {
                    conversation.queued =
                        self.submissions.queued(&connection.peer, t.session, snap);
                    conversation.queue = self.submissions.queue_state(
                        &connection.peer,
                        t.session,
                        snap,
                        &mut conversation.queued,
                    );
                }
                if !history_allowed || !session.history_ready() {
                    // Zero is reserved for snapshots with no fetchable history.
                    conversation.revision = 0;
                    s.artifact_support = false;
                    if !history_allowed {
                        conversation.status = provider::Status::Failed;
                        conversation.error = Some("Session unavailable".into());
                    } else if session.history_failed() {
                        conversation.status = provider::Status::Failed;
                        conversation.error =
                            Some("Could not load saved history on the host.".into());
                    } else {
                        conversation.status = provider::Status::Starting;
                    }
                }
                s.conversation = Some(Box::new(conversation));
                s.first_prompt = snap
                    .saved
                    .items
                    .iter()
                    .find(|i| i["type"] == "userMessage")
                    .map(|i| prompt_digest(&provider::item_text(i)));
                if delta {
                    return Ok(Some(Response::State(Box::new(s))));
                }
                let mut lines = Vec::new();
                let mut bytes = 0;
                for item in snap.saved.items.iter().rev().take(100) {
                    if !matches!(
                        item["type"].as_str(),
                        Some("userMessage" | "agentMessage" | "plan" | "providerNotice")
                    ) {
                        continue;
                    }
                    let text = provider::item_text(item);
                    if text.is_empty() {
                        continue;
                    }
                    let line = format!(
                        "{}\n{}",
                        if item["type"] == "userMessage" {
                            "You"
                        } else {
                            "Agent"
                        },
                        text.chars().take(16000).collect::<String>()
                    );
                    bytes += line.len();
                    lines.push(line);
                    if bytes > 64000 {
                        break;
                    }
                }
                lines.reverse();
                s.text = format!("{}\n\n{}", snap.session_status(), lines.join("\n\n"));
                if let Some(error) = &snap.error {
                    s.text.push_str(&format!("\n{error}"));
                }
                if let Some(tasks) = grove_core::tasks::current(&snap.saved.items) {
                    for task in tasks.tasks.iter().take(64) {
                        s.text.push_str(&format!(
                            "\n{} · {}",
                            task.status.as_str(),
                            task.step.chars().take(256).collect::<String>()
                        ));
                    }
                }
                if grant.access >= Access::Agents {
                    if let Some(a) = snap.approvals.first() {
                        let details = if a.get("claudeInput").is_some() {
                            &a["claudeInput"]
                        } else {
                            &a["params"]
                        };
                        let detail = serde_json::to_string_pretty(details)?;
                        if detail.len() <= 16384 && !details.is_null() {
                            s.approval = Some((snap.interaction_epoch, a["id"].clone(), detail))
                        } else {
                            s.text.push_str("\nReview approval on host.")
                        }
                    }
                    if let Some(q) = snap.questions.first() {
                        if q.questions.len() == 1 && !q.questions[0].secret {
                            let question = &q.questions[0];
                            s.question = Some((
                                snap.interaction_epoch,
                                q.id.clone(),
                                format!(
                                    "{}\n{}",
                                    question.text,
                                    question
                                        .options
                                        .iter()
                                        .map(|o| o.label.as_str())
                                        .collect::<Vec<_>>()
                                        .join(" · ")
                                ),
                            ));
                        } else {
                            s.text.push_str("\nAnswer this request on the host.")
                        }
                    }
                }
            } else if let Some(term) = terminal {
                ensure!(grant.access == Access::Development);
                s.terminal = true;
                s.terminal_frame = term.read(cx).remote_viewport(0);
                if matches!(
                    term.read(cx).backend(),
                    crate::entities::terminal_session::Backend::Tmux { .. }
                ) {
                    // The real history length is queried on demand only.
                    if let Some(frame) = &mut s.terminal_frame {
                        frame.history = crate::terminal::mouse::SCROLLBACK_LINES;
                    }
                }
                s.app_cursor = term.read(cx).app_cursor();
                s.text = term.update(cx, |term, _| term.tail_contents(120));
            }
            return Ok(Some(Response::State(Box::new(s))));
        }
        match req.op {
            Op::History { base, offset } => {
                let session = native.context("Session unavailable")?.read(cx);
                ensure!(
                    session.history_ready()
                        && owner_of(&t.checkout).is_some_and(|p| p.path == t.project)
                        && session.state.saved.cwd == t.checkout,
                    "Session unavailable"
                );
                let snapshot = (offset == 0).then(|| session.state.clone());
                let scope = artifacts::Scope::new(grant, t.session, &session.state.saved);
                let access = grant.access;
                cx.background_executor()
                    .spawn(async move {
                        let response = connection
                            .history
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .serve(scope, access, base, offset, snapshot.as_ref())
                            .unwrap_or_else(|e| Response::Error(e.to_string()));
                        let _ = reply.send(response);
                    })
                    .detach();
                return Ok(None);
            }
            Op::Suggest(query) => {
                ensure!(
                    query.len() <= 1024
                        && native.is_some()
                        && owner_of(&t.checkout).is_some_and(|p| p.path == t.project),
                    "Checkout unavailable"
                );
                cx.background_executor()
                    .spawn(async move {
                        let choices = crate::views::file_choices(&t.checkout, &query);
                        let _ = reply.send(Response::Suggestions(query, choices));
                    })
                    .detach();
                return Ok(None);
            }
            Op::Session(SessionCommand::Rewind { id, files }) => {
                let native = native.context("Session unavailable")?;
                let snap = &native.read(cx).state;
                ensure!(
                    t.turn == snap.turn_id && snap.saved.cwd == t.checkout,
                    "Conversation changed"
                );
                let index = session::position(snap, &id)?;
                let checkpoint = snap.rewind_target(index).map_err(anyhow::Error::msg)?;
                let reservation = if files {
                    if let Some(error) = snap.rewind_files_unavailable(index) {
                        bail!(error);
                    }
                    let roots = checkpoint.files.context("Checkpoint unavailable")?.roots();
                    for other in reg.all().iter().filter(|m| m.id.raw() != t.session) {
                        for path in std::iter::once(&other.wt_path)
                            .chain(other.context_roots.iter().map(|r| &r.wt_path))
                        {
                            let Ok(path) = std::path::Path::new(path).canonicalize() else {
                                continue;
                            };
                            let paths = grove_core::checkpoint::repository_roots(
                                std::slice::from_ref(&path),
                            )
                            .unwrap_or_else(|_| vec![path]);
                            ensure!(
                                !roots.iter().any(|r| paths
                                    .iter()
                                    .any(|p| p.starts_with(r) || r.starts_with(p))),
                                "Another session uses this checkout"
                            );
                        }
                    }
                    Some(
                        grove_core::checkpoint::acquire_restore(&roots)
                            .map_err(anyhow::Error::msg)?,
                    )
                } else {
                    None
                };
                native.update(cx, |s, cx| {
                    s.send(
                        Action::RemoteRewind {
                            index,
                            message_id: id,
                            reservation,
                        },
                        cx,
                    )
                });
            }
            Op::Plan(token, artifacts::plan::Command::Change(action)) => {
                use artifacts::plan::ChangeAction;
                use grove_core::{
                    change_artifacts::ResultDocument as D, change_description::Scope,
                };
                let source = selected.context("Missing session")?.id;
                let session = native.context("Session unavailable")?.read(cx);
                ensure!(
                    grant.access == Access::Development
                        && !session.awaiting_restore()
                        && session.state.saved.cwd == t.checkout
                        && owner_of(&t.checkout).is_some_and(|p| p.path == t.project),
                    "Session unavailable"
                );
                let saved = session.state.saved.clone();
                let runtime = runtime.clone();
                let generation = self.generation.clone();
                let workspace = grant.workspace;
                let job = cx
                    .background_executor()
                    .spawn(async move { artifacts::plan::resolve(&saved, &token) });
                cx.spawn(async move |cx| {
                    let document = job.await;
                    let result = cx.update(|cx| -> Result<Option<Response>> {
                        let doc = document?;
                        ensure!(
                            connection.active()
                                && cx
                                    .global::<SettingsState>()
                                    .store
                                    .workspace_projects(workspace)
                                    .any(|(_, p)| p.path == t.project),
                            "Session unavailable"
                        );
                        let session = runtime
                            .read(cx)
                            .registry
                            .read(cx)
                            .codex(source)
                            .cloned()
                            .context("Missing session")?;
                        let snap = &session.read(cx).state;
                        ensure!(
                            snap.saved.cwd == t.checkout
                                && snap.turn_id == t.turn
                                && !snap.provider_work_active(),
                            "Session changed or busy"
                        );
                        match action {
                            ChangeAction::Publish(body) => {
                                let D::Description(description) = doc else {
                                    bail!("No PR description")
                                };
                                ensure!(
                                    matches!(description.snapshot.scope, Scope::PullRequest { .. })
                                        && !body.trim().is_empty()
                                        && body.len() <= 65536,
                                    "Invalid PR description"
                                );
                                let reply = reply.clone();
                                cx.background_executor()
                                    .spawn(async move {
                                        let result =
                                            grove_core::change_description_store::Store::open()
                                                .and_then(|store| {
                                                    if !connection.active() {
                                                        return Err("Connection closed".into());
                                                    }
                                                    store.publish_current(
                                                        std::path::Path::new(&t.checkout),
                                                        &description,
                                                        &body,
                                                    )
                                                });
                                        let _ = reply.send(match result {
                                            Ok(()) => {
                                                Response::Done("PR description updated".into())
                                            }
                                            Err(e) => Response::Error(e),
                                        });
                                    })
                                    .detach();
                                Ok(None)
                            }
                            ChangeAction::Regenerate => {
                                let id = crate::views::sidebar::remote_workflow::start(
                                    &runtime,
                                    source,
                                    matches!(doc, D::Review(_)),
                                    doc.snapshot().scope.clone(),
                                    cx,
                                )
                                .map_err(anyhow::Error::msg)?;
                                Ok(Some(Response::Started(generation, id.raw(), req.id)))
                            }
                            ChangeAction::Feedback(text) => {
                                ensure!(
                                    !attachments::occupied(&snap.saved)
                                        && !text.trim().is_empty()
                                        && text.len() <= 65536,
                                    "Check feedback and host draft"
                                );
                                let text = format!(
                                    "Feedback on {} (snapshot {}):\n\n{}",
                                    doc.title(),
                                    doc.snapshot().fingerprint,
                                    text
                                );
                                session.update(cx, |s, cx| {
                                    s.send(grove_core::provider::Action::Prompt(text), cx)
                                });
                                Ok(Some(Response::Done("Feedback dispatched".into())))
                            }
                        }
                    });
                    if let Some(response) =
                        result.unwrap_or_else(|e| Some(Response::Error(e.to_string())))
                    {
                        let _ = reply.send(response);
                    }
                })
                .detach();
                return Ok(None);
            }
            Op::Session(SessionCommand::Changes(text)) => {
                let source = selected.context("Session unavailable")?.id;
                let snap = &native.context("Session unavailable")?.read(cx).state;
                ensure!(
                    snap.saved.cwd == t.checkout
                        && owner_of(&t.checkout).is_some_and(|p| p.path == t.project),
                    "Session changed"
                );
                let (review, scope) = session::workflow(&text)?;
                if let Some(scope) = scope {
                    let id = crate::views::sidebar::remote_workflow::start(
                        runtime, source, review, scope, cx,
                    )
                    .map_err(anyhow::Error::msg)?;
                    return Ok(Some(Response::Started(
                        self.generation.clone(),
                        id.raw(),
                        req.id,
                    )));
                }
                let runtime = runtime.clone();
                let generation = self.generation.clone();
                let workspace = grant.workspace;
                let path = t.checkout.clone();
                let job = cx
                    .background_executor()
                    .spawn(async move { session::attached(&path) });
                cx.spawn(async move |cx| {
                    let scope = job.await;
                    let result = cx.update(|cx| -> Result<Response> {
                        ensure!(
                            connection.active()
                                && cx
                                    .global::<SettingsState>()
                                    .store
                                    .workspace_projects(workspace)
                                    .any(|(_, p)| p.path == t.project),
                            "Session unavailable"
                        );
                        let reg = runtime.read(cx).registry.read(cx);
                        ensure!(
                            reg.codex(source)
                                .is_some_and(|s| s.read(cx).state.saved.cwd == t.checkout),
                            "Checkout changed"
                        );
                        let id = crate::views::sidebar::remote_workflow::start(
                            &runtime,
                            source,
                            review,
                            scope.map_err(anyhow::Error::msg)?,
                            cx,
                        )
                        .map_err(anyhow::Error::msg)?;
                        Ok(Response::Started(generation, id.raw(), req.id))
                    });
                    let _ = reply.send(result.unwrap_or_else(|e| Response::Error(e.to_string())));
                })
                .detach();
                return Ok(None);
            }
            Op::Session(SessionCommand::Fork { id, restore }) => {
                let source = selected.context("Session unavailable")?.id;
                let snap = &native.context("Session unavailable")?.read(cx).state;
                ensure!(
                    t.turn == snap.turn_id && snap.saved.cwd == t.checkout,
                    "Conversation changed"
                );
                let boundary = session::position(snap, &id)? + usize::from(!restore);
                ensure!(
                    snap.can_fork_at(boundary, restore)
                        && (!restore || snap.saved.items[boundary]["type"] == "userMessage"),
                    "Fork unavailable"
                );
                // The initiating controller restores the selected message privately.
                let fork = runtime
                    .update(cx, |rt, cx| rt.fork_session(source, boundary, false, cx))
                    .map_err(anyhow::Error::msg)?;
                return Ok(Some(Response::Started(
                    self.generation.clone(),
                    fork.raw(),
                    req.id,
                )));
            }
            Op::FinishSession => {
                let meta = selected.context("Session unavailable")?;
                ensure!(
                    owner_of(&meta.wt_path).is_some_and(|p| p.path == t.project),
                    "Session project changed"
                );
                ensure!(can_finish(grant.access, native.is_some()), "Access denied");
                let id = meta.id;
                runtime.update(cx, |rt, cx| rt.kill_session(id, cx));
            }
            Op::Archive(request) => {
                ensure!(
                    grant.access >= Access::Agents
                        && native.is_some()
                        && owner_of(&t.checkout).is_some_and(|p| p.path == t.project),
                    "Checkout unavailable"
                );
                archive::dispatch(runtime, grant, connection, t, req.id, request, reply, cx);
                return Ok(None);
            }
            Op::Artifacts(request) => {
                let session = native.context("Session unavailable")?.read(cx);
                ensure!(
                    session.history_ready()
                        && owner_of(&t.checkout).is_some_and(|p| p.path == t.project)
                        && session.state.saved.cwd == t.checkout,
                    "Session unavailable"
                );
                let saved = &session.state.saved;
                let scope = artifacts::Scope::new(grant, t.session, saved);
                // Only the first request of each operation needs a session snapshot.
                let snapshot = request.starts().then(|| saved.clone());
                cx.background_executor()
                    .spawn(async move {
                        let result =
                            artifacts::serve(&connection, scope, request, snapshot.as_ref());
                        let _ = reply.send(result);
                    })
                    .detach();
                return Ok(None);
            }
            Op::Repository(op) => {
                let p = project.context("Select a host project")?.clone();
                if matches!(op, Repo::Remove) {
                    ensure!(
                        reg.sessions_in_worktree(&t.checkout).is_empty()
                            && !runs.iter().any(|run| run.checkout_path == t.checkout),
                        "Close sessions before removing this checkout"
                    );
                }
                let refresh = matches!(op, Repo::Create(_) | Repo::Remove | Repo::Worktrees);
                let rt = runtime.downgrade();
                let path = p.path.clone();
                let job = cx.background_executor().spawn(async move {
                    let result = checkout::run(&p, &t, op)
                        .unwrap_or_else(|e| Response::Error(e.to_string()));
                    let inventory = refresh
                        .then(|| grove_core::git::list_worktrees_checked(&p.path).ok())
                        .flatten();
                    (result, inventory)
                });
                cx.spawn(async move |cx| {
                    let (result, inventory) = job.await;
                    if let Some(inventory) = inventory {
                        let _ = rt.update(cx, |rt, cx| {
                            let Some(idx) = cx
                                .global::<SettingsState>()
                                .store
                                .projects
                                .iter()
                                .position(|p| p.path == path)
                            else {
                                return;
                            };
                            let active = rt.state.read(cx).proj_idx();
                            rt.tree.update(cx, |tree, cx| {
                                tree.register_project_worktrees(idx, active, inventory);
                                cx.notify()
                            });
                        });
                    }
                    let _ = reply.send(result);
                })
                .detach();
                return Ok(None);
            }
            Op::Launch(_)
            | Op::Script(_)
            | Op::Snippet { .. }
            | Op::Start { .. }
            | Op::Catalog { .. } => {
                let p = project.context("Select a host project")?.clone();
                if matches!(&req.op, Op::Launch(agent) if agent != "Terminal") {
                    ensure!(
                        crate::runtime::native_codex_enabled(store, None),
                        "Enable native agents on the host"
                    );
                }
                let active = runtime.read(cx).state.read(cx).proj_idx();
                let tree = runtime.read(cx).tree.read(cx);
                let idx = store
                    .projects
                    .iter()
                    .position(|x| x.path == p.path)
                    .context("Missing project")?;
                ensure!(
                    owner_of(&t.checkout).is_some_and(|owner| owner.path == p.path),
                    "Checkout does not belong to the shared project"
                );
                ensure!(
                    t.checkout == p.path
                        || tree
                            .worktrees_for_project(idx, active)
                            .iter()
                            .any(|w| w.path == t.checkout),
                    "Checkout unavailable on host"
                );
                ensure!(
                    std::path::Path::new(&t.checkout).is_dir(),
                    "Worktree no longer exists"
                );
                if let Op::Catalog {
                    agent,
                    detailed,
                    refresh,
                    ..
                } = &req.op
                {
                    use grove_core::codex::{Provider, SavedSession};
                    let provider = match agent.as_str() {
                        "Claude" => Provider::Claude,
                        "Codex" => Provider::Codex,
                        _ => anyhow::bail!("Unknown agent"),
                    };
                    ensure!(
                        crate::runtime::native_codex_enabled(store, None)
                            && provider.agent().available(),
                        "Agent unavailable"
                    );
                    let saved = SavedSession::empty(random(), provider, p.name, t.checkout.clone());
                    let args = crate::views::sidebar::dashboard::dashboard_launch_args(
                        &saved, provider, cx,
                    );
                    if *detailed {
                        let refresh = *refresh;
                        thread::spawn(move || {
                            let discover = if refresh {
                                grove_core::composer_catalog::retry
                            } else {
                                grove_core::composer_catalog::discover
                            };
                            let response = match discover(saved, args) {
                                Ok(snapshot) => {
                                    let catalog = ModelCatalog::from_snapshot(&snapshot);
                                    if serde_json::to_vec(&catalog)
                                        .is_ok_and(|bytes| bytes.len() < 1_048_576)
                                    {
                                        Response::Catalog(Box::new(catalog))
                                    } else {
                                        Response::Error(
                                            "The host catalog exceeds the transfer limit.".into(),
                                        )
                                    }
                                }
                                Err(_) => Response::Error(
                                    "Check the agent sign-in on the other computer.".into(),
                                ),
                            };
                            let _ = reply.send(response);
                        });
                        return Ok(None);
                    }
                    let key = format!("{agent}:{}", t.checkout);
                    let catalogs = self.catalogs.clone();
                    thread::spawn(move || {
                        let response =
                            match grove_core::composer_catalog::discover_models(saved, args) {
                                Ok(values) => {
                                    let names = values
                                        .iter()
                                        .filter_map(|m| m["model"].as_str())
                                        .filter(|m| m.len() <= 256)
                                        .take(100)
                                        .map(str::to_owned)
                                        .collect();
                                    if let Ok(mut catalogs) = catalogs.lock() {
                                        if catalogs.len() >= 32 {
                                            catalogs.clear()
                                        }
                                        catalogs.insert(key, names);
                                    }
                                    Response::Done("Models refreshed".into())
                                }
                                Err(_) => Response::Error(
                                    "Check the agent sign-in on the other computer.".into(),
                                ),
                            };
                        let _ = reply.send(response);
                    });
                    return Ok(None);
                }
                if let Op::Start {
                    settings,
                    agent,
                    model,
                    prompt,
                } = req.op
                {
                    ensure!(
                        crate::runtime::native_codex_enabled(store, None),
                        "Enable native agents on the host"
                    );
                    let agent = match agent.as_str() {
                        "Codex" => Agent::Codex,
                        "Claude" => Agent::Claude,
                        _ => anyhow::bail!("Unknown provider"),
                    };
                    ensure!(
                        agent.available()
                            && !runtime
                                .read(cx)
                                .provider_updates
                                .read(cx)
                                .is_updating(agent),
                        "Provider not installed on this computer"
                    );
                    let batch = connection.upload.clone().unwrap_or_default();
                    let prompt = batch.prompt(prompt);
                    grove_core::codex::validate_prompt(&prompt, &batch.images)
                        .map_err(anyhow::Error::msg)?;
                    ensure!(
                        model.as_ref().is_none_or(|m| m.len() <= 256),
                        "Invalid model"
                    );
                    let prior = reg.all().iter().map(|m| m.id).collect::<Vec<_>>();
                    ensure!(
                        runtime.update(cx, |rt, cx| rt.spawn_session_in(
                            p.name,
                            t.checkout.clone(),
                            agent,
                            cx
                        )),
                        "Could not start the session. Check host settings."
                    );
                    let reg = runtime.read(cx).registry.read(cx);
                    let id = reg
                        .all()
                        .iter()
                        .find(|m| !prior.contains(&m.id) && m.wt_path == t.checkout)
                        .context("Session was not created")?
                        .id;
                    let session = reg
                        .codex(id)
                        .context("Expected a native session")?
                        .downgrade();
                    let workspace = grant.workspace;
                    let submissions = self.submissions.clone();
                    let operation = req.id.clone();
                    cx.spawn(async move |cx| {
                        for tick in 0..600 {
                            cx.background_executor()
                                .timer(Duration::from_millis(100))
                                .await;
                            if session
                                .update(cx, |session, cx| {
                                    use grove_core::codex::Status;
                                    let state = &session.state;
                                    if !connection.active() || !cx.global::<SettingsState>().store.workspace_projects(workspace).any(|(_,p)|p.path==t.project) || state.saved.cwd!=t.checkout || tick==599 {
                                        session.state.error=Some("Launch expired or access changed. Prompt was not sent.".into());
                                        cx.notify();return true
                                    }
                                    if state.status == Status::Starting {
                                        return false;
                                    }
                                    if state.status != Status::Idle
                                        || state.turn_id.is_some()
                                        || attachments::occupied(&state.saved)
                                        || state
                                            .saved
                                            .items
                                            .iter()
                                            .any(|v| v["type"] == "userMessage")
                                    {
                                        return true;
                                    }
                                    match settings.actions(model.clone(), state) {
                                        Ok(actions) => for action in actions {
                                            session.send(action, cx);
                                        },
                                        Err(error) => {
                                            session.state.error = Some(format!("{error}. Prompt was not sent."));
                                            cx.notify();
                                            return true;
                                        }
                                    }
                                    match session.prompt_with_images(prompt.clone(), batch.images.clone(), cx) {
                                        Ok(submission)=>{
                                            batch.track(submission,cx);
                                            submissions.record(&connection.peer,id.raw(),&operation,submission,None,Some(attachments::fingerprint(&session.state.saved)));
                                        }
                                        Err(error)=>{
                                            session.state.error = Some(error);
                                            cx.notify()
                                        }
                                    }
                                    true
                                })
                                .unwrap_or(true)
                            {
                                break;
                            }
                        }
                    })
                    .detach();
                    return Ok(Some(Response::Started(
                        self.generation.clone(),
                        id.raw(),
                        req.id,
                    )));
                }
                if let Op::Snippet {
                    command,
                    checkout,
                    source_id,
                    source_digest,
                } = &req.op
                {
                    ensure!(
                        !command.trim().is_empty()
                            && !command.contains('\0')
                            && command.len() <= 128 * 1024,
                        "Invalid command"
                    );
                    let source = &native
                        .as_ref()
                        .context("Session unavailable")?
                        .read(cx)
                        .state;
                    ensure!(
                        source.saved.cwd == t.checkout
                            && t.turn == source.turn_id
                            && source.saved.items.iter().any(|item| item["id"].as_str()
                                == Some(source_id.as_str())
                                && item["type"] == "agentMessage"
                                && (item["groveCompleted"] == true
                                    || item["status"] == "completed")
                                && item["status"] != "inProgress"
                                && item["text"]
                                    .as_str()
                                    .is_some_and(|s| prompt_digest(s) == *source_digest)),
                        "Message changed. Refresh the conversation."
                    );
                    ensure!(
                        owner_of(checkout).is_some_and(|owner| owner.path == p.path),
                        "Checkout unavailable"
                    );
                    t.checkout = checkout.clone();
                }
                let terminal = matches!(&req.op,Op::Launch(name) if name=="Terminal")
                    || matches!(&req.op, Op::Snippet { .. });
                let before = reg.all().iter().map(|m| m.id).collect::<Vec<_>>();
                let cwd = t.checkout.clone();
                let started = runtime.update(cx, |rt, cx| match req.op {
                    Op::Launch(name) => {
                        let agent = match name.as_str() {
                            "Codex" => Agent::Codex,
                            "Claude" => Agent::Claude,
                            "Terminal" => Agent::Terminal,
                            _ => return false,
                        };
                        rt.spawn_session_in(p.name, t.checkout, agent, cx)
                    }
                    Op::Snippet { command, .. } => {
                        rt.spawn_checkout_command(&p.path, &t.checkout, &command, cx)
                    }
                    Op::Script(id) => rt.spawn_project_script(&p.path, &t.checkout, &id, cx),
                    _ => false,
                });
                ensure!(
                    started,
                    "Could not launch. Check the host for setup requests."
                );
                if terminal {
                    if let Some(m) = runtime
                        .read(cx)
                        .registry
                        .read(cx)
                        .all()
                        .iter()
                        .find(|m| !before.contains(&m.id) && m.wt_path == cwd)
                    {
                        return Ok(Some(Response::Started(
                            self.generation.clone(),
                            m.id.raw(),
                            req.id,
                        )));
                    }
                }
            }
            Op::OlderSide(_) | Op::SideQuestion(_) | Op::StopSideChat(_) => {
                let native = native.context("Session unavailable")?;
                let parent = &native.read(cx).state.saved;
                ensure!(
                    owner_of(&t.checkout).is_some_and(|p| p.path == t.project),
                    "Side chat checkout changed"
                );
                let key = side_chat::Key::new(&connection.peer, grant.workspace, &t, parent);
                match req.op {
                    Op::OlderSide(before) => {
                        return Ok(Some(Response::SideHistory(
                            key.identity(),
                            before,
                            self.side_chats.borrow().older(&key, before)?,
                        )))
                    }
                    Op::SideQuestion(question) => self
                        .side_chats
                        .borrow_mut()
                        .ask(key, parent, req.id, question)?,
                    Op::StopSideChat(id) => self.side_chats.borrow().stop(&key, &id)?,
                    _ => unreachable!(),
                }
            }
            Op::RefreshModels => {
                let native = native.context("Session unavailable")?;
                let state = &native.read(cx).state;
                let mut saved = provider::SavedSession::empty(
                    random(),
                    state.saved.provider,
                    state.saved.project.clone(),
                    state.saved.cwd.clone(),
                );
                saved.config_args.clone_from(&state.saved.config_args);
                saved.native_config_version = state.saved.native_config_version;
                let args = crate::views::sidebar::dashboard::dashboard_launch_args(
                    &saved,
                    saved.provider,
                    cx,
                );
                let session = native.downgrade();
                cx.spawn(async move |cx| {
                    let result = cx
                        .background_executor()
                        .spawn(async move {
                            grove_core::composer_catalog::retry(saved, args)
                                .map(|s| s.models.to_vec())
                        })
                        .await;
                    let updated = result.is_ok_and(|rows| {
                        connection.active()
                            && session
                                .update(cx, |s, cx| s.update_models(rows, cx))
                                .is_ok()
                    });
                    let response = if updated {
                        Response::Done("Models refreshed".into())
                    } else {
                        Response::Error("Could not refresh models on this computer.".into())
                    };
                    let _ = reply.send(response);
                })
                .detach();
                return Ok(None);
            }
            Op::TerminalPage(offset) => {
                let terminal = terminal.context("Terminal unavailable")?;
                if let crate::entities::terminal_session::Backend::Tmux { name } =
                    terminal.read(cx).backend()
                {
                    let name = name.clone();
                    let (rows, cols) = terminal.read(cx).dims();
                    cx.background_executor()
                        .spawn(async move {
                            let response = TerminalFrame::tmux(&name, rows, cols, offset)
                                .map(Response::TerminalPage)
                                .unwrap_or_else(|| {
                                    Response::Error("No earlier tmux output available.".into())
                                });
                            if connection.active() {
                                let _ = reply.send(response);
                            }
                        })
                        .detach();
                    return Ok(None);
                }
                let page = terminal
                    .read(cx)
                    .remote_viewport(offset)
                    .context("Terminal too large. Resize before scrolling.")?;
                return Ok(Some(Response::TerminalPage(page)));
            }
            Op::Input(bytes) => {
                ensure!(bytes.len() <= 16384);
                terminal
                    .context("Terminal unavailable")?
                    .update(cx, |term, _| term.send_checked(&bytes))
                    .map_err(anyhow::Error::msg)?;
            }
            Op::Resize(r, c) => {
                ensure!((2..=200).contains(&r) && (10..=400).contains(&c));
                terminal
                    .context("Terminal unavailable")?
                    .update(cx, |term, _| term.resize(r, c));
            }
            op => {
                let native = native.context("Session unavailable")?;
                if matches!(op, Op::Plan(..)) {
                    ensure!(
                        owner_of(&t.checkout).is_some_and(|p| p.path == t.project)
                            && !native.read(cx).awaiting_restore(),
                        "Session unavailable"
                    );
                }
                native.update(cx, |session, cx| -> Result<()> {
                    let snap = &session.state;
                    ensure!(t.turn == snap.turn_id, "Turn changed. Refresh first.");
                    let action = match op {
                        Op::Plan(token, command) => {
                            ensure!(grant.access>=Access::Agents && snap.saved.cwd==t.checkout,"Session unavailable");
                            command.action(&snap.saved,&token)?
                        }
                        Op::Session(SessionCommand::Clear)=>{
                            ensure!(!attachments::occupied(&snap.saved),"The host has an unsent draft");
                            return session.clear_conversation(cx).map_err(anyhow::Error::msg);
                        }
                        Op::Session(SessionCommand::Compact)=>return session.compact(cx).map_err(anyhow::Error::msg),
                        Op::Session(command)=>command.action(snap)?,
                        Op::Configure { model, settings } => {
                            for action in settings.actions(model, snap)? {
                                session.send(action, cx);
                            }
                            return Ok(());
                        }
                        Op::Prompt(_) | Op::Continue(..) => {
                            use grove_core::codex::SubmissionMode;
                            let (text,mode)=match op{
                                Op::Prompt(text)=>(text,SubmissionMode::Send),
                                Op::Continue(text,true)=>(text,SubmissionMode::Steer),
                                Op::Continue(text,false)=>(text,SubmissionMode::Queue),
                                _=>unreachable!(),
                            };
                            let batch=connection.upload.clone().unwrap_or_default();
                            let preview=matches!(mode,SubmissionMode::Queue).then(||{
                                let mut label=text.chars().take(512).collect::<String>();
                                if connection.upload.is_some(){label.push_str(" [Attachment]");}
                                label
                            });
                            if mode==SubmissionMode::Send{
                                ensure!(self.submissions.may_send(&connection.peer,t.session,snap),"The host has an unsent draft. Finish it on that computer before sending.");
                            }
                            let submission=session.submit_with_mode(batch.prompt(text),batch.images.clone(),mode,cx).map_err(anyhow::Error::msg)?;
                            batch.track(submission,cx);
                            self.submissions.record(&connection.peer,t.session,&req.id,submission,preview,(mode==SubmissionMode::Send).then(||attachments::fingerprint(&session.state.saved)));
                            if mode==SubmissionMode::Queue {
                                self.submissions.remember_files(&req.id,batch.prompt(String::new()));
                            }
                            return Ok(());
                        }
                        Op::Stop => Action::Interrupt,
                        Op::Respond(reply) => reply.action(snap, grant.access)?,
                        Op::Queue(revision, command) => self.submissions.queue_action(
                            &connection.peer, t.session, snap, revision, command
                        )?,
                        Op::Approve(epoch, id, allow) => {
                            let request = snap
                                .approvals
                                .first()
                                .context("Approval already resolved")?;
                            ensure!(
                                epoch == snap.interaction_epoch && request["id"] == id,
                                "Approval changed"
                            );
                            let choice = if allow { "allow_once" } else { "deny" };
                            ensure!(
                                grove_core::controls::approval_choices(request)
                                    .iter()
                                    .any(|c| c.id == choice),
                                "Review on host"
                            );
                            Action::Interaction {
                                epoch,
                                action: Box::new(Action::RespondApproval {
                                    id,
                                    choice: choice.into(),
                                    input: None,
                                    feedback: None,
                                }),
                            }
                        }
                        Op::ReplyQuestion(epoch, instance, id, answers) => {
                            interactions::validate_question(snap,epoch,instance,&id,answers.as_ref())?;
                            Action::Interaction {epoch,action:Box::new(Action::AnswerQuestions(id,answers))}
                        }
                        Op::Answer(epoch, id, text) => {
                            let q = snap
                                .questions
                                .first()
                                .context("Question already resolved")?;
                            ensure!(
                                epoch == snap.interaction_epoch
                                    && q.id == id
                                    && q.questions.len() == 1
                                    && !q.questions[0].secret,
                                "Question changed"
                            );
                            let item = &q.questions[0];
                            let values = vec![text];
                            item.validate_answer(Some(&values))
                                .map_err(anyhow::Error::msg)?;
                            Action::Interaction {
                                epoch,
                                action: Box::new(Action::AnswerQuestions(
                                    id,
                                    Some([(item.id.clone(), values)].into()),
                                )),
                            }
                        }
                        _ => bail!("Unsupported action"),
                    };
                    session.send(action, cx);
                    Ok(())
                })?;
            }
        }
        Ok(Some(Response::Done("Dispatched to host".into())))
    }
}
