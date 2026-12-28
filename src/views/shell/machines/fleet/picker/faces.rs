//! Home worktree picker. Selection and removal have independent hit targets.
use super::*;
use crate::views::status::{self, StatusKind};
use gpui::{AnyElement, Div};
use gpui_component::{Disableable, Icon};

const PICKER_WIDTH: f32 = 380.;
const VISIBLE_TREES: f32 = 9.;
const VISIBLE_BASES: f32 = 5.5;
const PROVIDER_COLUMN: f32 = 48.;

fn column() -> Div {
    div().flex().flex_col().min_w_0()
}

fn title(text: impl Into<gpui::SharedString>) -> Div {
    div()
        .min_w_0()
        .text_color(c::FG())
        .text_size(rpx(TEXT_TITLE))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}

fn short_sha(sha: &str) -> String {
    sha.chars().take(7).collect()
}

fn session_row(label: &str) -> Div {
    let Some((provider, title)) = label.split_once(" · ") else {
        return div().child(label.to_owned());
    };
    let provider = match provider {
        "Codex" => "Codex",
        "Claude Code" | "Claude" => "Claude",
        _ => return div().child(label.to_owned()),
    };
    div()
        .flex()
        .gap(rpx(SPACE_LG))
        .items_start()
        .child(
            div()
                .min_w(rpx(PROVIDER_COLUMN))
                .flex_shrink_0()
                .text_size(rpx(TEXT_SMALL))
                .text_color(c::FG_DIM())
                .child(provider),
        )
        .child(div().flex_1().min_w_0().child(title.to_owned()))
}

fn discard_label(review: &Review) -> String {
    let tracked = review
        .changed
        .saturating_sub(review.untracked)
        .saturating_sub(review.ignored);
    let mut groups = [
        (tracked, "modified"),
        (review.untracked, "untracked"),
        (review.ignored, "ignored"),
    ]
    .into_iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, kind)| format!("{n} {kind} file{}", if n == 1 { "" } else { "s" }))
    .collect::<Vec<_>>();
    let last = groups.pop().unwrap_or_default();
    if groups.is_empty() {
        format!("Discard {last}")
    } else {
        format!("Discard {} and {last}", groups.join(", "))
    }
}

impl PickerView {
    pub(super) fn content(&self, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let scale = f32::from(w.rem_size()) / crate::zoom::REM_BASE;
        let size = w.viewport_size();
        let width = (f32::from(size.width) / scale - SPACE_3XL).clamp(0., PICKER_WIDTH);
        let height = (f32::from(size.height) / scale - APPBAR_TOTAL_H - SPACE_3XL).max(FIELD_H);
        column()
            .id("picker-surface")
            .debug_selector(|| "picker-surface".into())
            .role(gpui::Role::Group)
            .aria_label("Worktrees")
            .occlude()
            .w(rpx(width))
            .max_h(rpx(height))
            .overflow_y_scroll()
            .text_size(rpx(TEXT_BODY))
            .line_height(rpx(TEXT_BODY + SPACE_MD))
            .text_color(c::FG())
            .bg(c::SURFACE_RAISED())
            .border_1()
            .border_color(c::BORDER())
            .rounded(rpx(RADIUS_CHROME))
            .child(match self.page {
                Page::List => self.list_face(w, cx),
                Page::Create => self.create_face(w, cx),
                Page::Remove => self.remove_face(w, cx),
            })
            .into_any_element()
    }

    fn feedback(&self, w: &Window, cx: &Context<Self>) -> Option<Div> {
        if self.loading {
            return Some(status::label(
                "picker-loading",
                StatusKind::Working,
                "Checking checkout…",
                ICON_SM,
                cx,
            ));
        }
        if !self.notice.is_empty() {
            return Some(
                column()
                    .gap(rpx(SPACE_SM))
                    .child(status::label(
                        "picker-error",
                        StatusKind::Failed,
                        self.notice.clone(),
                        ICON_SM,
                        cx,
                    ))
                    .child(
                        components::form_actions().child(
                            form_action("picker-retry", "Retry", false, w, cx)
                                .icon(Icon::default().path("icons/refresh.svg"))
                                .debug_selector(|| "picker-retry".into())
                                .disabled(self.waiting)
                                .on_click(cx.listener(|s, _, w, cx| s.act(Action::Retry, w, cx))),
                        ),
                    ),
            );
        }
        (!self.success.is_empty()).then(|| {
            status::label(
                "picker-success",
                StatusKind::Success,
                self.success.clone(),
                ICON_SM,
                cx,
            )
        })
    }

    fn list_face(&self, w: &Window, cx: &Context<Self>) -> Div {
        let header = div()
            .flex()
            .items_center()
            .px(rpx(SPACE_LG))
            .py(rpx(SPACE_SM))
            .gap(rpx(SPACE_MD))
            .child(title("Worktrees"))
            .child(
                div()
                    .flex_1()
                    .whitespace_nowrap()
                    .text_size(rpx(TEXT_SMALL))
                    .text_color(c::FG_DIM())
                    .child(self.rows.len().to_string()),
            )
            .child(
                form_action("picker-new", "New", false, w, cx)
                    .debug_selector(|| "picker-new".into())
                    .icon(Icon::default().path("icons/plus.svg"))
                    .on_click(cx.listener(|s, _, w, cx| s.act(Action::New, w, cx))),
            );
        let rows = column()
            .id("picker-rows")
            .min_h_0()
            .max_h(rpx(MENU_ROW_H * VISIBLE_TREES))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(
                self.rows
                    .iter()
                    .enumerate()
                    .map(|(i, (path, label))| self.row_face(i, path, label, cx)),
            );
        let manage = components::dropdown_row("picker-manage")
            .debug_selector(|| "picker-manage".into())
            .aria_label("Manage checkout and worktrees")
            .hover(|s| s.bg(c::MENU_HOVER()).text_color(c::FG()))
            .when(self.index == self.rows.len(), |s| {
                s.bg(c::MENU_HOVER()).text_color(c::FG())
            })
            .child(icon("panel-right", ICON_SM, c::FG_DIM()).flex_shrink_0())
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child("Manage checkout and worktrees…"),
            )
            .on_click(cx.listener(|s, _, w, cx| s.act(Action::Manage, w, cx)));
        column()
            .p(rpx(SPACE_MD))
            .gap(rpx(SPACE_MD))
            .child(header)
            .when_some(self.feedback(w, cx), |el, note| {
                el.child(note.px(rpx(SPACE_LG)))
            })
            .child(rows)
            .child(
                column()
                    .pt(rpx(SPACE_MD))
                    .border_t_1()
                    .border_color(c::BORDER())
                    .child(manage),
            )
    }

    fn row_face(&self, i: usize, path: &str, label: &str, cx: &Context<Self>) -> Div {
        let selected = path == self.current.checkout;
        let linked = path != self.current.project;
        let focused = self.index == i;
        let removing = focused && self.delete_focused && linked;
        let count = self.active_count(i, cx);
        let activity = if count > 0 {
            Some(format!("{count} active"))
        } else {
            self.changed_count(i, cx)
                .filter(|n| *n > 0)
                .map(|n| format!("{n} change{}", if n == 1 { "" } else { "s" }))
        };
        let choose = components::dropdown_row(("picker-select", i))
            .debug_selector(move || format!("picker-row-{i}"))
            .aria_label(format!("Select {label}"))
            .aria_selected(selected)
            .flex_1()
            .min_w_0()
            .hover(|s| s.bg(c::MENU_HOVER()).text_color(c::FG()))
            .when(selected, |s| {
                s.font_weight(FontWeight::SEMIBOLD).text_color(c::FG())
            })
            .when(focused && !removing, |s| {
                s.bg(c::BORDER()).text_color(c::FG())
            })
            .child(icon("git-branch", ICON_SM, c::FG_DIM()).flex_shrink_0())
            .child(div().min_w_0().flex_1().truncate().child(label.to_owned()))
            .when_some(activity, |s, text| {
                s.child(
                    div()
                        .flex_shrink_0()
                        .whitespace_nowrap()
                        .text_size(rpx(TEXT_SMALL))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c::FG_DIM())
                        .child(text),
                )
            })
            .on_click(cx.listener(move |s, _, w, cx| s.act(Action::Choose(i), w, cx)));
        // Swap in place. The checkmark never handles clicks; only the button opens review.
        let slot = div()
            .relative()
            .size(rpx(MENU_ROW_H))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .when(selected && !removing, |s| {
                s.child(
                    div()
                        .when(linked, |mark| {
                            mark.group_hover("picker-entry", Styled::invisible)
                        })
                        .child(icon("check", ICON_SM, c::FG())),
                )
            })
            .when(linked, |s| {
                s.child(
                    components::header_control_frame(
                        ("picker-remove", i),
                        format!("Review deletion of {label}"),
                        c::BORDER(),
                    )
                    .debug_selector(move || format!("picker-remove-{i}"))
                    .absolute()
                    .inset_0()
                    .size(rpx(MENU_ROW_H))
                    .when(!removing, |s| {
                        s.opacity(0.).group_hover("picker-entry", |s| s.opacity(1.))
                    })
                    .when(removing, |s| s.bg(c::BORDER()))
                    .child(
                        icon(
                            "trash",
                            ICON_SM,
                            if removing { c::RED() } else { c::FG_DIM() },
                        )
                        .group_hover("neutral-control", |glyph| glyph.text_color(c::RED())),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| s.act(Action::Remove(i), w, cx))),
                )
            });
        div()
            .group("picker-entry")
            .flex()
            .items_center()
            .flex_shrink_0()
            .h(rpx(MENU_ROW_H))
            .rounded(rpx(RADIUS_CHROME))
            .when(selected, |s| s.bg(c::MENU_HOVER()))
            .child(choose)
            .child(slot)
    }

    fn create_face(&self, w: &Window, cx: &Context<Self>) -> Div {
        let value = self.value(cx);
        let error = self.error(cx);
        let heading = div()
            .flex()
            .items_center()
            .justify_between()
            .child(title("New worktree"))
            .child(
                components::header_control("picker-close", "Cancel creation")
                    .child(icon("close", ICON_SM, c::FG_DIM()))
                    .on_click(cx.listener(|s, _, w, cx| s.act(Action::Back, w, cx))),
            );
        let preview = if value.is_empty() {
            "—".to_owned()
        } else {
            value.replace(' ', "-")
        };
        let branch = div()
            .flex()
            .gap(rpx(SPACE_LG))
            .child(
                div()
                    .text_size(rpx(TEXT_SMALL))
                    .text_color(c::FG_DIM())
                    .child("Branch"),
            )
            .child(div().flex_1().min_w_0().child(preview));
        let base = components::compact_field_well(self.expanded)
            .id("picker-base")
            .debug_selector(|| "picker-base".into())
            .role(gpui::Role::Button)
            .aria_label("Base branch or revision")
            .aria_expanded(self.expanded)
            .when(!self.bases.is_empty() && !self.waiting, |d| {
                d.tab_index(0)
                    .focus_visible(|s| s.bg(c::BG_HOVER()))
                    .cursor_pointer()
                    .hover(|s| s.bg(c::BG_HOVER()))
                    .on_key_down(cx.listener(|s, e: &gpui::KeyDownEvent, w, cx| {
                        if matches!(e.keystroke.key.as_str(), "enter" | "space") {
                            w.prevent_default();
                            cx.stop_propagation();
                            if !e.is_held {
                                s.act(Action::ToggleBase, w, cx);
                            }
                        }
                    }))
                    .on_click(cx.listener(|s, _, w, cx| s.act(Action::ToggleBase, w, cx)))
            })
            .child(icon("git-branch", ICON_SM, c::FG_DIM()).flex_shrink_0())
            .children(self.base.as_ref().map(base_label))
            .when(self.base.is_none(), |d| {
                d.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(c::FG_DIM())
                        .child("Choose a base"),
                )
            })
            .child(icon("chev-down", ICON_SM, c::FG_DIM()).flex_shrink_0());
        column()
            .p(rpx(SPACE_3XL))
            .gap(rpx(SPACE_LG))
            .flex_shrink_0()
            .child(heading)
            .child(form_field(
                "picker-name",
                "Worktree name",
                &self.name,
                error.as_deref(),
                w,
                cx,
            ))
            .child(branch)
            .child(
                column()
                    .gap(rpx(SPACE_SM))
                    .child(
                        div()
                            .text_size(rpx(TEXT_SMALL))
                            .text_color(c::FG_DIM())
                            .child("Base branch or revision"),
                    )
                    .child(base),
            )
            .when(self.expanded, |s| s.child(self.base_choices(w, cx)))
            .when_some(self.feedback(w, cx), |s, note| s.child(note))
            .child(self.actions("Create and select", false, w, cx))
    }

    fn base_choices(&self, w: &Window, cx: &Context<Self>) -> Div {
        let focus = self.query.read(cx).focus_handle(cx);
        let search = components::search_field_well(focus.is_focused(w))
            .cursor_text()
            .on_mouse_down(MouseButton::Left, move |_, w, cx| focus.focus(w, cx))
            .child(icon("search", ICON_SM, c::FG_DIM()))
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.query)
                        .file_drop_overlay(components::file_drop_overlay())
                        .aria_label("Find a base")
                        .appearance(false)
                        .bordered(false)
                        .focus_bordered(false)
                        .text_size(rpx(TEXT_BODY))
                        .p_0(),
                ),
            );
        let options = self.filtered(cx);
        let choices = column()
            .id("picker-base-choices")
            .max_h(rpx(MENU_ROW_H * VISIBLE_BASES))
            .overflow_y_scroll()
            .track_scroll(&self.bases_scroll)
            .when(options.is_empty(), |el| el.child("No matching revision"))
            .children(options.into_iter().map(|(i, base)| {
                let selected = self.base.as_ref() == Some(&base);
                components::dropdown_row(("picker-base-choice", i))
                    .debug_selector(move || format!("picker-base-{i}"))
                    .aria_selected(selected)
                    .aria_label(format!("{} {}", base.name, base.sha))
                    .when(selected, |s| s.bg(c::MENU_HOVER()).text_color(c::FG()))
                    .when(self.index == i, |s| s.bg(c::BORDER()).text_color(c::FG()))
                    .hover(|s| s.bg(c::MENU_HOVER()).text_color(c::FG()))
                    .child(base_label(&base))
                    .when(selected, |s| s.child(icon("check", ICON_SM, c::FG())))
                    .on_click(cx.listener(move |s, _, w, cx| s.act(Action::Base(i), w, cx)))
            }));
        column()
            .p(rpx(SPACE_MD))
            .gap(rpx(SPACE_SM))
            .rounded(rpx(RADIUS_GROUP))
            .border_1()
            .border_color(c::BORDER())
            .child(search)
            .child(choices)
    }

    fn remove_face(&self, w: &Window, cx: &Context<Self>) -> Div {
        let mut body = column()
            .p(rpx(SPACE_3XL))
            .gap(rpx(SPACE_LG))
            .flex_shrink_0();
        let mut label = "Delete worktree";
        if let Some(review) = &self.review {
            let current = self
                .rows
                .get(self.target)
                .is_some_and(|(path, _)| *path == self.current.checkout);
            let active = !review.sessions.is_empty();
            let detached = review.branch == "(detached)";
            label = match (current, active) {
                (true, true) => "Stop sessions, switch and delete",
                (true, false) => "Switch to main and delete",
                (false, true) => "Stop sessions and delete",
                (false, false) => "Delete worktree",
            };
            let heading = if detached {
                let sha = review
                    .bases
                    .first()
                    .map(|b| short_sha(&b.sha))
                    .unwrap_or_default();
                format!("Delete detached worktree {sha}?")
            } else {
                format!("Delete worktree “{}”?", review.branch)
            };
            body = body.child(title(heading))
                .child(div().text_color(c::FG_DIM()).child(if detached {
                    "All files here will be deleted, including ignored files. Create a branch first to keep detached commits."
                } else {
                    "All files here will be deleted, including ignored files. The branch will remain."
                }));
            if active {
                body = body.child(
                    column()
                        .gap(rpx(SPACE_SM))
                        .child(
                            div()
                                .text_color(c::FG_DIM())
                                .child("These sessions will stop. Saved chats stay in History."),
                        )
                        .children(review.sessions.iter().map(|(_, name)| session_row(name))),
                );
            }
            if current {
                body = body.child(
                    div()
                        .text_color(c::FG_DIM())
                        .child("Your draft and attachments will move to main."),
                );
            }
            if review.changed > 0 {
                body = body.child(
                    components::acknowledgment(
                        "picker-discard",
                        discard_label(review),
                        self.discard,
                    )
                    .debug_selector(|| "picker-discard".into())
                    .when(!self.waiting, |d| {
                        d.on_key_down(cx.listener(|s, e: &gpui::KeyDownEvent, w, cx| {
                            if matches!(e.keystroke.key.as_str(), "space" | "enter") {
                                cx.stop_propagation();
                                w.prevent_default();
                                s.act(Action::Discard, w, cx);
                            }
                        }))
                        .on_click(cx.listener(|s, _, w, cx| s.act(Action::Discard, w, cx)))
                    }),
                );
            }
        } else {
            body = body.child(title("Delete worktree?"));
        }
        body.when_some(self.feedback(w, cx), |s, note| s.child(note))
            .child(self.actions(label, true, w, cx))
    }

    fn actions(
        &self,
        label: &'static str,
        destructive: bool,
        w: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let cancel = form_action("picker-cancel", "Cancel", false, w, cx)
            .icon(Icon::default().path("icons/close.svg"))
            .debug_selector(|| "picker-cancel".into())
            .when(destructive, |b| {
                b.with_focus_handle(self.danger_focus.clone())
            })
            .disabled(self.waiting)
            .on_click(cx.listener(|s, _, w, cx| s.act(Action::Back, w, cx)));
        let submit = if destructive {
            components::dense_action_with_colors(
                "picker-submit",
                label,
                c::RED(),
                c::BG(),
                c::RED(),
                w,
                cx,
            )
            .icon(Icon::default().path("icons/trash.svg"))
        } else {
            form_action("picker-submit", label, true, w, cx)
                .icon(Icon::default().path("icons/plus.svg"))
        };
        components::form_actions()
            .pt(rpx(SPACE_LG))
            .child(cancel)
            .child(
                submit
                    .debug_selector(|| "picker-submit".into())
                    .loading(self.waiting)
                    .disabled(self.waiting || !self.valid(cx))
                    .on_click(cx.listener(|s, _, w, cx| s.act(Action::Submit, w, cx))),
            )
    }
}

fn base_label(base: &Base) -> Div {
    div()
        .flex()
        .gap(rpx(SPACE_LG))
        .items_center()
        .min_w_0()
        .flex_1()
        .child(div().flex_1().min_w_0().truncate().child(base.name.clone()))
        .child(
            div()
                .flex_shrink_0()
                .text_size(rpx(TEXT_SMALL))
                .text_color(c::FG_DIM())
                .child(short_sha(&base.sha)),
        )
}
