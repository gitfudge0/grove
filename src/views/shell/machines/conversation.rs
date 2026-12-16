//! Window-local mirrors. A remote session never joins the controller's registry,
//! opens a provider process or persists its host's working directory.
use super::*;
use crate::{
    entities::codex_session::CodexSession,
    views::{codex_view::CodexView, components, status},
};
use grove_core::provider::SavedSession;

fn token_count(value: u64) -> String {
    let mut text = value.to_string();
    for index in (1..text.len()).rev().skip(2).step_by(3) {
        text.insert(index, ',');
    }
    text
}

pub(super) struct Conversation {
    session: Entity<CodexSession>,
    pub(super) view: Entity<CodexView>,
    readonly: bool,
    child: Option<(String, Entity<CodexView>)>,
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
            child: None,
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
            && self.target.session == target.session
            && self.target.generation == target.generation
            && self.state.generation == target.generation
            && self.target.project == target.project
            && self.target.checkout == target.checkout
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
        if self.draft.as_ref().is_some_and(|d| d.launch.is_some()) {
            return;
        }
        let s = &self.state;
        self.conversations.retain(|(generation, id), _| {
            generation == &s.generation && s.sessions.iter().any(|row| row.0 == *id)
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
            .is_some_and(|c| c.readonly != readonly)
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
    fn toggle_child(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let key = (self.target.generation.clone(), self.target.session);
        let Some(active) = self.conversations.get_mut(&key) else {
            return;
        };
        if active
            .child
            .as_ref()
            .is_some_and(|(selected, _)| selected == id)
        {
            active.child = None;
        } else if !active.readonly {
            let panel = cx.weak_entity();
            let view = cx.new(|cx| {
                let mut v = CodexView::child_preview(active.session.clone(), id.into(), w, cx);
                v.remote = Some(panel);
                v.remote_target = Some(self.target.clone());
                v
            });
            active.child = Some((id.into(), view));
        }
        cx.notify();
    }
    pub(super) fn child_activity(&self, cx: &Context<Self>) -> Option<gpui::Div> {
        use crate::views::sidebar::{checkout_agent_row, checkout_agents};
        const PREVIEW_HEIGHT: f32 = 360.;
        let active = self.active_conversation()?;
        let saved = &active.session.read(cx).state.saved;
        let agents = checkout_agents(&saved.work_periods);
        if agents.is_empty() {
            return None;
        }
        let mut panel = render::checkout_group("remote-agents-divider", "Agents");
        for agent in agents.iter().rev() {
            let expanded = active.child.as_ref().filter(|(id, _)| id == &agent.id);
            let target = self.target.clone();
            let id = agent.id.clone();
            let toggle = move |this: &mut Machines, w: &mut Window, cx: &mut Context<Machines>| {
                if this.matches_session(&target) {
                    this.toggle_child(&id, w, cx)
                }
            };
            let click = toggle.clone();
            panel = panel.child(
                checkout_agent_row(agent, saved.provider.agent().icon_name(), cx)
                    .tab_index(0)
                    .aria_expanded(expanded.is_some())
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, w, cx| click(this, w, cx)))
                    .on_key_down(cx.listener(move |this, e: &gpui::KeyDownEvent, w, cx| {
                        if !e.is_held && matches!(e.keystroke.key.as_str(), "enter" | "space") {
                            toggle(this, w, cx);
                            w.prevent_default();
                            cx.stop_propagation();
                        }
                    })),
            );
            if let Some((_, view)) = expanded {
                panel = panel.child(
                    div()
                        .h(rpx(PREVIEW_HEIGHT))
                        .w_full()
                        .overflow_hidden()
                        .child(view.clone()),
                );
            }
        }
        Some(panel)
    }
    #[cfg(test)]
    pub(super) fn fixture_child(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        use grove_core::provider::{Subagent, SubagentStatus};
        let active = self.active_conversation().unwrap();
        active.session.update(cx,|s,cx|{
            s.state.saved.work_periods[0].subagents.push(Subagent{id:"qa-child".into(),name:"Regression tests".into(),task:Some("Check draft recovery".into()),activity:"Tested session switching".into(),role:None,status:SubagentStatus::Completed});
            s.state.subagent_activity.entry("qa-child".into()).or_default().items.push(serde_json::json!({"id":"result","type":"agentMessage","text":"The draft and attachments survived switching sessions."}));
            cx.notify();
        });
        self.toggle_child("qa-child", w, cx);
    }
    pub(super) fn session_details(&self, w: &Window, cx: &Context<Self>) -> gpui::Div {
        let Some(active) = self.active_conversation() else {
            return div();
        };
        let state = &active.session.read(cx).state;
        let mut panel = render::checkout_body();
        if let Some(usage) = state.saved.context.filter(|u| u.window > 0) {
            let color = if usage.percent() >= 80 {
                c::AMBER()
            } else {
                c::FG()
            };
            let fraction = (usage.used as f32 / usage.window as f32).min(1.);
            const SEGMENTS: usize = 26;
            let meter = div()
                .flex()
                .gap(rpx(SPACE_XS))
                .children((0..SEGMENTS).map(|i| {
                    let fill = (fraction * SEGMENTS as f32 - i as f32).clamp(0., 1.);
                    div().flex_1().h(rpx(SPACE_XL)).bg(c::BORDER()).child(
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
            panel = panel
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(rpx(SPACE_MD))
                        .child(
                            div()
                                .text_size(rpx(TEXT_DISPLAY))
                                .text_color(color)
                                .child(token_count(usage.window.saturating_sub(usage.used))),
                        )
                        .child(render::note("tokens left")),
                )
                .child(meter)
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .child(render::note(format!("{} total", token_count(usage.window))))
                        .child(
                            render::note(format!("{}% used", usage.percent())).text_color(color),
                        ),
                );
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
                    this.status = e.to_string();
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
                    .justify_between()
                    .child(refresh),
            )
            .child(panel)
    }
    pub(super) fn conversation_header(&self, cx: &mut Context<Self>) -> gpui::Div {
        let launch = self.draft.as_ref().and_then(|d| d.launch.as_ref());
        let card = launch
            .map(|(card, _)| card)
            .unwrap_or_else(|| &self.state.session_cards[&self.state.selected]);
        let label = if self.online {
            if launch.is_some() {
                self.pending_label().unwrap_or("Starting")
            } else {
                card.status.as_str()
            }
        } else {
            "Disconnected"
        };
        let kind = if launch.is_some() && self.online {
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
            .child("/")
            .child(
                div()
                    .min_w_0()
                    .max_w(gpui::relative(0.17))
                    .truncate()
                    .child(card.branch.clone()),
            )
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
                        self.checkout_open,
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
                        self.access >= Access::Agents && self.state.side_chat.is_some()
                    } else {
                        self.access == Access::Development
                            || (matches!(action, Ui::Checkout) && self.state.artifact_support)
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
