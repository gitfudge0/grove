//! App destinations and the single workspace-scoped sidebar.
use super::*;
use crate::entities::upgrade_state::restart_available;
use grove_core::storage::LandingPage;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Destination {
    NewSession,
    Home,
    Projects,
    History,
    Bots,
    Sessions,
    Terminals,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SessionGrouping {
    Activity,
    Worktrees,
}
impl SessionGrouping {
    pub(super) fn current(store: &grove_core::storage::Store) -> Self {
        if store.sidebar_group_by_worktree {
            Self::Worktrees
        } else {
            Self::Activity
        }
    }
}
impl From<LandingPage> for Destination {
    fn from(page: LandingPage) -> Self {
        match page {
            LandingPage::NewSession => Self::NewSession,
            LandingPage::Home => Self::Home,
            LandingPage::Projects => Self::Home,
            LandingPage::History => Self::History,
        }
    }
}
const NAVIGATION_ITEMS: [(Destination, &str, &str); 3] = [
    (Destination::Home, "New session", "plus"),
    (Destination::History, "History", "history"),
    (Destination::Bots, "Bots", "session-link"),
];

impl Sidebar {
    pub(super) fn bot_directory(&self, cx: &mut Context<Self>) -> AnyElement {
        use crate::views::components::{content_header, content_header_title};
        let create = self
            .control("directory-new-bot", "New bot", Action::NewBot, cx)
            .debug_selector(|| "directory-new-bot".into())
            .w_auto()
            .gap(rpx(SPACE_SM))
            .px(rpx(SPACE_LG))
            .child(icon("plus", ICON_SM, c::FG_DIM()))
            .child("New bot");
        let header = content_header()
            .child(content_header_title("Bots"))
            .child(create);
        let registry = self.runtime.read(cx).registry.read(cx);
        let mut entries = Vec::new();
        for (_, ids) in self.list_session_groups(cx) {
            for id in ids {
                let Some(session) = registry.codex(id) else {
                    continue;
                };
                let session = session.read(cx);
                if !session.is_bot_conversation() {
                    continue;
                }
                let name = session
                    .bot
                    .as_ref()
                    .map(|job| job.name.clone())
                    .or_else(|| session.state.saved.title.clone())
                    .unwrap_or_else(|| "Bot setup".into());
                let status = if session.bot_status.is_empty() {
                    "Setting up".into()
                } else {
                    session.bot_status.clone()
                };
                entries.push((name, id, status));
            }
        }
        entries.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.raw().cmp(&b.1.raw())));
        let mut list = div()
            .id("bot-directory-list")
            .overflow_y_scroll()
            .flex_1()
            .min_h_0();
        if entries.is_empty() {
            list = list.child(
                div()
                    .text_color(c::FG_DIM())
                    .child("No bots in this workspace yet."),
            );
        }
        for (name, id, status) in entries {
            list = list.child(
                self.row(
                    format!("directory-bot-{}", id.raw()),
                    format!("Open {name} · {status}"),
                    false,
                    Action::Select(Selection::Session(id)),
                    cx,
                )
                .debug_selector(move || format!("directory-bot-{}", id.raw()))
                .w_full()
                .h(rpx(HEAD_H))
                .gap(rpx(SPACE_LG))
                .px(rpx(SPACE_LG))
                .child(icon("session-link", ICON_SM, c::FG_DIM()))
                .child(div().flex_1().min_w_0().truncate().child(name))
                .child(
                    div()
                        .text_size(rpx(TEXT_SMALL))
                        .text_color(c::FG_DIM())
                        .child(status),
                ),
            );
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .p(rpx(SPACE_3XL))
            .gap(rpx(SPACE_2XL))
            .child(header)
            .child(list)
            .into_any_element()
    }

    pub(super) fn update_footer_action(&self, cx: &App) -> Option<(&'static str, &'static str)> {
        let upgrade = self.runtime.read(cx).upgrade.read(cx);
        if restart_available(upgrade.state()) {
            Some(("Restart required", "restart"))
        } else if upgrade.can_update() {
            Some(("View Grove update", "download"))
        } else {
            None
        }
    }

    pub(crate) fn open_numbered_destination(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((destination, _, _)) = index
            .checked_sub(1)
            .and_then(|index| NAVIGATION_ITEMS.get(index))
        else {
            return;
        };
        let destination = *destination;
        self.open_destination(destination, window, cx);
    }
    pub(crate) fn open_landing_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.navigation_available() {
            return;
        }
        let destination = cx
            .global::<SettingsState>()
            .store
            .default_landing_page
            .into();
        if destination == Destination::NewSession {
            // The launcher overlays an existing canvas; startup/workspace landing
            // establishes the overview before opening the modal.
            self.open_destination(Destination::Home, window, cx);
        }
        self.open_destination(destination, window, cx);
    }
    pub(super) fn open_destination(
        &mut self,
        destination: Destination,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_destination_at(destination, None, window, cx);
    }

    pub(super) fn open_destination_at(
        &mut self,
        destination: Destination,
        checkout: Option<(usize, &str)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings_navigation_blocked(cx) {
            return;
        }
        if destination == Destination::NewSession {
            if self.navigation_available() {
                cx.emit(SidebarEvent::NewSession);
            }
            return;
        }
        if self.project_panel.is_some() && !self.project_decision {
            self.dismiss_project_panel_for_navigation();
        }
        if !self.navigation_available() {
            return;
        }
        if !self.close_settings_for_session_navigation(window, cx) {
            return;
        }
        self.dismiss_project_panel_for_navigation();
        self.dismiss_project_context(cx);
        self.zen_return = None;
        self.pending_canvas_focus = None;
        self.pending_grid_workspace_focus = None;
        self.initial_selection_pending = false;
        if destination == Destination::History {
            if self.destination != Destination::History {
                self.history_canvas_destination = self.destination;
            }
            self.destination = destination;
            self.session_history_selected = None;
            self.session_history_view = None;
            self.load_session_history(cx);
            self.focus.focus(window, cx);
        } else if destination == Destination::Home {
            self.open_dashboard_at(checkout, window, cx);
        } else {
            self.destination = destination;
            self.dashboard_open = false;
            self.mode = ViewMode::List;
            self.last_mode = self.mode;
            self.selection = None;
            self.session_history_selected = None;
            self.session_history_view = None;
            if destination == Destination::History {
                self.load_session_history(cx);
            }
            self.focus.focus(window, cx);
        }
        cx.notify();
    }
    pub(crate) fn animated_sidebar_width(&self, window: &Window, cx: &App) -> f32 {
        if !cx.reduce_motion() {
            if let Some((started, from, to)) = self.navigation_transition {
                let progress = (started.elapsed().as_secs_f32() / (MOTION_BASE_MS as f32 / 1000.))
                    .clamp(0., 1.);
                return from + (to - from) * motion::ease_standard(progress);
            }
        }
        self.rail_width(window, cx)
    }
    pub(super) fn global_rail(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        if self.navigation_width_override != Some(Self::logical_window_width(window)) {
            self.navigation_width_override = None;
        }
        let width = self.animated_sidebar_width(window, cx);
        if self.navigation_transition.is_some_and(|(started, _, _)| {
            started.elapsed() < Duration::from_millis(MOTION_BASE_MS)
        }) && !cx.reduce_motion()
        {
            window.request_animation_frame();
        } else {
            self.navigation_transition = None;
        }
        if width <= 0.0 {
            self.sync_session_motion(&[], false, window, cx);
            return div().w_0().h_full().flex_shrink_0().into_any_element();
        }
        let mut nav = div()
            .flex()
            .flex_col()
            .gap(rpx(SPACE_XS))
            .px(rpx(SPACE_LG))
            .pt(rpx(APPBAR_TOTAL_H + SPACE_LG));
        let settings = self
            .settings_panel
            .as_ref()
            .is_some_and(|panel| panel.read(cx).is_open());
        for (index, (destination, label, glyph)) in NAVIGATION_ITEMS.into_iter().enumerate() {
            let selected = !settings
                && self.destination == destination
                && (self.selection.is_none()
                    || matches!(destination, Destination::Home | Destination::History));
            let id = match destination {
                Destination::NewSession => "global-nav-new-session".to_owned(),
                Destination::Home => "global-nav-home".to_owned(),
                _ => format!("global-nav-{}", label.to_lowercase()),
            };
            let row = self
                .control(
                    SharedString::from(id.clone()),
                    label,
                    Action::Destination(destination),
                    cx,
                )
                .debug_selector(move || id.clone())
                .track_focus(&self.navigation_focus[index])
                .on_click(cx.listener(move |this, _, window, cx| {
                    if !matches!(destination, Destination::NewSession | Destination::Home) {
                        this.navigation_focus[index].focus(window, cx);
                    }
                }))
                .w_full()
                .h(rpx(HEAD_H))
                .justify_start()
                .gap(rpx(SPACE_LG))
                .px(rpx(SPACE_LG))
                .text_size(rpx(TEXT_TITLE))
                .text_color(c::FG_DIM())
                .font_weight(gpui::FontWeight::NORMAL)
                .aria_selected(selected)
                .when(destination == Destination::NewSession, |row| {
                    row.mb(rpx(SPACE_MD))
                })
                .when(selected, |row| row.bg(c::BG_HOVER()).text_color(c::FG()))
                .child(crate::icons::action_icon(glyph, ICON_LG))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(c::FG())
                        .child(label),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(rpx(TEXT_SMALL))
                        .text_color(c::FG_MUTE())
                        .child(crate::views::components::shortcut_hint(
                            if cfg!(target_os = "macos") {
                                format!("⌘{}", index + 1)
                            } else {
                                format!("Ctrl+Shift+{}", index + 1)
                            },
                        )),
                );
            nav = nav.child(row);
        }
        let showing_history = !settings && self.destination == Destination::History;
        let grouping = SessionGrouping::current(&cx.global::<SettingsState>().store);
        let mut heading = div()
            .debug_selector(|| "sidebar-sessions-heading".into())
            .px(rpx(SIDEBAR_CONTENT_INSET))
            .h(rpx(HEAD_H))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(rpx(SPACE_SM));
        {
            heading = heading.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(rpx(if showing_history {
                        TEXT_SMALL
                    } else {
                        TEXT_TITLE
                    }))
                    .text_color(if showing_history {
                        c::FG_DIM()
                    } else {
                        c::FG()
                    })
                    .truncate()
                    .child(if showing_history {
                        "History"
                    } else {
                        "Sessions"
                    }),
            );
            let mut group = div().flex().flex_shrink_0().gap(rpx(SPACE_XS));
            for (choice, label, glyph, key) in [
                (SessionGrouping::Activity, "Activity", "list", "false"),
                (
                    SessionGrouping::Worktrees,
                    "Worktree",
                    "git-branch",
                    "worktrees",
                ),
            ] {
                group = group.child(
                    self.control(
                        SharedString::from(format!("session-group-{key}")),
                        format!("Group sessions by {label}"),
                        Action::GroupSessions(choice),
                        cx,
                    )
                    .debug_selector(move || format!("session-group-{key}"))
                    .size(rpx(STEPPER_BTN_W))
                    .justify_center()
                    .aria_selected(choice == grouping)
                    .when(choice == grouping, |row| {
                        row.bg(c::BG_HOVER()).text_color(c::FG())
                    })
                    .child(icon(
                        glyph,
                        ICON_SM,
                        if choice == grouping {
                            c::FG()
                        } else {
                            c::FG_DIM()
                        },
                    )),
                );
            }
            if !showing_history {
                group = group.child(
                    self.control("sidebar-grid", "Grid view", Action::ToggleGrid, cx)
                        .debug_selector(|| "sidebar-grid".into())
                        .track_focus(&self.session_grid_focus)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, window, cx| {
                                if this.grid_navigation_available() {
                                    this.session_grid_focus.focus(window, cx);
                                }
                            }),
                        )
                        .size(rpx(STEPPER_BTN_W))
                        .justify_center()
                        .aria_selected(self.is_grid())
                        .when(self.is_grid(), |row| row.text_color(c::FG()))
                        .child(icon(
                            "grid",
                            ICON_SM,
                            if self.is_grid() { c::FG() } else { c::FG_DIM() },
                        )),
                );
                heading = heading.child(group);
            }
        }
        let mut sessions = div()
            .id("sidebar-scroll")
            .debug_selector(|| "sidebar-scroll".into())
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px(rpx(SPACE_LG));
        let mut groups = if showing_history {
            Vec::new()
        } else {
            self.sidebar_session_groups(cx)
        };
        self.sync_session_motion(&groups, !showing_history, window, cx);
        self.session_motion_groups(&mut groups);
        let mut references = if showing_history || grouping != SessionGrouping::Worktrees {
            Vec::new()
        } else {
            self.worktree_reference_groups(cx)
        };
        // Reference-only worktree groups follow the last group of their project.
        for (label, _) in &references {
            if groups.iter().any(|(existing, _)| existing == label) {
                continue;
            }
            let project = label.split(" / ").next().unwrap_or_default();
            let position = groups
                .iter()
                .rposition(|(existing, _)| existing.split(" / ").next() == Some(project))
                .map_or(groups.len(), |index| index + 1);
            groups.insert(position, (label.clone(), Vec::new()));
        }
        let mut count = 0;
        for (label, ids) in groups {
            let refs = references
                .iter()
                .position(|(existing, _)| *existing == label)
                .map(|index| references.remove(index).1)
                .unwrap_or_default();
            if ids.is_empty() && refs.is_empty() {
                continue;
            }
            {
                sessions = sessions.child(
                    div()
                        .px(rpx(SPACE_LG))
                        .pt(rpx(SPACE_2XL))
                        .pb(rpx(SPACE_SM))
                        .text_size(rpx(TEXT_MICRO))
                        .text_color(c::FG_DIM())
                        .flex()
                        .items_center()
                        .gap(rpx(SPACE_SM))
                        .when(grouping == SessionGrouping::Worktrees, |heading| {
                            heading.child(icon("git-branch", ICON_SM, c::FG_DIM()))
                        })
                        .child(div().flex_1().min_w_0().truncate().child(label.clone())),
                );
            }
            for id in ids {
                if let Some(row) = self.departing_session_row(id, &label, cx) {
                    sessions = sessions.child(row);
                    continue;
                }
                if let Some(meta) = self.runtime.read(cx).registry.read(cx).meta(id).cloned() {
                    count += 1;
                    let row = self.session_row(&meta, true, None, false, window, cx);
                    sessions = sessions.child(self.session_motion_row(id, row));
                } else if let Some(row) = self.exiting_session_row(id, cx) {
                    count += 1;
                    sessions = sessions.child(self.session_motion_row(id, row));
                }
            }
            for id in refs {
                if let Some(meta) = self.runtime.read(cx).registry.read(cx).meta(id).cloned() {
                    sessions = sessions.child(self.session_reference_row(&meta, &label, cx));
                }
            }
        }
        if count == 0 && !showing_history {
            sessions = sessions.child(
                div()
                    .p(rpx(SPACE_LG))
                    .text_size(rpx(TEXT_SMALL))
                    .text_color(c::FG_DIM())
                    .child("No active sessions"),
            );
        }
        let terminal_section = div()
            .id("single-terminals-scroll")
            .debug_selector(|| "single-terminals-scroll".into())
            .mt(rpx(SPACE_XS))
            .mb(rpx(SPACE_20))
            .flex_shrink_0()
            .max_h(gpui::relative(0.3))
            .overflow_y_scroll()
            .child(self.terminals(window, cx))
            .into_any_element();
        div()
            .id("global-navigation")
            .debug_selector(|| "global-navigation".into())
            .relative()
            .w(rpx(width))
            .h_full()
            .min_h_0()
            .flex_shrink_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .bg(c::BG_RAIL())
            .child(
                gpui::canvas(
                    {
                        let bounds = self.rail_bounds.clone();
                        move |rect, _, _| bounds.set(rect)
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(nav)
            .child(terminal_section)
            .when(!showing_history, |rail| rail.child(heading))
            .child(if showing_history {
                self.render_history_sidebar(window, cx)
            } else {
                sessions.into_any_element()
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .px(rpx(SIDEBAR_CONTENT_INSET))
                    .h(rpx(HEAD_H))
                    .gap(rpx(SPACE_SM))
                    .child(
                        gpui::img("icon/32x32.png")
                            .size(rpx(ICON_LG))
                            .flex_shrink_0(),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(rpx(SPACE_SM))
                            .child(div().truncate().child("Grove"))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_size(rpx(TEXT_SMALL))
                                    .text_color(c::FG_DIM())
                                    .child(format!("v{}", env!("CARGO_PKG_VERSION"))),
                            ),
                    )
                    .when_some(self.update_footer_action(cx), |footer, (label, glyph)| {
                        footer.child(
                            self.control_with_tooltip(
                                "sidebar-update",
                                label,
                                Action::OpenUpdates,
                                cx,
                            )
                            .debug_selector(|| "sidebar-update".into())
                            .track_focus(&self.update_button_focus)
                            .child(icon(
                                glyph,
                                ICON_LG,
                                c::STATUS_WARNING(),
                            )),
                        )
                    })
                    .child(
                        self.control("sidebar-usage", "Usage", Action::ToggleUsage, cx)
                            .debug_selector(|| "sidebar-usage".into())
                            .aria_expanded(self.usage_panel.is_some())
                            .track_focus(&self.usage_button_focus)
                            .on_hover(cx.listener(|this, hovered, window, cx| {
                                this.hover_usage(*hovered, window, cx);
                            }))
                            .when(self.usage_panel.is_some(), |control| {
                                control.bg(c::BG_HOVER())
                            })
                            .child(icon("chart-pie", ICON_LG, c::FG_DIM())),
                    )
                    .child(
                        self.control("sidebar-settings", "Settings", Action::OpenSettings, cx)
                            .debug_selector(|| "sidebar-settings".into())
                            .track_focus(&self.settings_button_focus)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, window, cx| {
                                    if this.navigation_available() {
                                        this.settings_button_focus.focus(window, cx);
                                    }
                                }),
                            )
                            .child(icon("cog", ICON_LG, c::FG_DIM())),
                    ),
            )
            .when(!self.navigation_collapsed(window, cx), |rail| {
                rail.child(
                    div()
                        .id("sidebar-divider")
                        .debug_selector(|| "sidebar-divider".into())
                        .absolute()
                        .top_0()
                        .right_0()
                        .w(rpx(DIVIDER_DRAG_HIT_W))
                        .h_full()
                        .cursor(CursorStyle::ResizeLeftRight)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, event, window, cx| {
                                this.divider_press(event, window, cx);
                            }),
                        ),
                )
            })
            .when(self.settings_navigation_blocked(cx), |rail| {
                rail.child(
                    div()
                        .absolute()
                        .inset_0()
                        .occlude()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()),
                )
            })
            .into_any_element()
    }
    pub(super) fn sidebar_session_groups(&self, cx: &App) -> Vec<(String, Vec<SessionId>)> {
        match SessionGrouping::current(&cx.global::<SettingsState>().store) {
            SessionGrouping::Activity => self
                .list_session_groups(cx)
                .into_iter()
                .map(|(name, ids)| (name.to_owned(), ids))
                .collect(),
            SessionGrouping::Worktrees => {
                let registry = self.runtime.read(cx).registry.read(cx);
                let mut groups = Vec::<((String, String), String, Vec<SessionId>)>::new();
                let mut seen = HashSet::new();
                for id in self
                    .snapshot
                    .projects
                    .iter()
                    .flat_map(|project| project.sessions.iter())
                    .chain(
                        registry
                            .all()
                            .iter()
                            .filter(|meta| meta.project.is_empty())
                            .map(|meta| &meta.id),
                    )
                {
                    if !seen.insert(*id) {
                        continue;
                    }
                    let Some(meta) = registry.meta(*id) else {
                        continue;
                    };
                    // Project and full checkout path own identity. Equal branch names
                    // in distinct repositories or checkouts must never merge.
                    let key = (meta.project.clone(), meta.wt_path.clone());
                    if let Some((_, _, ids)) =
                        groups.iter_mut().find(|(identity, _, _)| *identity == key)
                    {
                        ids.push(*id);
                        continue;
                    }
                    groups.push((
                        key,
                        self.worktree_group_label(&meta.project, &meta.wt_path),
                        vec![*id],
                    ));
                }

                groups
                    .into_iter()
                    .map(|(_, label, ids)| (label, ids))
                    .collect()
            }
        }
    }
    fn worktree_group_label(&self, project: &str, wt_path: &str) -> String {
        let path = crate::paths::normalize_wt_path(wt_path);
        let name = self
            .snapshot
            .projects
            .iter()
            .find(|owner| owner.name == project)
            .and_then(|owner| {
                owner
                    .worktrees
                    .iter()
                    .find(|wt| crate::paths::normalize_wt_path(&wt.path) == path)
            })
            .map_or_else(
                || crate::paths::path_basename(wt_path),
                |wt| wt.name.clone(),
            );
        format!(
            "{} / {name}",
            if project.is_empty() {
                "No project"
            } else {
                project
            }
        )
    }

    /// Worktree groups that list a multi-checkout session as a reference because
    /// the session's full card lives under its primary checkout. Ordered by
    /// session order, then checkout order; groups with no own sessions included.
    pub(super) fn worktree_reference_groups(&self, cx: &App) -> Vec<(String, Vec<SessionId>)> {
        let registry = self.runtime.read(cx).registry.read(cx);
        let mut seen = HashSet::new();
        let mut groups = Vec::<(String, Vec<SessionId>)>::new();
        for id in self
            .snapshot
            .projects
            .iter()
            .flat_map(|project| project.sessions.iter())
        {
            if !seen.insert(*id) {
                continue;
            }
            let Some(meta) = registry.meta(*id) else {
                continue;
            };
            let primary = crate::paths::normalize_wt_path(&meta.wt_path);
            let mut roots_seen = HashSet::from([primary]);
            for root in &meta.context_roots {
                if !roots_seen.insert(crate::paths::normalize_wt_path(&root.wt_path)) {
                    continue;
                }
                let label = self.worktree_group_label(&root.project, &root.wt_path);
                match groups.iter_mut().find(|(existing, _)| *existing == label) {
                    Some((_, ids)) => ids.push(*id),
                    None => groups.push((label, vec![*id])),
                }
            }
        }
        groups
    }

    /// One-line reference to a multi-checkout session listed under a secondary
    /// checkout's worktree group. Selecting it selects the same session.
    fn session_reference_row(
        &self,
        meta: &SessionMeta,
        group: &str,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = meta.id;
        let (status, _) = self.status(meta, cx);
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
        let selected = self.selection == Some(Selection::Session(id)) && !self.dashboard_open;
        let primary = self.worktree_group_label(&meta.project, &meta.wt_path);
        let key = group.bytes().fold(0u64, |hash, byte| {
            hash.wrapping_mul(31).wrapping_add(u64::from(byte))
        });
        self.row(
            format!("session-ref-{}-{key}", id.raw()),
            format!("{title} · {status} · listed under {primary}"),
            selected,
            Action::Select(Selection::Session(id)),
            cx,
        )
        .debug_selector(move || format!("session-ref-{}-{key}", id.raw()))
        .h(rpx(SESSION_REFERENCE_ROW_H))
        .px(rpx(SPACE_LG))
        .gap(rpx(SPACE_MD))
        .rounded(rpx(RADIUS_GROUP))
        .bg(if selected {
            c::alpha(c::FG(), 0.14)
        } else {
            c::alpha(c::BG(), 0.0)
        })
        .text_size(rpx(TEXT_SMALL))
        .text_color(if selected { c::FG() } else { c::FG_DIM() })
        .child(
            div()
                .flex_shrink_0()
                .child(icon("session-link", ICON_SM, c::FG_DIM())),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(single_line_session_title(&title)),
        )
        .child(
            div()
                .flex_shrink_0()
                .child(session_status_icon_sized(id, status, ICON_MD, cx)),
        )
        .into_any_element()
    }

    pub(crate) fn header_workspace_control(&self, cx: &mut Context<Self>) -> AnyElement {
        let mac = cfg!(target_os = "macos");
        let ws = &cx.global::<SettingsState>().store.workspaces;
        let name = ws.name(ws.active).to_string();
        let trigger = self
            .workspace_selector
            .as_ref()
            .map(|s| s.read(cx).compact_trigger_bounds());
        let mut row = self
            .control(
                "header-workspace",
                format!("Switch workspace · {name}"),
                Action::OpenWorkspaces,
                cx,
            )
            .debug_selector(|| "header-workspace".into())
            .track_focus(&self.compact_workspace_focus)
            .min_w_0()
            .when(!mac, gpui::Styled::w_full)
            .when(mac, |row| {
                row.w_auto().max_w_full().block_mouse_except_scroll()
            })
            .justify_start()
            .h(rpx(HEAD_H))
            .pl_0()
            .pr(rpx(SPACE_LG))
            .gap_0()
            .text_size(rpx(TEXT_TITLE))
            .text_color(c::FG_DIM())
            .child(div().min_w_0().truncate().child(name))
            .child(icon("chev-down", ICON_SM, c::FG_DIM()));

        if let Some(trigger) = trigger {
            row = row.child(
                gpui::canvas(move |bounds, _, _| trigger.set(bounds), |_, (), _, _| {})
                    .absolute()
                    .inset_0(),
            );
        }
        let row = if mac {
            // Leave unused header width available for dragging the window.
            div().flex().child(row).into_any_element()
        } else {
            row.into_any_element()
        };
        div()
            .relative()
            .w_full()
            .min_w_0()
            .child(row)
            .when_some(self.workspace_selector.clone(), gpui::ParentElement::child)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn init(cx: &mut App) {
        gpui_component::init(cx);
        cx.set_global(SettingsState::new(grove_core::storage::Store {
            projects: vec![grove_core::storage::Project {
                name: "Example".into(),
                path: "/grove-single-sidebar-example".into(),
                scripts: grove_core::storage::ProjectScripts::default(),
                archived: false,
                worktree_dir: None,
                dashboard_model: None,
            }],
            ..Default::default()
        }));
        cx.set_global(crate::zoom::CurrentPtyDims::default());
    }
    fn draw(cx: &mut gpui::VisualTestContext) {
        cx.run_until_parked();
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });
    }
    #[gpui::test]
    fn bots_directory_opens_creation_and_retained_chats(cx: &mut gpui::TestAppContext) {
        use crate::entities::codex_session::CodexSession;
        use grove_core::codex::{Handle, Provider, SavedSession};
        cx.update(init);
        let (sidebar, cx) = cx.add_window_view(|window, cx| {
            let runtime = cx.new(Runtime::new);
            Sidebar::new(runtime, window, cx)
        });
        cx.simulate_resize(gpui::size(gpui::px(1100.), gpui::px(800.)));
        draw(cx);
        let click = |selector: &'static str, cx: &mut gpui::VisualTestContext| {
            let bounds = cx.debug_bounds(selector).unwrap();
            cx.simulate_click(bounds.center(), gpui::Modifiers::default());
            draw(cx);
        };
        click("global-nav-bots", cx);
        click("directory-new-bot", cx);
        assert!(cx.debug_bounds("new-bot-button").is_some());
        for (provider, selector) in [
            (Provider::Codex, "directory-bot-1"),
            (Provider::Claude, "directory-bot-2"),
        ] {
            let id = cx.update(|window, cx| {
                sidebar.update(cx, |sidebar, cx| {
                    let saved = SavedSession::empty(
                        format!("bot-{provider:?}"),
                        provider,
                        "Reports".into(),
                        "/tmp".into(),
                    );
                    let session = cx.new(|cx| CodexSession::draft_pending(saved, cx));
                    session.update(cx, |session, _| {
                        session.expect_bot_configuration("Monitor reports".into())
                    });
                    let (handle, _rx) = Handle::channel();
                    let registry = sidebar.runtime.read(cx).registry.clone();
                    let id = registry.update(cx, |registry, _| {
                        let id =
                            registry.insert_meta(String::new(), "/tmp".into(), provider.agent());
                        registry.attach_codex(id, session, handle);
                        id
                    });
                    sidebar.sync(window, cx);
                    id
                })
            });
            draw(cx);
            click("global-nav-bots", cx);
            click(selector, cx);
            assert_eq!(
                sidebar.read_with(cx, |s, _| s.selection.clone()),
                Some(Selection::Session(id))
            );
            assert!(cx.debug_bounds("codex-composer").is_some());
        }
    }

    #[gpui::test]
    fn history_cards_replace_sidebar_sessions_and_open_record_in_canvas(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(init);
        let (sidebar, cx) = cx.add_window_view(|window, cx| {
            let runtime = cx.new(Runtime::new);
            Sidebar::new(runtime, window, cx)
        });
        cx.simulate_resize(gpui::size(gpui::px(1100.), gpui::px(800.)));
        draw(cx);
        cx.update(|_, cx| {
            sidebar.update(cx, |s, cx| {
                s.destination = Destination::History;
                s.dashboard_open = true;
                s.selection = None;
                for (key, provider) in [
                    ("codex-record", grove_core::codex::Provider::Codex),
                    ("claude-record", grove_core::codex::Provider::Claude),
                ] {
                    let saved = grove_core::codex::SavedSession {
                        html_policy: grove_core::visuals::HtmlPolicy::Legacy,
                        visuals: Vec::new(),
                        session_review: grove_core::codex::SessionReview::default(),
                        rich_plans: grove_core::rich_plan::PlanStore::default(),
                        side_chats: std::collections::HashMap::default(),
                        fork_origin: None,
                        claude_resume: None,
                        claude_subagents: std::collections::HashMap::default(),
                        edit_checkpoints: Vec::new(),
                        pending_edit: None,
                        rewind_drafts: Vec::new(),
                        provider,
                        composer: grove_core::codex::ComposerSettings::default(),
                        context: None,
                        context_details: None,
                        key: key.into(),
                        project: "Example".into(),
                        cwd: "/grove-single-sidebar-example".into(),
                        label: key.into(),
                        title: None,
                        title_generation: None,
                        roots: Vec::new(),
                        thread_id: None,
                        items: Vec::new().into(),
                        work_periods: Vec::new(),
                        draft: String::new(),
                        draft_images: Vec::new(),
                        draft_reference: None,
                        config_args: Vec::new(),
                        native_config_version: 1,
                        activity_reporting: false,
                    };
                    s.session_history.push(saved);
                }
                s.cli_session_history
                    .push(grove_core::session_meta::ClosedCliSession {
                        key: "cli-record".into(),
                        agent: Agent::Claude,
                        label: "CLI".into(),
                        title: None,
                        project: "Example".into(),
                        cwd: "/grove-single-sidebar-example".into(),
                        closed_at: 1,
                        context_roots: Vec::new(),
                        tmux_name: None,
                    });
                cx.notify();
            });
        });
        draw(cx);
        let rail = cx.debug_bounds("global-navigation").unwrap();
        let list = cx.debug_bounds("history-list-scroll").unwrap();
        assert!(cx.debug_bounds("dashboard-page").is_some());
        assert!(cx.debug_bounds("history-detail").is_none());
        assert!(list.left() >= rail.left() && list.right() <= rail.right());
        assert!(cx.debug_bounds("sidebar-scroll").is_none());
        assert!(cx.debug_bounds("session-group-false").is_none());
        for (key, selector) in [
            ("codex-record", "session-history-codex-record"),
            ("claude-record", "session-history-claude-record"),
        ] {
            let row = cx.debug_bounds(selector).unwrap();
            cx.simulate_click(row.center(), gpui::Modifiers::default());
            draw(cx);
            assert!(sidebar.read_with(cx, |s, _| matches!(&s.session_history_selected, Some(super::super::session_history::HistorySelection::Native(selected)) if selected == key)));
            assert!(cx.debug_bounds("history-list-scroll").is_some());
            assert!(cx.debug_bounds("reopen-history-session").is_some());
        }
        let cli = cx.debug_bounds("cli-history-cli-record").unwrap();
        cx.simulate_click(cli.center(), gpui::Modifiers::default());
        draw(cx);
        assert!(sidebar.read_with(cx, |s, _| matches!(&s.session_history_selected, Some(super::super::session_history::HistorySelection::Cli(key)) if key == "cli-record")));
        assert!(cx.debug_bounds("reopen-history-session").is_none());

        // Overflow only the card list; navigation, the list heading and terminals
        // remain stationary when a real wheel event is delivered over the list.
        cx.update(|_, cx| {
            sidebar.update(cx, |s, cx| {
                let original = s.session_history[0].clone();
                for i in 0..20 {
                    let mut item = original.clone();
                    item.key = format!("overflow-{i}");
                    item.label = item.key.clone();
                    s.session_history.push(item);
                }
                cx.notify();
            });
        });
        draw(cx);
        let scroll = cx.debug_bounds("history-list-scroll").unwrap();
        let first = cx.debug_bounds("session-history-codex-record").unwrap();
        let last = cx.debug_bounds("session-history-overflow-19").unwrap();
        let nav = cx.debug_bounds("global-nav-history").unwrap();
        assert!(cx.debug_bounds("sidebar-sessions-heading").is_none());
        let terminals = cx.debug_bounds("single-terminals-scroll").unwrap();
        assert!(
            last.bottom() > scroll.bottom(),
            "fixture must overflow History list"
        );
        cx.simulate_event(gpui::ScrollWheelEvent {
            position: scroll.center(),
            delta: gpui::ScrollDelta::Pixels(gpui::point(gpui::px(0.), gpui::px(-120.))),
            modifiers: gpui::Modifiers::default(),
            touch_phase: gpui::TouchPhase::Moved,
        });
        draw(cx);
        let first_after = cx.debug_bounds("session-history-codex-record").unwrap();
        assert!(
            first_after.top() < first.top(),
            "wheel must move History cards"
        );
        assert_eq!(cx.debug_bounds("history-list-scroll"), Some(scroll));
        assert_eq!(cx.debug_bounds("global-nav-history"), Some(nav));
        assert!(cx.debug_bounds("sidebar-sessions-heading").is_none());
        assert_eq!(cx.debug_bounds("single-terminals-scroll"), Some(terminals));

        let projects = cx.debug_bounds("global-nav-home").unwrap();
        cx.simulate_click(projects.center(), gpui::Modifiers::default());
        draw(cx);
        assert!(cx.debug_bounds("sidebar-scroll").is_some());
        assert!(cx.debug_bounds("history-list-scroll").is_none());
    }

    #[gpui::test]
    fn automatic_navigation_fitting_preserves_preference_and_manual_access(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(init);
        let (sidebar, cx) = cx.add_window_view(|window, cx| {
            let runtime = cx.new(Runtime::new);
            Sidebar::new(runtime, window, cx)
        });
        cx.simulate_resize(gpui::size(gpui::px(700.), gpui::px(800.)));
        cx.update(|window, cx| {
            cx.set_reduce_motion(true);
            assert_eq!(sidebar.read(cx).rail_width(window, cx), 0.);
            assert!(!cx.global::<SettingsState>().store.sidebar_collapsed);
            sidebar.update(cx, |sidebar, cx| sidebar.toggle_sidebar(window, cx));
            assert!(sidebar.read(cx).rail_width(window, cx) > 0.);
        });
        cx.simulate_resize(gpui::size(gpui::px(680.), gpui::px(800.)));
        cx.update(|window, cx| assert_eq!(sidebar.read(cx).rail_width(window, cx), 0.));
        cx.simulate_resize(gpui::size(gpui::px(1200.), gpui::px(800.)));
        cx.update(|window, cx| assert!(sidebar.read(cx).rail_width(window, cx) > 0.));
    }

    #[gpui::test]
    fn single_sidebar_destinations_grouping_and_collapsed_geometry(cx: &mut gpui::TestAppContext) {
        cx.update(init);
        let (sidebar, cx) = cx.add_window_view(|window, cx| {
            let runtime = cx.new(Runtime::new);
            Sidebar::new(runtime, window, cx)
        });
        cx.simulate_resize(gpui::size(gpui::px(1100.), gpui::px(800.)));
        draw(cx);
        assert!(cx.debug_bounds("global-navigation").is_some());
        assert!(cx.debug_bounds("sidebar-rail").is_none());
        assert!(cx.debug_bounds("global-nav-home").is_some());
        assert!(cx.debug_bounds("global-nav-history").is_some());
        for width in [220., 260., 360.] {
            cx.update(|_, cx| {
                SettingsState::update(cx, |store| store.sidebar_width = Some(width));
            });
            draw(cx);
            let navigation = cx.debug_bounds("global-navigation").unwrap();
            let home = cx.debug_bounds("global-nav-home").unwrap();
            let history = cx.debug_bounds("global-nav-history").unwrap();
            assert!(cx.debug_bounds("global-nav-projects").is_none());
            let terminals = cx.debug_bounds("single-terminals-scroll").unwrap();
            let heading = cx.debug_bounds("sidebar-sessions-heading").unwrap();
            let grid = cx.debug_bounds("sidebar-grid").unwrap();
            assert!(home.top() >= gpui::px(APPBAR_TOTAL_H));
            assert!(home.left() >= navigation.left() && home.right() <= navigation.right());
            assert!(home.bottom() <= history.top());
            assert!(history.bottom() <= terminals.top());
            assert!(terminals.bottom() <= heading.top());
            for selector in [
                "session-group-false",
                "session-group-worktrees",
                "sidebar-grid",
            ] {
                let control = cx.debug_bounds(selector).unwrap();
                assert!(control.left() >= heading.left() && control.right() <= heading.right());
                assert!(control.top() >= heading.top() && control.bottom() <= heading.bottom());
            }
            assert_eq!(grid.size.width, gpui::px(STEPPER_BTN_W));
        }
        let projects = cx.debug_bounds("global-nav-home").unwrap();
        cx.simulate_click(projects.center(), gpui::Modifiers::default());
        draw(cx);
        assert!(cx.debug_bounds("dashboard-page").is_some());
        assert!(cx.debug_bounds("session-group-true").is_none());
        let group = cx.debug_bounds("session-group-false").unwrap();
        assert_eq!(f32::from(group.size.height), STEPPER_BTN_W);
        assert_eq!(f32::from(group.size.width), STEPPER_BTN_W);
        cx.simulate_click(group.center(), gpui::Modifiers::default());
        draw(cx);
        let worktrees = cx.debug_bounds("session-group-worktrees").unwrap();
        cx.simulate_click(worktrees.center(), gpui::Modifiers::default());
        draw(cx);
        cx.update(|_, cx| {
            assert!(cx.global::<SettingsState>().store.sidebar_group_by_worktree);
            SettingsState::update(cx, |store| store.sidebar_group_by_project = true);
        });
        cx.simulate_click(group.center(), gpui::Modifiers::default());
        draw(cx);
        cx.update(|_, cx| {
            assert!(!cx.global::<SettingsState>().store.sidebar_group_by_worktree);
            assert!(!cx.global::<SettingsState>().store.sidebar_group_by_project);
        });
        cx.simulate_click(worktrees.center(), gpui::Modifiers::default());
        draw(cx);
        cx.update(|window, cx| {
            sidebar.update(cx, |s, cx| {
                assert!(cx.global::<SettingsState>().store.sidebar_group_by_worktree);
                assert!(!cx.global::<SettingsState>().store.sidebar_group_by_project);
                let expanded = s.rail_width(window, cx);
                s.toggle_sidebar(window, cx);
                assert_eq!(s.rail_width(window, cx), SIDEBAR_COLLAPSED_W);
                assert!(s.animated_sidebar_width(window, cx) >= SIDEBAR_COLLAPSED_W);
                assert!(expanded > SIDEBAR_COLLAPSED_W);
                s.open_destination(Destination::Home, window, cx);
                assert!(s.is_collapsed(cx));
                assert!(s.dashboard_open);
            });
        });
    }
    #[gpui::test]
    fn new_session_requests_launcher_without_replacing_dashboard_draft(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(init);
        let (sidebar, cx) = cx.add_window_view(|window, cx| {
            let runtime = cx.new(Runtime::new);
            Sidebar::new(runtime, window, cx)
        });
        let requests = std::rc::Rc::new(std::cell::Cell::new(0));
        cx.update(|_, cx| {
            let requests = requests.clone();
            cx.subscribe(&sidebar, move |_, event, _| {
                if *event == SidebarEvent::NewSession {
                    requests.set(requests.get() + 1);
                }
            })
            .detach();
        });
        draw(cx);
        let (session, view) = cx.update(|window, cx| {
            let dashboard = sidebar.read(cx).dashboard.as_ref().unwrap();
            let result = (dashboard.session.clone(), dashboard.view.clone());
            result.1.focus_handle(cx).focus(window, cx);
            result
        });
        cx.simulate_input("Keep my workspace draft");
        draw(cx);
        let new_session = cx.debug_bounds("global-nav-home").unwrap();
        cx.simulate_click(new_session.center(), gpui::Modifiers::default());
        draw(cx);
        assert_eq!(requests.get(), 0);
        cx.update(|_, cx| {
            let owner = sidebar.read(cx);
            let dashboard = owner.dashboard.as_ref().unwrap();
            assert_eq!(owner.destination, Destination::Home);
            assert_eq!(dashboard.session, session);
            assert_eq!(dashboard.view, view);
            assert_eq!(
                session.read(cx).state.saved.draft,
                "Keep my workspace draft"
            );
        });
        assert!(cx.debug_bounds("codex-composer").is_some());
    }

    #[gpui::test]
    fn projectless_sessions_stay_in_sidebar_groups_and_select(cx: &mut gpui::TestAppContext) {
        cx.update(init);
        let (sidebar, cx) = cx.add_window_view(|window, cx| {
            let runtime = cx.new(Runtime::new);
            Sidebar::new(runtime, window, cx)
        });
        cx.update(|window, cx| {
            sidebar.update(cx, |sidebar, cx| {
                cx.global_mut::<SettingsState>().store.projects.clear();
                sidebar.snapshot.projects.clear();
                let registry = sidebar.runtime.read(cx).registry.clone();
                let ids = registry.update(cx, |registry, _| {
                    [Agent::Codex, Agent::Claude].map(|agent| {
                        registry.insert_meta(
                            String::new(),
                            "/tmp/projectless-sidebar".into(),
                            agent,
                        )
                    })
                });
                for worktrees in [false, true] {
                    SettingsState::update(cx, |store| store.sidebar_group_by_worktree = worktrees);
                    let groups = sidebar.sidebar_session_groups(cx);
                    let visible: Vec<_> = groups
                        .iter()
                        .flat_map(|(_, ids)| ids.iter().copied())
                        .collect();
                    assert_eq!(visible.len(), 2);
                    for id in ids {
                        assert!(visible.contains(&id));
                    }
                    if worktrees {
                        assert_eq!(
                            groups,
                            vec![("No project / projectless-sidebar".into(), ids.to_vec())]
                        );
                    }
                    for id in ids {
                        sidebar.select_session_id(id, window, cx);
                        assert_eq!(sidebar.selection, Some(Selection::Session(id)));
                    }
                }
                assert!(cx.global::<SettingsState>().store.projects.is_empty());
            });
        });
    }

    #[gpui::test]
    fn worktree_groups_keep_checkout_identity_and_keyboard_order(cx: &mut gpui::TestAppContext) {
        cx.update(init);
        let (sidebar, cx) = cx.add_window_view(|window, cx| {
            let runtime = cx.new(Runtime::new);
            Sidebar::new(runtime, window, cx)
        });
        cx.update(|_, cx| {
            sidebar.update(cx, |sidebar, cx| {
                use crate::entities::workspace_state::{SnapshotProject, SnapshotWorktree};
                let registry = sidebar.runtime.read(cx).registry.clone();
                let ids = registry.update(cx, |registry, _| {
                    [
                        ("Alpha", "/alpha/main", Agent::Codex),
                        ("Alpha", "/alpha/review", Agent::Claude),
                        ("Alpha", "/alpha/main", Agent::Claude),
                        ("Beta", "/beta/main", Agent::Codex),
                        ("Hidden", "/hidden/main", Agent::Codex),
                    ]
                    .map(|(project, path, agent)| {
                        registry.insert_meta(project.into(), path.into(), agent)
                    })
                });
                sidebar.snapshot.projects = vec![
                    SnapshotProject {
                        name: "Alpha".into(),
                        sessions: vec![ids[0], ids[1], ids[2]],
                        worktrees: vec![
                            SnapshotWorktree {
                                path: "/alpha/main".into(),
                                name: "main".into(),
                                branch: "same-branch".into(),
                                is_main: true,
                                sessions: vec![ids[0], ids[2]],
                            },
                            SnapshotWorktree {
                                path: "/alpha/review".into(),
                                name: "review".into(),
                                branch: "same-branch".into(),
                                is_main: false,
                                sessions: vec![ids[1]],
                            },
                        ],
                        ..Default::default()
                    },
                    // A multi-root reference also appears in Beta's inventory, once only.
                    SnapshotProject {
                        name: "Beta".into(),
                        sessions: vec![ids[3], ids[0]],
                        worktrees: vec![SnapshotWorktree {
                            path: "/beta/main".into(),
                            name: "main".into(),
                            branch: "same-branch".into(),
                            is_main: true,
                            sessions: vec![ids[3]],
                        }],
                        ..Default::default()
                    },
                ];
                SettingsState::update(cx, |store| store.sidebar_group_by_worktree = true);
                assert_eq!(
                    sidebar.sidebar_session_groups(cx),
                    vec![
                        ("Alpha / main".into(), vec![ids[0], ids[2]]),
                        ("Alpha / review".into(), vec![ids[1]]),
                        ("Beta / main".into(), vec![ids[3]]),
                    ]
                );
                assert_eq!(
                    sidebar.visible_session_order(cx),
                    vec![ids[0], ids[2], ids[1], ids[3]]
                );
                // A multi-checkout session keeps one card under its primary checkout
                // and is referenced under every other checkout, including groups
                // with no sessions of their own. Keyboard order is unchanged.
                let multi = registry.update(cx, |registry, _| {
                    registry.insert_meta_with_context(
                        "Alpha".into(),
                        "/alpha/review".into(),
                        Agent::Claude,
                        [
                            ("Alpha", "/alpha/review/"),
                            ("Beta", "/beta/main"),
                            ("Beta", "/beta/topic"),
                        ]
                        .map(|(project, path)| grove_core::session_meta::ContextRoot {
                            project: project.into(),
                            wt_path: path.into(),
                        })
                        .to_vec(),
                        None,
                    )
                });
                sidebar.snapshot.projects[0].sessions.push(multi);
                assert_eq!(
                    sidebar.worktree_reference_groups(cx),
                    vec![
                        ("Beta / main".into(), vec![multi]),
                        ("Beta / topic".into(), vec![multi]),
                    ]
                );
                assert_eq!(
                    sidebar.sidebar_session_groups(cx)[1],
                    ("Alpha / review".into(), vec![ids[1], multi])
                );
                assert_eq!(
                    sidebar.visible_session_order(cx),
                    vec![ids[0], ids[2], ids[1], multi, ids[3]]
                );
                // Worktree grouping persists; retired project-only grouping falls back to Activity.
                let saved = serde_json::to_string(&cx.global::<SettingsState>().store).unwrap();
                let restored: grove_core::storage::Store = serde_json::from_str(&saved).unwrap();
                assert_eq!(
                    SessionGrouping::current(&restored),
                    SessionGrouping::Worktrees
                );
                let legacy: grove_core::storage::Store =
                    serde_json::from_str(r#"{"sidebar_group_by_project":true}"#).unwrap();
                assert_eq!(SessionGrouping::current(&legacy), SessionGrouping::Activity);
            });
        });
    }
    #[gpui::test]
    fn single_sidebar_history_is_separate_from_open_session_status(cx: &mut gpui::TestAppContext) {
        cx.update(init);
        let (sidebar, cx) = cx.add_window_view(|window, cx| {
            let runtime = cx.new(Runtime::new);
            runtime.read(cx).registry.clone().update(cx, |r, _| {
                r.insert_meta(
                    "Example".into(),
                    "/grove-single-sidebar-example".into(),
                    Agent::Codex,
                );
                r.insert_meta(
                    "Example".into(),
                    "/grove-single-sidebar-example".into(),
                    Agent::Claude,
                );
            });
            Sidebar::new(runtime, window, cx)
        });
        draw(cx);
        cx.update(|window, cx| {
            sidebar.update(cx, |s, cx| {
                let ids = s
                    .list_session_groups(cx)
                    .into_iter()
                    .flat_map(|(_, ids)| ids)
                    .collect::<Vec<_>>();
                assert_eq!(ids.len(), 2);
                let selection = s.selection.clone();
                let dashboard_open = s.dashboard_open;
                s.open_destination(Destination::History, window, cx);
                assert_eq!(s.selection, selection);
                assert_eq!(s.dashboard_open, dashboard_open);
                assert_eq!(s.runtime.read(cx).registry.read(cx).all().len(), 2);
                s.open_destination(Destination::Home, window, cx);
                assert_eq!(
                    s.list_session_groups(cx)
                        .into_iter()
                        .map(|(_, ids)| ids.len())
                        .sum::<usize>(),
                    2
                );
            });
        });
    }
    #[test]
    fn supported_landing_pages_keep_their_destinations() {
        assert_eq!(Destination::from(LandingPage::Projects), Destination::Home);
        assert_eq!(Destination::from(LandingPage::Home), Destination::Home);
        assert_eq!(
            Destination::from(LandingPage::History),
            Destination::History
        );
        assert_eq!(
            LandingPage::ALL,
            [
                LandingPage::NewSession,
                LandingPage::Home,
                LandingPage::History
            ]
        );
    }
}
