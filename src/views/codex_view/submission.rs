//! Composer submission, Dashboard launch and turn interruption.

use super::{
    active_turn_redirect_available, codex, Action, BubbleEntrance, CodexView, CodexViewEvent,
    ComposerMenu, StopConfirmation, SubmissionMode, STOP_CONFIRMATION_TIMEOUT,
};
use crate::views::sidebar::dashboard::dashboard_launch_args;
use gpui::{AppContext as _, Context, Entity, Window};

impl CodexView {
    pub(crate) fn attach_dashboard_tray(
        &mut self,
        tray: Entity<super::super::sidebar::dashboard::DestinationTray>,
        cx: &mut Context<Self>,
    ) {
        super::model_picker::ModelPicker::prepare_availability(cx);
        self.dashboard_tray_observer = Some(cx.observe(&tray, |_, _, cx| cx.notify()));
        if let Some(f) = crate::views::shell::machines::fleet::fleet(cx) {
            tray.update(cx, |_, cx| cx.observe(&f, |_, _, cx| cx.notify()).detach());
        }
        self.dashboard_tray = Some(tray);
        self.input
            .update(cx, |input, cx| input.set_auto_grow(2, 10, cx));
    }

    pub(crate) fn launch_dashboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dashboard_tray = None;
        self.dashboard_tray_observer = None;
        self.dashboard_catalog_validation = None;
        self.dashboard_handoffs.clear();
        self.input
            .update(cx, |input, cx| input.set_auto_grow(3, 10, cx));
        self.dashboard_pending = true;
        self.flush_dashboard_submission(window, cx);
        cx.notify();
    }

    pub(super) fn flush_dashboard_submission(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dashboard_pending
            && matches!(
                self.session.read(cx).state.status,
                codex::Status::Failed | codex::Status::Disconnected | codex::Status::Interrupted
            )
        {
            // A terminal launch failure returns the preserved draft to its composer.
            // Later readiness must not auto-send a draft the user has since edited.
            self.dashboard_pending = false;
            cx.notify();
            return;
        }
        if self.dashboard_pending
            && (self.session.read(cx).state.saved.provider == codex::Provider::Claude
                || self.session.read(cx).state.saved.thread_id.is_some())
            && (self.session.read(cx).dashboard_submission_ready()
                || self.session.read(cx).state.status == codex::Status::Idle)
        {
            self.dashboard_pending = false;
            self.submit(window, cx);
        }
    }

    pub(super) fn retry_dashboard_catalog(&mut self, cx: &mut Context<Self>) {
        if self.dashboard_tray.is_none() || !self.session.read(cx).is_deferred() {
            return;
        }
        let state = &self.session.read(cx).state;
        let args = dashboard_launch_args(&state.saved, state.saved.provider, cx);
        self.session.update(cx, |session, cx| {
            session.retry_catalog(args, cx);
        });
    }

    fn check_dashboard_launch(&mut self, open_transcript: bool, cx: &mut Context<Self>) {
        let session = self.session.read(cx);
        let saved = &session.state.saved;
        let args = dashboard_launch_args(saved, saved.provider, cx);
        let token = match session.dashboard_catalog_token(&args) {
            Ok(Some(token)) => token,
            Ok(None) => {
                // Settled test fixtures have no provider-bound fingerprint.
                cx.emit(CodexViewEvent::DashboardSubmit { open_transcript });
                return;
            }
            Err(()) => {
                self.session.update(cx, |session, cx| {
                    session.refresh_catalog(session.state.saved.cwd.clone(), args, cx);
                });
                return;
            }
        };
        let request = saved.clone();
        let check = cx.background_spawn(async move {
            grove_core::composer_catalog::model_fingerprint(&request, &args)
        });
        let draft = self.input.read(cx).value();
        let images = self.images.clone();
        let reference = self.reference.clone();
        let model = saved.composer.model.clone();
        self.dashboard_catalog_validation = Some(cx.spawn(async move |this, cx| {
            let fingerprint = check.await;
            let _ = this.update(cx, |this, cx| {
                if crate::views::shell::machines::fleet::remote(cx)
                    || this.dashboard_tray.is_none()
                    || this.draft_action_pending(cx)
                {
                    return;
                }
                let session = this.session.read(cx);
                let saved = &session.state.saved;
                let args = dashboard_launch_args(saved, saved.provider, cx);
                if session
                    .dashboard_catalog_token(&args)
                    .ok()
                    .flatten()
                    .as_ref()
                    != Some(&token)
                {
                    return;
                }
                if fingerprint.as_ref() != Some(&token.1) {
                    this.session.update(cx, |session, cx| {
                        session.refresh_catalog(session.state.saved.cwd.clone(), args, cx);
                    });
                    return;
                }
                if saved.composer.model == model
                    && this.input.read(cx).value() == draft
                    && this.images == images
                    && this.reference == reference
                {
                    cx.emit(CodexViewEvent::DashboardSubmit { open_transcript });
                }
            });
        }));
    }

    pub(super) fn submit_modified_enter(
        &mut self,
        open_dashboard_transcript: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if open_dashboard_transcript && self.dashboard_tray.is_some() {
            self.submit_with_destination(true, window, cx);
        } else if self.session.read(cx).state.status.busy() {
            self.submit_mode(SubmissionMode::Steer, window, cx);
        } else {
            self.submit(window, cx);
        }
    }

    pub(super) fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.submit_with_destination(false, window, cx);
    }

    fn submit_with_destination(
        &mut self,
        open_transcript: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dashboard_pending {
            return;
        }
        if self.dashboard_tray.is_some() {
            if let Some(f) = crate::views::shell::machines::fleet::fleet(cx)
                .filter(|_| crate::views::shell::machines::fleet::remote(cx))
            {
                self.dashboard_catalog_validation = None;
                let Some(draft) = self.remote_draft(cx) else {
                    return;
                };
                let clear = f.update(cx, |f, cx| {
                    let open = open_transcript
                        || cx
                            .global::<crate::settings::SettingsState>()
                            .store
                            .after_session_start
                            == grove_core::storage::AfterSessionStart::OpenSession;
                    f.submit(draft, open, window, cx) && !open
                });
                if clear {
                    self.clear_remote_composer(window, cx);
                }
                return;
            }
            if !self.remote_files.is_empty()
                || (!self.images.is_empty() && self.remote_destination.is_some())
            {
                self.attachment_error(
                    "Switch back to the selected computer or remove its attachments.",
                    cx,
                );
                return;
            }
            // Native commands neither need metadata discovery nor activate a conversation.
            if (grove_core::describe_skill::is_invocation(self.input.read(cx).value().as_ref())
                || grove_core::review_skill::is_invocation(self.input.read(cx).value().as_ref()))
                && self.run_command(window, cx)
            {
                return;
            }
            if self.draft_action_pending(cx) {
                return;
            }
            let session = self.session.read(cx);
            if session.unavailable_dashboard_model() {
                self.open_menu(ComposerMenu::Model, window, cx);
                return;
            }
            if session.catalog_loading || session.catalog_error.is_some() {
                return;
            }
            if !self.input.read(cx).value().trim().is_empty() || !self.images.is_empty() {
                self.check_dashboard_launch(open_transcript, cx);
            }
            return;
        }
        if self.edit_confirmation.is_some()
            || self.edit_request_pending
            || self.session.read(cx).state.saved.pending_edit.is_some()
        {
            return;
        }

        if self.queue_editor.is_some() {
            self.save_queue_edit(cx);
            return;
        }
        if let Some(id) = self.queue_selected {
            self.begin_queue_edit(id, cx);
            return;
        }
        if self.submitted.is_some() {
            return;
        }
        if self.run_command(window, cx) {
            return;
        }
        if self.draft_action_pending(cx) {
            return;
        }
        let mode = if self.session.read(cx).state.provider_work_active()
            && !self.session.read(cx).dashboard_submission_ready()
        {
            SubmissionMode::Queue
        } else {
            SubmissionMode::Send
        };
        self.submit_mode(mode, window, cx);
    }

    pub(super) fn clear_stop_confirmation(&mut self, cx: &mut Context<Self>) {
        self.stop_confirmation_timer = None;
        if self.stop_confirmation.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn validate_stop_confirmation(&mut self, cx: &mut Context<Self>) {
        let state = &self.session.read(cx).state;
        if self.stop_confirmation.as_ref().is_some_and(|confirmation| {
            confirmation.thread_id != state.saved.thread_id
                || Some(&confirmation.turn_id) != state.turn_id.as_ref()
                || !self.stop_escape_available(cx)
                || confirmation.started.elapsed() >= STOP_CONFIRMATION_TIMEOUT
        }) {
            self.clear_stop_confirmation(cx);
        }
    }

    fn stop_escape_available(&self, cx: &Context<Self>) -> bool {
        let state = &self.session.read(cx).state;
        !(self.transcript_only()
            || self.dashboard_tray.is_some()
            || !state.status.busy()
            || state.turn_id.is_none()
            || self.interrupt_requested_for_turn.as_ref() == state.turn_id.as_ref()
            || self.edit_confirmation.is_some()
            || self.edit_request_pending
            || state.saved.pending_edit.is_some()
            || !state.approvals.is_empty()
            || !state.elicitations.is_empty()
            || !state.questions.is_empty())
    }

    pub(super) fn stop_with_escape(
        &mut self,
        event: &gpui::KeyDownEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.stop_escape_available(cx) || event.keystroke.modifiers.modified() {
            self.clear_stop_confirmation(cx);
            return false;
        }
        // Auto-repeat must neither arm a new confirmation nor confirm one.
        if event.is_held {
            return true;
        }
        self.validate_stop_confirmation(cx);
        if self.stop_confirmation.is_some() {
            self.clear_stop_confirmation(cx);
            self.interrupt(cx);
        } else {
            let state = &self.session.read(cx).state;
            let Some(turn_id) = state.turn_id.clone() else {
                return false;
            };
            self.stop_confirmation = Some(StopConfirmation {
                thread_id: state.saved.thread_id.clone(),
                turn_id,
                started: std::time::Instant::now(),
            });
            self.stop_confirmation_timer = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(STOP_CONFIRMATION_TIMEOUT)
                    .await;
                let _ = this.update(cx, CodexView::clear_stop_confirmation);
            }));
            cx.notify();
        }
        true
    }

    pub(super) fn interrupt(&mut self, cx: &mut Context<Self>) {
        self.clear_stop_confirmation(cx);
        let state = &self.session.read(cx).state;
        if !state.status.busy()
            || state.turn_id.is_none()
            || self.interrupt_requested_for_turn.as_ref() == state.turn_id.as_ref()
        {
            return;
        }
        self.interrupt_requested_for_turn = state.turn_id.clone();
        if self.remote.is_some() {
            self.dispatch_remote(crate::remote::Op::Stop, cx);
        } else {
            self.session.update(cx, |session, cx| {
                session.state.clear_error();
                session.send(Action::Interrupt, cx);
            });
        }
        if self.session.read(cx).state.error.is_some() {
            self.interrupt_requested_for_turn = None;
        }
        cx.notify();
    }

    pub(super) fn retry_remote(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Do not turn a rejected steer into a queued message or send a changed
        // Home draft to a new computer. Unknown delivery never enables Retry.
        if !self.can_retry_remote(cx) {
            return;
        }
        if self.dashboard_tray.is_some() {
            self.submit(window, cx);
        } else if let Some(mode) = self.remote_submission {
            self.submit_mode(mode, window, cx);
        }
    }

    pub(super) fn submit_mode(
        &mut self,
        mode: SubmissionMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dashboard_pending {
            return;
        }
        if self.transcript_only() {
            return;
        }
        if self.edit_confirmation.is_some()
            || self.edit_request_pending
            || self.session.read(cx).state.saved.pending_edit.is_some()
        {
            return;
        }
        if self.queue_editor.is_some() {
            self.save_queue_edit(cx);
            return;
        }
        if let Some(remote) = self.remote.clone() {
            let Some(draft) = self.remote_draft(cx) else {
                return;
            };
            let Some(target) = self.remote_target.as_ref() else {
                return;
            };
            let result = remote.update(cx, |panel, cx| panel.follow_up(target, draft, mode, cx));
            match result {
                Ok(Ok(())) => {
                    self.remote_submission = Some(mode);
                    self.follow_after_submit = true;
                    cx.notify();
                }
                Ok(Err(e)) => self.attachment_error(&e.to_string(), cx),
                Err(_) => {
                    self.attachment_error("Computer unavailable. Your draft is still here.", cx);
                }
            }
            return;
        }
        if self.submitted.is_none() && self.run_command(window, cx) {
            return;
        }
        let state = &self.session.read(cx).state;
        if self.draft_action_pending(cx)
            || (mode == SubmissionMode::Steer && !active_turn_redirect_available(state))
        {
            return;
        }
        let draft = self.input.read(cx).value().to_string();
        let text = self
            .reference
            .as_ref()
            .map_or_else(|| draft.clone(), |quote| quote.serialize(&draft));
        if text.trim().is_empty() && self.images.is_empty() {
            return;
        }
        let result = self.session.update(cx, |session, cx| {
            codex::validate_prompt(&text, &self.images)?;
            session
                .handle
                .send(Action::DraftReference(self.reference.clone()))?;
            session.state.saved.draft.clone_from(&draft);
            session
                .state
                .saved
                .draft_reference
                .clone_from(&self.reference);
            session.submit_with_mode(text.clone(), self.images.clone(), mode, cx)
        });
        if let Ok(submission) = result {
            self.dismiss_next_reply(cx);
            if mode != SubmissionMode::Queue {
                self.record_submission_bubble(
                    submission,
                    text.clone(),
                    self.images.clone(),
                    mode == SubmissionMode::Steer,
                    false,
                    cx,
                );
            } else {
                let state = &self.session.read(cx).state;
                self.bubble_entrances.push(BubbleEntrance {
                    submission,
                    existing: state
                        .saved
                        .items
                        .iter()
                        .filter_map(|item| item["id"].as_str().map(str::to_owned))
                        .collect(),
                    thread: state.saved.thread_id.clone(),
                    text: text.clone(),
                    optimistic: None,
                });
            }
            self.removed_reply = None;
            self.submitted_reference = self.reference.as_ref().map(|quote| quote.id.clone());
            self.submitted_images = self.images.clone();
            self.submitted = Some(draft);
            self.submitted_ack = Some(submission);
            // An explicit send leaves browsing mode immediately; subsequent layout
            // changes continue to follow the new message through follow_after_submit.
            self.scroll.set_offset(gpui::point(
                self.scroll.offset().x,
                -self.scroll.max_offset().y,
            ));
            self.follow_after_submit = true;
            cx.notify();
        } else if let Err(error) = result {
            self.session.update(cx, |session, cx| {
                session.cancel_dashboard_title_waiting();
                session.state.error = Some(error);
                cx.notify();
            });
        }
    }
}
