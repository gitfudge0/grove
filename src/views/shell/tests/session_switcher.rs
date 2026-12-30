//! Session and workspace switching fixtures.

use super::*;

#[gpui::test]
fn desktop_notification_opens_the_session_in_its_owning_workspace(cx: &mut gpui::TestAppContext) {
    cx.update(init);
    let (shell, cx) = cx.add_window_view(Shell::new);
    let target = cx.update(|_, cx| {
        let store = &mut cx.global_mut::<crate::settings::SettingsState>().store;
        store.workspaces.create("Other").unwrap();
        let other = store.workspaces.active;
        store
            .project_workspaces
            .insert("/grove-shell-navigation-test".into(), other);
        store.workspaces.select(1);
        let registry = shell.read(cx).runtime.read(cx).registry.clone();
        registry.update(cx, |registry, cx| {
            let target = registry.insert_meta(
                "navigation".into(),
                "/grove-shell-navigation-test".into(),
                Agent::Terminal,
            );
            cx.notify();
            target
        })
    });
    draw(cx);
    cx.update(|window, cx| {
        shell.update(cx, |shell, cx| {
            assert!(!shell
                .sidebar
                .read(cx)
                .visible_session_targets(cx)
                .iter()
                .any(|(id, _)| *id == target));
            shell.navigate_to_notification_session(target, window, cx);
            assert_eq!(shell.sidebar.read(cx).selected_session(), Some(target));
            assert_eq!(
                cx.global::<crate::settings::SettingsState>()
                    .store
                    .workspaces
                    .active,
                2
            );
        });
    });
}

#[gpui::test]
fn switch_session_shows_scoped_picker_and_escape_restores_focus(cx: &mut gpui::TestAppContext) {
    cx.update(init);
    let (shell, cx) = cx.add_window_view(Shell::new);
    draw(cx);
    let prior = cx.update(|window, cx| {
        let focus = shell.read(cx).focus.clone();
        focus.focus(window, cx);
        focus
    });
    cx.update(|window, cx| window.dispatch_action(Box::new(crate::keymap::SwitchSession), cx));
    draw(cx);
    assert!(cx.debug_bounds("session-switcher").is_some());
    cx.simulate_keystrokes("escape");
    draw(cx);
    cx.update(|window, cx| {
        assert!(prior.is_focused(window));
        assert!(!shell.read(cx).switcher_open);
    });
}

#[gpui::test]
fn switch_session_uses_visible_order_and_selects_existing_process(cx: &mut gpui::TestAppContext) {
    cx.update(init);
    let (shell, cx) = cx.add_window_view(Shell::new);
    let (first, second) = cx.update(|_, cx| {
        let registry = shell.read(cx).runtime.read(cx).registry.clone();
        registry.update(cx, |registry, cx| {
            let first = registry.insert_meta(
                "navigation".into(),
                "/grove-shell-navigation-test".into(),
                grove_core::agent::Agent::Terminal,
            );
            let second = registry.insert_meta(
                "navigation".into(),
                "/grove-shell-navigation-test".into(),
                grove_core::agent::Agent::Terminal,
            );
            cx.notify();
            (first, second)
        })
    });
    draw(cx);
    let targets = cx.update(|_, cx| shell.read(cx).sidebar.read(cx).visible_session_targets(cx));
    assert_eq!(targets.len(), 2);
    assert!(targets.iter().any(|(id, _)| *id == first));
    assert!(targets.iter().any(|(id, _)| *id == second));
    cx.update(|window, cx| {
        let focus = shell.read(cx).focus.clone();
        focus.focus(window, cx);
        window.dispatch_action(Box::new(k::SwitchSession), cx);
    });
    draw(cx);
    assert!(cx.debug_bounds("session-switcher-row-1").is_some());
    cx.simulate_keystrokes("down enter");
    draw(cx);
    cx.update(|_, cx| {
        assert_eq!(
            shell.read(cx).sidebar.read(cx).selected_session(),
            Some(targets[1].0)
        );
        assert!(!shell.read(cx).switcher_open);
        assert_eq!(shell.read(cx).runtime.read(cx).registry.read(cx).len(), 2);
    });
}

#[gpui::test]
fn switcher_opens_with_sessions_and_workspace_shortcuts(cx: &mut gpui::TestAppContext) {
    cx.update(init);
    let (shell, cx) = cx.add_window_view(Shell::new);
    cx.update(|_, cx| {
        cx.global_mut::<crate::settings::SettingsState>()
            .store
            .workspaces
            .create("Other")
            .unwrap();
        cx.global_mut::<crate::settings::SettingsState>()
            .store
            .workspaces
            .select(1);
    });
    let session = cx.update(|_, cx| {
        let registry = shell.read(cx).runtime.read(cx).registry.clone();
        registry.update(cx, |registry, cx| {
            let id = registry.insert_meta(
                "navigation".into(),
                "/grove-shell-navigation-test".into(),
                Agent::Terminal,
            );
            cx.notify();
            id
        })
    });
    draw(cx);
    cx.update(|_, cx| {
        let shell = shell.read(cx);
        let rows = shell.switcher_rows(cx);
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].target,
            SwitchTarget::Session {
                workspace: 1,
                id: session
            }
        );
    });
}

#[gpui::test]
fn switcher_search_matches_names_and_session_context_case_insensitively(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(init);
    let (shell, cx) = cx.add_window_view(Shell::new);
    cx.update(|_, cx| {
        cx.global_mut::<crate::settings::SettingsState>()
            .store
            .workspaces
            .create("Other")
            .unwrap();
        cx.global_mut::<crate::settings::SettingsState>()
            .store
            .workspaces
            .select(1);
    });
    cx.update(|_, cx| {
        let registry = shell.read(cx).runtime.read(cx).registry.clone();
        registry.update(cx, |registry, cx| {
            registry.insert_meta(
                "navigation".into(),
                "/grove-shell-navigation-test".into(),
                Agent::Terminal,
            );
            cx.notify();
        });
    });
    draw(cx);
    cx.update(|_, cx| {
        shell.update(cx, |shell, cx| {
            shell.switcher_query = "OTHER".into();
            let rows = shell.switcher_rows(cx);
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].target, SwitchTarget::Workspace(2));

            shell.switcher_query = "navigation-test".into();
            let rows = shell.switcher_rows(cx);
            assert_eq!(rows.len(), 1);
            assert!(matches!(rows[0].target, SwitchTarget::Session { .. }));
            shell.switcher_query = "unmatched".into();
            assert!(shell.switcher_rows(cx).is_empty());
        });
    });
}

#[gpui::test]
fn switcher_search_enter_previews_and_modified_enter_activates_workspace(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(init);
    let (shell, cx) = cx.add_window_view(Shell::new);
    cx.update(|_, cx| {
        let workspaces = &mut cx
            .global_mut::<crate::settings::SettingsState>()
            .store
            .workspaces;
        workspaces.create("Other").unwrap();
        workspaces.select(1);
    });
    draw(cx);
    cx.update(|window, cx| {
        let focus = shell.read(cx).focus.clone();
        focus.focus(window, cx);
        window.dispatch_action(Box::new(k::SwitchSession), cx);
    });
    draw(cx);
    cx.simulate_input("Other");
    draw(cx);
    cx.update(|_, cx| {
        let shell = shell.read(cx);
        assert_eq!(shell.switcher_query, "Other");
        assert_eq!(shell.switcher_rows(cx).len(), 1);
        assert_eq!(
            shell.switcher_rows(cx)[0].target,
            SwitchTarget::Workspace(2)
        );
    });
    cx.simulate_keystrokes("enter");
    draw(cx);
    cx.update(|_, cx| {
        assert_eq!(shell.read(cx).switcher_preview_workspace, Some(2));
        assert_eq!(
            cx.global::<crate::settings::SettingsState>()
                .store
                .workspaces
                .active,
            1
        );
    });
    cx.simulate_keystrokes("ctrl-enter");
    draw(cx);
    cx.update(|_, cx| {
        assert_eq!(
            cx.global::<crate::settings::SettingsState>()
                .store
                .workspaces
                .active,
            2,
            "error={:?}",
            shell.read(cx).switcher_error
        );
        assert!(!shell.read(cx).switcher_open);
    });
}

#[gpui::test]
fn grid_workspace_switch_lands_on_dashboard(cx: &mut gpui::TestAppContext) {
    cx.update(init);
    let (shell, cx) = cx.add_window_view(Shell::new);
    let destination_path = "/grove-shell-grid-destination".to_string();
    cx.update(|_, cx| {
        let store = &mut cx.global_mut::<crate::settings::SettingsState>().store;
        store.projects.push(grove_core::storage::Project {
            name: "destination".into(),
            path: destination_path.clone(),
            scripts: grove_core::storage::ProjectScripts::default(),
            archived: false,
            worktree_dir: None,
            dashboard_model: None,
        });
        store.workspaces.create("Other").unwrap();
        store.assign_project_to_active_workspace(&destination_path);
        store.workspaces.select(1);
    });
    let (prior, first, second) = cx.update(|_, cx| {
        let registry = shell.read(cx).runtime.read(cx).registry.clone();
        let prior_session = cx.new(|cx| {
            crate::entities::terminal_session::TerminalSession::spawn_script(
                "\0",
                "/grove-shell-navigation-test",
                cx,
            )
        });
        let first_session = cx.new(|cx| {
            crate::entities::terminal_session::TerminalSession::spawn_script(
                "\0",
                &destination_path,
                cx,
            )
        });
        let second_session = cx.new(|cx| {
            crate::entities::terminal_session::TerminalSession::spawn_script(
                "\0",
                &destination_path,
                cx,
            )
        });
        registry.update(cx, |registry, cx| {
            let prior = registry.insert_meta(
                "navigation".into(),
                "/grove-shell-navigation-test".into(),
                Agent::Terminal,
            );
            registry.attach(prior, prior_session, None);
            let first = registry.insert_meta(
                "destination".into(),
                destination_path.clone(),
                Agent::Terminal,
            );
            registry.attach(first, first_session, None);
            let second = registry.insert_meta(
                "destination".into(),
                destination_path.clone(),
                Agent::Terminal,
            );
            registry.attach(second, second_session, None);
            cx.notify();
            (prior, first, second)
        })
    });
    cx.update(|window, cx| {
        shell.read(cx).sidebar.clone().update(cx, |sidebar, cx| {
            sidebar.select_session_id(prior, window, cx);
        });
        let focus = shell.read(cx).focus.clone();
        focus.focus(window, cx);
        window.dispatch_action(Box::new(k::ToggleGrid), cx);
    });
    draw(cx);
    let prior_focus = cx.update(|_, cx| {
        shell
            .read(cx)
            .sidebar
            .read(cx)
            .canvas_terminal_focus(prior, false, cx)
            .expect("prior tile")
    });
    cx.update(|window, cx| prior_focus.focus(window, cx));
    cx.update(|window, cx| window.dispatch_action(Box::new(k::SwitchSession), cx));
    draw(cx);
    cx.simulate_input("Other");
    draw(cx);
    cx.simulate_keystrokes("ctrl-enter");
    draw(cx);
    cx.update(|window, cx| {
        let sidebar = shell.read(cx).sidebar.clone();
        let sidebar = sidebar.read(cx);
        assert!(sidebar.is_grid());
        assert_eq!(
            sidebar.active_canvas_sessions(cx),
            vec![(first, false), (second, false)]
        );
        assert!(!prior_focus.is_focused(window));
    });
    assert!(cx.debug_bounds("dashboard-summary").is_some());
    assert!(cx.debug_bounds("codex-composer").is_some());
    cx.update(|window, cx| window.dispatch_action(Box::new(k::SwitchSession), cx));
    draw(cx);
    cx.simulate_input("Grove");
    draw(cx);
    cx.simulate_keystrokes("ctrl-enter");
    draw(cx);
    cx.update(|_, cx| {
        assert_eq!(
            cx.global::<crate::settings::SettingsState>()
                .store
                .workspaces
                .active,
            1
        );
    });
    cx.update(|window, cx| window.dispatch_action(Box::new(k::SwitchSession), cx));
    draw(cx);
    cx.simulate_input("Other");
    draw(cx);
    cx.simulate_keystrokes("ctrl-enter");
    draw(cx);
    assert!(cx.debug_bounds("dashboard-summary").is_some());
    assert!(cx.debug_bounds("codex-composer").is_some());
    cx.update(|window, cx| {
        let focus = shell.read(cx).focus.clone();
        focus.focus(window, cx);
        cx.global_mut::<crate::settings::SettingsState>()
            .store
            .workspaces
            .select(1);
    });
    draw(cx);
    cx.update(|window, _| {
        assert!(!prior_focus.is_focused(window));
    });
    assert!(cx.debug_bounds("dashboard-summary").is_some());
    assert!(cx.debug_bounds("codex-composer").is_some());
}

#[gpui::test]
fn empty_switcher_keeps_workspace_and_new_session_action_visible(cx: &mut gpui::TestAppContext) {
    cx.update(init);
    let (shell, cx) = cx.add_window_view(Shell::new);
    cx.update(|window, cx| {
        let focus = shell.read(cx).focus.clone();
        focus.focus(window, cx);
        window.dispatch_action(Box::new(k::SwitchSession), cx);
    });
    draw(cx);
    assert!(cx.debug_bounds("switcher-more").is_some());
    cx.update(|_, cx| {
        assert_eq!(
            shell.read(cx).sidebar.read(cx).visible_session_targets(cx),
            [] as [(crate::entities::session_registry::SessionId, String); 0]
        );
    });
    assert!(cx.debug_bounds("session-switcher-new-session").is_some());
    cx.update(|_, cx| {
        let shell = shell.read(cx);
        assert!(shell.switcher_rows(cx).is_empty());
        assert!(shell.switcher_selection.is_none());
    });
    cx.simulate_keystrokes("tab");
    cx.update(|window, cx| {
        assert!(shell.read(cx).switcher_new_session_focus.is_focused(window));
    });
    cx.simulate_keystrokes("shift-tab");
    cx.update(|window, cx| {
        let input = shell.read(cx).switcher_input.clone();
        assert!(input.read(cx).focus_handle(cx).is_focused(window));
    });
    cx.simulate_keystrokes("tab");
    cx.simulate_keystrokes("enter");
    draw(cx);
    cx.update(|_, cx| {
        let shell = shell.read(cx);
        assert!(!shell.switcher_open);
        assert!(!shell.launcher.read(cx).is_open());
    });
}

#[gpui::test]
fn switcher_panel_fits_small_window(cx: &mut gpui::TestAppContext) {
    cx.update(init);
    let (shell, cx) = cx.add_window_view(Shell::new);
    cx.simulate_resize(gpui::size(gpui::px(320.0), gpui::px(200.0)));
    cx.update(|window, cx| {
        let focus = shell.read(cx).focus.clone();
        focus.focus(window, cx);
        window.dispatch_action(Box::new(k::SwitchSession), cx);
    });
    draw(cx);
    let panel = cx.debug_bounds("session-switcher").expect("switcher panel");
    assert!(f32::from(panel.left()) >= 0.0);
    assert!(f32::from(panel.right()) <= 320.0);
    assert!(f32::from(panel.bottom()) <= 200.0);
    assert!(cx.debug_bounds("session-switcher-list").is_some());
}

/// Two registered sessions share a title so only workspace ownership distinguishes them.
fn add_duplicate_sessions(shell: &gpui::Entity<Shell>, cx: &mut App) -> [SessionId; 2] {
    let store = &mut cx.global_mut::<crate::settings::SettingsState>().store;
    let mut destination = store.projects[0].clone();
    destination.name = "gateway".into();
    destination.path = "/grove-shell-gateway-test".into();
    store.projects.push(destination.clone());
    store.workspaces.create("Platform").unwrap();
    store.assign_project_to_active_workspace(&destination.path);
    store.workspaces.select(1);

    let registry = shell.read(cx).runtime.read(cx).registry.clone();
    registry.update(cx, |registry, cx| {
        let local = registry.insert_meta(
            "navigation".into(),
            "/grove-shell-navigation-test".into(),
            Agent::Codex,
        );
        let remote = registry.insert_meta(destination.name, destination.path, Agent::Claude);
        for id in [local, remote] {
            registry.set_restored_title(id, Some("Release checklist".into()));
        }
        cx.notify();
        [local, remote]
    })
}

#[gpui::test]
fn arrows_preview_foreign_sessions_and_escape_restores_source_draft(cx: &mut gpui::TestAppContext) {
    cx.update(init);
    let (shell, cx) = cx.add_window_view(Shell::new);
    let [local, remote] = cx.update(|_, cx| add_duplicate_sessions(&shell, cx));
    draw(cx);
    let composer = cx.debug_bounds("codex-composer-input").unwrap();
    cx.simulate_click(composer.center(), gpui::Modifiers::default());
    cx.simulate_input("Keep the source draft");
    cx.update(|window, cx| window.dispatch_action(Box::new(k::SwitchSession), cx));
    draw(cx);
    cx.simulate_keystrokes("left");
    draw(cx);
    cx.update(|_, cx| {
        let picker = shell.read(cx);
        let rows = picker.switcher_rows(cx);
        assert_eq!(
            rows[picker.selected_index(&rows).unwrap()].target,
            SwitchTarget::Session {
                workspace: 2,
                id: remote
            }
        );
        assert!(!rows.iter().any(|row| row.target
            == SwitchTarget::Session {
                workspace: 1,
                id: local
            }));
        assert_eq!(
            cx.global::<crate::settings::SettingsState>()
                .store
                .workspaces
                .active,
            1
        );
    });
    cx.simulate_keystrokes("escape");
    draw(cx);
    cx.update(|_, cx| {
        let picker = shell.read(cx);
        assert!(picker.switcher_open);
        assert!(picker.switcher_preview_workspace.is_none());
        assert_eq!(picker.switcher_rows(cx).len(), 2);
    });
    cx.simulate_keystrokes("escape");
    draw(cx);
    cx.update(|_, cx| {
        let picker = shell.read(cx);
        assert!(!picker.switcher_open);
        assert_eq!(
            picker
                .sidebar
                .read(cx)
                .dashboard_draft_for_test(cx)
                .as_deref(),
            Some("Keep the source draft")
        );
        assert_eq!(
            cx.global::<crate::settings::SettingsState>()
                .store
                .workspaces
                .active,
            1
        );
    });
    cx.update(|window, cx| window.dispatch_action(Box::new(k::SwitchSession), cx));
    draw(cx);
    cx.update(|_, cx| {
        let picker = shell.read(cx);
        assert_eq!(
            *picker.switcher_selection.as_ref().unwrap(),
            SwitchTarget::Session {
                workspace: 1,
                id: local
            }
        );
    });
    cx.simulate_keystrokes("left enter");
    draw(cx);
    cx.update(|_, cx| {
        assert!(!shell.read(cx).switcher_open);
        assert_eq!(
            shell.read(cx).sidebar.read(cx).selected_session(),
            Some(remote)
        );
        assert_eq!(
            cx.global::<crate::settings::SettingsState>()
                .store
                .workspaces
                .active,
            2
        );
    });
}

#[gpui::test]
fn global_search_disambiguates_duplicate_titles_and_opens_exact_session(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(init);
    let (shell, cx) = cx.add_window_view(Shell::new);
    let [local, remote] = cx.update(|_, cx| add_duplicate_sessions(&shell, cx));
    draw(cx);
    cx.update(|window, cx| window.dispatch_action(Box::new(k::SwitchSession), cx));
    draw(cx);
    cx.simulate_input("release checklist");
    draw(cx);
    cx.update(|_, cx| {
        let picker = shell.read(cx);
        let rows = picker.switcher_rows(cx);
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows[0].target,
            SwitchTarget::Session {
                workspace: 1,
                id: local
            }
        );
        assert_eq!(
            rows[1].target,
            SwitchTarget::Session {
                workspace: 2,
                id: remote
            }
        );
        assert_eq!(rows[0].icon, "codex");
        assert_eq!(rows[1].icon, "claude");
        assert!(rows[1].context.starts_with("Platform / gateway / "));
    });
    cx.simulate_keystrokes("down enter");
    draw(cx);
    cx.update(|_, cx| {
        assert_eq!(
            cx.global::<crate::settings::SettingsState>()
                .store
                .workspaces
                .active,
            2
        );
        assert_eq!(
            shell.read(cx).sidebar.read(cx).selected_session(),
            Some(remote)
        );
        assert_eq!(shell.read(cx).runtime.read(cx).registry.read(cx).len(), 2);
    });
}

fn add_progress_sessions(shell: &gpui::Entity<Shell>, cx: &mut App) {
    use grove_core::provider::{Provider, SavedSession, Snapshot};
    use serde_json::json;
    let registry = shell.read(cx).runtime.read(cx).registry.clone();
    let examples = [
        (Provider::Claude, "Describe changes", 2, 5, ""),
        (
            Provider::Claude,
            "Project messaging redesign",
            5,
            5,
            "I updated the messaging walkthrough to explain how to move a conversation to another project. The new lookup passed all ten tests with sample data.",
        ),
        (
            Provider::Codex,
            "Archived conversation display changes",
            3,
            3,
            "Planned a follow-up so the conversation list shows the project and checkout where each archived session started.",
        ),
    ];
    for (provider, title, done, total, summary) in examples {
        let project = "navigation";
        let path = "/grove-shell-navigation-test";
        let mut saved = SavedSession::empty(title.into(), provider, project.into(), path.into());
        saved.thread_id = Some(title.into());
        let mut state = Snapshot::new(saved);
        state.apply(
            &json!({"method":"turn/started","params":{"threadId":title,"turn":{"id":"first"}}}),
        );
        let plan: Vec<_> = (0..total)
            .map(|i| {
                let status = if i < done { "completed" } else { "pending" };
                json!({"step":format!("Step {i}"),"status":status})
            })
            .collect();
        state.saved.items.push(json!({"type":"plan","plan":plan}));
        if !summary.is_empty() {
            let text = format!("<grove-review-summary>{summary}</grove-review-summary>");
            let item = json!({"id":"reply","type":"agentMessage","text":text});
            state
                .apply(&json!({"method":"item/completed","params":{"threadId":title,"item":item}}));
            state.apply(&json!({
                "method":"turn/completed",
                "params":{"threadId":title,"turn":{"id":"first","status":"completed"}}
            }));
        }
        let (handle, _actions) = grove_core::codex::Handle::channel();
        let (_updates, receive) = std::sync::mpsc::channel();
        let session = cx.new(|cx| {
            crate::entities::codex_session::CodexSession::from_connection(
                state,
                grove_core::codex::Connection {
                    handle: handle.clone(),
                    updates: receive.into(),
                },
                cx,
            )
        });
        registry.update(cx, |registry, cx| {
            let id = registry.insert_meta(project.into(), path.into(), provider.agent());
            registry.attach_codex(id, session, handle);
            registry.set_restored_title(id, Some(title.into()));
            cx.notify();
        });
    }
}

#[gpui::test]
fn switcher_selection_keeps_long_updates_and_task_counts_on_one_line(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(init);
    let (shell, cx) = cx.add_window_view(Shell::new);
    cx.update(|_, cx| add_progress_sessions(&shell, cx));
    draw(cx);
    cx.update(|w, cx| w.dispatch_action(Box::new(k::SwitchSession), cx));
    draw(cx);
    let heights = |cx: &mut gpui::VisualTestContext| {
        [
            "session-switcher-row-0",
            "session-switcher-row-1",
            "session-switcher-row-2",
        ]
        .map(|row| cx.debug_bounds(row).unwrap().size.height)
    };
    for meter in ["session-tasks-0", "session-tasks-1", "session-tasks-2"] {
        assert!(cx.debug_bounds(meter).is_some(), "missing {meter}");
    }
    let before = heights(cx);
    for _ in 0..2 {
        cx.simulate_keystrokes("down");
        draw(cx);
        assert_eq!(heights(cx), before);
    }
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires macOS Metal renderer; captures the switcher and owning shell"]
fn capture_workspace_switcher_states() {
    use gpui::Styled as _;
    let mut cx = gpui::HeadlessAppContext::with_platform(
        crate::platform::test_text_system(),
        std::sync::Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        init(cx);
        crate::fonts::register(cx).unwrap();
        assert!(grove_core::theme::set_by_name("grove-dark"));
        c::sync_component_theme(cx);
    });
    let output = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(".grove-artifacts/switcher-native/activity");
    fs_err::create_dir_all(&output).unwrap();
    let initial_store = cx.update(|cx| cx.global::<crate::settings::SettingsState>().store.clone());
    for (width, height, zoom, progress) in [
        (1080., 760., 1.1, true),
        (390., 620., 1., true),
        (1040., 740., 1., false),
        (400., 520., 1., false),
        (640., 540., 1.25, false),
    ] {
        cx.update(|cx| {
            assert!(grove_core::theme::set_by_name(if width <= 400. {
                "grove-light"
            } else {
                "grove-dark"
            }));
            c::sync_component_theme(cx);
            cx.set_global(crate::zoom::ZoomState::new(zoom));
        });
        cx.update(|cx| {
            cx.global_mut::<crate::settings::SettingsState>().store = initial_store.clone();
        });
        let mut shell = None;
        let window = cx
            .open_window(
                gpui::size(gpui::px(width), gpui::px(height)),
                |window, cx| {
                    let view = cx.new(|cx| Shell::new(window, cx));
                    if progress {
                        add_progress_sessions(&view, cx);
                    } else {
                        let [local, remote] = add_duplicate_sessions(&view, cx);
                        let runtime = view.read(cx).runtime.clone();
                        runtime.read(cx).activity.clone().update(cx, |store, _| {
                            store.set_state_for_test(local, ActivityState::WaitingForInput);
                            store.set_state_for_test(remote, ActivityState::Done);
                        });
                        let workspaces = &mut cx
                            .global_mut::<crate::settings::SettingsState>()
                            .store
                            .workspaces;
                        workspaces.create("Mobile").unwrap();
                        workspaces.create("Infrastructure previews").unwrap();
                        workspaces.select(1);
                    }
                    shell = Some(view.clone());
                    cx.new(|cx| {
                        gpui_component::Root::new(view, window, cx)
                            .bordered(false)
                            .bg(c::BG())
                    })
                },
            )
            .unwrap();
        let shell = shell.unwrap();
        let states: &[_] = if progress {
            cx.run_until_parked();
            cx.update(|cx| {
                let runtime = shell.read(cx).runtime.read(cx);
                let ids: Vec<_> = runtime
                    .registry
                    .read(cx)
                    .all()
                    .iter()
                    .map(|m| m.id)
                    .collect();
                runtime.activity.clone().update(cx, |activity, cx| {
                    for id in ids {
                        activity.acknowledge(id, cx);
                    }
                });
            });
            &["open", "session"]
        } else {
            &["open", "preview", "search", "workspace", "session"]
        };
        for &state in states {
            cx.update_window(window.into(), |_, window, cx| {
                shell.update(cx, |shell, cx| match state {
                    "open" => shell.open_switcher(window, cx),
                    "workspace" => shell
                        .switcher_input
                        .update(cx, |input, cx| input.replace_all("Grove", window, cx)),
                    "preview" | "session" => {
                        shell.switcher_key(
                            &gpui::KeyDownEvent {
                                keystroke: gpui::Keystroke::parse(if state == "preview" {
                                    "left"
                                } else {
                                    "down"
                                })
                                .unwrap(),
                                is_held: false,
                                prefer_character_input: false,
                            },
                            window,
                            cx,
                        );
                    }
                    _ => {
                        shell.switcher_preview_workspace = None;
                        shell.switcher_input.update(cx, |input, cx| {
                            input.replace_all("Release checklist", window, cx);
                        });
                    }
                });
            })
            .unwrap();
            for _ in 0..3 {
                cx.advance_clock(std::time::Duration::from_millis(16));
                cx.run_until_parked();
                cx.update_window(window.into(), |_, window, cx| {
                    window.simulate_next_frame(cx);
                    let _ = window.draw(cx);
                })
                .unwrap();
            }
            cx.capture_screenshot(window.into())
                .unwrap()
                .save(output.join(format!("{width:.0}-{state}.png")))
                .unwrap();
        }
        cx.update_window(window.into(), |_, window, _| window.remove_window())
            .unwrap();
    }
}

#[gpui::test]
fn machines_switcher_roundtrip(cx: &mut gpui::TestAppContext) {
    cx.update(init);
    let (shell, cx) = cx.add_window_view(Shell::new);
    cx.update(|w, cx| shell.update(cx, |shell, cx| shell.open_machines(w, cx)));
    draw(cx);
    assert!(cx.debug_bounds("computer-share").is_some());
    assert!(cx.debug_bounds("machine-address").is_none());
    for tile in ["computer-connect", "computer-alternatives", "computer-link"] {
        if tile == "computer-alternatives" {
            let field = cx.debug_bounds("pair-digits").expect("one pairing field");
            assert_eq!(field.size.height, gpui::px(FIELD_H));
            cx.simulate_keystrokes("0 1 2 3 4 5");
            draw(cx);
            assert_eq!(cx.debug_bounds("pair-digits"), Some(field));
        }
        let bounds = cx.debug_bounds(tile).expect("guided computer choice");
        cx.simulate_click(bounds.center(), gpui::Modifiers::default());
        draw(cx);
    }
    assert!(cx.debug_bounds("machine-address").is_some());
    assert!(cx.debug_bounds("machine-invite").is_some());
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(cx.debug_bounds("computer-share").is_some());
    cx.simulate_keystrokes("escape");
    draw(cx);
    cx.update(|_, cx| assert!(!shell.read(cx).machines_open));
}

#[gpui::test]
fn settings_from_connected_panel_preserves_selection(cx: &mut gpui::TestAppContext) {
    cx.update(init);
    let (shell, cx) = cx.add_window_view(Shell::new);
    draw(cx);
    let panel = cx.update(|w, cx| {
        shell.update(cx, |shell, cx| {
            shell.open_machines(w, cx);
            shell.machines_open = false;
            let panel = shell.machines.clone().unwrap();
            shell
                .sidebar
                .update(cx, |sidebar, cx| sidebar.present_remote(panel.clone(), cx));
            panel
        })
    });
    draw(cx);
    let settings = cx.debug_bounds("sidebar-settings").unwrap();
    cx.simulate_click(settings.center(), gpui::Modifiers::default());
    draw(cx);
    assert!(cx.debug_bounds("settings-heading").is_some());
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(cx.debug_bounds("settings-heading").is_none());
    cx.update(|_, cx| {
        assert_eq!(
            shell.read(cx).sidebar.read(cx).connected.as_ref(),
            Some(&panel)
        );
    });
}

#[gpui::test]
fn switcher_workspace_search_previews_then_restores_highlight(cx: &mut gpui::TestAppContext) {
    cx.update(init);
    let (shell, cx) = cx.add_window_view(Shell::new);
    let [_, remote] = cx.update(|_, cx| add_duplicate_sessions(&shell, cx));
    draw(cx);
    cx.update(|w, cx| w.dispatch_action(Box::new(k::SwitchSession), cx));
    draw(cx);
    cx.simulate_input("Platform");
    draw(cx);
    cx.update(|_, cx| {
        let s = shell.read(cx);
        assert_eq!(s.switcher_selection, Some(SwitchTarget::Workspace(2)));
        assert_eq!(
            s.switcher_rows(cx)[1].target,
            SwitchTarget::Session {
                workspace: 2,
                id: remote
            }
        );
    });
    cx.simulate_keystrokes("down");
    draw(cx);
    cx.update(|_, cx| {
        assert_eq!(
            shell.read(cx).switcher_selection,
            Some(SwitchTarget::Session {
                workspace: 2,
                id: remote
            })
        )
    });
    cx.simulate_keystrokes("up enter");
    draw(cx);
    cx.update(|w, cx| {
        let s = shell.read(cx);
        assert_eq!(s.switcher_preview_workspace, Some(2));
        assert_eq!(
            s.switcher_selection,
            Some(SwitchTarget::Session {
                workspace: 2,
                id: remote
            })
        );
        assert!(s.switcher_input.read(cx).focus_handle(cx).is_focused(w));
        assert_eq!(
            cx.global::<crate::settings::SettingsState>()
                .store
                .workspaces
                .active,
            1
        );
    });
    cx.simulate_keystrokes("escape");
    draw(cx);
    cx.update(|_, cx| {
        let s = shell.read(cx);
        assert_eq!(s.switcher_query, "Platform");
        assert_eq!(s.switcher_selection, Some(SwitchTarget::Workspace(2)));
        assert!(s.switcher_preview_workspace.is_none());
    });
    cx.simulate_keystrokes("escape");
    draw(cx);
    cx.simulate_input("@");
    draw(cx);
    cx.update(|_, cx| {
        let s = shell.read(cx);
        assert!(s.switcher_menu.is_some());
        assert_eq!(s.switcher_rows(cx).len(), 2);
        assert!(s
            .switcher_rows(cx)
            .iter()
            .all(|row| matches!(row.target, SwitchTarget::Workspace(_))));
    });
    cx.simulate_keystrokes("up tab");
    draw(cx);
    cx.update(|_, cx| {
        let s = shell.read(cx);
        assert_eq!(s.switcher_preview_workspace, Some(2));
        assert_eq!(
            s.switcher_selection,
            Some(SwitchTarget::Session {
                workspace: 2,
                id: remote
            })
        );
    });
    cx.simulate_keystrokes("escape");
    draw(cx);
    cx.update(|_, cx| {
        let s = shell.read(cx);
        assert_eq!(s.switcher_query, "@");
        assert_eq!(s.switcher_selection, Some(SwitchTarget::Workspace(2)));
    });
}

#[gpui::test]
fn switcher_shift_arrows_cycle_filters_and_keep_them_across_previews(
    cx: &mut gpui::TestAppContext,
) {
    use super::super::switcher::Filter;
    cx.update(init);
    let (shell, cx) = cx.add_window_view(Shell::new);
    let [_, remote] = cx.update(|_, cx| add_duplicate_sessions(&shell, cx));
    cx.update(|_, cx| {
        let activity = shell.read(cx).runtime.read(cx).activity.clone();
        activity.update(cx, |store, cx| {
            store.set_state_for_test(remote, ActivityState::Done);
            cx.notify();
        });
    });
    draw(cx);
    cx.update(|w, cx| w.dispatch_action(Box::new(k::SwitchSession), cx));
    draw(cx);
    for (key, filter, scope) in [
        ("shift-right", Filter::Needs, None),
        ("shift-right", Filter::Unread, None),
        ("right", Filter::Unread, Some(1)),
        ("right", Filter::Unread, Some(2)),
        ("escape", Filter::Unread, None),
        ("left", Filter::Unread, Some(2)),
        ("right", Filter::Unread, None),
        ("shift-right", Filter::All, None),
        ("shift-left", Filter::Unread, None),
        ("shift-left", Filter::Needs, None),
        ("shift-left", Filter::All, None),
    ] {
        cx.simulate_keystrokes(key);
        draw(cx);
        cx.update(|w, cx| {
            let s = shell.read(cx);
            assert_eq!(s.switcher_filter, filter, "after {key}");
            assert_eq!(s.switcher_preview_workspace, scope, "after {key}");
            if filter == Filter::Unread {
                assert_eq!(
                    s.switcher_selection,
                    (scope != Some(1)).then_some(SwitchTarget::Session {
                        workspace: 2,
                        id: remote
                    })
                );
            }
            assert!(s.switcher_input.read(cx).focus_handle(cx).is_focused(w));
            assert_eq!(
                cx.global::<crate::settings::SettingsState>()
                    .store
                    .workspaces
                    .active,
                1
            );
        });
    }
    cx.simulate_input("release");
    draw(cx);
    cx.simulate_keystrokes("left shift-left");
    draw(cx);
    cx.update(|_, cx| {
        let s = shell.read(cx);
        assert_eq!(s.switcher_query, "release");
        assert_eq!(s.switcher_filter, Filter::All);
        assert_eq!(s.switcher_preview_workspace, None);
        assert_eq!(s.switcher_input.read(cx).selected_value().as_str(), "s");
    });
    cx.simulate_keystrokes("right");
    draw(cx);
    cx.update(|_, cx| assert_eq!(shell.read(cx).switcher_preview_workspace, None));
}

#[gpui::test]
fn workspace_name_previews_and_arrow_opens_without_activating_a_session(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(init);
    let (shell, cx) = cx.add_window_view(Shell::new);
    let [_, other] = cx.update(|_, cx| add_duplicate_sessions(&shell, cx));
    draw(cx);
    cx.update(|w, cx| w.dispatch_action(Box::new(k::SwitchSession), cx));
    draw(cx);
    let more = cx.debug_bounds("switcher-more").unwrap();
    cx.simulate_click(more.center(), gpui::Modifiers::default());
    draw(cx);
    let ws = cx.debug_bounds("switcher-workspace-2").unwrap();
    cx.simulate_click(ws.center(), gpui::Modifiers::default());
    draw(cx);
    cx.update(|_, cx| {
        let s = shell.read(cx);
        assert!(s.switcher_open);
        assert_eq!(s.switcher_preview_workspace, Some(2));
        assert_eq!(
            s.switcher_selection,
            Some(SwitchTarget::Session {
                workspace: 2,
                id: other
            })
        );
        assert_eq!(
            cx.global::<crate::settings::SettingsState>()
                .store
                .workspaces
                .active,
            1
        );
    });
    cx.simulate_keystrokes("escape");
    draw(cx);
    cx.update(|_, cx| assert_eq!(shell.read(cx).switcher_preview_workspace, None));
    let arrow = cx.debug_bounds("switcher-open-2").unwrap();
    cx.simulate_click(arrow.center(), gpui::Modifiers::default());
    draw(cx);
    cx.update(|_, cx| {
        assert!(!shell.read(cx).switcher_open);
        assert_eq!(
            cx.global::<crate::settings::SettingsState>()
                .store
                .workspaces
                .active,
            2
        );
    });
}

#[gpui::test]
fn incoming_activity_preserves_selection_and_filters_by_attention(cx: &mut gpui::TestAppContext) {
    cx.update(init);
    let (shell, cx) = cx.add_window_view(Shell::new);
    let [first, other] = cx.update(|_, cx| add_duplicate_sessions(&shell, cx));
    draw(cx);
    cx.update(|w, cx| w.dispatch_action(Box::new(k::SwitchSession), cx));
    draw(cx);
    cx.update(|_, cx| {
        let s = shell.read(cx);
        assert_eq!(
            s.switcher_selection,
            Some(SwitchTarget::Session {
                workspace: 1,
                id: first
            })
        );
        let activity = s.runtime.read(cx).activity.clone();
        activity.update(cx, |store, cx| {
            store.set_state_for_test(other, ActivityState::Done);
            cx.notify();
        });
        let s = shell.read(cx);
        let rows = s.switcher_rows(cx);
        assert_eq!(
            rows[0].target,
            SwitchTarget::Session {
                workspace: 2,
                id: other
            }
        );
        assert_eq!(s.selected_index(&rows), Some(1));
    });
    draw(cx);
    let unread = cx.debug_bounds("switcher-unread").unwrap();
    cx.simulate_click(unread.center(), gpui::Modifiers::default());
    draw(cx);
    cx.update(|_, cx| {
        let s = shell.read(cx);
        assert_eq!(s.switcher_rows(cx).len(), 1);
        assert_eq!(
            s.switcher_selection,
            Some(SwitchTarget::Session {
                workspace: 2,
                id: other
            })
        );
        let registry = s.runtime.read(cx).registry.clone();
        registry.update(cx, |r, cx| {
            r.remove(other);
            cx.notify();
        });
    });
    cx.simulate_keystrokes("enter");
    draw(cx);
    cx.update(|_, cx| {
        let s = shell.read(cx);
        assert!(s.switcher_open);
        assert!(s.switcher_error.is_some());
        assert_eq!(
            cx.global::<crate::settings::SettingsState>()
                .store
                .workspaces
                .active,
            1
        );
    });
}
