//! Form ownership, first-turn dispatch, and native captures.
#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;
use grove_core::codex::{Action as AgentAction, Connection, Handle, Snapshot, Status};

fn init(cx: &mut App) {
    gpui_component::init(cx);
    cx.set_global(SettingsState::new(Default::default()));
    cx.set_global(crate::zoom::CurrentPtyDims::default());
}

#[gpui::test]
fn first_bot_canvas_opens_setup_and_existing_bots_offer_selection(cx: &mut gpui::TestAppContext) {
    cx.update(init);
    let (sidebar, cx) = cx.add_window_view(|window, cx| {
        let runtime = cx.new(Runtime::new);
        Sidebar::new(runtime, window, cx)
    });
    cx.simulate_resize(gpui::size(gpui::px(1100.), gpui::px(800.)));
    cx.update(|window, cx| sidebar.update(cx, |s, cx| s.show_bot_list(window, cx)));
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear();
    });
    assert!(cx.debug_bounds("bot-first-use").is_some());
    let new = cx.debug_bounds("bot-empty-new").unwrap();
    cx.simulate_click(new.center(), gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|window, cx| {
        sidebar.update(cx, |s, cx| {
            assert!(s.bot_setup_is_open());
            s.cancel_bot_setup(window, cx);
            s.bot_navigation
                .closed
                .push(super::super::bot_navigation::ClosedBot {
                    key: "closed-bot".into(),
                    project: String::new(),
                    cwd: String::new(),
                    workspace: Some(s.active_workspace),
                    name: "Release bot".into(),
                    instructions: "Read our release notes".into(),
                    message: None,
                });
            cx.notify();
        })
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear();
    });
    assert!(cx.debug_bounds("bot-awaiting-selection").is_some());
    assert!(cx.debug_bounds("bot-first-use").is_none());
}

#[gpui::test]
fn bot_setup_focuses_invalid_fields_and_escape_returns_to_new_bot(cx: &mut gpui::TestAppContext) {
    cx.update(init);
    let (sidebar, cx) = cx.add_window_view(|window, cx| {
        let runtime = cx.new(Runtime::new);
        Sidebar::new(runtime, window, cx)
    });
    cx.simulate_resize(gpui::size(gpui::px(1100.), gpui::px(800.)));
    cx.update(|window, cx| sidebar.update(cx, |s, cx| s.act(Action::NewBot, window, cx)));
    cx.run_until_parked();
    cx.update(|window, cx| {
        sidebar.update(cx, |s, cx| {
            s.submit_bot_setup(window, cx);
            let form = &s.bot_setups[&s.active_workspace];
            assert!(form.show_validation);
            assert!(form.name.focus_handle(cx).is_focused(window));
        })
    });
    cx.simulate_input("Garden planner");
    cx.update(|window, cx| {
        sidebar.update(cx, |s, cx| {
            s.submit_bot_setup(window, cx);
            let form = &s.bot_setups[&s.active_workspace];
            assert!(form.brief.focus_handle(cx).is_focused(window));
        })
    });
    cx.simulate_keystrokes("escape");
    cx.update(|window, cx| {
        sidebar.update(cx, |s, _| {
            assert!(!s.bot_setup_is_open());
            assert!(!s.bot_setups.contains_key(&s.active_workspace));
            assert!(s.new_bot_focus.is_focused(window));
        })
    });
}

#[cfg(not(windows))]
#[gpui::test]
fn bot_form_owns_fresh_identity_and_sends_once_after_provider_startup(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(init);
    let (sidebar, cx) = cx.add_window_view(|window, cx| {
        let runtime = cx.new(Runtime::new);
        Sidebar::new(runtime, window, cx)
    });
    for provider in [Provider::Codex, Provider::Claude] {
        let (handle, actions) = Handle::channel();
        let (_tx, rx) = std::sync::mpsc::channel();
        let session = cx.update(|window, cx| {
            sidebar.update(cx, |s, cx| {
                if provider == Provider::Claude {
                    // Ordinary sessions can still prefer the managed terminal.
                    cx.global_mut::<SettingsState>().store.tmux_enabled = Some(true);
                    cx.global_mut::<SettingsState>().store.native_agents_enabled = false;
                }
                s.act(Action::NewBot, window, cx);
                let form = &s.bot_setups[&s.active_workspace];
                form.name
                    .update(cx, |v, cx| v.set_value("Garden planner", window, cx));
                form.brief.update(cx, |v, cx| {
                    v.set_value("Plan a herb garden for my balcony", window, cx)
                });
                assert!(form.project_path.is_none());
                let selected_model = match provider {
                    Provider::Codex => "code-model",
                    Provider::Claude => "writing-model",
                };
                form.settings.update(cx, |settings, _| {
                    settings.state.models = vec![serde_json::json!({"model":selected_model, "supportedReasoningEfforts":[{"reasoningEffort":"high"}]})].into();
                    settings.state.saved.provider = provider;
                    settings.state.model = Some(selected_model.into());
                    settings.state.effort = Some("high".into());
                });
                let (job, saved) = s.prepare_bot(cx).unwrap();
                assert_eq!(saved.provider, provider);
                assert_eq!(saved.composer.model.as_deref(), Some(selected_model));
                assert_eq!(saved.composer.effort.as_deref(), Some("high"));
                assert_eq!(
                    saved.config_args,
                    provider.launch_options(&saved.config_args).unwrap().0,
                    "Persist only app-server or SDK options for {provider:?}"
                );
                assert_eq!(job.workspace_id, Some(s.active_workspace));
                assert!(
                    saved.project.is_empty() && saved.roots.is_empty() && saved.items.is_empty()
                );
                assert_eq!(
                    saved.cwd,
                    bots::workspace_path(&saved.key).unwrap().to_string_lossy()
                );
                assert_eq!(
                    saved.composer.access.as_deref(),
                    Some(if provider == Provider::Claude {
                        "plan"
                    } else {
                        "read-only"
                    })
                );
                assert_eq!(
                    bots::Job::load(&bots::job_path(&saved.key).unwrap())
                        .unwrap()
                        .instructions,
                    job.instructions
                );
                assert_eq!(
                    grove_core::codex::load_active_session(&saved.key)
                        .unwrap()
                        .draft,
                    job.instructions
                );
                let mut state = Snapshot::new(saved);
                state.status = Status::Starting;
                let session = cx.new(|cx| {
                    CodexSession::from_connection(
                        state,
                        Connection {
                            handle,
                            updates: rx.into(),
                        },
                        cx,
                    )
                });
                s.adopt_bot(job, session.clone(), window, cx);
                let Some(Selection::Session(id)) = s.selection else {
                    panic!("the new bot should be selected")
                };
                assert_eq!(
                    s.runtime.read(cx).registry.read(cx).codex(id),
                    Some(&session)
                );
                assert!(s.bot_setups.is_empty());
                session
            })
        });
        assert!(!actions
            .try_iter()
            .any(|a| matches!(a, AgentAction::Submit { .. })));
        cx.update(|_, cx| {
            session.update(cx, |s, cx| {
                s.state.status = Status::Idle;
                if provider == Provider::Codex {
                    s.state.saved.thread_id = Some("codex-ready".into());
                }
                cx.notify();
            })
        });
        cx.run_until_parked();
        let texts = actions
            .try_iter()
            .filter_map(|a| match a {
                AgentAction::Submit { text, .. } => Some(text),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            texts.len(),
            1,
            "The first turn must dispatch exactly once for {provider:?}"
        );
        assert!(texts[0].contains("Plan a herb garden for my balcony"));
        cx.update(|_, cx| session.update(cx, |_, cx| cx.notify()));
        cx.run_until_parked();
        assert!(!actions
            .try_iter()
            .any(|a| matches!(a, AgentAction::Submit { .. })));
    }
}

#[cfg(unix)]
fn show_capture_stage(
    stage: &str,
    sidebar: &mut Sidebar,
    window: &mut Window,
    cx: &mut Context<Sidebar>,
    connection: &mut Option<Connection>,
) {
    match stage {
        "empty" => sidebar.show_bot_list(window, cx),
        "setup" => {
            sidebar.act(Action::NewBot, window, cx);
            let form = &sidebar.bot_setups[&sidebar.active_workspace];
            form.name
                .update(cx, |v, cx| v.set_value("Campaign editor", window, cx));
            form.brief.update(cx, |v, cx| {
                v.set_value(
                    "Turn our launch notes into a short, useful email for the waitlist.",
                    window,
                    cx,
                )
            });
        }
        "conversation" => {
            let key = grove_core::identity::random_id().unwrap();
            let path = bots::workspace_path(&key).unwrap();
            let mut saved = SavedSession::empty(
                key,
                Provider::Codex,
                String::new(),
                path.to_string_lossy().into_owned(),
            );
            saved.title = Some("Campaign editor".into());
            let output = serde_json::json!({
                "attachments": [{
                    "kind": "draft",
                    "title": "Waitlist email",
                    "content": "Subject: A quieter Monday morning\n\nHere’s an easier way to plan the week before the first customer arrives."
                }]
            });
            saved.items = vec![
                serde_json::json!({
                    "id": "ask", "type": "userMessage",
                    "content": [{"type": "inputText", "text": "Draft an email for our waitlist."}]
                }),
                serde_json::json!({
                    "id": "draft", "type": "agentMessage", "phase": "final_answer",
                    "text": format!("I drafted a short opening from the launch notes.\n\n```grove-bot-output\n{output}\n```")
                }),
            ].into();
            let mut state = Snapshot::new(saved);
            state.status = Status::Done;
            let session =
                cx.new(|cx| CodexSession::from_connection(state, connection.take().unwrap(), cx));
            session.update(cx, |s, cx| {
                s.bot = Some(
                    bots::Job::from_brief(
                        "Campaign editor",
                        "Write clear email copy for our waitlist.",
                        "Launch notes and audience interviews",
                    )
                    .unwrap(),
                );
                s.bot_status = "Available in chat".into();
                cx.notify();
            });
            let id = sidebar
                .runtime
                .update(cx, |r, cx| r.adopt_dashboard_session(session, cx));
            sidebar.show_created_bot(id, window, cx);
        }
        "reader" => {
            let Some(Selection::Session(id)) = sidebar.selection else {
                panic!("expected selected bot")
            };
            let session = sidebar
                .runtime
                .read(cx)
                .registry
                .read(cx)
                .codex(id)
                .unwrap();
            let text = session.read(cx).state.saved.items[1]["text"]
                .as_str()
                .unwrap();
            let attachment = bots::output::from_message(text)
                .unwrap()
                .attachments
                .remove(0);
            sidebar.codex_views[&id].update(cx, |v, cx| {
                v.open_bot_output(
                    std::rc::Rc::new(attachment),
                    "bot-output-1-0".into(),
                    None,
                    window,
                    cx,
                )
            });
        }
        "profile" => {
            let Some(Selection::Session(id)) = sidebar.selection else {
                panic!("expected selected bot")
            };
            sidebar.codex_views[&id].update(cx, |v, cx| v.toggle_bot_profile(window, cx));
        }
        "profile-quiet" | "profile-blocked" => {
            let Some(Selection::Session(id)) = sidebar.selection else {
                panic!("expected selected bot")
            };
            let session = sidebar
                .runtime
                .read(cx)
                .registry
                .read(cx)
                .codex(id)
                .unwrap()
                .clone();
            session.update(cx, |session, cx| {
                let job = session.bot.as_mut().unwrap();
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_secs();
                let blocked = stage == "profile-blocked";
                let started = now - 600;
                job.watches = vec![bots::Watch {
                    trigger: bots::Trigger::Interval {
                        seconds: std::num::NonZeroU64::new(3600).unwrap(),
                        next: started + 3600,
                    },
                    pending: None,
                }];
                job.runs = vec![bots::Run {
                    started,
                    causes: vec![format!("Scheduled check due at {started}")],
                    prompt: String::new(),
                    outcome: if blocked {
                        bots::RunOutcome::NeedsAttention {
                            reason:
                                "Launch notes are unavailable. Add a source in Profile to continue."
                                    .into(),
                        }
                    } else {
                        bots::RunOutcome::Quiet
                    },
                }];
                session.bot_status = if blocked {
                    "Needs attention"
                } else {
                    "Watching"
                }
                .into();
                session.state.resolved_access = Some("read-only".into());
                cx.notify();
            });
        }
        _ => unreachable!("unknown capture stage"),
    }
}
#[cfg(target_os = "macos")]
#[test]
#[ignore = "captures native bot setup, chat, and profile using the macOS Metal renderer"]
fn bot_workspace_native_snapshots() {
    let out = std::env::var_os("GROVE_BOT_CAPTURE_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    fs_err::create_dir_all(&out).unwrap();
    let mut cx = gpui::HeadlessAppContext::with_platform(
        gpui_platform::current_platform(true).text_system(),
        std::sync::Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        init(cx);
        crate::fonts::register(cx).unwrap();
        cx.set_reduce_motion(true);
        grove_core::theme::set_by_name("grove-dark");
        c::sync_component_theme(cx);
    });
    for (theme, width) in [
        ("grove-dark", 1240.),
        ("grove-dark", 620.),
        ("grove-light", 1240.),
        ("grove-light", 620.),
    ] {
        cx.update(|cx| {
            assert!(grove_core::theme::set_by_name(theme));
            c::sync_component_theme(cx);
        });
        let mut sidebar = None;
        let window = cx
            .open_window(gpui::size(gpui::px(width), gpui::px(820.)), |window, cx| {
                let runtime = cx.new(Runtime::new);
                let view = cx.new(|cx| Sidebar::new(runtime, window, cx));
                sidebar = Some(view.clone());
                cx.new(|cx| {
                    gpui_component::Root::new(view, window, cx)
                        .bordered(false)
                        .bg(c::BG())
                })
            })
            .unwrap();
        let sidebar = sidebar.unwrap();
        let (handle, _actions) = Handle::channel();
        let (_updates, receive) = std::sync::mpsc::channel();
        let mut connection = Some(Connection {
            handle,
            updates: receive.into(),
        });
        for stage in [
            "empty",
            "setup",
            "conversation",
            "reader",
            "profile",
            "profile-quiet",
            "profile-blocked",
        ] {
            cx.update_window(window.into(), |_, window, cx| {
                sidebar.update(cx, |s, cx| {
                    show_capture_stage(stage, s, window, cx, &mut connection)
                })
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window.into(), |_, window, cx| {
                let _ = window.draw(cx);
            })
            .unwrap();
            cx.capture_screenshot(window.into())
                .unwrap()
                .save(out.join(if theme == "grove-dark" {
                    format!("bot-{stage}-{width}.png")
                } else {
                    format!("bot-{stage}-{width}-light.png")
                }))
                .unwrap();
        }
        cx.update_window(window.into(), |_, window, _| window.remove_window())
            .unwrap();
    }
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "captures the actual Linux window in an isolated X11 session using ImageMagick"]
fn bot_native_linux_capture() {
    use std::{path::PathBuf, time::Duration};
    let out = PathBuf::from(std::env::var("GROVE_CONFIG_DIR").unwrap());
    assert!(out
        .to_string_lossy()
        .contains(".grove-artifacts/bot-native-"));
    gpui_platform::application()
        .with_assets(crate::assets::Assets)
        .run(move |cx| {
            init(cx);
            crate::fonts::register(cx).unwrap();
            cx.set_reduce_motion(true);
            grove_core::theme::set_by_name("grove-dark");
            c::sync_component_theme(cx);
            let mut sidebar = None;
            let window = cx
                .open_window(
                    gpui::WindowOptions {
                        app_id: Some("dev.grove.bot-qa".into()),
                        kind: gpui::WindowKind::PopUp,
                        window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(
                            gpui::point(gpui::px(40.), gpui::px(40.)),
                            gpui::size(gpui::px(1000.), gpui::px(760.)),
                        ))),
                        ..Default::default()
                    },
                    |window, cx| {
                        window.set_window_title("Grove Bot Native QA");
                        let runtime = cx.new(Runtime::new);
                        let view = cx.new(|cx| Sidebar::new(runtime, window, cx));
                        sidebar = Some(view.clone());
                        cx.new(|cx| {
                            gpui_component::Root::new(view, window, cx)
                                .bordered(false)
                                .bg(c::BG())
                        })
                    },
                )
                .unwrap();
            let sidebar = sidebar.unwrap();
            cx.activate(true);
            cx.spawn(async move |cx| {
                let (handle, _actions) = Handle::channel();
                let (_updates, rx) = std::sync::mpsc::channel();
                let mut connection = Some(Connection {
                    handle,
                    updates: rx.into(),
                });
                for stage in ["setup", "conversation", "profile"] {
                    cx.update_window(window.into(), |_, window, cx| {
                        sidebar.update(cx, |s, cx| {
                            show_capture_stage(stage, s, window, cx, &mut connection)
                        })
                    })
                    .unwrap();
                    cx.background_executor()
                        .timer(Duration::from_millis(700))
                        .await;
                    if let Some(expose) = std::env::var_os("GROVE_QA_EXPOSE_HELPER") {
                        assert!(std::process::Command::new(expose)
                            .arg("Grove Bot Native QA")
                            .status()
                            .unwrap()
                            .success());
                        cx.background_executor()
                            .timer(Duration::from_millis(250))
                            .await;
                    }
                    assert!(std::process::Command::new("import")
                        .args(["-window", "Grove Bot Native QA"])
                        .arg(out.join(format!("bot-{stage}.png")))
                        .status()
                        .unwrap()
                        .success());
                }
                cx.update_window(window.into(), |_, window, _| window.remove_window())
                    .unwrap();
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
}
