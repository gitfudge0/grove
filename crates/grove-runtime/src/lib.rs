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
    pub fn owner(&self, workspace: u64, cwd: &str) -> Option<&storage::Project> {
        let project = self
            .store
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
            })?;
        self.store
            .workspace_projects(workspace)
            .any(|(_, p)| p.path == project.path)
            .then_some(project)
    }

    pub fn visible(&self, workspace: u64, session: &Session) -> bool {
        self.owner(workspace, &session.cwd).is_some()
            && match &session.process {
                Process::Terminal(_) => true,
                Process::Agent(agent) => agent
                    .state
                    .saved
                    .roots
                    .iter()
                    .all(|root| self.owner(workspace, &root.wt_path).is_some()),
            }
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
