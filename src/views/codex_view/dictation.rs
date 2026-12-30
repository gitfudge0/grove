//! Dictation belongs to the initiating composer. Provisional text is display-only.
use super::{action_key, c, codex, composer_icon, composer_scope, rpx, CodexView};
use crate::speech::{Event, Recording};
use crate::views::{
    components,
    shell::machines::fleet,
    status::{self, StatusKind},
    tokens::*,
};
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
    notice: Option<(StatusKind, String)>,
}

impl Dictation {
    pub(super) fn new(cx: &mut App) -> Self {
        Self {
            focus: cx.focus_handle(),
            capture: None,
            worker: None,
            notice: None,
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
        self.notice = None;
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
            ..Default::default()
        };
        Some(
            div()
                .id("dictation-preview")
                .debug_selector(|| "dictation-preview".into())
                .w_full()
                // Align the first line with the editable multiline input.
                .pt(rpx(SPACE_SM))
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
                self.dictation.notice = Some((StatusKind::Failed, error));
            }
            Event::Final(text) => {
                if !self.draft_still_current(cx) {
                    self.dictation.reset();
                } else if text.trim().is_empty() {
                    self.cancel_dictation(window, cx);
                    self.dictation.notice = Some((
                        StatusKind::Warning,
                        "No speech detected. Try speaking closer to the microphone.".into(),
                    ));
                } else {
                    let Some(capture) = self.dictation.capture.take() else {
                        return;
                    };
                    let insertion = capture.draft.insertion(&text);
                    self.cancel_dictation(window, cx);
                    // A targeted edit preserves decorations on unrelated picked references.
                    self.input.update(cx, |input, cx| {
                        input.set_selected_range(capture.draft.selection, cx);
                        input.replace_as_edit(insertion, window, cx);
                    });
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
        let setup = self
            .dictation
            .capture
            .as_ref()
            .is_some_and(|run| matches!(run.phase, Phase::NeedsDownload));
        let (kind, label) = if setup {
            (StatusKind::Warning, "Download a language model to dictate.")
        } else {
            let (kind, message) = self.dictation.notice.as_ref()?;
            (*kind, message.as_str())
        };
        let stacked = setup && self.composer_toolbar_width <= 520.;
        Some(
            div()
                .id("dictation-status")
                .debug_selector(|| "dictation-status".into())
                .px(rpx(SPACE_XL))
                .flex()
                .items_center()
                .when(stacked, |row| row.flex_col().items_start())
                .gap(rpx(SPACE_MD))
                .text_size(rpx(TEXT_BODY))
                .child(
                    status::label("dictation-notice", kind, label.to_owned(), ICON_LG, cx)
                        .when(!stacked, |label| label.flex_1()),
                )
                .when(setup, |row| {
                    let action = |id: &'static str, label: &'static str, color| {
                        components::dense_action_with_colors(
                            id,
                            label,
                            c::BG().opacity(0.),
                            color,
                            c::BG_HOVER(),
                            window,
                            cx,
                        )
                        .px(rpx(SPACE_MD))
                    };
                    row.child(
                        div()
                            .flex()
                            .flex_shrink_0()
                            .child(action("dictation-decline", "Cancel", c::FG_DIM()).on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.cancel_dictation(window, cx)
                                }),
                            ))
                            .child(
                                action("dictation-settings", "Open Settings", c::STATUS_INFO())
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_dictation_settings(window, cx)
                                    })),
                            ),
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
        let busy = match capture.map(|run| run.phase) {
            Some(Phase::Preparing) => Some("Preparing dictation"),
            Some(Phase::Authorizing) => Some("Opening microphone"),
            Some(Phase::Finishing) => Some("Finishing dictation"),
            _ => None,
        };
        let listening = self.dictation.listening();
        let (label, icon) = if listening {
            ("Finish dictation", "check")
        } else if self.dictation.notice.is_some() {
            ("Retry dictation", "mic-off")
        } else {
            ("Start dictation", "composer-mic")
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
            .child(if let Some(label) = busy {
                div()
                    .id("dictation-busy")
                    .aria_label(label)
                    .track_focus(&self.dictation.focus)
                    .size(rpx(CHROME_CONTROL_H))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(status::mark(
                        "dictation-progress",
                        StatusKind::Working,
                        ICON_LG,
                        cx,
                    ))
            } else {
                composer_icon("dictation-mic", label, icon, disabled, listening)
                    .track_focus(&self.dictation.focus)
                    .when(listening, |button| button.bg(c::STATUS_INFO()))
                    .on_key_down(cx.listener(
                        move |this, event: &gpui::KeyDownEvent, window, cx| {
                            if action_key(event) {
                                if !disabled {
                                    this.toggle_dictation(window, cx);
                                }
                                cx.stop_propagation();
                            }
                        },
                    ))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if !disabled {
                            this.toggle_dictation(window, cx);
                        }
                    }))
            })
    }
}

#[cfg(test)]
mod tests;
