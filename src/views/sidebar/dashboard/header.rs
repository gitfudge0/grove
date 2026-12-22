//! Home shares the conversation header, but has no transcript or checklist.
use super::*;
use crate::views::{
    components,
    session_pane::{self as pane, header},
    shell::machines::fleet,
};

impl Sidebar {
    pub(in crate::views::sidebar) fn dashboard_header(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let width = Self::logical_window_width(window)
            - self.rail_width(window, cx)
            - self.checkout_panel.frame.map_or(0., |frame| frame.width);
        let tool = if self.files_active {
            Some(pane::Tool::Files)
        } else {
            self.checkout_panel.home_pane.hidden_tool
        };
        let info = header::Header {
            width,
            shown: self.checkout_panel.frame.is_some(),
            destination: self
                .pane_navigation(cx)
                .destination(pane::Page::Changes, tool),
            progress: None,
            unseen: false,
        };
        let Some(dashboard) = self.dashboard.as_ref() else {
            return div().into_any_element();
        };
        let (agent, computer, scope) = if fleet::remote(cx) {
            fleet::home_header(info.compact(), window, cx).unwrap_or_else(|| {
                (
                    dashboard.session.read(cx).state.saved.provider.agent(),
                    "Connecting…".into(),
                    None,
                )
            })
        } else {
            let provider = dashboard.session.read(cx).state.saved.provider;
            let scope = dashboard.tray.update(cx, |tray, cx| {
                tray.header_project(info.compact(), window, cx)
            });
            (provider.agent(), "This computer".to_owned(), scope)
        };
        let subtitle = fleet::home_pending_label(cx).map_or_else(
            || format!("{} · {computer}", super::super::content::agent_name(agent)),
            str::to_owned,
        );
        let title = div()
            .debug_selector(|| "dashboard-header-title".into())
            .min_w_0()
            .truncate()
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .child("New session")
            .into_any_element();
        let context = div()
            .id("dashboard-header-context")
            .role(gpui::Role::Status)
            .aria_label(subtitle.clone())
            .min_w_0()
            .truncate()
            .child(subtitle)
            .into_any_element();
        let identity = info.identity(
            icon(agent.icon_name(), header::PROVIDER_SIZE, c::FG()).flex_shrink_0(),
            title,
            Some(context),
            |_, _, _| {},
        );
        let restore = (!info.shown && self.checkout_panel.toggle_available).then(|| {
            info.restore(cx.listener(|this, _, w, cx| this.restore_session_pane(w, cx)))
                .track_focus(self.checkout_panel.home_pane.toggle_focus(cx))
        });
        div()
            .debug_selector(|| "dashboard-header".into())
            .w_full()
            .h(rpx(pane::HEADER_H))
            .flex_shrink_0()
            .flex()
            .items_center()
            .px(rpx(SPACE_3XL))
            .gap(rpx(SPACE_LG))
            .rounded_tl(rpx(RADIUS_PANEL))
            .border_b_1()
            .border_color(c::BORDER_SOFT())
            .when(self.shares_window_header, |d| {
                let toggle = CHROME_CONTROL_H + 2. * SIDEBAR_CONTENT_INSET;
                let left = (toggle - self.animated_sidebar_width(window, cx)).max(0.);
                d.mt(rpx(APPBAR_TOP_INSET))
                    .pl(rpx(SPACE_3XL + left))
                    .pr(rpx(
                        SPACE_3XL + crate::platform::window_chrome::trailing_inset(window)
                    ))
            })
            .child(identity)
            .when(self.shares_window_header, |d| {
                d.child(
                    crate::views::shell::Shell::window_drag_area("dashboard-window-drag")
                        .w(rpx(CHROME_CONTROL_H))
                        .h_full(),
                )
            })
            .children(scope)
            .children(restore)
            .into_any_element()
    }
}

impl DestinationTray {
    fn header_project(
        &self,
        compact: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let scoped = !self.scope.is_empty();
        let (name, mark) = if scoped {
            let n = self.scope.len();
            (
                format!("{n} worktree{}", if n == 1 { "" } else { "s" }),
                icon("across-worktrees", ICON_MD, c::FG_DIM()).into_any_element(),
            )
        } else if self.project == NO_PROJECT {
            (
                "No project".to_owned(),
                icon("home", ICON_MD, c::FG_DIM()).into_any_element(),
            )
        } else {
            let (_, name, root) = self.projects.iter().find(|p| p.0 == self.project)?;
            (
                name.clone(),
                components::project_symbol_for_path(root, ICON_MD, cx).into_any_element(),
            )
        };
        let tree = self
            .worktrees
            .iter()
            .find(|(path, _)| path == &self.path)
            .map(|(_, name)| name.clone());
        let show_tree = !scoped && self.project != NO_PROJECT;
        let tray = cx.weak_entity();
        Some(header::project_menu(
            ("dashboard-project", self.project),
            name.clone(),
            mark,
            compact,
            move |_, _| {
                let project = tray.clone();
                let mut rows =
                    vec![
                        components::project_menu_action(format!("Project   {name}"), "folder")
                            .on_click(move |_, w, cx| {
                                let _ = project.update(cx, |tray, cx| tray.open(true, w, cx));
                            }),
                    ];
                if show_tree {
                    let checkout = tray.clone();
                    let branch = tree.as_deref().unwrap_or("Select worktree");
                    rows.push(
                        components::project_menu_action(
                            format!("Checkout   {branch}"),
                            "git-branch",
                        )
                        .on_click(move |_, w, cx| {
                            let _ = checkout.update(cx, |tray, cx| tray.open(false, w, cx));
                        }),
                    );
                }
                rows
            },
            w,
            cx,
        ))
    }
}
