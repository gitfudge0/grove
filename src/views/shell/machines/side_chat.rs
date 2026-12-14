//! Controller-only side chat. Only the host can start a provider or open a checkout.
use super::*;
use crate::views::{codex_view, components};
use gpui_component::text::TextView;

const SIDE_CHAT_USER_MAX_WIDTH: f32 = 320.;

pub(super) struct SideChat {
    pub(super) input: Entity<InputState>,
    _subscription: gpui::Subscription,
    scroll: gpui::ScrollHandle,
    pending: Option<(String, String, Instant)>,
    error: Option<String>,
    before: usize,
    earlier: Vec<(String, String)>,
}

impl SideChat {
    pub(super) fn new(w: &mut Window, cx: &mut Context<Machines>) -> Self {
        let input = cx.new(|cx| {
            InputState::new(w, cx)
                .auto_grow(2, 5)
                .submit_on_enter(true)
                .markdown_auto_continue(true)
                .placeholder("Ask a question…")
        });
        let id = input.entity_id();
        let subscription =
            cx.subscribe_in(
                &input,
                w,
                move |this, _, event: &InputEvent, _, cx| match event {
                    InputEvent::Change => cx.notify(),
                    InputEvent::PressEnter { shift: false, .. } => this.side_action(id, None, cx),
                    _ => {}
                },
            );
        Self {
            input,
            _subscription: subscription,
            scroll: Default::default(),
            pending: None,
            error: None,
            before: 0,
            earlier: Vec::new(),
        }
    }

    pub(super) fn sync(
        &mut self,
        state: Option<&SideChatState>,
        w: &mut Window,
        cx: &mut Context<Machines>,
    ) {
        let Some(state) = state else { return };
        if state.before != self.before {
            self.earlier.clear();
            self.before = state.before;
        }
        let acknowledged = self
            .pending
            .as_ref()
            .is_some_and(|(id, _, _)| *id == state.request);
        if acknowledged {
            if let Some((_, text, _)) = self.pending.take() {
                if self.input.read(cx).value().as_ref() == text {
                    self.input.update(cx, |i, cx| i.set_value("", w, cx));
                }
            }
            self.error = None;
        } else if self
            .pending
            .as_ref()
            .is_some_and(|(_, _, sent)| sent.elapsed() > std::time::Duration::from_secs(15))
        {
            self.pending = None;
            self.error = Some("Question not confirmed. Check Side chat before retrying.".into());
        }
        if acknowledged || self.scroll.max_offset().y + self.scroll.offset().y <= gpui::px(1.) {
            self.scroll.scroll_to_bottom();
        }
    }
}

impl Machines {
    fn side_chat_mut(&mut self) -> Option<&mut SideChat> {
        self.conversations
            .get_mut(&(self.target.generation.clone(), self.target.session))
            .map(|c| &mut c.side_chat)
    }

    pub(super) fn side_chat_reply(&mut self, response: Response, cx: &mut Context<Self>) {
        self.status.clear();
        if let Response::SideHistory(identity, before, mut page) = response {
            if self.state.draft_identity == identity && self.matches_session(&self.target) {
                if let Some(chat) = self.side_chat_mut() {
                    if before == chat.before.saturating_sub(chat.earlier.len())
                        && page.len() <= before
                    {
                        page.append(&mut chat.earlier);
                        chat.earlier = page;
                        chat.error = None;
                    }
                }
            }
        } else if let Response::Error(error) = response {
            if let Some(chat) = self.side_chat_mut() {
                chat.error = Some(error);
                chat.pending = None;
            }
        }
        cx.notify();
    }

    fn side_action(&mut self, input: gpui::EntityId, stop: Option<&str>, cx: &mut Context<Self>) {
        if !self.side_chat_open || self.pending.is_some() || !self.matches_session(&self.target) {
            return;
        }
        let Some(chat) = self
            .active_conversation()
            .map(|c| &c.side_chat)
            .filter(|c| c.input.entity_id() == input)
        else {
            return;
        };
        let Some(state) = self.state.side_chat.as_ref() else {
            return;
        };
        let question = chat.input.read(cx).value().to_string();
        let op = match stop {
            Some(request) if state.busy && state.request == request => {
                Op::StopSideChat(request.into())
            }
            None if !state.busy && chat.pending.is_none() && !question.trim().is_empty() => {
                Op::SideQuestion(question.clone())
            }
            _ => return,
        };
        let id = random();
        match self.enqueue(&self.target, op.clone(), id.clone()) {
            Ok(()) => {
                self.pending = Some(op);
                if let Some(chat) = self.side_chat_mut() {
                    chat.error = None;
                    if stop.is_none() {
                        chat.pending = Some((id, question, Instant::now()));
                    }
                }
            }
            Err(e) => {
                if let Some(chat) = self.side_chat_mut() {
                    chat.error = Some(e.to_string());
                }
            }
        }
        cx.notify();
    }

    pub(super) fn side_chat_panel(
        &self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let (Some(conversation), Some(state), Some(data)) = (
            self.active_conversation(),
            self.state.side_chat.as_ref(),
            self.state.conversation.as_ref(),
        ) else {
            return div().into_any_element();
        };
        let chat = &conversation.side_chat;
        let context = match data.provider {
            grove_core::provider::Provider::Claude => {
                "Haiku · Read tools only · Startup hooks may run"
            }
            grove_core::provider::Provider::Codex => "Read-only · Luna",
        };
        let mut history = div()
            .id("side-chat-history")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&chat.scroll)
            .flex()
            .flex_col()
            .gap(rpx(SPACE_2XL));
        let before = state.before.saturating_sub(chat.earlier.len());
        if before > 0 && self.matches_session(&self.target) {
            let target = self.target.clone();
            history = history.child(
                components::transcript_action(
                    "side-chat-older",
                    "Load earlier messages",
                    false,
                    w,
                    cx,
                )
                .icon(
                    gpui_component::Icon::default()
                        .path("icons/arrow-up.svg")
                        .size(rpx(ICON_SM)),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    if this.pending.is_none() && this.matches_session(&target) {
                        if let Err(error) = this.send(Op::OlderSide(before)) {
                            if let Some(chat) = this.side_chat_mut() {
                                chat.error = Some(error.to_string());
                            }
                        }
                        cx.notify();
                    }
                })),
            );
        }
        for (offset, (role, text)) in chat.earlier.iter().chain(&state.messages).enumerate() {
            let index = before + offset;
            let user = role == "user";
            let body = TextView::markdown(("side-chat-text", index), text.clone())
                .style(codex_view::markdown_style(w))
                .selectable(true)
                .code_block_actions(|block, _, _| {
                    codex_view::copy_control(
                        "side-chat-copy-code",
                        "Copy code",
                        block.code().to_string(),
                    )
                });
            let row = div()
                .id(("side-chat-message", index))
                .group("side-chat-message")
                .min_w_0()
                .w_full()
                .when(user, |row| row.max_w(rpx(SIDE_CHAT_USER_MAX_WIDTH)))
                .flex()
                .flex_col()
                .gap(rpx(SPACE_LG))
                .child(
                    div()
                        .min_w_0()
                        .when(user, |bubble| {
                            bubble
                                .p(rpx(SPACE_2XL))
                                .rounded(rpx(RADIUS_PANEL))
                                .bg(c::BG_RAIL())
                                .child(
                                    div()
                                        .mb(rpx(SPACE_LG))
                                        .text_size(rpx(TEXT_SMALL))
                                        .text_color(c::FG_DIM())
                                        .child("You"),
                                )
                        })
                        .child(body),
                )
                .child(
                    div().flex().justify_end().h(rpx(CHROME_CONTROL_H)).child(
                        codex_view::copy_control("side-chat-copy", "Copy message", text.clone())
                            .opacity(0.)
                            .group_hover("side-chat-message", |c| c.opacity(1.))
                            .focus_visible(|c| c.opacity(1.)),
                    ),
                );
            history = history.child(
                div()
                    .w_full()
                    .flex()
                    .flex_shrink_0()
                    .when(user, |d| d.justify_end())
                    .child(row),
            );
        }
        if state.busy {
            history = history.child(div().text_color(c::FG_DIM()).child(
                components::shimmer_label(
                    "side-chat-working".into(),
                    "Responding…".into(),
                    true,
                    cx,
                ),
            ));
        }
        if let Some(error) = chat.error.as_ref().or(state.error.as_ref()) {
            history = history.child(div().text_color(c::FORM_ERROR()).child(error.clone()));
        }
        let input = chat.input.entity_id();
        if state.error.is_some()
            && chat.error.is_none()
            && !state.busy
            && self.matches_session(&self.target)
            && self.pending.is_none()
            && chat.pending.is_none()
            && chat.input.read(cx).value().is_empty()
        {
            if let Some((_, question)) =
                state.messages.iter().rev().find(|(role, _)| role == "user")
            {
                let question = question.clone();
                history = history.child(
                    components::transcript_action("side-chat-retry", "Retry", false, w, cx)
                        .icon(gpui_component::Icon::default().path("icons/refresh.svg"))
                        .on_click(cx.listener(move |this, _, w, cx| {
                            let Some(current) =
                                this.active_conversation().map(|c| &c.side_chat.input)
                            else {
                                return;
                            };
                            if current.entity_id() == input && current.read(cx).value().is_empty() {
                                current.update(cx, |i, cx| i.set_value(question.clone(), w, cx));
                                this.side_action(input, None, cx);
                            }
                        })),
                );
            }
        }
        let disabled = !self.matches_session(&self.target)
            || self.pending.is_some()
            || (!state.busy
                && (chat.pending.is_some() || chat.input.read(cx).value().trim().is_empty()));
        let stop = state.busy.then(|| state.request.clone());
        let key_stop = stop.clone();
        let action = if state.busy {
            codex_view::composer_icon("side-chat-stop", "Stop response", "stop", disabled, true)
        } else {
            codex_view::composer_icon("side-chat-send", "Send", "arrow-up", disabled, true)
        }
        .on_click(cx.listener(move |this, _, _, cx| this.side_action(input, stop.as_deref(), cx)))
        .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, _, cx| {
            if !event.is_held && matches!(event.keystroke.key.as_str(), "enter" | "space") {
                this.side_action(input, key_stop.as_deref(), cx);
                cx.stop_propagation();
            }
        }));
        let composer = div()
            .id("side-chat-composer")
            .w_full()
            .min_w_0()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .p(rpx(SPACE_2XL))
            .gap(rpx(SPACE_LG))
            .rounded(rpx(RADIUS_PANEL))
            .border_1()
            .border_color(c::BORDER_SOFT())
            .bg(c::BG_RAIL())
            .child(
                div()
                    .id("side-chat-input")
                    .min_h(rpx(FORM_VALUE_LINE_H * 2.))
                    .child(
                        Input::new(&chat.input)
                            .aria_label("Ask about this session or worktree")
                            .appearance(false)
                            .bordered(false)
                            .focus_bordered(false)
                            .text_color(c::FG())
                            .p_0(),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(rpx(SPACE_SM))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .text_size(rpx(TEXT_SMALL))
                            .text_color(c::FG_DIM())
                            .child(context),
                    )
                    .child(action),
            );
        div()
            .id("side-chat-panel")
            .debug_selector(|| "side-chat-panel".into())
            .size_full()
            .min_h_0()
            .px(rpx(SPACE_3XL))
            .pt(rpx(SPACE_3XL))
            .pb(codex_view::composer_bottom_inset(w))
            .flex()
            .flex_col()
            .text_size(rpx(TEXT_BODY))
            .text_color(c::FG())
            .child(
                components::project_field_well(false, false)
                    .h_full()
                    .min_h_0()
                    .w_full()
                    .p(rpx(SPACE_2XL))
                    .justify_start()
                    .gap(rpx(SPACE_LG))
                    .child(history)
                    .child(composer),
            )
            .into_any_element()
    }
}
