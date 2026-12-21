//! Window-local mirrors. A remote session never joins the controller's registry,
//! opens a provider process or persists its host's working directory.
use super::*;
use crate::{
    entities::codex_session::CodexSession,
    views::{codex_view::CodexView, components, status},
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

fn token_count(value: u64) -> String {
    let mut text = value.to_string();
    for index in (1..text.len()).rev().skip(2).step_by(3) {
        text.insert(index, ',');
    }
    text
}

pub(super) struct Conversation {
    pub(super) session: Entity<CodexSession>,
    pub(super) view: Entity<CodexView>,
    pub(super) readonly: bool,
    pub(super) refresh_error: Option<String>,
    pub(super) disclosure: crate::views::sidebar::AgentDisclosure,
    pub(super) side_chat: side_chat::SideChat,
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
        Self {
            session,
            view,
            readonly,
            refresh_error: None,
            disclosure: Default::default(),
            side_chat,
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
        let mut panel = render::checkout_body();
        let usage = state.saved.context.filter(|u| u.window > 0);
        let mut percent = None;
        if let Some(usage) = usage {
            let color = if usage.percent() >= 80 {
                c::AMBER()
            } else {
                c::FG()
            };
            let fraction = (usage.used as f32 / usage.window as f32).min(1.);
            const SEGMENTS: usize = 20;
            const METER_HEIGHT: f32 = 5.;
            let meter = div()
                .flex()
                .gap(rpx(SPACE_XS))
                .children((0..SEGMENTS).map(|i| {
                    let fill = (fraction * SEGMENTS as f32 - i as f32).clamp(0., 1.);
                    div().flex_1().h(rpx(METER_HEIGHT)).bg(c::BORDER()).child(
                        div()
                            .h_full()
                            .w(gpui::relative(fill))
                            .bg(if usage.percent() >= 80 {
                                color
                            } else {
                                c::FG_MUTE()
                            }),
                    )
                }));
            percent = Some(
                render::note(format!("{}% used", usage.percent()))
                    .text_size(rpx(TEXT_TITLE))
                    .text_color(color)
                    .ml_auto(),
            );
            panel = panel.child(meter).child(render::note(format!(
                "{} tokens left",
                token_count(usage.window.saturating_sub(usage.used))
            )));
        } else {
            panel = panel.child(render::note("Usage unavailable"));
        }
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
                    panel = panel.child(
                        div()
                            .flex()
                            .justify_between()
                            .gap(rpx(SPACE_SM))
                            .mt(rpx(SPACE_SM))
                            .pt(rpx(SPACE_LG))
                            .border_t_1()
                            .border_color(c::BORDER())
                            .child(render::note(format!("{} limit", limit.name)).min_w_0())
                            .child(
                                render::note(format!("{remaining:.0}% remaining"))
                                    .text_color(c::FG())
                                    .flex_shrink_0(),
                            ),
                    );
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
        .child(icon("refresh", ICON_MD, c::FG_DIM()))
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
            .child(crate::views::sidebar::checkout_divider(
                "remote-context-divider",
            ))
            .child(
                crate::views::sidebar::checkout_section_heading("remote-context-header", "Context")
                    .gap(rpx(SPACE_MD))
                    .text_size(rpx(TEXT_TITLE))
                    .text_color(c::FG())
                    .child(refresh)
                    .children(percent),
            )
            .child(panel)
    }
    pub(super) fn conversation_header(&self, cx: &mut Context<Self>) -> gpui::Div {
        let launch = self.active_launch();
        let loading = self.loading_conversation();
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
        div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .h(rpx(APPBAR_H))
            .pl(rpx(SPACE_3XL))
            .pr(rpx(SPACE_20))
            .gap(rpx(SPACE_MD))
            .when_some(self.header_insets, |d, (left, right)| {
                d.mt(rpx(APPBAR_TOP_INSET))
                    .pl(rpx(SPACE_3XL + left))
                    .pr(rpx(SPACE_20 + right))
            })
            .text_size(rpx(TEXT_SMALL))
            .text_color(c::FG_MUTE())
            .min_w_0()
            .child(
                div()
                    .min_w_0()
                    .max_w(gpui::relative(0.17))
                    .truncate()
                    .child(card.project.clone()),
            )
            .when(!self.target.project.is_empty(), |row| {
                row.child("/").child(
                    div()
                        .min_w_0()
                        .max_w(gpui::relative(0.17))
                        .truncate()
                        .child(card.branch.clone()),
                )
            })
            .when(self.remote_files.is_some(), |d| {
                d.child(icon("laptop", ICON_SM, c::MAGENTA())).child(
                    div()
                        .min_w_0()
                        .max_w(gpui::relative(0.17))
                        .truncate()
                        .text_color(c::FG_DIM())
                        .child(self.state.computer.clone()),
                )
            })
            .child(icon(card.agent.icon_name(), ICON_LG, c::FG()))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(rpx(TEXT_BODY))
                    .text_color(c::FG())
                    .child(card.title.clone()),
            )
            .child(
                div()
                    .flex()
                    .flex_shrink_0()
                    .items_center()
                    .gap(rpx(SPACE_SM))
                    .text_size(rpx(TEXT_MICRO))
                    .text_color(kind.color())
                    .child(status::mark("remote-header-status", kind, ICON_SM, cx))
                    .child(label.to_owned()),
            )
            .child(
                Shell::window_drag_area("remote-session-drag")
                    .flex_1()
                    .h(rpx(APPBAR_H)),
            )
            .child({
                let mut controls = div()
                    .flex()
                    .items_center()
                    .flex_shrink_0()
                    .gap(rpx(SPACE_LG));
                for (id, label, glyph, active, action) in [
                    (
                        "remote-side-chat",
                        "side chat",
                        "message-circle",
                        self.side_chat_open,
                        Ui::SideChat,
                    ),
                    (
                        "remote-checkout",
                        "right panel",
                        "panel-right",
                        self.checkout_visible(),
                        Ui::Checkout,
                    ),
                    (
                        "remote-files",
                        "files",
                        "folder",
                        self.files_open,
                        Ui::Files,
                    ),
                ] {
                    let available = if matches!(action, Ui::SideChat) {
                        self.access >= Access::Agents && (loading || self.state.side_chat.is_some())
                    } else {
                        (self.access == Access::Development && !self.target.project.is_empty())
                            || (matches!(action, Ui::Checkout)
                                && (loading || self.state.artifact_support))
                    };
                    if launch.is_some() || !available {
                        continue;
                    }
                    let title = match (label, active) {
                        ("side chat", true) => "Hide side chat",
                        ("side chat", false) => "Show side chat",
                        ("files", true) => "Hide files",
                        ("files", false) => "Show files",
                        (_, true) => "Hide right panel",
                        (_, false) => "Show right panel",
                    };
                    if loading {
                        controls = controls.child(
                            components::disabled_header_control(id, title).child(icon(
                                glyph,
                                ICON_LG,
                                c::FG_DIM(),
                            )),
                        );
                        continue;
                    }
                    let click = action.clone();
                    controls = controls.child(
                        components::header_control_with_label_tooltip(id, title)
                            .tab_index(0)
                            .aria_expanded(active)
                            .focus_visible(|s| s.bg(c::BG_HOVER()))
                            .when(active, |s| s.bg(c::BG_HOVER()))
                            .child(icon(glyph, ICON_LG, c::FG_DIM()))
                            .on_click(cx.listener(move |p, _, w, cx| {
                                p.toggle_remote_panel(click.clone(), w, cx)
                            }))
                            .on_key_down(cx.listener(
                                move |p, event: &gpui::KeyDownEvent, w, cx| {
                                    if matches!(event.keystroke.key.as_str(), "enter" | "space")
                                        && !event.is_held
                                    {
                                        p.toggle_remote_panel(action.clone(), w, cx);
                                        w.prevent_default();
                                        cx.stop_propagation();
                                    }
                                },
                            )),
                    );
                }
                controls
            })
    }
    fn toggle_remote_panel(&mut self, action: Ui, w: &mut Window, cx: &mut Context<Self>) {
        if let Err(error) = self.action(action, w, cx) {
            self.conversation_error(error.to_string(), cx);
        }
        cx.notify();
    }
    pub(crate) fn conversation_view(&self) -> Option<Entity<CodexView>> {
        self.active_conversation().map(|c| c.view.clone())
    }
}
