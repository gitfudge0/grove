//! Activating a dormant provider is not a receipt. Keep the original request
//! alive until its own submission reaches the provider queue or is rejected.
use super::*;

pub(super) struct Pending {
    pub session: u64,
    connection: Connection,
    operation: String,
    reply: mpsc::Sender<Response>,
    handle: provider::Handle,
    expires: Instant,
    stage: Stage,
}

enum Stage {
    Starting { message: String, target: Target },
    Submitted(u64),
}

impl Pending {
    pub fn start(
        rt: &mut Runtime,
        g: &Grant,
        c: Connection,
        req: Request,
        reply: mpsc::Sender<Response>,
    ) -> Result<Self> {
        let Op::Plan(token, artifacts::plan::Command::Annotation(text)) = req.op else {
            bail!("Expected artifact feedback")
        };
        let t = req.target;
        ensure!(
            c.active() && g.access >= Access::Agents,
            "Session unavailable"
        );
        let session = rt
            .sessions
            .get_mut(&t.session)
            .filter(|s| s.cwd == t.checkout)
            .context("Session unavailable")?;
        let Process::Agent(agent) = &mut session.process else {
            bail!("Session unavailable")
        };
        let snap = &agent.state;
        ensure!(snap.turn_id == t.turn, "Turn changed. Refresh first.");
        ensure!(
            snap.status != provider::Status::Disconnected && !snap.reconnecting,
            "Reconnect the session before sending feedback"
        );
        let message = artifacts::plan::annotation_message(&snap.saved, g.access, &token, &text)?;
        let args = sessions::args(&rt.store, &snap.saved)?;
        let handle = agent.activate(args).clone();
        Ok(Self {
            session: t.session,
            connection: c,
            operation: req.id,
            reply,
            handle,
            expires: Instant::now() + HOST_REPLY_TIMEOUT.saturating_sub(Duration::from_secs(2)),
            stage: Stage::Starting { message, target: t },
        })
    }

    fn step(&mut self, snap: &provider::Snapshot) -> Result<bool> {
        if let Stage::Submitted(id) = self.stage {
            match attachments::outcome(snap, id) {
                Some(true) => return Ok(true),
                Some(false) => {
                    bail!("The agent rejected this feedback. Check the session and retry.")
                }
                None => {}
            }
        }
        ensure!(
            self.connection.active()
                && snap.status != provider::Status::Disconnected
                && !snap.reconnecting,
            "Connection changed. Check the session before retrying."
        );
        ensure!(
            Instant::now() < self.expires,
            "No confirmation from the agent. Check the session before retrying."
        );
        if let Stage::Starting { message, target } = &mut self.stage {
            if snap.status == provider::Status::Starting {
                return Ok(false);
            }
            ensure!(
                snap.turn_id == target.turn && snap.saved.cwd == target.checkout,
                "Session changed. Reopen the artifact."
            );
            ensure!(
                snap.saved.provider != Provider::Codex || snap.saved.thread_id.is_some(),
                "Reconnect the agent before sending feedback."
            );
            let id = self
                .handle
                .project_prompt(std::mem::take(message))
                .map_err(anyhow::Error::msg)?;
            self.stage = Stage::Submitted(id);
        }
        Ok(false)
    }
    pub fn poll(&mut self, host: &mut Host, rt: &mut Runtime) -> bool {
        let result = match rt.sessions.get(&self.session).map(|s| &s.process) {
            Some(Process::Agent(agent)) => self.step(&agent.state),
            _ => Err(anyhow::anyhow!("Session closed")),
        };
        if matches!(result, Ok(false)) {
            return false;
        }
        host.finish(&self.connection.peer, &self.operation, result.is_ok());
        journal(host);
        rt.changed();
        let _ = self.reply.send(match result {
            Ok(_) => Response::Done("Feedback accepted".into()),
            Err(e) => Response::Error(e.to_string()),
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn connection() -> Connection {
        Connection {
            peer: local::KEY.into(),
            enabled: Arc::new(AtomicBool::new(true)),
            sharing: Arc::new(AtomicBool::new(true)),
            id: random(),
            upload: None,
            history: Arc::default(),
            artifacts: Arc::default(),
        }
    }

    #[test]
    fn feedback_waits_for_its_provider_and_matching_receipt() {
        for provider in [Provider::Codex, Provider::Claude] {
            let (handle, rx) = provider::Handle::channel();
            let mut snap = provider::Snapshot::new(SavedSession::empty(
                "key".into(),
                provider,
                "app".into(),
                "/app".into(),
            ));
            snap.status = provider::Status::Starting;
            let mut pending = Pending {
                session: 1,
                connection: connection(),
                operation: random(),
                reply: mpsc::channel().0,
                handle,
                expires: Instant::now() + Duration::from_secs(5),
                stage: Stage::Starting {
                    message: "Test".into(),
                    target: Target {
                        checkout: "/app".into(),
                        ..Default::default()
                    },
                },
            };
            assert!(!pending.step(&snap).unwrap());
            assert!(rx.try_recv().is_err());
            snap.status = provider::Status::Idle;
            snap.saved.thread_id = Some("thread".into());
            assert!(!pending.step(&snap).unwrap());
            let Action::ProjectPrompt { id, .. } = rx.try_recv().unwrap() else {
                panic!("expected project prompt")
            };
            snap.accept_submission(id + 1);
            assert!(!pending.step(&snap).unwrap());
            assert!(rx.try_recv().is_err());
            snap.rejected_submission = Some(id);
            assert!(pending.step(&snap).is_err());
            snap.rejected_submission = None;
            snap.accept_submission(id);
            assert!(pending.step(&snap).unwrap());
        }
    }

    #[test]
    #[ignore = "Sends one real Codex prompt. Requires a dedicated QA fixture and explicit opt-in."]
    fn live_codex_artifact_feedback() -> Result<()> {
        live_feedback(Provider::Codex)
    }

    #[test]
    #[ignore = "Sends one real Claude prompt. Requires a dedicated QA fixture and explicit opt-in."]
    fn live_claude_artifact_feedback() -> Result<()> {
        live_feedback(Provider::Claude)
    }

    fn live_feedback(provider: Provider) -> Result<()> {
        ensure!(std::env::var("GROVE_LIVE_COMMENT_QA").as_deref() == Ok("one-prompt"));
        let root = std::path::PathBuf::from(std::env::var("GROVE_CONFIG_DIR")?);
        ensure!(root.join("annotation-test-only").is_file());
        let saved = provider::load_saved_session(
            &root
                .join("codex-sessions")
                .join(std::env::var("GROVE_LIVE_COMMENT_FILE")?),
        )
        .map_err(anyhow::Error::msg)?;
        ensure!(
            saved.provider == provider && saved.thread_id.is_none() && saved.visuals.len() == 1
        );
        ensure!(std::path::Path::new(&saved.cwd) == root.parent().unwrap().join("Waymark"));
        let reference = saved
            .rich_plans
            .revisions
            .first()
            .and_then(|r| r.publication.as_ref())
            .unwrap_or(&saved.visuals[0]);
        let token = artifacts::plan::artifact_token(reference);
        let path = saved.cwd.clone();
        let mut rt = Runtime::new(grove_core::storage::load()?);
        let sid = rt.restore(saved);
        let mut host = crate::remote::tests::host();
        let mut jobs = Jobs::default();
        let (tx, rx) = mpsc::channel();
        let note="1 comment on 1 target\n\n1. Whole artifact\n• QA receipt check. Reply with exactly GROVE_FEEDBACK_OK. Do not use tools, read files, or make changes.";
        let request = Request {
            target: Target {
                session: sid,
                project: path.clone(),
                checkout: path,
                generation: host.generation.clone(),
                ..Default::default()
            },
            id: random(),
            op: Op::Plan(token, artifacts::plan::Command::Annotation(note.into())),
        };
        ensure!(jobs
            .handle(
                &host,
                &mut rt,
                &Grant {
                    workspace: 1,
                    access: Access::Agents
                },
                connection(),
                request,
                tx
            )?
            .is_none());
        let mut accepted = false;
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(100) {
            rt.poll();
            jobs.poll(&mut host, &mut rt);
            if let Ok(result) = rx.try_recv() {
                match result {
                    Response::Done(_) => {
                        accepted = true;
                        eprintln!("Matching queue receipt received");
                    }
                    Response::Error(e) => bail!("{e}"),
                    _ => bail!("Unexpected reply"),
                }
            }
            let Process::Agent(agent) = &rt.sessions[&sid].process else {
                unreachable!()
            };
            let ok = agent.state.saved.items.iter().any(|item| {
                item["type"] == "agentMessage"
                    && item["text"].as_str().is_some_and(|s| {
                        grove_core::review_brief::display_text(s).trim() == "GROVE_FEEDBACK_OK"
                    })
            });
            if accepted && ok && !agent.state.status.busy() {
                eprintln!("Live {provider:?} replied GROVE_FEEDBACK_OK");
                rt.shutdown()?;
                return Ok(());
            }
            thread::sleep(Duration::from_millis(100));
        }
        rt.shutdown()?;
        bail!("No matching {provider:?} reply")
    }
}
