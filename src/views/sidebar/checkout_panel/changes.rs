//! Home owns its Git controls. The active computer owns all filesystem access.
use super::*;
use crate::remote::{Browse, Edit, Repo};
use fleet::home_git::Snapshot;
use gpui_component::input::{Input, InputEvent};
use grove_core::diff::{FileChange, Patch};
use std::rc::Rc;

mod actions;
#[cfg(all(test, target_os = "macos"))]
mod native_qa;
mod panel;
mod reader;

#[derive(Default)]
pub(super) struct Changes {
    snapshot: Option<Rc<Snapshot>>,
    refresh: Option<gpui::Task<()>>,
    pending: Option<Pending>,
    operation: Option<gpui::Task<()>>,
    discarded_path: Option<String>,
    error: Option<String>,
    stale: bool,
    collapsed: bool,
    grouped: bool,
    commits: Option<bool>,
    filter: Option<Entity<InputState>>,
    message: Option<Entity<InputState>>,
    remote: Option<Entity<InputState>>,
    list: ScrollHandle,
    row_focus: std::collections::HashMap<String, [FocusHandle; 2]>,
    selected: Option<String>,
    patch: Option<Result<Review, String>>,
    read: Option<gpui::Task<()>>,
    reader: reader::Reader,
    pr: Option<(u64, String)>,
    pr_details: Option<String>,
    pr_open: bool,
    pr_task: Option<gpui::Task<()>>,
    return_focus: Option<FocusHandle>,
}

struct Review {
    path: String,
    patch: Rc<Patch>,
    targets: Vec<Option<crate::remote::WorkingHunk>>,
    staged: Vec<Option<bool>>,
}

#[derive(Clone, PartialEq, Eq)]
enum Pending {
    File(String),
    Hunk,
    Bulk,
    Commit,
    Sync,
    More,
    Undo,
    Refresh,
}

impl Changes {
    fn query(&self, cx: &App) -> String {
        self.filter
            .as_ref()
            .map_or_default(|input| input.read(cx).value().trim().to_lowercase())
    }

    fn ready(&self) -> bool {
        !self.stale && self.pending.is_none() && self.snapshot.is_some()
    }

    fn visible<'a>(&self, data: &'a Snapshot, cx: &App) -> Vec<&'a FileChange> {
        let query = self.query(cx);
        let mut files = data
            .files
            .iter()
            .filter(|f| query.is_empty() || f.path.to_lowercase().contains(&query))
            .collect::<Vec<_>>();
        if self.grouped {
            files.sort_by_key(|f| data.classifier.classify(&f.path).0.label());
        }
        files
    }
}

fn fully_staged(data: &Snapshot, path: &String) -> bool {
    data.staged.contains(path) && !data.unstaged.contains(path)
}

impl Sidebar {
    pub(super) fn update_home_changes(
        &mut self,
        source: &fleet::RemoteCheckout,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let changes = &mut self.checkout_panel.changes;
        if changes.refresh.is_none() && changes.pending.is_none() {
            self.refresh_home_status(source.clone(), cx);
        }
        self.ensure_change_inputs(window, cx);
    }

    fn refresh_home_status(&mut self, source: fleet::RemoteCheckout, cx: &mut Context<Self>) {
        let request = source.git_status(cx);
        self.checkout_panel.changes.refresh = Some(cx.spawn(async move |this, cx| {
            let result = request.await;
            let _ = this.update(cx, |this, cx| {
                if this.checkout_panel.remote_source.as_ref() != Some(&source)
                    || !source.is_current(cx)
                {
                    return;
                }
                this.receive_changes(result, cx);
            });
            cx.background_executor()
                .timer(STATUS_REFRESH_INTERVAL)
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.checkout_panel.remote_source.as_ref() == Some(&source) {
                    this.checkout_panel.changes.refresh = None;
                    cx.notify();
                }
            });
        }));
    }

    fn receive_changes(&mut self, result: Result<Snapshot, String>, cx: &mut Context<Self>) {
        let changes = &mut self.checkout_panel.changes;
        let refresh_pr = matches!(
            changes.pending.take(),
            Some(Pending::Refresh | Pending::Sync)
        );
        match result {
            Err(error) => {
                changes.stale = true;
                changes.error = Some(error);
            }
            Ok(data) => {
                if changes.stale {
                    changes.error = None;
                }
                changes.stale = false;
                let changed = changes
                    .snapshot
                    .as_ref()
                    .is_none_or(|old| old.revision != data.revision);
                let selected = changes.selected.clone();
                if data.files.len() < 2 {
                    changes.filter = None;
                    changes.grouped = false;
                }
                if data.upstream.is_some() {
                    changes.remote = None;
                }
                if selected
                    .as_ref()
                    .is_some_and(|path| !data.files.iter().any(|f| &f.path == path))
                {
                    changes.selected = changes.visible(&data, cx).first().map(|f| f.path.clone());
                }
                if changed {
                    let mut previous = std::mem::take(&mut changes.row_focus);
                    changes.row_focus = data
                        .files
                        .iter()
                        .map(|file| {
                            let focus = previous
                                .remove(&file.path)
                                .unwrap_or_else(|| [cx.focus_handle(), cx.focus_handle()]);
                            (file.path.clone(), focus)
                        })
                        .collect();
                }
                let read_pr = data.upstream.is_some()
                    && !data.head.is_empty()
                    && (refresh_pr
                        || changes.snapshot.as_ref().is_none_or(|old| {
                            old.head != data.head || old.upstream != data.upstream
                        }));
                changes.snapshot = Some(Rc::new(data));
                if changed || selected != changes.selected {
                    self.load_changes_patch(cx);
                }
                if read_pr {
                    self.load_changes_pr(false, cx);
                }
            }
        }
        cx.notify();
    }

    fn load_changes_patch(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.checkout_panel.remote_source.clone() else {
            return;
        };
        let state = &mut self.checkout_panel.changes;
        state.read = None;
        if !matches!(&state.patch, Some(Ok(review)) if state.selected.as_ref()==Some(&review.path))
        {
            state.patch = None;
        }
        let (Some(path), Some(snapshot)) = (state.selected.clone(), state.snapshot.as_ref()) else {
            return;
        };
        let revision = snapshot.revision.clone();
        let full = fully_staged(snapshot, &path);
        let request = source.read_page(Browse::WorkingPatch(path.clone()), cx);
        state.read = Some(cx.spawn(async move |this, cx| {
            let result = request.await;
            let result = cx
                .background_spawn(async move {
                    let page = result?;
                    let patch = serde_json::from_str::<Patch>(&page.text)
                        .map_err(|_| "Invalid working diff".to_string())?;
                    Ok((patch, page.working_hunks))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.checkout_panel.remote_source.as_ref() != Some(&source)
                    || !source.is_current(cx)
                {
                    return;
                }
                let state = &mut this.checkout_panel.changes;
                if state.selected.as_ref() != Some(&path)
                    || state
                        .snapshot
                        .as_ref()
                        .is_none_or(|s| s.revision != revision)
                {
                    return;
                }
                state.read = None;
                state.patch = Some(result.map(|(patch, targets)| {
                    let staged = if targets.is_empty() {
                        vec![Some(full)]
                    } else {
                        targets.iter().map(|item| item.map(|x| x.0)).collect()
                    };
                    Review {
                        path,
                        patch: Rc::new(patch),
                        targets,
                        staged,
                    }
                }));
                cx.notify();
            });
        }));
    }

    fn choose_change(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        let state = &mut self.checkout_panel.changes;
        if state.selected.as_ref() == Some(&path) {
            self.changes_close_diff(window, cx);
            return;
        }
        if state.pending.is_some() {
            return;
        }
        state.return_focus = window.focused(cx);
        state.reader.focus_on_open();
        state.selected = Some(path);
        self.load_changes_patch(cx);
        cx.notify();
    }

    fn changes_close_diff(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let changes = &mut self.checkout_panel.changes;
        changes.selected = None;
        changes.read = None;
        changes.patch = None;
        if let Some(handle) = changes.return_focus.take() {
            handle.focus(window, cx);
        }
        cx.notify();
    }

    pub(super) fn render_changes_frame(
        &mut self,
        reader: AnyElement,
        panel: AnyElement,
        frame: pane::Frame,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !frame.single {
            return self.wide_panel_layout(reader, panel, window, cx);
        }
        self.checkout_panel.toggle_available = false;
        let one = self
            .checkout_panel
            .changes
            .snapshot
            .as_ref()
            .is_some_and(|s| s.files.len() == 1);
        let fraction = if one { 0.525 } else { 0.392 };
        div()
            .size_full()
            .flex()
            .flex_col()
            .min_h_0()
            .child(
                div()
                    .w_full()
                    .h(gpui::relative(fraction))
                    .min_h_0()
                    .border_b_1()
                    .border_color(c::BORDER_SOFT())
                    .child(reader),
            )
            .child(div().flex_1().min_h_0().child(panel))
            .into_any_element()
    }

    pub(super) fn render_changes_reader(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let state = &mut self.checkout_panel.changes;
        if state.collapsed {
            return None;
        }
        let path = state.selected.as_ref()?;
        let view = match &state.patch {
            Some(Ok(review)) => reader::render(
                &mut state.reader,
                path,
                review.patch.clone(),
                &review.staged,
                reader::Activity {
                    busy: state.pending.is_some() || state.stale || state.read.is_some(),
                    spinning: state.pending == Some(Pending::Hunk),
                },
                window,
                cx,
            ),
            other => {
                let error = other.as_ref().and_then(|r| r.as_ref().err());
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(rpx(SPACE_MD))
                    .child(error.cloned().unwrap_or_else(|| "Loading diff…".into()))
                    .when(error.is_some(), |d| {
                        d.child(
                            transcript_action("retry-home-diff", "Retry", false, window, cx)
                                .icon(panel::glyph("refresh"))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.load_changes_patch(cx);
                                    cx.notify();
                                })),
                        )
                    })
                    .child(
                        transcript_action("close-home-diff", "Close", false, window, cx)
                            .icon(panel::glyph("close"))
                            .on_click(cx.listener(|this, _, w, cx| this.changes_close_diff(w, cx))),
                    )
                    .into_any_element()
            }
        };
        Some(
            div()
                .id("home-inline-diff")
                .debug_selector(|| "home-inline-diff".into())
                .size_full()
                .min_w_0()
                .min_h_0()
                .child(view)
                .into_any_element(),
        )
    }

    #[cfg(all(test, target_os = "macos"))]
    fn seed_changes_qa(
        &mut self,
        files: Vec<FileChange>,
        path: String,
        patch: Patch,
        staged: Vec<Option<bool>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut snapshot = Snapshot {
            files,
            upstream: Some("origin/main".into()),
            ..Default::default()
        };
        if staged.contains(&Some(true)) {
            snapshot.staged.push(path.clone());
            if let Patch::Text { hunks, .. } = &patch {
                snapshot.staged_lines = Some(
                    hunks
                        .iter()
                        .zip(&staged)
                        .filter(|(_, s)| **s == Some(true))
                        .map(|(h, _)| {
                            h.lines
                                .iter()
                                .filter(|l| l.kind != diff::LineKind::Context)
                                .count()
                        })
                        .sum(),
                );
            }
        }
        snapshot.unstaged = snapshot.files.iter().map(|f| f.path.clone()).collect();
        self.checkout_panel.changes = Changes {
            snapshot: Some(Rc::new(snapshot)),
            selected: Some(path.clone()),
            patch: Some(Ok(Review {
                path,
                patch: Rc::new(patch),
                targets: Vec::new(),
                staged,
            })),
            ..Default::default()
        };
        self.ensure_change_inputs(window, cx);
        if let Some(input) = &self.checkout_panel.changes.message {
            input.update(cx, |i, cx| {
                i.set_value("Update SIP peer settings", window, cx);
            });
        }
    }
}
