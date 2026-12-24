//! Browser management uses the authenticated desktop socket. Only the
//! one-shot launch action receives a login URL. Copy always uses the origin.
use super::*;
use crate::remote::{local::manage, Access};
use serde::Deserialize;
use std::{sync::Arc, time::Duration};

#[derive(Deserialize)]
struct Session {
    id: String,
    name: String,
    workspace: u64,
    access: Access,
    seconds_left: u64,
}

#[derive(Deserialize, Default)]
struct Status {
    origin: String,
    local: bool,
    network: bool,
    active_workspace: u64,
    pending: Option<String>,
    pending_name: Option<String>,
    workspace: Option<u64>,
    invite_id: Option<String>,
    invite_seconds_left: u64,
    sessions: Vec<Session>,
}

#[derive(Default)]
pub(super) struct State {
    status: Option<Status>,
    error: Option<String>,
    qr: Option<(String, Arc<gpui::Image>)>,
    confirm: Option<String>,
    level: usize,
    copied: bool,
    busy: bool,
    task: Option<gpui::Task<()>>,
}

#[derive(Clone)]
enum Action {
    Refresh,
    Enable,
    Launch,
    Invite,
    Stop,
    Revoke(String),
    Respond(String, Option<&'static str>),
}

enum Effect {
    None,
    Open(String),
    Qr(String, Arc<gpui::Image>),
}

fn status() -> Result<Status, String> {
    match manage(vec!["web-status".into()]) {
        Err(error) if error == "Web access disabled" => Ok(Status::default()),
        Err(error) => Err(error),
        Ok(json) => serde_json::from_str(&json)
            .map_err(|_| "Update the Grove server to manage web access.".into()),
    }
}

fn qr_image(data: &str) -> anyhow::Result<Arc<gpui::Image>> {
    let qr = qrcode::QrCode::new(data)?
        .render::<image::Luma<u8>>()
        .module_dimensions(6, 6)
        .build();
    let mut bytes = std::io::Cursor::new(Vec::new());
    qr.write_to(&mut bytes, image::ImageFormat::Png)?;
    Ok(Arc::new(gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        bytes.into_inner(),
    )))
}

fn run(action: Action, workspace: u64, enabled: bool) -> Result<Effect, String> {
    if !enabled && matches!(action, Action::Enable | Action::Launch) {
        manage(vec![
            "web-start".into(),
            "--web".into(),
            "127.0.0.1:47221".into(),
        ])?;
    }
    let args = match action {
        Action::Refresh | Action::Enable => return Ok(Effect::None),
        Action::Launch => {
            return manage(vec!["web-open".into(), workspace.to_string()]).map(Effect::Open)
        }
        Action::Invite => {
            #[derive(Deserialize)]
            struct Invite {
                url: String,
                id: String,
            }
            let json = manage(vec!["web-invite-details".into(), workspace.to_string()])?;
            let invite: Invite = serde_json::from_str(&json).map_err(|_| "Invalid invitation")?;
            return Ok(Effect::Qr(
                invite.id,
                qr_image(&invite.url).map_err(|e| e.to_string())?,
            ));
        }
        Action::Stop => vec!["web-stop".into()],
        Action::Revoke(id) => vec!["web-revoke".into(), id],
        Action::Respond(number, None) => vec!["web-deny".into(), number],
        Action::Respond(number, Some(level)) => vec!["web-approve".into(), number, level.into()],
    };
    manage(args).map(|_| Effect::None)
}

impl SettingsPanel {
    pub(super) fn watch_web(&mut self, cx: &mut Context<Self>) {
        if self.category == Category::WebAccess {
            self.web_action(Action::Refresh, cx);
        }
    }

    fn web_action(&mut self, action: Action, cx: &mut Context<Self>) {
        if self.web.busy {
            return;
        }
        let enabled = self
            .web
            .status
            .as_ref()
            .is_some_and(|s| !s.origin.is_empty());
        let workspace = cx.global::<SettingsState>().store.workspaces.active;
        self.web.busy = !matches!(action, Action::Refresh);
        self.web.error = None;
        self.web.confirm = None;
        self.web.copied = false;
        cx.notify();
        // Replacing the task cancels an outstanding read. A late snapshot
        // cannot undo a subsequent action or reopen a dismissed page.
        self.web.task = Some(cx.spawn(async move |this, cx| {
            let mut next = action;
            loop {
                let (effect, snapshot) = cx
                    .background_spawn(async move { (run(next, workspace, enabled), status()) })
                    .await;
                if !matches!(
                    this.update(cx, |this, cx| {
                        let web = &mut this.web;
                        web.busy = false;
                        match effect {
                            Ok(Effect::Open(url)) => cx.open_url(&url),
                            Ok(Effect::Qr(id, img)) => web.qr = Some((id, img)),
                            Ok(Effect::None) => {}
                            Err(e) => web.error = Some(e),
                        }
                        match snapshot {
                            Ok(s) => {
                                if web
                                    .qr
                                    .as_ref()
                                    .is_some_and(|(id, _)| Some(id) != s.invite_id.as_ref())
                                {
                                    web.qr = None;
                                }
                                if web.status.as_ref().and_then(|old| old.pending.as_ref())
                                    != s.pending.as_ref()
                                {
                                    web.level = 0;
                                }
                                if s.origin.is_empty() {
                                    web.confirm = None;
                                }
                                web.status = Some(s);
                            }
                            Err(e) => {
                                web.status = None;
                                web.error = Some(e);
                            }
                        }
                        cx.notify();
                        web.status.is_some()
                    }),
                    Ok(true)
                ) {
                    break;
                }
                cx.background_executor().timer(Duration::from_secs(2)).await;
                next = Action::Refresh;
            }
        }));
    }
}

fn card() -> gpui::Div {
    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .rounded(rpx(RADIUS_CHROME))
        .border_1()
        .border_color(c::BORDER())
        .px(rpx(ROW_PX))
}
fn title(text: &'static str) -> gpui::Div {
    div()
        .pt(rpx(SPACE_LG))
        .text_size(rpx(TEXT_BRAND))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}
fn detail(text: impl Into<SharedString>) -> gpui::Div {
    div()
        .text_size(rpx(TEXT_SMALL))
        .text_color(c::FG_DIM())
        .child(text.into())
}
fn actions() -> gpui::Div {
    div().flex().flex_wrap().items_center().gap(rpx(SPACE_LG))
}

const LEVELS: [(&str, &str, &str); 3] = [
    (
        "view",
        "View only",
        "Read conversations and shared documents.",
    ),
    (
        "agents",
        "Agent access",
        "Also direct agents to edit files and run commands.",
    ),
    (
        "full",
        "Full access",
        "Also use terminals, files and Git directly.",
    ),
];

impl SettingsPanel {
    fn web_control(
        &self,
        id: impl Into<gpui::ElementId>,
        label: &'static str,
        selected: bool,
        cx: &Context<Self>,
        activate: impl Fn(&mut Self, &mut Context<Self>) + Clone + 'static,
    ) -> gpui::Stateful<gpui::Div> {
        let click = activate.clone();
        self.button(id, label, selected, !self.web.busy)
            .when(!self.web.busy, |b| {
                b.on_click(cx.listener(move |this, _, _, cx| click(this, cx)))
                    .on_key_down(cx.listener(
                        move |this, event: &gpui::KeyDownEvent, window, cx| {
                            if matches!(event.keystroke.key.as_str(), "enter" | "space")
                                && !event.is_held
                            {
                                window.prevent_default();
                                cx.stop_propagation();
                                activate(this, cx);
                            }
                        },
                    ))
            })
    }

    fn web_button(
        &self,
        id: impl Into<gpui::ElementId>,
        label: &'static str,
        action: Action,
        cx: &Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        self.web_control(id, label, false, cx, move |this, cx| {
            this.web_action(action.clone(), cx);
        })
        .child(label)
    }

    fn web_cancel(&self, cx: &Context<Self>) -> gpui::Stateful<gpui::Div> {
        self.web_control("web-cancel", "Cancel", false, cx, |this, cx| {
            this.web.confirm = None;
            cx.notify();
        })
        .child("Cancel")
    }

    pub(super) fn web_body(
        &self,
        window: &Window,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let web = &self.web;
        let mut body = div()
            .flex()
            .flex_col()
            .pt(rpx(SPACE_LG))
            .gap(rpx(SPACE_XL))
            .text_color(c::FG());
        if web.error.is_some() && crate::remote::local::pending_sessions().is_some() {
            return body
                .child(detail(
                    "Restart Grove to finish updating before managing web access.",
                ))
                .child(actions().child(self.restart_update(window, cx)));
        }
        if let Some(error) = &web.error {
            body = body.child(
                actions()
                    .child(detail(error.clone()).text_color(c::FORM_ERROR()))
                    .child(self.web_button("web-retry", "Refresh", Action::Refresh, cx)),
            );
        }
        let Some(s) = &web.status else {
            return body.when(web.error.is_none(), |b| {
                b.child(detail("Checking browser access…"))
            });
        };
        let enabled = !s.origin.is_empty();
        let workspaces = cx.global::<SettingsState>().store.workspaces.clone();
        let workspace = workspaces.name(workspaces.active).to_owned();
        let choices = components::boolean_choices(
            "web-enabled",
            "Web access",
            enabled,
            !web.busy,
            cx,
            move |this, value, _, cx| {
                if value == enabled {
                    this.web.confirm = None;
                    cx.notify();
                } else if value {
                    this.web_action(Action::Enable, cx);
                } else {
                    this.web.confirm = Some("stop".into());
                    cx.notify();
                }
            },
        );
        let mut settings = card().child(Self::setting_row(
            "Allow browser access",
            if enabled {
                "New devices need your approval."
            } else {
                "Opening Grove here turns access on."
            },
            choices,
        ));
        if web.confirm.as_deref() == Some("stop") {
            settings = settings.child(Self::setting_row(
                "Turn off web access?",
                "All browsers will disconnect. Grove stays open.",
                actions().child(self.web_cancel(cx)).child(self.web_button(
                    "web-stop",
                    "Turn off",
                    Action::Stop,
                    cx,
                )),
            ));
        }
        let mut tools = actions();
        if enabled {
            let origin = s.origin.clone();
            tools = tools.child(
                self.web_control(
                    "web-copy",
                    "Copy browser address",
                    false,
                    cx,
                    move |this, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(origin.clone()));
                        this.web.copied = true;
                        cx.notify();
                    },
                )
                .child(if web.copied { "Copied" } else { "Copy" }),
            );
        }
        let local = !enabled || s.local;
        let origin = s.origin.clone();
        tools = tools.child(
            components::form_action("web-open", "Open in browser", true, window, cx)
                .icon(
                    gpui_component::Icon::default()
                        .path("icons/external-link.svg")
                        .size(rpx(ICON_SM)),
                )
                .disabled(web.busy)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if local {
                        this.web_action(Action::Launch, cx);
                    } else {
                        cx.open_url(&origin);
                    }
                })),
        );
        let address = if enabled {
            s.origin.clone()
        } else {
            "Browser access is off".into()
        };
        settings = settings.child(
            Self::setting_row(
                if local {
                    "This computer"
                } else {
                    "Browser address"
                },
                address,
                tools,
            )
            .border_0(),
        );
        if local {
            settings = settings.child(
                detail(format!(
                    "Opens {workspace} with full access for up to 8 hours."
                ))
                .pb(rpx(ROW_PY)),
            );
        }
        body = body.child(settings);
        if !enabled {
            return body;
        }
        body = body.child(title("Connect another device"));
        if let Some(number) = &s.pending {
            if s.workspace != Some(s.active_workspace) || s.workspace != Some(workspaces.active) {
                body = body.child(card().py(rpx(ROW_PY)).child(detail(
                    "Switch to the requesting workspace to review this device.",
                )));
            } else {
                let name = s.pending_name.as_deref().unwrap_or("Browser");
                let explanation = format!(
                    "Check that {number} matches the number on your device. Access lasts 8 hours."
                );
                let mut request = card()
                    .py(rpx(ROW_PY))
                    .gap(rpx(SPACE_LG))
                    .child(format!("{name} wants access to {workspace}"))
                    .child(detail(explanation));
                for (index, (_, label, description)) in LEVELS.iter().enumerate() {
                    request = request.child(
                        self.web_control(
                            ("web-level", index),
                            label,
                            index == web.level,
                            cx,
                            move |this, cx| {
                                this.web.level = index;
                                cx.notify();
                            },
                        )
                        .h_auto()
                        .py(rpx(SPACE_LG))
                        .child(div().size(rpx(ICON_MD)).when(index == web.level, |slot| {
                            slot.child(crate::icons::icon("check", ICON_MD, c::FG()))
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(rpx(SPACE_SM))
                                .child(*label)
                                .child(detail(*description)),
                        ),
                    );
                }
                let (level, label, _) = LEVELS[web.level];
                let approval = Action::Respond(number.clone(), Some(level));
                body = body.child(
                    request.child(
                        actions()
                            .justify_between()
                            .child(self.web_button(
                                "web-deny",
                                "Deny",
                                Action::Respond(number.clone(), None),
                                cx,
                            ))
                            .child(
                                components::form_action(
                                    "web-allow",
                                    format!("Allow {}", label.to_lowercase()),
                                    true,
                                    window,
                                    cx,
                                )
                                .icon(
                                    gpui_component::Icon::default()
                                        .path("icons/check.svg")
                                        .size(rpx(ICON_SM)),
                                )
                                .disabled(web.busy)
                                .on_click(cx.listener(
                                    move |this, _, _, cx| this.web_action(approval.clone(), cx),
                                )),
                            ),
                    ),
                );
            }
        } else if s.network {
            let mut scan = actions()
                .gap(rpx(SPACE_20))
                .when(compact, gpui::Styled::flex_col);
            let mut instructions = div()
                .flex()
                .flex_col()
                .gap(rpx(SPACE_LG))
                .min_w_0()
                .when(!compact, gpui::Styled::flex_1);
            if let Some((_, image)) = &web.qr {
                const QR_SIZE: f32 = 130.;
                scan = scan.child(gpui::img(image.clone()).size(rpx(QR_SIZE)).flex_shrink_0());
                instructions = instructions
                    .child("Scan with your phone’s camera")
                    .child(detail(format!(
                        "Approve the request here to share {workspace}. Code expires in {}:{:02}.",
                        s.invite_seconds_left / 60,
                        s.invite_seconds_left % 60
                    )));
            } else {
                instructions=instructions.child("Pair with a QR code").child(detail(format!("Use a device that can reach this HTTPS address. Review the request here before sharing {workspace}.")));
            }
            body = body.child(
                card()
                    .py(rpx(SPACE_3XL))
                    .child(
                        scan.child(instructions.child(actions().child(self.web_button(
                            "web-invite",
                            if web.qr.is_some() {
                                "New QR code"
                            } else {
                                "Show QR code"
                            },
                            Action::Invite,
                            cx,
                        )))),
                    ),
            );
        } else {
            body=body.child(card().py(rpx(ROW_PY)).gap(rpx(SPACE_SM)).child("Only available on this computer").child(detail("To pair a phone, start Grove’s web server on a private network with a trusted HTTPS certificate.")));
        }
        let mut rows = card();
        if s.sessions.is_empty() {
            rows = rows.child(detail("No browsers connected.").py(rpx(ROW_PY)));
        }
        for (i, session) in s.sessions.iter().enumerate() {
            let id = session.id.clone();
            let level = match session.access {
                Access::View => "View only",
                Access::Agents => "Agent access",
                Access::Development => "Full access",
            };
            let minutes = session.seconds_left.div_ceil(60);
            let remaining = match minutes {
                0 => "<1m".to_string(),
                1..60 => format!("{minutes}m"),
                n if n % 60 == 0 => format!("{}h", n / 60),
                n => format!("{}h {}m", n / 60, n % 60),
            };
            let confirm = web.confirm.as_ref() == Some(&id);
            let controls = if confirm {
                actions().child(self.web_cancel(cx)).child(self.web_button(
                    ("web-disconnect", i),
                    "Disconnect",
                    Action::Revoke(id),
                    cx,
                ))
            } else {
                actions()
                    .child(detail("Connected").text_color(c::STATUS_SUCCESS()))
                    .child(
                        self.web_control(
                            ("web-revoke", i),
                            "Revoke browser access",
                            false,
                            cx,
                            move |this, cx| {
                                this.web.confirm = Some(id.clone());
                                cx.notify();
                            },
                        )
                        .child("Revoke"),
                    )
            };
            rows = rows.child(
                Self::setting_row(
                    actions()
                        .child(crate::icons::icon("monitor", ICON_MD, c::FG_DIM()))
                        .child(session.name.clone()),
                    format!(
                        "{} · {level} · {remaining} left",
                        workspaces.name(session.workspace)
                    ),
                    controls,
                )
                .when(i + 1 == s.sessions.len(), gpui::Styled::border_0),
            );
        }
        body.child(title("Connected browsers")).child(rows)
    }
}
