//! Capture the production question tray and its surrounding composer using Metal.

use super::*;
use std::path::PathBuf;

#[derive(serde::Deserialize)]
struct Capture {
    name: String,
    provider: codex::Provider,
    request: codex::QuestionRequest,
    answers: Vec<Answer>,
    review: bool,
    theme: String,
    width: f32,
    height: f32,
    rem: f32,
}

#[derive(serde::Deserialize)]
struct Answer {
    selected: Vec<usize>,
    value: Option<String>,
}

fn captures() -> Vec<Capture> {
    if let Some(path) = std::env::var_os("GROVE_QUESTION_FIXTURES") {
        return serde_json::from_slice(&fs_err::read(PathBuf::from(path)).unwrap()).unwrap();
    }
    vec![Capture {
        name: "export".into(),
        provider: codex::Provider::Codex,
        request: export_question(),
        answers: vec![Answer {
            selected: vec![0],
            value: None,
        }],
        review: false,
        theme: "grove-dark".into(),
        width: 916.,
        height: 1080.,
        rem: 16.,
    }]
}

fn rect(bounds: gpui::Bounds<gpui::Pixels>) -> [f32; 4] {
    [
        bounds.origin.x.into(),
        bounds.origin.y.into(),
        bounds.size.width.into(),
        bounds.size.height.into(),
    ]
}

/// Set GROVE_CONFIG_DIR to an isolated profile and GROVE_QUESTION_CAPTURE_DIR to
/// the output directory. GROVE_QUESTION_FIXTURES optionally names a JSON array of
/// synthetic Capture values. Run this ignored test alone as it changes the theme.
#[test]
#[ignore = "requires macOS Metal, an isolated config and an output directory"]
fn question_gallery_native_snapshots() {
    assert!(!std::env::var_os("GROVE_CONFIG_DIR").unwrap().is_empty());
    let out = PathBuf::from(std::env::var_os("GROVE_QUESTION_CAPTURE_DIR").unwrap());
    assert!(!out.as_os_str().is_empty());
    fs_err::create_dir_all(&out).unwrap();
    let cases = captures();
    assert!(!cases.is_empty());
    let original = grove_core::theme::current();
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
    for case in cases {
        let name = &case.name;
        assert!(!name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
        cx.update(|cx| {
            assert!(grove_core::theme::set_by_name(&case.theme));
            c::sync_component_theme(cx);
            gpui_component::Theme::global_mut(cx).font_size = gpui::px(case.rem);
        });
        let mut state = snapshot();
        state.saved.provider = case.provider;
        state.status = Status::Waiting;
        state.questions.push(case.request);
        let (handle, _actions) = Handle::channel();
        let (_updates, receive) = mpsc::channel();
        let connection = Connection {
            handle,
            updates: receive.into(),
        };
        let mut retained = None;
        let window = cx
            .open_window(
                gpui::size(gpui::px(case.width), gpui::px(case.height)),
                |window, cx| {
                    window.set_rem_size(gpui::px(case.rem));
                    let session = cx.new(|cx| CodexSession::from_connection(state, connection, cx));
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
        let chat = retained.unwrap();
        cx.run_until_parked();
        cx.update_window(window.into(), |_, window, cx| {
            let _ = window.draw(cx);
            chat.update(cx, |view, cx| {
                let group = view.question_drafts.values_mut().next().unwrap();
                assert_eq!(group.questions.len(), case.answers.len(), "{name}");
                for (draft, answer) in group.questions.iter_mut().zip(case.answers) {
                    draft.selected.extend(answer.selected);
                    if let Some(value) = answer.value {
                        draft
                            .input
                            .update(cx, |input, cx| input.set_value(value, window, cx));
                    }
                }
                group.reviewing = case.review;
                cx.notify();
            });
            window.refresh();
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
        let (panel, body) = cx
            .update_window(window.into(), |_, window, cx| {
                assert_eq!(window.rem_size(), gpui::px(case.rem));
                let view = chat.read(cx);
                let group = view.question_drafts.values().next().unwrap();
                assert_eq!(group.reviewing, case.review, "{name}");
                (
                    rect(view.agent_controls_scroll.bounds()),
                    rect(group.body_scroll.bounds()),
                )
            })
            .unwrap();
        let image = cx.capture_screenshot(window.into()).unwrap();
        let scale = image.width() as f32 / case.width;
        let [x, y, w, h] = panel.map(|v| (v * scale).round() as u32);
        assert!(
            w > 0 && h > 0 && x + w <= image.width() && y + h <= image.height(),
            "{name}: {panel:?}"
        );
        let crop = image::imageops::crop_imm(&image, x, y, w, h).to_image();
        let (min, max) = crop
            .pixels()
            .fold((u8::MAX, 0u8), |(lo, hi), p| (lo.min(p[0]), hi.max(p[0])));
        assert!(max - min > 100, "blank question panel in {name}");
        image.save(out.join(format!("{name}.png"))).unwrap();
        crop.save(out.join(format!("{name}-panel.png"))).unwrap();
        let meta = json!({"viewport":[case.width,case.height], "scale":scale, "rem":case.rem,
            "theme":case.theme, "provider":case.provider, "review":case.review, "panel":panel, "body":body});
        fs_err::write(out.join(format!("{name}.json")), meta.to_string()).unwrap();
        eprintln!("{name}: {meta}");
        cx.update_window(window.into(), |_, window, _| window.remove_window())
            .unwrap();
    }
    cx.update(|cx| {
        grove_core::theme::set(original);
        c::sync_component_theme(cx);
    });
}
