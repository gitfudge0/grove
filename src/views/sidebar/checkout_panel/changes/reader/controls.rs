//! Keep navigation and the action target mounted while the file scrolls.
use super::*;
use crate::icons::icon;
use gpui_component::{
    button::Button,
    input::Input,
    menu::{DropdownMenu, PopupMenuItem},
    Disableable, Icon, Sizable,
};

fn square(
    id: &'static str,
    glyph: &str,
    label: &'static str,
    window: &Window,
    cx: &gpui::App,
) -> Button {
    components::transcript_action(id, label, false, window, cx)
        .debug_selector(move || id.into())
        .icon_only()
        .icon(
            Icon::default()
                .path(format!("icons/{glyph}.svg"))
                .size(rpx(ICON_MD)),
        )
        .tooltip(label)
        .w(rpx(CONTROL_H))
        .px_0()
        .bg(gpui::transparent_black())
        .justify_center()
}

fn header(page: &Page, window: &Window, cx: &mut Context<Sidebar>) -> gpui::Div {
    let cut = page.path.rfind('/').map_or(0, |i| i + 1);
    let (folder, file) = page.path.split_at(cut);
    div()
        .debug_selector(|| "changes-reader-header".into())
        .w_full()
        .flex()
        .items_center()
        .gap(rpx(SPACE_MD))
        .h(rpx(ROW_MIN_H))
        .flex_shrink_0()
        .pl(rpx(SPACE_2XL))
        .pr(rpx(SPACE_LG))
        .text_size(rpx(TEXT_SMALL))
        .text_color(c::FG_DIM())
        .child(icon("file", ICON_MD, c::FG_DIM()))
        .child(
            div()
                .id("changes-read-path")
                .aria_label(page.path.clone())
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .overflow_hidden()
                .text_size(rpx(TEXT_BODY))
                .child(div().min_w_0().truncate().child(folder.to_string()))
                .child(
                    div()
                        .flex_shrink_0()
                        .max_w_full()
                        .truncate()
                        .text_color(c::FG())
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .child(file.to_string()),
                ),
        )
        .when(!matches!(page.patch.as_ref(), Patch::Binary), |d| {
            d.child(
                div()
                    .flex_shrink_0()
                    .text_color(c::STATUS_SUCCESS())
                    .child(format!("+{}", page.added)),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_color(c::STATUS_ERROR())
                    .child(format!("−{}", page.removed)),
            )
        })
        .child(
            square("changes-find", "search", "Find in diff", window, cx)
                .when(page.search.is_some(), |b| b.bg(c::BG_HOVER()))
                .disabled(page.count == 0)
                .on_click(cx.listener(|this, _, window, cx| {
                    if let Some(p) = active(this) {
                        p.toggle_search(window, cx);
                    }
                })),
        )
        .child(
            square("changes-close-diff", "close", "Close diff", window, cx)
                .on_click(cx.listener(|this, _, window, cx| this.changes_close_diff(window, cx))),
        )
}

fn input(field: &Field, label: &'static str) -> gpui::Div {
    div().flex_1().min_w_0().child(
        Input::new(&field.input)
            .small()
            .text_size(rpx(TEXT_SMALL))
            .file_drop_overlay(components::file_drop_overlay())
            .aria_label(label)
            .appearance(false)
            .bordered(false)
            .focus_bordered(false)
            .p_0(),
    )
}

fn search(page: &Page, field: &Field, window: &Window, cx: &mut Context<Sidebar>) -> gpui::Div {
    let mut bar = components::search_field_well(field.focused(window, cx))
        .debug_selector(|| "changes-find-field".into())
        .h(rpx(CONTROL_H + SPACE_MD))
        .mx(rpx(SPACE_2XL))
        .mb(rpx(SPACE_LG))
        .gap(rpx(SPACE_SM))
        .pr(rpx(SPACE_XS))
        .child(input(field, "Find in this file’s diff"));
    if !field.input.read(cx).value().is_empty() {
        let current = if page.hits.is_empty() {
            0
        } else {
            page.hit + 1
        };
        bar = bar.child(
            div()
                .text_size(rpx(TEXT_MICRO))
                .text_color(c::FG_DIM())
                .child(format!("{current} / {}", page.hits.len())),
        );
    }
    for (id, glyph, label, delta) in [
        ("changes-prev-hit", "chev-up", "Previous match", -1),
        ("changes-next-hit", "chev-down", "Next match", 1),
    ] {
        bar = bar.child(
            square(id, glyph, label, window, cx)
                .disabled(page.hits.len() < 2)
                .on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(p) = active(this) {
                        p.next_match(delta, window, cx);
                        cx.notify();
                    }
                })),
        );
    }
    bar.child(
        square("changes-close-find", "close", "Close search", window, cx).on_click(cx.listener(
            |this, _, window, cx| {
                if let Some(p) = active(this) {
                    p.toggle_search(window, cx);
                }
            },
        )),
    )
}

fn navigation(
    page: &Page,
    staged: &[Option<bool>],
    busy: bool,
    spinning: bool,
    window: &Window,
    cx: &mut Context<Sidebar>,
) -> gpui::Div {
    let n = page.headers.len();
    let mut bar = div()
        .debug_selector(|| "changes-hunk-toolbar".into())
        .flex()
        .w_full()
        .flex_shrink_0()
        .items_center()
        .flex_wrap()
        .gap(rpx(SPACE_SM))
        .pl(rpx(SPACE_2XL))
        .pr(rpx(SPACE_LG))
        .pt(rpx(SPACE_XS))
        .pb(rpx(SPACE_LG + SPACE_XS))
        .text_size(rpx(TEXT_SMALL))
        .text_color(c::FG_DIM());
    if n > 1 {
        let index = page.index;
        let owner = cx.entity().downgrade();
        let patch = page.patch.clone();
        let title = format!("Hunk {} of {n}", index + 1);
        bar = bar.child(
            components::dense_disclosure_action("changes-jump-hunk", title, window, cx)
                .debug_selector(|| "changes-jump-hunk".into())
                .disabled(busy)
                .px_0()
                .child(icon("chev-down", ICON_SM, c::FG_DIM()))
                .dropdown_menu(move |menu, window, _| {
                    let mut menu = components::dropdown_menu(menu, window);
                    for (i, h) in hunks(&patch).iter().enumerate() {
                        let label = if h.header.is_empty() {
                            format!("{} · Line {}", i + 1, h.new_start)
                        } else {
                            format!("{} · {}", i + 1, h.header)
                        };
                        let owner = owner.clone();
                        let patch = patch.clone();
                        menu = menu.item(PopupMenuItem::new(label).checked(index == i).on_click(
                            move |_, _, cx| {
                                let _ = owner.update(cx, |this, cx| {
                                    if let Some(p) =
                                        active(this).filter(|p| Rc::ptr_eq(&patch, &p.patch))
                                    {
                                        p.hunk(i);
                                        cx.notify();
                                    }
                                });
                            },
                        ));
                    }
                    menu.scrollable(true)
                }),
        );
        for (id, glyph, label, delta) in [
            ("changes-prev-hunk", "chev-up", "Previous hunk", -1),
            ("changes-next-hunk", "chev-down", "Next hunk", 1),
        ] {
            let next = index.checked_add_signed(delta).filter(|&i| i < n);
            bar = bar.child(
                square(id, glyph, label, window, cx)
                    .disabled(busy || next.is_none())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let (Some(p), Some(i)) = (active(this), next) {
                            p.hunk(i);
                            cx.notify();
                        }
                    })),
            );
        }
    } else if let Some(field) = &page.jump {
        let valid = field
            .input
            .read(cx)
            .value()
            .parse::<usize>()
            .is_ok_and(|n| (1..page.count).contains(&n));
        bar = bar
            .child("Line")
            .child(
                components::compact_field_well(field.focused(window, cx))
                    .debug_selector(|| "changes-jump-line".into())
                    .h(rpx(CONTROL_H))
                    .w(rpx(ROW_MIN_H))
                    .px(rpx(SPACE_SM))
                    .when(!valid, |d| d.border_color(c::FORM_ERROR()))
                    .child(input(field, "Jump to line")),
            )
            .child(format!("of {}", page.count - 1));
    } else if page.count > 0 {
        let lines = page.added + page.removed;
        bar = bar.child(format!(
            "{lines} changed line{}",
            if lines == 1 { "" } else { "s" }
        ));
    }
    let hunk = (n > 1 && staged.len() == n).then_some(page.index);
    let status = staged
        .get(hunk.unwrap_or_default())
        .copied()
        .unwrap_or(Some(false));
    let unstage = status == Some(true);
    let verb = if unstage { "Unstage" } else { "Stage" };
    let noun = if hunk.is_some() { "hunk" } else { "file" };
    let glyph = if unstage { "minus" } else { "plus" };
    bar.child(div().flex_1()).child(
        components::dense_action_with_colors(
            "changes-stage-hunk",
            format!("{verb} {noun}"),
            c::BG_HOVER(),
            c::FG_DIM(),
            c::BG_HOVER(),
            window,
            cx,
        )
        .debug_selector(|| "changes-stage-hunk".into())
        .icon(Icon::default().path(format!("icons/{glyph}.svg")))
        .loading(spinning)
        .disabled(!spinning && (busy || status.is_none()))
        .on_click(cx.listener(move |this, _, window, cx| {
            this.changes_stage_hunk(hunk, window, cx);
        })),
    )
}

fn key(
    this: &mut Sidebar,
    event: &gpui::KeyDownEvent,
    window: &mut Window,
    cx: &mut Context<Sidebar>,
) {
    let Some(p) = active(this) else { return };
    let key = event.keystroke.key.as_str();
    let jump = p.jump.as_ref().filter(|f| f.focused(window, cx));
    let editing = jump.is_some() || p.search.as_ref().is_some_and(|f| f.focused(window, cx));
    match key {
        "escape" if jump.is_some() => p.focus.focus(window, cx),
        "escape" if p.search.is_some() => p.toggle_search(window, cx),
        "escape" => this.changes_close_diff(window, cx),
        "up" | "down" if jump.is_some() => {
            let Some(field) = jump else { return };
            let input = &field.input;
            let value = input.read(cx).value().parse::<usize>().unwrap_or(1);
            let value = value
                .saturating_add_signed(if key == "up" { -1 } else { 1 })
                .clamp(1, p.count - 1);
            input.update(cx, |input, cx| {
                let text = value.to_string();
                input.set_value(text.clone(), window, cx);
                input.set_selected_range(0..text.len(), cx);
            });
            p.jump_to(value);
        }
        _ if editing => return,
        "/" if p.search.is_none() && p.count > 0 => p.toggle_search(window, cx),
        "[" | "]" => p.hunk(
            p.index
                .saturating_add_signed(if key == "[" { -1 } else { 1 }),
        ),
        "home" => p.hunk(0),
        "end" => p.hunk(p.headers.len().saturating_sub(1)),
        "pageup" | "pagedown" | "up" | "down" if p.focus.is_focused(window) => {
            let step = if key.starts_with("page") {
                p.scroll.viewport_bounds().size.height * 0.9
            } else {
                rpx(DIFF_BODY_LINE_H).to_pixels(window.rem_size())
            };
            p.scroll
                .scroll_by(if key.ends_with("up") { -step } else { step });
            p.scrolled.set(true);
        }
        _ => return,
    }
    if key == "home" || key == "end" {
        if let Some(p) = active(this) {
            p.line = None;
            if key == "end" {
                p.scroll.scroll_to_end();
            }
            p.sync_jump(window, cx);
        }
    }
    window.prevent_default();
    cx.stop_propagation();
    cx.notify();
}

pub(super) fn view(
    page: &Page,
    staged: &[Option<bool>],
    busy: bool,
    spinning: bool,
    window: &Window,
    cx: &mut Context<Sidebar>,
) -> AnyElement {
    div()
        .id("changes-reader")
        .debug_selector(|| "changes-reader".into())
        .track_focus(&page.focus)
        .tab_index(0)
        .aria_label(format!("Diff for {}", page.path))
        .flex()
        .flex_col()
        .size_full()
        .min_h_0()
        .min_w_0()
        .overflow_hidden()
        .bg(c::BG())
        .text_color(c::FG())
        .capture_key_down(cx.listener(key))
        .child(header(page, window, cx))
        .child(navigation(page, staged, busy, spinning, window, cx))
        .when_some(page.search.as_ref(), |d, field| {
            d.child(search(page, field, window, cx))
        })
        .child(rows::body(page, staged))
        .into_any_element()
}
