//! Live transport smoke. Checks an agent-authored image in a disposable session.
//! Run with a disposable GROVE_CONFIG_DIR and an empty cwd. No approvals are answered.
use grove_core::{
    codex::{self, Action, Provider, SavedSession, Snapshot, Status},
    previews,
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
        _ => return Err("Usage: previews_smoke codex|claude EMPTY_CWD".into()),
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
    let image = cwd.join("ridge.png");
    image::RgbImage::from_pixel(32, 16, image::Rgb([34, 78, 51]))
        .save(&image)
        .map_err(|e| e.to_string())?;
    let saved = SavedSession::empty(
        grove_core::identity::random_id()?,
        provider,
        "Visual smoke".into(),
        cwd.display().to_string(),
    );
    let c = codex::connect(saved, Vec::new());
    let result = (|| {
        wait(&c, false)?;
        c.handle.send(Action::Prompt("This is an isolated transcript rendering check. Do not use tools, write files or delegate. The checkout contains a local image ridge.png depicting a green swatch. Show it inline with alt text Green swatch using Grove’s standalone Markdown image syntax on its own line. Do not put it in a code block.".into()))?;
        let s = wait(&c, true)?;
        let (index, preview) = s
            .saved
            .items
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, i)| i["type"] == "agentMessage")
            .find_map(|(index, i)| Some((index, previews::parse(i["text"].as_str()?).pop()?)))
            .ok_or("No standalone Markdown image")?;
        let bytes = previews::load(&s.saved, index, &preview)?;
        if image::load_from_memory(&bytes)
            .map_err(|e| e.to_string())?
            .width()
            != 32
        {
            return Err("Unexpected size".into());
        }
        fs_err::remove_file(&image).map_err(|e| e.to_string())?;
        if previews::load(&s.saved, index, &preview)? != bytes {
            return Err("Snapshot changed".into());
        }
        println!("{provider:?}: native reply preview and retained snapshot passed");
        Ok(())
    })();
    let _ = c
        .handle
        .stop_completion(false)
        .recv_timeout(Duration::from_secs(10));
    result
}
