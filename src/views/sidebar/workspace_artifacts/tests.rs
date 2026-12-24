use super::*;

#[test]
fn searchable_excerpts_keep_the_original_case_and_unicode_boundaries() {
    let content = format!("{} İ  Cold\nSTART {}", "境".repeat(70), "値".repeat(300));
    let text = SearchText::new(&content);
    let excerpt = text.excerpt("cold start").unwrap();
    assert!(excerpt.starts_with('…'));
    assert!(excerpt.contains("İ Cold START"));
    assert!(excerpt.chars().count() < 220);
    assert!(text.excerpt("i\u{307}").is_some());
    assert!(text.excerpt("absent").is_none());
}

fn fixture_row(project_path: &str, worktree: &str, title: &str, text: &str) -> CatalogRow {
    let mut saved = grove_core::codex::SavedSession::empty(
        format!("fixture-{title}"),
        grove_core::codex::Provider::Codex,
        "Example".into(),
        worktree.into(),
    );
    saved.rich_plans.revisions.push(serde_json::from_value(serde_json::json!({
        "message_id":"plan","source":"fixture.grove-plan.json","assets":[],
        "document":{"schema_version":1,"plan_id":"plan","revision_id":"r1","title":title,"markdown":text}
    })).unwrap());
    let artifact = grove_core::artifacts::conversation_artifacts(&saved)
        .pop()
        .unwrap();
    CatalogRow {
        artifact,
        search_text: SearchText::new(text),
        project_path: project_path.into(),
        checkout_name: "main".into(),
    }
}

#[gpui::test]
fn workspace_artifacts_combines_input_filters_and_recovers_from_empty(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(|cx| {
        gpui_component::init(cx);
        cx.set_global(SettingsState::new(grove_core::storage::Store::default()));
        cx.set_global(crate::zoom::CurrentPtyDims::default());
    });
    let (sidebar, cx) = cx.add_window_view(|window, cx| {
        let runtime = cx.new(Runtime::new);
        Sidebar::new(runtime, window, cx)
    });
    let draw = |cx: &mut gpui::VisualTestContext| {
        cx.run_until_parked();
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });
    };
    cx.simulate_resize(gpui::size(gpui::px(1100.), gpui::px(800.)));
    draw(cx);
    let bounds = cx.debug_bounds("global-nav-artifacts").unwrap();
    cx.simulate_click(bounds.center(), gpui::Modifiers::default());
    draw(cx);
    cx.update(|window, cx| {
        sidebar.update(cx, |owner, cx| {
            let state = &mut owner.workspace_artifacts;
            state.generation += 1;
            state.loading = false;
            state.error = None;
            state.rows = vec![
                fixture_row("/atlas", "/atlas/main", "Before", "Cold start took 216 ms."),
                fixture_row("/atlas", "/atlas/topic", "After", "Cold start took 184 ms."),
                fixture_row("/beacon", "/beacon/main", "Notes", "Worker configuration."),
            ];
            state.filter(cx);
            assert_eq!(state.choices(true).len(), 2);
            assert_ne!(
                state.choices(true)["/atlas"],
                state.choices(true)["/beacon"]
            );
            state.input.read(cx).focus_handle(cx).focus(window, cx);
            cx.notify();
        });
    });
    draw(cx);
    cx.simulate_input("cold start");
    draw(cx);
    cx.update(|_, cx| {
        sidebar.update(cx, |owner, cx| {
            let state = &mut owner.workspace_artifacts;
            assert_eq!(state.results.len(), 2);
            assert!(state
                .results
                .iter()
                .flatten()
                .all(|row| row.excerpt.is_some()));
            state.select_filter(true, Some("/atlas".into()), cx);
            assert_eq!(state.choices(false).len(), 2);
            state.select_filter(false, Some("/atlas/topic".into()), cx);
            assert_eq!(state.results.len(), 1);
            assert_eq!(
                state.rows[state.results[0][0].index].artifact.title,
                "After"
            );
            state.select_filter(true, Some("/beacon".into()), cx);
            assert!(state.checkout.is_none());
            assert!(state.results.is_empty());
            cx.notify();
        });
    });
    draw(cx);
    assert!(cx.debug_bounds("workspace-artifacts-empty").is_some());
    let bounds = cx.debug_bounds("workspace-artifacts-reset").unwrap();
    cx.simulate_click(bounds.center(), gpui::Modifiers::default());
    draw(cx);
    cx.update(|_, cx| {
        let state = &sidebar.read(cx).workspace_artifacts;
        assert_eq!(state.results.len(), 3);
        assert_eq!(state.query(cx), "");
        assert!(state.project.is_none() && state.checkout.is_none());
    });
}

#[gpui::test]
fn workspace_artifact_search_reveals_older_versions_without_changing_expansion(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(|cx| {
        gpui_component::init(cx);
        cx.set_global(SettingsState::new(grove_core::storage::Store::default()));
        cx.set_global(crate::zoom::CurrentPtyDims::default());
    });
    let (sidebar, cx) = cx.add_window_view(|window, cx| {
        let runtime = cx.new(Runtime::new);
        Sidebar::new(runtime, window, cx)
    });
    let draw = |cx: &mut gpui::VisualTestContext| {
        cx.run_until_parked();
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });
    };
    let click = |cx: &mut gpui::VisualTestContext, selector: &'static str| {
        let center = cx.debug_bounds(selector).unwrap().center();
        cx.simulate_click(center, gpui::Modifiers::default());
        draw(cx);
    };
    cx.simulate_resize(gpui::size(gpui::px(1100.), gpui::px(800.)));
    draw(cx);
    click(cx, "global-nav-artifacts");
    cx.update(|_, cx| sidebar.update(cx, |owner, cx| {
        let state = &mut owner.workspace_artifacts;
        state.generation += 1;
        state.loading = false;
        state.error = None;
        state.rows.clear();
        for key in ["a", "b"] {
            let mut saved = grove_core::codex::SavedSession::empty(
                key.into(), grove_core::codex::Provider::Claude, "Example".into(), "/atlas/main".into());
            for (id, title, body) in [("v1","Old", "Two columns"),("v2","New","Single column")] {
                saved.rich_plans.revisions.push(serde_json::from_value(serde_json::json!({
                    "message_id":id,"source":"fixture.grove-plan.json","assets":[],
                    "document":{"schema_version":1,"plan_id":"plan","revision_id":id,"title":title,"markdown":body}
                })).unwrap());
            }
            state.rows.extend(grove_core::artifacts::conversation_artifacts(&saved).into_iter().map(|artifact| CatalogRow {
                search_text: SearchText::new(&artifact.content),
                artifact, project_path: "/atlas".into(), checkout_name: "main".into(),
            }));
        }
        state.filter(cx);
        assert_eq!(state.results.len(), 2);
        cx.notify();
    }));
    draw(cx);
    let first = "workspace-artifact-version-0-1";
    let second = "workspace-artifact-version-1-1";
    click(cx, "workspace-artifact-toggle-all");
    assert!(cx.debug_bounds(first).is_some() && cx.debug_bounds(second).is_some());
    click(cx, "workspace-artifact-toggle-0");
    assert!(cx.debug_bounds(first).is_none() && cx.debug_bounds(second).is_some());
    cx.update(|window, cx| {
        sidebar
            .read(cx)
            .workspace_artifacts
            .input
            .read(cx)
            .focus_handle(cx)
            .focus(window, cx);
    });
    cx.simulate_input("two columns");
    draw(cx);
    assert!(cx.debug_bounds(first).is_some() && cx.debug_bounds(second).is_some());
    cx.update(|window, cx| {
        sidebar.update(cx, |owner, cx| {
            let state = &mut owner.workspace_artifacts;
            assert_eq!(state.results.len(), 2);
            for versions in &state.results {
                assert_eq!(state.rows[versions[0].index].artifact.title, "New");
                assert!(versions[0].excerpt.is_none());
                assert!(versions[1]
                    .excerpt
                    .as_ref()
                    .unwrap()
                    .contains("Two columns"));
            }
            state.clear_filters(window, cx);
            cx.notify();
        });
    });
    draw(cx);
    assert!(cx.debug_bounds(first).is_none() && cx.debug_bounds(second).is_some());
}
