//! Recovered sessions are dormant until an explicit user operation needs a provider.
use anyhow::{Error, Result};
use grove_core::{
    claude, codex,
    provider::{
        Action, Connection, Handle, Provider, SavedSession, Snapshot, Status, SubmissionMode,
    },
};
use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

struct Pending {
    id: u64,
    action: Action,
    expires: Instant,
    authorized: Box<dyn Fn() -> bool + Send>,
}

pub struct Agent {
    pub state: Snapshot,
    task_progress: std::cell::Cell<TaskProgress>,
    transport: Option<Connection>,
    pending: Option<Pending>,
}

#[derive(Clone, Copy, Default)]
struct TaskProgress {
    revision: u64,
    counts: Option<(usize, usize)>,
}

impl Agent {
    pub fn dormant(saved: SavedSession) -> Self {
        let mut state = Snapshot::new(saved);
        state.status = Status::Idle;
        Self {
            state,
            task_progress: std::cell::Cell::default(),
            pending: None,
            transport: None,
        }
    }

    /// Sidebar refreshes across multiple workspaces and clients should only
    /// scan each transcript once per revision, including when it has no tasks.
    pub fn task_progress(&self) -> Option<(usize, usize)> {
        let items = &self.state.saved.items;
        let revision = items.revision();
        let cached = self.task_progress.get();
        if cached.revision == revision {
            return cached.counts;
        }
        let counts = items
            .iter()
            .rev()
            .find(|i| grove_core::tasks::is_checklist(i))
            .and_then(|i| grove_core::tasks::current(std::slice::from_ref(i)))
            .map(|list| (list.done(), list.total()));
        self.task_progress.set(TaskProgress { revision, counts });
        counts
    }

    pub fn activate(&mut self, args: Vec<String>) -> &Handle {
        if self.transport.is_none() {
            self.state.status = Status::Starting;
        }
        let saved = &self.state.saved;
        let connection = self.transport.get_or_insert_with(|| match saved.provider {
            Provider::Codex => codex::connect(saved.clone(), args),
            Provider::Claude => claude::connect(saved.clone(), args),
        });
        &connection.handle
    }

    /// A replacement actor starts its own transport. Only a surviving actor
    /// needs an explicit reconnect. Reserve the attempt before the next poll.
    pub fn reconnect(&mut self, args: Vec<String>) -> Result<()> {
        anyhow::ensure!(
            matches!(self.state.status, Status::Disconnected | Status::Failed)
                && !self.state.reconnecting,
            "Already connected or reconnecting"
        );
        if let Some(connection) = &self.transport {
            connection
                .handle
                .send(Action::Reconnect)
                .map_err(Error::msg)?;
        } else {
            self.activate(args);
        }
        self.state.status = Status::Starting;
        self.state.reconnecting = true;
        Ok(())
    }

    pub fn submit(
        &mut self,
        args: Vec<String>,
        text: String,
        images: Vec<String>,
        mode: SubmissionMode,
        (peer, operation): (&str, &str),
        authorized: impl Fn() -> bool + Send + 'static,
    ) -> Result<u64> {
        anyhow::ensure!(self.pending.is_none(), "Waiting for the first submission");
        let starting = self.transport.is_none() || self.state.status == Status::Starting;
        anyhow::ensure!(
            !starting || mode == SubmissionMode::Send,
            "Wait for the provider to start"
        );
        let key = self.state.saved.key.clone();
        let handle = self.activate(args);
        let (id, action) =
            handle.prepare_controller_submission(text, images, mode, &key, peer, operation);
        if !starting {
            handle.send(action).map_err(Error::msg)?;
            return Ok(id);
        }
        self.pending = Some(Pending {
            id,
            action,
            expires: Instant::now() + Duration::from_secs(60),
            authorized: Box::new(authorized),
        });
        Ok(id)
    }

    pub fn poll(&mut self) -> bool {
        let Some(connection) = &self.transport else {
            return false;
        };
        let changed = match connection.updates.try_recv() {
            Ok(snapshot) => {
                self.state = snapshot;
                true
            }
            Err(mpsc::TryRecvError::Empty) => false,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.transport = None;
                self.state.reconnecting = false;
                self.state.status = Status::Disconnected;
                true
            }
        };
        if let Some(p) = self.pending.as_ref() {
            let active = (p.authorized)() && Instant::now() < p.expires;
            if active && self.state.status == Status::Starting {
                return changed;
            }
            let Some(pending) = self.pending.take() else {
                return changed;
            };
            let dispatched = active
                && self.state.status == Status::Idle
                && self.state.turn_id.is_none()
                && self
                    .transport
                    .as_ref()
                    .is_some_and(|c| c.handle.send(pending.action).is_ok());
            if !dispatched {
                self.state.rejected_submission = Some(pending.id);
                self.state.error.get_or_insert_with(|| {
                    "Provider unavailable or access changed. Prompt was not sent.".into()
                });
            }
            return true;
        }
        changed
    }

    pub fn blocks_upgrade(&self) -> bool {
        let s = &self.state;
        self.pending.is_some()
            || s.status.busy()
            || s.turn_id.is_some()
            || s.reconnecting
            || !s.queued_prompts.is_empty()
            || !s.queue_sending.is_empty()
            || !s.queue_steering.is_empty()
            || !s.questions.is_empty()
            || !s.approvals.is_empty()
            || !s.elicitations.is_empty()
    }

    pub fn archive(&mut self) -> Result<()> {
        if let Some(connection) = self.transport.take() {
            let (stopped, archived) = connection.handle.stop_archiving();
            let timeout = std::time::Duration::from_secs(10);
            stopped.recv_timeout(timeout)?;
            archived.recv_timeout(timeout)?.map_err(Error::msg)
        } else {
            grove_core::provider::archive_closed_session(&self.state.saved).map_err(Error::msg)
        }
    }

    pub fn stop(&mut self, archive: bool) -> Option<mpsc::Receiver<()>> {
        self.transport
            .take()
            .map(|c| c.handle.stop_completion(archive))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reconnect_reserves_one_attempt_per_disconnected_actor() {
        for provider in [Provider::Claude, Provider::Codex] {
            let mut agent = Agent::dormant(SavedSession::empty(
                "original".into(),
                provider,
                "test".into(),
                "/tmp".into(),
            ));
            let (handle, rx) = Handle::channel();
            let (tx, updates) = grove_core::latest::channel();
            agent.transport = Some(Connection { handle, updates });
            agent.state.status = Status::Disconnected;
            agent.reconnect(vec![]).unwrap();
            assert!(agent.reconnect(vec![]).is_err());
            assert!(matches!(rx.try_recv(), Ok(Action::Reconnect)));
            assert!(rx.try_recv().is_err());
            assert!(agent.blocks_upgrade());
            drop(tx);
            assert!(agent.poll());
            assert_eq!(agent.state.status, Status::Disconnected);
            assert!(!agent.state.reconnecting);
            assert_eq!(agent.state.saved.key, "original");
        }
    }

    #[test]
    fn upgrades_wait_for_codex_and_claude_work_and_unsettled_turns() {
        for provider in [Provider::Codex, Provider::Claude] {
            let mut agent = Agent::dormant(SavedSession::empty(
                "test".into(),
                provider,
                "test".into(),
                "/tmp".into(),
            ));
            assert!(!agent.blocks_upgrade());
            for status in [Status::Starting, Status::Working, Status::Waiting] {
                agent.state.status = status;
                assert!(agent.blocks_upgrade());
            }
            agent.state.status = Status::Done;
            agent.state.turn_id = Some("turn".into());
            assert!(agent.blocks_upgrade());
            agent.state.turn_id = None;
            assert!(!agent.blocks_upgrade());
            agent.state.queue_sending.push(42);
            assert!(agent.blocks_upgrade());
        }
    }

    #[test]
    fn codex_and_claude_wait_for_idle_and_recheck_authority() {
        for provider in [Provider::Codex, Provider::Claude] {
            for authorized in [true, false] {
                let saved =
                    SavedSession::empty("test".into(), provider, "test".into(), "/tmp".into());
                let mut agent = Agent::dormant(saved);
                let (handle, rx) = Handle::channel();
                let (tx, updates) = grove_core::latest::channel();
                agent.transport = Some(Connection { handle, updates });
                agent.state.status = Status::Starting;
                let id = agent
                    .submit(
                        vec![],
                        "hello".into(),
                        vec![],
                        SubmissionMode::Send,
                        ("peer", "operation"),
                        move || authorized,
                    )
                    .unwrap();
                assert!(rx.try_recv().is_err());
                let mut state = agent.state.clone();
                state.status = Status::Idle;
                assert!(tx.send(state).is_ok());
                assert!(agent.poll());
                if authorized {
                    assert!(
                        matches!(rx.try_recv(),Ok(Action::ControllerSubmit{id:actual,..}) if actual==id)
                    );
                } else {
                    assert_eq!(agent.state.rejected_submission, Some(id));
                }
                agent.poll();
                assert!(rx.try_recv().is_err());
            }
        }
    }
}
