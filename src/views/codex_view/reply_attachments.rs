//! Reply attachments share the composer with files. The queue editor owns a
//! separate draft and must never remove a passage from the main composer.
use super::{
    action_key, c, codex,
    references::{new_reference_id, COMMAND_OUTPUT_REFERENCE_ROLE},
    rpx, CodexView,
};
use crate::views::{
    components::{header_control_frame, inline_disclosure},
    tokens::{
        CARD_LINE_SM_H, CHROME_CONTROL_H, ICON_MD, ICON_SM, SPACE_LG, SPACE_SM, SPACE_XL,
        TEXT_BODY, TEXT_SMALL,
    },
};
use gpui::{div, prelude::*, Context, Focusable, ScrollHandle, Window};
use std::cell::Cell;

const MAX_REPLY_LIST_HEIGHT: f32 = 265.;
const REPLY_VIEWPORT_SHARE: f32 = 0.32;
const PREVIEW_LINES: usize = 3;

// Keep preview shaping bounded. The editor and the submitted draft use the
// original text, including intentional spacing and line breaks.
fn excerpt(text: &str) -> String {
    const LIMIT: usize = 512;
    let mut chars = text.chars();
    let mut excerpt: String = chars.by_ref().take(LIMIT).collect();
    if chars.next().is_some() {
        excerpt.push('…');
    }
    excerpt
}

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
        let previews: Vec<_> = self
            .attachment_reference()
            .into_iter()
            .flat_map(grove_core::codex::ReferenceDraft::passages)
            .map(|p| (excerpt(&p.text), excerpt(&p.reply)))
            .collect();
        if previews.is_empty() && self.removed_reply.is_none() {
            return None;
        }
        let mut row = div()
            .id("reply-attachments")
            .debug_selector(|| "codex-reference-preview".into())
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .border_b_1()
            .border_color(c::BORDER());
        // Reveal new replies and keyboard focus changes once, without fighting
        // manual scrolling while a row retains focus.
        let scroll_state = window.use_state(cx, |_, _| {
            (
                ScrollHandle::new(),
                Cell::new(previews.len()),
                Cell::new(None),
            )
        });
        let (scroll, count, _) = scroll_state.read(cx);
        let added = previews.len() > count.replace(previews.len());
        let scroll = scroll.clone();
        let mut focused = None;
        let mut list = div()
            .id("reply-list")
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .max_h(
                rpx(MAX_REPLY_LIST_HEIGHT)
                    .to_pixels(window.rem_size())
                    .min(window.viewport_size().height * REPLY_VIEWPORT_SHARE),
            )
            .overflow_y_scroll()
            .track_scroll(&scroll);
        for (index, (quote, answer)) in previews.into_iter().enumerate() {
            let edit_focus = self.ensure_control_focus(&format!("edit-reply-{index}"), window, cx);
            let remove_focus = if index == 0 {
                self.reference_remove_focus
                    .clone()
                    .tab_stop(true)
                    .tab_index(0)
            } else {
                self.ensure_control_focus(&format!("remove-reply-{index}"), window, cx)
            };
            if edit_focus.is_focused(window) || remove_focus.is_focused(window) {
                focused = Some(index);
            }
            let empty = answer.is_empty();
            let edit = inline_disclosure(("edit-reply", index), format!("Edit reply to {quote}"))
                .debug_selector(move || format!("codex-edit-reference-{index}"))
                .track_focus(&edit_focus)
                .tab_index(0)
                .w_auto()
                .h_auto()
                .min_w_0()
                .flex_1()
                .items_start()
                .gap(rpx(SPACE_SM))
                .focus_visible(|s| s.bg(c::BORDER()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(rpx(SPACE_SM))
                        .child(
                            div()
                                .debug_selector(move || format!("codex-reply-quote-{index}"))
                                .border_l_2()
                                .border_color(c::BORDER_STRONG())
                                .pl(rpx(SPACE_LG))
                                .text_size(rpx(TEXT_BODY))
                                .line_height(rpx(CARD_LINE_SM_H))
                                .line_clamp(PREVIEW_LINES)
                                .text_ellipsis()
                                .child(quote),
                        )
                        .child(
                            div()
                                .debug_selector(move || format!("codex-reply-answer-{index}"))
                                .pl(rpx(SPACE_XL))
                                .text_size(rpx(if empty { TEXT_SMALL } else { TEXT_BODY }))
                                .line_height(rpx(CARD_LINE_SM_H))
                                .line_clamp(PREVIEW_LINES)
                                .text_ellipsis()
                                .when(!empty, |d| d.text_color(c::FG()))
                                .child(if empty {
                                    "Add an answer…".to_owned()
                                } else {
                                    answer
                                }),
                        ),
                )
                .child(
                    div()
                        .size(rpx(CHROME_CONTROL_H))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(crate::icons::icon("edit", ICON_MD, c::FG_DIM())),
                )
                .on_click(
                    cx.listener(move |this, _, window, cx| this.edit_reference(index, window, cx)),
                )
                .on_key_down(
                    cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                        if action_key(event) {
                            this.edit_reference(index, window, cx);
                            cx.stop_propagation();
                        }
                    }),
                );
            let remove =
                header_control_frame(("remove-reply", index), "Remove reply", c::BG_HOVER())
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
                    .child(crate::icons::icon("close", ICON_MD, c::FG_DIM()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.remove_attachment(index, window, cx);
                    }))
                    .on_key_down(cx.listener(
                        move |this, event: &gpui::KeyDownEvent, window, cx| {
                            if action_key(event) {
                                this.remove_attachment(index, window, cx);
                                cx.stop_propagation();
                            }
                        },
                    ));
            list = list.child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex_shrink_0()
                    .flex()
                    .items_start()
                    .py(rpx(SPACE_LG))
                    .when(index > 0, |d| d.border_t_1().border_color(c::BORDER()))
                    .gap(rpx(SPACE_SM))
                    .child(edit)
                    .child(remove),
            );
        }
        let previous = scroll_state.read(cx).2.replace(focused);
        if let Some(index) = focused.filter(|_| focused != previous) {
            scroll.scroll_to_item(index);
        } else if added {
            scroll.scroll_to_bottom();
        }
        row = row.child(list);
        // Keep undo visible even when the removed item was deep in the list.
        if self.removed_reply.is_some() {
            let focus = self.ensure_control_focus("undo-reply-removal", window, cx);
            row = row.child(
                inline_disclosure("undo-reply-removal", "Undo removal")
                    .debug_selector(|| "undo-reply-removal".into())
                    .track_focus(&focus)
                    .tab_index(0)
                    .w_auto()
                    .text_size(rpx(TEXT_SMALL))
                    .gap(rpx(SPACE_SM))
                    .child(crate::icons::icon("restore", ICON_SM, c::FG_DIM()))
                    .child("Undo removal")
                    .focus_visible(|s| s.bg(c::BORDER()))
                    .on_click(
                        cx.listener(|this, _, window, cx| this.undo_attachment_removal(window, cx)),
                    )
                    .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                        if action_key(event) {
                            this.undo_attachment_removal(window, cx);
                            cx.stop_propagation();
                        }
                    })),
            );
        }
        Some(row.into_any_element())
    }
}
