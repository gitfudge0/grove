//! Transcript-local editing. Keep the draft untouched until the reply is accepted.
use super::{
    action_key, c, codex::ReferenceDraft, references::new_reference_id, rpx, transcript_action,
    CodexView, Input, InputEvent, InputState, TextSelectionSnapshot,
};
use crate::views::{
    components::{composer_surface, header_control, inline_disclosure},
    tokens::{CHROME_CONTROL_H, ICON_MD, RADIUS_GROUP, SPACE_LG, SPACE_SM, TEXT_MICRO, TEXT_SMALL},
};
use gpui::{
    div, prelude::*, AnyElement, App, Bounds, Context, Entity, Focusable, Pixels, Point,
    Subscription, Window,
};
use gpui_component::WindowExt as _;

const EDITOR_WIDTH: f32 = 432.;
const EDITOR_HEIGHT: f32 = 122.;
const QUOTE_MAX_HEIGHT: f32 = 92.;
const ANCHOR_INDENT: f32 = 48.;

pub(super) fn placement(
    pane: Bounds<Pixels>,
    mut anchor: Point<Pixels>,
    message_bottom: Option<Pixels>,
    width: Pixels,
    height: Pixels,
    window: &Window,
) -> (Pixels, Pixels) {
    let gap = rpx(CHROME_CONTROL_H).to_pixels(window.rem_size());
    // Leave room for the remainder of a wrapped final line when possible.
    if let Some(bottom) = message_bottom {
        if bottom > anchor.y + gap
            && bottom < anchor.y + gap * 2.
            && bottom + height + gap < pane.bottom()
        {
            anchor.y = bottom - gap / 2.;
        }
    }
    let zero = gpui::px(0.);
    let left = anchor.x - pane.left() - rpx(ANCHOR_INDENT).to_pixels(window.rem_size());
    let mut top = anchor.y - pane.top() + gap;
    if top + height > pane.size.height {
        top = anchor.y - pane.top() - gap - height;
    }
    (
        left.min(pane.size.width - width).max(zero),
        top.min(pane.size.height - height).max(zero),
    )
}

// Geometry belongs to this view, never to the canonical provider data.
#[derive(Clone)]
pub(super) struct ReplyPosition {
    owner: String,
    text: String,
    offset: Point<Pixels>,
    extent: gpui::Size<Pixels>,
}

pub(super) struct ReferenceEditor {
    pub(super) input: Entity<InputState>,
    _submit: Subscription,
    queue: Option<u64>,
    original: Option<String>,
    index: Option<usize>,
    passage: ReferenceDraft,
    position: Option<ReplyPosition>,
}

impl CodexView {
    fn reply_owner(passage: &ReferenceDraft) -> Option<String> {
        Some(format!(
            "{}:{}",
            passage.thread_id.as_deref().unwrap_or(""),
            passage.sources.first()?.message_id
        ))
    }

    // A restored selection has no mouse coordinates. For plain prose, use
    // GPUI wrapping and the painted body height to recover its visual line.
    // Markdown may have no literal source match; use the message in that case.
    fn restored_offset(
        source: &str,
        text: &str,
        bounds: Bounds<Pixels>,
        window: &Window,
    ) -> Option<Point<Pixels>> {
        if text.is_empty() || source.len() > 16 * 1024 || bounds.size.width <= gpui::px(0.) {
            return None;
        }
        let mut offset = source.find(text.strip_suffix("\n").unwrap_or(text))?;
        let mut run = window.text_style().to_run(source.len());
        run.font.family = crate::fonts::UI_FAMILY.into();
        let lines = window
            .text_system()
            .shape_text(
                source.to_owned().into(),
                rpx(crate::views::tokens::TEXT_BODY).to_pixels(window.rem_size()),
                &[run],
                Some(bounds.size.width),
                None,
            )
            .ok()?;
        let gap = rpx(crate::views::tokens::SPACE_2XL).to_pixels(window.rem_size());
        let mut rows = 0;
        let mut spacing = gpui::px(0.);
        for line in &lines {
            if line.text.is_empty() {
                spacing += gap;
            } else {
                rows += line.wrap_boundaries.len() + 1;
            }
        }
        if rows == 0 || spacing >= bounds.size.height {
            return None;
        }
        let line_height = (bounds.size.height - spacing) / rows as f32;
        let mut top = gpui::px(0.);
        for line in &lines {
            if offset <= line.text.len() {
                let start = line.position_for_index(offset, line_height)?;
                return Some(gpui::point(start.x, top + start.y + line_height / 2.));
            }
            top += if line.text.is_empty() {
                gap
            } else {
                line.size(line_height).height
            };
            offset -= line.text.len() + 1;
        }
        None
    }

    pub(super) fn reply_bottom(&self, passage: &ReferenceDraft, cx: &App) -> Option<Pixels> {
        let key = Self::reply_owner(passage)?;
        Some(
            self.selection_views
                .get(&key)?
                .read(cx)
                .layout_bounds()
                .bottom(),
        )
    }

    fn reply_point(
        &self,
        passage: &ReferenceDraft,
        position: Option<&ReplyPosition>,
        window: &Window,
        cx: &App,
    ) -> Option<Point<Pixels>> {
        let key = Self::reply_owner(passage)?;
        let view = self.selection_views.get(&key)?.read(cx);
        let bounds = view.layout_bounds();
        let offset = position
            .or_else(|| {
                self.reply_positions
                    .iter()
                    .find(|pos| pos.owner == key && pos.text == passage.text)
            })
            .filter(|pos| pos.extent == bounds.size)
            .map(|pos| pos.offset)
            .or_else(|| Self::restored_offset(&view.source(), &passage.text, bounds, window))
            .unwrap_or_default();
        Some(bounds.origin + offset)
    }

    pub(super) fn open_selected_reply(
        &mut self,
        mut passage: ReferenceDraft,
        snapshot: &TextSelectionSnapshot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let position = Self::reply_owner(&passage).and_then(|owner| {
            let bounds = self.selection_views.get(&owner)?.read(cx).layout_bounds();
            Some(ReplyPosition {
                owner,
                text: passage.text.clone(),
                offset: snapshot.anchor - bounds.origin,
                extent: bounds.size,
            })
        });
        let index = self.reference.as_ref().and_then(|draft| {
            draft
                .passages()
                .position(|p| p.sources == passage.sources && p.text == passage.text)
        });
        if let Some(p) = index.and_then(|i| self.reference.as_ref()?.passages().nth(i)) {
            passage.reply.clone_from(&p.reply);
        }
        self.begin_reference_editor(index, passage, position, window, cx);
    }

    pub(super) fn edit_reference(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut passage) = self
            .attachment_reference()
            .and_then(|draft| draft.passages().nth(index))
            .cloned()
        else {
            return;
        };
        passage.additional.clear();
        self.begin_reference_editor(Some(index), passage, None, window, cx);
    }

    fn begin_reference_editor(
        &mut self,
        index: Option<usize>,
        passage: ReferenceDraft,
        position: Option<ReplyPosition>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dashboard_pending || self.queue_editor.as_ref().is_some_and(|q| q.saving) {
            return;
        }
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .auto_grow(2, 2)
                .markdown_auto_continue(true)
                .submit_on_enter(true)
                .placeholder("Write a reply…")
                .default_value(passage.reply.clone())
        });
        let submit = cx.subscribe_in(&input, window, |this, _, event, window, cx| {
            if matches!(event, InputEvent::PressEnter { shift: false, .. }) {
                this.save_reference_reply(window, cx);
            }
        });
        input.focus_handle(cx).focus(window, cx);
        self.reference_editor = Some(ReferenceEditor {
            input,
            _submit: submit,
            queue: self.queue_editor.as_ref().map(|q| q.id),
            original: self.attachment_reference().map(|q| q.id.clone()),
            index,
            passage,
            position,
        });
        cx.notify();
    }

    pub(super) fn cancel_reference_editor(&mut self, cx: &mut Context<Self>) {
        if self.reference_editor.take().is_some() {
            cx.notify();
        }
    }

    fn current_editor(&self, editor: &ReferenceEditor) -> bool {
        editor.queue == self.queue_editor.as_ref().map(|q| q.id)
            && editor.original.as_deref() == self.attachment_reference().map(|d| d.id.as_str())
    }

    pub(super) fn save_reference_reply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut editor) = self.reference_editor.take() else {
            return;
        };
        cx.notify();
        if !self.current_editor(&editor)
            || self.queue_editor.as_ref().is_some_and(|q| q.saving)
            || self.dashboard_pending
        {
            return;
        }
        window.clear_text_selection(cx);
        editor.passage.reply = editor.input.read(cx).value().to_string();
        let mut draft = match self.attachment_reference().cloned() {
            Some(mut draft) => {
                match editor.index {
                    Some(0) => draft.reply = editor.passage.reply,
                    Some(i) => {
                        let Some(target) = draft.additional.get_mut(i - 1) else {
                            return;
                        };
                        target.reply = editor.passage.reply;
                    }
                    None => draft.additional.push(editor.passage),
                }
                draft
            }
            None => editor.passage,
        };
        draft.id = new_reference_id();
        if let Some(position) = editor.position {
            self.reply_positions
                .retain(|p| p.owner != position.owner || p.text != position.text);
            self.reply_positions.push(position);
        }
        self.removed_reply = None;
        if let Some(queue) = self.queue_editor.as_mut() {
            queue.reference = Some(draft);
        } else {
            self.set_reference(Some(draft), cx);
        }
        self.set_composer_collapsed(false, cx);
        self.input.focus_handle(cx).focus(window, cx);
    }

    pub(super) fn render_inline_replies(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut layers = Vec::new();
        let pane = self.transcript_bounds.get();
        if self
            .reference_editor
            .as_ref()
            .is_some_and(|e| !self.current_editor(e))
        {
            self.reference_editor = None;
        }
        // Anchors are view state. Discard them once a passage is no longer
        // attached or undoable instead of retaining prior turns' selected text.
        self.reply_positions.retain(|position| {
            self.reference
                .iter()
                .flat_map(grove_core::codex::ReferenceDraft::passages)
                .chain(self.removed_reply.iter().map(|(_, passage)| passage))
                .any(|passage| {
                    passage.text == position.text
                        && Self::reply_owner(passage).as_deref() == Some(position.owner.as_str())
                })
        });
        if self.queue_editor.is_none() {
            let size = rpx(CHROME_CONTROL_H).to_pixels(window.rem_size());
            let mut positions = Vec::<Point<Pixels>>::new();
            if let Some(reference) = self.reference.as_ref() {
                for (index, passage) in reference.passages().enumerate() {
                    let Some(anchor) = self.reply_point(passage, None, window, cx) else {
                        continue;
                    };
                    let mut point = gpui::point(anchor.x, anchor.y);
                    if let Some(owner) =
                        Self::reply_owner(passage).and_then(|k| self.selection_views.get(&k))
                    {
                        point.x = owner.read(cx).layout_bounds().left()
                            - size
                            - rpx(SPACE_LG).to_pixels(window.rem_size());
                    }
                    point.x = point.x.max(pane.left());
                    for p in &positions {
                        if point.y < p.y + size && point.y + size > p.y {
                            point.y = p.y + size;
                        }
                    }
                    if point.y < pane.top() || point.y + size > pane.bottom() {
                        continue;
                    }
                    positions.push(point);
                    layers.push(
                        inline_disclosure(("reply-marker", index), "Edit reply")
                            .debug_selector(move || format!("codex-reply-indicator-{index}"))
                            .absolute()
                            .left(point.x - pane.left())
                            .top(point.y - pane.top())
                            .size(size)
                            .rounded(rpx(RADIUS_GROUP))
                            .bg(c::BG_HOVER())
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(crate::icons::icon("reply", ICON_MD, c::BLUE()))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if this.reference_editor.is_none() {
                                    this.edit_reference(index, window, cx);
                                }
                            }))
                            .into_any_element(),
                    );
                }
            }
        }
        if let Some(editor) = self.reference_editor.as_ref() {
            let width = rpx(EDITOR_WIDTH)
                .to_pixels(window.rem_size())
                .min(pane.size.width);
            let quote_height = rpx(QUOTE_MAX_HEIGHT).to_pixels(window.rem_size()).min(
                (pane.size.height - rpx(EDITOR_HEIGHT + SPACE_SM).to_pixels(window.rem_size()))
                    .max(gpui::px(0.)),
            );
            let height = rpx(EDITOR_HEIGHT + SPACE_SM).to_pixels(window.rem_size()) + quote_height;
            let anchor = self
                .reply_point(&editor.passage, editor.position.as_ref(), window, cx)
                .filter(|point| pane.contains(point))
                .unwrap_or_else(|| pane.center());
            let bottom = self.reply_bottom(&editor.passage, cx);
            let (left, top) = placement(pane, anchor, bottom, width, height, window);
            let label = if editor.index.is_some() {
                "Save reply"
            } else {
                "Add reply"
            };
            let title = if editor
                .passage
                .sources
                .first()
                .is_some_and(|s| s.role == "User")
            {
                "You"
            } else {
                self.session.read(cx).state.saved.provider.label()
            };
            let close = |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                window.clear_text_selection(cx);
                this.cancel_reference_editor(cx);
                this.input.focus_handle(cx).focus(window, cx);
            };
            let narrow = width < rpx(EDITOR_WIDTH).to_pixels(window.rem_size());
            layers.push(
                div()
                    .absolute()
                    .left(left)
                    .top(top)
                    .w(width)
                    .occlude()
                    .debug_selector(|| "codex-inline-reply".into())
                    .child(
                        composer_surface()
                            .gap(rpx(SPACE_SM))
                            .shadow_md()
                            .border_color(c::BORDER())
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(rpx(SPACE_SM))
                                    .text_size(rpx(TEXT_SMALL))
                                    .text_color(c::FG_DIM())
                                    .child(crate::icons::icon("reply", ICON_MD, c::BLUE()))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .child(format!("Replying to {title}")),
                                    )
                                    .child(
                                        header_control("inline-reply-close", "Close reply")
                                            .child(crate::icons::icon(
                                                "close",
                                                ICON_MD,
                                                c::FG_DIM(),
                                            ))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                close(this, window, cx);
                                            })),
                                    ),
                            )
                            .child(
                                div()
                                    .id("inline-reply-quote")
                                    .debug_selector(|| "inline-reply-quote".into())
                                    .min_w_0()
                                    .max_h(quote_height)
                                    .overflow_y_scroll()
                                    .border_l_2()
                                    .border_color(c::BORDER_STRONG())
                                    .pl(rpx(SPACE_LG))
                                    .text_size(rpx(crate::views::tokens::TEXT_BODY))
                                    .text_color(c::FG_DIM())
                                    .child(editor.passage.text.clone()),
                            )
                            .child(
                                Input::new(&editor.input)
                                    .aria_label("Reply")
                                    .appearance(false)
                                    .bordered(false)
                                    .focus_bordered(false)
                                    .text_color(c::FG())
                                    .p_0(),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_end()
                                    .gap(rpx(SPACE_SM))
                                    .when(!narrow, |row| {
                                        row.child(
                                            div()
                                                .flex_1()
                                                .text_size(rpx(TEXT_MICRO))
                                                .text_color(c::FG_DIM())
                                                .child("Included in your next message"),
                                        )
                                    })
                                    .child(
                                        transcript_action(
                                            "inline-reply-cancel",
                                            "Cancel",
                                            false,
                                            window,
                                            cx,
                                        )
                                        .icon(
                                            gpui_component::Icon::default()
                                                .path("icons/close.svg")
                                                .size(rpx(ICON_MD)),
                                        )
                                        .on_key_down(cx.listener(
                                            move |this, event: &gpui::KeyDownEvent, window, cx| {
                                                if action_key(event) {
                                                    close(this, window, cx);
                                                    cx.stop_propagation();
                                                }
                                            },
                                        ))
                                        .on_click(
                                            cx.listener(move |this, _, window, cx| {
                                                close(this, window, cx);
                                            }),
                                        ),
                                    )
                                    .child(
                                        transcript_action(
                                            "codex-save-reply",
                                            label,
                                            true,
                                            window,
                                            cx,
                                        )
                                        .debug_selector(|| "codex-save-reply".into())
                                        .icon(
                                            gpui_component::Icon::default()
                                                .path("icons/check.svg")
                                                .size(rpx(ICON_MD)),
                                        )
                                        .px(rpx(crate::views::tokens::SPACE_2XL))
                                        .h(rpx(CHROME_CONTROL_H + SPACE_SM))
                                        .text_size(rpx(crate::views::tokens::TEXT_BODY))
                                        .on_key_down(cx.listener(
                                            |this, event: &gpui::KeyDownEvent, window, cx| {
                                                if action_key(event) {
                                                    this.save_reference_reply(window, cx);
                                                    cx.stop_propagation();
                                                }
                                            },
                                        ))
                                        .on_click(
                                            cx.listener(|this, _, window, cx| {
                                                this.save_reference_reply(window, cx);
                                            }),
                                        ),
                                    ),
                            ),
                    )
                    .into_any_element(),
            );
        }
        layers
    }
}
