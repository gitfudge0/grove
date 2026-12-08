//! The selected conversation's saved outputs in the Checkout card.
use super::*;
use grove_core::artifacts::{conversation_artifact_key, conversation_artifacts, Artifact};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Source {
    session: gpui::EntityId,
    artifacts: u64,
    description: Option<usize>,
    review: Option<usize>,
}

#[derive(Default)]
pub(super) struct ConversationArtifacts {
    source: Option<Source>,
    rows: Vec<Arc<Artifact>>,
    loading: Option<gpui::Task<()>>,
    observer: Option<gpui::Subscription>,
}

impl Sidebar {
    pub(super) fn render_conversation_artifacts(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let Some(Selection::Session(id)) = self.selection else {
            self.checkout_panel.artifacts = ConversationArtifacts::default();
            return None;
        };
        let session = self.runtime.read(cx).registry.read(cx).codex(id)?;
        let session = session.clone();
        let saved = &session.read(cx).state.saved;
        let source = Source {
            session: session.entity_id(),
            artifacts: conversation_artifact_key(saved),
            description: self.selected_description_artifact(),
            review: self.selected_review_artifact(),
        };
        let state = &mut self.checkout_panel.artifacts;
        if state.source != Some(source) {
            let saved = saved.clone();
            if state
                .source
                .is_none_or(|previous| previous.session != source.session)
            {
                state.rows.clear();
                state.observer = Some(cx.observe(&session, |this, session, cx| {
                    if this.checkout_panel.artifacts.source.is_some_and(|source| {
                        source.session == session.entity_id()
                            && source.artifacts
                                != conversation_artifact_key(&session.read(cx).state.saved)
                    }) {
                        cx.notify();
                    }
                }));
            }
            state.source = Some(source);
            state.loading = Some(cx.spawn(async move |this, cx| {
                let rows = cx
                    .background_spawn(async move {
                        conversation_artifacts(&saved)
                            .into_iter()
                            .map(Arc::new)
                            .collect()
                    })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    let state = &mut this.checkout_panel.artifacts;
                    if state.source == Some(source) {
                        state.rows = rows;
                        cx.notify();
                    }
                });
            }));
        }
        if state.rows.is_empty() {
            return None;
        }
        let mut section = div()
            .debug_selector(|| "checkout-artifacts".into())
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .child(checkout_divider("checkout-artifacts-divider"))
            .child(
                div()
                    .debug_selector(|| "checkout-artifacts-heading".into())
                    .px(rpx(SPACE_2XL))
                    .h(rpx(CONTROL_H))
                    .flex()
                    .items_center()
                    .gap(rpx(SPACE_SM))
                    .text_size(rpx(TEXT_SMALL))
                    .text_color(c::FG_DIM())
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(icon("gallery", ICON_MD, c::FG_DIM()))
                    .child("Artifacts"),
            );
        for artifact in &state.rows {
            let item = artifact.clone();
            let primary = checkout_action(
                format!("checkout-artifact-{}", item.id),
                item.title.clone(),
                false,
                window,
                cx,
            )
            .debug_selector(|| "checkout-artifact-row".into())
            .icon_only()
            .flex_1()
            .min_w_0()
            .h(rpx(ROW_H))
            .px(rpx(SPACE_2XL))
            .child(crate::views::components::description_icon(icon(
                "file",
                ICON_MD,
                c::FG_DIM(),
            )))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(c::FG())
                    .child(item.title.clone()),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_catalog_document((*item).clone(), window, cx);
            }));
            section = section.child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .child(primary)
                    .children(Self::artifact_source_action(artifact, window, cx)),
            );
        }
        Some(section.into_any_element())
    }
}

#[cfg(all(test, target_os = "macos"))]
mod native_capture;

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::AppContext as _;

    #[gpui::test]
    fn first_publication_adds_one_section_in_the_owning_conversation(
        cx: &mut gpui::TestAppContext,
    ) {
        let repo = tempfile::tempdir().unwrap();
        let cwd = repo.path().to_string_lossy().into_owned();
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_reduce_motion(true);
            cx.set_global(SettingsState::new(grove_core::storage::Store::default()));
            cx.set_global(crate::zoom::CurrentPtyDims::default());
            cx.set_global(crate::zoom::ZoomState::new(1.));
        });
        let mut owner = None;
        let mut quiet = None;
        let (sidebar, cx) = cx.add_window_view(|window, cx| {
            let runtime = cx.new(crate::runtime::Runtime::new);
            for provider in [
                grove_core::provider::Provider::Claude,
                grove_core::provider::Provider::Codex,
            ] {
                let saved = grove_core::provider::SavedSession::empty(
                    format!("artifact-test-{}", provider.label()),
                    provider,
                    String::new(),
                    cwd.clone(),
                );
                let session = cx.new(|cx| {
                    crate::entities::codex_session::CodexSession::draft_pending(saved, cx)
                });
                let id = runtime.update(cx, |runtime, cx| {
                    runtime.adopt_dashboard_session(session.clone(), cx)
                });
                if provider == grove_core::provider::Provider::Claude {
                    quiet = Some(id);
                } else {
                    owner = Some((id, session));
                }
            }
            let mut view = Sidebar::new(runtime, window, cx);
            view.initial_selection_pending = false;
            view.dashboard_open = false;
            view.selection = Some(Selection::Session(owner.as_ref().unwrap().0));
            view
        });
        cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(850.)));
        cx.run_until_parked();
        assert!(cx.debug_bounds("checkout-terminal").is_some());
        assert!(cx.debug_bounds("checkout-artifacts-divider").is_none());
        let (_, session) = owner.unwrap();
        let report = repo.path().join("release-report.pdf");
        fs_err::write(&report, b"%PDF-1.7").unwrap();
        session.update(cx, |session, cx| {
            session.state.saved.items.push(serde_json::json!({
                "id":"delivery","type":"agentMessage","phase":"final",
                "text":"<grove-review-summary>Done.\nDeliverable: [Release verification report](release-report.pdf)</grove-review-summary>"
            }));
            session.state.saved.session_review.sequence += 1;
            cx.notify();
        });
        cx.run_until_parked();
        let row = cx.debug_bounds("checkout-artifact-row").unwrap();
        assert!(
            row.top()
                >= cx
                    .debug_bounds("checkout-artifacts-heading")
                    .unwrap()
                    .bottom()
        );
        assert!(
            cx.debug_bounds("checkout-artifacts-divider").unwrap().top()
                >= cx.debug_bounds("checkout-terminal").unwrap().bottom()
        );
        cx.simulate_click(row.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        let url = gpui::http_client::Url::from_file_path(report.canonicalize().unwrap()).unwrap();
        assert_eq!(cx.opened_url().as_deref(), Some(url.as_str()));
        sidebar.update(cx, |view, cx| {
            view.select(Selection::Session(quiet.unwrap()), cx)
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("checkout-artifact-row").is_none());
        assert!(cx.debug_bounds("checkout-artifacts-divider").is_none());
    }
}
