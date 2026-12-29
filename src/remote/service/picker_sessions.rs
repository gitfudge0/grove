//! A picker confirmation authorizes stopping exactly the reviewed sessions.
//! Never infer permission to close a session merely from a matching path.
use super::*;
use crate::remote::worktrees::{
    path_within_worktree, registered_project_at_path, ReviewedWorktree,
};
use grove_core::storage::{Project, Store};

pub(crate) fn checked_path(store: &Store, target: &Target) -> Result<std::path::PathBuf> {
    let canonical = fs_err::canonicalize(&target.checkout).context("Worktree unavailable")?;
    ensure!(
        registered_project_at_path(&store.projects, &target.checkout, &canonical).is_none(),
        "This worktree contains a registered project."
    );
    Ok(canonical)
}

pub(crate) fn entry(
    id: u64,
    native: Option<&provider::Snapshot>,
    fallback: &str,
) -> (String, String) {
    match native {
        Some(s) => (
            // A new turn, including one started under the same title, needs a
            // new confirmation. The provider's thread ID stays on the host.
            format!(
                "{id}:{}",
                grove_core::visuals::digest(
                    serde_json::json!([s.saved.key, s.turn_id])
                        .to_string()
                        .as_bytes()
                )
            ),
            format!(
                "{} · {}",
                s.saved.provider.label(),
                s.saved
                    .title
                    .as_ref()
                    .unwrap_or(&s.saved.label)
                    .chars()
                    .take(180)
                    .collect::<String>()
            ),
        ),
        None => (id.to_string(), fallback.chars().take(180).collect()),
    }
}

#[derive(Default)]
pub(super) struct Affected {
    ids: Vec<u64>,
    pub(super) entries: Vec<(String, String)>,
}

pub(super) fn affected(rt: &Runtime, g: &Grant, t: &Target) -> Result<Affected> {
    let canonical = checked_path(&rt.store, t)?;
    let mut result = Affected::default();
    for (&id, s) in &rt.sessions {
        if !s
            .paths()
            .any(|path| path_within_worktree(path, &t.checkout, Some(&canonical)))
        {
            continue;
        }
        ensure!(
            rt.visible(g.workspace, s)
                && !s.projectless()
                && s.paths().all(|path| path == t.checkout),
            "Close sessions spanning other checkouts before deleting this worktree."
        );
        let row = match &s.process {
            Process::Agent(a) => {
                ensure!(a.state.saved.cwd == t.checkout, "Session scope changed.");
                entry(id, Some(&a.state), "")
            }
            Process::Terminal(term) => entry(id, None, &format!("{} · #{id}", term.agent.label())),
        };
        result.ids.push(id);
        result.entries.push(row);
    }
    Ok(result)
}

pub(super) fn remove(
    rt: &mut Runtime,
    g: &Grant,
    c: &Connection,
    p: &Project,
    t: &Target,
    review: &picker::Review,
    discard: bool,
) -> Result<Response> {
    let tree = rt
        .trees
        .get(&p.path)
        .into_iter()
        .flatten()
        .find(|tree| tree.path == t.checkout && tree.branch == review.branch)
        .context("Checkout changed. Review deletion again.")?;
    let identity = ReviewedWorktree::from_checkout(tree).map_err(anyhow::Error::msg)?;
    picker::validate_remove(p, t, review, discard)?;
    let current = affected(rt, g, t)?;
    ensure!(
        current.entries == review.sessions,
        "Sessions changed. Review deletion again."
    );
    // This runs on the command owner, as does FinishSession. It admits no new
    // sessions between checking the exact list and refreshing the inventory.
    for id in current.ids {
        ensure!(c.active(), "Connection closed. Worktree retained.");
        if let Process::Agent(agent) =
            &mut rt.sessions.get_mut(&id).context("Session changed")?.process
        {
            agent
                .archive()
                .context("Could not save session history. Worktree retained.")?;
        }
        let stopped = rt.sessions.remove(&id).context("Session changed")?;
        rt.changed();
        match stopped.process {
            Process::Agent(agent) => {
                closed::remember_checkout(&agent.state.saved, g.workspace, t, &identity)
                    .context("Could not link the archived chat. Worktree retained.")?;
            }
            Process::Terminal(term) => term
                .terminate_and_wait()
                .context("Could not stop terminal. Worktree retained.")?,
        }
    }
    ensure!(c.active(), "Connection closed. Worktree retained.");
    picker::remove(p, t, review, discard)?;
    Ok(Response::PickerDone(p.path.clone()))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::remote::checkout::git_output;

    #[test]
    fn picker_removal_rechecks_codex_and_claude_and_keeps_read_only_history() -> Result<()> {
        // Real Git and archive storage, with dormant providers. Never write fixtures
        // to a developer's session-history directory or mutate global env in-process.
        const CHILD: &str = "GROVE_PICKER_REMOVAL_FIXTURE";
        let Some(root) = std::env::var_os(CHILD) else {
            let root = tempfile::tempdir()?;
            let status = std::process::Command::new(std::env::current_exe()?)
                .args([
                    "--exact",
                    std::thread::current().name().context("test name")?,
                ])
                .env(CHILD, root.path())
                .env("HOME", root.path())
                .env("GROVE_CONFIG_DIR", root.path())
                .status()?;
            ensure!(status.success(), "isolated fixture failed");
            return Ok(());
        };
        let dir = std::path::PathBuf::from(root).canonicalize()?;
        assert_eq!(config_dir()?.canonicalize()?, dir);
        let project = dir.join("main");
        fs_err::create_dir(&project)?;
        let repo = project.to_str().context("test path")?;
        git_output(repo, &["init", "-q", "-b", "main"])?;
        git_output(
            repo,
            &[
                "-c",
                "user.name=Grove",
                "-c",
                "user.email=test@example.invalid",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "--allow-empty",
                "-qm",
                "init",
            ],
        )?;
        git_output(repo, &["worktree", "add", "-qb", "topic", "../linked"])?;
        let target = Target {
            project: repo.into(),
            checkout: dir.join("linked").to_string_lossy().into_owned(),
            ..Target::default()
        };
        let p: Project = serde_json::from_value(serde_json::json!({"name":"Sample","path":repo}))?;
        let mut store = Store::default();
        store.projects.push(p.clone());
        store.assign_project_to_active_workspace(repo);
        let grant = Grant {
            workspace: store.workspaces.active,
            access: Access::Development,
        };
        let connection = Connection {
            peer: local::KEY.into(),
            enabled: Arc::new(AtomicBool::new(true)),
            sharing: Arc::new(AtomicBool::new(true)),
            id: random(),
            upload: None,
            history: Arc::default(),
            artifacts: Arc::default(),
        };
        let mut rt = Runtime::new(store);
        rt.refresh();
        let mut review = picker::inspect(&p, &target)?;
        let identity = ReviewedWorktree::from_checkout(
            rt.trees[repo]
                .iter()
                .find(|tree| tree.path == target.checkout)
                .unwrap(),
        )
        .unwrap();
        for provider in [Provider::Codex, Provider::Claude] {
            let mut saved = SavedSession::empty(
                format!("fixture-{provider:?}"),
                provider,
                "Sample".into(),
                target.checkout.clone(),
            );
            saved.title = Some("Test conversation".into());
            // Simulate interruption between archive and the final Git check.
            fs_err::create_dir_all(provider::session_history_dir().unwrap())?;
            closed::remember_checkout(&saved, grant.workspace, &target, &identity)?;
            assert!(!closed::removed_checkout(&saved.key));
            rt.restore(saved);
        }
        assert!(remove(&mut rt, &grant, &connection, &p, &target, &review, false).is_err());
        assert_eq!(rt.sessions.len(), 2);
        review.sessions = affected(&rt, &grant, &target)?.entries;
        assert_eq!(review.sessions.len(), 2);
        let id = *rt.sessions.keys().next().unwrap();
        let Process::Agent(agent) = &mut rt.sessions.get_mut(&id).unwrap().process else {
            unreachable!()
        };
        agent.state.turn_id = Some("new-turn".into());
        assert!(remove(&mut rt, &grant, &connection, &p, &target, &review, false).is_err());
        assert_eq!(rt.sessions.len(), 2);
        review.sessions = affected(&rt, &grant, &target)?.entries;
        let mut foreign = SavedSession::empty(
            "other".into(),
            Provider::Claude,
            "Sample".into(),
            repo.into(),
        );
        foreign.roots.push(grove_core::session_meta::ContextRoot {
            project: "Sample".into(),
            wt_path: target.checkout.clone(),
        });
        let other = rt.restore(foreign);
        assert!(affected(&rt, &grant, &target).is_err());
        rt.sessions.remove(&other);
        rt.store.projects.push(serde_json::from_value(
            serde_json::json!({"name":"nested","path":dir.join("linked/nested")}),
        )?);
        assert!(affected(&rt, &grant, &target).is_err());
        rt.store.projects.pop();
        connection.enabled.store(false, Ordering::Release);
        assert!(remove(&mut rt, &grant, &connection, &p, &target, &review, false).is_err());
        assert_eq!(rt.sessions.len(), 2);
        connection.enabled.store(true, Ordering::Release);
        remove(&mut rt, &grant, &connection, &p, &target, &review, false)?;
        rt.refresh();
        assert!(rt.sessions.is_empty());
        assert!(!dir.join("linked").exists());
        // Reusing the same path and branch cannot restore the previous identity.
        git_output(repo, &["worktree", "add", "-q", "../linked", "topic"])?;
        rt.refresh();
        assert!(closed::removed_checkout("fixture-Codex"));
        for (workspace, count) in [(grant.workspace, 2), (grant.workspace + 1, 0)] {
            let scope = closed::Scope::new(&rt, workspace, "test".into());
            let Response::Closed(rows, _) = scope.read(
                &connection,
                grant.access,
                archive::Request::Search(String::new(), 0),
            )?
            else {
                unreachable!()
            };
            assert_eq!(rows.len(), count);
            assert!(rows
                .iter()
                .all(|row| !row.reopen && row.target.project == repo));
        }
        Ok(())
    }
}
