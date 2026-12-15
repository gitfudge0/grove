//! Home has no remote session. Keep its read-only snapshot separate from
//! local checkout operations and the host's active conversation.
use super::*;
use crate::remote::Browse;

struct Summary {
    files: usize,
    more: bool,
    totals: Option<(u32, u32)>,
}
pub(super) struct Changes {
    checkout: fleet::RemoteCheckout,
    result: Option<Result<Summary, ()>>,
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
    pub(in crate::views::sidebar) fn open_remote_diff(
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
            let typed = checkout
                .history_support
                .then(|| checkout.read::<Vec<diff::FileChange>>(Browse::WorkingFiles, cx));
            let legacy = (!checkout.history_support).then(|| checkout.changes(cx));
            let owner = checkout.clone();
            changes.refresh = Some(cx.spawn(async move |this, cx| {
                let result = if let Some(reply) = typed {
                    cx.background_spawn(reply)
                        .await
                        .map(|files| {
                            let totals = files.iter().fold((0u32, 0u32), |(a, r), f| {
                                (a.saturating_add(f.added), r.saturating_add(f.removed))
                            });
                            Summary {
                                files: files.len(),
                                more: false,
                                totals: Some(totals),
                            }
                        })
                        .map_err(|_| ())
                } else {
                    legacy
                        .unwrap()
                        .await
                        .map(|page| Summary {
                            files: page.rows.len(),
                            more: page.next.is_some(),
                            totals: None,
                        })
                        .map_err(|_| ())
                };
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
        let action = |id, label: String, icon, query: Browse| {
            let source = checkout.clone();
            checkout_row(id, label, icon, window, cx)
                .on_click(move |_, w, cx| source.browse(query.clone(), w, cx))
        };
        let result = changes.result.as_ref();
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
        let files = action(
            "remote-home-files",
            "Browse files".into(),
            "folder",
            Browse::Directory(String::new()),
        );
        body = match result {
            None => body.child(detail("Loading changes…")),
            Some(Err(())) => body.child(detail("Couldn’t load changes")),
            Some(Ok(page)) if page.files == 0 => body.child(detail("No local changes")),
            Some(Ok(page)) => {
                let count = page.files;
                let label = match (count, page.more) {
                    (_, true) => format!("{count}+ files"),
                    (1, _) => "1 file".into(),
                    _ => format!("{count} files"),
                };
                if let Some((added, removed)) = page.totals {
                    let widths = change_stat_widths(page.totals, None, window);
                    let source = checkout.clone();
                    body.child(
                        checkout_row("checkout-changes", label, "unified", window, cx)
                            .child(change_stat_counts(added, removed, widths))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_remote_diff(&source, window, cx);
                            })),
                    )
                } else {
                    body.child(action(
                        "checkout-changes",
                        label,
                        "unified",
                        Browse::Changes,
                    ))
                }
            }
        };
        body = body
            .child(checkout_divider("checkout-divider"))
            .child(checkout_git_heading());
        let git = action(
            "remote-home-git",
            "Git actions".into(),
            "list",
            Browse::Changes,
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
        let terminal = checkout.clone();
        body = body
            .child(branch)
            .child(git)
            .child(checkout_divider("remote-home-pr-divider"))
            .child(checkout_section_heading(
                "remote-home-pr-heading",
                "Pull request",
            ))
            .child(pr)
            .child(checkout_divider("remote-home-files-divider"))
            .child(files)
            .child(
                checkout_row("checkout-terminal", "Open Terminal", "terminal", window, cx)
                    .on_click(move |_, w, cx| terminal.review_launch(None, w, cx)),
            );
        let scripts = checkout.scripts(cx);
        if !scripts.is_empty() {
            body = body
                .child(checkout_divider("remote-home-scripts-divider"))
                .child(checkout_section_heading(
                    "remote-home-scripts-heading",
                    "Scripts",
                ));
            for (i, (id, label)) in scripts.into_iter().enumerate() {
                let source = checkout.clone();
                body = body.child(
                    div().id(("remote-home-script", i)).child(
                        checkout_row("remote-script-action", label, "play", window, cx)
                            .on_click(move |_, w, cx| source.review_launch(Some(&id), w, cx)),
                    ),
                );
            }
        }
        body.into_any_element()
    }
}
