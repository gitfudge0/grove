//! Conversation rewind confirmation and saved draft recovery.

use super::{
    c, codex, form_action, image_from_url, rpx, Action, Cell, CodexView, Disableable, Rc,
    RewindConfirmation,
};
use crate::views::tokens::{
    ICON_SM, MODAL_W_SM, RADIUS_GROUP, RADIUS_PANEL, SPACE_2XL, SPACE_LG, TEXT_SMALL, TEXT_TITLE,
};
use gpui::prelude::{
    InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled,
};
use gpui::{div, App, Context, Focusable, Window};

impl CodexView {
    pub(crate) fn remote_message_draft(
        item: &serde_json::Value,
    ) -> grove_core::provider::SavedComposerDraft {
        let text = codex::item_text(item);
        let (reference, text) = match codex::ReferenceDraft::parse_prompt(&text) {
            Some((reference, shared)) => (Some(reference), shared.to_owned()),
            None => (None, text),
        };
        grove_core::provider::SavedComposerDraft {
            id: crate::remote::random(),
            text,
            images: item["content"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|part| {
                    part["url"]
                        .as_str()
                        .filter(|u| u.starts_with("data:image/"))
                        .map(str::to_owned)
                })
                .collect(),
            reference,
        }
    }
    pub(crate) fn cancel_remote_rewind(&mut self) {
        self.remote_rewind = None;
    }

    pub(in crate::views) fn edit_confirmation_open(&self) -> bool {
        self.edit_confirmation.is_some()
    }

    pub(super) fn sync_composer_before_rewind(&self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().to_string();
        let images = self.images.clone();
        let reference = self.reference.clone();
        self.session.update(cx, |session, cx| {
            session.send(Action::Draft(text), cx);
            session.send(Action::DraftImages(images), cx);
            session.send(Action::DraftReference(reference), cx);
        });
    }

    pub(super) fn load_restored_composer(
        &mut self,
        state: &codex::Snapshot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.images.clone_from(&state.saved.draft_images);
        self.previews = self.images.iter().map(|url| image_from_url(url)).collect();
        self.cancel_reference_editor(cx);
        self.removed_reply = None;
        self.reference.clone_from(&state.saved.draft_reference);
        self.reference_expanded = false;
        self.picked_tokens.clear();
        self.input.update(cx, |input, cx| {
            input.set_value(state.saved.draft.clone(), window, cx);
        });
        self.input.focus_handle(cx).focus(window, cx);
    }

    fn cancel_rewind(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(target) = self.edit_confirmation.take() {
            window.focus(&target.source_focus, cx);
        }
        cx.notify();
    }

    pub(super) fn apply_remote_rewind(
        &mut self,
        draft: grove_core::provider::SavedComposerDraft,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let previous = grove_core::provider::SavedComposerDraft {
            id: crate::remote::random(),
            text: self.input.read(cx).value().to_string(),
            images: self.images.clone(),
            reference: self.reference.clone(),
        };
        self.session.update(cx, |s, cx| {
            s.state.saved.rewind_drafts.retain(|d| d.id != draft.id);
            if !previous.text.is_empty()
                || !previous.images.is_empty()
                || previous.reference.is_some()
            {
                s.state.saved.rewind_drafts.push(previous);
            }
            s.state.saved.draft = draft.text;
            s.state.saved.draft_images = draft.images.into();
            s.state.saved.draft_reference = draft.reference;
            cx.notify();
        });
        let state = self.session.read(cx).state.shared();
        self.load_restored_composer(&state, window, cx);
    }
    pub(super) fn edit_available(&self, index: usize, cx: &App) -> Result<bool, String> {
        let state = &self.session.read(cx).state;
        if let Some(remote) = &self.remote {
            let id = state
                .saved
                .items
                .get(index)
                .and_then(|i| i["id"].as_str())
                .unwrap_or_default();
            return remote
                .upgrade()
                .zip(self.remote_target.as_ref())
                .and_then(|(p, t)| p.read(cx).checkpoint(t, id))
                .ok_or_else(|| "This turn has no available host checkpoint.".into());
        }
        state.rewind_target(index).map(|c| c.files.is_some())
    }
    fn rewind_files_unavailable(&self, index: usize, cx: &App) -> Option<String> {
        let state = &self.session.read(cx).state;
        if self.remote.is_some() {
            return (!self.edit_available(index, cx).unwrap_or(false))
                .then(|| "No authorized workspace checkpoint is available.".into());
        }
        if let Some(reason) = state.rewind_files_unavailable(index) {
            return Some(reason);
        }
        let Some(runtime) = &self.script_runtime else {
            return Some(
                "Workspace ownership is unavailable. You can rewind and keep the files.".into(),
            );
        };
        let registry = runtime.read(cx).registry.read(cx);
        let roots = state.rewind_target(index).ok()?.files?.roots().clone();
        for other in registry.all() {
            if registry
                .codex(other.id)
                .is_some_and(|session| *session == self.session)
            {
                continue;
            }
            for path in std::iter::once(other.wt_path.as_str())
                .chain(other.context_roots.iter().map(|root| root.wt_path.as_str()))
            {
                let Ok(path) = std::path::Path::new(path).canonicalize() else {
                    continue;
                };
                let other_roots =
                    grove_core::checkpoint::repository_roots(std::slice::from_ref(&path))
                        .unwrap_or_else(|_| vec![path]);
                if roots.iter().any(|root| {
                    other_roots
                        .iter()
                        .any(|path| path.starts_with(root) || root.starts_with(path))
                }) {
                    return Some(
                        "Another session uses this worktree. You can rewind and keep the files."
                            .into(),
                    );
                }
            }
        }
        None
    }

    fn commit_rewind(&mut self, restore_files: bool, cx: &mut Context<Self>) {
        let Some(target) = self.edit_confirmation.as_ref() else {
            return;
        };
        let state = &self.session.read(cx).state;
        let error = if target.thread_id != state.saved.thread_id {
            Some("This conversation changed; select Edit again.".to_string())
        } else if restore_files {
            self.rewind_files_unavailable(target.index, cx)
        } else {
            None
        };
        if let Some(error) = error {
            self.session.update(cx, |session, cx| {
                session.state.error = Some(error);
                cx.notify();
            });
            return;
        }
        if self.remote.is_some() {
            let id = target.message_id.clone();
            let item = &state.saved.items[target.index];
            let draft = Self::remote_message_draft(item);
            self.edit_confirmation = None;
            self.remote_rewind = Some((id.clone(), draft));
            self.session_command(
                crate::remote::SessionCommand::Rewind {
                    id,
                    files: restore_files,
                },
                cx,
            );
            if self.session.read(cx).state.error.is_some() {
                self.remote_rewind = None;
            }
            return;
        }
        let reservation = if restore_files {
            let roots = state
                .rewind_target(target.index)
                .ok()
                .and_then(|target| target.files)
                .map_or_default(|files| files.roots());
            match grove_core::checkpoint::acquire_restore(&roots) {
                Ok(reservation) => Some(reservation),
                Err(error) => {
                    self.session.update(cx, |session, cx| {
                        session.state.error = Some(error);
                        cx.notify();
                    });
                    return;
                }
            }
        } else {
            None
        };
        let Some(target) = self.edit_confirmation.take() else {
            return;
        };
        self.sync_composer_before_rewind(cx);
        self.edit_request_pending = true;
        self.rewind_attempt = Some(self.session.read(cx).state.rewind_attempts);
        self.session.update(cx, |session, cx| {
            session.state.clear_error();
            let action = if let Some(reservation) = reservation {
                Action::RewindMessageReserved {
                    index: target.index,
                    message_id: target.message_id,
                    reservation,
                }
            } else {
                Action::RewindMessage {
                    index: target.index,
                    message_id: target.message_id,
                    restore_files: false,
                }
            };
            session.send(action, cx);
        });
        cx.notify();
    }

    pub(super) fn render_edit_confirmation(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let pane = Rc::new(Cell::new(gpui::Bounds::default()));
        let measure_pane = pane.clone();
        let Some(target) = self.edit_confirmation.as_ref() else {
            return div().into_any_element();
        };
        let source = target.source_bounds.clone();
        let paint_source = source.clone();
        let source_viewport = self.scroll.clone();
        let unavailable = target.files_unavailable.clone();
        let restore_disabled = unavailable.is_some();
        let dialog = div()
            .id("codex-edit-confirmation")
            .debug_selector(|| "codex-edit-confirmation".into())
            .role(gpui::Role::Dialog)
            .aria_label("edit from here?")
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    this.cancel_rewind(window, cx);
                    cx.stop_propagation();
                } else if event.keystroke.key == "tab" {
                    let mut handles = vec![&this.edit_cancel_focus, &this.edit_keep_focus];
                    if this.edit_confirmation.as_ref().is_some_and(|target| target.files_unavailable.is_none()) {
                        handles.push(&this.edit_confirm_focus);
                    }
                    let current = handles.iter().position(|handle| handle.is_focused(window)).unwrap_or(0);
                    let next = if event.keystroke.modifiers.shift { (current + handles.len() - 1) % handles.len() } else { (current + 1) % handles.len() };
                    window.focus(handles[next], cx);
                    cx.stop_propagation();
                }
            }))
            .flex().flex_col().gap(rpx(SPACE_LG))
            .p(rpx(SPACE_2XL)).rounded(rpx(RADIUS_GROUP))
            .border_1().border_color(c::BORDER()).bg(c::SURFACE_RAISED())
            .child(div().text_size(rpx(TEXT_TITLE)).child("edit from here?"))
            .child(div().text_size(rpx(TEXT_SMALL)).text_color(c::FG_DIM()).child(
                "This message and all later replies will be removed. The message returns to the composer for editing and sending. Your current draft will be saved separately."
            ))
            .child(div().text_size(rpx(TEXT_SMALL)).text_color(c::FG_DIM()).child(unavailable.unwrap_or_else(||
                "Restoring files also removes later changes you made in these worktrees. Ignored files, commits, and staged changes stay as they are.".into()
            )))
            .child(super::super::components::form_actions()
                .child(form_action("codex-cancel-edit", "Cancel", false, window, cx)
                    .icon(gpui_component::Icon::default().path("icons/close.svg").size(rpx(ICON_SM)))
                    .with_focus_handle(self.edit_cancel_focus.clone())
                    .debug_selector(|| "codex-cancel-edit".into())
                    .on_click(cx.listener(|this, _, window, cx| this.cancel_rewind(window, cx))))
                .child(form_action("codex-keep-files", "Keep files", false, window, cx)
                    .icon(gpui_component::Icon::default().path("icons/restore.svg").size(rpx(ICON_SM)))
                    .with_focus_handle(self.edit_keep_focus.clone())
                    .debug_selector(|| "codex-keep-files".into())
                    .on_click(cx.listener(|this, _, _, cx| this.commit_rewind(false, cx))))
                .child(form_action("codex-confirm-edit", "Restore files", true, window, cx)
                    .icon(gpui_component::Icon::default().path("icons/restore.svg").size(rpx(ICON_SM)))
                    .disabled(restore_disabled)
                    .with_focus_handle(self.edit_confirm_focus.clone())
                    .debug_selector(|| "codex-confirm-edit".into())
                    .on_click(cx.listener(|this, _, _, cx| this.commit_rewind(true, cx)))))
            .into_any_element();
        gpui::deferred(
            div()
                .id("codex-edit-confirmation-overlay")
                .debug_selector(|| "codex-edit-confirmation-overlay".into())
                .absolute()
                .inset_0()
                .occlude()
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    gpui::canvas(
                        move |bounds, _, _| {
                            measure_pane.set(bounds);
                        },
                        move |bounds, (), window, _| {
                            let aperture = paint_source
                                .get()
                                .intersect(&source_viewport.bounds())
                                .intersect(&bounds);
                            paint_confirmation_veil(bounds, aperture, window);
                        },
                    )
                    .absolute()
                    .inset_0(),
                )
                .child(gpui::deferred(EditConfirmationTray {
                    panel: Some(dialog),
                    placed: None,
                    pane,
                    source,
                    scroll: self.scroll.clone(),
                    source_anchor: target.source_anchor.clone(),
                    owner: cx.entity().downgrade(),
                })),
        )
        .into_any_element()
    }

    pub(super) fn request_edit_item(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(index) = self.source_item_index(id, cx) {
            self.request_edit(index, window, cx);
        }
    }

    pub(super) fn request_edit(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.transcript_only()
            || self.edit_request_pending
            || self.queue_editor.is_some()
            || self.submitted.is_some()
            || self.pending_image_pastes > 0
            || self.pending_attachment_picker
        {
            return;
        }
        let state = &self.session.read(cx).state;
        match self.edit_available(index, cx) {
            Ok(_) => {
                let id = state.saved.items[index]["id"]
                    .as_str()
                    .unwrap_or("")
                    .to_owned();
                let key = format!(
                    "{}:{id}",
                    state.saved.thread_id.as_deref().unwrap_or_default()
                );
                let source_bounds = self
                    .message_action_bounds
                    .get(&key)
                    .cloned()
                    .unwrap_or_default();
                let source_focus = self
                    .message_focus
                    .get(&format!("{key}:edit"))
                    .cloned()
                    .unwrap_or_else(|| self.input.focus_handle(cx));
                let files_unavailable = self.rewind_files_unavailable(index, cx);
                self.edit_confirmation = Some(RewindConfirmation {
                    index,
                    message_id: id,
                    thread_id: state.saved.thread_id.clone(),
                    source_bounds,
                    source_anchor: gpui::ScrollAnchor::for_handle(self.scroll.clone()),
                    source_focus,
                    files_unavailable,
                });
                self.smooth_follow = false;
                self.close_menu(cx);
                window.focus(&self.edit_cancel_focus, cx);
                cx.notify();
            }
            Err(error) => self.session.update(cx, |session, cx| {
                session.state.error = Some(error);
                cx.notify();
            }),
        }
    }
}

/// Paint a visual source aperture without creating any pointer hit-test hole.
fn paint_confirmation_veil(
    pane: gpui::Bounds<gpui::Pixels>,
    source: gpui::Bounds<gpui::Pixels>,
    window: &mut Window,
) {
    if source.is_empty() {
        window.paint_quad(gpui::fill(pane, c::QUIET_VEIL()));
        return;
    }
    for (left, top, right, bottom) in [
        (pane.left(), pane.top(), pane.right(), source.top()),
        (pane.left(), source.bottom(), pane.right(), pane.bottom()),
        (pane.left(), source.top(), source.left(), source.bottom()),
        (source.right(), source.top(), pane.right(), source.bottom()),
    ] {
        if right > left && bottom > top {
            window.paint_quad(gpui::fill(
                gpui::Bounds::from_corners(gpui::point(left, top), gpui::point(right, bottom)),
                c::QUIET_VEIL(),
            ));
        }
    }
    let mut outline = gpui::outline(source, c::BORDER_STRONG(), gpui::BorderStyle::default());
    outline.corner_radii = rpx(RADIUS_PANEL).to_pixels(window.rem_size()).into();
    window.paint_quad(outline);
}

/// Deferred after the message action's canvas, so resize and scrolling use this frame's
/// source geometry. The independently constrained panel cannot leave the pane.
struct EditConfirmationTray {
    panel: Option<gpui::AnyElement>,
    placed: Option<gpui::AnyElement>,
    pane: Rc<Cell<gpui::Bounds<gpui::Pixels>>>,
    source: Rc<Cell<gpui::Bounds<gpui::Pixels>>>,
    scroll: gpui::ScrollHandle,
    source_anchor: gpui::ScrollAnchor,
    owner: gpui::WeakEntity<CodexView>,
}
impl gpui::Element for EditConfirmationTray {
    type RequestLayoutState = ();
    type PrepaintState = ();
    fn id(&self) -> Option<gpui::ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&gpui::GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (gpui::LayoutId, ()) {
        (
            window.request_layout(
                gpui::Style {
                    position: gpui::Position::Absolute,
                    ..Default::default()
                },
                std::iter::empty(),
                cx,
            ),
            (),
        )
    }
    fn prepaint(
        &mut self,
        _: Option<&gpui::GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        _: gpui::Bounds<gpui::Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let pane = self.pane.get();
        let source = self
            .source
            .get()
            .intersect(&self.scroll.bounds())
            .intersect(&pane);
        if source.is_empty() {
            // Keep the blocker in place, reveal the initiating action, then
            // attach on the next frame rather than showing a detached fallback.
            self.source_anchor.scroll_to(window, cx);
            let owner = self.owner.clone();
            window.on_next_frame(move |_, cx| {
                let _ = owner.update(cx, |_, cx| cx.notify());
            });
            return;
        }
        let margin = rpx(SPACE_LG).to_pixels(window.rem_size());
        let above = source.center().y >= pane.center().y;
        let available_height = if above {
            source.top() - pane.top() - margin
        } else {
            pane.bottom() - source.bottom() - margin
        };
        let width = rpx(MODAL_W_SM)
            .to_pixels(window.rem_size())
            .min(source.right() - pane.left() - margin)
            .max(gpui::px(0.));
        let Some(panel) = self.panel.take() else {
            return;
        };
        let panel = div()
            .id("codex-edit-confirmation-scroll")
            .w(width)
            .max_h(available_height.max(gpui::px(0.)))
            .overflow_y_scroll()
            .child(panel);
        let mut anchored = gpui::anchored()
            .position_mode(gpui::AnchoredPositionMode::Window)
            .anchor(if above {
                gpui::Anchor::BottomRight
            } else {
                gpui::Anchor::TopRight
            })
            .position(gpui::point(
                source.right(),
                if above { source.top() } else { source.bottom() },
            ))
            .child(panel)
            .into_any_element();
        anchored.prepaint_as_root(
            gpui::Point::default(),
            gpui::size(
                gpui::AvailableSpace::Definite(pane.size.width),
                gpui::AvailableSpace::Definite(pane.size.height),
            ),
            window,
            cx,
        );
        self.placed = Some(anchored);
    }
    fn paint(
        &mut self,
        _: Option<&gpui::GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        _: gpui::Bounds<gpui::Pixels>,
        (): &mut (),
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if let Some(panel) = &mut self.placed {
            panel.paint(window, cx);
        }
    }
}
