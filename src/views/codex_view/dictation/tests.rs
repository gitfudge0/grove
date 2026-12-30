use super::super::tests::{draw, fixture};
use super::*;
use codex::Action;

#[gpui::test]
fn dictation_toolbar_keeps_both_pickers_beside_actions(cx: &mut gpui::TestAppContext) {
    let (view, cx, _, _updates) = fixture(cx);
    for provider in [codex::Provider::Codex, codex::Provider::Claude] {
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.session.update(cx, |session, _| {
                    session.state.saved.provider = provider;
                    session.state.saved.context = Some(codex::ContextUsage {
                        used: 100,
                        window: 100,
                    });
                });
                view.begin_capture(window, cx);
                view.on_speech(Event::Listening, window, cx);
            });
        });
        for width in [320., 360., 420., 520., 640., 768.] {
            cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(800.)));
            draw(cx);
            draw(cx);
            view.read_with(cx, |view, _| {
                let [model, _, access, add] = view.option_bounds.each_ref().map(|b| b.get());
                assert!(model.size.width > gpui::px(0.));
                assert!(model.right() <= access.left() && access.right() <= add.left());
                assert!(
                    model.top() == access.top() && access.top() == add.top(),
                    "{provider:?} width {width}: {model:?}, {access:?}, {add:?}"
                );
                assert!(add.right() + gpui::px(3. * CHROME_CONTROL_H) <= gpui::px(width));
            });
        }
        cx.update(|window, cx| view.update(cx, |view, cx| view.cancel_dictation(window, cx)));
    }
}

#[gpui::test]
fn dictation_preview_accept_and_undo_for_both_providers(cx: &mut gpui::TestAppContext) {
    let (view, cx, actions, _updates) = fixture(cx);
    let source = "🦀 Fix this, thanks";
    for provider in [codex::Provider::Codex, codex::Provider::Claude] {
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.session
                    .update(cx, |session, _| session.state.saved.provider = provider);
                view.input.update(cx, |input, cx| {
                    input.set_value(source, window, cx);
                    let start = source.find("this").unwrap();
                    input.set_selected_range(start..start + 4, cx);
                });
                view.begin_capture(window, cx);
                assert!(view.dictation_status(window, cx).is_none());
                view.on_speech(Event::Authorizing, window, cx);
                assert!(view.dictation_status(window, cx).is_none());
                view.on_speech(Event::Listening, window, cx);
                assert!(view.dictation_status(window, cx).is_none());
                view.on_speech(Event::Partial("the draft".into()), window, cx);
                view.submit(window, cx);
                assert_eq!(view.input.read(cx).value().as_ref(), source);
            });
        });
        draw(cx);
        // Release-profile GPUI omits debug selectors. Verify the rendered
        // control through the real focus path and keyboard activation.
        cx.update(|window, cx| {
            let focus = &view.read(cx).dictation.focus;
            assert!(focus.is_rendered(window));
            assert!(focus.is_focused(window));
        });
        cx.simulate_keystrokes("enter");
        assert!(actions.try_iter().all(|a| !matches!(a, Action::Draft(_))));
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                assert!(matches!(
                    view.dictation.capture.as_ref().unwrap().phase,
                    Phase::Finishing
                ));
                assert!(view.dictation_status(window, cx).is_none());
                view.on_speech(Event::Final("the draft".into()), window, cx);
                assert!(view.dictation_status(window, cx).is_none());
                let input = view.input.read(cx);
                assert_eq!(input.value().as_ref(), "🦀 Fix the draft, thanks");
                assert_eq!(input.cursor(), "🦀 Fix the draft".len());
            });
        });
        draw(cx);
        assert!(actions
            .try_iter()
            .any(|a| matches!(a, Action::Draft(s) if s=="🦀 Fix the draft, thanks")));
        cx.simulate_keystrokes(if cfg!(target_os = "macos") {
            "cmd-z"
        } else {
            "ctrl-z"
        });
        draw(cx);
        cx.update(|_, cx| assert_eq!(view.read(cx).input.read(cx).value().as_ref(), source));
        assert!(actions
            .try_iter()
            .any(|a| matches!(a, Action::Draft(s) if s==source)));
    }
}

#[gpui::test]
fn dictation_keeps_picked_file_decorations_and_prior_typing(cx: &mut gpui::TestAppContext) {
    let (view, cx, _actions, _updates) = fixture(cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.input.update(cx, |input, cx| {
                input.set_value("@", window, cx);
                input.set_selected_range(1..1, cx);
            });
            view.accept_suggestion("@src/main.rs", false, window, cx);
            view.input
                .update(cx, |input, cx| input.insert("please", window, cx));
        });
    });
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.begin_capture(window, cx);
            view.on_speech(Event::Final("check".into()), window, cx);
        });
    });
    draw(cx);
    view.read_with(cx, |view, cx| {
        assert_eq!(
            view.input.read(cx).value().as_ref(),
            "@src/main.rs please check"
        );
        assert_eq!(
            view.picked_tokens[0].decoration.get_ranges(cx),
            vec![0.."@src/main.rs".len()]
        );
    });
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-z"
    } else {
        "ctrl-z"
    });
    draw(cx);
    view.read_with(cx, |view, cx| {
        assert_eq!(view.input.read(cx).value().as_ref(), "@src/main.rs please");
    });
}

#[gpui::test]
fn dictation_cancel_error_and_stale_results_keep_draft(cx: &mut gpui::TestAppContext) {
    let (view, cx, _, _updates) = fixture(cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.input
                .update(cx, |input, cx| input.set_value("draft", window, cx));
            view.begin_capture(window, cx);
            view.on_speech(Event::NeedsDownload, window, cx);
            assert!(view.dictation_status(window, cx).is_some());
            assert!(matches!(
                view.dictation.capture.as_ref().unwrap().phase,
                Phase::NeedsDownload
            ));
        });
    });
    draw(cx);
    cx.simulate_keystrokes("escape");
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            assert!(!view.dictation.active());
            view.on_speech(Event::Final("late".into()), window, cx);
            view.begin_capture(window, cx);
            view.on_speech(Event::Error("Disconnected".into()), window, cx);
            assert_eq!(
                view.dictation.notice,
                Some((StatusKind::Failed, "Disconnected".into()))
            );
            view.begin_capture(window, cx);
            view.session.update(cx, |session, _| {
                session.state.saved.cwd = "/elsewhere".into();
            });
            view.on_speech(Event::Final("stale".into()), window, cx);
            assert!(!view.dictation.active());
            assert_eq!(view.input.read(cx).value().as_ref(), "draft");
            view.begin_capture(window, cx);
            view.on_speech(Event::Final(" ".into()), window, cx);
            assert!(matches!(
                view.dictation.notice,
                Some((StatusKind::Warning, _))
            ));
            assert!(view.dictation_status(window, cx).is_some());
            assert_eq!(view.input.read(cx).value().as_ref(), "draft");
        });
    });
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
#[ignore = "requires an isolated config and headless GPU renderer"]
fn native_dictation_snapshots() {
    use crate::entities::codex_session::CodexSession;
    use std::{
        path::PathBuf,
        sync::{mpsc, Arc},
    };
    assert!(!std::env::var_os("GROVE_CONFIG_DIR").unwrap().is_empty());
    let out = PathBuf::from(std::env::var_os("GROVE_DICTATION_CAPTURE_DIR").unwrap());
    assert!(out.is_absolute());
    fs_err::create_dir_all(&out).unwrap();
    let previous = grove_core::theme::current();
    let mut cx = gpui::HeadlessAppContext::with_platform(
        crate::platform::test_text_system(),
        Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::fonts::register(cx).unwrap();
        cx.set_global(crate::settings::SettingsState::new(
            grove_core::storage::Store::default(),
        ));
    });
    for (theme, width) in [
        ("grove-dark", 694.),
        ("grove-dark", 360.),
        ("grove-light", 360.),
    ] {
        cx.update(|cx| {
            assert!(grove_core::theme::set_by_name(theme));
            c::sync_component_theme(cx);
        });
        for kind in [
            "idle",
            "download",
            "recording",
            "recording-fast",
            "error",
            "done",
            "preparing",
            "authorizing",
            "finishing",
            "silent",
            "canceled",
            "permission",
            "recognition",
        ] {
            let mut state = super::super::tests::snapshot();
            state.saved.items=vec![serde_json::json!({"id":"reply","type":"agentMessage","text":"I found where the composer saves drafts. Should I check what happens when the session reconnects?"})].into();
            state.saved.context = Some(codex::ContextUsage {
                used: 50_000,
                window: 200_000,
            });
            if kind == "recording-fast" {
                state.saved.composer.speed = Some(codex::Speed::Fast);
            }
            state.saved.draft = "Review the changes".into();
            let end = state.saved.draft.len();
            let (handle, _actions) = codex::Handle::channel();
            let (_updates, receive) = mpsc::channel();
            let connection = codex::Connection {
                handle,
                updates: receive.into(),
            };
            // Match the mock's composer width, accounting for transcript insets.
            let inset = if width < MODAL_W_LG {
                SPACE_LG
            } else {
                SPACE_20
            };
            let window = cx
                .open_window(
                    gpui::size(gpui::px(width + inset * 2.), gpui::px(400.)),
                    |window, cx| {
                        window.set_rem_size(gpui::px(16.));
                        let session =
                            cx.new(|cx| CodexSession::from_connection(state, connection, cx));
                        let chat = cx.new(|cx| CodexView::new(session, window, cx));
                        chat.update(cx, |view, cx| {
                            view.input
                                .update(cx, |input, cx| input.set_selected_range(end..end, cx));
                            if kind == "idle" {
                                return;
                            }
                            view.begin_capture(window, cx);
                            let words =
                                "and flag any missing tests.";
                            match kind {
                                "download" => view.on_speech(Event::NeedsDownload, window, cx),
                                "preparing" => (),
                                "authorizing" => view.on_speech(Event::Authorizing,window,cx),
                                "finishing" => {
                                    view.on_speech(Event::Listening,window,cx);
                                    view.on_speech(Event::Partial(words.into()),window,cx);
                                    view.toggle_dictation(window,cx);
                                }
                                "silent" => view.on_speech(Event::Final(String::new()),window,cx),
                                "canceled" => view.cancel_dictation(window,cx),
                                "permission" => view.on_speech(Event::Error("Microphone access blocked. Allow access in settings, then try again.".into()),window,cx),
                                "recognition" => view.on_speech(Event::Error("Couldn’t transcribe the recording. Try dictating again.".into()),window,cx),
                                "recording" | "recording-fast" => {
                                    let run = view.dictation.capture.as_mut().unwrap();
                                    run.phase = Phase::Listening(
                                        Instant::now().checked_sub(Duration::from_secs(8)).unwrap(),
                                    );
                                    run.levels =
                                        std::array::from_fn(|i| ((i * 7) % 14) as f32 / 14.);
                                    view.on_speech(Event::Partial(words.into()), window, cx);
                                }
                                "error" => view.on_speech(
                                    Event::Error(
                                        "No microphone found. Connect a microphone and try again.".into(),
                                    ),
                                    window,
                                    cx,
                                ),
                                _ => view.on_speech(Event::Final(words.into()), window, cx),
                            }
                        });
                        cx.new(|cx| {
                            gpui_component::Root::new(chat, window, cx)
                                .bordered(false)
                                .bg(c::BG())
                        })
                    },
                )
                .unwrap();
            for _ in 0..4 {
                cx.advance_clock(Duration::from_millis(16));
                cx.run_until_parked();
                cx.update_window(window.into(), |_, w, cx| {
                    w.simulate_next_frame(cx);
                    let _ = w.draw(cx);
                })
                .unwrap();
            }
            cx.capture_screenshot(window.into())
                .unwrap()
                .save(out.join(format!("{theme}-{width}-{kind}.png")))
                .unwrap();
            cx.update_window(window.into(), |_, w, _| w.remove_window())
                .unwrap();
        }
    }
    cx.update(|cx| {
        grove_core::theme::set(previous);
        c::sync_component_theme(cx);
    });
}

#[cfg(target_os = "linux")]
#[gpui::test]
#[ignore = "requires isolated ALSA playback of Front_Center.wav and a private Grove config"]
fn dictation_from_linux_audio_to_editable_draft(cx: &mut gpui::TestAppContext) {
    assert!(std::env::var_os("ALSA_CONFIG_PATH").is_some());
    assert!(std::env::var_os("GROVE_CONFIG_DIR").is_some());
    use crate::speech_assets::desktop;
    desktop::apply(desktop::Action::Select("en".into())).unwrap();
    desktop::apply(desktop::Action::Install("en".into())).unwrap();
    cx.executor().allow_parking();
    let (view, cx, actions, _updates) = fixture(cx);
    draw(cx);
    cx.update(|window, cx| view.update(cx, |view, cx| view.toggle_dictation(window, cx)));
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        std::thread::sleep(Duration::from_millis(25));
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.update(gpui::Window::simulate_next_frame);
        draw(cx);
        let finished =
            cx.update(|window, cx| {
                view.update(cx, |view, cx| {
                assert!(view.dictation.notice.is_none(), "{:?}", view.dictation.notice);
                let Some(run) = view.dictation.capture.as_ref() else {
                    assert!(view.input.read(cx).value().to_lowercase().contains("front"));
                    return true;
                };
                assert!(!matches!(run.phase, Phase::NeedsDownload));
                if matches!(run.phase, Phase::Listening(t) if t.elapsed() > Duration::from_secs(3))
                {
                    view.toggle_dictation(window, cx);
                }
                false
            })
            });
        if finished {
            break;
        }
        assert!(Instant::now() < deadline, "Dictation did not finish");
    }
    assert!(actions.try_iter().any(
        |action| matches!(action, Action::Draft(text) if text.to_lowercase().contains("front"))
    ));
}

#[gpui::test]
fn dictation_settings_handoff_preserves_unsent_draft(cx: &mut gpui::TestAppContext) {
    let (view, cx, _actions, _updates) = fixture(cx);
    let opened = std::rc::Rc::new(std::cell::Cell::new(false));
    let flag = opened.clone();
    cx.update(|_, cx| {
        cx.on_action(move |_: &crate::views::shell::OpenDictationSettings, _| flag.set(true));
    });
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.input.update(cx, |input, cx| {
                input.set_value("Keep this draft", window, cx)
            });
        });
    });
    draw(cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.begin_capture(window, cx);
            view.on_speech(Event::NeedsDownload, window, cx);
        });
    });
    draw(cx);
    cx.update(|window, cx| view.update(cx, |view, cx| view.open_dictation_settings(window, cx)));
    draw(cx);
    assert!(opened.get());
    view.read_with(cx, |view, cx| {
        assert!(!view.dictation.active());
        assert_eq!(view.input.read(cx).value().as_ref(), "Keep this draft");
    });
}
