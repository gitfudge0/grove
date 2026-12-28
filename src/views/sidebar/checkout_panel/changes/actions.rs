use super::*;

impl Sidebar {
    pub(super) fn ensure_change_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let changes = &mut self.checkout_panel.changes;
        let Some(data) = &changes.snapshot else {
            return;
        };
        if !data.staged.is_empty() && changes.message.is_none() {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder("Describe the change"));
            cx.subscribe_in(&input, window, |this, field, event: &InputEvent, _, cx| {
                if this.checkout_panel.changes.message.as_ref() != Some(field) {
                    return;
                }
                match event {
                    InputEvent::PressEnter { shift: false, .. } => this.submit_changes(false, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                }
            })
            .detach();
            changes.message = Some(input);
        }
        if data.upstream.is_none()
            && data.files.is_empty()
            && !data.head.is_empty()
            && changes.remote.is_none()
        {
            let input = cx.new(|cx| InputState::new(window, cx).default_value("origin"));
            cx.subscribe_in(&input, window, |this, field, event: &InputEvent, _, cx| {
                if this.checkout_panel.changes.remote.as_ref() != Some(field) {
                    return;
                }
                match event {
                    InputEvent::PressEnter { shift: false, .. } => this.submit_changes(true, cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                }
            })
            .detach();
            changes.remote = Some(input);
        }
    }

    pub(super) fn submit_changes(&mut self, publish: bool, cx: &mut Context<Self>) {
        let state = &self.checkout_panel.changes;
        let Some(data) = &state.snapshot else { return };
        let input = if publish {
            &state.remote
        } else {
            &state.message
        };
        let Some(input) = input else { return };
        let text = input.read(cx).value().trim().to_owned();
        if text.is_empty() {
            return;
        }
        if publish && data.files.is_empty() && data.upstream.is_none() {
            self.run_changes(Pending::Sync, Repo::Edit(Edit::Publish(text)), cx);
        } else if !publish && !data.staged.is_empty() {
            self.run_changes(Pending::Commit, Repo::Commit(text), cx);
        }
    }

    pub(super) fn file_keys(
        &mut self,
        event: &gpui::KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        if !matches!(
            key,
            "escape" | "/" | "up" | "down" | "left" | "right" | "home" | "end" | "enter"
        ) || event.keystroke.modifiers.modified()
        {
            return;
        }
        let state = &self.checkout_panel.changes;
        let Some(data) = &state.snapshot else { return };
        let focused = |input: &Entity<InputState>| input.read(cx).focus_handle(cx).is_focused(w);
        if state.pending.is_some()
            || state.message.as_ref().is_some_and(focused)
            || state.remote.as_ref().is_some_and(focused)
        {
            return;
        }
        let field = state.filter.as_ref().filter(|input| focused(input));
        let files = state.visible(data, cx);
        let current = files.iter().enumerate().find_map(|(i, file)| {
            state
                .row_focus
                .get(&file.path)?
                .iter()
                .position(|f| f.is_focused(w))
                .map(|column| (i, column))
        });
        match (key, field, current) {
            ("escape", Some(input), _) => {
                if input.read(cx).value().is_empty() {
                    self.toggle_file_filter(w, cx);
                } else {
                    input.update(cx, |input, cx| input.set_value("", w, cx));
                }
            }
            ("/", None, _) if data.files.len() > 1 => {
                if let Some(input) = &state.filter {
                    input.read(cx).focus_handle(cx).focus(w, cx);
                } else {
                    self.checkout_panel.changes.collapsed = false;
                    self.toggle_file_filter(w, cx);
                }
            }
            ("left" | "right", None, Some((i, _))) => {
                let path = &files[i].path;
                if (key == "right") != (Some(path) == state.selected.as_ref()) {
                    self.choose_change(path.clone(), w, cx);
                } else if key == "right" {
                    self.checkout_panel.changes.reader.focus_on_open();
                }
            }
            _ => {
                let (index, column) = match (key, field, current) {
                    ("enter" | "down", Some(_), _) => (0, 0),
                    ("up", None, Some((i, c))) => (i.saturating_sub(1), c),
                    ("down", None, Some((i, c))) => ((i + 1).min(files.len() - 1), c),
                    ("home", None, Some((_, c))) => (0, c),
                    ("end", None, Some((_, c))) => (files.len() - 1, c),
                    _ => return,
                };
                let Some(file) = files.get(index) else { return };
                let Some(pair) = state.row_focus.get(&file.path) else {
                    return;
                };
                let headers = if state.grouped {
                    let mut groups = files[..=index]
                        .iter()
                        .map(|f| data.classifier.classify(&f.path).0)
                        .collect::<Vec<_>>();
                    groups.dedup();
                    groups.len()
                } else {
                    0
                };
                state.list.scroll_to_item(index + headers);
                pair[column].focus(w, cx);
            }
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn toggle_file_filter(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let changes = &mut self.checkout_panel.changes;
        if changes.filter.take().is_none() {
            let input = cx.new(|cx| InputState::new(w, cx).placeholder("Filter files by path"));
            cx.subscribe_in(&input, w, |this, input, event: &InputEvent, window, cx| {
                let state = &mut this.checkout_panel.changes;
                if state.filter.as_ref() != Some(input) {
                    return;
                }
                let Some(data) = state.snapshot.as_ref() else {
                    return;
                };
                let visible = state.visible(data, cx);
                let first = visible.first().map(|f| f.path.clone());
                match event {
                    InputEvent::Change => {
                        state
                            .list
                            .set_offset(gpui::point(gpui::px(0.), gpui::px(0.)));
                        if state
                            .selected
                            .as_ref()
                            .is_some_and(|p| !visible.iter().any(|f| &f.path == p))
                            && first.is_some()
                        {
                            state.selected = first;
                            this.load_changes_patch(cx);
                        }
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => {
                        if let Some(path) = first.filter(|p| Some(p) != state.selected.as_ref()) {
                            this.choose_change(path, window, cx);
                        }
                    }
                    _ => {}
                }
            })
            .detach();
            input.update(cx, |i, cx| i.focus(w, cx));
            changes.filter = Some(input);
        }
        cx.notify();
    }

    pub(super) fn refresh_changes(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.checkout_panel.remote_source.clone() else {
            return;
        };
        let state = &mut self.checkout_panel.changes;
        if state.pending.is_some() {
            return;
        }
        state.pending = Some(Pending::Refresh);
        state.error = None;
        self.refresh_home_status(source, cx);
        cx.notify();
    }

    pub(super) fn run_changes(&mut self, action: Pending, op: Repo, cx: &mut Context<Self>) {
        let Some(source) = self.checkout_panel.remote_source.clone() else {
            return;
        };
        let state = &mut self.checkout_panel.changes;
        if !state.ready() || !source.is_current(cx) {
            return;
        }
        let Some(data) = &state.snapshot else { return };
        let discarding = matches!(op, Repo::Edit(Edit::SaveEdits));
        let request = source.git_run(data.revision.clone(), op, cx);
        state.refresh = None;
        state.pending = Some(action.clone());
        state.error = None;
        cx.notify();
        // A submitted operation is never replayed. Only the originating
        // checkout can receive its completion, even after a round trip.
        state.operation = Some(cx.spawn(async move |this, cx| {
            let result = request.await;
            let _ = this.update(cx, |this, cx| {
                if this.checkout_panel.remote_source.as_ref() != Some(&source)
                    || !source.is_current(cx)
                {
                    return;
                }
                let state = &mut this.checkout_panel.changes;
                if state.pending.as_ref() != Some(&action) {
                    return;
                }
                match result {
                    Ok(()) if action == Pending::Commit => state.message = None,
                    Ok(()) if discarding => state.discarded_path = state.selected.clone(),
                    Ok(()) if action == Pending::Undo => {
                        if let Some(path) = state.discarded_path.take() {
                            state.selected = Some(path);
                        }
                    }
                    Ok(()) => {}
                    Err(message) => state.error = Some(message),
                }
                this.refresh_home_status(source, cx);
            });
        }));
    }

    pub(super) fn stage_path(&mut self, path: String, button: Pending, cx: &mut Context<Self>) {
        let Some(data) = &self.checkout_panel.changes.snapshot else {
            return;
        };
        if !data.files.iter().any(|f| f.path == path) {
            return;
        }
        let edit = Edit::Files {
            staged: fully_staged(data, &path),
            paths: vec![path],
        };
        self.run_changes(button, Repo::Edit(edit), cx);
    }

    pub(super) fn changes_stage_hunk(
        &mut self,
        index: Option<usize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = &self.checkout_panel.changes;
        if state.read.is_some() {
            return;
        }
        let Some(path) = state.selected.clone() else {
            return;
        };
        let Some(Ok(review)) = &state.patch else {
            return;
        };
        let Some(index) = index else {
            return self.stage_path(path, Pending::Hunk, cx);
        };
        let Some(Some((staged, index, digest))) = review.targets.get(index).copied() else {
            return;
        };
        self.run_changes(
            Pending::Hunk,
            Repo::Edit(Edit::Hunk {
                path,
                staged,
                index,
                digest,
            }),
            cx,
        );
    }

    pub(super) fn toggle_changes_pr(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.checkout_panel.changes;
        if state.pr_open || state.pr.is_some() {
            state.pr_open = !state.pr_open;
        } else if state.pr_task.is_none() {
            self.load_changes_pr(true, cx);
        }
        cx.notify();
    }

    // Query PRs separately on branch/head transitions and explicit refresh.
    // GitHub availability must never gate the local file list or staging.
    pub(super) fn load_changes_pr(&mut self, explicit: bool, cx: &mut Context<Self>) {
        let Some(source) = self.checkout_panel.remote_source.clone() else {
            return;
        };
        let state = &mut self.checkout_panel.changes;
        let request = source.read_page(Browse::PullRequest, cx);
        state.pr_task = Some(cx.spawn(async move |this, cx| {
            let result = request.await;
            let _ = this.update(cx, |this, cx| {
                if this.checkout_panel.remote_source.as_ref() != Some(&source)
                    || !source.is_current(cx)
                {
                    return;
                }
                let state = &mut this.checkout_panel.changes;
                state.pr_task = None;
                let (pr, text) = match result {
                    Ok(page) => (page.pull_request, page.text),
                    Err(error) => (None, error),
                };
                state.pr = pr;
                state.pr_open = explicit || (state.pr_open && state.pr.is_some());
                state.pr_details = (explicit || state.pr.is_some()).then_some(text);
                cx.notify();
            });
        }));
    }
}
