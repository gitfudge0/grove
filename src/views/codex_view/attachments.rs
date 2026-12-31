//! Composer attachment loading and image token synchronization.

use super::{
    c, rpx, Action, Arc, CodexView, ComposerToken, TextDecoration, COMPOSER_TOKEN_UNDERLINE,
    STANDARD,
};
use base64::Engine as _;
use gpui::{Context, Focusable, InteractiveElement, IntoElement, Window};

use crate::views::shell::machines::{fleet, RemoteDraft};
pub(super) struct RejectedDraft {
    draft: RemoteDraft,
    turn: Option<String>,
}

impl CodexView {
    pub(super) fn attachment_error(&self, message: &str, cx: &mut Context<Self>) {
        self.session.update(cx, |session, cx| {
            session.state.error = Some(message.to_owned());
            cx.notify();
        });
        cx.notify();
    }
    pub(super) fn attachment_destination(&self, cx: &gpui::App) -> Option<String> {
        if let Some(target) = &self.remote_target {
            return Some(format!(
                "{}\0{:?}\0{}\0{}\0{}",
                target.generation,
                target.local_workspace,
                target.session,
                target.project,
                target.checkout
            ));
        }
        if self.dashboard_tray.is_some() && fleet::remote(cx) {
            return Some(
                fleet::fleet(cx)
                    .and_then(|f| f.read(cx).attachment_destination())
                    .unwrap_or_default(),
            );
        }
        None
    }
    pub(crate) fn confirm_remote_target(
        &mut self,
        target: crate::remote::Target,
        cx: &mut Context<Self>,
    ) {
        let rebind = self.remote_destination.is_some()
            && self.remote_destination == self.attachment_destination(cx);
        self.remote_target = Some(target);
        if rebind {
            self.remote_destination = self.attachment_destination(cx);
        }
        cx.notify();
    }
    // The warning belongs to the draft. Re-evaluating on render and submit
    // clears it on a switch back without replacing unrelated session errors.
    pub(super) fn attachment_blocked(&self, cx: &gpui::App) -> bool {
        if self.images.is_empty() && self.remote_files.is_empty() {
            return false;
        }
        let destination = self.attachment_destination(cx);
        self.remote_destination != destination
            || (self.dashboard_tray.is_some()
                && destination.is_none()
                && !self.remote_files.is_empty())
    }

    fn preview_ids(&self) -> impl Iterator<Item = Option<u64>> + '_ {
        self.previews
            .iter()
            .map(|preview| preview.as_ref().map(|image| image.id()))
    }

    fn can_change_images(&self, cx: &Context<Self>) -> bool {
        self.remote_files.is_empty()
            && self.queue_editor.is_none()
            && !self.composer_input_locked(&self.session.read(cx).state)
            && !self.sending_attachments(cx)
            && !self.pending_attachment_picker
            && self.pending_image_pastes == 0
    }

    fn can_reattach_here(&self, cx: &Context<Self>) -> bool {
        if !self.can_change_images(cx)
            || !self.attachment_blocked(cx)
            || self.images.len() != self.previews.len()
            || self.previews.iter().any(Option::is_none)
        {
            return false;
        }
        if let Some(target) = &self.remote_target {
            return target.session != 0
                && self
                    .remote
                    .as_ref()
                    .and_then(gpui::WeakEntity::upgrade)
                    .is_some_and(|panel| {
                        let panel = panel.read(cx);
                        panel.matches_session(target) && panel.pending_prompt().is_none()
                    });
        }
        self.remote.is_none()
            && (self.dashboard_tray.is_none()
                || !fleet::remote(cx)
                || fleet::fleet(cx).is_some_and(|f| !f.read(cx).blocked(cx)))
    }

    pub(super) fn attachment_notice(
        &self,
        other: Option<gpui::AnyElement>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        use crate::views::{
            components::notice_action,
            status::{compact_notice, StatusKind},
        };
        if !self.attachment_blocked(cx) {
            return None;
        }
        let single = self.images.len() == 1;
        let computers = if self.dashboard_tray.is_some() && self.remote_files.is_empty() {
            fleet::fleet(cx).and_then(|f| {
                f.read(cx)
                    .attachment_computers(self.remote_destination.as_deref(), cx)
            })
        } else {
            None
        };
        let (title, description) = if !self.remote_files.is_empty() {
            ("Attachment destination changed".to_owned(),
             "Switch back to the original destination or remove the files and select them again.".to_owned())
        } else if let Some((origin, current)) = &computers {
            (
                if single {
                    format!("Image 1 was attached for {origin}")
                } else {
                    format!("{} images were attached for {origin}", self.images.len())
                },
                format!("{current} is selected now. Nothing was sent."),
            )
        } else {
            (
                if single {
                    "Reattach Image 1".to_owned()
                } else {
                    format!("Reattach {} images", self.images.len())
                },
                "Grove couldn’t verify the destination. Nothing was sent.".to_owned(),
            )
        };
        let mut actions = Vec::new();
        if self.can_change_images(cx) {
            enum Recovery {
                Switch((String, String)),
                Reattach,
                Remove,
            }
            let mut choices = Vec::new();
            if let Some(pair) = computers {
                choices.push(("attachment-switch", "Switch back", Recovery::Switch(pair)));
            }
            if self.can_reattach_here(cx) {
                choices.push(("attachment-reattach", "Reattach here", Recovery::Reattach));
            }
            choices.push((
                "attachment-remove",
                if single {
                    "Remove image"
                } else {
                    "Remove images"
                },
                Recovery::Remove,
            ));
            for (id, label, recovery) in choices {
                let source = self.remote_destination.clone();
                let destination = self.attachment_destination(cx);
                let previews = self.preview_ids().collect::<Vec<_>>();
                let count = self.images.len();
                actions.push(
                    notice_action(
                        id,
                        label,
                        !matches!(recovery, Recovery::Remove) && actions.is_empty(),
                        window,
                        cx,
                    )
                    .debug_selector(move || id.into())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        // Validate both ends and the displayed selection again at activation.
                        if !this.can_change_images(cx)
                            || !this.attachment_blocked(cx)
                            || this.remote_destination != source
                            || this.attachment_destination(cx) != destination
                            || this.images.len() != count
                            || !this.preview_ids().eq(previews.iter().copied())
                        {
                            return;
                        }
                        match &recovery {
                            Recovery::Switch(pair) => {
                                if this.dashboard_tray.is_none() {
                                    return;
                                }
                                if let Some(hub) = fleet::fleet(cx) {
                                    hub.update(cx, |f, cx| {
                                        f.restore_attachment_computer(source.as_deref(), pair, cx);
                                    });
                                }
                            }
                            Recovery::Reattach => {
                                if !this.can_reattach_here(cx) {
                                    return;
                                }
                                this.remote_destination.clone_from(&destination);
                            }
                            Recovery::Remove => {
                                for index in (0..count).rev() {
                                    this.remove_image(index, window, cx);
                                }
                            }
                        }
                        this.input.focus_handle(cx).focus(window, cx);
                        cx.notify();
                    }))
                    .into_any_element(),
                );
            }
        }
        actions.extend(other);
        Some(compact_notice(
            "attachment-destination",
            StatusKind::Warning,
            title,
            Some(description),
            actions,
            window,
            cx,
        ))
    }
    pub(crate) fn transfer_failed(&mut self, message: &str, cx: &mut Context<Self>) {
        self.remote_rejected = None;
        self.remote_failure = Some(message.to_owned());
        cx.notify();
    }
    pub(crate) fn transfer_rejected(
        &mut self,
        message: &str,
        draft: &RemoteDraft,
        turn: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.transfer_failed(message, cx);
        self.remote_rejected = Some(Box::new(RejectedDraft {
            draft: draft.clone(),
            turn,
        }));
    }

    pub(super) fn rejected_oversize_image(&self, cx: &Context<Self>) -> bool {
        self.images.len() == 1
            && !self.attachment_blocked(cx)
            && self.can_change_images(cx)
            && self
                .remote_failure
                .as_deref()
                .is_some_and(|error| error.contains("Attachments too large"))
            && self
                .remote_rejected
                .as_ref()
                .is_some_and(|rejected| self.matches_remote_draft(&rejected.draft, cx))
    }

    pub(super) fn host_draft_conflict(&self) -> bool {
        self.remote_rejected.is_some()
            && matches!(
                self.remote_failure.as_deref(),
                Some(
                    "Unsent draft on host"
                        | "The host has an unsent draft. Finish it on that computer before sending."
                )
            )
    }

    pub(super) fn can_retry_remote(&self, cx: &gpui::App) -> bool {
        let Some(rejected) = self.remote_rejected.as_ref() else {
            return false;
        };
        if self.host_draft_conflict()
            || self.attachment_blocked(cx)
            || rejected.draft.destination.is_none()
            || self.queue_editor.is_some()
            || !self.matches_remote_draft(&rejected.draft, cx)
        {
            return false;
        }
        if let Some(remote) = &self.remote {
            return remote
                .upgrade()
                .zip(self.remote_target.as_ref())
                .is_some_and(|(panel, target)| {
                    panel.read(cx).can_retry_prompt(target, &rejected.turn)
                });
        }
        self.dashboard_tray.is_none() || fleet::fleet(cx).is_some_and(|f| !f.read(cx).blocked(cx))
    }

    pub(crate) fn has_unsent_input(&self, cx: &gpui::App) -> bool {
        self.dictation.active()
            || !self.input.read(cx).value().is_empty()
            || !self.images.is_empty()
            || !self.remote_files.is_empty()
            || self.reference.is_some()
            || self.pending_image_pastes > 0
            || self.pending_attachment_picker
            || self.queue_editor.is_some()
    }

    pub(super) fn sending_attachments(&self, cx: &Context<Self>) -> bool {
        if let Some(remote) = &self.remote {
            return remote
                .upgrade()
                .is_some_and(|p| p.read(cx).sending_attachments(cx.entity_id()));
        }
        self.dashboard_tray.is_some()
            && fleet::fleet(cx).is_some_and(|f| f.read(cx).sending_attachments(cx.entity_id(), cx))
    }
    pub(super) fn remote_draft(&mut self, cx: &mut Context<Self>) -> Option<RemoteDraft> {
        if self.remote_target.as_ref().is_some_and(|t| t.session == 0)
            || self.sending_attachments(cx)
            || self
                .remote
                .as_ref()
                .and_then(gpui::WeakEntity::upgrade)
                .zip(self.remote_target.as_ref())
                .is_some_and(|(panel, target)| {
                    let panel = panel.read(cx);
                    !panel.matches_session(target) || panel.pending_prompt().is_some()
                })
            || self.pending_image_pastes > 0
            || self.pending_attachment_picker
            || self.attachment_blocked(cx)
        {
            return None;
        }
        let text = self.input.read(cx).value().to_string();
        if text.trim().is_empty()
            && self.images.is_empty()
            && self.remote_files.is_empty()
            && self.reference.is_none()
        {
            return None;
        }
        if self.dashboard_tray.is_some()
            && (self.reference.is_some()
                || self
                    .picked_tokens
                    .iter()
                    .any(|token| token.value.starts_with('@') && text.contains(&token.value)))
        {
            self.attachment_error(
                "Remove local references before sending to another computer.",
                cx,
            );
            return None;
        }
        let prompt = self
            .reference
            .as_ref()
            .map_or_else(|| text.clone(), |r| r.serialize(&text));
        self.remote_failure = None;
        self.remote_rejected = None;
        Some(RemoteDraft {
            destination: self.attachment_destination(cx),
            view: cx.weak_entity(),
            text,
            prompt,
            selection: Arc::new(crate::remote::attachments::Selection {
                files: self.remote_files.clone(),
                images: self.images.clone(),
            }),
        })
    }
    /// A late disk read must never overwrite input or an attachment selection.
    pub(crate) fn restore_remote_draft(
        &mut self,
        mut draft: grove_core::provider::SavedComposerDraft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.remote.is_none()
            || !self.input.read(cx).value().is_empty()
            || self.queue_editor.is_some()
            || !self.images.is_empty()
            || !self.remote_files.is_empty()
            || self.reference.is_some()
            || self.pending_image_pastes > 0
            || self.pending_attachment_picker
        {
            return;
        }
        if let Some(reference) = draft.reference.as_mut() {
            let thread = &self.session.read(cx).state.saved.thread_id;
            reference.thread_id.clone_from(thread);
            for additional in &mut reference.additional {
                additional.thread_id.clone_from(thread);
            }
        }
        if !draft.images.is_empty() {
            self.remote_destination = self.attachment_destination(cx);
        }
        self.images.clone_from(&draft.images);
        self.reference.clone_from(&draft.reference);
        self.previews = self.images.iter().map(|url| image_from_url(url)).collect();
        self.input.update(cx, |input, cx| {
            input.set_value(draft.text.clone(), window, cx);
        });
        self.restore_image_tokens(window, cx);
        self.session.update(cx, |s, cx| {
            s.state.saved.draft = draft.text;
            s.state.saved.draft_images = draft.images.into();
            s.state.saved.draft_reference = draft.reference;
            cx.notify();
        });
        cx.notify();
    }

    pub(crate) fn recover_home_draft(
        &mut self,
        draft: &RemoteDraft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.has_unsent_input(cx) {
            self.recovered_home_drafts.push(draft.clone());
            cx.notify();
            return;
        }
        self.images.clone_from(&draft.selection.images);
        self.remote_files.clone_from(&draft.selection.files);
        self.remote_destination.clone_from(&draft.destination);
        self.previews = self.images.iter().map(|url| image_from_url(url)).collect();
        self.input.update(cx, |input, cx| {
            input.set_value(draft.text.clone(), window, cx);
        });
        self.restore_image_tokens(window, cx);
        self.session.update(cx, |s, cx| {
            s.send(Action::Draft(draft.text.clone()), cx);
            s.send(Action::DraftImages(self.images.clone()), cx);
        });
        cx.notify();
    }

    fn matches_remote_draft(&self, draft: &RemoteDraft, cx: &gpui::App) -> bool {
        self.attachment_destination(cx) == draft.destination
            && self.input.read(cx).value().as_ref() == draft.text
            && self.images == draft.selection.images
            && self.remote_files == draft.selection.files
            && !self.pending_attachment_picker
            && self.pending_image_pastes == 0
            && self
                .reference
                .as_ref()
                .map_or_else(|| draft.text.clone(), |r| r.serialize(&draft.text))
                == draft.prompt
    }

    pub(crate) fn acknowledge_remote(
        &mut self,
        draft: &RemoteDraft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.matches_remote_draft(draft, cx) {
            return;
        }
        self.clear_remote_composer(window, cx);
    }

    pub(super) fn clear_remote_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.remote_rejected = None;
        self.input.update(cx, |i, cx| i.set_value("", window, cx));
        self.remote_failure = None;
        self.remote_files.clear();
        self.remote_destination = None;
        self.images.clear();
        self.previews.clear();
        self.reference = None;
        self.removed_reply = None;
        self.cancel_reference_editor(cx);
        self.session.update(cx, |s, cx| {
            s.send(Action::Draft(String::new()), cx);
            s.send(Action::DraftImages(Vec::new()), cx);
            s.send(Action::DraftReference(None), cx);
        });
        cx.notify();
    }
    pub(super) fn attach_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dashboard_pending
            || self.submitted.is_some()
            || self.pending_attachment_picker
            || self.edit_request_pending
            || self.session.read(cx).state.saved.pending_edit.is_some()
        {
            return;
        }
        self.pending_attachment_picker = true;
        cx.notify();
        let source = self.attachment_destination(cx);
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: true,
            multiple: true,
            prompt: Some("Attach files or folders".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                let _ = this.update_in(cx, |this, _, cx| {
                    this.pending_attachment_picker = false;
                    cx.notify();
                });
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.pending_attachment_picker = false;
                if this.attachment_destination(cx) != source {
                    this.attachment_error("Destination changed. Select the files again.", cx);
                    return;
                }
                this.attach_paths(paths, window, cx);
            });
        })
        .detach();
    }

    /// Picker and native drops share image preparation and draft ownership locks.
    pub(super) fn attach_paths(
        &mut self,
        paths: Vec<std::path::PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dashboard_pending
            || paths.is_empty()
            || self.submitted.is_some()
            || self.pending_attachment_picker
            || self.edit_request_pending
            || self.edit_confirmation.is_some()
            || self.session.read(cx).state.saved.pending_edit.is_some()
            || self
                .queue_editor
                .as_ref()
                .is_some_and(|editor| !editor.loaded || editor.saving)
        {
            return;
        }
        if self.remote.is_some() && self.queue_editor.is_some() {
            self.attachment_error("Remote queue edits preserve the original attachments.", cx);
            return;
        }
        if self.attachment_blocked(cx) {
            return;
        }
        let destination = self.attachment_destination(cx);
        let remote = destination.is_some();
        self.set_composer_collapsed(false, cx);
        self.pending_attachment_picker = true;
        let editor = self.queue_editor.as_ref().map(|editor| editor.id);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let attachments = cx
                .background_executor()
                .spawn(async move {
                    let mut files = Vec::new();
                    let mut references = Vec::new();
                    let mut images = Vec::new();
                    let mut image_budget = 20 * 1024 * 1024;
                    for path in paths {
                        let format = path
                            .extension()
                            .and_then(|extension| extension.to_str())
                            .and_then(|extension| match extension.to_lowercase().as_str() {
                                "png" => Some(gpui::ImageFormat::Png),
                                "jpg" | "jpeg" => Some(gpui::ImageFormat::Jpeg),
                                "webp" => Some(gpui::ImageFormat::Webp),
                                "gif" => Some(gpui::ImageFormat::Gif),
                                "tiff" | "tif" => Some(gpui::ImageFormat::Tiff),
                                "bmp" => Some(gpui::ImageFormat::Bmp),
                                _ => None,
                            });
                        if remote {
                            let meta =
                                fs_err::symlink_metadata(&path).map_err(|e| e.to_string())?;
                            if meta.is_dir() {
                                // Retain the folder glyph without probing the filesystem while rendering.
                                files.push(path.join(""));
                                continue;
                            }
                            if !meta.is_file() {
                                return Err(
                                    "Only regular files and folders can be attached.".to_owned()
                                );
                            }
                            if format.is_some() {
                                if images.len() >= 10 || meta.len() > image_budget {
                                    return Err("Attach up to 10 images, totaling at most 20 MiB."
                                        .to_owned());
                                }
                                image_budget -= meta.len();
                            }
                        }
                        if let Some(format) = format {
                            if let Ok(bytes) = fs_err::read(&path) {
                                images.push(gpui::Image::from_bytes(format, bytes));
                                continue;
                            }
                        }
                        if remote {
                            files.push(path);
                        } else {
                            references.push(format!("@{}", path.display()));
                        }
                    }
                    Ok((references.join("\n"), images, files))
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.pending_attachment_picker = false;
                if this.submitted.is_some()
                    || this.edit_request_pending
                    || this.session.read(cx).state.saved.pending_edit.is_some()
                    || this.queue_editor.as_ref().map(|editor| editor.id) != editor
                {
                    return;
                }
                if this.attachment_destination(cx) != destination || this.attachment_blocked(cx) {
                    this.attachment_error("Destination changed. Select the files again.", cx);
                    return;
                }
                let (references, images, files) = match attachments {
                    Ok(values) => values,
                    Err(error) => {
                        this.attachment_error(&error, cx);
                        return;
                    }
                };
                if !files.is_empty() {
                    this.remote_destination = destination;
                    for f in files {
                        if !this.remote_files.contains(&f) {
                            this.remote_files.push(f);
                        }
                    }
                }
                if !images.is_empty() {
                    this.paste_images(images, window, cx);
                }
                if !references.is_empty() {
                    let mut start = this.input.read(cx).cursor() + 1;
                    this.input.update(cx, |input, cx| {
                        input.insert(format!(" {references} "), window, cx);
                    });
                    // Keep the origin of local path inserts across Home destination changes.
                    if this.dashboard_tray.is_some() {
                        for value in references.split('\n') {
                            let end = start + value.len();
                            let decoration = this.input.update(cx, |input, cx| {
                                input.create_decorations_collection(
                                    vec![TextDecoration::new(
                                        start..end,
                                        gpui::HighlightStyle::default(),
                                    )],
                                    cx,
                                )
                            });
                            this.picked_tokens.push(ComposerToken {
                                value: value.into(),
                                decoration,
                            });
                            start = end + 1;
                        }
                    }
                }
                let text = this.input.read(cx).value().to_string();
                if this.queue_editor.is_none() {
                    this.session
                        .update(cx, |session, cx| session.send(Action::Draft(text), cx));
                }
                this.input.focus_handle(cx).focus(window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn restore_image_tokens(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.validate_picked_tokens(cx);
        let text = self.input.read(cx).value();
        for number in 1..=self.images.len() {
            let value = format!("Image {number}");
            for (start, _) in text.match_indices(&value) {
                let range = start..start + value.len();
                if text[..range.start]
                    .chars()
                    .next_back()
                    .is_some_and(|c| !c.is_whitespace())
                    || text[range.end..]
                        .chars()
                        .next()
                        .is_some_and(|c| !c.is_whitespace())
                    || self.picked_tokens.iter().any(|token| {
                        token.value == value && token.decoration.get_ranges(cx).contains(&range)
                    })
                {
                    continue;
                }
                let decoration = self.input.update(cx, |input, cx| {
                    input.create_decorations_collection(
                        vec![TextDecoration::new(
                            range,
                            gpui::HighlightStyle {
                                background_color: Some(c::BG_HL()),
                                underline: Some(gpui::UnderlineStyle {
                                    thickness: rpx(COMPOSER_TOKEN_UNDERLINE)
                                        .to_pixels(window.rem_size()),
                                    color: Some(c::BORDER_STRONG()),
                                    ..Default::default()
                                }),
                                ..Default::default()
                            },
                        )],
                        cx,
                    )
                });
                self.picked_tokens.push(ComposerToken {
                    value: value.clone(),
                    decoration,
                });
            }
        }
    }

    pub(super) fn remove_image(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dashboard_pending {
            return;
        }
        let mut edits = Vec::new();
        for token in &self.picked_tokens {
            if let Some(number) = token
                .value
                .strip_prefix("Image ")
                .and_then(|n| n.parse::<usize>().ok())
            {
                if number > index {
                    if let Some(range) = token.decoration.get_ranges(cx).first().cloned() {
                        edits.push((
                            range,
                            if number == index + 1 {
                                String::new()
                            } else {
                                format!("Image {}", number - 1)
                            },
                        ));
                    }
                }
            }
        }
        edits.sort_by_key(|(range, _)| std::cmp::Reverse(range.start));
        self.input.update(cx, |input, cx| {
            for (range, replacement) in edits {
                input.set_selected_range(range, cx);
                input.replace(replacement, window, cx);
            }
        });
        self.images.remove(index);
        if index < self.previews.len() {
            self.previews.remove(index);
        }
        self.restore_image_tokens(window, cx);
        let text = self.input.read(cx).value().to_string();
        if self.queue_editor.is_none() {
            self.session
                .update(cx, |session, cx| session.send(Action::Draft(text), cx));
        }
        self.persist_images(cx);
    }

    fn persist_images(&mut self, cx: &mut Context<Self>) {
        if self.queue_editor.is_some() {
            cx.notify();
            return;
        }
        self.session.update(cx, |session, cx| {
            session.send(Action::DraftImages(self.images.clone()), cx);
        });
        cx.notify();
    }

    pub(super) fn paste_images(
        &mut self,
        images: Vec<gpui::Image>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.paste_shared_images(images.into_iter().map(Arc::new).collect(), window, cx);
    }
    pub(super) fn paste_shared_images(
        &mut self,
        images: Vec<Arc<gpui::Image>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dashboard_pending || self.submitted.is_some() {
            return;
        }
        let editor = self.queue_editor.as_ref().map(|editor| editor.id);
        if self.remote.is_some() && self.queue_editor.is_some() {
            self.attachment_error("Remote queue edits preserve the original attachments.", cx);
            return;
        }
        if self.attachment_blocked(cx) {
            return;
        }
        let destination = self.attachment_destination(cx);
        let cursor = self.input.read(cx).cursor();
        let original = self.input.read(cx).value();
        let previous = original[..cursor]
            .char_indices()
            .next_back()
            .map(|(offset, _)| offset);
        let anchor = previous.map(|start| {
            self.input.update(cx, |input, cx| {
                input.create_decorations_collection(
                    vec![TextDecoration::new(
                        start..cursor,
                        gpui::HighlightStyle::default(),
                    )],
                    cx,
                )
            })
        });
        self.pending_image_pastes += 1;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { prepare_images(images) })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.pending_image_pastes -= 1;
                if this.queue_editor.as_ref().map(|editor| editor.id) != editor
                    || this.attachment_destination(cx) != destination
                    || this.attachment_blocked(cx)
                {
                    if let Some(anchor) = &anchor {
                        anchor.clear(cx);
                    }
                    cx.notify();
                    return;
                }
                match result {
                    Ok(images) => {
                        let size = this.images.iter().map(String::len).sum::<usize>()
                            + images.iter().map(|(url, _)| url.len()).sum::<usize>();
                        if this.images.len() + images.len() > 10 || size > 20 * 1024 * 1024 {
                            this.session.update(cx, |session, cx| {
                                session.state.error =
                                    Some("Attach up to 10 images, totaling at most 20 MiB.".into());
                                cx.notify();
                            });
                        } else {
                            this.remote_destination = destination;
                            let selection = this.input.read(cx).selected_range();
                            let insertion = anchor
                                .as_ref()
                                .and_then(|anchor| {
                                    anchor.get_ranges(cx).first().map(|range| range.end)
                                })
                                .unwrap_or(0)
                                .min(this.input.read(cx).value().len());
                            this.input.update(cx, |input, cx| {
                                input.set_selected_range(insertion..insertion, cx);
                            });
                            let mut inserted = 0;
                            for (url, image) in images {
                                let value = format!("Image {}", this.images.len() + 1);
                                let start = this.input.read(cx).cursor();
                                let prefix = if start > 0
                                    && !this.input.read(cx).value()[..start]
                                        .ends_with(char::is_whitespace)
                                {
                                    " "
                                } else {
                                    ""
                                };
                                this.input.update(cx, |input, cx| {
                                    input.insert(format!("{prefix}{value} "), window, cx);
                                });
                                let start = start + prefix.len();
                                let decoration = this.input.update(cx, |input, cx| {
                                    input.create_decorations_collection(
                                        vec![TextDecoration::new(
                                            start..start + value.len(),
                                            gpui::HighlightStyle {
                                                background_color: Some(c::BG_HL()),
                                                underline: Some(gpui::UnderlineStyle {
                                                    thickness: rpx(COMPOSER_TOKEN_UNDERLINE)
                                                        .to_pixels(window.rem_size()),
                                                    color: Some(c::BORDER_STRONG()),
                                                    ..Default::default()
                                                }),
                                                ..Default::default()
                                            },
                                        )],
                                        cx,
                                    )
                                });
                                inserted += prefix.len() + value.len() + 1;
                                this.picked_tokens.push(ComposerToken { value, decoration });
                                this.previews.push(Some(image));
                                this.images.push(url);
                            }
                            if selection != (cursor..cursor) {
                                let shift = |offset| {
                                    if offset >= insertion {
                                        offset + inserted
                                    } else {
                                        offset
                                    }
                                };
                                this.input.update(cx, |input, cx| {
                                    input.set_selected_range(
                                        shift(selection.start)..shift(selection.end),
                                        cx,
                                    );
                                });
                            }
                            let text = this.input.read(cx).value().to_string();
                            if this.queue_editor.is_none() {
                                this.session.update(cx, |session, cx| {
                                    session.send(Action::Draft(text), cx);
                                });
                            }
                            this.persist_images(cx);
                        }
                    }
                    Err(error) => this.session.update(cx, |session, cx| {
                        session.state.error = Some(error);
                        cx.notify();
                    }),
                }
                if let Some(anchor) = &anchor {
                    anchor.clear(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
}

fn prepare_images(
    images: Vec<Arc<gpui::Image>>,
) -> Result<Vec<(String, Arc<gpui::Image>)>, String> {
    use std::io::Cursor;
    if images.len() > 10
        || images
            .iter()
            .map(|image| image.bytes().len())
            .sum::<usize>()
            > 20 * 1024 * 1024
    {
        return Err("Attach up to 10 images, totaling at most 20 MiB.".into());
    }
    images
        .into_iter()
        .map(|image| {
            let format = match image.format {
                gpui::ImageFormat::Png => image::ImageFormat::Png,
                gpui::ImageFormat::Jpeg => image::ImageFormat::Jpeg,
                gpui::ImageFormat::Webp => image::ImageFormat::WebP,
                gpui::ImageFormat::Gif => image::ImageFormat::Gif,
                gpui::ImageFormat::Tiff => image::ImageFormat::Tiff,
                gpui::ImageFormat::Bmp => image::ImageFormat::Bmp,
                _ => return Err("Paste a PNG, JPEG, WebP, GIF, TIFF, or BMP image.".into()),
            };
            let mut reader = image::ImageReader::with_format(Cursor::new(image.bytes()), format);
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(8192);
            limits.max_image_height = Some(8192);
            limits.max_alloc = Some(128 * 1024 * 1024);
            reader.limits(limits);
            let decoded = reader
                .decode()
                .map_err(|error| format!("Couldn't read pasted image: {error}"))?;
            let image = if matches!(
                image.format,
                gpui::ImageFormat::Tiff | gpui::ImageFormat::Bmp
            ) {
                let mut bytes = Cursor::new(Vec::new());
                decoded
                    .write_to(&mut bytes, image::ImageFormat::Png)
                    .map_err(|error| format!("Couldn't prepare pasted image: {error}"))?;
                Arc::new(gpui::Image::from_bytes(
                    gpui::ImageFormat::Png,
                    bytes.into_inner(),
                ))
            } else {
                image
            };
            let mut url = format!("data:{};base64,", image.format.mime_type());
            url.reserve(image.bytes().len().div_ceil(3) * 4);
            STANDARD.encode_string(image.bytes(), &mut url);
            Ok((url, image))
        })
        .collect()
}

pub(super) fn image_from_url(url: &str) -> Option<Arc<gpui::Image>> {
    let (mime, encoded) = url.strip_prefix("data:")?.split_once(";base64,")?;
    let format = gpui::ImageFormat::from_mime_type(mime)?;
    Some(Arc::new(gpui::Image::from_bytes(
        format,
        STANDARD.decode(encoded).ok()?,
    )))
}
