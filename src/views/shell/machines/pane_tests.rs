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
fn connected_hover_is_scoped_to_the_session_page(cx: &mut gpui::TestAppContext) {
    use gpui::AppContext as _;
    cx.update(super::super::tests::init);
    let (panel, cx) = cx.add_window_view(|w, cx| {
        let runtime = cx.new(crate::runtime::Runtime::new);
        let service = cx.new(|cx| Service::new(Host::load().unwrap(), runtime, cx));
        let mut view = Machines::new(service, false, w, cx);
        populate(&mut view, Provider::Claude, w, cx);
        view.set_session_width(1100.);
        view.fixture_child(cx);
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
    let tab = cx.debug_bounds("session-tab-changes").unwrap();
    cx.simulate_click(tab.center(), gpui::Modifiers::default());
    draw(cx);
    assert!(cx.debug_bounds("session-page-changes").is_some());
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
        let window = cx
            .open_window(size(px(width), px(850.)), |w, cx| {
                let runtime = cx.new(crate::runtime::Runtime::new);
                let service = cx.new(|cx| Service::new(Host::load().unwrap(), runtime, cx));
                let view = cx.new(|cx| Machines::new(service, false, w, cx));
                view.update(cx, |p, cx| {
                    populate(p, provider, w, cx);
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
