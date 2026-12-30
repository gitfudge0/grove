//! Dictation belongs to the initiating composer. Provisional text is display-only.
use super::{action_key, c, codex, composer_icon, composer_scope, rpx, CodexView};
use crate::speech::{Event, Recording};
use crate::views::{shell::machines::fleet, tokens::*};
use gpui::{div, prelude::*, App, Context, FocusHandle, Focusable, Window};
use std::{
    ops::Range,
    time::{Duration, Instant},
};

const LEVEL_COUNT: usize = 15;
const PREVIEW_ROWS: f32 = 10.;
const SHOW_METER_AT: f32 = 345.;

struct Draft {
    scope: String,
    destination: Option<String>,
    text: String,
    selection: Range<usize>,
}

impl Draft {
    // The preview and the final edit use the same UTF-8 selection and spacing.
    fn insertion(&self, phrase: &str) -> String {
        let phrase = phrase.trim();
        if phrase.is_empty() {
            return String::new();
        }
        let mut text = String::new();
        if self.text[..self.selection.start]
            .ends_with(|c: char| !c.is_whitespace() && !"([{".contains(c))
        {
            text.push(' ');
        }
        text.push_str(phrase);
        if self.text[self.selection.end..]
            .starts_with(|c: char| !c.is_whitespace() && !".,;:!?)]}".contains(c))
        {
            text.push(' ');
        }
        text
    }
}

#[derive(Clone, Copy)]
enum Phase {
    Preparing,
    NeedsDownload,
    Authorizing,
    Listening(Instant),
    Finishing,
}

struct Capture {
    draft: Draft,
    partial: String,
    phase: Phase,
    levels: [f32; LEVEL_COUNT],
    scroll: gpui::ScrollHandle,
}

pub(super) struct Dictation {
    focus: FocusHandle,
    capture: Option<Capture>,
    // Dropping the handle cancels the audio worker and its UI event pump.
    worker: Option<(Recording, gpui::Task<()>)>,
    error: Option<String>,
    accepted: Option<String>,
}

impl Dictation {
    pub(super) fn new(cx: &mut App) -> Self {
        Self {
            focus: cx.focus_handle(),
            capture: None,
            worker: None,
            error: None,
            accepted: None,
        }
    }

    pub(super) fn input_changed(&mut self, draft: &str) {
        if self.active() || self.accepted.as_deref() != Some(draft) {
            self.reset();
        }
    }

    pub(super) fn validate_undo(&mut self, draft: &str) {
        if self
            .accepted
            .as_deref()
            .is_some_and(|original| original != draft)
        {
            self.accepted = None;
        }
    }

    pub(super) fn listening(&self) -> bool {
        self.capture
            .as_ref()
            .is_some_and(|run| matches!(run.phase, Phase::Listening(_)))
    }

    pub(super) fn active(&self) -> bool {
        self.capture.is_some()
    }

    pub(super) fn reset(&mut self) {
        self.worker = None;
        self.capture = None;
        self.error = None;
        self.accepted = None;
    }

    pub(super) fn preview(&self, size: Option<f32>) -> Option<impl IntoElement + use<>> {
        let capture = self.capture.as_ref()?;
        let insert = capture.draft.insertion(&capture.partial);
        let selection = &capture.draft.selection;
        let range = selection.start..selection.start + insert.len();
        let mut text = capture.draft.text.clone();
        if !insert.is_empty() {
            text.replace_range(selection.clone(), &insert);
        }
        let size = size.unwrap_or(TEXT_TITLE);
        let highlight = gpui::HighlightStyle {
            color: Some(c::STATUS_INFO()),
            background_color: Some(c::STATUS_INFO().opacity(0.1)),
            ..Default::default()
        };
        Some(
            div()
                .id("dictation-preview")
                .debug_selector(|| "dictation-preview".into())
                .w_full()
                .max_h(rpx(PREVIEW_ROWS * size * 1.5))
                .overflow_y_scroll()
                .track_scroll(&capture.scroll)
                .text_color(c::FG())
                .text_size(rpx(size))
                .whitespace_normal()
                .child(
                    gpui::StyledText::new(text)
                        .with_highlights((!range.is_empty()).then_some((range, highlight))),
                ),
        )
    }
}

impl CodexView {
    fn can_dictate(&self, cx: &Context<Self>) -> bool {
        let state = &self.session.read(cx).state;
        !self.transcript_only()
            && !self.composer_input_locked(state)
            && self.queue_editor.is_none()
            && !self.pending_attachment_picker
            && self.pending_image_pastes == 0
            && !self.sending_attachments(cx)
            && if self.dashboard_tray.is_some() {
                fleet::fleet(cx).is_none_or(|hub| !hub.read(cx).blocked(cx))
            } else {
                state.status != codex::Status::Disconnected
                    && (state.status != codex::Status::Starting
                        || state.saved.provider == codex::Provider::Claude)
            }
            && self.remote.as_ref().is_none_or(|remote| {
                remote
                    .upgrade()
                    .zip(self.remote_target.as_ref())
                    .is_some_and(|(panel, target)| {
                        let panel = panel.read(cx);
                        panel.matches_session(target) && panel.pending_prompt().is_none()
                    })
            })
    }

    fn begin_capture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_menu(cx);
        self.dismiss_next_reply(cx);
        self.set_composer_collapsed(false, cx);
        self.dictation.reset();
        let input = self.input.read(cx);
        self.dictation.capture = Some(Capture {
            draft: Draft {
                scope: composer_scope(&self.session.read(cx).state),
                destination: self.attachment_destination(cx),
                text: input.value().to_string(),
                selection: input.selected_range(),
            },
            partial: String::new(),
            phase: Phase::Preparing,
            levels: [0.; LEVEL_COUNT],
            scroll: gpui::ScrollHandle::new(),
        });
        self.dictation.focus.focus(window, cx);
        cx.notify();
    }

    fn toggle_dictation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(capture) = self.dictation.capture.as_mut() {
            if matches!(capture.phase, Phase::Listening(_)) {
                capture.phase = Phase::Finishing;
                if let Some((worker, _)) = &self.dictation.worker {
                    worker.finish();
                }
                cx.notify();
            }
            return;
        }
        if !self.can_dictate(cx) {
            return;
        }
        self.begin_capture(window, cx);
        let worker = crate::speech::start();
        let events = worker.events.clone();
        // Check visibility even during silence or model loading. Retained views
        // outlive a session switch, so Drop on the view alone is insufficient.
        let pump = cx.spawn_in(window, async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_millis(66))
                .await;
            let keep = this.update_in(cx, |this, window, cx| {
                if !this.dictation.focus.is_rendered(window)
                    || !window.is_visible()
                    || !this.draft_still_current(cx)
                {
                    this.dictation.reset();
                    cx.notify();
                    return false;
                }
                loop {
                    let event = match events.try_recv() {
                        Ok(event) => event,
                        Err(async_channel::TryRecvError::Empty) => break,
                        Err(async_channel::TryRecvError::Closed) => {
                            Event::Error("Dictation stopped unexpectedly. Try again.".into())
                        }
                    };
                    // Model discovery is terminal. Keep the prompt until dismissed,
                    // even though the worker closes its event channel.
                    let prompt = matches!(event, Event::NeedsDownload);
                    this.on_speech(event, window, cx);
                    if prompt {
                        return false;
                    }
                    if !this.dictation.active() {
                        return false;
                    }
                }
                true
            });
            match keep {
                Ok(true) => {}
                Ok(false) => break,
                Err(_) => {
                    // A window can close while another owner retains the view.
                    let _ = this.update(cx, |this, _| this.dictation.reset());
                    break;
                }
            }
        });
        self.dictation.worker = Some((worker, pump));
    }

    fn draft_still_current(&self, cx: &Context<Self>) -> bool {
        self.dictation.capture.as_ref().is_some_and(|run| {
            self.can_dictate(cx)
                && run.draft.scope == composer_scope(&self.session.read(cx).state)
                && run.draft.destination == self.attachment_destination(cx)
                && run.draft.text == self.input.read(cx).value().as_ref()
        })
    }

    pub(super) fn cancel_dictation(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dictation.reset();
        self.input.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    fn on_speech(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        let Some(run) = self.dictation.capture.as_mut() else {
            return;
        };
        match event {
            Event::NeedsDownload => run.phase = Phase::NeedsDownload,
            Event::Preparing => run.phase = Phase::Preparing,
            Event::Authorizing => run.phase = Phase::Authorizing,
            Event::Listening => run.phase = Phase::Listening(Instant::now()),
            Event::Level(level) => {
                run.levels.rotate_left(1);
                run.levels[LEVEL_COUNT - 1] = level;
            }
            Event::Partial(text) => {
                run.partial = text;
                if run.draft.selection.end == run.draft.text.len() {
                    run.scroll.scroll_to_bottom();
                }
            }
            Event::Error(error) => {
                self.cancel_dictation(window, cx);
                self.dictation.error = Some(error);
            }
            Event::Final(text) => {
                if !self.draft_still_current(cx) {
                    self.dictation.reset();
                } else if text.trim().is_empty() {
                    self.cancel_dictation(window, cx);
                    self.dictation.error = Some("No speech detected. Draft unchanged.".into());
                } else {
                    let Some(capture) = self.dictation.capture.take() else {
                        return;
                    };
                    let insertion = capture.draft.insertion(&text);
                    self.cancel_dictation(window, cx);
                    // A targeted edit preserves decorations on unrelated picked references.
                    let draft = self.input.update(cx, |input, cx| {
                        input.set_selected_range(capture.draft.selection, cx);
                        input.replace_as_edit(insertion, window, cx);
                        input.value().to_string()
                    });
                    // InputEvent::Change persists the accepted text like a typed edit.
                    self.dictation.accepted = Some(draft);
                }
            }
        }
        cx.notify();
    }

    fn open_dictation_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.draft_still_current(cx) {
            // Dispatch captures the focused node in the current frame. The
            // input is mounted again only after the prompt is dismissed.
            self.dictation.focus.focus(window, cx);
            window.dispatch_action(Box::new(crate::views::shell::OpenDictationSettings), cx);
        }
        self.cancel_dictation(window, cx);
    }

    pub(super) fn dictation_status(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let undo = self.dictation.accepted.is_some() && self.can_dictate(cx);
        let label = if let Some(run) = self.dictation.capture.as_ref() {
            match run.phase {
                Phase::Preparing => "Preparing dictation…",
                Phase::NeedsDownload => "Choose a language and download its model to dictate.",
                Phase::Authorizing => "Opening microphone… Allow access if prompted.",
                Phase::Listening(_) => "Listening · Press Esc to cancel",
                Phase::Finishing => "Finishing…",
            }
        } else if undo {
            "Added to draft"
        } else {
            self.dictation.error.as_deref()?
        };
        Some(
            div()
                .id("dictation-status")
                .debug_selector(|| "dictation-status".into())
                .px(rpx(SPACE_2XL))
                .flex()
                .items_center()
                .gap(rpx(SPACE_LG))
                .text_size(rpx(TEXT_SMALL))
                .text_color(if self.dictation.error.is_some() {
                    c::STATUS_ERROR()
                } else {
                    c::FG_DIM()
                })
                .child(div().min_w_0().flex_1().child(label.to_owned()))
                .when(
                    self.dictation
                        .capture
                        .as_ref()
                        .is_some_and(|run| matches!(run.phase, Phase::NeedsDownload)),
                    |row| {
                        row.child(
                            crate::views::components::notice_action(
                                "dictation-decline",
                                "Cancel",
                                false,
                                window,
                                cx,
                            )
                            .on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.cancel_dictation(window, cx)
                                }),
                            ),
                        )
                        .child(
                            crate::views::components::notice_action(
                                "dictation-settings",
                                "Open Settings",
                                true,
                                window,
                                cx,
                            )
                            .on_click(cx.listener(
                                |this, _, window, cx| this.open_dictation_settings(window, cx),
                            )),
                        )
                    },
                )
                .when(undo, |row| {
                    row.child(
                        crate::views::components::notice_action(
                            "dictation-undo",
                            "Undo",
                            false,
                            window,
                            cx,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            if this.dictation.accepted.take().as_deref()
                                == Some(this.input.read(cx).value().as_ref())
                            {
                                let input = this.input.focus_handle(cx);
                                input.focus(window, cx);
                                input.dispatch_action(&gpui_component::input::Undo, window, cx);
                            }
                            cx.notify();
                        })),
                    )
                }),
        )
    }

    pub(super) fn dictation_controls(
        &self,
        toolbar: super::composer_rail::Toolbar,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let capture = self.dictation.capture.as_ref();
        let disabled = capture.map_or_else(
            || !self.can_dictate(cx),
            |run| !matches!(run.phase, Phase::Listening(_)),
        );
        let prompting = capture.is_some_and(|run| matches!(run.phase, Phase::NeedsDownload));
        let (label, icon) = if prompting {
            ("Start dictation", "mic")
        } else if capture.is_some() {
            ("Finish dictation", "check")
        } else if self.dictation.error.is_some() {
            ("Retry dictation", "mic-off")
        } else {
            ("Start dictation", "mic")
        };
        div()
            .flex()
            .items_center()
            .flex_shrink_0()
            .gap(rpx(toolbar.gap()))
            .when_some(capture.filter(|_| !prompting), |row, run| {
                let started = match run.phase {
                    Phase::Listening(started) => Some(started),
                    _ => None,
                };
                row.when_some(started, |row, started| {
                    let seconds = started.elapsed().as_secs();
                    row.when(toolbar.width > 260., |row| {
                        row.border_l_1().border_color(c::BORDER()).pl(rpx(
                            if toolbar.width <= 430. {
                                toolbar.gap()
                            } else {
                                SPACE_XL
                            },
                        ))
                    })
                    .child(div().size(rpx(DOT_SM)).rounded_full().bg(c::STATUS_ERROR()))
                    .child(
                        div()
                            .text_size(rpx(TEXT_SMALL))
                            .text_color(c::FG())
                            .child(format!("{}:{:02}", seconds / 60, seconds % 60)),
                    )
                    .when(
                        toolbar.width > SHOW_METER_AT && !cx.reduce_motion(),
                        |row| {
                            let count = if toolbar.width <= 430. {
                                7
                            } else if toolbar.width <= 522. {
                                9
                            } else {
                                LEVEL_COUNT
                            };
                            row.child(div().flex().items_center().gap(rpx(SPACE_XS)).children(
                                run.levels[LEVEL_COUNT - count..].iter().map(|&level| {
                                    div()
                                        .w(rpx(SPACE_XS))
                                        .h(rpx(SPACE_XS + level * ICON_MD))
                                        .rounded_full()
                                        .bg(c::STATUS_ERROR())
                                }),
                            ))
                        },
                    )
                })
                .child(
                    composer_icon(
                        "dictation-cancel",
                        "Cancel dictation",
                        "close",
                        false,
                        false,
                    )
                    .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                        if action_key(event) {
                            this.cancel_dictation(window, cx);
                            cx.stop_propagation();
                        }
                    }))
                    .on_click(cx.listener(|this, _, window, cx| this.cancel_dictation(window, cx))),
                )
            })
            .child(
                composer_icon(
                    "dictation-mic",
                    label,
                    icon,
                    disabled,
                    capture.is_some() && !prompting,
                )
                .track_focus(&self.dictation.focus)
                .when(capture.is_some() && !prompting, |button| {
                    button.bg(c::STATUS_INFO())
                })
                .on_key_down(
                    cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                        if action_key(event) {
                            if !disabled {
                                this.toggle_dictation(window, cx);
                            }
                            cx.stop_propagation();
                        }
                    }),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    if !disabled {
                        this.toggle_dictation(window, cx);
                    }
                })),
            )
    }
}

#[cfg(test)]
mod tests;
