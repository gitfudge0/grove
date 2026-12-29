//! Compare fixture content exported from a mock with the production GPUI row.
//! Run alone with an isolated GROVE_CONFIG_DIR
//! and GROVE_COMPACT_CAPTURE_DIR. The conversation captures below exercise real
//! composer routing separately from the standalone component samples.
use super::*;
use std::path::PathBuf;

#[derive(serde::Deserialize)]
struct Sample {
    tone: String,
    title: String,
    description: String,
    actions: Vec<String>,
}

impl Render for Sample {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let kind = match self.tone.as_str() {
            "block" | "warn" => StatusKind::Warning,
            "permit" => StatusKind::Approval,
            "ask" => StatusKind::Answer,
            "fail" => StatusKind::Failed,
            "work" => StatusKind::Working,
            "info" => StatusKind::Info,
            "ok" => StatusKind::Success,
            tone => panic!("unknown status {tone}"),
        };
        let actions = self
            .actions
            .iter()
            .enumerate()
            .map(|(index, label)| {
                crate::views::components::notice_action(
                    ("sample-action", index),
                    label.clone(),
                    index == 0,
                    window,
                    cx,
                )
                .into_any_element()
            })
            .collect();
        div()
            .size_full()
            .bg(c::BG())
            .p(rpx(SPACE_LG))
            .child(status::compact_notice(
                "sample-notice",
                kind,
                self.title.clone(),
                Some(self.description.clone()),
                actions,
                window,
                cx,
            ))
    }
}

#[test]
#[ignore = "requires isolated config and a headless GPU renderer"]
fn compact_notice_native_snapshots() {
    assert!(!std::env::var_os("GROVE_CONFIG_DIR").unwrap().is_empty());
    let out = PathBuf::from(std::env::var_os("GROVE_COMPACT_CAPTURE_DIR").unwrap());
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
        assert!(grove_core::theme::set_by_name("grove-dark"));
        c::sync_component_theme(cx);
        cx.set_reduce_motion(true);
    });
    let capture = |cx: &mut gpui::HeadlessAppContext, window: gpui::AnyWindowHandle, name: &str| {
        for _ in 0..4 {
            cx.advance_clock(std::time::Duration::from_millis(16));
            cx.run_until_parked();
            cx.update_window(window, |_, w, cx| {
                w.simulate_next_frame(cx);
                let _ = w.draw(cx);
            })
            .unwrap();
        }
        let image = cx.capture_screenshot(window).unwrap();
        image.save(out.join(format!("{name}.png"))).unwrap();
        cx.update_window(window, |_, w, _| w.remove_window())
            .unwrap();
    };
    for (viewport, width) in [(800, 718.), (430, 388.)] {
        let cases: Vec<Sample> = serde_json::from_str(include_str!("compact_qa.json")).unwrap();
        assert_eq!(cases.len(), 17);
        for (index, case) in cases.into_iter().enumerate() {
            let name = format!("{viewport}-{:02}", index + 1);
            let width = match (viewport, case.title.as_str()) {
                (800, "Side chat disconnected") => 358.,
                (_, "Side chat disconnected") => 380.,
                _ => width,
            };
            let window = cx
                .open_window(
                    gpui::size(gpui::px(width + 16.), gpui::px(200.)),
                    |window, cx| {
                        window.set_rem_size(gpui::px(16.));
                        let sample = cx.new(|_| case);
                        cx.new(|cx| {
                            gpui_component::Root::new(sample, window, cx)
                                .bordered(false)
                                .bg(c::BG())
                        })
                    },
                )
                .unwrap();
            capture(&mut cx, window.into(), &name);
        }
    }
    for provider in [codex::Provider::Codex, codex::Provider::Claude] {
        for width in [800., 430.] {
            for kind in [
                "error",
                "approval",
                "question",
                "disconnected",
                "oversize",
                "transfer",
                "attachment",
                "preparing",
                "tools",
                "two",
                "limit",
                "review",
                "review-expanded",
            ] {
                let mut state = snapshot();
                state.saved.provider = provider;
                state.saved.draft =
                    "Review this plan against our conversation. What would you change?".into();
                if matches!(kind, "tools" | "two") {
                    state.saved.items=vec![json!({"id":"drive","type":"providerNotice","title":"MCP server Drive is unavailable","severity":"warning","text":"Authenticate this MCP server"})].into();
                }
                match kind {
                    "review" | "review-expanded" => {
                        state.status = Status::Done;
                        state.saved.items = vec![
                            json!({"id":"result","type":"agentMessage","text":"Review complete."}),
                        ]
                        .into();
                        state.saved.work_periods = vec![codex::WorkPeriod {
                            start_item: 0,
                            end_item: Some(1),
                            duration_ms: Some(1),
                            subagents: Vec::new(),
                        }];
                        state.saved.session_review = codex::SessionReview {
                            summary: "Fixed the stale build ID that hid the worktree picker. Reinstalled Grove and verified the native picker after an isolated server upgrade. Restart and update to activate the fix.".into(),
                            sequence: 7,
                            last_completed_period: Some(0),
                            pending: Some(codex::ReviewCompletion { id: 7, period: 0 }),
                            ..Default::default()
                        };
                    }
                    "limit" => {
                        state.status = Status::Failed;
                        let body = "Account limit reached".to_string();
                        state.error = Some(body.clone());
                        state.notice = Some(codex::SessionNotice {
                            kind: codex::SessionNoticeKind::UsageLimit,
                            provider: provider.label(),
                            body,
                            reset_at: Some(
                                std::time::SystemTime::now()
                                    .duration_since(std::time::UNIX_EPOCH)
                                    .unwrap()
                                    .as_secs() as i64
                                    + 1200,
                            ),
                            usage_url: Some("https://example.invalid/usage"),
                        });
                    }
                    "attachment" | "two" | "oversize" => {
                        state.saved.draft_images = vec![format!(
                            "data:image/png;base64,{}",
                            STANDARD.encode(test_image(image::ImageFormat::Png))
                        )]
                        .into();
                    }
                    "approval" => {
                        state.status = Status::Waiting;
                        state.approvals.push(json!({"id":"command","method":"item/commandExecution/requestApproval","params":{"command":"git status --short","cwd":"/unused","reason":"Inspect the working tree."}}));
                    }
                    "question" => {
                        state.status = Status::Waiting;
                        state.questions.push(export_question());
                    }
                    "transfer" => {
                        state.saved.items = vec![json!({"id":"earlier","type":"agentMessage","text":"The review is ready."})].into();
                    }
                    "error" => {
                        state.error =
                            Some("The selected model is unavailable for this account.".into());
                    }
                    "disconnected" => state.status = Status::Disconnected,
                    _ => {}
                }
                let (handle, _actions) = Handle::channel();
                let (_updates, receive) = mpsc::channel();
                let connection = Connection {
                    handle,
                    updates: receive.into(),
                };
                let window = cx
                    .open_window(gpui::size(gpui::px(width), gpui::px(550.)), |window, cx| {
                        window.set_rem_size(gpui::px(16.));
                        let session =
                            cx.new(|cx| CodexSession::from_connection(state, connection, cx));
                        let chat = cx.new(|cx| {
                            let mut view = CodexView::new(session, window, cx);
                            if kind == "review-expanded" {
                                view.expanded.insert("session-review-disclosure".into());
                            }
                            if matches!(kind, "attachment" | "two") {
                                view.remote_destination = Some("previous computer".into());
                            }
                            if kind == "preparing" {
                                view.pending_image_pastes = 1;
                            }
                            if kind == "oversize" {
                                let draft = view.remote_draft(cx).unwrap();
                                view.transfer_rejected("Attachments too large", &draft, None, cx);
                            }
                            if kind == "transfer" {
                                view.remote_failure = Some(
                                    "Studio Mac disconnected before confirming receipt. Check the conversation before resending.".into(),
                                );
                            }
                            view
                        });
                        cx.new(|cx| {
                            gpui_component::Root::new(chat, window, cx)
                                .bordered(false)
                                .bg(c::BG())
                        })
                    })
                    .unwrap();
                capture(
                    &mut cx,
                    window.into(),
                    &format!("chat-{provider:?}-{width}-{kind}"),
                );
            }
        }
    }
    cx.update(|cx| {
        grove_core::theme::set(previous);
        c::sync_component_theme(cx);
    });
}
