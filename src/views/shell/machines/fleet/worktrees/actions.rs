use super::*;
use gpui::Div;
use gpui_component::Disableable;

impl Manager {
    pub(super) fn close(&self, w: &mut Window, cx: &mut Context<Self>) {
        if self.waiting || self.sheet.is_some() {
            return;
        }
        if let Some(h) = fleet(cx) {
            // The picker menu that opened this page no longer owns focus.
            h.update(cx, |fleet, cx| {
                cx.emit(Navigate::Worktrees(None));
                fleet.checkout_focus.focus(w, cx);
            })
        }
    }
    pub(super) fn cancel(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.waiting {
            return;
        }
        if self.sheet.take().is_none() {
            self.close(w, cx);
            return;
        }
        self.revision = None;
        self.review = None;
        self.notice.clear();
        self.search.read(cx).focus_handle(cx).focus(w, cx);
        cx.notify();
    }
    pub(super) fn choose(&mut self, t: &Tree, w: &mut Window, cx: &mut Context<Self>) {
        if self.waiting || self.sheet.is_some() {
            return;
        }
        let Some(p) = self.panel(cx) else { return };
        let Some(h) = fleet(cx) else { return };
        let target = self.target(t);
        let used = h.update(cx, |f, cx| {
            let state = &p.read(cx).state;
            let Some(choice) = f.choices.get_mut(&self.key) else {
                return false;
            };
            if choice.target != self.current || !contains(state, t) {
                return false;
            }
            if choice.target.project != t.root {
                choice.project(t.root.clone());
            }
            choice.roots.clear();
            choice.clear_catalogs();
            choice.target = target;
            choice.reconcile(state);
            f.prepare_models(cx);
            cx.notify();
            true
        });
        if used {
            self.close(w, cx)
        } else {
            self.notice = "Selection changed. Return to the composer and try again.".into();
            cx.notify()
        }
    }
    pub(super) fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.waiting || self.sheet.is_some() {
            return;
        }
        self.loading = None;
        self.stats.clear();
        self.notice.clear();
        if let Some(p) = self.panel(cx) {
            p.update(cx, |p, _| {
                if let Err(err) = p.send(Op::Inspect) {
                    self.notice = err.to_string()
                }
            });
        }
        cx.notify()
    }
    pub(super) fn show(&mut self, sheet: Sheet, w: &mut Window, cx: &mut Context<Self>) {
        if self.waiting || self.sheet.is_some() {
            return;
        }
        self.notice.clear();
        self.revision = None;
        self.review = None;
        match &sheet {
            Sheet::Projects => self.filter.update(cx, |i, cx| {
                i.set_value("", w, cx);
                i.focus_handle(cx).focus(w, cx)
            }),
            Sheet::Create(_) => self.name.update(cx, |i, cx| {
                i.set_value("", w, cx);
                i.focus_handle(cx).focus(w, cx)
            }),
            _ => self.dialog_focus.focus(w, cx),
        }
        self.sheet = Some(sheet);
        cx.notify()
    }
    pub(super) fn review(&mut self, sheet: Sheet, w: &mut Window, cx: &mut Context<Self>) {
        if self.waiting || self.sheet.is_some() {
            return;
        }
        let t = match &sheet {
            Sheet::Create(t) | Sheet::Remove(t) => t,
            _ => return,
        };
        let Some(panel) = self.panel(cx) else { return };
        let p = panel.read(cx);
        if !contains(&p.state, t) {
            return;
        }
        let target = self.target(t);
        self.show(sheet, w, cx);
        let (tx, rx) = futures::channel::oneshot::channel();
        if !panel.read(cx).worker.as_ref().is_some_and(|worker| {
            worker
                .try_send((self.connection, client::Job::WorktreeRevision(target, tx)))
                .is_ok()
        }) {
            self.notice = "Computer busy. Close and retry.".into();
            cx.notify();
            return;
        }
        self.review = Some(cx.spawn(async move |this, cx| {
            let result = rx
                .await
                .unwrap_or_else(|_| Err("Connection changed. Reopen Worktrees.".into()));
            let _ = this.update(cx, |s, cx| {
                match result {
                    Ok(revision) => s.revision = Some(revision),
                    Err(e) => s.notice = e,
                }
                cx.notify()
            });
        }));
    }
    pub(super) fn submit(&mut self, cx: &mut Context<Self>) {
        if self.waiting {
            return;
        }
        let Some(revision) = self.revision.clone() else {
            return;
        };
        let Some(panel) = self.panel(cx) else { return };
        let (t, op) = match self.sheet.as_ref() {
            Some(Sheet::Create(t)) => {
                let name = self.name.read(cx).value().to_string();
                if !grove_core::git::valid_worktree_name(&name) {
                    return;
                }
                (t, Repo::Create(name))
            }
            Some(Sheet::Remove(t)) if !t.main() && !t.matches(&self.current) => (t, Repo::Remove),
            _ => return,
        };
        let mut target = self.target(t);
        target.revision = revision;
        let result = panel.update(cx, |p, cx| -> Result<()> {
            ensure!(
                contains(&p.state, t),
                "Checkout changed. Refresh Worktrees."
            );
            ensure!(
                p.draft.is_none() && p.confirm.is_none(),
                "Finish the pending action first."
            );
            p.send_to(&target, Op::Repository(op))?;
            cx.notify();
            Ok(())
        });
        match result {
            Ok(()) => {
                self.waiting = true;
                self.notice = "Waiting for computer…".into()
            }
            Err(e) => self.notice = e.to_string(),
        }
        cx.notify()
    }
    pub(super) fn overlay(&self, w: &Window, cx: &Context<Self>) -> Div {
        let inset = if super::render::stacked(w) {
            SPACE_LG
        } else {
            SPACE_3XL
        };
        let mut card = div()
            .id("worktree-dialog")
            .debug_selector(|| "worktree-dialog".into())
            .tab_group()
            .track_focus(&self.dialog_focus)
            .capture_key_down(cx.listener(|s, event: &gpui::KeyDownEvent, w, cx| {
                if event.keystroke.key == "tab" {
                    // Keep the page's navigation and row actions behind the sheet.
                    if !s.waiting {
                        for _ in 0..64 {
                            if event.keystroke.modifiers.shift {
                                w.focus_prev(cx);
                            } else {
                                w.focus_next(cx);
                            }
                            if s.dialog_focus.contains_focused(w, cx) {
                                break;
                            }
                        }
                        if !s.dialog_focus.contains_focused(w, cx) {
                            s.dialog_focus.focus(w, cx);
                        }
                    }
                    w.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .role(gpui::Role::Dialog)
            .aria_label("Manage worktrees")
            .w(rpx(MODAL_W_MD))
            .max_w_full()
            .max_h_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .p(rpx(inset))
            .gap(rpx(SPACE_2XL))
            .rounded(rpx(RADIUS_PANEL))
            .bg(c::BG_RAIL())
            .border_1()
            .border_color(c::BORDER());
        let mut actions = components::form_actions().child(
            form_action("close-worktree-sheet", "Close", false, w, cx)
                .icon(gpui_component::Icon::default().path("icons/close.svg"))
                .disabled(self.waiting)
                .on_click(cx.listener(|s, _, w, cx| s.cancel(w, cx))),
        );
        let heading = |title: String| {
            div()
                .text_size(rpx(TEXT_TITLE))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title)
        };
        let mut list = div()
            .flex()
            .flex_col()
            .gap(rpx(SPACE_SM))
            .id("worktree-sheet-items")
            .min_h_0()
            .max_h(rpx(MODAL_SCROLL_MAX_H))
            .overflow_y_scroll();
        match self.sheet.as_ref().unwrap() {
            Sheet::Projects => {
                card = card
                    .child(heading("Projects".into()))
                    .child(super::render::search(&self.filter, "Find project", w, cx));
                let query = self.filter.read(cx).value().to_lowercase();
                let mut matches = 0;
                for (ix, p) in std::iter::once(None)
                    .chain(self.projects.iter().map(Some))
                    .enumerate()
                {
                    let (label, root) = p
                        .map(|g| (g.name.clone(), Some(g.root.clone())))
                        .unwrap_or(("All projects".into(), None));
                    if !label.to_lowercase().contains(&query)
                        && !root
                            .as_ref()
                            .is_some_and(|r| r.to_lowercase().contains(&query))
                    {
                        continue;
                    }
                    matches += 1;
                    let selected = self.selected == root;
                    let mark = if selected { "check" } else { "folder" };
                    list = list.child(
                        components::focusable_inline_disclosure(
                            ("worktree-project", ix),
                            label.clone(),
                        )
                        .debug_selector(move || format!("worktree-project-{ix}"))
                        .aria_selected(selected)
                        .w_full()
                        .h(rpx(ROW_MIN_H))
                        .justify_start()
                        .px(rpx(SPACE_LG))
                        .gap(rpx(SPACE_SM))
                        .focus_visible(|s| s.bg(c::BG_HOVER()).text_color(c::FG()))
                        .child(icon(mark, ICON_SM, c::FG_DIM()))
                        .child(div().flex_1().min_w_0().truncate().child(label))
                        .child(
                            div().text_size(rpx(TEXT_SMALL)).child(
                                p.map_or_else(
                                    || self.projects.iter().map(|g| g.trees.len()).sum::<usize>(),
                                    |g| g.trees.len(),
                                )
                                .to_string(),
                            ),
                        )
                        .when(selected, |d| d.bg(c::BG_HOVER()))
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.selected = root.clone();
                            s.search.update(cx, |i, cx| i.set_value("", w, cx));
                            s.scroll = Default::default();
                            s.cancel(w, cx)
                        })),
                    );
                }
                card = card.child(list.when(matches == 0, |d| d.child("No matching projects")))
            }
            Sheet::Files(t, files) => {
                card = card.child(heading(format!("Changed files · {}", t.branch)));
                for f in files.iter() {
                    list = list.child(
                        div()
                            .flex()
                            .gap(rpx(SPACE_LG))
                            .py(rpx(SPACE_SM))
                            .child(div().flex_1().min_w_0().child(f.path.clone()))
                            .child(
                                div()
                                    .text_color(c::STATUS_SUCCESS())
                                    .child(format!("+{}", f.added)),
                            )
                            .child(
                                div()
                                    .text_color(c::STATUS_ERROR())
                                    .child(format!("−{}", f.removed)),
                            ),
                    )
                }
                card = card.child(list)
            }
            Sheet::Create(t) | Sheet::Remove(t) => {
                let create = matches!(self.sheet, Some(Sheet::Create(_)));
                let name = self.name.read(cx).value().to_string();
                let valid = grove_core::git::valid_worktree_name(&name);
                let (title, label, glyph) = if create {
                    (
                        format!(
                            "New worktree in {}",
                            project_details_name(&self.projects, t)
                        ),
                        "Create worktree",
                        "plus",
                    )
                } else {
                    (format!("Remove {}?", t.branch), "Remove worktree", "trash")
                };
                card = card
                    .child(heading(title))
                    .child(div().text_color(c::FG_DIM()).child(t.path.clone()));
                if create {
                    let branch = name.replace(' ', "-");
                    card = card
                        .child(form_field(
                            "worktree-new-name",
                            "Worktree name",
                            &self.name,
                            None,
                            w,
                            cx,
                        ))
                        .when(!name.is_empty(), |d| {
                            d.child(if valid {
                                format!("Branch · {branch}")
                            } else {
                                "Enter a valid worktree name.".into()
                            })
                        })
                } else {
                    card = card.child("The folder will be removed. The branch will remain.")
                }
                if self.notice.is_empty() && self.revision.is_none() {
                    card = card.child("Checking checkout…")
                }
                actions = actions.child(
                    form_action("confirm-worktree", label, create, w, cx)
                        .icon(gpui_component::Icon::default().path(format!("icons/{glyph}.svg")))
                        .disabled(self.waiting || self.revision.is_none() || create && !valid)
                        .on_click(cx.listener(|s, _, _, cx| s.submit(cx))),
                );
            }
        }
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(c::SCRIM())
            .px(rpx(inset))
            .pt(rpx(APPBAR_TOTAL_H))
            .pb(rpx(SPACE_3XL))
            .flex()
            .items_center()
            .justify_center()
            .child(
                card.when(!self.notice.is_empty(), |d| d.child(self.notice.clone()))
                    .child(actions),
            )
    }
}

fn contains(state: &State, t: &Tree) -> bool {
    state.projects.contains(&t.root)
        && state
            .checkouts
            .get(&t.root)
            .is_some_and(|v| v.iter().any(|(p, _)| p == &t.path))
}
fn project_details_name(projects: &[ProjectGroup], t: &Tree) -> String {
    projects
        .iter()
        .find(|p| p.root == t.root)
        .map(|p| p.name.clone())
        .unwrap_or_else(|| t.root.clone())
}
