//! A Home picker is bound to one computer, connection, workspace and draft destination.
//! Its requests have private replies and must never redirect session monitoring.
use super::*;
use crate::remote::picker::{Base, Review};
use gpui_component::popover::Popover;
mod faces;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    List,
    Create,
    Remove,
}
#[derive(Clone, Copy)]
enum Action {
    Choose(usize),
    Remove(usize),
    New,
    Manage,
    Back,
    ToggleBase,
    Base(usize),
    Discard,
    Submit,
    Retry,
}

pub(super) struct PickerView {
    key: String,
    current: Target,
    workspace: String,
    epoch: u64,
    connection: u64,
    rows: Vec<(String, String)>,
    page: Page,
    index: usize,
    target: usize,
    delete_focused: bool,
    name: Entity<InputState>,
    query: Entity<InputState>,
    expanded: bool,
    base: Option<Base>,
    bases: Vec<Base>,
    review: Option<Review>,
    discard: bool,
    waiting: bool,
    loading: bool,
    notice: String,
    success: String,
    focus: FocusHandle,
    danger_focus: FocusHandle,
    scroll: gpui::ScrollHandle,
    bases_scroll: gpui::ScrollHandle,
    job: Option<gpui::Task<()>>,
    changes: HashMap<String, usize>,
    _summaries: gpui::Task<()>,
}

pub(super) fn attach(
    button: gpui_component::button::Button,
    hub: Entity<Fleet>,
    key: String,
    cx: &App,
) -> gpui::AnyElement {
    let view = hub
        .read(cx)
        .tree_picker
        .clone()
        .filter(|v| v.read(cx).panel(cx).is_some());
    let waiting = view.as_ref().is_some_and(|v| v.read(cx).waiting);
    Popover::new("home-worktree-menu")
        .anchor(gpui::Anchor::TopRight)
        .trigger(button)
        .open(view.is_some())
        .appearance(false)
        .overlay_closable(!waiting)
        .on_open_change(move |open, w, cx| {
            hub.update(cx, |f, cx| {
                if f.tree_picker
                    .as_ref()
                    .is_some_and(|view| view.read(cx).waiting)
                {
                    return;
                }
                if *open {
                    let Some(p) = f.clients.get(&key) else { return };
                    let Some(choice) = f.choices.get(&key) else {
                        return;
                    };
                    if f.selected.as_ref() != Some(&key) || !p.read(cx).online {
                        return;
                    }
                    let view = cx.new(|cx| {
                        PickerView::new(key.clone(), choice.target.clone(), p.clone(), w, cx)
                    });
                    view.read(cx).focus.clone().focus(w, cx);
                    f.tree_picker = Some(view);
                } else {
                    f.tree_picker = None;
                }
                cx.notify();
            });
        })
        .content(move |_, _, _| div().children(view.clone()))
        .into_any_element()
}

impl PickerView {
    fn new(
        key: String,
        current: Target,
        panel: Entity<Machines>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| InputState::new(w, cx).placeholder("e.g. sidebar polish"));
        let query =
            cx.new(|cx| InputState::new(w, cx).placeholder("Search branches, tags or commit IDs"));
        for field in [&name, &query] {
            cx.subscribe(field, |s, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) && s.expanded {
                    s.index = s.filtered(cx).first().map_or(usize::MAX, |v| v.0);
                    s.bases_scroll.scroll_to_item(0);
                }
                cx.notify();
            })
            .detach();
        }
        let p = panel.read(cx);
        let rows = p
            .state
            .checkouts
            .get(&current.project)
            .cloned()
            .unwrap_or_default();
        let summaries = Self::summaries(&rows, cx);
        let focus = cx.focus_handle();
        let danger_focus = cx.focus_handle();
        let p = panel.read(cx);
        Self {
            key,
            current,
            workspace: p.state.workspace_identity.clone(),
            epoch: p.epoch,
            connection: p.connection,
            rows,
            page: Page::List,
            index: usize::MAX,
            target: 0,
            delete_focused: false,
            name,
            query,
            expanded: false,
            base: None,
            bases: Vec::new(),
            review: None,
            discard: false,
            waiting: false,
            loading: false,
            notice: String::new(),
            success: String::new(),
            focus,
            danger_focus,
            scroll: gpui::ScrollHandle::default(),
            bases_scroll: gpui::ScrollHandle::default(),
            job: None,
            changes: HashMap::new(),
            _summaries: summaries,
        }
    }
    // Summaries are hints, never authority for deletion. Keep at most one read
    // in flight and stop issuing reads as soon as this menu is dropped.
    fn summaries(rows: &[(String, String)], cx: &mut Context<Self>) -> gpui::Task<()> {
        let paths = rows.iter().map(|r| r.0.clone()).collect::<Vec<_>>();
        cx.spawn(async move |this, cx| {
            for path in paths {
                let (tx, rx) = futures::channel::oneshot::channel();
                let sent = this.update(cx, |s, cx| {
                    let panel = s.panel(cx)?;
                    let p = panel.read(cx);
                    if !p.state.history_support || s.page != Page::List || s.waiting {
                        return None;
                    }
                    let target = Target {
                        project: s.current.project.clone(),
                        checkout: path.clone(),
                        generation: s.current.generation.clone(),
                        local_workspace: p.target.local_workspace,
                        ..Default::default()
                    };
                    p.worker
                        .as_ref()?
                        .try_send((
                            s.connection,
                            client::Job::HomeBrowse(target, Browse::PickerInfo, tx),
                        ))
                        .ok()
                });
                if !matches!(sent, Ok(Some(()))) {
                    break;
                }
                let Ok(summary) = rx.await else { continue };
                let _ = this.update(cx, |s, cx| {
                    if let Some((_, label)) = s.rows.iter_mut().find(|r| r.0 == path) {
                        if let Ok(n) = summary.text.parse::<usize>() {
                            s.changes.insert(path, n);
                        }
                        if label == "(detached)" {
                            if let Some(sha) = summary.preview {
                                *label = format!("(detached) · {sha}");
                            }
                        }
                        cx.notify();
                    }
                });
            }
        })
    }
    fn panel(&self, cx: &App) -> Option<Entity<Machines>> {
        let h = fleet(cx)?;
        let f = h.read(cx);
        if f.selected.as_ref() != Some(&self.key)
            || f.choices.get(&self.key)?.target != self.current
        {
            return None;
        }
        f.clients
            .get(&self.key)
            .filter(|p| {
                let p = p.read(cx);
                p.online
                    && p.epoch == self.epoch
                    && p.connection == self.connection
                    && p.access == Access::Development
                    && p.state.picker_support
                    && p.state.workspace_identity == self.workspace
                    && p.state.generation == self.current.generation
            })
            .cloned()
    }
    fn active_count(&self, i: usize, cx: &App) -> usize {
        let Some(p) = self.panel(cx) else { return 0 };
        p.read(cx)
            .state
            .sessions
            .iter()
            .filter(|(_, _, path, root)| path == &self.rows[i].0 && root == &self.current.project)
            .count()
    }
    fn value(&self, cx: &App) -> String {
        self.name.read(cx).value().to_string()
    }
    fn error(&self, cx: &App) -> Option<String> {
        let name = self.value(cx);
        if name.is_empty() {
            return None;
        }
        if !grove_core::git::valid_worktree_name(&name)
            || name.ends_with('.')
            || name.starts_with('.')
        {
            return Some("Enter a valid name without slashes or leading or trailing dots.".into());
        }
        let branch = name.replace(' ', "-");
        self.bases
            .iter()
            .any(|b| b.name == branch)
            .then(|| "This name is already in use.".into())
    }
    fn filtered(&self, cx: &App) -> Vec<(usize, Base)> {
        let q = self.query.read(cx).value().trim().to_lowercase();
        self.bases
            .iter()
            .enumerate()
            .filter(|(_, b)| b.name.to_lowercase().contains(&q) || b.sha.contains(&q))
            .take(100)
            .map(|(i, b)| (i, b.clone()))
            .collect()
    }
    fn valid(&self, cx: &App) -> bool {
        !self.waiting
            && !self.loading
            && self.notice.is_empty()
            && match self.page {
                Page::List => false,
                Page::Create => {
                    self.base.is_some()
                        && !self.value(cx).is_empty()
                        && self.error(cx).is_none()
                        && !self.expanded
                }
                Page::Remove => self
                    .review
                    .as_ref()
                    .is_some_and(|r| r.changed == 0 || self.discard),
            }
    }
    fn dismiss(&self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(h) = fleet(cx) {
            h.update(cx, |f, cx| {
                f.tree_picker = None;
                f.checkout_focus.focus(w, cx);
                cx.notify();
            });
        }
    }
    fn act(&mut self, a: Action, w: &mut Window, cx: &mut Context<Self>) {
        if self.waiting {
            return;
        }
        let Some(panel) = self.panel(cx) else {
            self.dismiss(w, cx);
            return;
        };
        let Some(h) = fleet(cx) else { return };
        self.success.clear();
        match a {
            Action::Choose(i) => {
                let Some((path, _)) = self.rows.get(i) else {
                    return;
                };
                if !panel
                    .read(cx)
                    .state
                    .checkouts
                    .get(&self.current.project)
                    .is_some_and(|list| list.iter().any(|(p, _)| p == path))
                {
                    self.notice = "Worktree changed. Reopen the picker.".into();
                    cx.notify();
                    return;
                }
                self.dismiss(w, cx);
                h.update(cx, |f, cx| {
                    if let Some(choice) = f.choices.get_mut(&self.key) {
                        choice.target.checkout.clone_from(path);
                        choice.roots.clear();
                        choice.clear_catalogs();
                        f.prepare_models(cx);
                        cx.notify();
                    }
                });
            }
            Action::Manage => {
                self.dismiss(w, cx);
                let page = cx.new(|cx| {
                    worktrees::Manager::new(self.key.clone(), panel, self.current.clone(), w, cx)
                });
                h.update(cx, |_, cx| cx.emit(Navigate::Worktrees(Some(page))));
            }
            Action::New => {
                self.base = None;
                self.page = Page::Create;
                self.name.update(cx, |i, cx| i.set_value("", w, cx));
                self.name.read(cx).focus_handle(cx).focus(w, cx);
                self.fetch(Repo::PickerBases, cx);
            }
            Action::Remove(i) => {
                if self
                    .rows
                    .get(i)
                    .is_none_or(|(p, _)| *p == self.current.project)
                {
                    return;
                }
                self.page = Page::Remove;
                self.target = i;
                self.index = i;
                self.danger_focus.focus(w, cx);
                self.fetch(Repo::PickerInspect, cx);
            }
            Action::ToggleBase => {
                if self.bases.is_empty() {
                    return;
                }
                self.expanded = !self.expanded;
                if self.expanded {
                    self.query.update(cx, |i, cx| i.set_value("", w, cx));
                    self.index = 0;
                    self.query.read(cx).focus_handle(cx).focus(w, cx);
                } else {
                    self.focus.focus(w, cx);
                }
            }
            Action::Base(i) => {
                self.base = self.bases.get(i).cloned();
                self.notice.clear();
                self.expanded = false;
                self.name.read(cx).focus_handle(cx).focus(w, cx);
            }

            Action::Back if self.page == Page::List => self.dismiss(w, cx),
            Action::Back => {
                self.expanded = false;
                self.job = None;
                self.loading = false;
                self.notice.clear();
                if self.page == Page::Create || !self.delete_focused {
                    self.index = usize::MAX;
                    self.delete_focused = false;
                }
                self.page = Page::List;
                self.focus.focus(w, cx);
            }
            Action::Discard => self.discard = !self.discard,
            Action::Retry => match self.page {
                Page::Create => self.fetch(Repo::PickerBases, cx),
                Page::Remove => self.fetch(Repo::PickerInspect, cx),
                Page::List => self.dismiss(w, cx),
            },
            Action::Submit if self.valid(cx) => {
                let op = match (self.page, &self.base, &self.review) {
                    (Page::Create, Some(base), _) => {
                        Repo::PickerCreate(self.value(cx), base.clone())
                    }
                    (Page::Remove, _, Some(review)) => {
                        Repo::PickerRemove(review.clone(), self.discard)
                    }
                    _ => return,
                };
                self.fetch(op, cx);
            }
            Action::Submit => {}
        }
        cx.notify();
    }
}

impl PickerView {
    fn changed_count(&self, i: usize, _: &App) -> Option<usize> {
        self.review
            .as_ref()
            .filter(|_| self.target == i)
            .map(|r| r.changed)
            .or_else(|| self.changes.get(&self.rows[i].0).copied())
    }

    fn fetch(&mut self, op: Repo, cx: &mut Context<Self>) {
        let Some(panel) = self.panel(cx) else { return };
        let p = panel.read(cx);
        let read = matches!(op, Repo::PickerBases | Repo::PickerInspect);
        self.notice.clear();
        if read {
            self.review = None;
            self.discard = false;
            self.bases.clear();
        }
        let mut target = Target {
            generation: self.current.generation.clone(),
            project: self.current.project.clone(),
            checkout: if self.page == Page::Remove {
                self.rows[self.target].0.clone()
            } else {
                self.current.checkout.clone()
            },
            ..Default::default()
        };
        if self.key == local::KEY {
            target.local_workspace = p.target.local_workspace;
        }
        let request = Request {
            target,
            id: random(),
            op: Op::Repository(op),
        };
        let (tx, rx) = futures::channel::oneshot::channel();
        if (!read && (p.pending.is_some() || p.confirm.is_some() || p.draft.is_some()))
            || !p.worker.as_ref().is_some_and(|worker| {
                worker
                    .try_send((self.connection, client::Job::Picker(Box::new(request), tx)))
                    .is_ok()
            })
        {
            self.notice = "Computer busy. Try again.".into();
            return;
        }
        self.loading = read;
        self.waiting = !read;
        self.job = Some(cx.spawn(async move |this, cx| {
            let reply = rx.await.unwrap_or_else(|_| {
                Response::Error(
                    if read {
                        "Connection changed. Reopen the picker."
                    } else {
                        "Result unknown. Check worktrees before retrying."
                    }
                    .into(),
                )
            });
            let _ = this.update(cx, |s, cx| {
                s.loading = false;
                s.waiting = false;
                if s.panel(cx).is_none() {
                    return;
                }
                match reply {
                    Response::PickerBases(bases) if read && s.page == Page::Create => {
                        if bases.is_empty() {
                            s.notice = "No base available. Create a first commit.".into();
                        } else if let Some(base) = &s.base {
                            if !bases.contains(base) {
                                s.base = None;
                                s.notice = "Base changed. Choose a base again.".into();
                            }
                        } else {
                            s.base = bases.first().cloned();
                        }
                        s.bases = bases;
                    }
                    Response::PickerReview(review) if read && s.page == Page::Remove => {
                        s.review = Some(review);
                    }
                    Response::PickerDone(path) if !read => s.complete(path, cx),
                    Response::Error(message) => s.notice = message,
                    _ => {
                        s.notice =
                            "Worktree action unavailable. Check access and reopen the picker."
                                .into();
                    }
                }
                cx.notify();
            });
        }));
    }
    fn complete(&mut self, path: String, cx: &mut Context<Self>) {
        let creating = self.page == Page::Create;
        let switch = creating || self.rows[self.target].0 == self.current.checkout;
        if creating {
            self.rows
                .push((path.clone(), self.value(cx).replace(' ', "-")));
            self.success = "Worktree created and selected".into();
        } else {
            self.rows.remove(self.target);
            self.success = if switch {
                "Worktree deleted · Switched to main"
            } else {
                "Worktree deleted"
            }
            .into();
        }
        if switch {
            self.current.checkout.clone_from(&path);
            if let Some(h) = fleet(cx) {
                h.update(cx, |f, cx| {
                    if let Some(choice) = f.choices.get_mut(&self.key) {
                        choice.roots.clear();
                        choice.target.checkout = path;
                        choice.clear_catalogs();
                        f.prepare_models(cx);
                        cx.notify();
                    }
                });
            }
        }
        self.review = None;
        self.page = Page::List;
        self.delete_focused = false;
        self.index = self
            .rows
            .iter()
            .position(|r| r.0 == self.current.checkout)
            .unwrap_or(usize::MAX);
        if self.index < self.rows.len() {
            self.scroll.scroll_to_item(self.index);
        }
    }

    fn keys(&mut self, event: &gpui::KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        if self.waiting {
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        if key == "tab" && self.page != Page::List {
            for _ in 0..64 {
                if event.keystroke.modifiers.shift {
                    w.focus_prev(cx);
                } else {
                    w.focus_next(cx);
                }
                if self.focus.contains_focused(w, cx) {
                    break;
                }
            }
            if !self.focus.contains_focused(w, cx) {
                self.focus.focus(w, cx);
            }
        } else if key == "escape" {
            self.act(
                if self.expanded {
                    Action::ToggleBase
                } else {
                    Action::Back
                },
                w,
                cx,
            );
        } else if self.expanded && matches!(key, "up" | "down" | "enter") {
            let options = self.filtered(cx);
            if key == "enter" {
                if let Some((i, _)) = options.iter().find(|v| v.0 == self.index) {
                    self.act(Action::Base(*i), w, cx);
                }
            } else if !options.is_empty() {
                let len = options.len();
                let pos = options.iter().position(|v| v.0 == self.index).unwrap_or(0);
                let idx = if key == "down" {
                    (pos + 1) % len
                } else {
                    (pos + len - 1) % len
                };
                self.index = options[idx].0;
                self.bases_scroll.scroll_to_item(idx);
            }
        } else if self.page == Page::List && self.focus.is_focused(w) {
            let n = self.rows.len();
            let linked = self
                .rows
                .get(self.index)
                .is_some_and(|r| r.0 != self.current.project);
            match key {
                "up" | "down" => {
                    self.delete_focused = false;
                    self.index = match (key, self.index) {
                        ("up", 0 | usize::MAX) => n,
                        ("up", i) => i - 1,
                        (_, usize::MAX) => 0,
                        (_, i) => (i + 1) % (n + 1),
                    };
                    if self.index < n {
                        self.scroll.scroll_to_item(self.index);
                    }
                }
                "right" if linked => self.delete_focused = true,
                "left" => self.delete_focused = false,
                "enter" | "space" if self.index == n => self.act(Action::Manage, w, cx),
                "enter" | "space" if self.index < n => self.act(
                    if self.delete_focused {
                        Action::Remove(self.index)
                    } else {
                        Action::Choose(self.index)
                    },
                    w,
                    cx,
                ),
                _ => return,
            }
        } else if self.page == Page::Create
            && key == "enter"
            && self.name.read(cx).focus_handle(cx).is_focused(w)
        {
            self.act(Action::Submit, w, cx);
        } else {
            return;
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }
}
impl Render for PickerView {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("home-picker-root")
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::keys))
            .relative()
            .child(self.content(w, cx))
            .when(self.waiting, |s| {
                s.child(div().absolute().inset_0().occlude())
            })
    }
}
