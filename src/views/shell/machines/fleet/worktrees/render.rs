use super::*;
use crate::views::status::{self, StatusKind};
use gpui::{AnyElement, Div, Pixels, UniformListDecoration};
use gpui_component::Disableable;
use std::ops::Range;

const PAGE_WIDTH: f32 = 800.;
const SEARCH_MIN_W: f32 = 240.;
const PROJECT_MAX_W: f32 = 200.;
const SEARCH_AND_GUTTERS: f32 = SEARCH_MIN_W + SPACE_LG + SPACE_3XL * 2.;
// Below this width at high zoom, the fixed controls need their own line.
const STACKED_W: f32 = 315.;
const ROW: f32 = 56.;
const COMPACT_ROW: f32 = 76.;
const STACKED_ROW: f32 = COMPACT_ROW + CONTROL_H;
const DIFF: f32 = 108.;
const COUNT_W: f32 = (DIFF - ICON_SM - SPACE_SM * 2.) / 2.;
const ROLE: f32 = 44.;
const ACTION: f32 = 64.;

// On macOS the page may share the title bar once the centered column
// clears the traffic lights. Other platforms keep the full-width drag strip.
fn header_inset(w: &Window) -> f32 {
    let shared_width = PAGE_WIDTH + (MAC_CAPTION_END + SPACE_LG - SPACE_3XL) * 2.;
    if ControlPlatform::current() == ControlPlatform::Mac
        && w.viewport_size().width >= rpx(shared_width).to_pixels(w.rem_size())
    {
        APPBAR_TOP_INSET
    } else {
        APPBAR_TOTAL_H
    }
}

pub(super) fn stacked(w: &Window) -> bool {
    w.viewport_size().width < rpx(STACKED_W).to_pixels(w.rem_size())
}

fn row_height(w: &Window) -> f32 {
    if stacked(w) {
        STACKED_ROW
    } else if w.viewport_size().width < rpx(MODAL_W_LG).to_pixels(w.rem_size()) {
        COMPACT_ROW
    } else {
        ROW
    }
}

pub(super) fn search(state: &Entity<InputState>, label: &'static str, w: &Window, cx: &App) -> Div {
    let focus = state.read(cx).focus_handle(cx);
    components::search_field_well(focus.is_focused(w))
        .cursor_text()
        .on_mouse_down(gpui::MouseButton::Left, move |_, w, cx| focus.focus(w, cx))
        .child(icon("search", ICON_MD, c::FG_DIM()).flex_shrink_0())
        .child(
            div().flex_1().min_w_0().child(
                Input::new(state)
                    .file_drop_overlay(components::file_drop_overlay())
                    .aria_label(label)
                    .appearance(false)
                    .bordered(false)
                    .focus_bordered(false)
                    .text_size(rpx(TEXT_BODY))
                    .p_0(),
            ),
        )
}

fn change_count(value: u64) -> String {
    match value {
        0..=9_999 => value.to_string(),
        10_000..=999_499 => format!("{:.0}k", value as f64 / 1_000.),
        999_500..=999_499_999 => format!("{:.0}M", value as f64 / 1_000_000.),
        _ => format!("{:.0}B", value as f64 / 1_000_000_000.),
    }
}

type Rows = Rc<Vec<(usize, Option<usize>, usize)>>;

impl Manager {
    fn header(
        &self,
        count: String,
        compact: bool,
        w: &Window,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        let header = components::content_header()
            .id("worktree-header")
            .debug_selector(|| "worktree-header".into())
            .role(gpui::Role::Group)
            .aria_label(format!("Worktrees, {count}"))
            .min_h(rpx(APPBAR_H))
            .child(
                components::back_action("worktree-back", "Back to Composer", w, cx)
                    .max_w_full()
                    .debug_selector(|| "worktree-back".into())
                    .block_mouse_except_scroll()
                    .disabled(self.waiting)
                    .on_click(cx.listener(|s, _, w, cx| s.close(w, cx))),
            );
        let title = div()
            .flex_1()
            .min_w_0()
            .flex()
            .when(compact, |d| d.flex_col().items_start())
            .when(!compact, |d| d.items_center().gap(rpx(SPACE_LG)))
            .child(
                components::content_header_title("Worktrees")
                    .debug_selector(|| "worktree-title".into())
                    .flex_none()
                    .max_w_full(),
            )
            .child(
                div()
                    .min_w_0()
                    .max_w_full()
                    .truncate()
                    .text_color(c::FG_DIM())
                    .text_size(rpx(TEXT_SMALL))
                    .child(count),
            );
        let refresh =
            components::header_control_with_label_tooltip("reload-worktrees", "Refresh worktrees")
                .debug_selector(|| "reload-worktrees".into())
                .block_mouse_except_scroll()
                .tab_index(0)
                .focus_visible(|s| s.bg(c::BG_HOVER()))
                .child(icon("refresh", ICON_MD, c::FG_DIM()))
                .on_click(cx.listener(|s, _, _, cx| s.refresh(cx)));
        if stacked(w) {
            header
                .flex_col()
                .items_start()
                .child(components::content_header().child(title).child(refresh))
        } else {
            header.child(title).child(refresh)
        }
    }

    fn filters(&self, compact: bool, w: &Window, cx: &Context<Self>) -> Div {
        let selected = self
            .projects
            .iter()
            .find(|p| Some(&p.root) == self.selected.as_ref())
            .map_or("All projects", |p| p.name.as_str());
        let open = matches!(self.sheet, Some(Sheet::Projects));
        let picker = components::compact_field_well(open)
            .id("filter-projects")
            .debug_selector(|| "filter-projects".into())
            .role(gpui::Role::Button)
            .aria_label(format!("Filter by project, {selected}"))
            .aria_expanded(open)
            .tab_index(0)
            .group("neutral-control")
            .cursor_pointer()
            .gap(rpx(SPACE_SM))
            .when(compact, gpui::Styled::w_full)
            .when(!compact, |d| {
                let reserved = rpx(SEARCH_AND_GUTTERS).to_pixels(w.rem_size());
                d.max_w(
                    (w.viewport_size().width - reserved)
                        .min(rpx(PROJECT_MAX_W).to_pixels(w.rem_size())),
                )
            })
            .text_size(rpx(TEXT_SMALL))
            .text_color(c::FG_DIM())
            .hover(|s| s.bg(c::BG_HOVER()).text_color(c::FG()))
            .focus_visible(|s| s.bg(c::BG_HOVER()).text_color(c::FG()).underline())
            .child(icon("folder", ICON_SM, c::FG_DIM()).flex_shrink_0())
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .when(compact, gpui::Styled::flex_1)
                    .child(selected.to_owned()),
            )
            .child(icon("chev-down", ICON_SM, c::FG_DIM()).flex_shrink_0())
            .on_click(cx.listener(|s, _, w, cx| s.show(Sheet::Projects, w, cx)));
        div()
            .flex()
            .flex_shrink_0()
            .when(compact, gpui::Styled::flex_col)
            .gap(rpx(SPACE_LG))
            .child(
                search(&self.search, "Search worktrees", w, cx)
                    .debug_selector(|| "worktree-search".into())
                    .when(!compact, gpui::Styled::flex_1),
            )
            .child(picker)
    }

    fn rows(&self, cx: &App) -> Rows {
        let q = self.search.read(cx).value().trim().to_lowercase();
        let mut rows = vec![];
        for (i, p) in self.projects.iter().enumerate() {
            if self.selected.as_ref().is_some_and(|v| *v != p.root) {
                continue;
            }
            let all = q.is_empty()
                || p.name.to_lowercase().contains(&q)
                || p.root.to_lowercase().contains(&q);
            let start = rows.len();
            rows.push((i, None, 0));
            for (j, t) in p.trees.iter().enumerate() {
                if all || t.branch.to_lowercase().contains(&q) || t.path.to_lowercase().contains(&q)
                {
                    rows.push((i, Some(j), 0));
                }
            }
            let count = rows.len() - start - 1;
            if count == 0 && !all {
                rows.pop();
            } else {
                rows[start].2 = count;
            }
        }
        Rc::new(rows)
    }

    fn heading(
        &self,
        index: usize,
        count: usize,
        pinned: bool,
        w: &Window,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        let p = &self.projects[index];
        let main = p.trees.iter().find(|t| t.main()).cloned();
        let name = div()
            .min_w_0()
            .flex()
            .items_center()
            .gap(rpx(SPACE_LG))
            .when(stacked(w), gpui::Styled::w_full)
            .when(!stacked(w), gpui::Styled::flex_1)
            .child(icon("folder", ICON_MD, c::FG_DIM()).flex_shrink_0())
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(rpx(TEXT_TITLE))
                    .child(p.name.clone()),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(rpx(TEXT_SMALL))
                    .text_color(c::FG_DIM())
                    .child(count.to_string()),
            );
        div()
            .id((
                if pinned {
                    "pinned-project"
                } else {
                    "worktree-group"
                },
                index,
            ))
            .role(gpui::Role::Group)
            .aria_label(format!(
                "{} · {count} worktree{}",
                p.name,
                if count == 1 { "" } else { "s" }
            ))
            .w_full()
            .h(rpx(row_height(w)))
            .flex()
            .items_center()
            .gap(rpx(SPACE_LG))
            .when(stacked(w), |d| d.flex_col().items_end().justify_center())
            .bg(c::BG())
            .border_b_1()
            .border_color(c::BORDER_SOFT())
            .child(name)
            .child(
                form_action(
                    (
                        if pinned {
                            "pinned-new-tree"
                        } else {
                            "new-tree"
                        },
                        index,
                    ),
                    "New worktree",
                    false,
                    w,
                    cx,
                )
                .debug_selector(move || format!("worktree-new-{index}-{pinned}"))
                .icon(gpui_component::Icon::default().path("icons/plus.svg"))
                .disabled(main.is_none() || self.waiting)
                .on_click(cx.listener(move |s, _, w, cx| {
                    if let Some(t) = main.clone() {
                        s.review(Sheet::Create(t), w, cx);
                    }
                })),
            )
    }

    fn changes(
        &self,
        index: usize,
        t: &Tree,
        narrow: bool,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        let status = div()
            .id(("worktree-stat", index))
            .debug_selector(move || format!("worktree-stat-{index}"))
            .flex()
            .h(rpx(CONTROL_H))
            .items_center()
            .when(!narrow, |d| d.w(rpx(DIFF)).flex_shrink_0().justify_center())
            .text_size(rpx(TEXT_SMALL))
            .text_color(c::FG_DIM());
        match self.stats.get(t) {
            Some(Some(files)) if !files.is_empty() => {
                let files = files.clone();
                let (a, d) = files.iter().fold((0u64, 0u64), |(a, d), f| {
                    (a + u64::from(f.added), d + u64::from(f.removed))
                });
                let tree = t.clone();
                let plural = |n: u64| if n == 1 { "" } else { "s" };
                let count = |text: String, color| {
                    div()
                        .when(!narrow, |d| d.w(rpx(COUNT_W)).text_right())
                        .truncate()
                        .text_color(color)
                        .child(text)
                };
                status.child(
                    components::focusable_inline_disclosure(
                        format!("worktree-diff-{index}"),
                        format!(
                            "{} changed file{}, {a} addition{}, {d} deletion{}",
                            files.len(),
                            plural(files.len() as u64),
                            plural(a),
                            plural(d)
                        ),
                    )
                    .debug_selector(move || format!("worktree-diff-{index}"))
                    .focus_visible(|s| s.bg(c::BG_HOVER()))
                    .w_full()
                    .when(narrow, |d| d.w_auto().max_w_full().justify_start())
                    .h(rpx(CONTROL_H))
                    .gap(rpx(SPACE_SM))
                    .child(icon("diff", ICON_SM, c::FG_DIM()).flex_shrink_0())
                    .child(count(format!("+{}", change_count(a)), c::STATUS_SUCCESS()))
                    .child(count(format!("−{}", change_count(d)), c::STATUS_ERROR()))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.show(Sheet::Files(tree.clone(), files.clone()), w, cx);
                    })),
                )
            }
            Some(Some(_)) => status
                .role(gpui::Role::Status)
                .aria_label("No changes")
                .child("—"),
            Some(None) => status.child("Unavailable"),
            None => {
                let active = self.loading.as_ref().is_some_and(|(tree, _)| tree == t);
                let (kind, label) = if active {
                    (StatusKind::Working, "Checking changes")
                } else {
                    (StatusKind::Pending, "Waiting to check changes")
                };
                status
                    .role(gpui::Role::Status)
                    .aria_label(label)
                    .child(status::mark(format!("worktree-{index}"), kind, ICON_SM, cx))
            }
        }
    }

    fn row(
        &mut self,
        index: usize,
        t: Tree,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        self.load(&t, cx);
        let current = t.matches(&self.current);
        let narrow = row_height(w) != ROW;
        let status = self.changes(index, &t, narrow, cx);
        let mut identity = div()
            .when(stacked(w), |d| d.w_full().flex_none())
            .when(!stacked(w), gpui::Styled::flex_1)
            .min_w_0()
            .flex()
            .flex_col()
            .line_height(rpx(CARD_LINE_SM_H))
            .child(
                div()
                    .debug_selector(move || format!("worktree-branch-{index}"))
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t.branch.clone()),
            )
            .child(
                div()
                    .debug_selector(move || format!("worktree-path-{index}"))
                    .truncate()
                    .text_size(rpx(TEXT_SMALL))
                    .text_color(c::FG_DIM())
                    .child(t.path.clone()),
            );
        let mut row = div()
            .id(("worktree-row", index))
            .role(gpui::Role::Group)
            .aria_label(format!(
                "{}{}{}",
                t.branch,
                if t.main() { ", Main" } else { "" },
                if current { ", Current" } else { "" }
            ))
            .aria_description(t.path.clone())
            .w_full()
            .h(rpx(row_height(w)))
            .flex()
            .items_center()
            .when(stacked(w), |d| d.flex_wrap().justify_end())
            .gap(rpx(SPACE_SM))
            .border_b_1()
            .border_color(c::BORDER_SOFT());
        if narrow {
            identity = identity.child(status);
            row = row.child(identity);
        } else {
            row = row.child(identity).child(status);
        }
        let use_tree = t.clone();
        row.child(
            div()
                .w(rpx(ROLE))
                .flex_shrink_0()
                .text_center()
                .text_size(rpx(TEXT_SMALL))
                .text_color(c::FG_DIM())
                .when(t.main(), |el| el.child("Main")),
        )
        .child(
            div()
                .debug_selector(move || format!("worktree-action-{index}"))
                .w(rpx(ACTION))
                .flex_shrink_0()
                .flex()
                .justify_center()
                .items_center()
                .whitespace_nowrap()
                .gap(rpx(SPACE_SM))
                .text_size(rpx(TEXT_SMALL))
                .text_color(c::FG_DIM())
                .when(current, |d| {
                    d.child(icon("check", ICON_SM, c::FG_DIM()))
                        .child("Current")
                })
                .when(!current, |d| {
                    d.child(
                        form_action(("use-tree", index), "Use", false, w, cx)
                            .debug_selector(move || format!("worktree-use-{index}"))
                            .icon(gpui_component::Icon::default().path("icons/arrow-right.svg"))
                            .on_click(cx.listener(move |s, _, w, cx| s.choose(&use_tree, w, cx))),
                    )
                }),
        )
        .child(
            div()
                .w(rpx(CHROME_CONTROL_H))
                .flex_shrink_0()
                .when(!current && !t.main(), |d| {
                    d.child(
                        components::header_control_frame(
                            ("remove-tree", index),
                            format!("Remove {}", t.branch),
                            c::BG_HOVER(),
                        )
                        .debug_selector(move || format!("worktree-remove-{index}"))
                        .tab_index(0)
                        .focus_visible(|s| s.bg(c::BG_HOVER()))
                        .child(icon("trash", ICON_MD, c::FG_DIM()))
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.review(Sheet::Remove(t.clone()), w, cx);
                        })),
                    )
                }),
        )
    }
}

// UniformList positions decorations at the scrolled origin. Offset the copy
// back to the viewport and let the following project push it out.
struct Pinned(gpui::WeakEntity<Manager>, Rows);
impl UniformListDecoration for Pinned {
    fn compute(
        &self,
        range: Range<usize>,
        _: gpui::Bounds<Pixels>,
        offset: gpui::Point<Pixels>,
        height: Pixels,
        _: usize,
        w: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let Some((idx, (project, _, count))) = self
            .1
            .iter()
            .enumerate()
            .take(range.start + 1)
            .rev()
            .find(|(_, row)| row.1.is_none())
        else {
            return div().into_any_element();
        };
        let y = (-offset.y).min(height * (idx + count) as f32);
        if y <= height * idx as f32 {
            return div().into_any_element();
        }
        let Ok(header) = self
            .0
            .update(cx, |m, cx| m.heading(*project, *count, true, w, cx))
        else {
            return div().into_any_element();
        };
        div()
            .w_full()
            .pt(y)
            .child(header.occlude())
            .into_any_element()
    }
}

impl Render for Manager {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.short_hints != stacked(w) {
            self.short_hints = stacked(w);
            for (input, hint) in [(&self.search, SEARCH_HINT), (&self.filter, PROJECT_HINT)] {
                input.update(cx, |i, cx| {
                    i.set_placeholder(if self.short_hints { "Search" } else { hint }, w, cx);
                });
            }
        }
        let rows = self.rows(cx);
        let groups = rows.iter().filter(|row| row.1.is_none()).count();
        let total = rows.len() - groups;
        let count = format!(
            "{total} in {groups} project{}",
            if groups == 1 { "" } else { "s" }
        );
        let compact = w.viewport_size().width < rpx(MODAL_W_SM).to_pixels(w.rem_size());
        let visible = rows.clone();
        let list = gpui::uniform_list(
            "worktree-inventory",
            rows.len(),
            cx.processor(move |s, range: Range<usize>, w, cx| {
                range
                    .map(|ix| {
                        let (i, j, count) = visible[ix];
                        match j {
                            None => s.heading(i, count, false, w, cx),
                            Some(j) => s.row(ix, s.projects[i].trees[j].clone(), w, cx),
                        }
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .with_decoration(Pinned(cx.weak_entity(), rows.clone()))
        .h_full();
        let body = div()
            .id("worktree-page")
            .flex()
            .flex_col()
            .w_full()
            .h_full()
            .overflow_y_scroll()
            .max_w(rpx(PAGE_WIDTH))
            .mx_auto()
            .px(rpx(if stacked(w) { SPACE_LG } else { SPACE_3XL }))
            .gap(rpx(SPACE_2XL))
            .child(self.header(count, compact, w, cx))
            .child(self.filters(compact, w, cx))
            .when(!self.notice.is_empty() && self.sheet.is_none(), |d| {
                d.child(div().text_color(c::FG_DIM()).child(self.notice.clone()))
            })
            .child(
                div()
                    .flex_1()
                    // A short window can scroll down to the first complete row
                    // underneath its sticky project heading.
                    .min_h(rpx(row_height(w) * 2.))
                    .when(rows.is_empty(), |d| d.child("No matching worktrees"))
                    .when(!rows.is_empty(), |d| d.child(list)),
            );
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(c::BG())
            .text_color(c::FG())
            .text_size(rpx(TEXT_BODY))
            .pt(rpx(header_inset(w)))
            .on_key_down(cx.listener(|s, e: &gpui::KeyDownEvent, w, cx| {
                if e.keystroke.key == "escape" {
                    s.cancel(w, cx);
                    cx.stop_propagation();
                }
            }))
            .child(body)
            .when_some(self.sheet.as_ref(), |d, sheet| {
                d.child(self.overlay(sheet, w, cx))
            })
    }
}
