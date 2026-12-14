//! The UI owns one handle per monitor. Retry is independent of the command
//! queue, so a full queue can neither lose the wakeup nor retarget polling.
use super::*;
use std::sync::{Mutex, Weak};

#[derive(Default)]
pub struct Control {
    stopped: AtomicBool,
    retry: AtomicBool,
    routes: Mutex<Option<Vec<String>>>,
    sockets: Mutex<Vec<Weak<wire::Cancellation>>>,
}

pub struct Handle(pub Arc<Control>);

impl Handle {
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
