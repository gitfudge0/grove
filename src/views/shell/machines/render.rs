use super::*;
use crate::views::{
    components::settings_control,
    status::{self, StatusKind},
};
use gpui::Div;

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
fn note(text: impl Into<String>) -> Div {
    div()
        .text_size(rpx(TEXT_BODY))
        .text_color(c::FG_DIM())
        .child(text.into())
}
fn heading(text: impl Into<String>) -> Div {
    div()
        .text_size(rpx(TEXT_TITLE))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}
fn panel() -> Div {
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
            Access::View => "Read shared sessions without making changes.",
            Access::Agents => "Start and control agents that can edit files and run commands.",
            Access::Development => {
                "Allows file edits, commands, Git and terminal access with your permissions."
            }
        }))
}

fn pairing_title(glyph: &'static str, title: impl Into<String>, detail: impl Into<String>) -> Div {
    const SIDE: f32 = 40.;
    div()
        .flex()
        .items_center()
        .gap(rpx(SPACE_2XL))
        .child(
            div()
                .size(rpx(SIDE))
                .flex_shrink_0()
                .rounded(rpx(RADIUS_GROUP))
                .border_1()
                .border_color(c::BORDER_SOFT())
                .bg(c::BG())
                .flex()
                .items_center()
                .justify_center()
                .child(icon(glyph, ICON_LG, c::FG())),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .line_height(rpx(SIDE / 2.))
                .child(heading(title))
                .child(note(detail)),
        )
}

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
                Ui::Call(Op::Script(id)) => format!("script:{id}"),
                _ => format!("{glyph}:{label}"),
            };
            form_action(
                gpui::SharedString::from(format!("machine-{identity}")),
                label,
                primary,
                w,
                cx,
            )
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
        let local = self.key.is_empty();
        let session = self.managed && self.target.session != 0;
        let conversation = self.conversation_view();
        let native = conversation.is_some();
        let side_chat = native
            && self.side_chat_open
            && self.access >= Access::Agents
            && self.state.side_chat.is_some();
        let narrow_side = side_chat && w.viewport_size().width < rpx(1070.).to_pixels(w.rem_size());
        let mut composer = crate::views::components::composer_surface()
            .max_w(rpx(crate::views::codex_view::CHAT_MAX_W))
            .mx_auto();
        let mut checkout = div().flex().flex_col().gap(rpx(SPACE_LG));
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
            let tile = |glyph: &'static str,
                        title: &'static str,
                        detail: &'static str,
                        destination: Page| {
                const SIDE: f32 = 40.;
                div()
                    .id(glyph)
                    .role(gpui::Role::Button)
                    .aria_label(title)
                    .tab_index(0)
                    .focus_visible(|r| r.bg(c::BG_HOVER()).text_color(c::FG()))
                    .group("neutral-control")
                    .debug_selector(move || format!("computer-{glyph}"))
                    .flex()
                    .items_center()
                    .gap(rpx(SPACE_2XL))
                    .p(rpx(SPACE_3XL))
                    .rounded(rpx(RADIUS_PANEL))
                    .bg(c::BG_RAIL())
                    .cursor_pointer()
                    .hover(|r| r.bg(c::BG_HOVER()).text_color(c::FG()))
                    .child(
                        div()
                            .size(rpx(SIDE))
                            .flex_shrink_0()
                            .rounded(rpx(RADIUS_GROUP))
                            .bg(c::BG())
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(glyph, ICON_20, c::FG())),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .line_height(rpx(SIDE / 2.))
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                            .child(note(detail)),
                    )
                    .child(icon("chev-right", ICON_MD, c::FG_DIM()))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        let _ = this.action(Ui::Page(destination), w, cx);
                        cx.notify()
                    }))
            };
            if self.page == Page::Hub {
                page = page
                    .child(heading(computer_name()))
                    .child(tile(
                        "share",
                        "Share this computer",
                        if service.pending_request().is_some() {
                            "A computer is waiting for approval."
                        } else if host.listener.is_some() {
                            "Sharing is on. Manage who has access."
                        } else {
                            "Show a pairing code."
                        },
                        Page::Share,
                    ))
                    .child(tile(
                        "connect",
                        "Connect to a computer",
                        "Enter a pairing code or use an invitation.",
                        Page::Connect,
                    ));
                if !host.book.hosts.is_empty() {
                    page = page.child(heading("My computers"))
                }
                let fleet = if self.managed { None } else { fleet::fleet(cx) };
                for key in host.book.hosts.keys() {
                    let client = fleet
                        .as_ref()
                        .and_then(|f| f.read(cx).clients.get(key))
                        .map(|panel| panel.read(cx));
                    let (state, label) = match client {
                        Some(m) if m.online => (
                            StatusKind::Success,
                            format!("Connected · {}", route_name(&m.route)),
                        ),
                        Some(m) if m.key.is_empty() => {
                            (StatusKind::NeedsInput, "Access removed · Pair again".into())
                        }
                        Some(m) if m.diagnostic.is_some() => {
                            (StatusKind::Disconnected, "Offline · Retrying".into())
                        }
                        Some(_) => (StatusKind::Working, "Connecting…".into()),
                        None => (StatusKind::Idle, "Saved".into()),
                    };
                    let name = host.book.names.get(key).cloned().unwrap_or_else(|| {
                        format!("Computer {}", key.chars().take(6).collect::<String>())
                    });
                    page = page.child(
                        row()
                            .child(b!("laptop", name, Ui::Open(key.clone())))
                            .child(status::label(
                                format!("computer-{key}"),
                                state,
                                label,
                                ICON_SM,
                                cx,
                            ))
                            .child(div().flex_1())
                            .child(b!("trash", "Forget", Ui::Forget(key.clone()))),
                    );
                }
            }
            if self.page == Page::Connect {
                if self.finding {
                    page = page.child(
                        panel()
                            .child(heading(if self.status.is_empty() {
                                "Finding computer…"
                            } else {
                                "Code verified"
                            }))
                            .child(row().child(b!("close", "Cancel", Ui::Page(Page::Connect)))),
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
                        "Both computers must be on the same network."
                    };
                    page = page.child(
                        panel()
                            .child(pairing_title("laptop", "Enter the code", detail))
                            .child(form_field(
                                "pair-digits",
                                "Pairing code",
                                &self.code_input,
                                self.code_error.as_deref(),
                                w,
                                cx,
                            ))
                            .child(
                                row()
                                    .child(b!("chev-right", "Use an invitation", Ui::Alternatives))
                                    .child(div().flex_1())
                                    .child(button(
                                        "wifi",
                                        "Find computer".into(),
                                        Ui::FindCode,
                                        true,
                                    )),
                            ),
                    );
                } else {
                    page = page.child(
                        panel()
                            .child(heading("Connect to a computer"))
                            .child(row().child(b!(
                                "chev-left",
                                "Use a pairing code",
                                Ui::Alternatives
                            )))
                            .child(form_field(
                                "pair-link",
                                "Invitation",
                                &self.invitation,
                                self.invite_error.as_deref(),
                                w,
                                cx,
                            ))
                            .child(
                                row()
                                    .child(button("connect", "Connect".into(), Ui::Pair, true))
                                    .child(b!("link", "Advanced", Ui::Page(Page::Manual))),
                            ),
                    );
                    let mut nearby = panel().child(
                        row()
                            .child(heading("Nearby computers"))
                            .child(div().flex_1())
                            .child(b!("wifi", "Search again", Ui::Scan)),
                    );
                    if self.found.is_empty() {
                        nearby = nearby.child(note("On the other computer, open Other ways to share and choose Show nearby. If discovery fails, use an invitation."));
                    }
                    for (key, name, address) in &self.found {
                        nearby = nearby.child(
                            row()
                                .child(b!("laptop", name, Ui::Nearby(key.clone(), address.clone())))
                                .child(note(address)),
                        );
                    }
                    page = page.child(nearby);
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
                    "Local network and encrypted internet relay"
                } else {
                    "Local network only"
                };
                let mut sharing = panel();
                let request = service.pending_request();
                if let Some(r) = request.filter(|r| r.generation.is_some()) {
                    let access = self.invite_access;
                    sharing = sharing
                        .child(pairing_title(
                            "laptop",
                            format!("Allow access to {}?", ws.name(ws.active)),
                            "Only approve if you just entered the code on the other computer.",
                        ))
                        .child(access_choices(access, cx))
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
                        .child(note("Only allow access if both numbers match. Agents can edit files and run commands. Full access adds terminals and Git."))
                        .child(row().child(b!("close","Decline",Ui::Allow(n.clone(),None)))
                            .child(b!("shield","View only",Ui::Allow(n.clone(),Some(Access::View))))
                            .child(b!("message-circle","Allow agents",Ui::Allow(n.clone(),Some(Access::Agents))))
                            .child(b!("terminal","Full access",Ui::Allow(n.clone(),Some(Access::Development)))));
                } else {
                    let code = service.code.as_ref();
                    let other = self.alternatives
                        || ssh
                        || service.discoverable()
                        || host.invitation.is_some();
                    sharing = sharing.child(pairing_title(
                        "monitor",
                        if ssh {
                            "SSH sharing"
                        } else if service.discoverable() {
                            "Nearby pairing"
                        } else {
                            "Pairing code"
                        },
                        format!(
                            "{} · {scope} · Paired devices can reconnect.",
                            ws.name(ws.active)
                        ),
                    ));
                    if !ssh && !service.discoverable() {
                        if let Some(code) = code.filter(|c| c.live() && !c.exhausted()) {
                            let seconds = code.seconds();
                            sharing = sharing.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .items_center()
                                    .bg(c::BG())
                                    .rounded(rpx(RADIUS_CHROME))
                                    .p(rpx(SPACE_2XL))
                                    .child(
                                        div()
                                            .text_size(rpx(TEXT_DISPLAY_LG))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(code.display()),
                                    )
                                    .child(note(format!(
                                        "Expires in {}:{:02} · Single use",
                                        seconds / 60,
                                        seconds % 60
                                    ))),
                            );
                            if !code.local {
                                sharing = sharing
                                    .child(note("Local discovery unavailable. Trying the relay."));
                            }
                        } else {
                            if code.is_some() {
                                sharing = sharing.child(note(
                                    "Code no longer available. Show a new code to try again.",
                                ));
                            }
                            sharing = sharing.child(row().child(button(
                                "wifi",
                                "Show pairing code".into(),
                                Ui::ShowCode,
                                true,
                            )));
                        }
                    }
                    let mut controls = row();
                    if !ssh && !service.discoverable() && host.invitation.is_none() {
                        controls = controls.child(button(
                            if other { "chev-down" } else { "chev-right" },
                            "Other ways to share".into(),
                            Ui::Alternatives,
                            false,
                        ));
                    }
                    if enabled {
                        controls = controls.child(div().flex_1()).child(b!(
                            "close",
                            "Stop sharing",
                            Ui::Disable
                        ));
                    }
                    sharing = sharing.child(controls);
                    if other {
                        sharing = sharing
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
                                sharing = sharing.child(row().child(if enabled {
                            b!("wifi","Show nearby",Ui::Advertise)
                        } else {
                            b!("wifi","Show nearby",Ui::Share(true))
                        }).when(!enabled, |r| r.child(b!("lock","SSH only",Ui::Share(false)))))
                        .child(note("Show nearby shares this computer’s name for five minutes. Compare numbers before granting access."));
                            }
                        }
                    }
                }
                if request.is_some() {
                    sharing = sharing.child(row().child(b!("close", "Stop sharing", Ui::Disable)));
                }
                if !host.book.grants.is_empty() {
                    sharing = sharing.child(heading("Authorized computers"));
                }
                for (peer, g) in &host.book.grants {
                    sharing = sharing.child(
                        row()
                            .child(note(format!(
                                "{} · {} · {}",
                                host.book
                                    .names
                                    .get(peer)
                                    .cloned()
                                    .unwrap_or_else(|| peer.chars().take(8).collect::<String>()),
                                ws.name(g.workspace),
                                access_name(g.access)
                            )))
                            .child(b!(
                                "shield",
                                "View only",
                                Ui::Change(peer.clone(), Access::View)
                            ))
                            .child(b!(
                                "message-circle",
                                "Agents",
                                Ui::Change(peer.clone(), Access::Agents)
                            ))
                            .child(b!(
                                "terminal",
                                "Full access",
                                Ui::Change(peer.clone(), Access::Development)
                            ))
                            .child(b!("close", "Revoke", Ui::Revoke(peer.clone()))),
                    );
                }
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
            if self.draft.is_some() && self.online {
                page = page.child(note("Starting session on the other computer…"));
            }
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
                    .child(
                        div()
                            .id("remote-output")
                            .when(!session, |d| d.max_h(rpx(MODAL_SCROLL_MAX_H)))
                            .overflow_y_scroll()
                            .child(
                                div()
                                    .when(s.terminal, |d| d.font_family(crate::fonts::MONO_FAMILY))
                                    .child(s.text.clone()),
                            ),
                    );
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
                            ("folder", "List directory", Repo::Files(value.clone())),
                            ("eye", "Read file", Repo::Read(value.clone())),
                        ] {
                            git = git.child(button(
                                glyph,
                                label.into(),
                                Ui::Call(Op::Repository(op)),
                                false,
                            ));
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
                                    "Relative path, commit message or worktree name",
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
                                    Ui::Call(Op::Repository(Repo::Files(value.clone())))
                                ))
                                .child(b!(
                                    "eye",
                                    "Read file",
                                    Ui::Call(Op::Repository(Repo::Read(value)))
                                )),
                        ),
                );
            }
            if let Some(result) = &self.result {
                checkout = checkout.child(
                    panel()
                        .child(row().child(b!("close", "Close result", Ui::CloseResult)))
                        .child(result.clone()),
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
                    format!("{} · Offline", self.state.computer)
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
                    } else if self.diagnostic.is_some() {
                        "Offline".into()
                    } else {
                        "Connecting".into()
                    }
                )));
        }
        if !native && !self.status.is_empty() {
            header = header.child(note(self.status.clone()));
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
                                .when(!narrow_side, |d| d.w(rpx(400.)).h_full())
                                .child(self.side_chat_panel(w, cx)),
                        )
                    })
                    .when(
                        !local
                            && self.access == Access::Development
                            && (!session || self.checkout_open || self.files_open),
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
    }
}
