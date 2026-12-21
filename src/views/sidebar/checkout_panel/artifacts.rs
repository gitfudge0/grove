//! Observe the selected conversation and resolve output targets off the UI thread.
use super::*;
use crate::views::session_pane::artifacts::{OutputState, Revision};
use grove_core::artifacts::{
    artifact_groups, conversation_artifact_key, conversation_artifacts, Artifact,
};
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
    groups: Vec<Vec<usize>>,
    loading: Option<gpui::Task<()>>,
    observer: Option<gpui::Subscription>,
}

impl Sidebar {
    pub(super) fn render_conversation_artifacts(
        &mut self,
        output: &OutputState,
        visible: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let Some(id) = self.pane_session(cx) else {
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
            let output = output.clone();
            let saved = saved.clone();
            if state
                .source
                .is_none_or(|previous| previous.session != source.session)
            {
                state.rows.clear();
                state.groups.clear();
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
                let (rows, groups) = cx
                    .background_spawn(async move {
                        let rows = conversation_artifacts(&saved)
                            .into_iter()
                            .map(Arc::new)
                            .collect::<Vec<_>>();
                        let groups = artifact_groups(rows.iter().map(Arc::as_ref));
                        (rows, groups)
                    })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    let selected = this.pane_session(cx) == Some(id);
                    let state = &mut this.checkout_panel.artifacts;
                    if state.source == Some(source) {
                        state.loading = None;
                        if !selected {
                            state.source = None;
                            return;
                        }
                        output.observe(rows.iter().map(|item| item.id.as_str()));
                        state.rows = rows;
                        state.groups = groups;
                        cx.notify();
                    }
                });
            }));
        }
        if !visible {
            return None;
        }
        if state.rows.is_empty() && state.loading.is_some() {
            return Some(
                crate::views::status::label(
                    "session-artifacts-loading",
                    crate::views::status::StatusKind::Working,
                    "Loading artifacts…",
                    ICON_SM,
                    cx,
                )
                .p(rpx(SPACE_3XL))
                .text_size(rpx(TEXT_SMALL))
                .into_any_element(),
            );
        }
        let stale_review =
            source.review.is_some() && matches!(self.review_document_status(cx), Some(Ok(false)));
        let stale_description = source.description.is_some()
            && matches!(self.description_document_status(cx), Some(Ok(false)));
        let state = &self.checkout_panel.artifacts;
        let rows = state
            .groups
            .iter()
            .flatten()
            .map(|&index| {
                let item = &state.rows[index];
                let kind = item.session_kind();
                Revision {
                    id: &item.id,
                    group: item.group_id(),
                    title: &item.title,
                    kind,
                    updated_at: item.updated_at,
                    file: item.file_opening(),
                    stale: match kind {
                        "Review" => stale_review,
                        "Description" => stale_description,
                        _ => false,
                    },
                }
            })
            .collect::<Vec<_>>();
        Some(
            output.render(&rows, window, cx, move |this, key, window, cx| {
                let state = &this.checkout_panel.artifacts;
                if this.pane_session(cx) != Some(id) || state.source != Some(source) {
                    return;
                }
                if let Some(item) = state.rows.iter().find(|item| item.id == key) {
                    this.open_catalog_document(item.as_ref().clone(), window, cx);
                }
            }),
        )
    }
}

#[cfg(test)]
fn add_version_fixture(saved: &mut grove_core::provider::SavedSession) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    for (plan, version, title, minutes) in [
        ("audit", 1, "Accessibility audit", 180u64),
        ("test", 1, "Basic navigation", 160),
        ("test", 2, "Checkout test plan", 30),
        ("layout", 1, "Initial layout", 120),
        ("layout", 2, "Side-by-side comparison", 90),
        ("layout", 3, "Grouped changes by status", 41),
        ("layout", 4, "Checkout redesign", 4),
    ] {
        let id = format!("{plan}-{version}");
        saved.items.push(serde_json::json!({"id":id,"type":"agentMessage","groveReceivedAt":now-minutes*60_000u64}));
        saved.rich_plans.revisions.push(serde_json::from_value(serde_json::json!({
            "message_id":id,"source":"fixture.grove-plan.json","assets":[],
            "document":{"schema_version":1,"plan_id":plan,"revision_id":format!("r{version}"),"title":title,"markdown":"Sample plan"}
        })).unwrap());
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
        let owner_id = owner.as_ref().unwrap().0;
        assert!(cx.debug_bounds("checkout-artifacts").is_none());
        assert!(
            !sidebar.read_with(cx, |view, _| view.checkout_panel.pages[&owner_id]
                .outputs
                .unseen())
        );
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
        assert!(cx.debug_bounds("checkout-artifact-row").is_none());
        assert!(
            sidebar.read_with(cx, |view, _| view.checkout_panel.pages[&owner_id]
                .outputs
                .unseen())
        );
        cx.update(|window, cx| {
            sidebar.update(cx, |view, cx| {
                view.select_session_page(crate::views::session_pane::Page::Artifacts, window, cx);
            });
        });
        cx.run_until_parked();
        assert!(
            !sidebar.read_with(cx, |view, _| view.checkout_panel.pages[&owner_id]
                .outputs
                .unseen())
        );
        let row = cx.debug_bounds("checkout-artifact-row").unwrap();
        assert!(
            row.top()
                >= cx
                    .debug_bounds("checkout-artifacts-heading")
                    .unwrap()
                    .bottom()
        );
        assert!(cx.debug_bounds("checkout-terminal").is_none());
        cx.simulate_click(row.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        let url = gpui::http_client::Url::from_file_path(report.canonicalize().unwrap()).unwrap();
        assert_eq!(cx.opened_url().as_deref(), Some(url.as_str()));
        assert!(cx.debug_bounds("checkout-artifact-toggle-0").is_some());
        session.update(cx, |session, cx| {
            add_version_fixture(&mut session.state.saved);
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("checkout-artifact-version").is_none());
        // The newly created PDF is newer than every fixture revision.
        assert!(cx.debug_bounds("checkout-artifact-toggle-0").is_some());
        let toggle = cx.debug_bounds("checkout-artifact-toggle-1").unwrap();
        cx.simulate_click(toggle.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("checkout-artifact-version").is_some());
        cx.simulate_keystrokes("space");
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: gpui::Keystroke::parse("space").unwrap(),
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("checkout-artifact-version").is_none());
        cx.simulate_keystrokes("enter");
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: gpui::Keystroke::parse("enter").unwrap(),
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("checkout-artifact-version").is_some());
        let filter = cx.debug_bounds("checkout-artifact-filter").unwrap();
        cx.simulate_click(filter.center(), gpui::Modifiers::default());
        cx.simulate_input("INITIAL");
        cx.run_until_parked();
        // An earlier title finds the group without changing the active version.
        assert!(cx.debug_bounds("checkout-artifact-toggle-1").is_some());
        assert!(cx.debug_bounds("checkout-artifact-toggle-0").is_none());
        assert!(cx.debug_bounds("checkout-artifact-version").is_some());
        cx.simulate_input("xxx");
        cx.run_until_parked();
        assert!(cx.debug_bounds("checkout-artifacts-empty").is_some());
        let clear = cx.debug_bounds("checkout-artifact-clear").unwrap();
        cx.simulate_click(clear.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("checkout-artifact-version").is_some());
        assert!(cx.debug_bounds("checkout-artifact-toggle-0").is_some());
        session.update(cx, |session, cx| {
            let revision = session.state.saved.rich_plans.revisions.last_mut().unwrap();
            revision.publication = Some(
                serde_json::from_value(serde_json::json!({
                    "scope":"test","publication_id":"layout-4","visual_id":"layout",
                    "revision_id":"r4","source_digest":"fixture","item_id":"layout-4",
                    "turn_id":"test","title":"Browse and open remote session artifacts locally"
                }))
                .unwrap(),
            );
            cx.notify();
        });
        cx.run_until_parked();
        let plan = cx.debug_bounds("checkout-artifacts").unwrap();
        let title = cx.debug_bounds("checkout-artifact-title-1").unwrap();
        assert!(title.left() > plan.left() && title.right() < plan.right());
        assert!(title.size.width > gpui::px(0.));
        sidebar.update(cx, |view, cx| {
            view.select(Selection::Session(quiet.unwrap()), cx);
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("checkout-artifact-row").is_none());
        cx.update(|window, cx| {
            sidebar.update(cx, |view, cx| {
                view.select_session_page(crate::views::session_pane::Page::Artifacts, window, cx);
            });
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("checkout-artifacts-empty").is_some());
        assert!(cx.debug_bounds("checkout-artifact-filter").is_none());
    }
}
