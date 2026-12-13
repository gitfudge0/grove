use super::*;
use gpui::Div;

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
impl Render for Machines {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let host = &self.service.read(cx).host;

        let button = |glyph: &'static str, label: String, action: Ui, primary: bool| {
            let identity = match &action {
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
                    this.status = e.to_string()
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
        let mut page = div()
            .w_full()
            .max_w(rpx(MODAL_W_LG * 1.5))
            .mx_auto()
            .p(rpx(SPACE_3XL))
            .flex()
            .flex_col()
            .gap(rpx(SPACE_2XL));
        if local {
            let mut saved = panel().child(heading("Saved machines"));
            if host.book.hosts.is_empty() {
                saved = saved.child(note("Pair a machine below to open its workspace here."));
            }
            for (key, routes) in &host.book.hosts {
                saved = saved.child(
                    row()
                        .child(b!(
                            "window-maximize",
                            routes.join(" · "),
                            Ui::Open(key.clone())
                        ))
                        .child(note(key.chars().take(8).collect::<String>()))
                        .child(b!("plus", "Add route", Ui::Route(key.clone())))
                        .child(b!("trash", "Forget", Ui::Forget(key.clone()))),
                );
            }
            let instructions = "Enter the host address and port, or use ssh:alias with an existing SSH key. Copy an invitation on the host.";
            let add = panel()
                .child(heading("Add machine"))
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
                    None,
                    w,
                    cx,
                ))
                .child(row().child(button("plus", "Connect".into(), Ui::Pair, true)));
            page = page.child(saved).child(add);
            let ws = &cx
                .global::<crate::settings::SettingsState>()
                .store
                .workspaces;
            let mut sharing = panel().child(heading(format!(
                "Share this machine · {}",
                ws.name(ws.active)
            )));
            if host.listener.is_some() {
                let warning = "Copy a private invitation. Anyone with it can pair once within five minutes. Agent control can modify files. Development also grants shell and Git access as your OS user.";
                let grants = row()
                    .child(b!("copy", "View only", Ui::Invite(Access::View)))
                    .child(b!("copy", "Control agents", Ui::Invite(Access::Agents)))
                    .child(b!("copy", "Development", Ui::Invite(Access::Development)));
                sharing = sharing
                    .child(row().child(note("Sharing enabled")).child(b!(
                        "close",
                        "Stop sharing",
                        Ui::Disable
                    )))
                    .child(note(warning))
                    .child(grants);
            } else {
                let instructions = "Sharing is off. Enable SSH forwarding only, or also accept encrypted direct connections on port 47219. Previously paired devices regain access when sharing resumes.";
                sharing = sharing.child(note(instructions)).child(
                    row()
                        .child(b!("lock", "Enable SSH", Ui::Share(false)))
                        .child(b!(
                            "window-maximize",
                            "Enable SSH and direct",
                            Ui::Share(true)
                        )),
                );
            }
            for (peer, g) in &host.book.grants {
                sharing = sharing.child(
                    row()
                        .child(note(format!(
                            "{} · {} · {:?}",
                            peer.chars().take(8).collect::<String>(),
                            ws.name(g.workspace),
                            g.access
                        )))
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
        } else {
            let s = &self.state;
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
            if self.online {
                page = page
                    .child(heading(format!("{} · {:?}", s.workspace, self.access)))
                    .child(sessions);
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
                        .child(heading(format!("Confirm on {}", self.route)))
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
            if self.target.session != 0 {
                let mut content = panel().child(
                    div()
                        .id("remote-output")
                        .max_h(rpx(MODAL_SCROLL_MAX_H))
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
                if let Some((epoch, id, details)) = s.approval.as_ref().filter(|_| ready) {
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
            if self.access != Access::View {
                page = page.child(form_field(
                    "remote-composer",
                    if s.terminal {
                        "Terminal input"
                    } else {
                        "Message or answer"
                    },
                    &self.input,
                    None,
                    w,
                    cx,
                ));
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
                            actions =
                                actions.child(b!("play", name, Ui::Call(Op::Script(id.clone()))));
                        }
                    }
                    page = page.child(actions);
                    if self.access == Access::Development {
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
                        page = page.child(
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
            if let Some(result) = &self.result {
                page = page.child(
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
                    if self.separate { "Close" } else { "Back" },
                    Ui::Back
                ))
                .child(heading("Machines"))
                .child(b!("window-maximize", "New window", Ui::Window));
        } else {
            header = header
                .child(b!("arrow-left", "Disconnect", Ui::Disconnect))
                .child(heading(format!(
                    "Remote · {} · {}",
                    if self.route.is_empty() {
                        "Connecting"
                    } else {
                        &self.route
                    },
                    if self.online { "Connected" } else { "Offline" }
                )));
        }
        if !self.status.is_empty() {
            header = header.child(note(self.status.clone()));
        }
        div()
            .size_full()
            .bg(c::BG())
            .text_color(c::FG())
            .text_size(rpx(TEXT_BODY))
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, w, cx| {
                if e.keystroke.key == "escape" && !this.keyboard.is_focused(w) {
                    let action = if this.confirm.is_some() {
                        Ui::Cancel
                    } else if this.key.is_empty() {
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
                    .id("machines-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(page),
            )
    }
}
