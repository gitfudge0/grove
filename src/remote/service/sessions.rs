use super::*;
use grove_core::storage::Store;

/// A client cannot choose the directory for a projectless session. Don't
/// expose a home that is itself an unavailable registered checkout.
pub(super) fn home(rt: &Runtime, workspace: u64) -> Option<String> {
    let dir = dirs::home_dir().filter(|p| p.is_absolute() && p.is_dir())?;
    let path = dir.to_str()?;
    let registered = rt.store.projects.iter().any(|p| p.path == path)
        || rt.trees.values().flatten().any(|tree| tree.path == path);
    if registered && rt.owner(workspace, path).is_none_or(|p| p.archived) {
        return None;
    }
    Some(path.to_owned())
}

pub(super) fn allows_home(op: &Op) -> bool {
    match op {
        Op::Session(SessionCommand::Changes(_) | SessionCommand::ChangeMenu { .. })
        | Op::Plan(_, artifacts::plan::Command::Change(_)) => false,
        Op::Launch(agent) => matches!(agent.as_str(), "Claude" | "Codex"),
        Op::Catalog { .. }
        | Op::Start { .. }
        | Op::Archive(_)
        | Op::History { .. }
        | Op::Artifacts(_)
        | Op::Session(_)
        | Op::Plan(..)
        | Op::Prompt(_)
        | Op::Continue(..)
        | Op::Configure { .. }
        | Op::RefreshModels
        | Op::SideQuestion(_)
        | Op::OlderSide(_)
        | Op::StopSideChat(_)
        | Op::Stop
        | Op::FinishSession
        | Op::Approve(..)
        | Op::Answer(..)
        | Op::ReplyQuestion(..)
        | Op::Respond(_)
        | Op::Queue(..) => true,
        _ => false,
    }
}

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
            && !closed::removed_checkout(&saved.key)
            && if t.project.is_empty() {
                saved.project.is_empty()
                    && saved.cwd == t.checkout
                    && saved.roots.is_empty()
                    && saved.projectless_workspace == Some(g.workspace)
            } else {
                archive::permitted(saved, t, |path| {
                    rt.owner(g.workspace, path).is_some_and(|p| !p.archived)
                })
            }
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

/// A scope is ordered with the starting checkout first. Resolve every
/// directory on the host, including aliases, before starting a provider.
pub(super) fn checked_roots(
    rt: &Runtime,
    grant: &Grant,
    target: &Target,
    roots: &[String],
) -> Result<Vec<grove_core::session_meta::ContextRoot>> {
    use grove_core::session_meta::ContextRoot;
    ensure!(
        grant.access == Access::Development
            && !target.project.is_empty()
            && roots.first() == Some(&target.checkout)
            && roots.len() <= 64,
        "Invalid launch scope"
    );
    let mut seen = std::collections::BTreeSet::new();
    let mut context = Vec::new();
    for path in roots {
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
    Ok(context)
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
    use grove_core::agent::Agent;
    let context = checked_roots(rt, grant, target, &roots)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projectless_sessions_retain_the_grant_and_never_inherit_directory_ownership() -> Result<()> {
        let mut rt = Runtime::new(Store::default());
        let cwd = home(&rt, 1).context("Missing home")?;
        for (provider, name) in [(Provider::Codex, "Codex"), (Provider::Claude, "Claude")] {
            let mut saved =
                SavedSession::empty("fixture".into(), provider, String::new(), cwd.clone());
            let local = rt.restore(saved.clone());
            assert!(!rt.visible(1, &rt.sessions[&local]));
            saved.projectless_workspace = Some(1);
            let id = rt.restore(serde_json::from_slice(&serde_json::to_vec(&saved)?)?);
            assert!(rt.visible(1, &rt.sessions[&id]));
            assert!(!rt.visible(2, &rt.sessions[&id]));
            assert!(allows_home(&Op::Launch(name.into())));
        }
        rt.check_registration_change(&rt.store)?;
        assert!(!allows_home(&Op::Launch("Terminal".into())));
        assert!(!allows_home(&Op::Suggest(String::new())));
        let id = serde_json::json!(1);
        for op in [
            Op::ReplyQuestion(1, 1, id.clone(), None),
            Op::Approve(1, id.clone(), false),
            Op::Answer(1, id, String::new()),
        ] {
            assert!(allows_home(&op));
            assert_eq!(op.access(), Access::Agents);
        }
        assert!(!allows_home(&Op::Repository(Repo::Worktrees)));
        Ok(())
    }
}
