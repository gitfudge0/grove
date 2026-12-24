//! Preserve the exact filesystem identity reviewed in the desktop across IPC.
use fs_err as fs;
use grove_core::{git, storage};
use std::path::{Path, PathBuf};
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct ReviewedWorktree {
    pub(crate) path: String,
    pub(crate) canonical_path: PathBuf,
    branch: String,
    folder_identity: WorktreeFileIdentity,
    git_entry_identity: WorktreeFileIdentity,
    git_entry_modified: std::time::SystemTime,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct WorktreeFileIdentity {
    #[cfg(unix)]
    device: u64,
    #[cfg(unix)]
    inode: u64,
    created: Option<std::time::SystemTime>,
}

impl WorktreeFileIdentity {
    fn from_metadata(metadata: &std::fs::Metadata) -> Result<Self, String> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt as _;
        Ok(Self {
            #[cfg(unix)]
            device: metadata.dev(),
            #[cfg(unix)]
            inode: metadata.ino(),
            #[cfg(unix)]
            created: metadata.created().ok(),
            #[cfg(not(unix))]
            created: Some(metadata.created().map_err(|error| error.to_string())?),
        })
    }
}

impl ReviewedWorktree {
    pub(crate) fn from_checkout(worktree: &git::Worktree) -> Result<Self, String> {
        let canonical_path = Path::new(&worktree.path)
            .canonicalize()
            .map_err(|error| error.to_string())?;
        let folder = fs::metadata(&canonical_path).map_err(|error| error.to_string())?;
        let git_entry =
            fs::metadata(canonical_path.join(".git")).map_err(|error| error.to_string())?;
        Ok(Self {
            path: worktree.path.clone(),
            canonical_path,
            branch: worktree.branch.clone(),
            folder_identity: WorktreeFileIdentity::from_metadata(&folder)?,
            git_entry_identity: WorktreeFileIdentity::from_metadata(&git_entry)?,
            git_entry_modified: git_entry.modified().map_err(|error| error.to_string())?,
        })
    }

    pub(crate) fn path(&self) -> &str {
        &self.path
    }

    pub(crate) fn verify(&self, repository: &str) -> Result<(), String> {
        let current = git::list_worktrees_checked(repository)
            .map_err(|error| format!("Could not list worktrees: {error}"))?
            .into_iter()
            .find(|tree| {
                tree.path == self.path && removable_worktree(repository, &tree.path, tree.is_main)
            })
            .ok_or("The reviewed checkout is no longer listed as a linked worktree.")?;
        self.verify_checkout(&current)
    }

    pub(crate) fn verify_checkout(&self, checkout: &git::Worktree) -> Result<(), String> {
        if Self::from_checkout(checkout)? != *self {
            return Err("The worktree changed after review. Its folder was left on disk. Reopen the worktree to review it again.".into());
        }
        Ok(())
    }
}

pub(crate) fn path_within_worktree(
    path: &str,
    target: &str,
    canonical_target: Option<&Path>,
) -> bool {
    Path::new(path).starts_with(target)
        || canonical_target.is_some_and(|target| {
            Path::new(path)
                .canonicalize()
                .is_ok_and(|path| path.starts_with(target))
        })
}

pub(crate) fn registered_project_at_path<'a>(
    projects: &'a [storage::Project],
    target: &str,
    canonical_target: &Path,
) -> Option<&'a storage::Project> {
    projects
        .iter()
        .find(|project| path_within_worktree(&project.path, target, Some(canonical_target)))
}

pub(crate) fn removable_worktree(repository: &str, target: &str, is_main: bool) -> bool {
    !is_main
        && Path::new(repository) != Path::new(target)
        && match (
            Path::new(repository).canonicalize(),
            Path::new(target).canonicalize(),
        ) {
            (Ok(main), Ok(candidate)) => main != candidate,
            _ => true,
        }
}

/// Run only on the desktop background executor. The removal itself belongs to
/// the server. A lost response must never cause a retry of the destructive call.
#[cfg(not(grove_server))]
pub(crate) fn remove(
    project: &str,
    target: &str,
    reviewed: Option<ReviewedWorktree>,
    skip: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
) -> Result<(), String> {
    use super::local;
    if !local::enabled() {
        if let Some(identity) = reviewed {
            identity.verify(project)?;
        }
        return git::remove_worktree(project, target).map_err(|e| e.to_string());
    }
    let identity = if let Some(identity) = reviewed {
        identity
    } else {
        let trees = git::list_worktrees_checked(project).map_err(|e| e.to_string())?;
        let tree = trees
            .iter()
            .find(|w| w.path == target && removable_worktree(project, target, w.is_main))
            .ok_or("Linked worktree unavailable")?;
        ReviewedWorktree::from_checkout(tree)?
    };
    if identity.path != target {
        return Err("Worktree target changed".into());
    }
    let id = super::random();
    let encoded = serde_json::to_string(&identity).map_err(|e| e.to_string())?;
    let mode = if skip.is_some() {
        "teardown"
    } else {
        "project"
    };
    local::manage(vec![
        "tree-remove".into(),
        project.into(),
        encoded,
        mode.into(),
        id.clone(),
    ])?;
    loop {
        std::thread::sleep(std::time::Duration::from_millis(180));
        let command = if skip
            .as_ref()
            .is_some_and(|s| s.swap(false, std::sync::atomic::Ordering::AcqRel))
        {
            "tree-skip"
        } else {
            "tree-result"
        };
        match local::manage(vec![command.into(), id.clone()])?.as_str() {
            "running" => {}
            "done" => return Ok(()),
            _ => return Err("Worktree outcome unknown. Refresh before retrying.".into()),
        }
    }
}
