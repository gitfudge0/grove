//! Live transport smoke. Uses only inline offline HTML in a disposable session.
//! Run with a disposable GROVE_CONFIG_DIR and an empty cwd. No approvals are answered.
use grove_core::{
    codex::{self, Action, Provider, SavedSession, Snapshot, Status},
    visuals,
};
use std::time::{Duration, Instant};
fn wait(connection: &codex::Connection, done: bool) -> Result<Snapshot, String> {
    let deadline = Instant::now() + Duration::from_secs(150);
    loop {
        let s = connection
            .updates
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .map_err(|e| e.to_string())?;
        if !s.approvals.is_empty() {
            return Err(format!("Provider requested approval: {:?}", s.approvals));
        }
        if matches!(s.status, Status::Failed | Status::Disconnected) {
            return Err(format!("Provider failed: {:?}", s.error));
        }
        if (!done && s.status == Status::Idle) || (done && s.status == Status::Done) {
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
        _ => return Err("Usage: visuals_smoke codex|claude EMPTY_CWD".into()),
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
    let saved = SavedSession::empty(
        grove_core::identity::random_id()?,
        provider,
        "Visual smoke".into(),
        cwd.display().to_string(),
    );
    let c = codex::connect(saved, Vec::new());
    let result = (|| {
        wait(&c, false)?;
        c.handle.send(Action::Prompt(r#"Test the report workflow in this isolated session using only grove_visuals. Call render_html once without preview_html, with presentation "document" and the same inline HTML. Use the following unmarked source exactly: <!doctype html><html><head><title>Delivery readiness</title></head><body><h1>Delivery readiness</h1><p>The report is ready for review.</p><h2>Changes</h2><p>Published reports open from their owning conversation.</p><h2>Evidence</h2><p>The saved document contains the original snapshot.</p></body></html>. Title the call "Delivery readiness" with request_id "report-publish". Do not use other tools, edit files, or delegate. Finish with a brief receipt."#.into()))?;
        let s = wait(&c, true)?;
        let path = std::env::var("GROVE_CONFIG_DIR").map_err(|e| e.to_string())?;
        fs_err::write(
            std::path::Path::new(&path).join("smoke-snapshot.json"),
            serde_json::to_vec_pretty(&s.saved).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        if s.saved.visuals.len() != 1 {
            return Err(format!(
                "Expected one publication, got {}. See smoke-snapshot.json",
                s.saved.visuals.len()
            ));
        }
        let r = &s.saved.visuals[0];
        let html = visuals::read(r)?;
        if r.presentation.mode != visuals::Presentation::Document
            || !html.contains("Delivery readiness")
            || !html.contains("name=\"grove-document-layout\"")
            || !html.contains("function mountDocumentShell()")
        {
            return Err(
                "Published report lacks original content or the shared offline document layout"
                    .into(),
            );
        }
        let restored = Snapshot::new(s.saved.clone());
        if restored.saved.visuals != s.saved.visuals {
            return Err("Reload changed saved publications".into());
        }
        // Wait for publication itself to trigger the worker. A screenshot read
        // would otherwise repair a missing capture and hide a scheduling bug.
        let file = visuals::directory()?
            .join(&r.scope)
            .join(format!("{}.shot", r.publication_id));
        let deadline = Instant::now() + Duration::from_secs(30);
        while !file.is_file() {
            if Instant::now() >= deadline {
                return Err("Automatic screenshot did not arrive".into());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        for full in [false, true] {
            let png = visuals::screenshot(r, full)?;
            let image = image::load_from_memory(&png).map_err(|e| e.to_string())?;
            if image.width() == 0 || image.height() == 0 {
                return Err("Empty screenshot".into());
            }
            fs_err::write(
                file.with_extension(if full { "full.png" } else { "thumb.png" }),
                png,
            )
            .map_err(|e| e.to_string())?;
        }
        println!("{provider:?}: live publication, automatic screenshot and saved reference passed");
        Ok(())
    })();
    let _ = c
        .handle
        .stop_completion(false)
        .recv_timeout(Duration::from_secs(10));
    result
}
