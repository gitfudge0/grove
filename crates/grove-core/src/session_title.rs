//! Bounded, isolated title requests. These never enter the session transcript.
use crate::codex::{item_text, Provider, SavedSession, Snapshot, Status};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fmt::Write as _,
    io::{Read, Seek, Write},
    process::{Child, Command, Stdio},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const CONTEXT_CHARS: usize = 8_000;
// UTF-8 bytes bound input tokens conservatively: a byte-level tokenizer cannot
// emit more tokens than input bytes. Includes serialized packet and instructions.
const INPUT_BYTES: usize = 8_000;
const REFRESH_MESSAGES: usize = 4;
const REFRESH_SECONDS: u64 = 600;
const TIMEOUT: Duration = Duration::from_mins(1);
fn instructions() -> String {
    crate::prompts::compose(crate::prompts::PromptKind::SessionTitle, "")
}
// Keep the captured conversation budget stable even with a longer writing prompt.
#[cfg(test)]
fn input_budget() -> usize {
    INPUT_BYTES + instructions().len()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Generation {
    source: String,
    attempts: u8,
    pub(crate) generated: bool,
    needs_refinement: bool,
    #[serde(default)]
    manual: bool,
    #[serde(default)]
    checked_users: usize,
    #[serde(default)]
    checked_at: u64,
    #[serde(default)]
    goal: String,
    #[serde(default)]
    refresh_source: Option<String>,
    #[serde(default)]
    force_refresh: bool,
}

#[derive(Default)]
pub(crate) struct Generator {
    job: Option<Job>,
    last_status: Option<Status>,
    fork_user_count: Option<(u64, usize)>,
}
struct Job {
    child: Child,
    directory: tempfile::TempDir,
    output: fs_err::File,
    started: Instant,
    source: String,
    attempt: u8,
    _provider_use: crate::connections::ProviderUse,
}
impl Drop for Job {
    fn drop(&mut self) {
        #[cfg(unix)]
        unsafe {
            libc::kill(-(self.child.id() as i32), libc::SIGKILL);
        }
        #[cfg(windows)]
        let _ = Command::new("taskkill")
            .args(["/PID", &self.child.id().to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn context(saved: &SavedSession, assistant: bool) -> Option<(String, Value)> {
    let user = saved
        .items
        .iter()
        .find(|item| item["type"] == "userMessage")?;
    let text: String = crate::provider::ReferenceDraft::provider_text(&item_text(user))
        .chars()
        .take(CONTEXT_CHARS)
        .collect();
    if text.trim().is_empty() {
        return None;
    }
    let source = json!([user["id"], text]).to_string();
    let answer = if assistant {
        saved
            .items
            .iter()
            .skip_while(|item| *item != user)
            .skip(1)
            .take_while(|item| item["type"] != "userMessage")
            .filter(|item| item["type"] == "agentMessage" && item["phase"] != "commentary")
            .map(|item| item_text(item))
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        String::new()
    };
    let remaining = CONTEXT_CHARS.saturating_sub(text.chars().count());
    let mut data = json!({"user":text,"assistant":answer.chars().take(remaining).collect::<String>(),
        "previousTitle":byte_excerpt(saved.title.as_deref().unwrap_or_default(),320)});
    // Reserve a stable instruction budget for this capture.
    let instruction_bytes = instructions().len();
    let budget = INPUT_BYTES + instruction_bytes;
    while data.to_string().len() + instruction_bytes + 100 > budget {
        let field = if data["user"].as_str().unwrap_or_default().len()
            >= data["assistant"].as_str().unwrap_or_default().len()
        {
            "user"
        } else {
            "assistant"
        };
        let contents = data[field].as_str().unwrap_or_default();
        data[field] = json!(byte_excerpt(contents, contents.len() / 2));
    }
    Some((source, data))
}

fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn user_count(saved: &SavedSession) -> usize {
    saved
        .items
        .iter()
        .filter(|item| item["type"] == "userMessage")
        .count()
}
fn relevant(item: &Value) -> bool {
    item["type"] == "userMessage"
        || (item["type"] == "agentMessage" && item["phase"] != "commentary")
}
fn refresh_source(saved: &SavedSession) -> String {
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    hash.update(saved.title.as_deref().unwrap_or_default().as_bytes());
    for item in saved.items.iter().filter(|item| relevant(item)) {
        hash.update(item.to_string().as_bytes());
        hash.update(b"\0");
    }
    hash.finish()
        .as_ref()
        .iter()
        .fold(String::with_capacity(64), |mut output, byte| {
            let _ = write!(output, "{byte:02x}");
            output
        })
}
fn byte_excerpt(text: &str, budget: usize) -> String {
    if text.len() <= budget {
        return text.to_owned();
    }
    if budget < 32 {
        return String::new();
    }
    let mut head = (budget - 20) / 2;
    let mut tail = text.len() - head;
    while !text.is_char_boundary(head) {
        head -= 1;
    }
    while !text.is_char_boundary(tail) {
        tail += 1;
    }
    format!("{}\n[truncated]\n{}", &text[..head], &text[tail..])
}
fn refresh_context(saved: &SavedSession) -> Value {
    let state = saved.title_generation.as_ref();
    let mut data = json!({"relevanceCheck":true,"previousTitle":byte_excerpt(saved.title.as_deref().unwrap_or_default(),320),
        "previousGoal":byte_excerpt(state.map_or_default(|state| state.goal.as_str()),400),"messages":[]});
    // Build newest-first by priority, then restore chronological order. Reserving
    // assistant space lets a short 'do that' user request be interpreted.
    let sections: Vec<_> = saved
        .items
        .iter()
        .enumerate()
        .filter(|(_, item)| relevant(item))
        .collect();
    let mut selected = Vec::new();
    let instruction_bytes = instructions().len();
    let input_budget = INPUT_BYTES + instruction_bytes;
    let mut used = instruction_bytes + data.to_string().len() + 100;
    for (role, reserve) in [("userMessage", 1_200), ("agentMessage", 0)] {
        for (index, item) in sections
            .iter()
            .rev()
            .filter(|(_, item)| item["type"] == role)
        {
            let budget = input_budget.saturating_sub(used + reserve).min(1_600);
            if budget < 100 {
                break;
            }
            let text = item_text(item);
            let text = if role == "userMessage" {
                crate::provider::ReferenceDraft::provider_text(&text)
            } else {
                text.into()
            };
            let mut entry = json!({"role":if role == "userMessage" {"user"} else {"assistant"},"text":byte_excerpt(&text,budget / 2)});
            // JSON escaping can expand individual bytes; measure the wire packet.
            while entry.to_string().len() > budget {
                let text = entry["text"].as_str().unwrap_or_default();
                entry["text"] = json!(byte_excerpt(text, text.len() / 2));
            }
            used += entry.to_string().len() + 2;
            selected.push((*index, entry));
        }
    }
    selected.sort_by_key(|(index, _)| *index);
    data["messages"] = json!(selected
        .into_iter()
        .map(|(_, entry)| entry)
        .collect::<Vec<_>>());
    data
}
/// Explicit user title ownership also works before a provider is connected.
pub fn set_manual_title(saved: &mut SavedSession, title: &str) -> bool {
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() || title.chars().count() > 80 {
        return false;
    }
    saved.title = Some(title);
    saved.title_generation = Some(Generation {
        source: context(saved, false).map_or_else(String::new, |(source, _)| source),
        attempts: 2,
        generated: true,
        needs_refinement: false,
        manual: true,
        checked_users: user_count(saved),
        checked_at: now_seconds(),
        goal: String::new(),
        refresh_source: None,
        force_refresh: false,
    });
    true
}
/// Explicit regeneration opts back into automatic ownership, retaining the old title.
pub fn request_regeneration(saved: &mut SavedSession) {
    saved.title_generation = Some(Generation {
        source: context(saved, false).map_or_else(String::new, |(source, _)| source),
        attempts: 2,
        generated: saved.title.is_some(),
        needs_refinement: false,
        manual: false,
        checked_users: user_count(saved),
        checked_at: now_seconds(),
        goal: String::new(),
        refresh_source: None,
        force_refresh: true,
    });
}
fn job_source(saved: &SavedSession, attempt: u8) -> Option<String> {
    if attempt == 3 {
        Some(refresh_source(saved))
    } else {
        context(saved, false).map(|(source, _)| source)
    }
}

impl Generator {
    /// Mark a first submitted prompt while the provider has yet to echo it into history.
    pub(crate) fn anticipate_initial(state: &mut Snapshot, text: &str) {
        if !text.trim().is_empty()
            && state.saved.pending_edit.is_none()
            && state.saved.title_generation.is_none()
            && !state
                .saved
                .items
                .iter()
                .any(|item| item["type"] == "userMessage")
        {
            state.rejected_submission = None;
            state.title_generation_pending = true;
        }
    }

    pub(crate) fn update_pending(&self, state: &mut Snapshot, stopping: bool) -> bool {
        let awaiting_echo = !stopping
            && state.title_generation_pending
            && state.status.busy()
            && state.rejected_submission.is_none()
            && state.saved.pending_edit.is_none()
            && state.saved.title_generation.is_none()
            && !state
                .saved
                .items
                .iter()
                .any(|item| item["type"] == "userMessage");
        let pending = !stopping && (awaiting_echo || self.job.is_some());
        let changed = state.title_generation_pending != pending;
        state.title_generation_pending = pending;
        changed
    }
    #[cfg(test)]
    fn initial_pending(&self, saved: &SavedSession) -> bool {
        self.job.is_some()
            && !saved
                .title_generation
                .as_ref()
                .is_some_and(|state| state.generated)
    }
    pub(crate) fn cancel(&mut self) {
        self.job.take();
    }
    /// Returns true only when persisted metadata/title changed.
    pub(crate) fn tick(
        &mut self,
        saved: &mut SavedSession,
        status: Status,
        stopping: bool,
    ) -> bool {
        if self.job.is_none()
            && !stopping
            && crate::connections::credentials_busy(saved.provider.agent())
        {
            return false;
        }
        let mut changed = false;
        if let Some(origin) = &saved.fork_origin {
            let revision = saved.items.revision();
            let users = match self.fork_user_count {
                Some((old, users)) if old == revision => users,
                _ => {
                    let users = saved
                        .items
                        .iter()
                        .filter(|item| item["type"] == "userMessage")
                        .take(origin.users.saturating_add(1))
                        .count();
                    self.fork_user_count = Some((revision, users));
                    users
                }
            };
            if users <= origin.users {
                return false;
            }
            saved.fork_origin = None;
            saved.title = None;
            request_regeneration(saved);
            changed = true;
        }
        // Observe every tick, including cancellation and manual ownership. Loading
        // an already-completed session or an elapsed cooldown cannot trigger work.
        let previous_status = self.last_status.replace(status);
        let completed_turn = status == Status::Done
            && previous_status.is_some_and(|previous| previous != Status::Done);
        if stopping
            || saved.pending_edit.is_some()
            || saved
                .title_generation
                .as_ref()
                .is_some_and(|state| state.manual)
        {
            self.cancel();
            return changed;
        }
        let Some((source, _)) = context(saved, false) else {
            self.cancel();
            return changed;
        };
        if saved
            .title_generation
            .as_ref()
            .is_some_and(|state| state.source != source)
        {
            self.cancel();
            // Release ownership and replace an obsolete generated title with the new prompt seed.
            saved.title_generation = None;
            saved.title = saved
                .items
                .iter()
                .find(|item| item["type"] == "userMessage")
                .and_then(|item| crate::provider::prompt_title(&item_text(item)));
            changed = true;
        }
        // Do not retitle established legacy conversations on reconnect.
        if saved.title_generation.is_none()
            && saved
                .items
                .iter()
                .filter(|item| item["type"] == "userMessage")
                .count()
                > 1
        {
            return changed;
        }
        if let Some(job) = self.job.as_mut() {
            if job_source(saved, job.attempt).as_deref() != Some(job.source.as_str()) {
                self.cancel();
            } else {
                match job.child.try_wait() {
                    Ok(Some(status)) => {
                        let Some(mut job) = self.job.take() else {
                            return changed;
                        };
                        if status.success() {
                            let mut output = String::new();
                            // Output is redirected to a file so neither pipe can deadlock.
                            if Read::by_ref(&mut job.output)
                                .take(65_536)
                                .read_to_string(&mut output)
                                .is_ok()
                            {
                                changed |= apply(saved, &job.source, job.attempt, &output);
                            }
                        } else {
                            tracing::debug!(%status, directory = %job.directory.path().display(), "Session title process failed");
                        }
                    }
                    Ok(None) if job.started.elapsed() < TIMEOUT => return changed,
                    _ => {
                        self.cancel();
                    }
                }
            }
        }
        let attempts = saved
            .title_generation
            .as_ref()
            .map_or(0, |state| state.attempts);
        let refine = saved
            .title_generation
            .as_ref()
            .is_none_or(|state| state.needs_refinement);
        if attempts >= 2 || (attempts == 1 && !refine) {
            let now = now_seconds();
            let count = user_count(saved);
            // Migrate older metadata without firing a request just on reconnect.
            if let Some(state) = saved.title_generation.as_mut() {
                if state.checked_at == 0 && !state.force_refresh {
                    state.checked_users = count;
                    state.checked_at = now;
                    return true;
                }
            }
            if !saved.title_generation.as_ref().is_some_and(|state| {
                (state.force_refresh && matches!(status, Status::Done | Status::Idle))
                    || (completed_turn
                        && count >= state.checked_users.saturating_add(REFRESH_MESSAGES)
                        && now.saturating_sub(state.checked_at) >= REFRESH_SECONDS)
            }) {
                return changed;
            }
            let source = refresh_source(saved);
            let data = refresh_context(saved);
            if let Some(state) = saved.title_generation.as_mut() {
                state.checked_users = count;
                state.checked_at = now;
                state.refresh_source = Some(source.clone());
                state.force_refresh = false;
            }
            self.start(saved.provider, &data, source, 3);
            return true;
        }
        let completed = status == Status::Done
            && context(saved, true).is_some_and(|(_, value)| {
                !value["assistant"]
                    .as_str()
                    .unwrap_or_default()
                    .trim()
                    .is_empty()
            });
        let attempt = if attempts == 0 {
            1
        } else if attempts == 1 && refine && completed {
            2
        } else {
            return changed;
        };
        let Some((_, data)) = context(saved, attempt == 2) else {
            return changed;
        };
        saved.title_generation = Some(Generation {
            source: source.clone(),
            attempts: attempt,
            generated: saved
                .title_generation
                .as_ref()
                .is_some_and(|state| state.generated),
            needs_refinement: attempt == 1,
            manual: false,
            checked_users: user_count(saved),
            checked_at: now_seconds(),
            goal: String::new(),
            refresh_source: None,
            force_refresh: false,
        });
        self.start(saved.provider, &data, source, attempt);
        true
    }
    fn start(&mut self, provider: Provider, data: &Value, source: String, attempt: u8) {
        #[cfg(not(test))]
        let launched = launch(provider, data, source, attempt);
        #[cfg(test)]
        let launched: Result<Job, String> = {
            let _ = (provider, data, &source, attempt);
            Err("Live title generation disabled in ordinary tests".into())
        };
        match launched {
            Ok(job) => self.job = Some(job),
            Err(error) => tracing::debug!(%error, "Session title generation unavailable"),
        }
    }
}

fn schema() -> Value {
    json!({"type":"object","properties":{"title":{"type":"string"},"needsRefinement":{"type":"boolean"},"decision":{"type":"string","enum":["keep","replace"]},"goal":{"type":"string"}},"required":["title","needsRefinement","decision","goal"],"additionalProperties":false})
}
fn apply(saved: &mut SavedSession, source: &str, attempt: u8, output: &str) -> bool {
    let Some(state) = saved.title_generation.as_ref() else {
        return false;
    };
    if state.manual
        || job_source(saved, attempt).is_none_or(|current| current != source)
        || (attempt == 3 && state.refresh_source.as_deref() != Some(source))
        || (attempt != 3 && (state.source != source || state.attempts != attempt))
    {
        return false;
    }
    let Ok(mut value) = serde_json::from_str::<Value>(output) else {
        return false;
    };
    // Claude --output-format=json wraps schema-constrained output.
    if value.get("structured_output").is_some() {
        if value["is_error"] == true {
            return false;
        }
        value = value["structured_output"].take();
    }
    let Some(title) = value["title"].as_str().map(str::trim) else {
        return false;
    };
    let Some(refine) = value["needsRefinement"].as_bool() else {
        return false;
    };
    if title.is_empty() || title.chars().count() > 80 || title.contains(['\n', '\r']) {
        return false;
    }
    let keep = attempt == 3
        && match value["decision"].as_str() {
            Some("keep") => true,
            Some("replace") => false,
            _ => return false,
        };
    if !keep {
        saved.title = Some(title.to_owned());
    }
    let Some(state) = saved.title_generation.as_mut() else {
        return false;
    };
    state.generated = true;
    state.needs_refinement = refine && attempt == 1;
    state.goal = value["goal"]
        .as_str()
        .unwrap_or_default()
        .chars()
        .take(200)
        .collect();
    state.refresh_source = None;
    true
}

fn launch(provider: Provider, data: &Value, source: String, attempt: u8) -> Result<Job, String> {
    let provider_use = crate::connections::ProviderUse::acquire(provider)?;
    let directory = tempfile::tempdir().map_err(|error| error.to_string())?;
    let output_path = directory.path().join("title.json");
    let schema_path = directory.path().join("schema.json");
    fs_err::write(&schema_path, schema().to_string()).map_err(|error| error.to_string())?;
    let args = arguments(provider, &schema_path, &output_path);
    let (program, args) = provider.agent().session_invocation(&args);
    let mut input = tempfile::tempfile().map_err(|error| error.to_string())?;
    // User writing instructions travel over stdin for both providers. Keeping
    // argv bounded also supports the 64 KiB editor limit on Windows.
    let instructions = instructions();
    write!(input, "{instructions}\n\nConversation data:\n{data}")
        .map_err(|error| error.to_string())?;
    input.rewind().map_err(|error| error.to_string())?;
    let mut command = Command::new(program);
    command
        .args(args)
        .current_dir(directory.path())
        .stdin(input)
        .stderr(Stdio::null());
    if let Some(env) = crate::env_path::session_environment() {
        command
            .env_clear()
            .envs(env.iter().map(|(key, value)| (key, value)));
    }
    let output = fs_err::File::create(&output_path).map_err(|error| error.to_string())?;
    if provider == Provider::Claude {
        command.stdout(
            output
                .try_clone()
                .map_err(|error| error.to_string())?
                .into_file(),
        );
    } else {
        command.stdout(Stdio::null());
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let reader = fs_err::File::open(&output_path).map_err(|error| error.to_string())?;
    let child = command.spawn().map_err(|error| error.to_string())?;
    let job = Job {
        child,
        directory,
        output: reader,
        started: Instant::now(),
        source,
        attempt,
        _provider_use: provider_use,
    };
    Ok(job)
}

fn arguments(
    provider: Provider,
    schema: &std::path::Path,
    output: &std::path::Path,
) -> Vec<String> {
    match provider {
        Provider::Codex => {
            let mut args = vec![
                "--no-daemon",
                "exec",
                "--strict-config",
                "--ignore-user-config",
                "--ignore-rules",
                "--ephemeral",
                "--skip-git-repo-check",
                "--sandbox",
                "read-only",
                "-c",
                "web_search=\"disabled\"",
                "-c",
                "project_doc_max_bytes=0",
                "--output-schema",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>();
            args.push(schema.to_string_lossy().into_owned());
            args.extend([
                "--output-last-message".into(),
                output.to_string_lossy().into_owned(),
            ]);
            for feature in [
                "shell_tool",
                "apps",
                "plugins",
                "hooks",
                "browser_use",
                "computer_use",
                "code_mode_host",
                "multi_agent",
            ] {
                args.extend(["--disable".into(), feature.into()]);
            }
            args.push("-".into());
            args
        }
        Provider::Claude => vec![
            "--print".into(),
            "--safe-mode".into(),
            "--tools".into(),
            String::new(),
            "--strict-mcp-config".into(),
            "--no-session-persistence".into(),
            "--disable-slash-commands".into(),
            "--output-format".into(),
            "json".into(),
            "--json-schema".into(),
            self::schema().to_string(),
            "--system-prompt".into(),
            crate::prompts::PromptKind::SessionTitle.contract().into(),
            "--effort".into(),
            "low".into(),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn saved(provider: Provider) -> SavedSession {
        serde_json::from_value(json!({"provider":provider,"key":"title-test","project":"Test","cwd":"/unused","label":"Test","roots":[],"thread_id":null,"items":[{"id":"user-1","type":"userMessage","content":[{"type":"inputText","text":"Overhaul QR sharing; plan, implement, review and merge with subagents"}]}]})).unwrap()
    }
    fn pending(saved: &mut SavedSession, attempt: u8) -> String {
        let source = context(saved, false).unwrap().0;
        saved.title_generation = Some(Generation {
            source: source.clone(),
            attempts: attempt,
            generated: false,
            needs_refinement: true,
            manual: false,
            checked_users: 1,
            checked_at: now_seconds(),
            goal: String::new(),
            refresh_source: None,
            force_refresh: false,
        });
        source
    }
    #[test]
    fn initial_submission_shimmers_before_provider_echo_and_stops_on_failure() {
        for provider in [Provider::Codex, Provider::Claude] {
            let mut fresh = saved(provider);
            fresh.items.clear();
            let mut state = Snapshot::new(fresh);
            state.status = Status::Working;
            let mut generator = Generator::default();
            Generator::anticipate_initial(&mut state, "Fix the sharing dialog");
            assert!(state.title_generation_pending);
            generator.tick(&mut state.saved, state.status, false);
            generator.update_pending(&mut state, false);
            assert!(state.title_generation_pending, "wait for the provider echo");

            state.saved.items.push(json!({"id":"first","type":"userMessage","content":[{"type":"text","text":"Fix the sharing dialog"}]}));
            generator.tick(&mut state.saved, state.status, false);
            generator.update_pending(&mut state, false);
            assert!(
                !state.title_generation_pending,
                "unavailable title launch is static"
            );

            Generator::anticipate_initial(&mut state, "another prompt");
            assert!(
                !state.title_generation_pending,
                "later prompts do not shimmer"
            );
        }
    }
    #[test]
    fn anticipation_ends_on_rejection_or_stop_and_ignores_empty_prompts() {
        let mut fresh = saved(Provider::Codex);
        fresh.items.clear();
        let mut state = Snapshot::new(fresh);
        let generator = Generator::default();
        state.status = Status::Working;
        Generator::anticipate_initial(&mut state, " ");
        assert!(!state.title_generation_pending);
        Generator::anticipate_initial(&mut state, "First prompt");
        state.status = Status::Disconnected;
        generator.update_pending(&mut state, false);
        assert!(!state.title_generation_pending);
        state.status = Status::Working;
        Generator::anticipate_initial(&mut state, "First prompt");
        state.rejected_submission = Some(42);
        generator.update_pending(&mut state, false);
        assert!(!state.title_generation_pending);
        Generator::anticipate_initial(&mut state, "First prompt");
        generator.update_pending(&mut state, true);
        assert!(!state.title_generation_pending);
    }
    #[test]
    fn generated_title_survives_provider_events_and_recovery_for_both_providers() {
        for provider in [Provider::Codex, Provider::Claude] {
            let mut saved = saved(provider);
            let source = pending(&mut saved, 1);
            assert!(apply(
                &mut saved,
                &source,
                1,
                r#"{"title":"QR sharing overhaul","needsRefinement":false}"#
            ));
            let recovered = serde_json::from_str(&serde_json::to_string(&saved).unwrap()).unwrap();
            let mut snapshot = crate::codex::Snapshot::new(recovered);
            snapshot.set_provider_title(Some("Review CI results"));
            assert_eq!(snapshot.saved.title.as_deref(), Some("QR sharing overhaul"));
            snapshot
                .saved
                .items
                .push(json!({"type":"userMessage","content":[{"text":"Review then merge"}]}));
            assert!(!Generator::default().tick(&mut snapshot.saved, Status::Done, false));
            assert_eq!(snapshot.saved.title.as_deref(), Some("QR sharing overhaul"));
        }
    }
    #[test]
    fn fork_title_waits_for_new_input_then_requests_regeneration_with_existing_history() {
        for provider in [Provider::Codex, Provider::Claude] {
            let mut saved = saved(provider);
            saved.items.push(json!({"id":"old-second", "type":"userMessage", "content":[{"type":"text", "text":"Old follow-up"}]}));
            saved.title = Some("Forked · Original topic".into());
            saved.title_generation = None;
            saved.fork_origin = Some(crate::codex::ForkOrigin {
                source_thread: None,
                last_turn: None,
                users: 2,
            });
            let mut generator = Generator::default();
            assert!(!generator.tick(&mut saved, Status::Idle, false));
            assert_eq!(saved.title.as_deref(), Some("Forked · Original topic"));
            assert!(generator.job.is_none());
            saved.items.push(json!({"id":"new", "type":"userMessage", "content":[{"type":"text", "text":"Change the goal"}]}));
            assert!(generator.tick(&mut saved, Status::Working, false));
            assert!(saved.fork_origin.is_none());
            assert!(saved.title.is_none());
            assert!(saved.title_generation.as_ref().unwrap().force_refresh);
            assert!(generator.job.is_none());
        }
    }

    #[test]
    fn stale_and_malformed_results_leave_fallback_untouched() {
        let mut saved = saved(Provider::Codex);
        saved.title = Some("Provider fallback".into());
        let source = pending(&mut saved, 1);
        for output in [
            "not json",
            r#"{"title":"","needsRefinement":false}"#,
            r#"{"title":"bad\ntitle","needsRefinement":false}"#,
            r#"{"title":"Missing refinement"}"#,
        ] {
            assert!(!apply(&mut saved, &source, 1, output));
            assert_eq!(saved.title.as_deref(), Some("Provider fallback"));
        }
        assert!(!apply(
            &mut saved,
            &source,
            2,
            r#"{"title":"Stale title","needsRefinement":false}"#
        ));
        saved.items[0]["content"][0]["text"] = json!("Fix authentication");
        assert!(!apply(
            &mut saved,
            &source,
            1,
            r#"{"title":"Stale title","needsRefinement":false}"#
        ));
        assert_eq!(saved.title.as_deref(), Some("Provider fallback"));
    }
    #[test]
    fn assistant_context_excludes_tools_reasoning_and_later_goals() {
        let mut saved = saved(Provider::Claude);
        saved.items.extend([
            json!({"type":"reasoning","content":["SECRET"]}),
            json!({"type":"commandExecution","command":"SECRET"}),
            json!({"type":"agentMessage","phase":"commentary","text":"Researching SECRET"}),
            json!({"type":"agentMessage","text":"The QR share dialog needs a smaller preview"}),
            json!({"type":"userMessage","content":[{"text":"Review then merge"}]}),
            json!({"type":"agentMessage","text":"SECRET later output"}),
        ]);
        let (_, data) = context(&saved, true).unwrap();
        assert_eq!(
            data["assistant"],
            "The QR share dialog needs a smaller preview"
        );
        saved.items[0]["content"][0]["text"] = json!("界".repeat(10_000));
        let (_, data) = context(&saved, true).unwrap();
        assert!(data.to_string().len() + instructions().len() + 100 <= input_budget());
        assert_ne!(data["user"].as_str().unwrap(), "");
        assert_eq!(data["assistant"], "");
    }
    #[test]
    fn refinement_accepts_claude_structured_output_and_stops_after_one_attempt() {
        let mut saved = saved(Provider::Claude);
        let source = pending(&mut saved, 2);
        assert!(apply(
            &mut saved,
            &source,
            2,
            r#"{"is_error":false,"structured_output":{"title":"QR sharing overhaul","needsRefinement":true}}"#
        ));
        assert!(!saved.title_generation.as_ref().unwrap().needs_refinement);
        assert!(!Generator::default().tick(&mut saved, Status::Done, false));
        let fresh = saved.fresh_conversation();
        assert!(fresh.title_generation.is_none());
        assert!(fresh.title.is_none());
    }
    #[cfg(unix)]
    #[test]
    fn cancellation_kills_and_reaps_owned_child() {
        let directory = tempfile::tempdir().unwrap();
        let output = fs_err::File::create(directory.path().join("output")).unwrap();
        let child = Command::new("sleep").arg("30").spawn().unwrap();
        let pid = child.id();
        let mut generator = Generator {
            fork_user_count: None,
            last_status: None,
            job: Some(Job {
                child,
                directory,
                output,
                started: Instant::now(),
                source: "source".into(),
                attempt: 1,
                _provider_use: crate::connections::ProviderUse::named_for_test(
                    "title-cancel-fixture",
                )
                .unwrap(),
            }),
        };
        assert!(
            crate::connections::reserve_named_for_test("title-cancel-fixture").is_err(),
            "credential mutation cannot start during title subprocess"
        );
        let mut saved = saved(Provider::Codex);
        pending(&mut saved, 1);
        assert!(generator.initial_pending(&saved));
        saved.title_generation.as_mut().unwrap().generated = true;
        assert!(!generator.initial_pending(&saved));
        let mut snapshot = Snapshot::new(saved.clone());
        assert!(generator.update_pending(&mut snapshot, false));
        assert!(
            snapshot.title_generation_pending,
            "established-title jobs also disable regeneration"
        );
        assert!(
            !snapshot.initial_title_pending(),
            "established titles stay static"
        );
        snapshot.saved.title_generation.as_mut().unwrap().generated = false;
        assert!(
            snapshot.initial_title_pending(),
            "initial placeholders can shimmer"
        );
        generator.cancel();
        assert!(generator.update_pending(&mut snapshot, false));
        assert!(!snapshot.title_generation_pending);
        assert!(!generator.initial_pending(&saved));
        assert!(generator.job.is_none());
        assert_eq!(unsafe { libc::kill(pid as i32, 0) }, -1);
        assert!(
            crate::connections::reserve_named_for_test("title-cancel-fixture").is_ok(),
            "reaped title job releases credential admission"
        );
    }
    #[test]
    fn claude_title_arguments_keep_only_the_fixed_contract() {
        let args = arguments(
            Provider::Claude,
            std::path::Path::new("schema.json"),
            std::path::Path::new("title.json"),
        );
        let system = args
            .windows(2)
            .find(|pair| pair[0] == "--system-prompt")
            .unwrap();
        assert_eq!(
            system[1],
            crate::prompts::PromptKind::SessionTitle.contract()
        );
        assert!(args.iter().map(String::len).sum::<usize>() < 8_000);
        assert!(!args
            .iter()
            .any(|arg| arg.contains(crate::prompts::SESSION_TITLE_DEFAULT)));
    }
    #[test]
    fn initial_failure_refines_once_and_edit_releases_owned_title() {
        for provider in [Provider::Codex, Provider::Claude] {
            let mut saved = saved(provider);
            saved.title = Some("Provider fallback".into());
            let mut generator = Generator::default();
            assert!(generator.tick(&mut saved, Status::Working, false));
            assert!(
                !generator.initial_pending(&saved),
                "failed launch must be static"
            );
            assert_eq!(saved.title_generation.as_ref().unwrap().attempts, 1);
            assert!(!generator.tick(&mut saved, Status::Working, false));
            saved.items.push(json!({"id":"answer-1","type":"agentMessage","text":"The QR sharing dialog needs a simpler preview."}));
            assert!(generator.tick(&mut saved, Status::Done, false));
            assert_eq!(saved.title_generation.as_ref().unwrap().attempts, 2);
            assert!(!generator.tick(&mut saved, Status::Done, false));
            let source = context(&saved, false).unwrap().0;
            assert!(apply(
                &mut saved,
                &source,
                2,
                r#"{"title":"QR sharing overhaul","needsRefinement":false}"#
            ));
            saved.items[0]["content"][0]["text"] = json!("Fix authentication");
            assert!(generator.tick(&mut saved, Status::Working, false));
            assert!(!saved.title_generation.as_ref().unwrap().generated);
            assert_eq!(saved.title_generation.as_ref().unwrap().attempts, 1);
        }
    }
    #[test]
    fn established_legacy_history_is_not_automatically_retitled() {
        let mut saved = saved(Provider::Codex);
        saved
            .items
            .push(json!({"id":"user-2","type":"userMessage","content":[{"text":"Review CI"}]}));
        assert!(!Generator::default().tick(&mut saved, Status::Done, false));
        assert!(saved.title_generation.is_none());
    }
    fn generated(provider: Provider) -> SavedSession {
        let mut saved = saved(provider);
        let source = pending(&mut saved, 2);
        assert!(apply(
            &mut saved,
            &source,
            2,
            r#"{"title":"QR sharing overhaul","needsRefinement":false,"goal":"Improve QR sharing"}"#
        ));
        saved
    }
    fn followups(saved: &mut SavedSession, count: usize) {
        for index in 0..count {
            saved.items.push(json!({"id":format!("followup-{index}"),"type":"userMessage","content":[{"text":"Now fix OAuth login redirects"}]}));
        }
    }
    #[test]
    fn refresh_requires_new_users_cooldown_and_completed_turn_for_both_providers() {
        for provider in [Provider::Codex, Provider::Claude] {
            let mut saved = generated(provider);
            followups(&mut saved, 4);
            let mut generator = Generator::default();
            assert!(!generator.tick(&mut saved, Status::Working, false));
            assert!(!generator.tick(&mut saved, Status::Done, false));
            saved.title_generation.as_mut().unwrap().checked_at = now_seconds() - REFRESH_SECONDS;
            assert!(!generator.tick(&mut saved, Status::Working, false));
            assert!(generator.tick(&mut saved, Status::Done, false));
            assert_eq!(
                saved.title.as_deref(),
                Some("QR sharing overhaul"),
                "failed launch retains title"
            );
            let mut restored: SavedSession =
                serde_json::from_value(serde_json::to_value(&saved).unwrap()).unwrap();
            assert!(
                !Generator::default().tick(&mut restored, Status::Done, false),
                "restart does not repeat check"
            );
            followups(&mut restored, 3);
            restored.title_generation.as_mut().unwrap().checked_at =
                now_seconds() - REFRESH_SECONDS;
            assert!(!generator.tick(&mut restored, Status::Done, false));
        }
    }
    #[test]
    fn automatic_checks_never_start_from_reconnect_or_idle_timer() {
        let mut saved = generated(Provider::Codex);
        followups(&mut saved, 4);
        saved.title_generation.as_mut().unwrap().checked_at = now_seconds() - REFRESH_SECONDS;
        let mut generator = Generator::default();
        assert!(!generator.tick(&mut saved, Status::Done, false));
        assert!(!generator.tick(&mut saved, Status::Done, false));
        assert!(!generator.tick(&mut saved, Status::Working, false));
        assert!(generator.tick(&mut saved, Status::Done, false));
    }
    #[test]
    fn explicit_regeneration_accepts_legacy_titles_and_opts_out_of_manual_ownership() {
        for title in [" ".to_owned(), "long title".repeat(100)] {
            let mut saved = saved(Provider::Codex);
            followups(&mut saved, 2);
            saved.title = Some(title.clone());
            request_regeneration(&mut saved);
            assert!(Generator::default().tick(&mut saved, Status::Idle, false));
            assert_eq!(saved.title.as_deref(), Some(title.as_str()));
            assert!(saved
                .title_generation
                .as_ref()
                .unwrap()
                .refresh_source
                .is_some());
        }
    }
    #[test]
    fn old_generated_metadata_establishes_a_reconnect_watermark() {
        for provider in [Provider::Codex, Provider::Claude] {
            let mut saved = generated(provider);
            followups(&mut saved, 20);
            let mut wire = serde_json::to_value(&saved).unwrap();
            wire["title_generation"]
                .as_object_mut()
                .unwrap()
                .remove("checked_at");
            wire["title_generation"]
                .as_object_mut()
                .unwrap()
                .remove("checked_users");
            let mut restored: SavedSession = serde_json::from_value(wire).unwrap();
            assert!(Generator::default().tick(&mut restored, Status::Done, false));
            let metadata = restored.title_generation.as_ref().unwrap();
            assert_eq!(metadata.checked_users, 21);
            assert!(metadata.refresh_source.is_none());
            assert!(!Generator::default().tick(&mut restored, Status::Done, false));
        }
    }
    #[test]
    fn refresh_packet_is_bounded_and_prioritizes_user_goals() {
        let mut saved = generated(Provider::Claude);
        followups(&mut saved, 20);
        saved
            .items
            .push(json!({"type":"reasoning","text":"SECRET"}));
        saved
            .items
            .push(json!({"type":"commandExecution","text":"SECRET"}));
        saved
            .items
            .push(json!({"type":"agentMessage","phase":"commentary","text":"SECRET"}));
        saved
            .items
            .push(json!({"type":"agentMessage","text":"OAuth callback is wrong"}));
        saved.items.push(json!({"type":"userMessage","content":[{"text":("界\"\n".repeat(10000))+" Fix OAuth login redirects"}]}));
        let data = refresh_context(&saved);
        let wire = data.to_string();
        assert!(wire.len() + instructions().len() + 30 <= input_budget());
        assert!(wire.contains("Fix OAuth login redirects"));
        assert!(wire.contains("OAuth callback"));
        assert!(!wire.contains("SECRET"));
        saved.title = Some("\u{0001}".repeat(10000));
        saved.title_generation.as_mut().unwrap().goal = "\u{0001}".repeat(10000);
        assert!(
            refresh_context(&saved).to_string().len() + instructions().len() + 30 <= input_budget()
        );
        let (_, initial) = context(&saved, true).unwrap();
        assert!(initial.to_string().len() + instructions().len() + 30 <= input_budget());
    }
    #[test]
    fn manual_ownership_and_stale_refresh_results_survive_edits_and_restore() {
        for provider in [Provider::Codex, Provider::Claude] {
            let mut saved = generated(provider);
            let source = refresh_source(&saved);
            saved.title_generation.as_mut().unwrap().refresh_source = Some(source.clone());
            assert!(set_manual_title(&mut saved, " My   chosen title "));
            assert!(!apply(
                &mut saved,
                &source,
                3,
                r#"{"title":"OAuth login redirects","needsRefinement":false,"decision":"replace","goal":"Fix login"}"#
            ));
            saved.items[0]["content"][0]["text"] = json!("Different first message");
            followups(&mut saved, 10);
            let mut restored: SavedSession =
                serde_json::from_value(serde_json::to_value(&saved).unwrap()).unwrap();
            assert!(!Generator::default().tick(&mut restored, Status::Done, false));
            let mut snapshot = Snapshot::new(restored);
            snapshot.set_provider_title(Some("Provider title"));
            assert_eq!(snapshot.saved.title.as_deref(), Some("My chosen title"));
            assert!(!set_manual_title(&mut snapshot.saved, " "));
            assert!(!set_manual_title(&mut snapshot.saved, &"x".repeat(81)));
        }
    }
    #[test]
    fn refresh_keeps_scope_or_replaces_title_and_rejects_changed_history() {
        for provider in [Provider::Codex, Provider::Claude] {
            let mut saved = generated(provider);
            for decision in ["keep", "replace"] {
                let source = refresh_source(&saved);
                saved.title_generation.as_mut().unwrap().refresh_source = Some(source.clone());
                assert!(apply(&mut saved, &source, 3, &json!({"title":"OAuth login redirects","needsRefinement":false,"decision":decision,"goal":"Fix OAuth redirects"}).to_string()));
                assert_eq!(
                    saved.title.as_deref(),
                    Some(if decision == "keep" {
                        "QR sharing overhaul"
                    } else {
                        "OAuth login redirects"
                    })
                );
            }
            let source = refresh_source(&saved);
            saved.title_generation.as_mut().unwrap().refresh_source = Some(source.clone());
            followups(&mut saved, 1);
            assert!(!apply(
                &mut saved,
                &source,
                3,
                r#"{"title":"Stale title","needsRefinement":false,"decision":"replace"}"#
            ));
            request_regeneration(&mut saved);
            let mut generator = Generator::default();
            assert!(!generator.tick(&mut saved, Status::Working, false));
            assert!(generator.tick(&mut saved, Status::Idle, false));
            assert!(!generator.tick(&mut saved, Status::Idle, false));
        }
    }
    fn live_refresh(provider: Provider) {
        let mut saved = generated(provider);
        saved.items.push(json!({"id":"new-goal","type":"userMessage","content":[{"text":"Stop QR work. Our new goal is fixing OAuth login redirects."}]}));
        saved.items.push(json!({"id":"new-answer","type":"agentMessage","text":"I will investigate the OAuth callback and login redirect handling."}));
        let source = refresh_source(&saved);
        saved.title_generation.as_mut().unwrap().refresh_source = Some(source.clone());
        let data = refresh_context(&saved);
        let mut job = launch(provider, &data, source.clone(), 3).unwrap();
        loop {
            if let Some(status) = job.child.try_wait().unwrap() {
                assert!(status.success(), "refresh CLI failed: {status}");
                break;
            }
            assert!(job.started.elapsed() < TIMEOUT, "refresh timed out");
            std::thread::sleep(Duration::from_millis(100));
        }
        let mut output = String::new();
        job.output.read_to_string(&mut output).unwrap();
        eprintln!("{provider:?} live refresh response: {output}");
        assert!(apply(&mut saved, &source, 3, &output));
        assert_ne!(saved.title.as_deref(), Some("QR sharing overhaul"));
        assert!(saved
            .title
            .as_deref()
            .unwrap()
            .to_lowercase()
            .contains("oauth"));
    }
    #[test]
    #[ignore = "uses authenticated Codex CLI and a live model request"]
    fn live_codex_refresh() {
        live_refresh(Provider::Codex);
    }
    #[test]
    #[ignore = "uses authenticated Claude CLI and a live model request"]
    fn live_claude_refresh() {
        live_refresh(Provider::Claude);
    }
    fn live(provider: Provider) {
        let saved = saved(provider);
        let (source, data) = context(&saved, false).unwrap();
        let mut job = launch(provider, &data, source, 1).unwrap();
        loop {
            if let Some(status) = job.child.try_wait().unwrap() {
                assert!(status.success(), "title CLI failed: {status}");
                break;
            }
            assert!(job.started.elapsed() < TIMEOUT, "title CLI timed out");
            std::thread::sleep(Duration::from_millis(100));
        }
        let mut output = String::new();
        job.output.read_to_string(&mut output).unwrap();
        eprintln!("{provider:?} live title response: {output}");
        let mut result = saved.clone();
        let source = pending(&mut result, 1);
        assert!(
            apply(&mut result, &source, 1, &output),
            "invalid live title response"
        );
        assert!(result.title.as_ref().unwrap().chars().count() <= 80);
        assert_eq!(
            fs_err::read_dir(job.directory.path()).unwrap().count(),
            2,
            "title request created unexpected files"
        );
    }
    #[test]
    #[ignore = "uses authenticated Codex CLI and a live model request"]
    fn live_codex_title() {
        live(Provider::Codex);
    }
    #[test]
    #[ignore = "uses authenticated Claude CLI and a live model request"]
    fn live_claude_title() {
        live(Provider::Claude);
    }
}
