use super::*;
use grove_core::agent::Agent;

pub(super) fn inspect(
    host: &Host,
    rt: &Runtime,
    grant: &Grant,
    connection: &Connection,
    t: &Target,
    delta: bool,
) -> Result<Response> {
    let workspace = rt
        .store
        .workspaces
        .rows
        .iter()
        .find(|w| w.id == grant.workspace)
        .context("Workspace removed")?;
    let mut s = State {
        generation: host.generation.clone(),
        computer: computer_name(),
        workspace: workspace.name.clone(),
        workspace_identity: grove_core::visuals::digest(&serde_json::to_vec(&(
            &host.identity.public,
            &connection.peer,
            grant.workspace,
        ))?),
        projectless_home: sessions::home(rt, grant.workspace),
        scoped_start: grant.access == Access::Development,
        parity: true,
        artifact_support: true,
        history_support: grant.access == Access::Development,
        attachment_support: grant.access >= Access::Agents,
        detailed_catalogs: true,
        ..Default::default()
    };
    if grant.access >= Access::Agents {
        for (agent, name) in [(Agent::Codex, "Codex"), (Agent::Claude, "Claude")] {
            if agent.available() {
                s.agents.push(name.into());
            }
        }
    }
    for (_, p) in rt.store.workspace_projects(grant.workspace) {
        s.projects.push(p.path.clone());
        s.project_details.insert(
            p.path.clone(),
            (
                p.name.clone(),
                rt.store.project_appearance(&p.path).current(),
            ),
        );
        let mut trees = vec![(p.path.clone(), "Main checkout".to_owned())];
        for tree in rt.trees.get(&p.path).into_iter().flatten() {
            if tree.path == p.path {
                trees[0].1.clone_from(&tree.branch);
            } else if rt
                .owner(grant.workspace, &tree.path)
                .is_some_and(|owner| owner.path == p.path)
            {
                trees.push((tree.path.clone(), tree.branch.clone()));
            }
        }
        s.checkouts.insert(p.path.clone(), trees);
        if grant.access == Access::Development {
            let entries = p
                .scripts
                .effective_entries()
                .into_iter()
                .filter(|e| matches!(e.kind, grove_core::storage::ProjectActionKind::Shell { .. }))
                .map(|e| (e.id, e.name))
                .collect();
            s.project_scripts.insert(p.path.clone(), entries);
        }
        if grant.access >= Access::Agents {
            if let Some(model) = &p.dashboard_model {
                s.dashboard_models.insert(p.path.clone(), model.clone());
            }
        }
    }
    for (&id, session) in &rt.sessions {
        if !rt.visible(grant.workspace, session) {
            continue;
        }
        let cwd = &session.cwd;
        let (path, name) = if session.projectless() {
            if s.projectless_home.as_ref() != Some(cwd) {
                continue;
            }
            ("", "No project")
        } else {
            let project = rt
                .owner(grant.workspace, cwd)
                .context("Project unavailable")?;
            (project.path.as_str(), project.name.as_str())
        };
        let selected = t.session == id
            && t.generation == host.generation
            && t.checkout == *cwd
            && t.project == path;
        let (title, agent, status, tasks) = match &session.process {
            Process::Terminal(term) if grant.access == Access::Development => {
                if selected {
                    s.terminal = true;
                    s.terminal_frame = TerminalFrame::capture(&term.screen, 0);
                    s.app_cursor = term.screen.app_cursor();
                }
                (
                    format!("{:?}", term.agent),
                    term.agent,
                    if term.exit.is_some() {
                        "Exited"
                    } else {
                        "Terminal"
                    },
                    None,
                )
            }
            Process::Terminal(_) => continue,
            Process::Agent(agent) => {
                let snap = &agent.state;
                if !snap.saved.key.is_empty() {
                    let target = Target {
                        checkout: cwd.clone(),
                        session: id,
                        ..Default::default()
                    };
                    let key = side_chat::Key::new(
                        &connection.peer,
                        grant.workspace,
                        &target,
                        &snap.saved,
                    );
                    s.session_identities.insert(id, key.identity());
                }
                s.activity.insert(id, snap.status.label().into());
                if selected {
                    s.conversation = Some(Box::new(
                        host.project_conversation(&mut s, grant, connection, t, snap, delta),
                    ));
                    s.first_prompt = snap
                        .saved
                        .items
                        .iter()
                        .find(|i| i["type"] == "userMessage")
                        .map(|i| prompt_digest(&provider::item_text(i)));
                    if !delta {
                        s.text = s
                            .conversation
                            .as_ref()
                            .context("Missing conversation")?
                            .items
                            .iter()
                            .map(provider::item_text)
                            .collect::<Vec<_>>()
                            .join("\n");
                    }
                }
                let tasks = snap
                    .saved
                    .items
                    .iter()
                    .rev()
                    .find(|i| grove_core::tasks::is_checklist(i))
                    .and_then(|i| grove_core::tasks::current(std::slice::from_ref(i)))
                    .map(|l| (l.done(), l.total()));
                (
                    snap.saved
                        .title
                        .clone()
                        .unwrap_or_else(|| snap.saved.label.clone()),
                    snap.saved.provider.agent(),
                    snap.session_status(),
                    tasks,
                )
            }
        };
        if selected {
            s.selected = id;
        }
        if grant.access >= Access::Agents {
            s.finishable_sessions.push(id);
        }
        let roots: Vec<_> = session
            .paths()
            .filter(|path| *path != cwd)
            .map(str::to_owned)
            .collect();
        if !roots.is_empty() {
            s.session_roots.insert(id, roots);
        }
        let branch = s
            .checkouts
            .get(path)
            .and_then(|v| v.iter().find(|(path, _)| path == cwd))
            .map_or_default(|v| v.1.clone());
        s.sessions.push((
            id,
            format!("{} · {} · {title}", name, agent.label()),
            cwd.clone(),
            path.to_owned(),
        ));
        s.session_cards.insert(
            id,
            SessionCard {
                project: name.to_owned(),
                identity: rt.store.project_appearance(path).current(),
                title,
                branch,
                agent,
                status: status.into(),
                tasks,
            },
        );
    }
    Ok(Response::State(Box::new(s)))
}
