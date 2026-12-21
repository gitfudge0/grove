use super::*;
use gpui::{AnyElement, Div, Pixels, UniformListDecoration};
use gpui_component::Disableable;
use std::ops::Range;

const PAGE_WIDTH: f32 = 800.;
const ROW: f32 = 56.;
const COMPACT_ROW: f32 = 76.;
fn row_height(w: &Window) -> f32 {
    if w.viewport_size().width < rpx(MODAL_W_LG).to_pixels(w.rem_size()) {
        COMPACT_ROW
    } else {
        ROW
    }
}

pub(super) fn search(state: &Entity<InputState>, label: &'static str, w: &Window, cx: &App) -> Div {
    components::search_field_well(state.read(cx).focus_handle(cx).is_focused(w))
        .child(icon("search", ICON_MD, c::FG_DIM()))
        .child(
            Input::new(state)
                .aria_label(label)
                .appearance(false)
                .bordered(false)
                .focus_bordered(false)
                .text_size(rpx(TEXT_BODY))
                .p_0(),
        )
}
const DIFF: f32 = 108.;
const ROLE: f32 = 54.;
const ACTION: f32 = 82.;
const REMOVE: f32 = 30.;

type Rows = Rc<Vec<(usize, Option<usize>, usize)>>;

impl Manager {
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
    ) -> Div {
        let p = &self.projects[index];
        let main = p.trees.iter().find(|t| t.main()).cloned();
        div()
            .w_full()
            .h(rpx(row_height(w)))
            .flex()
            .items_center()
            .gap(rpx(SPACE_LG))
            .bg(c::BG())
            .border_b_1()
            .border_color(c::BORDER_SOFT())
            .child(icon("folder", ICON_MD, c::FG_DIM()))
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
                    .text_size(rpx(TEXT_SMALL))
                    .text_color(c::FG_DIM())
                    .child(count.to_string()),
            )
            .child(div().flex_1())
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
                .icon(gpui_component::Icon::default().path("icons/plus.svg"))
                .disabled(main.is_none() || self.waiting)
                .on_click(cx.listener(move |s, _, w, cx| {
                    if let Some(t) = main.clone() {
                        s.review(Sheet::Create(t), w, cx)
                    }
                })),
            )
    }

    fn row(&mut self, index: usize, t: Tree, w: &Window, cx: &mut Context<Self>) -> Div {
        self.load(&t, cx);
        let current = t.matches(&self.current);
        let narrow = w.viewport_size().width < rpx(MODAL_W_LG).to_pixels(w.rem_size());
        let mut status = div()
            .flex()
            .items_center()
            .justify_center()
            .text_size(rpx(TEXT_SMALL))
            .text_color(c::FG_DIM());
        status = match self.stats.get(&t) {
            Some(Some(files)) if !files.is_empty() => {
                let files = files.clone();
                let (a, d) = files.iter().fold((0u64, 0u64), |(a, d), f| {
                    (a + u64::from(f.added), d + u64::from(f.removed))
                });
                let tree = t.clone();
                status.child(
                    components::focusable_inline_disclosure(
                        format!("worktree-diff-{index}"),
                        format!(
                            "{} changed files, {a} additions, {d} deletions",
                            files.len()
                        ),
                    )
                    .focus_visible(|s| s.bg(c::BG_HOVER()))
                    .w_auto()
                    .h(rpx(CONTROL_H))
                    .gap(rpx(SPACE_LG))
                    .child(div().text_color(c::GREEN()).child(format!("+{a}")))
                    .child(div().text_color(c::RED()).child(format!("−{d}")))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.show(Sheet::Files(tree.clone(), files.clone()), w, cx)
                    })),
                )
            }
            Some(Some(_)) => status.child("—"),
            Some(None) => status.child("Unavailable"),
            None => status.child("…"),
        };
        let mut identity = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t.branch.clone()),
            )
            .child(
                div()
                    .truncate()
                    .text_size(rpx(TEXT_SMALL))
                    .text_color(c::FG_DIM())
                    .child(t.path.clone()),
            );
        let mut row = div()
            .w_full()
            .h(rpx(row_height(w)))
            .flex()
            .items_center()
            .gap(rpx(SPACE_SM))
            .border_b_1()
            .border_color(c::BORDER_SOFT());
        if narrow {
            identity = identity.child(status.justify_start());
            row = row.child(identity);
        } else {
            row = row
                .child(identity)
                .child(status.w(rpx(DIFF)).flex_shrink_0());
        }
        let use_tree = t.clone();
        row.child(
            div()
                .w(rpx(ROLE))
                .flex_shrink_0()
                .text_size(rpx(TEXT_SMALL))
                .text_color(c::FG_DIM())
                .when(t.main(), |el| el.child("Main")),
        )
        .child(
            div()
                .w(rpx(ACTION))
                .flex_shrink_0()
                .flex()
                .items_center()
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
                            .icon(gpui_component::Icon::default().path("icons/arrow-right.svg"))
                            .on_click(cx.listener(move |s, _, w, cx| s.choose(&use_tree, w, cx))),
                    )
                }),
        )
        .child(
            div()
                .w(rpx(REMOVE))
                .flex_shrink_0()
                .when(!current && !t.main(), |d| {
                    d.child(
                        components::header_control_frame(
                            ("remove-tree", index),
                            format!("Remove {}", t.branch),
                            c::BG_HOVER(),
                        )
                        .tab_index(0)
                        .focus_visible(|s| s.bg(c::BG_HOVER()))
                        .child(icon("trash", ICON_MD, c::FG_DIM()))
                        .on_click(
                            cx.listener(move |s, _, w, cx| {
                                s.review(Sheet::Remove(t.clone()), w, cx)
                            }),
                        ),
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
        let rows = self.rows(cx);
        let groups = rows.iter().filter(|row| row.1.is_none()).count();
        let total = rows.len() - groups;
        let title = format!(
            "{total} worktree{} · {groups} project{}",
            if total == 1 { "" } else { "s" },
            if groups == 1 { "" } else { "s" }
        );
        let selected = self
            .projects
            .iter()
            .find(|p| Some(&p.root) == self.selected.as_ref())
            .map(|p| p.name.clone())
            .unwrap_or_else(|| "All projects".into());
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
            .flex()
            .flex_col()
            .w_full()
            .h_full()
            .max_w(rpx(PAGE_WIDTH))
            .mx_auto()
            .px(rpx(SPACE_3XL))
            .gap(rpx(SPACE_2XL))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(rpx(SPACE_LG))
                    .child(
                        div()
                            .text_size(rpx(TEXT_DISPLAY))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Worktrees"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .text_color(c::FG_DIM())
                            .text_size(rpx(TEXT_SMALL))
                            .child(title),
                    )
                    .child(
                        components::header_control("reload-worktrees", "Refresh worktrees")
                            .tab_index(0)
                            .focus_visible(|s| s.bg(c::BG_HOVER()))
                            .child(icon("refresh", ICON_MD, c::FG_DIM()))
                            .on_click(cx.listener(|s, _, _, cx| s.refresh(cx))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(rpx(SPACE_LG))
                    .child(div().flex_1().min_w_0().child(search(
                        &self.search,
                        "Search worktrees",
                        w,
                        cx,
                    )))
                    .child(
                        form_action("filter-projects", selected, false, w, cx)
                            .max_w(rpx(PAGE_WIDTH / 4.))
                            .icon(gpui_component::Icon::default().path("icons/folder.svg"))
                            .on_click(cx.listener(|s, _, w, cx| s.show(Sheet::Projects, w, cx))),
                    ),
            )
            .when(!self.notice.is_empty() && self.sheet.is_none(), |d| {
                d.child(div().text_color(c::FG_DIM()).child(self.notice.clone()))
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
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
            .pt(rpx(APPBAR_TOTAL_H))
            .gap(rpx(SPACE_LG))
            .on_key_down(cx.listener(|s, e: &gpui::KeyDownEvent, w, cx| {
                if e.keystroke.key == "escape" {
                    s.cancel(w, cx);
                    cx.stop_propagation()
                }
            }))
            .child(
                div().flex().pl(rpx(SPACE_3XL)).child(
                    form_action("worktree-back", "Composer", false, w, cx)
                        .icon(gpui_component::Icon::default().path("icons/arrow-left.svg"))
                        .on_click(cx.listener(|s, _, w, cx| s.close(w, cx))),
                ),
            )
            .child(div().flex_1().min_h_0().child(body))
            .when(self.sheet.is_some(), |d| d.child(self.overlay(w, cx)))
    }
}
