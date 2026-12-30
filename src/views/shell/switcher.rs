//! Workspace preview, session selection and activation.
mod results;
mod view;

use super::{machines::fleet, ActivityState, Agent, Shell, SwitchTarget};
use gpui::{App, Context, Focusable, Window};
pub(super) use results::Filter;
use results::{Section, SwitcherRow};

pub(super) struct PreviousSearch {
    query: String,
    scope: Option<u64>,
    filter: Filter,
    menu: Option<Box<PreviousSearch>>,
    selection: Option<SwitchTarget>,
}

fn workspaces(cx: &App) -> &grove_core::storage::Workspaces {
    &cx.global::<crate::settings::SettingsState>()
        .store
        .workspaces
}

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
        self.switcher_preview_workspace
            .unwrap_or(workspaces(cx).active)
    }

    pub(super) fn reset_switcher_selection(&mut self, cx: &mut Context<Self>) {
        self.switcher_selection = self
            .switcher_results(cx)
            .rows
            .first()
            .map(|row| row.target.clone());
        self.switcher_scroll.set_offset(gpui::Point::default());
        self.switcher_error = None;
        cx.notify();
    }

    fn update_search(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.switcher_query = text;
        let placeholder = if self.switcher_menu.is_some() {
            "Find a workspace".to_owned()
        } else if let Some(id) = self.switcher_preview_workspace {
            format!("Search in {}", workspaces(cx).name(id))
        } else {
            "Search workspaces and sessions".to_owned()
        };
        self.switcher_input.update(cx, |input, cx| {
            if input.value().as_str() != self.switcher_query.as_str() {
                input.set_value(self.switcher_query.clone(), window, cx);
            }
            input.set_placeholder(placeholder, window, cx);
            input.focus(window, cx);
        });
        self.reset_switcher_selection(cx);
    }

    fn take_search(&mut self) -> PreviousSearch {
        PreviousSearch {
            query: std::mem::take(&mut self.switcher_query),
            scope: self.switcher_preview_workspace,
            filter: self.switcher_filter,
            selection: self.switcher_selection.take(),
            menu: self.switcher_menu.take().map(Box::new),
        }
    }

    fn restore_search(&mut self, previous: PreviousSearch, w: &mut Window, cx: &mut Context<Self>) {
        self.switcher_menu = previous.menu.map(|menu| *menu);
        self.switcher_preview_workspace = previous.scope;
        self.update_search(previous.query, w, cx);
        // A deliberately changed filter can exclude the old result. Use the
        // first filtered result, except that workspace rows are unfiltered.
        if previous.filter != self.switcher_filter && self.switcher_menu.is_none() {
            return;
        }
        if let Some(selection) = previous.selection {
            // Never translate an old index into a new destination after a refresh.
            self.switcher_selection = Some(selection);
            if let Some(i) = self.selected_index(&self.switcher_results(cx).rows) {
                self.switcher_scroll.scroll_to_item(i);
            }
        }
    }

    pub(super) fn set_switcher_query(&mut self, query: String) {
        if !query.starts_with('@') {
            self.switcher_menu = None;
        } else if self.switcher_menu.is_none() {
            self.switcher_menu = Some(self.take_search());
        }
        self.switcher_query = query;
    }

    fn toggle_workspaces(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(previous) = self.switcher_menu.take() {
            self.restore_search(previous, window, cx);
        } else {
            self.switcher_menu = Some(self.take_search());
            self.update_search("@".into(), window, cx);
        }
    }

    fn clear_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.switcher_query == "@" {
            self.toggle_workspaces(w, cx);
        } else {
            let text = if self.switcher_menu.is_some() {
                "@"
            } else {
                ""
            };
            self.update_search(text.into(), w, cx);
        }
    }

    fn preview(&mut self, workspace: Option<u64>, window: &mut Window, cx: &mut Context<Self>) {
        // Opening a result drills into its sessions. Cycling through workspaces
        // instead replaces the scope in place without adding a history entry.
        let query = if workspace.is_some() && !self.switcher_query.is_empty() {
            let previous = self.take_search();
            self.switcher_history.push(previous);
            String::new()
        } else {
            self.switcher_history.clear();
            std::mem::take(&mut self.switcher_query)
        };
        self.switcher_preview_workspace = workspace;
        self.update_search(query, window, cx);
    }

    fn escape_label(&self) -> &'static str {
        if !self.switcher_query.is_empty() && self.switcher_query != "@" {
            "Clear"
        } else if self.switcher_menu.is_some() || !self.switcher_history.is_empty() {
            "Back"
        } else if self.switcher_preview_workspace.is_some() {
            "All workspaces"
        } else if self.switcher_filter != Filter::All {
            "Show all"
        } else {
            "Close"
        }
    }

    fn step_filter(&mut self, right: bool, w: &mut Window, cx: &mut Context<Self>) {
        let filter = match (self.switcher_filter, right) {
            (Filter::All, true) | (Filter::Unread, false) => Filter::Needs,
            (Filter::Needs, true) | (Filter::All, false) => Filter::Unread,
            (Filter::Unread, true) | (Filter::Needs, false) => Filter::All,
        };
        self.filter_sessions(filter, w, cx);
    }

    fn filter_sessions(&mut self, filter: Filter, w: &mut Window, cx: &mut Context<Self>) {
        self.switcher_filter = filter;
        self.switcher_input
            .update(cx, |input, cx| input.focus(w, cx));
        self.reset_switcher_selection(cx);
    }

    fn can_clear_scope(&self) -> bool {
        self.switcher_query.is_empty()
            && self.switcher_menu.is_none()
            && self.switcher_preview_workspace.is_some()
    }

    fn step_workspace(&mut self, right: bool, window: &mut Window, cx: &mut Context<Self>) {
        let items = &workspaces(cx).rows;
        let current = self.switcher_preview_workspace;
        let index = items
            .iter()
            .position(|w| Some(w.id) == current)
            .map_or(0, |i| i + 1);
        // The first position is always All workspaces, including on narrow windows.
        let next = (index + if right { 1 } else { items.len() }) % (items.len() + 1);
        self.preview(next.checked_sub(1).map(|i| items[i].id), window, cx);
    }

    fn step_result(
        &mut self,
        down: bool,
        rows: &[SwitcherRow],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.switcher_input
            .update(cx, |input, cx| input.focus(window, cx));
        if rows.is_empty() {
            return;
        }
        let count = rows.len();
        let i = match (self.selected_index(rows), down) {
            (Some(i), true) => (i + 1) % count,
            (Some(i), false) => (i + count - 1) % count,
            (None, true) => 0,
            (None, false) => count - 1,
        };
        self.switcher_error = None;
        self.switcher_selection = Some(rows[i].target.clone());
        self.switcher_scroll.scroll_to_item(i);
        cx.notify();
    }

    pub(super) fn selected_index(&self, rows: &[SwitcherRow]) -> Option<usize> {
        let target = self.switcher_selection.as_ref()?;
        rows.iter().position(|r| r.target == *target)
    }

    pub(super) fn open_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sidebar
            .update(cx, super::super::sidebar::Sidebar::dismiss_project_context);
        if self.shortcut_blocked_in(window, cx) {
            return;
        }
        self.switcher_return_focus = window.focused(cx);
        self.switcher_open = true;
        self.switcher_history.clear();
        self.switcher_preview_workspace = None;
        self.switcher_filter = Filter::All;
        self.switcher_menu = None;
        self.update_search(String::new(), window, cx);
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
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let active = workspaces(cx).active;
        let mut destination = None;
        let (workspace, available) = match &target {
            SwitchTarget::Remote(remote) => {
                if remote.open(window, cx) {
                    self.close_switcher(window, cx);
                } else {
                    self.switcher_error = Some(
                        "Couldn’t open this remote session. Check the connection and try again."
                            .into(),
                    );
                    cx.notify();
                }
                return;
            }
            SwitchTarget::Workspace(id) => (*id, true),
            SwitchTarget::Session { workspace, id } => (
                *workspace,
                self.sidebar
                    .read(cx)
                    .switcher_session_targets(Some(*workspace), cx)
                    .iter()
                    .any(|(_, visible, _)| visible == id),
            ),
            SwitchTarget::LocalServer {
                workspace,
                generation,
                session,
            } => {
                destination = fleet::local_sessions(Some(*workspace), cx)
                    .into_iter()
                    .find(|(row, _)| {
                        row.target.generation == *generation && row.target.session == *session
                    })
                    .map(|(row, _)| row);
                (*workspace, destination.is_some())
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
            SwitchTarget::Session { id, .. } => sidebar.select_session_id(id, window, cx),
            _ if workspace != active => sidebar.focus_grid_workspace_after_switch(window, cx),
            _ => {}
        });
        if let Some(destination) = destination {
            destination.open(window, cx);
        }
    }

    fn new_session_from_switcher(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let workspace = self.preview_workspace(cx);
        self.open_switcher_target(SwitchTarget::Workspace(workspace), window, cx);
        if !self.switcher_open {
            self.open_new_session(window, cx);
        }
    }

    fn choose(&mut self, target: SwitchTarget, window: &mut Window, cx: &mut Context<Self>) {
        match target {
            SwitchTarget::Workspace(id) => self.preview(Some(id), window, cx),
            _ => self.open_switcher_target(target, window, cx),
        }
    }

    pub(super) fn switcher_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = &event.keystroke;
        let modified = key.modifiers.alt
            || key.modifiers.platform
            || key.modifiers.control
            || key.modifiers.shift;
        match key.key.as_str() {
            "1" | "2" | "3" if key.modifiers.alt && self.switcher_menu.is_none() => {
                let filter = match key.key.as_str() {
                    "2" => Filter::Needs,
                    "3" => Filter::Unread,
                    _ => Filter::All,
                };
                self.filter_sessions(filter, window, cx);
            }
            "escape" if event.is_held => {}
            "escape" if !self.switcher_query.is_empty() => self.clear_search(window, cx),
            "escape" => {
                if let Some(previous) = self.switcher_history.pop() {
                    self.restore_search(previous, window, cx);
                } else if self.switcher_preview_workspace.is_some() {
                    self.preview(None, window, cx);
                } else if self.switcher_filter != Filter::All {
                    self.filter_sessions(Filter::All, window, cx);
                } else {
                    self.close_switcher(window, cx);
                }
            }
            "backspace" if !modified && !event.is_held && self.can_clear_scope() => {
                self.preview(None, window, cx);
            }
            "left" | "right"
                if self.switcher_query.is_empty()
                    && !key.modifiers.alt
                    && !key.modifiers.control
                    && !key.modifiers.platform =>
            {
                if key.modifiers.shift {
                    self.step_filter(key.key == "right", window, cx);
                } else {
                    self.step_workspace(key.key == "right", window, cx);
                }
            }
            "up" | "down" if !modified => {
                let results = self.switcher_results(cx);
                self.step_result(key.key == "down", &results.rows, window, cx);
            }
            "tab" if self.switcher_new_session_focus.is_focused(window) => {
                self.switcher_input
                    .update(cx, |input, cx| input.focus(window, cx));
            }
            "tab" => {
                if let Some(SwitchTarget::Workspace(id)) = self.switcher_selection {
                    self.preview(Some(id), window, cx);
                } else if self.switcher_menu.is_none() && !self.switcher_results(cx).empty_workspace
                {
                    self.toggle_workspaces(window, cx);
                }
                if self.switcher_results(cx).empty_workspace {
                    self.switcher_new_session_focus.focus(window, cx);
                }
            }
            "enter" if event.is_held => {}
            "enter" if key.modifiers.platform || key.modifiers.control => {
                if let Some(id) = self
                    .switcher_selection
                    .as_ref()
                    .and_then(SwitchTarget::workspace)
                    .or(self.switcher_preview_workspace)
                {
                    self.open_switcher_target(SwitchTarget::Workspace(id), window, cx);
                }
            }
            "enter" => {
                let results = self.switcher_results(cx);
                if let Some(i) = self.selected_index(&results.rows) {
                    let row = &results.rows[i];
                    self.choose(row.target.clone(), window, cx);
                } else if results.empty_workspace && self.switcher_selection.is_none() {
                    self.new_session_from_switcher(window, cx);
                } else if self.switcher_selection.is_some() {
                    self.switcher_error =
                        Some("Selection changed. Use ↑ or ↓ to choose a session.".into());
                    cx.notify();
                }
            }
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }
}
