//! Reply attachments share the composer with files. The queue editor owns a
//! separate draft and must never remove a passage from the main composer.
use super::{
    action_key, c, codex,
    references::{new_reference_id, COMMAND_OUTPUT_REFERENCE_ROLE},
    rpx, CodexView,
};
use crate::views::{
    components::inline_disclosure,
    tokens::{CHROME_CONTROL_H, ICON_SM, RADIUS_GROUP, SPACE_LG, SPACE_SM, TEXT_SMALL},
};
use gpui::{div, prelude::*, Context, Focusable, Window};

const MAX_ATTACHMENT_WIDTH: f32 = 258.;
const MAX_ROW_HEIGHT: f32 = 3. * CHROME_CONTROL_H + 2. * SPACE_LG;

impl CodexView {
    pub(super) fn attachment_reference(&self) -> Option<&codex::ReferenceDraft> {
        match &self.queue_editor {
            Some(editor) => editor.reference.as_ref(),
            None => self.reference.as_ref(),
        }
    }

    pub(super) fn command_output_only(&self) -> bool {
        self.attachment_reference().is_some_and(|r| {
            r.additional.is_empty()
                && r.sources
                    .first()
                    .is_some_and(|s| s.role == COMMAND_OUTPUT_REFERENCE_ROLE)
        })
    }

    fn update_attachments(
        &mut self,
        passages: Vec<codex::ReferenceDraft>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_reference_editor(cx);
        let mut iter = passages.into_iter();
        let next = iter.next().map(|mut root| {
            root.additional = iter.collect();
            root.id = new_reference_id();
            root
        });
        if let Some(editor) = &mut self.queue_editor {
            editor.reference = next;
            self.removed_reply = None;
        } else {
            self.set_reference(next, cx);
        }
        self.input.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    fn remove_attachment(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.dashboard_pending || self.queue_editor.as_ref().is_some_and(|q| q.saving) {
            return;
        }
        let Some(mut root) = self.attachment_reference().cloned() else {
            return;
        };
        let mut passages = std::mem::take(&mut root.additional);
        passages.insert(0, root);
        if index >= passages.len() {
            return;
        }
        let removed = passages.remove(index);
        self.update_attachments(passages, window, cx);
        self.removed_reply = Some((index, removed));
    }

    fn undo_attachment_removal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dashboard_pending || self.queue_editor.as_ref().is_some_and(|q| q.saving) {
            return;
        }
        let Some((index, removed)) = self.removed_reply.take() else {
            return;
        };
        let mut passages = Vec::new();
        if let Some(mut root) = self.attachment_reference().cloned() {
            let remaining = std::mem::take(&mut root.additional);
            passages.push(root);
            passages.extend(remaining);
        }
        passages.insert(index.min(passages.len()), removed);
        self.update_attachments(passages, window, cx);
    }

    pub(super) fn reply_attachments(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        if self.command_output_only() {
            return None;
        }
        let labels: Vec<_> = self
            .attachment_reference()
            .into_iter()
            .flat_map(|r| r.passages())
            .map(|p| {
                p.text
                    .split_whitespace()
                    .take(60)
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect();
        if labels.is_empty() && self.removed_reply.is_none() {
            return None;
        }
        let mut row = div()
            .id("reply-attachments")
            .debug_selector(|| "codex-reference-preview".into())
            .w_full()
            .min_w_0()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(rpx(SPACE_LG))
            .max_h(rpx(MAX_ROW_HEIGHT))
            .overflow_y_scroll();
        for (index, label) in labels.into_iter().enumerate() {
            let edit_focus = self.ensure_control_focus(&format!("edit-reply-{index}"), window, cx);
            let remove_focus = if index == 0 {
                self.reference_remove_focus
                    .clone()
                    .tab_stop(true)
                    .tab_index(0)
            } else {
                self.ensure_control_focus(&format!("remove-reply-{index}"), window, cx)
            };
            let edit = inline_disclosure(("edit-reply", index), format!("Edit reply to {label}"))
                .debug_selector(move || format!("codex-edit-reference-{index}"))
                .track_focus(&edit_focus)
                .tab_index(0)
                .w_auto()
                .min_w_0()
                .flex_shrink(1.)
                .gap(rpx(SPACE_SM))
                .focus_visible(|s| s.bg(c::BORDER()))
                .child(crate::icons::icon("reply", ICON_SM, c::FG_DIM()))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(rpx(TEXT_SMALL))
                        .text_color(c::FG())
                        .child(label),
                )
                .on_click(
                    cx.listener(move |this, _, window, cx| this.edit_reference(index, window, cx)),
                )
                .on_key_down(
                    cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                        if action_key(event) {
                            this.edit_reference(index, window, cx);
                            cx.stop_propagation()
                        }
                    }),
                );
            let remove =
                inline_disclosure(("remove-reply", index), "Remove reply")
                    .debug_selector(move || {
                        if index == 0 {
                            "codex-remove-reference".to_string()
                        } else {
                            format!("codex-remove-reference-{index}")
                        }
                    })
                    .track_focus(&remove_focus)
                    .tab_stop(true)
                    .tab_index(0)
                    .focus_visible(|s| s.bg(c::BORDER()))
                    .child(crate::icons::icon("close", ICON_SM, c::FG_DIM()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.remove_attachment(index, window, cx)
                    }))
                    .on_key_down(cx.listener(
                        move |this, event: &gpui::KeyDownEvent, window, cx| {
                            if action_key(event) {
                                this.remove_attachment(index, window, cx);
                                cx.stop_propagation()
                            }
                        },
                    ));
            row = row.child(
                div().min_w_0().max_w_full().child(
                    div()
                        .flex()
                        .items_center()
                        .max_w(rpx(MAX_ATTACHMENT_WIDTH))
                        .min_w_0()
                        .rounded(rpx(RADIUS_GROUP))
                        .bg(c::BG_HOVER())
                        .px(rpx(SPACE_SM))
                        .gap(rpx(SPACE_SM))
                        .child(edit)
                        .child(remove),
                ),
            );
        }
        if self.removed_reply.is_some() {
            let focus = self.ensure_control_focus("undo-reply-removal", window, cx);
            row = row.child(
                inline_disclosure("undo-reply-removal", "Undo removal")
                    .debug_selector(|| "undo-reply-removal".into())
                    .track_focus(&focus)
                    .tab_index(0)
                    .w_auto()
                    .text_size(rpx(TEXT_SMALL))
                    .child("Undo removal")
                    .focus_visible(|s| s.bg(c::BORDER()))
                    .on_click(
                        cx.listener(|this, _, window, cx| this.undo_attachment_removal(window, cx)),
                    )
                    .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                        if action_key(event) {
                            this.undo_attachment_removal(window, cx);
                            cx.stop_propagation()
                        }
                    })),
            );
        }
        Some(row.into_any_element())
    }
}
