//! Question cards, review and answer delivery.

use super::{
    action_key, attached_validation, c, codex, project_field_well, question_answer_values,
    question_has_answer, question_key, request_anchor, rpx, status, transcript_action, Action,
    CodexView, Disableable, HashMap, HashSet, Input, InputEvent, InputState, QuestionDraft,
    QuestionGroupDraft, QuestionReceipt, QuestionReceiptAnswer, StatusKind, CHAT_MAX_W,
};
use crate::views::components::{
    focusable_inline_disclosure,
    question::{choice, Layout},
};
use crate::views::tokens::{
    CONTROL_H, ICON_LG, ICON_SM, OPACITY_DISABLED, RADIUS_GROUP, SPACE_2XL, SPACE_3XL, SPACE_LG,
    SPACE_MD, SPACE_SM, TEXT_SMALL, TEXT_TITLE,
};
use gpui::prelude::{
    FluentBuilder, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled,
};
use gpui::AppContext as _;
use gpui::{div, App, Context, Focusable, Window};
use std::fmt::Write as _;

pub(super) const QUESTION_NARROW_WIDTH: f32 = 430.;
const QUESTION_INSET: f32 = 18.;
/// Leave a scrollable answer area between a long prompt and the fixed actions.
const QUESTION_PROMPT_MAX_SHARE: f32 = 0.4;
const ANSWER_PAIR_LABEL_MIN_W: f32 = 60.;
const ANSWER_PAIR_LABEL_MAX_W: f32 = 72.;
pub(super) const QUESTION_ACTION_HEIGHT: f32 = 32.;
const NUMBER_FIELD_H: f32 = 34.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ScrollHint {
    More(usize),
    Top,
}

impl ScrollHint {
    fn measure(
        scroll: &gpui::ScrollHandle,
        choices: usize,
        reserved: gpui::Pixels,
    ) -> Option<Self> {
        // Ignore the height taken up by the hint itself when deciding whether it is necessary.
        if scroll.max_offset().y <= reserved {
            return None;
        }
        if scroll.max_offset().y + scroll.offset().y <= gpui::px(1.) {
            return Some(Self::Top);
        }
        let bottom = scroll.bounds().bottom() - scroll.offset().y;
        let remaining = (0..choices)
            .filter(|i| {
                scroll
                    .bounds_for_item(*i)
                    .is_some_and(|b| b.bottom() > bottom)
            })
            .count();
        Some(Self::More(remaining))
    }
    fn activate(self, scroll: &gpui::ScrollHandle) {
        let mut offset = scroll.offset();
        offset.y = match self {
            Self::Top => gpui::Pixels::ZERO,
            Self::More(_) => {
                (offset.y - scroll.bounds().size.height * 0.85).max(-scroll.max_offset().y)
            }
        };
        scroll.set_offset(offset);
    }
}

/// Keep provider text intact. Only separate a final question from a very long
/// preamble when the provider did not already supply a description.
fn prompt_parts(question: &codex::Question) -> (&str, Option<&str>) {
    let text = question.text.as_str();
    if question.description.is_none()
        && text.chars().count() > 300
        && text.trim_end().ends_with('?')
    {
        if let Some((context, prompt)) = text.rsplit_once(". ") {
            if prompt.chars().count() <= 150 {
                return (prompt, Some(&text[..=context.len()]));
            }
        }
    }
    (text, question.description.as_deref())
}

impl CodexView {
    pub(super) fn sync_questions(
        &mut self,
        state: &codex::Snapshot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.question_generation != state.cleared_conversations
            || (self.stream_thread.is_some() && self.stream_thread != state.saved.thread_id)
        {
            self.question_receipts.clear();
            self.question_drafts.clear();
            self.question_generation = state.cleared_conversations;
        }
        let instances: HashMap<_, _> = state
            .questions
            .iter()
            .map(|r| (question_key(state, r), r.instance()))
            .collect();
        let current = |key: &String, draft: &QuestionGroupDraft| {
            instances.get(key) == Some(&draft.request_instance)
        };
        let restore_focus = self.question_drafts.iter().any(|(key, group)| {
            !current(key, group)
                && (group.activity_anchor.focus.is_focused(window)
                    || group.row_focus.iter().any(|focus| focus.is_focused(window))
                    || group.questions.iter().any(|question| {
                        question.input.focus_handle(cx).is_focused(window)
                            || question
                                .choice_focus
                                .iter()
                                .any(|focus| focus.is_focused(window))
                    }))
        });
        for (key, group) in &mut self.question_drafts {
            if group.pending_receipt.is_some()
                && state.question_answer_acks.iter().any(|ack| {
                    ack.sequence > group.ack_after
                        && format!(
                            "{}:{}:{}:{}",
                            state.interaction_epoch,
                            ack.thread_id.as_deref().unwrap_or_default(),
                            if group.turn_bound {
                                ack.turn_id.as_deref().unwrap_or_default()
                            } else {
                                ""
                            },
                            ack.id
                        ) == *key
                })
            {
                if let Some(receipt) = group.pending_receipt.take() {
                    self.question_receipts.push(receipt);
                }
            }
        }
        // Async answers become ordinary user messages. Keep the acknowledgement
        // only until that message arrives; tool answers still need their receipt.
        self.question_receipts.retain(|receipt| {
            !receipt.echo_text.as_ref().is_some_and(|echo| {
                state
                    .saved
                    .items
                    .iter()
                    .skip(receipt.echo_after)
                    .any(|item| item["type"] == "userMessage" && codex::item_text(item) == *echo)
            })
        });
        self.question_drafts
            .retain(|key, draft| current(key, draft));
        if restore_focus {
            self.input.focus_handle(cx).focus(window, cx);
        }
        // The shared tray may still be scrolled into an earlier approval.
        // Reset only on arrival, so later output cannot interrupt reading.
        if self.question_drafts.is_empty() && !state.questions.is_empty() {
            self.agent_controls_scroll
                .set_offset(gpui::Point::default());
        }
        for request in &state.questions {
            let key = question_key(state, request);
            if let Some(draft) = self.question_drafts.get_mut(&key) {
                if state.error.is_some() && draft.submitting {
                    draft.submitting = false;
                    draft.reviewing = false;
                    draft.collapsed = false;
                    draft.editing_review = true;
                    draft.pending_receipt = None;
                }
                continue;
            }
            let questions = request
                .questions
                .iter()
                .map(|question| {
                    let input = cx.new(|cx| {
                        let placeholder = question.placeholder.clone().unwrap_or_else(|| {
                            if let codex::QuestionKind::Number(number) = &question.kind {
                                format!("e.g. {}", number.min)
                            } else if question.options.is_empty() {
                                "Type your answer…".into()
                            } else {
                                "Write your answer".into()
                            }
                        });
                        let mut input = InputState::new(window, cx).placeholder(placeholder);
                        if let codex::QuestionKind::Number(number) = &question.kind {
                            if let Some(value) = number.default_value {
                                input = input.default_value(value.to_string());
                            }
                        }
                        if question.secret {
                            input.masked(true)
                        } else if matches!(question.kind, codex::QuestionKind::Number(_)) {
                            input
                        } else {
                            input.auto_grow(if question.options.is_empty() { 5 } else { 2 }, 8)
                        }
                    });
                    let input_key = key.clone();
                    let subscription =
                        cx.subscribe(&input, move |this, _, event: &InputEvent, cx| {
                            if matches!(event, InputEvent::Change) {
                                if let Some(draft) = this.question_drafts.get_mut(&input_key) {
                                    if !draft.submitting {
                                        draft.reviewing = false;
                                    }
                                }
                            }
                            cx.notify();
                        });
                    QuestionDraft {
                        context_expanded: false,
                        selected: HashSet::new(),
                        choice_focus: (0..question.options.len()
                            + usize::from(question.allow_custom))
                            .map(|_| cx.focus_handle())
                            .collect(),
                        custom: question.options.is_empty(),
                        input,
                        _subscription: subscription,
                    }
                })
                .collect();
            self.question_drafts.insert(
                key,
                QuestionGroupDraft {
                    collapsed: true,
                    body_scroll: gpui::ScrollHandle::new(),
                    scroll_hint: std::rc::Rc::default(),
                    activity_anchor: request_anchor::RequestAnchor::new(
                        &self.agent_controls_scroll,
                        cx,
                    ),
                    request_instance: request.instance(),
                    reviewing: false,
                    page: 0,
                    editing_review: false,
                    questions,
                    row_focus: request
                        .questions
                        .iter()
                        .map(|_| cx.focus_handle())
                        .collect(),
                    anchor: state.saved.items.len(),
                    ack_after: state
                        .question_answer_acks
                        .last()
                        .map_or(0, |ack| ack.sequence),
                    turn_bound: request.turn_bound(),
                    pending_receipt: None,
                    submitting: false,
                },
            );
        }
    }
    fn question_answers(
        &self,
        key: &str,
        request: &codex::QuestionRequest,
        cx: &App,
    ) -> codex::QuestionAnswers {
        let Some(group) = self.question_drafts.get(key) else {
            return HashMap::new();
        };
        request
            .questions
            .iter()
            .zip(&group.questions)
            .map(|(question, draft)| {
                let mut values: Vec<_> = question
                    .options
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| draft.selected.contains(i))
                    .map(|(_, option)| option.label.clone())
                    .collect();
                if draft.custom {
                    let value = draft.input.read(cx).value();
                    values.push(if question.secret {
                        value.to_string()
                    } else {
                        value.trim().to_owned()
                    });
                }
                (question.id.clone(), values)
            })
            .collect()
    }
    pub(super) fn select_question_choice(
        &mut self,
        key: &str,
        question_index: usize,
        choice: Option<usize>,
        multiple: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(group) = self.question_drafts.get_mut(key) else {
            return;
        };
        if group.submitting {
            return;
        }
        group.reviewing = false;
        let draft = &mut group.questions[question_index];
        let was_custom = draft.custom;
        if !multiple {
            draft.selected.clear();
            draft.custom = false;
        }
        if let Some(index) = choice {
            group.body_scroll.scroll_to_item(index);
            draft.choice_focus[index].focus(window, cx);
            if !draft.selected.insert(index) && multiple {
                draft.selected.remove(&index);
            }
        } else {
            draft.custom = !multiple || !was_custom;
            if draft.custom {
                group.body_scroll.scroll_to_bottom();
            }
            if let Some(focus) = draft.choice_focus.last() {
                focus.focus(window, cx);
            }
        }
        cx.notify();
    }
    pub(super) fn answer_questions(
        &mut self,
        key: &str,
        id: serde_json::Value,
        cancel: bool,
        cx: &mut Context<Self>,
    ) {
        let state = &self.session.read(cx).state;
        let Some(request) = state
            .questions
            .iter()
            .find(|r| r.id == id && question_key(state, r) == key)
        else {
            return;
        };
        let answers = if cancel {
            None
        } else {
            let answers = self.question_answers(key, request, cx);
            if request.validate(&answers).is_err() {
                return;
            }
            Some(answers)
        };
        let receipt = answers.as_ref().map(|answers| QuestionReceipt {
            anchor: self.question_drafts[key].anchor,
            echo_text: request.answer_echo_text(answers),
            echo_after: state.saved.items.len(),
            title: request.title.clone(),
            answers: request
                .questions
                .iter()
                .map(|question| QuestionReceiptAnswer {
                    prompt: question.text.clone(),
                    values: question_answer_values(question, answers),
                })
                .collect(),
            expanded: false,
            details_focus: cx.focus_handle(),
        });
        let ack_after = state
            .question_answer_acks
            .last()
            .map_or(0, |ack| ack.sequence);
        let Some(group) = self.question_drafts.get_mut(key) else {
            return;
        };
        if group.submitting {
            return;
        }
        group.pending_receipt = receipt;
        group.ack_after = ack_after;
        group.submitting = true;
        let epoch = state.interaction_epoch;
        if self.remote.is_some() {
            self.dispatch_remote(
                crate::remote::Op::ReplyQuestion(epoch, request.instance(), id, answers),
                cx,
            );
            return;
        }
        self.session.update(cx, |session, cx| {
            session.state.clear_error();
            session.send(
                Action::Interaction {
                    epoch,
                    action: Box::new(Action::AnswerQuestions(id, answers)),
                },
                cx,
            );
        });
        cx.notify();
    }
    pub(super) fn toggle_question(
        &mut self,
        key: &str,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(group) = self.question_drafts.get_mut(key) else {
            return;
        };
        if group.submitting || group.reviewing || index >= group.questions.len() {
            return;
        }
        group.page = index;
        group.body_scroll.set_offset(gpui::Point::default());
        group.activity_anchor.scroll.scroll_to(window, cx);
        group.row_focus[index].focus(window, cx);
        cx.notify();
    }

    pub(super) fn has_question_anchor(&self, anchor: usize) -> bool {
        self.question_drafts
            .values()
            .any(|group| group.anchor == anchor)
            || self
                .question_receipts
                .iter()
                .any(|receipt| receipt.anchor == anchor)
    }

    pub(super) fn question_blocks_at(
        &mut self,
        anchor: usize,
        state: &codex::Snapshot,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let mut blocks = Vec::new();
        for (index, receipt) in self
            .question_receipts
            .iter()
            .enumerate()
            .filter(|(_, receipt)| receipt.anchor == anchor)
        {
            let mut header = div()
                .flex()
                .flex_col()
                .gap(rpx(SPACE_SM))
                .pb(rpx(SPACE_LG))
                .border_b_1()
                .border_color(c::BORDER_SOFT())
                .child(sent_question_header(
                    format!("question-receipt-status-{index}"),
                    state.saved.provider.label(),
                    cx,
                ));
            if let Some(title) = &receipt.title {
                header = header.child(
                    div()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(title.clone()),
                );
            }
            let expanded = receipt.expanded;
            let mut summary = div()
                .debug_selector(move || format!("question-receipt-summary-{index}"))
                .flex()
                .flex_col()
                .gap(rpx(SPACE_LG));
            for (answer_index, answer) in receipt.answers.iter().enumerate() {
                summary = summary.child(
                    labeled_answer_pair(
                        answer_index,
                        receipt.answers.len(),
                        &answer.prompt,
                        &answer.values.join("\n"),
                        !expanded,
                        expanded.then_some(index),
                    )
                    .pt(rpx(SPACE_MD))
                    .pb(rpx(SPACE_LG))
                    .when(answer_index > 0, |pair| {
                        pair.border_t_1()
                            .border_color(c::BORDER_SOFT())
                            .pt(rpx(SPACE_LG + SPACE_MD))
                    }),
                );
            }
            let disclosure_label = if expanded {
                "Hide questions and answers".into()
            } else if receipt.answers.len() == 1 {
                "View question and answer".into()
            } else {
                format!("View all {} questions and answers", receipt.answers.len())
            };
            let group = div()
                .id(("question-receipt", index))
                .debug_selector(move || format!("question-receipt-{index}"))
                .role(gpui::Role::Group)
                .aria_label("Submitted answers")
                .flex_shrink_0()
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(rpx(SPACE_LG))
                .px(rpx(SPACE_3XL))
                .py(rpx(SPACE_2XL))
                .rounded(rpx(RADIUS_GROUP))
                .border_1()
                .border_color(c::BORDER())
                .bg(c::BG_RAIL())
                .child(header)
                .child(summary)
                .child(
                    div()
                        .border_t_1()
                        .border_color(c::BORDER_SOFT())
                        .pt(rpx(SPACE_SM))
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .justify_between()
                        .gap(rpx(SPACE_SM))
                        .child(
                            div()
                                .text_size(rpx(TEXT_SMALL))
                                .text_color(c::FG_DIM())
                                .child(answer_count(receipt.answers.len())),
                        )
                        .child(
                            focusable_inline_disclosure(
                                ("question-receipt-toggle", index),
                                disclosure_label.clone(),
                            )
                            .track_focus(&receipt.details_focus)
                            .aria_expanded(expanded)
                            .debug_selector(move || format!("question-receipt-toggle-{index}"))
                            .w_auto()
                            .h_auto()
                            .min_h(rpx(CONTROL_H))
                            .justify_start()
                            .gap(rpx(SPACE_SM))
                            .text_size(rpx(TEXT_SMALL))
                            .focus_visible(|style| style.bg(c::BG_HOVER()))
                            .child(crate::icons::icon(
                                if expanded { "chev-down" } else { "chev-right" },
                                ICON_SM,
                                c::FG_DIM(),
                            ))
                            .child(div().min_w_0().child(disclosure_label))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_question_receipt(index, cx);
                            }))
                            .on_key_down(cx.listener(
                                move |this, event, window, cx| {
                                    if action_key(event) {
                                        this.toggle_question_receipt(index, cx);
                                        window.prevent_default();
                                        cx.stop_propagation();
                                    }
                                },
                            )),
                        ),
                );
            // Resolve the transcript width before measuring wrapped receipt text.
            // A max-width on the flex card itself leaves its intrinsic height
            // based on the wider transcript, clipping the final answer.
            blocks.push(
                div()
                    .w_full()
                    .max_w(rpx(CHAT_MAX_W))
                    .flex_shrink_0()
                    .child(group)
                    .into_any_element(),
            );
        }
        if self.transcript_only() {
            return blocks;
        }
        for (index, request) in state.questions.iter().enumerate() {
            let key = question_key(state, request);
            if self
                .question_drafts
                .get(&key)
                .is_none_or(|group| group.anchor != anchor)
            {
                continue;
            }
            let keyboard_key = key.clone();
            let label = request
                .title
                .as_ref()
                .or_else(|| request.questions.first().map(|q| &q.text))
                .map_or_else(
                    || "View question".to_owned(),
                    |title| format!("View question · {title}"),
                );
            let link = focusable_inline_disclosure(("question-source", index), label.clone())
                .debug_selector(move || format!("question-source-{index}"))
                .w_auto()
                .max_w_full()
                .h_auto()
                .min_h(rpx(CONTROL_H))
                .justify_start()
                .gap(rpx(SPACE_SM))
                .text_size(rpx(TEXT_SMALL))
                .text_color(c::FG_DIM())
                .focus_visible(|style| style.bg(c::BG_HOVER()))
                .child(crate::icons::icon(
                    StatusKind::Answer.icon_name(),
                    ICON_SM,
                    StatusKind::Answer.color(),
                ))
                .child(div().min_w_0().truncate().child(label))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.disclose_question(&key, false, window, cx);
                }))
                .on_key_down(cx.listener(move |this, event, window, cx| {
                    if action_key(event) {
                        this.disclose_question(&keyboard_key, false, window, cx);
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                }));
            blocks.push(
                div()
                    .w_full()
                    .max_w(rpx(CHAT_MAX_W))
                    .flex_shrink_0()
                    .flex()
                    .child(link)
                    .into_any_element(),
            );
        }
        blocks
    }

    fn disclose_question(
        &mut self,
        key: &str,
        collapsed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(group) = self.question_drafts.get_mut(key) else {
            return;
        };
        group.collapsed = collapsed;
        group.activity_anchor.focus.focus(window, cx);
        group.activity_anchor.scroll.scroll_to(window, cx);
        cx.notify();
    }

    fn toggle_question_receipt(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(receipt) = self.question_receipts.get_mut(index) {
            receipt.expanded = !receipt.expanded;
            cx.notify();
        }
    }

    fn toggle_question_context(&mut self, key: &str, page: usize, cx: &mut Context<Self>) {
        if let Some(draft) = self
            .question_drafts
            .get_mut(key)
            .and_then(|g| g.questions.get_mut(page))
        {
            draft.context_expanded = !draft.context_expanded;
            cx.notify();
        }
    }

    fn answer_field(
        question: &codex::Question,
        question_draft: &QuestionDraft,
        (request_index, question_index): (usize, usize),
        invalid: bool,
        submitting: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let focused = question_draft.input.focus_handle(cx).is_focused(window);
        let numeric = matches!(question.kind, codex::QuestionKind::Number(_));
        let well = project_field_well(focused, invalid)
            .when(!focused && !invalid, |well| {
                well.bg(c::QUESTION_SURFACE())
                    .border_color(c::BORDER_STRONG())
            })
            .when(!numeric && !question.secret, |well| {
                well.h_auto()
                    .min_h(rpx(if question.options.is_empty() {
                        CONTROL_H * 5.0
                    } else {
                        CONTROL_H * 2.0 + SPACE_3XL
                    }))
                    .py(rpx(SPACE_LG))
                    .justify_start()
            })
            .debug_selector(move || format!("question-input-{request_index}-{question_index}"))
            .child(
                Input::new(&question_draft.input)
                    .file_drop_overlay(crate::views::components::file_drop_overlay())
                    .disabled(submitting)
                    .aria_label(format!("Answer: {}", question.text))
                    .appearance(false)
                    .bordered(false)
                    .focus_bordered(false)
                    .text_color(c::FG())
                    .p_0(),
            );
        if let codex::QuestionKind::Number(number) = &question.kind {
            let unit = number.unit.clone().unwrap_or_default();
            let step = number.step.unwrap_or(1.);
            let adjust = |increase: bool| {
                let input = question_draft.input.clone();
                let next = number.adjusted(&input.read(cx).value(), increase);
                let (action, icon) = if increase {
                    ("Increase", "icons/plus.svg")
                } else {
                    ("Decrease", "icons/minus.svg")
                };
                let id = format!(
                    "question-{}-{request_index}-{question_index}",
                    action.to_ascii_lowercase()
                );
                transcript_action(
                    gpui::SharedString::from(id.clone()),
                    format!("{action} by {step} {unit}"),
                    false,
                    window,
                    cx,
                )
                .icon_only()
                .size(rpx(NUMBER_FIELD_H))
                .border_1()
                .border_color(c::BORDER())
                .icon(
                    gpui_component::Icon::default()
                        .path(icon)
                        .size(rpx(ICON_SM)),
                )
                .debug_selector(move || id.clone())
                .disabled(submitting || next.is_none())
                .on_click(cx.listener(move |_, _, window, cx| {
                    if let Some(value) = &next {
                        input.update(cx, |input, cx| input.set_value(value.clone(), window, cx));
                    }
                }))
            };
            let mut hint = format!("Range {} to {}", number.min, number.max);
            if !unit.is_empty() {
                let _ = write!(hint, " {unit}");
            }
            if let Some(step) = number.step {
                let _ = write!(hint, " in steps of {step}");
            }
            div()
                .flex()
                .flex_col()
                .gap(rpx(SPACE_LG))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap(rpx(SPACE_MD))
                        .child(adjust(false))
                        .child(
                            well.w(rpx(CONTROL_H * 3.))
                                .h(rpx(NUMBER_FIELD_H))
                                .rounded(rpx(RADIUS_GROUP)),
                        )
                        .child(adjust(true))
                        .child(
                            div()
                                .text_size(rpx(crate::views::tokens::TEXT_BODY))
                                .child(unit),
                        ),
                )
                .child(
                    div()
                        .text_size(rpx(TEXT_SMALL))
                        .text_color(c::FG_DIM())
                        .child(hint),
                )
        } else {
            well
        }
    }

    pub(super) fn question_group(
        &self,
        state: &codex::Snapshot,
        request_index: usize,
        question_width: f32,
        height: gpui::Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let request = &state.questions[request_index];
        let key = question_key(state, request);
        let draft = &self.question_drafts[&key];
        let submitting = draft.submitting;
        let answers = self.question_answers(&key, request, cx);
        let answer_checks: Vec<_> = request
            .questions
            .iter()
            .map(|question| question.validate_answer(answers.get(&question.id).map(Vec::as_slice)))
            .collect();
        let ready_count = answer_checks.iter().filter(|check| check.is_ok()).count();
        let validation = request.validate(&answers);
        let ready = !submitting && validation.is_ok();
        let reviewing = draft.reviewing;
        let count = request.questions.len();
        let page = draft.page;
        let narrow = question_width <= QUESTION_NARROW_WIDTH;
        let inset = if narrow {
            crate::views::tokens::ICON_MD
        } else {
            QUESTION_INSET
        };
        let layout = Layout::for_options(question_width, &request.questions[page].options);
        let compact = !reviewing
            && (narrow
                || (!request.questions[page].options.is_empty()
                    && matches!(layout, Layout::Compact | Layout::List)));
        let padding = if compact { SPACE_SM } else { SPACE_MD };
        let cancel_key = key.clone();
        let cancel_id = request.id.clone();
        let collapsed = draft.collapsed;
        let click_key = key.clone();
        let keyboard_key = key.clone();
        let provider = state
            .interaction_agent(&request.id)
            .unwrap_or(state.saved.provider.label());
        let provider_icon = state.saved.provider.agent().icon_name();
        let prompt = request
            .questions
            .get(page)
            .map_or("", |question| question.text.as_str());
        let label = if reviewing {
            "Review response"
        } else {
            "Answer needed"
        };
        let group = div()
            .id(("agent-question-group", request_index))
            .debug_selector(move || {
                if request_index == 0 {
                    "agent-questions".into()
                } else {
                    format!("agent-questions-{request_index}")
                }
            })
            .max_h(height)
            .tab_group()
            .anchor_scroll(Some(draft.activity_anchor.scroll.clone()))
            .role(gpui::Role::Group)
            .aria_label(format!("Questions from {provider}"))
            .flex_shrink_0()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col();
        if collapsed {
            let action = crate::views::components::notice_action(
                ("question-disclosure", request_index),
                if reviewing {
                    "Review response"
                } else {
                    "View question"
                },
                true,
                window,
                cx,
            )
            .with_focus_handle(draft.activity_anchor.focus.clone())
            .debug_selector(move || format!("question-disclosure-{request_index}"))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.disclose_question(&click_key, false, window, cx);
            }));
            let (prompt, _) = prompt_parts(&request.questions[page]);
            let title = if count > 1 {
                format!("{provider} has {count} questions")
            } else if !prompt.is_empty() && prompt.chars().count() <= 120 && !prompt.contains('\n')
            {
                match state.interaction_agent(&request.id) {
                    Some(agent) => format!("{agent}: {prompt}"),
                    None => prompt.to_owned(),
                }
            } else {
                format!("{provider} needs your input")
            };
            return group.child(status::compact_notice(
                format!("question-notice-{request_index}"),
                StatusKind::Answer,
                title,
                None,
                vec![action.into_any_element()],
                window,
                cx,
            ));
        }
        let mut group = group
            .rounded_t(rpx(crate::views::tokens::RADIUS_PANEL))
            .border_1()
            .border_b_0()
            .border_color(c::BORDER())
            .bg(c::BG_RAIL())
            .child(
                div()
                    .px(rpx(inset))
                    .py(rpx(padding))
                    .flex_shrink_0()
                    .border_b_1()
                    .border_color(c::BORDER_SOFT())
                    .flex()
                    .items_center()
                    .gap(rpx(SPACE_LG))
                    .child(
                        focusable_inline_disclosure(
                            ("question-disclosure", request_index),
                            format!("{label} from {provider}. {prompt}"),
                        )
                        .track_focus(&draft.activity_anchor.focus)
                        .debug_selector(move || format!("question-disclosure-{request_index}"))
                        .aria_expanded(true)
                        .flex_1()
                        .min_w_0()
                        .h_auto()
                        .min_h(rpx(CONTROL_H))
                        .justify_start()
                        .gap(rpx(SPACE_SM))
                        .focus_visible(|style| style.bg(c::BG_HOVER()))
                        .child(crate::icons::icon("chev-down", ICON_SM, c::FG_DIM()))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap(rpx(SPACE_SM))
                                .flex_wrap()
                                .child(
                                    status::label(
                                        format!("question-status-{request_index}"),
                                        StatusKind::Answer,
                                        label,
                                        ICON_LG,
                                        cx,
                                    )
                                    .flex_shrink_0()
                                    .max_w_full()
                                    .text_size(rpx(crate::views::tokens::TEXT_BODY))
                                    .font_weight(gpui::FontWeight::SEMIBOLD),
                                )
                                .child(
                                    div()
                                        .ml(rpx(SPACE_SM))
                                        .pl(rpx(SPACE_LG))
                                        .border_l_1()
                                        .border_color(c::BORDER())
                                        .child(crate::icons::icon(
                                            provider_icon,
                                            ICON_SM,
                                            c::FG_DIM(),
                                        )),
                                )
                                .child(
                                    div()
                                        .min_w_0()
                                        .max_w_full()
                                        .truncate()
                                        .text_size(rpx(TEXT_SMALL))
                                        .text_color(c::FG_DIM())
                                        .child(provider.to_owned()),
                                ),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.disclose_question(&click_key, true, window, cx);
                        }))
                        .on_key_down(cx.listener(
                            move |this, event, window, cx| {
                                if action_key(event) {
                                    this.disclose_question(&keyboard_key, true, window, cx);
                                    window.prevent_default();
                                    cx.stop_propagation();
                                }
                            },
                        )),
                    )
                    .child(
                        transcript_action(
                            gpui::SharedString::from(format!("questions-cancel-{request_index}")),
                            if question_width <= QUESTION_NARROW_WIDTH {
                                "Cancel"
                            } else {
                                "Cancel questions"
                            },
                            false,
                            window,
                            cx,
                        )
                        .icon(
                            gpui_component::Icon::default()
                                .path("icons/close.svg")
                                .size(rpx(ICON_SM)),
                        )
                        .h(rpx(QUESTION_ACTION_HEIGHT))
                        .disabled(submitting)
                        .debug_selector(move || format!("questions-cancel-{request_index}"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.answer_questions(&cancel_key, cancel_id.clone(), true, cx);
                        })),
                    ),
            );
        let hint_state = draft.scroll_hint.clone();
        let hint = hint_state.get();
        let scroll = draft.body_scroll.clone();
        let choices = if reviewing {
            0
        } else {
            request.questions[page].options.len()
        };
        let hint_height = rpx(CONTROL_H).to_pixels(window.rem_size());
        let mut body = div()
            .on_children_prepainted(move |_, window, _| {
                let reserved = if hint.is_some() {
                    hint_height
                } else {
                    gpui::Pixels::ZERO
                };
                let next = if scroll.bounds().size.height + reserved >= hint_height * 4. {
                    ScrollHint::measure(&scroll, choices, reserved)
                } else {
                    None
                };
                if hint_state.replace(next) != next {
                    window.request_animation_frame();
                }
            })
            .id(("question-body", request_index))
            .debug_selector(move || format!("question-body-{request_index}"))
            .min_h(rpx(CONTROL_H))
            .overflow_y_scroll()
            .track_scroll(&draft.body_scroll)
            .flex()
            .flex_col();
        if let Some(title) = request.title.as_ref().filter(|_| reviewing) {
            body = body.child(
                div()
                    .px(rpx(inset))
                    .pt(rpx(SPACE_LG))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(title.clone()),
            );
        }
        for (question_index, question) in request.questions.iter().enumerate() {
            let question_draft = &draft.questions[question_index];
            if reviewing {
                let mut values = question_answer_values(question, &answers);
                if question.multiple
                    && question_draft.custom
                    && !question.secret
                    && !question_draft.input.read(cx).value().trim().is_empty()
                {
                    if let Some(last) = values.last_mut() {
                        *last = format!("Custom answer\n{last}");
                    }
                }
                let impact = (!question.secret && !question.multiple && !question_draft.custom)
                    .then(|| {
                        question_draft
                            .selected
                            .iter()
                            .next()
                            .and_then(|i| question.options.get(*i))
                    })
                    .flatten()
                    .filter(|option| !option.description.is_empty());
                let heading = if count > 1 {
                    format!("{}. {}", question_index + 1, question.text)
                } else {
                    question.text.clone()
                };
                let edit_key = key.clone();
                body = body.child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .items_start()
                        .gap(rpx(SPACE_LG))
                        .mx(rpx(inset))
                        .py(rpx(crate::views::tokens::ICON_MD))
                        .when(question_index > 0, |row| {
                            row.border_t_1().border_color(c::BORDER_SOFT())
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(rpx(SPACE_MD))
                                .text_size(rpx(crate::views::tokens::TEXT_BODY))
                                .line_height(rpx(crate::views::tokens::CARD_LINE_SM_H))
                                .child(div().text_color(c::FG_DIM()).child(heading))
                                .child(
                                    div()
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(c::FG())
                                        .child(values.join("\n")),
                                )
                                .when_some(impact, |copy, option| {
                                    copy.child(
                                        div()
                                            .text_size(rpx(TEXT_SMALL))
                                            .text_color(c::FG_DIM())
                                            .child(option.description.clone()),
                                    )
                                }),
                        )
                        .child(
                            transcript_action(
                                gpui::SharedString::from(format!(
                                    "questions-edit-{request_index}-{question_index}"
                                )),
                                format!("Edit question {}", question_index + 1),
                                false,
                                window,
                                cx,
                            )
                            .label("Edit")
                            .icon(
                                gpui_component::Icon::default()
                                    .path("icons/edit.svg")
                                    .size(rpx(ICON_SM)),
                            )
                            .disabled(submitting)
                            .debug_selector(move || {
                                format!("questions-edit-{request_index}-{question_index}")
                            })
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    if let Some(group) = this.question_drafts.get_mut(&edit_key) {
                                        group.reviewing = false;
                                        group.editing_review = true;
                                    }
                                    this.toggle_question(&edit_key, question_index, window, cx);
                                },
                            )),
                        ),
                );
                continue;
            }
            if question_index != page {
                continue;
            }
            let (prompt, context) = prompt_parts(question);
            let expanded = question_draft.context_expanded;
            let field = div()
                .min_h(rpx(CONTROL_H))
                .max_h(height * QUESTION_PROMPT_MAX_SHARE)
                .id(gpui::SharedString::from(format!(
                    "question-{request_index}-{question_index}"
                )))
                .role(gpui::Role::Group)
                .aria_label(question.text.clone())
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(rpx(SPACE_SM))
                .px(rpx(inset))
                .pt(rpx(if compact { SPACE_2XL } else { SPACE_3XL }))
                .pb(rpx(if compact { SPACE_LG } else { SPACE_2XL }))
                .when_some(request.title.as_ref(), |field, title| {
                    field.child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(title.clone()),
                    )
                })
                .when(count > 1, |field| {
                    field.child(
                        div()
                            .text_size(rpx(TEXT_SMALL))
                            .text_color(c::FG_DIM())
                            .debug_selector(move || format!("question-position-{request_index}"))
                            .child(format!("Question {} of {count}", page + 1)),
                    )
                })
                .child(
                    div()
                        .min_w_0()
                        .text_size(rpx(if prompt.chars().count() > 110 {
                            TEXT_TITLE
                        } else {
                            crate::views::tokens::TEXT_BRAND
                        }))
                        .line_height(rpx(crate::views::tokens::TEXT_BRAND + SPACE_MD))
                        .font_weight(gpui::FontWeight::BOLD)
                        .child(prompt.to_owned()),
                )
                .track_focus(&draft.row_focus[question_index])
                .tab_index(0)
                .debug_selector(move || format!("question-row-{request_index}-{question_index}"))
                .focus_visible(|style| style.bg(c::BG_HOVER()))
                .when_some(context, |field, description| {
                    let long = description.chars().count() > 220 || description.lines().count() > 3;
                    field
                        .child(
                            div()
                                .text_size(rpx(crate::views::tokens::TEXT_BODY))
                                .line_height(rpx(crate::views::tokens::TEXT_BRAND + SPACE_SM))
                                .text_color(c::FG_DIM())
                                .when(long && !expanded, |text| text.line_clamp(2))
                                .child(description.to_owned()),
                        )
                        .when(long, |field| {
                            let label = if expanded {
                                "Show less"
                            } else {
                                "Read full context"
                            };
                            let click = key.clone();
                            let keyboard = key.clone();
                            field.child(
                                focusable_inline_disclosure(
                                    ("question-context", request_index),
                                    label,
                                )
                                .debug_selector(move || format!("question-context-{request_index}"))
                                .w_auto()
                                .h(rpx(CONTROL_H))
                                .self_start()
                                .text_size(rpx(TEXT_SMALL))
                                .text_color(c::FG_DIM())
                                .underline()
                                .aria_expanded(expanded)
                                .child(label)
                                .focus_visible(|s| s.bg(c::BG_HOVER()))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.toggle_question_context(&click, page, cx);
                                }))
                                .on_key_down(cx.listener(
                                    move |this, event, _, cx| {
                                        if action_key(event) {
                                            this.toggle_question_context(&keyboard, page, cx);
                                            cx.stop_propagation();
                                        }
                                    },
                                )),
                            )
                        })
                })
                .when(!question.header.is_empty() || question.multiple, |field| {
                    let instruction = if question.options.is_empty() {
                        ""
                    } else if question.multiple {
                        "Select all that apply"
                    } else {
                        "Select one"
                    };
                    let mut supporting = if question.header.is_empty() {
                        instruction.to_owned()
                    } else if instruction.is_empty() {
                        question.header.clone()
                    } else {
                        format!("{} · {instruction}", question.header)
                    };
                    if question.multiple {
                        let selected = question_draft.selected.len()
                            + usize::from(
                                question_draft.custom
                                    && !question_draft.input.read(cx).value().trim().is_empty(),
                            );
                        let _ = write!(supporting, " · {selected} selected");
                    }
                    field.child(
                        div()
                            .line_height(rpx(crate::views::tokens::SPACE_3XL))
                            .text_size(rpx(TEXT_SMALL))
                            .text_color(c::FG_DIM())
                            .child(supporting),
                    )
                });
            group = group.child(field.flex_shrink_0().overflow_y_scroll());
            body = body.px(rpx(inset)).pb(rpx(SPACE_2XL));
            let multiple = question.multiple;
            let choice_count = question.options.len();
            let option_count =
                choice_count + usize::from(question.allow_custom && choice_count > 0);
            let plain = question.options.iter().all(|o| {
                o.description.is_empty() && o.preview.is_none() && o.label.chars().count() < 40
            });
            let grid = layout.columns() > 1;
            body = body
                .gap(rpx(match layout {
                    Layout::List => SPACE_SM,
                    Layout::Compact => SPACE_MD,
                    Layout::Cards(_) => crate::views::tokens::SPACE_XL,
                }))
                .when(grid, |body| body.grid().grid_cols(layout.columns()));
            for option_index in 0..option_count {
                let click_key = key.clone();
                let keyboard_key = key.clone();
                let option = question.options.get(option_index);
                let custom = option.is_none();
                let selected = if custom {
                    question_draft.custom
                } else {
                    question_draft.selected.contains(&option_index)
                };
                let id = if custom {
                    format!("question-other-{request_index}-{question_index}")
                } else {
                    format!("question-option-{request_index}-{question_index}-{option_index}")
                };
                body = body.child(
                    choice(id.clone().into(), layout, option, plain, multiple, selected)
                        .when(
                            grid && custom && !(layout == Layout::Compact && choice_count % 3 == 2),
                            gpui::Styled::col_span_full,
                        )
                        .track_focus(&question_draft.choice_focus[option_index])
                        .debug_selector(move || id.clone())
                        .when(submitting, |row| {
                            row.cursor_default().opacity(OPACITY_DISABLED)
                        })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.select_question_choice(
                                &click_key,
                                question_index,
                                (!custom).then_some(option_index),
                                multiple,
                                window,
                                cx,
                            );
                        }))
                        .on_key_down(cx.listener(
                            move |this, event: &gpui::KeyDownEvent, window, cx| {
                                if event.is_held {
                                    return;
                                }
                                let next = match event.keystroke.key.as_str() {
                                    "enter" | "space" => Some(option_index),
                                    "down" | "right" if !multiple => {
                                        Some((option_index + 1) % option_count)
                                    }
                                    "up" | "left" if !multiple => {
                                        Some((option_index + option_count - 1) % option_count)
                                    }
                                    _ => None,
                                };
                                if let Some(next) = next {
                                    this.select_question_choice(
                                        &keyboard_key,
                                        question_index,
                                        (next < choice_count).then_some(next),
                                        multiple,
                                        window,
                                        cx,
                                    );
                                    cx.stop_propagation();
                                }
                            },
                        )),
                );
            }
            if question_draft.custom {
                let field_error = question_has_answer(question, &answers)
                    .then(|| answer_checks[question_index].as_ref().err())
                    .flatten();
                let well = Self::answer_field(
                    question,
                    question_draft,
                    (request_index, question_index),
                    field_error.is_some(),
                    submitting,
                    window,
                    cx,
                );
                let custom_input = attached_validation(
                    gpui::SharedString::from(format!(
                        "question-validation-field-{request_index}-{question_index}"
                    )),
                    well,
                    field_error.map(String::as_str),
                );
                body = body.child(
                    div()
                        .flex_shrink_0()
                        .when(grid, gpui::Styled::col_span_full)
                        .when(field_error.is_some(), |row| {
                            row.debug_selector(move || {
                                format!("questions-validation-{request_index}")
                            })
                        })
                        .child(custom_input),
                );
            }
        }
        group = group.child(body).when_some(hint, |group, hint| {
            let label = match hint {
                ScrollHint::More(0) => "Show more".to_owned(),
                ScrollHint::More(1) => "1 more option".to_owned(),
                ScrollHint::More(n) => format!("{n} more options"),
                ScrollHint::Top => "Back to top".to_owned(),
            };
            let click = draft.body_scroll.clone();
            let keyboard = click.clone();
            group.child(
                focusable_inline_disclosure(("question-more", request_index), label.clone())
                    .debug_selector(move || format!("question-more-{request_index}"))
                    .w_full()
                    .h(rpx(CONTROL_H))
                    .gap(rpx(SPACE_MD))
                    .border_t_1()
                    .border_color(c::BORDER_SOFT())
                    .text_size(rpx(TEXT_SMALL))
                    .text_color(c::FG_DIM())
                    .focus_visible(|s| s.bg(c::BG_HOVER()))
                    .child(crate::icons::icon(
                        if hint == ScrollHint::Top {
                            "chev-up"
                        } else {
                            "chev-down"
                        },
                        ICON_SM,
                        c::FG_DIM(),
                    ))
                    .child(label)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        hint.activate(&click);
                        cx.notify();
                    }))
                    .on_key_down(cx.listener(move |_, event, _, cx| {
                        if action_key(event) {
                            hint.activate(&keyboard);
                            cx.stop_propagation();
                            cx.notify();
                        }
                    })),
            )
        });
        let show_review = reviewing || (ready && draft.editing_review) || page + 1 >= count;
        let forward_page = if !show_review {
            Some(page + 1)
        } else if !ready && !reviewing {
            answer_checks
                .iter()
                .position(Result::is_err)
                .filter(|index| *index != page)
        } else {
            None
        };
        let forward_key = key.clone();
        let back_key = key.clone();
        let submit_key = key.clone();
        let submit_id = request.id.clone();
        group = group.child(
            div()
                .px(rpx(inset))
                .py(rpx(if compact {
                    crate::views::tokens::SPACE_XL
                } else {
                    SPACE_2XL
                }))
                .border_t_1()
                .border_color(c::BORDER_SOFT())
                .flex_shrink_0()
                .flex()
                .flex_wrap()
                .justify_between()
                .items_center()
                .gap(rpx(SPACE_LG))
                .child(
                    div()
                        .text_size(rpx(TEXT_SMALL))
                        .text_color(c::FG_DIM())
                        .flex()
                        .items_center()
                        .gap(rpx(SPACE_MD))
                        .when(ready_count == count, |row| {
                            row.child(crate::icons::icon("check", ICON_SM, c::FG_DIM()))
                        })
                        .child(if reviewing {
                            answer_count(count)
                        } else {
                            format!("{ready_count} of {count} answered")
                        }),
                )
                .child(div().flex_1())
                .when(count > 1 && !reviewing, |footer| {
                    footer.child(
                        transcript_action(
                            gpui::SharedString::from(format!("questions-previous-{request_index}")),
                            "Back",
                            false,
                            window,
                            cx,
                        )
                        .icon(
                            gpui_component::Icon::default()
                                .path("icons/chev-left.svg")
                                .size(rpx(ICON_SM)),
                        )
                        .h(rpx(QUESTION_ACTION_HEIGHT))
                        .debug_selector(move || format!("questions-previous-{request_index}"))
                        .disabled(submitting || page == 0)
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                if let Some(target) = page.checked_sub(1) {
                                    this.toggle_question(&back_key, target, window, cx);
                                }
                            },
                        )),
                    )
                })
                .when_some(forward_page, |footer, target| {
                    footer.child(
                        transcript_action(
                            gpui::SharedString::from(format!("questions-forward-{request_index}")),
                            if target > page {
                                "Next".to_owned()
                            } else {
                                format!("Go to question {}", target + 1)
                            },
                            true,
                            window,
                            cx,
                        )
                        .icon(
                            gpui_component::Icon::default()
                                .path("icons/chev-right.svg")
                                .size(rpx(ICON_SM)),
                        )
                        .h(rpx(QUESTION_ACTION_HEIGHT))
                        .debug_selector(move || format!("questions-forward-{request_index}"))
                        .disabled(submitting)
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.toggle_question(&forward_key, target, window, cx);
                            },
                        )),
                    )
                })
                .when(show_review && forward_page.is_none(), |footer| {
                    footer.child(
                        transcript_action(
                            gpui::SharedString::from(format!("questions-submit-{request_index}")),
                            if submitting {
                                "Sending…"
                            } else if reviewing {
                                "Send answers"
                            } else {
                                "Review response"
                            },
                            true,
                            window,
                            cx,
                        )
                        .icon(
                            gpui_component::Icon::default()
                                .path(if reviewing {
                                    "icons/send.svg"
                                } else {
                                    "icons/arrow-right.svg"
                                })
                                .size(rpx(ICON_SM)),
                        )
                        .h(rpx(QUESTION_ACTION_HEIGHT))
                        .debug_selector(move || format!("questions-submit-{request_index}"))
                        .disabled(!ready)
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                if let Some(group) = this.question_drafts.get_mut(&submit_key) {
                                    if !group.reviewing {
                                        group.body_scroll.set_offset(gpui::Point::default());
                                        group.reviewing = true;
                                        group.editing_review = false;
                                        group.activity_anchor.focus.focus(window, cx);
                                        cx.notify();
                                        return;
                                    }
                                }
                                this.answer_questions(&submit_key, submit_id.clone(), false, cx);
                            },
                        )),
                    )
                }),
        );
        group
    }
}

pub(super) fn sent_question_header(id: String, provider: &'static str, cx: &App) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(rpx(SPACE_LG))
        .child(
            status::label(id, StatusKind::Success, "Response sent", ICON_SM, cx)
                .text_size(rpx(TEXT_SMALL)),
        )
        .child(
            div()
                .text_size(rpx(TEXT_SMALL))
                .text_color(c::FG_DIM())
                .child(provider),
        )
}

pub(super) fn answer_count(count: usize) -> String {
    if count == 1 {
        "1 answer".to_owned()
    } else {
        format!("{count} answers")
    }
}

/// Align the role labels across a receipt and allow each value to wrap independently.
pub(super) fn labeled_answer_pair(
    position: usize,
    count: usize,
    prompt: &str,
    answer: &str,
    compact: bool,
    expanded_receipt: Option<usize>,
) -> gpui::Div {
    let label = |text: String| {
        div()
            .w(gpui::relative(0.20))
            .min_w(rpx(ANSWER_PAIR_LABEL_MIN_W))
            .max_w(rpx(ANSWER_PAIR_LABEL_MAX_W))
            .flex_shrink_0()
            .text_size(rpx(TEXT_SMALL))
            .text_color(c::FG_DIM())
            .child(text)
    };
    let question = if count == 1 {
        "Question".to_owned()
    } else {
        format!("Question {}", position + 1)
    };
    div()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(rpx(SPACE_SM))
        .child(
            div()
                .flex()
                .items_start()
                .gap(rpx(SPACE_SM))
                .child(label(question))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(c::FG_DIM())
                        .when(compact, gpui::Styled::truncate)
                        .when_some(expanded_receipt, |d, i| {
                            d.debug_selector(move || {
                                format!("question-receipt-{i}-question-{position}")
                            })
                        })
                        .child(prompt.to_owned()),
                ),
        )
        .child(
            div()
                .flex()
                .items_start()
                .gap(rpx(SPACE_SM))
                .child(label("Your answer".to_owned()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(c::FG())
                        .text_size(rpx(TEXT_TITLE))
                        .font_weight(gpui::FontWeight::BOLD)
                        .when(compact, |d| d.line_clamp(2).text_ellipsis())
                        .when_some(expanded_receipt, |d, i| {
                            d.debug_selector(move || {
                                format!("question-receipt-{i}-answer-{position}")
                            })
                        })
                        .child(answer.to_owned()),
                ),
        )
}
