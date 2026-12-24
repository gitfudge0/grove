//! The workspace and filter controls stay fixed while sessions scroll.
use super::*;
use crate::views::shell::{SWITCHER_MAX_H, SWITCHER_MIN_H, SWITCHER_TOP};
use crate::{
    icons::icon,
    theme as c,
    views::{components, motion, rpx, status, tokens::*},
};
use gpui::{div, prelude::*, AnyElement, Div, FontWeight, MouseButton, Stateful};
use gpui_component::input::{Backspace, Input, MoveLeft, MoveRight};
use results::Counts;

const OWNER_MAX_W: f32 = 146.;
const COMPACT_OWNER_MAX_W: f32 = 90.;

fn control(id: impl Into<gpui::ElementId>, label: String, selected: bool) -> Stateful<Div> {
    let recipe = components::DENSE_ACTION_RECIPE;
    div()
        .id(id)
        .role(gpui::Role::Button)
        .aria_label(label)
        .group("neutral-control")
        .cursor_pointer()
        .min_w_0()
        .h(rpx(recipe.height))
        .px(rpx(recipe.padding_x))
        .rounded(rpx(recipe.radius))
        .flex()
        .items_center()
        .justify_center()
        .gap(rpx(recipe.gap))
        .text_size(rpx(recipe.text_size))
        .text_color(if selected { c::FG() } else { c::FG_DIM() })
        .border_1()
        .border_color(c::alpha(c::FG(), 0.))
        .when(selected, |el| {
            el.bg(c::BG_HL()).border_color(c::BORDER_STRONG())
        })
        .hover(|el| el.bg(c::BG_HOVER()).text_color(c::FG()))
        .active(|el| el.bg(c::BG_HL()))
}

fn label(text: impl Into<gpui::SharedString>) -> Div {
    div().min_w_0().truncate().child(text.into())
}

fn heading(section: Section) -> &'static str {
    match section {
        Section::Titles | Section::Sessions => "Sessions",
        Section::Workspaces => "Workspaces",
        Section::Needs => "Needs you",
        Section::Unread => "Unread updates",
        Section::Review => "For review",
        Section::Working => "Working",
        Section::Ready => "Ready",
    }
}

impl Shell {
    fn open_workspace_button(
        &self,
        id: u64,
        show_name: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let name = workspaces(cx).name(id);
        let selector = if show_name {
            "switcher-direct".to_string()
        } else {
            format!("switcher-open-{id}")
        };
        control(
            gpui::SharedString::from(selector.clone()),
            format!("Open {name} workspace"),
            false,
        )
        .debug_selector(move || selector.clone())
        .when(!show_name, |el| el.px(rpx(SPACE_SM)).flex_shrink_0())
        .child(icon("arrow-right", ICON_SM, c::FG_DIM()))
        .when(show_name, |el| {
            el.max_w(rpx(MODAL_W_SM / 2.))
                .child(label(format!("Open {name}")))
        })
        .on_click(cx.listener(move |this, _, w, cx| {
            this.open_switcher_target(SwitchTarget::Workspace(id), id, w, cx);
        }))
    }

    fn workspace_strip(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let all = self.switcher_preview_workspace.is_none();
        let list = &workspaces(cx).rows;
        let slots = if width >= MODAL_W_XL {
            3
        } else if width >= MODAL_W_SM - APPBAR_H {
            2
        } else {
            1
        };
        let mut visible = list.iter().take(slots).cloned().collect::<Vec<_>>();
        if let Some(id) = self.switcher_preview_workspace {
            if !visible.iter().any(|w| w.id == id) {
                if let Some(row) = list.iter().find(|w| w.id == id) {
                    visible.pop();
                    visible.push(row.clone());
                }
            }
        }
        div()
            .flex()
            .items_center()
            .gap(rpx(SPACE_SM))
            .px(rpx(SPACE_LG))
            .py(rpx(SPACE_LG))
            .border_b_1()
            .border_color(c::BORDER_SOFT())
            .flex_shrink_0()
            .child(
                control(
                    "switcher-all-workspaces",
                    "Search all workspaces".into(),
                    all,
                )
                .debug_selector(|| "switcher-all-workspaces".into())
                .aria_selected(all)
                .flex_shrink_0()
                .child(icon(
                    if all { "workspaces" } else { "arrow-left" },
                    ICON_SM,
                    c::FG_DIM(),
                ))
                .child("All workspaces")
                .on_click(cx.listener(|this, _, w, cx| this.preview(None, w, cx))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(rpx(SPACE_SM))
                    .children(visible.into_iter().map(|ws| {
                        let id = ws.id;
                        let selected = self.switcher_preview_workspace == Some(id);
                        div()
                            .flex()
                            .items_center()
                            .min_w_0()
                            .child(
                                control(
                                    ("switcher-workspace", id),
                                    format!("Show sessions in {}", ws.name),
                                    selected,
                                )
                                .debug_selector(move || format!("switcher-workspace-{id}"))
                                .aria_selected(selected)
                                .px(rpx(SPACE_MD))
                                .child(icon("folder", ICON_SM, c::FG_DIM()))
                                .child(label(ws.name.clone()))
                                .on_click(cx.listener(
                                    move |this, _, w, cx| {
                                        this.preview(Some(id), w, cx);
                                    },
                                )),
                            )
                            .when(width >= MODAL_W_LG, |pair| {
                                pair.child(self.open_workspace_button(id, false, cx))
                            })
                    })),
            )
            .child(
                control(
                    "switcher-more",
                    "Find a workspace".into(),
                    self.switcher_menu.is_some(),
                )
                .debug_selector(|| "switcher-more".into())
                .flex_shrink_0()
                .child(icon("chev-down", ICON_SM, c::FG_DIM()))
                .child("More")
                .on_click(cx.listener(|this, _, w, cx| this.toggle_workspaces(w, cx))),
            )
    }

    fn filters(&self, counts: &Counts, narrow: bool, cx: &mut Context<Self>) -> Div {
        let bar = div()
            .flex()
            .items_center()
            .flex_shrink_0()
            .gap(rpx(SPACE_SM))
            .px(rpx(SPACE_LG))
            .pb(rpx(SPACE_LG));
        if self.switcher_menu.is_some() {
            return bar.child(
                control("switcher-back", "Back to sessions".into(), false)
                    .child(icon("arrow-left", ICON_SM, c::FG_DIM()))
                    .child("Back to sessions")
                    .on_click(cx.listener(|this, _, w, cx| this.toggle_workspaces(w, cx))),
            );
        }
        bar.children(
            [
                (
                    Filter::All,
                    "switcher-all",
                    "All",
                    "list",
                    counts.total,
                    c::FG_DIM(),
                ),
                (
                    Filter::Needs,
                    "switcher-needs",
                    "Needs you",
                    "status-attention",
                    counts.needs,
                    c::STATUS_WARNING(),
                ),
                (
                    Filter::Unread,
                    "switcher-unread",
                    "Unread",
                    "status-dot",
                    counts.unread,
                    c::STATUS_INFO(),
                ),
            ]
            .into_iter()
            .map(|(filter, id, name, glyph, n, color)| {
                let selected = filter == self.switcher_filter;
                let text = format!("{name} {n}");
                control(id, text.clone(), selected)
                    .debug_selector(move || id.into())
                    .aria_selected(selected)
                    .when(narrow, |el| el.px(rpx(SPACE_SM)))
                    .child(icon(glyph, ICON_SM, color))
                    .child(label(text))
                    .on_click(
                        cx.listener(move |this, _, w, cx| this.filter_sessions(filter, w, cx)),
                    )
            }),
        )
    }

    fn switcher_row(
        &self,
        index: usize,
        row: SwitcherRow,
        selected: bool,
        narrow: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = row.workspace;
        let folder = !row.target.is_session();
        let name = workspaces(cx).name(id).to_owned();
        let target = row.target;
        let glyph = icon(row.icon, ICON_MD, c::FG_DIM());
        let mut body = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(rpx(SPACE_XS));
        let title = label(row.title.clone())
            .flex_1()
            .text_size(rpx(TEXT_BODY))
            .font_weight(FontWeight::MEDIUM);
        let mut top = div().flex().items_center().gap(rpx(SPACE_LG)).child(title);
        if folder {
            if id == workspaces(cx).active {
                top = top
                    .child(icon("check", ICON_SM, c::FG_DIM()))
                    .child("Current");
            }
        } else {
            let ws = control(
                ("switcher-owner", index),
                format!("Show sessions in {name}"),
                false,
            )
            .px(rpx(SPACE_SM))
            .h(rpx(SPACE_20))
            .max_w(rpx(if narrow {
                COMPACT_OWNER_MAX_W
            } else {
                OWNER_MAX_W
            }))
            .child(icon("folder", ICON_SM, c::FG_DIM()))
            .child(label(name))
            .on_click(cx.listener(move |this, _, w, cx| {
                cx.stop_propagation();
                this.preview(Some(id), w, cx);
            }));
            top = top.child(ws);
            if let Some(age) = row.age {
                top = top.child(
                    div()
                        .flex_shrink_0()
                        .text_color(c::FG_DIM())
                        .child(crate::views::sidebar::elapsed_short(age)),
                );
            }
        }
        body = body.child(top);
        let mut detail = div()
            .flex()
            .min_w_0()
            .gap(rpx(SPACE_SM))
            .items_center()
            .text_color(c::FG_DIM());
        if !folder {
            let kind = if row.unread {
                status::StatusKind::Info
            } else {
                status::session_kind(&row.status)
            };
            let status_text = if row.unread && row.status == "Plan ready" {
                "Unread · Plan ready"
            } else if row.unread {
                "Unread"
            } else {
                &row.status
            };
            let mark = if row.unread {
                icon("status-dot", ICON_SM, kind.color()).into_any_element()
            } else {
                status::mark(format!("switcher-status-{target:?}"), kind, ICON_SM, cx)
            };
            detail = detail.child(mark).child(
                div()
                    .flex_shrink_0()
                    .text_color(kind.color())
                    .child(status_text.to_owned()),
            );
        }
        let description = if row.detail.is_empty() {
            row.context
                .strip_prefix(workspaces(cx).name(id))
                .and_then(|s| s.strip_prefix(" / "))
                .unwrap_or(&row.context)
        } else {
            &row.detail
        };
        let aria = format!(
            "{} · {} · {} · {}{}",
            row.title,
            row.context,
            row.status,
            row.detail,
            if row.unread { " · Unread" } else { "" }
        );
        if narrow && !folder && !row.detail.is_empty() {
            body = body
                .child(detail)
                .child(label(description.to_owned()).text_color(c::FG_DIM()));
        } else {
            body = body.child(detail.child(label(description.to_owned()).flex_1()));
        }
        let item = div()
            .id(gpui::SharedString::from(format!(
                "session-switcher-row-{id}-{target:?}"
            )))
            .debug_selector(move || format!("session-switcher-row-{index}"))
            .role(gpui::Role::Button)
            .aria_label(aria)
            .aria_selected(selected)
            .cursor_pointer()
            .min_w_0()
            .flex_1()
            .flex()
            .items_start()
            .gap(rpx(SPACE_LG))
            .rounded(rpx(RADIUS_GROUP))
            .text_color(c::FG())
            .text_size(rpx(TEXT_SMALL))
            .px(rpx(ROW_PX))
            .py(rpx(ROW_PY))
            .border_1()
            .border_color(c::alpha(c::FG(), 0.))
            .when(selected, |el| el.bg(c::BG_HL()).border_color(c::FG_DIM()))
            .when(!selected, |el| el.hover(|style| style.bg(c::BG_HOVER())))
            .child(components::description_icon(glyph))
            .child(body)
            .on_click(cx.listener(move |this, _, w, cx| this.choose(target.clone(), id, w, cx)));
        div()
            .flex()
            .items_center()
            .child(item)
            .when(folder, |line| {
                line.child(self.open_workspace_button(id, false, cx))
            })
            .into_any_element()
    }

    fn empty_results(&self, empty: bool, cx: &mut Context<Self>) -> Div {
        let scope = self.switcher_preview_workspace;
        let no_search = self.switcher_query.trim().is_empty();
        let message = if empty {
            format!(
                "No sessions in {}",
                workspaces(cx).name(self.preview_workspace(cx))
            )
        } else if !no_search {
            "No matching workspaces or sessions".into()
        } else if self.switcher_filter == Filter::Needs {
            "No requests for input".into()
        } else {
            "No unread updates".into()
        };
        let mut panel = div()
            .p(rpx(SPACE_3XL))
            .flex()
            .flex_col()
            .items_center()
            .gap(rpx(SPACE_LG))
            .text_size(rpx(TEXT_BODY))
            .text_color(c::FG_DIM())
            .child(label(message));
        if empty {
            panel = panel.child(
                control("session-switcher-new-session", "New session".into(), false)
                    .debug_selector(|| "session-switcher-new-session".into())
                    .track_focus(&self.switcher_new_session_focus)
                    .tab_index(0)
                    .focus_visible(|style| {
                        style.bg(c::BG_HOVER()).border_1().border_color(c::FG_DIM())
                    })
                    .child(icon("plus", ICON_SM, c::FG()))
                    .child("New session")
                    .on_click(cx.listener(|this, _, w, cx| this.new_session_from_switcher(w, cx))),
            );
        } else if scope.is_some() && self.switcher_menu.is_none() {
            panel = panel.child(
                control("switcher-broaden", "Search all workspaces".into(), false)
                    .child(icon("workspaces", ICON_SM, c::FG_DIM()))
                    .child("Search all workspaces")
                    .on_click(cx.listener(|this, _, w, cx| this.preview(None, w, cx))),
            );
        } else if no_search {
            panel = panel.child(
                control("switcher-reset-filter", "Show all sessions".into(), false)
                    .child(icon("list", ICON_SM, c::FG_DIM()))
                    .child("Show all sessions")
                    .on_click(
                        cx.listener(|this, _, w, cx| this.filter_sessions(Filter::All, w, cx)),
                    ),
            );
        }
        panel
    }

    pub(in crate::views::shell) fn session_switcher(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let results = self.switcher_results(cx);
        let rows = results.rows;
        let selected = self.selected_index(&rows);
        let previewing = selected.is_some_and(|i| !rows[i].target.is_session());
        let direct = selected
            .map(|i| rows[i].workspace)
            .or(self.switcher_preview_workspace);
        let scale = f32::from(window.rem_size()) / crate::zoom::REM_BASE;
        let width = MODAL_W_XL
            .min((f32::from(window.viewport_size().width) / scale - SPACE_LG * 2.).max(0.));
        let height = f32::from(window.viewport_size().height) / scale;
        let top = SWITCHER_TOP.min((height - SWITCHER_MIN_H - APPBAR_H * 3.).max(SPACE_LG));
        let max_h = SWITCHER_MAX_H.min((height - top - SPACE_LG).max(0.));
        let compact = max_h < SWITCHER_MIN_H + APPBAR_H * 2.;
        let narrow = width < MODAL_W_MD;
        let search = components::search_field_well(
            self.switcher_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window),
        )
        .id("session-switcher-search")
        // The input handles movement actions before raw key events reach the overlay.
        .capture_action(cx.listener(|this, _: &MoveLeft, w, cx| {
            this.step_workspace(false, w, cx);
            cx.stop_propagation();
        }))
        .capture_action(cx.listener(|this, _: &MoveRight, w, cx| {
            this.step_workspace(true, w, cx);
            cx.stop_propagation();
        }))
        .capture_action(cx.listener(|this, _: &Backspace, w, cx| {
            if this.can_clear_scope() {
                this.preview(None, w, cx);
                cx.stop_propagation();
            } else {
                cx.propagate();
            }
        }))
        .flex_1()
        .child(icon("search", ICON_MD, c::FG_DIM()))
        .child(
            Input::new(&self.switcher_input)
                .file_drop_overlay(components::file_drop_overlay())
                .aria_label("Find a workspace or session")
                .appearance(false)
                .bordered(false)
                .focus_bordered(false)
                .text_size(rpx(TEXT_BODY))
                .text_color(c::FG())
                .p_0(),
        )
        .when(!self.switcher_query.is_empty(), |el| {
            el.child(
                components::header_control("switcher-clear", "Clear search")
                    .child(icon("close", ICON_SM, c::FG_DIM()))
                    .on_click(
                        cx.listener(|this, _, w, cx| this.update_search(String::new(), w, cx)),
                    ),
            )
        });
        let mut list = div()
            .id("session-switcher-list")
            .debug_selector(|| "session-switcher-list".into())
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.switcher_scroll)
            .border_t_1()
            .border_color(c::BORDER_SOFT())
            .px(rpx(SPACE_LG))
            .pb(rpx(SPACE_LG));
        if rows.is_empty() {
            list = list.child(self.empty_results(results.empty_workspace, cx));
        }
        let mut last = None;
        for (i, row) in rows.into_iter().enumerate() {
            let section = row.section;
            let mut entry = div();
            if last != Some(section) {
                let title = if section == Section::Sessions && last == Some(Section::Titles) {
                    "More matching sessions"
                } else {
                    heading(section)
                };
                entry = entry.child(
                    div()
                        .px(rpx(ROW_PX))
                        .py(rpx(SPACE_LG))
                        .text_size(rpx(TEXT_SMALL))
                        .text_color(c::FG_DIM())
                        .child(title),
                );
                last = Some(section);
            }
            list =
                list.child(entry.child(self.switcher_row(i, row, selected == Some(i), narrow, cx)));
        }
        let escape = if self.switcher_menu.is_some() {
            "Back"
        } else if self.switcher_preview_workspace.is_some() {
            "All workspaces"
        } else {
            "Close"
        };
        let footer = div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_between()
            .gap(rpx(SPACE_SM))
            .px(rpx(SPACE_2XL))
            .py(rpx(SPACE_LG))
            .border_t_1()
            .border_color(c::BORDER_SOFT())
            .text_size(rpx(TEXT_SMALL))
            .text_color(c::FG_DIM())
            .child(label(if narrow {
                "← →  Workspaces    ↑ ↓  Sessions".to_owned()
            } else {
                let action = if previewing {
                    "Preview"
                } else if results.empty_workspace {
                    "New session"
                } else {
                    "Open"
                };
                format!("← →  Workspaces    ↑ ↓  Sessions    Enter  {action}    Esc  {escape}")
            }))
            .when_some(direct, |el, id| {
                el.child(self.open_workspace_button(id, true, cx))
            });
        let panel = div()
            .id("session-switcher")
            .debug_selector(|| "session-switcher".into())
            .w(rpx(width))
            .max_h(rpx(max_h))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(rpx(RADIUS_PANEL))
            .border_1()
            .border_color(c::BORDER())
            .bg(c::SURFACE_RAISED())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(self.workspace_strip(width, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(rpx(SPACE_SM))
                    .p(rpx(SPACE_LG))
                    .flex_shrink_0()
                    .child(search)
                    .child(
                        control("switch-machines", "Computers".into(), false)
                            .child(icon("window-maximize", ICON_SM, c::FG_DIM()))
                            .when(!narrow, |el| el.child("Computers"))
                            .on_click(cx.listener(|this, _, w, cx| {
                                this.close_switcher(w, cx);
                                this.open_machines(w, cx);
                            })),
                    )
                    .child(
                        components::header_control("switcher-close", "Close switcher")
                            .child(icon("close", ICON_SM, c::FG_DIM()))
                            .on_click(cx.listener(|this, _, w, cx| this.close_switcher(w, cx))),
                    ),
            )
            .when(!compact, |panel| {
                panel.child(self.filters(&results.counts, narrow, cx))
            })
            .child(list)
            .when_some(self.switcher_error.as_ref(), |el, error| {
                el.child(
                    div()
                        .id("session-switcher-error")
                        .role(gpui::Role::Alert)
                        .px(rpx(SPACE_3XL))
                        .py(rpx(SPACE_LG))
                        .text_size(rpx(TEXT_SMALL))
                        .text_color(c::RED())
                        .child(error.clone()),
                )
            })
            .when(!compact, |el| el.child(footer));
        let overlay = div()
            .id("session-switcher-overlay")
            .absolute()
            .inset_0()
            .occlude()
            .bg(c::SCRIM())
            .flex()
            .items_start()
            .justify_center()
            .pt(rpx(top))
            .capture_key_down(cx.listener(Self::switcher_key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, w, cx| this.close_switcher(w, cx)),
            )
            .child(panel);
        motion::slow(overlay, "session-switcher-enter", cx)
    }
}
