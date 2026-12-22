//! Real GPUI input on the sidebar with a local, provider-free checkout.
use super::*;
use crate::views::sidebar::global_navigation::Destination;
use gpui::{px, size, AppContext as _, Modifiers, MouseButton, VisualTestContext};
use grove_core::provider::Provider;

fn checkout() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    assert!(std::process::Command::new("git")
        .args(["init", "-q", "-b", "feat/remote-connections"])
        .current_dir(dir.path())
        .status()
        .unwrap()
        .success());
    dir
}

fn init(path: &str, cx: &mut App) {
    gpui_component::init(cx);
    let mut settings = grove_core::storage::Store::default();
    settings.projects.push(grove_core::storage::Project {
        name: "grove".into(),
        path: path.into(),
        archived: false,
        worktree_dir: None,
        dashboard_model: None,
        scripts: grove_core::storage::ProjectScripts::default(),
    });
    settings.assign_project_to_active_workspace(path);
    cx.set_global(SettingsState::new(settings));
    cx.set_global(crate::zoom::CurrentPtyDims::default());
    cx.set_global(crate::zoom::ZoomState::new(1.));
    cx.set_reduce_motion(true);
}

fn fixture(
    path: &str,
    provider: Provider,
    window: &mut Window,
    cx: &mut Context<Sidebar>,
) -> Sidebar {
    let mut snapshot = pane::tests::example(provider, path);
    pane::tests::add_activity(&mut snapshot);
    attached_session(path, snapshot, window, cx)
}

fn attached_session(
    path: &str,
    snapshot: grove_core::provider::Snapshot,
    window: &mut Window,
    cx: &mut Context<Sidebar>,
) -> Sidebar {
    let runtime = cx.new(Runtime::new);
    runtime.read(cx).tree.clone().update(cx, |tree, _| {
        tree.set_active_worktrees(
            0,
            vec![grove_core::git::Worktree {
                path: path.into(),
                branch: "feat/remote-connections".into(),
                mtime: None,
                is_main: true,
            }],
        );
    });
    // An attached session enables Side chat. A pending dashboard draft
    // deliberately disables that action, even if it has a transcript.
    let (handle, _actions) = grove_core::codex::Handle::channel();
    let (_updates, receive) = std::sync::mpsc::channel();
    let session = cx.new(|cx| {
        crate::entities::codex_session::CodexSession::from_connection(
            snapshot,
            grove_core::codex::Connection {
                handle,
                updates: receive.into(),
            },
            cx,
        )
    });
    let id = runtime.update(cx, |r, cx| r.adopt_dashboard_session(session, cx));
    let mut view = Sidebar::new(runtime.clone(), window, cx);
    let settings =
        cx.new(|cx| crate::views::settings_panel::SettingsPanel::new(runtime.clone(), cx));
    view.set_settings_panel(settings, cx);
    view.initial_selection_pending = false;
    view.dashboard_open = false;
    view.mode = ViewMode::List;
    view.destination = Destination::Sessions;
    view.selection = Some(Selection::Session(id));
    view.snapshot = runtime.update(cx, |r, cx| r.snapshot(cx));
    view.checkout_panel.hidden = false;
    view.checkout_panel.expanded = true;
    view
}

fn draw(cx: &mut VisualTestContext) {
    for _ in 0..2 {
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.simulate_next_frame(cx);
            let _ = window.draw(cx);
        });
    }
}

fn bounds(cx: &mut VisualTestContext, id: &'static str) -> gpui::Bounds<gpui::Pixels> {
    cx.debug_bounds(id)
        .unwrap_or_else(|| panic!("missing {id}"))
}

fn click(cx: &mut VisualTestContext, id: &'static str) {
    let center = bounds(cx, id).center();
    cx.simulate_click(center, Modifiers::default());
    draw(cx);
}

#[gpui::test]
fn pane_rail_and_divider_accept_pointer_and_keyboard(cx: &mut gpui::TestAppContext) {
    let repo = checkout();
    let path = repo.path().to_str().unwrap();
    cx.update(|cx| init(path, cx));
    let (sidebar, cx) = cx.add_window_view(|w, cx| fixture(path, Provider::Codex, w, cx));
    cx.simulate_resize(size(px(1280.), px(850.)));
    draw(cx);
    let pane = bounds(cx, "session-pane");
    assert_eq!(pane.right(), px(1280.));
    assert_eq!(pane.top(), px(0.));
    assert_eq!(pane.bottom(), px(850.));
    assert_eq!(pane.size.width, px(pane::DEFAULT_WIDTH));
    let heading = bounds(cx, "session-pane-heading");
    let rail = bounds(cx, "session-pane-rail");
    let activity = bounds(cx, "session-header-activity");
    let title = bounds(cx, "session-header-title-1");
    let header = bounds(cx, "terminal-header-1");
    assert_eq!(heading.bottom(), header.bottom());
    assert_eq!(heading.size.height, px(pane::HEADER_H));
    assert_eq!(rail.size.width, px(pane::RAIL_W));
    assert_eq!(rail.right(), pane.right());
    assert_eq!(rail.top(), heading.bottom());
    assert_eq!(rail.bottom(), pane.bottom());
    assert!(activity.top() >= title.bottom());
    assert!(bounds(cx, "session-header-step").right() <= bounds(cx, "session-project-menu").left());
    assert!(
        bounds(cx, "session-header-meter").left() >= bounds(cx, "session-header-status-1").right()
    );
    assert!(cx.debug_bounds("side-container-controls").is_none());
    assert!(cx.debug_bounds("side-chat-toggle").is_none());
    assert!(cx.debug_bounds("files-toggle").is_none());
    assert!(bounds(cx, "session-panel-toggle").left() >= pane.left());
    assert_eq!(bounds(cx, "session-page-session").right(), rail.left());
    let mut bottom = heading.bottom();
    for tab in [
        "session-tab-session",
        "session-tab-changes",
        "session-tab-artifacts",
        "session-tab-files",
        "session-tab-chat",
    ] {
        let rect = bounds(cx, tab);
        assert!(
            rect.top() > bottom && rect.left() > rail.left() && rect.right() < rail.right(),
            "{tab}: {rect:?}"
        );
        assert_eq!(rect.size.width, rect.size.height);
        bottom = rect.bottom();
    }
    let composer = bounds(cx, "codex-composer");
    let tasks = bounds(cx, "codex-task-list");
    assert!(composer.right() <= pane.left() && pane.left() <= tasks.left());
    assert!(cx.debug_bounds("session-task-progress").is_none());
    click(cx, "session-tab-changes");
    assert!(cx.debug_bounds("session-page-changes").is_some());
    assert!(cx.debug_bounds("codex-task-list").is_none());
    assert_eq!(bounds(cx, "codex-composer"), composer);
    assert!(cx.debug_bounds("session-task-progress").is_some());
    for (key, selected) in [
        ("right", "session-page-artifacts"),
        ("down", "session-page-files"),
        ("down", "session-page-chat"),
        ("down", "session-page-session"),
        ("up", "session-page-chat"),
        ("home", "session-page-session"),
        ("end", "session-page-chat"),
        ("left", "session-page-files"),
        ("up", "session-page-artifacts"),
    ] {
        cx.simulate_keystrokes(key);
        draw(cx);
        assert!(
            cx.debug_bounds(selected).is_some(),
            "{key} should activate {selected}"
        );
        assert_eq!(bounds(cx, "codex-composer"), composer);
    }
    // Only the active tab is a tab stop. One forward step exits the tab group.
    cx.update(gpui::Window::focus_next);
    cx.simulate_keystrokes("left");
    draw(cx);
    assert!(cx.debug_bounds("session-page-artifacts").is_some());
    // The empty page has no controls, so Tab goes directly to the divider.
    assert_eq!(
        bounds(cx, "session-pane").size.width,
        px(pane::DEFAULT_WIDTH + SPACE_LG)
    );
    cx.simulate_keystrokes("enter");
    draw(cx);
    click(cx, "session-task-progress");
    assert_eq!(bounds(cx, "codex-task-list"), tasks);

    click(cx, "session-pane-divider");
    sidebar.read_with(cx, |sidebar, _| {
        assert!(
            sidebar.checkout_panel.peek.is_none(),
            "the divider must shield the agent row below it"
        );
    });
    for (key, expected) in [
        ("left", pane::DEFAULT_WIDTH + SPACE_LG),
        ("home", pane::MIN_WIDTH),
        ("end", pane::MAX_WIDTH),
        ("enter", pane::DEFAULT_WIDTH),
    ] {
        cx.simulate_keystrokes(key);
        draw(cx);
        assert_eq!(
            bounds(cx, "session-pane").size.width,
            px(expected),
            "divider {key}"
        );
    }
    // A coalesced move can cross the drag threshold and leave the hitbox in
    // one event. Apply the final pointer position even without a second move.
    let start = bounds(cx, "session-pane-divider").center();
    let end = start - gpui::point(px(55.), px(0.));
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::default());
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
    draw(cx);
    assert_eq!(
        bounds(cx, "session-pane").size.width,
        px(pane::DEFAULT_WIDTH + 55.)
    );
    cx.simulate_keystrokes("enter");
    draw(cx);
    let start = bounds(cx, "session-pane-divider").center();
    let end = start - gpui::point(px(70.), px(0.));
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    for pos in [start - gpui::point(px(12.), px(0.)), end] {
        cx.simulate_mouse_move(pos, Some(MouseButton::Left), Modifiers::default());
        draw(cx);
    }
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::default());
    draw(cx);
    let dragged = bounds(cx, "session-pane").size.width;
    assert_eq!(dragged, px(pane::DEFAULT_WIDTH + 70.));
    cx.simulate_resize(size(px(650.), px(620.)));
    draw(cx);
    assert_eq!(bounds(cx, "session-pane").size.width, px(320.));
    cx.simulate_resize(size(px(1280.), px(850.)));
    draw(cx);
    assert_eq!(bounds(cx, "session-pane").size.width, dragged);
    let before_close = bounds(cx, "codex-composer");
    cx.update(|window, cx| {
        sidebar.update(cx, |side, cx| {
            cx.set_reduce_motion(false);
            side.toggle_session_panel(window, cx);
            side.hold_panel_motion_at_start();
        });
    });
    draw(cx);
    assert!(cx.debug_bounds("session-pane").is_none());
    assert_eq!(bounds(cx, "codex-composer"), before_close);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    draw(cx);
    assert!(bounds(cx, "codex-composer").right() <= px(1280.));
    click(cx, "session-panel-toggle");
    assert_eq!(bounds(cx, "session-pane").size.width, dragged);
}

#[gpui::test]
fn hidden_header_reacts_to_in_place_task_transitions(cx: &mut gpui::TestAppContext) {
    let repo = checkout();
    let path = repo.path().to_str().unwrap();
    cx.update(|cx| init(path, cx));
    let (sidebar, cx) = cx.add_window_view(|w, cx| fixture(path, Provider::Claude, w, cx));
    cx.simulate_resize(size(px(1280.), px(810.)));
    draw(cx);
    click(cx, "session-tab-changes");
    click(cx, "session-panel-toggle");
    let session = sidebar.read_with(cx, |side, cx| {
        let id = side.pane_session(cx).unwrap();
        side.runtime
            .read(cx)
            .registry
            .read(cx)
            .codex(id)
            .unwrap()
            .clone()
    });
    let composer = bounds(cx, "codex-composer");
    for (status, step_visible) in [("pending", false), ("inProgress", true)] {
        cx.update(|_, cx| {
            session.update(cx, |s, cx| {
                s.state.saved.items[1]["plan"][2]["status"] = status.into();
                cx.notify();
            });
        });
        draw(cx);
        assert_eq!(
            cx.debug_bounds("session-header-step").is_some(),
            step_visible
        );
        assert!(cx.debug_bounds("session-task-progress").is_some());
        assert!(cx.debug_bounds("session-pane").is_none());
        assert_eq!(bounds(cx, "codex-composer"), composer);
    }
    cx.update(|_, cx| {
        session.update(cx, |s, cx| {
            s.state.saved.items[1]["plan"] = serde_json::json!([]);
            cx.notify();
        });
    });
    draw(cx);
    assert!(cx.debug_bounds("session-header-step").is_none());
    assert!(cx.debug_bounds("session-task-progress").is_none());
    click(cx, "session-panel-toggle");
    assert!(cx.debug_bounds("session-page-changes").is_some());
}

#[gpui::test]
fn pane_compact_navigation_keeps_scroll_and_restores_chat(cx: &mut gpui::TestAppContext) {
    let repo = checkout();
    let path = repo.path().to_str().unwrap();
    cx.update(|cx| init(path, cx));
    let (_, cx) = cx.add_window_view(|w, cx| fixture(path, Provider::Claude, w, cx));
    cx.simulate_resize(size(px(480.), px(365.)));
    draw(cx);
    let composer = bounds(cx, "codex-composer");
    assert!(cx.debug_bounds("session-pane").is_none());
    assert!(cx.debug_bounds("session-task-progress").is_none());
    assert!(cx.debug_bounds("session-restore-progress").is_some());
    click(cx, "session-panel-toggle");
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(cx.debug_bounds("session-pane").is_none());
    assert_eq!(bounds(cx, "codex-composer"), composer);
    cx.simulate_keystrokes("enter");
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("enter").unwrap(),
    });
    draw(cx);
    assert!(cx.debug_bounds("codex-composer").is_none());
    assert_eq!(bounds(cx, "session-pane").size, size(px(480.), px(365.)));
    assert!(cx.debug_bounds("session-pane-divider").is_none());
    let tabs = bounds(cx, "session-tab-session");
    let tasks = bounds(cx, "codex-task-list");
    let page = bounds(cx, "session-page-session");
    cx.simulate_event(gpui::ScrollEvent {
        position: page.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-105.))),
        modifiers: Modifiers::default(),
        touch_phase: gpui::TouchPhase::Moved,
        source: gpui::ScrollSource::Pointer,
    });
    draw(cx);
    let moved = bounds(cx, "codex-task-list");
    assert!(moved.top() < tasks.top());
    assert_eq!(bounds(cx, "session-tab-session"), tabs);
    click(cx, "session-tab-artifacts");
    assert!(cx.debug_bounds("session-page-artifacts").is_some());
    click(cx, "session-tab-session");
    assert_eq!(bounds(cx, "codex-task-list"), moved);
    click(cx, "session-pane-back");
    assert!(cx.debug_bounds("session-pane").is_none());
    assert_eq!(bounds(cx, "codex-composer"), composer);
    cx.simulate_resize(size(px(1280.), px(810.)));
    draw(cx);
    assert!(cx.debug_bounds("session-page-session").is_some());
    click(cx, "session-panel-toggle");
    assert!(cx.debug_bounds("session-pane").is_none());
    for (id, tool) in [
        ("session-tab-files", "session-page-files"),
        ("session-tab-chat", "session-page-chat"),
    ] {
        click(cx, "session-panel-toggle");
        click(cx, id);
        assert!(cx.debug_bounds(tool).is_some(), "open {id}");
        click(cx, id);
        assert!(
            cx.debug_bounds(tool).is_some(),
            "reselecting {id} stays on the tool"
        );
        click(cx, "session-panel-toggle");
        assert!(cx.debug_bounds("session-pane").is_none());
        assert!(cx.debug_bounds("session-task-progress").is_some());
        click(cx, "session-panel-toggle");
        assert!(cx.debug_bounds(tool).is_some(), "restore {id}");
        click(cx, "session-tab-session");
        click(cx, "session-panel-toggle");
    }
    cx.simulate_resize(size(px(480.), px(400.)));
    draw(cx);
    click(cx, "session-panel-toggle");
    click(cx, "session-tab-chat");
    assert!(cx.debug_bounds("session-page-chat").is_some());
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(cx.debug_bounds("session-page-session").is_some());
    click(cx, "session-pane-back");
    cx.simulate_resize(size(px(1280.), px(810.)));
    draw(cx);
    assert!(cx.debug_bounds("session-pane").is_none());
}

#[gpui::test]
fn tight_header_keeps_tasks_clear_of_the_toolbar(cx: &mut gpui::TestAppContext) {
    let repo = checkout();
    let path = repo.path().to_str().unwrap();
    cx.update(|cx| init(path, cx));
    let (_, cx) = cx.add_window_view(|w, cx| fixture(path, Provider::Claude, w, cx));
    cx.simulate_resize(size(px(256.), px(460.)));
    draw(cx);
    let tasks = bounds(cx, "session-restore-progress");
    let tools = bounds(cx, "session-project-menu");
    assert!(tasks.left() >= tools.right());
    assert!(tasks.right() <= px(256.));
    assert!(cx.debug_bounds("session-task-progress").is_none());
    let edit = bounds(cx, "edit-session-title-1");
    assert!(edit.right() <= tools.left(), "{edit:?} overlaps {tools:?}");
    let composer = bounds(cx, "codex-composer");
    let summary = bounds(cx, "codex-model-effort-summary");
    assert!(composer.left() < summary.left() && summary.right() < composer.right());
    click(cx, "session-panel-toggle");
    assert!(cx.debug_bounds("session-page-session").is_some());
    assert!(bounds(cx, "session-tab-artifacts").right() <= px(256.));
}

#[gpui::test]
fn changes_retry_and_file_browser_restore_the_owning_conversation(cx: &mut gpui::TestAppContext) {
    let repo = checkout();
    let path = repo.path().to_str().unwrap();
    cx.update(|cx| init(path, cx));
    let (sidebar, cx) = cx.add_window_view(|w, cx| fixture(path, Provider::Claude, w, cx));
    cx.simulate_resize(size(px(1280.), px(810.)));
    draw(cx);
    let (id, original) = sidebar.read_with(cx, |side, cx| {
        let id = side.pane_session(cx).unwrap();
        (id, side.codex_views[&id].clone())
    });
    click(cx, "session-tab-changes");
    assert!(cx.debug_bounds("checkout-files").is_some());
    assert!(cx.debug_bounds("checkout-worktrees").is_some());
    let failed = cx.update(|_, cx| {
        sidebar.update(cx, |side, cx| {
            let panel = &mut side.checkout_panel;
            panel.generation = panel.generation.wrapping_add(1);
            panel.state = Some(Err("Git timed out".into()));
            panel.state_error = Some("Git timed out".into());
            panel.loading = false;
            panel.summary = None;
            panel.checked_at = Some(Instant::now() + Duration::from_hours(1));
            cx.notify();
            panel.checked_at
        })
    });
    draw(cx);
    assert!(cx.debug_bounds("checkout-changes").is_none());
    click(cx, "checkout-changes-retry");
    sidebar.read_with(cx, |side, _| {
        assert_ne!(side.checkout_panel.checked_at, failed);
    });
    click(cx, "checkout-files");
    assert!(cx.debug_bounds("session-tab-changes").is_some());
    let pane = bounds(cx, "session-pane");
    let tree = cx.debug_bounds("file-explorer-card").unwrap();
    let header = pane::HEADER_H;
    assert_eq!(tree.top(), pane.top() + px(header));
    assert_eq!(tree.bottom(), pane.bottom());
    assert_eq!(tree.right(), pane.right() - px(pane::RAIL_W));
    assert_eq!(tree.left(), pane.left() + px(1.));
    click(cx, "session-tab-changes");
    assert!(cx.debug_bounds("session-page-changes").is_some());
    let second = cx.update(|_, cx| {
        sidebar.update(cx, |side, cx| {
            let mut snap = pane::tests::example(Provider::Codex, path);
            snap.saved.key = "second".into();
            let session = cx.new(|cx| {
                crate::entities::codex_session::CodexSession::draft_pending(snap.saved, cx)
            });
            let second = side.runtime.update(cx, |runtime, cx| {
                runtime.adopt_dashboard_session(session, cx)
            });
            side.select(Selection::Session(second), cx);
            second
        })
    });
    draw(cx);
    assert_ne!(id, second);
    assert!(cx.debug_bounds("session-page-session").is_some());
    click(cx, "session-tab-artifacts");
    cx.update(|_, cx| sidebar.update(cx, |side, cx| side.select(Selection::Session(id), cx)));
    draw(cx);
    assert!(cx.debug_bounds("session-page-changes").is_some());
    sidebar.read_with(cx, |side, _| {
        assert_eq!(side.codex_views[&id], original);
        assert_eq!(side.checkout_panel.pages[&second].page, PanePage::Artifacts);
    });
}

/// Capture production controls with deterministic checkout and provider samples.
/// Like the connected captures, requires a fresh, explicitly isolated directory.
/// Set GROVE_LOCAL_PANE_RECORDING to a copy of a smoke session with its journal
/// beside it to render the actual saved provider data against the temporary repo.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "uses Metal and a fresh GROVE_LOCAL_PANE_QA directory"]
fn local_pane_native_snapshots() {
    use diff::ChangeGroup::*;
    let out = std::path::PathBuf::from(std::env::var_os("GROVE_LOCAL_PANE_QA").unwrap());
    let config = out.join("config");
    for key in ["GROVE_CONFIG_DIR", "GROVE_TEST_CONFIG_DIR"] {
        assert_eq!(std::env::var_os(key).unwrap(), config.as_os_str());
    }
    assert!(!config.exists());
    fs_err::create_dir_all(&config).unwrap();
    let repo = checkout();
    fs_err::create_dir(repo.path().join("src")).unwrap();
    for name in ["Cargo.toml", "README.md", "src/main.rs"] {
        fs_err::write(repo.path().join(name), "").unwrap();
    }
    let git = checkout_git::inspect(repo.path()).unwrap();
    let path = repo.path().to_str().unwrap();
    let summary = ChangeSummary {
        files: 29,
        files_by_group: [(Code, 17), (Tests, 7), (Docs, 3), (Config, 2)].into(),
        groups: vec![
            (Code, 148, 61),
            (Tests, 94, 9),
            (Docs, 18, 2),
            (Config, 4, 0),
        ],
        ..Default::default()
    };
    let pull_request = serde_json::json!({
        "number": 142,
        "url": "https://github.com/example/grove/pull/142",
        "title": "Fix checkout refresh loop",
        "state": "OPEN",
        "isDraft": false,
        "headRefOid": "sample",
        "reviewDecision": "APPROVED",
        "mergeable": "MERGEABLE",
        "mergeStateStatus": "CLEAN",
        "latestReviews": [{"state":"APPROVED"}],
        "reviewRequests": [],
        "statusCheckRollup": [{"status":"COMPLETED","conclusion":"SUCCESS"}]
    });
    let mut cx = gpui::HeadlessAppContext::with_platform(
        crate::platform::test_text_system(),
        std::sync::Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        init(path, cx);
        crate::fonts::register(cx).unwrap();
        let mut scripts = super::scripts_project(1).scripts;
        scripts.entries[0].name = "Run checkout tests".into();
        scripts.entries[1].name = "Check panel layout".into();
        cx.global_mut::<SettingsState>().store.projects[0].scripts = scripts;
    });
    let recording = std::env::var_os("GROVE_LOCAL_PANE_RECORDING").map(|source| {
        let mut saved =
            grove_core::provider::load_saved_session(std::path::Path::new(&source)).unwrap();
        // Rebind only workspace identity. Keep the recovered items, provider
        // and work periods intact, including the provider’s own task IDs.
        saved.project = "grove".into();
        saved.cwd = path.into();
        saved.roots.clear();
        grove_core::provider::Snapshot::new(saved)
    });
    let mut cases = vec![
        // The 1166 × 638 design viewport plus Grove's expanded sidebar.
        (Provider::Codex, "live-task", 1426., 638., 16., false),
        (Provider::Codex, "codex", 1280., 850., 16., false),
        (Provider::Claude, "claude", 1480., 920., 20., true),
        (Provider::Claude, "compact", 480., 670., 16., false),
        (Provider::Codex, "small", 320., 460., 16., true),
        (Provider::Claude, "tiny", 320., 560., 20., true),
    ];
    if let Some(snapshot) = &recording {
        cases = vec![(
            snapshot.saved.provider,
            "recording",
            1280.,
            850.,
            16.,
            false,
        )];
    }
    for (provider, label, width, height, rem, light) in cases {
        cx.update(|cx| {
            assert!(grove_core::theme::set_by_name(if light {
                c::DEFAULT_LIGHT_THEME
            } else {
                c::DEFAULT_DARK_THEME
            }));
            c::sync_component_theme(cx);
            gpui_component::Theme::global_mut(cx).font_size = px(rem);
        });
        let mut view = None;
        let window = cx
            .open_window(size(px(width), px(height)), |w, cx| {
                let sidebar = cx.new(|cx| match &recording {
                    Some(snapshot) => attached_session(path, snapshot.clone(), w, cx),
                    None if label == "live-task" => {
                        let mut snapshot = pane::tests::example(provider, path);
                        snapshot.saved.title = Some("Redesign the Right-Side Pane".into());
                        let tasks = &mut snapshot.saved.items[1]["plan"];
                        tasks[2]["status"] = "completed".into();
                        tasks[3]["status"] = "inProgress".into();
                        tasks[3]["step"] = "Add a home for session outputs".into();
                        attached_session(path, snapshot, w, cx)
                    }
                    None => fixture(path, provider, w, cx),
                });
                view = Some(sidebar.clone());
                cx.new(|cx| {
                    gpui_component::Root::new(sidebar, w, cx)
                        .bordered(false)
                        .bg(c::BG())
                })
            })
            .unwrap();
        let sidebar = view.unwrap();
        for state in [
            "session",
            "changes",
            "failed",
            "clean",
            "minimum",
            "maximum",
            "files",
            "chat",
            "closed",
            "home",
            "home-files",
        ] {
            if label == "live-task" && !matches!(state, "session" | "changes") {
                break;
            }
            if recording.is_some() && state != "session" {
                break;
            }
            cx.update_window(window.into(), |_, w, cx| {
                sidebar.update(cx, |side, cx| {
                    match state {
                        "session" => side.select_session_page(PanePage::Session, w, cx),
                        "changes" | "failed" | "clean" => {
                            side.select_session_page(PanePage::Changes, w, cx);
                            side.checkout_panel.select_path(Some(path.to_owned()));
                            side.configure_checkout_group_capture(path, &git, &summary, state);
                            let panel = &mut side.checkout_panel;
                            let current = panel.state.as_mut().unwrap().as_mut().unwrap();
                            current.branch = git.branch.clone();
                            current.head = Some("b".repeat(40));
                            current.upstream = Some("origin/feat/remote-connections".into());
                            current.ahead = Some(1);
                            current.behind = Some(0);
                            panel.pr_identity = Some(current.target_identity());
                            let pr = serde_json::from_value(pull_request.clone()).unwrap();
                            panel.pr_state = Some(Ok(Some(pr)));
                            if state == "failed" {
                                panel.state_error = Some("Git did not respond".into());
                                panel.summary = None;
                            }
                        }
                        "minimum" | "maximum" => {
                            side.select_session_page(PanePage::Session, w, cx);
                            side.checkout_panel.pane_width = Some(if state == "minimum" {
                                pane::MIN_WIDTH
                            } else {
                                pane::MAX_WIDTH
                            });
                        }
                        "home" => {
                            side.open_dashboard(w, cx);
                            side.select_session_page(PanePage::Changes, w, cx);
                        }
                        "home-files" | "files" => {
                            side.checkout_panel.pane_width = None;
                            side.toggle_files(w, cx);
                        }
                        "chat" => side.toggle_side_chat(w, cx),
                        "closed" => {
                            side.toggle_side_chat(w, cx);
                            side.toggle_session_panel(w, cx);
                        }
                        _ => unreachable!(),
                    }
                    cx.notify();
                });
            })
            .unwrap();
            for _ in 0..3 {
                cx.run_until_parked();
                cx.update_window(window.into(), |_, w, cx| {
                    w.simulate_next_frame(cx);
                    let _ = w.draw(cx);
                })
                .unwrap();
            }
            if state == "session" {
                cx.update_window(window.into(), |_, _, cx| {
                    let side = sidebar.read(cx);
                    assert!(
                        side.pane_session(cx).is_some(),
                        "missing session in fixture"
                    );
                    assert!(
                        side.checkout_panel.frame.is_some(),
                        "session pane did not mount"
                    );
                })
                .unwrap();
            }
            cx.capture_screenshot(window.into())
                .unwrap()
                .save(out.join(format!("{label}-{state}.png")))
                .unwrap();
        }
    }
}
