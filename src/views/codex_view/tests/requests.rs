use super::*;

pub(super) fn open_compact_request(selector: &'static str, cx: &mut gpui::VisualTestContext) {
    let action = cx
        .debug_bounds(selector)
        .unwrap_or_else(|| panic!("missing {selector}"));
    let controls = cx.debug_bounds("agent-controls").unwrap();
    let composer = cx.debug_bounds("codex-composer").unwrap();
    assert!(
        controls.contains(&action.center()) && action.bottom() <= composer.top(),
        "{selector} {action:?} should be in {controls:?} above {composer:?}"
    );
    cx.simulate_click(action.center(), gpui::Modifiers::default());
    draw(cx);
}

#[gpui::test]
fn plan_approval_receipt_discloses_payload_and_opens_exact_revision(cx: &mut gpui::TestAppContext) {
    let (view, cx, _, _) = fixture(cx);
    for provider in [codex::Provider::Codex, codex::Provider::Claude] {
        cx.update(|_, cx| {
            cx.set_reduce_motion(true);
            view.update(cx, |view, cx| {
                view.expanded.clear();
                view.session.update(cx, |session, cx| {
                    let mut state = approval_receipt_snapshot(provider);
                    grove_core::rich_plan::publish_missing(&mut state.saved);
                    session.state = state.into();
                    cx.notify();
                });
            });
        });
        draw(cx);
        assert!(cx.debug_bounds("plan-approval-receipt-0").is_some());
        assert!(cx.debug_bounds("plan-approval-details-0").is_none());
        assert!(cx.debug_bounds("codex-message-body-0").is_none());
        let payload = view.read_with(cx, |view, cx| {
            codex::item_text(&view.session.read(cx).state.saved.items[0])
        });
        let row = cx.debug_bounds("codex-message-row-0").unwrap();
        cx.simulate_mouse_move(row.center(), None, gpui::Modifiers::default());
        draw(cx);
        let copy = cx.debug_bounds("codex-copy").unwrap();
        cx.simulate_click(copy.center(), gpui::Modifiers::default());
        assert_eq!(
            cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text())),
            Some(payload)
        );
        let toggle = cx.debug_bounds("plan-approval-more-0").unwrap();
        cx.simulate_click(toggle.center(), gpui::Modifiers::default());
        draw(cx);
        cx.simulate_keystrokes("down enter");
        draw(cx);
        assert!(cx.debug_bounds("plan-approval-details-0").is_some());
        let toggle = cx.debug_bounds("plan-approval-more-0").unwrap();
        cx.simulate_click(toggle.center(), gpui::Modifiers::default());
        draw(cx);
        cx.simulate_keystrokes("down enter");
        draw(cx);
        assert!(cx.debug_bounds("plan-approval-details-0").is_none());
        let open = cx.debug_bounds("plan-approval-open-0").unwrap();
        cx.simulate_click(open.center(), gpui::Modifiers::default());
        draw(cx);
        assert!(cx
            .update(|window, cx| crate::views::inline_html::render_expanded(window, cx).is_some()));
        cx.update(|window, cx| {
            crate::views::inline_html::dismiss_expanded(window, cx);
        });
    }
}

#[gpui::test]
fn remote_plan_approval_receipt_uses_host_provenance_without_local_plan_state(
    cx: &mut gpui::TestAppContext,
) {
    for provider in [codex::Provider::Codex, codex::Provider::Claude] {
        let (view, cx, _actions, _updates) = fixture(cx);
        let host = approval_receipt_snapshot(provider);
        let data = crate::remote::ConversationState::capture(&host, crate::remote::Access::View);
        let mut client = snapshot();
        data.apply(&mut client, None);
        assert!(client.saved.rich_plans.revisions.is_empty());
        cx.update(|_, cx| {
            cx.set_reduce_motion(true);
            view.update(cx, |view, cx| {
                view.remote_target = Some(crate::remote::Target::default());
                view.session.update(cx, |session, cx| {
                    session.state = client.into();
                    cx.notify();
                });
            });
        });
        draw(cx);
        assert!(cx.debug_bounds("plan-approval-receipt-0").is_some());
        assert!(cx.debug_bounds("codex-message-body-0").is_none());
        assert!(cx.debug_bounds("plan-approval-open-0").is_none());
        assert!(cx.debug_bounds("codex-edit-message-0").is_none());
        let row = cx.debug_bounds("codex-message-row-0").unwrap();
        cx.simulate_mouse_move(row.center(), None, gpui::Modifiers::default());
        draw(cx);
        let more = cx.debug_bounds("plan-approval-more-0").unwrap();
        cx.simulate_click(more.center(), gpui::Modifiers::default());
        draw(cx);
        cx.simulate_keystrokes("down enter");
        draw(cx);
        assert!(cx.debug_bounds("plan-approval-details-0").is_some());
    }
}

#[gpui::test]
fn question_grid_reflows_and_preserves_selection_and_context(cx: &mut gpui::TestAppContext) {
    for provider in [codex::Provider::Codex, codex::Provider::Claude] {
        let (view, cx, _, _) = fixture(cx);
        cx.simulate_resize(gpui::size(gpui::px(940.), gpui::px(1080.)));
        let mut request = export_question();
        let q = &mut request.questions[0];
        q.options[0].label.push_str(" (Recommended)");
        q.options[0].description = "Easy to share".to_owned();
        q.description = Some("Keep the original data available. ".repeat(15));
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                view.session.update(cx, |session, cx| {
                    session.state.saved.provider = provider;
                    session.state.status = Status::Waiting;
                    session.state.questions.push(request.clone());
                    cx.notify();
                });
            });
        });
        draw(cx);
        draw(cx);
        open_compact_request("question-disclosure-0", cx);
        let key = view.read_with(cx, |view, cx| {
            question_key(&view.session.read(cx).state, &request)
        });
        assert!(
            view.read_with(cx, |v, _| v.question_drafts[&key].questions[0]
                .selected
                .is_empty())
        );
        let first = cx.debug_bounds("question-option-0-0-0").unwrap();
        let second = cx.debug_bounds("question-option-0-0-1").unwrap();
        assert!(
            first.right() < second.left() && first.top() == second.top(),
            "{first:?} {second:?}"
        );
        cx.simulate_click(first.center(), gpui::Modifiers::default());
        draw(cx);
        let context = cx.debug_bounds("question-context-0").unwrap();
        cx.simulate_click(context.center(), gpui::Modifiers::default());
        draw(cx);
        cx.simulate_resize(gpui::size(gpui::px(415.), gpui::px(1060.)));
        draw(cx);
        draw(cx);
        let first = cx.debug_bounds("question-option-0-0-0").unwrap();
        let second = cx.debug_bounds("question-option-0-0-1").unwrap();
        assert!(
            first.bottom() < second.top() && first.left() == second.left(),
            "{first:?} {second:?}"
        );
        view.read_with(cx, |view, _| {
            let draft = &view.question_drafts[&key].questions[0];
            assert!(draft.context_expanded);
            assert!(draft.selected.contains(&0));
        });
    }
}

#[gpui::test]
fn question_more_moves_the_answer_list_without_moving_the_footer(cx: &mut gpui::TestAppContext) {
    let (view, cx, _, _) = fixture(cx);
    cx.simulate_resize(gpui::size(gpui::px(415.), gpui::px(1080.)));
    let mut request = export_question();
    let q = &mut request.questions[0];
    q.options = (0..20)
        .map(|i| codex::QuestionOption {
            label: format!("Option {i}"),
            description: "Read the details first.".into(),
            preview: None,
        })
        .collect();
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.session.update(cx, |session, cx| {
                session.state.status = Status::Waiting;
                session.state.questions.push(request);
                cx.notify();
            });
        });
    });
    draw(cx);
    draw(cx);
    open_compact_request("question-disclosure-0", cx);
    let more = cx.debug_bounds("question-more-0").unwrap();
    let footer = cx.debug_bounds("questions-submit-0").unwrap();
    cx.simulate_click(more.center(), gpui::Modifiers::default());
    draw(cx);
    assert_eq!(footer, cx.debug_bounds("questions-submit-0").unwrap());
    assert!(view.read_with(cx, |v, _| v
        .question_drafts
        .values()
        .next()
        .unwrap()
        .body_scroll
        .offset()
        .y
        < gpui::Pixels::ZERO));
}

#[gpui::test]
fn extended_number_and_text_questions_render_defaults_validate_and_cancel(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx, actions, _) = fixture(cx);
    let mut request = codex::QuestionRequest::from_codex(
        json!("extended"),
        &json!({"questions":[
            {"id":"count","question":"How many slides?"},
            {"id":"title","question":"What title?"}
        ]}),
    )
    .unwrap();
    // Core tests cover the Claude wire decoder; this exercises its typed view contract.
    request.title = Some("Before building".into());
    request.questions[0].kind = codex::QuestionKind::Number(codex::QuestionNumber {
        min: 1.,
        max: 20.,
        step: Some(1.),
        default_value: Some(8.),
        unit: Some("slides".into()),
    });
    request.questions[0].description = Some("For the briefing.".into());
    request.questions[1].placeholder = Some("e.g. Quarterly briefing".into());
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.session.update(cx, |session, cx| {
                session.state.saved.provider = codex::Provider::Claude;
                session.state.status = Status::Waiting;
                session.state.questions.push(request.clone());
                cx.notify();
            });
        });
    });
    draw(cx);
    open_compact_request("question-disclosure-0", cx);
    assert!(cx.debug_bounds("question-input-0-0").is_some());
    assert!(cx.debug_bounds("question-input-0-1").is_none());
    for (action, value) in [
        ("question-increase-0-0", "9"),
        ("question-decrease-0-0", "8"),
    ] {
        let control = cx.debug_bounds(action).unwrap();
        cx.simulate_click(control.center(), gpui::Modifiers::default());
        draw(cx);
        view.read_with(cx, |view, cx| {
            let key = question_key(&view.session.read(cx).state, &request);
            assert_eq!(
                view.question_drafts[&key].questions[0]
                    .input
                    .read(cx)
                    .value()
                    .as_ref(),
                value
            );
        });
    }
    let next = cx.debug_bounds("questions-forward-0").unwrap();
    cx.simulate_click(next.center(), gpui::Modifiers::default());
    draw(cx);
    assert!(cx.debug_bounds("question-input-0-1").is_some());
    assert!(cx.debug_bounds("question-input-0-0").is_none());
    let key = view.read_with(cx, |view, cx| {
        question_key(&view.session.read(cx).state, &request)
    });
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            assert_eq!(
                view.question_drafts[&key].questions[0]
                    .input
                    .read(cx)
                    .value()
                    .as_ref(),
                "8"
            );
            let title = view.question_drafts[&key].questions[1].input.clone();
            title.update(cx, |input, cx| {
                input.set_value("Quarterly briefing", window, cx);
            });
            let number = view.question_drafts[&key].questions[0].input.clone();
            number.update(cx, |input, cx| input.set_value("21", window, cx));
            view.answer_questions(&key, json!("extended"), false, cx);
        });
    });
    draw(cx);
    let epoch = view.read_with(cx, |view, cx| view.session.read(cx).state.interaction_epoch);
    assert!(actions_at_epoch(&actions, epoch)
        .into_iter()
        .all(|action| !matches!(action, Action::AnswerQuestions(_, _))));
    let previous = cx.debug_bounds("questions-previous-0").unwrap();
    cx.simulate_click(previous.center(), gpui::Modifiers::default());
    draw(cx);
    assert!(cx.debug_bounds("questions-validation-0").is_some());
    cx.update(|window, cx| {
        view.update(cx, |view, _| {
            assert!(view.question_drafts[&key].row_focus[0].is_focused(window));
        });
    });
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let input = view.question_drafts[&key].questions[0].input.clone();
            input.update(cx, |input, cx| input.set_value("12", window, cx));
        });
    });
    draw(cx);
    assert!(cx.debug_bounds("questions-validation-0").is_none());
    let next = cx.debug_bounds("questions-forward-0").unwrap();
    cx.simulate_click(next.center(), gpui::Modifiers::default());
    draw(cx);
    let submit = cx.debug_bounds("questions-submit-0").unwrap();
    cx.simulate_click(submit.center(), gpui::Modifiers::default());
    draw(cx);
    assert!(actions_at_epoch(&actions, epoch)
        .into_iter()
        .all(|action| !matches!(action, Action::AnswerQuestions(_, _))));
    let submit = cx.debug_bounds("questions-submit-0").unwrap();
    cx.simulate_click(submit.center(), gpui::Modifiers::default());
    draw(cx);
    assert!(actions_at_epoch(&actions, epoch)
            .into_iter()
            .any(|action| matches!(action, Action::AnswerQuestions(_, Some(answers)) if answers["count"] == vec!["12"] && answers["title"] == vec!["Quarterly briefing"])));
    // A provider error permits cancelling the same live request without losing the answers.
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.session.update(cx, |session, cx| {
                session.state.error = Some("Retry input".into());
                cx.notify();
            });
        });
    });
    draw(cx);
    let cancel = cx.debug_bounds("questions-cancel-0").unwrap();
    cx.simulate_click(cancel.center(), gpui::Modifiers::default());
    draw(cx);
    assert!(actions_at_epoch(&actions, epoch)
        .into_iter()
        .any(|action| matches!(action, Action::AnswerQuestions(_, None))));
}

#[gpui::test]
fn codex_and_claude_question_receipts_contain_wrapped_answers(cx: &mut gpui::TestAppContext) {
    let (view, cx, _, _) = fixture(cx);
    let previous_rem = cx.update(|_, cx| gpui_component::Theme::global(cx).font_size);
    for provider in [codex::Provider::Codex, codex::Provider::Claude] {
        for (width, rem) in [(1024.0, 16.0), (520.0, 16.0), (520.0, 24.0)] {
            cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(1000.0)));
            cx.update(|window, cx| {
                gpui_component::Theme::global_mut(cx).font_size = gpui::px(rem);
                window.set_rem_size(gpui::px(rem));
                view.update(cx, |view, cx| {
                    view.session.update(cx, |session, _| {
                        session.state.saved.provider = provider;
                    });
                    view.question_receipts = vec![wrapped_question_receipt(cx)];
                    cx.notify();
                });
            });
            draw(cx);
            cx.update(|window, _| assert_eq!(window.rem_size(), gpui::px(rem)));
            let collapsed = cx.debug_bounds("question-receipt-0").unwrap();
            assert!(cx.debug_bounds("question-receipt-summary-0").is_some());
            assert!(cx.debug_bounds("question-receipt-0-question-0").is_none());
            let toggle = cx.debug_bounds("question-receipt-toggle-0").unwrap();
            cx.simulate_click(toggle.center(), gpui::Modifiers::default());
            draw(cx);
            let receipt = cx.debug_bounds("question-receipt-0").unwrap();
            assert!(receipt.size.height > collapsed.size.height);
            let mut previous_bottom = receipt.top();
            for (question, answer) in [
                (
                    "question-receipt-0-question-0",
                    "question-receipt-0-answer-0",
                ),
                (
                    "question-receipt-0-question-1",
                    "question-receipt-0-answer-1",
                ),
                (
                    "question-receipt-0-question-2",
                    "question-receipt-0-answer-2",
                ),
                (
                    "question-receipt-0-question-3",
                    "question-receipt-0-answer-3",
                ),
                (
                    "question-receipt-0-question-4",
                    "question-receipt-0-answer-4",
                ),
            ] {
                let question = cx.debug_bounds(question).unwrap();
                let answer = cx.debug_bounds(answer).unwrap();
                assert!(
                    question.top() >= previous_bottom,
                    "question must follow preceding content"
                );
                assert!(
                    answer.top() >= question.bottom(),
                    "answer must follow its wrapped question"
                );
                previous_bottom = answer.bottom();
            }
            let bottom_padding = gpui::px(SPACE_2XL * rem / 16.0);
            assert!(
                previous_bottom + bottom_padding <= receipt.bottom(),
                "{provider:?} width={width} rem={rem}: final answer bottom {previous_bottom:?} must stay within receipt {receipt:?} with bottom padding"
            );
            cx.update(|window, cx| {
                let focus = view.read(cx).question_receipts[0].details_focus.clone();
                focus.focus(window, cx);
            });
            cx.simulate_keystrokes("space");
            draw(cx);
            assert!(cx.debug_bounds("question-receipt-0-question-0").is_none());
            assert!(cx.debug_bounds("question-receipt-summary-0").is_some());
        }
    }
    cx.update(|_, cx| gpui_component::Theme::global_mut(cx).font_size = previous_rem);
}

#[gpui::test]
fn pending_questions_stay_pinned_through_streaming_scrolling_and_collapse(
    cx: &mut gpui::TestAppContext,
) {
    for provider in [codex::Provider::Codex, codex::Provider::Claude] {
        let (view, cx, actions, _) = fixture(cx);
        cx.simulate_resize(gpui::size(gpui::px(740.), gpui::px(780.)));
        let request = export_question();
        cx.update(|window, cx| {
            cx.set_reduce_motion(true);
            view.update(cx, |view, cx| {
                view.input
                    .update(cx, |input, cx| input.set_value("Keep my draft", window, cx));
                view.input.focus_handle(cx).focus(window, cx);
                view.session.update(cx, |session, cx| {
                    session.state.saved.provider = provider;
                    session.state.questions.push(request.clone());
                    cx.notify();
                });
            });
        });
        draw(cx);
        draw(cx);
        cx.update(|window, cx| assert!(view.read(cx).input.focus_handle(cx).is_focused(window)));
        let click = |selector: &'static str, cx: &mut gpui::VisualTestContext| {
            let bounds = cx.debug_bounds(selector).unwrap();
            cx.simulate_click(bounds.center(), gpui::Modifiers::default());
            draw(cx);
        };
        assert!(cx.debug_bounds("question-row-0-0").is_none());
        open_compact_request("question-disclosure-0", cx);
        click("question-option-0-0-1", cx);
        let panel = cx.debug_bounds("agent-questions").unwrap();
        let composer = cx.debug_bounds("codex-composer").unwrap();
        assert_eq!(panel.bottom(), composer.top());
        assert_eq!(
            (panel.left(), panel.right()),
            (composer.left(), composer.right())
        );
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                view.session.update(cx, |session, cx| {
                    for i in 0..24 {
                        session.state.saved.items.push(json!({
                            "type":"agentMessage", "id":format!("update-{i}"),
                            "phase":"final_answer", "groveCompleted":true,
                            "text":format!("Checked export filter {i}.\n\nThe filtered results match the download.")
                        }));
                    }
                    cx.notify();
                });
                cx.notify();
            });
        });
        for _ in 0..4 {
            cx.executor()
                .advance_clock(std::time::Duration::from_millis(16));
            cx.update(gpui::Window::simulate_next_frame);
            draw(cx);
        }
        let scroll = |dy: f32, cx: &mut gpui::VisualTestContext| {
            let position = cx.debug_bounds("codex-messages").unwrap().center();
            cx.simulate_event(gpui::ScrollEvent {
                position,
                delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(dy))),
                modifiers: gpui::Modifiers::default(),
                touch_phase: gpui::TouchPhase::Moved,
                source: gpui::ScrollSource::Pointer,
            });
            draw(cx);
        };
        scroll(-10000., cx);
        assert_eq!(cx.debug_bounds("agent-questions").unwrap(), panel);
        assert_eq!(cx.debug_bounds("codex-composer").unwrap(), composer);
        view.read_with(cx, |view, _| {
            assert!(
                view.scroll.offset().y < -panel.size.height,
                "{provider:?} offset {:?} extent {:?} panel {:?}",
                view.scroll.offset(),
                view.scroll.max_offset(),
                panel
            );
        });
        click("question-disclosure-0", cx);
        assert!(cx.debug_bounds("question-row-0-0").is_none());
        let folded = cx.debug_bounds("agent-questions").unwrap();
        assert!(folded.size.height < panel.size.height);
        assert_eq!(folded.bottom() + gpui::px(SPACE_LG), composer.top());
        cx.simulate_keystrokes("space");
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: gpui::Keystroke::parse("space").unwrap(),
        });
        draw(cx);
        assert_eq!(cx.debug_bounds("agent-questions").unwrap(), panel);
        click("question-disclosure-0", cx);
        scroll(10000., cx);
        let source = cx.debug_bounds("question-source-0").unwrap();
        assert!(cx
            .debug_bounds("codex-messages")
            .unwrap()
            .contains(&source.center()));
        click("question-source-0", cx);
        assert!(cx.debug_bounds("question-row-0-0").is_some());
        assert_eq!(
            cx.debug_bounds("agent-questions").unwrap().bottom(),
            cx.debug_bounds("codex-composer").unwrap().top()
        );
        view.read_with(cx, |view, cx| {
            let key = question_key(&view.session.read(cx).state, &request);
            assert!(view.question_drafts[&key].questions[0]
                .selected
                .contains(&1));
            assert_eq!(view.input.read(cx).value().as_ref(), "Keep my draft");
        });
        assert!(!actions
            .try_iter()
            .any(|action| matches!(action, Action::Interaction { .. })));
    }
}

fn wrapped_question_request() -> codex::QuestionRequest {
    let prompt = "These repositories are used only by the product question step. ".repeat(5);
    let options = json!([
        {"label":"Use the new clones", "description":"Use the new server and web checkouts for the automation."},
        {"label":"Remove the checkouts", "description":"Answer without reading any repository."}
    ]);
    codex::QuestionRequest::from_codex(
        json!("wrapped"),
        &json!({"questions":[
            {"id":"repos", "question":prompt,"header":"Checkouts","isOther":true,"options":options},
            {"id":"apply", "question":prompt,"header":"Apply","isOther":true,"options":options}
        ]}),
    )
    .unwrap()
}

#[gpui::test]
fn wrapped_question_actions_fit_the_pinned_panel_in_draft_and_review(
    cx: &mut gpui::TestAppContext,
) {
    for provider in [codex::Provider::Codex, codex::Provider::Claude] {
        for width in [1100., 520., 360.] {
            let (view, cx, _, _) = fixture(cx);
            let request = wrapped_question_request();
            cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(670.)));
            cx.update(|_, cx| {
                cx.set_reduce_motion(true);
                view.update(cx, |view, cx| {
                    view.session.update(cx, |session, cx| {
                        session.state.saved.provider = provider;
                        session.state.status = Status::Waiting;
                        session.state.questions.push(request.clone());
                        cx.notify();
                    });
                });
            });
            draw(cx);
            open_compact_request("question-disclosure-0", cx);
            cx.update(|window, cx| {
                view.update(cx, |view, cx| {
                    let key = question_key(&view.session.read(cx).state, &request);
                    for i in 0..2 {
                        view.select_question_choice(&key, i, Some(0), false, window, cx);
                    }
                    view.toggle_question(&key, 1, window, cx);
                    view.scroll.scroll_to_bottom();
                });
            });
            draw(cx);
            for reviewing in [false, true] {
                let card = cx.debug_bounds("agent-questions").unwrap();
                let transcript = cx.debug_bounds("codex-messages").unwrap();
                assert!(card.left() >= transcript.left() && card.right() <= transcript.right());
                let body = cx.debug_bounds("question-body-0").unwrap();
                assert!(
                    body.size.height >= gpui::px(crate::views::tokens::CONTROL_H),
                    "answers must remain reachable: {body:?}"
                );
                let submit = cx.debug_bounds("questions-submit-0").unwrap();
                assert!(body.bottom() <= submit.top());
                let cancel = cx.debug_bounds("questions-cancel-0").unwrap();
                assert!(card.contains(&cancel.center()));
                assert!(
                    cancel.bottom() < submit.top(),
                    "cancel belongs in the header"
                );
                assert!(
                    card.contains(&submit.center()) && submit.bottom() <= card.bottom(),
                    "{provider:?} review={reviewing}: submit {submit:?} exceeds card {card:?}"
                );
                assert!(
                    submit.top() >= transcript.bottom() && card.bottom() <= cx.debug_bounds("codex-composer").unwrap().top(),
                    "{provider:?} review={reviewing}: submit {submit:?} must stay between transcript {transcript:?} and composer"
                );
                assert!(view.read_with(cx, |view, cx| {
                    let key = question_key(&view.session.read(cx).state, &request);
                    view.question_drafts[&key].reviewing == reviewing
                }));
                if !reviewing {
                    cx.simulate_click(submit.center(), gpui::Modifiers::default());
                    draw(cx);
                }
            }
        }
    }
}

#[gpui::test]
fn long_question_actions_and_receipts_stay_above_the_composer(cx: &mut gpui::TestAppContext) {
    for provider in [codex::Provider::Codex, codex::Provider::Claude] {
        let (view, cx, actions, _) = fixture(cx);
        let answer = "A long answer that needs to wrap across several lines.\n".repeat(28);
        let mut request = codex::QuestionRequest::from_codex(
                json!("long-question"),
                &json!({"questions": [
                    {"id":"scope", "question":"What should this change cover?", "isOther": true,
                     "options":[{"label":"Suggested scope", "description":"Include one optional check.\n".repeat(36)}]}
                ]}),
            ).unwrap();
        for i in 1..8 {
            let mut question = request.questions[0].clone();
            question.id = format!("scope-{i}");
            request.questions.push(question);
        }
        cx.simulate_resize(gpui::size(gpui::px(700.), gpui::px(800.)));
        draw(cx);
        cx.update(|_, cx| {
            cx.set_reduce_motion(true);
            view.update(cx, |view, cx| {
                view.session.update(cx, |session, cx| {
                    session.state.saved.provider = provider;
                    session.state.status = Status::Waiting;
                    session.state.questions.push(request.clone());
                    cx.notify();
                });
            });
        });
        draw(cx);
        open_compact_request("question-disclosure-0", cx);
        let key = view.read_with(cx, |view, cx| {
            question_key(&view.session.read(cx).state, &request)
        });
        let prompt = cx.debug_bounds("question-row-0-0").unwrap();
        let footer = cx.debug_bounds("questions-forward-0").unwrap();
        let body = cx.debug_bounds("question-body-0").unwrap();
        cx.simulate_event(gpui::ScrollEvent {
            position: body.center(),
            delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-10000.))),
            modifiers: gpui::Modifiers::default(),
            touch_phase: gpui::TouchPhase::Moved,
            source: gpui::ScrollSource::Pointer,
        });
        draw(cx);
        assert_eq!(cx.debug_bounds("question-row-0-0").unwrap(), prompt);
        assert_eq!(cx.debug_bounds("questions-forward-0").unwrap(), footer);
        assert!(body.contains(&cx.debug_bounds("question-other-0-0").unwrap().center()));
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                for i in 0..request.questions.len() {
                    view.select_question_choice(&key, i, None, false, window, cx);
                    view.question_drafts[&key].questions[i]
                        .input
                        .update(cx, |input, cx| {
                            input.set_value(answer.trim(), window, cx);
                        });
                }
                view.toggle_question(&key, request.questions.len() - 1, window, cx);
                cx.notify();
            });
        });
        draw(cx);
        let assert_above_composer = |selector, cx: &mut gpui::VisualTestContext| {
            let content = cx.debug_bounds(selector).unwrap();
            let transcript = cx.debug_bounds("codex-messages").unwrap();
            let composer = cx.debug_bounds("codex-composer-input").unwrap();
            assert!(
                if selector == "question-receipt-toggle-0" {
                    content.bottom() <= transcript.bottom()
                } else {
                    content.top() >= transcript.bottom() && content.bottom() <= composer.top()
                },
                "{provider:?}: {selector} {content:?} out of place relative to {transcript:?} and {composer:?}"
            );
            content
        };
        let position = cx.debug_bounds("codex-messages").unwrap().center();
        cx.simulate_event(gpui::ScrollEvent {
            position,
            delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-10000.))),
            modifiers: gpui::Modifiers::default(),
            touch_phase: gpui::TouchPhase::Moved,
            source: gpui::ScrollSource::Pointer,
        });
        draw(cx);
        cx.simulate_resize(gpui::size(gpui::px(520.), gpui::px(480.)));
        draw(cx);
        let review = assert_above_composer("questions-submit-0", cx);
        cx.simulate_click(review.center(), gpui::Modifiers::default());
        draw(cx);
        assert!(view.read_with(cx, |view, _| view.question_drafts[&key].reviewing));
        let send = assert_above_composer("questions-submit-0", cx);
        cx.simulate_click(send.center(), gpui::Modifiers::default());
        draw(cx);
        let epoch = view.read_with(cx, |view, cx| view.session.read(cx).state.interaction_epoch);
        assert!(actions_at_epoch(&actions, epoch).iter().any(|action| {
                matches!(action, Action::AnswerQuestions(_, Some(answers)) if answers["scope"] == [answer.trim()])
            }));
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                view.session.update(cx, |session, cx| {
                    let thread_id = session.state.saved.thread_id.clone();
                    let turn_id = session.state.turn_id.clone();
                    session
                        .state
                        .question_answer_acks
                        .push(codex::QuestionAnswerAck {
                            sequence: 1,
                            id: request.id.clone(),
                            thread_id,
                            turn_id,
                        });
                    session.state.questions.clear();
                    cx.notify();
                });
            });
        });
        draw(cx);
        assert_above_composer("question-receipt-toggle-0", cx);
        assert!(cx.debug_bounds("question-receipt-0-answer-7").is_none());
    }
}

#[gpui::test]
fn question_receipts_require_ack_and_redact_secrets(cx: &mut gpui::TestAppContext) {
    let (view, cx, _actions, _updates) = fixture(cx);
    let request = codex::QuestionRequest::from_codex(
        json!("secret-ack"),
        &json!({"questions":[
            {"id":"secret","question":"Enter access token","isSecret":true}
        ]}),
    )
    .unwrap();
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.session.update(cx, |session, cx| {
                session.state.status = Status::Waiting;
                session.state.questions.push(request.clone());
                cx.notify();
            });
        });
    });
    draw(cx);
    let key = view.read_with(cx, |view, cx| {
        question_key(&view.session.read(cx).state, &request)
    });
    let anchor = view.read_with(cx, |view, _| view.question_drafts[&key].anchor);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let input = view.question_drafts[&key].questions[0].input.clone();
            input.update(cx, |input, cx| input.set_value("private-token", window, cx));
            view.toggle_question(&key, 0, window, cx);
            view.toggle_question(&key, 0, window, cx);
            assert_eq!(
                view.question_drafts[&key].questions[0]
                    .input
                    .read(cx)
                    .value()
                    .as_ref(),
                "private-token"
            );
            view.answer_questions(&key, request.id.clone(), false, cx);
            let pending = view.question_drafts[&key].pending_receipt.as_ref().unwrap();
            assert_eq!(pending.answers[0].values, ["Provided securely"]);
            assert!(view.question_receipts.is_empty());
        });
    });
    draw(cx);
    assert!(cx.debug_bounds("question-receipt-0").is_none());
    // Transport failure keeps drafts, enables retry, and never creates a receipt.
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.session.update(cx, |session, cx| {
                session.state.error = Some("Transport failed".into());
                cx.notify();
            });
        });
    });
    draw(cx);
    view.read_with(cx, |view, _| {
        assert!(!view.question_drafts[&key].submitting);
        assert!(view.question_drafts[&key].pending_receipt.is_none());
        assert!(view.question_receipts.is_empty());
    });
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.answer_questions(&key, request.id.clone(), false, cx);
        });
    });
    // A successful acknowledgement and turn transition may arrive in the same snapshot.
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.session.update(cx, |session, cx| {
                let thread_id = session.state.saved.thread_id.clone();
                let turn_id = session.state.turn_id.clone();
                session
                    .state
                    .question_answer_acks
                    .push(codex::QuestionAnswerAck {
                        sequence: 1,
                        id: request.id.clone(),
                        thread_id,
                        turn_id,
                    });
                session.state.questions.clear();
                session.state.turn_id = Some("next-turn".into());
                session
                    .state
                    .saved
                    .items
                    .push(json!({"type":"agentMessage","id":"after-answer","text":"Continuing"}));
                cx.notify();
            });
        });
    });
    draw(cx);
    let receipt = cx.debug_bounds("question-receipt-0").unwrap();
    let continuation = cx.debug_bounds("codex-message-row-0").unwrap();
    assert!(
        receipt.bottom() <= continuation.top(),
        "receipt stays before later agent activity"
    );
    view.read_with(cx, |view, _| {
        assert!(view.question_drafts.is_empty());
        assert_eq!(view.question_receipts.len(), 1);
        assert_eq!(view.question_receipts[0].anchor, anchor);
        assert_eq!(
            view.question_receipts[0].answers[0].values,
            ["Provided securely"]
        );
    });
}

#[gpui::test]
fn question_review_keeps_all_types_and_request_local_edits_for_both_providers(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx, actions, _) = fixture(cx);
    for provider in [codex::Provider::Codex, codex::Provider::Claude] {
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                view.session.update(cx, |session, cx| {
                    session.state = question_review_snapshot(provider).into();
                    let mut second = session.state.questions[0].clone();
                    second.id = json!("independent");
                    session.state.questions.push(second);
                    cx.notify();
                });
                cx.notify();
            });
        });
        draw(cx);
        open_compact_request("question-disclosure-1", cx);
        open_compact_request("question-disclosure-0", cx);
        for index in 0..5 {
            for (row, selector) in [
                "question-row-0-0",
                "question-row-0-1",
                "question-row-0-2",
                "question-row-0-3",
                "question-row-0-4",
            ]
            .into_iter()
            .enumerate()
            {
                assert_eq!(
                    cx.debug_bounds(selector).is_some(),
                    row == index,
                    "{provider:?}: only the active question is visible"
                );
            }
            assert!(cx.debug_bounds("question-row-1-0").is_some());
            if index < 4 {
                let next = cx.debug_bounds("questions-forward-0").unwrap();
                cx.simulate_click(next.center(), gpui::Modifiers::default());
                draw(cx);
            }
        }
        let keys = view.read_with(cx, |view, cx| {
            view.session
                .read(cx)
                .state
                .questions
                .iter()
                .map(|r| question_key(&view.session.read(cx).state, r))
                .collect::<Vec<_>>()
        });
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.select_question_choice(&keys[0], 0, None, false, window, cx);
                assert!(view.question_drafts[&keys[0]].questions[0].custom);
                view.select_question_choice(&keys[0], 0, Some(0), false, window, cx);
                assert!(
                    !view.question_drafts[&keys[0]].questions[0].custom,
                    "suggested answers must disable custom mode"
                );
                for key in &keys {
                    view.question_drafts.get_mut(key).unwrap().reviewing = true;
                }
                let input = view.question_drafts[&keys[0]].questions[2].input.clone();
                input.update(cx, |_, cx| cx.emit(InputEvent::Focus));
            });
        });
        draw(cx);
        assert!(
            view.read_with(cx, |view, _| keys
                .iter()
                .all(|key| view.question_drafts[key].reviewing)),
            "focus alone must not invalidate review"
        );
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                let input = view.question_drafts[&keys[0]].questions[2].input.clone();
                input.update(cx, |input, cx| {
                    input.set_value("A measurable outcome", window, cx);
                    cx.emit(InputEvent::Change);
                });
            });
        });
        draw(cx);
        view.read_with(cx, |view, _| {
            assert!(!view.question_drafts[&keys[0]].reviewing);
            assert!(
                view.question_drafts[&keys[1]].reviewing,
                "another request retains its review"
            );
        });
        assert!(actions.try_iter().all(|a| !matches!(a,Action::Interaction{action,..} if matches!(*action,Action::AnswerQuestions(_, _)))));
    }
}

#[gpui::test]
fn question_pager_preserves_custom_drafts_and_edits_the_selected_review_row(
    cx: &mut gpui::TestAppContext,
) {
    for provider in [codex::Provider::Codex, codex::Provider::Claude] {
        let (view, cx, actions, _) = fixture(cx);
        let request = codex::QuestionRequest::from_codex(json!("placement"), &json!({"questions":[
            {"id":"scope", "question":"What should ship?", "isOther":true, "options":[{"label":"Question UI"}]},
            {"id":"checks", "question":"Which checks should run?", "options":[{"label":"Focused tests"},{"label":"Full suite"}]}
        ]})).unwrap();
        cx.simulate_resize(gpui::size(gpui::px(900.), gpui::px(880.)));
        cx.update(|_, cx| {
            view.update(cx, |view, cx| {
                view.session.update(cx, |session, cx| {
                    session.state.saved.provider = provider;
                    session.state.saved.draft = "Unrelated draft".into();
                    session.state.status = Status::Waiting;
                    session.state.questions.push(request.clone());
                    cx.notify();
                });
            });
        });
        draw(cx);
        open_compact_request("question-disclosure-0", cx);
        let click = |selector: &'static str, cx: &mut gpui::VisualTestContext| {
            let bounds = cx
                .debug_bounds(selector)
                .unwrap_or_else(|| panic!("missing {selector}"));
            cx.simulate_click(bounds.center(), gpui::Modifiers::default());
            draw(cx);
        };
        let key = view.read_with(cx, |view, cx| {
            question_key(&view.session.read(cx).state, &request)
        });
        let cancel = cx.debug_bounds("questions-cancel-0").unwrap();
        let position = cx.debug_bounds("question-position-0").unwrap();
        let option = cx.debug_bounds("question-option-0-0-0").unwrap();
        let custom = cx.debug_bounds("question-other-0-0").unwrap();
        let back = cx.debug_bounds("questions-previous-0").unwrap();
        let next = cx.debug_bounds("questions-forward-0").unwrap();
        assert!(cancel.bottom() <= position.top() && position.bottom() <= option.top());
        assert!(option.bottom() <= custom.top() && custom.bottom() <= back.top());
        assert!(back.right() <= next.left());
        click("questions-previous-0", cx);
        assert!(cx.debug_bounds("question-row-0-0").is_some());

        // Pages can be explored before making a decision; the final action returns to missing input.
        click("questions-forward-0", cx);
        click("question-option-0-1-1", cx);
        click("questions-forward-0", cx);
        assert!(cx.debug_bounds("question-row-0-0").is_some());
        click("question-other-0-0", cx);
        cx.update(|window, cx| {
            view.update(cx, |view, cx| {
                view.question_drafts[&key].questions[0]
                    .input
                    .update(cx, |input, cx| {
                        input.set_value("Ship the labeled pairs", window, cx);
                    });
            });
        });
        draw(cx);
        click("question-other-0-0", cx);
        assert!(cx.debug_bounds("question-input-0-0").is_some());
        assert_eq!(
            cx.debug_bounds("question-input-0-0").unwrap().origin.x,
            cx.debug_bounds("question-other-0-0").unwrap().origin.x,
        );
        // With all answers ready, an ordinary first page still advances to the next page.
        click("questions-forward-0", cx);
        click("questions-previous-0", cx);
        view.read_with(cx, |view, cx| {
            let draft = &view.question_drafts[&key].questions[0];
            assert!(draft.custom);
            assert_eq!(
                draft.input.read(cx).value().as_ref(),
                "Ship the labeled pairs"
            );
        });
        click("questions-forward-0", cx);
        click("questions-submit-0", cx);
        assert!(cx.debug_bounds("questions-edit-0-0").is_some());
        assert!(cx.debug_bounds("questions-edit-0-1").is_some());
        assert!(cx.debug_bounds("questions-previous-0").is_none());
        click("questions-edit-0-0", cx);
        assert!(cx.debug_bounds("question-input-0-0").is_some());
        assert!(cx.debug_bounds("question-row-0-1").is_none());
        click("question-option-0-0-0", cx);
        assert!(cx.debug_bounds("question-input-0-0").is_none());
        click("questions-submit-0", cx);
        let epoch = view.read_with(cx, |view, cx| view.session.read(cx).state.interaction_epoch);
        assert!(actions_at_epoch(&actions, epoch)
            .iter()
            .all(|action| !matches!(action, Action::AnswerQuestions(_, _))));
        click("questions-submit-0", cx);
        let sent = actions_at_epoch(&actions, epoch);
        assert!(sent.iter().any(|action| matches!(action, Action::AnswerQuestions(id, Some(answers))
            if id == &request.id && answers["scope"] == ["Question UI"] && answers["checks"] == ["Full suite"])));
        view.read_with(cx, |view, cx| {
            assert_eq!(view.session.read(cx).state.saved.draft, "Unrelated draft");
        });
    }
}

#[gpui::test]
fn grouped_questions_preserve_drafts_and_submit_all_answers(cx: &mut gpui::TestAppContext) {
    let (view, cx, actions, _) = fixture(cx);
    let request = codex::QuestionRequest::from_codex(json!("ask"), &json!({"questions":[
            {"id":"choice","header":"Layout","question":"Which layout?","isOther":true,"options":[{"label":"Compact"},{"label":"Roomy"}]},
            {"id":"features","header":"Features","question":"Which features?","options":[{"label":"Search"},{"label":"History"}]},
            {"id":"token","header":"Token","question":"Enter token","isSecret":true}
        ]})).unwrap();
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.session.update(cx, |session, cx| {
                session.state.status = Status::Waiting;
                session.state.turn_id = Some("turn-question".into());
                let mut request = request.clone();
                request.questions[1].multiple = true;
                session.state.questions.push(request);
                cx.notify();
            });
        });
    });
    draw(cx);
    open_compact_request("question-disclosure-0", cx);
    cx.simulate_resize(gpui::size(gpui::px(600.0), gpui::px(480.0)));
    draw(cx);
    let composer = cx.debug_bounds("codex-composer").unwrap();
    let messages = cx.debug_bounds("codex-messages").unwrap();
    let questions = cx.debug_bounds("agent-questions").unwrap();
    assert!(
        composer.bottom() <= gpui::px(480.0),
        "composer footer must remain inside a short viewport: {composer:?}"
    );
    assert!(
        messages.size.height > gpui::px(SPACE_20),
        "questions must leave visible transcript space"
    );
    assert!(cx
        .debug_bounds("agent-controls")
        .unwrap()
        .contains(&questions.center()));
    assert!(messages.bottom() <= questions.top());
    assert_eq!(questions.bottom(), composer.top());
    assert!(questions.size.width <= messages.size.width);
    cx.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(800.0)));
    draw(cx);
    assert!(cx.debug_bounds("questions-submit-0").is_none());
    for selector in ["questions-cancel-0", "questions-forward-0"] {
        assert_eq!(
            cx.debug_bounds(selector).unwrap().size.height,
            gpui::px(super::super::question_cards::QUESTION_ACTION_HEIGHT),
            "question header and footer actions use the approved height"
        );
    }
    let key = view.read_with(cx, |view, cx| {
        question_key(&view.session.read(cx).state, &request)
    });
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.question_drafts[&key].questions[0].choice_focus[0].focus(window, cx);
        });
    });
    cx.simulate_keystrokes("space right");
    draw(cx);
    assert!(view.read_with(cx, |view, _| {
        view.question_drafts[&key].questions[0]
            .selected
            .contains(&1)
    }));
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.toggle_question(&key, 1, window, cx);
            view.question_drafts[&key].questions[1].choice_focus[0].focus(window, cx);
        });
    });
    draw(cx);
    cx.simulate_keystrokes("space");
    draw(cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.question_drafts[&key].questions[1].choice_focus[1].focus(window, cx);
        });
    });
    cx.simulate_keystrokes("space");
    draw(cx);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let input = view.question_drafts[&key].questions[2].input.clone();
            input.update(cx, |input, cx| input.set_value(" secret ", window, cx));
            // A streamed item triggers another render while the request stays live.
            view.session.update(cx, |session, cx| {
                session
                    .state
                    .saved
                    .items
                    .push(json!({"type":"reasoning","id":"stream","content":["working"]}));
                cx.notify();
            });
        });
    });
    draw(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.answer_questions(&key, json!("ask"), false, cx);
            view.answer_questions(&key, json!("ask"), false, cx);
        });
    });
    let epoch = view.read_with(cx, |view, cx| view.session.read(cx).state.interaction_epoch);
    let sent: Vec<_> = actions_at_epoch(&actions, epoch)
        .into_iter()
        .filter_map(|action| {
            if let Action::AnswerQuestions(id, Some(answers)) = action {
                Some((id, answers))
            } else {
                None
            }
        })
        .collect();
    assert_eq!(
        sent.len(),
        1,
        "submit is guarded while awaiting provider acknowledgement"
    );
    assert_eq!(sent[0].0, json!("ask"));
    assert_eq!(sent[0].1["choice"], vec!["Roomy"]);
    assert_eq!(sent[0].1["features"], vec!["Search", "History"]);
    assert_eq!(sent[0].1["token"], vec![" secret "]);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.session.update(cx, |session, cx| {
                session.state.questions.clear();
                cx.notify();
            });
        });
    });
    draw(cx);
    assert!(view.read_with(cx, |view, _| view.question_drafts.is_empty()));
    assert!(
        view.read_with(cx, |view, _| view.question_receipts.is_empty()),
        "disappearance without acknowledgement is not successful submission"
    );
    assert!(cx.debug_bounds("agent-questions").is_none());
}

#[gpui::test]
fn pending_approval_buttons_are_visible_and_clicks_emit_one_typed_response(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx, actions, _) = fixture(cx);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    for width in [1024.0, 600.0] {
        cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(480.0)));
        for (request_id, selector, expected_choice) in [
            ("approve", "approval-0-0", "allow_once"),
            ("decline", "approval-0-2", "deny"),
        ] {
            cx.update(|_, cx| {
                view.update(cx, |view, cx| {
                    view.session.update(cx, |session, cx| {
                        session.state.status = Status::Waiting;
                        session.state.approvals = vec![json!({
                            "id": request_id,
                            "method": "item/commandExecution/requestApproval",
                            "params": {"command": "pwd", "cwd": "/tmp"}
                        })];
                        cx.notify();
                    });
                });
            });
            draw(cx);
            assert!(cx.debug_bounds("approval-0-0").is_none());
            open_compact_request("approval-review-0", cx);
            // Provider approval trays intentionally scroll within a bounded
            // area; reveal each action before checking visibility and routing.
            let controls = cx.debug_bounds("agent-controls").unwrap();
            let target = cx.debug_bounds(selector).unwrap();
            if target.top() < controls.top() || target.bottom() > controls.bottom() {
                let delta = if target.top() < controls.top() {
                    100000.0
                } else {
                    -100000.0
                };
                cx.simulate_event(gpui::ScrollEvent {
                    position: controls.center(),
                    delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.0), gpui::px(delta))),
                    modifiers: gpui::Modifiers::default(),
                    touch_phase: gpui::TouchPhase::Moved,
                    source: gpui::ScrollSource::Pointer,
                });
                draw(cx);
            }
            let epoch =
                view.read_with(cx, |view, cx| view.session.read(cx).state.interaction_epoch);
            let controls = cx.debug_bounds("agent-controls").unwrap();
            let button = cx
                .debug_bounds(selector)
                .expect("pending approval exposes an actionable button");
            assert!(button.size.width > gpui::px(0.0));
            assert!(button.size.height > gpui::px(0.0));
            let control_height = cx.update(|window, _| rpx(CONTROL_H).to_pixels(window.rem_size()));
            assert!(
                button.size.height <= control_height,
                "approval uses compact transcript controls: {button:?}"
            );
            assert!(
                controls.contains(&button.origin),
                "approval button {selector}: {button:?}; controls: {controls:?}"
            );
            let composer = cx.debug_bounds("codex-composer").unwrap();
            assert!(controls.bottom() <= composer.top());
            assert!(controls.left() >= composer.left());
            assert!(controls.right() <= composer.right());
            assert!(cx.debug_bounds("codex-live-activity").is_none());
            assert!(button.right() <= controls.right());
            assert!(
                button.bottom() <= controls.bottom(),
                "{width}px {request_id}: button={button:?}, controls={controls:?}"
            );
            assert!(button.bottom() <= gpui::px(480.0));
            cx.simulate_click(button.center(), gpui::Modifiers::default());
            draw(cx);
            cx.simulate_click(button.center(), gpui::Modifiers::default());
            draw(cx);
            let responses: Vec<_> = actions_at_epoch(&actions, epoch)
                .into_iter()
                .filter_map(|action| match action {
                    Action::RespondApproval {
                        id,
                        choice,
                        input,
                        feedback,
                    } => Some((id, choice, input, feedback)),
                    _ => None,
                })
                .collect();
            assert_eq!(
                responses,
                vec![(json!(request_id), expected_choice.into(), None, None)]
            );
        }
    }
}

fn long_command_approval(provider: codex::Provider) -> serde_json::Value {
    let command = format!(
        "printf '%s' '{}'\nprintf 'done'",
        "long-command-value ".repeat(95)
    );
    let params = json!({"command":command, "cwd":"/tmp/approval-fixture", "reason":"Check the cleanup script before running it."});
    match provider {
        codex::Provider::Codex => json!({
            "id":"command", "method":"item/commandExecution/requestApproval", "params":params,
        }),
        codex::Provider::Claude => json!({
            "id":"command", "method":"item/commandExecution/requestApproval", "params":params,
            "claudeInput":{"command":command, "description":"Dry-run the cleanup script?"},
            "claudeRequest":{"tool_name":"Bash"},
        }),
    }
}

#[gpui::test]
fn command_approval_inspection_keeps_decisions_available_and_routes_decline(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx, actions, _) = fixture(cx);
    for (provider, decline_selector, choice, expected_feedback) in [
        (codex::Provider::Codex, "approval-0-2", "deny", None),
        (codex::Provider::Codex, "approval-0-1", "cancel", None),
        (
            codex::Provider::Claude,
            "approval-0-1",
            "deny",
            Some("Please try a different approach."),
        ),
    ] {
        let mut approval = long_command_approval(provider);
        if choice == "cancel" {
            approval["params"]["availableDecisions"] = json!(["accept", "cancel"]);
        }
        cx.simulate_resize(gpui::size(gpui::px(600.), gpui::px(480.)));
        cx.update(|window, cx| {
            window.set_rem_size(gpui::px(20.));
            view.update(cx, |view, cx| {
                view.session.update(cx, |session, cx| {
                    session.state.saved.provider = provider;
                    session.state.status = Status::Waiting;
                    session.state.approvals = vec![approval.clone()];
                    cx.notify();
                });
            });
        });
        draw(cx);
        assert!(cx.debug_bounds("approval-0-0").is_none());
        open_compact_request("approval-review-0", cx);

        let details = cx.debug_bounds("approval-inspection-0").unwrap();
        let controls = cx.debug_bounds("agent-controls").unwrap();
        let allow = cx.debug_bounds("approval-0-0").unwrap();
        let decline = cx.debug_bounds(decline_selector).unwrap();
        assert!(details.bottom() <= allow.top() && details.bottom() <= decline.top());
        assert!(
            controls.contains(&allow.center()) && controls.contains(&decline.center()),
            "{provider:?}: details={details:?}, controls={controls:?}, allow={allow:?}, decline={decline:?}"
        );
        assert!(!actions
            .try_iter()
            .any(|action| matches!(action, Action::Interaction { action, .. }
            if matches!(*action, Action::RespondApproval { .. }))));
        cx.simulate_click(decline.center(), gpui::Modifiers::default());
        draw(cx);
        let epoch = view.read_with(cx, |view, cx| view.session.read(cx).state.interaction_epoch);
        let replies: Vec<_> = actions_at_epoch(&actions, epoch)
            .into_iter()
            .filter_map(|action| match action {
                Action::RespondApproval {
                    id,
                    choice,
                    input,
                    feedback,
                } => Some((id, choice, input, feedback)),
                _ => None,
            })
            .collect();
        assert_eq!(
            replies,
            vec![(
                json!("command"),
                choice.into(),
                None,
                expected_feedback.map(str::to_owned)
            )]
        );
    }
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "opens an isolated X11 window and captures the native command approval tray"]
fn command_approval_linux_capture() {
    assert!(
        std::env::var_os("GROVE_CONFIG_DIR").is_some(),
        "use isolated configuration"
    );
    let output = std::env::var("GROVE_APPROVAL_CAPTURE").unwrap();
    let provider = if std::env::var("GROVE_APPROVAL_PROVIDER").as_deref() == Ok("claude") {
        codex::Provider::Claude
    } else {
        codex::Provider::Codex
    };
    let mode = std::env::var("GROVE_APPROVAL_STATE").unwrap_or_default();
    let (width, rem) = if matches!(mode.as_str(), "inspect" | "receipt-narrow") {
        (600., 20.)
    } else {
        (840., 16.)
    };
    gpui_platform::application().with_assets(crate::assets::Assets).run(move |cx| {
        gpui_component::init(cx);
        crate::fonts::register(cx).unwrap();
        cx.set_global(crate::settings::SettingsState::new(grove_core::storage::Store::default()));
        cx.set_global(crate::zoom::CurrentPtyDims::default());
        cx.set_reduce_motion(true);
        grove_core::theme::set_by_name(if matches!(mode.as_str(), "inspect" | "receipt-narrow") { "grove-light" } else { "grove-dark" });
        c::sync_component_theme(cx);
        let (handle, actions) = Handle::channel();
        let (updates, receive) = mpsc::channel();
        let connection = Connection { handle, updates: receive.into() };
        let mut state = snapshot();
        state.saved.provider = provider;
        state.saved.items = vec![json!({"id":"message","type":"agentMessage","text":"I’ll inspect the cleanup script before running it."})].into();
        state.status = Status::Waiting;
        let approval = long_command_approval(provider);
        let key = CodexView::approval_key(&approval, state.interaction_epoch);
        state.approvals.push(approval);
        if mode.starts_with("receipt") {
            state = approval_receipt_snapshot(provider);
            grove_core::rich_plan::publish_missing(&mut state.saved);
        }
        let mut chat = None;
        let window = cx.open_window(gpui::WindowOptions {
            app_id: Some("dev.grove.approval-qa".into()),
            kind: gpui::WindowKind::PopUp,
            window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(
                gpui::point(gpui::px(40.), gpui::px(40.)), gpui::size(gpui::px(width), gpui::px(660.)),
            ))),
            ..Default::default()
        }, |window, cx| {
            window.set_window_title("Grove approval QA");
            window.set_rem_size(gpui::px(rem));
            let session = cx.new(|cx| CodexSession::from_connection(state, connection, cx));
            let view = cx.new(|cx| CodexView::new(session, window, cx));
            chat = Some(view.clone());
            cx.new(|cx| gpui_component::Root::new(view, window, cx))
        }).unwrap();
        let chat = chat.unwrap();
        cx.activate(true);
        cx.spawn(async move |cx| {
            let _transport = (actions, updates);
            let timer = cx.background_executor().clone();
            timer.timer(std::time::Duration::from_millis(800)).await;
            if matches!(mode.as_str(), "inspect" | "rejected") {
                cx.update_window(window.into(), |_, window, cx| {
                    window.set_rem_size(gpui::px(rem));
                    chat.update(cx, |view, cx| {
                        assert!(view.approval_drafts.contains_key(&key));
                        if mode == "rejected" {
                            view.approval_drafts.get_mut(&key).unwrap().review_open = true;
                            let epoch = view.session.read(cx).state.interaction_epoch;
                            view.approval_rejected(&crate::remote::Op::Approve(epoch, json!("command"), true), crate::remote::TURN_CHANGED, cx);
                        }
                        view.toggle_command_inspection(&key, cx);
                    });
                    window.refresh();
                }).unwrap();
            }
            if let Some(helper) = std::env::var_os("GROVE_QA_EXPOSE_HELPER") {
                for _ in 0..3 {
                    assert!(std::process::Command::new(&helper).arg("Grove approval QA").status().unwrap().success());
                    cx.update_window(window.into(), |_, window, _| window.refresh()).unwrap();
                    timer.timer(std::time::Duration::from_millis(100)).await;
                }
            }
            cx.update_window(window.into(), |_, window, cx| { let _ = window.draw(cx); }).unwrap();
            timer.timer(std::time::Duration::from_millis(200)).await;
            assert!(std::process::Command::new("import").args(["-window", "Grove approval QA", &output]).status().unwrap().success());
            cx.update_window(window.into(), |_, window, cx| { window.blur(cx); window.refresh(); }).unwrap();
            timer.timer(std::time::Duration::from_millis(200)).await;
            cx.update_window(window.into(), |_, window, _| window.remove_window()).unwrap();
            drop(chat);
            timer.timer(std::time::Duration::from_millis(100)).await;
            cx.update(|cx| cx.quit());
        }).detach();
    });
}

#[gpui::test]
fn approval_edits_are_explicit_and_url_completion_is_separate(cx: &mut gpui::TestAppContext) {
    let (view, cx, actions, _) = fixture(cx);
    let approval = json!({"id":"claude-approval","method":"claude/tool","claudeInput":{"command":"pwd"},"claudeRequest":{"tool_name":"Bash","input":{"command":"pwd"}}});
    let request = ElicitationRequest::parse_codex(json!("browser"), &json!({"mode":"url","serverName":"Account","message":"Sign in","url":"https://example.com/sign-in","elicitationId":"sign-in"})).unwrap();
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.session.update(cx, |session, cx| {
                session.state.approvals.push(approval.clone());
                session.state.elicitations.push(request.clone());
                cx.notify();
            });
        });
    });
    draw(cx);
    open_compact_request("elicitation-review-0", cx);
    assert!(cx.debug_bounds("approval-review-0").is_some());
    open_compact_request("approval-review-0", cx);
    assert!(
        actions.try_iter().next().is_none(),
        "opening a review must not accept an approval or complete a browser request"
    );
    let key = view.read_with(cx, |view, cx| {
        CodexView::approval_key(&approval, view.session.read(cx).state.interaction_epoch)
    });
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.toggle_approval_edit(&key, cx);
            let input = view.approval_drafts[&key].input.clone();
            input.update(cx, |input, cx| input.set_value("invalid", window, cx));
            view.respond_approval(&key, json!("claude-approval"), "allow_once".into(), cx);
            assert!(!view.approval_drafts[&key].submitting);
            input.update(cx, |input, cx| {
                input.set_value("{\"command\":\"ls\"}", window, cx);
            });
            view.respond_approval(&key, json!("claude-approval"), "allow_once".into(), cx);
            view.respond_elicitation(
                &CodexView::elicitation_key(
                    &request,
                    view.session.read(cx).state.interaction_epoch,
                ),
                json!("browser"),
                "decline",
                cx,
            );
        });
    });
    let epoch = view.read_with(cx, |view, cx| view.session.read(cx).state.interaction_epoch);
    let sent = actions_at_epoch(&actions, epoch);
    assert!(sent.iter().any(|action| matches!(action, Action::RespondApproval { input: Some(input), .. } if input == &json!({"command":"ls"}))));
    assert!(sent.iter().any(|action| matches!(action, Action::RespondElicitation { action, content: None, .. } if action == "decline")));
}

#[gpui::test]
fn child_approval_draft_survives_parent_turn_and_old_control_expires_on_reconnect(
    cx: &mut gpui::TestAppContext,
) {
    let (view, cx, actions, _) = fixture(cx);
    let approval = json!({"id":"reused","method":"item/commandExecution/requestApproval","claudeInput":{"command":"pwd"},"groveAgent":"Reviewer"});
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.session.update(cx, |session, cx| {
                session.state.turn_id = Some("parent-turn".into());
                session.state.status = Status::Waiting;
                session.state.approvals.push(approval.clone());
                session.state.interaction_owners.insert(
                    "\"reused\"".into(),
                    grove_core::interaction::InteractionOwner {
                        thread: "child".into(),
                        turn: Some("child-turn".into()),
                        agent: Some("Reviewer · child".into()),
                    },
                );
                cx.notify();
            });
        });
    });
    draw(cx);
    let old_epoch = view.read_with(cx, |view, cx| view.session.read(cx).state.interaction_epoch);
    let old_key = CodexView::approval_key(&approval, old_epoch);
    cx.update(|window, cx| {
        view.update(cx, |view, cx| {
            let input = view.approval_drafts[&old_key].input.clone();
            view.toggle_approval_edit(&old_key, cx);
            input.update(cx, |input, cx| {
                input.set_value("{\"command\":\"cargo test\"}", window, cx);
            });
            view.session.update(cx, |session, cx| {
                session.state.turn_id = None;
                session.state.status = Status::Waiting;
                cx.notify();
            });
        });
    });
    draw(cx);
    view.read_with(cx, |view, cx| {
        assert_eq!(
            view.approval_drafts[&old_key].input.read(cx).value(),
            "{\"command\":\"cargo test\"}"
        );
    });
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.session.update(cx, |session, cx| {
                session.state.interaction_epoch += 1;
                cx.notify();
            });
        });
    });
    draw(cx);
    cx.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.respond_approval(&old_key, json!("reused"), "allow_once".into(), cx);
        });
    });
    assert!(
        actions.try_iter().next().is_none(),
        "a stale approval control must not act on a reused request id"
    );
}

#[gpui::test]
fn feedback_receipt_discloses_targets_and_copies_full_prompt(cx: &mut gpui::TestAppContext) {
    let (view, cx, _, _) = fixture(cx);
    let payload = super::super::feedback_receipt::example();
    for provider in [codex::Provider::Codex, codex::Provider::Claude] {
        cx.update(|_,cx|{
            cx.set_reduce_motion(true);
            view.update(cx,|view,cx|{
                view.expanded.clear();
                view.session.update(cx,|session,cx|{
                    let mut state=snapshot();
                    state.saved.provider=provider;
                    state.saved.items=vec![json!({"id":"reply","type":"userMessage","content":[{"type":"text","text":payload}]})].into();
                    session.state=state.into();
                    cx.notify();
                });
            });
        });
        draw(cx);
        let toggle = cx.debug_bounds("feedback-toggle-0").unwrap();
        let row = cx.debug_bounds("codex-message-row-0").unwrap();
        assert!(row.contains(&toggle.center()));
        assert!(cx.debug_bounds("feedback-targets-0").is_none());
        cx.simulate_click(toggle.center(), gpui::Modifiers::default());
        draw(cx);
        assert!(cx.debug_bounds("feedback-targets-0").is_some());
        cx.simulate_keystrokes("space");
        draw(cx);
        assert!(cx.debug_bounds("feedback-targets-0").is_none());
        cx.simulate_mouse_move(row.center(), None, gpui::Modifiers::default());
        draw(cx);
        let copy = cx.debug_bounds("codex-copy").unwrap();
        cx.simulate_click(copy.center(), gpui::Modifiers::default());
        assert_eq!(
            cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text())),
            Some(payload.clone())
        );
    }
}
