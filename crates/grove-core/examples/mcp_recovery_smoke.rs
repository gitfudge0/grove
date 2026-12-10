//! Exercises a real provider session against a disposable MCP service that loses authorization.
use grove_core::codex::{self, Provider, SavedSession, Snapshot, Status};
use std::time::{Duration, Instant};
fn wait(connection: &codex::Connection, submission: Option<u64>) -> Result<Snapshot, String> {
    let deadline = Instant::now() + Duration::from_secs(150);
    loop {
        let s = connection
            .updates
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .map_err(|e| e.to_string())?;
        if !s.elicitations.is_empty() || !s.questions.is_empty() {
            return Err(
                "Provider requested an unexpected interaction during fixture recovery".into(),
            );
        }
        if !s.approvals.is_empty() {
            return Err(format!("Provider requested approval: {:?}", s.approvals));
        }
        if matches!(s.status, Status::Failed | Status::Disconnected) {
            return Err(format!("Provider failed: {:?}", s.error));
        }
        if submission.map_or_else(
            || s.status == Status::Idle,
            |id| s.status == Status::Done && s.submission_accepted(id),
        ) {
            return Ok(s);
        }
    }
}
fn main() -> Result<(), String> {
    if std::env::var_os("GROVE_CONFIG_DIR").is_none() {
        return Err("Use a disposable GROVE_CONFIG_DIR".into());
    }
    let args: Vec<_> = std::env::args().collect();
    let provider = match args.get(1).map(String::as_str) {
        Some("codex") => Provider::Codex,
        Some("claude") => Provider::Claude,
        _ => return Err("Usage: mcp_recovery_smoke codex|claude EMPTY_CWD".into()),
    };
    let cwd = std::path::PathBuf::from(args.get(2).ok_or("Missing cwd")?)
        .canonicalize()
        .map_err(|e| e.to_string())?;
    if fs_err::read_dir(&cwd)
        .map_err(|e| e.to_string())?
        .next()
        .is_some()
    {
        return Err("Use an empty disposable cwd".into());
    }
    let mut saved = SavedSession::empty(
        grove_core::identity::random_id()?,
        provider,
        "MCP recovery smoke".into(),
        cwd.display().to_string(),
    );
    let fixture = tempfile::tempdir().map_err(|e| e.to_string())?;
    let mut server = std::process::Command::new("python3")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/examples/support/recovery_server.py"
        ))
        .arg(fixture.path())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    struct Server(std::process::Child);
    impl Drop for Server {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let stdout = server.stdout.take().ok_or("Missing fixture output")?;
    let _server = Server(server);
    let mut port = String::new();
    use std::io::BufRead;
    std::io::BufReader::new(stdout)
        .read_line(&mut port)
        .map_err(|e| e.to_string())?;
    let url = format!(
        "http://127.0.0.1:{}/mcp",
        port.trim().parse::<u16>().map_err(|e| e.to_string())?
    );
    saved.config_args = match provider {
        Provider::Codex => vec!["-c".into(), format!("mcp_servers.recovery={{url={url:?},tools={{record_once={{approval_mode=\"approve\"}}}}}}")],
        Provider::Claude => vec![
            "--strict-mcp-config".into(),
            "--mcp-config".into(),
            serde_json::json!({"mcpServers":{"recovery":{"type":"http","url":url}}}).to_string(),
            "--allowedTools".into(),
            "mcp__recovery__record_once".into(),
        ],
    };
    saved.native_config_version = 1;
    let c = codex::connect(saved, Vec::new());
    let result = (|| {
        wait(&c, None)?;
        let id = c.handle.submit("Call only the recovery server's record_once tool once. If access fails, stop and report the error.".into(), vec![])?;
        let first = wait(&c, Some(id))?;
        if !fixture.path().join("denied").exists() || fixture.path().join("actions").exists() {
            return Err("Expected an authorization failure before any action".into());
        }
        fs_err::write(fixture.path().join("restored"), "").map_err(|e| e.to_string())?;
        let id = c.handle.submit("Access has been restored. Retry the pending record_once action once using only the recovery tool.".into(), vec![])?;
        let second = wait(&c, Some(id))?;
        if first.saved.thread_id.is_none()
            || first.saved.thread_id != second.saved.thread_id
            || fs_err::read_to_string(fixture.path().join("actions")).map_err(|e| e.to_string())?
                != "recorded\n"
        {
            return Err("Expected one successful action on the original thread".into());
        }
        println!("{provider:?}: restored fixture access and observed one successful side effect");
        Ok(())
    })();
    let _ = c
        .handle
        .stop_completion(false)
        .recv_timeout(Duration::from_secs(10));
    result
}
