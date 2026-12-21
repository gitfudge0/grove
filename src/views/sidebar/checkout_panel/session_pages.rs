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

    pub(in crate::views::sidebar) fn session_frame(&self, w: &Window, cx: &App) -> pane::Frame {
        pane::Frame::new(
            self.checkout_panel.pane_width,
            Self::logical_window_width(w) - self.rail_width(w, cx),
        )
    }

    pub(in crate::views::sidebar) fn finish_task_jump(&mut self, cx: &mut Context<Self>) {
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
        let Some(id) = self.pane_session(cx) else {
            return;
        };
        if self.checkout_confirmation_open() {
            return;
        }
        self.dismiss_agent_peek(window, cx);
        self.dismiss_script_peek(window, cx);
        self.branch_entry = None;
        self.branch_peek = None;
        self.branch_peek_task = None;
        self.checkout_panel.change_tools.dismiss();
        self.checkout_panel.popup = None;
        self.checkout_panel.popup_subscription = None;
        self.checkout_panel.pages.entry(id).or_default().page = page;
        if self.session_frame(window, cx).single {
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

    fn pane_action(&mut self, action: &pane::Action, w: &mut Window, cx: &mut Context<Self>) {
        match *action {
            pane::Action::Select(page) => self.select_session_page(page, w, cx),
            pane::Action::Resize(width) => {
                self.checkout_panel.pane_width = Some(width);
                cx.notify();
            }
            pane::Action::Back => {
                let focus = if self.files_active {
                    self.toggle_files(w, cx);
                    self.files_toggle_focus.as_ref()
                } else if self.checkout_panel.side_chat_owner.is_some() {
                    self.toggle_side_chat(w, cx);
                    self.checkout_panel.side_chat_focus.as_ref()
                } else {
                    self.toggle_session_panel(w, cx);
                    self.checkout_panel.toggle_focus.as_ref()
                };
                if let Some(focus) = focus {
                    focus.focus(w, cx);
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

    pub(super) fn render_session_page(
        &mut self,
        state: &pane::PaneState,
        frame: pane::Frame,
        content: AnyElement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let panel = pane::render(
            state,
            pane::Pages::All,
            frame,
            content,
            cx.listener(Self::pane_action),
            window,
            cx,
        );
        if frame.single {
            self.checkout_panel.toggle_available = false;
            return panel;
        }
        let body = self.render_content_body(window, cx);
        self.wide_panel_layout(body, panel, window, cx)
    }

    pub(in crate::views::sidebar) fn render_session_tool(
        &mut self,
        title: &'static str,
        content: AnyElement,
        body: AnyElement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let frame = self.session_frame(window, cx);
        self.checkout_panel.frame = Some(frame);
        let panel = pane::tool(
            title,
            frame,
            content,
            cx.listener(Self::pane_action),
            window,
            cx,
        );
        if frame.single {
            self.checkout_panel.toggle_available = false;
            panel
        } else {
            self.wide_panel_layout(body, panel, window, cx)
        }
    }
}
