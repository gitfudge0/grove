//! Home scope belongs to one computer. Never probe host paths on the controller.
use super::*;
use gpui::Focusable;

// A deferred desktop update can leave the local server on an older protocol.
pub(super) fn show_scope_action(key: &str, access: Access, state: &State) -> bool {
    access == Access::Development && (key == local::KEY || state.scoped_start)
}

impl Choice {
    pub(super) fn validate_scope(&self, state: &State) -> Result<()> {
        if self.roots.is_empty() {
            return Ok(());
        }
        ensure!(
            state.scoped_start,
            "Across worktrees is unavailable on this computer"
        );
        let mut seen = std::collections::HashSet::new();
        ensure!(self.roots.len() <= 64, "Select at most 64 worktrees");
        ensure!(
            self.roots[0].path == self.target.checkout
                && self.roots[0].project_path == self.target.project
                && self.roots.iter().all(|root| seen.insert(&root.path)
                    && state.projects.contains(&root.project_path)
                    && state
                        .checkouts
                        .get(&root.project_path)
                        .is_some_and(|rows| rows.iter().any(|(path, _)| path == &root.path))),
            "Worktree unavailable. Review Across worktrees."
        );
        Ok(())
    }

    fn set_scope(&mut self, mut roots: Vec<ScopeTarget>, cwd: &str, state: &State) -> Result<()> {
        let primary = roots
            .iter()
            .position(|t| t.path == cwd)
            .context("Choose a worktree")?;
        let mut next = self.clone();
        roots[..=primary].rotate_right(1);
        if next.target.checkout != cwd || next.target.project != roots[0].project_path {
            if next.target.project != roots[0].project_path {
                next.project(roots[0].project_path.clone());
            }
            next.target.checkout = cwd.into();
            next.clear_catalogs();
        }
        next.roots = roots;
        next.validate_scope(state)?;
        next.reconcile(state);
        *self = next;
        Ok(())
    }
}

impl Fleet {
    pub(super) fn open_scope(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.selected.clone() else {
            return;
        };
        let (Some(panel), Some(choice)) = (self.clients.get(&key), self.choices.get(&key)) else {
            return;
        };
        let client = panel.read(cx);
        if !client.online || !show_scope_action(&key, client.access, &client.state) {
            return;
        }
        if !client.state.scoped_start {
            cx.emit(Attention(
                "To use Across worktrees, reopen Grove and choose Restart and update. This stops running agents and terminals.".into(),
            ));
            return;
        }
        let state = &client.state;
        let generation = state.generation.clone();
        let workspace = state.workspace_identity.clone();
        let mut symbols = Vec::new();
        let mut projects = Vec::new();
        let mut targets = Vec::new();
        for (project, path) in state.projects.iter().enumerate() {
            let (name, symbol) = project_details(state, path);
            symbols.push(symbol);
            projects.push((project, name.clone(), path.clone()));
            for (checkout, branch) in state.checkouts.get(path).into_iter().flatten() {
                targets.push(ScopeTarget {
                    project,
                    project_name: name.clone(),
                    project_path: path.clone(),
                    path: checkout.clone(),
                    branch: branch.clone(),
                });
            }
        }
        let cwd = choice.target.checkout.clone();
        let selected = if choice.roots.is_empty() {
            if choice.target.project.is_empty() {
                vec![]
            } else {
                vec![cwd.clone()]
            }
        } else {
            choice.roots.iter().map(|t| t.path.clone()).collect()
        };
        let focus = w.focused(cx);
        let picker = cx
            .new(|cx| ScopePicker::build(projects, selected, cwd, Some((symbols, targets)), w, cx));
        cx.subscribe_in(&picker, w, move |this, _, event, w, cx| {
            this.scope_picker = None;
            if let ScopePickerEvent::Applied(roots, cwd) = event {
                let result = (|| -> Result<()> {
                    ensure!(this.selected.as_ref() == Some(&key), "Computer changed");
                    let client = this.clients.get(&key).context("Computer removed")?.read(cx);
                    ensure!(
                        client.online
                            && client.access == Access::Development
                            && client.state.generation == generation
                            && client.state.workspace_identity == workspace,
                        "Computer changed. Review Across worktrees."
                    );
                    this.choices
                        .get_mut(&key)
                        .context("Destination changed")?
                        .set_scope(roots.clone(), cwd, &client.state)
                })();
                this.note = result.err().map_or_else(String::new, |e| e.to_string());
                this.prepare_models(cx);
            }
            if let Some(focus) = &focus {
                focus.focus(w, cx);
            }
            cx.notify();
        })
        .detach();
        picker.focus_handle(cx).focus(w, cx);
        self.scope_picker = Some(picker);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn deferred_local_update_keeps_scope_discoverable_without_granting_remote_access() {
        let mut state = State::default();
        assert!(show_scope_action(local::KEY, Access::Development, &state));
        assert!(!show_scope_action("remote", Access::Development, &state));
        state.scoped_start = true;
        assert!(show_scope_action("remote", Access::Development, &state));
        for key in [local::KEY, "remote"] {
            for access in [Access::View, Access::Agents] {
                assert!(!show_scope_action(key, access, &state));
            }
        }
    }

    #[test]
    fn scoped_home_keeps_primary_and_rejects_lost_access_or_missing_secondary() {
        let mut state = State {
            generation: "g".into(),
            scoped_start: true,
            detailed_catalogs: true,
            agents: vec!["Claude".into(), "Codex".into()],
            ..Default::default()
        };
        let mut targets = Vec::new();
        for (project, path) in ["/one", "/two"].into_iter().enumerate() {
            state.projects.push(path.into());
            state
                .checkouts
                .insert(path.into(), vec![(path.into(), "main".into())]);
            targets.push(ScopeTarget {
                project,
                project_name: path.into(),
                project_path: path.into(),
                path: path.into(),
                branch: "main".into(),
            });
        }
        for agent in ["Codex", "Claude"] {
            let mut choice = Choice::default();
            choice.reconcile(&state);
            choice.set_scope(targets.clone(), "/two", &state).unwrap();
            choice.agent = agent.into();
            choice
                .catalogs
                .insert(agent.into(), Ok(std::rc::Rc::default()));
            choice.validate(&state).unwrap();
            assert_eq!(choice.roots[0].path, "/two");
            assert_eq!(choice.target.checkout, "/two");
            assert_eq!(choice.roots[1].path, "/one");
            state.scoped_start = false;
            assert!(choice.validate(&state).is_err());
            state.scoped_start = true;
            let removed = state.checkouts.remove("/one").unwrap();
            assert!(choice.validate(&state).is_err());
            assert!(choice.set_scope(targets.clone(), "/one", &state).is_err());
            assert_eq!(choice.target.checkout, "/two");
            state.checkouts.insert("/one".into(), removed);
            choice
                .set_scope(vec![targets[0].clone()], "/one", &state)
                .unwrap();
            assert_eq!(choice.roots.len(), 1);
            choice.project("/two".into());
            assert_eq!(choice.roots, Vec::new());
        }
    }
}
