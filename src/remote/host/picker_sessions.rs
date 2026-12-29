//! Desktop-host counterpart of the managed server's session guard. Git runs
//! off the GPUI thread; reserve the checkout while awaiting process exits.
use super::*;
use crate::entities::session_registry::SessionId;
use crate::remote::{
    service::picker_sessions::{checked_path, entry},
    worktrees::path_within_worktree,
};
use grove_core::storage::Project;

#[derive(Default)]
pub(super) struct Affected {
    pub entries: Vec<(String, String)>,
    ids: Vec<SessionId>,
    keys: Vec<String>,
}

pub(super) fn affected(rt: &Runtime, workspace: u64, t: &Target, cx: &App) -> Result<Affected> {
    let store = &cx.global::<SettingsState>().store;
    ensure!(
        store
            .workspace_projects(workspace)
            .any(|(_, p)| !p.archived && p.path == t.project),
        "Project unavailable"
    );
    let canonical = checked_path(store, t)?;
    let touches = |path: &str| path_within_worktree(path, &t.checkout, Some(&canonical));
    ensure!(
        !rt.script_runs
            .iter()
            .any(|run| touches(&run.checkout_path) && !run.terminal.read(cx).has_exited()),
        "Stop running scripts before deleting this worktree."
    );
    let reg = rt.registry.read(cx);
    let mut result = Affected::default();
    for m in reg.all() {
        if !touches(&m.wt_path) && !m.context_roots.iter().any(|root| touches(&root.wt_path)) {
            continue;
        }
        ensure!(
            !m.project.is_empty()
                && m.wt_path == t.checkout
                && m.context_roots
                    .iter()
                    .all(|root| root.wt_path == t.checkout),
            "Close sessions spanning other checkouts before deleting this worktree."
        );
        let snapshot = reg.codex(m.id).map(|s| &*s.read(cx).state);
        if let Some(s) = snapshot {
            ensure!(
                s.saved.cwd == t.checkout
                    && !s.saved.project.is_empty()
                    && s.saved.roots.iter().all(|r| r.wt_path == t.checkout),
                "Session scope changed."
            );
            result.keys.push(s.saved.key.clone());
        }
        result.entries.push(entry(m.id.raw(), snapshot, &m.label));
        result.ids.push(m.id);
    }
    // Panel shells have their own registry and can be hidden in another tab.
    for shell in reg
        .worktree_shells()
        .filter(|shell| touches(&shell.wt_path))
    {
        ensure!(
            shell.wt_path == t.checkout,
            "Close nested terminal sessions before deleting this worktree."
        );
        result.ids.push(shell.id);
        result.entries.push(entry(
            shell.id.raw(),
            None,
            &format!("Terminal · {}", shell.label),
        ));
    }
    Ok(result)
}

pub(super) struct Removal {
    pub runtime: Entity<Runtime>,
    pub workspace: u64,
    pub connection: Connection,
    pub project: Project,
    pub target: Target,
    pub review: picker::Review,
    pub discard: bool,
}

impl Removal {
    pub async fn run(self, cx: &mut gpui::AsyncApp) -> Result<Response> {
        let Self {
            runtime,
            workspace,
            connection,
            project: p,
            target: t,
            review,
            discard,
        } = self;
        let (p, t, review) = cx
            .background_executor()
            .spawn(async move {
                picker::validate_remove(&p, &t, &review, discard)?;
                Ok::<_, anyhow::Error>((p, t, review))
            })
            .await?;
        let (registry, keys) = cx.update(|cx| -> Result<_> {
            ensure!(connection.active(), "Connection closed.");
            let affected = affected(runtime.read(cx), workspace, &t, cx)?;
            ensure!(
                affected.entries == review.sessions,
                "Sessions changed. Review deletion again."
            );
            let registry = runtime.read(cx).registry.clone();
            let projects = runtime.read(cx).projects.clone();
            projects.update(cx, |service, cx| {
                service.stop_picker_sessions(&affected.ids, cx);
            });
            Ok((registry, affected.keys))
        })?;
        crate::project_service::wait_for_session_cleanup(&registry, cx)
            .await
            .map_err(anyhow::Error::msg)?;
        cx.update(|cx| -> Result<()> {
            ensure!(
                affected(runtime.read(cx), workspace, &t, cx)?
                    .ids
                    .is_empty(),
                "Another session started. Worktree retained."
            );
            Ok(())
        })?;
        let (path, inventory) = cx
            .background_executor()
            .spawn(async move {
                for key in keys {
                    ensure!(
                        provider::load_history_session(&key)
                            .is_ok_and(|saved| saved.cwd == t.checkout),
                        "Could not verify session history. Worktree retained."
                    );
                }
                ensure!(connection.active(), "Connection closed. Worktree retained.");
                picker::remove(&p, &t, &review, discard)?;
                let inventory = grove_core::git::list_worktrees_checked(&p.path).ok();
                Ok::<_, anyhow::Error>((p.path, inventory))
            })
            .await?;
        if let Some(inventory) = inventory {
            runtime.update(cx, |rt, cx| apply_inventory(rt, &path, inventory, cx));
        }
        Ok(Response::PickerDone(path))
    }
}
