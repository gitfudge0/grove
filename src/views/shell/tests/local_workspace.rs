//! Real desktop monitor, isolated unified server, and native Metal sidebar.
use super::*;
use crate::remote::local;
use crate::settings::SettingsState;
use crate::views::shell::machines::fleet;
use grove_core::{
    provider::{Provider, SavedSession},
    storage::{self, Store},
};
use std::{
    process::Command,
    time::{Duration, Instant},
};

struct Server(std::process::Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
#[ignore = "macOS Metal and GROVE_QA_EXECUTABLE pointing at the unified executable"]
fn local_workspace_sidebar() {
    if std::env::var_os("GROVE_WORKSPACE_QA_CHILD").is_none() {
        let root = tempfile::tempdir().unwrap();
        let config = root.path().join("config");
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "views::shell::tests::local_workspace::local_workspace_sidebar",
                "--ignored",
                "--nocapture",
            ])
            .env("GROVE_WORKSPACE_QA_CHILD", &config)
            .env("GROVE_CONFIG_DIR", &config)
            .env("GROVE_TEST_CONFIG_DIR", &config)
            .env("HOME", root.path())
            .env("PATH", "/usr/bin:/bin")
            .env("SHELL", "/bin/sh")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let out = std::env::var_os("GROVE_CAPTURE_DIR").map(std::path::PathBuf::from);
    let config = storage::config_dir().unwrap();
    assert_eq!(
        config,
        std::path::PathBuf::from(std::env::var_os("GROVE_TEST_CONFIG_DIR").unwrap())
    );
    assert_eq!(
        config,
        std::path::PathBuf::from(std::env::var_os("GROVE_WORKSPACE_QA_CHILD").unwrap())
    );
    assert!(config.read_dir().unwrap().next().is_none());
    let mut store = Store::default();
    store.workspaces.create("Platform").unwrap();
    store.workspaces.select(1);
    let sessions = config.join("codex-sessions");
    fs_err::create_dir_all(&sessions).unwrap();
    let many = std::env::var_os("GROVE_WORKSPACE_QA_MANY").is_some();
    let count = if many { 40 } else { 1 };
    for (workspace, name, provider, turns) in [
        (1, "Review sidebar shortcuts", Provider::Codex, 2),
        (
            2,
            "Trace workspace updates across the desktop and server",
            Provider::Claude,
            1200,
        ),
    ] {
        let mut saved = SavedSession::empty(
            format!("session-{workspace}"),
            provider,
            String::new(),
            dirs::home_dir().unwrap().to_string_lossy().into_owned(),
        );
        saved.projectless_workspace = Some(workspace);
        saved.title = Some(name.into());
        for n in 0..turns {
            saved.items.push(serde_json::json!({"type":"userMessage", "id":format!("q{n}"),"content":[{"type":"text","text":name}]}));
            saved.items.push(serde_json::json!({"type":"agentMessage","id":format!("a{n}"), "text":"I checked the navigation path and verified the active session."}));
        }
        fs_err::write(
            sessions.join(format!("{}.json", saved.key)),
            serde_json::to_vec(&saved).unwrap(),
        )
        .unwrap();
        for n in 1..count {
            let mut row = SavedSession::empty(
                format!("extra-{workspace}-{n}"),
                provider,
                String::new(),
                saved.cwd.clone(),
            );
            row.projectless_workspace = Some(workspace);
            row.title = Some(format!("Workspace {workspace} session {n}"));
            row.items
                .push(serde_json::json!({"type":"agentMessage","id":"a","text":"Ready."}));
            fs_err::write(
                sessions.join(format!("{}.json", row.key)),
                serde_json::to_vec(&row).unwrap(),
            )
            .unwrap();
        }
    }
    storage::save(&store).unwrap();
    let mut server = Server(
        Command::new(std::env::var_os("GROVE_QA_EXECUTABLE").unwrap())
            .args(["server", "serve"])
            .spawn()
            .unwrap(),
    );
    let start = Instant::now();
    while !local::path().unwrap().exists() {
        assert!(server.0.try_wait().unwrap().is_none());
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(10));
    }
    local::bootstrap().unwrap();
    let mut cx = gpui::HeadlessAppContext::with_platform(
        crate::platform::test_text_system(),
        std::sync::Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        init(cx);
        cx.set_reduce_motion(!many);
        cx.set_global(SettingsState::new(storage::load().unwrap()));
        crate::fonts::register(cx).unwrap();
        assert!(grove_core::theme::set_by_name("grove-dark"));
        c::sync_component_theme(cx);
    });
    let mut shell = None;
    let narrow = std::env::var_os("GROVE_WORKSPACE_QA_NARROW").is_some();
    let compact = narrow || std::env::var_os("GROVE_WORKSPACE_QA_COMPACT").is_some();
    if compact {
        cx.update(|cx| {
            assert!(grove_core::theme::set_by_name("grove-light"));
            c::sync_component_theme(cx);
        });
    }
    let width = if narrow {
        600.
    } else if compact {
        840.
    } else {
        1120.
    };
    let window = cx
        .open_window(gpui::size(gpui::px(width), gpui::px(760.)), |w, cx| {
            let view = cx.new(|cx| Shell::new(w, cx));
            shell = Some(view.clone());
            cx.new(|cx| {
                gpui_component::Root::new(view, w, cx)
                    .bordered(false)
                    .bg(c::BG())
            })
        })
        .unwrap();
    let shell = shell.unwrap();
    let press = |cx: &mut gpui::HeadlessAppContext, key: &'static str| {
        cx.update_window(window.into(), |_, w, cx| {
            shell.update(cx, |shell, cx| {
                shell.switcher_key(
                    &gpui::KeyDownEvent {
                        keystroke: gpui::Keystroke::parse(key).unwrap(),
                        is_held: false,
                        prefer_character_input: false,
                    },
                    w,
                    cx,
                );
            });
        })
        .unwrap();
    };
    let capture = |cx: &mut gpui::HeadlessAppContext, name: &str| {
        cx.update_window(window.into(), |_, w, cx| {
            w.simulate_next_frame(cx);
            let _ = w.draw(cx);
        })
        .unwrap();
        if let Some(ref out) = out {
            cx.capture_screenshot(window.into())
                .unwrap()
                .save(out.join(format!("{name}.png")))
                .unwrap();
        }
    };
    let mut times = vec![];
    let mut direct = vec![];
    let valid = |workspace: u64, rows: &[fleet::RemoteRow]| {
        let expected = if workspace == 1 {
            Agent::Codex
        } else {
            Agent::Claude
        };
        rows.len() == count
            && rows.iter().all(|row| {
                row.card.agent == expected
                    && row.online
                    && row.destination.target.local_workspace == Some(workspace)
            })
    };
    let check_preview = |workspace, cx: &App| {
        let rows = fleet::session_rows(None, cx);
        assert!(valid(workspace, &rows));
        assert!(rows.iter().all(|row| !row.can_finish));
    };
    for step in 0..=12 {
        let workspace = 1 + step % 2;
        if step > 0 {
            cx.update_window(window.into(), |_, w, cx| {
                shell.update(cx, |shell, cx| {
                    shell.open_switcher(w, cx);
                    shell.switcher_input.update(cx, |input, cx| {
                        input.replace_all(if workspace == 1 { "Grove" } else { "Platform" }, w, cx);
                    });
                });
            })
            .unwrap();
        }
        let started = Instant::now();
        if step > 0 {
            press(&mut cx, "ctrl-enter");
            // Check before even giving the dispatcher a chance to deliver a response.
            cx.update(|cx| check_preview(workspace, cx));
            direct.push(started.elapsed());
        }
        let mut first_frame = true;
        loop {
            cx.advance_clock(Duration::from_millis(5));
            cx.run_until_parked();
            let visible = cx.update(|cx| valid(workspace, &fleet::session_rows(None, cx)));
            if visible {
                break;
            }
            first_frame = false;
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "workspace {workspace} timed out"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        let elapsed = started.elapsed();
        if step > 0 {
            assert!(first_frame);
            eprintln!("selection to sidebar data: {elapsed:?} immediate={first_frame}");
            times.push(elapsed);
        }
        if step < 2 {
            capture(&mut cx, &format!("workspace-{workspace}"));
        } else {
            cx.update_window(window.into(), |_, w, cx| {
                w.simulate_next_frame(cx);
                let _ = w.draw(cx);
            })
            .unwrap();
        }
        std::thread::sleep(Duration::from_millis(35));
    }
    for (label, mut samples) in [("immediate", direct), ("first update", times)] {
        samples.sort();
        eprintln!(
            "selection to sidebar data ({label}), 12 switches: median {:?}, worst {:?}",
            (samples[5] + samples[6]) / 2,
            samples[11]
        );
    }
    // Only stop the isolated test process. With the server paused, every
    // switch must still show exactly its own rows, and permit no mutation.
    let signal = |name: &str| {
        assert!(Command::new("/bin/kill")
            .args([name, &server.0.id().to_string()])
            .status()
            .unwrap()
            .success());
    };
    signal("-STOP");
    for step in 0..121 {
        cx.update_window(window.into(), |_, w, cx| {
            let workspace = 2 - step % 2;
            fleet::select_workspace(workspace, w, cx).unwrap();
            check_preview(workspace, cx);
        })
        .unwrap();
    }
    capture(&mut cx, "paused-server");
    // The workspace menu lives in the expanded sidebar. Open the rail to
    // exercise the menu, then close it before the keyboard switcher.
    let toggle_rail = |cx: &mut gpui::HeadlessAppContext| {
        cx.update_window(window.into(), |_, w, cx| {
            shell
                .read(cx)
                .sidebar
                .clone()
                .update(cx, |s, cx| s.toggle_sidebar(w, cx));
        })
        .unwrap();
    };
    if narrow {
        toggle_rail(&mut cx);
        capture(&mut cx, "rail-open");
    }
    // Exercise the actual workspace menu dispatch path, independent of
    // the command switcher. The server cannot help with either selection.
    for (arrow, expected) in [("up", 1), ("down", 2)] {
        cx.update_window(window.into(), |_, w, cx| {
            let menu = shell.read(cx).workspaces.clone();
            menu.update(cx, |menu, cx| menu.open_menu(w, cx));
        })
        .unwrap();
        capture(&mut cx, &format!("menu-{arrow}"));
        for key in [arrow, "enter"] {
            cx.update_window(window.into(), |_, w, cx| {
                let keystroke = gpui::Keystroke::parse(key).unwrap();
                w.dispatch_event(
                    gpui::PlatformInput::KeyDown(gpui::KeyDownEvent {
                        keystroke: keystroke.clone(),
                        is_held: false,
                        prefer_character_input: false,
                    }),
                    cx,
                );
                w.dispatch_event(
                    gpui::PlatformInput::KeyUp(gpui::KeyUpEvent { keystroke }),
                    cx,
                );
                w.simulate_next_frame(cx);
                let _ = w.draw(cx);
            })
            .unwrap();
        }
        cx.update(|cx| {
            assert!(!shell.read(cx).workspaces.read(cx).is_open());
            assert_eq!(
                cx.global::<SettingsState>().store.workspaces.active,
                expected
            );
            check_preview(expected, cx);
        });
    }
    if narrow {
        toggle_rail(&mut cx);
    }
    signal("-CONT");
    let wait_for = |cx: &mut gpui::HeadlessAppContext, workspace: u64, selected: bool| {
        let start = Instant::now();
        loop {
            cx.advance_clock(Duration::from_millis(5));
            cx.run_until_parked();
            let ready = cx.update(|cx| {
                let connected = shell.read(cx).sidebar.read(cx).connected.as_ref();
                let rows = fleet::session_rows(connected, cx);
                assert!(valid(workspace, &rows));
                if selected {
                    rows.iter().any(|row| {
                        row.selected
                            && connected.is_some_and(|p| {
                                p.read(cx).matches_session(&row.destination.target)
                                    && p.read(cx).conversation_view().is_some()
                            })
                    })
                } else {
                    rows.iter().all(|row| row.can_finish)
                }
            });
            if ready {
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "workspace {workspace} did not refresh"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    wait_for(&mut cx, 2, false);
    cx.update_window(window.into(), |_, w, cx| {
        shell.update(cx, |s, cx| {
            s.open_switcher(w, cx);
        });
    })
    .unwrap();
    press(&mut cx, "right");
    cx.update(|cx| {
        let shell = shell.read(cx);
        let rows = shell.switcher_rows(cx);
        assert!(rows[shell.selected_index(&rows).unwrap()]
            .target
            .is_session());
        assert_eq!(
            rows[shell.selected_index(&rows).unwrap()]
                .target
                .workspace(),
            Some(1)
        );
        assert!(rows
            .iter()
            .any(|row| row.title == "Review sidebar shortcuts"));
        assert_eq!(cx.global::<SettingsState>().store.workspaces.active, 2);
    });
    capture(&mut cx, "preview");
    // The first result in a large workspace need not be the session we
    // return to below. Select the fixture explicitly before pressing Enter.
    cx.update_window(window.into(), |_, _, cx| {
        shell.update(cx, |s, cx| {
            let rows = s.switcher_rows(cx);
            let chosen = rows
                .iter()
                .find(|row| {
                    row.title == "Review sidebar shortcuts" && row.target.workspace() == Some(1)
                })
                .unwrap();
            s.switcher_selection = Some(chosen.target.clone());
        });
    })
    .unwrap();
    signal("-STOP");
    press(&mut cx, "enter");
    let check_cold_frame = |cx: &App| {
        let panel = shell
            .read(cx)
            .sidebar
            .read(cx)
            .connected
            .as_ref()
            .unwrap()
            .read(cx);
        assert!(panel.loading_conversation());
        assert!(panel.displayed_conversation(cx).is_none());
    };
    cx.update(|cx| check_cold_frame(cx));
    if narrow {
        cx.update_window(window.into(), |_, w, cx| {
            assert!(shell.read(cx).sidebar.read(cx).navigation_collapsed(w, cx));
        })
        .unwrap();
    } else if compact {
        // A connected conversation auto-collapses navigation at this width.
        // Reopen it to exercise the single-pane layout alongside the rail.
        cx.update_window(window.into(), |_, w, cx| {
            let sidebar = shell.read(cx).sidebar.clone();
            sidebar.update(cx, |s, cx| {
                if s.navigation_collapsed(w, cx) {
                    s.toggle_sidebar(w, cx);
                }
                assert!(width - s.rail_width(w, cx) < crate::views::session_pane::SPLIT_MIN);
            });
        })
        .unwrap();
    }
    capture(&mut cx, "codex-loading");
    signal("-CONT");
    wait_for(&mut cx, 1, true);
    capture(&mut cx, "codex");
    let original = cx
        .update_window(window.into(), |_, w, cx| {
            let panel = shell.read(cx).sidebar.read(cx).connected.as_ref().unwrap();
            let view = panel.read(cx).conversation_view().unwrap();
            view.update(cx, |view, cx| {
                view.restore_remote_draft(
                    grove_core::provider::SavedComposerDraft {
                        id: "saved".into(),
                        text: "Keep this draft in the Codex session".into(),
                        images: vec![],
                        reference: None,
                    },
                    w,
                    cx,
                );
            });
            view
        })
        .unwrap();
    cx.update_window(window.into(), |_, w, cx| {
        shell.update(cx, |s, cx| {
            s.open_switcher(w, cx);
            s.switcher_query = "trace".into();
            s.reset_switcher_selection(cx);
            let rows = s.switcher_rows(cx);
            assert!(rows[0].title.starts_with("Trace workspace"));
            assert_eq!(rows[0].target.workspace(), Some(2));
        });
    })
    .unwrap();
    signal("-STOP");
    press(&mut cx, "enter");
    cx.update(|cx| check_cold_frame(cx));
    capture(&mut cx, "claude-loading");
    signal("-CONT");
    wait_for(&mut cx, 2, true);
    capture(&mut cx, "claude");
    cx.update_window(window.into(), |_, w, cx| {
        shell.update(cx, |s, cx| {
            s.open_switcher(w, cx);
            s.switcher_query = "Review sidebar shortcuts".into();
            s.reset_switcher_selection(cx);
            assert_eq!(s.switcher_rows(cx)[0].target.workspace(), Some(1));
        });
    })
    .unwrap();
    signal("-STOP");
    press(&mut cx, "enter");
    cx.update(|cx| {
        let panel = shell
            .read(cx)
            .sidebar
            .read(cx)
            .connected
            .as_ref()
            .unwrap()
            .read(cx);
        assert!(panel.loading_conversation());
        assert_eq!(panel.displayed_conversation(cx).unwrap(), original);
        assert!(!panel.matches_session(original.read(cx).remote_target.as_ref().unwrap()));
        assert!(original.read(cx).has_unsent_input(cx));
    });
    capture(&mut cx, "codex-returning");
    signal("-CONT");
    wait_for(&mut cx, 1, true);
    cx.update(|cx| {
        let panel = shell.read(cx).sidebar.read(cx).connected.as_ref().unwrap();
        assert_eq!(panel.read(cx).conversation_view().unwrap(), original);
        assert!(original.read(cx).has_unsent_input(cx));
    });
    capture(&mut cx, "codex-returned");
    let checkout_visible = |cx: &mut App| {
        let panel = shell.read(cx).sidebar.read(cx).connected.as_ref().unwrap();
        panel.read(cx).checkout_visible()
    };
    assert_eq!(cx.update(checkout_visible), !compact);
    if compact {
        // Open with the trailing toggle, then use the leading Back button.
        for (name, visible) in [("reopened", true), ("dismissed", false)] {
            cx.update_window(window.into(), |_, w, cx| {
                use crate::views::tokens::{APPBAR_TOTAL_H, ICON_BTN_W, SPACE_LG, SPACE_MD};
                use gpui::{point, px, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput};
                let x = if visible {
                    width - SPACE_LG - ICON_BTN_W / 2.
                } else {
                    shell.read(cx).sidebar.read(cx).rail_width(w, cx)
                        + if narrow { MAC_FIXED_HEADER_W } else { 0. }
                        + SPACE_MD
                        + ICON_BTN_W / 2.
                };
                let position = point(px(x), px(APPBAR_TOTAL_H / 2.));
                w.dispatch_event(
                    PlatformInput::MouseDown(MouseDownEvent {
                        position,
                        button: MouseButton::Left,
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
                w.dispatch_event(
                    PlatformInput::MouseUp(MouseUpEvent {
                        position,
                        button: MouseButton::Left,
                        click_count: 1,
                        ..Default::default()
                    }),
                    cx,
                );
            })
            .unwrap();
            capture(&mut cx, name);
            assert_eq!(cx.update(checkout_visible), visible);
        }
    }
    cx.update(SettingsState::flush_now);
    assert_eq!(storage::load().unwrap().workspaces.active, 1);
    cx.update_window(window.into(), |_, w, _| w.remove_window())
        .unwrap();
    local::manage(vec!["stop".into()]).unwrap();
    assert!(server.0.wait().unwrap().success());
}
