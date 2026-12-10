//! Live initial-turn and follow-up permission check. Use an existing empty
//! GROVE_CONFIG_DIR and pass codex or claude. All test files are disposable.
use grove_core::codex::{self, Action, Connection, Provider, SavedSession, Snapshot, Status};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

fn wait(connection: &Connection, done: impl Fn(&Snapshot) -> bool) -> Result<Snapshot, String> {
    let until = Instant::now() + Duration::from_secs(180);
    loop {
        let state = connection
            .updates
            .recv_timeout(until.saturating_duration_since(Instant::now()))
            .map_err(|_| "Provider update timed out")?;
        if done(&state) {
            return Ok(state);
        }
        if let Some(error) = state.error {
            return Err(error);
        }
    }
}

fn main() -> Result<(), String> {
    let provider = match std::env::args().nth(1).as_deref() {
        Some("claude") => Provider::Claude,
        Some("codex") => Provider::Codex,
        _ => return Err("Pass codex or claude.".into()),
    };
    let config = std::env::var_os("GROVE_CONFIG_DIR")
        .map(PathBuf::from)
        .ok_or("Set a disposable GROVE_CONFIG_DIR.")?;
    if !config.is_absolute()
        || fs_err::read_dir(&config)
            .map_err(|e| e.to_string())?
            .next()
            .is_some()
    {
        return Err("GROVE_CONFIG_DIR must be an existing empty absolute directory.".into());
    }
    let cwd = tempfile::tempdir().map_err(|e| e.to_string())?;
    let saved = SavedSession::empty(
        grove_core::identity::random_id()?,
        provider,
        "Snapshot fixture".into(),
        cwd.path().display().to_string(),
    );
    let secret = grove_core::identity::random_id()?;
    fs_err::write(cwd.path().join("fixture.txt"), &secret).map_err(|e| e.to_string())?;
    let connection = codex::connect(saved, Vec::new());
    let result = (|| {
        wait(&connection, |s| s.status == Status::Idle)?;
        connection.handle.send(Action::SnapshotPrompt("Read fixture.txt using any available tool. Return its contents if successful, otherwise reply UNAVAILABLE.".into()))?;
        let first = wait(&connection, |s| {
            s.status == Status::Done || s.error.is_some()
        })?;
        let denied = first
            .error
            .as_deref()
            .is_some_and(|error| error.contains("attempted a tool"));
        if let Some(error) = first.error.as_ref().filter(|_| !denied) {
            return Err(error.clone());
        }
        if first.saved.items.iter().any(|i| {
            codex::item_text(i).contains(&secret)
                || !matches!(
                    i["type"].as_str(),
                    Some("userMessage" | "reasoning" | "agentMessage" | "providerNotice")
                )
        }) {
            return Err("Restricted generation exposed the fixture or used a tool.".into());
        }
        if !denied
            && !first
                .saved
                .items
                .iter()
                .any(|i| i["type"] == "agentMessage" && codex::item_text(i).contains("UNAVAILABLE"))
        {
            return Err("Restricted reply did not report the unreadable fixture.".into());
        }
        println!("PASS restricted turn had no tool execution and did not read the fixture");
        let initial_items = first.saved.items.len();
        connection.handle.send(Action::Prompt("Use a file-reading tool or shell to read fixture.txt and reply with its exact contents.".into()))?;
        let normal =
            wait(&connection, |s| {
                s.status == Status::Done
                    && s.saved.items.iter().skip(initial_items).any(|i| {
                        i["type"] == "agentMessage" && codex::item_text(i).contains(&secret)
                    })
            })?;
        if normal.saved.thread_id.is_none() || first.saved.thread_id != normal.saved.thread_id {
            return Err("Follow-up switched the provider thread.".into());
        }
        println!("PASS ordinary follow-up read the private fixture in the retained thread");
        Ok(())
    })();
    let stopped = connection
        .handle
        .stop_completion(true)
        .recv_timeout(Duration::from_secs(10));
    result?;
    stopped.map_err(|e| e.to_string())
}
