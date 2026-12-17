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
fn switcher_groups_workspaces_and_current_workspace_sessions(cx: &mut gpui::TestAppContext) {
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
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].target, SwitchTarget::Workspace(1));
        assert!(rows[0].current);
        assert_eq!(rows[1].target, SwitchTarget::Workspace(2));
        assert!(!rows[1].current);
        assert_eq!(rows[2].target, SwitchTarget::Session(session));
        assert_eq!(switcher_default_index(&rows), 2);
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
            assert_eq!(switcher_default_index(&rows), 0);
            shell.switcher_query = "navigation-test".into();
            let rows = shell.switcher_rows(cx);
            assert_eq!(rows.len(), 1);
            assert!(matches!(rows[0].target, SwitchTarget::Session(_)));
            shell.switcher_query = "unmatched".into();
            assert!(shell.switcher_rows(cx).is_empty());
        });
    });
}

#[gpui::test]
fn switcher_search_enter_activates_workspace(cx: &mut gpui::TestAppContext) {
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
    cx.simulate_keystrokes("enter");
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
    cx.simulate_keystrokes("up enter");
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
    cx.simulate_keystrokes("enter");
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
    assert!(cx.debug_bounds("session-switcher-row-0").is_some());
    cx.update(|_, cx| {
        assert_eq!(
            shell.read(cx).sidebar.read(cx).visible_session_targets(cx),
            [] as [(crate::entities::session_registry::SessionId, String); 0]
        );
    });
    assert!(cx.debug_bounds("session-switcher-new-session").is_some());
    cx.update(|_, cx| {
        let shell = shell.read(cx);
        assert_eq!(shell.switcher_rows(cx).len(), 1);
        assert_eq!(shell.switcher_index, 0);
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
fn tab_previews_foreign_sessions_and_escape_restores_source_draft(cx: &mut gpui::TestAppContext) {
    cx.update(init);
    let (shell, cx) = cx.add_window_view(Shell::new);
    let [local, remote] = cx.update(|_, cx| add_duplicate_sessions(&shell, cx));
    draw(cx);
    let composer = cx.debug_bounds("codex-composer-input").unwrap();
    cx.simulate_click(composer.center(), gpui::Modifiers::default());
    cx.simulate_input("Keep the source draft");
    cx.update(|window, cx| window.dispatch_action(Box::new(k::SwitchSession), cx));
    draw(cx);
    cx.simulate_keystrokes("up tab");
    draw(cx);
    cx.update(|_, cx| {
        let picker = shell.read(cx);
        let rows = picker.switcher_rows(cx);
        assert_eq!(
            rows[picker.switcher_index].target,
            SwitchTarget::Session(remote)
        );
        assert!(!rows
            .iter()
            .any(|row| row.target == SwitchTarget::Session(local)));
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
            picker.switcher_rows(cx)[picker.switcher_index].target,
            SwitchTarget::Session(local)
        );
    });
    cx.simulate_keystrokes("up tab enter");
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
        assert_eq!(rows[0].target, SwitchTarget::Session(local));
        assert_eq!(rows[1].target, SwitchTarget::Session(remote));
        assert_eq!(rows[0].icon, "codex");
        assert_eq!(rows[1].icon, "claude");
        assert!(rows[1]
            .context
            .as_deref()
            .unwrap()
            .starts_with("Platform / gateway / "));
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
    let output =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(".grove-artifacts/switcher-native");
    fs_err::create_dir_all(&output).unwrap();
    let initial_store = cx.update(|cx| cx.global::<crate::settings::SettingsState>().store.clone());
    for (width, height) in [(1040., 740.), (400., 520.)] {
        cx.update(|cx| {
            cx.global_mut::<crate::settings::SettingsState>().store = initial_store.clone();
        });
        let mut shell = None;
        let window = cx
            .open_window(
                gpui::size(gpui::px(width), gpui::px(height)),
                |window, cx| {
                    let view = cx.new(|cx| Shell::new(window, cx));
                    add_duplicate_sessions(&view, cx);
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
        for state in ["open", "preview", "search"] {
            cx.update_window(window.into(), |_, window, cx| {
                shell.update(cx, |shell, cx| match state {
                    "open" => shell.open_switcher(window, cx),
                    "preview" => {
                        shell.switcher_index = 1;
                        shell.switcher_key(
                            &gpui::KeyDownEvent {
                                keystroke: gpui::Keystroke::parse("tab").unwrap(),
                                is_held: false,
                                prefer_character_input: false,
                            },
                            window,
                            cx,
                        );
                    }
                    _ => shell.switcher_input.update(cx, |input, cx| {
                        input.replace_all("Release checklist", window, cx);
                    }),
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
    cx.update(|_, cx| assert!(shell.read(cx).sidebar.read(cx).connected.as_ref() == Some(&panel)));
}
