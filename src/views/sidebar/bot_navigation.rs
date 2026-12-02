//! The sidebar list is a separate choice from the session grouping and grid.
use super::{global_navigation::Destination, *};
use crate::views::status::{self, StatusKind};
use gpui_component::menu::{PopupMenu, PopupMenuItem};

#[derive(Default)]
pub(super) struct BotNavigation {
    pub(super) workspace: HashMap<u64, BotList>,
    pub(super) anchor: std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>,
    pub(super) closed: Vec<ClosedBot>,
    pub(super) opening_closed: Option<String>,
    visible: Option<(SessionId, gpui::Subscription)>,
    menu: Option<(
        Entity<PopupMenu>,
        gpui::Subscription,
        gpui::Point<gpui::Pixels>,
    )>,
}

impl BotNavigation {
    pub(super) fn remap_sessions(&mut self, mapping: &HashMap<usize, usize>) {
        for lane in self.workspace.values_mut() {
            if let Some(saved) = &mut lane.sessions {
                super::remap_selection(&mut saved.selection, mapping);
                if let Some((_, s)) = &mut saved.zen {
                    super::remap_selection(s, mapping);
                }
            }
        }
    }

    pub(super) fn reset_transient_menu(&mut self) {
        self.menu = None;
    }
}

#[derive(Default)]
pub(super) struct BotList {
    pub(super) selected: Option<SessionId>,
    pub(super) setup: bool,
    pub(super) unread_only: bool,
    scroll: ScrollHandle,
    sessions: Option<SessionLocation>,
}

#[derive(Clone)]
struct SessionLocation {
    destination: Destination,
    selection: Option<Selection>,
    mode: ViewMode,
    last_mode: ViewMode,
    dashboard_open: bool,
    zen: Option<(ViewMode, Option<Selection>)>,
}

#[derive(Clone)]
pub(super) struct ClosedBot {
    pub(super) key: String,
    pub(super) project: String,
    pub(super) cwd: String,
    pub(super) workspace: Option<u64>,
    pub(super) name: String,
    pub(super) instructions: String,
    pub(super) message: Option<grove_core::bots::inbox::Message>,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum BotTarget {
    Open(SessionId),
    Closed(String),
}

struct BotRow {
    target: BotTarget,
    name: String,
    project: String,
    preview: String,
    problem: Option<(StatusKind, &'static str)>,
    timestamp: u64,
    unread: bool,
}

impl Sidebar {
    pub(super) fn is_bot_id(&self, id: SessionId, cx: &App) -> bool {
        self.runtime
            .read(cx)
            .registry
            .read(cx)
            .codex(id)
            .is_some_and(|bot| bot.read(cx).is_bot_conversation())
    }

    fn bot_in_workspace(&self, project: &str, cwd: &str, workspace: Option<u64>, cx: &App) -> bool {
        if project.is_empty() {
            return workspace.is_none_or(|owner| owner == self.active_workspace);
        }
        let store = &cx.global::<SettingsState>().store;
        if let Some((_, owner)) =
            grove_core::storage::project_for_worktree_path(&store.projects, cwd)
        {
            return !owner.archived
                && store.project_workspace_id(&owner.path) == self.active_workspace;
        }
        // Externally attached legacy worktrees may predate saved workspace ownership.
        let mut matches = store.active_projects().filter(|(_, p)| p.name == project);
        let Some((_, owner)) = matches.next() else {
            return false;
        };
        if matches.next().is_some() {
            return workspace == Some(self.active_workspace);
        }
        store.project_workspace_id(&owner.path) == self.active_workspace
    }

    fn bot_rows(&self, cx: &App) -> Vec<BotRow> {
        let registry = self.runtime.read(cx).registry.read(cx);
        let mut live_keys = HashSet::new();
        let mut rows = Vec::new();
        for meta in registry.all() {
            let Some(entity) = registry.codex(meta.id) else {
                continue;
            };
            let session = entity.read(cx);
            if !session.is_bot_conversation() {
                continue;
            }
            live_keys.insert(session.state.saved.key.as_str());
            if !self.bot_in_workspace(
                &meta.project,
                &meta.wt_path,
                session.bot.as_ref().and_then(|job| job.workspace_id),
                cx,
            ) {
                continue;
            }
            let (when, message, unread) = session.bot_inbox_message().unwrap_or((0, "", false));
            let name = session
                .bot
                .as_ref()
                .map(|job| &job.name)
                .filter(|name| !name.trim().is_empty())
                .or(session.state.saved.title.as_ref())
                .cloned()
                .unwrap_or_else(|| "Bot setup".into());
            rows.push(BotRow {
                target: BotTarget::Open(meta.id),
                name,
                project: meta.project.clone(),
                timestamp: when,
                problem: session
                    .bot
                    .as_ref()
                    .map(|job| crate::views::codex_view::bot_activity_status(job, session))
                    .filter(|(kind, _)| {
                        matches!(
                            kind,
                            StatusKind::NeedsInput
                                | StatusKind::Warning
                                | StatusKind::Disconnected
                                | StatusKind::Failed
                        )
                    }),
                unread,
                preview: if message.trim().is_empty() {
                    session
                        .bot
                        .as_ref()
                        .map_or("Setting up…", |job| &job.instructions)
                        .to_owned()
                } else {
                    message.to_owned()
                },
            });
        }
        for closed in &self.bot_navigation.closed {
            if live_keys.contains(closed.key.as_str()) || !self.closed_bot_in_scope(closed, cx) {
                continue;
            }
            let message = closed.message.as_ref();
            rows.push(BotRow {
                target: BotTarget::Closed(closed.key.clone()),
                name: closed.name.clone(),
                project: closed.project.clone(),
                timestamp: message.map_or(0, |m| m.received_ms),
                problem: None,
                unread: message.is_some_and(|m| m.unread),
                preview: message.map_or_else(|| closed.instructions.clone(), |m| m.preview.clone()),
            });
        }
        rows.sort_by(|a, b| {
            b.timestamp
                .cmp(&a.timestamp)
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.target.cmp(&b.target))
        });
        rows
    }

    pub(super) fn visible_bot_order(&self, cx: &App) -> Vec<SessionId> {
        let unread = self
            .bot_navigation
            .workspace
            .get(&self.active_workspace)
            .is_some_and(|lane| lane.unread_only);
        self.bot_rows(cx)
            .into_iter()
            .filter(|row| !unread || row.unread)
            .filter_map(|r| match r.target {
                BotTarget::Open(id) => Some(id),
                BotTarget::Closed(_) => None,
            })
            .collect()
    }

    pub(super) fn remember_session_list(&mut self) {
        if self.destination == Destination::Bots {
            return;
        }
        self.bot_navigation
            .workspace
            .entry(self.active_workspace)
            .or_default()
            .sessions = Some(SessionLocation {
            destination: self.destination,
            selection: self.selection.clone(),
            mode: self.mode,
            last_mode: self.last_mode,
            dashboard_open: self.dashboard_open,
            zen: self.zen_return.clone(),
        });
    }

    pub(super) fn show_bot_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.destination == Destination::Bots {
            return;
        }
        self.remember_session_list();
        self.load_session_history(cx);
        self.destination = Destination::Bots;
        self.zen_return = None;
        self.mode = ViewMode::List;
        self.dashboard_open = false;
        self.selection = None;
        let rows = self.bot_rows(cx);
        let lane = self
            .bot_navigation
            .workspace
            .entry(self.active_workspace)
            .or_default();
        let target = lane
            .selected
            .filter(|id| rows.iter().any(|r| r.target == BotTarget::Open(*id)))
            .or_else(|| {
                rows.iter().find_map(|r| match r.target {
                    BotTarget::Open(id) if !r.unread => Some(id),
                    _ => None,
                })
            });
        lane.selected = target;
        if !lane.setup {
            if let Some(id) = target {
                self.select(Selection::Session(id), cx);
            }
        }
        self.focus.focus(window, cx);
        cx.notify();
    }

    pub(super) fn restore_session_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.destination != Destination::Bots {
            return;
        }
        let parked = self
            .bot_navigation
            .workspace
            .get(&self.active_workspace)
            .and_then(|lane| lane.sessions.clone());
        self.bot_navigation.opening_closed = None;
        self.bot_navigation.visible = None;
        self.destination = Destination::Sessions;
        self.selection = None;
        self.dashboard_open = false;
        self.mode = ViewMode::List;
        if let Some(saved) = parked {
            let selection = saved.selection.filter(|selection| match selection {
                Selection::Session(id) => {
                    self.runtime.read(cx).registry.read(cx).meta(*id).is_some()
                        && !self.is_bot_id(*id, cx)
                }
                Selection::Home(id) => self
                    .runtime
                    .read(cx)
                    .registry
                    .read(cx)
                    .home_terminals()
                    .iter()
                    .any(|m| m.id == *id),
                Selection::Project(i) | Selection::Worktree(i, _) => {
                    self.snapshot.projects.iter().any(|p| p.idx == *i)
                }
            });
            if let Some(selection) = selection {
                self.select(selection, cx);
            }
            self.destination = saved.destination;
            self.mode = saved.mode;
            self.last_mode = saved.last_mode;
            self.dashboard_open = saved.dashboard_open;
            self.zen_return = saved.zen;
        }
        self.focus.focus(window, cx);
        cx.notify();
    }

    pub(super) fn bot_setup_is_open(&self) -> bool {
        self.bot_navigation
            .workspace
            .get(&self.active_workspace)
            .is_some_and(|lane| lane.setup)
    }

    pub(super) fn show_created_bot(
        &mut self,
        id: SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let lane = self
            .bot_navigation
            .workspace
            .entry(self.active_workspace)
            .or_default();
        lane.unread_only = false;
        lane.setup = false;
        self.navigate_to_session(id, window, cx);
    }

    fn closed_bot_in_scope(&self, bot: &ClosedBot, cx: &App) -> bool {
        self.bot_in_workspace(&bot.project, &bot.cwd, bot.workspace, cx)
    }

    pub(super) fn reopen_bot(&mut self, key: String, window: &mut Window, cx: &mut Context<Self>) {
        if !self
            .bot_navigation
            .closed
            .iter()
            .any(|bot| bot.key == key && self.closed_bot_in_scope(bot, cx))
        {
            return;
        }
        let workspace = self.active_workspace;
        self.bot_navigation.opening_closed = Some(key.clone());
        let read_key = key.clone();
        let load =
            cx.background_spawn(async move { grove_core::codex::load_history_session(&read_key) });
        cx.spawn_in(window, async move |this, cx| {
            let result = load.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.active_workspace != workspace
                    || this.destination != Destination::Bots
                    || this.bot_navigation.opening_closed.as_deref() != Some(key.as_str())
                {
                    return;
                }
                this.bot_navigation.opening_closed = None;
                match result.and_then(|saved| {
                    this.runtime
                        .update(cx, |runtime, cx| runtime.reopen_session_history(saved, cx))
                }) {
                    Ok(id) => {
                        this.bot_navigation.closed.retain(|bot| bot.key != key);
                        this.navigate_to_session(id, window, cx);
                    }
                    Err(error) => this.show_launch_error(error, cx),
                }
            });
        })
        .detach();
    }

    pub(super) fn cancel_bot_setup(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.bot_setups.remove(&self.active_workspace);
        let lane = self
            .bot_navigation
            .workspace
            .entry(self.active_workspace)
            .or_default();
        lane.setup = false;
        if let Some(id) = lane.selected.filter(|id| self.is_bot_id(*id, cx)) {
            self.navigate_to_session(id, window, cx);
        } else {
            self.selection = None;
        }
        if self.is_collapsed(cx) {
            self.focus.focus(window, cx);
        } else {
            self.new_bot_focus.focus(window, cx);
        }
        cx.notify();
    }

    pub(super) fn sidebar_list_picker(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let bots = self.destination == Destination::Bots;
        let label = if bots { "Bots" } else { "Sessions" };
        let open = self.bot_navigation.menu.is_some();
        div().flex_1().min_w_0().flex().items_center().child(
            self.control(
                "sidebar-list-picker",
                format!("{label}, switch sidebar list"),
                Action::SidebarListMenu,
                cx,
            )
            .debug_selector(|| "sidebar-list-picker".into())
            .track_focus(&self.list_picker_focus)
            .justify_start()
            .text_color(c::FG())
            .w_auto()
            .px_0()
            .gap(rpx(SPACE_SM))
            .aria_expanded(open)
            .text_size(rpx(TEXT_TITLE))
            .font_weight(gpui::FontWeight::MEDIUM)
            .child(label)
            .child(icon(
                if open { "chev-up" } else { "chev-down" },
                ICON_SM,
                c::FG_DIM(),
            )),
        )
    }

    pub(super) fn open_sidebar_list_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.bot_navigation.menu.take().is_some() {
            self.focus.focus(window, cx);
            cx.notify();
            return;
        }
        let bots = self.destination == Destination::Bots;
        let owner = cx.entity().downgrade();
        let popup = PopupMenu::build(window, cx, move |menu, window, _| {
            let mut menu = menu
                .menu_style(gpui_component::menu::MenuStyle {
                    row_height: rpx(CHROME_CONTROL_H).to_pixels(window.rem_size()),
                    inset: rpx(SPACE_SM).to_pixels(window.rem_size()),
                    padding: rpx(SPACE_SM).to_pixels(window.rem_size()),
                    gap: rpx(SPACE_SM).to_pixels(window.rem_size()),
                    ..crate::views::components::dropdown_menu_style(window)
                })
                .check_side(gpui_component::Side::Right);
            for (name, to_bots) in [("Sessions", false), ("Bots", true)] {
                let owner = owner.clone();
                menu = menu.item(
                    PopupMenuItem::new(name)
                        .icon(gpui_component::Icon::default().path(if to_bots {
                            "icons/session-link.svg"
                        } else {
                            "icons/list.svg"
                        }))
                        .checked(bots == to_bots)
                        .on_click(move |_, window, cx| {
                            let _ = owner.update(cx, |this, cx| {
                                if to_bots {
                                    this.open_destination(Destination::Bots, window, cx);
                                } else {
                                    this.restore_session_list(window, cx);
                                }
                            });
                        }),
                );
            }
            menu
        });
        let subscription = cx.subscribe_in(
            &popup,
            window,
            move |this, _, _: &gpui::DismissEvent, window, cx| {
                this.bot_navigation.menu = None;
                this.list_picker_focus.focus(window, cx);
                cx.notify();
            },
        );
        popup.focus_handle(cx).focus(window, cx);
        self.bot_navigation.menu = Some((
            popup,
            subscription,
            self.bot_navigation.anchor.get().bottom_left(),
        ));
        cx.notify();
    }

    pub(super) fn bot_list_menu_overlay(&self, window: &Window) -> Option<AnyElement> {
        let (popup, _, position) = self.bot_navigation.menu.as_ref()?;
        Some(
            gpui::deferred(
                gpui::anchored()
                    .position_mode(gpui::AnchoredPositionMode::Window)
                    .anchor(gpui::Anchor::TopLeft)
                    .position(*position)
                    .snap_to_window_with_margin(rpx(SPACE_LG).to_pixels(window.rem_size()))
                    .child(popup.clone()),
            )
            .into_any_element(),
        )
    }

    pub(super) fn bot_empty_canvas(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let first_bot = self.bot_rows(cx).is_empty();
        let heading = if first_bot {
            "Give your first bot a responsibility"
        } else {
            "Select a bot to open its conversation"
        };
        let example =
            "For example, “Read our release notes and flag changes that affect the rollout.”";
        div()
            .size_full()
            .min_w_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .px(rpx(SPACE_3XL))
            .gap(rpx(SPACE_2XL))
            .child(
                div()
                    .w_full()
                    .max_w(rpx(FORM_CONTENT_MAX_W))
                    .flex()
                    .flex_col()
                    .items_center()
                    .text_center()
                    .gap(rpx(SPACE_LG))
                    .child(
                        div()
                            .id("bot-empty-heading")
                            .role(gpui::Role::Heading)
                            .aria_label(heading)
                            .when(first_bot, |el| {
                                el.debug_selector(|| "bot-first-use".into())
                                    .text_size(rpx(TEXT_DISPLAY))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                            })
                            .when(!first_bot, |el| {
                                el.debug_selector(|| "bot-awaiting-selection".into())
                                    .text_size(rpx(TEXT_BODY))
                                    .text_color(c::FG_DIM())
                            })
                            .child(heading),
                    )
                    .when(first_bot, |el| {
                        el.child(
                            div()
                                .id("bot-first-use-example")
                                .role(gpui::Role::Group)
                                .aria_label(example)
                                .text_size(rpx(TEXT_BODY))
                                .text_color(c::FG_DIM())
                                .child(example),
                        )
                    }),
            )
            .child(
                crate::views::components::form_action(
                    "bot-empty-new",
                    "New bot",
                    first_bot,
                    window,
                    cx,
                )
                .debug_selector(|| "bot-empty-new".into())
                .icon(gpui_component::Icon::default().path("icons/plus.svg"))
                .on_click(cx.listener(|s, _, window, cx| s.act(Action::NewBot, window, cx))),
            )
            .into_any_element()
    }

    pub(super) fn observe_visible_bot(
        &mut self,
        id: SessionId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .bot_navigation
            .visible
            .as_ref()
            .is_some_and(|(current, _)| *current == id)
        {
            return;
        }
        if let Some(view) = self.codex_views.get(&id) {
            self.bot_navigation.visible = Some((
                id,
                cx.observe_in(view, window, |this, _, window, cx| {
                    this.acknowledge_visible_bot(window, cx);
                }),
            ));
        }
    }

    pub(super) fn acknowledge_visible_bot(&self, window: &Window, cx: &mut Context<Self>) {
        if self.destination == Destination::Bots
            && window.is_window_active()
            && self.project_panel.is_none()
            && !self.bot_setup_is_open()
            && !self
                .settings_panel
                .as_ref()
                .is_some_and(|p| p.read(cx).is_open())
        {
            if let Some(Selection::Session(id)) = self.selection {
                if !self
                    .codex_views
                    .get(&id)
                    .is_some_and(|view| view.read(cx).bot_chat_visible())
                {
                    return;
                }
                if let Some(entity) = self.runtime.read(cx).registry.read(cx).codex(id).cloned() {
                    if entity
                        .read(cx)
                        .bot_inbox_message()
                        .is_some_and(|(_, _, unread)| unread)
                    {
                        entity.update(
                            cx,
                            crate::entities::codex_session::CodexSession::mark_bot_read,
                        );
                    }
                }
            }
        }
    }

    pub(super) fn bot_list(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let rows = self.bot_rows(cx);
        let lane = self
            .bot_navigation
            .workspace
            .entry(self.active_workspace)
            .or_default();
        let unread_only = lane.unread_only;
        let mut list = div()
            .id("sidebar-bot-scroll")
            .min_h_0()
            .flex_1()
            .overflow_y_scroll()
            .track_scroll(&lane.scroll)
            .px(rpx(SPACE_LG));
        let controls = div()
            .flex()
            .items_center()
            .px(rpx(SPACE_LG))
            .gap(rpx(SPACE_SM))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(rpx(TEXT_MICRO))
                    .text_color(c::FG_DIM())
                    .child("Recent"),
            )
            .child(
                self.control(
                    "bot-unread-filter",
                    if unread_only {
                        "Unread, filter on"
                    } else {
                        "Unread"
                    },
                    Action::ToggleUnreadBots,
                    cx,
                )
                .debug_selector(|| "bot-unread-filter".into())
                .w_auto()
                .px(rpx(SPACE_SM))
                .gap(rpx(SPACE_SM))
                .aria_selected(unread_only)
                .when(unread_only, |b| b.bg(c::BG_HOVER()))
                .child(icon("eye", ICON_SM, c::FG_DIM()))
                .child("Unread"),
            )
            .child(
                self.control("directory-new-bot", "New bot", Action::NewBot, cx)
                    .debug_selector(|| "directory-new-bot".into())
                    .track_focus(&self.new_bot_focus)
                    .w_auto()
                    .px(rpx(SPACE_SM))
                    .gap(rpx(SPACE_SM))
                    .child(icon("plus", ICON_SM, c::FG_DIM()))
                    .child("New bot"),
            );
        list = list.child(controls);
        let filtered = rows.iter().filter(|r| !unread_only || r.unread);
        if filtered.clone().next().is_none() {
            let label = if unread_only {
                "No unread messages"
            } else {
                "No bots yet"
            };
            list = list.child(
                div()
                    .id("bot-list-empty")
                    .role(gpui::Role::Status)
                    .aria_label(label)
                    .p(rpx(SPACE_LG))
                    .text_size(rpx(TEXT_SMALL))
                    .text_color(c::FG_DIM())
                    .child(label),
            );
        }
        for row in filtered {
            let (selected, key, action) = match &row.target {
                BotTarget::Open(id) => (
                    !self.bot_setup_is_open() && self.selection == Some(Selection::Session(*id)),
                    format!("directory-bot-{}", id.raw()),
                    Action::Select(Selection::Session(*id)),
                ),
                BotTarget::Closed(key) => (
                    false,
                    format!("closed-bot-{key}"),
                    Action::ReopenBot(key.clone()),
                ),
            };
            let label = format!(
                "{}{}{} · {}",
                row.name,
                if row.unread { ", unread" } else { "" },
                row.problem
                    .map(|(_, label)| format!(", {label}"))
                    .unwrap_or_default(),
                row.preview
            );
            let mut heading = div()
                .w_full()
                .flex()
                .items_center()
                .gap(rpx(SPACE_SM))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(c::FG())
                        .font_weight(if row.unread {
                            gpui::FontWeight::SEMIBOLD
                        } else {
                            gpui::FontWeight::MEDIUM
                        })
                        .child(row.name.clone()),
                );
            if row.unread {
                heading = heading.child(div().size(rpx(SPACE_SM)).rounded_full().bg(c::BLUE()));
            }
            if row.timestamp > 0 {
                heading = heading.child(
                    div()
                        .flex_shrink_0()
                        .text_size(rpx(TEXT_MICRO))
                        .text_color(c::FG_DIM())
                        .child(super::super::codex_view::relative_message_time(
                            row.timestamp,
                        )),
                );
            }
            let status_key = format!("{key}-problem");
            list = list.child(
                self.control(SharedString::from(key.clone()), label, action, cx)
                    .debug_selector(move || key.clone())
                    .w_full()
                    .h_auto()
                    .py(rpx(SPACE_LG))
                    .px(rpx(SPACE_LG))
                    .flex_col()
                    .items_start()
                    .justify_start()
                    .gap(rpx(SPACE_XS))
                    .aria_selected(selected)
                    .when(selected, |b| b.bg(c::BG_HOVER()))
                    .child(heading)
                    .when_some(row.problem, |b, (kind, label)| {
                        b.child(
                            status::label(status_key, kind, label, ICON_SM, cx)
                                .text_size(rpx(TEXT_MICRO)),
                        )
                    })
                    .child(
                        div()
                            .w_full()
                            .whitespace_normal()
                            .line_clamp(2)
                            .text_ellipsis()
                            .text_size(rpx(TEXT_SMALL))
                            .text_color(c::FG_DIM())
                            .child(row.preview.clone()),
                    )
                    .when(matches!(row.target, BotTarget::Closed(_)), |b| {
                        b.child(
                            div()
                                .text_size(rpx(TEXT_MICRO))
                                .text_color(c::FG_DIM())
                                .child("Reopen conversation"),
                        )
                    })
                    .when(!row.project.is_empty(), |b| {
                        b.child(
                            div()
                                .flex()
                                .gap(rpx(SPACE_SM))
                                .items_center()
                                .text_size(rpx(TEXT_MICRO))
                                .text_color(c::FG_DIM())
                                .child(icon("folder", ICON_SM, c::FG_DIM()))
                                .child(row.project.clone()),
                        )
                    }),
            );
        }
        list.into_any_element()
    }
}
