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
    let command = if let Some(script) = script {
        script_command(script)
    } else {
        portable_pty::CommandBuilder::new(grove_core::env_path::login_shell())
    };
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

/// Reconstruct launch arguments from host policy. Clients can only name registered
/// checkouts, never supply a program, command-line flags or a bundle directory.
pub(super) fn launch_roots(
    rt: &mut Runtime,
    grant: &Grant,
    target: &Target,
    agent: grove_core::agent::Agent,
    roots: Vec<String>,
) -> Result<u64> {
    use grove_core::{agent::Agent, session_meta::ContextRoot};
    ensure!(
        grant.access == Access::Development
            && roots.first() == Some(&target.checkout)
            && roots.len() <= 64,
        "Invalid launch scope"
    );
    let mut seen = std::collections::BTreeSet::new();
    let mut context = Vec::new();
    for path in &roots {
        let project = rt
            .owner(grant.workspace, path)
            .filter(|p| !p.archived)
            .context("Worktree unavailable")?;
        let canonical = fs_err::canonicalize(path)?;
        ensure!(
            canonical.is_dir() && seen.insert(canonical),
            "Invalid or duplicate worktree"
        );
        context.push(ContextRoot {
            project: project.name.clone(),
            wt_path: path.clone(),
        });
    }
    ensure!(
        !grove_core::connections::credentials_busy(agent),
        "Provider credentials are being updated"
    );
    let process = match agent {
        Agent::Codex | Agent::Claude => {
            let name = if agent == Agent::Codex {
                "Codex"
            } else {
                "Claude"
            };
            let mut saved = fresh(name, &context[0].project, &target.checkout)?;
            saved.roots = context;
            let launch = args(&rt.store, &saved)?;
            let mut session = grove_runtime::Agent::dormant(saved);
            session.activate(launch);
            Process::Agent(Box::new(session))
        }
        Agent::Terminal | Agent::OpenCode => {
            agent
                .check_executable()
                .map_err(|e| anyhow::anyhow!(e.to_string()))?;
            let (program, argv) = agent.session_invocation(&agent.launch_args(
                rt.store.yolo_enabled,
                rt.store.chrome_enabled.unwrap_or(false),
            ));
            let mut command = portable_pty::CommandBuilder::new(program);
            command.args(argv);
            let term = grove_runtime::Terminal::launch(
                command,
                &target.checkout,
                agent,
                roots.into_iter().skip(1).collect(),
            )?;
            Process::Terminal(Box::new(term))
        }
    };
    Ok(rt.insert(target.checkout.clone(), process))
}

pub(super) fn script_command(script: &str) -> portable_pty::CommandBuilder {
    let shell = grove_core::env_path::login_shell();
    let mut cmd = portable_pty::CommandBuilder::new(&shell);
    let name = std::path::Path::new(&shell)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let flag = if matches!(name.as_str(), "powershell" | "pwsh") {
        "-Command"
    } else {
        "-lc"
    };
    cmd.args([flag, script]);
    cmd.env("TERM", "xterm-256color");
    cmd
}
