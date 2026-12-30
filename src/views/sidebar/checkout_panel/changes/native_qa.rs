//! Isolated macOS Metal captures for comparison with a pinned Changes mock.
//! Supply GROVE_CHANGES_QA with reference/{wide,onepatch,block}.json, each a
//! serialized {files: Vec<FileChange>, patch: Patch} for the first file.
//! Snapshots use the production reader, pane, controls and responsive layout.
//! The fixture bypasses host discovery and Git writes.
use crate::{
    settings::SettingsState,
    theme as c,
    views::{rpx, session_pane as pane, sidebar::Sidebar, tokens::TEXT_BODY},
};
use gpui::{div, prelude::*, px, size, Context, Entity, Window};
use grove_core::diff::{FileChange, Patch};
use std::{path::PathBuf, sync::Arc};

#[derive(serde::Deserialize)]
struct Fixture {
    files: Vec<FileChange>,
    patch: Patch,
}

struct Scene {
    sidebar: Entity<Sidebar>,
    _changes: gpui::Subscription,
}

impl Render for Scene {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = self.sidebar.update(cx, |side, cx| {
            let frame = pane::Frame::new(None, f32::from(window.viewport_size().width));
            side.checkout_panel.frame = Some(frame);
            side.checkout_panel.home_pane.page = pane::Page::Changes;
            let body = side.render_changes_body("main".into(), window, cx);
            let reader = side
                .render_changes_reader(window, cx)
                .expect("selected file");
            let panel = pane::Pane {
                has_location_header: false,
                state: Some(&side.checkout_panel.home_pane),
                nav: pane::Navigation {
                    pages: pane::Pages::Home,
                    files: true,
                    chat: false,
                },
                tool: None,
                footer: None,
                frame,
            }
            .render(body, |_, _, _| {}, window, cx);
            side.render_changes_frame(reader, panel, frame, window, cx)
        });
        div()
            .size_full()
            .text_size(rpx(TEXT_BODY))
            .text_color(c::FG())
            .bg(c::BG())
            .child(content)
    }
}

#[test]
#[ignore = "requires macOS Metal, isolated config and the review fixture directory"]
fn changes_native_capture() {
    let config = std::env::var_os("GROVE_TEST_CONFIG_DIR").expect("isolated QA config");
    assert_eq!(std::env::var_os("GROVE_CONFIG_DIR"), Some(config));
    let qa = PathBuf::from(std::env::var_os("GROVE_CHANGES_QA").expect("fixture directory"));
    let out = qa.join("candidate");
    fs_err::create_dir_all(&out).unwrap();
    let mut cx = gpui::HeadlessAppContext::with_platform(
        crate::platform::test_text_system(),
        Arc::new(crate::assets::Assets),
        gpui_platform::current_headless_renderer,
    );
    cx.update(|cx| {
        gpui_component::init(cx);
        crate::fonts::register(cx).unwrap();
        cx.set_global(SettingsState::new(grove_core::storage::Store::default()));
        cx.set_global(crate::zoom::CurrentPtyDims::default());
        cx.set_global(crate::zoom::ZoomState::new(1.));
        cx.set_reduce_motion(true);
    });
    for (name, input, light, compact) in [
        ("wide", "wide", false, false),
        ("partial", "onepatch", true, false),
        ("compact", "onepatch", false, true),
        ("block", "block", true, true),
    ] {
        let Fixture { files, patch } = serde_json::from_slice(
            &fs_err::read(qa.join("reference").join(format!("{input}.json"))).unwrap(),
        )
        .unwrap();
        assert_eq!(files.iter().map(|f| f.added + f.removed).sum::<u32>(), 400);
        let path = files[0].path.clone();
        let Patch::Text { hunks, .. } = &patch else {
            panic!("expected a text patch")
        };
        let staged = hunks
            .iter()
            .enumerate()
            .map(|(i, _)| Some(input == "onepatch" && i == 0))
            .collect();
        let (width, height) = if compact { (326., 770.) } else { (698., 514.) };
        cx.update(|cx| {
            assert!(grove_core::theme::set_by_name(if light {
                c::DEFAULT_LIGHT_THEME
            } else {
                c::DEFAULT_DARK_THEME
            }));
            c::sync_component_theme(cx);
            gpui_component::Theme::global_mut(cx).font_size = px(16.);
        });
        let window = cx
            .open_window(size(px(width), px(height)), |w, cx| {
                let runtime = cx.new(crate::runtime::Runtime::new);
                let sidebar = cx.new(|cx| Sidebar::new(runtime, w, cx));
                sidebar.update(cx, |side, cx| {
                    side.dashboard_open = true;
                    side.seed_changes_qa(files, path, patch, staged, w, cx);
                });
                let scene = cx.new(|cx| Scene {
                    _changes: cx.observe(&sidebar, |_, _, cx| cx.notify()),
                    sidebar,
                });
                cx.new(|cx| {
                    gpui_component::Root::new(scene, w, cx)
                        .bordered(false)
                        .bg(c::BG())
                })
            })
            .unwrap();
        for _ in 0..4 {
            cx.run_until_parked();
            cx.update_window(window.into(), |_, w, cx| {
                w.simulate_next_frame(cx);
                let _ = w.draw(cx);
            })
            .unwrap();
        }
        let image = cx.capture_screenshot(window.into()).unwrap();
        assert_eq!(
            image.dimensions(),
            ((width * 2.) as u32, (height * 2.) as u32)
        );
        let dest = out.join(format!("{name}-retina.png"));
        image.save(&dest).unwrap();
        println!("Captured {name} in {}", dest.display());
        cx.update_window(window.into(), |_, w, _| w.remove_window())
            .unwrap();
    }
}
