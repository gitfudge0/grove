//! An automatic checkout refresh can take the entire host reply window.
//! Serialize these reads separately so they cannot stall local session work.
use super::*;

pub(super) struct BrowseRequest {
    pub target: Target,
    pub query: Browse,
    pub reply: futures::channel::oneshot::Sender<CheckoutPage>,
}

impl BrowseRequest {
    pub fn run(self, client: &mut Client, connection: &wire::Cancellation) -> Result<()> {
        if connection.cancelled() || self.reply.is_canceled() {
            return Ok(());
        }
        let request = Request {
            target: self.target,
            id: random(),
            op: Op::Repository(Repo::Browse(self.query, 0)),
        };
        if let Response::Repository(text, _, _) = client.call(&request)? {
            if !connection.cancelled() {
                if let Ok(page) = serde_json::from_str(&text) {
                    let _ = self.reply.send(page);
                }
            }
        }
        Ok(())
    }
}

type Read = (Arc<wire::Cancellation>, BrowseRequest);

/// One bounded worker per local monitor. Each read authenticates independently,
/// including against older servers that close idle sockets. It never takes the
/// control lease. A failed read drops only its own reply sender.
pub(super) fn start(identity: Identity) -> mpsc::SyncSender<Read> {
    let (tx, rx) = mpsc::sync_channel::<Read>(2);
    thread::spawn(move || {
        for (connection, read) in rx {
            if !connection.cancelled() && !read.reply.is_canceled() {
                let start = Instant::now();
                let result = local::connect(&identity)
                    .and_then(|mut client| read.run(&mut client, &connection));
                let elapsed = start.elapsed();
                if !connection.cancelled()
                    && (elapsed >= REMOTE_INSPECTION_TIMEOUT || result.is_err())
                {
                    tracing::warn!(
                        elapsed_ms = elapsed.as_millis() as u64,
                        transport_failed = result.is_err(),
                        io_kind = ?result.as_ref().err().and_then(|e| e.downcast_ref::<std::io::Error>()).map(std::io::Error::kind),
                        "Slow or interrupted local checkout read"
                    );
                }
            }
        }
    });
    tx
}
