//! Publish and reopen saved change analyses in their retained conversation's HTML viewer.
use super::*;
use crate::views::inline_html::WorkflowAction;
use grove_core::{artifacts::FileOpening, change_artifacts::ResultDocument, visuals::Reference};
use std::sync::Arc;

#[derive(Default)]
pub(super) struct Documents {
    sessions: HashMap<SessionId, Publication>,
    catalog: Option<Entity<crate::views::inline_html::HtmlSession>>,
}
struct Publication {
    document: ResultDocument,
    reference: Option<Reference>,
    error: Option<String>,
    _actions: gpui::Subscription,
}
fn same(a: &ResultDocument, b: &ResultDocument) -> bool {
    match (a, b) {
        (ResultDocument::Review(l), ResultDocument::Review(r)) => Arc::ptr_eq(l, r),
        (ResultDocument::Description(l), ResultDocument::Description(r)) => Arc::ptr_eq(l, r),
        _ => false,
    }
}
impl Sidebar {
    pub(super) fn retry_change_publication(&mut self, owner: Option<SessionId>) {
        if let Some(id) = owner {
            if self
                .change_artifacts
                .sessions
                .get(&id)
                .is_some_and(|state| state.error.is_some())
            {
                self.change_artifacts.sessions.remove(&id);
            }
        }
    }
    pub(super) fn sync_change_documents(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Selection::Session(id)) = self.selection else {
            return;
        };
        let Some((owner, document, open)) = self
            .review_document()
            .filter(|(owner, _, _)| *owner == id)
            .or_else(|| {
                self.description_document()
                    .filter(|(owner, _, _)| *owner == id)
            })
        else {
            return;
        };
        let Some(session) = self
            .runtime
            .read(cx)
            .registry
            .read(cx)
            .codex(owner)
            .cloned()
        else {
            return;
        };
        if !self.codex_views.contains_key(&id) {
            // A generated result may complete before the conversation canvas has mounted.
            self.terminal_content(id, false, window, cx);
        }
        let Some(html) = self
            .codex_views
            .get(&id)
            .map(|view| view.read(cx).html.clone())
        else {
            return;
        };
        let freshness = match &document {
            ResultDocument::Review(_) => self.review_document_status(cx),
            ResultDocument::Description(_) => self.description_document_status(cx),
        };
        let cache = &mut self.change_artifacts.sessions;
        if let Some(state) = cache.get(&id).filter(|old| same(&old.document, &document)) {
            if let Some(reference) = &state.reference {
                let status=match freshness {
                    Some(Ok(true))=>"Snapshot is current".to_owned(),
                    Some(Ok(false))=>"The source has changed since this snapshot. Regenerate to update the artifact.".to_owned(),
                    Some(Err(error))=>format!("Could not verify this snapshot: {error}"),
                    None=>"Checking the current snapshot…".to_owned(),
                };
                html.update(cx, |html, cx| {
                    html.set_workflow_status(reference, status, cx)
                });
            }
            if open {
                if let Some(reference) = &state.reference {
                    html.update(cx, |html, cx| html.open_published(reference, window, cx));
                    self.hide_review();
                    self.dismiss_description();
                } else if let Some(error) = state.error.clone() {
                    self.hide_review();
                    self.dismiss_description();
                    self.runtime
                        .read(cx)
                        .toast
                        .clone()
                        .update(cx, |toast, cx| toast.set_error(error, cx));
                }
            }
            return;
        }
        let subscription = cx.subscribe_in(
            &html,
            window,
            move |this, _, event: &WorkflowAction, window, cx| {
                this.handle_change_document_action(id, event, window, cx)
            },
        );
        cache.insert(
            id,
            Publication {
                document: document.clone(),
                reference: None,
                error: None,
                _actions: subscription,
            },
        );
        let saved = session.read(cx).state.saved.clone();
        cx.spawn(async move |this, cx| {
            let source = document.clone();
            let result = cx
                .background_spawn(async move { source.reopen(&saved) })
                .await;
            let _ = this.update(cx, |this, cx| {
                let Some(state) = this
                    .change_artifacts
                    .sessions
                    .get_mut(&id)
                    .filter(|p| same(&p.document, &document))
                else {
                    return;
                };
                match result {
                    Ok(reference) => {
                        let saved = &session.read(cx).state.saved;
                        if reference.scope == grove_core::visuals::digest(saved.key.as_bytes())
                            && saved.items.iter().any(|item| {
                                item["type"] == "agentMessage" && item["id"] == reference.item_id
                            })
                            && !saved
                                .visuals
                                .iter()
                                .any(|r| r.publication_id == reference.publication_id)
                        {
                            session.update(cx, |s, cx| {
                                s.send(
                                    grove_core::codex::Action::AttachChangeArtifact(
                                        reference.clone(),
                                    ),
                                    cx,
                                )
                            });
                        }
                        state.reference = Some(reference);
                    }
                    Err(error) => {
                        state.error = Some(format!("Could not publish the saved artifact: {error}"))
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn handle_change_document_action(
        &mut self,
        id: SessionId,
        event: &WorkflowAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.selection != Some(Selection::Session(id)) {
            return;
        }
        let Some(publication) = self
            .change_artifacts
            .sessions
            .get(&id)
            .filter(|p| p.reference.as_ref() == Some(&event.reference))
        else {
            return;
        };
        let Some((_, current, _)) = self
            .review_document()
            .or_else(|| self.description_document())
        else {
            return;
        };
        if !same(&current, &publication.document) {
            return;
        }
        let Some(session) = self.runtime.read(cx).registry.read(cx).codex(id).cloned() else {
            return;
        };
        let session_key = session.read(cx).state.saved.key.clone();
        if event.reference.scope != grove_core::visuals::digest(session_key.as_bytes()) {
            return;
        }
        let action = event.action.clone();
        let response = event.response.clone();
        let reference = event.reference.clone();
        let document = current.clone();
        cx.spawn_in(window, async move |this, cx| {
            let check = cx
                .background_spawn(async move { document.verify_owner(&session_key) })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.selection != Some(Selection::Session(id))
                    || this.change_artifacts.sessions.get(&id).is_none_or(|p| {
                        p.reference.as_ref() != Some(&reference) || !same(&p.document, &current)
                    })
                {
                    return;
                }
                match check {
                    Ok(()) => this
                        .apply_change_document_action(id, current, &action, &response, window, cx),
                    Err(error) => this
                        .runtime
                        .read(cx)
                        .toast
                        .clone()
                        .update(cx, |toast, cx| toast.set_error(error, cx)),
                }
            });
        })
        .detach();
    }

    fn apply_change_document_action(
        &mut self,
        id: SessionId,
        current: ResultDocument,
        action: &str,
        response: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            "feedback" if !response.trim().is_empty() => {
                let Some(session) = self.runtime.read(cx).registry.read(cx).codex(id).cloned()
                else {
                    return;
                };
                let text = format!(
                    "Feedback on {} (snapshot {}):\n\n{}",
                    current.title(),
                    current.snapshot().fingerprint,
                    response
                );
                session.update(cx, |session, cx| {
                    session.send(grove_core::codex::Action::Prompt(text), cx)
                });
            }
            "copy-markdown" => {
                let markdown = match current {
                    ResultDocument::Description(d) => d.markdown(),
                    ResultDocument::Review(r) => r.markdown(),
                };
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(markdown));
            }
            "regenerate" => {
                crate::views::inline_html::dismiss_expanded(window, cx);
                match current {
                    ResultDocument::Description(_) => {
                        if let Some(key) = self.linked_description_key() {
                            self.run_session_description(key, cx);
                        }
                    }
                    ResultDocument::Review(_) => {
                        if let Some(key) = self.linked_review_key() {
                            self.run_review(&key, cx);
                        }
                    }
                }
            }
            "preview-pr" if matches!(current, ResultDocument::Description(_)) => {
                if let Some(key) = self.linked_description_key() {
                    self.preview_artifact_pr(&key, window, cx);
                }
            }
            _ => {}
        }
    }
}

impl Sidebar {
    pub(super) fn artifact_source_action(
        artifact: &grove_core::artifacts::Artifact,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if artifact.file_opening() != Some(FileOpening::Browser) {
            return None;
        }
        let item = artifact.clone();
        Some(
            crate::views::components::transcript_action(
                format!("artifact-source-{}", item.id),
                "View source",
                false,
                window,
                cx,
            )
            .icon(gpui_component::Icon::default().path("icons/file.svg"))
            .debug_selector(|| "artifact-view-source".into())
            .on_click(cx.listener(move |this, _, _, cx| {
                let toast = this.runtime.read(cx).toast.clone();
                crate::views::artifact_open::open_file(
                    item.clone(),
                    FileOpening::Preview,
                    toast,
                    cx,
                )
            }))
            .into_any_element(),
        )
    }

    pub(super) fn open_catalog_document(
        &mut self,
        artifact: grove_core::artifacts::Artifact,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(opening) = artifact.file_opening() {
            crate::views::artifact_open::open_file(
                artifact,
                opening,
                self.runtime.read(cx).toast.clone(),
                cx,
            );
            return;
        }
        let owner = {
            let registry = self.runtime.read(cx).registry.read(cx);
            registry.all().iter().find_map(|meta| {
                let session = registry.codex(meta.id)?;
                (session.read(cx).state.saved.key == artifact.session_key).then_some(meta.id)
            })
        };
        let workspace = self.active_workspace;
        cx.spawn_in(window, async move |sidebar, cx| {
            let (artifact, result) = cx
                .background_spawn(async move {
                    let result = artifact.publication().and_then(|reference| {
                        let reference =
                            reference.ok_or_else(|| "Artifact is unavailable".to_owned())?;
                        let (_, workflow) = grove_core::visuals::read_with_provenance(&reference)?;
                        let historical = if workflow && owner.is_none() {
                            grove_core::codex::load_history_session(&artifact.session_key)
                                .or_else(|_| {
                                    grove_core::codex::load_active_session(&artifact.session_key)
                                })
                                .ok()
                        } else {
                            None
                        };
                        Ok((reference, workflow, historical))
                    });
                    (artifact, result)
                })
                .await;
            let _ = sidebar.update_in(cx, |this, window, cx| {
                if this.active_workspace != workspace {
                    return;
                }
                match result {
                    Ok((reference, workflow, historical)) => {
                        let owner = owner.or_else(|| {
                            historical.and_then(|saved| {
                                this.runtime
                                    .update(cx, |runtime, cx| {
                                        runtime.reopen_session_history(saved, cx)
                                    })
                                    .ok()
                            })
                        });
                        let mut html = None;
                        if let Some(id) = owner {
                            if workflow
                                && (this.selection != Some(Selection::Session(id))
                                    || this.displaying_workspace_artifacts())
                            {
                                this.navigate_to_session(id, window, cx);
                            }
                            if !this.codex_views.contains_key(&id)
                                && this.selection == Some(Selection::Session(id))
                            {
                                this.terminal_content(id, false, window, cx);
                            }
                            html = this
                                .codex_views
                                .get(&id)
                                .map(|view| view.read(cx).html.clone());
                        }
                        let html = html.unwrap_or_else(|| {
                            this.change_artifacts
                                .catalog
                                .get_or_insert_with(|| {
                                    cx.new(|_| {
                                        crate::views::inline_html::HtmlSession::new(
                                            artifact.worktree.clone().into(),
                                            ScrollHandle::new(),
                                        )
                                    })
                                })
                                .clone()
                        });
                        html.update(cx, |html, cx| {
                            if workflow && owner.is_none() {
                                html.set_workflow_actions_enabled(&reference, false, cx);
                                html.set_workflow_status(
                                    &reference,
                                    "Saved snapshot · owning conversation unavailable".into(),
                                    cx,
                                );
                            }
                            html.open_published(&reference, window, cx)
                        });
                    }
                    Err(error) => this
                        .runtime
                        .read(cx)
                        .toast
                        .clone()
                        .update(cx, |toast, cx| toast.set_error(error, cx)),
                }
            });
        })
        .detach();
    }
}
