use super::*;
use crate::views::components;
use gpui_component::{button::Button, menu::DropdownMenu, Icon, Sizable};

pub(super) fn glyph(name: &str) -> Icon {
    Icon::default()
        .path(format!("icons/{name}.svg"))
        .size(rpx(ICON_SM))
}

fn square(
    id: impl Into<gpui::ElementId>,
    name: &str,
    label: impl Into<SharedString>,
    w: &Window,
    cx: &App,
) -> Button {
    let label = label.into();
    checkout_action(id, label.clone(), false, w, cx)
        .icon_only()
        .icon(glyph(name))
        .tooltip(label)
        .w(rpx(CONTROL_H))
        .px_0()
        .flex_shrink_0()
        .justify_center()
}

fn action(
    id: &'static str,
    label: impl Into<SharedString>,
    symbol: &str,
    w: &Window,
    cx: &App,
) -> Button {
    components::dense_action_with_colors(id, label, c::BG_HOVER(), c::FG_DIM(), c::BG_HL(), w, cx)
        .debug_selector(move || id.into())
        .icon(glyph(symbol))
        .flex_shrink_0()
}

fn counts(added: u64, removed: u64) -> Div {
    div()
        .flex()
        .flex_shrink_0()
        .items_center()
        .gap(rpx(SPACE_SM))
        .text_size(rpx(TEXT_MICRO))
        .child(
            div()
                .text_color(c::STATUS_SUCCESS())
                .child(format!("+{added}")),
        )
        .child(
            div()
                .text_color(c::STATUS_ERROR())
                .child(format!("−{removed}")),
        )
}

fn plural(n: usize, label: &str) -> String {
    format!("{n} {label}{}", if n == 1 { "" } else { "s" })
}

fn row() -> Div {
    div()
        .flex()
        .w_full()
        .min_w_0()
        .items_center()
        .gap(rpx(SPACE_SM))
        .flex_shrink_0()
        .px(rpx(SPACE_2XL))
}

impl Sidebar {
    pub(in crate::views::sidebar::checkout_panel) fn render_changes_body(
        &mut self,
        branch: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let path = self
            .checkout_panel
            .remote_source
            .as_ref()
            .map_or_default(|s| s.path().to_owned());
        let history = self.render_branch_history_entry(path, branch, None, w, cx);
        let state = &self.checkout_panel.changes;
        let pending = state.pending.as_ref();
        let mut body = div()
            .id("home-changes")
            .capture_key_down(cx.listener(Self::file_keys))
            .debug_selector(|| "home-changes".into())
            .flex()
            .flex_col()
            .min_w_0()
            .size_full()
            .text_color(c::FG())
            .text_size(rpx(TEXT_BODY))
            .child(
                row()
                    .pl_0()
                    .pt(rpx(SPACE_LG))
                    .pb(rpx(SPACE_XS))
                    .child(div().min_w_0().flex_1().child(history))
                    .child(
                        square("home-refresh", "refresh", "Refresh Git status", w, cx)
                            .debug_selector(|| "home-refresh".into())
                            .disabled(pending.is_some() && pending != Some(&Pending::Refresh))
                            .loading(pending == Some(&Pending::Refresh))
                            .on_click(cx.listener(|this, _, _, cx| this.refresh_changes(cx))),
                    )
                    .children(
                        state
                            .snapshot
                            .as_ref()
                            .map(|data| self.changes_menu(data, w, cx)),
                    ),
            );
        if let Some(error) = &state.error {
            body = body.child(
                row()
                    .py(rpx(SPACE_SM))
                    .text_size(rpx(TEXT_SMALL))
                    .text_color(c::STATUS_ERROR())
                    .child(error.clone()),
            );
        }
        if let Some(data) = &state.snapshot {
            if let Some((number, lifecycle)) = &state.pr {
                body = body.child(
                    row()
                        .py(rpx(SPACE_SM))
                        .child(
                            checkout_action(
                                "home-pr",
                                format!("Pull request #{number}"),
                                false,
                                w,
                                cx,
                            )
                            .debug_selector(|| "home-pr".into())
                            .icon(glyph("git-pull-request"))
                            .px_0()
                            .min_w_0()
                            .aria_expanded(state.pr_open)
                            .child(icon(
                                if state.pr_open {
                                    "chev-down"
                                } else {
                                    "chev-right"
                                },
                                ICON_SM,
                                c::FG_DIM(),
                            ))
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_changes_pr(cx))),
                        )
                        .child(div().flex_1())
                        .child(
                            div()
                                .text_size(rpx(TEXT_SMALL))
                                .text_color(c::FG_DIM())
                                .child(lifecycle.clone()),
                        ),
                );
            }
            if let Some(text) = state.pr_details.as_ref().filter(|_| state.pr_open) {
                body = body.child(
                    row()
                        .py(rpx(SPACE_SM))
                        .text_size(rpx(TEXT_SMALL))
                        .child(
                            div()
                                .id("home-pr-details")
                                .flex_1()
                                .min_w_0()
                                .max_h(rpx(ROW_H * 4.))
                                .overflow_y_scroll()
                                .child(text.clone()),
                        )
                        .child(
                            square("home-close-pr", "close", "Hide pull request", w, cx)
                                .on_click(cx.listener(|this, _, _, cx| this.toggle_changes_pr(cx))),
                        ),
                );
            }
            for incoming in [true, false] {
                let (n, dir, verb, mark, commits) = if incoming {
                    (data.behind, "incoming", "Pull", "download", &data.incoming)
                } else {
                    (data.ahead, "outgoing", "Push", "arrow-up", &data.outgoing)
                };
                if n == 0 {
                    continue;
                }
                let open = state.commits == Some(incoming);
                let syncing = state.pending == Some(Pending::Sync) && incoming == (data.behind > 0);
                body = body.child(
                    row()
                        .py(rpx(SPACE_SM))
                        .child(
                            checkout_action(
                                format!("home-{dir}"),
                                plural(n, &format!("{dir} commit")),
                                false,
                                w,
                                cx,
                            )
                            .flex_1()
                            .min_w_0()
                            .px_0()
                            .icon(glyph("git"))
                            .child(icon("chev-down", ICON_SM, c::FG_DIM()))
                            .aria_expanded(open)
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.checkout_panel.changes.commits =
                                        (!open).then_some(incoming);
                                    cx.notify();
                                },
                            )),
                        )
                        .child(
                            action(
                                if incoming { "home-pull" } else { "home-push" },
                                verb,
                                mark,
                                w,
                                cx,
                            )
                            .disabled((!state.ready() || !incoming && data.behind > 0) && !syncing)
                            .loading(syncing)
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.run_changes(
                                        Pending::Sync,
                                        if incoming { Repo::Pull } else { Repo::Push },
                                        cx,
                                    );
                                },
                            )),
                        ),
                );
                if open {
                    body = body.child(
                        div()
                            .id(format!("changes-{dir}-commits"))
                            .max_h(rpx(ROW_H * 3.))
                            .overflow_y_scroll()
                            .flex_shrink_0()
                            .children(commits.iter().map(|s| {
                                row()
                                    .text_size(rpx(TEXT_SMALL))
                                    .child(div().truncate().child(s.clone()))
                            })),
                    );
                }
            }
            if let Some(undo) = data.undo.clone() {
                body = body.child(
                    row()
                        .py(rpx(SPACE_SM))
                        .child(
                            div()
                                .flex_1()
                                .text_size(rpx(TEXT_SMALL))
                                .child("Edits discarded"),
                        )
                        .child(
                            action("home-undo", "Undo", "reset", w, cx)
                                .loading(pending == Some(&Pending::Undo))
                                .disabled(!state.ready() && pending != Some(&Pending::Undo))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.run_changes(
                                        Pending::Undo,
                                        Repo::Edit(Edit::RestoreEdits(undo.clone())),
                                        cx,
                                    );
                                })),
                        ),
                );
            }
            if !data.files.is_empty() {
                body = body.child(self.changed_files(data, w, cx));
            } else if data.upstream.is_none() && !data.head.is_empty() {
                if let Some(input) = &state.remote {
                    body = body.child(self.changes_editor(input, "", true, w, cx));
                }
            } else if data.behind + data.ahead == 0 && data.undo.is_none() {
                body = body.child(
                    row()
                        .h(rpx(ROW_H))
                        .child(icon("status-success", ICON_MD, c::STATUS_SUCCESS()))
                        .child("Up to date"),
                );
            }
        } else if !state.stale {
            body = body.child(checkout_status(false, cx));
        }
        body.child(self.home_tools(w, cx)).into_any_element()
    }

    fn changes_menu(&self, data: &Snapshot, w: &Window, cx: &mut Context<Self>) -> AnyElement {
        let state = &self.checkout_panel.changes;
        let can_group = data.files.len() > 1;
        let grouped = state.grouped;
        let can_discard = data.tracked && !data.head.is_empty() && state.query(cx).is_empty();
        let can_revert = data.files.is_empty()
            && !data.head.is_empty()
            && data.behind == 0
            && data.undo.is_none();
        let head = data.head.clone();
        let pr = state.pr_open;
        let revision = data.revision.clone();
        let source = self.checkout_panel.remote_source.clone();
        let owner = cx.entity().downgrade();
        let busy =
            state.pending == Some(Pending::More) || state.pr_task.is_some() && state.pr.is_none();
        square("home-more", "more", "More Git actions", w, cx)
            .debug_selector(|| "home-more".into())
            .loading(busy)
            .disabled(!state.ready() && !busy)
            .dropdown_menu(move |menu, w, _| {
                let mut menu = components::dropdown_menu(menu, w);
                let mut items = vec![(
                    if pr {
                        "Hide pull request"
                    } else {
                        "View pull request"
                    },
                    "git-pull-request",
                    None,
                )];
                if can_group {
                    items.push((
                        if grouped {
                            "Show flat list"
                        } else {
                            "Group by type"
                        },
                        "list",
                        None,
                    ));
                }
                items.push(("Fetch", "refresh", Some(Repo::Fetch)));
                if can_discard {
                    items.push((
                        "Discard tracked edits",
                        "trash",
                        Some(Repo::Edit(Edit::SaveEdits)),
                    ));
                }
                if can_revert {
                    items.push((
                        "Revert last commit",
                        "history",
                        Some(Repo::Edit(Edit::Revert(head.clone()))),
                    ));
                }
                for (label, symbol, op) in items {
                    let owner = owner.clone();
                    let revision = revision.clone();
                    let source = source.clone();
                    if matches!(symbol, "trash" | "history") {
                        menu = menu.separator();
                    }
                    menu = menu.item(components::project_menu_action(label, symbol).on_click(
                        move |_, _, cx| {
                            let _ = owner.update(cx, |this, cx| {
                                let state = &mut this.checkout_panel.changes;
                                if this.checkout_panel.remote_source != source
                                    || !state.ready()
                                    || state
                                        .snapshot
                                        .as_ref()
                                        .is_none_or(|s| s.revision != revision)
                                {
                                    return;
                                }
                                if let Some(op) = op.clone() {
                                    this.run_changes(Pending::More, op, cx);
                                } else if symbol == "list" {
                                    state.grouped = !state.grouped;
                                    cx.notify();
                                } else {
                                    this.toggle_changes_pr(cx);
                                }
                            });
                        },
                    ));
                }
                menu
            })
            .into_any_element()
    }

    fn changed_files(&self, data: &Snapshot, w: &Window, cx: &mut Context<Self>) -> Div {
        let state = &self.checkout_panel.changes;
        let count = data.files.len();
        let files = state.visible(data, cx);
        let many = count > 1;
        let open = !state.collapsed;
        let query = !state.query(cx).is_empty();
        let label = if query {
            format!("{} of {count}", files.len())
        } else {
            plural(count, "file")
        };
        let totals = files.iter().fold((0u64, 0u64), |(a, d), f| {
            (a + u64::from(f.added), d + u64::from(f.removed))
        });
        let header = checkout_action("home-file-count", label, false, w, cx)
            .debug_selector(|| "checkout-changes-heading".into())
            .h(rpx(ROW_H))
            .min_w_0()
            .text_size(rpx(TEXT_BODY))
            .px_0()
            .gap(rpx(SPACE_MD))
            .text_color(c::FG())
            .icon(glyph("diff"))
            .child(icon(
                if open { "chev-down" } else { "chev-right" },
                ICON_SM,
                c::FG_DIM(),
            ))
            .aria_expanded(open)
            .on_click(cx.listener(|this, _, _, cx| {
                let st = &mut this.checkout_panel.changes;
                st.collapsed = !st.collapsed;
                cx.notify();
            }));
        let mut head = row()
            .py(rpx(SPACE_SM + SPACE_XS * 0.5))
            .child(header)
            .child(div().flex_1().min_w_0());
        if many {
            if !query
                && self
                    .checkout_panel
                    .frame
                    .is_none_or(|f| f.width >= pane::DEFAULT_WIDTH)
            {
                head = head.child(counts(totals.0, totals.1));
            }
            head = head.child(
                square("home-filter", "search", "Filter files by path", w, cx)
                    .debug_selector(|| "home-filter".into())
                    .disabled(state.pending.is_some())
                    .on_click(cx.listener(|this, _, w, cx| {
                        this.checkout_panel.changes.collapsed = false;
                        this.toggle_file_filter(w, cx);
                    })),
            );
            if open && !files.is_empty() {
                let staged = files.iter().all(|f| fully_staged(data, &f.path));
                let paths = files
                    .iter()
                    .filter(|f| staged || !fully_staged(data, &f.path))
                    .map(|f| f.path.clone())
                    .collect::<Vec<_>>();
                let verb = if staged { "Unstage" } else { "Stage" };
                let scope = if query {
                    paths.len().to_string()
                } else {
                    "all".into()
                };
                let loading = state.pending == Some(Pending::Bulk);
                head = head.child(
                    action(
                        "home-bulk",
                        format!("{verb} {scope}"),
                        if staged { "minus" } else { "plus" },
                        w,
                        cx,
                    )
                    .disabled(!state.ready() && !loading)
                    .loading(loading)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.run_changes(
                            Pending::Bulk,
                            Repo::Edit(Edit::Files {
                                paths: paths.clone(),
                                staged,
                            }),
                            cx,
                        );
                    })),
                );
            }
        }
        let mut section = div()
            .flex()
            .flex_col()
            .min_w_0()
            .w_full()
            .when(many && open, |d| d.flex_1().min_h(rpx(ROW_H * 3.)))
            .when(!many || !open, gpui::Styled::flex_shrink_0)
            .child(head);
        if !open {
            return section;
        }
        if let Some(input) = &state.filter {
            section = section.child(
                row().pb(rpx(SPACE_SM)).child(
                    components::compact_field_well(input.read(cx).focus_handle(cx).is_focused(w))
                        .flex()
                        .w_full()
                        .items_center()
                        .gap(rpx(SPACE_SM))
                        .px(rpx(SPACE_MD))
                        .child(icon("search", ICON_SM, c::FG_DIM()))
                        .child(div().flex_1().min_w_0().child(field(
                            input,
                            "Filter files by path",
                            state.pending.is_some(),
                        )))
                        .child(
                            square("close-changes-filter", "close", "Close filter", w, cx)
                                .on_click(
                                    cx.listener(|this, _, w, cx| this.toggle_file_filter(w, cx)),
                                ),
                        ),
                ),
            );
        }
        let mut list = div()
            .id("changed-files")
            .debug_selector(|| "changed-files".into())
            .role(gpui::Role::Group)
            .aria_label("Changed files")
            .w_full()
            .min_w_0()
            .px(rpx(SPACE_2XL))
            .pt(rpx(SPACE_XS))
            .pb(rpx(SPACE_SM))
            .when(many, |d| {
                d.flex_1()
                    .min_h(rpx(ROW_H * 2.))
                    .overflow_y_scroll()
                    .track_scroll(&state.list)
            });
        if files.is_empty() {
            list = list.child(div().text_color(c::FG_DIM()).child("No matching files"));
        }
        let mut group = None;
        for file in &files {
            if state.grouped {
                let kind = data.classifier.classify(&file.path).0;
                if group != Some(kind) {
                    group = Some(kind);
                    list = list.child(
                        div()
                            .h(rpx(ROW_H))
                            .flex()
                            .items_center()
                            .text_size(rpx(TEXT_SMALL))
                            .text_color(c::FG_DIM())
                            .child(kind.label()),
                    );
                }
            }
            list = list.child(self.change_row(file, data, w, cx));
        }
        section = section.child(list);
        if !data.staged.is_empty() {
            if let Some(input) = &state.message {
                let hidden = data
                    .staged
                    .iter()
                    .filter(|p| !files.iter().any(|f| f.path == **p))
                    .count();
                let caption = if hidden > 0 {
                    format!("{} staged · {hidden} hidden", data.staged.len())
                } else if let Some(n) = data.staged_lines {
                    format!("{} staged", plural(n, "line"))
                } else {
                    format!("{} staged", plural(data.staged.len(), "file"))
                };
                section = section.child(self.changes_editor(input, &caption, false, w, cx));
            }
        }
        section
    }

    fn change_row(
        &self,
        file: &FileChange,
        data: &Snapshot,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let state = &self.checkout_panel.changes;
        let path = file.path.clone();
        let selected = state.selected.as_ref() == Some(&path);
        let full = fully_staged(data, &path);
        let partial = !full && data.staged.contains(&path);
        let (parent, name) = path.rsplit_once('/').unwrap_or(("", &path));
        let pending = Pending::File(path.clone());
        let busy = state.pending.as_ref() == Some(&pending);
        let label = if full {
            "Unstage"
        } else if partial {
            "Stage rest of"
        } else {
            "Stage"
        };
        let accessible = format!("{label} {path}");
        let click = path.clone();
        let stats = if partial {
            let progress = state
                .patch
                .as_ref()
                .and_then(|p| p.as_ref().ok())
                .filter(|r| selected && r.staged.len() > 1)
                .map_or_else(
                    || "Partial".into(),
                    |r| {
                        format!(
                            "{}/{} staged",
                            r.staged.iter().filter(|s| **s == Some(true)).count(),
                            r.staged.len()
                        )
                    },
                );
            div()
                .flex_shrink_0()
                .text_size(rpx(TEXT_MICRO))
                .text_color(c::STATUS_SUCCESS())
                .child(progress)
        } else {
            counts(file.added.into(), file.removed.into())
        };
        div()
            .h(rpx(ROW_H))
            .flex()
            .items_center()
            .gap(rpx(SPACE_SM))
            .pl(rpx(SPACE_SM))
            .rounded(rpx(RADIUS_CONTROL))
            .when(selected, |d| d.bg(c::BG_HOVER()))
            .hover(|s| s.bg(c::BG_HOVER()))
            .child(
                checkout_action(
                    format!("changes-open-{path}"),
                    format!(
                        "Review {path}, {} added, {} removed",
                        file.added, file.removed
                    ),
                    false,
                    w,
                    cx,
                )
                .when_some(state.row_focus.get(&path), |b, pair| {
                    b.with_focus_handle(pair[0].clone())
                })
                .debug_selector(move || format!("changes-file-{click}"))
                .icon_only()
                .tooltip(path.clone())
                .px_0()
                .h(rpx(ROW_H))
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .min_w_0()
                        .flex_1()
                        .gap(rpx(SPACE_SM))
                        .child(icon("file", ICON_SM, c::FG_DIM()).flex_shrink_0())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(rpx(SPACE_MD))
                                .min_w_0()
                                .flex_1()
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(rpx(TEXT_BODY))
                                        .text_color(c::FG())
                                        .font_weight(gpui::FontWeight::MEDIUM)
                                        .child(name.to_string()),
                                )
                                .when(!parent.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .min_w_0()
                                            .flex_1()
                                            .truncate()
                                            .text_size(rpx(TEXT_MICRO))
                                            .text_color(c::FG_DIM())
                                            .child(parent.to_string()),
                                    )
                                }),
                        )
                        .child(stats),
                )
                .on_click(cx.listener({
                    let path = path.clone();
                    move |this, _, window, cx| this.choose_change(path.clone(), window, cx)
                })),
            )
            .child(
                square(
                    format!("changes-stage-{path}"),
                    if full { "check" } else { "plus" },
                    accessible,
                    w,
                    cx,
                )
                .debug_selector({
                    let path = path.clone();
                    move || format!("changes-stage-{path}")
                })
                .when_some(state.row_focus.get(&path), |b, pair| {
                    b.with_focus_handle(pair[1].clone())
                })
                .when(full, |b| b.text_color(c::STATUS_SUCCESS()))
                .disabled(!state.ready() && !busy)
                .loading(busy)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.stage_path(path.clone(), pending.clone(), cx);
                })),
            )
    }

    fn changes_editor(
        &self,
        input: &Entity<InputState>,
        caption: &str,
        publish: bool,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let state = &self.checkout_panel.changes;
        let (label, text, mark, id, action) = if publish {
            (
                "Remote name",
                "Publish",
                "git-publish",
                "home-publish",
                Pending::Sync,
            )
        } else {
            (
                "Commit message",
                "Commit",
                "git",
                "home-commit",
                Pending::Commit,
            )
        };
        let busy = state.pending == Some(action);
        let disabled = !state.ready() || input.read(cx).value().trim().is_empty();
        pane::stack()
            .debug_selector(|| "changes-composer".into())
            .px(rpx(SPACE_2XL))
            .pt(rpx(SPACE_LG))
            .pb(rpx(SPACE_SM))
            .gap(rpx(SPACE_LG))
            .child(
                components::compact_field_well(input.read(cx).focus_handle(cx).is_focused(w))
                    .w_full()
                    .px(rpx(SPACE_LG))
                    .h(rpx(ROW_H + CONTROL_H - SPACE_XS))
                    .gap_0()
                    .items_start()
                    .justify_center()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(rpx(TEXT_MICRO))
                            .text_color(c::FG_DIM())
                            .child(label),
                    )
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .h(rpx(CONTROL_H))
                            .child(field(input, label, busy)),
                    ),
            )
            .child(
                row()
                    .px_0()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(rpx(TEXT_SMALL))
                            .text_color(c::FG_DIM())
                            .child(caption.to_owned()),
                    )
                    .child(
                        transcript_action(id, text, true, w, cx)
                            .debug_selector(move || id.into())
                            .icon(glyph(mark))
                            .loading(busy)
                            .disabled(disabled && !busy)
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.submit_changes(publish, cx)),
                            ),
                    ),
            )
    }
}

fn field(input: &Entity<InputState>, label: &'static str, disabled: bool) -> Input {
    Input::new(input)
        .small()
        .aria_label(label)
        .disabled(disabled)
        .file_drop_overlay(components::file_drop_overlay())
        .appearance(false)
        .bordered(false)
        .focus_bordered(false)
        .h(rpx(CONTROL_H))
        .text_size(rpx(TEXT_SMALL))
        .p_0()
}
