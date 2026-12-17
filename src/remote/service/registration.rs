//! Register an existing host checkout, never an arbitrary controller workspace.
use super::*;
use grove_core::storage::{self, Store};
use std::path::Path;

pub(super) fn workspace_identity(host: &Host, c: &Connection, g: &Grant) -> Result<String> {
    Ok(grove_core::visuals::digest(&serde_json::to_vec(&(
        &host.identity.public,
        &c.peer,
        g.workspace,
    ))?))
}

fn prepare(rt: &Runtime, grant: &Grant, path: &str, name: &str) -> Result<(Store, String)> {
    ensure!(grant.access == Access::Development, "Full access required");
    ensure!(
        rt.store
            .workspaces
            .rows
            .iter()
            .any(|w| w.id == grant.workspace),
        "Workspace removed"
    );
    ensure!(
        path.len() <= 4096 && Path::new(path).is_absolute() && !path.contains(char::is_control),
        "Enter an absolute checkout path on the host"
    );
    let root = fs_err::canonicalize(path)?
        .into_os_string()
        .into_string()
        .map_err(|_| anyhow::anyhow!("Invalid project path"))?;
    let name = if name.trim().is_empty() {
        Path::new(&root)
            .file_name()
            .and_then(|n| n.to_str())
            .context("Invalid project name")?
    } else {
        name.trim()
    };
    ensure!(
        name.len() <= 256 && !name.contains(char::is_control),
        "Invalid project name"
    );
    let rows = grove_core::git::list_worktree_paths(&root, std::time::Duration::ZERO)?;
    ensure!(
        rows.contains(&root) && Path::new(&root).join(".git").exists(),
        "Expected a Git checkout root"
    );
    // Registering a repository exposes its linked worktrees too. Reject overlap
    // even when the requested root is a linked checkout or a path alias.
    for project in &rt.store.projects {
        let registered = fs_err::canonicalize(&project.path)
            .unwrap_or_else(|_| Path::new(&project.path).to_owned());
        ensure!(
            !rows.iter().any(|r| Path::new(r) == registered),
            "Repository already registered"
        );
        ensure!(
            !project.name.eq_ignore_ascii_case(name),
            "Project name already in use"
        );
    }
    let mut store = rt.store.clone();
    store.projects.push(serde_json::from_value(
        serde_json::json!({"name":name,"path":root}),
    )?);
    store
        .project_workspaces
        .insert(root.clone(), grant.workspace);
    rt.check_registration_change(&store)?;
    Ok((store, root))
}

pub(super) fn register(
    rt: &mut Runtime,
    g: &Grant,
    c: &Connection,
    path: &str,
    name: &str,
) -> Result<Response> {
    let (store, root) = prepare(rt, g, path, name)?;
    ensure!(c.active(), "Disconnected");
    storage::save(&store)?;
    rt.store = store;
    rt.refresh();
    Ok(Response::Done(root))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registration_requires_full_access_and_stays_in_granted_workspace() -> Result<()> {
        let op = Op::RegisterProject {
            workspace: "shared".into(),
            path: "/repo".into(),
            name: "Repo".into(),
        };
        assert_eq!(op.access(), Access::Development);
        assert!(!op.passive());
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path().canonicalize()?;
        let path = dir.to_str().unwrap();
        let mut store = Store::default();
        store.workspaces.rows.push(storage::Workspace {
            id: 42,
            name: "Shared".into(),
            projects: 0,
        });
        let mut rt = Runtime::new(store);
        let mut grant = Grant {
            workspace: 42,
            access: Access::Development,
        };
        assert!(prepare(&rt, &grant, path, "Repo").is_err());
        assert!(std::process::Command::new("git")
            .args(["init", "-q", path])
            .status()?
            .success());
        let nested = dir.join("nested");
        fs_err::create_dir(&nested)?;
        assert!(prepare(&rt, &grant, nested.to_str().unwrap(), "Nested").is_err());
        for access in [Access::View, Access::Agents] {
            grant.access = access;
            assert!(prepare(&rt, &grant, path, "Repo").is_err());
        }
        grant.access = Access::Development;
        let (next, root) = prepare(&rt, &grant, path, "Repo")?;
        assert_eq!(next.project_workspace_id(&root), 42);
        assert!(rt.store.projects.is_empty());
        rt.store = next;
        assert!(prepare(&rt, &grant, path, "Other").is_err());
        grant.workspace = rt.store.workspaces.active;
        assert_ne!(grant.workspace, 42);
        assert!(prepare(&rt, &grant, path, "Other").is_err());
        Ok(())
    }
}
