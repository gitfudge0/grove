use super::*;
use crate::views::{
    components::settings_control,
    status::{self, StatusKind},
};
use gpui::Div;
const SIDE_SPLIT_MIN_WIDTH: f32 = 1070.;
const SIDE_CHAT_WIDTH: f32 = 400.;

fn access_name(access: Access) -> &'static str {
    match access {
        Access::View => "View only",
        Access::Agents => "Agents",
        Access::Development => "Full access",
    }
}
fn route_name(route: &str) -> &'static str {
    if route.starts_with("relay:") {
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
use pairing_ui::{caption, center, footer, guide, stack, summary};

const CONNECTION_ACTION_H: f32 = 32.;
const CONNECTION_TOOL_H: f32 = 28.;
const CONNECTION_WIDTH: f32 = 488.;
const CONNECTION_INSET: f32 = 28.;

impl Render for Machines {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let host = &self.service.read(cx).host;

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
                            this.code_error = Some(e.to_string())
                        } else if matches!(action, Ui::Pair) {
                            this.invite_error = Some(e.to_string())
                        } else {
                            this.status = e.to_string()
                        }
                    }
                    cx.notify()
                }))
        };
        macro_rules! b {
            ($glyph:literal,$text:expr,$action:expr) => {
                button($glyph, ($text).to_string(), $action, false)
            };
        }
        if let Some(draft) = self.draft.as_ref().filter(|d| d.launch_agent.is_some()) {
            let summary = self
                .pending_label()
                .unwrap_or_else(|| self.connection_label());
            let elapsed = draft.since.elapsed().as_secs();
            let label = if elapsed >= 2 {
                format!("{summary} · {elapsed}s")
            } else {
                summary.to_owned()
            };
            let mut message = div()
                .flex()
                .flex_col()
                .gap(rpx(SPACE_MD))
                .bg(c::BG_HOVER())
                .rounded(rpx(RADIUS_PANEL))
                .p(rpx(SPACE_2XL))
                .child(draft.captured.text.clone());
            let files = &draft.captured.selection;
            for file in &files.files {
                message = message.child(note(crate::paths::path_basename(&file.to_string_lossy())));
            }
            if !files.images.is_empty() {
                message = message.child(note(format!("Images · {}", files.images.len())));
            }
            let mut progress = div()
                .flex()
                .flex_col()
                .gap(rpx(SPACE_LG))
                .child(feedback::working("remote-launch", label, cx));
            if !self.online {
                progress = progress.child(note(
                    "Checking delivery on reconnect. Your draft is still here.",
                ));
            }
            let project = crate::paths::path_basename(&self.target.project);
            let branch = self
                .state
                .checkouts
                .get(&self.target.project)
                .and_then(|trees| trees.iter().find(|(path, _)| path == &self.target.checkout))
                .map(|(_, name)| name.clone())
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| crate::paths::path_basename(&self.target.checkout));
            return div()
                .size_full()
                .bg(c::BG())
                .text_color(c::FG())
                .text_size(rpx(TEXT_BODY))
                .flex()
                .flex_col()
                .track_focus(&self.focus)
                .on_key_down(cx.listener(|_, e: &gpui::KeyDownEvent, w, cx| {
                    traverse_unhandled_tab(e, w, cx);
                    if e.keystroke.key == "escape" {
                        cx.emit(Back);
                        cx.stop_propagation();
                    }
                }))
                .child(
                    row()
                        .p(rpx(SPACE_2XL))
                        .border_b_1()
                        .border_color(c::BORDER())
                        .child(b!("arrow-left", "Home", Ui::Back))
                        .child(heading(project))
                        .child(note(branch))
                        .child(div().flex_1())
                        .child(note(self.state.computer.clone())),
                )
                .child(
                    div()
                        .w_full()
                        .max_w(rpx(crate::views::codex_view::CHAT_MAX_W))
                        .mx_auto()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .p(rpx(SPACE_3XL))
                        .gap(rpx(SPACE_LG))
                        .child(
                            div()
                                .id("remote-launch-message")
                                .overflow_y_scroll()
                                .min_h_0()
                                .flex_1()
                                .child(div().flex().justify_end().child(message)),
                        )
                        .child(progress)
                        .child(
                            crate::views::components::composer_surface()
                                .p(rpx(SPACE_3XL))
                                .child(note(
                                    "Follow-ups are available once the prompt is confirmed.",
                                )),
                        ),
                )
                .into_any_element();
        }
        let local = self.key.is_empty();
        let session = self.managed && self.target.session != 0;
        let conversation = self.conversation_view();
        let native = conversation.is_some();
        let side_chat = native
            && self.side_chat_open
            && self.access >= Access::Agents
            && self.state.side_chat.is_some();
        let narrow_side = side_chat
            && w.viewport_size().width < rpx(SIDE_SPLIT_MIN_WIDTH).to_pixels(w.rem_size());
        let mut composer = crate::views::components::composer_surface()
            .max_w(rpx(crate::views::codex_view::CHAT_MAX_W))
            .mx_auto();
        let mut checkout = div().flex().flex_col().gap(rpx(SPACE_LG));
        let show_artifacts = native && self.checkout_open && self.state.artifact_support;
        if show_artifacts {
            if self.state.parity && self.access >= Access::Agents {
                checkout = checkout.children(self.child_activity(cx));
            }
            checkout = checkout.child(self.render_artifacts(w, cx));
            if self.state.parity && self.access >= Access::Agents {
                checkout = checkout
                    .child(self.render_archive(w, cx))
                    .child(self.session_details(w, cx));
            }
        }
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
                page = page.child(devices::hub(self, w, cx));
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
                        format!(
                            "Save address for {}",
                            host.book.names.get(key).unwrap_or(key)
                        ),
                        Ui::Route(key.clone())
                    )));
                }
            }
            if self.page == Page::Share {
                let ws = &cx
                    .global::<crate::settings::SettingsState>()
                    .store
                    .workspaces;
                let enabled = host.listener.is_some();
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
                let request = service.pending_request();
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
                    let code = service.code.as_ref();
                    let other = self.alternatives || ssh || service.discoverable();
                    let workspace = ws.name(ws.active);
                    let stop = || b!("close", "Stop sharing", Ui::Disable);
                    if !other {
                        let live = code.filter(|c| c.live() && !c.exhausted());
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
                            let seconds = code.seconds();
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
                                .child(digits::display(&code.display()))
                                .child(center().child(caption("status-working", expiry)))
                                .child(metadata())
                                .when(!code.local, |d| {
                                    d.child(note("Local discovery unavailable. Trying the relay."))
                                });
                        } else {
                            let expired = code.is_some();
                            if expired {
                                let title = if code.is_some_and(pair_code::Window::live) {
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
                            cx.notify()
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
            if self.online && !session && self.draft.is_none() {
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
                                .map(|row| row.1.clone())
                                .unwrap_or_default(),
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
            if self.access != Access::View && self.draft.is_none() {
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
                    composer = composer.child(field)
                } else {
                    page = page.child(field)
                }
                if ready && !self.target.project.is_empty() {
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
                        if self.access == Access::Development {
                            actions = actions.child(b!(
                                "terminal",
                                "New terminal",
                                Ui::Call(Op::Launch("Terminal".into()))
                            ));
                            for (id, name) in &s.scripts {
                                actions = actions.child(b!(
                                    "play",
                                    name,
                                    Ui::Call(Op::Script(id.clone()))
                                ));
                            }
                        }
                    }
                    if session {
                        composer = composer.child(actions.justify_end())
                    } else {
                        page = page.child(actions)
                    }
                    if self.access == Access::Development && (!session || self.checkout_open) {
                        let value = self.argument.read(cx).value().to_string();
                        let mut git = row();
                        for (glyph, label, op) in [
                            ("list", "Status", Repo::Status),
                            ("diff", "Diff", Repo::Diff),
                            (
                                "folder",
                                "List directory",
                                if s.parity {
                                    Repo::Browse(Browse::Directory(value.clone()), 0)
                                } else {
                                    Repo::Files(value.clone())
                                },
                            ),
                            (
                                "eye",
                                "Read file",
                                if s.parity {
                                    Repo::Browse(Browse::File(value.clone()), 0)
                                } else {
                                    Repo::Read(value.clone())
                                },
                            ),
                        ] {
                            git = git.child(button(
                                glyph,
                                label.into(),
                                Ui::Call(Op::Repository(op)),
                                false,
                            ));
                        }
                        if s.parity {
                            for (glyph, label, query) in [
                                ("list", "Changes", Browse::Changes),
                                ("list", "History", Browse::History),
                                ("list", "Branches", Browse::Branches),
                                ("list", "Pull request", Browse::PullRequest),
                                ("trash", "Review discard", Browse::DiscardScope),
                                ("search", "Find file", Browse::Find(value.clone())),
                            ] {
                                git = git.child(button(
                                    glyph,
                                    label.into(),
                                    Ui::Call(Op::Repository(Repo::Browse(query, 0))),
                                    false,
                                ));
                            }
                            if !self.target.revision.is_empty() && !value.trim().is_empty() {
                                git = git.child(b!(
                                    "arrow-up",
                                    "Publish to remote",
                                    Ui::Call(Op::Repository(Repo::Edit(Edit::Publish(
                                        value.clone()
                                    ))))
                                ));
                            }
                        }
                        if !self.target.revision.is_empty() {
                            for (glyph, label, op) in [
                                ("plus", "Stage all", Repo::Stage),
                                ("minus", "Unstage all", Repo::Unstage),
                                ("check", "Commit", Repo::Commit(value.clone())),
                                ("refresh", "Fetch", Repo::Fetch),
                                ("download", "Pull", Repo::Pull),
                                ("arrow-up", "Push", Repo::Push),
                                ("plus", "New worktree", Repo::Create(value.clone())),
                                ("trash", "Remove worktree", Repo::Remove),
                            ] {
                                git = git.child(button(
                                    glyph,
                                    label.into(),
                                    Ui::Call(Op::Repository(op)),
                                    false,
                                ));
                            }
                        }
                        let mut trees = row();
                        for wt in &self.trees {
                            let t = Target {
                                checkout: wt.clone(),
                                project: self.target.project.clone(),
                                generation: s.generation.clone(),
                                ..Default::default()
                            };
                            trees = trees.child(b!("folder", wt, Ui::Select(t)));
                        }
                        checkout = checkout.child(
                            panel()
                                .child(heading("Checkout"))
                                .child(note("Review Status before making changes."))
                                .child(form_field(
                                    "checkout-argument",
                                    "Path, commit message, worktree or remote name",
                                    &self.argument,
                                    None,
                                    w,
                                    cx,
                                ))
                                .child(git)
                                .child(trees),
                        );
                    }
                }
            }
            if native && self.files_open && self.access == Access::Development {
                let value = self.argument.read(cx).value().to_string();
                checkout = checkout.child(
                    panel()
                        .child(heading("Files"))
                        .child(form_field(
                            "remote-files-path",
                            "Relative path",
                            &self.argument,
                            None,
                            w,
                            cx,
                        ))
                        .child(
                            row()
                                .child(b!(
                                    "folder",
                                    "List directory",
                                    Ui::Call(Op::Repository(if s.parity {
                                        Repo::Browse(Browse::Directory(value.clone()), 0)
                                    } else {
                                        Repo::Files(value.clone())
                                    }))
                                ))
                                .child(b!(
                                    "eye",
                                    "Read file",
                                    Ui::Call(Op::Repository(if s.parity {
                                        Repo::Browse(Browse::File(value.clone()), 0)
                                    } else {
                                        Repo::Read(value.clone())
                                    }))
                                ))
                                .when(s.parity, |d| {
                                    d.child(b!(
                                        "search",
                                        "Find file",
                                        Ui::Call(Op::Repository(Repo::Browse(
                                            Browse::Find(value.clone()),
                                            0
                                        )))
                                    ))
                                }),
                        ),
                );
            }
            if native && (self.files_open || self.checkout_open) {
                if matches!(
                    self.pending,
                    Some(Op::Repository(_) | Op::Script(_) | Op::Snippet { .. } | Op::Launch(_))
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
            if let Some(result) = self
                .result
                .as_ref()
                .filter(|_| self.access == Access::Development)
            {
                checkout = checkout.child(
                    panel()
                        .child(row().child(b!("close", "Close result", Ui::CloseResult)))
                        .child(match &self.checkout_page {
                            Some((query, offset, data)) => {
                                self.checkout_results(query, *offset, data, w, cx)
                            }
                            None => div().child(result.clone()),
                        }),
                );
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
            header = self.conversation_header(cx);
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
                .child(heading(crate::paths::path_basename(&self.target.project)))
                .child(note(branch))
                .child(div().flex_1())
                .child(note(if self.online {
                    self.state.computer.clone()
                } else {
                    format!("{} · {}", self.state.computer, self.connection_label())
                }));
            if self.access == Access::Development && self.online && self.draft.is_none() {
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
        div()
            .size_full()
            .rounded_tl(rpx(RADIUS_PANEL))
            .bg(c::BG())
            .text_color(c::FG())
            .text_size(rpx(TEXT_BODY))
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, w, cx| {
                if !this.keyboard.is_focused(w) {
                    traverse_unhandled_tab(e, w, cx);
                }
                if e.keystroke.key == "escape"
                    && !this.keyboard.is_focused(w)
                    && (this.confirm.is_some() || this.active_conversation().is_none())
                {
                    let action = if this.confirm.is_some() {
                        Ui::Cancel
                    } else if this.managed || this.key.is_empty() {
                        Ui::Back
                    } else {
                        Ui::Disconnect
                    };
                    let _ = this.action(action, w, cx);
                    cx.notify();
                    cx.stop_propagation()
                }
            }))
            .child(header)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .when(narrow_side, |d| d.flex_col())
                    .when(side_chat, |d| d.gap(rpx(SPACE_MD)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .when(!native || self.confirm.is_some(), |d| {
                                d.child(
                                    div()
                                        .id("machines-scroll")
                                        .flex_1()
                                        .min_h_0()
                                        .overflow_y_scroll()
                                        .child(page),
                                )
                            })
                            .when_some(conversation, |d, view| {
                                d.child(
                                    div()
                                        .flex_1()
                                        .min_h_0()
                                        .min_w_0()
                                        .p(rpx(SPACE_3XL))
                                        .overflow_hidden()
                                        .child(view),
                                )
                            })
                            .when(!native && session && self.access != Access::View, |d| {
                                d.child(div().p(rpx(SPACE_LG)).child(composer))
                            }),
                    )
                    .when(side_chat, |d| {
                        d.child(
                            div()
                                .flex_shrink_0()
                                .when(narrow_side, |d| d.w_full().h(gpui::relative(0.4)))
                                .when(!narrow_side, |d| d.w(rpx(SIDE_CHAT_WIDTH)).h_full())
                                .child(self.side_chat_panel(w, cx)),
                        )
                    })
                    .when(
                        !local
                            && (show_artifacts
                                || (self.access == Access::Development
                                    && (!session || self.checkout_open || self.files_open))),
                        |d| {
                            d.child(
                                div()
                                    .id("machine-checkout")
                                    .w(gpui::relative(0.38))
                                    .min_w_0()
                                    .overflow_y_scroll()
                                    .child(checkout),
                            )
                        },
                    ),
            )
            .into_any_element()
    }
}
