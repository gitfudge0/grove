//! Render controller-owned controls from host data. Never accept actions from
//! returned file contents or attempt to open host paths on the controller.
use super::*;
use gpui_component::Disableable as _;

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
        if let Browse::Directory(name) | Browse::File(name) = query {
            body = body.child(heading(if name.is_empty() {
                "Checkout root"
            } else {
                name
            }));
            if !name.is_empty() {
                // A Windows host uses backslashes even on a Unix controller.
                let parent = name
                    .trim_end_matches(['/', '\\'])
                    .rsplit_once(['/', '\\'])
                    .map_or("", |(p, _)| p);
                body =
                    body.child(row().child(action("Up", open(Browse::Directory(parent.into())))));
            }
        }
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
        } else if page.rows.is_empty() {
            body = body.child(note("No results"));
        }
        for (name, detail) in &page.rows {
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
                    entry = entry.child(note(format!("{name} · {detail}")));
                    actions = actions
                        .child(action("Diff", open(Browse::Diff(name.clone()))))
                        .child(action("Stage", Repo::Edit(Edit::Stage(name.clone()))));
                    if detail == "staged" {
                        actions = actions
                            .child(action("Unstage", Repo::Edit(Edit::Unstage(name.clone()))));
                    }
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
            footer = footer
                .child(action("History", open(Browse::History)))
                .child(action(
                    "Revert commit",
                    Repo::Edit(Edit::Revert(sha.clone())),
                ));
        }
        if let Browse::Diff(name) = query {
            footer = footer
                .child(action("Changes", open(Browse::Changes)))
                .child(action(
                    "Unstaged hunks",
                    open(Browse::Hunk(name.clone(), false)),
                ))
                .child(action(
                    "Staged hunks",
                    open(Browse::Hunk(name.clone(), true)),
                ));
        }
        if let Browse::Hunk(name, staged) = query {
            let edit = Edit::Hunk {
                path: name.clone(),
                staged: *staged,
                index: offset,
                digest: prompt_digest(&page.text),
            };
            footer = footer
                .child(action("File diff", open(Browse::Diff(name.clone()))))
                .child(action(edit.label(), Repo::Edit(edit)));
        }
        if let Browse::DiscardScope = query {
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
