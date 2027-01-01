//! Exercise the real connected conversation in a native window. No worker,
//! sockets or provider credentials are involved in this projection fixture.
use super::*;
use crate::views::session_pane::{self as pane, Page as PanePage};
use grove_core::provider::Provider;

fn populate(p: &mut Machines, provider: Provider, w: &mut Window, cx: &mut Context<Machines>) {
    let target = Target {
        project: "/Grove".into(),
        checkout: "/Grove/remote-connections".into(),
        generation: "g".into(),
        session: 1,
        ..Default::default()
    };
    let branch = "feat/remote-connections";
    let title = "Fix endless loop";
    let snap = pane::tests::example(provider, &target.checkout);
    p.key = "qa".into();
    p.managed = true;
    p.online = true;
    p.access = Access::Development;
    p.target = target.clone();
    p.state = State {
        detailed_catalogs: true,
        attachment_support: true,
        side_chat: Some(crate::remote::SideChatState::default()),
        selected: 1,
        computer: "This Mac".into(),
        generation: "g".into(),
        projects: vec![target.project.clone()],
        agents: vec!["Codex".into(), "Claude".into()],
        checkouts: [(
            target.project.clone(),
            vec![(target.checkout.clone(), branch.into())],
        )]
        .into(),
        conversation: Some(Box::new(ConversationState::capture(&snap, p.access))),
        parity: true,
        artifact_support: true,
        history_support: true,
        ..Default::default()
    };
    p.state
        .sessions
        .push((1, title.into(), target.checkout, target.project));
    p.state.session_cards.insert(
        1,
        SessionCard {
            project: "grove".into(),
            title: title.into(),
            branch: branch.into(),
            agent: provider.agent(),
            status: "Working".into(),
            identity: grove_core::storage::identity::ProjectIdentity::for_path("/Grove"),
            tasks: Some((2, 6)),
        },
    );
    p.sync_conversation(w, cx);
    p.checkout_open = true;
    p.active_conversation()
        .unwrap()
        .session
        .update(cx, |s, cx| {
            pane::tests::add_activity(&mut s.state);
            cx.notify();
        });
    cx.notify();
}

#[gpui::test]
fn rejected_prompt_retries_once_and_keeps_conflict_out_of_provider_status(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::AppContext as _;
    use grove_core::provider::{SavedComposerDraft, Status};
    cx.update(super::super::tests::init);
    for provider in [Provider::Codex, Provider::Claude] {
        let (tx, rx) = mpsc::sync_channel(8);
        let (panel, cx) = cx.add_window_view(|w, cx| {
            let runtime = cx.new(crate::runtime::Runtime::new);
            let service = cx.new(|cx| Service::new(Host::load().unwrap(), runtime, cx));
            let mut p = Machines::new(service, false, w, cx);
            populate(&mut p, provider, w, cx);
            p.worker = Some(tx);
            p.checkout_open = false;
            p.set_session_width(1100.);
            p.state.session_cards.get_mut(&1).unwrap().status = "Interrupted".into();
            let conversation = p.active_conversation().unwrap();
            conversation.session.update(cx, |s, _| {
                s.state.status = Status::Interrupted;
                s.state.turn_id = None;
            });
            conversation.view.update(cx, |view, cx| {
                view.restore_remote_draft(
                    SavedComposerDraft {
                        id: "draft".into(),
                        text: "what is running here".into(),
                        images: vec![],
                        reference: None,
                    },
                    w,
                    cx,
                );
            });
            p
        });
        cx.simulate_resize(gpui::size(gpui::px(1100.), gpui::px(850.)));
        let draw = |cx: &mut gpui::VisualTestContext| {
            cx.run_until_parked();
            cx.update(|w, cx| {
                w.simulate_next_frame(cx);
                let _ = w.draw(cx);
            });
        };
        draw(cx);
        for (button, error) in [
            ("codex-send", "Connection changed. Action not sent."),
            ("remote-retry", "Unsent draft on host"),
        ] {
            let bounds = cx.debug_bounds(button).expect("missing send or retry");
            cx.simulate_click(bounds.center(), gpui::Modifiers::default());
            draw(cx);
            let (_, client::Job::Command(request)) = rx.try_recv().expect("message sent") else {
                panic!("expected a prompt")
            };
            assert!(matches!(request.op, Op::Prompt(text) if text == "what is running here"));
            cx.update(|w, cx| {
                panel.update(cx, |p, cx| {
                    p.receive(Update::Reply(Response::Error(error.into())), w, cx);
                    let conversation = p.active_conversation().unwrap();
                    let state = &conversation.session.read(cx).state;
                    assert_eq!(state.status, Status::Interrupted);
                    assert_eq!(
                        p.conversation_status_label("Interrupted", cx),
                        "Interrupted · 1 agent working"
                    );
                    assert!(state.error.is_none());
                    assert!(conversation.view.read(cx).has_unsent_input(cx));
                });
            });
            draw(cx);
            assert!(cx.debug_bounds("remote-transfer-error").is_some());
            assert!(cx.debug_bounds("session-notice-copy").is_none());
            assert!(rx.try_recv().is_err(), "no automatic retries");
        }
        assert!(cx.debug_bounds("remote-retry").is_none());
    }
}

#[cfg(target_os = "macos")]
fn set_scope(p: &mut Machines, extra: &[&str], w: &mut Window, cx: &mut Context<Machines>) {
    let project = &p.target.project;
    p.target.checkout = if extra.is_empty() {
        project.clone()
    } else {
        format!("{project}/sip-451")
    };
    let card = p.state.session_cards.get_mut(&1).unwrap();
    card.title = "Rebase and review my open PRs".into();
    card.project = "sip-server".into();
    card.branch = if extra.is_empty() { "—" } else { "sip-451" }.into();
    let roots = extra
        .iter()
        .map(|name| format!("{project}/{name}"))
        .collect();
    p.state.session_roots.insert(1, roots);
    p.state.sessions[0].2.clone_from(&p.target.checkout);
    p.sync_conversation(w, cx);
    cx.notify();
}

#[cfg(target_os = "macos")]
#[test]
fn connected_header_collapses_only_long_or_crowded_pairs() {
    use gpui::AppContext as _;
    // This threshold depends on real glyph advances, including at the compact width.
    let mut app = gpui::TestAppContext::build_with_text_system(
        gpui::TestDispatcher::new(0),
        None,
        crate::platform::test_text_system(),
    );
    app.update(|cx| {
        super::super::tests::init(cx);
        crate::fonts::register(cx).unwrap();
        c::sync_component_theme(cx);
    });
    let cx = &mut app;
    let (panel, cx) = cx.add_window_view(|w, cx| {
        let runtime = cx.new(crate::runtime::Runtime::new);
        let service = cx.new(|cx| Service::new(Host::load().unwrap(), runtime, cx));
        let mut p = Machines::new(service, false, w, cx);
        populate(&mut p, Provider::Claude, w, cx);
        p.checkout_open = false;
        p
    });
    for (width, extra, count) in [
        (960., "sip-468", false),
        (320., "sip-468", true),
        (960., "sip-468-retry-failed-webhooks-with-audit-logs", true),
        (960., "sip-468", false),
    ] {
        cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(650.)));
        cx.update(|w, cx| {
            panel.update(cx, |p, cx| {
                p.set_session_width(width);
                set_scope(p, &[extra], w, cx);
            });
            w.simulate_next_frame(cx);
            let _ = w.draw(cx);
        });
        pane::tests::assert_provider_alignment(cx);
        assert_eq!(
            cx.debug_bounds("ui-reference-session-worktree-count")
                .is_some(),
            count,
            "{width} {extra}"
        );
        let tree = cx.debug_bounds("session-location-worktree").unwrap();
        let toggle = cx.debug_bounds("session-panel-toggle").unwrap();
        assert!(tree.right() <= toggle.left());
    }
    app.quit();
}

// The normal workspace mounts Machines inside a Sidebar, which owns account data.
fn attach_sidebar(
    p: &mut Machines,
    runtime: Entity<Runtime>,
    w: &mut Window,
    cx: &mut Context<Machines>,
) -> Entity<crate::views::sidebar::Sidebar> {
    use gpui::AppContext as _;
    let panel = cx.entity();
    let owner = cx.new(|cx| {
        let mut sidebar = crate::views::sidebar::Sidebar::new(runtime, w, cx);
        sidebar.connected = Some(panel);
        sidebar.seed_contributions();
        sidebar
    });
    p.checkout_sidebar = Some(owner.downgrade());
    owner
}

#[gpui::test]
fn connected_pages_follow_access_and_preserve_the_conversation(cx: &mut gpui::TestAppContext) {
    cx.update(super::super::tests::init);
    let (shell, cx) = cx.add_window_view(Shell::new);
    cx.run_until_parked();
    cx.update(|w, cx| {
        shell.update(cx, |shell, cx| shell.open_machines(w, cx));
        let panel = shell.read(cx).machines.clone().unwrap();
        panel.update(cx, |p, cx| {
            populate(p, Provider::Claude, w, cx);
            let original = p.conversation_view().unwrap();
            assert_eq!(
                original.update(
                    cx,
                    crate::views::codex_view::CodexView::session_task_progress
                ),
                Some((2, 6))
            );
            p.set_session_width(1100.);
            assert_eq!(p.pane_page(), PanePage::Session);
            p.pane_action(&pane::Action::Select(PanePage::Changes), w, cx);
            assert_eq!(p.pane_page(), PanePage::Changes);
            p.action(Ui::SideChat, w, cx).unwrap();
            assert!(!p.checkout_visible());
            p.pane_action(&pane::Action::Back, w, cx);
            assert!(p.checkout_visible());
            assert_eq!(p.pane_page(), PanePage::Changes);
            p.set_session_width(500.);
            assert!(!p.checkout_visible());
            p.pane_action(&pane::Action::Select(PanePage::Session), w, cx);
            assert!(p.checkout_visible());
            p.pane_action(&pane::Action::Back, w, cx);
            assert!(!p.checkout_visible());
            p.set_session_width(1100.);
            assert!(p.checkout_visible());
            p.action(Ui::Checkout, w, cx).unwrap();
            assert!(!p.checkout_visible());
            p.set_session_width(500.);
            p.pane_action(&pane::Action::Select(PanePage::Session), w, cx);
            assert!(p.checkout_visible());
            p.pane_action(&pane::Action::Back, w, cx);
            p.set_session_width(1100.);
            assert!(!p.checkout_visible());
            p.access = Access::Agents;
            p.pane_action(&pane::Action::Select(PanePage::Changes), w, cx);
            assert_eq!(p.pane_page(), PanePage::Session);
            p.access = Access::View;
            assert_eq!(p.pane_page(), PanePage::Artifacts);
            assert_eq!(p.conversation_view(), Some(original));
        });
    });
}

#[gpui::test]
fn artifact_handoff_closes_only_the_sending_viewer(cx: &mut gpui::TestAppContext) {
    use crate::remote::artifacts::{
        plan::{Change, Plan},
        Reply, Row,
    };
    use crate::views::inline_html::tests::remote_document_action as act;
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine as _};
    use gpui::AppContext as _;
    use sha2::{Digest, Sha256};

    cx.update(super::super::tests::init);
    for (provider, action, narrow) in [
        (Provider::Codex, "annotation", true),
        (Provider::Claude, "annotation", false),
        (Provider::Codex, "approve", true),
        (Provider::Claude, "change-decisions", false),
        (Provider::Claude, "feedback", true),
        (Provider::Codex, "regenerate", false),
    ] {
        let (tx, rx) = std::sync::mpsc::sync_channel(32);
        let (panel, cx) = cx.add_window_view(|w, cx| {
            let runtime = cx.new(crate::runtime::Runtime::new);
            let service = cx.new(|cx| Service::new(Host::load().unwrap(), runtime, cx));
            let mut p = Machines::new(service, false, w, cx);
            populate(&mut p, provider, w, cx);
            p.worker = Some(tx);
            p.set_session_width(if narrow { 420. } else { 1100. });
            p.checkout_width_override = true;
            let page = if action == "approve" {
                PanePage::Session
            } else {
                PanePage::Artifacts
            };
            p.pane_action(&pane::Action::Select(page), w, cx);
            p.sync_artifacts();
            p
        });
        let request = || {
            rx.try_iter()
                .find_map(|(_, job)| match job {
                    client::Job::Command(Request {
                        id,
                        op: Op::Artifacts(_),
                        ..
                    }) => Some(id),
                    _ => None,
                })
                .expect("expected a request for the artifact")
        };
        let (sender, other) = cx.update(|w, cx| {
            let row = Row {
                anchor: None,
                delivery_links: vec![],
                plan_label: None,
                screenshot: false,
                is_plan: !matches!(action, "regenerate" | "annotation"),
                id: "a".into(),
                group: "group".into(),
                title: "Proposal".into(),
                kind: "Document".into(),
                updated_at: 1,
                extension: None,
            };
            panel.update(cx, |p, cx| {
                p.artifact_reply(
                    request(),
                    Response::Artifacts(Reply::List {
                        rows: vec![row],
                        next: None,
                    }),
                    cx,
                );
            });
            let open = |cx: &mut gpui::App| {
                let windows = cx.windows();
                panel.update(cx, |p, cx| {
                    let view = p.conversation_view().unwrap().entity_id();
                    p.open_transcript_artifact(view, "a".into(), cx);
                    let bytes = b"<html>Proposal</html>";
                    p.artifact_reply(
                        request(),
                        Response::Artifacts(Reply::Chunk {
                            plan: Some(Box::new(Plan {
                                controls: None,
                                annotation_token: Some("annotation".into()),
                                token: (action != "annotation").then(|| "current".into()),
                                revision: "r1".into(),
                                change: (action == "regenerate").then(|| Change {
                                    markdown: "Review".into(),
                                    preview: None,
                                }),
                            })),
                            id: "a".into(),
                            offset: 0,
                            total: bytes.len(),
                            sha256: Sha256::digest(bytes).into(),
                            data: B64.encode(bytes),
                        }),
                        cx,
                    );
                });
                cx.windows()
                    .into_iter()
                    .find(|h| !windows.contains(h))
                    .unwrap()
            };
            if action == "regenerate" {
                let previous = open(cx);
                assert!(!act(previous, action, cx).0);
                previous.update(cx, |_, w, _| w.remove_window()).unwrap();
                let reopened = open(cx);
                panel.update(cx, |p, cx| {
                    p.receive(
                        Update::Reply(Response::Started("g".into(), 3, "previous".into())),
                        w,
                        cx,
                    );
                });
                assert_eq!(panel.read(cx).target.session, 1);
                assert!(cx.windows().contains(&reopened));
                reopened.update(cx, |_, w, _| w.remove_window()).unwrap();
            }
            let sender = open(cx);
            let other = open(cx);
            assert!(!act(sender, action, cx).0);
            assert!(!act(sender, action, cx).0);
            assert_eq!(
                rx.try_iter()
                    .filter(|(_, j)| matches!(
                        j,
                        client::Job::Command(Request {
                            op: Op::Plan(..),
                            ..
                        })
                    ))
                    .count(),
                1
            );
            assert!(cx.windows().contains(&sender));
            panel.update(cx, |p, cx| {
                p.receive(Update::Reply(Response::Error("Session busy".into())), w, cx);
            });
            assert_eq!(act(sender, "inspect", cx), (true, "Session busy".into()));
            assert!(!act(sender, action, cx).0);
            let response = if action == "regenerate" {
                Response::Started("g".into(), 2, "operation".into())
            } else {
                Response::Done("Dispatched to host".into())
            };
            panel.update(cx, |p, cx| p.receive(Update::Reply(response), w, cx));
            assert!(!cx.windows().contains(&sender), "{provider:?} {action}");
            assert!(cx.windows().contains(&other));
            assert_eq!(
                panel.read(cx).target.session,
                if action == "regenerate" { 2 } else { 1 }
            );
            assert_eq!(panel.read(cx).checkout_visible(), !narrow);
            (sender, other)
        });
        if action == "annotation" {
            cx.run_until_parked();
            cx.executor()
                .advance_clock(std::time::Duration::from_millis(650));
            cx.run_until_parked();
        }
        cx.update(|_, cx| {
            assert!(!cx.windows().contains(&sender), "{provider:?} {action}");
            assert!(cx.windows().contains(&other));
            other.update(cx, |_, w, _| w.remove_window()).unwrap();
        });
    }
}

#[gpui::test]
fn short_managed_conversations_scroll_the_full_send_button_into_view(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::AppContext as _;
    cx.update(super::super::tests::init);
    // The Linux desktop reserves its caption above the managed session panel.
    let width = crate::WINDOW_MIN_W;
    let height = crate::WINDOW_MIN_H - crate::views::tokens::APPBAR_TOTAL_H;
    for provider in [Provider::Codex, Provider::Claude] {
        let (panel, cx) = cx.add_window_view(|w, cx| {
            let runtime = cx.new(crate::runtime::Runtime::new);
            let service = cx.new(|cx| Service::new(Host::load().unwrap(), runtime, cx));
            let mut panel = Machines::new(service, false, w, cx);
            populate(&mut panel, provider, w, cx);
            panel.set_session_width(width);
            panel.checkout_open = false;
            panel
        });
        cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(height)));
        let draw = |cx: &mut gpui::VisualTestContext| {
            cx.run_until_parked();
            cx.update(|w, cx| {
                w.simulate_next_frame(cx);
                let _ = w.draw(cx);
            });
        };
        for empty in [false, true] {
            panel.update(cx, |panel, cx| {
                panel
                    .active_conversation()
                    .unwrap()
                    .session
                    .update(cx, |s, cx| {
                        s.state.status = grove_core::provider::Status::Idle;
                        if empty {
                            s.state.saved.items.clear();
                        }
                        cx.notify();
                    });
            });
            draw(cx);
            assert_eq!(cx.debug_bounds("codex-empty-intro").is_some(), empty);
            let viewport = cx.debug_bounds("codex-conversation").unwrap();
            cx.simulate_event(gpui::ScrollEvent {
                position: viewport.center(),
                delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-600.))),
                modifiers: gpui::Modifiers::default(),
                touch_phase: gpui::TouchPhase::Moved,
                source: gpui::ScrollSource::Pointer,
            });
            draw(cx);
            draw(cx);
            for name in ["codex-add", "codex-send"] {
                let button = cx.debug_bounds(name).unwrap();
                assert!(
                    button.top() >= viewport.top() && button.bottom() <= viewport.bottom(),
                    "{provider:?}, empty={empty}: {name} {button:?} in {viewport:?}"
                );
            }
        }
    }
}

#[cfg(target_os = "macos")]
#[gpui::test]
fn collapsed_rail_keeps_session_identity_and_back_clear_of_window_controls(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::AppContext as _;
    cx.update(super::super::tests::init);
    let (shell, cx) = cx.add_window_view(Shell::new);
    cx.run_until_parked();
    cx.update(|w, cx| {
        let runtime = shell.read(cx).runtime.clone();
        let service = cx.new(|cx| Service::new(Host::load().unwrap(), runtime, cx));
        let panel = cx.new(|cx| Machines::new(service, false, w, cx));
        panel.update(cx, |p, cx| {
            populate(p, Provider::Codex, w, cx);
            p.checkout_open = false;
        });
        shell.read(cx).sidebar.clone().update(cx, |s, cx| {
            s.connected = Some(panel);
            cx.notify();
        });
    });
    let draw = |cx: &mut gpui::VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| {
            w.simulate_next_frame(cx);
            let _ = w.draw(cx);
        });
    };
    for width in [600., 480., 320.] {
        cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(650.)));
        draw(cx);
        let toggle = cx.debug_bounds("sidebar-toggle").unwrap();
        let title = cx.debug_bounds("session-header-title-1").unwrap();
        let open = cx.debug_bounds("session-panel-toggle").unwrap();
        assert!(
            title.left() > toggle.right() && title.size.width > gpui::px(0.),
            "{width}: {title:?}"
        );
        assert!(open.right() <= gpui::px(width), "{width}: {open:?}");
        cx.simulate_click(open.center(), gpui::Modifiers::default());
        draw(cx);
        let back = cx.debug_bounds("session-pane-back").unwrap();
        assert!(back.left() > toggle.right(), "{width}: {back:?}");
        cx.simulate_click(back.center(), gpui::Modifiers::default());
        draw(cx);
        assert!(cx.debug_bounds("session-pane").is_none());
        assert!(cx.debug_bounds("session-header-title-1").is_some());
    }
}

#[gpui::test]
fn connected_header_tracks_access_and_dispatches_edits_to_the_session(
    cx: &mut gpui::TestAppContext,
) {
    use gpui::AppContext as _;
    cx.update(super::super::tests::init);
    let (tx, rx) = std::sync::mpsc::sync_channel(32);
    let (panel, cx) = cx.add_window_view(|w, cx| {
        let runtime = cx.new(crate::runtime::Runtime::new);
        let service = cx.new(|cx| Service::new(Host::load().unwrap(), runtime, cx));
        let mut p = Machines::new(service, false, w, cx);
        populate(&mut p, Provider::Codex, w, cx);
        p.worker = Some(tx);
        p.set_session_width(1100.);
        p
    });
    cx.simulate_resize(gpui::size(gpui::px(1100.), gpui::px(850.)));
    let draw = |cx: &mut gpui::VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| {
            w.simulate_next_frame(cx);
            let _ = w.draw(cx);
        });
    };
    let click = |cx: &mut gpui::VisualTestContext, id| {
        let rect = cx
            .debug_bounds(id)
            .unwrap_or_else(|| panic!("missing {id}"));
        cx.simulate_click(rect.center(), gpui::Modifiers::default());
        draw(cx);
    };
    draw(cx);
    pane::tests::assert_provider_alignment(cx);
    let project = cx.debug_bounds("session-location-project").unwrap();
    let tree = cx.debug_bounds("session-location-worktree").unwrap();
    assert!(project.right() < tree.left());
    let computer = cx.debug_bounds("session-location-computer").unwrap();
    assert!(computer.left() >= cx.debug_bounds("session-header-step").unwrap().right());
    click(cx, "session-location-computer");
    assert!(cx.debug_bounds("save-session-title-1").is_none());
    click(cx, "session-location-worktree");
    assert!(cx.debug_bounds("session-project-menu").is_none());
    assert!(cx.debug_bounds("save-session-title-1").is_none());
    cx.update(|_, cx| {
        panel.update(cx, |p, cx| {
            p.state.session_roots.insert(
                1,
                vec![
                    p.target.checkout.clone(),
                    "/Grove/auth".into(),
                    "/Grove/other".into(),
                ],
            );
            cx.notify();
        });
    });
    draw(cx);
    click(cx, "ui-reference-session-worktree-count");
    assert!(cx.debug_bounds("session-project-menu").is_none());
    assert!(cx.debug_bounds("save-session-title-1").is_none());
    click(cx, "session-header-title-1");
    assert!(cx.debug_bounds("session-location").is_none());
    assert!(cx.debug_bounds("session-project-menu").is_none());
    assert!(cx.debug_bounds("save-session-title-1").is_some());
    cx.simulate_keystrokes("escape");
    draw(cx);
    pane::tests::assert_provider_alignment(cx);
    assert!(cx.debug_bounds("save-session-title-1").is_none());
    assert!(rx.try_iter().all(|(_, job)| !matches!(
        job,
        client::Job::Command(Request {
            op: Op::Session(_),
            ..
        })
    )));
    cx.simulate_keystrokes("enter");
    draw(cx);
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    });
    cx.simulate_input("Check  remote   changes");
    cx.simulate_keystrokes("enter");
    draw(cx);
    assert!(rx.try_iter().any(|(_, job)| matches!(job,
        client::Job::Command(Request { target, op: Op::Session(SessionCommand::Rename(title)), .. })
        if target.session == 1 && target.generation == "g" && title == "Check remote changes"
    )));
    for access in [Access::Agents, Access::View] {
        cx.update(|w, cx| {
            panel.update(cx, |p, cx| {
                p.pending = None;
                p.access = access;
                p.sync_conversation(w, cx);
                cx.notify();
            });
        });
        draw(cx);
        assert!(cx.debug_bounds("session-tab-changes").is_none());
        assert!(cx.debug_bounds("session-tab-files").is_none());
        let agent = access == Access::Agents;
        for id in [
            "edit-session-title-1",
            "session-tab-chat",
            "session-tab-session",
            "session-tab-artifacts",
            "session-pane-rail",
        ] {
            assert_eq!(cx.debug_bounds(id).is_some(), agent, "{id}");
        }
        if agent {
            click(cx, "session-tab-session");
            cx.simulate_keystrokes("down");
            draw(cx);
            assert!(cx.debug_bounds("session-page-artifacts").is_some());
            cx.simulate_keystrokes("down");
            draw(cx);
            assert!(cx.debug_bounds("session-page-chat").is_some());
            click(cx, "session-panel-toggle");
            assert!(cx.debug_bounds("session-pane").is_none());
            click(cx, "session-panel-toggle");
            assert!(cx.debug_bounds("session-page-chat").is_some());
        } else {
            // Side chat was selected when the grant changed. Fall back to
            // the remaining page without requiring an extra pane toggle.
            assert!(cx.debug_bounds("session-page-chat").is_none());
            assert!(cx.debug_bounds("session-page-artifacts").is_some());
            click(cx, "session-header-title-1");
            assert!(cx.debug_bounds("save-session-title-1").is_none());
            assert!(cx.debug_bounds("session-task-progress").is_none());
        }
    }
    // The read-only pane has no rail. Its Back control must still be
    // reachable, and Escape must leave keyboard focus on Restore.
    cx.simulate_resize(gpui::size(gpui::px(480.), gpui::px(550.)));
    cx.update(|_, cx| {
        panel.update(cx, |p, cx| {
            p.set_session_width(480.);
            cx.notify();
        });
    });
    draw(cx);
    assert!(cx.debug_bounds("session-pane").is_none());
    click(cx, "session-panel-toggle");
    assert!(cx.debug_bounds("session-page-artifacts").is_some());
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(cx.debug_bounds("session-pane").is_none());
    cx.simulate_keystrokes("enter");
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("enter").unwrap(),
    });
    draw(cx);
    assert!(cx.debug_bounds("session-page-artifacts").is_some());
}

#[gpui::test]
fn connected_context_omits_categories_between_usage_and_limits(cx: &mut gpui::TestAppContext) {
    use gpui::AppContext as _;
    cx.update(super::super::tests::init);
    for provider in [Provider::Claude, Provider::Codex] {
        let (_panel, cx) = cx.add_window_view(|w, cx| {
            let runtime = cx.new(crate::runtime::Runtime::new);
            let service = cx.new(|cx| Service::new(Host::load().unwrap(), runtime, cx));
            let mut view = Machines::new(service, false, w, cx);
            populate(&mut view, provider, w, cx);
            view.set_session_width(1100.);
            view
        });
        cx.simulate_resize(gpui::size(gpui::px(1100.), gpui::px(850.)));
        cx.run_until_parked();
        cx.update(|w, cx| {
            w.simulate_next_frame(cx);
            let _ = w.draw(cx);
        });
        let meter = cx.debug_bounds("session-context-meter").unwrap();
        let limits = cx.debug_bounds("session-context-allowances").unwrap();
        assert!(cx.debug_bounds("session-context-age").unwrap().bottom() <= meter.top());
        assert!(limits.top() > meter.bottom() && limits.top() - meter.bottom() < gpui::px(48.));
    }
}

#[gpui::test]
fn connected_hover_is_scoped_to_the_session_page(cx: &mut gpui::TestAppContext) {
    use gpui::AppContext as _;
    cx.update(super::super::tests::init);
    let mut sidebar = None;
    let (panel, cx) = cx.add_window_view(|w, cx| {
        let runtime = cx.new(crate::runtime::Runtime::new);
        let service = cx.new(|cx| Service::new(Host::load().unwrap(), runtime.clone(), cx));
        let mut view = Machines::new(service, false, w, cx);
        populate(&mut view, Provider::Claude, w, cx);
        view.set_session_width(1100.);
        view.fixture_child(cx);
        sidebar = Some(attach_sidebar(&mut view, runtime, w, cx));
        view
    });
    cx.simulate_resize(gpui::size(gpui::px(1100.), gpui::px(850.)));
    let draw = |cx: &mut gpui::VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| {
            w.simulate_next_frame(cx);
            let _ = w.draw(cx);
        });
    };
    draw(cx);
    let position = panel.read_with(cx, |p, _| p.fixture_child_center());
    cx.simulate_mouse_move(position, None, gpui::Modifiers::default());
    cx.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(400));
    draw(cx);
    assert!(panel.read_with(cx, |p, _| p.fixture_child_hovered()));
    assert!(cx.debug_bounds("commit-activity-footer").is_none());
    let tab = cx.debug_bounds("session-tab-changes").unwrap();
    cx.simulate_click(tab.center(), gpui::Modifiers::default());
    draw(cx);
    assert!(cx.debug_bounds("session-page-changes").is_some());
    for id in [
        "remote-git-header",
        "remote-tools-header",
        "remote-pr-header",
        "remote-files-open",
    ] {
        assert!(
            cx.debug_bounds(id).is_none(),
            "redundant connected control {id}"
        );
    }
    assert!(cx.debug_bounds("session-tab-files").is_some());
    assert!(cx.debug_bounds("remote-status").is_some());
    let terminal = cx.debug_bounds("remote-terminal-open").unwrap();
    let worktrees = cx.debug_bounds("remote-trees").unwrap();
    assert!(terminal.bottom() <= worktrees.top());
    assert_eq!(terminal.left(), worktrees.left());
    assert_eq!(terminal.right(), worktrees.right());
    let footer = cx.debug_bounds("commit-activity-footer").unwrap();
    assert_eq!(
        footer.bottom(),
        cx.debug_bounds("session-pane").unwrap().bottom()
    );
    assert_eq!(
        footer.top(),
        cx.debug_bounds("session-page-changes").unwrap().bottom()
    );
    assert!(cx.debug_bounds("contribution-account").is_some());
    assert!(!panel.read_with(cx, |p, _| p.fixture_child_hovered()));
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires Metal and an isolated GROVE_PANE_QA directory"]
fn connected_pane_native_snapshots() {
    use gpui::{px, size, AppContext as _};
    let out = std::path::PathBuf::from(std::env::var_os("GROVE_PANE_QA").unwrap());
    let config = out.join("config");
    for key in ["GROVE_CONFIG_DIR", "GROVE_TEST_CONFIG_DIR"] {
        assert_eq!(std::env::var_os(key).unwrap(), config.as_os_str());
    }
    assert!(!config.exists());
    fs_err::create_dir_all(&out).unwrap();
    let mut cx = gpui::HeadlessAppContext::with_platform(
        crate::platform::test_text_system(),
        std::sync::Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        super::super::tests::init(cx);
        crate::fonts::register(cx).unwrap();
        c::sync_component_theme(cx);
    });
    for (provider, label, width, rem, light) in [
        (Provider::Codex, "codex", 1060., 16., false),
        (Provider::Claude, "claude", 1120., 20., true),
        (Provider::Claude, "compact", 480., 16., false),
        (Provider::Codex, "tiny", 320., 20., true),
    ] {
        cx.update(|cx| {
            assert!(grove_core::theme::set_by_name(if light {
                c::DEFAULT_LIGHT_THEME
            } else {
                c::DEFAULT_DARK_THEME
            }));
            c::sync_component_theme(cx);
            gpui_component::Theme::global_mut(cx).font_size = px(rem);
        });
        let mut panel = None;
        let mut sidebar = None;
        let window = cx
            .open_window(size(px(width), px(850.)), |w, cx| {
                let runtime = cx.new(crate::runtime::Runtime::new);
                let service = cx.new(|cx| Service::new(Host::load().unwrap(), runtime.clone(), cx));
                let view = cx.new(|cx| Machines::new(service, false, w, cx));
                view.update(cx, |p, cx| {
                    populate(p, provider, w, cx);
                    sidebar = Some(attach_sidebar(p, runtime, w, cx));
                    p.set_session_width(width * crate::zoom::REM_BASE / rem);
                    p.checkout_width_override = true;
                });
                panel = Some(view.clone());
                cx.new(|cx| {
                    gpui_component::Root::new(view, w, cx)
                        .bordered(false)
                        .bg(c::BG())
                })
            })
            .unwrap();
        let panel = panel.unwrap();
        for state in [
            "session",
            "changes",
            "artifacts",
            "minimum",
            "maximum",
            "chat",
            "closed",
            "two-worktrees",
            "four-worktrees",
            "project-only",
        ] {
            cx.update_window(window.into(), |_, w, cx| {
                panel.update(cx, |p, cx| match state {
                    "session" => (),
                    "changes" => p.pane_action(&pane::Action::Select(PanePage::Changes), w, cx),
                    "artifacts" => p.pane_action(&pane::Action::Select(PanePage::Artifacts), w, cx),
                    "minimum" => {
                        p.pane_action(&pane::Action::Select(PanePage::Session), w, cx);
                        p.pane_action(&pane::Action::Resize(pane::MIN_WIDTH), w, cx);
                    }
                    "maximum" => p.pane_action(&pane::Action::Resize(pane::MAX_WIDTH), w, cx),
                    "chat" => {
                        p.action(Ui::SideChat, w, cx).unwrap();
                        cx.notify();
                    }
                    "closed" => {
                        p.pane_action(&pane::Action::Back, w, cx);
                        p.pane_action(&pane::Action::Back, w, cx);
                    }
                    "two-worktrees" => set_scope(p, &["sip-468"], w, cx),
                    "four-worktrees" => {
                        set_scope(p, &["sip-468", "auth-retry", "release-fixes"], w, cx);
                    }
                    "project-only" => set_scope(p, &[], w, cx),
                    _ => unreachable!(),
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
            cx.capture_screenshot(window.into())
                .unwrap()
                .save(out.join(format!("{label}-{state}.png")))
                .unwrap();
        }
    }
}

#[gpui::test]
fn stale_approval_refreshes_without_replay_and_accepts_a_new_click(cx: &mut gpui::TestAppContext) {
    use gpui::AppContext as _;
    use grove_core::provider::Status;
    use serde_json::json;
    cx.update(super::super::tests::init);
    for provider in [Provider::Codex, Provider::Claude] {
        let (tx, rx) = mpsc::sync_channel(8);
        let (panel, cx) = cx.add_window_view(|w, cx| {
            let runtime = cx.new(crate::runtime::Runtime::new);
            let service = cx.new(|cx| Service::new(Host::load().unwrap(), runtime, cx));
            let mut p = Machines::new(service, false, w, cx);
            populate(&mut p, provider, w, cx);
            p.worker = Some(tx);
            p.checkout_open = false;
            p.set_session_width(1100.);
            let mut request = json!({
                "id":"command", "method":"item/commandExecution/requestApproval",
                "params":{"command":"echo example","cwd":"/tmp"}
            });
            if provider == Provider::Claude {
                request["claudeInput"] = json!({"command":"echo example"});
                request["claudeRequest"] = json!({"tool_name":"Bash"});
            }
            p.state.turn = Some("old".into());
            p.target.turn.clone_from(&p.state.turn);
            let data = p.state.conversation.as_mut().unwrap();
            data.status = Status::Waiting;
            data.approval = Some(request);
            p.sync_conversation(w, cx);
            p
        });
        cx.simulate_resize(gpui::size(gpui::px(1100.), gpui::px(850.)));
        let draw = |cx: &mut gpui::VisualTestContext| {
            cx.run_until_parked();
            cx.update(|w, cx| {
                w.simulate_next_frame(cx);
                let _ = w.draw(cx);
            });
        };
        draw(cx);
        let decline = if provider == Provider::Claude {
            "approval-0-1"
        } else {
            "approval-0-2"
        };
        for button in ["approval-review-0", "approval-0-0", decline, "approval-0-0"] {
            let bounds = cx
                .debug_bounds(button)
                .unwrap_or_else(|| panic!("missing {button}"));
            cx.simulate_click(bounds.center(), gpui::Modifiers::default());
            draw(cx);
            if button == "approval-review-0" {
                continue;
            }
            let (_, client::Job::Command(req)) = rx.try_recv().unwrap() else {
                panic!()
            };
            let Op::Respond(interactions::Reply::Approval { choice, .. }) = req.op else {
                panic!()
            };
            if button == decline {
                assert_eq!(choice, "deny");
                assert_eq!(req.target.turn.as_deref(), Some("new"));
                // Lose the denial acknowledgement. Only a fresh host projection
                // showing the same pending card may make it actionable again.
                cx.update(|w, cx| {
                    panel.update(cx, |p, cx| {
                        p.receive(
                            Update::Offline {
                                reason: "offline".into(),
                                unsent: vec![],
                            },
                            w,
                            cx,
                        );
                        p.receive(
                            Update::Reply(Response::State(Box::new(p.state.clone()))),
                            w,
                            cx,
                        );
                    })
                });
                draw(cx);
                let (_, client::Job::Command(refresh)) = rx.try_recv().unwrap() else {
                    panic!()
                };
                assert!(matches!(refresh.op, Op::Inspect));
                assert!(rx.try_recv().is_err());
                continue;
            }
            assert_eq!(choice, "allow_once");
            if req.target.turn.as_deref() == Some("new") {
                assert!(rx.try_recv().is_err());
                break;
            }
            cx.update(|w, cx| {
                panel.update(cx, |p, cx| {
                    p.receive(Update::Reply(Response::Error(TURN_CHANGED.into())), w, cx);
                    let mut refreshed = p.state.clone();
                    refreshed.turn = Some("new".into());
                    p.receive(Update::Reply(Response::State(Box::new(refreshed))), w, cx);
                })
            });
            draw(cx);
            let (_, client::Job::Command(req)) = rx.try_recv().unwrap() else {
                panic!()
            };
            assert!(matches!(req.op, Op::Inspect));
            assert!(rx.try_recv().is_err());
        }
    }
}
