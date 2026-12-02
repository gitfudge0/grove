//! User-owned bot settings and the message receipt used before a transcript is mounted.
use super::*;
use grove_core::bots::{self, inbox::Message, Job};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct PendingReply {
    start: usize,
    prompt: String,
    // A person may edit the profile while the provider is answering an older request.
    profile: Option<Vec<String>>,
}

fn profile_values(job: &Job) -> Vec<String> {
    vec![
        job.sources.clone(),
        job.standing_rule.clone(),
        job.memory.clone(),
        job.instructions.clone(),
    ]
}

impl CodexSession {
    pub(crate) fn attach_bot(&mut self, job: Job, cx: &mut Context<Self>) {
        self.bot = Some(job);
        self.bot_identity = true;
        self.start_bot_watch(cx);
        cx.notify();
    }

    pub(crate) fn expect_bot_configuration(&mut self, prompt: String) {
        self.bot_identity = true;
        self.bot_creation.push(PendingReply {
            start: self.state.saved.items.len(),
            prompt,
            profile: self.bot.as_ref().map(profile_values),
        });
        if let Err(error) = self.persist_pending_replies() {
            self.state.error = Some(format!("Unable to save pending bot setup: {error}"));
        }
    }

    fn persist_pending_replies(&self) -> Result<(), String> {
        let path = bots::job_path(&self.state.saved.key)?.with_extension("pending.json");
        if self.bot_creation.is_empty() {
            match fs_err::remove_file(path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    Err(error.to_string())
                }
                _ => Ok(()),
            }
        } else {
            let bytes =
                serde_json::to_vec(&self.bot_creation).map_err(|error| error.to_string())?;
            grove_core::storage::write_atomic_private(&path, &bytes)
                .map_err(|error| error.to_string())
        }
    }

    pub(super) fn restore_bot_history(&mut self, cx: &mut Context<Self>) {
        if self.bot.is_none() {
            return;
        }
        let key = self.state.saved.key.clone();
        if let Ok(path) = bots::job_path(&key) {
            let pending = path.with_extension("pending.json");
            if pending.is_file() {
                match fs_err::read(pending).and_then(|bytes| Ok(serde_json::from_slice(&bytes)?)) {
                    Ok(requests) => self.bot_creation = requests,
                    Err(error) => {
                        self.state.error =
                            Some(format!("Unable to load pending bot setup: {error}"));
                    }
                }
            }
        }
        if self.bot_inbox.is_some() && self.bot_creation.is_empty() {
            return;
        }
        let load = cx.background_spawn(async move { codex::load_active_session(&key) });
        cx.spawn(async move |this, cx| {
            if let Ok(saved) = load.await {
                let _ = this.update(cx, |session, cx| {
                    // Skip a stale background read if the user has already opened this session.
                    if session.restored.is_none() {
                        return;
                    }
                    let mut state = Snapshot::new(saved);
                    state.status = codex::Status::Done;
                    let pending = session.bot_creation.len();
                    if pending > 0 {
                        session.accept_bot_snapshot(&mut state);
                        if pending > session.bot_creation.len() {
                            session.start_bot_watch(cx);
                        }
                    } else if session.bot_inbox.is_none() {
                        if let Some(mut historical) = Message::from_transcript(&state, None) {
                            historical.unread = false;
                            if let Err(error) = historical.save(&session.state.saved.key) {
                                session.state.error = Some(error);
                            }
                            session.bot_inbox = Some(historical);
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn save_bot_profile(
        &mut self,
        instructions: Option<String>,
        sources: Option<String>,
        standing_rule: Option<String>,
        memory: Option<String>,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let path = bots::job_path(&self.state.saved.key)?;
        let _guard = bots::edit_guard(&path).map_err(|error| error.to_string())?;
        let mut job = Job::load(&path).map_err(|error| error.to_string())?;
        // A check or another window can update the profile while its editor is open.
        for (field, edit) in [
            (&mut job.instructions, instructions),
            (&mut job.sources, sources),
            (&mut job.standing_rule, standing_rule),
            (&mut job.memory, memory),
        ] {
            if let Some(value) = edit {
                *field = value.trim().into();
            }
        }
        if let Some(error) = Job::responsibility_error(&job.instructions) {
            return Err(error.into());
        }
        job.save(&path).map_err(|error| error.to_string())?;
        self.bot = Some(job);
        cx.notify();
        Ok(())
    }

    pub(crate) fn latest_is_bot_check_update(&self) -> bool {
        self.bot_inbox
            .as_ref()
            .zip(self.bot.as_ref())
            .is_some_and(|(message, job)| message.is_check_update(&self.state, job))
    }

    pub(crate) fn bot_inbox_message(&self) -> Option<(u64, &str, bool)> {
        self.bot_inbox.as_ref().map(|message| {
            (
                message.received_ms,
                message.preview.as_str(),
                message.unread,
            )
        })
    }

    pub(crate) fn mark_bot_read(&mut self, cx: &mut Context<Self>) {
        if let Some(previous) = self.bot_inbox.as_mut().filter(|message| message.unread) {
            let mut read = previous.clone();
            read.unread = false;
            match read.save(&self.state.saved.key) {
                Ok(()) => *previous = read,
                Err(reason) => {
                    *previous = read;
                    self.state.error = Some(format!("Unable to save bot read receipt: {reason}"));
                }
            }
            cx.notify();
        }
    }

    pub(super) fn accept_bot_snapshot(&mut self, state: &mut Snapshot) {
        let pending = std::mem::take(&mut self.bot_creation);
        let original_len = pending.len();
        for request in pending {
            let Some(result) = grove_core::conversation_result::completed_prompt_text(
                state,
                &request.prompt,
                request.start,
                false,
            ) else {
                self.bot_creation.push(request);
                continue;
            };
            if let Err(error) = result.and_then(|text| {
                self.apply_bot_configuration(&text, state, request.profile.as_deref())
            }) {
                state.error = Some(format!("Bot setup needs attention: {error}"));
            }
        }
        if original_len != self.bot_creation.len() {
            if let Err(reason) = self.persist_pending_replies() {
                state.error = Some(reason);
            }
        }
        if state.saved.items.revision() == self.state.saved.items.revision()
            && state.status == self.state.status
            && state.turn_id == self.state.turn_id
        {
            return;
        }
        if let Some(latest) = Message::from_transcript(state, self.bot_inbox.as_ref()) {
            if self.bot_inbox.as_ref() != Some(&latest) {
                match latest.save(&state.saved.key) {
                    Ok(()) => self.bot_inbox = Some(latest),
                    Err(error) => {
                        state.error = Some(format!("Unable to save bot message preview: {error}"));
                    }
                }
            }
        }
    }

    fn apply_bot_configuration(
        &mut self,
        reply: &str,
        state: &Snapshot,
        prior_profile: Option<&[String]>,
    ) -> Result<(), String> {
        if !reply.lines().any(|line| line.trim() == "```grove-bot") {
            return Ok(());
        }
        let path = bots::job_path(&state.saved.key)?;
        let _guard = bots::edit_guard(&path).map_err(|error| error.to_string())?;
        let previous = if path.try_exists().map_err(|error| error.to_string())? {
            Some(Job::load(&path).map_err(|error| error.to_string())?)
        } else {
            None
        };
        let was_setup = previous.is_some();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let current_profile = previous.as_ref().map(profile_values);
        let mut job = bots::creation::updated_from_reply(
            reply,
            now,
            previous,
            !state.saved.project.is_empty(),
        )?;
        if let (Some(before), Some(current)) = (prior_profile, current_profile) {
            for (index, (fresh, proposed)) in current
                .into_iter()
                .zip([
                    &mut job.sources,
                    &mut job.standing_rule,
                    &mut job.memory,
                    &mut job.instructions,
                ])
                .enumerate()
            {
                // Older receipts omit responsibility. Preserve the saved value in that case.
                if before.get(index) != Some(&fresh) {
                    *proposed = fresh;
                }
            }
        }
        job.save(&path).map_err(|e| e.to_string())?;
        let title = job.name.clone();
        self.bot = Some(job);
        if state.saved.title.as_deref() != Some(&title) {
            self.handle.send(Action::SetTitle(title))?;
        }
        if !was_setup {
            let access = if state.saved.provider == codex::Provider::Claude {
                "plan"
            } else {
                "read-only"
            };
            self.handle.send(Action::Configure {
                model: None,
                effort: None,
                access: Some(access.into()),
            })?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use serde_json::json;
    #[gpui::test]
    fn project_free_bot_restores_a_finished_reply_without_overwriting_newer_profile_edits(
        cx: &mut gpui::TestAppContext,
    ) {
        let _config = crate::settings::lock_test_config();
        for provider in [codex::Provider::Codex, codex::Provider::Claude] {
            let key = grove_core::identity::random_id().unwrap();
            let root = bots::workspace_path(&key).unwrap();
            let mut saved = SavedSession::empty(
                key.clone(),
                provider,
                String::new(),
                root.to_string_lossy().into_owned(),
            );
            saved.title = Some("Writer".into());
            let mut job = Job::from_brief("Writer", "Write a local newsletter", "").unwrap();
            job.workspace_id = Some(8);
            job.create_for_session(&saved).unwrap();
            let request =
                bots::creation::chat_request("Remember the harbor edition", Some(&job), false);
            let drafting = cx.update(|cx| cx.new(|cx| CodexSession::history(saved.clone(), cx)));
            drafting.update(cx, |session, cx| {
                session.attach_bot(job, cx);
                session.expect_bot_configuration(request.clone());
                session
                    .save_bot_profile(
                        Some("Write the Bay newsletter".into()),
                        Some("Audience notes".into()),
                        Some("Use primary sources".into()),
                        Some("The new edition is called Bay".into()),
                        cx,
                    )
                    .unwrap();
                assert!(session.bot_watch.is_none());
            });
            let head = saved.clone();
            saved.items=vec![
                json!({"id":"u","type":"userMessage","content":[{"type":"text","text":request}]}),
                json!({"id":"a","type":"agentMessage","groveReceivedAt":1400,"phase":"final_answer","text":"Prepared the harbor edition.\n```grove-bot\n{\"name\":\"Writer\",\"instructions\":\"Prepare the harbor edition\",\"memory\":\"Old edition\",\"required_tools\":[],\"stop_after_success\":false,\"triggers\":[]}\n```"})
            ].into();
            saved.work_periods.push(
                serde_json::from_value(json!({"start_item":0,"end_item":2,"duration_ms":40}))
                    .unwrap(),
            );
            saved.persist_recovery().unwrap();
            let restored = cx.update(|cx| cx.new(|cx| CodexSession::restored(head, vec![], cx)));
            cx.run_until_parked();
            restored.update(cx, |session, cx| {
                let job = session.bot.as_ref().unwrap();
                assert_eq!(job.instructions, "Write the Bay newsletter");
                assert_eq!(job.memory, "The new edition is called Bay");
                assert_eq!(job.sources, "Audience notes");
                assert_eq!(job.workspace_id, Some(8));
                assert!(session.bot_creation.is_empty());
                assert!(session.bot_watch.is_none());
                assert_eq!(
                    session.bot_inbox_message(),
                    Some((1400, "Prepared the harbor edition.", true))
                );
                session.mark_bot_read(cx);
            });
            assert!(!Message::load(&key).unwrap().unread);
        }
    }
}
