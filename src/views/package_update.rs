//! Make the decision before mounting a workspace or accepting new input.
use super::{components::form_action, rpx, shell::Shell, tokens::*};
use crate::{remote::local, theme as c};
use gpui::{div, prelude::*, App, Context, FocusHandle, FontWeight, Window};
use gpui_component::{Disableable, Root};

pub(crate) fn startup(window: &mut Window, cx: &mut Context<Root>) -> Root {
    if let Some(sessions) = local::pending_sessions() {
        let gate = cx.new(|cx| Update {
            sessions,
            later: cx.focus_handle(),
            restart: cx.focus_handle(),
            busy: false,
            error: None,
        });
        window.focus(&gate.read(cx).later.clone(), cx);
        return Root::new(gate, window, cx).bordered(false);
    }
    workspace(window, cx)
}

fn workspace(window: &mut Window, cx: &mut Context<Root>) -> Root {
    let shell = cx.new(|cx| Shell::new(window, cx));
    window.focus(&gpui::Focusable::focus_handle(shell.read(cx), cx), cx);
    Root::new(shell, window, cx)
        .bordered(false)
        .bg(c::alpha(c::BG(), 0.0))
}

struct Update {
    sessions: usize,
    later: FocusHandle,
    restart: FocusHandle,
    busy: bool,
    error: Option<String>,
}

impl Update {
    fn later(&self, window: &mut Window, cx: &mut App) {
        if self.error.is_some() {
            cx.quit();
        } else if !self.busy {
            window.replace_root(cx, workspace);
        }
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if self.error.is_some() {
            // A failed handover may already have retired the old process.
            // Probe again on launch, never replay an old confirmation.
            cx.restart();
            return;
        }
        self.busy = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx.background_spawn(async { local::finish_update() }).await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(()) => {
                    window.replace_root(cx, workspace);
                }
                Err(error) => {
                    this.busy = false;
                    this.error = Some(format!("{error:#}"));
                    window.focus(&this.later, cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

impl Render for Update {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = if self.busy {
            "Updating Grove…"
        } else if self.error.is_some() {
            "Grove needs to reopen"
        } else {
            "Restart Grove to finish updating?"
        };
        let count = match self.sessions {
            0 => String::new(),
            1 => "1 session is open. ".into(),
            n => format!("{n} sessions are open. "),
        };
        let detail = self.error.clone().unwrap_or_else(|| if self.busy {
            "Restoring your workspace and connection settings…".into()
        } else {
            format!("{count}Restarting stops running agents and terminals across all windows and disconnects other devices. Saved conversations stay available. Supported browsers reconnect automatically.")
        });
        let label = if self.error.is_some() {
            "Reopen Grove"
        } else {
            "Restart and update"
        };
        div()
            .size_full()
            .bg(c::BG_RAIL())
            .flex()
            .items_center()
            .justify_center()
            .font_family(crate::fonts::UI_FAMILY)
            .text_color(c::FG())
            .p(rpx(SPACE_3XL))
            .capture_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if this.busy || event.is_held {
                    return;
                }
                match event.keystroke.key.as_str() {
                    "escape" => this.later(window, cx),
                    "tab" => window.focus(
                        if this.later.is_focused(window) {
                            &this.restart
                        } else {
                            &this.later
                        },
                        cx,
                    ),
                    "enter" | "space" if this.restart.is_focused(window) => {
                        this.confirm(window, cx);
                    }
                    "enter" | "space" if this.later.is_focused(window) => this.later(window, cx),
                    _ => return,
                }
                cx.stop_propagation();
                window.prevent_default();
            }))
            .child(
                div()
                    .id("package-update")
                    .w_full()
                    .max_w(rpx(MODAL_W_SM))
                    .max_h_full()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(rpx(SPACE_3XL))
                    .p(rpx(SPACE_20))
                    .bg(c::BG())
                    .rounded(rpx(RADIUS_PANEL))
                    .border_1()
                    .border_color(c::BORDER())
                    .child(
                        div()
                            .text_size(rpx(TEXT_TITLE))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(rpx(TEXT_BODY))
                            .text_color(c::FG_DIM())
                            .child(detail),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(rpx(SPACE_LG))
                            .justify_end()
                            .child(
                                form_action(
                                    "package-later",
                                    if self.error.is_some() {
                                        "Quit"
                                    } else {
                                        "Later"
                                    },
                                    false,
                                    window,
                                    cx,
                                )
                                .with_focus_handle(self.later.clone())
                                .icon(gpui_component::Icon::default().path("icons/history.svg"))
                                .disabled(self.busy)
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.later(window, cx)),
                                ),
                            )
                            .child(
                                form_action("package-restart", label, true, window, cx)
                                    .with_focus_handle(self.restart.clone())
                                    .icon(gpui_component::Icon::default().path("icons/restart.svg"))
                                    .disabled(self.busy)
                                    .on_click(
                                        cx.listener(|this, _, window, cx| this.confirm(window, cx)),
                                    ),
                            ),
                    ),
            )
    }
}
