use super::*;
use grove_core::agent::Agent;

// Expose a short message only when the same grant can see the request.
fn switcher_update(
    snap: &grove_core::provider::Snapshot,
    access: Access,
) -> Option<local::NavigationActivity> {
    let completion = snap
        .live_review_completion()
        .map(|id| (snap.cleared_conversations, id));
    let has_request =
        !snap.approvals.is_empty() || !snap.questions.is_empty() || !snap.elicitations.is_empty();
    let preview = if access >= Access::Agents
        && (has_request || snap.review_completion().is_some())
        && !crate::remote::interactions::Requests::capture(snap, access).needs_host(snap)
    {
        local::activity_preview(snap).0
    } else {
        String::new()
    };
    (completion.is_some() || !preview.is_empty()).then_some(local::NavigationActivity {
        completion,
        preview,
        updated_at: None,
    })
}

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
        local_sidebar: (connection.peer == local::KEY
            && grant.access == Access::Development
            && t.local_workspace == Some(grant.workspace))
        .then(|| local::Sidebar {
            workspace: grant.workspace,
            others: BTreeMap::new(),
            activity: BTreeMap::new(),
            truncated: false,
        }),
        generation: host.generation.clone(),
        computer: computer_name(),
        workspace: workspace.name.clone(),
        workspace_identity: registration::workspace_identity(host, connection, grant)?,
        project_registration: grant.access == Access::Development,
        projectless_home: sessions::home(rt, grant.workspace),
        scoped_start: grant.access == Access::Development,
        parity: true,
        picker_support: true,
        artifact_support: true,
        history_support: grant.access == Access::Development,
        home_git: grant.access == Access::Development,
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
    let mut homes = BTreeMap::new();
    for (&id, session) in &rt.sessions {
        let owner = if s.local_sidebar.is_some() {
            let Some(owner) = rt.session_workspace(session) else {
                continue;
            };
            owner
        } else if rt.visible(grant.workspace, session) {
            grant.workspace
        } else {
            continue;
        };
        let active = owner == grant.workspace;
        let cwd = &session.cwd;
        let (path, name) = if session.projectless() {
            let home = if active {
                &s.projectless_home
            } else {
                homes.entry(owner).or_insert_with(|| {
                    rt.store
                        .workspaces
                        .rows
                        .iter()
                        .find(|w| w.id == owner)
                        .and_then(|_| sessions::home(rt, owner))
                })
            };
            if home.as_ref() != Some(cwd) {
                continue;
            }
            ("", "No project")
        } else {
            let project = rt.owner(owner, cwd).context("Project unavailable")?;
            (project.path.as_str(), project.name.as_str())
        };
        let selected = active
            && t.session == id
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
                if let Some(index) = &mut s.local_sidebar {
                    let (preview, updated_at) = local::activity_preview(snap);
                    let completion = snap
                        .live_review_completion()
                        .map(|id| (snap.cleared_conversations, id));
                    if completion.is_some() || updated_at.is_some() || !preview.is_empty() {
                        index.activity.insert(
                            id,
                            local::NavigationActivity {
                                completion,
                                preview,
                                updated_at,
                            },
                        );
                    }
                }
                if active && connection.peer != local::KEY {
                    if let Some(update) = switcher_update(snap, grant.access) {
                        s.switcher_updates.insert(id, update);
                    }
                }
                if active && !snap.saved.key.is_empty() {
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
                if active {
                    s.activity.insert(id, snap.status.label().into());
                }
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
                    // The scoped desktop renders the structured preview and
                    // paged history. Keep the duplicate plain-text copy for
                    // older clients and unscoped command-line requests only.
                    if !delta && s.local_sidebar.is_none() {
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
                (
                    snap.saved
                        .title
                        .clone()
                        .unwrap_or_else(|| snap.saved.label.clone()),
                    snap.saved.provider.agent(),
                    snap.session_status(),
                    agent.task_progress(),
                )
            }
        };
        let branch = rt
            .trees
            .get(path)
            .and_then(|trees| trees.iter().find(|tree| tree.path == *cwd))
            .map_or_else(
                || {
                    if path == cwd {
                        "Main checkout".to_owned()
                    } else {
                        String::new()
                    }
                },
                |tree| tree.branch.clone(),
            );
        let card = SessionCard {
            project: name.to_owned(),
            identity: rt.store.project_appearance(path).current(),
            title,
            branch,
            agent,
            status: status.into(),
            tasks,
        };
        if !active {
            if let Some(sidebar) = &mut s.local_sidebar {
                sidebar.others.entry(owner).or_default().push(local::Row {
                    session: id,
                    project: path.to_owned(),
                    checkout: cwd.clone(),
                    card,
                });
            }
            continue;
        }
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
        s.sessions.push((
            id,
            format!("{} · {} · {}", name, agent.label(), card.title),
            cwd.clone(),
            path.to_owned(),
        ));
        s.session_cards.insert(id, card);
    }
    Ok(Response::State(Box::new(s)))
}

#[test]
fn sidebar_only_previews_visible_local_cards_and_tracks_task_revisions() {
    use grove_core::{session_meta::ContextRoot, storage::Store};
    use serde_json::json;

    let mut store = Store::default();
    store.workspaces.create("Second").unwrap();
    for (id, path) in [(1, "/one"), (2, "/two")] {
        store
            .projects
            .push(serde_json::from_value(json!({"name":path, "path":path})).unwrap());
        store.project_workspaces.insert(path.into(), id);
    }
    let mut rt = Runtime::new(store);
    let saved =
        |p: Provider, path: &str| SavedSession::empty(random(), p, path.into(), path.into());
    let first = rt.restore(saved(Provider::Codex, "/one"));
    let mut second = saved(Provider::Claude, "/two");
    second
        .items
        .push(json!({"type":"agentMessage","id":"a","text":"hidden conversation"}));
    let other = rt.restore(second.clone());
    second.roots.push(ContextRoot {
        project: "/one".into(),
        wt_path: "/one".into(),
    });
    let mixed = rt.restore(second);
    if let Process::Agent(agent) = &mut rt.sessions.get_mut(&other).unwrap().process {
        agent
            .state
            .approvals
            .push(json!({"id":1,"params":{"reason":"Check staging","command":"hidden command"}}));
    }
    if let Process::Agent(agent) = &rt.sessions[&other].process {
        assert!(switcher_update(&agent.state, Access::View).is_none());
        let update = switcher_update(&agent.state, Access::Development).unwrap();
        assert_eq!(update.preview, "Check staging");
        assert!(!serde_json::to_string(&update)
            .unwrap()
            .contains("hidden command"));
    }
    let host = crate::remote::tests::host();
    let grant = Grant {
        workspace: 1,
        access: Access::Development,
    };
    let read = |rt: &Runtime, peer: &str, scope| {
        let connection = Connection {
            peer: peer.into(),
            enabled: Arc::new(AtomicBool::new(true)),
            sharing: Arc::new(AtomicBool::new(true)),
            id: random(),
            upload: None,
            history: Arc::default(),
            artifacts: Arc::default(),
        };
        let target = Target {
            session: other,
            generation: host.generation.clone(),
            project: "/two".into(),
            checkout: "/two".into(),
            local_workspace: scope,
            ..Default::default()
        };
        let Response::State(s) = inspect(&host, rt, &grant, &connection, &target, false).unwrap()
        else {
            panic!()
        };
        assert_eq!(s.sessions.len(), 1);
        assert_eq!(s.sessions[0].0, first);
        assert_eq!(s.selected, 0);
        assert_eq!(s.finishable_sessions, [first]);
        assert!(!s.session_identities.contains_key(&other));
        assert!(!s.session_cards.contains_key(&mixed));
        assert!(!s.switcher_updates.contains_key(&mixed));
        assert!(!s.switcher_updates.contains_key(&other));
        let payload = serde_json::to_string(&s).unwrap();
        assert!(!payload.contains("hidden conversation"));
        assert!(!payload.contains("hidden command"));
        if s.local_sidebar.is_none() {
            assert!(!payload.contains("Check staging"));
        }
        s.local_sidebar
    };
    assert!(read(&rt, "paired", Some(1)).is_none());
    assert!(read(&rt, local::KEY, None).is_none());
    let cards = read(&rt, local::KEY, Some(1)).unwrap();
    assert_eq!(cards.activity[&other].preview, "Check staging");
    assert!(cards.activity[&other].completion.is_none());
    assert!(!cards.activity.contains_key(&mixed));
    assert_eq!(cards.others[&2].len(), 1);
    assert_eq!(cards.others[&2][0].session, other);
    assert_eq!(cards.others[&2][0].card.tasks, None);
    let Process::Agent(agent) = &mut rt.sessions.get_mut(&other).unwrap().process else {
        panic!()
    };
    agent.state.saved.items.push(json!({"type":"plan","plan":[{"step":"one","status":"completed"},{"step":"two","status":"pending"}]}));
    assert_eq!(
        read(&rt, local::KEY, Some(1)).unwrap().others[&2][0]
            .card
            .tasks,
        Some((1, 2))
    );
}
