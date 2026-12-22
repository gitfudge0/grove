//! Keep title changes bound to the originating local provider and independent of chat drafts.
use super::*;
use crate::views::session_pane::title::{self, Action, Editor};

pub(super) struct TitleEdit {
    pub(super) session: SessionId,
    editor: Editor,
}

impl Sidebar {
    fn begin_title_edit(
        &mut self,
        id: SessionId,
        title: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.runtime.read(cx).registry.read(cx).codex(id).is_none() {
            return;
        }
        let editor = Editor::new(title, window, cx, move |this, action, w, cx| {
            this.finish_title_edit(id, action, w, cx);
        });
        self.title_edit = Some(TitleEdit {
            session: id,
            editor,
        });
        cx.notify();
    }

    pub(super) fn finish_title_edit(
        &mut self,
        id: SessionId,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(edit) = self.title_edit.as_ref().filter(|edit| edit.session == id) else {
            return;
        };
        let command = match action {
            Action::Save => {
                let Some(title) = edit.editor.value(cx) else {
                    return;
                };
                Some(grove_core::codex::Action::SetTitle(title))
            }
            Action::Regenerate => Some(grove_core::codex::Action::RegenerateTitle),
            Action::Cancel => None,
        };
        if let Some(command) = command {
            let session = self.runtime.read(cx).registry.read(cx).codex(id).cloned();
            if let Some(session) = session {
                session.update(cx, |session, cx| session.send(command, cx));
            }
        }
        self.title_edit = None;
        if let Some(focus) = self.title_edit_focus.get(&id) {
            focus.focus(window, cx);
        }
        cx.notify();
    }

    pub(super) fn session_header_title(
        &mut self,
        id: SessionId,
        text: &str,
        editable: bool,
        status: Option<AnyElement>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if editable {
            if let Some(edit) = self.title_edit.as_ref().filter(|edit| edit.session == id) {
                let regenerate = self
                    .runtime
                    .read(cx)
                    .registry
                    .read(cx)
                    .codex(id)
                    .is_some_and(|session| {
                        let state = &session.read(cx).state;
                        !state.title_generation_pending
                            && state
                                .saved
                                .items
                                .iter()
                                .any(|item| item["type"] == "userMessage")
                    });
                return edit
                    .editor
                    .render(id.raw(), regenerate, window, cx)
                    .when_some(status, gpui::ParentElement::child)
                    .into_any_element();
            }
        }
        let text = single_line_session_title(text);
        let label = title::label(
            id.raw(),
            &text,
            self.session_title_label(id, &text, "session-header-title-shimmer", cx),
            status.is_none(),
            window,
        );
        if !editable {
            return div()
                .min_w_0()
                .flex()
                .items_center()
                .gap(rpx(SPACE_SM))
                .child(label)
                .when_some(status, gpui::ParentElement::child)
                .into_any_element();
        }
        let focus = self
            .title_edit_focus
            .entry(id)
            .or_insert_with(|| cx.focus_handle());
        let owner = cx.weak_entity();
        title::editable(id.raw(), label, focus, status, move |w, cx| {
            let _ = owner.update(cx, |this, cx| this.begin_title_edit(id, &text, w, cx));
        })
    }
}
