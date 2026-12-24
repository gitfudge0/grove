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
                    send(&mut ws, sequence, new, response, browser.grant.access)?;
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
            send(&mut ws, last, new, result, browser.grant.access)?;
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
    access: Access,
) -> Result<()> {
    #[derive(Serialize)]
    struct Output {
        version: u8,
        sequence: u64,
        revision: u64,
        response: Response,
        controls: Option<Value>,
    }
    let controls = match &response {
        Response::State(state) => state
            .conversation
            .as_deref()
            .and_then(|c| controls(c, access)),
        _ => None,
    };
    let payload = serde_json::to_string(&Output {
        version: 1,
        sequence,
        revision,
        controls,
        response,
    })?;
    ensure!(payload.len() <= 2_097_152, "Response too large");
    ws.send(Message::Text(payload))?;
    Ok(())
}

// Fingerprint the original provider values on the host. A JavaScript round
// trip can change numeric representations and object key ordering.
fn controls(c: &ConversationState, access: Access) -> Option<Value> {
    use grove_core::controls::{
        approval_choices, approval_command, approval_command_extra, approval_details,
        approval_title,
    };
    if access < Access::Agents {
        return None;
    }
    let approval_controls = |request: &Value| {
        let fingerprint = interactions::fingerprint(request)?;
        let choices = approval_choices(request)
            .into_iter()
            .filter_map(|choice| {
                let reply = interactions::Reply::Approval {
                    epoch: c.epoch,
                    id: request["id"].clone(),
                    choice: choice.id.clone(),
                    input: None,
                    feedback: None,
                    fingerprint,
                };
                (reply.access() <= access).then(|| {
                    json!([
                        choice.id,
                        choice.label,
                        reply.access() == Access::Development
                    ])
                })
            })
            .collect::<Vec<_>>();
        let mut controls = json!({
            "title": approval_title(request),
            "details": approval_details(request),
            "choices": choices,
            "fingerprint": fingerprint,
        });
        if approval_command(request).is_some() {
            controls["command_extra"] = json!(approval_command_extra(request));
        }
        Some(controls)
    };
    let mut forms = c
        .requests
        .forms
        .iter()
        .filter(|_| access == Access::Development)
        .map(interactions::fingerprint)
        .collect::<Option<Vec<_>>>()?
        .into_iter();
    let form = forms.next();
    if c.approval.is_none() && c.requests.approvals.is_empty() && form.is_none() {
        return None;
    }
    // Keep the first request in the original wire fields. Additional controls
    // have the same order as the bounded, access-filtered conversation snapshot.
    Some(json!({
        "approval": c.approval.as_ref().and_then(approval_controls),
        "form": form,
        "more_approvals": c.requests.approvals.iter().map(approval_controls).collect::<Option<Vec<_>>>()?,
        "more_forms": forms.collect::<Vec<_>>(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use grove_core::{
        elicitation::ElicitationRequest,
        provider::{Provider, SavedSession, Snapshot},
    };

    #[test]
    fn browser_choices_match_provider_access_and_original_request() {
        for provider in [Provider::Codex, Provider::Claude] {
            let mut snap = Snapshot::new(SavedSession::empty(
                "session".into(),
                provider,
                "project".into(),
                "checkout".into(),
            ));
            let approval = if provider == Provider::Codex {
                json!({"id":1,"method":"item/commandExecution/requestApproval","params":{"availableDecisions":["decline","acceptForSession"]}})
            } else {
                json!({"id":1,"claudeRequest":{"tool_name":"Bash","permission_suggestions":[{}]},"claudeInput":{"command":"echo ok"}})
            };
            snap.approvals.push(approval.clone());
            let form=ElicitationRequest::parse_codex(json!(2),&json!({"message":"Confirm","requestedSchema":{"type":"object","properties":{"ready":{"type":"boolean"}}}})).unwrap();
            snap.elicitations.push(form.clone());
            let mut second_approval = approval.clone();
            second_approval["id"] = json!(3);
            snap.approvals.push(second_approval.clone());
            let mut second_form = form.clone();
            second_form.id = json!(4);
            snap.elicitations.push(second_form.clone());
            let c = ConversationState::capture(&snap, Access::Development);
            assert!(controls(&c, Access::View).is_none());
            let agents = controls(&c, Access::Agents).unwrap();
            assert!(agents["form"].is_null());
            assert_eq!(agents["more_forms"], json!([]));
            assert_eq!(
                agents["more_approvals"][0]["choices"],
                agents["approval"]["choices"]
            );
            let choices = agents["approval"]["choices"].as_array().unwrap();
            assert!(choices.iter().all(|choice| choice[2] == false));
            assert!(choices.iter().any(|choice| choice[0] == "deny"));
            assert_eq!(
                choices.iter().any(|choice| choice[0] == "allow_once"),
                provider == Provider::Claude
            );
            let full = controls(&c, Access::Development).unwrap();
            assert!(full["approval"]["choices"]
                .as_array()
                .unwrap()
                .iter()
                .any(|choice| choice[2] == true));
            assert_eq!(
                full["approval"]["fingerprint"],
                json!(interactions::fingerprint(&approval))
            );
            assert_eq!(full["form"], json!(interactions::fingerprint(&form)));
            assert_eq!(
                full["more_forms"],
                json!([interactions::fingerprint(&second_form)])
            );
            assert_eq!(
                full["more_approvals"][0]["fingerprint"],
                json!(interactions::fingerprint(&second_approval))
            );
            assert_eq!(
                full["approval"]["command_extra"].is_string(),
                provider == Provider::Claude
            );
        }
    }
}
