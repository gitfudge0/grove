use super::*;
use grove_core::storage::Store;

pub(super) fn args(store: &Store, saved: &SavedSession) -> Result<Vec<String>> {
    let extras = saved
        .roots
        .iter()
        .filter(|root| root.wt_path != saved.cwd)
        .map(|r| r.wt_path.clone())
        .collect::<Vec<_>>();
    saved
        .provider
        .agent()
        .multi_root_launch_args_for_backend(
            true,
            store.yolo_enabled,
            store.chrome_enabled.unwrap_or(false),
            &extras,
        )
        .context("Unsupported project roots")
}

pub(super) fn fresh(agent: &str, project: &str, cwd: &str) -> Result<SavedSession> {
    let provider = match agent {
        "Codex" => Provider::Codex,
        "Claude" => Provider::Claude,
        _ => bail!("Unknown agent"),
    };
    provider
        .agent()
        .check_executable()
        .map_err(|e| anyhow::anyhow!(e.to_string()))?;
    let key = grove_core::visuals::digest(random().as_bytes());
    Ok(SavedSession::empty(
        key,
        provider,
        project.into(),
        cwd.into(),
    ))
}

pub(super) fn shell(rt: &mut Runtime, cwd: &str, script: Option<&str>) -> Result<u64> {
    let mut command = portable_pty::CommandBuilder::new(if cfg!(windows) {
        "cmd.exe".to_owned()
    } else {
        std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into())
    });
    if let Some(script) = script {
        command.args([if cfg!(windows) { "/C" } else { "-c" }, script]);
    }
    let term = grove_runtime::Terminal::spawn(command, cwd)?;
    Ok(rt.insert(cwd.into(), Process::Terminal(Box::new(term))))
}

pub(super) fn archive(
    rt: &mut Runtime,
    g: &Grant,
    t: &Target,
    request: archive::Request,
    operation: String,
) -> Result<Response> {
    let eligible = |saved: &SavedSession| {
        !rt.sessions
            .values()
            .any(|s| matches!(&s.process,Process::Agent(a) if a.state.saved.key==saved.key))
            && archive::permitted(saved, t, |path| {
                rt.owner(g.workspace, path).is_some_and(|p| !p.archived)
            })
    };
    match archive::load(request, g.workspace, t)? {
        archive::Loaded::Inventory(records, offset) => {
            let mut rows = records
                .iter()
                .filter(|s| eligible(s))
                .skip(offset)
                .take(archive::PAGE + 1)
                .map(|s| archive::Row {
                    token: archive::token(g.workspace, t, &s.key),
                    label: format!(
                        "{} · {}",
                        s.provider.label(),
                        s.title.as_ref().unwrap_or(&s.label)
                    ),
                })
                .collect::<Vec<_>>();
            let more = rows.len() > archive::PAGE;
            rows.truncate(archive::PAGE);
            Ok(Response::Archive(archive::Page { offset, rows, more }))
        }
        archive::Loaded::Reopen(saved) => {
            ensure!(eligible(&saved), "Session unavailable");
            provider::prepare_history_reopen(&saved).map_err(anyhow::Error::msg)?;
            let key = saved.key.clone();
            let id = rt.restore(*saved);
            provider::finish_history_reopen(&key).map_err(anyhow::Error::msg)?;
            Ok(Response::Started(t.generation.clone(), id, operation))
        }
    }
}
