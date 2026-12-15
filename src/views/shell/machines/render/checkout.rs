//! Render controller-owned controls from host data. Never accept actions from
//! returned file contents or attempt to open host paths on the controller.
use super::*;
use gpui_component::{
    menu::{DropdownMenu, PopupMenuItem},
    Disableable as _,
};

impl Machines {
    pub(super) fn checkout_results(
        &self,
        query: &Browse,
        offset: usize,
        page: &CheckoutPage,
        w: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let mut body = div().flex().flex_col().gap(rpx(SPACE_LG)).min_w_0();
        let mut id = 0usize;
        let mut action = |label: &str, op: Repo| {
            id += 1;
            form_action(
                ("remote-checkout-entry", id),
                label.to_owned(),
                false,
                w,
                cx,
            )
            .icon(gpui_component::Icon::default().path("icons/arrow-right.svg"))
            .disabled(!self.online || self.pending.is_some() || self.confirm.is_some())
            .on_click(cx.listener(move |this, _, w, cx| {
                if let Err(e) = this.action(Ui::Call(Op::Repository(op.clone())), w, cx) {
                    this.status = e.to_string();
                }
                cx.notify();
            }))
        };
        let open = |q| Repo::Browse(q, 0);
        let title = match query {
            Browse::Directory(name) if name.is_empty() => "Checkout root",
            Browse::Directory(name)
            | Browse::File(name)
            | Browse::Diff(name)
            | Browse::Hunk(name, _) => name.as_str(),
            Browse::Changes => "Stage or unstage files",
            Browse::Find(_) => "Search results",
            Browse::History => "Branch history",
            Browse::Commit(_) => "Commit details",
            Browse::Branches => "Branches",
            Browse::PullRequest => "Pull request",
            Browse::DiscardScope => "Review tracked edits",
            _ => "Checkout",
        };
        body = body.child(heading(title));
        if let Some(encoded) = &page.preview {
            use base64::{engine::general_purpose::STANDARD, Engine};
            if let Ok(bytes) = STANDARD.decode(encoded) {
                let image =
                    std::sync::Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, bytes));
                body = body.child(
                    gpui::img(image)
                        .w_full()
                        .h(rpx(MODAL_SCROLL_MAX_H))
                        .object_fit(gpui::ObjectFit::Contain),
                );
            }
        }
        if !page.text.is_empty() {
            body = body.child(
                div()
                    .font_family(crate::fonts::MONO_FAMILY)
                    .child(page.text.clone()),
            );
        } else if page.rows.is_empty() && page.preview.is_none() {
            body = body.child(note(match query {
                Browse::Changes => "No local changes",
                Browse::History => "No commits",
                Browse::Directory(_) => "Empty folder",
                Browse::File(_) => "Empty file",
                Browse::DiscardScope => "No tracked edits",
                _ => "No results",
            }));
        }
        for (index, (name, detail)) in page.rows.iter().enumerate() {
            let mut entry = div().flex().flex_col().gap(rpx(SPACE_SM)).min_w_0();
            let mut actions = row();
            match query {
                Browse::Directory(_) | Browse::Find(_) => {
                    let folder = detail == "folder";
                    entry = entry.child(note(name));
                    actions = actions.child(action(
                        if folder { "Open folder" } else { "Read file" },
                        open(if folder {
                            Browse::Directory(name.clone())
                        } else {
                            Browse::File(name.clone())
                        }),
                    ));
                }
                Browse::Changes => {
                    let owner = cx.weak_entity();
                    let target = self.target.clone();
                    let path = name.clone();
                    let staged = detail == "staged";
                    body = body.child(
                        form_action(("remote-staging-file", index), name.clone(), false, w, cx)
                            .icon(gpui_component::Icon::default().path("icons/more.svg"))
                            .disabled(
                                !self.online || self.pending.is_some() || self.confirm.is_some(),
                            )
                            .dropdown_menu(move |menu, w, _| {
                                let mut menu = crate::views::components::dropdown_menu(menu, w);
                                for (label, icon, op) in [
                                    ("Stage file", "plus", Repo::Edit(Edit::Stage(path.clone()))),
                                    (
                                        "Unstage file",
                                        "minus",
                                        Repo::Edit(Edit::Unstage(path.clone())),
                                    ),
                                    (
                                        "Unstaged hunks",
                                        "diff",
                                        open(Browse::Hunk(path.clone(), false)),
                                    ),
                                    (
                                        "Staged hunks",
                                        "diff",
                                        open(Browse::Hunk(path.clone(), true)),
                                    ),
                                ] {
                                    if !staged
                                        && matches!(
                                            op,
                                            Repo::Edit(Edit::Unstage(_))
                                                | Repo::Browse(Browse::Hunk(_, true), _)
                                        )
                                    {
                                        continue;
                                    }
                                    let owner = owner.clone();
                                    let target = target.clone();
                                    menu = menu.item(
                                        PopupMenuItem::new(label)
                                            .icon(
                                                gpui_component::Icon::default()
                                                    .path(format!("icons/{icon}.svg")),
                                            )
                                            .on_click(move |_, w, cx| {
                                                let _ = owner.update(cx, |this, cx| {
                                                    if this.target != target
                                                        || !this.online
                                                        || this.access != Access::Development
                                                        || this.pending.is_some()
                                                        || this.confirm.is_some()
                                                    {
                                                        return;
                                                    }
                                                    if let Err(e) = this.action(
                                                        Ui::Call(Op::Repository(op.clone())),
                                                        w,
                                                        cx,
                                                    ) {
                                                        this.status = e.to_string();
                                                    }
                                                    cx.notify();
                                                });
                                            }),
                                    );
                                }
                                menu
                            }),
                    );
                    continue;
                }
                Browse::History => {
                    entry = entry.child(note(format!("{detail}\n{name}")));
                    actions =
                        actions.child(action("Show commit", open(Browse::Commit(name.clone()))));
                }
                _ => entry = entry.child(note(name)),
            }
            body = body.child(entry.child(actions));
        }
        let mut footer = row();
        if let Browse::Commit(sha) = query {
            footer = footer.child(action(
                "Revert commit",
                Repo::Edit(Edit::Revert(sha.clone())),
            ));
        }
        if let Browse::Hunk(name, staged) = query {
            let edit = Edit::Hunk {
                path: name.clone(),
                staged: *staged,
                index: offset,
                digest: prompt_digest(&page.text),
            };
            footer = footer.child(action(edit.label(), Repo::Edit(edit)));
        }
        if matches!(query, Browse::DiscardScope) && !page.rows.is_empty() {
            let paths = page.rows.iter().map(|(path, _)| path.clone()).collect();
            footer = footer.child(action(
                "Discard tracked edits",
                Repo::Edit(Edit::Discard(paths)),
            ));
        }
        if let Some(label) = page
            .merge
            .as_ref()
            .filter(|_| matches!(query, Browse::PullRequest))
        {
            footer = footer.child(action(
                "Merge pull request",
                Repo::Edit(Edit::Merge(label.clone())),
            ));
        }
        if offset > 0 {
            footer = footer.child(action("First page", open(query.clone())));
        }
        if let Some(next) = page.next {
            footer = footer.child(action("Next page", Repo::Browse(query.clone(), next)));
        }
        body.child(footer)
    }
}
