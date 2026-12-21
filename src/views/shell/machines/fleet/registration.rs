//! Existing Git checkouts are resolved by the granted host, never by a local file dialog.
use super::*;
use gpui_component::Disableable;

pub(super) struct Registration {
    key: String,
    generation: String,
    workspace: String,
    description: String,
    pub(super) path: Entity<InputState>,
    name: Entity<InputState>,
    error: Option<String>,
    previous: Option<FocusHandle>,
    waiting: bool,
    cancel: FocusHandle,
    confirm: FocusHandle,
}

impl Fleet {
    pub(super) fn open_registration(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = self.clients.get(key) else {
            return;
        };
        let p = panel.read(cx);
        if !p.online || p.access != Access::Development || !p.state.project_registration {
            return;
        }
        let description = format!(
            "Share an existing Git checkout on {} with the {} workspace.",
            self.name(key, cx),
            p.state.workspace
        );
        let previous = w.focused(cx);
        let generation = p.state.generation.clone();
        let workspace = p.state.workspace_identity.clone();
        let path = cx.new(|cx| InputState::new(w, cx).placeholder("Absolute path on the host"));
        let name = cx.new(|cx| InputState::new(w, cx).placeholder("Use folder name"));
        path.read(cx).focus_handle(cx).focus(w, cx);
        self.registration = Some(cx.new(|cx| Registration {
            cancel: cx.focus_handle(),
            confirm: cx.focus_handle(),
            key: key.into(),
            workspace,
            generation,
            description,
            path,
            name,
            error: None,
            previous,
            waiting: false,
        }));
        cx.notify();
    }
}

impl Registration {
    fn close(&self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(h) = fleet(cx) {
            h.update(cx, |f, cx| {
                f.registration = None;
                cx.notify();
            });
        }
        if let Some(f) = &self.previous {
            f.focus(w, cx);
        }
    }
    fn submit(&mut self, cx: &mut Context<Self>) {
        if self.waiting {
            return;
        }
        let result = (|| -> Result<()> {
            let path = self.path.read(cx).value().trim().to_owned();
            ensure!(!path.is_empty(), "Enter the checkout path on the host.");
            let name = self.name.read(cx).value().trim().to_owned();
            let h = fleet(cx).context("Computer unavailable")?;
            let f = h.read(cx);
            ensure!(f.selected.as_ref() == Some(&self.key), "Computer changed");
            let p = f
                .clients
                .get(&self.key)
                .context("Computer removed")?
                .clone();
            p.update(cx, |p, cx| {
                ensure!(
                    p.access == Access::Development
                        && p.state.project_registration
                        && p.state.workspace_identity == self.workspace
                        && p.state.generation == self.generation,
                    "Access or workspace changed. Reopen Add project."
                );
                let target = Target {
                    generation: self.generation.clone(),
                    ..Default::default()
                };
                p.send_to(
                    &target,
                    Op::RegisterProject {
                        workspace: self.workspace.clone(),
                        name,
                        path,
                    },
                )?;
                cx.notify();
                Ok(())
            })
        })();
        self.waiting = result.is_ok();
        self.error = result.err().map(|e| e.to_string());
        cx.notify();
    }
}
pub(in crate::views::shell::machines) fn reply(
    key: &str,
    response: &Response,
    w: &mut Window,
    cx: &mut App,
) {
    let Some(h) = fleet(cx) else { return };
    let Some(form) = h.read(cx).registration.clone() else {
        return;
    };
    form.update(cx, |r, cx| {
        if r.key != key || !r.waiting {
            return;
        }
        match response {
            Response::Done(root) if !root.starts_with("Previous action") => {
                h.update(cx, |f, cx| {
                    let choice = f.choices.entry(key.into()).or_default();
                    choice.project(root.clone());
                    f.note.clear();
                    cx.notify();
                });
                r.close(w, cx);
            }
            Response::Error(message) => {
                r.waiting = false;
                r.error = Some(message.clone());
                cx.notify();
            }
            _ => {
                r.waiting = false;
                r.error = Some(
                    "Registration not confirmed. Check the project list before retrying.".into(),
                );
                cx.notify();
            }
        }
    });
}

impl Render for Registration {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let size = w.viewport_size();
        let card = div()
            .id("host-add-project")
            .w(rpx(MODAL_W_MD))
            .max_w_full()
            .p(rpx(SPACE_3XL))
            .flex()
            .flex_col()
            .gap(rpx(SPACE_LG))
            .rounded(rpx(RADIUS_PANEL))
            .bg(c::SURFACE_RAISED())
            .border_1()
            .border_color(c::BORDER())
            .text_color(c::FG())
            .text_size(rpx(TEXT_BODY))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(div().text_size(rpx(TEXT_TITLE)).child("Add project"))
            .child(
                div()
                    .text_size(rpx(TEXT_SMALL))
                    .text_color(c::FG_DIM())
                    .child(self.description.clone()),
            )
            .child(form_field(
                "host-project-path",
                "Checkout folder",
                &self.path,
                None,
                w,
                cx,
            ))
            .child(form_field(
                "host-project-name",
                "Project name (optional)",
                &self.name,
                None,
                w,
                cx,
            ))
            .when_some(self.error.clone(), |d, e| {
                d.child(div().text_color(c::STATUS_WARNING()).child(e))
            })
            .child(
                form_actions()
                    .child(div().flex_1())
                    .child(
                        components::form_action(
                            "host-project-cancel",
                            if self.waiting { "Close" } else { "Cancel" },
                            false,
                            w,
                            cx,
                        )
                        .icon(gpui_component::Icon::default().path("icons/close.svg"))
                        .with_focus_handle(self.cancel.clone())
                        .on_click(cx.listener(|r, _, w, cx| r.close(w, cx))),
                    )
                    .child(
                        components::form_action(
                            "host-project-submit",
                            if self.waiting {
                                "Adding…"
                            } else {
                                "Add project"
                            },
                            true,
                            w,
                            cx,
                        )
                        .icon(gpui_component::Icon::default().path("icons/plus.svg"))
                        .with_focus_handle(self.confirm.clone())
                        .disabled(self.waiting)
                        .on_click(cx.listener(|r, _, _, cx| r.submit(cx))),
                    ),
            );
        let overlay = div()
            .id("host-registration")
            .role(gpui::Role::Dialog)
            .aria_label("Add project")
            .w(size.width)
            .h(size.height)
            .p(rpx(SPACE_LG))
            .occlude()
            .bg(c::SCRIM())
            .flex()
            .items_center()
            .justify_center()
            .capture_key_down(cx.listener(|r, e: &gpui::KeyDownEvent, w, cx| {
                let key = &e.keystroke;
                if key.modifiers.control || key.modifiers.platform {
                    if matches!(
                        key.key.as_str(),
                        "a" | "c"
                            | "v"
                            | "x"
                            | "z"
                            | "y"
                            | "left"
                            | "right"
                            | "up"
                            | "down"
                            | "home"
                            | "end"
                            | "backspace"
                            | "delete"
                    ) {
                        return;
                    }
                } else {
                    match key.key.as_str() {
                        "escape" => r.close(w, cx),
                        "tab" => {
                            let mut order = vec![
                                r.path.read(cx).focus_handle(cx),
                                r.name.read(cx).focus_handle(cx),
                                r.cancel.clone(),
                            ];
                            if !r.waiting {
                                order.push(r.confirm.clone());
                            }
                            let current = order.iter().position(|h| h.is_focused(w));
                            let n = order.len();
                            let next = if key.modifiers.shift {
                                current.map_or(n - 1, |i| (i + n - 1) % n)
                            } else {
                                current.map_or(0, |i| (i + 1) % n)
                            };
                            order[next].focus(w, cx);
                        }
                        "enter" | "space" if r.cancel.is_focused(w) => r.close(w, cx),
                        "enter" => r.submit(cx),
                        "space" if r.confirm.is_focused(w) => r.submit(cx),
                        _ => return,
                    }
                }
                w.prevent_default();
                cx.stop_propagation();
            }))
            .child(card);
        gpui::anchored()
            .position_mode(gpui::AnchoredPositionMode::Window)
            .anchor(gpui::Anchor::TopLeft)
            .position(gpui::point(gpui::px(0.), gpui::px(0.)))
            .child(overlay)
    }
}
