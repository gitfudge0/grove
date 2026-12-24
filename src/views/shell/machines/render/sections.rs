//! Destination-owned Checkout actions. The shared sidebar controls only dispatch
//! controller operations, including when the host path exists on both machines.
use super::*;
use crate::views::sidebar::{checkout_divider, checkout_row, CheckoutSection};
use gpui_component::Disableable as _;

impl Machines {
    pub(super) fn checkout_sections(
        &self,
        shared_rows: Option<(gpui::AnyElement, gpui::AnyElement)>,
        w: &Window,
        cx: &Context<Self>,
    ) -> Div {
        use CheckoutTool::{Commit, Create, Files, Git, Publish, Worktrees};
        let (shared_branch, shared_changes) = shared_rows.unzip();
        let parity = self.state.parity;
        let branch = self
            .state
            .checkouts
            .get(&self.target.project)
            .and_then(|trees| trees.iter().find(|(path, _)| path == &self.target.checkout))
            .map(|(_, branch)| branch.clone())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| crate::paths::path_basename(&self.target.checkout));
        let busy = !self.online
            || self.pending.is_some()
            || self.confirm.is_some()
            || self.target.session != self.state.selected
            || self.draft.is_some();
        let ready = !self.target.revision.is_empty();
        let item = |id, label: String, glyph, action: Ui| {
            checkout_row(id, label, glyph, w, cx)
                .disabled(busy)
                .on_click(cx.listener(move |this, _, w, cx| {
                    if let Err(error) = this.action(action.clone(), w, cx) {
                        this.status = error.to_string();
                    }
                    cx.notify();
                }))
        };
        let repo = |op| Ui::Call(Op::Repository(op));
        let open = |query| repo(Repo::Browse(query, 0));
        let mut card = div().flex().flex_col().min_w_0().gap(rpx(SPACE_XS));
        let inset = || {
            div()
                .flex()
                .flex_col()
                .gap(rpx(SPACE_LG))
                .px(rpx(SPACE_2XL))
                .py(rpx(SPACE_SM))
        };
        let tool = self.checkout_tool;
        let action = |id, label: &'static str, glyph: &'static str, op: Repo| {
            form_action(id, label, false, w, cx)
                .icon(gpui_component::Icon::default().path(format!("icons/{glyph}.svg")))
                .disabled(busy)
                .on_click(cx.listener(move |this, _, w, cx| {
                    if let Err(e) = this.action(Ui::Call(Op::Repository(op.clone())), w, cx) {
                        this.status = e.to_string();
                    }
                    cx.notify();
                }))
        };
        let files = || {
            let path = self.file_path.read(cx).value().to_string();
            let empty = path.trim().is_empty();
            inset()
                .child(form_field(
                    "remote-files-path",
                    "Relative path",
                    &self.file_path,
                    None,
                    w,
                    cx,
                ))
                .child(
                    row()
                        .child(action(
                            "remote-folder",
                            "List directory",
                            "folder",
                            if parity {
                                Repo::Browse(Browse::Directory(path.clone()), 0)
                            } else {
                                Repo::Files(path.clone())
                            },
                        ))
                        .child(
                            action(
                                "remote-read",
                                "Read file",
                                "eye",
                                if parity {
                                    Repo::Browse(Browse::File(path.clone()), 0)
                                } else {
                                    Repo::Read(path.clone())
                                },
                            )
                            .disabled(busy || empty),
                        )
                        .when(parity, |d| {
                            d.child(
                                action(
                                    "remote-find",
                                    "Find file",
                                    "search",
                                    Repo::Browse(Browse::Find(path), 0),
                                )
                                .disabled(busy || empty),
                            )
                        }),
                )
        };
        if self.files_open {
            return card
                .when(self.active_conversation().is_none(), |d| {
                    d.child(CheckoutSection::Files.heading("remote-files-header"))
                })
                .child(files());
        }
        let refresh =
            crate::views::sidebar::checkout_action("remote-status", "Refresh status", false, w, cx)
                .w(rpx(CHROME_CONTROL_H))
                .h(rpx(CHROME_CONTROL_H))
                .px_0()
                .icon_only()
                .icon(
                    gpui_component::Icon::default()
                        .path("icons/refresh.svg")
                        .size(rpx(ICON_SM)),
                )
                .tooltip("Refresh status")
                .disabled(busy)
                .on_click(cx.listener(|this, _, w, cx| {
                    if let Err(error) = this.action(Ui::Call(Op::Repository(Repo::Status)), w, cx) {
                        this.status = error.to_string();
                    }
                    cx.notify();
                }))
                .debug_selector(|| "remote-status".into());
        card = card
            .child(
                div()
                    .flex()
                    .items_center()
                    .min_w_0()
                    .pr(rpx(SPACE_2XL))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(if let Some(trigger) = shared_branch {
                                trigger
                            } else {
                                item(
                                    "remote-branch",
                                    branch,
                                    "git-branch",
                                    if parity {
                                        open(Browse::History)
                                    } else {
                                        repo(Repo::Status)
                                    },
                                )
                                .into_any_element()
                            }),
                    )
                    .child(refresh),
            )
            .child(checkout_divider("remote-local-divider"))
            .when(
                shared_changes.is_none()
                    && !(self.separate && self.state.history_support && self.online),
                |card| card.child(CheckoutSection::LocalChanges.heading("remote-local-header")),
            )
            .child(shared_changes.unwrap_or_else(|| {
                if self.separate && self.state.history_support && self.online {
                    return checkout_row("remote-local", "View changes", "unified", w, cx)
                        .disabled(busy)
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Err(error) = fleet::show_changes(&this.key, &this.target, cx) {
                                this.status = error.to_string();
                                cx.notify();
                            }
                        }))
                        .into_any_element();
                }
                note(if !self.online {
                    self.unavailable_label()
                } else if !self.state.history_support {
                    "Update Grove on the other computer to view changes"
                } else {
                    "Waiting for checkout…"
                })
                .text_size(rpx(TEXT_SMALL))
                .px(rpx(SPACE_2XL))
                .py(rpx(SPACE_SM))
                .into_any_element()
            }));
        if parity {
            card = card
                .child(checkout_divider("remote-pr-divider"))
                .child(item(
                    "remote-pr",
                    "View pull request".into(),
                    "git-pull-request",
                    open(Browse::PullRequest),
                ));
        }
        card = card.child(checkout_divider("remote-git-divider"));
        if ready {
            card = card.child(item(
                "remote-commit",
                "Commit staged changes".into(),
                "check",
                Ui::CheckoutTool(Commit),
            ));
        }
        let editor =
            |id, field: &Entity<InputState>, label, submit, glyph, op: fn(String) -> Repo| {
                let value = field.read(cx).value().to_string();
                let empty = value.trim().is_empty();
                inset()
                    .child(form_field(id, label, field, None, w, cx))
                    .child(row().child(
                        action("remote-submit", submit, glyph, op(value)).disabled(busy || empty),
                    ))
            };
        if ready && tool == Some(Commit) {
            card = card.child(editor(
                "remote-message",
                &self.commit_message,
                "Commit message",
                "Review commit",
                "check",
                Repo::Commit,
            ));
        }
        card = card.child(item(
            "remote-more",
            "Git actions".into(),
            if matches!(tool, Some(Git | Publish)) {
                "chev-down"
            } else {
                "chev-right"
            },
            Ui::CheckoutTool(Git),
        ));
        if matches!(tool, Some(Git | Publish)) {
            let mut controls = row();
            if self.state.history_support {
                controls = controls.child(action(
                    "remote-revert",
                    "Review revert",
                    "history",
                    Repo::Browse(Browse::History, 0),
                ));
            }
            if parity {
                controls = controls
                    .child(action(
                        "remote-manage",
                        "Stage files",
                        "plus",
                        Repo::Browse(Browse::Changes, 0),
                    ))
                    .child(action(
                        "remote-branches",
                        "Branches",
                        "list",
                        Repo::Browse(Browse::Branches, 0),
                    ))
                    .child(action(
                        "remote-discard",
                        "Review discard",
                        "trash",
                        Repo::Browse(Browse::DiscardScope, 0),
                    ));
            }
            if ready {
                controls = controls
                    .child(action("remote-stage", "Stage all", "plus", Repo::Stage))
                    .child(action(
                        "remote-unstage",
                        "Unstage all",
                        "minus",
                        Repo::Unstage,
                    ))
                    .child(action("remote-fetch", "Fetch", "refresh", Repo::Fetch))
                    .child(action("remote-pull", "Pull", "download", Repo::Pull))
                    .child(action("remote-push", "Push", "arrow-up", Repo::Push));
            }
            card = card.child(inset().child(controls));
            if ready && parity {
                card = card.child(item(
                    "remote-publish",
                    "Publish branch".into(),
                    "arrow-up",
                    Ui::CheckoutTool(Publish),
                ));
                if tool == Some(Publish) {
                    card = card.child(editor(
                        "remote-remote",
                        &self.publish_remote,
                        "Remote name",
                        "Review publish",
                        "arrow-up",
                        |name| Repo::Edit(Edit::Publish(name)),
                    ));
                }
            }
        }
        card = card.child(checkout_divider("remote-tools-divider"));
        if self.active_conversation().is_none() || !self.pane_navigation().files {
            card = card.child(item(
                "remote-files-open",
                "Files".into(),
                "folder",
                Ui::CheckoutTool(Files),
            ));
            if tool == Some(Files) {
                card = card.child(files());
            }
        }
        card = card
            .child(item(
                "remote-terminal-open",
                "Terminal".into(),
                "terminal",
                Ui::Call(Op::Launch("Terminal".into())),
            ))
            .child(item(
                "remote-trees",
                "Worktrees".into(),
                "across-worktrees",
                Ui::CheckoutTool(Worktrees),
            ));
        if matches!(tool, Some(Worktrees | Create)) {
            if ready {
                card = card.child(item(
                    "remote-create",
                    "New worktree".into(),
                    "plus",
                    Ui::CheckoutTool(Create),
                ));
                if tool == Some(Create) {
                    card = card.child(editor(
                        "remote-worktree-name",
                        &self.worktree_name,
                        "Worktree name",
                        "Review worktree",
                        "plus",
                        Repo::Create,
                    ));
                }
                if self.target.project != self.target.checkout {
                    card = card.child(item(
                        "remote-remove",
                        "Remove worktree".into(),
                        "trash",
                        repo(Repo::Remove),
                    ));
                }
            }
            card = card.child(item(
                "remote-refresh-trees",
                "Refresh worktrees".into(),
                "refresh",
                repo(Repo::Worktrees),
            ));
            for (i, path) in self.trees.iter().enumerate() {
                let target = Target {
                    checkout: path.clone(),
                    project: self.target.project.clone(),
                    generation: self.state.generation.clone(),
                    ..Default::default()
                };
                let current = path == &self.target.checkout;
                card = card.child(
                    inset().child(
                        row().child(
                            form_action(
                                ("remote-tree-select", i),
                                crate::paths::path_basename(path),
                                current,
                                w,
                                cx,
                            )
                            .icon(gpui_component::Icon::default().path("icons/folder.svg"))
                            .disabled(busy || current)
                            .on_click(cx.listener(
                                move |this, _, w, cx| {
                                    if let Err(error) =
                                        this.action(Ui::Select(target.clone()), w, cx)
                                    {
                                        this.status = error.to_string();
                                    }
                                    cx.notify();
                                },
                            )),
                        ),
                    ),
                );
            }
        }
        if !self.state.scripts.is_empty() {
            card = card
                .child(checkout_divider("remote-scripts-divider"))
                .child(CheckoutSection::Scripts.heading("remote-scripts-header"));
            for (i, (id, name)) in self.state.scripts.iter().enumerate() {
                let id = id.clone();
                card = card.child(
                    inset().child(
                        row().child(
                            form_action(("remote-script", i), name.clone(), false, w, cx)
                                .icon(gpui_component::Icon::default().path("icons/play.svg"))
                                .disabled(busy)
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    if let Err(error) =
                                        this.action(Ui::Call(Op::Script(id.clone())), w, cx)
                                    {
                                        this.status = error.to_string();
                                    }
                                    cx.notify();
                                })),
                        ),
                    ),
                );
            }
        }
        card
    }
}
