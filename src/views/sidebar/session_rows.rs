//! Session and home terminal rows, status, and list presentation.

use super::{
    c, icon, managed_session_status, motion, multi_project, navigation_status, rpx,
    session_age_label, session_diff_status, session_display_title, session_root_inventory,
    session_scope, session_status_icon, single_line_session_title, task_glance, Action,
    ActivityState, Duration, Instant, Selection, SessionId, SessionMeta, Sidebar, HIERARCHY_INSET,
    ROW_H, SESSION_LAUNCHER_SIZE, SESSION_LEADING_INSET, SESSION_LIST_CARD_H,
    SESSION_LIST_FOOTER_H, SESSION_LIST_HEADER_H, SESSION_LIST_TITLE_H, SESSION_META_LINE_H,
    SESSION_TITLE_LINE_H, SESSION_TREE_ROW_H,
};
use crate::views::tokens::{
    CHROME_CONTROL_H, CONTROL_H, ICON_LG, ICON_MD, ICON_SM, ICON_XS, MOTION_FAST_MS, RADIUS_CHROME,
    SIDEBAR_CONTENT_INSET, SIDEBAR_ICON_SLOT, SPACE_3XL, SPACE_LG, SPACE_MD, SPACE_SM, SPACE_XS,
    TEXT_MICRO, TEXT_SMALL, TEXT_TITLE,
};
use gpui::prelude::{FluentBuilder, InteractiveElement, IntoElement, ParentElement, Styled};
use gpui::{div, AnyElement, App, Context, StatefulInteractiveElement, Window};

// Below this rail width the four glyphs alone would crowd out the labels.
const SESSION_FULL_HEADER_W: f32 = 240.;
const SESSION_LABEL_MIN_W: f32 = 32.;
const SESSION_ROW_H: f32 = 43.0;
const SESSION_ROW_RADIUS: f32 = 7.0;

/// Visual slots shared by local and connected sessions. The enclosing control
/// owns navigation, so host ids can never be interpreted as registry keys.
struct ListCard {
    id: u64,
    key: String,
    selected: bool,
    compact: bool,
    computer: String,
    symbol: gpui::Div,
    header_project: String,
    header_worktree: String,
    provider: &'static str,
    title: AnyElement,
    status: String,
    tasks: Option<AnyElement>,
    close: Option<AnyElement>,
}

fn done_button(button: gpui::Stateful<gpui::Div>) -> gpui::Stateful<gpui::Div> {
    button
        .w(rpx(super::SESSION_DONE_W))
        .flex_shrink_0()
        .px(rpx(SPACE_SM))
        .gap(rpx(SPACE_SM))
        .text_size(rpx(TEXT_MICRO))
        .opacity(0.0)
        .group_hover("session-row", |button| button.opacity(1.0))
        .focus_visible(|button| button.opacity(1.0))
        .child(icon("check", ICON_XS, c::FG_DIM()))
        .child("Done")
}

impl ListCard {
    fn render(
        self,
        row: gpui::Stateful<gpui::Div>,
        details: impl IntoIterator<Item = AnyElement>,
        cx: &App,
    ) -> gpui::Stateful<gpui::Div> {
        let Self {
            id,
            key,
            selected,
            compact,
            computer,
            symbol,
            header_project,
            header_worktree,
            provider,
            title,
            status,
            tasks,
            close,
        } = self;
        let selector = |name: &'static str| {
            let label = format!("{name}-{key}");
            move || label.clone()
        };
        // Preserve the visible project count when a long primary name truncates.
        let (project, count) = header_project
            .rsplit_once(" + ")
            .filter(|(_, suffix)| suffix.parse::<usize>().is_ok())
            .map_or((header_project.as_str(), None), |(name, count)| {
                (name, Some(format!(" + {count}")))
            });
        let label_min = if compact { 0. } else { SESSION_LABEL_MIN_W };
        row.relative()
            .group("session-row")
            .h_auto()
            .min_h(rpx(SESSION_LIST_CARD_H))
            .px(rpx(SPACE_LG))
            .py(rpx(SPACE_MD))
            .rounded(rpx(RADIUS_CHROME))
            .when(selected, |row| {
                row.child(
                    div()
                        .absolute()
                        .inset_0()
                        .rounded(rpx(RADIUS_CHROME))
                        .border_1()
                        .border_color(c::alpha(c::FG(), 0.07)),
                )
            })
            .bg(if selected {
                super::session_selection_fill()
            } else {
                c::alpha(c::BG(), 0.0)
            })
            .items_start()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .relative()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .w_full()
                            .min_w_0()
                            .h(rpx(SESSION_LIST_HEADER_H))
                            .gap(rpx(SPACE_SM))
                            .child(div().flex_shrink_0().child(icon(
                                "laptop",
                                ICON_SM,
                                c::FG_DIM(),
                            )))
                            .child(
                                div()
                                    .min_w_0()
                                    .when(!compact, gpui::Styled::flex_shrink_0)
                                    .max_w(gpui::relative(0.30))
                                    .truncate()
                                    .text_size(rpx(TEXT_MICRO))
                                    .line_height(rpx(SESSION_LIST_FOOTER_H))
                                    .text_color(c::FG_DIM())
                                    .id(("session-list-computer", id))
                                    .debug_selector(selector("session-list-computer"))
                                    .child(computer),
                            )
                            .when(!compact, |row| row.child(symbol))
                            .child(
                                div()
                                    .min_w(rpx(label_min))
                                    .flex()
                                    .overflow_hidden()
                                    .text_size(rpx(TEXT_MICRO))
                                    .line_height(rpx(SESSION_LIST_FOOTER_H))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(c::FG_DIM())
                                    .group_hover("session-row", |label| label.text_color(c::FG()))
                                    .id(("session-list-context", id))
                                    .debug_selector(selector("session-list-context"))
                                    .child(div().min_w_0().truncate().child(project.to_owned()))
                                    .when_some(count, |row, count| {
                                        row.child(div().flex_shrink_0().child(count))
                                    }),
                            )
                            .when(!compact && !header_worktree.is_empty(), |row| {
                                row.child(div().flex_shrink_0().child(icon(
                                    "git-branch",
                                    ICON_SM,
                                    c::FG_DIM(),
                                )))
                            })
                            .child(
                                div()
                                    .flex_grow(1.)
                                    .min_w(rpx(label_min))
                                    .truncate()
                                    .text_size(rpx(TEXT_MICRO))
                                    .line_height(rpx(SESSION_LIST_FOOTER_H))
                                    .text_color(c::FG_DIM())
                                    .id(("session-list-worktree", id))
                                    .debug_selector(selector("session-list-worktree"))
                                    .child(header_worktree),
                            )
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .w(rpx(SIDEBAR_ICON_SLOT))
                                    .h(rpx(SESSION_LIST_HEADER_H))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .id(("session-list-agent", id))
                                    .debug_selector(selector("session-list-agent"))
                                    .child(icon(provider, ICON_LG, c::FG_DIM())),
                            ),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .w_full()
                            .truncate()
                            .mt(rpx(SPACE_SM))
                            .text_color(c::FG())
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_size(rpx(TEXT_TITLE))
                            .line_height(rpx(SESSION_LIST_TITLE_H))
                            .id(("session-list-title", id))
                            .debug_selector(selector("session-list-title"))
                            .child(title),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .w_full()
                            .min_w_0()
                            .h(rpx(CHROME_CONTROL_H))
                            .gap(rpx(SPACE_SM))
                            .child(motion::fast(
                                div()
                                    .flex()
                                    .items_center()
                                    .min_w_0()
                                    .gap(rpx(SPACE_SM))
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_size(rpx(TEXT_MICRO))
                                    .line_height(rpx(SESSION_LIST_FOOTER_H))
                                    .id(("session-list-status", id))
                                    .debug_selector(selector("session-list-status"))
                                    .text_color(crate::views::status::session_kind(&status).color())
                                    .child(div().flex_shrink_0().child(super::status_icon_sized(
                                        key.clone().into(),
                                        &status,
                                        ICON_MD,
                                        cx,
                                    )))
                                    .child(div().min_w_0().truncate().child(status.clone())),
                                format!("session-status-list-{key}-{status}"),
                                cx,
                            ))
                            .child(div().flex_1().min_w_0())
                            .children(tasks)
                            .child(
                                div()
                                    .w(rpx(super::SESSION_DONE_W))
                                    .flex_shrink_0()
                                    .children(close),
                            ),
                    )
                    .children(details),
            )
    }
}

fn list_card_fill(
    row: gpui::Stateful<gpui::Div>,
    key: &str,
    selected: bool,
    status: &str,
    cx: &App,
) -> AnyElement {
    let idle_fill = if matches!(status, "Needs you" | "Failed") {
        c::AMBER_ROW_TINT()
    } else {
        c::alpha(c::BG(), 0.0)
    };
    let selected_fill = super::session_selection_fill();
    motion::background(
        row,
        format!("session-row-fill-{key}-{selected}"),
        if selected { idle_fill } else { selected_fill },
        if selected { selected_fill } else { idle_fill },
        Duration::from_millis(MOTION_FAST_MS),
        cx,
    )
}

impl Sidebar {
    pub(super) fn remote_session_row(
        &self,
        entry: crate::views::shell::machines::fleet::RemoteRow,
        rail_width: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let crate::views::shell::machines::fleet::RemoteRow {
            destination,
            can_finish,
            computer,
            card,
            selected,
            online,
        } = entry;
        let id = destination.target.session;
        let projectless = destination.target.project.is_empty();
        let key = format!(
            "remote-{}-{}-{id}",
            destination.key, destination.target.generation
        );
        let task_suffix = card.tasks.map_or_else(String::new, |(done, total)| {
            format!(" · {done} of {total} tasks done")
        });
        let destination = std::rc::Rc::new(destination);
        let close = can_finish.then(|| {
            let selector = format!("close-session-{key}");
            done_button(self.control(
                gpui::SharedString::from(selector.clone()),
                format!("Done: close {} on {}", card.title, computer),
                Action::FinishRemote(destination.clone()),
                cx,
            ))
            .debug_selector(move || selector.clone())
            .into_any_element()
        });
        let row = self
            .row(
                key.clone(),
                format!(
                    "{} · {} · {} · {}{task_suffix} · {} session · {}",
                    card.title,
                    card.project,
                    card.branch,
                    card.status,
                    card.agent.label(),
                    computer
                ),
                selected,
                Action::RemoteSession(destination, online),
                cx,
            )
            .aria_selected(selected);
        // Keep both tab stops and their actions even when scrolled away.
        // Only lay out the text, symbols and progress for visible cards.
        let render = move |visible: bool, cx: &App| {
            let body = if visible {
                ListCard {
                    id,
                    key: key.clone(),
                    selected,
                    compact: rail_width < SESSION_FULL_HEADER_W,
                    computer: single_line_session_title(&computer),
                    symbol: if projectless {
                        div()
                            .flex_shrink_0()
                            .child(icon("home", ICON_MD, c::FG_DIM()))
                    } else {
                        crate::views::components::project_symbol(card.identity, ICON_MD)
                    },
                    header_project: single_line_session_title(&card.project),
                    header_worktree: single_line_session_title(&card.branch),
                    provider: card.agent.icon_name(),
                    title: div()
                        .truncate()
                        .child(single_line_session_title(&card.title))
                        .into_any_element(),
                    status: card.status.clone(),
                    tasks: card.tasks.map(|(done, total)| {
                        task_glance::count_progress(
                            id,
                            done,
                            total,
                            rail_width < task_glance::FULL_METER_RAIL_W,
                        )
                    }),
                    close,
                }
                .render(row, [], cx)
            } else {
                row.group("session-row")
                    .h(rpx(SESSION_LIST_CARD_H))
                    .children(close)
            };
            list_card_fill(body, &key, selected, &card.status, cx)
        };
        gpui::canvas(
            move |bounds, window, cx| {
                let visible = bounds.intersects(&window.content_mask().bounds)
                    || window.is_a11y_active()
                    || window.is_inspector_picking(cx);
                let mut row = render(visible, cx);
                row.layout_as_root(bounds.size.into(), window, cx);
                row.prepaint_at(bounds.origin, window, cx);
                row
            },
            |_, mut row, window, cx| row.paint(window, cx),
        )
        .w_full()
        .h(rpx(SESSION_LIST_CARD_H))
        .flex_shrink_0()
        .into_any_element()
    }

    pub(super) fn session_title_label(
        &self,
        id: SessionId,
        title: &str,
        surface: &'static str,
        cx: &App,
    ) -> AnyElement {
        let pending = self
            .runtime
            .read(cx)
            .registry
            .read(cx)
            .codex(id)
            .is_some_and(|session| session.read(cx).state.initial_title_pending());
        crate::views::components::shimmer_label(
            (surface, id.raw()).into(),
            single_line_session_title(title),
            pending,
            cx,
        )
    }

    pub(crate) fn status(&self, meta: &SessionMeta, cx: &App) -> (&'static str, gpui::Hsla) {
        let runtime = self.runtime.read(cx);
        let registry = runtime.registry.read(cx);
        if let Some(session) = registry.codex(meta.id) {
            let session = session.read(cx);
            let label = navigation_status(
                session
                    .restoring_label
                    .unwrap_or_else(|| session.state.session_status()),
                runtime.activity.read(cx).state_of(meta.id),
            );
            return (label, crate::views::status::session_kind(label).color());
        }
        let failed = registry
            .session(meta.id)
            .is_some_and(|t| t.read(cx).spawn_error().is_some());
        let pending_attach = registry
            .session(meta.id)
            .is_some_and(|t| t.read(cx).is_pending_attach());
        let activity = runtime.activity.read(cx);
        let status = managed_session_status(failed, pending_attach, activity.state_of(meta.id));
        if !failed
            && !pending_attach
            && activity.terminal_review(meta.id).is_some()
            && matches!(status.0, "Ready" | "Done")
        {
            let label = if activity.state_of(meta.id) == ActivityState::Done {
                "Review · unread"
            } else {
                "Review"
            };
            return (label, crate::views::status::session_kind(label).color());
        }
        status
    }

    pub(super) fn session_row(
        &self,
        meta: &SessionMeta,
        list: bool,
        number: Option<usize>,
        diff_focused: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (status, _) = self.status(meta, cx);
        let id = meta.id;
        let tasks = self.task_glance(id).cloned();
        let tasks_suffix = tasks.as_ref().map_or_else(String::new, |tasks| {
            format!(" · {}", tasks.tooltip_suffix())
        });
        let registry = self.runtime.read(cx).registry.read(cx);
        let title = session_display_title(
            meta,
            registry
                .codex(id)
                .and_then(|session| session.read(cx).state.saved.title.clone())
                .or_else(|| {
                    registry
                        .session(id)
                        .and_then(|session| session.read(cx).title())
                }),
        );
        let label = if list {
            format!("{} · {}", title, meta.project)
        } else if multi_project::project_names(meta).is_some() {
            format!(
                "{title} · {}",
                multi_project::root_details(meta, &self.snapshot)
            )
        } else {
            title.clone()
        };
        let row = if list {
            let selected = self.connected.is_none()
                && self.selection == Some(Selection::Session(id))
                && !self.dashboard_open;
            let worktree = self
                .snapshot
                .projects
                .iter()
                .flat_map(|project| project.worktrees.iter())
                .find(|worktree| worktree.path == meta.wt_path);
            let name = worktree.map_or_else(
                || {
                    std::path::Path::new(&meta.wt_path).file_name().map_or_else(
                        || meta.wt_path.clone(),
                        |name| name.to_string_lossy().into_owned(),
                    )
                },
                |worktree| worktree.name.clone(),
            );
            let branch = worktree
                .map(|worktree| worktree.branch.trim())
                .filter(|branch| {
                    !branch.is_empty()
                        && !matches!(*branch, "—" | "-")
                        && *branch != name
                        && *branch != meta.project
                });
            let context = if name == meta.project {
                name.clone()
            } else {
                format!("{} · {}", meta.project, name)
            };
            let since = self
                .runtime
                .read(cx)
                .activity
                .read(cx)
                .since_of(id)
                .unwrap_or(meta.spawned_at);
            let age = session_age_label(since, Instant::now());
            let scope = session_scope::session_scope(meta, &self.snapshot);
            let diff = self
                .runtime
                .read(cx)
                .tree
                .read(cx)
                .git_state(crate::paths::normalize_wt_path(&meta.wt_path))
                .map_or_else(
                    || ("Git status unavailable".into(), false),
                    session_diff_status,
                );
            let full_context = scope.as_ref().map_or_else(
                || branch.map_or_else(|| context.clone(), |branch| format!("{context} · {branch}")),
                |scope| {
                    session_scope::scope_accessible_details(
                        scope,
                        &session_root_inventory(meta, &self.snapshot),
                    )
                },
            );
            let (header_project, header_worktree) = scope.as_ref().map_or_else(
                || (meta.project.clone(), name.clone()),
                |scope| (scope.projects.clone(), scope.shared.clone()),
            );
            let computer = if cfg!(target_os = "macos") {
                "This Mac"
            } else {
                "This computer"
            };
            let row = self.row(
                format!("session-{}", id.raw()),
                format!(
                    "{title} · {computer} · {full_context} · {status}{tasks_suffix} · {} · {age} · {} session{}",
                    diff.0,
                    meta.agent.label(),
                    number.filter(|number| *number <= 9).map_or_else(
                        String::new,
                        |number| format!(
                            " · shortcut {}{number}",
                            crate::keymap::alt_chord_prefix().replace('-', "+")
                        )
                    )
                ),
                selected,
                Action::Select(Selection::Session(id)),
                cx,
            );
            let close = done_button(
                self.control(
                    ("close-session", id.raw()),
                    format!("Done: close {} in {}", meta.label, meta.project),
                    Action::FinishSession(id),
                    cx,
                )
                .debug_selector(move || format!("close-session-{}", id.raw())),
            )
            .when_some(
                self.session_close_focus.get(&id),
                gpui::InteractiveElement::track_focus,
            )
            .when(
                self.session_close_focus
                    .get(&id)
                    .is_some_and(|focus| focus.is_focused(window)),
                |button| button.opacity(1.0),
            )
            .when_some(
                self.session_close_bounds.get(&id).cloned(),
                |button, bounds| {
                    button.child(
                        gpui::canvas(move |rect, _, _| bounds.set(rect), |_, (), _, _| {})
                            .absolute()
                            .inset_0(),
                    )
                },
            )
            .relative();
            let rail_width = self.context_width(window, cx);
            ListCard {
                id: id.raw(),
                key: id.raw().to_string(),
                selected,
                compact: rail_width < SESSION_FULL_HEADER_W,
                computer: computer.into(),
                symbol: crate::views::components::project_symbol_for_path(
                    &meta.wt_path,
                    ICON_MD,
                    cx,
                ),
                header_project,
                header_worktree,
                provider: meta.agent.icon_name(),
                title: self.session_title_label(id, &title, "session-list-title-shimmer", cx),
                status: status.to_owned(),
                tasks: tasks.as_ref().map(|tasks| {
                    task_glance::count_progress(
                        id.raw(),
                        tasks.done,
                        tasks.total,
                        rail_width < task_glance::FULL_METER_RAIL_W,
                    )
                }),
                close: Some(close.into_any_element()),
            }
            .render(
                row,
                scope.iter().flat_map(|scope| {
                    scope
                        .exceptions
                        .iter()
                        .map(session_scope::scope_exception_line)
                }),
                cx,
            )
        } else {
            let selected = self.selection == Some(Selection::Session(id));
            let worktree_names = multi_project::project_names(meta)
                .map(|_| multi_project::worktree_names(meta, &self.snapshot));
            let row_height = if worktree_names.is_some() {
                SESSION_ROW_H
            } else {
                SESSION_TREE_ROW_H
            };
            self.row(
                format!("session-{}", id.raw()),
                format!(
                    "{label} · {} session · {status}{tasks_suffix}{}",
                    meta.agent.label(),
                    number
                        .filter(|n| *n <= 9)
                        .map_or_else(String::new, |n| format!(
                            " · shortcut {}{n}",
                            crate::keymap::alt_chord_prefix().replace('-', "+")
                        ))
                ),
                selected,
                Action::Select(Selection::Session(id)),
                cx,
            )
            .when(diff_focused && !selected, |row| row.bg(c::BG_HOVER()))
            .relative()
            .group("session-row")
            .h(rpx(row_height))
            .pl(rpx(SESSION_LEADING_INSET))
            .pr(rpx(HIERARCHY_INSET))
            .gap(rpx(SPACE_SM))
            .items_center()
            .rounded(rpx(SESSION_ROW_RADIUS))
            .child(
                div()
                    .id(("session-agent", id.raw()))
                    .debug_selector(move || format!("session-agent-{}", id.raw()))
                    .size(rpx(SESSION_LAUNCHER_SIZE))
                    .flex_shrink_0()
                    .child(icon(
                        meta.agent.icon_name(),
                        SESSION_LAUNCHER_SIZE,
                        c::BLUE(),
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id(("session-tree-title", id.raw()))
                            .debug_selector(move || format!("session-tree-title-{}", id.raw()))
                            .truncate()
                            .line_height(rpx(SESSION_TITLE_LINE_H))
                            .font_weight(gpui::FontWeight::NORMAL)
                            .text_size(rpx(TEXT_SMALL))
                            .child(self.session_title_label(
                                id,
                                &title,
                                "session-tree-title-shimmer",
                                cx,
                            )),
                    )
                    .when_some(worktree_names, |column, names| {
                        column.child(
                            div()
                                .id(("session-tree-worktrees", id.raw()))
                                .debug_selector(move || {
                                    format!("session-tree-worktrees-{}", id.raw())
                                })
                                .truncate()
                                .line_height(rpx(SESSION_META_LINE_H))
                                .font_weight(gpui::FontWeight::NORMAL)
                                .text_size(rpx(TEXT_MICRO))
                                .text_color(c::FG_DIM())
                                .child(names),
                        )
                    }),
            )
            .child(
                div()
                    .id(("session-tree-trailing", id.raw()))
                    .group("session-trailing")
                    .debug_selector(move || format!("session-tree-trailing-{}", id.raw()))
                    .relative()
                    .min_w(rpx(CONTROL_H))
                    .h(rpx(CONTROL_H))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(rpx(SPACE_SM))
                    .when_some(tasks.as_ref(), |slot, tasks| {
                        slot.child(task_glance::row_progress(id, tasks))
                    })
                    .child(
                        div()
                            .size(rpx(CONTROL_H))
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .group_hover("session-row", Styled::invisible)
                            .when(
                                self.session_close_focus
                                    .get(&id)
                                    .is_some_and(|focus| focus.is_focused(window)),
                                Styled::invisible,
                            )
                            .child(motion::fast(
                                div()
                                    .id(("session-tree-status", id.raw()))
                                    .debug_selector(move || {
                                        format!("session-tree-status-{}", id.raw())
                                    })
                                    .size(rpx(ICON_MD))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(session_status_icon(id, status, cx)),
                                format!("session-status-tree-{}-{status}", id.raw()),
                                cx,
                            )),
                    )
                    .child(
                        self.control_with_tooltip(
                            ("close-session", id.raw()),
                            format!("Close {} in {}", meta.label, meta.project),
                            Action::Close(id),
                            cx,
                        )
                        .absolute()
                        .right_0()
                        .top_0()
                        .size(rpx(CONTROL_H))
                        .debug_selector(move || format!("session-tree-close-{}", id.raw()))
                        .when_some(
                            self.session_close_focus.get(&id),
                            gpui::InteractiveElement::track_focus,
                        )
                        .opacity(0.0)
                        .group_hover("session-row", |button| button.opacity(1.0))
                        .focus_visible(|button| button.opacity(1.0))
                        .when(
                            self.session_close_focus
                                .get(&id)
                                .is_some_and(|focus| focus.is_focused(window)),
                            |button| button.opacity(1.0),
                        )
                        .when_some(
                            self.session_close_bounds.get(&id).cloned(),
                            |button, bounds| {
                                button.child(
                                    gpui::canvas(
                                        move |rect, _, _| bounds.set(rect),
                                        |_, (), _, _| {},
                                    )
                                    .absolute()
                                    .inset_0(),
                                )
                            },
                        )
                        .child(icon("close", ICON_XS, c::FG_DIM())),
                    ),
            )
        };
        let row = if list {
            let selected = self.connected.is_none()
                && self.selection == Some(Selection::Session(id))
                && !self.dashboard_open;
            list_card_fill(row, &id.raw().to_string(), selected, status, cx)
        } else {
            row.into_any_element()
        };
        let mut result = div().child(row);
        if status == "Failed" {
            result = result.child(
                self.control(
                    ("retry-session", id.raw()),
                    "Retry session",
                    Action::Retry(id),
                    cx,
                )
                .w_auto()
                .ml(rpx(SPACE_3XL))
                .child(icon("restart", ICON_SM, c::FG_DIM()))
                .child("Retry"),
            );
        }
        result.into_any_element()
    }

    #[cfg(test)]
    pub(super) fn list(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let groups = self.list_session_groups(cx);
        let mut body = div().flex().flex_col().gap(rpx(SPACE_SM)).px(rpx(SPACE_LG));
        let mut number = 0;
        for (group, items) in &groups {
            body = body.child(
                div()
                    .pt(rpx(SPACE_LG))
                    .text_size(rpx(TEXT_MICRO))
                    .font_weight(gpui::FontWeight::MEDIUM)
                    .text_color(c::FG_DIM())
                    .child(
                        div()
                            .debug_selector(|| "session-list-section-heading".into())
                            .child(format!("{group} · {}", items.len())),
                    ),
            );
            for id in items {
                if let Some(meta) = self.runtime.read(cx).registry.read(cx).meta(*id).cloned() {
                    number += 1;
                    body =
                        body.child(self.session_row(&meta, true, Some(number), false, window, cx));
                }
            }
        }
        if number == 0 {
            body = body.child(
                div()
                    .p(rpx(crate::views::tokens::SPACE_2XL))
                    .text_color(c::FG_DIM())
                    .child("No sessions yet. Start one with +."),
            );
        }
        body.into_any_element()
    }

    pub(super) fn terminals(&self, _window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let mut panel = div().flex().flex_col().flex_shrink_0().child(
            div()
                .h(rpx(ROW_H))
                .px(rpx(SIDEBAR_CONTENT_INSET))
                .flex()
                .items_center()
                .gap(rpx(super::SPACE_2XL))
                .text_color(c::FG_DIM())
                .child(crate::icons::action_icon("terminal", ICON_LG))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(rpx(TEXT_TITLE))
                        .text_color(c::FG())
                        .font_weight(gpui::FontWeight::NORMAL)
                        .debug_selector(|| "sidebar-terminals-heading".into())
                        .child("Terminals"),
                )
                .child(
                    self.control_with_tooltip(
                        "add-terminal",
                        "Add terminal",
                        Action::AddTerminal,
                        cx,
                    )
                    .child(icon("plus", ICON_SM, c::FG_DIM())),
                ),
        );
        for meta in self
            .runtime
            .read(cx)
            .registry
            .read(cx)
            .home_terminals()
            .to_vec()
        {
            if self.terminal_owners.get(&meta.id).copied().unwrap_or(1) != self.active_workspace {
                continue;
            }
            let id = meta.id;
            let terminal = {
                let registry = self.runtime.read(cx).registry.read(cx);
                let Some(index) = registry
                    .home_terminals()
                    .iter()
                    .position(|row| row.id == id)
                else {
                    continue;
                };
                let Some(terminal) = registry.home_terminal(index) else {
                    continue;
                };
                terminal.clone()
            };
            let title = terminal.update(cx, |terminal, _| {
                terminal
                    .title()
                    .filter(|title| !title.trim().is_empty())
                    .unwrap_or_else(|| meta.label.clone())
            });
            panel = panel.child(
                self.row(
                    format!("home-{}", id.raw()),
                    title.clone(),
                    self.connected.is_none() && self.selection == Some(Selection::Home(id)),
                    Action::Select(Selection::Home(id)),
                    cx,
                )
                .w_auto()
                .mx(rpx(SPACE_LG))
                .px(rpx(SPACE_LG))
                .h_auto()
                .min_h(rpx(ROW_H))
                .py(rpx(SPACE_SM))
                .my(rpx(SPACE_XS))
                .gap(rpx(SPACE_SM))
                .child(
                    div()
                        .w(rpx(SIDEBAR_ICON_SLOT))
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .id(("home-icon", id.raw()))
                        .debug_selector(move || format!("home-icon-{}", id.raw()))
                        .child(icon("terminal", ICON_SM, c::FG_DIM())),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .id(("home-title", id.raw()))
                        .debug_selector(move || format!("home-title-{}", id.raw()))
                        .truncate()
                        .child(single_line_session_title(&title)),
                )
                .child(
                    self.control_with_tooltip(
                        ("close-home", id.raw()),
                        format!("Close {}", meta.label),
                        Action::CloseHome(id),
                        cx,
                    )
                    .debug_selector(move || format!("close-home-{}", id.raw()))
                    .when_some(
                        self.home_close_bounds.get(&id).cloned(),
                        |button, bounds| {
                            button.child(
                                gpui::canvas(move |rect, _, _| bounds.set(rect), |_, (), _, _| {})
                                    .absolute()
                                    .inset_0(),
                            )
                        },
                    )
                    .child(icon("close", ICON_XS, c::FG_DIM())),
                ),
            );
        }
        panel.into_any_element()
    }
}
