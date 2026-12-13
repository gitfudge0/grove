use super::*;
use crate::{runtime::Runtime, settings::SettingsState};
use gpui::{App, Entity};
use grove_core::{
    agent::Agent,
    provider::{self, Action},
};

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
                let id = if matches!(req.op, Op::Inspect) {
                    String::new()
                } else {
                    req.id.clone()
                };
                let response = self.dispatch(runtime, &grant, req, reply.clone(), cx);
                if !id.is_empty() && !matches!(response, Ok(None)) {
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
        let t = req.target;
        let visible = reg
            .all()
            .iter()
            .filter(|m| {
                let Some((_, owner)) =
                    grove_core::storage::project_for_worktree_path(&store.projects, &m.wt_path)
                else {
                    return false;
                };
                projects.iter().any(|p| p.path == owner.path) && m.context_roots.is_empty()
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
        if matches!(req.op, Op::Inspect) {
            let mut s = State {
                generation: self.generation.clone(),
                workspace: workspace.name.clone(),
                projects: projects.iter().map(|p| p.path.clone()).collect(),
                ..Default::default()
            };
            for m in visible.iter().take(512) {
                let session = reg.codex(m.id).map(|e| &e.read(cx).state);
                if session.is_none() && grant.access < Access::Development {
                    continue;
                }
                let title = session
                    .and_then(|s| s.saved.title.clone())
                    .unwrap_or_else(|| m.label.clone());
                s.sessions.push((
                    m.id.raw(),
                    format!("{} · {}", m.project, title),
                    m.wt_path.clone(),
                    grove_core::storage::project_for_worktree_path(&store.projects, &m.wt_path)
                        .map(|(_, p)| p.path.clone())
                        .unwrap_or_default(),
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
            if let Some(p) = project.filter(|_| grant.access == Access::Development) {
                s.scripts = store
                    .script_project(&p.path)
                    .scripts
                    .effective_entries()
                    .into_iter()
                    .filter(|e| {
                        matches!(e.kind, grove_core::storage::ProjectActionKind::Shell { .. })
                    })
                    .map(|e| (e.id, e.name))
                    .collect();
            }
            if let Some(native) = native {
                let snap = &native.read(cx).state;
                s.turn = snap.turn_id.clone();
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
                s.app_cursor = term.read(cx).app_cursor();
                s.text = term.update(cx, |term, _| term.tail_contents(120));
            }
            return Ok(Some(Response::State(Box::new(s))));
        }
        match req.op {
            Op::Repository(op) => {
                let p = project.context("Select a host project")?.clone();
                if matches!(op, Repo::Remove) {
                    ensure!(
                        reg.sessions_in_worktree(&t.checkout).is_empty()
                            && !runs.iter().any(|run| run.checkout_path == t.checkout),
                        "Close sessions before removing this checkout"
                    );
                }
                thread::spawn(move || {
                    let result = checkout::run(&p, &t, op)
                        .unwrap_or_else(|e| Response::Error(e.to_string()));
                    let _ = reply.send(result);
                });
                return Ok(None);
            }
            Op::Launch(_) | Op::Script(_) => {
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
                    t.checkout == p.path
                        || tree
                            .worktrees_for_project(idx, active)
                            .iter()
                            .any(|w| w.path == t.checkout),
                    "Checkout unavailable on host"
                );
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
                    Op::Script(id) => rt.spawn_project_script(&p.path, &t.checkout, &id, cx),
                    _ => false,
                });
                ensure!(
                    started,
                    "Could not launch. Check the host for setup requests."
                );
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
                native.update(cx, |session, cx| -> Result<()> {
                    let snap = &session.state;
                    ensure!(t.turn == snap.turn_id, "Turn changed. Refresh first.");
                    let action = match op {
                        Op::Prompt(text) => {
                            return session.prompt(text, cx).map_err(anyhow::Error::msg)
                        }
                        Op::Stop => Action::Interrupt,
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
