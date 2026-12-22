//! Window-local mirrors. A remote session never joins the controller's registry,
//! opens a provider process or persists its host's working directory.
use super::*;
use crate::{
    entities::codex_session::CodexSession,
    views::{
        codex_view::CodexView,
        components,
        session_pane::{title, usage},
        status,
    },
};
use grove_core::provider::SavedSession;

// Turn and checkout revision change as the same conversation progresses.
fn same_session(a: &Target, b: &Target) -> bool {
    a.session == b.session
        && a.generation == b.generation
        && a.local_workspace == b.local_workspace
        && a.project == b.project
        && a.checkout == b.checkout
}

pub(super) struct Conversation {
    pub(super) session: Entity<CodexSession>,
    pub(super) view: Entity<CodexView>,
    pub(super) readonly: bool,
    pub(super) refresh_error: Option<String>,
    pub(super) disclosure: crate::views::sidebar::AgentDisclosure,
    pub(super) side_chat: side_chat::SideChat,
    pub(super) pane: crate::views::session_pane::PaneState,
    title_editor: Option<title::Editor>,
    title_focus: gpui::FocusHandle,
    _pane_events: gpui::Subscription,
    _drafts: Vec<gpui::Subscription>,
}

impl RemoteDraft {
    pub(super) fn pending_bubble(&self, id: &str) -> serde_json::Value {
        let mut message = self.message(id);
        message["localPending"] = true.into();
        message
    }

    pub(super) fn message(&self, id: &str) -> serde_json::Value {
        let mut text = self.prompt.clone();
        for path in &self.selection.files {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(&crate::paths::path_basename(&path.to_string_lossy()));
        }
        let mut content = vec![serde_json::json!({"type":"text","text":text})];
        content.extend(
            self.selection
                .images
                .iter()
                .map(|url| serde_json::json!({"type":"image","url":url})),
        );
        serde_json::json!({"type":"userMessage","id":id,"content":content})
    }
}

impl Conversation {
    fn matches(&self, target: &Target, readonly: bool, cx: &App) -> bool {
        self.readonly == readonly
            && self
                .view
                .read(cx)
                .remote_target
                .as_ref()
                .is_some_and(|source| same_session(source, target))
    }

    pub(super) fn launch(
        mut snapshot: grove_core::provider::Snapshot,
        draft: &RemoteDraft,
        target: &Target,
        card: &SessionCard,
        w: &mut Window,
        cx: &mut Context<Machines>,
    ) -> Self {
        // This mirror has no transport. The first host snapshot replaces its projected row.
        snapshot.saved.key = random();
        snapshot.saved.thread_id = Some(snapshot.saved.key.clone());
        snapshot.saved.project.clone_from(&card.project);
        snapshot.saved.cwd.clear();
        snapshot.status = grove_core::provider::Status::Starting;
        snapshot.saved.items = vec![draft.pending_bubble("remote-launch")].into();
        Self::new(snapshot, target, card, false, w, cx)
    }
    fn new(
        snapshot: grove_core::provider::Snapshot,
        target: &Target,
        card: &SessionCard,
        readonly: bool,
        w: &mut Window,
        cx: &mut Context<Machines>,
    ) -> Self {
        let saved = snapshot.saved.clone();
        let session = cx.new(|cx| {
            let mut mirror = CodexSession::draft_pending(saved, cx);
            mirror.catalog_loading = false;
            mirror.state = snapshot.into();
            mirror
        });
        let panel = cx.weak_entity();
        let view = cx.new(|cx| {
            let mut view = if readonly {
                CodexView::history(session.clone(), w, cx)
            } else {
                CodexView::new(session.clone(), w, cx)
            };
            view.remote = Some(panel);
            view.remote_target = Some(target.clone());
            view.set_checkout_context(card.branch.clone(), card.branch.clone(), cx);
            view
        });
        let side_chat = side_chat::SideChat::new(w, cx);
        let pane_events = cx.subscribe(&view, |this, view, event, cx| {
            if matches!(event, crate::views::codex_view::CodexViewEvent::TaskJump)
                && this.narrow_conversation()
                && this.conversation_view().as_ref() == Some(&view)
            {
                this.checkout_width_override = false;
                this.sync_artifacts();
                cx.notify();
            }
        });
        Self {
            session,
            view,
            readonly,
            refresh_error: None,
            disclosure: Default::default(),
            side_chat,
            pane: crate::views::session_pane::PaneState::default(),
            title_editor: None,
            title_focus: cx.focus_handle(),
            _pane_events: pane_events,
            _drafts: Vec::new(),
        }
    }
}
impl Machines {
    pub(crate) fn queue_state(
        &self,
        target: &Target,
    ) -> Option<&crate::remote::interactions::Queue> {
        (self.supports_parity() && self.matches_session(target))
            .then(|| self.state.conversation.as_ref().map(|c| &c.queue))
            .flatten()
    }
    pub(crate) fn checkpoint(&self, target: &Target, id: &str) -> Option<bool> {
        if !self.matches_session(target) {
            return None;
        }
        self.state
            .conversation
            .as_ref()?
            .history
            .as_ref()?
            .checkpoint(id)
    }
    pub(crate) fn supports_development(&self) -> bool {
        self.state.parity && self.access == Access::Development
    }
    pub(crate) fn supports_parity(&self) -> bool {
        self.state.parity
    }
    pub(crate) fn matches_session(&self, target: &Target) -> bool {
        self.online
            && self.target.session != 0
            && self.state.selected == target.session
            && same_session(&self.target, target)
            && self.state.generation == target.generation
            && self.access >= Access::Agents
    }

    pub(super) fn fork_message(
        &self,
        id: &str,
        cx: &App,
    ) -> Option<grove_core::provider::SavedComposerDraft> {
        self.active_conversation()?
            .session
            .read(cx)
            .state
            .saved
            .items
            .iter()
            .find(|item| item["id"] == id && item["type"] == "userMessage")
            .map(|item| CodexView::remote_message_draft(item))
    }
    pub(super) fn sync_conversation(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.managed {
            return;
        }
        if self.active_launch().is_some() {
            return;
        }
        let s = &self.state;
        self.conversations.retain(|(generation, id), _| {
            generation == &s.generation
                && (s.session_cards.contains_key(id)
                    || s.sessions.iter().any(|row| row.0 == *id)
                    || s.local_sidebar.as_ref().is_some_and(|index| {
                        index.truncated
                            || index
                                .others
                                .values()
                                .flatten()
                                .any(|row| row.session == *id)
                    }))
        });
        if s.selected == 0
            || s.selected != self.target.session
            || self.target.generation != s.generation
        {
            return;
        }
        let Some(data) = s.conversation.as_ref() else {
            return;
        };
        let Some(card) = s.session_cards.get(&s.selected) else {
            return;
        };
        let readonly = self.access == Access::View;
        let key = (s.generation.clone(), s.selected);
        if self
            .conversations
            .get(&key)
            .is_some_and(|c| !c.matches(&self.target, readonly, cx))
        {
            self.conversations.remove(&key);
        }
        let conversation = self.conversations.entry(key).or_insert_with(|| {
            let mut saved =
                SavedSession::empty(random(), data.provider, card.project.clone(), String::new());
            // Opaque display identity. Never resolve the host's cwd or thread locally.
            saved.thread_id = Some(saved.key.clone());
            let mut snapshot = grove_core::provider::Snapshot::new(saved);
            data.apply(&mut snapshot, s.turn.clone());
            Conversation::new(snapshot, &self.target, card, readonly, w, cx)
        });
        if conversation._drafts.is_empty()
            && !readonly
            && !s.draft_identity.is_empty()
            && !self.key.is_empty()
        {
            conversation._drafts = drafts::watch(
                &self.key,
                &s.draft_identity,
                &conversation.session,
                &conversation.view,
                &conversation.side_chat.input,
                w,
                cx,
            );
        }
        conversation.side_chat.sync(s.side_chat.as_ref(), w, cx);
        conversation.session.update(cx, |session, cx| {
            data.apply(&mut session.state, s.turn.clone());
            session.state.saved.title = Some(card.title.clone());
            cx.notify();
        });
        if !readonly
            && self
                .fork_draft
                .as_ref()
                .is_some_and(|(g, id, _)| g == &s.generation && *id == s.selected)
        {
            if let Some((_, _, draft)) = self.fork_draft.take() {
                conversation
                    .view
                    .update(cx, |view, cx| view.restore_remote_draft(draft, w, cx));
            }
        }
        if self.focus.is_focused(w) && !readonly {
            conversation.view.focus_handle(cx).focus(w, cx);
        }
    }
    // Selection is immediate. A card or a cached transcript can be displayed
    // while the monitor catches up, but neither grants access to live actions.
    pub(crate) fn loading_conversation(&self) -> bool {
        use grove_core::agent::Agent;
        let t = &self.target;
        self.managed
            && self.key == local::KEY
            && t.session != 0
            && t.session != self.state.selected
            && t.generation == self.state.generation
            && (self.state.parity || self.state.local_sidebar.is_some())
            && self
                .state
                .session_cards
                .get(&t.session)
                .is_some_and(|card| matches!(card.agent, Agent::Codex | Agent::Claude))
            && self
                .state
                .sessions
                .iter()
                .any(|(id, _, checkout, project)| {
                    *id == t.session && *checkout == t.checkout && *project == t.project
                })
    }

    pub(crate) fn displayed_conversation(&self, cx: &App) -> Option<Entity<CodexView>> {
        if let Some((_, launch)) = self.active_launch() {
            return Some(launch.view.clone());
        }
        if self.loading_conversation() {
            return self
                .conversations
                .get(&(self.target.generation.clone(), self.target.session))
                .filter(|c| c.matches(&self.target, self.access == Access::View, cx))
                .map(|c| c.view.clone());
        }
        self.conversation_view()
    }

    pub(super) fn active_conversation(&self) -> Option<&Conversation> {
        if !self.state.session_cards.contains_key(&self.target.session)
            || self.target.session != self.state.selected
            || self.target.generation != self.state.generation
            || self.state.conversation.is_none()
        {
            return None;
        }
        self.conversations
            .get(&(self.target.generation.clone(), self.target.session))
    }
    pub(super) fn conversation_error(&self, msg: String, cx: &mut Context<Self>) {
        if let Some(active) = self.active_conversation() {
            active.session.update(cx, |session, cx| {
                session.state.error = Some(msg);
                cx.notify()
            });
        }
    }
    #[cfg(test)]
    pub(super) fn fixture_child(&mut self, cx: &mut Context<Self>) {
        use grove_core::provider::{Subagent, SubagentStatus};
        let active = self.active_conversation().unwrap();
        active.session.update(cx,|s,cx|{
            s.state.saved.work_periods[0].subagents.push(Subagent{id:"qa-child".into(),name:"Regression tests".into(),task:Some("Check draft recovery".into()),activity:"Tested session switching".into(),role:None,status:SubagentStatus::Completed});
            s.state.subagent_activity.entry("qa-child".into()).or_default().items.push(serde_json::json!({"id":"result","type":"agentMessage","text":"The draft and attachments survived switching sessions."}));
            cx.notify();
        });
        cx.notify();
    }
    pub(super) fn session_details(&self, w: &Window, cx: &Context<Self>) -> gpui::Div {
        let Some(active) = self.active_conversation() else {
            return div();
        };
        let state = &active.session.read(cx).state;
        let mut panel = render::checkout_body()
            .px(rpx(SPACE_3XL))
            .gap(rpx(SPACE_LG));
        let usage = state.saved.context.filter(|u| u.window > 0);
        let provider = state.saved.provider;
        let identity = usage::context_model(state)
            .or(state.model.as_deref())
            .unwrap_or(provider.label());
        panel = panel.child(
            div()
                .flex()
                .w_full()
                .min_w_0()
                .gap(rpx(SPACE_SM))
                .items_center()
                .text_size(rpx(TEXT_SMALL))
                .text_color(c::FG_DIM())
                .child(icon(provider.agent().icon_name(), ICON_SM, c::FG_DIM()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(identity.to_owned()),
                )
                .when_some(state.saved.context_details.as_ref(), |row, details| {
                    row.child(
                        div()
                            .flex_shrink_0()
                            .text_size(rpx(TEXT_MICRO))
                            .child(format!(
                                "Measured {}",
                                usage::measured_age(details.measured_at)
                            )),
                    )
                }),
        );
        let percent = usage.map(|usage| {
            div()
                .ml_auto()
                .text_size(rpx(TEXT_SMALL))
                .text_color(if usage.percent() >= usage::WARNING_PERCENT {
                    c::AMBER()
                } else {
                    c::FG()
                })
                .child(format!("{}% used", usage.percent()))
        });
        panel = match usage {
            Some(usage) => panel.child(usage::occupancy(usage)),
            None => panel.child(render::note("Usage unavailable").text_size(rpx(TEXT_SMALL))),
        };
        if let Some(error) = &active.refresh_error {
            let warning = if usage.is_some() {
                "Refresh failed. Values may be stale."
            } else {
                "Refresh failed."
            };
            panel = panel.child(render::note(format!("{warning} {error}")).text_color(c::AMBER()));
        }
        if let Some(details) = &state.saved.context_details {
            for category in &details.categories {
                panel = panel.child(render::note(format!(
                    "{} · {}",
                    category.label, category.tokens
                )));
                for entry in &category.entries {
                    panel = panel.child(
                        render::note(format!("{} · {}", entry.label, entry.tokens))
                            .pl(rpx(SPACE_LG)),
                    );
                }
            }
        }
        if let Some(usage) = &state.account_usage {
            for limit in &usage.windows {
                if let Some(remaining) = limit.remaining_percent {
                    panel = panel.child(usage::allowance(&limit.name, remaining));
                }
            }
        }
        let target = self.target.clone();
        let refresh = components::transcript_action(
            "remote-context-refresh",
            "Refresh context",
            false,
            w,
            cx,
        )
        .icon_only()
        .child(icon("refresh", ICON_SM, c::FG_DIM()))
        .on_click(cx.listener(move |this, _, _, cx| {
            if this.matches_session(&target) {
                if let Err(e) =
                    this.send(Op::Session(crate::remote::SessionCommand::RefreshContext))
                {
                    if let Some(conversation) = this
                        .conversations
                        .get_mut(&(target.generation.clone(), target.session))
                    {
                        conversation.refresh_error = Some(e.to_string());
                    }
                } else {
                    this.pending_context = Some((target.generation.clone(), target.session));
                }
                cx.notify();
            }
        }));
        div()
            .flex()
            .flex_col()
            .gap(rpx(SPACE_SM))
            .flex_shrink_0()
            .pb(rpx(SPACE_3XL))
            .child(crate::views::sidebar::checkout_divider(
                "remote-context-divider",
            ))
            .child(
                crate::views::sidebar::checkout_section_heading("remote-context-header", "Context")
                    .gap(rpx(SPACE_MD))
                    .px(rpx(SPACE_3XL))
                    .text_color(c::FG())
                    .child(refresh)
                    .children(percent),
            )
            .child(panel)
    }
    fn editable_conversation(&self, target: &Target) -> Option<&Conversation> {
        if !self.supports_parity() || !self.matches_session(target) {
            return None;
        }
        self.active_conversation().filter(|c| !c.readonly)
    }

    fn edit_title(&mut self, target: &Target, w: &mut Window, cx: &mut Context<Self>) {
        if self.editable_conversation(target).is_none() {
            return;
        }
        let id = (target.generation.clone(), target.session);
        let text = &self.state.session_cards[&target.session].title;
        let target = target.clone();
        let editor = title::Editor::new(text, w, cx, move |this, action, w, cx| {
            this.finish_title_edit(&target, action, w, cx);
        });
        if let Some(c) = self.conversations.get_mut(&id) {
            c.title_editor = Some(editor);
            cx.notify();
        }
    }

    fn finish_title_edit(
        &mut self,
        target: &Target,
        action: title::Action,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self
            .editable_conversation(target)
            .and_then(|c| c.title_editor.as_ref())
        else {
            return;
        };
        let command = match action {
            title::Action::Save => {
                let Some(title) = editor.value(cx) else {
                    return;
                };
                Some(SessionCommand::Rename(title))
            }
            title::Action::Regenerate => Some(SessionCommand::RegenerateTitle),
            title::Action::Cancel => None,
        };
        if let Some(command) = command {
            if let Err(error) = self.send(Op::Session(command)) {
                self.conversation_error(error.to_string(), cx);
                return;
            }
        }
        if let Some(c) = self
            .conversations
            .get_mut(&(target.generation.clone(), target.session))
        {
            c.title_editor = None;
            c.title_focus.focus(w, cx);
        }
        cx.notify();
    }

    pub(super) fn conversation_header(&self, w: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        use crate::views::session_pane::{self as pane, header, Page as PanePage};
        let width = self.session_width.map_or(f32::INFINITY, |available| {
            let frame = pane::Frame::new(self.pane_width, available);
            if self.has_right_pane() && !frame.single {
                available - frame.width
            } else {
                available
            }
        });
        let launch = self.active_launch();
        let card = launch
            .map(|(card, _)| card)
            .unwrap_or_else(|| &self.state.session_cards[&self.target.session]);
        let label = if self.online {
            if launch.is_some() {
                self.pending_label().unwrap_or("Starting")
            } else {
                card.status.as_str()
            }
        } else if self.key == local::KEY {
            self.connection_label()
        } else {
            "Disconnected"
        };
        let kind = if !self.online {
            status::StatusKind::Disconnected
        } else if launch.is_some() {
            status::StatusKind::Pending
        } else {
            status::session_kind(label)
        };
        let active = self.active_conversation();
        let shown = self.has_right_pane();
        let mut progress = active
            .filter(|_| self.access >= Access::Agents)
            .and_then(|c| c.view.update(cx, CodexView::session_task_header));
        if !self.online {
            // The last received count is useful offline. Avoid presenting an
            // unconfirmed step as the other computer's current activity.
            if let Some(task) = progress.as_mut().filter(|p| p.done < p.total) {
                task.step = None;
            }
        }
        let nav = self.pane_navigation();
        let tool = if shown {
            self.current_tool()
        } else {
            active.and_then(|c| c.pane.hidden_tool)
        };
        let info = header::Header {
            width,
            destination: nav.destination(self.pane_page(), tool),
            shown,
            unseen: active.is_some_and(|c| c.pane.outputs.unseen()),
            progress,
        };
        let status = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .gap(rpx(SPACE_SM))
            .text_size(rpx(TEXT_SMALL))
            .text_color(kind.color())
            .id("remote-header-status-label")
            .role(gpui::Role::Status)
            .child(status::mark("remote-header-status", kind, ICON_SM, cx))
            .aria_label(label.to_owned())
            .when(width >= header::STATUS_MIN_WIDTH, |d| {
                d.child(label.to_owned())
            })
            .when(
                self.access == Access::View && width >= header::COMPACT_WIDTH,
                |d| {
                    d.child(
                        div()
                            .ml(rpx(SPACE_SM))
                            .text_color(c::FG_DIM())
                            .child("Shared session"),
                    )
                },
            );
        let editable = self.editable_conversation(&self.target);
        let editing = editable.and_then(|c| c.title_editor.as_ref());
        let id = self.target.session;
        let title = if let Some(editor) = editing {
            let regenerate = self.pending.is_none()
                && active.is_some_and(|c| {
                    let state = &c.session.read(cx).state;
                    !state.title_generation_pending
                        && state
                            .saved
                            .items
                            .iter()
                            .any(|item| item["type"] == "userMessage")
                });
            editor.render(id, regenerate, w, cx).into_any_element()
        } else {
            let text = card.title.split_whitespace().collect::<Vec<_>>().join(" ");
            let label = title::label(id, &text, text.clone(), true, w);
            if let Some(c) = editable {
                let target = self.target.clone();
                let owner = cx.weak_entity();
                title::editable(id, label, &c.title_focus, None, move |w, cx| {
                    let _ = owner.update(cx, |this, cx| this.edit_title(&target, w, cx));
                })
            } else {
                label.into_any_element()
            }
        };
        let identity = info.identity(
            icon(card.agent.icon_name(), header::PROVIDER_SIZE, c::FG()).flex_shrink_0(),
            title,
            editing.is_none().then_some(status.into_any_element()),
            cx.listener(|this, _, w, cx| {
                this.pane_action(&pane::Action::Select(PanePage::Session), w, cx);
            }),
        );
        let scope = (editing.is_none() && !self.target.project.is_empty()).then(|| {
            use gpui_component::menu::PopupMenuItem;
            let project = card.project.clone();
            let branch = card.branch.clone();
            let computer = self.state.computer.clone();
            let key = self.key.clone();
            let target = self.target.clone();
            let can_choose =
                self.matches_session(&target) && self.state.projects.contains(&target.project);
            let available = |path: &str| {
                can_choose
                    && self
                        .state
                        .checkouts
                        .get(&target.project)
                        .is_some_and(|rows| rows.iter().any(|(p, _)| p == path))
            };
            let project_available = available(&target.project);
            let checkout_available = available(&target.checkout);
            header::project_menu(
                ("connected-project", self.target.session),
                project.clone(),
                components::project_symbol(card.identity, ICON_MD),
                info.compact(),
                move |_, _| {
                    let mut entries = vec![PopupMenuItem::label(computer.clone())];
                    for (label, glyph, value, path, enabled) in [
                        (
                            "Project",
                            "folder",
                            &project,
                            &target.project,
                            project_available,
                        ),
                        (
                            "Checkout",
                            "git-branch",
                            &branch,
                            &target.checkout,
                            checkout_available,
                        ),
                    ] {
                        if value.is_empty() {
                            continue;
                        }
                        let row = format!("{label}   {value}");
                        entries.push(if enabled {
                            let destination = fleet::RemoteTarget {
                                key: key.clone(),
                                target: target.clone(),
                            };
                            let path = path.clone();
                            components::project_menu_action(row, glyph)
                                .on_click(move |_, _, cx| destination.open_home(&path, cx))
                        } else {
                            PopupMenuItem::label(row)
                        });
                    }
                    entries
                },
                w,
                cx,
            )
        });
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .min_w_0()
            .h(rpx(pane::HEADER_H))
            .px(rpx(SPACE_3XL))
            .gap(rpx(SPACE_LG))
            .border_b_1()
            .border_color(c::BORDER_SOFT())
            .when_some(self.header_insets, |d, (left, right)| {
                d.mt(rpx(APPBAR_TOP_INSET))
                    .pl(rpx(SPACE_3XL + left))
                    .pr(rpx(SPACE_3XL + right))
            })
            .child(identity)
            .child(
                Shell::window_drag_area("remote-session-drag")
                    .w(rpx(CHROME_CONTROL_H))
                    .h_full(),
            )
            .when(
                editing.is_none() && (self.files_open || scope.is_none()) && !info.compact(),
                |d| {
                    d.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(rpx(SPACE_SM))
                            .min_w_0()
                            .max_w(gpui::relative(0.22))
                            .child(icon("laptop", ICON_SM, c::FG_DIM()).flex_shrink_0())
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(rpx(TEXT_SMALL))
                                    .text_color(c::FG_DIM())
                                    .child(self.state.computer.clone()),
                            ),
                    )
                },
            )
            .children(scope)
            .when_some(
                active.filter(|_| {
                    !shown && (self.state.artifact_support || self.access >= Access::Agents)
                }),
                |row, session| {
                    row.child(
                        info.restore(
                            cx.listener(|this, _, w, cx| this.restore_session_pane(w, cx)),
                        )
                        .track_focus(session.pane.toggle_focus(cx)),
                    )
                },
            )
    }
    pub(crate) fn conversation_view(&self) -> Option<Entity<CodexView>> {
        self.active_conversation().map(|c| c.view.clone())
    }
}
