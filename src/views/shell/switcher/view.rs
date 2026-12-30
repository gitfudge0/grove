//! The workspace and filter controls stay fixed while sessions scroll.
use super::*;
use crate::views::shell::{SWITCHER_MAX_H, SWITCHER_MIN_H, SWITCHER_TOP};
use crate::{
    icons::icon,
    theme as c,
    views::{components, motion, rpx, status, tokens::*},
};
use gpui::{div, prelude::*, AnyElement, Div, FontWeight, MouseButton, Stateful};
use gpui_component::input::{Backspace, Input, MoveLeft, MoveRight, SelectLeft, SelectRight};
use results::Counts;

fn key_hint(text: &'static str) -> Div {
    div()
        .flex_shrink_0()
        .px(rpx(SPACE_SM))
        .rounded(rpx(RADIUS_CONTROL))
        .bg(c::alpha(c::FG(), 0.07))
        .text_size(rpx(TEXT_MICRO))
        .font_weight(FontWeight::MEDIUM)
        .child(text)
}

fn control(id: impl Into<gpui::ElementId>, label: String, selected: bool) -> Stateful<Div> {
    let recipe = components::DENSE_ACTION_RECIPE;
    div()
        .id(id)
        .role(gpui::Role::Button)
        .aria_label(label)
        .group("neutral-control")
        .cursor_pointer()
        .min_w_0()
        .h(rpx(recipe.height + SPACE_SM))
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
        .when(selected, |el| el.bg(c::alpha(c::FG(), 0.09)))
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
                .child(key_hint(if cfg!(target_os = "macos") {
                    "⌘ Enter"
                } else {
                    "Ctrl Enter"
                }))
        })
        .on_click(cx.listener(move |this, _, w, cx| {
            this.open_switcher_target(SwitchTarget::Workspace(id), w, cx);
        }))
    }

    fn filters(&self, counts: &Counts, narrow: bool, cx: &mut Context<Self>) -> Div {
        let bar = div()
            .flex()
            .items_center()
            .flex_shrink_0()
            .gap(rpx(SPACE_SM))
            .px(rpx(SPACE_LG))
            .py(rpx(SPACE_LG))
            .bg(c::BG_RAIL())
            .when(narrow, |el| el.flex_col());
        if self.switcher_menu.is_some() {
            return bar.child(
                control("switcher-back", "Back to sessions".into(), false)
                    .child(icon("arrow-left", ICON_SM, c::FG_DIM()))
                    .child("Back to sessions")
                    .on_click(cx.listener(|this, _, w, cx| this.toggle_workspaces(w, cx))),
            );
        }
        let scope = self
            .switcher_preview_workspace
            .map(|id| workspaces(cx).name(id))
            .unwrap_or("All workspaces");
        let scope_button = control(
            "switcher-more",
            format!("Browse workspaces, {scope}"),
            false,
        )
        .debug_selector(|| "switcher-more".into())
        .child(icon("workspaces", ICON_MD, c::FG_DIM()))
        .child(label(scope.to_owned()).text_color(c::FG()))
        .child(key_hint("@"))
        .when(self.switcher_query.is_empty() && !narrow, |el| {
            el.child(key_hint("← →"))
        })
        .on_click(cx.listener(|this, _, w, cx| this.toggle_workspaces(w, cx)));
        let filters = div()
            .flex()
            .items_center()
            .gap(rpx(SPACE_SM))
            .children(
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
            .when(self.switcher_query.is_empty(), |el| {
                el.child(key_hint("Shift ← →").text_color(c::FG_DIM()))
            });
        bar.child(scope_button)
            .when(!narrow, |el| el.child(div().flex_1()))
            .child(filters)
    }

    fn switcher_row(
        &self,
        index: usize,
        row: SwitcherRow,
        selected: bool,
        narrow: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = &row.source;
        let target = row.target;
        let folder = match target {
            SwitchTarget::Workspace(id) => Some(id),
            _ => None,
        };
        let query = self
            .switcher_query
            .trim()
            .trim_start_matches('@')
            .to_lowercase();
        let matched = |text: &str| {
            let ranges = crate::views::sidebar::history_match_ranges(text, &query);
            let style = gpui::HighlightStyle {
                background_color: Some(c::BORDER_STRONG()),
                color: Some(c::FG()),
                ..Default::default()
            };
            gpui::StyledText::new(text.to_owned())
                .with_highlights(ranges.into_iter().map(|range| (range, style)))
        };
        let mut body = div().flex_1().min_w_0().flex().flex_col();
        let title = div()
            .min_w_0()
            .truncate()
            .text_size(rpx(TEXT_TITLE))
            .line_height(rpx(SPACE_20))
            .font_weight(FontWeight::SEMIBOLD)
            .child(matched(&row.title));
        if let Some(id) = folder {
            body = body.child(title).child(
                div()
                    .flex()
                    .items_center()
                    .gap(rpx(SPACE_SM))
                    .text_color(c::FG_DIM())
                    .child(label(row.context.clone()))
                    .when(id == workspaces(cx).active, |el| {
                        el.child(icon("check", ICON_SM, c::FG_DIM()))
                            .child("Current")
                    }),
            );
        } else {
            let mut meta = div()
                .flex()
                .items_center()
                .gap(rpx(SPACE_SM))
                .h(rpx(SPACE_20))
                .text_size(rpx(TEXT_MICRO))
                .text_color(c::FG_DIM());
            if self.switcher_preview_workspace.is_none() {
                let glyph = if matches!(target, SwitchTarget::Remote(_)) {
                    "laptop"
                } else {
                    "workspaces"
                };
                meta = meta.child(icon(glyph, ICON_SM, c::FG_DIM())).child(
                    div()
                        .min_w_0()
                        .truncate()
                        .child(matched(name))
                        .mr(rpx(SPACE_SM)),
                );
            }
            if let Some(identity) = row.project_identity.filter(|_| !row.project.is_empty()) {
                meta = meta
                    .child(components::project_symbol(identity, ICON_SM))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(matched(&row.project))
                            .mr(rpx(SPACE_SM)),
                    );
            }
            if !row.worktree.is_empty() {
                meta = meta
                    .child(icon("git-branch", ICON_SM, c::FG_DIM()))
                    .child(div().min_w_0().truncate().child(matched(&row.worktree)));
            }
            meta = meta
                .child(div().flex_1())
                .child(
                    div()
                        .flex_shrink_0()
                        .child(icon(row.icon, ICON_LG, c::FG_DIM())),
                );
            let kind = if row.unread {
                status::StatusKind::Info
            } else {
                status::session_kind(&row.status)
            };
            let state = if row.unread { "Unread" } else { &row.status };
            let detail = if row.unread && row.status == "Plan ready" && row.detail.is_empty() {
                "Plan ready"
            } else {
                &row.detail
            };
            let mark = if row.unread {
                icon("status-dot", ICON_MD, kind.color()).into_any_element()
            } else {
                status::mark(format!("switcher-status-{target:?}"), kind, ICON_MD, cx)
            };
            let footer = div()
                .flex()
                .items_center()
                .min_h(rpx(CHROME_CONTROL_H))
                .gap(rpx(SPACE_SM))
                .text_color(c::FG_DIM())
                .child(mark)
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(rpx(TEXT_MICRO))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(kind.color())
                        .child(state.to_owned()),
                )
                .when_some(row.tasks, |el, (done, total)| {
                    el.child(
                        div()
                            .ml(rpx(SPACE_SM))
                            .flex_shrink_0()
                            .child(crate::views::sidebar::switcher_progress(index, done, total)),
                    )
                })
                .when(!detail.is_empty(), |el| {
                    el.child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .ml(rpx(SPACE_SM))
                            .border_l_1()
                            .border_color(c::BORDER())
                            .pl(rpx(SPACE_LG))
                            .line_height(rpx(CARD_LINE_SM_H))
                            .truncate()
                            .child(matched(detail)),
                    )
                });
            body = body
                .child(meta)
                .child(title.mt(rpx(SPACE_SM)))
                .child(footer);
        }
        let mut aria = format!(
            "{} · {} · {} · {} · {}{}",
            row.title,
            row.context,
            row.icon,
            row.status,
            row.detail,
            if row.unread { " · Unread" } else { "" }
        );
        if let Some((done, total)) = row.tasks {
            aria.push_str(&format!(" · {done} of {total} tasks complete"));
        }
        let item = div()
            .id(gpui::SharedString::from(format!(
                "session-switcher-row-{target:?}"
            )))
            .debug_selector(move || format!("session-switcher-row-{index}"))
            .role(gpui::Role::Button)
            .aria_label(aria)
            .aria_selected(selected)
            .cursor_pointer()
            .min_w_0()
            .flex_1()
            .flex()
            .items_center()
            .gap(rpx(SPACE_LG))
            .rounded(rpx(RADIUS_GROUP))
            .text_color(c::FG())
            .text_size(rpx(TEXT_SMALL))
            .px(rpx(ROW_PX))
            .py(rpx(ROW_PY + SPACE_XS))
            .when(!selected && row.status == "Needs you", |el| {
                el.bg(c::AMBER_ROW_TINT())
            })
            .when(selected, |el| el.bg(c::alpha(c::FG(), 0.09)))
            .when(!selected, |el| el.hover(|style| style.bg(c::BG_HOVER())))
            .when(folder.is_some(), |el| {
                el.child(icon("folder", ICON_LG, c::FG_DIM()))
            })
            .child(body)
            .when(folder.is_some() && !narrow, |el| {
                el.child(label("Preview").text_color(c::FG_DIM()))
            })
            .on_click(cx.listener(move |this, _, w, cx| this.choose(target.clone(), w, cx)));
        div()
            .flex()
            .items_center()
            .when_some(folder, |el, id| {
                el.debug_selector(move || format!("switcher-workspace-{id}"))
            })
            .child(item)
            .when_some(folder, |line, id| {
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
        } else if !no_search {
            panel = panel.child(
                control("switcher-reset-search", "Clear search".into(), false)
                    .child(icon("close", ICON_SM, c::FG_DIM()))
                    .child("Clear search")
                    .on_click(cx.listener(|this, _, w, cx| this.clear_search(w, cx))),
            );
        } else if scope.is_some() && self.switcher_filter == Filter::All {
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
            .and_then(|i| rows[i].target.workspace())
            .or(self.switcher_preview_workspace);
        let scale = f32::from(window.rem_size()) / crate::zoom::REM_BASE;
        let width = MODAL_W_XL
            .min((f32::from(window.viewport_size().width) / scale - SPACE_LG * 2.).max(0.));
        let height = f32::from(window.viewport_size().height) / scale;
        let top = SWITCHER_TOP.min((height - SWITCHER_MIN_H - APPBAR_H * 3.).max(SPACE_LG));
        let max_h = SWITCHER_MAX_H.min((height - top - SPACE_LG).max(0.));
        let compact = max_h < SWITCHER_MIN_H + APPBAR_H * 2.;
        let narrow = width < MODAL_W_LG;
        let search = components::search_field_well(
            self.switcher_input
                .read(cx)
                .focus_handle(cx)
                .is_focused(window),
        )
        .rounded_none()
        .border_color(c::alpha(c::FG(), 0.))
        .id("session-switcher-search")
        // The input handles movement actions before raw key events reach the overlay.
        .when(self.switcher_query.is_empty(), |el| {
            el.capture_action(cx.listener(|this, _: &MoveLeft, w, cx| {
                this.step_workspace(false, w, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &MoveRight, w, cx| {
                this.step_workspace(true, w, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &SelectLeft, w, cx| {
                this.step_filter(false, w, cx);
                cx.stop_propagation();
            }))
            .capture_action(cx.listener(|this, _: &SelectRight, w, cx| {
                this.step_filter(true, w, cx);
                cx.stop_propagation();
            }))
        })
        .capture_action(cx.listener(|this, _: &Backspace, w, cx| {
            if this.can_clear_scope() {
                this.preview(None, w, cx);
                cx.stop_propagation();
            } else {
                cx.propagate();
            }
        }))
        .flex_1()
        .child(icon("search", ICON_LG, c::FG_DIM()))
        .child(
            Input::new(&self.switcher_input)
                .file_drop_overlay(components::file_drop_overlay())
                .aria_label("Find a workspace or session")
                .appearance(false)
                .bordered(false)
                .focus_bordered(false)
                .text_size(rpx(TEXT_TITLE))
                .text_color(c::FG())
                .p_0(),
        )
        .when(!self.switcher_query.is_empty(), |el| {
            el.child(
                components::header_control("switcher-clear", "Clear search")
                    .child(icon("close", ICON_SM, c::FG_DIM()))
                    .on_click(cx.listener(|this, _, w, cx| this.clear_search(w, cx))),
            )
        });
        let mut list = div()
            .id("session-switcher-list")
            .debug_selector(|| "session-switcher-list".into())
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.switcher_scroll)
            .px(rpx(SPACE_LG))
            .pb(rpx(SPACE_LG));
        if rows.is_empty() {
            list = list.child(self.empty_results(results.empty_workspace, cx));
        }
        let mut last = None;
        for (i, row) in rows.into_iter().enumerate() {
            let section = row.section;
            let mut entry = div().when(
                last == Some(section) || self.switcher_filter != Filter::All,
                |el| el.pt(rpx(SPACE_MD)),
            );
            if last != Some(section)
                && (self.switcher_filter == Filter::All || self.switcher_menu.is_some())
            {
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
                        .text_color(match section {
                            Section::Needs => c::STATUS_WARNING(),
                            Section::Unread | Section::Working => c::STATUS_INFO(),
                            Section::Review => c::STATUS_SUCCESS(),
                            Section::Ready => c::STATUS_NEUTRAL(),
                            _ => c::FG_DIM(),
                        })
                        .child(title),
                );
            }
            last = Some(section);
            list =
                list.child(entry.child(self.switcher_row(i, row, selected == Some(i), narrow, cx)));
        }
        let action = if previewing {
            "Preview"
        } else if results.empty_workspace {
            "New session"
        } else {
            "Open session"
        };
        let footer = div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(rpx(SPACE_MD))
            .px(rpx(SPACE_2XL))
            .py(rpx(SPACE_XL))
            .bg(c::BG_RAIL())
            .text_size(rpx(TEXT_SMALL))
            .text_color(c::FG_DIM())
            .when(!narrow, |el| el.child(key_hint("↑ ↓")).child("Move"))
            .when(selected.is_some() || results.empty_workspace, |el| {
                el.child(key_hint("Enter").text_color(c::FG()))
                    .child(label(action).text_color(c::FG()))
            })
            .when(!narrow || direct.is_none(), |el| {
                el.child(key_hint("Esc")).child(label(self.escape_label()))
            })
            .child(div().flex_1())
            .when_some(direct, |el, id| {
                el.child(self.open_workspace_button(id, true, cx))
            });
        let panel = div()
            .id("session-switcher")
            .debug_selector(|| "session-switcher".into())
            .w(rpx(width))
            .h(rpx(max_h))
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(rpx(RADIUS_PANEL))
            .border_1()
            .border_color(c::BORDER())
            .bg(c::SURFACE_RAISED())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(rpx(SPACE_SM))
                    .px(rpx(SPACE_LG))
                    .py(rpx(SPACE_MD))
                    .when(
                        self.switcher_input
                            .read(cx)
                            .focus_handle(cx)
                            .is_focused(window),
                        |el| el.bg(c::BG_HOVER()),
                    )
                    .flex_shrink_0()
                    .child(search)
                    .when(self.switcher_query.is_empty(), |el| {
                        el.child(
                            components::header_control("switcher-close", "Close switcher")
                                .size(rpx(ICON_BTN_W))
                                .child(icon("close", ICON_20, c::FG_DIM()))
                                .on_click(cx.listener(|this, _, w, cx| this.close_switcher(w, cx))),
                        )
                    }),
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
