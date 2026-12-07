//! Both sharing entry points pin a publication before opening the publisher window.
use super::{components::transcript_action, rpx, tokens::*};
use crate::theme as c;
use gpui::{
    div, prelude::*, App, Bounds, ClipboardItem, Context, Window, WindowBounds, WindowOptions,
};
use grove_core::{
    sharing::{Config, Session, Share},
    visuals::Reference,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

pub(crate) fn open(selection: Option<Reference>, cx: &mut App) {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            gpui::size(gpui::px(540.), gpui::px(430.)),
            cx,
        ))),
        ..Default::default()
    };
    if let Err(error) = cx.open_window(options, move |window, cx| {
        window.set_window_title(if selection.is_some() {
            "Share artifact"
        } else {
            "Shared links"
        });
        let panel = cx.new(|cx| {
            let mut panel = Panel {
                cancelled: Arc::new(AtomicBool::new(false)),
                selection,
                session: None,
                links: Vec::new(),
                busy: None,
                error: None,
                message: None,
                revoke: None,
                listed: false,
            };
            panel.load(cx);
            panel
        });
        cx.new(|cx| gpui_component::Root::new(panel, window, cx))
    }) {
        tracing::warn!("Could not open artifact sharing window: {error}");
    }
}

fn revision_label(id: &str) -> String {
    format!("Revision {}", id.chars().take(12).collect::<String>())
}

struct Panel {
    cancelled: Arc<AtomicBool>,
    selection: Option<Reference>,
    session: Option<Session>,
    links: Vec<Share>,
    busy: Option<&'static str>,
    error: Option<String>,
    message: Option<String>,
    revoke: Option<Share>,
    listed: bool,
}
impl Drop for Panel {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}
impl Panel {
    fn work<T: Send + 'static>(
        &mut self,
        label: &'static str,
        job: impl FnOnce() -> Result<T, String> + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.busy = Some(label);
        self.error = None;
        self.message = None;
        cx.notify();
        let job = cx.background_spawn(async move { job() });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = None;
                match result {
                    Ok(value) => done(this, value, cx),
                    Err(error) => this.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn load(&mut self, cx: &mut Context<Self>) {
        self.work(
            "Checking sign-in…",
            || Config::load()?.session(),
            |this, session, cx| {
                this.session = session;
                this.list(cx);
            },
            cx,
        )
    }
    fn sign_in(&mut self, cx: &mut Context<Self>) {
        self.work(
            "Opening sign-in…",
            || Config::load()?.authorize(),
            |this, authorization, cx| {
                cx.open_url(authorization.url.as_str());
                let cancelled = this.cancelled.clone();
                this.work(
                    "Finish signing in through your browser…",
                    move || authorization.finish(&cancelled),
                    |this, session, cx| {
                        this.revoke = None;
                        this.session = Some(session);
                        this.list(cx);
                    },
                    cx,
                );
            },
            cx,
        );
    }
    fn list(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        self.listed = false;
        self.work(
            "Loading shared links…",
            move || session.list(),
            |this, links, _| {
                this.links = links;
                this.listed = true;
            },
            cx,
        )
    }
    fn publish(&mut self, cx: &mut Context<Self>) {
        let Some((reference, session)) = self.selection.clone().zip(self.session.clone()) else {
            return;
        };
        self.work(
            "Creating link…",
            move || session.publish(&reference),
            |this, share, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(share.url.clone()));
                this.links.push(share);
                this.message = Some("Link copied.".into());
            },
            cx,
        );
    }
    fn revoke(&mut self, cx: &mut Context<Self>) {
        let Some((share, session)) = self.revoke.clone().zip(self.session.clone()) else {
            return;
        };
        let id = share.id.clone();
        self.work(
            "Revoking link…",
            move || session.revoke(&share),
            move |this, (), _| {
                this.links.retain(|s| s.id != id);
                this.revoke = None;
                this.message = Some("Link revoked.".into());
            },
            cx,
        );
    }
}
impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div()
            .id("share-artifact-panel")
            .size_full()
            .overflow_y_scroll()
            .bg(c::BG())
            .text_color(c::FG())
            .p(rpx(SPACE_20))
            .flex()
            .flex_col()
            .gap(rpx(SPACE_LG))
            .child(
                div()
                    .text_size(rpx(TEXT_DISPLAY))
                    .child(if self.selection.is_some() {
                        "Share artifact"
                    } else {
                        "Shared links"
                    }),
            );
        if let Some(s) = &self.selection {
            body = body
                .child(div().child(s.title.clone()))
                .child(
                    div()
                        .text_size(rpx(TEXT_SMALL))
                        .text_color(c::FG_DIM())
                        .child(revision_label(&s.revision_id)),
                )
                .child("Anyone with the link can view and forward this revision.");
        }
        if let Some(message) = &self.message {
            body = body.child(div().text_color(c::FG_DIM()).child(message.clone()));
        }
        if let Some(error) = &self.error {
            body = body.child(div().text_color(c::FORM_ERROR()).child(error.clone()));
        }
        if let Some(busy) = self.busy {
            return body.child(busy);
        }
        if !self.listed && self.session.is_none() {
            return body.child(
                transcript_action("publisher-sign-in", "Sign in to share", true, window, cx)
                    .icon(
                        gpui_component::Icon::default()
                            .path("icons/external-link.svg")
                            .size(rpx(ICON_SM)),
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.sign_in(cx))),
            );
        }
        if self.error.is_some() {
            body = body.child(
                transcript_action("share-reauth", "Sign in again", false, window, cx)
                    .icon(
                        gpui_component::Icon::default()
                            .path("icons/external-link.svg")
                            .size(rpx(ICON_SM)),
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.sign_in(cx))),
            );
        }
        if !self.listed {
            return body.child(
                transcript_action("retry-list", "Retry", false, window, cx)
                    .icon(
                        gpui_component::Icon::default()
                            .path("icons/refresh.svg")
                            .size(rpx(ICON_SM)),
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.list(cx))),
            );
        }
        if let Some(share) = &self.revoke {
            return body
                .child(format!(
                    "Revoke the link to {}? Previously saved copies remain available.",
                    share.title
                ))
                .child(
                    transcript_action("confirm-revoke", "Revoke link", true, window, cx)
                        .icon(
                            gpui_component::Icon::default()
                                .path("icons/trash.svg")
                                .size(rpx(ICON_SM)),
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.revoke(cx))),
                )
                .child(
                    transcript_action("cancel-revoke", "Cancel", false, window, cx)
                        .icon(
                            gpui_component::Icon::default()
                                .path("icons/close.svg")
                                .size(rpx(ICON_SM)),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.revoke = None;
                            cx.notify();
                        })),
                );
        }
        let links = self.links.iter().filter(|l| {
            self.selection
                .as_ref()
                .is_none_or(|s| s.publication_id == l.publication_id)
        });
        let mut count = 0;
        for (index, share) in links.enumerate() {
            count += 1;
            let url = share.url.clone();
            let revoke = share.clone();
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(rpx(SPACE_SM))
                    .when(self.selection.is_none(), |d| {
                        d.child(share.title.clone()).child(
                            div()
                                .text_size(rpx(TEXT_SMALL))
                                .text_color(c::FG_DIM())
                                .child(revision_label(&share.publication_id)),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .gap(rpx(SPACE_LG))
                            .child(
                                transcript_action(
                                    ("copy-link", index),
                                    "Copy link",
                                    false,
                                    window,
                                    cx,
                                )
                                .icon(
                                    gpui_component::Icon::default()
                                        .path("icons/copy.svg")
                                        .size(rpx(ICON_SM)),
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            url.clone(),
                                        ));
                                        this.message = Some("Link copied.".into());
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                transcript_action(
                                    ("revoke-link", index),
                                    "Revoke link",
                                    false,
                                    window,
                                    cx,
                                )
                                .icon(
                                    gpui_component::Icon::default()
                                        .path("icons/trash.svg")
                                        .size(rpx(ICON_SM)),
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.revoke = Some(revoke.clone());
                                        cx.notify();
                                    },
                                )),
                            ),
                    ),
            );
        }
        if count == 0 {
            if self.selection.is_some() {
                body = body.child(
                    transcript_action("create-share", "Create link", true, window, cx)
                        .icon(
                            gpui_component::Icon::default()
                                .path("icons/external-link.svg")
                                .size(rpx(ICON_SM)),
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.publish(cx))),
                );
            } else {
                body = body.child("You have no active shared links.");
            }
        }
        body
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires the macOS Metal renderer and an isolated screenshot directory"]
    fn capture_native_share_states() {
        let dir = std::path::PathBuf::from(
            std::env::var_os("GROVE_SHARE_CAPTURE_DIR").expect("isolated output directory"),
        );
        let mut cx = gpui::HeadlessAppContext::with_platform(
            gpui_platform::current_platform(true).text_system(),
            Arc::new(crate::assets::Assets),
            gpui_platform::current_headless_renderer,
        );
        cx.update(|cx| {
            gpui_component::init(cx);
            crate::fonts::register(cx).unwrap();
            grove_core::theme::set_by_name("grove-dark");
            c::sync_component_theme(cx);
            cx.set_global(crate::zoom::ZoomState::new(1.));
        });
        let reference = Reference {
            title: "Quarterly revenue by region".into(),
            scope: "scope".into(),
            publication_id: "publication".into(),
            item_id: "item".into(),
            turn_id: "turn".into(),
            visual_id: "visual".into(),
            revision_id: "r3".into(),
            source_digest: "digest".into(),
            presentation: Default::default(),
        };
        let share = Share {
            title: reference.title.clone(),
            publication_id: reference.publication_id.clone(),
            url: "https://example.org/s/fixture".into(),
            id: "fixture".into(),
        };
        let mut panel = None;
        let window = cx
            .open_window(gpui::size(gpui::px(400.), gpui::px(420.)), |window, cx| {
                let view = cx.new(|_| Panel {
                    selection: Some(reference),
                    session: None,
                    links: vec![],
                    busy: None,
                    error: None,
                    message: None,
                    revoke: None,
                    listed: false,
                    cancelled: Arc::new(AtomicBool::new(false)),
                });
                panel = Some(view.clone());
                cx.new(|cx| gpui_component::Root::new(view, window, cx))
            })
            .unwrap();
        let panel = panel.unwrap();
        for state in [
            "sign-in", "publish", "working", "error", "active", "confirm", "revoked", "manager",
        ] {
            cx.update(|cx| {
                panel.update(cx, |this, cx| {
                    this.busy = None;
                    this.error = None;
                    this.listed = state != "sign-in";
                    match state {
                        "working" => this.busy = Some("Creating link…"),
                        "error" => this.error = Some(
                            "Could not reach the sharing service. Check your connection and retry."
                                .into(),
                        ),
                        "active" => this.links = vec![share.clone()],
                        "confirm" => this.revoke = Some(share.clone()),
                        "revoked" => {
                            this.revoke = None;
                            this.links.clear();
                            this.message = Some("Link revoked.".into());
                        }
                        "manager" => {
                            this.selection = None;
                            this.message = None;
                            this.links = vec![share.clone()];
                        }
                        _ => {}
                    }
                    cx.notify();
                })
            });
            cx.run_until_parked();
            cx.update_window(window.into(), |_, window, cx| {
                let _ = window.draw(cx);
            })
            .unwrap();
            cx.capture_screenshot(window.into())
                .unwrap()
                .save(dir.join(format!("{state}.png")))
                .unwrap();
        }
    }
}
