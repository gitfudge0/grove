//! Local pane lifecycle. Drafts, inspectors and checkout actions retain their
//! existing owner when their page is out of view.
use super::*;

impl Sidebar {
    pub(in crate::views::sidebar) fn pane_session(&self, cx: &App) -> Option<SessionId> {
        if self.is_zen() || self.dashboard_open || self.mode == ViewMode::Grid {
            return None;
        }
        let Some(Selection::Session(id) | Selection::Home(id)) = self.selection else {
            return None;
        };
        self.runtime
            .read(cx)
            .registry
            .read(cx)
            .codex(id)
            .map(|_| id)
    }

    pub(super) fn active_pane_state(&mut self, cx: &App) -> Option<&mut pane::PaneState> {
        if self.dashboard_open {
            let state = &mut self.checkout_panel.home_pane;
            state.page = PanePage::Changes;
            return Some(state);
        }
        let id = self.pane_session(cx)?;
        Some(self.checkout_panel.pages.entry(id).or_default())
    }

    pub(in crate::views::sidebar) fn has_pane_layout(&self, cx: &App) -> bool {
        self.dashboard_open || self.pane_session(cx).is_some()
    }

    pub(in crate::views::sidebar) fn session_frame(&self, w: &Window, cx: &App) -> pane::Frame {
        pane::Frame::new(
            self.checkout_panel.pane_width,
            Self::logical_window_width(w) - self.rail_width(w, cx),
        )
        .with_header_inset(self.session_header_inset(w, cx))
    }

    pub(in crate::views::sidebar) fn reveal_conversation(&mut self, cx: &mut Context<Self>) {
        if self.checkout_panel.frame.is_some_and(|f| f.single) {
            self.checkout_panel.width_override = None;
            self.checkout_panel.panel_motion = None;
            cx.notify();
        }
    }

    pub(in crate::views::sidebar) fn select_session_page(
        &mut self,
        page: PanePage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.checkout_confirmation_open() || (self.dashboard_open && page != PanePage::Changes) {
            return;
        }
        let single = self.session_frame(window, cx).single;
        let entering = self.checkout_panel.frame.is_none() || self.current_tool().is_some();
        let Some(state) = self.active_pane_state(cx) else {
            return;
        };
        if single && entering {
            state.toggle_focus(cx).focus(window, cx);
        }
        state.page = page;
        state.hidden_tool = None;
        self.dismiss_agent_peek(window, cx);
        self.dismiss_script_peek(window, cx);
        self.branch_entry = None;
        self.branch_peek = None;
        self.branch_peek_task = None;
        self.checkout_panel.change_tools.dismiss();
        self.checkout_panel.popup = None;
        self.checkout_panel.popup_subscription = None;
        if single {
            self.checkout_panel.width_override = Some(Self::logical_window_width(window));
        } else {
            self.checkout_panel.hidden = false;
        }
        self.checkout_panel.panel_motion = None;
        self.checkout_panel.expanded = true;
        self.checkout_panel.side_chat_owner = None;
        self.files_active = false;
        self.remote_files = None;
        cx.notify();
    }

    pub(in crate::views::sidebar) fn pane_navigation(&self, cx: &App) -> pane::Navigation {
        if self.dashboard_open {
            return pane::Navigation {
                pages: pane::Pages::Home,
                files: if fleet::remote(cx) {
                    fleet::home_files(cx).is_ok()
                } else {
                    !self.checkout_targets(cx).is_empty()
                },
                chat: false,
            };
        }
        pane::Navigation {
            pages: pane::Pages::All,
            files: !self.checkout_targets(cx).is_empty(),
            chat: self.pane_session(cx).is_some_and(|id| {
                self.runtime
                    .read(cx)
                    .registry
                    .read(cx)
                    .codex(id)
                    .is_some_and(|session| !session.read(cx).is_deferred())
            }),
        }
    }

    fn current_tool(&self) -> Option<pane::Tool> {
        if self.files_active && self.files_owner == self.selection {
            Some(pane::Tool::Files)
        } else if self.checkout_panel.side_chat_owner.is_some() {
            Some(pane::Tool::SideChat)
        } else {
            None
        }
    }

    pub(in crate::views::sidebar) fn restore_session_pane(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(state) = self.active_pane_state(cx) else {
            return;
        };
        let page = state.page;
        let tool = state.hidden_tool;
        self.select_session_page(page, w, cx);
        if let Some(tool) = tool {
            self.pane_action(&pane::Action::Open(tool), w, cx);
        }
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn open_home_files_for_qa(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        assert!(self.dashboard_open);
        self.pane_action(&pane::Action::Open(pane::Tool::Files), w, cx);
    }

    fn pane_action(&mut self, action: &pane::Action, w: &mut Window, cx: &mut Context<Self>) {
        if !self.has_pane_layout(cx) || self.checkout_confirmation_open() {
            return;
        }
        match *action {
            pane::Action::Select(page) => self.select_session_page(page, w, cx),
            pane::Action::Open(tool) => {
                if self.current_tool() == Some(tool) || !self.pane_navigation(cx).allows(tool) {
                    return;
                }
                match tool {
                    pane::Tool::Files => self.toggle_files(w, cx),
                    pane::Tool::SideChat => self.toggle_side_chat(w, cx),
                }
                self.checkout_panel.panel_motion = None;
            }
            pane::Action::Resize(width) => {
                self.checkout_panel.pane_width = Some(width);
                cx.notify();
            }
            pane::Action::Back if self.current_tool().is_some() => {
                if let Some(page) = self.active_pane_state(cx).map(|state| state.page) {
                    self.select_session_page(page, w, cx);
                }
            }
            pane::Action::Hide | pane::Action::Back => {
                let tool = self.current_tool();
                if let Some(state) = self.active_pane_state(cx) {
                    state.hidden_tool = tool;
                }
                self.checkout_panel.side_chat_owner = None;
                self.files_active = false;
                self.remote_files = None;
                self.toggle_session_panel(w, cx);
                if let Some(state) = self.active_pane_state(cx) {
                    state.toggle_focus(cx).focus(w, cx);
                }
            }
        }
    }

    pub(super) fn session_overview(
        &mut self,
        id: SessionId,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tasks = self
            .codex_views
            .get(&id)
            .map(|view| view.update(cx, crate::views::codex_view::CodexView::session_tasks));
        let plan = self.render_checkout_plan(w, cx);
        let agents = self.render_checkout_agents(w, cx);
        let usage = self.render_context_panel(w, cx);
        pane::stack()
            .min_h_full()
            .children(tasks)
            .when_some(plan, |section, plan| {
                section.child(pane::rule()).child(plan)
            })
            .when_some(agents, |section, agents| {
                section
                    .child(pane::rule().debug_selector(|| "checkout-agents-divider".into()))
                    .child(div().py(rpx(SPACE_LG)).child(agents))
            })
            .child(div().flex_1())
            .when_some(usage, |section, usage| {
                section.child(pane::rule()).child(usage)
            })
            .into_any_element()
    }

    fn has_project_header(&self, cx: &App) -> bool {
        self.pane_session(cx)
            .and_then(|id| self.runtime.read(cx).registry.read(cx).meta(id))
            .is_some_and(|meta| !meta.project.is_empty())
    }

    pub(super) fn render_session_page(
        &mut self,
        state: &pane::PaneState,
        frame: pane::Frame,
        content: AnyElement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let panel = pane::Pane {
            has_project_header: self.has_project_header(cx),
            state: Some(state),
            nav: self.pane_navigation(cx),
            tool: None,
            footer: (state.page == PanePage::Changes)
                .then(|| self.render_contributions(window, cx)),
            frame,
        }
        .render(content, cx.listener(Self::pane_action), window, cx);
        if self.checkout_panel.remote_home {
            if let Some(reader) = self.render_changes_reader(window, cx) {
                return self.render_changes_frame(reader, panel, frame, window, cx);
            }
        }
        if frame.single {
            self.checkout_panel.toggle_available = false;
            return panel;
        }
        let body = self.render_content_body(window, cx);
        self.wide_panel_layout(body, panel, window, cx)
    }

    pub(in crate::views::sidebar) fn render_session_tool(
        &mut self,
        tool: pane::Tool,
        content: AnyElement,
        body: AnyElement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let frame = self.session_frame(window, cx);
        self.checkout_panel.frame = Some(frame);
        let state = if self.dashboard_open {
            Some(&self.checkout_panel.home_pane)
        } else {
            self.pane_session(cx)
                .and_then(|id| self.checkout_panel.pages.get(&id))
        };
        let panel = pane::Pane {
            has_project_header: self.has_project_header(cx),
            state,
            nav: self.pane_navigation(cx),
            tool: Some(tool),
            footer: None,
            frame,
        }
        .render(content, cx.listener(Self::pane_action), window, cx);
        if frame.single {
            self.checkout_panel.toggle_available = false;
            panel
        } else {
            self.wide_panel_layout(body, panel, window, cx)
        }
    }
}
