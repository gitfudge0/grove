//! The list virtualizes variable-height hunk headers and fixed-height lines.
//! Horizontal panning belongs to the enclosing viewport, never to a row.
use super::*;
use grove_core::diff::Line;

const GUTTER: f32 = 31.;
const SIGN: f32 = 22.;
const LINE_INSET: f32 = GUTTER * 2. + SIGN;

fn measure(text: &str, window: &Window) -> Pixels {
    let mut run = window.text_style().to_run(text.len());
    run.font.family = crate::fonts::UI_FAMILY.into();
    let size = rpx(TEXT_CODE_SMALL).to_pixels(window.rem_size());
    window
        .text_system()
        .shape_line(text.to_owned().into(), size, &[run], None)
        .width()
}

pub(super) fn width(hunks: &[Hunk], window: &Window) -> Pixels {
    let text = hunks
        .iter()
        .flat_map(|h| &h.lines)
        .map(|line| measure(&line.text, window))
        .max()
        .unwrap_or_default();
    text + rpx(LINE_INSET + SPACE_2XL).to_pixels(window.rem_size())
}

pub(super) fn match_pan(
    line: &Line,
    bytes: &Range<usize>,
    viewport: Pixels,
    window: &Window,
) -> Pixels {
    let x = rpx(LINE_INSET).to_pixels(window.rem_size());
    let end = x + measure(&line.text[..bytes.end], window);
    if end <= viewport {
        return px(0.);
    }
    let start = x + measure(&line.text[..bytes.start], window);
    (end - viewport + rpx(SPACE_2XL).to_pixels(window.rem_size())).min(start)
}

fn number(value: Option<u32>) -> gpui::Div {
    div()
        .w(rpx(GUTTER))
        .flex_shrink_0()
        .text_color(c::FG_DIM())
        .text_right()
        .when_some(value, |d, n| d.child(n.to_string()))
}

fn heading(h: &Hunk, selected: bool, staged: bool) -> gpui::Div {
    let old = h.lines.iter().filter(|l| l.old_no.is_some()).count();
    let new = h.lines.iter().filter(|l| l.new_no.is_some()).count();
    let title = format!("@@ -{},{old} +{},{new} @@", h.old_start, h.new_start);
    div()
        .debug_selector(|| "changes-hunk-heading".into())
        .flex()
        .items_center()
        .gap(rpx(SPACE_LG))
        .h(rpx(CONTROL_H))
        .px(rpx(SPACE_2XL))
        .w_full()
        .text_color(c::STATUS_INFO())
        .bg(c::alpha(
            c::STATUS_INFO(),
            if selected { 0.12 } else { 0.07 },
        ))
        .child(div().flex_shrink_0().child(title))
        .when(!h.header.is_empty(), |d| {
            d.child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .child(h.header.clone()),
            )
        })
        .when(staged, |d| {
            d.child(
                div()
                    .flex()
                    .items_center()
                    .gap(rpx(SPACE_XS))
                    .flex_shrink_0()
                    .text_color(c::STATUS_SUCCESS())
                    .child(crate::icons::icon("check", ICON_XS, c::STATUS_SUCCESS()))
                    .child("Staged"),
            )
        })
}

fn line_row(row: usize, line: &Line, hits: &[Hit], selected: usize, marked: bool) -> gpui::Div {
    let (sign, fg, bg) = match line.kind {
        LineKind::Add => (
            "+",
            c::STATUS_SUCCESS(),
            c::alpha(c::STATUS_SUCCESS(), 0.12),
        ),
        LineKind::Del => ("−", c::STATUS_ERROR(), c::DIFF_DEL_BG()),
        LineKind::Context => ("", c::FG_DIM(), gpui::transparent_black()),
    };
    let start = hits.partition_point(|hit| hit.row < row);
    let highlights = hits
        .iter()
        .enumerate()
        .skip(start)
        .take_while(|(_, hit)| hit.row == row)
        .map(|(i, hit)| {
            let current = i == selected;
            (
                hit.bytes.clone(),
                gpui::HighlightStyle {
                    background_color: Some(if current {
                        c::AMBER()
                    } else {
                        c::alpha(c::AMBER(), 0.32)
                    }),
                    color: current.then(c::BG),
                    ..Default::default()
                },
            )
        });
    div()
        .debug_selector(move || format!("changes-line-{row}"))
        .w_full()
        .flex()
        .items_center()
        .h(rpx(DIFF_BODY_LINE_H))
        .line_height(rpx(DIFF_BODY_LINE_H))
        .whitespace_nowrap()
        .bg(if marked {
            c::alpha(c::STATUS_SUCCESS(), 0.21)
        } else {
            bg
        })
        .child(number(line.old_no))
        .child(number(line.new_no).when(marked, |n| {
            n.text_color(c::FG())
                .font_weight(gpui::FontWeight::SEMIBOLD)
        }))
        .child(
            div()
                .w(rpx(SIGN))
                .flex_shrink_0()
                .text_center()
                .text_color(fg)
                .child(sign),
        )
        .child(gpui::StyledText::new(line.text.clone()).with_highlights(highlights))
}

pub(super) fn body(page: &Page, staged: &[Option<bool>]) -> AnyElement {
    let body = div()
        .id("changes-diff-body")
        .debug_selector(|| "changes-diff-body".into())
        .min_h_0()
        .min_w_0()
        .w_full()
        .flex_1()
        .text_size(rpx(TEXT_CODE_SMALL))
        .text_color(c::FG())
        .font_family(crate::fonts::UI_FAMILY);
    if page.count == 0 {
        return body
            .p(rpx(SPACE_2XL))
            .text_color(c::FG_DIM())
            .child(match page.patch.as_ref() {
                Patch::Binary => "Binary file",
                Patch::TooLarge { .. } => "Diff too large to display",
                Patch::Text { .. } => "No text changes",
            })
            .into_any_element();
    }
    let (patch, headers, staged) = (page.patch.clone(), page.headers.clone(), staged.to_vec());
    let (hits, hit, index, line) = (page.hits.clone(), page.hit, page.index, page.line);
    let focus = page.focus.clone();
    body.overflow_x_scroll()
        .track_scroll(&page.pan)
        .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
            focus.focus(window, cx);
        })
        .child(
            gpui::list(page.scroll.clone(), move |row, _, _| {
                let i = hunk_at(&headers, row);
                let h = &hunks(&patch)[i];
                let offset = row - headers[i];
                if offset == 0 {
                    return heading(h, i == index, staged.get(i) == Some(&Some(true)))
                        .into_any_element();
                }
                line_row(row, &h.lines[offset - 1], &hits, hit, line == Some(row))
                    .into_any_element()
            })
            .size_full()
            .min_w(page.width),
        )
        .into_any_element()
}
