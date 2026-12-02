//! Session-owned watcher. Selecting a different chat does not cancel its task.
use super::*;
use grove_core::bots::{self, Job, RunOutcome};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

impl CodexSession {
    pub(crate) fn permits_bot_check(&self) -> bool {
        self.state.permits_bot_check()
    }

    pub(crate) fn toggle_bot_pause(&mut self, cx: &mut Context<Self>) {
        let update = (|| -> Result<Job, String> {
            let path = bots::job_path(&self.state.saved.key)?;
            let _guard = bots::edit_guard(&path).map_err(|error| error.to_string())?;
            let mut job = Job::load(&path).map_err(|error| error.to_string())?;
            job.paused = !job.paused;
            job.save(&path).map_err(|error| error.to_string())?;
            Ok(job)
        })();
        match update {
            Ok(job) => {
                self.bot_status = if job.finished {
                    "Finished"
                } else if job.paused {
                    "Paused"
                } else if job.watches.is_empty() {
                    "Available in chat"
                } else {
                    "Watching"
                }
                .into();
                self.bot = Some(job);
            }
            Err(error) => self.state.error = Some(error),
        }
        cx.notify();
    }

    pub(super) fn start_bot_watch(&mut self, cx: &mut Context<Self>) {
        if self.bot_watch.is_some() {
            return;
        }
        let Some(path) = bots::existing_job_path(&self.state.saved.key) else {
            return;
        };
        let Ok(job) = Job::load(&path) else {
            self.bot_identity = true;
            self.bot_status = "Unable to load bot".into();
            return;
        };
        let idle = job.watches.is_empty()
            && !job
                .runs
                .last()
                .is_some_and(|run| run.outcome == RunOutcome::Running);
        if idle {
            self.bot_status = if job.finished {
                "Finished"
            } else if job.paused {
                "Paused"
            } else {
                "Available in chat"
            }
            .into();
        }
        self.bot = Some(job);
        if self.bot_inbox.is_none() {
            self.bot_inbox = bots::inbox::Message::load(&self.state.saved.key);
            if self.bot_inbox.is_none() && !self.state.saved.items.is_empty() {
                self.bot_inbox = bots::inbox::Message::from_transcript(&self.state, None);
                if let Some(message) = &mut self.bot_inbox {
                    // Migration does not turn old results into new notifications.
                    message.unread = false;
                    if let Err(error) = message.save(&self.state.saved.key) {
                        self.state.error =
                            Some(format!("Unable to save bot message preview: {error}"));
                    }
                }
            }
        }
        if idle {
            return;
        }
        self.bot_status = "Checking sources".into();
        let root = std::path::PathBuf::from(&self.state.saved.cwd);
        self.bot_watch = Some(cx.spawn(async move |this, cx| {
            let mut ownership = None;
            let mut live_run = None;
            let mut access_request = None::<String>;
            loop {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                if ownership.is_none() {
                    match claim_watch(&path) {
                        Ok(file) => ownership = Some(file),
                        Err(error) => {
                            if this
                                .update(cx, |session, cx| {
                                    session.bot_status = "Unable to watch".into();
                                    session.state.error = Some(error);
                                    cx.notify();
                                })
                                .is_err()
                            {
                                break;
                            }
                            continue;
                        }
                    }
                }
                let (file, checkout) = (path.clone(), root.clone());
                let observation = cx
                    .background_spawn(async move { observe(&file, &checkout) })
                    .await;
                if this
                    .update(cx, |session, cx| {
                        let result = observation.and_then(|observed| {
                            session.advance_bot(&path, observed, &mut live_run, cx)
                        });
                        match result {
                            Ok(Some((job, status))) => {
                                if access_request.take().is_some() {
                                    let reason = if job.paused {
                                        "You paused this bot."
                                    } else if !job
                                        .watches
                                        .iter()
                                        .any(|watch| watch.pending.is_some())
                                        && status != "Running"
                                    {
                                        "The trigger no longer needs action."
                                    } else {
                                        "The bot can continue its job."
                                    };
                                    session.send(
                                        Action::BotNotice {
                                            title: "Request withdrawn".into(),
                                            text: reason.into(),
                                        },
                                        cx,
                                    );
                                }
                                let changed = session.bot_status != status
                                    || session.bot.as_ref() != Some(&job);
                                session.bot = Some(job);
                                session.bot_status = status.into();
                                if session
                                    .state
                                    .error
                                    .as_deref()
                                    .is_some_and(|e| e.starts_with("Bot needs attention: "))
                                {
                                    session.state.error = None;
                                    cx.notify();
                                }
                                if changed {
                                    cx.notify();
                                }
                            }
                            Err(reason) => {
                                if access_request.as_ref() != Some(&reason) {
                                    session.send(
                                        Action::BotNotice {
                                            title: "Bot needs attention".into(),
                                            text: reason.clone(),
                                        },
                                        cx,
                                    );
                                    access_request = Some(reason.clone());
                                }
                                let message = format!("Bot needs attention: {reason}");
                                if session.state.error.as_ref() != Some(&message)
                                    || session.bot_status != "Needs attention"
                                {
                                    session.bot_status = "Needs attention".into();
                                    session.state.error = Some(message);
                                    cx.notify();
                                }
                            }
                            Ok(None) => {}
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
    }

    fn advance_bot(
        &mut self,
        path: &Path,
        observed: Observation,
        live_run: &mut Option<(usize, usize, u64)>,
        cx: &mut Context<Self>,
    ) -> Result<Option<(Job, &'static str)>, String> {
        let Observation {
            mut job,
            before,
            now,
            source_error,
        } = observed;
        let _guard = match bots::edit_guard(path) {
            Ok(guard) => guard,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => return Ok(None),
            Err(error) => return Err(error.to_string()),
        };
        // Polling never overwrites changes made by pause or configuration edits.
        if fs_err::read(path).map_err(|e| e.to_string())? != before {
            return Ok(None);
        }
        let source_errors = source_error.is_some();
        if self.bot_source_error != source_error {
            self.bot_source_error = source_error;
            cx.notify();
        }
        if serde_json::to_vec(&job).map_err(|e| e.to_string())? != before {
            job.save(path).map_err(|e| e.to_string())?;
        }
        if let Some((id, run)) = job
            .runs
            .iter()
            .enumerate()
            .next_back()
            .filter(|(_, r)| r.outcome == RunOutcome::Running)
        {
            if self.restored.is_some() {
                self.ensure_connected(cx);
                return Ok(Some((job, "Recovering run")));
            }
            let owns_turn = self.state.turn_id.is_some()
                && self
                    .state
                    .saved
                    .items
                    .iter()
                    .rev()
                    .find(|item| item["type"] == "userMessage")
                    .and_then(|item| item["content"].as_array())
                    .is_some_and(|parts| {
                        parts
                            .iter()
                            .any(|part| part["text"].as_str() == Some(&run.prompt))
                    });
            let obsolete = !source_errors && !run.causes.is_empty() && run.causes.iter().all(|cause| {
                job.watches.iter().any(|watch| matches!(&watch.trigger, bots::Trigger::FileExists { relative_path, was_true: false } if cause == &format!("{relative_path} now exists")))
            });
            if owns_turn
                && obsolete
                && (!self.state.approvals.is_empty()
                    || !self.state.questions.is_empty()
                    || !self.state.elicitations.is_empty())
            {
                self.handle.send(Action::Interrupt)?;
                let reason =
                    "The triggering file disappeared. The pending decision is no longer needed.";
                job.settle(path, id, RunOutcome::Quiet)
                    .map_err(|e| e.to_string())?;
                self.send(
                    Action::BotNotice {
                        title: "Request withdrawn".into(),
                        text: reason.into(),
                    },
                    cx,
                );
                *live_run = None;
                return Ok(Some((job, "Watching")));
            }
            if live_run.is_some_and(|(_, _, submission)| {
                self.state.rejected_submission == Some(submission)
            }) {
                let reason = self.state.error.clone().unwrap_or_else(|| {
                    "The provider declined this check before it started.".into()
                });
                job.settle(
                    path,
                    id,
                    RunOutcome::NeedsAttention {
                        reason: reason.clone(),
                    },
                )
                .map_err(|error| error.to_string())?;
                *live_run = None;
                return Err(reason);
            }
            let start = live_run
                .filter(|(active, _, _)| *active == id)
                .map(|(_, start, _)| start);
            if now.saturating_sub(run.started) >= 15 * 60 {
                if owns_turn {
                    self.send(Action::Interrupt, cx);
                } else if let Some((_, _, submission)) = live_run {
                    if self.state.turn_id.as_ref().is_some_and(|turn| {
                        self.state.submission_turns.get(submission) == Some(turn)
                    }) {
                        self.send(Action::Interrupt, cx);
                    }
                }
                let reason =
                    "The bot run reached its 15-minute limit. Check the result before retrying.";
                job.settle(
                    path,
                    id,
                    RunOutcome::NeedsAttention {
                        reason: reason.into(),
                    },
                )
                .map_err(|e| e.to_string())?;
                *live_run = None;
                return Err(reason.into());
            }
            let response = grove_core::conversation_result::completed_prompt_text(
                &self.state,
                &run.prompt,
                start.unwrap_or(0),
                start.is_none(),
            );
            let Some(response) = response else {
                return Ok(Some((job, "Running")));
            };
            let outcome = RunOutcome::from_response(response);
            job.settle(path, id, outcome).map_err(|e| e.to_string())?;
            *live_run = None;
        }
        if job.finished {
            return Ok(Some((job, "Finished")));
        }
        if job.paused {
            return Ok(Some((job, "Paused")));
        }
        if job.watches.is_empty() {
            return Ok(Some((job, "Available in chat")));
        }
        if !job.watches.iter().any(|w| w.pending.is_some()) {
            let status = if source_errors {
                "Unable to watch"
            } else if matches!(
                job.runs.last().map(|r| &r.outcome),
                Some(RunOutcome::NeedsAttention { .. })
            ) {
                "Needs attention"
            } else {
                "Watching"
            };
            return Ok(Some((job, status)));
        }
        if self.restored.is_some() {
            self.ensure_connected(cx);
            return Ok(Some((job, "Connecting")));
        }
        if self.state.status == codex::Status::Disconnected {
            return Err("Reconnect this conversation to run the pending job.".into());
        }
        if self.state.status.busy()
            || self.state.turn_id.is_some()
            || !self.state.queued_prompts.is_empty()
        {
            return Ok(Some((job, "Watching")));
        }
        if !self.permits_bot_check() {
            return Err(bots::CHECK_ACCESS_MESSAGE.into());
        }
        if let Some(id) = job.claim(path, now).map_err(|e| e.to_string())? {
            let prompt = job.runs[id].prompt.clone();
            match self.project_prompt(prompt, cx) {
                Ok(submission) => *live_run = Some((id, self.state.saved.items.len(), submission)),
                Err(reason) => {
                    job.settle(
                        path,
                        id,
                        RunOutcome::NeedsAttention {
                            reason: reason.clone(),
                        },
                    )
                    .map_err(|e| e.to_string())?;
                    return Err(reason);
                }
            }
        }
        Ok(Some((job, "Running")))
    }
}

fn claim_watch(path: &Path) -> Result<fs_err::File, String> {
    let file = fs_err::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path.with_extension("lock"))
        .map_err(|e| e.to_string())?;
    file.try_lock().map_err(|error| match error {
        std::fs::TryLockError::WouldBlock => {
            "This bot is being watched by another Grove process.".into()
        }
        std::fs::TryLockError::Error(error) => error.to_string(),
    })?;
    Ok(file)
}

struct Observation {
    job: Job,
    before: Vec<u8>,
    now: u64,
    source_error: Option<String>,
}

fn observe(file: &Path, root: &Path) -> Result<Observation, String> {
    let before = fs_err::read(file).map_err(|e| e.to_string())?;
    let mut job: Job = serde_json::from_slice(&before).map_err(|e| e.to_string())?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let source_error = job
        .observe(root, now)
        .into_iter()
        .next()
        .map(|e| e.to_string());
    Ok(Observation {
        job,
        before,
        now,
        source_error,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[gpui::test]
    fn access_request_withdraws_and_recovers_without_replaying_a_stale_trigger(
        cx: &mut gpui::TestAppContext,
    ) {
        let _config = crate::settings::lock_test_config();
        for provider in [codex::Provider::Codex, codex::Provider::Claude] {
            let root = tempfile::tempdir().unwrap();
            let key = grove_core::identity::random_id().unwrap();
            let path = bots::job_path(&key).unwrap();
            let job = bots::creation::from_reply(r#"{"name":"Reports","instructions":"Summarize the new report","required_tools":[],"triggers":[{"kind":"file_exists","path":"report"}],"stop_after_success":true}"#,0).unwrap();
            job.save(&path).unwrap();
            let saved = SavedSession::empty(
                key,
                provider,
                "Bot access QA".into(),
                root.path().to_str().unwrap().into(),
            );
            let mut state = Snapshot::new(saved);
            state.saved.thread_id = Some("access-qa".into());
            state.status = codex::Status::Idle;
            let (handle, actions) = Handle::channel();
            let (_updates, receive) = std::sync::mpsc::channel();
            let session = cx.update(|cx| {
                cx.new(|cx| {
                    let mut session = CodexSession::from_connection(
                        state,
                        codex::Connection {
                            handle,
                            updates: receive.into(),
                        },
                        cx,
                    );
                    session.start_bot_watch(cx);
                    session
                })
            });
            let tick = |cx: &mut gpui::TestAppContext| {
                cx.run_until_parked();
                cx.executor().advance_clock(Duration::from_secs(5));
                cx.run_until_parked();
            };
            fs_err::write(root.path().join("report"), []).unwrap();
            tick(cx);
            tick(cx);
            let requests = actions.try_iter().collect::<Vec<_>>();
            assert_eq!(
                requests
                    .iter()
                    .filter(
                        |a| matches!(a,Action::BotNotice{title,..} if title=="Bot needs attention")
                    )
                    .count(),
                1
            );
            assert!(Job::load(&path).unwrap().runs.is_empty());
            fs_err::remove_file(root.path().join("report")).unwrap();
            tick(cx);
            assert!(actions
                .try_iter()
                .any(|a| matches!(a,Action::BotNotice{title,..} if title=="Request withdrawn")));
            session.update(cx, |s, _| {
                s.state.resolved_access = Some(
                    if provider == codex::Provider::Codex {
                        "read-only"
                    } else {
                        "plan"
                    }
                    .into(),
                )
            });
            tick(cx);
            assert!(Job::load(&path).unwrap().runs.is_empty());
            fs_err::write(root.path().join("report"), []).unwrap();
            tick(cx);
            tick(cx);
            assert_eq!(
                actions
                    .try_iter()
                    .filter(|a| matches!(a, Action::ProjectPrompt { .. }))
                    .count(),
                1
            );
            fs_err::remove_file(path).unwrap();
        }
    }

    #[gpui::test]
    #[ignore = "uses authenticated Codex; run with isolated GROVE_CONFIG_DIR"]
    fn live_commit_bot_posts_without_mounted_chat(cx: &mut gpui::TestAppContext) {
        live_unmounted_bot(cx, false);
    }

    #[gpui::test]
    #[ignore = "uses authenticated Codex; run with isolated GROVE_CONFIG_DIR"]
    fn live_recurring_bot_posts_without_mounted_chat(cx: &mut gpui::TestAppContext) {
        live_unmounted_bot(cx, true);
    }

    fn live_unmounted_bot(cx: &mut gpui::TestAppContext, recurring: bool) {
        cx.executor().allow_parking();
        let config = std::env::var("GROVE_CONFIG_DIR").unwrap();
        assert!(config.contains(".grove-artifacts/bot-live-"));
        let checkout = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| {
            assert!(std::process::Command::new("git")
                .current_dir(checkout.path())
                .args([
                    "-c",
                    "user.name=Grove QA",
                    "-c",
                    "user.email=qa@example.test",
                    "-c",
                    "commit.gpgsign=false",
                    "-c",
                    "core.hooksPath=/dev/null"
                ])
                .args(args)
                .output()
                .unwrap()
                .status
                .success());
        };
        git(&["init"]);
        git(&["commit", "--allow-empty", "-m", "Baseline"]);
        let key = grove_core::identity::random_id().unwrap();
        let file = bots::job_path(&key).unwrap();
        let mut job = Job {
            workspace_id: None,
            sources: String::new(),
            standing_rule: String::new(),
            memory: String::new(),
            name: "Commit summaries".into(),
            instructions: "Report the new Git commit subject and revision in this chat.".into(),
            required_tools: vec![],
            paused: false,
            finished: false,
            stop_after_success: false,
            stop_when: None,
            runs: vec![],
            watches: vec![bots::Watch {
                trigger: bots::Trigger::GitHead { previous: None },
                pending: None,
            }],
        };
        if recurring {
            job.name = "Daily writing exercise".into();
            job.instructions = "Write one short writing exercise about postcards. Include the word postcard in the result.".into();
            job.watches[0].trigger = bots::Trigger::Interval {
                seconds: std::num::NonZeroU64::new(86400).unwrap(),
                next: 2,
            };
        }
        assert!(job.observe(checkout.path(), 1).is_empty());
        job.save(&file).unwrap();
        let mut saved = SavedSession::empty(
            key,
            codex::Provider::Codex,
            "Bot QA".into(),
            checkout.path().to_str().unwrap().into(),
        );
        saved.composer.access = Some("read-only".into());
        saved.persist_recovery().unwrap();
        let session = cx.update(|cx| {
            cx.new(|cx| {
                CodexSession::restored_checked(saved, vec![], std::sync::Arc::new(|| Ok(())), cx)
            })
        });
        git(&["commit", "--allow-empty", "-m", "Add lighthouse report"]);
        let deadline = std::time::Instant::now() + Duration::from_secs(150);
        loop {
            cx.run_until_parked();
            cx.executor().advance_clock(Duration::from_millis(500));
            let job = Job::load(&file).unwrap();
            if let Some(run) = job.runs.last() {
                if let RunOutcome::Completed {
                    summary: Some(text),
                } = &run.outcome
                {
                    assert!(text.to_lowercase().contains(if recurring {
                        "postcard"
                    } else {
                        "lighthouse"
                    }));
                    break;
                }
                assert_eq!(run.outcome, RunOutcome::Running);
            }
            assert!(
                std::time::Instant::now() < deadline,
                "bot did not post: {:?}",
                session.read_with(cx, |s, _| (
                    s.bot_status.clone(),
                    s.state.error.clone(),
                    s.state.status
                ))
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        let stopped = session.read_with(cx, |s, _| s.handle.stop_completion(false));
        let _ = stopped.recv_timeout(Duration::from_secs(3));
    }
}
