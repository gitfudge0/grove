//! Filesystem snapshots using private Git indexes. HEAD and the user's index are never changed.
use serde::{Deserialize, Serialize};
use std::io::{Read as _, Seek as _};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

type RestoreReservations = Mutex<Vec<(u64, Vec<PathBuf>)>>;

static RESTORE_RESERVATIONS: OnceLock<RestoreReservations> = OnceLock::new();
static NEXT_RESERVATION: AtomicU64 = AtomicU64::new(1);
fn reservations() -> &'static RestoreReservations {
    RESTORE_RESERVATIONS.get_or_init(|| Mutex::new(Vec::new()))
}
fn overlap(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}
#[derive(Debug)]
struct RestoreReservationInner {
    id: u64,
    roots: Vec<PathBuf>,
}
impl Drop for RestoreReservationInner {
    fn drop(&mut self) {
        reservations()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .retain(|(id, _)| *id != self.id);
    }
}
/// Held by the view until dispatch and by the provider actor through recovery.
/// Clones share one reservation; the last owner releases its roots.
#[derive(Clone, Debug)]
pub struct RestoreReservation(Arc<RestoreReservationInner>);
impl RestoreReservation {
    pub fn roots(&self) -> Vec<PathBuf> {
        self.0.roots.clone()
    }
}
pub fn acquire_restore(roots: &[PathBuf]) -> Result<RestoreReservation, String> {
    if roots.is_empty() {
        return Err("No worktrees were selected for restoration.".into());
    }
    let mut canonical = roots
        .iter()
        .map(|path| path.canonicalize().map_err(|e| e.to_string()))
        .collect::<Result<Vec<_>, _>>()?;
    canonical.sort();
    canonical.dedup();
    let mut reservations = reservations()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if reservations
        .iter()
        .any(|(_, held)| held.iter().any(|a| canonical.iter().any(|b| overlap(a, b))))
    {
        return Err(
            "A workspace restoration is already in progress for an overlapping worktree.".into(),
        );
    }
    let id = NEXT_RESERVATION.fetch_add(1, Ordering::Relaxed);
    reservations.push((id, canonical.clone()));
    Ok(RestoreReservation(Arc::new(RestoreReservationInner {
        id,
        roots: canonical,
    })))
}
pub fn restore_blocked(roots: &[PathBuf]) -> bool {
    let canonical = roots
        .iter()
        .map(|path| path.canonicalize().unwrap_or_else(|_| path.clone()))
        .collect::<Vec<_>>();
    reservations()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .any(|(_, held)| held.iter().any(|a| canonical.iter().any(|b| overlap(a, b))))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Checkpoint {
    roots: Vec<Root>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Root {
    path: PathBuf,
    tree: String,
    git_dir: PathBuf,
}

const LINKED_ONLY: &str =
    "File restoration is available only in a linked worktree. You can rewind and keep the files.";

// Optional send-time snapshots must not hold provider dispatch indefinitely.
thread_local! {
    static SEND_DEADLINE: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) };
}

pub fn capture_for_send(paths: &[PathBuf]) -> Result<Checkpoint, String> {
    capture_for_send_with_budget(paths, std::time::Duration::from_millis(500))
}

fn capture_for_send_with_budget(
    paths: &[PathBuf],
    budget: std::time::Duration,
) -> Result<Checkpoint, String> {
    // Restore requires every root to be a linked worktree. Avoid starting
    // Git at all for a normal project root, including mixed-root sessions.
    // A subdirectory needs resolution first, so check its root again below.
    if paths.iter().any(|path| path.join(".git").is_dir()) {
        return Err(LINKED_ONLY.into());
    }
    struct Reset(Option<std::time::Instant>);
    impl Drop for Reset {
        fn drop(&mut self) {
            SEND_DEADLINE.with(|slot| slot.set(self.0));
        }
    }
    let _reset =
        Reset(SEND_DEADLINE.with(|slot| slot.replace(Some(std::time::Instant::now() + budget))));
    let roots = repository_roots(paths)?;
    if roots.iter().any(|root| !root.join(".git").is_file()) {
        return Err(LINKED_ONLY.into());
    }
    capture(&roots)
}

fn git(root: &Path, index: Option<&Path>, args: &[&str]) -> Result<Vec<u8>, String> {
    let mut command = Command::new("git");
    command
        .arg("-C")
        .arg(root)
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env("GIT_OPTIONAL_LOCKS", "0");
    if let Some(index) = index {
        command.env("GIT_INDEX_FILE", index);
    }
    let deadline = SEND_DEADLINE.with(std::cell::Cell::get);
    if deadline.is_some_and(|deadline| std::time::Instant::now() >= deadline) {
        return Err("Send-time checkpoint exceeded its time budget".into());
    }
    let output = if let Some(deadline) = deadline {
        // Files avoid pipe backpressure while polling and allow bounded cleanup.
        let stdout = tempfile::tempfile().map_err(|e| e.to_string())?;
        let stderr = tempfile::tempfile().map_err(|e| e.to_string())?;
        command.stdout(stdout.try_clone().map_err(|e| e.to_string())?);
        command.stderr(stderr.try_clone().map_err(|e| e.to_string())?);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut child = command.spawn().map_err(|e| e.to_string())?;
        let status = loop {
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                break status;
            }
            if std::time::Instant::now() >= deadline {
                #[cfg(unix)]
                // Kill Git's filters too; none may keep modifying the private index.
                unsafe {
                    libc::kill(-(child.id() as i32), libc::SIGKILL);
                }
                let _ = child.kill();
                let _ = child.wait();
                return Err("Send-time checkpoint exceeded its time budget".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        let read = |mut file: std::fs::File| -> Result<Vec<u8>, String> {
            file.rewind().map_err(|e| e.to_string())?;
            let mut bytes = Vec::new();
            file.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
            Ok(bytes)
        };
        std::process::Output {
            status,
            stdout: read(stdout)?,
            stderr: read(stderr)?,
        }
    } else {
        command.output().map_err(|e| e.to_string())?
    };
    if !output.status.success() {
        return Err(format!(
            "Git checkpoint in {} (git {}, {}): {}",
            root.display(),
            args.join(" "),
            output.status,
            if output.stderr.is_empty() {
                String::from_utf8_lossy(&output.stdout).trim().to_owned()
            } else {
                String::from_utf8_lossy(&output.stderr).trim().to_owned()
            }
        ));
    }
    Ok(output.stdout)
}

fn validate_root(path: &Path) -> Result<PathBuf, String> {
    let path = path.canonicalize().map_err(|e| e.to_string())?;
    let top = git(&path, None, &["rev-parse", "--show-toplevel"])?;
    let top = PathBuf::from(
        String::from_utf8(top)
            .map_err(|e| e.to_string())?
            .trim_end(),
    );
    if top.canonicalize().map_err(|e| e.to_string())? != path {
        return Err("Checkpoint roots must be Git worktree roots".into());
    }
    if git(&path, None, &["config", "--get", "core.sparseCheckout"]).is_ok_and(|v| v == b"true\n") {
        return Err("Checkpoints do not support sparse worktrees".into());
    }
    Ok(path)
}

fn snapshot(path: PathBuf) -> Result<Root, String> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let index = dir.path().join("index");
    // Seed from the actual index: tracked files remain tracked even when ignored.
    let real = git(
        &path,
        None,
        &["rev-parse", "--path-format=absolute", "--git-path", "index"],
    )?;
    let real = PathBuf::from(
        String::from_utf8(real)
            .map_err(|e| e.to_string())?
            .trim_end(),
    );
    if real.exists() {
        fs_err::copy(real, &index).map_err(|e| e.to_string())?;
        // The copied index is a membership seed, not a trustworthy stat cache.
        // Its fresh timestamp can otherwise hide same-size writes from Git.
        // Git disables racy-entry verification for a zero index timestamp, so
        // use the earliest nonzero timestamp instead of the epoch itself.
        fs_err::File::options()
            .write(true)
            .open(&index)
            .map_err(|e| e.to_string())?
            .set_times(
                std::fs::FileTimes::new()
                    .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1)),
            )
            .map_err(|e| e.to_string())?;
    } else {
        git(&path, Some(&index), &["read-tree", "--empty"])?;
    }
    let flags = git(&path, Some(&index), &["ls-files", "-v", "-z"])?;
    if flags.split(|b| *b == 0).any(|entry| {
        entry
            .first()
            .is_some_and(|flag| *flag == b'S' || flag.is_ascii_lowercase())
    }) {
        return Err("Checkpoints do not support skip-worktree or assume-unchanged files".into());
    }
    git(&path, Some(&index), &["add", "--all", "--", "."])?;
    let entries = git(&path, Some(&index), &["ls-files", "--stage", "-z"])?;
    if entries
        .split(|b| *b == 0)
        .any(|entry| entry.starts_with(b"160000 "))
    {
        return Err("Checkpoints do not support submodules or embedded repositories".into());
    }
    let tree = git(&path, Some(&index), &["write-tree"])?;
    let tree = String::from_utf8(tree)
        .map_err(|e| e.to_string())?
        .trim()
        .to_owned();
    // Keep the tree reachable across ordinary GC without changing any user ref.
    git(
        &path,
        None,
        &[
            "update-ref",
            &format!("refs/grove/checkpoints/{tree}"),
            &tree,
        ],
    )?;
    let git_dir = git(&path, None, &["rev-parse", "--absolute-git-dir"])?;
    let git_dir = PathBuf::from(
        String::from_utf8(git_dir)
            .map_err(|e| e.to_string())?
            .trim_end(),
    )
    .canonicalize()
    .map_err(|e| e.to_string())?;
    Ok(Root {
        path,
        tree,
        git_dir,
    })
}

/// Resolve working directories to distinct complete Git worktree roots.
pub fn repository_roots(paths: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let mut roots = Vec::new();
    for path in paths {
        let path = path.canonicalize().map_err(|e| e.to_string())?;
        let top = git(&path, None, &["rev-parse", "--show-toplevel"])?;
        let top = PathBuf::from(
            String::from_utf8(top)
                .map_err(|e| e.to_string())?
                .trim_end(),
        )
        .canonicalize()
        .map_err(|e| e.to_string())?;
        if roots.contains(&top) {
            continue;
        }
        if roots
            .iter()
            .any(|other| top.starts_with(other) || other.starts_with(&top))
        {
            return Err("Checkpoint worktrees must not overlap".into());
        }
        roots.push(top);
    }
    Ok(roots)
}

pub fn capture(roots: &[PathBuf]) -> Result<Checkpoint, String> {
    if roots.is_empty() {
        return Err("A checkpoint needs at least one worktree".into());
    }
    let paths = roots
        .iter()
        .map(|p| validate_root(p))
        .collect::<Result<Vec<_>, _>>()?;
    for (i, path) in paths.iter().enumerate() {
        if paths[..i]
            .iter()
            .any(|other| path.starts_with(other) || other.starts_with(path))
        {
            return Err("Checkpoint worktrees must not overlap".into());
        }
    }
    Ok(Checkpoint {
        roots: paths.into_iter().map(snapshot).collect::<Result<_, _>>()?,
    })
}

fn apply(target: &Root, current: &Root) -> Result<(), String> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let index = dir.path().join("index");
    git(&target.path, Some(&index), &["read-tree", &current.tree])?;
    git(&target.path, Some(&index), &["update-index", "--refresh"])?;
    let target_files = git(
        &target.path,
        None,
        &["ls-tree", "-r", "--name-only", "-z", &target.tree],
    )?;
    let ignored = git(
        &target.path,
        Some(&index),
        &[
            "ls-files",
            "--others",
            "--ignored",
            "--exclude-standard",
            "-z",
        ],
    )?;
    for file in target_files.split(|b| *b == 0).filter(|v| !v.is_empty()) {
        if ignored
            .split(|b| *b == 0)
            .filter(|v| !v.is_empty())
            .any(|other| {
                file == other
                    || file
                        .strip_prefix(other)
                        .is_some_and(|rest| rest.starts_with(b"/"))
                    || other
                        .strip_prefix(file)
                        .is_some_and(|rest| rest.starts_with(b"/"))
            })
        {
            return Err("An ignored file would be overwritten by the checkpoint".into());
        }
    }
    git(
        &target.path,
        Some(&index),
        &["read-tree", "-m", "-u", &current.tree, &target.tree],
    )?;
    Ok(())
}

impl Checkpoint {
    pub fn roots(&self) -> Vec<PathBuf> {
        self.roots.iter().map(|root| root.path.clone()).collect()
    }
    /// File rewind is restricted to isolated linked worktrees. The main checkout
    /// remains conversation-only, even when Git can snapshot it.
    pub fn validate_linked_worktrees(&self) -> Result<(), String> {
        for root in &self.roots {
            validate_root(&root.path)?;
            if !root.path.join(".git").is_file() {
                return Err(LINKED_ONLY.into());
            }
            let common = git(
                &root.path,
                None,
                &["rev-parse", "--path-format=absolute", "--git-common-dir"],
            )?;
            let common = PathBuf::from(
                String::from_utf8(common)
                    .map_err(|e| e.to_string())?
                    .trim_end(),
            );
            if common.canonicalize().map_err(|e| e.to_string())? == root.git_dir {
                return Err("File restoration is unavailable in the project checkout. You can rewind and keep the files.".into());
            }
        }
        Ok(())
    }

    /// Restore files, retaining HEAD, staging state, and ignored files. On failure,
    /// attempt to put every affected worktree back before returning the error.
    pub fn restore(&self) -> Result<(), String> {
        for root in &self.roots {
            if validate_root(&root.path)? != root.path {
                return Err("Checkpoint worktree path changed".into());
            }
            let git_dir = git(&root.path, None, &["rev-parse", "--absolute-git-dir"])?;
            let git_dir = PathBuf::from(
                String::from_utf8(git_dir)
                    .map_err(|e| e.to_string())?
                    .trim_end(),
            )
            .canonicalize()
            .map_err(|e| e.to_string())?;
            if git_dir != root.git_dir {
                return Err("Checkpoint repository changed".into());
            }
            if !matches!(root.tree.len(), 40 | 64)
                || !root.tree.bytes().all(|b| b.is_ascii_hexdigit())
            {
                return Err("Invalid checkpoint tree identifier".into());
            }
            let kind = git(&root.path, None, &["cat-file", "-t", &root.tree])?;
            if kind != b"tree\n" {
                return Err("Checkpoint object is not a tree".into());
            }
        }
        let paths = self
            .roots
            .iter()
            .map(|r| r.path.clone())
            .collect::<Vec<_>>();
        let backup = capture(&paths)?;
        for (i, (target, current)) in self.roots.iter().zip(&backup.roots).enumerate() {
            if let Err(error) = apply(target, current) {
                let mut errors = vec![error];
                for old in backup.roots[..=i].iter().rev() {
                    match snapshot(old.path.clone()).and_then(|now| apply(old, &now)) {
                        Ok(()) => {}
                        Err(e) => errors.push(format!("Rollback failed: {e}")),
                    }
                }
                return Err(errors.join("; "));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        git(dir.path(), None, &["init", "-q"]).unwrap();
        fs_err::write(dir.path().join("tracked"), "initial").unwrap();
        fs_err::write(dir.path().join(".gitignore"), "ignored\n").unwrap();
        git(dir.path(), None, &["add", "."]).unwrap();
        git(
            dir.path(),
            None,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "commit",
                "--no-gpg-sign",
                "-qm",
                "initial",
            ],
        )
        .unwrap();
        dir
    }
    fn linked_worktree() -> (tempfile::TempDir, PathBuf) {
        let project = repo();
        git(
            project.path(),
            None,
            &["worktree", "add", "--detach", "linked", "HEAD"],
        )
        .unwrap();
        let linked = project.path().join("linked");
        (project, linked)
    }

    #[test]
    fn send_skips_main_checkout_before_git_even_in_mixed_workspaces() {
        let (project, linked) = linked_worktree();
        let main = project.path().to_path_buf();
        for paths in [vec![main.clone()], vec![linked, main.clone()]] {
            // No time for even one Git subprocess.
            assert_eq!(
                capture_for_send_with_budget(&paths, std::time::Duration::ZERO).unwrap_err(),
                LINKED_ONLY
            );
        }
        let nested = main.join("src");
        fs_err::create_dir(&nested).unwrap();
        assert_eq!(
            capture_for_send_with_budget(&[nested], std::time::Duration::from_secs(5)).unwrap_err(),
            LINKED_ONLY
        );
        assert!(
            git(&main, None, &["for-each-ref", "refs/grove/checkpoints"])
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn send_checkpoint_preserves_worktrees_within_its_budget() {
        let (_project, directory) = linked_worktree();
        // This verifies capture correctness, not external Git process latency.
        // Keep the public 500ms dispatch budget and its slow-filter bound test.
        let checkpoint = capture_for_send_with_budget(
            std::slice::from_ref(&directory),
            std::time::Duration::from_secs(5),
        )
        .unwrap();
        assert_eq!(checkpoint.roots.len(), 1);
        checkpoint.validate_linked_worktrees().unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn send_checkpoint_bounds_slow_git_filters_and_resets_budget() {
        let (_project, directory) = linked_worktree();
        git(
            directory.as_path(),
            None,
            &["config", "filter.slow.clean", "sleep 5; cat"],
        )
        .unwrap();
        fs_err::write(directory.join(".gitattributes"), "tracked filter=slow\n").unwrap();
        fs_err::write(directory.join("tracked"), "changed").unwrap();
        let started = std::time::Instant::now();
        assert!(capture_for_send(std::slice::from_ref(&directory))
            .unwrap_err()
            .contains("exceeded its time budget"));
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
        assert!(SEND_DEADLINE.with(std::cell::Cell::get).is_none());
        // No partial checkpoint escaped; a subsequent ordinary snapshot works.
        git(
            directory.as_path(),
            None,
            &["config", "filter.slow.clean", "cat"],
        )
        .unwrap();
        assert!(capture(std::slice::from_ref(&directory)).is_ok());
        assert_eq!(
            fs_err::read_to_string(directory.join("tracked")).unwrap(),
            "changed"
        );
    }

    #[test]
    fn restore_reservation_blocks_overlaps_until_the_last_owner_releases() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("worktree");
        let nested = root.join("nested");
        let other = directory.path().join("other");
        fs_err::create_dir_all(&nested).unwrap();
        fs_err::create_dir(&other).unwrap();
        let guard = acquire_restore(std::slice::from_ref(&root)).unwrap();
        let clone = guard.clone();
        assert!(restore_blocked(std::slice::from_ref(&nested)));
        assert!(restore_blocked(&[directory.path().to_owned()]));
        assert!(!restore_blocked(std::slice::from_ref(&other)));
        assert!(acquire_restore(std::slice::from_ref(&nested)).is_err());
        assert!(acquire_restore(&[directory.path().to_owned()]).is_err());
        drop(guard);
        assert!(restore_blocked(std::slice::from_ref(&root)));
        drop(clone);
        assert!(!restore_blocked(std::slice::from_ref(&root)));
        assert!(acquire_restore(std::slice::from_ref(&nested)).is_ok());
    }
    #[test]
    fn snapshot_reads_same_size_changes_even_when_git_trusts_the_index_stat_cache() {
        let dir = repo();
        let root = dir.path();
        git(root, None, &["config", "core.trustctime", "false"]).unwrap();
        git(root, None, &["config", "core.checkStat", "minimal"]).unwrap();
        // Same-size writes inside one timestamp interval can match copied index
        // metadata even though their bytes differ. A workspace snapshot must
        // capture bytes rather than use that cache as its source of truth.
        let modified = std::time::UNIX_EPOCH + std::time::Duration::from_hours(1);
        fs_err::File::options()
            .write(true)
            .open(root.join("tracked"))
            .unwrap()
            .set_times(std::fs::FileTimes::new().set_modified(modified))
            .unwrap();
        git(root, None, &["update-index", "--refresh"]).unwrap();
        fs_err::write(root.join("tracked"), "changed").unwrap();
        fs_err::File::options()
            .write(true)
            .open(root.join("tracked"))
            .unwrap()
            .set_times(std::fs::FileTimes::new().set_modified(modified))
            .unwrap();
        let snapshot = capture(&[root.to_owned()]).unwrap();
        let blob = format!("{}:tracked", snapshot.roots[0].tree);
        assert_eq!(git(root, None, &["show", &blob]).unwrap(), b"changed");
    }
    #[test]
    fn restores_files_and_preserves_git_and_ignored_state() {
        let dir = repo();
        let root = dir.path();
        fs_err::write(root.join("untracked"), "saved").unwrap();
        fs_err::write(root.join("tracked"), "saved tracked").unwrap();
        let saved = capture(&[root.to_owned()]).unwrap();
        let saved: Checkpoint =
            serde_json::from_str(&serde_json::to_string(&saved).unwrap()).unwrap();
        let index = fs_err::read(root.join(".git/index")).unwrap();
        let head = git(root, None, &["rev-parse", "HEAD"]).unwrap();
        fs_err::remove_file(root.join("untracked")).unwrap();
        fs_err::write(root.join("tracked"), "changed").unwrap();
        fs_err::write(root.join("extra"), "remove me").unwrap();
        fs_err::write(root.join("ignored"), "keep me").unwrap();
        saved.restore().unwrap();
        assert_eq!(
            fs_err::read_to_string(root.join("tracked")).unwrap(),
            "saved tracked"
        );
        assert_eq!(
            fs_err::read_to_string(root.join("untracked")).unwrap(),
            "saved"
        );
        assert!(!root.join("extra").exists());
        assert_eq!(
            fs_err::read_to_string(root.join("ignored")).unwrap(),
            "keep me"
        );
        assert_eq!(fs_err::read(root.join(".git/index")).unwrap(), index);
        assert_eq!(git(root, None, &["rev-parse", "HEAD"]).unwrap(), head);
    }
    #[test]
    fn refuses_ignored_collisions_without_changing_files() {
        let dir = repo();
        let root = dir.path();
        fs_err::write(root.join("future"), "old").unwrap();
        let saved = capture(&[root.to_owned()]).unwrap();
        fs_err::write(root.join(".gitignore"), "ignored\nfuture\n").unwrap();
        fs_err::write(root.join("future"), "precious ignored").unwrap();
        fs_err::write(root.join("tracked"), "current").unwrap();
        assert!(saved.restore().is_err());
        assert_eq!(
            fs_err::read_to_string(root.join("future")).unwrap(),
            "precious ignored"
        );
        assert_eq!(
            fs_err::read_to_string(root.join("tracked")).unwrap(),
            "current"
        );
    }
    #[test]
    fn rolls_back_earlier_root_when_later_root_refuses_restore() {
        let first = repo();
        let second = repo();
        fs_err::write(second.path().join("future"), "old").unwrap();
        let saved = capture(&[first.path().to_owned(), second.path().to_owned()]).unwrap();
        fs_err::write(first.path().join("tracked"), "current first").unwrap();
        fs_err::write(second.path().join(".gitignore"), "future\n").unwrap();
        fs_err::write(second.path().join("future"), "precious ignored").unwrap();
        assert!(saved.restore().is_err());
        assert_eq!(
            fs_err::read_to_string(first.path().join("tracked")).unwrap(),
            "current first"
        );
        assert_eq!(
            fs_err::read_to_string(second.path().join("future")).unwrap(),
            "precious ignored"
        );
    }
    #[cfg(unix)]
    #[test]
    fn restores_symlinks_and_deleted_tracked_files() {
        let dir = repo();
        let root = dir.path();
        std::os::unix::fs::symlink("tracked", root.join("link")).unwrap();
        let saved = capture(&[root.to_owned()]).unwrap();
        fs_err::remove_file(root.join("tracked")).unwrap();
        fs_err::remove_file(root.join("link")).unwrap();
        fs_err::write(root.join("link"), "regular").unwrap();
        saved.restore().unwrap();
        assert_eq!(
            fs_err::read_link(root.join("link")).unwrap(),
            PathBuf::from("tracked")
        );
        assert_eq!(
            fs_err::read_to_string(root.join("tracked")).unwrap(),
            "initial"
        );
    }
    #[cfg(unix)]
    #[test]
    fn restoring_directory_over_symlink_does_not_follow_it() {
        let dir = repo();
        let outside = tempfile::tempdir().unwrap();
        fs_err::create_dir(dir.path().join("folder")).unwrap();
        fs_err::write(dir.path().join("folder/file"), "saved").unwrap();
        fs_err::write(outside.path().join("file"), "outside").unwrap();
        let saved = capture(&[dir.path().to_owned()]).unwrap();
        fs_err::remove_dir_all(dir.path().join("folder")).unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("folder")).unwrap();
        saved.restore().unwrap();
        assert_eq!(
            fs_err::read_to_string(dir.path().join("folder/file")).unwrap(),
            "saved"
        );
        assert_eq!(
            fs_err::read_to_string(outside.path().join("file")).unwrap(),
            "outside"
        );
    }
    #[test]
    fn checkpoint_survives_git_gc() {
        let dir = repo();
        fs_err::write(dir.path().join("untracked"), "durable").unwrap();
        let saved = capture(&[dir.path().to_owned()]).unwrap();
        fs_err::remove_file(dir.path().join("untracked")).unwrap();
        git(dir.path(), None, &["gc", "--prune=now"]).unwrap();
        saved.restore().unwrap();
        assert_eq!(
            fs_err::read_to_string(dir.path().join("untracked")).unwrap(),
            "durable"
        );
    }
    #[test]
    fn rejects_unsafe_roots() {
        let dir = repo();
        assert!(capture(&[dir.path().to_owned(), dir.path().to_owned()]).is_err());
        fs_err::create_dir(dir.path().join("child")).unwrap();
        assert!(capture(&[dir.path().join("child")]).is_err());
        assert!(capture(&[tempfile::tempdir().unwrap().path().to_owned()]).is_err());
    }
}
