//! Isolated Metal capture using a provider's saved snapshot and its visual bundles.
use super::*;
use crate::views::sidebar::global_navigation::Destination;
use gpui::AppContext as _;
use grove_core::provider::SavedSession;

#[test]
#[ignore = "requires macOS Metal and an isolated config containing a saved snapshot and visual bundles"]
fn conversation_and_workspace_artifact_capture() {
    let config = std::path::PathBuf::from(
        std::env::var_os("GROVE_TEST_CONFIG_DIR").expect("isolated QA config"),
    );
    assert_eq!(
        std::env::var_os("GROVE_CONFIG_DIR").as_deref(),
        Some(config.as_os_str())
    );
    let qa = std::env::var_os("GROVE_VERSION_QA").map(std::path::PathBuf::from);
    let snapshot: SavedSession = if qa.is_some() {
        let mut saved = SavedSession::empty(
            "version-qa".into(),
            grove_core::provider::Provider::Codex,
            "Grove".into(),
            config.to_string_lossy().into_owned(),
        );
        add_version_fixture(&mut saved);
        saved
    } else {
        serde_json::from_slice(&fs_err::read(config.join("smoke-snapshot.json")).unwrap()).unwrap()
    };
    let expected = if qa.is_some() {
        "Checkout redesign".to_string()
    } else {
        snapshot
            .visuals
            .first()
            .expect("published HTML artifact")
            .title
            .clone()
    };
    let output = qa.as_deref().unwrap_or_else(|| config.parent().unwrap());
    let mut cx = gpui::HeadlessAppContext::with_platform(
        crate::platform::test_text_system(),
        Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::fonts::register(cx).unwrap();
        grove_core::theme::set_by_name("grove-dark");
        c::sync_component_theme(cx);
        let mut settings = grove_core::storage::Store::default();
        settings.projects.push(grove_core::storage::Project {
            name: snapshot.project.clone(),
            path: snapshot.cwd.clone(),
            scripts: grove_core::storage::ProjectScripts::default(),
            archived: false,
            worktree_dir: None,
            dashboard_model: None,
        });
        settings.assign_project_to_active_workspace(&snapshot.cwd);
        cx.set_global(SettingsState::new(settings));
        cx.set_global(crate::zoom::CurrentPtyDims::default());
        cx.set_global(crate::zoom::ZoomState::new(1.));
        cx.set_reduce_motion(true);
    });
    let mut handles = None;
    let window = cx
        .open_window(gpui::size(gpui::px(1280.), gpui::px(850.)), |window, cx| {
            let runtime = cx.new(crate::runtime::Runtime::new);
            runtime.read(cx).tree.clone().update(cx, |tree, _| {
                tree.set_active_worktrees(
                    0,
                    vec![grove_core::git::Worktree {
                        path: snapshot.cwd.clone(),
                        branch: "main".into(),
                        mtime: None,
                        is_main: true,
                    }],
                );
            });
            let empty = SavedSession::empty(
                snapshot.key.clone(),
                snapshot.provider,
                snapshot.project.clone(),
                snapshot.cwd.clone(),
            );
            let session =
                cx.new(|cx| crate::entities::codex_session::CodexSession::draft_pending(empty, cx));
            let id = runtime.update(cx, |r, cx| r.adopt_dashboard_session(session.clone(), cx));
            let sidebar = cx.new(|cx| {
                let mut view = Sidebar::new(runtime.clone(), window, cx);
                view.initial_selection_pending = false;
                view.dashboard_open = false;
                view.mode = ViewMode::List;
                view.destination = Destination::Sessions;
                view.selection = Some(Selection::Session(id));
                view.snapshot = runtime.update(cx, |r, cx| r.snapshot(cx));
                view.checkout_panel.hidden = false;
                view.checkout_panel.expanded = true;
                view
            });
            handles = Some((sidebar.clone(), session));
            cx.new(|cx| {
                gpui_component::Root::new(sidebar, window, cx)
                    .bordered(false)
                    .bg(c::BG())
            })
        })
        .unwrap();
    let (sidebar, session) = handles.unwrap();
    for state in [
        "empty",
        "published",
        "expanded",
        "workspace",
        "workspace-expanded",
    ] {
        if qa.is_none() && state.ends_with("expanded") {
            continue;
        }
        cx.update_window(window.into(), |_, window, cx| match state {
            "published" => session.update(cx, |session, cx| {
                session.state.saved = snapshot.clone();
                cx.notify();
            }),
            "expanded" => sidebar.update(cx, |view, cx| {
                let state = &mut view.checkout_panel.artifacts;
                state
                    .expanded
                    .extend(state.rows.iter().map(|item| item.group_id().to_owned()));
                cx.notify();
            }),
            "workspace-expanded" => sidebar.update(cx, |view, cx| {
                view.workspace_artifacts.set_expanded(None, true);
                cx.notify();
            }),
            "workspace" => sidebar.update(cx, |view, cx| {
                view.open_destination(Destination::Artifacts, window, cx);
            }),
            _ => {}
        })
        .unwrap();
        for _ in 0..4 {
            cx.run_until_parked();
            cx.update_window(window.into(), |_, window, cx| {
                let _ = window.draw(cx);
            })
            .unwrap();
        }
        cx.update(|cx| {
            let view = sidebar.read(cx);
            match state {
                "empty" => assert!(view.checkout_panel.artifacts.rows.is_empty()),
                "published" | "expanded" => assert!(view
                    .checkout_panel
                    .artifacts
                    .rows
                    .iter()
                    .any(|item| item.title == expected)),
                _ => assert!(matches!(view.destination, Destination::Artifacts)),
            }
        });
        let path = output.join(format!("{}-{state}.png", snapshot.provider.label()));
        cx.capture_screenshot(window.into())
            .unwrap()
            .save(&path)
            .unwrap();
        eprintln!("Native artifact collection: {}", path.display());
    }
}
