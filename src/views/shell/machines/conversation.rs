//! Window-local mirrors. A remote session never joins the controller's registry,
//! opens a provider process or persists its host's working directory.
use super::*;
use crate::{
    entities::codex_session::CodexSession,
    views::{codex_view::CodexView, components, status},
};
use grove_core::provider::SavedSession;

pub(super) struct Conversation {
    session: Entity<CodexSession>,
    view: Entity<CodexView>,
    readonly: bool,
    pub(super) side_chat: side_chat::SideChat,
}

impl Machines {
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

    pub(super) fn sync_conversation(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.managed {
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
            let session = cx.new(|cx| {
                let mut mirror = CodexSession::draft_pending(saved, cx);
                mirror.catalog_loading = false;
                data.apply(&mut mirror.state, s.turn.clone());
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
                view.remote_target = Some(self.target.clone());
                view.set_checkout_context(card.branch.clone(), card.branch.clone(), cx);
                view
            });
            Conversation {
                session,
                view,
                readonly,
                side_chat: side_chat::SideChat::new(w, cx),
            }
        });
        conversation.side_chat.sync(s.side_chat.as_ref(), w, cx);
        conversation.session.update(cx, |session, cx| {
            data.apply(&mut session.state, s.turn.clone());
            session.state.saved.title = Some(card.title.clone());
            cx.notify();
        });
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
    pub(super) fn conversation_header(&self, cx: &mut Context<Self>) -> gpui::Div {
        let card = &self.state.session_cards[&self.state.selected];
        let label = if self.online {
            card.status.as_str()
        } else {
            "Disconnected"
        };
        let kind = status::session_kind(label);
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
                    if !available {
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
