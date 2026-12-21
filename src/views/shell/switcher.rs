//! Session switcher presentation, filtering and focus routing.

use super::machines::fleet;
use super::{
    c, icon, motion, rpx, switcher_default_index, switcher_matches, ActivityState, Agent, Input,
    Shell, SwitchTarget, SwitcherRow, SwitcherSection, SWITCHER_MAX_H, SWITCHER_MIN_H,
    SWITCHER_TOP,
};
use crate::views::tokens::{
    APPBAR_H, ICON_MD, ICON_SM, MODAL_W_LG, MOTION_FAST_MS, RADIUS_GROUP, RADIUS_PANEL, ROW_PX,
    ROW_PY, SPACE_2XL, SPACE_3XL, SPACE_LG, SPACE_SM, SPACE_XS, TEXT_BODY, TEXT_SMALL, TEXT_TITLE,
};
use gpui::prelude::{
    FluentBuilder, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled,
};
use gpui::{div, App, Context, Focusable, FontWeight, MouseButton, Window};

fn session_icon(agent: Agent) -> &'static str {
    match agent {
        Agent::Claude => "claude",
        Agent::Codex => "codex",
        Agent::OpenCode => "opencode",
        Agent::Terminal => "terminal",
    }
}

impl Shell {
    fn preview_workspace(&self, cx: &App) -> u64 {
        let workspaces = &cx
            .global::<crate::settings::SettingsState>()
            .store
            .workspaces;
        self.switcher_preview_workspace
            .filter(|id| workspaces.rows.iter().any(|row| row.id == *id))
            .unwrap_or(workspaces.active)
    }

    pub(super) fn switcher_rows(&self, cx: &App) -> Vec<SwitcherRow> {
        let workspaces = &cx
            .global::<crate::settings::SettingsState>()
            .store
            .workspaces;
        let mut rows: Vec<_> = workspaces
            .rows
            .iter()
            .filter(|workspace| switcher_matches(&self.switcher_query, &workspace.name, None))
            .map(|workspace| SwitcherRow {
                section: SwitcherSection::Workspaces,
                workspace: workspace.id,
                target: SwitchTarget::Workspace(workspace.id),
                title: workspace.name.clone(),
                context: None,
                icon: "folder",
                status: None,
                current: workspace.id == workspaces.active,
            })
            .collect();
        let searching = !self.switcher_query.trim().is_empty();
        let scope = (!searching).then(|| self.preview_workspace(cx));
        let targets = self.sidebar.read(cx).switcher_session_targets(scope, cx);
        let runtime = self.runtime.read(cx);
        let registry = runtime.registry.read(cx);
        let activity = runtime.activity.read(cx);
        for (workspace, id, title) in targets {
            let Some(meta) = registry.meta(id) else {
                continue;
            };
            let worktree = std::path::Path::new(&meta.wt_path)
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or(&meta.wt_path);
            let mut path = Vec::new();
            if searching {
                path.push(workspaces.name(workspace));
            }
            if !meta.project.is_empty() {
                path.push(&meta.project);
            }
            if !worktree.is_empty() {
                path.push(worktree);
            }
            let context = path.join(" / ");
            if !switcher_matches(&self.switcher_query, &title, Some(&context)) {
                continue;
            }
            let status = if let Some(session) = registry.codex(id) {
                session.read(cx).state.session_status()
            } else if registry
                .session(id)
                .is_some_and(|session| session.read(cx).spawn_error().is_some())
            {
                "Failed"
            } else if registry
                .session(id)
                .is_none_or(|session| session.read(cx).is_pending_attach())
            {
                "Starting"
            } else if registry
                .session(id)
                .is_some_and(|session| session.read(cx).has_exited())
                || activity.state_of(id) == ActivityState::Exited
            {
                "Exited"
            } else if meta.agent == Agent::Terminal {
                "Running"
            } else {
                match activity.state_of(id) {
                    ActivityState::Working => "Working",
                    ActivityState::WaitingForInput => "Needs you",
                    ActivityState::Done => "Done",
                    ActivityState::Idle => "Idle",
                    ActivityState::Exited => "Exited",
                }
            };
            rows.push(SwitcherRow {
                section: if searching && switcher_matches(&self.switcher_query, &title, None) {
                    SwitcherSection::MatchingTitles
                } else {
                    SwitcherSection::Sessions
                },
                workspace,
                target: SwitchTarget::Session(id),
                title,
                context: Some(context),
                icon: session_icon(meta.agent),
                status: Some(status.into()),
                current: false,
            });
        }
        for (destination, card) in fleet::local_sessions(scope, cx) {
            let target = destination.target;
            let Some(workspace) = target.local_workspace else {
                continue;
            };
            if !workspaces.rows.iter().any(|w| w.id == workspace) {
                continue;
            }
            let mut path = Vec::new();
            if searching {
                path.push(workspaces.name(workspace));
            }
            path.push(&card.project);
            if !target.project.is_empty() {
                let worktree = std::path::Path::new(&target.checkout)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or(&target.checkout);
                if !worktree.is_empty() && worktree != card.project {
                    path.push(worktree);
                }
                if !card.branch.is_empty() && card.branch != worktree {
                    path.push(&card.branch);
                }
            }
            let context = path.join(" / ");
            if !switcher_matches(&self.switcher_query, &card.title, Some(&context)) {
                continue;
            }
            rows.push(SwitcherRow {
                section: if searching && switcher_matches(&self.switcher_query, &card.title, None) {
                    SwitcherSection::MatchingTitles
                } else {
                    SwitcherSection::Sessions
                },
                workspace,
                target: SwitchTarget::LocalServer {
                    generation: target.generation,
                    session: target.session,
                },
                title: card.title,
                context: Some(context),
                icon: session_icon(card.agent),
                status: Some(card.status.into()),
                current: false,
            });
        }
        if searching {
            rows.sort_by_key(|row| row.section);
        }
        rows
    }

    pub(super) fn open_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sidebar
            .update(cx, super::super::sidebar::Sidebar::dismiss_project_context);
        if self.shortcut_blocked_in(window, cx) {
            return;
        }
        self.switcher_return_focus = window.focused(cx);
        self.switcher_query.clear();
        self.switcher_preview_workspace = None;
        self.switcher_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
            input.focus(window, cx);
        });
        self.switcher_index = switcher_default_index(&self.switcher_rows(cx));
        self.switcher_scroll.set_offset(gpui::Point::default());
        self.switcher_error = None;
        self.switcher_open = true;
        cx.notify();
    }

    fn close_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.switcher_open = false;
        if let Some(focus) = self.switcher_return_focus.take() {
            focus.focus(window, cx);
        }
        cx.notify();
    }

    fn activate_switcher_workspace(
        &mut self,
        id: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let workspaces = &cx
            .global::<crate::settings::SettingsState>()
            .store
            .workspaces;
        if !workspaces.rows.iter().any(|row| row.id == id) {
            self.switcher_error = Some("Workspace is no longer available.".into());
        } else if workspaces.active == id {
            return true;
        } else {
            match fleet::select_workspace(id, window, cx) {
                Ok(()) => return true,
                Err(error) => {
                    self.switcher_error = Some(format!("Could not save workspace: {error}"));
                }
            }
        }
        cx.notify();
        false
    }

    fn open_switcher_target(
        &mut self,
        target: SwitchTarget,
        workspace: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let active = cx
            .global::<crate::settings::SettingsState>()
            .store
            .workspaces
            .active;
        let mut destination = None;
        let available = match &target {
            SwitchTarget::Workspace(_) => true,
            SwitchTarget::Session(id) => self
                .sidebar
                .read(cx)
                .switcher_session_targets(Some(workspace), cx)
                .iter()
                .any(|(_, visible, _)| visible == id),
            SwitchTarget::LocalServer {
                generation,
                session,
            } => {
                destination = fleet::local_sessions(Some(workspace), cx)
                    .into_iter()
                    .find(|(row, _)| {
                        row.target.generation == *generation && row.target.session == *session
                    })
                    .map(|(row, _)| row);
                destination.is_some()
            }
        };
        if !available {
            self.switcher_error = Some("Session is no longer available in this workspace.".into());
            cx.notify();
            return;
        }
        if !self.activate_switcher_workspace(workspace, window, cx) {
            return;
        }
        self.close_switcher(window, cx);
        self.sidebar.update(cx, |sidebar, cx| match target {
            SwitchTarget::Session(id) => sidebar.select_session_id(id, window, cx),
            _ if workspace != active => sidebar.focus_grid_workspace_after_switch(window, cx),
            _ => {}
        });
        if let Some(destination) = destination {
            destination.open(window, cx);
        }
    }

    fn new_session_from_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let workspace = self.preview_workspace(cx);
        self.open_switcher_target(SwitchTarget::Workspace(workspace), workspace, window, cx);
        if !self.switcher_open {
            self.open_new_session(window, cx);
        }
    }

    pub(super) fn switcher_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rows = self.switcher_rows(cx);
        let count = rows.len();
        match event.keystroke.key.as_str() {
            "m" if event.keystroke.modifiers.alt => {
                self.close_switcher(window, cx);
                self.open_machines(window, cx);
            }
            "escape" => self.close_switcher(window, cx),
            "up" | "down" if count > 0 => {
                self.switcher_input
                    .update(cx, |input, cx| input.focus(window, cx));
                let step = if event.keystroke.key == "up" {
                    count - 1
                } else {
                    1
                };
                self.switcher_index = (self.switcher_index + step) % count;
                self.switcher_scroll.scroll_to_item(self.switcher_index);
                cx.notify();
            }
            "tab" => {
                if self.switcher_new_session_focus.is_focused(window) {
                    self.switcher_input
                        .update(cx, |input, cx| input.focus(window, cx));
                } else if let Some(row) = rows.get(self.switcher_index) {
                    if let SwitchTarget::Workspace(id) = row.target {
                        self.switcher_preview_workspace = Some(id);
                        self.switcher_query.clear();
                        self.switcher_input
                            .update(cx, |input, cx| input.set_value("", window, cx));
                        self.switcher_error = None;
                        let preview = self.switcher_rows(cx);
                        if let Some(index) = preview.iter().position(|row| row.target.is_session())
                        {
                            self.switcher_index = index;
                            self.switcher_scroll.scroll_to_item(index);
                        } else {
                            self.switcher_index = preview
                                .iter()
                                .position(|row| row.target == SwitchTarget::Workspace(id))
                                .unwrap_or(0);
                            self.switcher_scroll.scroll_to_item(preview.len());
                            self.switcher_new_session_focus.focus(window, cx);
                        }
                        cx.notify();
                    }
                }
            }
            "enter" if self.switcher_new_session_focus.is_focused(window) => {
                self.new_session_from_switcher(window, cx);
            }
            "enter" => {
                if let Some(row) = rows.get(self.switcher_index) {
                    self.open_switcher_target(row.target.clone(), row.workspace, window, cx);
                }
            }
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    fn switcher_row(
        &self,
        index: usize,
        row: SwitcherRow,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let selected = index == self.switcher_index;
        let debug_id = format!("session-switcher-row-{index}");
        let target_id = format!("{:?}", row.target);
        let target = row.target.clone();
        let workspace = row.workspace;
        let status = row.status;
        let overlay = div()
            .id(("session-switcher-row", index))
            .debug_selector(move || debug_id.clone())
            .role(gpui::Role::Button)
            .cursor_pointer()
            .aria_label(row.title.clone())
            .min_w_0()
            .px(rpx(ROW_PX))
            .py(rpx(ROW_PY))
            .flex()
            .items_center()
            .gap(rpx(SPACE_2XL))
            .rounded(rpx(RADIUS_GROUP))
            .text_color(if selected { c::FG() } else { c::FG_DIM() })
            .when(selected, |item| item.bg(c::BG_HL()))
            .hover(|item| item.text_color(c::FG()))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_switcher_target(target.clone(), workspace, window, cx);
            }));
        let glyph = icon(
            row.icon,
            ICON_MD,
            if matches!(row.target, SwitchTarget::Workspace(_)) {
                c::FG_DIM()
            } else {
                c::MAGENTA()
            },
        );
        let row = overlay
            .child(if row.context.is_some() {
                crate::views::components::description_icon(glyph).into_any_element()
            } else {
                glyph.into_any_element()
            })
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(rpx(SPACE_XS))
                    .child(div().truncate().text_size(rpx(TEXT_BODY)).child(row.title))
                    .when_some(row.context, |body, context| {
                        body.child(
                            div()
                                .truncate()
                                .text_size(rpx(TEXT_SMALL))
                                .text_color(c::FG_DIM())
                                .child(context),
                        )
                    }),
            )
            .when(row.current, |item| {
                item.child(
                    div()
                        .flex_shrink_0()
                        .flex()
                        .items_center()
                        .gap(rpx(SPACE_SM))
                        .text_size(rpx(TEXT_SMALL))
                        .text_color(c::FG_DIM())
                        .child(icon("check", ICON_SM, c::FG_DIM()))
                        .child("Current"),
                )
            })
            .when_some(status, |item, label| {
                item.child(
                    div()
                        .flex_shrink_0()
                        .text_size(rpx(TEXT_SMALL))
                        .text_color(super::super::status::session_kind(&label).color())
                        .flex()
                        .items_center()
                        .gap(rpx(SPACE_SM))
                        .child(super::super::status::mark(
                            format!("switcher-status-{target_id}"),
                            super::super::status::session_kind(&label),
                            ICON_SM,
                            cx,
                        ))
                        .child(label),
                )
            });
        let idle_fill = c::alpha(c::BG(), 0.0);
        let selected_fill = c::BG_HL();
        motion::background(
            row,
            format!("session-switcher-row-selection-{target_id}-{selected}"),
            if selected { idle_fill } else { selected_fill },
            if selected { selected_fill } else { idle_fill },
            std::time::Duration::from_millis(MOTION_FAST_MS),
            cx,
        )
    }

    pub(super) fn session_switcher(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let rows = self.switcher_rows(cx);
        let workspace_name = cx
            .global::<crate::settings::SettingsState>()
            .store
            .workspaces
            .name(self.preview_workspace(cx))
            .to_owned();
        let searching = !self.switcher_query.trim().is_empty();
        let has_any_sessions = rows.iter().any(|row| row.target.is_session());
        let no_matches = rows.is_empty();
        let has_title_matches = rows
            .first()
            .is_some_and(|row| row.section == SwitcherSection::MatchingTitles);
        let mut last_section = None;
        let scale = f32::from(window.rem_size()) / crate::zoom::REM_BASE;
        let viewport_w = f32::from(window.viewport_size().width) / scale;
        let viewport_h = f32::from(window.viewport_size().height) / scale;
        let panel_w = MODAL_W_LG.min((viewport_w - SPACE_LG * 2.0).max(0.0));
        let top = SWITCHER_TOP.min((viewport_h - SWITCHER_MIN_H - SPACE_LG).max(SPACE_LG));
        let panel_h = SWITCHER_MAX_H.min((viewport_h - top - SPACE_LG).max(0.0));
        let compact = panel_h < SWITCHER_MIN_H + APPBAR_H;
        let empty_state = div()
            .pt(rpx(SPACE_3XL))
            .child(
                div()
                    .px(rpx(ROW_PX))
                    .pb(rpx(SPACE_LG))
                    .text_size(rpx(TEXT_SMALL))
                    .text_color(c::FG_MUTE())
                    .child(format!("Sessions in {workspace_name}")),
            )
            .child(
                div()
                    .px(rpx(ROW_PX))
                    .py(rpx(ROW_PY))
                    .flex()
                    .items_center()
                    .gap(rpx(SPACE_2XL))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(rpx(SPACE_XS))
                            .child(
                                div()
                                    .text_color(c::FG())
                                    .text_size(rpx(TEXT_BODY))
                                    .child(format!("No sessions in {workspace_name}")),
                            )
                            .child(
                                div()
                                    .text_color(c::FG_DIM())
                                    .text_size(rpx(TEXT_SMALL))
                                    .child("Open another workspace or start a session here."),
                            ),
                    )
                    .child(
                        div()
                            .id("session-switcher-new-session")
                            .debug_selector(|| "session-switcher-new-session".into())
                            .role(gpui::Role::Button)
                            .cursor_pointer()
                            .track_focus(&self.switcher_new_session_focus)
                            .tab_index(0)
                            .focus_visible(|style| style.bg(c::BG_HOVER()))
                            .px(rpx(SPACE_2XL))
                            .py(rpx(SPACE_LG))
                            .rounded(rpx(RADIUS_GROUP))
                            .border_1()
                            .border_color(c::BORDER_STRONG())
                            .text_color(c::FG())
                            .text_size(rpx(TEXT_SMALL))
                            .flex()
                            .items_center()
                            .gap(rpx(SPACE_SM))
                            .child(icon("plus", ICON_SM, c::FG()))
                            .child("New session")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.new_session_from_switcher(window, cx);
                            })),
                    ),
            );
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
                cx.listener(|this, _, window, cx| this.close_switcher(window, cx)),
            );
        let overlay = overlay.child(
            div()
                .id("session-switcher")
                .debug_selector(|| "session-switcher".into())
                .w(rpx(panel_w))
                .max_h(rpx(panel_h))
                .flex()
                .flex_col()
                .rounded(rpx(RADIUS_PANEL))
                .border_1()
                .border_color(c::BORDER())
                .bg(c::SURFACE_RAISED())
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .flex_shrink_0()
                        .px(rpx(SPACE_3XL))
                        .pt(rpx(if compact { SPACE_LG } else { SPACE_3XL }))
                        .pb(rpx(if compact { SPACE_SM } else { SPACE_2XL }))
                        .flex()
                        .flex_col()
                        .gap(rpx(SPACE_2XL))
                        .child(
                            div()
                                .text_size(rpx(TEXT_TITLE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c::FG())
                                .flex()
                                .items_center()
                                .justify_between()
                                .child("Switch to")
                                .child(
                                    super::form_action(
                                        "switch-machines",
                                        "Computers",
                                        false,
                                        window,
                                        cx,
                                    )
                                    .icon(
                                        gpui_component::Icon::default()
                                            .path("icons/window-maximize.svg"),
                                    )
                                    .on_click(cx.listener(
                                        |this, _, window, cx| {
                                            this.close_switcher(window, cx);
                                            this.open_machines(window, cx);
                                        },
                                    )),
                                ),
                        )
                        .child(
                            div()
                                .id("session-switcher-search")
                                .h(rpx(APPBAR_H))
                                .px(rpx(SPACE_2XL))
                                .rounded(rpx(RADIUS_GROUP))
                                .bg(
                                    if self
                                        .switcher_input
                                        .read(cx)
                                        .focus_handle(cx)
                                        .is_focused(window)
                                    {
                                        c::BG_HOVER()
                                    } else {
                                        c::FIELD_FILL()
                                    },
                                )
                                .border_1()
                                .border_color(c::BORDER())
                                .flex()
                                .items_center()
                                .gap(rpx(SPACE_LG))
                                .child(icon("search", ICON_MD, c::FG_DIM()))
                                .child(
                                    Input::new(&self.switcher_input)
                                        .file_drop_overlay(
                                            crate::views::components::file_drop_overlay(),
                                        )
                                        .aria_label("Find a workspace or session")
                                        .appearance(false)
                                        .bordered(false)
                                        .focus_bordered(false)
                                        .text_size(rpx(TEXT_BODY))
                                        .text_color(c::FG())
                                        .p_0(),
                                ),
                        ),
                )
                .child(
                    div()
                        .id("session-switcher-list")
                        .debug_selector(|| "session-switcher-list".into())
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .track_scroll(&self.switcher_scroll)
                        .px(rpx(SPACE_LG))
                        .pb(rpx(SPACE_LG))
                        .children(rows.into_iter().enumerate().map(|(index, row)| {
                            let section = row.section;
                            let new_section = last_section.replace(section) != Some(section);
                            div()
                                .when(new_section, |item| {
                                    let heading = match section {
                                        SwitcherSection::Workspaces => "Workspaces".to_owned(),
                                        SwitcherSection::MatchingTitles => "Sessions".to_owned(),
                                        SwitcherSection::Sessions if !searching => {
                                            format!("Sessions in {workspace_name}")
                                        }
                                        SwitcherSection::Sessions if has_title_matches => {
                                            "More matching sessions".to_owned()
                                        }
                                        SwitcherSection::Sessions => "Sessions".to_owned(),
                                    };
                                    item.child(
                                        div()
                                            .pt(rpx(if index == 0 { SPACE_LG } else { SPACE_3XL }))
                                            .pb(rpx(SPACE_LG))
                                            .px(rpx(ROW_PX))
                                            .text_size(rpx(TEXT_SMALL))
                                            .text_color(c::FG_MUTE())
                                            .child(heading),
                                    )
                                })
                                .child(self.switcher_row(index, row, cx))
                        }))
                        .when(
                            !has_any_sessions && self.switcher_query.trim().is_empty(),
                            |list| list.child(empty_state),
                        )
                        .when(no_matches, |list| {
                            list.child(
                                div()
                                    .p(rpx(SPACE_3XL))
                                    .text_size(rpx(TEXT_BODY))
                                    .text_color(c::FG_DIM())
                                    .child("No matching workspaces or sessions"),
                            )
                        }),
                )
                .when_some(self.switcher_error.as_ref(), |panel, error| {
                    panel.child(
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
                .child(
                    div()
                        .flex_shrink_0()
                        .px(rpx(SPACE_3XL))
                        .py(rpx(SPACE_2XL))
                        .border_t_1()
                        .border_color(c::BORDER_SOFT())
                        .text_size(rpx(TEXT_SMALL))
                        .text_color(c::FG_MUTE())
                        .child("↑ ↓ navigate    Tab show sessions    Enter open    Esc close"),
                ),
        );
        motion::slow(overlay, "session-switcher-enter", cx)
    }
}
