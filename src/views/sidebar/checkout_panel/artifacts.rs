//! The selected conversation's saved outputs in the Checkout card.
use super::*;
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
    expanded: std::collections::HashSet<String>,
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
                state.groups.clear();
                state.expanded.clear();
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
                    let state = &mut this.checkout_panel.artifacts;
                    if state.source == Some(source) {
                        state.rows = rows;
                        state.groups = groups;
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
        for (position, group) in state.groups.iter().enumerate() {
            let artifact = &state.rows[group[0]];
            let count = group.len();
            let item = artifact.clone();
            let primary = checkout_action(
                format!("checkout-artifact-{}", item.id),
                if count > 1 {
                    format!("Open latest version of {}", item.title)
                } else {
                    item.title.clone()
                },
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
            let row = div().w_full().flex().items_center().child(primary);
            if count == 1 {
                section = section.child(row);
                continue;
            }
            let key = artifact.group_id().to_owned();
            let expanded = state.expanded.contains(&key);
            let verb = if expanded { "Collapse" } else { "Expand" };
            let toggle = checkout_action(
                format!("checkout-versions-{key}"),
                format!("{verb} {count} versions of {}", artifact.title),
                false,
                window,
                cx,
            )
            .debug_selector(move || format!("checkout-artifact-toggle-{position}"))
            .icon_only()
            .flex_shrink_0()
            .h(rpx(ROW_H))
            .px(rpx(SPACE_LG))
            .gap(rpx(SPACE_SM))
            .child(div().text_size(rpx(TEXT_SMALL)).child(format!("v{count}")))
            .child(icon(
                if expanded { "chev-down" } else { "chev-right" },
                ICON_SM,
                c::FG_DIM(),
            ))
            .on_click(cx.listener(move |this, _, _, cx| {
                let open = &mut this.checkout_panel.artifacts.expanded;
                if !open.remove(&key) {
                    open.insert(key.clone());
                }
                cx.notify();
            }));
            section = section.child(row.child(toggle));
            if expanded {
                for (offset, &index) in group.iter().enumerate() {
                    section = section.child(version_row(
                        state.rows[index].clone(),
                        count - offset,
                        offset == 0,
                        window,
                        cx,
                    ));
                }
            }
        }
        Some(section.into_any_element())
    }
}

fn version_row(
    item: Arc<Artifact>,
    number: usize,
    latest: bool,
    window: &Window,
    cx: &mut Context<Sidebar>,
) -> gpui_component::button::Button {
    let metadata = if latest {
        "Latest".to_string()
    } else if item.updated_at > 0 {
        crate::views::codex_view::relative_message_time(item.updated_at)
    } else {
        String::new()
    };
    let color = if latest { c::BLUE() } else { c::FG_DIM() };
    let marker = div()
        .size(rpx(DOT_MD))
        .rounded_full()
        .border_1()
        .border_color(color)
        .bg(if latest { color } else { c::FIELD_FILL() });
    let rail = div()
        .h_full()
        .w(rpx(STATUS_DOT_COL_W))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .absolute()
                .h_full()
                .w(gpui::px(1.))
                .bg(c::BORDER_SOFT()),
        )
        .child(marker);
    checkout_action(
        format!("checkout-version-{}", item.id),
        format!("{} v{number} {metadata}", item.title),
        false,
        window,
        cx,
    )
    .debug_selector(|| "checkout-artifact-version".into())
    .icon_only()
    .h(rpx(MENU_ROW_H))
    .w_full()
    .min_w_0()
    .pl(rpx(SPACE_2XL + (CONTROL_H - STATUS_DOT_COL_W) / 2.))
    .pr(rpx(SPACE_2XL))
    .gap(rpx(SPACE_MD))
    .text_size(rpx(TEXT_SMALL))
    .child(rail)
    .child(div().flex_shrink_0().child(format!("v{number}")))
    .child(
        div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_color(c::FG())
            .child(item.title.clone()),
    )
    .child(div().flex_shrink_0().text_color(color).child(metadata))
    .on_click(cx.listener(move |this, _, window, cx| {
        this.open_catalog_document((*item).clone(), window, cx);
    }))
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
        assert!(cx.debug_bounds("checkout-artifact-toggle-0").is_none());
        session.update(cx, |session, cx| {
            add_version_fixture(&mut session.state.saved);
            cx.notify();
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("checkout-artifact-version").is_none());
        // The newly created PDF is newer than every fixture revision.
        assert!(cx.debug_bounds("checkout-artifact-toggle-0").is_none());
        let toggle = cx.debug_bounds("checkout-artifact-toggle-1").unwrap();
        cx.simulate_click(toggle.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("checkout-artifact-version").is_some());
        cx.simulate_click(toggle.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        assert!(cx.debug_bounds("checkout-artifact-version").is_none());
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
        let plan = cx.debug_bounds("checkout-plan").unwrap();
        let title = cx.debug_bounds("checkout-plan-title").unwrap();
        assert!(title.left() > plan.left() && title.right() < plan.right());
        assert!(title.size.width > gpui::px(0.));
        sidebar.update(cx, |view, cx| {
            view.select(Selection::Session(quiet.unwrap()), cx);
        });
        cx.run_until_parked();
        assert!(cx.debug_bounds("checkout-artifact-row").is_none());
        assert!(cx.debug_bounds("checkout-artifacts-divider").is_none());
    }
}
