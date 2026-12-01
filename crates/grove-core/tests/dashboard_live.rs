//! Explicit live provider acceptance. Never runs in the normal suite.
//! Run with `cargo test -p grove-core --test dashboard_live -- --ignored --nocapture`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use grove_core::codex::{self, ComposerSettings, Provider, SavedSession, Snapshot, Status};
use std::{
    collections::HashMap,
    process::Command,
    time::{Duration, Instant},
};

fn draft(provider: Provider, cwd: &str) -> SavedSession {
    SavedSession {
        html_policy: grove_core::visuals::HtmlPolicy::Explicit,
        visuals: Vec::new(),
        claude_subagents: HashMap::default(),
        session_review: grove_core::provider::SessionReview::default(),
        rich_plans: grove_core::rich_plan::PlanStore::default(),
        side_chats: std::collections::HashMap::default(),
        fork_origin: None,
        claude_resume: None,
        edit_checkpoints: Vec::new(),
        pending_edit: None,
        rewind_drafts: Vec::new(),
        provider,
        key: grove_core::identity::random_id().unwrap(),
        project: "Dashboard live QA".into(),
        cwd: cwd.into(),
        label: provider.label().into(),
        title: None,
        title_generation: None,
        roots: Vec::new(),
        thread_id: None,
        items: Vec::new().into(),
        work_periods: Vec::new(),
        draft: String::new(),
        draft_images: Vec::new(),
        draft_reference: None,
        config_args: Vec::new(),
        native_config_version: 1,
        activity_reporting: false,
        composer: ComposerSettings::default(),
        context: None,
        context_details: None,
    }
}

fn await_state(
    connection: &codex::Connection,
    seconds: u64,
    ready: impl Fn(&Snapshot) -> bool,
) -> Result<Snapshot, String> {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err("Timed out waiting for provider state".into());
        }
        let state = match connection
            .updates
            .recv_timeout(remaining.min(Duration::from_secs(10)))
        {
            Ok(state) => state,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(error) => return Err(format!("Provider state unavailable: {error}")),
        };
        if let Some(error) = &state.error {
            return Err(error.clone());
        }
        if ready(&state) {
            return Ok(state);
        }
        println!("{} status={:?}", state.saved.provider.label(), state.status);
    }
}

#[test]
#[ignore = "Launches installed authenticated Codex and Claude CLIs; consumes a live model turn"]
fn dashboard_live_provider_catalog_and_selected_checkout() {
    let _guard = LIVE_PROGRESS_ENV
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let directory = tempfile::tempdir().unwrap();
    let config = directory.path().join("isolated-config");
    let _environment = LiveEnvironment::set(&config);
    let mut failures = Vec::new();
    for provider in [Provider::Codex, Provider::Claude] {
        let checkout = directory.path().join(provider.label().replace(' ', "-"));
        fs_err::create_dir(&checkout).unwrap();
        assert!(Command::new("git")
            .args(["init", "--quiet"])
            .current_dir(&checkout)
            .status()
            .unwrap()
            .success());
        let cwd = checkout
            .canonicalize()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let saved = draft(provider, &cwd);
        let args = provider.agent().launch_args_for_backend(true, true, false);
        println!("{} live checkout={cwd}", provider.label());
        match codex::discover_composer(saved.clone(), args.clone()) {
            Ok(catalog) => {
                println!(
                    "{} catalog models={} skills={} permission_modes={}",
                    provider.label(),
                    catalog.models.len(),
                    catalog.skills.len(),
                    catalog.permission_modes.len()
                );
                if catalog.models.is_empty() {
                    failures.push(format!("{} returned no model catalog", provider.label()));
                }
                if config.join("codex-sessions").exists() && provider == Provider::Codex {
                    failures.push("Discovery persisted a Grove conversation".into());
                }
            }
            Err(error) => failures.push(format!("{} catalog: {error}", provider.label())),
        }
        let connection = codex::connect(saved, args);
        let outcome = (|| -> Result<(), String> {
            await_state(&connection, 75, |state| {
                state.status == Status::Idle
                    && (provider == Provider::Claude || state.saved.thread_id.is_some())
            })?;
            let submission = connection.handle.submit("Run pwd, then return only the exact current working directory. Do not change files.".into(), Vec::new())?;
            let completed = await_state(&connection, 120, |state| {
                state.accepted_submission == Some(submission)
                    && matches!(state.status, Status::Done | Status::Idle)
                    && state
                        .saved
                        .items
                        .iter()
                        .any(|item| item["type"] == "agentMessage")
            })?;
            if completed.session_status() != "Review" {
                return Err(format!(
                    "Successful result was not Review: {}",
                    completed.session_status()
                ));
            }
            let receipt = completed
                .review_completion()
                .ok_or("Missing review receipt")?;
            connection.handle.send(codex::Action::Reconnect)?;
            let reconnecting = await_state(&connection, 30, |state| state.reconnecting)?;
            if reconnecting.session_status() != "Reconnecting" {
                return Err("Reconnect attempt did not expose Reconnecting".into());
            }
            let restored = await_state(&connection, 75, |state| {
                state.status == Status::Idle && !state.reconnecting
            })?;
            if restored.review_completion() != Some(receipt)
                || restored.session_status() != "Review"
            {
                return Err("Reconnect lost the pending review result".into());
            }
            connection.handle.send(codex::Action::MarkReviewed {
                work_period: receipt,
            })?;
            await_state(&connection, 15, |state| {
                state.session_status() == "Ready" && state.review_completion().is_none()
            })?;
            println!(
                "{} VERIFIED live Review → Reconnecting → Review → Ready; no resend",
                provider.label()
            );
            let response = completed
                .saved
                .items
                .iter()
                .filter(|item| item["type"] == "agentMessage")
                .map(|item| codex::item_text(item))
                .collect::<Vec<_>>()
                .join("\n");
            if completed.saved.cwd != cwd || !response.contains(&cwd) {
                return Err(format!(
                    "Checkout mismatch: saved={} response={response:?}",
                    completed.saved.cwd
                ));
            }
            println!(
                "{} VERIFIED cwd={cwd} response={response:?}",
                provider.label()
            );
            let status = Command::new("git")
                .args(["status", "--porcelain"])
                .current_dir(&checkout)
                .output()
                .map_err(|error| error.to_string())?;
            if !status.stdout.is_empty() {
                return Err("Provider changed checkout files".into());
            }
            Ok(())
        })();
        connection
            .handle
            .stop_completion(true)
            .recv_timeout(Duration::from_secs(15))
            .expect("Owned provider process must stop");
        if let Err(error) = outcome {
            failures.push(format!("{} conversation: {error}", provider.label()));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

// The override is process-global. Keep explicit live acceptance tests isolated.
static LIVE_PROGRESS_ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct LiveEnvironment(Option<std::ffi::OsString>);
impl LiveEnvironment {
    fn set(path: &std::path::Path) -> Self {
        let previous = std::env::var_os("GROVE_CONFIG_DIR");
        std::env::set_var("GROVE_CONFIG_DIR", path);
        Self(previous)
    }
}
impl Drop for LiveEnvironment {
    fn drop(&mut self) {
        match &self.0 {
            Some(value) => std::env::set_var("GROVE_CONFIG_DIR", value),
            None => std::env::remove_var("GROVE_CONFIG_DIR"),
        }
    }
}

fn live_dashboard_progress(provider: Provider) {
    let _guard = LIVE_PROGRESS_ENV
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let directory = tempfile::tempdir().unwrap();
    let config = directory.path().join("isolated-config");
    let _environment = LiveEnvironment::set(&config);
    let checkout = directory.path().join("checkout");
    fs_err::create_dir(&checkout).unwrap();
    assert!(Command::new("git")
        .args(["init", "--quiet"])
        .current_dir(&checkout)
        .status()
        .unwrap()
        .success());
    let cwd = checkout
        .canonicalize()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let args = provider.agent().launch_args_for_backend(true, true, false);
    let connection = codex::connect(draft(provider, &cwd), args);
    let marker = format!(
        "dashboard-progress-{}",
        grove_core::identity::random_id().unwrap()
    );
    let outcome = (|| -> Result<(), String> {
        await_state(&connection, 75, |state| {
            state.status == Status::Idle
                && (provider == Provider::Claude || state.saved.thread_id.is_some())
        })?;
        let prompt = format!("This is an explicit live progress acceptance test in a disposable empty repository. Do not create or change any files. Publish a structured task list using your task tools (Codex update_plan; Claude TodoWrite or TaskCreate/TaskUpdate). Use exactly two task titles: 'Inspect checkout {marker}' and 'Confirm result {marker}'. First mark Inspect checkout in progress and Confirm result pending. Emit a short commentary containing '{marker} observed activity', then run pwd using your shell tool. Update Inspect checkout completed and Confirm result in progress. Run printf 'progress confirmed\\n' using your shell tool. Finally mark both tasks completed and answer '{marker} complete'. Do not skip the intermediate structured task updates.");
        let submission = connection.handle.submit(prompt, Vec::new())?;
        let deadline = Instant::now() + Duration::from_mins(3);
        let expected = [
            format!("Inspect checkout {marker}"),
            format!("Confirm result {marker}"),
        ];
        let mut last_titles = Vec::new();
        let mut saw_plan = false;
        let mut saw_in_progress = false;
        let mut saw_activity = false;
        let mut completed = false;
        let mut terminal = false;
        while Instant::now() < deadline {
            let state = match connection.updates.recv_timeout(Duration::from_secs(5)) {
                Ok(state) => state,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                Err(error) => return Err(error.to_string()),
            };
            if let Some(error) = &state.error {
                return Err(error.clone());
            }
            completed = false;
            if let Some(list) = grove_core::tasks::current(&state.saved.items) {
                last_titles = list.tasks.iter().map(|task| task.step.clone()).collect();
                if list.total() == 2
                    && expected
                        .iter()
                        .all(|title| list.tasks.iter().any(|task| &task.step == title))
                {
                    saw_plan = true;
                    saw_in_progress |= list
                        .tasks
                        .iter()
                        .any(|task| task.status == grove_core::tasks::TaskStatus::InProgress);
                    completed = list.total() == 2 && list.done() == 2;
                    println!(
                        "{} PROGRESS status={:?} done={}/{} current={:?}",
                        provider.label(),
                        state.status,
                        list.done(),
                        list.total(),
                        list.now_label()
                    );
                }
            }
            saw_activity |= state.saved.items.iter().any(|item| {
                item["type"] == "commandExecution"
                    || (item["type"] == "agentMessage" && codex::item_text(item).contains(&marker))
            });
            if state.accepted_submission == Some(submission)
                && matches!(state.status, Status::Done | Status::Idle)
                && completed
            {
                terminal = true;
                break;
            }
        }
        if !saw_plan || !saw_in_progress || !saw_activity || !completed || !terminal {
            return Err(format!("structured progress incomplete: plan={saw_plan} intermediate={saw_in_progress} activity={saw_activity} final_complete={completed} terminal={terminal} observed_titles={last_titles:?}"));
        }
        let status = Command::new("git")
            .args(["status", "--porcelain"])
            .current_dir(&checkout)
            .output()
            .map_err(|error| error.to_string())?;
        if !status.stdout.is_empty() {
            return Err("Provider changed checkout files".into());
        }
        println!(
            "{} VERIFIED live structured intermediate plan, session activity and final completion",
            provider.label()
        );
        Ok(())
    })();
    let stopped = connection
        .handle
        .stop_completion(true)
        .recv_timeout(Duration::from_secs(15));
    assert!(
        stopped.is_ok(),
        "{} owned provider must stop: {stopped:?}",
        provider.label()
    );
    assert!(
        outcome.is_ok(),
        "{} live dashboard progress: {outcome:?}",
        provider.label()
    );
}

#[test]
#[ignore = "Launches authenticated Codex CLI and consumes a model turn; explicit live acceptance only"]
fn dashboard_live_codex_structured_progress() {
    live_dashboard_progress(Provider::Codex);
}
#[test]
#[ignore = "Launches authenticated Claude CLI and consumes a model turn; explicit live acceptance only"]
fn dashboard_live_claude_structured_progress() {
    live_dashboard_progress(Provider::Claude);
}

fn live_bot_job(provider: Provider) -> Result<(), String> {
    use grove_core::bots::{creation, RunOutcome};
    let _guard = LIVE_PROGRESS_ENV
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = tempfile::tempdir().unwrap();
    let _environment = LiveEnvironment::set(&dir.path().join("isolated-config"));
    let root = dir.path().join("checkout");
    fs_err::create_dir(&root).unwrap();
    assert!(Command::new("git")
        .args(["init", "--quiet"])
        .current_dir(&root)
        .status()
        .unwrap()
        .success());
    let mut saved = draft(provider, root.to_str().unwrap());
    saved.composer.access = Some(
        if provider == Provider::Codex {
            "read-only"
        } else {
            "plan"
        }
        .into(),
    );
    let args = provider.agent().launch_args_for_backend(true, false, false);
    let connection = codex::connect(saved, args);
    let outcome = (|| {
        await_state(&connection, 60, |s| {
            s.status == Status::Idle
                && (provider == Provider::Claude || s.saved.thread_id.is_some())
        })?;
        let request = creation::creation_request("When ready.txt first appears in this checkout, tell me the report is ready and stop watching. No external messages or edits.");
        let turn = |prompt: String| -> Result<String, String> {
            let id = connection.handle.submit(prompt.clone(), Vec::new())?;
            let snapshot = await_state(&connection, 120, |s| {
                s.accepted_submissions.contains(&id)
                    && grove_core::conversation_result::completed_prompt_text(s, &prompt, 0, false)
                        .is_some()
            })?;
            grove_core::conversation_result::completed_prompt_text(&snapshot, &prompt, 0, false)
                .unwrap()
        };
        let reply = turn(request)?;
        let mut job = creation::from_reply(&reply, 1)?;
        assert!(job.stop_after_success);
        assert!(job.observe(&root, 1).is_empty());
        let path = dir.path().join("bot.json");
        assert_eq!(job.claim(&path, 1).unwrap(), None);
        fs_err::write(root.join("ready.txt"), "ready").unwrap();
        assert!(job.observe(&root, 2).is_empty());
        let id = job
            .claim(&path, 2)
            .unwrap()
            .ok_or("Source did not trigger")?;
        let outcome = RunOutcome::from_response(Ok(turn(job.runs[id].prompt.clone())?));
        let result = match &outcome {
            RunOutcome::Completed {
                summary: Some(summary),
            } => summary,
            RunOutcome::EndConditionMet { reason } => reason,
            _ => {
                return Err(format!(
                    "Expected a user-visible success for ready.txt, got {outcome:?}"
                ))
            }
        };
        if !result.to_lowercase().contains("ready") {
            return Err(format!(
                "Expected a result identifying the ready report, got {result}"
            ));
        }
        assert!(job.settle(&path, id, outcome).unwrap());
        assert!(job.finished);
        Ok(())
    })();
    let _ = connection
        .handle
        .stop_completion(false)
        .recv_timeout(Duration::from_secs(3));
    outcome
}

#[test]
#[ignore = "Consumes two authenticated provider turns in an isolated checkout"]
fn codex_live_bot_condition_job() {
    live_bot_job(Provider::Codex).unwrap();
}

#[test]
#[ignore = "Consumes two authenticated provider turns in an isolated checkout"]
fn claude_live_bot_condition_job() {
    live_bot_job(Provider::Claude).unwrap();
}

/// Two ordinary bot conversations using the production request, private context and profile.
fn live_project_free_bot(provider: Provider) -> Result<(), String> {
    use grove_core::bots::{self, creation, Job};
    let _guard = LIVE_PROGRESS_ENV
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let dir = tempfile::tempdir().unwrap();
    let _environment = LiveEnvironment::set(&dir.path().join("isolated-config"));
    let mut saved = draft(provider, "");
    saved.project.clear();
    let root = bots::workspace_path(&saved.key)?;
    saved.cwd = root.to_string_lossy().into_owned();
    saved.composer.access = Some(
        if provider == Provider::Codex {
            "read-only"
        } else {
            "plan"
        }
        .into(),
    );
    let path = bots::job_path(&saved.key)?;
    let mut job = Job::from_brief("Postcard editor", "Write a two-sentence postcard from a lighthouse as an openable draft attachment titled Lighthouse postcard. Include the word lighthouse in the postcard itself. No tools or schedule are needed.", "")?;
    job.create_for_session(&saved)?;
    let connection = codex::connect(
        saved,
        provider.agent().launch_args_for_backend(true, false, false),
    );
    let outcome = (|| {
        await_state(&connection, 60, |s| {
            s.status == Status::Idle
                && (provider == Provider::Claude || s.saved.thread_id.is_some())
        })?;
        let turn = |prompt: String| -> Result<String, String> {
            let id = connection.handle.submit(prompt.clone(), vec![])?;
            let state = await_state(&connection, 120, |s| {
                s.accepted_submissions.contains(&id)
                    && grove_core::conversation_result::completed_prompt_text(s, &prompt, 0, false)
                        .is_some()
            })?;
            assert!(state.saved.project.is_empty());
            grove_core::conversation_result::completed_prompt_text(&state, &prompt, 0, false)
                .unwrap()
        };
        let first = turn(creation::first_request(&job, false))?;
        let output = bots::output::from_message(&first)
            .ok_or_else(|| format!("Provider did not return a valid openable postcard: {first}"))?;
        if !output.attachments.iter().any(|attachment| {
            attachment.kind == bots::output::Kind::Draft
                && attachment.title.eq_ignore_ascii_case("Lighthouse postcard")
                && attachment.content.to_lowercase().contains("lighthouse")
        }) {
            return Err(format!(
                "Missing named postcard draft or requested content: {output:?}"
            ));
        }
        job.memory = "The reader's name is Rowan.".into();
        job.save(&path).map_err(|error| error.to_string())?;
        let restored = Job::load(&path).map_err(|error| error.to_string())?;
        let second = turn(creation::chat_request(
            "Use the name in your saved memory. Write a one-line greeting to the reader.",
            Some(&restored),
            false,
        ))?;
        let second = bots::display_message("agentMessage", &second);
        if !second.contains("Rowan") {
            return Err(format!("Follow-up did not use saved memory: {second}"));
        }
        assert!(restored.watches.is_empty());
        Ok(())
    })();
    let _ = connection
        .handle
        .stop_completion(false)
        .recv_timeout(Duration::from_secs(3));
    outcome
}

#[test]
#[ignore = "Consumes two authenticated Codex turns in a private bot directory"]
fn codex_live_project_free_bot() {
    live_project_free_bot(Provider::Codex).unwrap();
}

#[test]
#[ignore = "Consumes two authenticated Claude turns in a private bot directory"]
fn claude_live_project_free_bot() {
    live_project_free_bot(Provider::Claude).unwrap();
}
