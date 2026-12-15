//! Session history stays scoped to the active remote checkout. A list request
//! never starts a provider. Only an explicit Reopen may do so.
use super::*;
use crate::remote::archive::{Request as History, PAGE};
use gpui_component::Disableable as _;

impl Machines {
    pub(super) fn render_archive(&self, w: &Window, cx: &Context<Self>) -> gpui::Div {
        let busy = !self.online
            || self.pending.is_some()
            || self.draft.is_some()
            || self.confirm.is_some();
        let mut index = 0usize;
        let mut button = |label: &'static str, request: History| {
            index += 1;
            let target = self.target.clone();
            form_action(("remote-archive", index), label, false, w, cx)
                .icon(gpui_component::Icon::default().path(match label {
                    "Refresh" => "icons/refresh.svg",
                    "Reopen" => "icons/restore.svg",
                    "Previous" => "icons/arrow-left.svg",
                    _ => "icons/arrow-right.svg",
                }))
                .disabled(busy)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !this.matches_session(&target)
                        || this.draft.is_some()
                        || this.confirm.is_some()
                    {
                        return;
                    }
                    if let Err(e) = this.send(Op::Archive(request.clone())) {
                        this.status = e.to_string();
                    }
                    cx.notify()
                }))
        };
        let mut section = render::panel().child(render::heading("Session history"));
        if let Some(Op::Archive(History::List(_))) = self.pending.as_ref() {
            section = section.child(feedback::working(
                "remote-archive-list",
                "Loading closed sessions…",
                cx,
            ));
        }
        let Some(page) = &self.archive else {
            return section.child(button("Show closed sessions", History::List(0)));
        };
        if page.rows.is_empty() {
            section = section.child(render::note("No closed sessions for this checkout"));
        }
        for row in &page.rows {
            section = section.child(
                div()
                    .flex()
                    .items_center()
                    .gap(rpx(SPACE_SM))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(rpx(TEXT_SMALL))
                            .line_clamp(2)
                            .text_ellipsis()
                            .child(row.label.clone()),
                    )
                    .when(matches!(&self.pending, Some(Op::Archive(History::Reopen(token))) if token == &row.token), |d| {
                        d.child(feedback::working("remote-archive-reopen", "Reopening session…", cx))
                    })
                    .child(button("Reopen", History::Reopen(row.token.clone()))),
            );
        }
        let mut navigation = div()
            .flex()
            .gap(rpx(SPACE_SM))
            .flex_wrap()
            .child(button("Refresh", History::List(0)));
        if page.offset > 0 {
            navigation = navigation.child(button(
                "Previous",
                History::List(page.offset.saturating_sub(PAGE)),
            ));
        }
        if page.more {
            navigation = navigation.child(button(
                "Next",
                History::List(page.offset.saturating_add(PAGE)),
            ));
        }
        section.child(navigation)
    }
}
