//! Isolated Metal capture from a provider snapshot or the session-pane fixtures.
//! Set GROVE_PANE_ARTIFACT_QA to the output directory and point both config
//! variables at the same fresh temporary directory. No provider is started.
use super::*;
use crate::views::session_pane::{Page, MIN_WIDTH};
use crate::views::sidebar::global_navigation::Destination;
use gpui::AppContext as _;
use grove_core::provider::SavedSession;
use std::path::Path;

// Build real, openable publications in isolated storage. The standalone review
// has no live checkout link, so its actual age appears instead of a stale flag.
fn pane_fixture(config: &Path, checkout: &Path) -> SavedSession {
    use grove_core::{
        change_artifacts::ResultDocument, change_review::Review, provider::Provider, visuals,
    };
    use serde_json::json;
    let provider = match std::env::var("GROVE_PANE_ARTIFACT_PROVIDER").as_deref() {
        Ok("claude") => Provider::Claude,
        Ok("codex") | Err(_) => Provider::Codex,
        _ => panic!("expected codex or claude"),
    };
    let mut saved = SavedSession::empty(
        format!("output-qa-{}", provider.label()),
        provider,
        "grove".into(),
        checkout.display().to_string(),
    );
    saved.title = Some("Fix endless loop".into());
    let root = visuals::directory().unwrap();
    assert_eq!(root.parent(), Some(config));
    let now = std::time::SystemTime::now();
    let minutes_ago = |minutes: u64| now - std::time::Duration::from_secs(minutes * 60);
    let message = |id: &str, minutes, text: &str| {
        json!({
            "type":"agentMessage","phase":"final","id":id,"text":text,
            "groveReceivedAt":minutes_ago(minutes).duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64
        })
    };
    for (id, title, minutes) in [
        ("trace-first", "Initial request trace", 24),
        ("trace-latest", "Checkout refresh trace", 0),
    ] {
        let input: visuals::Input = serde_json::from_value(json!({
            "title":title,"visual_id":saved.visuals.first().map(|r| &r.visual_id),"presentation":"document"
        })).unwrap();
        let receipt = visuals::publish(
            &root,
            &saved.key,
            id,
            id,
            &input,
            format!("<!doctype html><h1>{title}</h1>"),
        )
        .unwrap();
        saved.visuals.push(receipt);
        saved.items.push(message(id, minutes, title));
    }
    for (revision, title, minutes) in [
        ("r1", "Investigate the refresh", 18),
        ("r2", "Fix the loading loop", 8),
    ] {
        let mut plan: grove_core::rich_plan::PlanRevision = serde_json::from_value(json!({
            "message_id":revision,"source":"plan.grove-plan.json","assets":[],
            "document":{"schema_version":1,"plan_id":"refresh","revision_id":revision,"title":title,"markdown":title}
        })).unwrap();
        plan.publication = Some(plan.publish_artifact(&saved.key).unwrap());
        saved.rich_plans.revisions.push(plan);
        saved.items.push(message(revision, minutes, title));
    }
    let review: Review = serde_json::from_value(json!({
        "snapshot":{"scope":grove_core::change_description::Scope::Local,"checkout":saved.cwd,
            "label":"Local changes","title":"Refresh the checkout","head":"fixture-head","base":"fixture-base",
            "files":[{"path":"src/checkout.rs","added":1,"removed":0,"patch":"@@ -0,0 +1 @@\n+refresh();\n"}]},
        "summary":"The refresh keeps the latest checkout result.", "reviewed_files":["src/checkout.rs"], "findings":[]
    })).unwrap();
    let document = ResultDocument::Review(Arc::new(review));
    saved
        .visuals
        .push(document.publish(&saved.key, "review").unwrap());
    saved.items.push(message("review", 12, &document.title()));
    for (name, minutes, contents) in [
        ("refresh-timings.csv", 16, "request,ms\n1,210\n"),
        (
            "checkout-states.html",
            20,
            "<!doctype html><h1>Checkout states</h1>",
        ),
    ] {
        let path = checkout.join(name);
        fs_err::write(&path, contents).unwrap();
        fs_err::File::open(path)
            .unwrap()
            .set_modified(minutes_ago(minutes))
            .unwrap();
        saved.items.push(message(name, minutes, &format!(
            "<grove-review-summary>Saved {name}.\nDeliverable: [{name}]({name})</grove-review-summary>"
        )));
    }
    saved
}

#[test]
#[ignore = "requires macOS Metal and isolated config for an output fixture or saved snapshot"]
fn conversation_and_workspace_artifact_capture() {
    let config = std::path::PathBuf::from(
        std::env::var_os("GROVE_TEST_CONFIG_DIR").expect("isolated QA config"),
    );
    assert_eq!(
        std::env::var_os("GROVE_CONFIG_DIR").as_deref(),
        Some(config.as_os_str())
    );
    let qa = std::env::var_os("GROVE_VERSION_QA").map(std::path::PathBuf::from);
    let pane = std::env::var_os("GROVE_PANE_ARTIFACT_QA").map(std::path::PathBuf::from);
    let checkout = pane
        .as_ref()
        .map(|_| tempfile::tempdir_in(&config).unwrap());
    let snapshot: SavedSession = if let Some(checkout) = &checkout {
        pane_fixture(&config, checkout.path())
    } else if qa.is_some() {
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
    let expected = if pane.is_some() {
        "Checkout refresh trace".to_owned()
    } else if qa.is_some() {
        "Checkout redesign".to_string()
    } else {
        snapshot
            .visuals
            .first()
            .expect("published HTML artifact")
            .title
            .clone()
    };
    let output = pane
        .as_deref()
        .or(qa.as_deref())
        .unwrap_or_else(|| config.parent().unwrap());
    fs_err::create_dir_all(output).unwrap();
    let mut cx = gpui::HeadlessAppContext::with_platform(
        crate::platform::test_text_system(),
        Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::fonts::register(cx).unwrap();
        let theme =
            std::env::var("GROVE_PANE_ARTIFACT_THEME").unwrap_or_else(|_| "grove-dark".into());
        assert!(grove_core::theme::set_by_name(&theme));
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
            handles = Some((sidebar.clone(), session, id));
            cx.new(|cx| {
                gpui_component::Root::new(sidebar, window, cx)
                    .bordered(false)
                    .bg(c::BG())
            })
        })
        .unwrap();
    let (sidebar, session, id) = handles.unwrap();
    let states: &[&str] = if pane.is_some() {
        &[
            "empty",
            "published",
            "expanded",
            "minimum",
            "filtered",
            "no-matches",
        ]
    } else if qa.is_some() {
        &[
            "empty",
            "published",
            "expanded",
            "workspace",
            "workspace-expanded",
        ]
    } else {
        &["empty", "published", "workspace"]
    };
    for &state in states {
        cx.update_window(window.into(), |_, window, cx| match state {
            "empty" => sidebar.update(cx, |view, cx| {
                view.select_session_page(Page::Artifacts, window, cx);
            }),
            "published" => session.update(cx, |session, cx| {
                session.state.saved = snapshot.clone();
                cx.notify();
            }),
            "expanded" => sidebar.update(cx, |view, cx| {
                let inventory = &view.checkout_panel.artifacts;
                let outputs = &view.checkout_panel.pages[&id].outputs;
                for group in &inventory.groups {
                    let latest = &inventory.rows[group[0]];
                    if pane.is_none() || latest.title == expected {
                        outputs.toggle(latest.group_id());
                    }
                }
                cx.notify();
            }),
            "minimum" => sidebar.update(cx, |view, cx| {
                view.checkout_panel.pane_width = Some(MIN_WIDTH);
                cx.notify();
            }),
            "filtered" | "no-matches" => {
                let input = sidebar.read(cx).checkout_panel.pages[&id]
                    .outputs
                    .filter_input();
                input.read(cx).focus_handle(cx).focus(window, cx);
                let _ = window.draw(cx);
                let keys: &[&str] = if state == "filtered" {
                    &["t", "r", "a", "c", "e"]
                } else {
                    &["x"]
                };
                for key in keys {
                    assert!(window.dispatch_keystroke(gpui::Keystroke::parse(key).unwrap(), cx));
                }
                let query = if state == "filtered" {
                    "trace"
                } else {
                    "tracex"
                };
                assert_eq!(input.read(cx).value().as_ref(), query);
            }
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
                "published" | "expanded" | "minimum" | "filtered" | "no-matches" => assert!(view
                    .checkout_panel
                    .artifacts
                    .rows
                    .iter()
                    .any(|item| item.title == expected)),
                _ => assert!(matches!(view.destination, Destination::Artifacts)),
            }
            if pane.is_some() && state != "empty" {
                let catalog = &view.checkout_panel.artifacts;
                assert_eq!(catalog.groups.len(), 5);
                assert_eq!(
                    catalog
                        .rows
                        .iter()
                        .filter(|row| row.file_opening().is_some())
                        .count(),
                    2
                );
                let latest: Vec<_> = catalog
                    .groups
                    .iter()
                    .map(|g| catalog.rows[g[0]].session_kind())
                    .collect();
                assert_eq!(&latest[..3], ["Report", "Plan", "Review"]);
                if state == "minimum" {
                    assert_eq!(view.checkout_panel.frame.unwrap().width, MIN_WIDTH);
                }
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
