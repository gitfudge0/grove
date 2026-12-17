//! The desktop submits its reviewed checkout identity. The server owns teardown,
//! final verification and Git, even when the initiating client disappears.
use super::*;
use crate::remote::worktrees::{
    path_within_worktree, registered_project_at_path, ReviewedWorktree,
};
use grove_core::git;

struct Removal {
    project: String,
    skip: Arc<AtomicBool>,
    task: thread::JoinHandle<Result<()>>,
}

#[derive(Default)]
pub(super) struct Removals {
    running: BTreeMap<String, Removal>,
    finished: std::collections::VecDeque<(String, Result<(), String>)>,
}

impl Removals {
    pub(super) fn poll(&mut self, rt: &mut Runtime) {
        while let Some(id) = self
            .running
            .iter()
            .find(|(_, r)| r.task.is_finished())
            .map(|(id, _)| id.clone())
        {
            let Some(removal) = self.running.remove(&id) else {
                break;
            };
            let result = removal
                .task
                .join()
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Worktree worker stopped")));
            self.finished
                .push_back((id, result.map_err(|e| e.to_string())));
            if self.finished.len() > 128 {
                self.finished.pop_front();
            }
            rt.refresh();
        }
    }
    pub(super) fn busy(&self, project: &str) -> bool {
        self.running.values().any(|r| r.project == project)
    }
    pub(super) fn active(&self) -> bool {
        !self.running.is_empty()
    }

    pub(super) fn manage(
        &mut self,
        rt: &mut Runtime,
        command: &[String],
        jobs: &[Job],
    ) -> Result<String> {
        let args = command.iter().map(String::as_str).collect::<Vec<_>>();
        match args.as_slice() {
            ["tree-result", id] | ["tree-skip", id] => {
                if let Some(job) = self.running.get(*id) {
                    if args[0] == "tree-skip" {
                        job.skip.store(true, Ordering::Release);
                    }
                    return Ok("running".into());
                }
                let (_, result) = self
                    .finished
                    .iter()
                    .find(|(key, _)| key == id)
                    .context("Worktree outcome unknown. Refresh before retrying.")?;
                result.clone().map_err(anyhow::Error::msg)?;
                return Ok("done".into());
            }
            _ => {}
        }
        let path = args.get(1).context("Missing repository")?;
        let project = rt
            .store
            .workspace_projects(rt.store.workspaces.active)
            .find(|(_, p)| p.path == *path && !p.archived)
            .map(|(_, p)| p)
            .context("Project unavailable")?;
        ensure!(
            !self.busy(path) && !jobs.iter().any(|j| j.project.as_deref() == Some(path)),
            "A repository operation is already running"
        );
        match args.as_slice() {
            ["tree-create", repo, name, branch, base] => {
                let base: Option<String> = serde_json::from_str(base)?;
                let path = git::add_worktree_with_branch(
                    repo,
                    project.worktree_dir(),
                    name,
                    branch,
                    base.as_deref(),
                )?;
                if let Err(error) = git::copy_worktree_includes(repo, &path) {
                    tracing::warn!(%error,"Could not copy worktree includes");
                }
                rt.refresh();
                Ok(path)
            }
            ["tree-remove", repo, encoded, mode, id] => {
                ensure!(
                    id.len() == 43
                        && !self.running.contains_key(*id)
                        && !self.finished.iter().any(|(key, _)| key == id),
                    "Invalid or repeated worktree request"
                );
                let reviewed: ReviewedWorktree = serde_json::from_str(encoded)?;
                reviewed.verify(repo).map_err(anyhow::Error::msg)?;
                ensure!(
                    registered_project_at_path(
                        &rt.store.projects,
                        &reviewed.path,
                        &reviewed.canonical_path
                    )
                    .is_none(),
                    "Worktree contains a registered project"
                );
                ensure!(
                    !rt.sessions.values().any(|session| session.paths().any(|p| {
                        path_within_worktree(p, &reviewed.path, Some(&reviewed.canonical_path))
                    })),
                    "Close all sessions using this worktree before removal"
                );
                let script = match *mode {
                    "teardown" => project.scripts.teardown.clone(),
                    "project" => None,
                    _ => bail!("Invalid teardown mode"),
                };
                let skip = Arc::new(AtomicBool::new(false));
                let cancel = skip.clone();
                let root = repo.to_string();
                let task = thread::Builder::new().spawn(move || {
                    if let Some(script) = script.filter(|s| !s.trim().is_empty()) {
                        let mut command = sessions::script_command(&script);
                        grove_runtime::Terminal::apply_environment(&mut command);
                        command.cwd(&reviewed.path);
                        let mut child = grove_terminal::PtyHandle::spawn(command, 24, 80)?;
                        while !child.try_wait()? {
                            if cancel.load(Ordering::Acquire) {
                                child.terminate_and_wait()?;
                                break;
                            }
                            for _ in 0..32 {
                                if child.receiver().try_recv().is_err() {
                                    break;
                                }
                            }
                            thread::sleep(Duration::from_millis(20));
                        }
                    }
                    reviewed.verify(&root).map_err(anyhow::Error::msg)?;
                    git::remove_worktree(&root, &reviewed.path)?;
                    Ok(())
                })?;
                self.running.insert(
                    id.to_string(),
                    Removal {
                        project: repo.to_string(),
                        skip,
                        task,
                    },
                );
                Ok("running".into())
            }
            _ => bail!("Unknown worktree command"),
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use grove_core::{agent::Agent, storage::Store};
    use std::process::Command;

    #[test]
    fn teardown_revalidates_the_review_and_protects_all_session_roots() -> Result<()> {
        let root = tempfile::tempdir()?;
        let repo = root.path().join("main");
        let tree = root.path().join("linked");
        let git = |args: &[&str]| {
            assert!(Command::new("git")
                .current_dir(root.path())
                .args(args)
                .status()
                .unwrap()
                .success());
        };
        git(&["init", "-q", "main"]);
        git(&[
            "-C",
            "main",
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "initial",
        ]);
        git(&[
            "-C",
            "main",
            "worktree",
            "add",
            "-q",
            "-b",
            "topic",
            "../linked",
        ]);
        let path = repo.canonicalize()?.to_string_lossy().into_owned();
        let linked = tree.canonicalize()?.to_string_lossy().into_owned();
        let mut store = Store::default();
        store.projects.push(serde_json::from_value(
            serde_json::json!({"name":"Test","path":path}),
        )?);
        store.projects[0].scripts.teardown = Some("sleep 0.2; echo finished > ../marker".into());
        store.assign_project_to_active_workspace(&path);
        let mut rt = Runtime::new(store);
        rt.refresh();
        let grant = Grant {
            workspace: rt.store.workspaces.active,
            access: Access::Development,
        };
        let target = Target {
            project: path.clone(),
            checkout: path.clone(),
            ..Target::default()
        };
        let roots = [path.clone(), linked.clone()];
        for (access, workspace) in [
            (Access::Agents, grant.workspace),
            (Access::Development, grant.workspace + 1),
        ] {
            assert!(
                sessions::checked_roots(&rt, &Grant { access, workspace }, &target, &roots)
                    .is_err()
            );
        }
        assert!(sessions::checked_roots(&rt, &grant, &target, &roots[1..]).is_err());
        for provider in ["Codex", "Claude"] {
            let mut saved = sessions::fresh(provider, "Test", &path)?;
            saved.roots = sessions::checked_roots(&rt, &grant, &target, &roots)?;
            let restored = serde_json::from_slice(&serde_json::to_vec(&saved)?)?;
            let args = sessions::args(&rt.store, &restored)?;
            assert!(
                args.windows(2)
                    .any(|pair| pair[0] == "--add-dir" && pair[1] == linked),
                "{provider}: {args:?}"
            );
        }
        let launch = |rt: &mut Runtime, extra: &str| {
            sessions::launch_roots(
                rt,
                &grant,
                &target,
                Agent::Terminal,
                vec![path.clone(), extra.into()],
            )
        };
        assert!(launch(&mut rt, &path).is_err());
        assert!(launch(&mut rt, root.path().to_str().unwrap()).is_err());
        let id = launch(&mut rt, &linked)?;
        let mut archived = rt.store.clone();
        archived.projects[0].archived = true;
        assert!(rt.check_registration_change(&archived).is_err());
        let mut removals = Removals::default();
        let request = || {
            let listed = git::list_worktrees_checked(&path).unwrap();
            let review =
                ReviewedWorktree::from_checkout(listed.iter().find(|w| w.path == linked).unwrap())
                    .unwrap();
            vec![
                "tree-remove".into(),
                path.clone(),
                serde_json::to_string(&review).unwrap(),
                "teardown".into(),
                random(),
            ]
        };
        let stale = request();
        assert!(removals
            .manage(&mut rt, &stale, &[])
            .unwrap_err()
            .to_string()
            .contains("sessions"));
        rt.sessions.remove(&id);
        git(&["-C", "linked", "switch", "-q", "-c", "replacement"]);
        assert!(removals.manage(&mut rt, &stale, &[]).is_err());
        assert!(tree.exists());
        let valid = request();
        assert_eq!(removals.manage(&mut rt, &valid, &[])?, "running");
        assert!(removals.manage(&mut rt, &valid, &[]).is_err());
        let end = Instant::now() + Duration::from_secs(8);
        while removals.active() {
            assert!(Instant::now() < end);
            removals.poll(&mut rt);
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(
            removals.manage(&mut rt, &["tree-result".into(), valid[4].clone()], &[])?,
            "done"
        );
        assert!(!tree.exists());
        assert_eq!(
            fs_err::read_to_string(root.path().join("marker"))?.trim(),
            "finished"
        );
        assert!(rt.owner(grant.workspace, &linked).is_none());
        Ok(())
    }
}
