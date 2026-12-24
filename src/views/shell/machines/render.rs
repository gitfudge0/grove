use super::*;
use crate::views::{
    components::settings_control,
    session_pane::{self as pane, Page as PanePage},
    status::{self, StatusKind},
};
use gpui::Div;
const CHECKOUT_WIDTH: f32 = 280.;

impl Machines {
    // Fitting is temporary. A manual reopen lasts until the available width changes.
    pub(crate) fn set_session_width(&mut self, width: f32) {
        if self.session_width != Some(width) {
            self.session_width = Some(width);
            self.checkout_width_override = false;
        }
    }

    pub(super) fn narrow_conversation(&self) -> bool {
        self.session_width
            .is_some_and(|width| width < pane::SPLIT_MIN)
            && (self.active_conversation().is_some()
                || self.active_launch().is_some()
                || self.loading_conversation())
    }

    pub(crate) fn has_right_pane(&self) -> bool {
        self.checkout_visible() || self.files_open || self.side_chat_open
    }

    pub(crate) fn checkout_visible(&self) -> bool {
        !self.files_open
            && !self.side_chat_open
            && if self.narrow_conversation() {
                self.checkout_width_override
            } else {
                self.checkout_open
            }
    }

    fn pane_pages(&self) -> pane::Pages {
        match self.access {
            Access::Development => pane::Pages::All,
            Access::Agents => pane::Pages::Agents,
            Access::View => pane::Pages::View,
        }
    }

    pub(super) fn pane_page(&self) -> PanePage {
        self.pane_pages().allowed(
            self.active_conversation()
                .map_or(PanePage::Session, |c| c.pane.page),
        )
    }

    pub(super) fn pane_navigation(&self) -> pane::Navigation {
        pane::Navigation {
            pages: self.pane_pages(),
            files: self.access == Access::Development && !self.target.project.is_empty(),
            chat: self.access >= Access::Agents && self.state.side_chat.is_some(),
        }
    }

    pub(super) fn current_tool(&self) -> Option<pane::Tool> {
        if self.files_open {
            Some(pane::Tool::Files)
        } else if self.side_chat_open {
            Some(pane::Tool::SideChat)
        } else {
            None
        }
    }

    pub(super) fn restore_session_pane(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(active) = self.active_conversation() else {
            return;
        };
        let tool = active.pane.hidden_tool;
        self.pane_action(&pane::Action::Select(self.pane_page()), w, cx);
        if let Some(tool) = tool {
            self.pane_action(&pane::Action::Open(tool), w, cx);
        }
    }

    pub(super) fn pane_action(
        &mut self,
        action: &pane::Action,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match *action {
            pane::Action::Resize(width) => self.pane_width = Some(width),
            pane::Action::Open(tool) => {
                if self.active_conversation().is_none()
                    || self.current_tool() == Some(tool)
                    || !self.pane_navigation().allows(tool)
                {
                    return;
                }
                let command = match tool {
                    pane::Tool::Files => Ui::Files,
                    pane::Tool::SideChat => Ui::SideChat,
                };
                if let Err(error) = self.action(command, w, cx) {
                    self.conversation_error(error.to_string(), cx);
                }
            }
            pane::Action::Back if self.files_open || self.side_chat_open => {
                self.files_open = false;
                self.remote_files = None;
                self.side_chat_open = false;
                if let Some(active) = self.active_conversation() {
                    active.pane.toggle_focus(cx).focus(w, cx);
                } else {
                    self.focus.focus(w, cx);
                }
            }
            pane::Action::Hide | pane::Action::Back => {
                let tool = self.current_tool();
                if let Some(conversation) = self
                    .conversations
                    .get_mut(&(self.target.generation.clone(), self.target.session))
                {
                    conversation.pane.hidden_tool = tool;
                    conversation.pane.toggle_focus(cx).focus(w, cx);
                } else {
                    self.focus.focus(w, cx);
                }
                self.files_open = false;
                self.remote_files = None;
                self.side_chat_open = false;
                if !self.narrow_conversation() {
                    self.checkout_open = false;
                }
                self.checkout_width_override = false;
                self.sync_artifacts();
            }
            pane::Action::Select(page) => {
                if self.pane_pages().allowed(page) != page || self.active_conversation().is_none() {
                    return;
                }
                let entering = self.narrow_conversation() && !self.checkout_visible();
                if let Some(conversation) = self
                    .conversations
                    .get_mut(&(self.target.generation.clone(), self.target.session))
                {
                    conversation.pane.page = page;
                    conversation.pane.hidden_tool = None;
                    if entering {
                        conversation.pane.toggle_focus(cx).focus(w, cx);
                    }
                }
                if !self.checkout_visible() {
                    if let Err(error) = self.action(Ui::Checkout, w, cx) {
                        self.conversation_error(error.to_string(), cx);
                    }
                }
            }
        }
        cx.notify();
    }
}

fn access_name(access: Access) -> &'static str {
    match access {
        Access::View => "View only",
        Access::Agents => "Agents",
        Access::Development => "Full access",
    }
}
fn route_name(route: &str) -> &'static str {
    if route == local::ROUTE {
        "Local server"
    } else if route.starts_with("relay:") {
        "Internet"
    } else if route.starts_with("ssh:") {
        "SSH"
    } else if route
        .parse::<std::net::SocketAddrV4>()
        .is_ok_and(|a| a.ip().is_private())
    {
        "Local network"
    } else {
        "Direct"
    }
}

fn row() -> Div {
    form_actions()
}
pub(super) fn note(text: impl Into<String>) -> Div {
    div()
        .text_size(rpx(TEXT_BODY))
        .text_color(c::FG_DIM())
        .child(text.into())
}
pub(super) fn heading(text: impl Into<String>) -> Div {
    div()
        .text_size(rpx(TEXT_TITLE))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}
pub(super) fn panel() -> Div {
    div()
        .flex()
        .flex_col()
        .gap(rpx(SPACE_LG))
        .p(rpx(SPACE_3XL))
        .rounded(rpx(RADIUS_PANEL))
        .bg(c::BG_RAIL())
}
pub(super) fn checkout_body() -> Div {
    div()
        .flex()
        .flex_col()
        .min_w_0()
        .gap(rpx(SPACE_SM))
        .px(rpx(SPACE_2XL))
}
fn access_choices(selected: Access, cx: &Context<Machines>) -> Div {
    let mut choices = row();
    for access in [Access::View, Access::Agents, Access::Development] {
        let label = access_name(access);
        choices = choices.child(
            settings_control(
                gpui::SharedString::from(format!("grant-{access:?}")),
                label,
                selected == access,
                true,
            )
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.invite_access = access;
                cx.notify();
            })),
        );
    }
    div()
        .flex()
        .flex_col()
        .gap(rpx(SPACE_SM))
        .child(choices)
        .child(note(match selected {
            Access::View => "Read shared sessions and published artifacts.",
            Access::Agents => "Read published artifacts and control agents that can edit files and run commands.",
            Access::Development => {
                "Open published artifacts and linked files, edit files, run commands and use Git and terminals."
            }
        }))
}

mod checkout;
mod devices;
pub(super) mod digits;
pub(super) mod pairing_ui;
mod sections;
use pairing_ui::{caption, center, footer, guide, stack, summary};

const CONNECTION_ACTION_H: f32 = 32.;
const CONNECTION_TOOL_H: f32 = 28.;
const CONNECTION_WIDTH: f32 = 488.;
const CONNECTION_INSET: f32 = 28.;

impl Render for Machines {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A reconnect can revoke a tool while it is open. Do this before
        // checkout_visible so the remaining page and its header stay reachable.
        if self.side_chat_open && !self.pane_navigation().allows(pane::Tool::SideChat) {
            self.side_chat_open = false;
        }
        if !self.files_open {
            self.remote_files = None;
        } else if let Some(files) = &self.remote_files {
            if !fleet::FilesSource::session(self, cx.entity_id()).is_some_and(|s| files.matches(&s))
            {
                self.remote_files = None;
                self.files_open = false;
            }
        }
        let explorer = self
            .remote_files
            .as_ref()
            .map(|files| files.explorer(w, cx));
        let viewer = self
            .remote_files
            .as_ref()
            .map(|files| files.browser.clone())
            .filter(|v| v.read(cx).visible);
        let checkout_open = self.checkout_visible();
        let pane_page = self.pane_page();
        let pane_state = self.active_conversation().map(|active| active.pane.clone());
        let frame = pane::Frame::new(
            self.pane_width,
            self.session_width.unwrap_or_else(|| {
                f32::from(w.viewport_size().width)
                    / (f32::from(w.rem_size()) / crate::zoom::REM_BASE)
            }),
        )
        .with_header_inset(self.session_header_inset);
        let tabs = checkout_open
            && pane_state.is_some()
            && self.confirm.is_none()
            && !self.loading_conversation();
        let show_changes = tabs && pane_page == PanePage::Changes;
        let show_session = tabs && pane_page == PanePage::Session;
        let outputs = pane_state.as_ref().and_then(|state| {
            self.render_session_artifacts(
                &state.outputs,
                tabs && pane_page == PanePage::Artifacts,
                w,
                cx,
            )
        });
        let shared_rows = if self.managed
            && self.state.history_support
            && self.online
            && self.access == Access::Development
            && !self.files_open
            && (self.target.session == 0 || show_changes || (checkout_open && pane_state.is_none()))
            && self.confirm.is_none()
        {
            let panel = cx.entity();
            self.checkout_sidebar.as_ref().and_then(|sidebar| {
                sidebar
                    .update(cx, |sidebar, cx| sidebar.connected_rows(&panel, w, cx))
                    .ok()
                    .flatten()
            })
        } else {
            None
        };
        let agents = if show_session
            && self.state.artifact_support
            && self.state.parity
            && self.access >= Access::Agents
            && !self.files_open
            && self.confirm.is_none()
            && self.active_launch().is_none()
        {
            self.child_activity(w, cx)
        } else {
            None
        };
        if agents.is_none() {
            self.agent_panel = agent_panel::AgentPanel::default();
        }
        let session = self.managed && (self.target.session != 0 || self.active_launch().is_some());
        let conversation = self.displayed_conversation(cx);
        let loading = self.loading_conversation();
        let native = conversation.is_some() || loading;
        let session_details = show_session && self.state.parity && self.access >= Access::Agents;

        let overview = if show_session {
            self.active_conversation().map(|active| {
                let tasks = active
                    .view
                    .update(cx, crate::views::codex_view::CodexView::session_tasks);
                let plan = self.render_session_plan(w, cx);
                pane::stack()
                    .min_h_full()
                    .child(tasks)
                    .children(plan)
                    .children(agents)
                    .child(div().flex_1())
                    .when(session_details, |d| d.child(self.session_details(w, cx)))
                    .into_any_element()
            })
        } else {
            None
        };
        let button = |glyph: &'static str, label: String, action: Ui, primary: bool| {
            let identity = match &action {
                Ui::Change(k, a) => format!("change-{k}-{a:?}"),
                Ui::Nearby(k, _) => format!("nearby-{k}"),
                Ui::Select(t) => format!("select:{}:{}", t.session, t.checkout),
                Ui::Open(key) | Ui::Forget(key) | Ui::Route(key) | Ui::Revoke(key) => {
                    format!("{glyph}:{key}")
                }
                Ui::SnippetDestination(path) => format!("snippet:{path}"),
                Ui::Call(Op::Script(id)) => format!("script:{id}"),
                Ui::Call(Op::Repository(repo)) => format!("repo:{repo:?}"),
                _ => format!("{glyph}:{label}"),
            };
            let id = gpui::SharedString::from(format!("machine-{identity}"));
            let control = if self.key.is_empty()
                && matches!(
                    action,
                    Ui::Back | Ui::Window | Ui::Alternatives | Ui::Scan | Ui::Disable
                ) {
                crate::views::components::dense_action_with_colors(
                    id,
                    label,
                    gpui::transparent_black(),
                    c::FG_DIM(),
                    c::BG_HOVER(),
                    w,
                    cx,
                )
                .h(rpx(CONNECTION_TOOL_H))
                .px_0()
            } else {
                form_action(id, label, primary, w, cx).when(self.key.is_empty(), |b| {
                    b.h(rpx(CONNECTION_ACTION_H))
                        .px(rpx(SPACE_2XL))
                        .text_size(rpx(TEXT_BODY))
                })
            };
            control
                .icon(gpui_component::Icon::default().path(format!("icons/{glyph}.svg")))
                .on_click(cx.listener(move |this, _, w, cx| {
                    if let Err(e) = this.action(action.clone(), w, cx) {
                        if matches!(action, Ui::FindCode) {
                            this.code_error = Some(e.to_string());
                        } else if matches!(action, Ui::Pair) {
                            this.invite_error = Some(e.to_string());
                        } else {
                            this.status = e.to_string();
                        }
                    }
                    cx.notify();
                }))
        };
        macro_rules! b {
            ($glyph:literal,$text:expr,$action:expr) => {
                button($glyph, ($text).to_string(), $action, false)
            };
        }
        let local = self.key.is_empty();
        let show_checkout = explorer.is_none()
            && !local
            && self.access == Access::Development
            && (!session || checkout_open || self.files_open);
        let viewing = show_checkout
            && (self.result.is_some() || self.awaiting_checkout)
            && self.confirm.is_none()
            && self.online;
        let side_chat = native
            && !loading
            && self.side_chat_open
            && self.access >= Access::Agents
            && self.state.side_chat.is_some();
        let mut composer = crate::views::components::composer_surface()
            .max_w(rpx(crate::views::codex_view::CHAT_MAX_W))
            .mx_auto();
        let tools = show_checkout && !self.target.project.is_empty();
        let legacy_checkout = tools && !native;
        let legacy_files = tools && native && self.files_open;
        let stack_checkout = legacy_checkout
            && (self.narrow_conversation()
                || w.viewport_size().width < rpx(MODAL_W_XL).to_pixels(w.rem_size()));
        let mut checkout = if legacy_checkout {
            crate::views::components::project_field_well(false, false)
                .h_auto()
                .justify_start()
                .w_full()
                .px_0()
                .py(rpx(SPACE_SM))
        } else {
            pane::stack().py(rpx(SPACE_LG))
        };
        if tools && (show_changes || legacy_checkout || legacy_files) {
            checkout = checkout.child(self.checkout_sections(shared_rows, w, cx));
        } else if show_changes {
            checkout = checkout.child(pane::artifacts::empty(
                "git-branch",
                "No checkout",
                "This session has no project attached.",
            ));
        }
        let host = &self.service.read(cx).host;
        let mut page = div()
            .w_full()
            .max_w(rpx(MODAL_W_LG * 1.5))
            .mx_auto()
            .p(rpx(SPACE_3XL))
            .flex()
            .flex_col()
            .gap(rpx(SPACE_2XL));
        if local {
            let service = self.service.read(cx);
            page = page
                .max_w(rpx(CONNECTION_WIDTH))
                .px(rpx(CONNECTION_INSET))
                .py(rpx(CONTROL_H))
                .line_height(rpx(SPACE_20));
            if self.page == Page::Hub {
                if self.renaming.is_some() {
                    page = page.child(
                        panel()
                            .child(heading("Rename computer"))
                            .child(form_field(
                                "computer-alias",
                                "Local name",
                                &self.alias,
                                None,
                                w,
                                cx,
                            ))
                            .child(note("Leave blank to use the original computer name."))
                            .child(
                                row()
                                    .child(b!("close", "Cancel", Ui::Page(Page::Hub)))
                                    .child(button("check", "Save".into(), Ui::SaveName, true)),
                            ),
                    );
                } else {
                    page = page.child(devices::hub(self, w, cx));
                }
            }
            if self.page == Page::Connect {
                if self.finding {
                    page = page.child(
                        pairing_ui::waiting(self.cancel_pairing.is_some(), cx)
                            .child(center().child(b!("close", "Cancel", Ui::Page(Page::Connect)))),
                    );
                } else if let Some(number) = &self.number {
                    page = page.child(panel()
                        .child(heading("Do the numbers match?"))
                        .child(heading(number.clone()))
                        .child(note("Allow access on the other computer only if you see this same number. Requests expire after 90 seconds."))
                        .child(row().child(b!("close","Cancel",Ui::Page(Page::Hub)))));
                } else if !self.alternatives {
                    let detail = if relay::configured() {
                        "Grove tries the local network first, then the encrypted relay."
                    } else {
                        "Use a shared local or private network."
                    };
                    let instructions = "On your other computer, choose Share this computer, then Show pairing code.";
                    let methods = b!("chev-right", "Invitation, nearby or SSH", Ui::Alternatives);
                    page = page.child(
                        stack()
                            .child(guide(false, "Enter pairing code", instructions))
                            .child(digits::input(self, w, cx))
                            .when(self.code_error.is_none(), |d| {
                                d.child(center().child(caption("wifi", detail)))
                            })
                            .child(center().child(button(
                                "wifi",
                                "Find computer".into(),
                                Ui::FindCode,
                                true,
                            )))
                            .child(
                                footer().child(
                                    div()
                                        .debug_selector(|| "computer-alternatives".into())
                                        .child(methods),
                                ),
                            ),
                    );
                } else {
                    page = page.child(
                        stack()
                            .child(summary("connect", "Other ways to connect", computer_name()))
                            .child(form_field(
                                "pair-link",
                                "Invitation",
                                &self.invitation,
                                self.invite_error.as_deref(),
                                w,
                                cx,
                            ))
                            .child(row().child(button(
                                "connect",
                                "Connect".into(),
                                Ui::Pair,
                                true,
                            ))),
                    );
                    let mut nearby = footer().flex_col().items_start().child(
                        row()
                            .child(heading("Nearby computers"))
                            .child(div().flex_1())
                            .child(b!("refresh", "Search again", Ui::Scan)),
                    );
                    if self.found.is_empty() {
                        let hint = "On the other computer, open Other ways to share and choose Show nearby.";
                        nearby = nearby.child(note(hint).w_full());
                    }
                    if !self.status.is_empty() {
                        nearby = nearby.child(note(self.status.clone()).w_full());
                    }
                    let mut routes = pairing_ui::group();
                    for (n, computer) in self.found.iter().enumerate() {
                        routes = routes.child(devices::destination(
                            "laptop",
                            &computer.name,
                            computer.primary(),
                            Ui::Nearby(computer.key.clone(), computer.primary().to_owned()),
                            n == 0,
                            cx,
                        ));
                    }
                    routes = routes.child(devices::destination(
                        "link",
                        "Address or SSH",
                        "Enter a private address or SSH alias.",
                        Ui::Page(Page::Manual),
                        self.found.is_empty(),
                        cx,
                    ));
                    page = page.child(nearby).child(routes).child(row().child(b!(
                        "chev-left",
                        "Back to pairing code",
                        Ui::Alternatives
                    )));
                }
            }
            if self.page == Page::Manual {
                let instructions="Enter a private address or SSH alias. Paste a legacy invitation to pair, or save a new address for a trusted computer below.";
                let add = panel()
                    .child(heading("Advanced · Address or SSH"))
                    .child(note(instructions))
                    .child(form_field(
                        "machine-address",
                        "Address",
                        &self.address,
                        None,
                        w,
                        cx,
                    ))
                    .child(form_field(
                        "machine-invite",
                        "Invitation",
                        &self.invitation,
                        self.invite_error.as_deref(),
                        w,
                        cx,
                    ))
                    .child(row().child(button("plus", "Connect".into(), Ui::Pair, true)));
                page = page.child(add);
                for key in host.book.hosts.keys() {
                    page = page.child(row().child(b!(
                        "link",
                        format!("Save address for {}", host.book.label(key).unwrap_or(key)),
                        Ui::Route(key.clone())
                    )));
                }
            }
            if self.page == Page::Share {
                let ws = &cx
                    .global::<crate::settings::SettingsState>()
                    .store
                    .workspaces;
                let enabled = host.listener.is_some() || service.server.enabled;
                let ssh = enabled && !service.direct;
                let scope = if ssh {
                    "SSH only"
                } else if relay::configured() {
                    "Local and private networks, encrypted internet relay"
                } else {
                    "Local and private networks"
                };
                let mut sharing = stack();
                let mut trailing_controls = None;
                let native = service.pending_request().map(|r| local::Pending {
                    name: r.name.clone(),
                    number: r.number.clone(),
                    generation: r.generation.clone(),
                });
                let request = service.server.request.as_ref().or(native.as_ref());
                if let Some(r) = request.filter(|r| r.generation.is_some()) {
                    let access = self.invite_access;
                    let warning="Only approve if you entered the code on your other computer. All viewers can open published artifacts. Full access also includes linked files.";
                    let title = format!("Allow access to {}?", ws.name(ws.active));
                    sharing = sharing
                        .child(summary(
                            "shield",
                            title,
                            format!("{} · {scope}", computer_name()),
                        ))
                        .child(caption("status-warning", warning))
                        .child(pairing_ui::permissions(access, cx))
                        .child(
                            row()
                                .child(b!("close", "Decline", Ui::Allow(r.number.clone(), None)))
                                .child(button(
                                    "check",
                                    match access {
                                        Access::View => "Allow viewing",
                                        Access::Agents => "Allow agents",
                                        Access::Development => "Allow full access",
                                    }
                                    .into(),
                                    Ui::Allow(r.number.clone(), Some(access)),
                                    true,
                                )),
                        );
                } else if let Some(r) = request {
                    let n = &r.number;
                    sharing = sharing.child(heading(format!("{} wants to connect",r.name)))
                        .child(heading(n.clone()))
                        .child(note("Only allow access if both numbers match. All viewers can open published artifacts. Agents can edit files and run commands. Full access adds linked files, terminals and Git."))
                        .child(row().child(b!("close","Decline",Ui::Allow(n.clone(),None)))
                            .child(b!("shield","View only",Ui::Allow(n.clone(),Some(Access::View))))
                            .child(b!("message-circle","Allow agents",Ui::Allow(n.clone(),Some(Access::Agents))))
                            .child(b!("terminal","Full access",Ui::Allow(n.clone(),Some(Access::Development)))));
                } else {
                    let native = service.code.as_ref().map(local::Code::from);
                    let code = service.server.code.as_ref().or(native.as_ref());
                    let other = self.alternatives || ssh || service.discoverable();
                    let workspace = ws.name(ws.active);
                    let stop = || b!("close", "Stop sharing", Ui::Disable);
                    if !other {
                        let live = code.filter(|c| c.remaining > 0 && !c.exhausted);
                        let mut controls = footer().child(b!(
                            "chev-right",
                            "Other ways to share",
                            Ui::Alternatives
                        ));
                        let metadata = || {
                            center()
                                .child(caption("folder", workspace))
                                .child(caption("wifi", scope))
                        };
                        if let Some(code) = live {
                            let seconds = code.remaining;
                            let instructions = "Enter this code on your other computer, then return here to approve access.";
                            let expiry = format!(
                                "Expires in {}:{:02} · Single use",
                                seconds / 60,
                                seconds % 60
                            );
                            sharing = sharing
                                .child(guide(
                                    true,
                                    format!("Pair with {}", computer_name()),
                                    instructions,
                                ))
                                .child(digits::display(&code.digits))
                                .child(center().child(caption("status-working", expiry)))
                                .child(metadata())
                                .when(!code.local, |d| {
                                    d.child(note("Local discovery unavailable. Trying the relay."))
                                });
                        } else {
                            let expired = code.is_some();
                            if expired {
                                let title = if code.is_some_and(|c| c.remaining > 0) {
                                    "Pairing code unavailable"
                                } else {
                                    "Pairing code expired"
                                };
                                sharing = sharing
                                    .child(guide(
                                        true,
                                        title,
                                        "Show a new code and enter it on your other computer.",
                                    ))
                                    .child(metadata());
                            } else if enabled {
                                sharing = sharing.child(guide(
                                    true,
                                    "Sharing is on",
                                    &format!("{workspace} · {scope}"),
                                ));
                            } else {
                                sharing = sharing
                                    .child(guide(
                                        true,
                                        format!("Share {}", computer_name()),
                                        "Keep Grove open while you work from another computer.",
                                    ))
                                    .child(pairing_ui::scope_details(workspace.to_owned(), scope));
                            }
                            let mut actions = center().child(if expired {
                                button("refresh", "Show new code".into(), Ui::ShowCode, true)
                            } else {
                                button("wifi", "Show pairing code".into(), Ui::ShowCode, true)
                            });
                            if enabled && !expired {
                                actions = actions.child(stop());
                            }
                            sharing = sharing.child(actions);
                        }
                        if enabled && code.is_some() {
                            controls = controls.child(div().flex_1()).child(stop());
                        }
                        if enabled && code.is_none() && !host.book.grants.is_empty() {
                            trailing_controls = Some(controls);
                        } else {
                            sharing = sharing.child(controls);
                        }
                    } else {
                        sharing = sharing
                            .child(summary(
                                "share",
                                if ssh {
                                    "SSH sharing"
                                } else if service.discoverable() {
                                    "Nearby pairing"
                                } else {
                                    "Other ways to share"
                                },
                                format!("{} · {workspace} · {scope}", computer_name()),
                            ))
                            .child(heading("Private invitation"))
                            .child(access_choices(self.invite_access, cx));
                        let active = host
                            .invitation
                            .as_ref()
                            .filter(|(_, _, start)| start.elapsed().as_secs() < 300);
                        let mut actions = row();
                        if let Some((_, grant, started)) = active {
                            let seconds = 300 - started.elapsed().as_secs().min(300);
                            sharing = sharing.child(status::label(
                                "invite-ready",
                                StatusKind::Success,
                                format!(
                                    "Invitation copied · {} · {} · Expires in {}:{:02}",
                                    ws.name(grant.workspace),
                                    access_name(grant.access),
                                    seconds / 60,
                                    seconds % 60
                                ),
                                ICON_SM,
                                cx,
                            ));
                            if grant.workspace == ws.active && grant.access == self.invite_access {
                                actions = actions.child(b!("copy", "Copy again", Ui::CopyInvite));
                            }
                        } else if host.invitation.is_some() {
                            sharing = sharing.child(status::label(
                                "invite-expired",
                                StatusKind::Warning,
                                "Invitation expired",
                                ICON_SM,
                                cx,
                            ));
                        }
                        let label = if active.is_some() {
                            "Replace invitation"
                        } else {
                            "Create invitation"
                        };
                        sharing = sharing.child(actions.child(button("copy",label.into(),Ui::Invite,true)))
                        .child(note("Copies a private, single-use invitation valid for five minutes. Only send it to someone you trust."));
                        if !ssh && !service.code.as_ref().is_some_and(pair_code::Window::live) {
                            if service.discoverable() {
                                sharing = sharing.child(
                                    row()
                                        .child(note("Visible nearby for five minutes"))
                                        .child(b!("link", "Copy pairing link", Ui::CopyLink)),
                                );
                            } else {
                                let action = if enabled {
                                    Ui::Advertise
                                } else {
                                    Ui::Share(true)
                                };
                                let detail = "Show your name for five minutes. Compare numbers before granting access.";
                                sharing = sharing.child(
                                    pairing_ui::group()
                                        .child(devices::destination(
                                            "wifi",
                                            "Show nearby",
                                            detail,
                                            action,
                                            true,
                                            cx,
                                        ))
                                        .when(!enabled, |r| {
                                            r.child(devices::destination(
                                                "lock",
                                                "SSH only",
                                                "Connect through an SSH tunnel.",
                                                Ui::Share(false),
                                                false,
                                                cx,
                                            ))
                                        }),
                                );
                            }
                        }
                        let mut controls = footer();
                        if !ssh && !service.discoverable() {
                            controls = controls.child(b!(
                                "chev-left",
                                "Back to pairing code",
                                Ui::Alternatives
                            ));
                        }
                        if enabled {
                            controls = controls.child(stop());
                        }
                        sharing = sharing.child(controls);
                    }
                }
                if request.is_some() {
                    sharing = sharing.child(row().child(b!("close", "Stop sharing", Ui::Disable)));
                }
                if !host.book.grants.is_empty() {
                    sharing = sharing.child(devices::authorized(self, w, cx));
                }
                sharing = sharing.children(trailing_controls);
                if let Some(controller) = host.controller() {
                    sharing = sharing.child(note(format!(
                        "Controlling this machine · {}",
                        controller.chars().take(8).collect::<String>()
                    )));
                }
                page = page.child(sharing);
                if !host.receipts.is_empty() {
                    let mut recent = panel().child(heading("Recent remote activity"));
                    for receipt in host.receipts.iter().rev().take(8) {
                        recent = recent.child(note(format!(
                            "{} · {} · {}",
                            receipt.peer.chars().take(8).collect::<String>(),
                            receipt.kind,
                            receipt.outcome
                        )));
                    }
                    page = page.child(recent);
                }
            }
        } else {
            let s = &self.state;
            if !self.online {
                let mut waiting = panel()
                    .child(heading("Waiting for the other computer"))
                    .child(note(
                        "Keep Grove open and sharing enabled on the host. Your draft stays here.",
                    ));
                if let Some(diagnostic) = &self.diagnostic {
                    let details = div()
                        .id("connection-details")
                        .role(gpui::Role::Button)
                        .aria_label("Connection details")
                        .aria_expanded(self.show_diagnostic)
                        .tab_index(0)
                        .flex()
                        .items_center()
                        .gap(rpx(SPACE_SM))
                        .cursor_pointer()
                        .text_color(c::FG_DIM())
                        .hover(|s| s.text_color(c::FG()))
                        .focus_visible(|s| s.bg(c::BG_HOVER()).text_color(c::FG()))
                        .child(icon(
                            if self.show_diagnostic {
                                "chev-down"
                            } else {
                                "chev-right"
                            },
                            ICON_SM,
                            c::FG_DIM(),
                        ))
                        .child("Connection details")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_diagnostic = !this.show_diagnostic;
                            cx.notify();
                        }));
                    waiting = waiting
                        .child(row().child(b!("link", "Retry", Ui::Retry)).child(details))
                        .when(self.show_diagnostic, |d| d.child(note(diagnostic)));
                }
                page = page.child(waiting);
            }
            let mut sessions = row();
            for (id, title, wt, project) in &s.sessions {
                let target = Target {
                    generation: s.generation.clone(),
                    session: *id,
                    checkout: wt.clone(),
                    project: project.clone(),
                    ..Default::default()
                };
                sessions = sessions.child(button(
                    if self.target.session == *id {
                        "check"
                    } else {
                        "message-circle"
                    },
                    title.clone(),
                    Ui::Select(target),
                    false,
                ));
            }
            let managed_checkout = self.managed && !session && self.access == Access::Development;
            if self.online && managed_checkout && !viewing {
                page = page.child(
                    row()
                        .child(icon("folder", ICON_MD, c::FG_DIM()))
                        .child(heading(crate::paths::path_basename(&self.target.project)))
                        .child(note(crate::paths::path_basename(&self.target.checkout))),
                );
            } else if self.online && !session && self.draft.is_none() && !viewing {
                page = page
                    .child(heading(format!(
                        "{} · {} · {:?}",
                        s.workspace,
                        crate::paths::path_basename(&self.target.checkout),
                        self.access
                    )))
                    .when(
                        !self.managed || w.viewport_size().width < gpui::px(960.),
                        |page| page.child(sessions),
                    );
                let mut projects = row();
                for root in &s.projects {
                    let t = Target {
                        generation: s.generation.clone(),
                        project: root.clone(),
                        checkout: root.clone(),
                        ..Default::default()
                    };
                    projects = projects.child(b!(
                        "folder",
                        crate::paths::path_basename(root),
                        Ui::Select(t)
                    ));
                }
                page = page
                    .child(projects)
                    .child(note(self.target.checkout.clone()));
            }
            if let Some(op) = &self.confirm {
                page = page.child(
                    panel()
                        .child(heading(format!("Confirm on {}", self.state.computer)))
                        .child(note(match op {
                            Op::Script(id) => {
                                s.scripts.iter().find(|(key, _)| key == id).map_or_else(
                                    || "Script unavailable".into(),
                                    |(_, name)| format!("Run script · {name}"),
                                )
                            }
                            _ => op.preview(),
                        }))
                        .when(matches!(op, Op::Snippet { .. }), |d| {
                            let mut destinations = row();
                            for (path, branch) in
                                s.checkouts.get(&self.target.project).into_iter().flatten()
                            {
                                destinations = destinations.child(button(
                                    "folder",
                                    if branch.is_empty() {
                                        path.clone()
                                    } else {
                                        branch.clone()
                                    },
                                    Ui::SnippetDestination(path.clone()),
                                    matches!(op,Op::Snippet{checkout,..} if path==checkout),
                                ));
                            }
                            d.child(destinations)
                        })
                        .child(row().child(b!("close", "Cancel", Ui::Cancel)).child(button(
                            "check",
                            "Confirm".into(),
                            Ui::Confirm,
                            true,
                        ))),
                );
            }
            let ready = self.online
                && self.pending.is_none()
                && self.confirm.is_none()
                && self.target.session == s.selected;
            let value = self.input.read(cx).value().to_string();
            if self.target.session != 0 && !native {
                let mut content = div()
                    .flex()
                    .flex_col()
                    .gap(rpx(SPACE_LG))
                    .when(session, |d| {
                        d.child(heading(
                            s.sessions
                                .iter()
                                .find(|row| row.0 == self.target.session)
                                .map_or_default(|row| row.1.clone()),
                        ))
                    })
                    .child(self.remote_output(session, cx));
                if let Some((offset, history, step, selection)) = self
                    .screen
                    .controls()
                    .filter(|_| s.terminal && self.access == Access::Development)
                {
                    let mut controls = row().child(b!(
                        "copy",
                        if selection {
                            "Copy selection"
                        } else {
                            "Copy screen"
                        },
                        Ui::CopyTerminal
                    ));
                    if ready && offset < history {
                        controls = controls.child(b!(
                            "arrow-up",
                            "Older",
                            Ui::Call(Op::TerminalPage((offset + step).min(history)))
                        ));
                    }
                    if offset > 0 || selection {
                        if ready && offset > step {
                            controls = controls.child(b!(
                                "arrow-down",
                                "Newer",
                                Ui::Call(Op::TerminalPage(offset - step))
                            ));
                        }
                        controls = controls
                            .child(b!("refresh", "Live", Ui::LiveTerminal))
                            .child(note(format!("{offset} lines back")));
                    }
                    content = content.child(controls);
                }
                if s.terminal && self.online {
                    content = content.child(
                        row()
                            .id("remote-keyboard")
                            .track_focus(&self.keyboard)
                            .on_key_down(cx.listener(Self::type_key))
                            .child(b!("terminal", "Type in terminal", Ui::Keyboard))
                            .child(note(if self.keyboard.is_focused(w) {
                                "Keyboard active · Shift+Escape to release"
                            } else {
                                "Use direct keys or send a line below"
                            })),
                    );
                }
                if let Some((epoch, id, details)) = s
                    .approval
                    .as_ref()
                    .filter(|_| ready && self.access != Access::View)
                {
                    content = content
                        .child(heading("Approval needed"))
                        .child(note(details))
                        .child(
                            row()
                                .child(b!(
                                    "close",
                                    "Deny",
                                    Ui::Call(Op::Approve(*epoch, id.clone(), false))
                                ))
                                .child(b!(
                                    "check",
                                    "Allow once",
                                    Ui::Call(Op::Approve(*epoch, id.clone(), true))
                                )),
                        );
                }
                if let Some((_, _, question)) = &s.question {
                    content = content
                        .child(heading("Answer needed"))
                        .child(note(question));
                }
                page = page.child(content);
            }
            if !managed_checkout && self.access != Access::View && self.draft.is_none() {
                let field = form_field(
                    "remote-composer",
                    if s.terminal {
                        "Terminal input"
                    } else {
                        "Send a follow-up"
                    },
                    &self.input,
                    None,
                    w,
                    cx,
                );
                if native {
                    // The shared conversation owns the editor.
                } else if session {
                    composer = composer.child(field);
                } else {
                    page = page.child(field);
                }
                if ready
                    && (!self.target.project.is_empty()
                        || self.state.projectless_home.as_ref() == Some(&self.target.checkout))
                {
                    let mut actions = row();
                    if self.target.session != 0 {
                        if s.terminal {
                            actions = actions
                                .child(b!(
                                    "send",
                                    "Send line",
                                    Ui::Call(Op::Input(format!("{value}\r").into_bytes()))
                                ))
                                .child(b!("stop", "Ctrl+C", Ui::Call(Op::Input(vec![3]))))
                                .child(b!(
                                    "window-maximize",
                                    "120 × 40",
                                    Ui::Call(Op::Resize(40, 120))
                                ));
                        } else if let Some((epoch, id, _)) = &s.question {
                            actions = actions.child(b!(
                                "check",
                                "Review answer",
                                Ui::Call(Op::Answer(*epoch, id.clone(), value.clone()))
                            ));
                        } else {
                            actions = actions
                                .child(button(
                                    "send",
                                    "Send".into(),
                                    Ui::Call(Op::Prompt(value.clone())),
                                    true,
                                ))
                                .child(b!("stop", "Interrupt", Ui::Call(Op::Stop)));
                        }
                    }
                    if !session {
                        actions = actions
                            .child(b!(
                                "codex",
                                "New Codex",
                                Ui::Call(Op::Launch("Codex".into()))
                            ))
                            .child(b!(
                                "claude",
                                "New Claude",
                                Ui::Call(Op::Launch("Claude".into()))
                            ));
                    }
                    if session {
                        composer = composer.child(actions.justify_end());
                    } else {
                        page = page.child(actions);
                    }
                }
            }
            if native && (self.files_open || show_changes) {
                if matches!(
                    self.pending,
                    Some(
                        Op::Repository(_)
                            | Op::Script(_)
                            | Op::Snippet { .. }
                            | Op::Launch(_)
                            | Op::LaunchRoots(..)
                    )
                ) {
                    if let Some(label) = self.pending_label() {
                        checkout = div()
                            .flex()
                            .flex_col()
                            .gap(rpx(SPACE_LG))
                            .child(feedback::working("remote-checkout", label, cx))
                            .child(checkout);
                    }
                } else if self.pending.is_none() && !self.status.is_empty() {
                    checkout = checkout.child(note(self.status.clone()));
                }
            }
            if viewing {
                let parent = self
                    .checkout_page
                    .as_ref()
                    .and_then(|(query, _, _)| checkout_parent(query));
                let back = parent.is_some() || session || !self.managed;
                let result = self.result.as_deref().unwrap_or("Loading checkout…");
                page = div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .p(rpx(SPACE_3XL))
                    .gap(rpx(SPACE_2XL))
                    .child(
                        row()
                            .when(back, |d| d.child(b!("arrow-left", "Back", Ui::CloseResult)))
                            .child(heading(crate::paths::path_basename(&self.target.project)))
                            .child(note(crate::paths::path_basename(&self.target.checkout))),
                    )
                    .child(match &self.checkout_page {
                        Some((query, offset, data)) => {
                            self.checkout_results(query, *offset, data, w, cx)
                        }
                        None => div().child(if result.is_empty() {
                            "No results".to_owned()
                        } else {
                            result.to_owned()
                        }),
                    });
            }
        }
        let mut header = row().p(rpx(SPACE_2XL)).bg(c::BG_RAIL());
        if local {
            header = header
                .child(b!(
                    "arrow-left",
                    if self.separate && self.page == Page::Hub {
                        "Close"
                    } else {
                        "Back"
                    },
                    Ui::Back
                ))
                .child(heading("Computers"))
                .child(div().flex_1())
                .border_b_1()
                .border_color(c::BORDER())
                .py(rpx(SPACE_LG))
                .child(b!("window-maximize", "New window", Ui::Window));
        } else if native {
            header = self.conversation_header(frame, w, cx);
        } else if session {
            let branch = self
                .state
                .checkouts
                .get(&self.target.project)
                .and_then(|v| v.iter().find(|(p, _)| p == &self.target.checkout))
                .map(|(_, b)| b.clone())
                .filter(|b| !b.is_empty())
                .unwrap_or_else(|| crate::paths::path_basename(&self.target.checkout));
            header = header
                .child(b!("arrow-left", "Home", Ui::Back))
                .when(self.target.project.is_empty(), |row| {
                    row.child(heading("No project"))
                })
                .when(!self.target.project.is_empty(), |row| {
                    row.child(heading(crate::paths::path_basename(&self.target.project)))
                        .child(note(branch))
                })
                .child(div().flex_1())
                .child(note(if self.online {
                    self.state.computer.clone()
                } else {
                    format!("{} · {}", self.state.computer, self.connection_label())
                }));
            if !self.target.project.is_empty()
                && self.access == Access::Development
                && self.online
                && self.draft.is_none()
            {
                header = header
                    .child(b!(
                        "terminal",
                        "Terminal",
                        Ui::Call(Op::Launch("Terminal".into()))
                    ))
                    .child(b!("panel-right", "Checkout", Ui::Checkout));
            }
        } else {
            header = header
                .child(if self.managed {
                    b!("arrow-left", "Home", Ui::Back)
                } else {
                    b!("arrow-left", "Disconnect", Ui::Disconnect)
                })
                .child(heading(format!(
                    "{} · {}",
                    if !self.state.computer.is_empty() {
                        &self.state.computer
                    } else {
                        "Remote computer"
                    },
                    if self.online {
                        format!("Connected · {}", route_name(&self.route))
                    } else {
                        self.connection_label().into()
                    }
                )));
        }
        let inline_status =
            local && self.page == Page::Connect && self.alternatives && self.number.is_none();
        if !native
            && !local
            && self.pending_label().is_some()
            && !matches!(self.pending, Some(Op::Archive(_)))
        {
            header = header.child(feedback::working(
                "remote-request",
                self.pending_label().unwrap_or_default(),
                cx,
            ));
        } else if !native
            && !self.status.is_empty()
            && !self.finding
            && !inline_status
            && self.pending.is_none()
        {
            header = header.child(note(self.status.clone()).min_w_0().max_w_full());
        }
        let mut checkout = Some(checkout);
        let footer = if show_changes && (!frame.single || !viewing) {
            let panel = cx.entity();
            self.checkout_sidebar.as_ref().and_then(|sidebar| {
                sidebar
                    .update(cx, |sidebar, cx| {
                        (sidebar.connected.as_ref() == Some(&panel))
                            .then(|| sidebar.render_contributions(w, cx))
                    })
                    .ok()
                    .flatten()
            })
        } else {
            None
        };
        let pane = |tool| pane::Pane {
            has_project_header: native && !self.target.project.is_empty(),
            state: pane_state.as_ref(),
            nav: self.pane_navigation(),
            tool,
            footer,
            frame,
        };
        let right = if side_chat {
            Some(pane(Some(pane::Tool::SideChat)).render(
                self.side_chat_panel(w, cx),
                cx.listener(Self::pane_action),
                w,
                cx,
            ))
        } else if let Some(tree) = explorer {
            Some(pane(Some(pane::Tool::Files)).render(tree, cx.listener(Self::pane_action), w, cx))
        } else if legacy_files && (!frame.single || !viewing) {
            checkout.take().map(|files| {
                let content = div()
                    .id("machine-checkout")
                    .size_full()
                    .overflow_y_scroll()
                    .child(files)
                    .into_any_element();
                pane(Some(pane::Tool::Files)).render(content, cx.listener(Self::pane_action), w, cx)
            })
        } else if tabs && (!frame.single || !viewing) {
            let content = match pane_page {
                PanePage::Session => overview,
                PanePage::Changes => checkout.take().map(IntoElement::into_any_element),
                PanePage::Artifacts => Some(outputs.unwrap_or_else(|| {
                    pane::artifacts::empty(
                        "gallery",
                        "Artifacts unavailable",
                        "Update Grove on the other computer to view artifacts.",
                    )
                    .into_any_element()
                })),
            };
            content.map(|content| pane(None).render(content, cx.listener(Self::pane_action), w, cx))
        } else {
            None
        };
        let covered = frame.single && right.is_some() && viewer.is_none();
        let hide_tree = frame.single && viewer.is_some();
        div()
            .size_full()
            .rounded_tl(rpx(RADIUS_PANEL))
            .bg(c::BG())
            .text_color(c::FG())
            .text_size(rpx(TEXT_BODY))
            .flex()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(move |this, e: &gpui::KeyDownEvent, w, cx| {
                if e.keystroke.key == "escape" && this.escape_preview(w, cx) {
                    cx.stop_propagation();
                    return;
                }
                if e.keystroke.key == "escape" && this.remote_files.is_some() {
                    this.files_open = false;
                    this.remote_files = None;
                    this.focus.focus(w, cx);
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
                if !this.keyboard.is_focused(w) {
                    traverse_unhandled_tab(e, w, cx);
                }
                if e.keystroke.key == "escape"
                    && !this.keyboard.is_focused(w)
                    && (this.confirm.is_some() || this.active_conversation().is_none() || viewing)
                {
                    let action = if this.confirm.is_some() {
                        Ui::Cancel
                    } else if viewing {
                        Ui::CloseResult
                    } else if this.managed || this.key.is_empty() {
                        Ui::Back
                    } else {
                        Ui::Disconnect
                    };
                    if let Err(error) = this.action(action, w, cx) {
                        this.status = error.to_string();
                    }
                    cx.notify();
                    cx.stop_propagation();
                }
            }))
            .when(!covered, |root| {
                root.child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .h_full()
                        .child(header)
                        .child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .flex()
                                .when(stack_checkout, gpui::Styled::flex_col)
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .min_h_0()
                                        .flex()
                                        .flex_col()
                                        .when_some(viewer.clone(), gpui::ParentElement::child)
                                        .when(
                                            viewer.is_none()
                                                && (!native || viewing || self.confirm.is_some()),
                                            |d| {
                                                d.child(
                                                    div()
                                                        .id("machines-scroll")
                                                        .flex_1()
                                                        .min_h_0()
                                                        .overflow_y_scroll()
                                                        .child(page),
                                                )
                                            },
                                        )
                                        .when(
                                            loading
                                                && conversation.is_none()
                                                && !viewing
                                                && viewer.is_none(),
                                            |d| {
                                                d.child(
                                                    div()
                                                        .flex_1()
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .child(feedback::working(
                                                            "remote-loading-conversation",
                                                            "Loading conversation…",
                                                            cx,
                                                        )),
                                                )
                                            },
                                        )
                                        .when_some(
                                            conversation.filter(|_| !viewing && viewer.is_none()),
                                            |d, view| {
                                                if !loading
                                                    && self.confirm.is_none()
                                                    && w.is_window_active()
                                                {
                                                    self.acknowledge_local_result(cx);
                                                }
                                                d.child(
                                                    div()
                                                        .flex_1()
                                                        .min_h_0()
                                                        .min_w_0()
                                                        .p(rpx(SPACE_3XL))
                                                        .overflow_hidden()
                                                        .child(view),
                                                )
                                            },
                                        )
                                        .when(
                                            viewer.is_none()
                                                && !viewing
                                                && !native
                                                && session
                                                && self.access != Access::View,
                                            |d| d.child(div().p(rpx(SPACE_LG)).child(composer)),
                                        ),
                                )
                                .when(legacy_checkout, |d| {
                                    d.child(
                                        div()
                                            .id("machine-checkout")
                                            .flex_shrink_0()
                                            .when(stack_checkout, |d| {
                                                d.w_full().h(gpui::relative(0.4))
                                            })
                                            .when(!stack_checkout, |d| {
                                                d.w(rpx(CHECKOUT_WIDTH)).h_full()
                                            })
                                            .p(rpx(SPACE_LG))
                                            .min_w_0()
                                            .overflow_y_scroll()
                                            .children(checkout),
                                    )
                                }),
                        ),
                )
            })
            .when(!hide_tree, |d| d.children(right))
            .into_any_element()
    }
}
