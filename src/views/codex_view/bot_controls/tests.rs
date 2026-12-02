//! Native interaction coverage for the independent bot conversation.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::super::tests::{draw, fixture};
use super::*;

fn click(cx: &mut gpui::VisualTestContext, selector: &'static str) {
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear();
    });
    let bounds = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing {selector}"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::default());
    draw(cx);
}

#[gpui::test]
fn codex_and_claude_bot_completions_leave_the_review_pane_out_of_chat(
    cx: &mut gpui::TestAppContext,
) {
    for provider in [codex::Provider::Codex, codex::Provider::Claude] {
        let (view, cx, _, _updates) = fixture(cx);
        view.update(cx, |view, cx| {
            view.tasks_expanded = true;
            view.session.update(cx, |session, cx| {
                session.bot =
                    Some(grove_core::bots::Job::from_brief("News", "Report news", "").unwrap());
                let state = &mut session.state;
                state.saved.provider = provider;
                state.saved.items = vec![serde_json::json!({
                    "type":"agentMessage", "id":"result", "phase":"final_answer", "text":"Sunrise."
                })]
                .into();
                state.saved.work_periods = vec![codex::WorkPeriod {
                    start_item: 0,
                    end_item: Some(1),
                    duration_ms: Some(1),
                    subagents: vec![],
                }];
                state.saved.session_review.pending =
                    Some(codex::ReviewCompletion { id: 7, period: 0 });
                state.status = codex::Status::Done;
                cx.notify();
            });
            cx.notify();
        });
        draw(cx);
        assert!(cx.debug_bounds("session-review").is_none(), "{provider:?}");
        assert!(
            cx.debug_bounds("session-mark-reviewed").is_none(),
            "{provider:?}"
        );
        assert!(cx.debug_bounds("bot-memory").is_some(), "{provider:?}");
        assert!(cx.debug_bounds("codex-composer").is_some(), "{provider:?}");
        view.read_with(cx, |view, cx| {
            assert_eq!(view.session.read(cx).state.review_completion(), Some(7));
            assert!(
                view.tasks_expanded,
                "{provider:?}: a hidden review must not collapse Tasks"
            );
        });
    }
}

#[gpui::test]
fn bot_chat_reads_historical_sources_and_saves_profile_without_losing_draft(
    cx: &mut gpui::TestAppContext,
) {
    for provider in [codex::Provider::Codex, codex::Provider::Claude] {
        let (view, cx, actions, _updates) = fixture(cx);
        let key = grove_core::identity::random_id().unwrap();
        let path = grove_core::bots::job_path(&key).unwrap();
        let job =
            grove_core::bots::Job::from_brief("Local news", "Report local arts news", "News wires")
                .unwrap();
        job.save(&path).unwrap();
        let response = |id: &str, content: &str| {
            let output = serde_json::json!({
                "attachments": [{
                    "kind": "evidence",
                    "title": "Bulletin",
                    "content": content,
                    "source": "https://example.com/bulletin"
                }]
            });
            serde_json::json!({
                "id": id,
                "type": "agentMessage",
                "phase": "final_answer",
                "text": format!("Bulletin available.\n```grove-bot-output\n{output}\n```"),
                "groveReceivedAt": 1720000000000u64
            })
        };
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.session.update(cx, |session, cx| {
                    session.state.saved.key = key;
                    session.state.saved.provider = provider;
                    session.state.saved.project.clear();
                    session.bot = Some(job);
                    session.state.saved.items = vec![
                        response("earlier", "Earlier version."),
                        response("later", "New version."),
                    ]
                    .into();
                    cx.notify();
                });
                view.input.update(cx, |input, cx| {
                    input.set_value("I am still writing", window, cx);
                });
            });
        });
        draw(cx);
        click(cx, "bot-output-0-0");
        cx.update(|_, cx| {
            let view = view.read(cx);
            assert!(!view.bot_chat_visible());
            assert_eq!(
                view.bot_output.as_ref().unwrap().attachment.content,
                "Earlier version."
            );
            assert_eq!(
                view.bot_output.as_ref().unwrap().received,
                Some(1720000000000)
            );
        });
        click(cx, "bot-output-copy");
        assert_eq!(
            cx.update(|_, cx| cx.read_from_clipboard().and_then(|clip| clip.text()))
                .as_deref(),
            Some("Earlier version.")
        );
        cx.simulate_keystrokes("escape");
        draw(cx);
        cx.update(|_, cx| {
            assert!(view.read(cx).bot_chat_visible());
            assert_eq!(
                view.read(cx).input.read(cx).value().as_ref(),
                "I am still writing"
            );
        });
        click(cx, "bot-output-0-0");
        click(cx, "open-bot-source");
        assert_eq!(
            cx.opened_url().as_deref(),
            Some("https://example.com/bulletin")
        );
        click(cx, "bot-back-to-chat");
        click(cx, "bot-output-0-0");
        click(cx, "bot-profile");
        click(cx, "bot-profile-back");
        cx.update(|_, cx| assert!(view.read(cx).bot_chat_visible()));
        click(cx, "bot-profile");
        let session = cx.update(|_, cx| view.read(cx).session.clone());
        cx.update(|_, cx| {
            session.update(cx, |s, cx| {
                s.state.status = codex::Status::Disconnected;
                s.bot_status = "Available in chat".into();
                cx.notify();
            })
        });
        click(cx, "bot-reconnect");
        assert!(actions
            .try_iter()
            .any(|action| matches!(action, Action::Reconnect)));
        cx.update(|_, cx| {
            session.update(cx, |s, cx| {
                s.state.status = codex::Status::Idle;
                cx.notify();
            })
        });
        cx.simulate_keystrokes("escape");
        draw(cx);
        cx.update(|_, cx| assert!(view.read(cx).bot_chat_visible()));
        click(cx, "bot-profile");
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                assert!(!view.bot_chat_visible());
                let profile = view.bot_profile.as_ref().unwrap();
                profile
                    .instructions
                    .update(cx, |i, cx| i.set_value("  ", window, cx));
                profile
                    .memory
                    .update(cx, |i, cx| i.set_value("Include exhibitions", window, cx));
            })
        });
        click(cx, "bot-profile-save");
        assert_eq!(grove_core::bots::Job::load(&path).unwrap().memory, "");
        cx.update(|window, cx| {
            view.read(cx)
                .bot_profile
                .as_ref()
                .unwrap()
                .instructions
                .clone()
                .update(cx, |i, cx| i.set_value("Cover exhibitions", window, cx));
        });
        let mut background = grove_core::bots::Job::load(&path).unwrap();
        background.sources = "New source saved by another window".into();
        background.save(&path).unwrap();
        click(cx, "bot-profile-save");
        assert_eq!(
            grove_core::bots::Job::load(&path).unwrap().sources,
            "New source saved by another window",
        );
        assert_eq!(
            grove_core::bots::Job::load(&path).unwrap().instructions,
            "Cover exhibitions"
        );
        assert_eq!(
            grove_core::bots::Job::load(&path).unwrap().memory,
            "Include exhibitions"
        );
        click(cx, "bot-memory");
        let ask = actions
            .try_iter()
            .find_map(|a| {
                if let Action::ActivityPrompt { text, .. } = a {
                    Some(text)
                } else {
                    None
                }
            })
            .unwrap();
        assert!(
            ask.contains("What do you remember?")
                && ask.contains("Include exhibitions")
                && ask.contains("Cover exhibitions")
        );
        cx.update(|_, cx| {
            let view = view.read(cx);
            assert!(view.bot_chat_visible());
            assert_eq!(view.input.read(cx).value().as_ref(), "I am still writing");
        });
    }
}

#[gpui::test]
fn quiet_bot_run_leaves_no_transcript_rows(cx: &mut gpui::TestAppContext) {
    let (view, cx, _, _) = fixture(cx);
    let file = tempfile::tempdir().unwrap();
    let config = serde_json::json!({
        "name": "Check",
        "instructions": "Report changes",
        "required_tools": [],
        "triggers": [{"kind": "interval", "seconds": 10}],
        "stop_after_success": false
    });
    let mut job = grove_core::bots::creation::from_reply(&config.to_string(), 0).unwrap();
    job.observe(file.path(), 10);
    let id = job.claim(&file.path().join("job"), 10).unwrap().unwrap();
    let prompt = job.runs[id].prompt.clone();
    let items = vec![
        serde_json::json!({
            "id": "home", "type": "agentMessage", "phase": "final_answer",
            "text": "I will report changes."
        }),
        serde_json::json!({
            "id": "check", "type": "userMessage", "content": [{"type": "text", "text": prompt}]
        }),
        serde_json::json!({
            "id": "quiet", "type": "agentMessage", "phase": "final_answer", "text": "GROVE_BOT_QUIET\n<grove-review-summary>Quiet</grove-review-summary>"
        }),
    ];
    cx.update(|_, cx| {
        let session = view.read(cx).session.clone();
        session.update(cx, |session, cx| {
            session.bot = Some(job);
            session.state.saved.items = items.into();
            session.state.status = codex::Status::Done;
            cx.notify();
        });
    });
    draw(cx);
    assert!(cx.debug_bounds("codex-message-anchor-0").is_some());
    assert!(cx.debug_bounds("codex-message-anchor-1").is_none());
    assert!(cx.debug_bounds("codex-message-anchor-2").is_none());
}

#[gpui::test]
fn new_bot_emits_setup_and_keeps_session_draft_for_both_providers(cx: &mut gpui::TestAppContext) {
    let (view, cx, actions, _) = fixture(cx);
    let requests = std::rc::Rc::new(std::cell::Cell::new(0));
    let counter = requests.clone();
    let _watch = cx.update(|_, cx| {
        cx.subscribe(&view, move |_, event, _| {
            if matches!(event, CodexViewEvent::NewBot(_)) {
                counter.set(counter.get() + 1)
            }
        })
    });
    for provider in [codex::Provider::Codex, codex::Provider::Claude] {
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.session
                    .update(cx, |s, _| s.state.saved.provider = provider);
                view.input.update(cx, |i, cx| {
                    i.set_value("/new-bot Edit my campaign", window, cx)
                });
                view.submit(window, cx);
                assert_eq!(
                    view.input.read(cx).value().as_ref(),
                    "/new-bot Edit my campaign"
                );
            })
        });
        draw(cx);
    }
    assert_eq!(requests.get(), 2);
    assert!(!actions
        .try_iter()
        .any(|a| matches!(a, Action::Submit { .. })));
}
