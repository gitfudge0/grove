//! Host-owned checkout snapshots for Home and connected sessions.
use super::*;
use crate::remote::Browse;

pub(super) struct Changes {
    checkout: fleet::RemoteCheckout,
    result: Option<Result<ChangeSummary, ()>>,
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
    pub(in crate::views) fn open_remote_diff(
        &mut self,
        source: &fleet::RemoteCheckout,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !source.is_current(cx) {
            return;
        }
        let mode = cx.global::<SettingsState>().store.diff_mode;
        let viewer = cx.new(|cx| DiffViewerState::remote(source.clone(), mode, cx));
        self.diff_observer = Some(cx.observe(&viewer, |_, _, cx| cx.notify()));
        self.diff_viewer = Some(viewer);
        self.diff_return_focus = window.focused(cx);
        self.diff_focus.focus(window, cx);
        cx.notify();
    }

    // Read before the connected panel renders, since resolving a host request
    // needs access to the same Machines entity that owns its checkout rows.
    pub(in crate::views::sidebar) fn refresh_remote_changes(&mut self, cx: &mut Context<Self>) {
        let Some(checkout) = self
            .checkout_panel
            .remote_source
            .as_ref()
            .filter(|s| s.history_support)
        else {
            return;
        };
        let slot = &mut self.checkout_panel.remote_changes;
        if slot.as_ref().is_none_or(|s| &s.checkout != checkout) {
            *slot = Some(Changes {
                checkout: checkout.clone(),
                result: None,
                refresh: None,
            });
        }
        let changes = slot.as_mut().unwrap();
        if changes.refresh.is_none() {
            let reply = checkout.working_files(cx);
            let owner = checkout.clone();
            changes.refresh = Some(cx.spawn(async move |this, cx| {
                let result = cx
                    .background_spawn(async move {
                        reply
                            .await
                            .map(|(files, classifier)| diff::summarize_with(&files, classifier))
                            .map_err(|_| ())
                    })
                    .await;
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
    }

    pub(in crate::views::sidebar) fn remote_change_rows(
        &self,
        checkout: &fleet::RemoteCheckout,
        window: &Window,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let title = |state: &'static str| {
            CheckoutSection::LocalChanges
                .heading("checkout-changes-heading")
                .justify_between()
                .child(
                    div()
                        .text_size(rpx(TEXT_SMALL))
                        .text_color(c::FG_DIM())
                        .child(state),
                )
        };
        if !checkout.history_support {
            return pane::stack()
                .child(title(""))
                .child(detail("Update Grove on the other computer to view changes"));
        }
        match self
            .checkout_panel
            .remote_changes
            .as_ref()
            .filter(|s| &s.checkout == checkout)
            .and_then(|s| s.result.as_ref())
        {
            None => CheckoutSection::LocalChanges
                .heading("checkout-changes-heading")
                .justify_between()
                .child(crate::views::status::mark(
                    "checkout-changes",
                    crate::views::status::StatusKind::Working,
                    ICON_MD,
                    cx,
                )),
            Some(Err(())) => {
                let source = checkout.clone();
                pane::stack().child(title("")).child(
                    checkout_row(
                        "remote-changes-retry",
                        "Couldn’t load changes · Retry",
                        "refresh",
                        window,
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.checkout_panel.remote_source.as_ref() == Some(&source) {
                            this.checkout_panel.remote_changes = None;
                            cx.notify();
                        }
                    })),
                )
            }
            Some(Ok(summary)) if summary.files == 0 => title("Clean"),
            Some(Ok(summary)) => {
                let (link, groups) = self.change_rows(
                    DiffTarget::Remote(std::rc::Rc::new(checkout.clone())),
                    Some(summary),
                    true,
                    window,
                    cx,
                );
                pane::stack()
                    .child(
                        div()
                            .flex()
                            .w_full()
                            .pr(rpx(SPACE_2XL))
                            .debug_selector(|| "checkout-changes-heading".into())
                            .children(link),
                    )
                    .child(groups)
            }
        }
    }

    pub(super) fn render_remote_home(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let changes = CheckoutSection::LocalChanges.heading("checkout-changes-heading");
        let checkout = match fleet::home_checkout(cx) {
            Ok(checkout) => checkout,
            Err(message) => {
                self.checkout_panel.remote_changes = None;
                return pane::stack()
                    .child(changes)
                    .child(detail(message))
                    .into_any_element();
            }
        };
        self.refresh_remote_changes(cx);
        let terminal = checkout.clone();
        let mut body = pane::stack().child(
            checkout_row("checkout-terminal", "Open Terminal", "terminal", window, cx)
                .on_click(move |_, w, cx| terminal.launch_from_home(None, w, cx)),
        );
        let scripts = checkout.scripts(cx);
        if !scripts.is_empty() {
            body = body
                .child(checkout_divider("remote-home-scripts-divider"))
                .child(CheckoutSection::Scripts.heading("remote-home-scripts-heading"));
            for (i, (id, label)) in scripts.into_iter().enumerate() {
                let source = checkout.clone();
                body = body.child(
                    div().id(("remote-home-script", i)).child(
                        checkout_row("remote-script-action", label, "play", window, cx)
                            .on_click(move |_, w, cx| source.launch_from_home(Some(&id), w, cx)),
                    ),
                );
            }
        }
        let action = |id, label: String, icon, query: Browse| {
            let source = checkout.clone();
            checkout_row(id, label, icon, window, cx)
                .on_click(move |_, w, cx| source.browse(query.clone(), w, cx))
        };
        let legacy = (!checkout.history_support).then(|| {
            action(
                "remote-home-checkout",
                checkout.branch.clone(),
                "git-branch",
                Browse::History,
            )
        });
        let pr = action(
            "remote-home-pr",
            "View pull request".into(),
            "git-pull-request",
            Browse::PullRequest,
        );
        let branch = match legacy {
            Some(row) => row.into_any_element(),
            None => self.render_branch_history_entry(
                checkout.path().to_owned(),
                checkout.branch.clone(),
                None,
                window,
                cx,
            ),
        };
        body = body
            .child(checkout_divider("checkout-branch-divider"))
            .child(branch)
            .child(checkout_divider("checkout-changes-divider"))
            .child(self.remote_change_rows(&checkout, window, cx))
            .child(checkout_divider("remote-home-pr-divider"))
            .child(pr)
            .child(checkout_divider("checkout-divider"));
        let git_source = checkout.clone();
        let git = checkout_row("remote-home-git", "Git actions", "list", window, cx)
            .on_click(move |_, w, cx| git_source.git_actions(w, cx));
        body.child(git).into_any_element()
    }
}
