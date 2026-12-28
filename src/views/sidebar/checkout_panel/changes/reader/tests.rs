use super::*;
use grove_core::diff::Line;

struct Scene {
    sidebar: Entity<Sidebar>,
    name: &'static str,
    patch: Rc<Patch>,
    _changes: gpui::Subscription,
}

impl Render for Scene {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sidebar.update(cx, |side, cx| {
            render(
                &mut side.checkout_panel.changes.reader,
                self.name,
                self.patch.clone(),
                &vec![Some(false); hunks(&self.patch).len()],
                Activity::default(),
                window,
                cx,
            )
        })
    }
}

fn patch(starts: &[u32], count: u32) -> Rc<Patch> {
    Rc::new(Patch::Text {
        hunks: starts
            .iter()
            .map(|&start| Hunk {
                old_start: start,
                new_start: start,
                header: format!("Section {start}"),
                lines: (start..start + count)
                    .map(|n| Line {
                        kind: LineKind::Add,
                        old_no: None,
                        new_no: Some(n),
                        text: format!("peer_{n} = true"),
                    })
                    .collect(),
            })
            .collect(),
        no_newline_at_eof: false,
    })
}

fn draw(cx: &mut gpui::VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.simulate_next_frame(cx);
        let _ = window.draw(cx);
    });
}

#[gpui::test]
fn large_diff_restores_the_reading_anchor_after_a_partial_commit(cx: &mut gpui::TestAppContext) {
    cx.update(|cx| {
        gpui_component::init(cx);
        cx.set_global(crate::settings::SettingsState::new(
            grove_core::storage::Store::default(),
        ));
        cx.set_global(crate::zoom::CurrentPtyDims::default());
        cx.set_global(crate::zoom::ZoomState::new(1.0));
        cx.set_reduce_motion(true);
        crate::theme::sync_component_theme(cx);
    });
    let (scene, cx) = cx.add_window_view(|window, cx| {
        let runtime = cx.new(crate::runtime::Runtime::new);
        let sidebar = cx.new(|cx| Sidebar::new(runtime, window, cx));
        let changes = cx.observe(&sidebar, |_, _, cx| cx.notify());
        Scene {
            sidebar,
            name: "peers.toml",
            patch: patch(&[1, 301], 200),
            _changes: changes,
        }
    });
    cx.simulate_resize(gpui::size(px(380.), px(410.)));
    draw(cx);
    assert!(cx.debug_bounds("changes-line-1").is_some());
    assert!(cx.debug_bounds("changes-line-401").is_none());

    let body = cx.debug_bounds("changes-diff-body").unwrap();
    cx.simulate_event(gpui::ScrollEvent {
        position: body.center(),
        delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-160.))),
        ..Default::default()
    });
    draw(cx);
    assert!(cx.debug_bounds("changes-line-1").is_none());
    assert_eq!(cx.debug_bounds("changes-diff-body"), Some(body));

    let find = cx.debug_bounds("changes-find").unwrap();
    cx.simulate_click(find.center(), gpui::Modifiers::default());
    draw(cx);
    cx.simulate_input("peer_498");
    draw(cx);
    assert!(cx.debug_bounds("changes-line-399").is_some());
    assert!(cx.debug_bounds("changes-line-1").is_none());

    scene.update(cx, |s, cx| {
        s.name = "single.toml";
        s.patch = patch(&[1], 400);
        cx.notify();
    });
    draw(cx);
    assert!(cx.debug_bounds("changes-find-field").is_none());
    assert!(cx.debug_bounds("changes-line-1").is_some());
    let jump = cx.debug_bounds("changes-jump-line").unwrap();
    cx.simulate_click(jump.center(), gpui::Modifiers::default());
    draw(cx);
    cx.simulate_input("399");
    draw(cx);
    cx.simulate_keystrokes("down");
    draw(cx);
    assert!(cx.debug_bounds("changes-line-400").is_some());
    assert!(cx.debug_bounds("changes-line-1").is_none());

    scene.update(cx, |s, cx| {
        s.name = "peers.toml";
        s.patch = patch(&[301], 200);
        cx.notify();
    });
    draw(cx);
    scene.read_with(cx, |s, cx| {
        let p = s
            .sidebar
            .read(cx)
            .checkout_panel
            .changes
            .reader
            .active
            .as_ref()
            .unwrap();
        assert_eq!(p.index, 0);
        assert_eq!(p.hits.len(), 1);
        assert_eq!(p.hits[0].row, 198);
    });
    assert!(cx.debug_bounds("changes-find-field").is_some());
    assert!(cx.debug_bounds("changes-line-198").is_some());
    assert!(cx.debug_bounds("changes-line-1").is_none());
}
