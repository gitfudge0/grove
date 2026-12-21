use super::*;

fn sample() -> (State, Target) {
    let mut s = State::default();
    let names = [
        "website",
        "grove",
        "grove-server",
        "mobile",
        "infra",
        "design-system",
        "docs",
        "cli",
        "desktop-kit",
        "integrations",
        "analytics",
        "agent-runtime",
    ];
    for name in names {
        let root = format!("~/Sandbox/{name}");
        s.projects.push(root.clone());
        let mut rows = vec![(root.clone(), "main".into())];
        for branch in [
            "feat/remote-connections",
            "fix/sidebar-focus",
            "design/dark-mode",
            "release/desktop",
            "docs/installation",
        ] {
            rows.push((
                format!(
                    "~/Worktrees/{name}/{}",
                    branch.split('/').next_back().unwrap()
                ),
                branch.into(),
            ));
        }
        s.checkouts.insert(root, rows);
    }
    (
        s,
        Target {
            project: "~/Sandbox/grove".into(),
            checkout: "~/Worktrees/grove/remote-connections".into(),
            ..Default::default()
        },
    )
}

#[test]
fn current_checkout_precedes_main_without_losing_project_identity() {
    let (state, current) = sample();
    let list = inventory(&state, &current);
    assert_eq!(list.len(), 12);
    assert_eq!(list.iter().map(|p| p.trees.len()).sum::<usize>(), 72);
    assert!(list[0].trees[0].matches(&current));
    assert!(list[0].trees[1].main());
    assert_eq!(list[1].name, "website");
    assert!(list[1].trees[0].main());
    assert!(!list[1].trees[1].matches(&current));
}

#[cfg(target_os = "macos")]
fn fixture(w: &mut Window, cx: &mut Context<Manager>) -> Manager {
    let (state, current) = sample();
    let mut m = Manager::build("fixture".into(), current, w, cx);
    m.projects = inventory(&state, &m.current);
    for (i, t) in m.projects.iter().flat_map(|p| &p.trees).enumerate() {
        let files = if i % 3 == 0 {
            vec![FileChange {
                path: "src/main.rs".into(),
                status: grove_core::diff::Status::Modified,
                added: 55,
                removed: 35,
            }]
        } else {
            vec![]
        };
        m.stats.insert(t.clone(), Some(Rc::new(files)));
    }
    m
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "Requires macOS Metal"]
fn worktree_manager_snapshots() {
    use gpui::AppContext as _;
    let mut cx = gpui::HeadlessAppContext::with_platform(
        crate::platform::test_text_system(),
        std::sync::Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::fonts::register(cx).unwrap();
        c::sync_component_theme(cx);
        cx.set_reduce_motion(true);
    });
    for width in [1080., 420.] {
        let mut page = None;
        let window = cx
            .open_window(gpui::size(gpui::px(width), gpui::px(820.)), |w, cx| {
                w.set_rem_size(gpui::px(16.));
                let m = cx.new(|cx| fixture(w, cx));
                page = Some(m.clone());
                cx.new(|cx| {
                    gpui_component::Root::new(m, w, cx)
                        .bordered(false)
                        .bg(c::BG())
                })
            })
            .unwrap();
        let page = page.unwrap();
        for step in ["list", "scroll", "filter", "project", "create", "remove"] {
            cx.update_window(window.into(), |_, w, cx| {
                page.update(cx, |s, cx| {
                    match step {
                        "scroll" => s
                            .scroll
                            .scroll_to_item_strict(10, gpui::ScrollStrategy::Top),
                        "filter" => s
                            .search
                            .update(cx, |i, cx| i.set_value("installation", w, cx)),
                        "project" => s.show(Sheet::Projects, w, cx),
                        "create" => {
                            s.show(Sheet::Create(s.projects[1].trees[0].clone()), w, cx);
                            s.revision = Some("revision".into());
                            s.name
                                .update(cx, |i, cx| i.set_value("sidebar polish", w, cx));
                        }
                        "remove" => {
                            s.show(Sheet::Remove(s.projects[1].trees[1].clone()), w, cx);
                            s.revision = Some("revision".into())
                        }
                        _ => {}
                    }
                    cx.notify()
                });
            })
            .unwrap();
            cx.run_until_parked();
            cx.update_window(window.into(), |_, w, cx| {
                let _ = w.draw(cx);
            })
            .unwrap();
            cx.capture_screenshot(window.into())
                .unwrap()
                .save(std::env::temp_dir().join(format!("grove-wt-{width}-{step}.png")))
                .unwrap();
        }
    }
}

#[gpui::test]
fn manager_preserves_current_choice_until_use(cx: &mut gpui::TestAppContext) {
    cx.update(crate::views::shell::tests::init);
    let (_shell, cx) = cx.add_window_view(Shell::new);
    cx.run_until_parked();
    let (page, hub, rx) = cx.update(|w, cx| {
        let hub = fleet(cx).unwrap();
        let service = hub.read(cx).service.clone();
        let panel = cx.new(|cx| Machines::new(service, false, w, cx));
        let (tx, rx) = mpsc::sync_channel(12);
        let (mut state, mut current) = sample();
        state.generation = "test".into();
        current.generation = state.generation.clone();
        panel.update(cx, |p, _| {
            p.online = true;
            p.worker = Some(tx);
            p.state = state;
            p.access = Access::Development;
            p.key = "test".into();
        });
        hub.update(cx, |f, _| {
            f.clients.insert("test".into(), panel.clone());
            f.selected = Some("test".into());
            f.choices.insert(
                "test".into(),
                Choice {
                    target: current.clone(),
                    ..Default::default()
                },
            );
        });
        let page = cx.new(|cx| Manager::new("test".into(), panel, current, w, cx));
        hub.update(cx, |_, cx| cx.emit(Navigate::Worktrees(Some(page.clone()))));
        (page, hub, rx)
    });
    cx.run_until_parked();
    cx.update(|w, cx| {
        page.update(cx, |s, cx| {
            let target = s.projects[1].trees[0].clone();
            s.review(Sheet::Create(target), w, cx);
        })
    });
    let (_, client::Job::WorktreeRevision(target, tx)) = rx.try_recv().unwrap() else {
        panic!("expected revision read")
    };
    assert_eq!(target.project, "~/Sandbox/website");
    assert_eq!(target.checkout, target.project);
    tx.send(Ok("checked".into())).unwrap();
    cx.run_until_parked();
    cx.update(|w, cx| {
        page.update(cx, |s, cx| {
            assert_eq!(s.revision.as_deref(), Some("checked"));
            s.cancel(w, cx);
            assert!(s.revision.is_none());
            assert!(hub.read(cx).choices["test"].target == s.current);
            let target = s.projects[1].trees[2].clone();
            s.review(Sheet::Remove(target), w, cx);
        })
    });
    let (_, client::Job::WorktreeRevision(checkout, send)) = rx.try_recv().unwrap() else {
        panic!("missing removal review")
    };
    assert_eq!(checkout.checkout, "~/Worktrees/website/sidebar-focus");
    send.send(Ok("reviewed".into())).unwrap();
    cx.run_until_parked();
    cx.update(|_, cx| {
        page.update(cx, |s, cx| {
            s.submit(cx);
            s.submit(cx);
        })
    });
    let (_, client::Job::Command(request)) = rx.try_recv().unwrap() else {
        panic!("missing removal request")
    };
    assert!(matches!(request.op, Op::Repository(Repo::Remove)));
    assert_eq!(request.target.checkout, checkout.checkout);
    assert_eq!(request.target.revision, "reviewed");
    assert!(rx.try_recv().is_err());
    cx.update(|w, cx| {
        let panel = hub.read(cx).clients["test"].clone();
        panel.update(cx, |p, cx| {
            p.receive(
                Update::Reply(Response::Error("Close sessions first".into())),
                w,
                cx,
            );
            cx.notify()
        });
    });
    cx.run_until_parked();
    cx.update(|w, cx| {
        page.update(cx, |s, cx| {
            assert!(!s.waiting);
            assert!(s.notice.contains("Close sessions first"), "{}", s.notice);
            let target = s.projects[1].trees[2].clone();
            s.choose(&target, w, cx);
            assert!(target.matches(&hub.read(cx).choices["test"].target));
        })
    });
    cx.run_until_parked();
}
