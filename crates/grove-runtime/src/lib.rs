//! The single writer for live Grove sessions. Clients own selections and drafts.
mod agent;
mod terminal;

pub use agent::Agent;
use anyhow::{ensure, Context, Result};
use grove_core::{
    git,
    provider::{self, SavedSession},
    storage::{self, Store},
};
use std::{
    collections::BTreeMap,
    path::Path,
    time::{Duration, Instant},
};
pub use terminal::Terminal;

pub enum Process {
    Agent(Box<Agent>),
    Terminal(Box<Terminal>),
}

pub struct Session {
    pub cwd: String,
    pub process: Process,
}

impl Session {
    pub fn projectless(&self) -> bool {
        matches!(&self.process, Process::Agent(a) if a.state.saved.project.is_empty())
    }

    pub fn paths(&self) -> impl Iterator<Item = &str> {
        let (term, agent) = match &self.process {
            Process::Terminal(t) => (t.additional_roots.as_slice(), &[][..]),
            Process::Agent(a) => (&[][..], a.state.saved.roots.as_slice()),
        };
        std::iter::once(self.cwd.as_str())
            .chain(term.iter().map(String::as_str))
            .chain(agent.iter().map(|root| root.wt_path.as_str()))
    }
}

pub struct Runtime {
    pub store: Store,
    pub sessions: BTreeMap<u64, Session>,
    pub trees: BTreeMap<String, Vec<git::Worktree>>,
    sequence: u64,
    revision: u64,
}

impl Runtime {
    pub fn recover() -> Result<Self> {
        let mut runtime = Self::new(storage::load()?);
        runtime.refresh();
        let recovered = provider::load_sessions().map_err(anyhow::Error::msg)?;
        for warning in recovered.warnings {
            tracing::warn!(%warning, "Grove session recovery");
        }
        for saved in recovered.sessions {
            runtime.restore(saved);
        }
        Ok(runtime)
    }

    pub fn new(store: Store) -> Self {
        Self {
            store,
            sessions: BTreeMap::new(),
            trees: BTreeMap::new(),
            sequence: 0,
            revision: 1,
        }
    }

    pub fn refresh(&mut self) {
        self.trees = self
            .store
            .projects
            .iter()
            .map(|project| (project.path.clone(), git::list_worktrees(&project.path)))
            .collect();
        self.changed();
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn changed(&mut self) {
        self.revision += 1;
    }

    // Resolve ownership across all workspaces before applying the caller's grant.
    fn checkout_project(&self, cwd: &str) -> Option<&storage::Project> {
        self.store
            .projects
            .iter()
            .find(|p| p.path == cwd)
            .or_else(|| {
                let mut matches = self.store.projects.iter().filter(|p| {
                    self.trees
                        .get(&p.path)
                        .is_some_and(|trees| trees.iter().any(|t| t.path == cwd))
                });
                let owner = matches.next()?;
                matches.next().is_none().then_some(owner)
            })
    }

    pub fn owner(&self, workspace: u64, cwd: &str) -> Option<&storage::Project> {
        let project = self.checkout_project(cwd)?;
        (!project.archived && self.store.project_workspace_id(&project.path) == workspace)
            .then_some(project)
    }

    /// Resolve a session once for the local sidebar. As with a scoped request,
    /// every root must be visible in the same workspace.
    pub fn session_workspace(&self, session: &Session) -> Option<u64> {
        let workspace = match &session.process {
            Process::Agent(a) if session.projectless() => a.state.saved.projectless_workspace?,
            _ => self
                .store
                .project_workspace_id(&self.checkout_project(&session.cwd)?.path),
        };
        self.visible(workspace, session).then_some(workspace)
    }

    pub fn visible(&self, workspace: u64, session: &Session) -> bool {
        if let Process::Agent(a) = &session.process {
            let saved = &a.state.saved;
            if saved.project.is_empty() {
                return saved.roots.is_empty() && saved.projectless_workspace == Some(workspace);
            }
        }
        session.paths().all(|path| {
            self.owner(workspace, path)
                .is_some_and(|project| !project.archived)
        })
    }

    /// A desktop with a stale local registry cannot hide or split an active
    /// session. Moving every root together to another workspace is allowed.
    pub fn check_registration_change(&self, next: &Store) -> Result<()> {
        for session in self.sessions.values() {
            if session.projectless() {
                continue;
            }
            let Some(workspace) = self
                .store
                .workspaces
                .rows
                .iter()
                .find(|w| self.visible(w.id, session))
            else {
                continue;
            };
            let mut destination = None;
            for path in session.paths() {
                let previous = self
                    .owner(workspace.id, path)
                    .context("Session checkout unavailable")?;
                ensure!(
                    next.projects
                        .iter()
                        .any(|p| p.path == previous.path && !p.archived),
                    "Close sessions before removing or archiving {}",
                    previous.name
                );
                ensure!(
                    !next
                        .projects
                        .iter()
                        .any(|p| p.path == path && p.path != previous.path),
                    "Close sessions before changing checkout ownership"
                );
                let id = next.project_workspace_id(&previous.path);
                ensure!(
                    destination.replace(id).is_none_or(|old| old == id),
                    "Move all session roots together or close the multi-root session first"
                );
            }
        }
        Ok(())
    }

    pub fn insert(&mut self, cwd: String, process: Process) -> u64 {
        self.sequence += 1;
        self.sessions
            .insert(self.sequence, Session { cwd, process });
        self.changed();
        self.sequence
    }

    pub fn restore(&mut self, saved: SavedSession) -> u64 {
        self.insert(
            saved.cwd.clone(),
            Process::Agent(Box::new(Agent::dormant(saved))),
        )
    }

    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        for session in self.sessions.values_mut() {
            changed |= match &mut session.process {
                Process::Agent(agent) => agent.poll(),
                Process::Terminal(term) => term.poll(),
            };
        }
        if changed {
            self.changed();
        }
        changed
    }

    pub fn shutdown(&mut self) -> Result<()> {
        let mut pending = Vec::new();
        for (_, session) in std::mem::take(&mut self.sessions) {
            if let Process::Agent(mut agent) = session.process {
                pending.extend(agent.stop(false));
            }
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        for done in pending {
            done.recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .context("Waiting for provider shutdown")?;
        }
        Ok(())
    }
}

/// Hold this file for the entire lifetime of an authoritative runtime.
/// Never unlink the lock file; replacing its inode would defeat exclusion.
pub struct Ownership(std::fs::File);
impl Ownership {
    pub fn acquire(root: &Path) -> Result<Self> {
        fs_err::create_dir_all(root)?;
        let file = fs_err::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(root.join("runtime.lock"))?
            .into_file();
        ensure!(
            file.try_lock().is_ok(),
            "A Grove runtime already owns this configuration"
        );
        Ok(Self(file))
    }
    pub fn file(&self) -> &std::fs::File {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn owner_is_exclusive_and_released_by_close() {
        let dir = tempfile::tempdir().unwrap();
        let first = Ownership::acquire(dir.path()).unwrap();
        assert!(Ownership::acquire(dir.path()).is_err());
        drop(first);
        assert!(Ownership::acquire(dir.path()).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn terminal_continues_without_subscribers() {
        let dir = tempfile::tempdir().unwrap();
        let mut command = portable_pty::CommandBuilder::new("/bin/sh");
        command.args(["-c", "sleep 0.05; echo complete > marker; exit 7"]);
        let mut runtime = Runtime::new(Store::default());
        let term = Terminal::spawn(command, dir.path().to_str().unwrap()).unwrap();
        let id = runtime.insert("local".into(), Process::Terminal(Box::new(term)));
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            runtime.poll();
            let Process::Terminal(term) = &runtime.sessions[&id].process else {
                unreachable!()
            };
            if let Some(code) = term.exit {
                assert_eq!(code, 7);
                break;
            }
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            fs_err::read_to_string(dir.path().join("marker")).unwrap(),
            "complete\n"
        );
    }
}
