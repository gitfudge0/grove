//! Home has no remote session. Keep its read-only snapshot separate from
//! local checkout operations and the host's active conversation.
use super::*;

pub(super) struct Changes {
    checkout: fleet::HomeCheckout,
    result: Option<Result<crate::remote::CheckoutPage, ()>>,
    refresh: Option<gpui::Task<()>>,
}

fn detail(text: impl Into<SharedString>) -> gpui::Div {
    div()
        .px(rpx(SPACE_2XL))
        .py(rpx(SPACE_XS))
        .text_size(rpx(TEXT_SMALL))
        .text_color(c::FG_DIM())
        .truncate()
        .child(text.into())
}

impl Sidebar {
    pub(super) fn render_remote_home(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut body = div()
            .flex()
            .flex_col()
            .min_w_0()
            .child(checkout_section_heading(
                "checkout-changes-heading",
                "Local changes",
            ));
        let checkout = match fleet::home_checkout(cx) {
            Ok(checkout) => checkout,
            Err(message) => {
                self.checkout_panel.remote_changes = None;
                return body.child(detail(message)).into_any_element();
            }
        };
        let slot = &mut self.checkout_panel.remote_changes;
        if slot.as_ref().is_none_or(|s| s.checkout != checkout) {
            *slot = Some(Changes {
                checkout: checkout.clone(),
                result: None,
                refresh: None,
            });
        }
        let changes = slot.as_mut().unwrap();
        if changes.refresh.is_none() {
            let reply = checkout.changes(cx);
            let owner = checkout.clone();
            changes.refresh = Some(cx.spawn(async move |this, cx| {
                let result = reply.await.map_err(|_| ());
                let _ = this.update(cx, |this, cx| {
                    if let Some(current) = this
                        .checkout_panel
                        .remote_changes
                        .as_mut()
                        .filter(|s| s.checkout == owner)
                    {
                        current.result = Some(result);
                        cx.notify();
                    }
                });
                cx.background_executor()
                    .timer(STATUS_REFRESH_INTERVAL)
                    .await;
                let _ = this.update(cx, |this, cx| {
                    if let Some(current) = this
                        .checkout_panel
                        .remote_changes
                        .as_mut()
                        .filter(|s| s.checkout == owner)
                    {
                        current.refresh = None;
                        cx.notify();
                    }
                });
            }));
        }
        body = match &changes.result {
            None => body.child(detail("Loading changes…")),
            Some(Err(())) => body.child(detail("Couldn’t load changes")),
            Some(Ok(page)) if page.rows.is_empty() => body.child(detail("No local changes")),
            Some(Ok(page)) => {
                let count = page.rows.len();
                let label = match (count, page.next) {
                    (_, Some(_)) => format!("{count}+ files"),
                    (1, _) => "1 file".into(),
                    _ => format!("{count} files"),
                };
                body = body.child(detail(label));
                for (path, _) in &page.rows {
                    body = body.child(detail(path.clone()));
                }
                if page.next.is_some() {
                    body = body.child(detail("More changes in Checkout"));
                }
                body
            }
        };
        body.child(checkout_divider("checkout-divider"))
            .child(checkout_git_heading())
            .child(
                checkout_row(
                    "remote-home-checkout",
                    checkout.branch.clone(),
                    "git-branch",
                    window,
                    cx,
                )
                .on_click(move |_, w, cx| checkout.open(w, cx)),
            )
            .into_any_element()
    }
}
