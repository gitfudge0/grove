//! Composer panels, draft editor, attachments, submission actions, and layout.

use super::{
    action_key, active_turn_redirect_available, attachment_preview, c, codex,
    collapsed_draft_preview, composer_icon, composer_placeholder, composer_tray,
    composer_tray_inset, context_meter, form_action, rpx, Action, Cell, CodexView, ComposerMenu,
    ComposerPlacement, Disableable, Input, Rc, StatusKind, APPROVAL_TRAY_VIEWPORT_SHARE,
    CHAT_MAX_W, COMPOSER_MIN_H, DASHBOARD_COMPOSER_MIN_H, NEXT_REPLY_POSITION_W,
    QUESTION_PANEL_MAX_H, STEER_DESCRIPTION,
};
use crate::views::tokens::{
    CHROME_CONTROL_H, ICON_MD, ICON_SM, MOTION_BASE_MS, OPACITY_DISABLED, RADIUS_GROUP,
    RADIUS_PANEL, SPACE_2XL, SPACE_3XL, SPACE_LG, SPACE_MD, SPACE_SM, TEXT_MICRO, TEXT_SMALL,
};
use gpui::prelude::{
    FluentBuilder, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled,
};
use gpui::AnimationExt as _;
use gpui::{div, Context, Window};

const SINGLE_COMMAND_APPROVAL_VIEWPORT_SHARE: f32 = 0.60;

pub(super) struct ComposerFrame {
    pub(super) placement: ComposerPlacement,
    pub(super) input_locked: bool,
    pub(super) glow_bounds: Rc<Cell<gpui::Bounds<gpui::Pixels>>>,
}

impl CodexView {
    pub(super) fn composer_input_locked(&self, state: &codex::Snapshot) -> bool {
        self.dashboard_pending
            || self.submitted.is_some()
            || self.edit_request_pending
            || self.edit_confirmation.is_some()
            || state.saved.pending_edit.is_some()
            || self
                .queue_editor
                .as_ref()
                .is_some_and(|editor| !editor.loaded || editor.saving)
    }

    pub(super) fn render_composer_rail(
        &mut self,
        state: &codex::Snapshot,
        frame: &ComposerFrame,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let ComposerPlacement {
            content_inset,
            has_minimap,
            focused_launch,
        } = frame.placement;
        let composer_disabled = frame.input_locked;
        let measured_glow_bounds = frame.glow_bounds.clone();
        let provider = state.saved.provider.label();
        let launching = self.remote_target.as_ref().is_some_and(|t| t.session == 0);
        let busy = state.status.busy();
        let stopping = busy && self.interrupt_requested_for_turn.is_some();
        let session_notice = self.session_notice(false, state, window, cx);
        let (notice_above, notice_below) = if self.dashboard_tray.is_some() {
            (None, session_notice)
        } else {
            (session_notice, None)
        };
        let controls_attached = notice_above.is_some();
        let has_questions = !state.questions.is_empty();
        let has_controls =
            has_questions || !state.approvals.is_empty() || !state.elicitations.is_empty();
        let status_attached = controls_attached || has_controls;
        let session_review = if state.plan_ready() {
            None
        } else {
            self.session_review(status_attached, state, window, cx)
        };
        let has_review = session_review.is_some();
        let lower_attached = status_attached || has_review;
        let command_approvals = !state.approvals.is_empty()
            && state
                .approvals
                .iter()
                .all(|request| grove_core::controls::approval_command(request).is_some());
        let controls_viewport_share = if !has_questions
            && command_approvals
            && state.approvals.len() == 1
            && state.elicitations.is_empty()
        {
            SINGLE_COMMAND_APPROVAL_VIEWPORT_SHARE
        } else {
            APPROVAL_TRAY_VIEWPORT_SHARE
        };
        let mut agent_controls = if has_controls {
            const QUESTION_FORM_MAX_H: f32 = 450.;
            const QUESTION_LIST_MAX_H: f32 = 620.;
            let inset = composer_tray_inset(window);
            let pane_width = f32::from(self.transcript_bounds.get().size.width)
                / (f32::from(window.rem_size()) / crate::zoom::REM_BASE);
            let gutter = if has_minimap { CHROME_CONTROL_H } else { 0. };
            let width =
                (pane_width - gutter - 2. * content_inset).clamp(0., CHAT_MAX_W) - 2. * inset;
            let cap = if !has_questions {
                QUESTION_PANEL_MAX_H
            } else if width <= super::question_cards::QUESTION_NARROW_WIDTH {
                QUESTION_LIST_MAX_H
            } else {
                QUESTION_FORM_MAX_H
            };
            let height = rpx(cap)
                .to_pixels(window.rem_size())
                .min(window.viewport_size().height * controls_viewport_share);
            let questions = (0..state.questions.len())
                .map(|index| self.question_group(state, index, width, height, window, cx))
                .collect::<Vec<_>>();
            Some(
                div()
                    .id("agent-controls")
                    .debug_selector(|| "agent-controls".into())
                    .min_w_0()
                    .min_h_0()
                    .max_h(height)
                    .overflow_y_scroll()
                    .track_scroll(&self.agent_controls_scroll)
                    .anchor_scroll(Some(self.agent_controls_anchor.clone()))
                    .flex()
                    .flex_col()
                    .gap(rpx(SPACE_LG))
                    .mx(rpx(inset))
                    .children(questions)
                    .when(command_approvals, |tray| {
                        tray.child(self.approval_panel(state, window, cx))
                    })
                    .when(!state.approvals.is_empty() && !command_approvals, |tray| {
                        tray.child(
                            composer_tray(window)
                                .rounded_none()
                                .mx_0()
                                .mb_0()
                                .pb(rpx(SPACE_LG))
                                .when(!controls_attached, |panel| {
                                    panel.rounded_t(rpx(RADIUS_PANEL))
                                })
                                .child(self.status_card_header(
                                    "approval-status-disclosure",
                                    "Approval needed",
                                    StatusKind::NeedsInput,
                                    cx,
                                ))
                                .when(
                                    !self.expanded.contains("approval-status-disclosure"),
                                    |panel| panel.child(self.approval_panel(state, window, cx)),
                                ),
                        )
                    })
                    .when(!state.elicitations.is_empty(), |tray| {
                        tray.child(
                            composer_tray(window)
                                .rounded_none()
                                .mx_0()
                                .mb_0()
                                .pb(rpx(SPACE_LG))
                                .rounded_none()
                                .when(!controls_attached && state.approvals.is_empty(), |panel| {
                                    panel.rounded_t(rpx(RADIUS_PANEL))
                                })
                                .child(self.status_card_header(
                                    "elicitation-status-disclosure",
                                    "Input needed",
                                    StatusKind::NeedsInput,
                                    cx,
                                ))
                                .when(
                                    !self.expanded.contains("elicitation-status-disclosure"),
                                    |panel| panel.child(self.elicitation_panel(state, window, cx)),
                                ),
                        )
                    }),
            )
        } else {
            None
        };
        // Keep pending questions flush with the writing surface even when
        // queued messages or suggestions appear above it.
        let question_tray = if has_questions {
            agent_controls.take()
        } else {
            None
        };
        let preparing_images = self.pending_image_pastes > 0 && self.dashboard_tray.is_none();
        let queued = self.queue_tray(
            lower_attached
                || !state.saved.rewind_drafts.is_empty()
                || (!self.composer_collapsed && self.suggestion_choices(state, cx).is_some()),
            state,
            window,
            cx,
        );
        let mut attachments = div()
            .id("codex-attachments")
            .debug_selector(|| "codex-attachments".into())
            .flex_shrink_0()
            .flex()
            .flex_wrap()
            .gap(rpx(SPACE_LG));
        if preparing_images {
            attachments = attachments.child(
                div()
                    .text_size(rpx(TEXT_SMALL))
                    .text_color(c::FG_DIM())
                    .child("Preparing images…"),
            );
        }
        for (index, preview) in self.previews.iter().enumerate() {
            if let Some(image) = preview.clone() {
                attachments = attachments.child(
                    attachment_preview(image)
                        .id(("codex-image", index))
                        .debug_selector(move || format!("codex-image-{index}"))
                        .group("codex-image")
                        .child(
                            (if self.dashboard_pending {
                                super::super::components::disabled_header_control(
                                    "codex-remove-image",
                                    "Remove attached image",
                                )
                            } else {
                                super::super::components::header_control(
                                    "codex-remove-image",
                                    "Remove attached image",
                                )
                            })
                            .tab_index(if self.dashboard_pending { -1 } else { 0 })
                            .tab_stop(!self.dashboard_pending)
                            .on_key_down(cx.listener(
                                move |this, event: &gpui::KeyDownEvent, window, cx| {
                                    if matches!(event.keystroke.key.as_str(), "enter" | "space")
                                        && this.submitted.is_none()
                                        && !event.is_held
                                    {
                                        this.remove_image(index, window, cx);
                                        cx.stop_propagation();
                                    }
                                },
                            ))
                            .absolute()
                            .top_0()
                            .right_0()
                            .size(rpx(CHROME_CONTROL_H))
                            .p_0()
                            .bg(c::SURFACE_RAISED())
                            .opacity(if self.dashboard_pending {
                                OPACITY_DISABLED
                            } else {
                                0.0
                            })
                            .when(!self.dashboard_pending, |control| {
                                control
                                    .group_hover("codex-image", |style| style.opacity(1.0))
                                    .focus_visible(|style| style.opacity(1.0))
                            })
                            .child(crate::icons::icon("close", ICON_MD, c::FG_DIM()))
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    if this.submitted.is_some() {
                                        return;
                                    }
                                    this.remove_image(index, window, cx);
                                },
                            )),
                        ),
                );
            }
        }
        for (index, path) in self.remote_files.iter().enumerate() {
            let folder = path
                .as_os_str()
                .to_string_lossy()
                .ends_with(std::path::MAIN_SEPARATOR);
            let mut name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            if folder {
                name.push('/');
            }
            attachments = attachments.child(
                div()
                    .id(("remote-attachment", index))
                    .flex()
                    .items_center()
                    .min_w_0()
                    .max_w_full()
                    .rounded(rpx(RADIUS_GROUP))
                    .bg(c::BG_HOVER())
                    .px(rpx(SPACE_SM))
                    .gap(rpx(SPACE_SM))
                    .child(crate::icons::icon(
                        if folder { "folder" } else { "file" },
                        ICON_SM,
                        c::FG_DIM(),
                    ))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(rpx(TEXT_SMALL))
                            .child(name),
                    )
                    .child(
                        super::super::components::header_control(
                            "remove-remote-file",
                            "Remove attached file",
                        )
                        .child(crate::icons::icon("close", ICON_SM, c::FG_DIM()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if index < this.remote_files.len() {
                                this.remote_files.remove(index);
                                cx.notify();
                            }
                        }))
                        .on_key_down(cx.listener(
                            move |this, event: &gpui::KeyDownEvent, _, cx| {
                                if action_key(event) && index < this.remote_files.len() {
                                    this.remote_files.remove(index);
                                    cx.stop_propagation();
                                    cx.notify();
                                }
                            },
                        )),
                    ),
            );
        }
        if !state.status.busy()
            || self.interrupt_requested_for_turn != state.turn_id
            || state.error.is_some()
        {
            self.interrupt_requested_for_turn = None;
        }
        let native_invocation =
            grove_core::describe_skill::is_invocation(self.input.read(cx).value().as_ref())
                || grove_core::review_skill::is_invocation(self.input.read(cx).value().as_ref());
        let remote =
            self.dashboard_tray.is_some() && crate::views::shell::machines::fleet::remote(cx);
        let dashboard_catalog_blocked = if remote {
            crate::views::shell::machines::fleet::fleet(cx).is_none_or(|f| f.read(cx).blocked(cx))
        } else {
            self.dashboard_tray.is_some() && !native_invocation && {
                let session = self.session.read(cx);
                session.catalog_loading || session.catalog_error.is_some()
            }
        };
        let uploading = self.sending_attachments(cx);
        let panel = self.remote.as_ref().and_then(gpui::WeakEntity::upgrade);
        let conversation = panel
            .as_ref()
            .zip(self.remote_target.as_ref())
            .map(|(panel, target)| (panel.read(cx), target))
            .filter(|(panel, target)| panel.matches_session(target))
            .map(|(panel, _)| panel);
        let pending_prompt = conversation.and_then(|p| p.pending_prompt());
        let sending = pending_prompt.is_some();
        let pending = conversation
            .and_then(super::super::shell::machines::Machines::conversation_pending_label);
        let previewing_draft = pending_prompt == Some(self.input.read(cx).value().as_ref())
            && matches!(
                self.remote_submission,
                Some(
                    grove_core::codex::SubmissionMode::Send
                        | grove_core::codex::SubmissionMode::Steer
                )
            );
        let recovery = (!self.recovered_home_drafts.is_empty()).then(|| {
            form_action(
                "restore-home-draft",
                "Restore unsent draft",
                false,
                window,
                cx,
            )
            .icon(
                gpui_component::Icon::default()
                    .path("icons/restore.svg")
                    .size(rpx(ICON_SM)),
            )
            .disabled(self.has_unsent_input(cx))
            .on_click(cx.listener(|this, _, window, cx| {
                if !this.has_unsent_input(cx) {
                    if let Some(draft) = this.recovered_home_drafts.pop() {
                        this.recover_home_draft(&draft, window, cx);
                    }
                }
            }))
        });
        let transfer = pending
            .map(|label| {
                composer_tray(window)
                    .id("remote-action-progress")
                    .debug_selector(|| "remote-action-progress".into())
                    .role(gpui::Role::Status)
                    .text_size(rpx(TEXT_SMALL))
                    .child(
                        crate::views::status::label(
                            "remote-action-progress-mark",
                            StatusKind::Working,
                            label,
                            ICON_SM,
                            cx,
                        )
                        .pb(rpx(SPACE_LG)),
                    )
                    .into_any_element()
            })
            .or_else(|| {
                let error = self.remote_failure.clone()?;
                Some(
                    composer_tray(window)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(rpx(SPACE_MD))
                                .pb(rpx(SPACE_LG))
                                .text_size(rpx(TEXT_SMALL))
                                .child(
                                    crate::views::status::label(
                                        "remote-transfer-error",
                                        StatusKind::Warning,
                                        error,
                                        ICON_SM,
                                        cx,
                                    )
                                    .min_w_0()
                                    .flex_1(),
                                )
                                .when(self.can_retry_remote(cx), |line| {
                                    line.child(
                                        form_action("remote-retry", "Retry", false, window, cx)
                                            .icon(
                                                gpui_component::Icon::default()
                                                    .path("icons/refresh.svg")
                                                    .size(rpx(ICON_SM)),
                                            )
                                            .on_click(cx.listener(|this, _, w, cx| {
                                                this.retry_remote(w, cx);
                                            })),
                                    )
                                })
                                .child(
                                    super::super::components::header_control(
                                        "remote-dismiss",
                                        "Dismiss transfer error",
                                    )
                                    .child(crate::icons::icon("close", ICON_SM, c::FG_DIM()))
                                    .on_click(cx.listener(
                                        |this, _, _, cx| {
                                            this.remote_failure = None;
                                            this.remote_rejected = None;
                                            cx.notify();
                                        },
                                    )),
                                ),
                        )
                        .into_any_element(),
                )
            });
        let draft_disabled = uploading
            || sending
            || (self.remote.is_some() && conversation.is_none())
            || dashboard_catalog_blocked
            || self.edit_confirmation.is_some()
            || self.edit_request_pending
            || state.saved.pending_edit.is_some()
            || state.status == codex::Status::Disconnected
            || (state.status == codex::Status::Starting
                && state.saved.provider != codex::Provider::Claude)
            || self.submitted.is_some()
            || self.pending_image_pastes > 0
            || self.pending_attachment_picker
            || stopping
            || (self.input.read(cx).value().trim().is_empty()
                && self.images.is_empty()
                && self.remote_files.is_empty()
                && self.reference.is_none());
        let steer_available = active_turn_redirect_available(state);
        let editing = self
            .queue_editor
            .as_ref()
            .is_some_and(|editor| editor.loaded);
        let primary_disabled = if editing {
            self.queue_editor
                .as_ref()
                .is_some_and(|editor| editor.saving)
                || (self.input.read(cx).value().trim().is_empty()
                    && self.images.is_empty()
                    && self
                        .queue_editor
                        .as_ref()
                        .is_none_or(|editor| editor.reference.is_none()))
        } else {
            draft_disabled
        };
        let primary_label = if editing {
            "Save queued message · Enter · Shift+Enter for a new line"
        } else if busy {
            "Queue · Enter · Send after the current turn finishes · Shift+Enter for a new line"
        } else {
            "Send · Enter · Start a new turn · Shift+Enter for a new line"
        };
        // An absent menu must not leave an empty flex child and an extra rail gap.
        let rewind_drafts = (!state.saved.rewind_drafts.is_empty()).then(|| {
            div()
                .id("codex-saved-rewind-drafts")
                .debug_selector(|| "codex-saved-rewind-drafts".into())
                .w_full()
                .flex()
                .flex_col()
                .gap(rpx(SPACE_MD))
                .children(state.saved.rewind_drafts.iter().map(|draft| {
                    let id = draft.id.clone();
                    let disabled = self.edit_request_pending
                        || self.pending_image_pastes > 0
                        || self.pending_attachment_picker
                        || state.saved.pending_edit.is_some()
                        || state.status.busy()
                        || self.queue_editor.is_some()
                        || self.submitted.is_some();
                    div()
                        .id(gpui::SharedString::from(format!(
                            "saved-rewind-{}",
                            draft.id
                        )))
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(rpx(SPACE_LG))
                        .p(rpx(SPACE_LG))
                        .rounded(rpx(RADIUS_GROUP))
                        .border_1()
                        .border_color(c::BORDER_SOFT())
                        .bg(c::BG_RAIL())
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(div().text_size(rpx(TEXT_SMALL)).child("Saved draft"))
                                .child(
                                    div()
                                        .text_size(rpx(TEXT_SMALL))
                                        .text_color(c::FG_DIM())
                                        .truncate()
                                        .child(if draft.text.is_empty() {
                                            "Attachments or referenced selection".into()
                                        } else {
                                            draft.text.clone()
                                        }),
                                ),
                        )
                        .child(
                            form_action(
                                format!("restore-rewind-{}", draft.id),
                                "Restore draft",
                                false,
                                window,
                                cx,
                            )
                            .icon(
                                gpui_component::Icon::default()
                                    .path("icons/restore.svg")
                                    .size(rpx(ICON_SM)),
                            )
                            .disabled(disabled)
                            .debug_selector(|| "codex-restore-rewind-draft".into())
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    if disabled
                                        || this.edit_request_pending
                                        || this.pending_image_pastes > 0
                                        || this.pending_attachment_picker
                                    {
                                        return;
                                    }
                                    this.dismiss_next_reply(cx);
                                    if this.remote.is_some() {
                                        let draft = this
                                            .session
                                            .read(cx)
                                            .state
                                            .saved
                                            .rewind_drafts
                                            .iter()
                                            .find(|d| d.id == id)
                                            .cloned();
                                        if let Some(draft) = draft {
                                            this.apply_remote_rewind(draft, window, cx);
                                        }
                                        return;
                                    }
                                    this.sync_composer_before_rewind(cx);
                                    this.edit_request_pending = true;
                                    this.rewind_attempt =
                                        Some(this.session.read(cx).state.rewind_attempts);
                                    this.session.update(cx, |session, cx| {
                                        session.state.clear_error();
                                        session.send(
                                            Action::RestoreRewindDraft { id: id.clone() },
                                            cx,
                                        );
                                    });
                                },
                            )),
                        )
                }))
        });
        let mut choices =
            (!self.composer_collapsed && self.suggestion_choices(state, cx).is_some()).then(|| {
                self.composer_choices(
                    lower_attached || !state.saved.rewind_drafts.is_empty(),
                    state,
                    window,
                    cx,
                )
            });
        // Keep transient Home suggestions out of the centered column's height.
        let home_choices = if self.dashboard_tray.is_some() {
            choices.take().map(|menu| {
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(gpui::relative(1.0))
                    .flex()
                    .flex_col()
                    .child(menu)
            })
        } else {
            None
        };
        let collapsed = self.composer_collapsed;
        let replies = if !collapsed && !previewing_draft {
            self.reply_attachments(window, cx)
        } else {
            None
        };
        let composer_min_h = if self.dashboard_tray.is_some() {
            DASHBOARD_COMPOSER_MIN_H
        } else {
            COMPOSER_MIN_H
        };
        let target = self.composer_body_target.clone();
        let expanded_height = self.composer_expanded_height.clone();
        if self.composer_transition_from.is_some() {
            target.set(if collapsed {
                rpx(CHROME_CONTROL_H).to_pixels(window.rem_size())
            } else {
                expanded_height
                    .get()
                    .max(rpx(composer_min_h).to_pixels(window.rem_size()))
            });
        }
        let owner = cx.entity().downgrade();
        let body_height = self.composer_body_height.clone();
        let height_owner = cx.entity().downgrade();
        let body = div()
            .relative()
            .w_full()
            .min_h_0()
            .flex_shrink_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(
                gpui::canvas(
                    move |bounds, _, cx| {
                        let changed = body_height.replace(bounds.size.height) != bounds.size.height;
                        let _ = height_owner.update(cx, |this, cx| {
                            if changed && this.composer_pin_bottom {
                                this.smooth_follow = true;
                                cx.notify();
                            }
                            if this.composer_motion_finished.get() {
                                this.composer_pin_bottom = false;
                            }
                        });
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(
                div()
                    .relative()
                    .w_full()
                    .flex_shrink_0()
                    .flex()
                    .flex_col()
                    .gap(rpx(SPACE_LG))
                    .child(
                        gpui::canvas(
                            move |bounds, _, cx| {
                                let changed =
                                    target.replace(bounds.size.height) != bounds.size.height;
                                if !collapsed {
                                    expanded_height.set(bounds.size.height);
                                }
                                if changed {
                                    let _ = owner.update(cx, |_, cx| cx.notify());
                                }
                            },
                            |_, (), _, _| {},
                        )
                        .absolute()
                        .size_full(),
                    )
                    .when(
                        !collapsed
                            && !previewing_draft
                            && (preparing_images
                                || !self.images.is_empty()
                                || !self.remote_files.is_empty()),
                        |body| body.child(attachments.mb(rpx(SPACE_LG))),
                    )
                    .children(replies)
                    .child(
                        div()
                            .id("codex-composer-input")
                            .debug_selector(|| "codex-composer-input".into())
                            .relative()
                            .min_h(rpx(if self.composer_collapsed {
                                CHROME_CONTROL_H
                            } else {
                                composer_min_h
                            }))
                            .capture_any_mouse_down(cx.listener(
                                |this, _: &gpui::MouseDownEvent, window, cx| {
                                    crate::platform::inline_html::NativeDocument::focus_host(
                                        window,
                                    );
                                    this.set_composer_collapsed(false, cx);
                                },
                            ))
                            .child(
                                Input::new(&self.input)
                                    .min_h(rpx(if self.composer_collapsed {
                                        CHROME_CONTROL_H
                                    } else {
                                        composer_min_h
                                    }))
                                    .when(!self.pending_attachment_picker, |input| {
                                        input.file_drop_overlay(
                                            crate::views::components::file_drop_overlay(),
                                        )
                                    })
                                    .disabled(composer_disabled || previewing_draft)
                                    .when(previewing_draft, |input| input.opacity(0.))
                                    .aria_label(format!("Message {provider}"))
                                    .appearance(false)
                                    .bordered(false)
                                    .focus_bordered(false)
                                    .text_color(c::FG())
                                    .p_0(),
                            )
                            .when(
                                !previewing_draft && self.next_reply_text(window, cx).is_some(),
                                |field| {
                                    let (position, count) =
                                        self.next_reply.position().unwrap_or((0, 0));
                                    field.child(
                                        div()
                                            .id("next-reply-hint")
                                            .debug_selector(|| "next-reply-hint".into())
                                            .flex()
                                            .items_center()
                                            .flex_wrap()
                                            .gap(rpx(SPACE_LG))
                                            .text_size(rpx(TEXT_MICRO))
                                            .text_color(c::FG_DIM())
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap(rpx(SPACE_SM))
                                                    .child(self.next_reply_navigation(true, cx))
                                                    .child(
                                                        div()
                                                            .id("next-reply-position")
                                                            .role(gpui::Role::Status)
                                                            .w(rpx(NEXT_REPLY_POSITION_W))
                                                            .text_center()
                                                            .child(format!("{position} / {count}")),
                                                    )
                                                    .child(self.next_reply_navigation(false, cx)),
                                            )
                                            .child("Tab to use · ← / → to switch · Esc to dismiss"),
                                    )
                                },
                            )
                            .when(!previewing_draft && self.composer_collapsed, |field| {
                                field.child(
                                    div()
                                        .id("codex-composer-preview")
                                        .debug_selector(|| "codex-composer-preview".into())
                                        .role(gpui::Role::Button)
                                        .cursor_pointer()
                                        .aria_label("Expand message input")
                                        .absolute()
                                        .inset_0()
                                        .flex()
                                        .items_center()
                                        .bg(c::BG_RAIL())
                                        .child(
                                            div()
                                                .w_full()
                                                .min_w_0()
                                                .truncate()
                                                .text_color(
                                                    if self.input.read(cx).value().is_empty() {
                                                        c::FG_DIM()
                                                    } else {
                                                        c::FG()
                                                    },
                                                )
                                                .child(if self.input.read(cx).value().is_empty() {
                                                    composer_placeholder(state.saved.provider)
                                                        .to_owned()
                                                } else {
                                                    collapsed_draft_preview(
                                                        &self.input.read(cx).value(),
                                                    )
                                                }),
                                        ),
                                )
                            }),
                    ),
            );
        let body = if let Some(from) = self
            .composer_transition_from
            .filter(|_| !cx.reduce_motion())
        {
            let target = self.composer_body_target.clone();
            let finished = self.composer_motion_finished.clone();
            body.with_animation(
                ("codex-composer-height", self.composer_transition_generation),
                gpui::Animation::new(std::time::Duration::from_millis(MOTION_BASE_MS))
                    .with_easing(super::super::motion::ease_standard),
                move |body, progress| {
                    finished.set(progress >= 1.0);
                    body.h(from + (target.get() - from) * progress)
                },
            )
            .into_any_element()
        } else {
            body.into_any_element()
        };
        let composer_attached = lower_attached
            || rewind_drafts.is_some()
            || choices.is_some()
            || !self.queue_motion_rows.is_empty();
        let mut options = self.option_triggers(state, window, cx).into_iter();
        let access_control = options.next();
        let model_control = options.next();
        let add_bounds = self.option_bounds[3].clone();
        let add_disabled = self.dashboard_pending
            || self.submitted.is_some()
            || self.pending_attachment_picker
            || self.edit_request_pending
            || state.saved.pending_edit.is_some();
        let dashboard_status = self.render_dashboard_status(state, window, cx);
        let empty_session = focused_launch && self.dashboard_tray.is_none();
        div()
                    .id("codex-composer-rail")
                    .debug_selector(|| "codex-composer-rail".into())
                    .min_h_0()
                    // Home and empty sessions scroll at the page level. In
                    // particular, keep the intro and Send in one scroll range.
                    .when(empty_session, |rail| rail.flex_shrink_0().pt(rpx(SPACE_3XL)))
                    .when(!empty_session, gpui::Styled::max_h_full)
                    .when(!focused_launch && self.dashboard_tray.is_none(), |rail| {
                        rail.overflow_y_scroll().track_scroll(&self.composer_rail_scroll)
                    })
                    .w_full()
                    .px(rpx(content_inset))
                    // Match the transcript's reserved navigation gutter so both
                    // centered columns retain the same edges at every pane width.
                    .when(has_minimap, |rail| {
                        rail.pl(rpx(content_inset + CHROME_CONTROL_H))
                    })
                    .pb(rpx(SPACE_3XL))
                    .flex()
                    .items_start()
                    .justify_center()
                    .child(
                        div()
                            .w_full()
                            .max_w(rpx(CHAT_MAX_W))
                            .flex()
                            .flex_col()
                            .gap(rpx(SPACE_MD))
                            .when(has_review, gpui::Styled::gap_0)

                            .when_some(notice_above, gpui::ParentElement::child)
                            .when_some(agent_controls, gpui::ParentElement::child)
                            .when_some(session_review, gpui::ParentElement::child)
                            .when_some(rewind_drafts, gpui::ParentElement::child)
                            .when_some(choices, gpui::ParentElement::child)
                            .when(!self.queue_motion_rows.is_empty(), |rail| rail.child(queued))
                            .when_some(recovery, gpui::ParentElement::child)
                            .when_some(dashboard_status, gpui::ParentElement::child)
                            .child(div().w_full().flex().flex_col().flex_shrink_0()
                            .relative()
                            .when_some(home_choices, gpui::ParentElement::child)
                            .when_some(transfer,gpui::ParentElement::child)
                            .children(self.render_reference_preview(composer_attached, window, cx))
                            .when_some(question_tray, gpui::ParentElement::child)
                            .child(
                        super::super::components::composer_surface()
                            .relative()
                            .child(gpui::canvas(move |bounds, _, _| measured_glow_bounds.set(bounds), |_, (), _, _| {}).absolute().size_full())
                            .id("codex-composer")
                            .debug_selector(|| "codex-composer".into())
                            .max_w(rpx(CHAT_MAX_W))
                            .child(body)
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(rpx(SPACE_LG))
                                    .when_some(model_control, gpui::ParentElement::child)
                                    .when_some(access_control, gpui::ParentElement::child)
                                    .child(div().flex_1())
                                    .child(
                                        div().flex().items_center().gap(rpx(SPACE_LG)).flex_shrink_0().ml_auto()
                                    .when_some(state.saved.context.filter(|usage| usage.window > 0), |row, usage| row.child(context_meter(usage)))
                                    .child(
                                        composer_icon("codex-add", "Add context", "paperclip", add_disabled, false)
                                            .track_focus(&self.option_focus[3])
                                            .relative()
                                            .child(gpui::canvas(move |rect, _, _| add_bounds.set(rect), |_, (), _, _| {}).absolute().size_full())
                                            .when(self.menu == Some(ComposerMenu::Add), |button| button.text_color(c::FG()))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                if !add_disabled { if this.menu == Some(ComposerMenu::Add) { this.close_menu(cx); } else { this.open_menu(ComposerMenu::Add, window, cx); } }
                                            }))
                                            .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                                                if !add_disabled && action_key(event) { this.open_menu(ComposerMenu::Add, window, cx); cx.stop_propagation(); }
                                            }))
                                    )

                                            .when(busy, |row| row.child(
                                                composer_icon("codex-stop", if stopping { "Stopping the current turn" } else { "Stop · Interrupt the current turn" }, "stop", stopping || state.turn_id.is_none(), true)
                                                    .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                                                        if action_key(event) { this.interrupt(cx); cx.stop_propagation(); }
                                                    }))
                                                    .on_click(cx.listener(|this, _, _, cx| this.interrupt(cx)))
                                            ))
                                            .when(!busy, |row| row.child(
                                                composer_icon("codex-send", primary_label, "arrow-up", primary_disabled, true)
                                                    .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                                                        if action_key(event) {
                                                            if !primary_disabled { this.submit(window, cx); }
                                                            cx.stop_propagation();
                                                        }
                                                    }))
                                                    .on_click(cx.listener(move |this, _, window, cx| {
                                                        if !primary_disabled { this.submit(window, cx); }
                                                    }))
                                            ))
                                    ),
                            )
                            )
                            .children(self.dashboard_tray.clone()))
                            .child(
                                div()
                                    .id("codex-composer-hints")
                                    .debug_selector(|| "codex-composer-hints".into())
                                    .aria_description(STEER_DESCRIPTION)
                                    .w_full()
                                    .px(rpx(SPACE_2XL))
                                    .flex()
                                    .flex_wrap()
                                    .justify_end()
                                    .text_right()
                                    .whitespace_normal()
                                    .gap(rpx(SPACE_SM))
                                    .text_size(rpx(TEXT_MICRO))
                                    .line_height(gpui::phi())
                                    .text_color(c::FG_DIM())
                                    .when(!launching && !stopping && self.dashboard_tray.is_none() && (self.submitted.is_some() || editing || busy), |hints| hints.child(super::super::components::shortcut_hint(if self.submitted.is_some() {
                                        "Sending…"
                                    } else if editing {
                                        "Enter to save"
                                    } else if busy && steer_available {
                                        if cfg!(target_os = "macos") { "Enter to queue · Cmd+Enter to steer" } else { "Enter to queue · Ctrl+Shift+Enter to steer" }
                                    } else {
                                        "Enter to queue"
                                    })))
                            )
                            .when_some(notice_below, gpui::ParentElement::child)
                            ,
                    )
    }
}
