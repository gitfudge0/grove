use super::*;
use serde_json::Value;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    version: u8,
    sequence: u64,
    #[serde(default)]
    subscribe: bool,
    request: Request,
    attachments: Option<Value>,
}

/// One ordered request at a time. A subscription carries a complete, bounded
/// snapshot, so slow readers can skip intermediate repaint revisions safely.
impl Gateway {
    fn submit(&self, browser: &Browser, connection: &Connection, req: Request) -> Result<Response> {
        ensure!(browser.active() && connection.active(), "Session ended");
        let (reply, rx) = mpsc::channel();
        self.tx
            .try_send(Call {
                browser: browser.clone(),
                event: Event::Call(
                    browser.peer.clone(),
                    connection.clone(),
                    Box::new(req),
                    reply,
                ),
            })
            .map_err(|_| anyhow::anyhow!("Server busy"))?;
        let response = rx.recv_timeout(Duration::from_secs(30))?;
        ensure!(browser.active() && connection.active(), "Session ended");
        Ok(response)
    }

    pub(super) fn socket(&self, stream: impl Read + Write, browser: Browser) -> Result<()> {
        let limit = if browser.grant.access >= Access::Agents {
            30 * 1024 * 1024
        } else {
            128 * 1024
        };
        let config = WebSocketConfig {
            max_message_size: Some(limit),
            max_frame_size: Some(limit),
            max_write_buffer_size: 4 * 1024 * 1024,
            ..Default::default()
        };
        let mut ws = WebSocket::from_raw_socket(stream, Role::Server, Some(config));
        let connection = Connection {
            history: Arc::default(),
            artifacts: Arc::default(),
            peer: browser.peer.clone(),
            upload: None,
            id: random(),
            enabled: browser.live.clone(),
            sharing: self.live.clone(),
        };
        let mut subscription = None;
        let mut revision = 0;
        let mut last = 0;
        let mut sent = Instant::now();
        let mut activity = Instant::now();
        while browser.active()
            && connection.active()
            && activity.elapsed() < Duration::from_secs(90)
        {
            let new = self.revision.load(Ordering::Acquire);
            if let Some((sequence, ref target)) = subscription {
                if (revision != new && sent.elapsed() >= Duration::from_millis(100))
                    || sent.elapsed() >= Duration::from_secs(15)
                {
                    let req = Request {
                        op: Op::Inspect,
                        target: Target::clone(target),
                        id: String::new(),
                    };
                    let response = self.submit(&browser, &connection, req)?;
                    send(&mut ws, sequence, new, response)?;
                    revision = new;
                    sent = Instant::now();
                }
            }
            let msg = match ws.read() {
                Err(tungstenite::Error::Io(e))
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) =>
                {
                    continue
                }
                other => other?,
            };
            activity = Instant::now();
            let text = match msg {
                Message::Text(s) => s,
                Message::Close(_) => break,
                Message::Ping(_) | Message::Pong(_) => continue,
                _ => bail!("Expected a JSON message"),
            };
            let env: Envelope = serde_json::from_str(&text)?;
            ensure!(
                env.version == 1 && env.sequence > last && env.sequence < (1u64 << 53),
                "Invalid sequence"
            );
            last = env.sequence;
            let mut current = connection.clone();
            if let Some(upload) = env.attachments {
                ensure!(
                    matches!(
                        &env.request.op,
                        Op::Prompt(_) | Op::Start { .. } | Op::Continue(..)
                    ) && browser.grant.access >= Access::Agents
                );
                current.upload = Some(Arc::new(attachments::unpack(
                    &serde_json::to_vec(&upload)?,
                    &config_dir()?.join("received-files"),
                )?));
            }
            ensure!(
                !matches!(env.request.op, Op::Upload(..) | Op::Outgoing(..)),
                "Invalid transfer"
            );
            if env.subscribe {
                ensure!(
                    matches!(env.request.op, Op::Inspect),
                    "Only inspection can be subscribed"
                );
                subscription = Some((last, env.request.target.clone()));
                revision = new;
                sent = Instant::now();
            }
            let result = self.submit(&browser, &current, env.request)?;
            send(&mut ws, last, new, result)?;
        }
        let _ = ws.close(None);
        Ok(())
    }
}

fn send(
    ws: &mut WebSocket<impl Read + Write>,
    sequence: u64,
    revision: u64,
    response: Response,
) -> Result<()> {
    #[derive(Serialize)]
    struct Output {
        version: u8,
        sequence: u64,
        revision: u64,
        response: Response,
    }
    let payload = serde_json::to_string(&Output {
        version: 1,
        sequence,
        revision,
        response,
    })?;
    ensure!(payload.len() <= 2_097_152, "Response too large");
    ws.send(Message::Text(payload))?;
    Ok(())
}
