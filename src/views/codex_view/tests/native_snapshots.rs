//! Native screenshots for conversation states on the supported renderer.

use super::*;

#[test]
#[ignore = "requires macOS Metal renderer; writes fixture screenshots to /tmp"]
#[cfg(target_os = "macos")]
fn speed_card_native_snapshots() {
    use gpui::AppContext as _;
    let mut cx = gpui::HeadlessAppContext::with_platform(
        crate::platform::test_text_system(),
        Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::fonts::register(cx).unwrap();
        cx.set_reduce_motion(true);
    });
    let previous_theme = grove_core::theme::current().name.clone();
    for appearance in ["dark", "light"] {
        cx.update(|cx| {
            assert!(grove_core::theme::set_by_name(&format!(
                "grove-{appearance}"
            )));
            c::sync_component_theme(cx);
        });
        for (width, rem) in [(1024.0, 16.0), (400.0, 16.0), (400.0, 24.0)] {
            for provider in [codex::Provider::Codex, codex::Provider::Claude] {
                for available in [true, false] {
                    let mut state = snapshot();
                    state.saved.provider = provider;
                    state.saved.draft = "Compare the two refresh paths.".into();
                    state.saved.items.clear();
                    state.saved.composer.speed = Some(codex::Speed::Fast);
                    state.model = Some("speed-fixture".into());
                    state.effort = Some("high".into());
                    state.models = vec![
                        json!({"model":"speed-fixture", "displayName":if available {"Selected model"} else {"A very long configured model name with unavailable fast mode"}, "supportsFastMode":available, "serviceTiers":if available {vec![json!({"id":"fast"})]} else {vec![]}, "supportedReasoningEfforts":[{"reasoningEffort":"low"},{"reasoningEffort":"medium"},{"reasoningEffort":"high"}]}),
                    ].into();
                    if provider == codex::Provider::Claude && available {
                        state.reported_speed = Some("cooldown".into());
                    }
                    let (handle, _actions) = Handle::channel();
                    let (_updates, receive) = mpsc::channel();
                    let connection = Connection {
                        handle,
                        updates: receive.into(),
                    };
                    let mut retained = None;
                    let window = cx
                        .open_window(
                            gpui::size(gpui::px(width), gpui::px(720.0)),
                            |window, cx| {
                                window.set_rem_size(gpui::px(rem));
                                let session = cx
                                    .new(|cx| CodexSession::from_connection(state, connection, cx));
                                let chat = cx.new(|cx| CodexView::new(session, window, cx));
                                retained = Some(chat.clone());
                                cx.new(|cx| {
                                    gpui_component::Root::new(chat, window, cx)
                                        .bordered(false)
                                        .bg(c::BG())
                                })
                            },
                        )
                        .unwrap();
                    cx.update_window(window.into(), |_, window, cx| {
                        retained.as_ref().unwrap().update(cx, |view, cx| {
                            view.open_menu(ComposerMenu::Settings, window, cx);
                        });
                    })
                    .unwrap();
                    for _ in 0..4 {
                        cx.advance_clock(std::time::Duration::from_millis(16));
                        cx.run_until_parked();
                        cx.update_window(window.into(), |_, window, cx| {
                            window.simulate_next_frame(cx);
                            let _ = window.draw(cx);
                        })
                        .unwrap();
                    }
                    cx.update_window(window.into(), |_, _window, cx| {
                        let view = retained.as_ref().unwrap().read(cx);
                        assert_eq!(
                            view.input.read(cx).value().as_ref(),
                            "Compare the two refresh paths."
                        );
                    })
                    .unwrap();
                    let path = format!(
                        "/tmp/grove-speed-{appearance}-{provider:?}-{width:.0}-{rem:.0}-{available}.png"
                    );
                    cx.capture_screenshot(window.into())
                        .unwrap()
                        .save(&path)
                        .unwrap();
                    eprintln!("Native speed card fixture: {path}");
                    cx.update_window(window.into(), |_, window, _| window.remove_window())
                        .unwrap();
                }
            }
        }
    }
    cx.update(|cx| {
        assert!(grove_core::theme::set_by_name(&previous_theme));
        c::sync_component_theme(cx);
    });
}

#[test]
#[ignore = "requires macOS Metal renderer; writes fixture screenshots to /tmp"]
#[cfg(target_os = "macos")]
fn effort_card_native_snapshots() {
    use gpui::AppContext as _;
    let mut cx = gpui::HeadlessAppContext::with_platform(
        crate::platform::test_text_system(),
        Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::fonts::register(cx).unwrap();
        cx.set_reduce_motion(true);
    });
    let previous_theme = grove_core::theme::current().name.clone();
    for appearance in ["dark", "light"] {
        cx.update(|cx| {
            assert!(grove_core::theme::set_by_name(&format!(
                "grove-{appearance}"
            )));
            c::sync_component_theme(cx);
        });
        for (width, rem) in [(1024.0, 16.0), (400.0, 16.0), (400.0, 24.0)] {
            cx.update(|cx| gpui_component::Theme::global_mut(cx).font_size = gpui::px(rem));
            for provider in [codex::Provider::Codex, codex::Provider::Claude] {
                for effort in ["low", "high"] {
                    let mut state = snapshot();
                    state.saved.provider = provider;
                    state.saved.draft = "Compare the two refresh paths.".into();
                    state.saved.items.clear();
                    state.saved.composer.speed = Some(codex::Speed::Fast);
                    state.model = Some("speed-fixture".into());
                    state.effort = Some(effort.into());
                    state.models = vec![
                        json!({"model":"speed-fixture", "displayName":"Selected model", "supportsFastMode":true, "serviceTiers":vec![json!({"id":"fast"})], "supportedReasoningEfforts":[{"reasoningEffort":"low"},{"reasoningEffort":"medium"},{"reasoningEffort":"high"}]}),
                    ].into();
                    if provider == codex::Provider::Claude {
                        state.reported_speed = Some("cooldown".into());
                    }
                    let (handle, _actions) = Handle::channel();
                    let (_updates, receive) = mpsc::channel();
                    let connection = Connection {
                        handle,
                        updates: receive.into(),
                    };
                    let mut retained = None;
                    let window = cx
                        .open_window(
                            gpui::size(gpui::px(width), gpui::px(720.0)),
                            |window, cx| {
                                window.set_rem_size(gpui::px(rem));
                                let session = cx
                                    .new(|cx| CodexSession::from_connection(state, connection, cx));
                                let chat = cx.new(|cx| CodexView::new(session, window, cx));
                                retained = Some(chat.clone());
                                cx.new(|cx| {
                                    gpui_component::Root::new(chat, window, cx)
                                        .bordered(false)
                                        .bg(c::BG())
                                })
                            },
                        )
                        .unwrap();
                    cx.update_window(window.into(), |_, window, cx| {
                        retained.as_ref().unwrap().update(cx, |view, cx| {
                            view.open_menu(ComposerMenu::Settings, window, cx);
                        });
                    })
                    .unwrap();
                    for _ in 0..4 {
                        cx.advance_clock(std::time::Duration::from_millis(16));
                        cx.run_until_parked();
                        cx.update_window(window.into(), |_, window, cx| {
                            window.simulate_next_frame(cx);
                            let _ = window.draw(cx);
                        })
                        .unwrap();
                    }
                    cx.update_window(window.into(), |_, window, cx| {
                        assert_eq!(
                            window.rem_size(),
                            gpui::px(rem),
                            "native fixture must render the requested zoom"
                        );
                        let view = retained.as_ref().unwrap().read(cx);
                        assert_eq!(
                            view.input.read(cx).value().as_ref(),
                            "Compare the two refresh paths."
                        );
                    })
                    .unwrap();
                    let path = format!(
                        "/tmp/grove-effort-{appearance}-{provider:?}-{width:.0}-{rem:.0}-{effort}.png"
                    );
                    let screenshot = cx.capture_screenshot(window.into()).unwrap();
                    screenshot.save(&path).unwrap();
                    if effort == "low" {
                        // The larger thumb fully covers a correctly rounded track cap.
                        // A short fill with radius clamped by its width leaks a crescent.
                        let (bounds, viewport, blue) = cx
                            .update_window(window.into(), |_, window, cx| {
                                let bounds =
                                    retained.as_ref().unwrap().read(cx).effort_bounds.get();
                                (bounds, window.viewport_size(), gpui::Rgba::from(c::BLUE()))
                            })
                            .unwrap();
                        let scale = screenshot.width() as f32 / f32::from(viewport.width);
                        let inset = ICON_MD * rem / crate::zoom::REM_BASE;
                        let blue_pixels = screenshot
                            .enumerate_pixels()
                            .filter(|(x, y, pixel)| {
                                let x = *x as f32 / scale;
                                let y = *y as f32 / scale;
                                x >= f32::from(bounds.left()) - inset
                                    && x <= f32::from(bounds.right()) + inset
                                    && y >= f32::from(bounds.top()) - inset
                                    && y <= f32::from(bounds.bottom()) + inset
                                    && (f32::from(pixel[0]) / 255.0 - blue.r).abs() < 0.02
                                    && (f32::from(pixel[1]) / 255.0 - blue.g).abs() < 0.02
                                    && (f32::from(pixel[2]) / 255.0 - blue.b).abs() < 0.02
                            })
                            .count();
                        assert_eq!(
                            blue_pixels, 0,
                            "low effort must not leak a blue cap behind the thumb: {path}"
                        );
                    }
                    eprintln!("Native effort card fixture: {path}");
                    cx.update_window(window.into(), |_, window, _| window.remove_window())
                        .unwrap();
                }
            }
        }
    }
    cx.update(|cx| {
        assert!(grove_core::theme::set_by_name(&previous_theme));
        c::sync_component_theme(cx);
    });
}

#[test]
#[ignore = "requires macOS Metal renderer; writes fixture screenshots to /tmp"]
#[cfg(target_os = "macos")]
fn composer_markdown_native_snapshots() {
    use gpui::AppContext as _;
    let mut cx = gpui::HeadlessAppContext::with_platform(
        crate::platform::test_text_system(),
        Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        gpui_component::init(cx);
        c::sync_component_theme(cx);
        crate::fonts::register(cx).unwrap();
        cx.set_reduce_motion(true);
    });
    for width in [1024.0, 600.0, 360.0] {
        for provider in [codex::Provider::Codex, codex::Provider::Claude] {
            let mut state = snapshot();
            state.saved.provider = provider;
            state.saved.items = vec![
                json!({"type":"agentMessage", "id":"snippet", "text":"Copy this code:\n\n```sh\n  cargo test --workspace\n```", "groveCompleted":true}),
            ].into();
            state.saved.draft = "## Heading 2\n- This is a **bold** list item\n- Second item with `code` and [link](https://example.com)\n1. Ordered 🦀 é item\nNormal paragraph after heading and lists, with enough additional Unicode text é🦀 to wrap at narrow widths.".into();
            let (handle, _actions) = Handle::channel();
            let (_updates, receive) = mpsc::channel();
            let connection = Connection {
                handle,
                updates: receive.into(),
            };
            let mut retained = None;
            let window = cx
                .open_window(
                    gpui::size(gpui::px(width), gpui::px(600.0)),
                    |window, cx| {
                        let session =
                            cx.new(|cx| CodexSession::from_connection(state, connection, cx));
                        let chat = cx.new(|cx| CodexView::new(session, window, cx));
                        retained = Some(chat.clone());
                        cx.new(|cx| {
                            gpui_component::Root::new(chat, window, cx)
                                .bordered(false)
                                .bg(c::BG())
                        })
                    },
                )
                .unwrap();
            {
                cx.update_window(window.into(), |_, window, cx| {
                    retained.as_ref().unwrap().update(cx, |view, cx| {
                        view.input.update(cx, |input, cx| {
                            let source = "## Heading 2\n- This is a **bold** list item\n> 9. [x] Completed é🦀";
                            input.set_value(source, window, cx);
                            input.set_selected_range(source.len()..source.len(), cx);
                            input.focus(window, cx);
                        });
                    });
                    window.dispatch_action(Box::new(gpui_component::input::Enter { secondary: false, shift: true }), cx);
                }).unwrap();
                cx.run_until_parked();
                cx.update(|cx| {
                    let view = retained.as_ref().unwrap().read(cx);
                    assert!(view.input.read(cx).value().ends_with("\n> 10. [ ] "));
                });
                for _ in 0..4 {
                    cx.advance_clock(std::time::Duration::from_millis(16));
                    cx.run_until_parked();
                    cx.update_window(window.into(), |_, window, cx| {
                        window.simulate_next_frame(cx);
                        let _ = window.draw(cx);
                    })
                    .unwrap();
                }
                let path = format!("/tmp/grove-composer-markdown-{provider:?}-{width:.0}.png");
                cx.capture_screenshot(window.into())
                    .unwrap()
                    .save(&path)
                    .unwrap();
                eprintln!("Native composer Markdown fixture: {path}");
            }
            cx.update_window(window.into(), |_, window, _| window.remove_window())
                .unwrap();
        }
    }
}

#[test]
#[ignore = "requires macOS Metal renderer; writes fixture screenshots to /tmp"]
#[cfg(target_os = "macos")]
fn snippet_copy_native_snapshots() {
    use gpui::AppContext as _;
    let mut cx = gpui::HeadlessAppContext::with_platform(
        crate::platform::test_text_system(),
        Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        gpui_component::init(cx);
        c::sync_component_theme(cx);
        crate::fonts::register(cx).unwrap();
        cx.set_reduce_motion(true);
    });
    // Channel-backed provider-shaped views: no provider launch or script activation.
    let checkout = std::env::temp_dir().join(format!(
        "grove-snippet-metal-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs_err::create_dir_all(&checkout).unwrap();
    assert!(std::process::Command::new("git")
        .args(["init", "-q"])
        .arg(&checkout)
        .status()
        .unwrap()
        .success());
    let checkout = checkout.canonicalize().unwrap();
    let cwd = checkout.to_string_lossy().into_owned();
    for available in [true, false] {
        cx.update(|cx| {
            cx.set_global(crate::settings::SettingsState::new(
                grove_core::storage::Store {
                    projects: if available {
                        vec![grove_core::storage::Project {
                            name: "Snippet Metal fixture".into(),
                            path: cwd.clone(),
                            scripts: grove_core::storage::ProjectScripts::default(),
                            archived: false,
                            worktree_dir: None,
                            dashboard_model: None,
                        }]
                    } else {
                        vec![]
                    },
                    ..Default::default()
                },
            ));
            cx.set_global(crate::zoom::CurrentPtyDims::default());
            gpui_component::Theme::global_mut(cx).font_size = gpui::px(16.0);
        });
        for width in [1024.0, 600.0] {
            for provider in [codex::Provider::Codex, codex::Provider::Claude] {
                let mut state = snapshot();
                state.saved.provider = provider;
                state.saved.cwd = cwd.clone();
                state.saved.items = vec![
                    json!({"type":"agentMessage", "id":"snippet", "text":"Copy this code:\n\n```sh\n  cargo test --workspace\n```\n\n```\nProvider → ProviderOrganisationAssociation → Organisation → PacsConnection\nPatient → PatientOrganisationAssociation → Organisation\n```", "groveCompleted":true}),
                ].into();
                let thread = state.saved.thread_id.clone().unwrap_or_default();
                let (handle, _actions) = Handle::channel();
                let (_updates, receive) = mpsc::channel();
                let connection = Connection {
                    handle,
                    updates: receive.into(),
                };
                let mut retained = None;
                let window = cx
                    .open_window(
                        gpui::size(gpui::px(width), gpui::px(600.0)),
                        |window, cx| {
                            let session =
                                cx.new(|cx| CodexSession::from_connection(state, connection, cx));
                            let runtime = cx.new(crate::runtime::Runtime::new);
                            let chat = cx.new(|cx| CodexView::new(session, window, cx));
                            chat.update(cx, |view, cx| view.set_script_runtime(runtime, cx));
                            retained = Some(chat.clone());
                            cx.new(|cx| {
                                gpui_component::Root::new(chat, window, cx)
                                    .bordered(false)
                                    .bg(c::BG())
                            })
                        },
                    )
                    .unwrap();
                for copied in [false, true] {
                    if copied {
                        cx.update_window(window.into(), |_, _, cx| {
                            retained.as_ref().unwrap().update(cx, |view, cx| {
                                view.copy_code_block(
                                    format!("{thread}:snippet:code:17"),
                                    "  cargo test --workspace\n",
                                    cx,
                                );
                            });
                        })
                        .unwrap();
                    }
                    for _ in 0..4 {
                        cx.advance_clock(std::time::Duration::from_millis(16));
                        cx.run_until_parked();
                        cx.update_window(window.into(), |_, window, cx| {
                            assert_eq!(window.rem_size(), gpui::px(16.0));
                            assert!(
                                retained.as_ref().unwrap().read(cx).script_runtime.is_some(),
                                "both availability states must render the generated Run path"
                            );
                            window.simulate_next_frame(cx);
                            let _ = window.draw(cx);
                        })
                        .unwrap();
                    }
                    let path =
                    format!("/tmp/grove-snippet-copy-{provider:?}-{width:.0}-available-{available}-copied-{copied}.png");
                    cx.capture_screenshot(window.into())
                        .unwrap()
                        .save(&path)
                        .unwrap();
                    eprintln!("Headless Metal provider-shaped fixture (not live provider): provider={provider:?} width={width:.0} rem=16 generated_runtime=true available={available} copied={copied} path={path}");
                }
                cx.update_window(window.into(), |_, window, _| window.remove_window())
                    .unwrap();
            }
        }
    }
    fs_err::remove_dir_all(checkout).unwrap();
}

#[test]
#[ignore = "requires macOS Metal renderer; writes fixture screenshots to /tmp"]
#[cfg(target_os = "macos")]
fn composer_access_native_snapshots() {
    use gpui::AppContext as _;
    let mut cx = gpui::HeadlessAppContext::with_platform(
        crate::platform::test_text_system(),
        Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        gpui_component::init(cx);
        c::sync_component_theme(cx);
        crate::fonts::register(cx).unwrap();
        cx.set_reduce_motion(true);
    });
    let mut baseline_heights = HashMap::new();
    for (width, rem) in [
        (1024.0, 16.0),
        (600.0, 16.0),
        (600.0, 20.0),
        (400.0, 16.0),
        (400.0, 20.0),
    ] {
        // Root reapplies the component theme's font size on every render.
        // Set its source of truth rather than a rem value Root will overwrite.
        cx.update(|cx| gpui_component::Theme::global_mut(cx).font_size = gpui::px(rem));
        for kind in ["configured", "codex-yolo", "claude-yolo"] {
            let mut state = snapshot();
            state.sandbox = Some(json!({"type":"dangerFullAccess"}));
            state.approval_policy = Some(json!("untrusted"));
            if kind == "codex-yolo" {
                state.access = Some("full-access".into());
            } else if kind == "claude-yolo" {
                state.saved.provider = codex::Provider::Claude;
                state.access = Some("bypassPermissions".into());
            }
            if kind != "configured" {
                let provider = state.saved.provider;
                state.saved.config_args = provider
                    .launch_options(&provider.agent().launch_args_for_backend(true, true, false))
                    .unwrap()
                    .0;
            }
            let (handle, _actions) = Handle::channel();
            let (_updates, receive) = mpsc::channel();
            let connection = Connection {
                handle,
                updates: receive.into(),
            };
            let mut retained = None;
            let window = cx
                .open_window(
                    gpui::size(gpui::px(width), gpui::px(800.0)),
                    |window, cx| {
                        let session =
                            cx.new(|cx| CodexSession::from_connection(state, connection, cx));
                        let chat = cx.new(|cx| CodexView::new(session, window, cx));
                        retained = Some(chat.clone());
                        cx.new(|cx| {
                            gpui_component::Root::new(chat, window, cx)
                                .bordered(false)
                                .bg(c::BG())
                        })
                    },
                )
                .unwrap();
            for _ in 0..12 {
                cx.advance_clock(std::time::Duration::from_millis(16));
                cx.run_until_parked();
                cx.update_window(window.into(), |_, window, cx| {
                    window.simulate_next_frame(cx);
                    let _ = window.draw(cx);
                })
                .unwrap();
            }
            cx.update_window(window.into(), |_, window, cx| {
                assert_eq!(
                    window.rem_size(),
                    gpui::px(rem),
                    "Root must retain requested zoom"
                );
                let view = retained.as_ref().unwrap().read(cx);
                let model = view.option_bounds[0].get();
                assert!(model.left() >= gpui::px(0.) && model.right() <= gpui::px(width));
                if rem == 16.0 {
                    baseline_heights.insert((kind, width as u32), model.size.height);
                } else {
                    let baseline = baseline_heights[&(kind, width as u32)];
                    assert!(
                        model.size.height > baseline,
                        "zoom must change actual control geometry: {model:?} vs {baseline:?}"
                    );
                }
                if kind == "configured" {
                    let access = view.option_bounds[2].get();
                    assert!(
                        access.left() >= rpx(SPACE_20 + SPACE_2XL).to_pixels(window.rem_size()) + gpui::px(1.)
                            && access.right() <= gpui::px(width) - rpx(SPACE_20 + SPACE_2XL).to_pixels(window.rem_size()) - gpui::px(1.),
                        "entire access button, including its reserved chevron, must fit composer content: {access:?}"
                    );
                    assert!(
                        access.left() >= model.right() || access.top() >= model.bottom(),
                        "wrapping controls must not overlap: {model:?}, {access:?}"
                    );
                }
                eprintln!(
                    "Native composer geometry {kind}/{width}/{rem}: model={model:?}, rem={:?}",
                    window.rem_size()
                );
            })
            .unwrap();
            let path = format!("/tmp/grove-composer-access-{kind}-{width:.0}-{rem:.0}.png");
            cx.capture_screenshot(window.into())
                .unwrap()
                .save(&path)
                .unwrap();
            eprintln!("Native composer access fixture: {path}");
            cx.update_window(window.into(), |_, window, _| window.remove_window())
                .unwrap();
        }
    }
}

/// Opt-in real text shaping / Metal snapshots, independent of installed Grove.
#[test]
#[ignore = "requires macOS Metal renderer; writes fixture screenshots to /tmp"]
#[cfg(target_os = "macos")]
fn approval_tray_native_snapshots() {
    use gpui::AppContext as _;
    let mut cx = gpui::HeadlessAppContext::with_platform(
        crate::platform::test_text_system(),
        Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        gpui_component::init(cx);
        c::sync_component_theme(cx);
        crate::fonts::register(cx).unwrap();
        cx.set_reduce_motion(true);
    });
    for width in [1024.0, 600.0] {
        for kind in ["computer", "command", "command-prefix", "claude"] {
            let mut state = snapshot();
            state.status = Status::Waiting;
            state.saved.items = vec![
                json!({"id":"intro","type":"agentMessage","text":"I’ll inspect the launcher’s current layout."}),
                json!({"id":"plan","type":"plan","plan":[{"step":"Inspect launcher","status":"completed"},{"step":"Verify interaction states","status":"inProgress"}]}),
            ].into();
            if kind == "computer" {
                state.elicitations.push(ElicitationRequest::parse_codex(json!("computer"), &json!({
                    "serverName":"cua_repl", "message":"Allow Computer Use to use \"Grove Launcher QA\"?",
                    "requestedSchema":{"type":"object","properties":{}}
                })).unwrap());
            } else if kind == "claude" {
                state.saved.provider = codex::Provider::Claude;
                state.approvals.push(json!({"id":"claude", "method":"item/commandExecution/requestApproval",
                    "groveAgent":"Reviewer", "claudeInput":{"command":"cargo test --lib controls::tests", "description":"Verify approval response mapping"},
                    "claudeRequest":{"tool_name":"Bash","input":{"command":"cargo test --lib controls::tests"}}
                }));
            } else {
                state.approvals.push(json!({"id":"command","method":"item/commandExecution/requestApproval","params":{
                    "reason":"May I resolve the vendored selection test dependencies to compile and run its focused regression tests?",
                    "command":"/bin/zsh -lc 'cargo test --manifest-path vendor/gpui-component/ui/Cargo.toml --lib text::window_selection::tests --no-run --locked'",
                    "cwd":"/Users/digvijaymahapatra/Sandbox/grove",
                    "proposedExecpolicyAmendment":["cargo","test","--manifest-path","vendor/gpui-component/ui/Cargo.toml","--lib","text::window_selection::tests","--no-run","--locked"]
                }}));
            }
            let (handle, _actions) = Handle::channel();
            let (_updates, receive) = mpsc::channel();
            let connection = Connection {
                handle,
                updates: receive.into(),
            };
            let mut capture_view = None;
            let window = cx
                .open_window(
                    gpui::size(gpui::px(width), gpui::px(800.0)),
                    |window, cx| {
                        let session =
                            cx.new(|cx| CodexSession::from_connection(state, connection, cx));
                        let chat = cx.new(|cx| CodexView::new(session, window, cx));
                        capture_view = Some(chat.clone());
                        cx.new(|cx| {
                            gpui_component::Root::new(chat, window, cx)
                                .bordered(false)
                                .bg(c::BG())
                        })
                    },
                )
                .unwrap();
            cx.run_until_parked();
            cx.update_window(window.into(), |_, window, cx| {
                if kind == "command-prefix" {
                    capture_view.as_ref().unwrap().update(cx, |view, cx| {
                        for draft in view.approval_drafts.values_mut() {
                            draft.policy_expanded = true;
                        }
                        cx.notify();
                    });
                }
                let _ = window.draw(cx);
            })
            .unwrap();
            let path = format!("/tmp/grove-permission-{kind}-{width:.0}.png");
            cx.capture_screenshot(window.into())
                .unwrap()
                .save(&path)
                .unwrap();
            eprintln!("Native approval fixture: {path}");
            cx.update_window(window.into(), |_, window, _| window.remove_window())
                .unwrap();
        }
    }
}

/// Opt-in real text shaping / Metal snapshots, independent of installed Grove.

#[test]
#[ignore = "requires macOS Metal renderer; writes fixture screenshots to /tmp"]
#[cfg(target_os = "macos")]
fn plan_approval_receipt_native_snapshots() {
    receipt_snapshots(false, false);
}
#[test]
#[ignore = "requires macOS Metal renderer"]
#[cfg(target_os = "macos")]
fn feedback_receipt_native_snapshots() {
    receipt_snapshots(true, false);
}
#[test]
#[ignore = "requires macOS Metal renderer"]
fn plan_review_native_snapshots() {
    receipt_snapshots(false, true);
}
#[cfg(target_os = "macos")]
fn receipt_snapshots(feedback: bool, review: bool) {
    use gpui::AppContext as _;
    let mut cx = gpui::HeadlessAppContext::with_platform(
        crate::platform::test_text_system(),
        Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        gpui_component::init(cx);
        c::sync_component_theme(cx);
        crate::fonts::register(cx).unwrap();
        cx.set_reduce_motion(true);
    });
    if feedback {
        cx.update(|cx| {
            crate::views::inline_html::Area {
                selection: [270, 297, 350, 263],
                viewport: [1278, 757],
                boxes: vec![
                    [70, 80, 600, 56],
                    [70, 173, 840, 32],
                    [70, 322, 445, 47],
                    [70, 435, 1060, 34],
                    [70, 497, 880, 34],
                    [70, 575, 1040, 34],
                    [70, 640, 790, 34],
                ],
            }
            .remember(&"a".repeat(64), 2, cx);
        });
    }
    for (width, rem) in [(1024.0, 16.0), (400.0, 16.0), (400.0, 20.0)] {
        for provider in [codex::Provider::Codex, codex::Provider::Claude] {
            let (handle, _actions) = Handle::channel();
            let (_updates, receive) = mpsc::channel();
            let mut captured = None;
            let window = cx
                .open_window(
                    gpui::size(gpui::px(width), gpui::px(900.0)),
                    |window, cx| {
                        gpui_component::Theme::global_mut(cx).font_size = gpui::px(rem);
                        let session = cx.new(|cx| {
                            CodexSession::from_connection(
                                if review {
                                    super::plans_and_reports::plan_review_fixture(provider)
                                } else if feedback {
                                    let mut state=snapshot();
                                    state.saved.provider=provider;
                                    state.saved.items=vec![json!({"id":"approval-message","type":"userMessage","content":[{"type":"text","text":super::super::feedback_receipt::example()}]})].into();
                                    state
                                }else{approval_receipt_snapshot(provider)},
                                Connection {
                                    handle,
                                    updates: receive.into(),
                                },
                                cx,
                            )
                        });
                        let chat = cx.new(|cx| CodexView::new(session, window, cx));
                        captured = Some(chat.clone());
                        cx.new(|cx| {
                            gpui_component::Root::new(chat, window, cx)
                                .bordered(false)
                                .bg(c::BG())
                        })
                    },
                )
                .unwrap();
            cx.run_until_parked();
            for details in [false, true] {
                cx.update_window(window.into(), |_, window, cx| {
                    captured.as_ref().unwrap().update(cx, |view, cx| {
                        if details {
                            view.expanded.insert(
                                if review {
                                    "plan-review-details-review"
                                } else if feedback {
                                    "feedback-details-approval-message"
                                } else {
                                    "approval-details-approval-message"
                                }
                                .into(),
                            );
                        }
                        cx.notify();
                    });
                    let _ = window.draw(cx);
                })
                .unwrap();
                cx.run_until_parked();
                let path = format!(
                    "/tmp/grove-{}-{provider:?}-{width:.0}-{rem:.0}-{}.png",
                    if review {
                        "plan-review"
                    } else if feedback {
                        "feedback"
                    } else {
                        "plan-approval"
                    },
                    if details { "details" } else { "receipt" }
                );
                cx.capture_screenshot(window.into())
                    .unwrap()
                    .save(&path)
                    .unwrap();
                eprintln!("Native transcript receipt: {path}");
            }
            cx.update_window(window.into(), |_, window, _| window.remove_window())
                .unwrap();
        }
    }
}

#[test]
#[ignore = "requires macOS Metal renderer; writes fixture screenshots to /tmp"]
#[cfg(target_os = "macos")]
fn transcript_activity_native_snapshots() {
    use gpui::AppContext as _;
    let mut cx = gpui::HeadlessAppContext::with_platform(
        crate::platform::test_text_system(),
        Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        gpui_component::init(cx);
        c::sync_component_theme(cx);
        crate::fonts::register(cx).unwrap();
        cx.set_reduce_motion(true);
    });
    for width in [1024.0, 600.0] {
        for kind in ["codex", "claude"] {
            let mut state = snapshot();
            state.status = Status::Working;
            if kind == "claude" {
                state.saved.provider = codex::Provider::Claude;
            }
            state.saved.items = vec![
                json!({"id":"question","type":"userMessage","content":[{"type":"text","text":"Inspect the working tree"}]}),
                json!({"id":"think","type":"reasoning","text":"Checking files","status":"completed"}),
                json!({"id":"done","type":"commandExecution","command":"pwd","status":"completed","aggregatedOutput":"/workspace"}),
                json!({"id":"failed","type":"commandExecution","command":"git fetch","status":"failed","exitCode":1}),
                json!({"id":"active","type":"commandExecution","command":"git status --short","status":"inProgress"}),
            ].into();
            let (handle, _actions) = Handle::channel();
            let (_updates, receive) = mpsc::channel();
            let connection = Connection {
                handle,
                updates: receive.into(),
            };
            let mut capture_view = None;
            let window = cx
                .open_window(
                    gpui::size(gpui::px(width), gpui::px(800.0)),
                    |window, cx| {
                        let session =
                            cx.new(|cx| CodexSession::from_connection(state, connection, cx));
                        let chat = cx.new(|cx| CodexView::new(session, window, cx));
                        capture_view = Some(chat.clone());
                        cx.new(|cx| {
                            gpui_component::Root::new(chat, window, cx)
                                .bordered(false)
                                .bg(c::BG())
                        })
                    },
                )
                .unwrap();
            cx.run_until_parked();
            cx.update_window(window.into(), |_, window, cx| {
                capture_view.as_ref().unwrap().update(cx, |view, cx| {
                    view.expanded.insert("work-0".into());
                    cx.notify();
                });
                let _ = window.draw(cx);
            })
            .unwrap();
            let path = format!("/tmp/grove-transcript-activity-{kind}-{width:.0}.png");
            cx.capture_screenshot(window.into())
                .unwrap()
                .save(&path)
                .unwrap();
            eprintln!("Native transcript activity fixture: {path}");
            cx.update_window(window.into(), |_, window, cx| {
                capture_view.as_ref().unwrap().update(cx, |view, cx| {
                    view.session.update(cx, |session, cx| {
                        session.state.saved.items.truncate(1);
                        session.state.saved.items.push(json!({
                            "id":"child-started", "type":"subAgentActivity", "kind":"started",
                            "agentThreadId":"child-fixture", "agentPath":"root/reviewer"
                        }));
                        cx.notify();
                    });
                });
                let _ = window.draw(cx);
            })
            .unwrap();
            cx.run_until_parked();
            let path = format!("/tmp/grove-transcript-empty-work-{kind}-{width:.0}.png");
            cx.capture_screenshot(window.into())
                .unwrap()
                .save(&path)
                .unwrap();
            eprintln!("Native empty work fixture: {path}");
            cx.update_window(window.into(), |_, window, _| window.remove_window())
                .unwrap();
        }
    }
}

/// Opt-in native Metal rendering of the same multi-reply session across themes.
#[test]
#[ignore = "requires macOS Metal renderer"]
#[cfg(target_os = "macos")]
fn selection_reference_native_snapshots() {
    use gpui::{AppContext as _, InputEvent as _};
    use gpui_component::WindowExt as _;
    const DRAFT: &str = "Add regression tests for both cases.";
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(".grove-artifacts/replies5");
    fs_err::create_dir_all(&out).unwrap();
    let mut cx = gpui::HeadlessAppContext::with_platform(
        crate::platform::test_text_system(),
        Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::fonts::register(cx).unwrap();
        cx.set_reduce_motion(true);
    });
    let previous_theme = grove_core::theme::current().name.clone();
    for appearance in ["dark", "light"] {
        cx.update(|cx| {
            assert!(grove_core::theme::set_by_name(&format!(
                "grove-{appearance}"
            )));
            c::sync_component_theme(cx);
        });
        for (width, sent) in [(684., false), (684., true), (400., false), (400., true)] {
            let passage = |id: &str, text: &str, reply: &str| codex::ReferenceDraft {
                id: id.into(),
                thread_id: Some("thread-ui".into()),
                sources: vec![codex::ReferenceSource {
                    message_id: "answer".into(),
                    role: "Assistant".into(),
                }],
                text: text.into(),
                reply: reply.into(),
                additional: vec![],
            };
            let mut quote = passage(
                "first",
                "29 changed files",
                "Try it with a larger checkout too.",
            );
            quote.additional.push(passage(
                "second",
                "the last confirmed result",
                "Keep this visible during refresh.",
            ));
            let mut state = snapshot();
            state.saved.items = vec![
                json!({"id":"question", "type":"userMessage", "content":[{"type":"text", "text":"Local changes keeps loading and never resolves. Investigate the loop, fix it, commit and push the changes, then install locally."}]}),
                json!({"id":"answer", "type":"agentMessage", "text":"I reproduced the loop with 29 changed files. A second refresh started before the first Git read finished, so the panel kept returning to “Loading changes…”.\n\nThe panel now keeps the last confirmed result while it refreshes. A late reply from an older checkout can’t replace the current one.\n\nI’m checking the slow-read case and a second refresh that finishes out of order."}),
            ].into();
            if sent {
                quote.text = "Also shows none for patients with only conservative care, or who signed up themselves. PR #286 asks for this to be confirmed".into();
                quote.reply =
                    "What question should I send my product manager to confirm this behavior?"
                        .into();
                quote.additional[0].text = "The server supports that, but the web portal has no inbox page. PR #102 left it out on purpose".into();
                quote.additional[0].reply = "Was the inbox deferred, or is it out of scope?".into();
                let table = format!("| Ticket | Ticket says | Code does |\n| --- | --- | --- |\n| SIPX–113, criterion 1 | No procedure is shown only when the patient has no non-cancelled case | {} |\n| Inbox | One row per patient and physician | {} |",quote.text,quote.additional[0].text);
                state.saved.items =
                    vec![json!({"id":"answer","type":"agentMessage","text":table})].into();
                state.saved.items.push(json!({"id":"reply","type":"userMessage","content":[{"type":"text","text":quote.serialize(DRAFT)}]}));
            } else {
                state.saved.draft = DRAFT.into();
                state.saved.draft_reference = Some(quote.clone());
            }
            let (handle, _actions) = Handle::channel();
            let (_updates, receive) = mpsc::channel();
            let connection = Connection {
                handle,
                updates: receive.into(),
            };
            let retained = Rc::new(std::cell::RefCell::new(None));
            let captured = retained.clone();
            let window = cx
                .open_window(
                    gpui::size(gpui::px(width), gpui::px(850.0)),
                    move |window, cx| {
                        let session =
                            cx.new(|cx| CodexSession::from_connection(state, connection, cx));
                        let chat = cx.new(|cx| CodexView::new(session, window, cx));
                        *captured.borrow_mut() = Some(chat.clone());
                        cx.new(|cx| gpui_component::Root::new(chat, window, cx).bordered(false))
                    },
                )
                .unwrap();
            let capture = |cx: &mut gpui::HeadlessAppContext, stage: &str| {
                for _ in 0..12 {
                    cx.advance_clock(std::time::Duration::from_millis(16));
                    cx.run_until_parked();
                    cx.update_window(window.into(), |_, window, cx| {
                        window.simulate_next_frame(cx);
                        let _ = window.draw(cx);
                    })
                    .unwrap();
                }
                let path = out.join(format!("fixture-{width:.0}-{appearance}-{stage}.png"));
                cx.capture_screenshot(window.into())
                    .unwrap()
                    .save(&path)
                    .unwrap();
                eprintln!("Native selection reference fixture: {}", path.display());
            };
            capture(&mut cx, if sent { "sent" } else { "attachments" });
            let chat = retained.borrow().as_ref().unwrap().clone();
            cx.update_window(window.into(), |_, window, cx| {
                let view = chat.read(cx);
                assert!(view
                    .selection_views
                    .values()
                    .all(|owner| !owner.read(cx).source().contains("\"message_id\"")));
                if sent {
                    return;
                }
                assert_eq!(view.input.read(cx).value().as_ref(), DRAFT);
                assert_eq!(view.reference.as_ref(), Some(&quote));
                let input = view
                    .input
                    .read(cx)
                    .range_to_bounds(&(0..1))
                    .expect("native input text shaped");
                let pane = view.transcript_bounds.get();
                assert!(
                    pane.bottom() < input.top() && input.bottom() <= window.viewport_size().height
                );
                // Drag inside the final paragraph. The narrow fixture wraps onto two lines.
                let body = view.selection_views["thread-ui:answer"]
                    .read(cx)
                    .layout_bounds();
                let y = body.bottom() - gpui::px(if width < 500. { 31. } else { 10. });
                let start = gpui::point(body.left() + gpui::px(79.), y);
                let end = gpui::point(body.left() + gpui::px(194.), y);
                window.dispatch_event(
                    gpui::MouseDownEvent {
                        position: start,
                        button: gpui::MouseButton::Left,
                        modifiers: gpui::Modifiers::default(),
                        click_count: 1,
                        first_mouse: false,
                    }
                    .to_platform_input(),
                    cx,
                );
                window.dispatch_event(
                    gpui::MouseMoveEvent {
                        position: end,
                        pressed_button: Some(gpui::MouseButton::Left),
                        modifiers: gpui::Modifiers::default(),
                    }
                    .to_platform_input(),
                    cx,
                );
                window.dispatch_event(
                    gpui::MouseUpEvent {
                        position: end,
                        button: gpui::MouseButton::Left,
                        modifiers: gpui::Modifiers::default(),
                        click_count: 1,
                    }
                    .to_platform_input(),
                    cx,
                );
            })
            .unwrap();
            if !sent {
                capture(&mut cx, "selection");
                cx.update_window(window.into(), |_, window, cx| {
                    let selected = window.text_selection_snapshot(cx).unwrap();
                    chat.update(cx, |view, cx| {
                        view.copy_selection_markdown(&selected, window, cx);
                        assert!(view.selection_copy_feedback.is_some());
                    });
                })
                .unwrap();
                capture(&mut cx, "copied");
                cx.update_window(window.into(), |_, window, cx| {
                    let selected = window
                        .text_selection_snapshot(cx)
                        .expect("native drag selected the answer");
                    assert_eq!(
                        chat.read(cx)
                            .selection_reference(&selected, &chat.read(cx).session.read(cx).state)
                            .unwrap()
                            .text,
                        "the slow-read case"
                    );
                    chat.update(cx, |view, cx| view.attach_selection(&selected, window, cx));
                })
                .unwrap();
                capture(&mut cx, "editor");
                cx.update_window(window.into(), |_, _, cx| {
                    let view = chat.read(cx);
                    assert_eq!(view.input.read(cx).value().as_ref(), DRAFT);
                    assert!(view.reference_editor.is_some());
                })
                .unwrap();
            }
            cx.update_window(window.into(), |_, window, _| window.remove_window())
                .unwrap();
        }
    }
    cx.update(|cx| {
        assert!(grove_core::theme::set_by_name(&previous_theme));
        c::sync_component_theme(cx);
    });
}

#[test]
#[ignore = "requires macOS Metal renderer; writes fixture screenshots to /tmp"]
#[cfg(target_os = "macos")]
fn question_receipt_native_snapshots() {
    use gpui::AppContext as _;
    let mut cx = gpui::HeadlessAppContext::with_platform(
        crate::platform::test_text_system(),
        Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        gpui_component::init(cx);
        c::sync_component_theme(cx);
        crate::fonts::register(cx).unwrap();
        cx.set_reduce_motion(true);
    });
    for provider in [codex::Provider::Codex, codex::Provider::Claude] {
        for (width, rem) in [(1024.0, 16.0), (520.0, 16.0), (520.0, 24.0)] {
            let original = grove_core::theme::current();
            if provider == codex::Provider::Claude {
                cx.update(|cx| {
                    assert!(grove_core::theme::set_by_name("grove-light"));
                    c::sync_component_theme(cx);
                });
            }
            cx.update(|cx| gpui_component::Theme::global_mut(cx).font_size = gpui::px(rem));
            let mut state = snapshot();
            state.saved.provider = provider;
            let (handle, _actions) = Handle::channel();
            let (_updates, receive) = mpsc::channel();
            let connection = Connection {
                handle,
                updates: receive.into(),
            };
            let mut retained = None;
            let window = cx
                .open_window(
                    gpui::size(gpui::px(width), gpui::px(1000.0)),
                    |window, cx| {
                        window.set_rem_size(gpui::px(rem));
                        let session =
                            cx.new(|cx| CodexSession::from_connection(state, connection, cx));
                        let chat = cx.new(|cx| CodexView::new(session, window, cx));
                        retained = Some(chat.clone());
                        cx.new(|cx| {
                            gpui_component::Root::new(chat, window, cx)
                                .bordered(false)
                                .bg(c::BG())
                        })
                    },
                )
                .unwrap();
            // Initial synchronization clears state from the preceding session.
            // Insert the acknowledged receipt only after that first render.
            cx.run_until_parked();
            cx.update_window(window.into(), |_, window, cx| {
                let _ = window.draw(cx);
                retained.as_ref().unwrap().update(cx, |view, cx| {
                    view.question_receipts = vec![wrapped_question_receipt(cx)];
                    cx.notify();
                });
            })
            .unwrap();
            for _ in 0..4 {
                cx.advance_clock(std::time::Duration::from_millis(16));
                cx.run_until_parked();
                cx.update_window(window.into(), |_, window, cx| {
                    window.simulate_next_frame(cx);
                    let _ = window.draw(cx);
                })
                .unwrap();
            }
            cx.update_window(window.into(), |_, window, cx| {
                assert_eq!(window.rem_size(), gpui::px(rem));
                let view = retained.as_ref().unwrap().read(cx);
                assert_eq!(
                    view.question_receipts.len(),
                    1,
                    "native fixture must retain its receipt"
                );
            })
            .unwrap();
            let path = format!("/tmp/grove-question-receipt-{provider:?}-{width:.0}-{rem:.0}.png");
            cx.capture_screenshot(window.into())
                .unwrap()
                .save(&path)
                .unwrap();
            eprintln!("Native question receipt fixture: {path}");
            for stage in ["expanded", "collapsed", "review"] {
                cx.update_window(window.into(), |_, window, cx| {
                    retained.as_ref().unwrap().update(cx, |view, cx| {
                        if stage == "expanded" {
                            view.question_receipts.clear();
                            view.session.update(cx, |session, cx| {
                                session.state.status = Status::Waiting;
                                session.state.questions.push(export_question());
                                session.state.saved.items.push(json!({
                                    "id":"update", "type":"agentMessage",
                                    "text":"When a filter matches no events, the page shows “No matching activity” and keeps the download button disabled."
                                }));
                                cx.notify();
                            });
                        } else {
                            let group = view.question_drafts.values_mut().next().unwrap();
                            group.collapsed = stage == "collapsed";
                            group.reviewing = stage == "review";
                            group.questions[0].selected.insert(0);
                        }
                        cx.notify();
                    });
                    window.refresh();
                }).unwrap();
                for _ in 0..4 {
                    cx.advance_clock(std::time::Duration::from_millis(16));
                    cx.run_until_parked();
                    cx.update_window(window.into(), |_, window, cx| {
                        window.simulate_next_frame(cx);
                        let _ = window.draw(cx);
                    })
                    .unwrap();
                }
                let path =
                    format!("/tmp/grove-pinned-{provider:?}-{width:.0}-{rem:.0}-{stage}.png");
                cx.capture_screenshot(window.into())
                    .unwrap()
                    .save(&path)
                    .unwrap();
                eprintln!("Native question panel fixture: {path}");
            }
            cx.update(|cx| {
                grove_core::theme::set(original);
                c::sync_component_theme(cx);
            });
            cx.update_window(window.into(), |_, window, _| window.remove_window())
                .unwrap();
        }
    }
}

/// Real native task rendering with synthetic provider snapshots; no live transport.
#[test]
#[ignore = "requires macOS Metal renderer; writes fixture screenshots to /tmp"]
#[cfg(target_os = "macos")]
fn task_strip_native_snapshots() {
    use gpui::AppContext as _;
    let mut cx = gpui::HeadlessAppContext::with_platform(
        crate::platform::test_text_system(),
        Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        gpui_component::init(cx);
        c::sync_component_theme(cx);
        crate::fonts::register(cx).unwrap();
        cx.set_reduce_motion(true);
    });
    for provider in [codex::Provider::Codex, codex::Provider::Claude] {
        for (width, rem) in [(1024., 16.), (280., 16.), (360., 20.)] {
            cx.update(|cx| gpui_component::Theme::global_mut(cx).font_size = gpui::px(rem));
            let mut state = snapshot();
            state.saved.provider = provider;
            state.status = Status::Working;
            state.saved.items = vec![
                json!({"id":"u","type":"userMessage","content":[{"text":"Fix endless loop"}]}),
                json!({"id":"tasks","type":"plan","plan":[
                    {"step":"Trace the Local changes loading loop","status":"completed"},
                    {"step":"Keep the latest checkout result","status":"completed"},
                    {"step":"Add regression tests for slow Git reads","status":"inProgress","activeForm":"Running slow and out-of-order reads"},
                    {"step":"Verify Local changes in the native app","status":"pending"},
                    {"step":"Commit and push verified changes","status":"pending"},
                    {"step":"Install and verify the local build","status":"pending"}
                ]}),
            ].into();
            let (handle, _actions) = Handle::channel();
            let (_updates, receive) = mpsc::channel();
            let connection = Connection {
                handle,
                updates: receive.into(),
            };
            let window = cx
                .open_window(gpui::size(gpui::px(width), gpui::px(700.)), |window, cx| {
                    window.set_rem_size(gpui::px(rem));
                    let session = cx.new(|cx| CodexSession::from_connection(state, connection, cx));
                    let chat = cx.new(|cx| CodexView::new(session, window, cx));
                    let panel = cx.new(|_| SessionTaskFixture(chat));
                    cx.new(|cx| {
                        gpui_component::Root::new(panel, window, cx)
                            .bordered(false)
                            .bg(c::BG())
                    })
                })
                .unwrap();
            for _ in 0..3 {
                cx.run_until_parked();
                cx.update_window(window.into(), |_, window, cx| {
                    window.simulate_next_frame(cx);
                    let _ = window.draw(cx);
                })
                .unwrap();
            }
            let path = std::env::temp_dir().join(format!(
                "grove-task-strip-{provider:?}-{width:.0}-{rem:.0}.png"
            ));
            cx.capture_screenshot(window.into())
                .unwrap()
                .save(&path)
                .unwrap();
            eprintln!("Native session checklist fixture: {}", path.display());
            cx.update_window(window.into(), |_, window, _| window.remove_window())
                .unwrap();
        }
    }
}
