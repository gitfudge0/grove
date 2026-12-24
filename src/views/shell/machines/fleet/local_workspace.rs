//! Local navigation is a desktop selection. Only the default for the next
//! launch needs persisting. An older server still follows that saved default.
use super::*;
use crate::settings::SettingsState;

pub(crate) fn select_workspace(
    workspace: u64,
    w: &mut Window,
    cx: &mut App,
) -> grove_core::storage::Result<()> {
    if cx.global::<SettingsState>().store.workspaces.active == workspace {
        return Ok(());
    }
    let select = |store: &mut grove_core::storage::Store| store.workspaces.select(workspace);
    let hub = fleet(cx);
    let panel = hub
        .as_ref()
        .and_then(|hub| hub.read(cx).clients.get(local::KEY).cloned());
    if let Some(panel) = panel.filter(|p| p.read(cx).state.local_sidebar.is_some()) {
        let toast = panel.read(cx).service.read(cx).toast.clone();
        SettingsState::update_with_error(cx, select, move |error, cx| {
            toast.update(cx, |t, cx| {
                t.set_error(format!("Could not save workspace: {error}"), cx);
            });
        });
    } else {
        SettingsState::update_and_flush_checked(cx, select).1?;
    }
    // Enter can select a session in the same event as its workspace. Install
    // the preview now, before the global observer runs for other settings edits.
    if let Some(hub) = hub {
        hub.update(cx, |f, cx| f.sync_local_workspace(w, cx));
    }
    Ok(())
}

pub(crate) fn switcher_activity(cx: &App) -> HashMap<u64, (bool, String, Option<u64>)> {
    let Some(hub) = fleet(cx) else {
        return HashMap::new();
    };
    let Some(panel) = hub.read(cx).clients.get(local::KEY) else {
        return HashMap::new();
    };
    let client = panel.read(cx);
    let Some(index) = &client.state.local_sidebar else {
        return HashMap::new();
    };
    index
        .activity
        .iter()
        .map(|(&id, activity)| {
            let unread = activity.completion.is_some_and(|completion| {
                client
                    .seen_local_results
                    .get(&id)
                    .is_none_or(|(generation, seen)| {
                        generation != &client.state.generation || *seen != completion
                    })
            });
            (id, (unread, activity.preview.clone(), activity.updated_at))
        })
        .collect()
}

/// The server owns these sessions. Their ids never enter the legacy registry.
pub(crate) fn local_sessions(scope: Option<u64>, cx: &App) -> Vec<(RemoteTarget, SessionCard)> {
    let Some(hub) = fleet(cx) else {
        return Vec::new();
    };
    let Some(panel) = hub.read(cx).clients.get(local::KEY) else {
        return Vec::new();
    };
    let client = panel.read(cx);
    let Some(active) = client.target.local_workspace else {
        return Vec::new();
    };
    let state = &client.state;
    let mut rows = vec![];
    let mut append = |workspace, session, project: &str, checkout: &str, card: &SessionCard| {
        let target = Target {
            local_workspace: Some(workspace),
            generation: state.generation.clone(),
            session,
            project: project.into(),
            checkout: checkout.into(),
            ..Default::default()
        };
        rows.push((
            RemoteTarget {
                key: local::KEY.into(),
                target,
            },
            card.clone(),
        ));
    };
    if scope.is_none_or(|id| id == active) {
        for (session, _, checkout, project) in &state.sessions {
            if let Some(card) = state.session_cards.get(session) {
                append(active, *session, project, checkout, card);
            }
        }
    }
    if let Some(index) = &state.local_sidebar {
        for (&workspace, sessions) in &index.others {
            if scope.is_none_or(|id| id == workspace) {
                for row in sessions {
                    append(
                        workspace,
                        row.session,
                        &row.project,
                        &row.checkout,
                        &row.card,
                    );
                }
            }
        }
    }
    rows
}

impl Fleet {
    pub(super) fn sync_local_workspace(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = self.clients.get(local::KEY) else {
            return;
        };
        let workspaces = &cx.global::<SettingsState>().store.workspaces;
        let active = workspaces.active;
        let Some(previous) = panel.read(cx).target.local_workspace else {
            return;
        };
        if active == previous {
            return;
        }
        if let Some(choice) = self.choices.remove(local::KEY) {
            self.local_choices.insert(previous, choice);
        }
        self.local_choices
            .retain(|id, _| workspaces.rows.iter().any(|row| row.id == *id));
        let mut choice = self.local_choices.remove(&active).unwrap_or_default();
        choice.target.local_workspace = Some(active);
        self.choices.insert(local::KEY.to_owned(), choice);
        if self.selected.as_deref() == Some(local::KEY) {
            self.note.clear();
            self.scope_picker = None;
        }
        panel.update(cx, |panel, cx| panel.switch_local_workspace(active, w, cx));
        cx.notify();
    }
}

impl Machines {
    /// Only a displayed, confirmed conversation acknowledges an update. Neither
    /// receiving an inventory nor previewing the workspace reads the result.
    pub(in crate::views::shell::machines) fn acknowledge_local_result(
        &mut self,
        cx: &mut Context<Self>,
    ) {
        if self.key != local::KEY || self.active_conversation().is_none() {
            return;
        }
        let id = self.state.selected;
        let Some(completion) = self
            .state
            .local_sidebar
            .as_ref()
            .and_then(|index| index.activity.get(&id)?.completion)
        else {
            return;
        };
        if !self
            .seen_local_results
            .get(&id)
            .is_some_and(|(generation, seen)| {
                generation == &self.state.generation && *seen == completion
            })
        {
            self.seen_local_results
                .insert(id, (self.state.generation.clone(), completion));
            cx.notify();
        }
    }

    pub(in crate::views::shell::machines) fn select_local_target(&self, target: &Target) {
        if let (Some(handle), Some(worker)) = (&self.monitor, &self.worker) {
            handle.select_local(target.clone(), worker);
        }
    }

    // Navigation can overtake a request. Settle the original draft without
    // opening its session or applying its checkout to the new workspace.
    pub(in crate::views::shell::machines) fn background_workspace_reply(
        &mut self,
        sent: Option<&Op>,
        response: Response,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pending_context = None;
        self.awaiting_checkout = false;
        self.closing_session = None;
        match response {
            Response::Started(generation, session, operation) => {
                if let Some(d) = self
                    .draft
                    .as_mut()
                    .filter(|d| d.generation == generation && d.operation == operation)
                {
                    d.session = Some(session);
                }
            }
            Response::Error(error) if sent.is_some_and(|op| !op.passive()) => {
                if matches!(
                    sent,
                    Some(Op::Start { .. } | Op::Prompt(_) | Op::Continue(..))
                ) {
                    self.fail_draft(&error, w, cx);
                }
                let toast = self.service.read(cx).toast.clone();
                toast.update(cx, |t, cx| t.set_error(error, cx));
            }
            _ => {}
        }
        self.check_background_prompt(w, cx);
    }

    pub(in crate::views::shell::machines) fn awaiting_workspace(&self) -> bool {
        self.key == local::KEY && self.state.workspace.is_empty()
    }

    pub(in crate::views::shell::machines) fn current_workspace(
        &self,
        state: &State,
        cx: &App,
    ) -> bool {
        if self.key != local::KEY {
            return true;
        }
        let active = cx.global::<SettingsState>().store.workspaces.active;
        if let Some(index) = &state.local_sidebar {
            return index.workspace == active;
        }
        // Deferred updates may be attached to a server predating scoped reads.
        // Compare its opaque workspace identity, never its user-editable name.
        let public = &self.service.read(cx).host.identity.public;
        crate::remote::workspace_identity(public, local::KEY, active)
            .is_ok_and(|id| id == state.workspace_identity)
    }

    fn switch_local_workspace(&mut self, workspace: u64, w: &mut Window, cx: &mut Context<Self>) {
        self.remember(cx);
        self.target = Target {
            local_workspace: Some(workspace),
            generation: self.state.generation.clone(),
            ..Default::default()
        };
        self.buffer.clear();
        self.confirm = None;
        self.archive = None;
        self.artifacts = artifact_panel::Panel::default();
        self.side_chat_open = false;
        self.checkout_open = false;
        self.checkout_width_override = false;
        self.files_open = false;
        self.remote_files = None;
        self.screen = terminal_panel::Screen::default();
        self.restore(w, cx);
        self.state = preview(std::mem::take(&mut self.state), workspace);
        if self.online {
            self.status.clear();
        }
        self.select_local_target(&self.target);
        cx.notify();
    }
}

// Move just the cards into place before the next frame. Don't carry a
// transcript, checkout, finish permission or confirmation across the switch.
fn preview(mut old: State, workspace: u64) -> State {
    let mut next = State {
        generation: old.generation,
        computer: old.computer,
        agents: old.agents,
        detailed_catalogs: old.detailed_catalogs,
        attachment_support: old.attachment_support,
        ..Default::default()
    };
    if let Some(mut index) = old.local_sidebar {
        let prior = old
            .sessions
            .into_iter()
            .filter_map(|(session, _, checkout, project)| {
                Some(local::Row {
                    session,
                    project,
                    checkout,
                    card: old.session_cards.remove(&session)?,
                })
            })
            .collect();
        index.others.insert(index.workspace, prior);
        index.workspace = workspace;
        for row in index.others.remove(&workspace).unwrap_or_default() {
            next.sessions.push((
                row.session,
                row.card.title.clone(),
                row.checkout,
                row.project,
            ));
            next.session_cards.insert(row.session, row.card);
        }
        next.local_sidebar = Some(index);
    }
    next
}

#[cfg(test)]
#[gpui::test]
fn local_navigation_rejects_stale_reads_and_delayed_launches(cx: &mut gpui::TestAppContext) {
    cx.update(crate::views::shell::tests::init);
    let (shell, cx) = cx.add_window_view(Shell::new);
    cx.run_until_parked();
    cx.update(|w, cx| {
        let hub = fleet(cx).unwrap();
        let service = hub.read(cx).service.clone();
        let public = service.read(cx).host.identity.public.clone();
        let panel = cx.new(|cx| Machines::new(service, false, w, cx));
        let composer = shell.read(cx).sidebar.read(cx).remote_home_view();
        SettingsState::update(cx, |store| {
            store.workspaces.create("Second").unwrap();
            store.workspaces.select(2);
        });
        panel.update(cx, |p, cx| {
            p.key = local::KEY.into();
            p.online = true;
            p.target.local_workspace = Some(1);
            p.target.generation = "server".into();
            p.state.generation = p.target.generation.clone();
            p.state.workspace = "Grove".into();
            p.state.local_sidebar = Some(local::Sidebar {
                workspace: 1,
                others: std::collections::BTreeMap::default(),
                activity: std::collections::BTreeMap::default(),
                truncated: false,
            });
            p.state.question = Some((1, serde_json::Value::Null, "first".into()));
            p.state.finishable_sessions.push(42);
            p.checkout_open = true;
            p.pending = Some(Op::Launch("shell".into()));
            p.pending_workspace = Some(1);
            p.input
                .update(cx, |input, cx| input.set_value("first draft", w, cx));
            let old = p.state.clone();
            let source = p.target.clone();
            p.switch_local_workspace(2, w, cx);
            assert!(p.input.read(cx).value().is_empty());
            assert!(p
                .queue_request(&source, Op::FinishSession, random())
                .is_err());
            p.receive(Update::Reply(Response::State(Box::new(old))), w, cx);
            p.receive(Update::RefreshFailed(source, "old error".into()), w, cx);
            p.receive(
                Update::Reply(Response::Started("server".into(), 42, "late".into())),
                w,
                cx,
            );
            assert!(p.pending.is_none() && p.online && p.status.is_empty());
            assert_eq!(p.target.session, 0);
            assert_eq!(p.target.local_workspace, Some(2));
            assert!(p.awaiting_workspace());
            assert!(!p.checkout_open);
            assert!(p.state.question.is_none() && p.state.finishable_sessions.is_empty());
            let mut legacy = State {
                workspace: "Second".into(),
                workspace_identity: crate::remote::workspace_identity(&public, local::KEY, 1)
                    .unwrap(),
                ..Default::default()
            };
            assert!(!p.current_workspace(&legacy, cx));
            legacy.workspace_identity =
                crate::remote::workspace_identity(&public, local::KEY, 2).unwrap();
            assert!(p.current_workspace(&legacy, cx));
            p.switch_local_workspace(1, w, cx);
            assert_eq!(p.input.read(cx).value().as_ref(), "first draft");
            // Losing the socket before transmission must not strand a launch
            // waiting for a receipt that the server could never have created.
            let (worker, jobs) = mpsc::sync_channel(2);
            p.worker = Some(worker);
            let draft = RemoteDraft {
                destination: None,
                view: composer.downgrade(),
                text: "unsent".into(),
                prompt: "unsent".into(),
                selection: std::sync::Arc::default(),
            };
            p.send_draft(
                draft,
                Op::Start {
                    agent: "Claude".into(),
                    roots: vec![],
                    settings: ModelSettings::default(),
                    model: None,
                    prompt: "unsent".into(),
                },
            )
            .unwrap();
            let (_, client::Job::Command(call)) = jobs.try_recv().unwrap() else {
                panic!()
            };
            assert_eq!(call.target.local_workspace, Some(1));
            p.receive(
                Update::Offline {
                    reason: "connection lost".into(),
                    unsent: vec![call.id],
                },
                w,
                cx,
            );
            assert!(p.draft.is_none() && p.pending.is_none());
            assert!(p.status.contains("Action not sent"));
            assert_eq!(p.connection_label(), "Local server unavailable");
            assert!(jobs.try_recv().is_err());
            p.receive(Update::Reply(Response::Denied), w, cx);
            assert_eq!(p.connection_label(), "Local server unavailable");
            assert!(p.status.contains("local server denied access"));
        });
    });
}

#[cfg(test)]
#[gpui::test]
fn local_home_launch_survives_a_full_background_queue(cx: &mut gpui::TestAppContext) {
    cx.update(crate::views::shell::tests::init);
    let (shell, cx) = cx.add_window_view(Shell::new);
    cx.run_until_parked();
    cx.update(|w, cx| {
        let hub = fleet(cx).unwrap();
        let view = shell.read(cx).sidebar.read(cx).remote_home_view();
        let service = hub.read(cx).service.clone();
        let panel = cx.new(|cx| Machines::new(service, false, w, cx));
        let (tx, _rx) = mpsc::sync_channel(2);
        let (read, _page) = futures::channel::oneshot::channel();
        let target = Target {
            local_workspace: Some(1),
            generation: "server".into(),
            project: "/repo".into(),
            checkout: "/repo".into(),
            ..Default::default()
        };
        tx.try_send((
            1,
            client::Job::HomeBrowse(target.clone(), Browse::WorkingFiles, read),
        ))
        .unwrap();
        let monitor = client::Handle(std::sync::Arc::default());
        monitor.select_local(target.clone(), &tx);
        panel.update(cx, |p, _| {
            p.key = local::KEY.into();
            p.connection = 1;
            p.online = true;
            p.access = Access::Development;
            p.worker = Some(tx);
            p.monitor = Some(monitor);
            p.target = target.clone();
            p.state = State {
                workspace: "Grove".into(),
                generation: target.generation.clone(),
                agents: vec!["Claude".into()],
                projects: vec![target.project.clone()],
                checkouts: [(
                    target.project.clone(),
                    vec![(target.checkout.clone(), "main".into())],
                )]
                .into(),
                detailed_catalogs: true,
                attachment_support: true,
                ..Default::default()
            };
        });
        hub.update(cx, |f, cx| {
            f.selected = Some(local::KEY.into());
            f.clients.insert(local::KEY.into(), panel.clone());
            f.choices.insert(
                local::KEY.into(),
                Choice {
                    target: target.clone(),
                    agent: "Claude".into(),
                    catalogs: [(
                        "Claude".into(),
                        Ok(std::rc::Rc::new(ModelCatalog::default())),
                    )]
                    .into(),
                    ..Default::default()
                },
            );
            let draft = RemoteDraft {
                destination: None,
                view: view.downgrade(),
                text: "check it".into(),
                prompt: "check it".into(),
                selection: std::sync::Arc::default(),
            };
            // A server without workspace previews can still refresh its
            // model list independently while the existing choice is valid.
            f.loading_local_models = true;
            f.choices.get_mut(local::KEY).unwrap().checked.insert(
                "Claude".into(),
                Instant::now()
                    .checked_sub(grove_core::composer_catalog::MODEL_MAX_AGE)
                    .unwrap(),
            );
            f.prepare_models(cx);
            assert!(f.note.is_empty() && panel.read(cx).pending.is_none());
            assert!(f.submit(draft.clone(), false, w, cx), "{}", f.note);
            assert!(!f.submit(draft, false, w, cx), "duplicate submission");
            assert_eq!(f.note, "");
            let client = panel.read(cx);
            assert!(client.active_launch().is_some());
            assert!(client.draft.as_ref().unwrap().source == target);
        });
    });
}

#[cfg(test)]
#[gpui::test]
fn local_activity_acknowledges_only_the_displayed_completion(cx: &mut gpui::TestAppContext) {
    use grove_core::provider::Provider;
    cx.update(crate::views::shell::tests::init);
    let (shell, cx) = cx.add_window_view(Shell::new);
    cx.run_until_parked();
    let panel = cx.update(|w, cx| {
        let hub = fleet(cx).unwrap();
        let service = hub.read(cx).service.clone();
        let panel = cx.new(|cx| Machines::new(service, false, w, cx));
        hub.update(cx, |f, _| {
            f.clients.insert(local::KEY.into(), panel.clone());
        });
        panel.update(cx, |p, cx| {
            let snap = crate::views::session_pane::tests::example(Provider::Claude, "/demo");
            p.key = local::KEY.into();
            p.online = true;
            p.managed = true;
            p.access = Access::Development;
            p.target = Target {
                session: 1,
                generation: "a".into(),
                project: "/demo".into(),
                checkout: "/demo".into(),
                local_workspace: Some(1),
                ..Default::default()
            };
            p.state.generation = "a".into();
            p.state.selected = 1;
            p.state
                .sessions
                .push((1, "Session".into(), "/demo".into(), "/demo".into()));
            p.state.session_cards.insert(
                1,
                SessionCard {
                    project: "demo".into(),
                    title: "Session".into(),
                    branch: "main".into(),
                    agent: Provider::Claude.agent(),
                    status: "Review".into(),
                    identity: ProjectIdentity::for_path("/demo"),
                    tasks: None,
                },
            );
            p.state.local_sidebar = Some(local::Sidebar {
                workspace: 1,
                others: std::collections::BTreeMap::default(),
                truncated: false,
                activity: [(
                    1,
                    local::NavigationActivity {
                        completion: Some((0, 1)),
                        preview: "Done".into(),
                        updated_at: None,
                    },
                )]
                .into(),
            });
            p.state.conversation = Some(Box::new(ConversationState::capture(&snap, p.access)));
            p.sync_conversation(w, cx);
        });
        assert!(switcher_activity(cx)[&1].0);
        shell.read(cx).sidebar.clone().update(cx, |s, cx| {
            s.connected = Some(panel.clone());
            cx.notify();
        });
        w.activate_window();
        panel
    });
    cx.run_until_parked();
    cx.update(|w, cx| {
        let _ = w.draw(cx);
        assert!(!switcher_activity(cx)[&1].0);
        assert_eq!(panel.read(cx).state.session_cards[&1].status, "Review");
        panel.update(cx, |p, _| {
            let activity = p
                .state
                .local_sidebar
                .as_mut()
                .unwrap()
                .activity
                .get_mut(&1)
                .unwrap();
            activity.completion = Some((0, 2));
        });
        assert!(switcher_activity(cx)[&1].0);
        panel.update(cx, |p, _| {
            p.state
                .local_sidebar
                .as_mut()
                .unwrap()
                .activity
                .get_mut(&1)
                .unwrap()
                .completion = Some((0, 1));
            p.state.generation = "b".into();
        });
        assert!(switcher_activity(cx)[&1].0);
    });
}
