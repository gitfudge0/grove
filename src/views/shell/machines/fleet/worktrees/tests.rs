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
    use gpui::{px, AppContext as _, Keystroke, MouseMoveEvent, PlatformInput};
    let mut cx = gpui::HeadlessAppContext::with_platform(
        crate::platform::test_text_system(),
        std::sync::Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        crate::views::shell::tests::init(cx);
        crate::fonts::register(cx).unwrap();
    });
    for (width, zoom, theme) in [
        (1080., 1., c::DEFAULT_DARK_THEME),
        (420., 1., c::DEFAULT_DARK_THEME),
        (1260., 1.2, c::DEFAULT_LIGHT_THEME),
        (480., 1.5, c::DEFAULT_LIGHT_THEME),
        (320., 2., c::DEFAULT_DARK_THEME),
    ] {
        cx.update(|cx| {
            cx.set_global(crate::zoom::ZoomState::new(zoom));
            ThemeState::set_by_name(cx, theme);
        });
        let window = cx
            .open_window(gpui::size(gpui::px(width), gpui::px(820.)), |w, cx| {
                let shell = cx.new(|cx| Shell::new(w, cx));
                cx.new(|cx| {
                    gpui_component::Root::new(shell, w, cx)
                        .bordered(false)
                        .bg(c::BG())
                })
            })
            .unwrap();
        cx.run_until_parked();
        let page = cx
            .update_window(window.into(), |_, w, cx| {
                let page = cx.new(|cx| fixture(w, cx));
                fleet(cx)
                    .unwrap()
                    .update(cx, |_, cx| cx.emit(Navigate::Worktrees(Some(page.clone()))));
                page
            })
            .unwrap();
        for step in [
            "list", "hover", "keyboard", "scroll", "filter", "project", "create", "remove", "long",
            "loading",
        ] {
            if width == 320. && !matches!(step, "list" | "long" | "project") {
                continue;
            }
            cx.update_window(window.into(), |_, w, cx| {
                if matches!(step, "hover" | "keyboard") {
                    let x = ((width - 800. * zoom) / 2.).max(0.) + 54. * zoom;
                    let y = if width / zoom >= 948. { 28. } else { 68. };
                    let position = if step == "hover" {
                        gpui::point(px(x), px(y * zoom))
                    } else {
                        gpui::point(px(0.), px(0.))
                    };
                    w.dispatch_event(PlatformInput::MouseMove(MouseMoveEvent {
                        position,
                        ..Default::default()
                    }),cx);
                    if step == "keyboard" {
                        for _ in 0..2 {
                            w.dispatch_keystroke(Keystroke::parse("shift-tab").unwrap(), cx);
                        }
                    }
                }
                page.update(cx, |s, cx| {
                    match step {
                        "scroll" => {
                            s.search.read(cx).focus_handle(cx).focus(w, cx);
                            s.scroll.scroll_to_item_strict(10, gpui::ScrollStrategy::Top);
                        }
                        "filter" => s
                            .search
                            .update(cx, |i, cx| i.replace_all("installation", w, cx)),
                        "project" => s.show(Sheet::Projects, w, cx),
                        "create" => {
                            s.cancel(w, cx);
                            s.show(Sheet::Create(s.projects[1].trees[0].clone()), w, cx);
                            s.revision = Some("revision".into());
                            s.name
                                .update(cx, |i, cx| i.set_value("sidebar polish", w, cx));
                        }
                        "remove" => {
                            s.cancel(w, cx);
                            s.show(Sheet::Remove(s.projects[1].trees[1].clone()), w, cx);
                            s.revision = Some("revision".into());
                        }
                        "long" => {
                            s.cancel(w, cx);
                            s.search.update(cx, |i, cx| i.replace_all("", w, cx));
                            s.selected = Some(s.projects[0].root.clone());
                            s.projects[0].name = "A project with a long name and multiple checkout directories".into();
                            s.projects[0].trees[2].branch = "fix/very-long-branch-name-that-must-yield-to-the-fixed-action-columns".into();
                            s.stats.insert(s.projects[0].trees[2].clone(), None);
                        }
                        "loading" => {
                            s.stats.clear();
                            s.loading = Some((s.projects[0].trees[0].clone(), cx.spawn(async |_, _| {})));
                        }
                        _ => {}
                    }
                    cx.notify();
                });
            })
            .unwrap();
            for _ in 0..2 {
                cx.run_until_parked();
                cx.update_window(window.into(), |_, w, cx| {
                    w.simulate_next_frame(cx);
                    let _ = w.draw(cx);
                })
                .unwrap();
            }
            cx.capture_screenshot(window.into())
                .unwrap()
                .save(std::env::temp_dir().join(format!("grove-wt-{width}-{step}.png")))
                .unwrap();
        }
        cx.update_window(window.into(), |_, w, _| w.remove_window())
            .unwrap();
    }
}

fn draw(cx: &mut gpui::VisualTestContext) {
    cx.run_until_parked();
    cx.update(|w, cx| {
        let _ = w.draw(cx);
    });
}

fn connect(w: &mut Window, cx: &mut App) -> (Entity<Fleet>, mpsc::Receiver<(u64, client::Job)>) {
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
    hub.update(cx, |f, cx| {
        f.clients.insert("test".into(), panel);
        f.selected = Some("test".into());
        f.choices.insert(
            "test".into(),
            Choice {
                target: current,
                ..Default::default()
            },
        );
        cx.notify();
    });
    (hub, rx)
}

fn click(cx: &mut gpui::VisualTestContext, id: &'static str) {
    let bounds = cx
        .debug_bounds(id)
        .unwrap_or_else(|| panic!("missing {id}"));
    cx.simulate_click(bounds.center(), gpui::Modifiers::default());
    draw(cx);
}

#[gpui::test]
fn worktrees_header_and_rows_clear_window_controls_at_each_width(cx: &mut gpui::TestAppContext) {
    use gpui::{px, size};
    cx.update(crate::views::shell::tests::init);
    let (shell, cx) = cx.add_window_view(Shell::new);
    let page = cx.update(|w, cx| {
        let page = cx.new(|cx| fixture(w, cx));
        page.update(cx, |m, _| {
            m.projects[0].name = "An exceptionally long project name that has to truncate".into();
            m.selected = Some(m.projects[0].root.clone());
        });
        fleet(cx)
            .unwrap()
            .update(cx, |_, cx| cx.emit(Navigate::Worktrees(Some(page.clone()))));
        page
    });
    for (width, zoom) in [
        (1280., 1.),
        (948., 1.),
        (947., 1.),
        (1280., 1.5),
        (560., 1.),
        (420., 1.),
        (320., 2.),
        (480., 1.5),
    ] {
        cx.update(|_, cx| cx.set_global(crate::zoom::ZoomState::new(zoom)));
        cx.simulate_resize(size(px(width), px(if zoom == 2. { 1400. } else { 850. })));
        draw(cx);
        let mut bounds = |id| {
            cx.debug_bounds(id)
                .unwrap_or_else(|| panic!("missing {id} at {width}/{zoom}"))
        };
        let back = bounds("worktree-back");
        let title = bounds("worktree-title");
        let refresh = bounds("reload-worktrees");
        let search = bounds("worktree-search");
        let picker = bounds("filter-projects");
        let caption = bounds("caption-host");
        let new = bounds("worktree-new-0-false");
        let path = bounds("worktree-path-1");
        let changes = bounds("worktree-stat-1");
        let current = bounds("worktree-action-1");
        let use_main = bounds("worktree-use-2");
        let remove = bounds("worktree-remove-3");
        assert_eq!(back.left(), search.left());
        assert!(title.right() < refresh.left());
        if width / zoom < 315. {
            assert!(back.bottom() < title.top());
            assert!(path.bottom() <= changes.top() && changes.bottom() <= current.top());
            assert!(
                back.right() <= search.right(),
                "Back {back:?} exceeded the search column {search:?} at {width}px and {zoom}×"
            );
        } else {
            assert!(back.right() < title.left());
            assert_eq!(back.center().y, refresh.center().y);
        }
        assert_eq!(refresh.right(), picker.right());
        assert_eq!(new.right(), refresh.right());
        assert_eq!(remove.right(), refresh.right());
        assert_eq!(search.size.height, picker.size.height);
        assert!(!picker.intersects(&search));
        assert!(search.bottom() < new.top() && picker.bottom() < new.top());
        if width / zoom >= MODAL_W_SM {
            assert_eq!(search.top(), picker.top());
            assert!(search.size.width >= px(240. * zoom));
        } else {
            assert_eq!(search.left(), picker.left());
            assert_eq!(search.right(), picker.right());
        }
        if width / zoom < MODAL_W_LG {
            assert!(changes.top() >= path.bottom());
        } else {
            assert!(changes.left() > path.right());
        }
        assert_eq!(current.center().x, use_main.center().x);
        assert!(cx.debug_bounds("worktree-remove-1").is_none());
        assert!(cx.debug_bounds("worktree-remove-2").is_none());
        if cfg!(target_os = "macos") && width / zoom >= 948. {
            assert!(caption.right() < back.left());
            assert_eq!(
                cx.debug_bounds("window-close").unwrap().center().y,
                back.center().y
            );
            let drag = cx.debug_bounds("mac-titlebar-drag-region").unwrap();
            for (pos, draggable) in [
                (drag.center(), true),
                (back.center(), false),
                (refresh.center(), false),
            ] {
                cx.simulate_mouse_down(pos, MouseButton::Left, gpui::Modifiers::default());
                assert_eq!(
                    cx.update(|_, cx| shell.read(cx).mac_titlebar_press.is_some()),
                    draggable
                );
                cx.simulate_mouse_up(
                    search.center(),
                    MouseButton::Left,
                    gpui::Modifiers::default(),
                );
            }
        } else {
            assert!(back.top() >= caption.bottom());
        }
    }
    click(cx, "worktree-diff-1");
    assert!(cx.update(|_, cx| matches!(page.read(cx).sheet, Some(Sheet::Files(..)))));
    cx.simulate_keystrokes("escape");
    draw(cx);
    assert!(cx.debug_bounds("worktree-header").is_some());
    click(cx, "filter-projects");
    let sheet = cx.debug_bounds("worktree-dialog").unwrap();
    assert!(sheet.top() >= cx.debug_bounds("caption-host").unwrap().bottom());
}

#[gpui::test]
fn worktrees_back_and_escape_restore_picker_and_unsent_draft(cx: &mut gpui::TestAppContext) {
    cx.update(crate::views::shell::tests::init);
    let (shell, cx) = cx.add_window_view(Shell::new);
    let (hub, _rx) = cx.update(connect);
    cx.update(|_, cx| {
        use crate::entities::provider_updates::ProviderRow;
        use grove_core::provider_updates::{Installer, ProviderStatus};
        let updates = shell.read(cx).runtime.read(cx).provider_updates.clone();
        let rows = [Agent::Codex, Agent::Claude]
            .into_iter()
            .map(|agent| ProviderRow {
                status: ProviderStatus {
                    agent,
                    installed: Some("1.0.0".into()),
                    latest: Some("1.1.0".into()),
                    executable: None,
                    error: None,
                    installer: Installer::External {
                        guidance: String::new(),
                    },
                },
                checking: false,
                updating: false,
                updated: false,
                update_verified: false,
                last_success: Some(1),
                error: None,
            })
            .collect();
        updates.update(cx, |u, cx| u.set_rows_for_test(rows, cx));
    });
    draw(cx);
    click(cx, "codex-composer-input");
    cx.simulate_input("Keep this worktree draft");
    for exit in ["pointer", "keyboard", "escape"] {
        click(cx, "remote-tree");
        // Manage checkout and worktrees is the last item in the real picker.
        cx.simulate_keystrokes("up enter");
        draw(cx);
        let page = cx.update(|w, cx| {
            let page = shell.read(cx).worktrees.clone().expect("Worktrees opened");
            assert!(page.read(cx).search.read(cx).focus_handle(cx).is_focused(w));
            page
        });
        for id in [
            "app-header",
            "sidebar-toggle",
            "header-workspace",
            "status-mark-provider-update-notice-status",
        ] {
            assert!(cx.debug_bounds(id).is_none(), "{id} overlaid Worktrees");
        }
        assert!(cx.debug_bounds("window-close").is_some());
        #[cfg(target_os = "linux")]
        {
            window_chrome::TEST_CAPTION.set(Caption::Reveal);
            cx.update(|w, _| w.refresh());
            draw(cx);
            assert!(cx.debug_bounds("window-close").is_none());
            cx.simulate_keystrokes("alt-space");
            draw(cx);
            assert!(cx.debug_bounds("window-close").is_some());
            cx.simulate_keystrokes("escape");
            draw(cx);
            assert!(cx.debug_bounds("window-close").is_none());
            assert!(cx.debug_bounds("worktree-header").is_some());
            window_chrome::TEST_CAPTION.set(Caption::Persistent);
        }
        match exit {
            "pointer" => click(cx, "worktree-back"),
            "keyboard" => {
                cx.simulate_keystrokes("shift-tab shift-tab");
                draw(cx);
                // GPUI buttons activate on release. simulate_keystrokes sends key-down only.
                cx.simulate_keystrokes("enter");
                cx.simulate_event(gpui::KeyUpEvent {
                    keystroke: gpui::Keystroke::parse("enter").unwrap(),
                });
            }
            _ => {
                cx.simulate_input("release desktop");
                cx.update(|_, cx| {
                    assert_eq!(
                        page.read(cx).search.read(cx).value().as_ref(),
                        "release desktop"
                    );
                });
                click(cx, "filter-projects");
                assert!(cx.debug_bounds("worktree-dialog").is_some());
                cx.simulate_keystrokes("shift-tab tab");
                cx.update(|w, cx| assert!(page.read(cx).dialog_focus.contains_focused(w, cx)));
                cx.simulate_keystrokes("escape");
                draw(cx);
                assert!(cx.debug_bounds("worktree-dialog").is_none());
                assert!(cx.debug_bounds("worktree-header").is_some());
                cx.simulate_keystrokes("escape");
            }
        }
        draw(cx);
        cx.update(|w, cx| {
            let shell = shell.read(cx);
            assert!(
                shell.worktrees.is_none(),
                "{exit} did not return to Composer"
            );
            assert!(
                hub.read(cx).checkout_focus.is_focused(w),
                "lost {exit} focus"
            );
            assert_eq!(
                shell
                    .sidebar
                    .read(cx)
                    .dashboard_draft_for_test(cx)
                    .as_deref(),
                Some("Keep this worktree draft")
            );
            assert_eq!(
                hub.read(cx).choices["test"].target.checkout,
                "~/Worktrees/grove/remote-connections"
            );
        });
        assert!(cx.debug_bounds("app-header").is_some());
        assert!(cx
            .debug_bounds("status-mark-provider-update-notice-status")
            .is_some());
    }
}

#[gpui::test]
fn worktrees_check_one_visible_row_at_a_time_and_keep_project_actions(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(crate::views::shell::tests::init);
    let (_shell, cx) = cx.add_window_view(Shell::new);
    let (page, rx) = cx.update(|w, cx| {
        let (hub, rx) = connect(w, cx);
        let panel = hub.read(cx).clients["test"].clone();
        panel.update(cx, |p, _| p.state.history_support = true);
        let current = hub.read(cx).choices["test"].target.clone();
        let page = cx.new(|cx| Manager::new("test".into(), panel, current, w, cx));
        hub.update(cx, |_, cx| cx.emit(Navigate::Worktrees(Some(page.clone()))));
        (page, rx)
    });
    draw(cx);
    let action = cx.debug_bounds("worktree-action-1").unwrap();
    let heading = cx.debug_bounds("worktree-new-0-false").unwrap();
    let (_, client::Job::HomeBrowse(target, Browse::WorkingFiles, tx)) = rx.try_recv().unwrap()
    else {
        panic!("expected to check the current checkout")
    };
    assert_eq!(target.checkout, "~/Worktrees/grove/remote-connections");
    assert!(rx.try_recv().is_err());
    assert!(cx
        .debug_bounds("session-spinner-phase-worktree-1-0")
        .is_some());
    assert!(cx.debug_bounds("status-mark-worktree-2").is_some());
    assert!(tx
        .send(CheckoutPage {
            text: "[]".into(),
            ..Default::default()
        })
        .is_ok());
    draw(cx);
    assert!(cx
        .debug_bounds("session-spinner-phase-worktree-1-0")
        .is_none());
    assert!(cx
        .debug_bounds("session-spinner-phase-worktree-2-0")
        .is_some());
    assert_eq!(cx.debug_bounds("worktree-action-1"), Some(action));
    cx.update(|_, cx| {
        page.update(cx, |m, cx| {
            m.scroll
                .scroll_to_item_strict(10, gpui::ScrollStrategy::Top);
            cx.notify();
        });
    });
    draw(cx);
    assert_eq!(cx.debug_bounds("worktree-new-1-true"), Some(heading));
    click(cx, "filter-projects");
    cx.simulate_input("website");
    draw(cx);
    click(cx, "worktree-project-2");
    cx.update(|w, cx| {
        assert_eq!(page.read(cx).selected.as_deref(), Some("~/Sandbox/website"));
        assert!(page.read(cx).search.read(cx).focus_handle(cx).is_focused(w));
    });
    assert_eq!(cx.debug_bounds("worktree-new-1-false"), Some(heading));
    assert!(cx.debug_bounds("worktree-new-0-false").is_none());
}

#[gpui::test]
fn manager_preserves_current_choice_until_use(cx: &mut gpui::TestAppContext) {
    cx.update(crate::views::shell::tests::init);
    let (_shell, cx) = cx.add_window_view(Shell::new);
    cx.run_until_parked();
    let (page, hub, rx) = cx.update(|w, cx| {
        let (hub, rx) = connect(w, cx);
        let panel = hub.read(cx).clients["test"].clone();
        let current = hub.read(cx).choices["test"].target.clone();
        let page = cx.new(|cx| Manager::new("test".into(), panel, current, w, cx));
        hub.update(cx, |_, cx| cx.emit(Navigate::Worktrees(Some(page.clone()))));
        (page, hub, rx)
    });
    cx.run_until_parked();
    cx.update(|w, cx| {
        page.update(cx, |s, cx| {
            let target = s.projects[1].trees[0].clone();
            s.review(Sheet::Create(target), w, cx);
        });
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
        });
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
        });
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
            cx.notify();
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
        });
    });
    cx.run_until_parked();
}

#[gpui::test]
fn picker_reviews_without_switching_and_requires_discard(cx: &mut gpui::TestAppContext) {
    use crate::remote::picker::Review;
    cx.update(crate::views::shell::tests::init);
    let (_shell, cx) = cx.add_window_view(Shell::new);
    let (hub, rx) = cx.update(connect);
    cx.update(|_, cx| {
        hub.read(cx).clients["test"]
            .clone()
            .update(cx, |p, _| p.state.picker_support = true);
    });
    draw(cx);
    click(cx, "remote-tree");
    draw(cx);
    assert!(cx.debug_bounds("picker-remove-0").is_none());
    assert_eq!(
        cx.debug_bounds("picker-row-1").unwrap().size.height,
        gpui::px(MENU_ROW_H)
    );
    click(cx, "picker-remove-1");
    let (_, client::Job::Picker(req, tx)) = rx.try_recv().unwrap() else {
        panic!()
    };
    assert!(matches!(req.op, Op::Repository(Repo::PickerInspect)));
    let review = Review {
        branch: "feat/remote-connections".into(),
        revision: "verified".into(),
        changed: 1,
        untracked: 0,
        ignored: 0,
        bases: vec![],
        sessions: vec![],
    };
    assert!(tx.send(Response::PickerReview(review.clone())).is_ok());
    draw(cx);
    click(cx, "picker-submit");
    assert!(rx.try_recv().is_err());
    click(cx, "picker-discard");
    click(cx, "picker-submit");
    let (_, client::Job::Picker(delete, tx)) = rx.try_recv().unwrap() else {
        panic!()
    };
    assert_eq!(delete.target.checkout, req.target.checkout);
    assert!(matches!(delete.op,Op::Repository(Repo::PickerRemove(r,true)) if r==review));
    cx.update(|_, cx| {
        assert_eq!(
            hub.read(cx).choices["test"].target.checkout,
            req.target.checkout
        );
    });
    assert!(tx
        .send(Response::PickerDone(req.target.project.clone()))
        .is_ok());
    draw(cx);
    cx.update(|_, cx| {
        assert_eq!(
            hub.read(cx).choices["test"].target.checkout,
            req.target.project
        );
    });
}

#[gpui::test]
fn picker_creation_preserves_base_across_retry_and_selects_on_success(
    cx: &mut gpui::TestAppContext,
) {
    use crate::remote::picker::Base;
    cx.update(crate::views::shell::tests::init);
    let (_shell, cx) = cx.add_window_view(Shell::new);
    let (hub, rx) = cx.update(connect);
    cx.update(|_, cx| {
        hub.read(cx).clients["test"]
            .clone()
            .update(cx, |p, _| p.state.picker_support = true);
    });
    let bases = vec![
        Base {
            name: "topic".into(),
            sha: "1234567".into(),
        },
        Base {
            name: "main".into(),
            sha: "56789ab".into(),
        },
    ];
    let reply = |response: Response| {
        let (_, client::Job::Picker(req, tx)) = rx.try_recv().unwrap() else {
            panic!()
        };
        assert!(tx.send(response).is_ok());
        req.op
    };
    draw(cx);
    click(cx, "remote-tree");
    draw(cx);
    click(cx, "picker-new");
    assert!(matches!(
        reply(Response::PickerBases(bases.clone())),
        Op::Repository(Repo::PickerBases)
    ));
    draw(cx);
    cx.simulate_input("sidebar polish");
    draw(cx);
    click(cx, "picker-base");
    click(cx, "picker-base-1");
    click(cx, "picker-submit");
    assert!(
        matches!(reply(Response::Error("Busy".into())),Op::Repository(Repo::PickerCreate(name,b)) if name=="sidebar polish" && b==bases[1])
    );
    draw(cx);
    click(cx, "picker-retry");
    reply(Response::PickerBases(bases.clone()));
    draw(cx);
    click(cx, "picker-submit");
    assert!(
        matches!(reply(Response::PickerDone("/new-tree".into())),Op::Repository(Repo::PickerCreate(_,b)) if b==bases[1])
    );
    draw(cx);
    cx.update(|_, cx| assert_eq!(hub.read(cx).choices["test"].target.checkout, "/new-tree"));
}
