//! Construction and subscriptions for editable and read-only conversations.

use super::{
    composer_placeholder, image_from_url, Action, Cell, CodexSession, CodexView, CodexViewEvent,
    ComposerMenu, HashMap, HashSet, InputEvent, InputState, Rc, TurnHistory,
};
use crate::remote::artifacts::plan::Command as PlanCommand;
use crate::views::inline_html::PublicationView;
use gpui::AppContext as _;
use gpui::{Context, Entity, Window};

pub(super) struct PendingFeedback {
    id: u64,
    reference: grove_core::visuals::Reference,
    viewer: PublicationView,
}

impl CodexView {
    fn check_feedback(
        &mut self,
        expired: Option<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pending_feedback.is_empty() {
            return;
        }
        for pending in std::mem::take(&mut self.pending_feedback) {
            let state = &self.session.read(cx).state;
            let id = pending.id;
            // Queue acceptance precedes the Codex turn or Claude input receipt.
            let result = if state.submission_turns.contains_key(&id)
                || state.submission_items.contains_key(&id)
            {
                Ok(())
            } else if state.rejected_submission == Some(id) {
                Err(state.error.clone().unwrap_or_else(|| {
                    "Feedback rejected. Check the queue before retrying.".into()
                }))
            } else if expired == Some(id)
                || state.queue_uncertain.contains(&id)
                || state.status == grove_core::provider::Status::Disconnected
                || (state.submission_accepted(id)
                    && !state.queued_prompts.iter().any(|p| p.id == id))
            {
                Err(
                    "Delivery unconfirmed. Check the conversation and queue before retrying."
                        .into(),
                )
            } else {
                self.pending_feedback.push(pending);
                continue;
            };
            let delivered = self.html.update(cx, |html, cx| {
                html.finish_report_feedback(&pending.reference, result, cx)
            });
            if delivered && pending.viewer.dismiss(window, cx) {
                cx.emit(CodexViewEvent::ArtifactHandoff);
            }
        }
    }

    pub(in crate::views) fn child_preview(
        session: Entity<CodexSession>,
        child: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self::new(session, window, cx);
        view.preview_child = Some(child);
        view
    }

    /// Render the original retained transcript with disclosure and Copy only.
    pub fn history(
        session: Entity<CodexSession>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::new_with_history_mode(session, true, window, cx)
    }

    pub(super) fn transcript_only(&self) -> bool {
        self.history_readonly || self.preview_child.is_some()
    }

    pub fn new(session: Entity<CodexSession>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::new_with_history_mode(session, false, window, cx)
    }

    fn new_with_history_mode(
        session: Entity<CodexSession>,
        history_readonly: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let stream_thread = session.read(cx).state.saved.thread_id.clone();
        let draft = session.read(cx).state.saved.draft.clone();
        let images = session.read(cx).state.saved.draft_images.to_vec();
        let reference = session.read(cx).state.saved.draft_reference.clone();
        let previews = images.iter().map(|url| image_from_url(url)).collect();
        let placeholder = composer_placeholder(session.read(cx).state.saved.provider);
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .auto_grow(3, 10)
                .accept_image_paste(true)
                .accept_file_drop(true)
                .markdown_auto_continue(true)
                .submit_on_enter(true)
                .placeholder(placeholder)
                .default_value(draft)
        });
        let markdown_decorations = input.update(cx, |input, cx| {
            input.create_decorations_collection(Vec::new(), cx)
        });
        let card_focus = cx.focus_handle();
        let conversation_focus = cx.focus_handle().tab_stop(false);
        let mut current_provider = session.read(cx).state.saved.provider;
        let mut subscriptions = vec![
            cx.observe_in(&session, window, move |this, session, window, cx| {
                let provider = session.read(cx).state.saved.provider;
                if provider != current_provider {
                    current_provider = provider;
                    this.update_provider_placeholder(provider, window, cx);
                }
                this.validate_stop_confirmation(cx);
                this.flush_dashboard_submission(window, cx);
                this.check_feedback(None, window, cx);
                if this.menu.is_some() && !this.composer_menu_valid(cx) {
                    this.close_menu(cx);
                }
                cx.notify();
            }),
            cx.observe(&input, |this, _, cx| {
                this.validate_picked_tokens(cx);
                this.refresh_files(cx);
                cx.notify();
            }),
            cx.subscribe_in(&input, window, |this, _, event, window, cx| {
                if this.transcript_only() {
                    return;
                }
                if this.dashboard_pending {
                    // The launched first message belongs to the handoff until send or
                    // failure. An opened conversation must not edit that submission.
                    if matches!(event, InputEvent::Change) {
                        let original = this.session.read(cx).state.saved.draft.clone();
                        if this.input.read(cx).value().as_ref() != original {
                            this.input
                                .update(cx, |input, cx| input.set_value(original, window, cx));
                        }
                    }
                    return;
                }
                match event {
                    InputEvent::PressEnter {
                        secondary: true,
                        shift: false,
                    } => this.submit_modified_enter(true, window, cx),
                    InputEvent::PressEnter {
                        secondary: false,
                        shift: false,
                    } => this.submit(window, cx),
                    InputEvent::DropFiles(paths) => {
                        this.attach_paths(paths.clone(), window, cx);
                    }
                    InputEvent::PasteImages(images) => {
                        this.paste_shared_images(images.clone(), window, cx);
                    }
                    InputEvent::Focus => {
                        crate::platform::inline_html::NativeDocument::focus_host(window);
                        this.set_composer_collapsed(false, cx);
                        cx.notify();
                    }
                    InputEvent::Blur => cx.notify(),
                    InputEvent::Change => {
                        this.clear_stop_confirmation(cx);
                        this.set_composer_collapsed(false, cx);
                        let text = this.input.read(cx).value().to_string();
                        this.dictation.reset();
                        if !this.transcript_only()
                            && this.queue_editor.is_none()
                            && !this.edit_request_pending
                            && this.session.read(cx).state.saved.pending_edit.is_none()
                        {
                            this.queue_selected = None;
                            this.session
                                .update(cx, |session, cx| session.send(Action::Draft(text), cx));
                        }
                        this.dismissed_suggestions = None;
                        this.suggestion_index = 0;
                        this.suggestion_scroll.scroll_to_item(0);
                        this.validate_picked_tokens(cx);
                        this.refresh_files(cx);
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => {}
                }
            }),
        ];
        let scroll = gpui::ScrollHandle::new();
        let html_scroll = scroll.clone();
        let cwd = std::path::PathBuf::from(&session.read(cx).state.saved.cwd);
        let file_browser =
            cx.new(|cx| super::super::file_browser::FileBrowser::new(cwd.clone(), window, cx));
        subscriptions.push(cx.observe(&file_browser, |_, _, cx| cx.notify()));
        subscriptions.push(cx.subscribe(&file_browser, |this, _, event, cx| {
            match event {
                super::super::file_browser::FileBrowserEvent::Opened => {
                    this.close_menu(cx);
                    cx.emit(CodexViewEvent::FileOpened);
                }
                super::super::file_browser::FileBrowserEvent::Closed => {
                    cx.emit(CodexViewEvent::FileClosed);
                }
            }
            cx.notify();
        }));
        let owner = cx.weak_entity();
        let html = cx.new(|_| {
            let mut html = super::super::inline_html::HtmlSession::new(cwd, html_scroll);
            html.transcript = Some(owner);
            html
        });
        subscriptions.push(cx.subscribe_in(
            &html,
            window,
            |this, _, event: &super::super::inline_html::OpenLocalFile, window, cx| {
                let saved = &this.session.read(cx).state.saved;
                let cwd = std::path::Path::new(&saved.cwd);
                let matches_source = |source: &str| {
                    super::super::file_browser::local_target(source, cwd)
                        .is_some_and(|target| target.path == event.0.path)
                };
                let plans = &saved.rich_plans;
                let revision = plans
                    .references
                    .iter()
                    .find(|link| link.message_id == event.1 && matches_source(&link.source))
                    .and_then(|link| plans.revision(&link.plan_id, &link.revision_id))
                    .or_else(|| {
                        plans
                            .revisions
                            .iter()
                            .find(|plan| plan.message_id == event.1 && matches_source(&plan.source))
                    });
                if let Some(reference) = revision.and_then(|r| r.publication.clone()) {
                    this.html
                        .update(cx, |html, cx| html.open_published(&reference, window, cx));
                    return;
                }
                this.file_browser
                    .update(cx, |browser, cx| browser.open(event.0.clone(), window, cx));
                cx.notify();
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &html,
            window,
            |this, html, event: &super::super::inline_html::WorkflowAction, window, cx| {
                let state = &this.session.read(cx).state;
                let Some(revision) = state
                    .saved
                    .rich_plans
                    .revisions
                    .iter()
                    .find(|r| r.publication.as_ref() == Some(&event.reference))
                else {
                    return;
                };
                if let Some(key) = event.action.strip_prefix("plan-asset-") {
                    if let Some(asset) = revision.assets.iter().find(|asset| {
                        asset.mime == "text/html"
                            && grove_core::visuals::digest(asset.path.as_bytes()) == key
                    }) {
                        if let Ok(source) = String::from_utf8(asset.bytes.as_ref().clone()) {
                            let identity =
                                format!("plan-asset:{}:{key}", event.reference.publication_id);
                            this.html.update(cx, |html, cx| {
                                html.open_snapshot(identity, source, window, cx);
                            });
                        }
                    }
                    return;
                }
                if this.transcript_only() || !revision.actionable_in(&state.saved.key) {
                    return;
                }
                // A late draft is allowed to drain after Back. It never sends work.
                if event.action == "plan-draft" {
                    this.session.update(cx, |session, cx| {
                        session.send(
                            Action::SavePlanArtifactDraft {
                                reference: event.reference.clone(),
                                answers: event.answers.clone(),
                                comments: event.response.clone(),
                            },
                            cx,
                        );
                    });
                    return;
                }
                let Some(viewer) = PublicationView::current(html, &event.reference, cx) else {
                    return;
                };
                if state.status == grove_core::codex::Status::Disconnected
                    || state.saved.pending_edit.is_some()
                {
                    html.update(cx, |html, cx| {
                        html.set_workflow_status(
                            &event.reference,
                            "Reconnect before sending a plan response.".into(),
                            cx,
                        );
                    });
                    return;
                }
                let command = match event.action.as_str() {
                    "approve" => PlanCommand::Approve,
                    "change-decisions" => PlanCommand::ChangeDecisions,
                    "feedback" => PlanCommand::Feedback {
                        answers: event.answers.clone(),
                        response: event.response.clone(),
                    },
                    _ => return,
                };
                let action = command
                    .for_revision(&state.saved, revision)
                    .map_err(|e| e.to_string());
                match action.and_then(|action| {
                    this.session
                        .update(cx, |session, cx| session.try_send(action, cx))
                }) {
                    Ok(()) => {
                        if viewer.dismiss(window, cx) {
                            cx.emit(CodexViewEvent::ArtifactHandoff);
                        }
                    }
                    Err(error) => html.update(cx, |html, cx| {
                        html.set_workflow_status(&event.reference, error, cx);
                    }),
                }
            },
        ));
        subscriptions.push(cx.subscribe_in(
            &html,
            window,
            |this, html, feedback: &super::super::inline_html::ReportFeedback, window, cx| {
                let saved = &this.session.read(cx).state.saved;
                let reference = &feedback.reference;
                let viewer = PublicationView::current(html, reference, cx);
                let valid = !feedback.text.trim().is_empty()
                    && !this.transcript_only()
                    && reference.scope == grove_core::visuals::digest(saved.key.as_bytes())
                    && if feedback.workflow {
                        crate::remote::artifacts::plan::can_annotate_workflow(saved, reference)
                    } else {
                        saved.visuals.contains(reference)
                    };
                let result = if let Some(viewer) = viewer.filter(|_| valid) {
                    let message = format!(
                        "Feedback on artifact {} (revision {}):\n\n{}",
                        reference.title, reference.revision_id, feedback.text
                    );
                    this.session
                        .update(cx, |session, cx| session.project_prompt(message, cx))
                        .map(|id| PendingFeedback {
                            id,
                            viewer,
                            reference: reference.clone(),
                        })
                } else {
                    Err("Reopen this artifact in its owning conversation to send feedback.".into())
                };
                match result {
                    Err(error) => html.update(cx, |html, cx| {
                        html.finish_report_feedback(reference, Err(error), cx);
                    }),
                    Ok(pending) => {
                        let id = pending.id;
                        this.pending_feedback.push(pending);
                        cx.spawn_in(window, async move |this, cx| {
                            cx.background_executor()
                                .timer(std::time::Duration::from_secs(60))
                                .await;
                            let _ = this.update_in(cx, |this, window, cx| {
                                this.check_feedback(Some(id), window, cx);
                            });
                        })
                        .detach();
                    }
                }
            },
        ));
        subscriptions.push(cx.observe(&html, |this, _, cx| {
            this.smooth_follow = false;
            this.follow_after_submit = false;
            this.composer_pin_bottom = false;
            cx.notify();
        }));
        subscriptions.push(cx.on_focus_out(&card_focus, window, |this, _, _, cx| {
            if this.menu == Some(ComposerMenu::Settings) {
                this.close_menu(cx);
            }
        }));
        subscriptions.push(
            cx.on_focus_out(&conversation_focus, window, |this, _, _, cx| {
                this.clear_stop_confirmation(cx);
            }),
        );
        let next_reply_seen =
            grove_core::next_reply::Request::capture(&session.read(cx).state).map(|r| r.key);
        let composer_rail_scroll = gpui::ScrollHandle::new();
        let mut view = Self {
            preview_child: None,
            history_readonly,
            session,
            html,
            file_browser,
            description_scope: None,
            review_scope: None,
            dictation: super::dictation::Dictation::new(cx),
            markdown_decorations,
            markdown_source: None,
            next_reply_seen,
            next_reply_request: None,
            next_reply: grove_core::next_reply::Candidate::pending(),
            next_reply_control: None,
            next_reply_task: None,
            next_reply_focus: std::array::from_fn(|_| cx.focus_handle()),
            next_reply_generate: grove_core::next_reply::Request::generate,
            input,
            reference,
            submitted_reference: None,
            reference_expanded: false,
            reference_disclosure_focus: cx.focus_handle(),
            reference_remove_focus: cx.focus_handle(),
            receipt_owners: HashMap::new(),
            selection_views: HashMap::new(),
            selection_subscriptions: HashMap::new(),
            focus_subscriptions: HashMap::new(),
            focus_revision: None,
            focus_thread: None,
            focus_sources: HashMap::new(),
            message_slots: rustc_hash::FxHashMap::default(),
            tool_slots: rustc_hash::FxHashMap::default(),
            work_header_slots: rustc_hash::FxHashMap::default(),
            selection_copy_feedback: None,
            selection_dismissed: None,
            selection_root_observed: false,
            selection_reply_focus: cx.focus_handle(),
            reference_editor: None,
            removed_reply: None,
            reply_positions: Vec::new(),
            submitted_images: Vec::new(),
            transcript_bounds: Rc::default(),
            composer_rail_scroll: composer_rail_scroll.clone(),
            expanded: HashSet::new(),
            work_tick_pending: Rc::new(Cell::new(false)),
            question_drafts: HashMap::new(),
            question_receipts: Vec::new(),
            question_generation: 0,
            approval_drafts: HashMap::new(),
            elicitation_drafts: HashMap::new(),
            agent_controls_scroll: gpui::ScrollHandle::new(),
            agent_controls_anchor: gpui::ScrollAnchor::for_handle(composer_rail_scroll.clone()),
            interaction_scope: String::new(),
            menu: None,
            popup_motion: super::super::motion::PopupMotion::default(),
            closing_popup: None,
            popup_generation: 0,
            popup: None,
            popup_subscription: None,
            composer_menu_scope: None,
            composer_menu_launch_config: None,
            model_from_card: false,
            model_picker: None,
            effort_drag: None,
            effort_visual: None,
            effort_pending: None,
            effort_bounds: Rc::default(),
            card_model_focus: cx.focus_handle(),
            card_focus,
            card_reset_focus: cx.focus_handle(),
            speed_focus: std::array::from_fn(|_| cx.focus_handle()),
            option_bounds: std::array::from_fn(|_| Rc::default()),
            option_focus: std::array::from_fn(|_| cx.focus_handle()),
            file_suggestions: Vec::new(),
            picked_tokens: Vec::new(),
            suggestion_index: 0,
            suggestion_scroll: gpui::ScrollHandle::new(),
            file_query: String::new(),
            file_lookup: None,
            dismissed_suggestions: None,
            submitted: None,
            submitted_ack: None,
            pending_clear: None,
            message_action_bounds: HashMap::new(),
            edit_confirmation: None,
            edit_request_pending: false,
            rewind_attempt: None,
            remote_rewind: None,
            edited_messages: 0,
            edit_cancel_focus: cx.focus_handle(),
            edit_confirm_focus: cx.focus_handle(),
            edit_keep_focus: cx.focus_handle(),
            queue_resume_focus: cx.focus_handle().tab_stop(true),
            queue_selected: None,
            queue_collapsed: false,
            queue_editor: None,
            queue_motion_rows: Vec::new(),
            bubble_entrances: Vec::new(),
            animating_bubbles: HashMap::new(),
            interrupt_requested_for_turn: None,
            stop_confirmation: None,
            stop_confirmation_timer: None,
            conversation_focus,
            images,
            previews,
            agent_previews: super::previews::State::default(),
            transcript_previews: rustc_hash::FxHashMap::default(),
            pending_image_pastes: 0,
            pending_attachment_picker: false,
            scroll,
            preview_follow_latest: true,
            last_content: None,
            smooth_follow: false,
            last_follow_offset: None,
            last_follow_max: gpui::Pixels::ZERO,
            motion_frame: None,
            motion_frame_pending: Rc::default(),
            stream_text: HashMap::new(),
            message_hover: HashSet::new(),
            receipt_menu: None,
            message_focus: rustc_hash::FxHashMap::default(),
            copied_message: None,
            copied_code_blocks: HashMap::new(),
            snippets: HashMap::new(),
            preview_snapshot: None,
            copy_generation: 0,
            timestamp_tick_pending: Rc::new(Cell::new(false)),
            stream_thread,
            follow_after_submit: true,
            composer_toolbar_width: 0.,
            composer_collapsed: false,
            pending_composer_scroll: None,
            composer_pin_bottom: false,
            composer_body_height: Rc::default(),
            composer_body_target: Rc::default(),
            composer_expanded_height: Rc::default(),
            composer_transition_from: None,
            composer_transition_generation: 0,
            composer_motion_finished: Rc::new(Cell::new(true)),
            session_tasks: None,
            transcript_cache: None,
            minimap_view: None,
            snippet_sources: std::cell::RefCell::default(),
            turn_history: TurnHistory::default(),
            history_earlier_focus: cx.focus_handle().tab_stop(true).tab_index(0),
            history_latest_focus: cx.focus_handle().tab_stop(true).tab_index(0),
            pending_history_jump: None,
            dashboard_tray: None,
            remote: None,
            remote_target: None,
            remote_files: Vec::new(),
            remote_destination: None,
            remote_failure: None,
            recovered_home_drafts: Vec::new(),
            remote_rejected: None,
            pending_feedback: Vec::new(),
            remote_submission: None,
            dashboard_pending: false,
            dashboard_catalog_validation: None,
            dashboard_handoffs: Vec::new(),
            dashboard_status_expanded: false,
            dashboard_status_signature: Vec::new(),
            dashboard_more_focus: cx.focus_handle(),
            dashboard_tray_observer: None,
            dashboard_retry_focus: std::array::from_fn(|_| cx.focus_handle()),
            script_runtime: None,
            checkout_context: None,
            subscriptions,
        };
        view.subscriptions
            .push(cx.observe(&view.session, |view, _, cx| view.reconcile_snippets(cx)));
        view.subscriptions.push(cx.on_app_quit(|view, cx| {
            for snippet in view.snippets.values() {
                for run in &snippet.runs {
                    run.terminal.update(
                        cx,
                        crate::entities::terminal_session::TerminalSession::stop_script,
                    );
                }
            }
            async {}
        }));
        view
    }
    pub(crate) fn set_script_runtime(
        &mut self,
        runtime: Entity<crate::runtime::Runtime>,
        _cx: &mut Context<Self>,
    ) {
        self.script_runtime = Some(runtime);
    }

    pub(crate) fn set_checkout_context(
        &mut self,
        location: String,
        branch: String,
        cx: &mut Context<Self>,
    ) {
        let context = Some((location, branch));
        if self.checkout_context != context {
            self.checkout_context = context;
            cx.notify();
        }
    }
}
