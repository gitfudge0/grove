//! The UI owns one handle per monitor. Retry is independent of the command
//! queue, so a full queue can neither lose the wakeup nor retarget polling.
use super::*;
use std::sync::{Mutex, Weak};

#[derive(Default)]
pub struct Control {
    stopped: AtomicBool,
    retry: AtomicBool,
    selection: Mutex<Option<Target>>,
    hints: Mutex<Option<(Instant, Vec<String>)>>,
    routes: Mutex<Option<Vec<String>>>,
    sockets: Mutex<Vec<Weak<wire::Cancellation>>>,
}

pub struct Handle(pub Arc<Control>);

impl Handle {
    /// A selection supersedes any earlier read, even when the bounded command
    /// queue is full. A queued command already wakes the worker in that case.
    pub fn select_local(&self, target: Target, worker: &mpsc::SyncSender<(u64, Job)>) {
        let mut selection = self
            .0
            .selection
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if selection.replace(target).is_none() {
            let _ = worker.try_send((0, Job::Wake));
        }
    }

    pub fn suggest_routes(&self, routes: Vec<String>) {
        *self.0.hints.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), routes));
        self.retry();
    }

    pub fn update_routes(&self, routes: Vec<String>) {
        *self.0.routes.lock().unwrap_or_else(|e| e.into_inner()) = Some(routes);
        self.retry();
    }

    pub fn retry(&self) {
        self.0.retry.store(true, Ordering::Release);
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.0.stopped.store(true, Ordering::Release);
        for socket in self
            .0
            .sockets
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter_map(Weak::upgrade)
        {
            socket.cancel();
        }
    }
}

impl Control {
    pub(super) fn take_selection(&self) -> Option<Target> {
        self.selection
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
    }
    pub(in crate::remote) fn selection_pending(&self) -> bool {
        self.selection
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some()
    }
    // Use each set of unverified hints for a single reconnect cycle.
    pub(super) fn take_hints(&self) -> Vec<String> {
        self.hints
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .filter(|(when, _)| when.elapsed() < Duration::from_secs(15))
            .map(|(_, addresses)| addresses)
            .unwrap_or_default()
    }

    pub(super) fn take_routes(&self) -> Option<Vec<String>> {
        self.routes.lock().unwrap_or_else(|e| e.into_inner()).take()
    }

    pub(super) fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }
    pub(super) fn take_retry(&self) -> bool {
        self.retry.swap(false, Ordering::AcqRel)
    }
    pub(super) fn track(&self) -> Arc<wire::Cancellation> {
        let socket = Arc::new(wire::Cancellation::default());
        let mut sockets = self.sockets.lock().unwrap_or_else(|e| e.into_inner());
        sockets.retain(|s| s.strong_count() > 0);
        sockets.push(Arc::downgrade(&socket));
        if self.stopped() {
            socket.cancel();
        }
        socket
    }
}

#[test]
fn local_selection_coalesces_without_displacing_commands() {
    let handle = Handle(Arc::new(Control::default()));
    let (tx, rx) = mpsc::sync_channel(1);
    let select = |workspace| {
        handle.select_local(
            Target {
                local_workspace: Some(workspace),
                ..Default::default()
            },
            &tx,
        );
    };
    for id in 1..100 {
        select(id);
    }
    assert!(matches!(rx.try_recv(), Ok((_, Job::Wake))));
    assert_eq!(handle.0.take_selection().unwrap().local_workspace, Some(99));
    assert!(rx.try_recv().is_err());
    tx.try_send((
        42,
        Job::Command(Request {
            op: Op::Input(vec![65]),
            target: Target::default(),
            id: random(),
        }),
    ))
    .unwrap();
    select(1);
    select(2);
    assert!(matches!(rx.try_recv(), Ok((42, Job::Command(_)))));
    assert_eq!(handle.0.take_selection().unwrap().local_workspace, Some(2));
    assert!(!handle.0.selection_pending());
}

#[test]
fn nearby_hints_are_temporary_and_do_not_replace_saved_routes() {
    let handle = Handle(Arc::new(Control::default()));
    handle.update_routes(vec!["saved".into()]);
    handle.suggest_routes(vec!["hint".into()]);
    assert_eq!(handle.0.take_hints(), ["hint"]);
    assert!(handle.0.take_hints().is_empty());
    assert_eq!(handle.0.take_routes().unwrap(), ["saved"]);
    *handle.0.hints.lock().unwrap() = Some((
        Instant::now() - Duration::from_secs(16),
        vec!["expired".into()],
    ));
    assert!(handle.0.take_hints().is_empty());
}
