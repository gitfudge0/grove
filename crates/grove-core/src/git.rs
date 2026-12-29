use fs_err as fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum GitError {
    #[error("refusing to remove the project root checkout")]
    RefusesProjectRoot,
    #[error("invalid worktree name: use letters, digits, spaces, '-', '_' or '.'")]
    InvalidWorktreeName,
    #[error(
        "invalid project name: must not be empty, start with '-', or contain '/', '\\' or '..'"
    )]
    InvalidProjectName,
    #[error("git {cmd} failed: {stderr}")]
    Command { cmd: String, stderr: String },
    #[error("no home dir")]
    NoHomeDir,
    #[error("create {path}: {source}")]
    CreateDir {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to copy: {0}")]
    Copy(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub type Result<T, E = GitError> = std::result::Result<T, E>;

#[derive(Clone, Debug)]
pub struct Worktree {
    pub path: String,
    pub branch: String,
    pub mtime: Option<SystemTime>,
    pub is_main: bool,
}

pub fn list_worktrees(project_path: &str) -> Vec<Worktree> {
    list_worktrees_checked(project_path).unwrap_or_else(|error| {
        tracing::warn!(%error, "worktree enumeration failed");
        vec![root_worktree(project_path)]
    })
}

/// Destructive callers must not mistake command failure for an empty worktree list.
pub fn list_worktrees_checked(project_path: &str) -> Result<Vec<Worktree>> {
    let out = Command::new("git")
        .args(["-C", project_path, "worktree", "list", "--porcelain"])
        .output()?;
    if !out.status.success() {
        return Err(GitError::Command {
            cmd: "worktree list --porcelain".into(),
            stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        });
    }
    Ok(parse_worktrees(
        project_path,
        &String::from_utf8_lossy(&out.stdout),
    ))
}

/// Enumerate identity only, without stat/read_dir/canonicalize per checkout.
/// Read-only callers may share a short TTL; operation guards pass ZERO.
pub fn list_worktree_paths(
    project_path: &str,
    max_age: std::time::Duration,
) -> Result<Vec<String>> {
    type Entry = (std::time::Instant, Vec<String>);
    static CACHE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, Entry>>> =
        std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some((_, paths)) = cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(project_path)
        .filter(|(at, _)| at.elapsed() < max_age)
    {
        return Ok(paths.clone());
    }
    let output = Command::new("git")
        .args(["-C", project_path, "worktree", "list", "--porcelain", "-z"])
        .output()?;
    if !output.status.success() {
        return Err(GitError::Command {
            cmd: "worktree list --porcelain -z".into(),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        });
    }
    let paths: Vec<_> = String::from_utf8_lossy(&output.stdout)
        .split('\0')
        .filter_map(|record| record.strip_prefix("worktree ").map(str::to_owned))
        .collect();
    let mut cache = cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if cache.len() >= 128 {
        cache.clear();
    }
    cache.insert(
        project_path.to_owned(),
        (std::time::Instant::now(), paths.clone()),
    );
    Ok(paths)
}

fn parse_worktrees(project_path: &str, stdout: &str) -> Vec<Worktree> {
    let mut result = vec![];
    let mut cur_path: Option<String> = None;
    let mut cur_branch: String = String::new();
    for line in stdout.lines() {
        if let Some(p) = line.strip_prefix("worktree ") {
            if let Some(path) = cur_path.take() {
                let mtime = worktree_mtime(&path);
                let is_main = result.is_empty();
                result.push(Worktree {
                    path,
                    branch: std::mem::take(&mut cur_branch),
                    mtime,
                    is_main,
                });
            }
            cur_path = Some(p.to_string());
            cur_branch = String::new();
        } else if let Some(b) = line.strip_prefix("branch ") {
            cur_branch = b.strip_prefix("refs/heads/").unwrap_or(b).to_string();
        } else if line == "detached" {
            cur_branch = "(detached)".to_string();
        }
    }
    if let Some(path) = cur_path {
        let mtime = worktree_mtime(&path);
        let is_main = result.is_empty();
        result.push(Worktree {
            path,
            branch: cur_branch,
            mtime,
            is_main,
        });
    }
    // git worktree list always emits the main checkout first; keep it pinned, sort only the rest by recency.
    if result.len() > 1 {
        result[1..].sort_by_key(|w| std::cmp::Reverse(w.mtime));
    }
    // Compare canonicalized paths — git resolves symlinks (e.g. macOS /tmp -> /private/tmp), a raw compare would duplicate the root.
    let canon = |p: &str| fs_err::canonicalize(p).unwrap_or_else(|_| p.into());
    let project_canon = canon(project_path);
    let has_root = result
        .iter()
        .any(|w| w.path == project_path || canon(&w.path) == project_canon);
    if !has_root {
        result.insert(0, root_worktree(project_path));
    }
    result
}

/// Runs [`list_worktrees`] for each path concurrently (one thread per path), preserving input order.
// Still runs on (and blocks) the calling thread; if this shows up as jank, the fix is moving scanning off the UI thread entirely.
pub fn list_worktrees_many(paths: &[String]) -> Vec<Vec<Worktree>> {
    if paths.len() <= 1 {
        return paths.iter().map(|p| list_worktrees(p)).collect();
    }
    let mut results: Vec<Option<Vec<Worktree>>> = (0..paths.len()).map(|_| None).collect();
    std::thread::scope(|scope| {
        let handles: Vec<_> = paths
            .iter()
            .map(|p| scope.spawn(move || list_worktrees(p)))
            .collect();
        for (slot, handle) in results.iter_mut().zip(handles) {
            // A panic here degrades to "no worktrees" rather than propagating across threads.
            *slot = handle.join().ok();
        }
    });
    results.into_iter().map(Option::unwrap_or_default).collect()
}

/// The implicit main worktree for a project root, git or not.
fn root_worktree(project_path: &str) -> Worktree {
    let branch = current_branch(project_path);
    Worktree {
        path: project_path.to_string(),
        branch: if branch.is_empty() {
            "—".into()
        } else {
            branch
        },
        mtime: worktree_mtime(project_path),
        is_main: true,
    }
}

/// Cheap (one stat), safe to call per render.
pub fn is_repo(path: &str) -> bool {
    Path::new(path).join(".git").exists()
}

/// Branch checked out at `wt_path`, or `(detached)` if HEAD is detached.
/// Single fast shell-out — safe to call at session spawn but not per render.
pub fn current_branch(wt_path: &str) -> String {
    tracing::debug!(
        args = "branch --show-current",
        cwd = %wt_path,
        "running git command"
    );
    let out = Command::new("git")
        .args(["-C", wt_path, "branch", "--show-current"])
        .output();
    match out {
        Ok(o) if o.status.success() => {
            let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if s.is_empty() {
                "(detached)".into()
            } else {
                s
            }
        }
        Ok(o) => {
            tracing::warn!(
                status = ?o.status,
                stderr = %String::from_utf8_lossy(&o.stderr),
                "git command failed"
            );
            String::new()
        }
        Err(_) => String::new(),
    }
}

fn worktree_mtime(path: &str) -> Option<SystemTime> {
    let p = std::path::Path::new(path);
    let mut best: Option<SystemTime> = fs::metadata(p).and_then(|m| m.modified()).ok();
    if let Ok(rd) = fs::read_dir(p) {
        for e in rd.flatten() {
            let name = e.file_name();
            if name == ".git" {
                continue;
            }
            if let Ok(m) = e.metadata().and_then(|m| m.modified()) {
                best = Some(best.map_or(m, |b| b.max(m)));
            }
        }
    }
    best
}

pub fn remove_worktree(project_path: &str, wt_path: &str) -> Result<()> {
    if Path::new(wt_path) == Path::new(project_path) {
        return Err(GitError::RefusesProjectRoot);
    }
    tracing::debug!(
        args = format!("worktree remove {wt_path} --force"),
        cwd = %project_path,
        "running git command"
    );
    let out = Command::new("git")
        .args(["-C", project_path, "worktree", "remove", wt_path, "--force"])
        .output()?;
    if !out.status.success() {
        tracing::warn!(
            status = ?out.status,
            stderr = %String::from_utf8_lossy(&out.stderr),
            "git command failed"
        );
        return Err(GitError::Command {
            cmd: "worktree remove".into(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        });
    }
    Ok(())
}

/// `--git-common-dir` (not `--git-dir`) yields the owning repo's real `.git`; correct even when the worktree lives far from the repo.
pub fn worktree_owner_repo(wt_path: &str) -> Option<PathBuf> {
    tracing::debug!(
        args = "rev-parse --path-format=absolute --git-common-dir",
        cwd = %wt_path,
        "running git command"
    );
    let out = Command::new("git")
        .args([
            "-C",
            wt_path,
            "rev-parse",
            "--path-format=absolute",
            "--git-common-dir",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        tracing::warn!(
            status = ?out.status,
            stderr = %String::from_utf8_lossy(&out.stderr),
            "git command failed"
        );
        return None;
    }
    let common = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if common.is_empty() {
        return None;
    }
    // `<repo>/.git` -> `<repo>`; a bare repo has no such parent.
    let parent = Path::new(&common).parent()?;
    if parent.as_os_str().is_empty() {
        return None;
    }
    Some(parent.to_path_buf())
}

pub fn worktrees_root() -> Result<PathBuf> {
    // Not `dirs::config_dir()`: on macOS that resolves to ~/Library/Application Support, but we want ~/.config on every platform.
    let home = dirs::home_dir().ok_or(GitError::NoHomeDir)?;
    Ok(home.join(".config").join("grove").join("worktrees"))
}

/// Restricts to 0700 — worktrees hold the user's source and copied `.env` files.
fn create_private_dir(dir: &Path) -> Result<()> {
    fs::create_dir_all(dir).map_err(|source| GitError::CreateDir {
        path: dir.display().to_string(),
        source,
    })?;
    crate::attention::restrict_dir(dir);
    Ok(())
}

pub fn valid_worktree_name(name: &str) -> bool {
    !name.is_empty()
        && name.trim() == name
        && name != "."
        && name != ".."
        && !name.starts_with('-')
        && !name.ends_with(".lock")
        && !name.contains("..")
        && !name.contains("@{")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ' '))
}

/// Looser than `valid_worktree_name` (not a git ref), but still must not escape its parent directory or read as a git flag.
pub fn valid_project_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && !name.starts_with('-')
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
}

/// `worktree_dir` is the project's pinned directory key, not its current display name — frozen at first rename so renaming a project can't orphan its worktree directories.
pub fn add_worktree(
    project_path: &str,
    worktree_dir: &str,
    name: &str,
    base: Option<&str>,
) -> Result<String> {
    // Directory names may contain spaces; Git branch names cannot.
    let branch = name.replace(' ', "-");
    add_worktree_impl(project_path, worktree_dir, name, &branch, base, false, None)
}

/// Create a new branch independently from the worktree directory name.
pub fn add_worktree_with_branch(
    project_path: &str,
    worktree_dir: &str,
    name: &str,
    branch: &str,
    base: Option<&str>,
) -> Result<String> {
    add_worktree_impl(project_path, worktree_dir, name, branch, base, true, None)
}

fn worktree_branch_error(message: String) -> GitError {
    GitError::Command {
        cmd: "worktree add".into(),
        stderr: message,
    }
}

fn add_worktree_impl(
    project_path: &str,
    worktree_dir: &str,
    name: &str,
    branch: &str,
    base: Option<&str>,
    require_new_branch: bool,
    root: Option<&Path>,
) -> Result<String> {
    if require_new_branch {
        let valid = !branch.starts_with('-')
            && Command::new("git")
                .args(["check-ref-format", "--branch", branch])
                .output()?
                .status
                .success();
        if !valid {
            return Err(worktree_branch_error("Enter a valid branch name.".into()));
        }
    }
    if !valid_worktree_name(name) {
        return Err(GitError::InvalidWorktreeName);
    }
    if !valid_project_name(worktree_dir) {
        return Err(GitError::InvalidProjectName);
    }
    if let Some(b) = base {
        if b.is_empty() || b.starts_with('-') {
            return Err(worktree_branch_error("Enter a valid base revision.".into()));
        }
        tracing::debug!(
            args = format!("rev-parse --verify --quiet {b}"),
            cwd = %project_path,
            "running git command"
        );
        let out = Command::new("git")
            .args(["-C", project_path, "rev-parse", "--verify", "--quiet", b])
            .output()?;
        if !out.status.success() {
            return Err(GitError::Command {
                cmd: "rev-parse --verify".into(),
                stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
            });
        }
    }
    let root = root.map_or_else(worktrees_root, |path| Ok(path.to_path_buf()))?;
    create_private_dir(&root)?;
    let parent = root.join(worktree_dir);
    create_private_dir(&parent)?;
    // Git records the resolved parent on Unix (e.g. /var -> /private/var).
    // Return the same identity that worktree list will report after creation.
    #[cfg(unix)]
    let parent = fs::canonicalize(parent)?;
    let dest = parent.join(name);
    let dest_str = dest.to_string_lossy().to_string();

    tracing::debug!(
        args = format!("show-ref --verify --quiet refs/heads/{branch}"),
        cwd = %project_path,
        "running git command"
    );
    let branch_exists_status = Command::new("git")
        .args([
            "-C",
            project_path,
            "show-ref",
            "--verify",
            "--quiet",
            &format!("refs/heads/{branch}"),
        ])
        .status();
    if let Ok(s) = &branch_exists_status {
        if !s.success() {
            tracing::debug!(status = ?s, "git show-ref: branch does not exist");
        }
    }
    let branch_exists = branch_exists_status.is_ok_and(|s| s.success());

    if require_new_branch && branch_exists {
        return Err(worktree_branch_error(format!(
            "Branch {branch} already exists."
        )));
    }
    if require_new_branch && dest.exists() {
        return Err(worktree_branch_error(format!(
            "Worktree path {} already exists.",
            dest.display()
        )));
    }
    let mut args = vec!["-C", project_path, "worktree", "add"];
    if !branch_exists {
        args.extend(["-b", branch]);
        args.push(&dest_str);
        if let Some(b) = base {
            args.push(b);
        }
    } else {
        args.push(&dest_str);
        args.push(branch);
    }
    tracing::debug!(args = ?args, cwd = %project_path, "running git command");
    let out = Command::new("git").args(&args).output()?;
    if !out.status.success() {
        tracing::warn!(
            status = ?out.status,
            stderr = %String::from_utf8_lossy(&out.stderr),
            "git command failed"
        );
        return Err(GitError::Command {
            cmd: "worktree add".into(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        });
    }
    crate::attention::restrict_dir(&dest);
    Ok(dest_str)
}

/// Copies files matching `.worktreeinclude` (gitignore syntax) into the new worktree, e.g. `.env`.
pub fn copy_worktree_includes(project_path: &str, wt_path: &str) -> Result<()> {
    let include = Path::new(project_path).join(".worktreeinclude");
    if !include.exists() {
        return Ok(());
    }
    tracing::debug!(
        args = "ls-files --others --ignored --exclude-from=.worktreeinclude -z",
        cwd = %project_path,
        "running git command"
    );
    let out = Command::new("git")
        .args([
            "-C",
            project_path,
            "ls-files",
            "--others",
            "--ignored",
            "--exclude-from=.worktreeinclude",
            "-z",
        ])
        .output()?;
    if !out.status.success() {
        tracing::warn!(
            status = ?out.status,
            stderr = %String::from_utf8_lossy(&out.stderr),
            "git command failed"
        );
        return Err(GitError::Command {
            cmd: "ls-files".into(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        });
    }
    let src_root = Path::new(project_path);
    let dst_root = Path::new(wt_path);
    let mut failed: Vec<String> = vec![];
    for rel in out.stdout.split(|&b| b == 0) {
        let Ok(rel) = std::str::from_utf8(rel) else {
            continue;
        };
        if rel.is_empty() {
            continue;
        }
        let dst = dst_root.join(rel);
        if let Some(parent) = dst.parent() {
            if let Err(e) = fs::create_dir_all(parent) {
                failed.push(format!("{rel}: {e}"));
                continue;
            }
        }
        if let Err(e) = fs::copy(src_root.join(rel), &dst) {
            failed.push(format!("{rel}: {e}"));
        }
    }
    if !failed.is_empty() {
        return Err(GitError::Copy(failed.join(", ")));
    }
    Ok(())
}

#[derive(Clone, Debug)]
pub struct BranchRef {
    pub name: String,
    pub is_remote: bool,
    pub is_head: bool,
    pub ahead: u32,
    pub behind: u32,
}

/// Parses `[ahead 2, behind 1]`-style `%(upstream:track)` output; absent or unparseable is `(0, 0)`.
fn parse_track(track: &str) -> (u32, u32) {
    let inner = track.trim().trim_start_matches('[').trim_end_matches(']');
    let mut ahead = 0;
    let mut behind = 0;
    for clause in inner.split(',') {
        let clause = clause.trim();
        if let Some(n) = clause.strip_prefix("ahead ") {
            ahead = n.trim().parse().unwrap_or(0);
        } else if let Some(n) = clause.strip_prefix("behind ") {
            behind = n.trim().parse().unwrap_or(0);
        }
    }
    (ahead, behind)
}

/// One `for-each-ref` call covering both local and remote-tracking branches.
pub fn list_branches(repo: &str) -> Result<Vec<BranchRef>> {
    tracing::debug!(
        args = "for-each-ref --format=... refs/heads refs/remotes",
        cwd = %repo,
        "running git command"
    );
    let out = Command::new("git")
        .args([
            "-C",
            repo,
            "for-each-ref",
            "--format=%(refname)%09%(refname:short)%09%(HEAD)%09%(upstream:track)",
            "refs/heads",
            "refs/remotes",
        ])
        .output();
    let Ok(out) = out else {
        return Err(GitError::Command {
            cmd: "for-each-ref".into(),
            stderr: String::new(),
        });
    };
    if !out.status.success() {
        tracing::warn!(
            status = ?out.status,
            stderr = %String::from_utf8_lossy(&out.stderr),
            "git command failed"
        );
        return Err(GitError::Command {
            cmd: "for-each-ref".into(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        });
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let mut result = vec![];
    for line in stdout.lines() {
        let mut fields = line.splitn(4, '\t');
        let (Some(refname), Some(short), Some(head), Some(track)) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let is_remote = refname.starts_with("refs/remotes/");
        if is_remote {
            if let Some(rest) = refname.strip_prefix("refs/remotes/") {
                if rest.rsplit('/').next() == Some("HEAD") {
                    continue;
                }
            }
        }
        let (ahead, behind) = parse_track(track);
        result.push(BranchRef {
            name: short.to_string(),
            is_remote,
            is_head: head == "*",
            ahead,
            behind,
        });
    }
    let (head, rest): (Vec<_>, Vec<_>) = result.into_iter().partition(|b| b.is_head);
    let (mut locals, mut remotes): (Vec<_>, Vec<_>) = rest.into_iter().partition(|b| !b.is_remote);
    locals.sort_by(|a, b| a.name.cmp(&b.name));
    remotes.sort_by(|a, b| a.name.cmp(&b.name));
    let mut sorted = head;
    sorted.extend(locals);
    sorted.extend(remotes);
    Ok(sorted)
}

/// Best-guess default base branch for creating a new worktree from, in priority order:
/// `origin/HEAD`, then `main`, then `master`, then the repo's current branch.
pub fn default_base(repo: &str) -> Option<String> {
    tracing::debug!(
        args = "symbolic-ref refs/remotes/origin/HEAD",
        cwd = %repo,
        "running git command"
    );
    if let Ok(out) = Command::new("git")
        .args(["-C", repo, "symbolic-ref", "refs/remotes/origin/HEAD"])
        .output()
    {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if let Some(idx) = s.rfind("origin/") {
                let short = &s[idx + "origin/".len()..];
                if !short.is_empty() {
                    return Some(short.to_string());
                }
            }
        }
    }
    for candidate in ["main", "master"] {
        tracing::debug!(
            args = format!("show-ref --verify --quiet refs/heads/{candidate}"),
            cwd = %repo,
            "running git command"
        );
        let ok = Command::new("git")
            .args([
                "-C",
                repo,
                "show-ref",
                "--verify",
                "--quiet",
                &format!("refs/heads/{candidate}"),
            ])
            .status()
            .is_ok_and(|s| s.success());
        if ok {
            return Some(candidate.to_string());
        }
    }
    let cur = current_branch(repo);
    if !cur.is_empty() && cur != "(detached)" {
        return Some(cur);
    }
    None
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn checked_worktree_enumeration_reports_failure_without_synthetic_root() {
        let directory = tempfile::tempdir().unwrap();
        let missing = directory.path().join("missing");
        assert!(matches!(
            list_worktrees_checked(missing.to_str().unwrap()),
            Err(GitError::Command { .. })
        ));
        assert!(list_worktrees_checked(directory.path().to_str().unwrap()).is_err());
        assert_eq!(list_worktrees(missing.to_str().unwrap()).len(), 1);
    }

    #[test]
    fn worktree_parser_preserves_main_branch_and_detached_identity() {
        let parsed = parse_worktrees("/fixture/main", "worktree /fixture/main\nbranch refs/heads/main\n\nworktree /fixture/second\ndetached\n");
        assert_eq!(parsed.len(), 2);
        assert!(parsed[0].is_main);
        assert_eq!(parsed[0].branch, "main");
        assert!(!parsed[1].is_main);
        assert_eq!(parsed[1].branch, "(detached)");
    }

    #[test]
    fn list_worktrees_many_short_circuits_on_len_le_1() {
        assert_eq!(list_worktrees_many(&[]).len(), 0);

        let one = vec!["/nonexistent/grove-test-path-a".to_string()];
        let result = list_worktrees_many(&one);
        assert_eq!(result.len(), 1);
        assert_eq!(result[0][0].path, one[0]);
    }

    #[test]
    fn valid_project_name_rejects_path_escapes_and_flags() {
        assert!(valid_project_name("grove"));
        assert!(valid_project_name("My Project.v2"));
        assert!(!valid_project_name(""));
        assert!(!valid_project_name("."));
        assert!(!valid_project_name(".."));
        assert!(!valid_project_name("a/b"));
        assert!(!valid_project_name("a\\b"));
        assert!(!valid_project_name("../etc"));
        assert!(!valid_project_name("--force"));
    }

    #[test]
    fn list_worktrees_many_preserves_order() {
        let paths: Vec<String> = (0..8)
            .map(|i| format!("/nonexistent/grove-test-path-{i}"))
            .collect();
        let results = list_worktrees_many(&paths);
        assert_eq!(results.len(), paths.len());
        for (path, worktrees) in paths.iter().zip(results.iter()) {
            assert_eq!(&worktrees[0].path, path);
        }
    }

    #[test]
    fn valid_names_accepted() {
        for name in &[
            "feature-x",
            "fix_1",
            "v1.2",
            "abc",
            "a-b_c.d",
            "123",
            "billing retry",
        ] {
            assert!(
                valid_worktree_name(name),
                "{name:?} should be accepted as a valid worktree name"
            );
        }
    }

    #[test]
    fn empty_name_rejected() {
        assert!(!valid_worktree_name(""));
    }

    #[test]
    fn dot_names_rejected() {
        assert!(!valid_worktree_name("."));
        assert!(!valid_worktree_name(".."));
    }

    #[test]
    fn leading_dash_rejected() {
        assert!(!valid_worktree_name("-bad"));
        assert!(!valid_worktree_name("--force"));
        assert!(!valid_worktree_name("-"));
    }

    #[test]
    fn lock_suffix_rejected() {
        assert!(!valid_worktree_name("HEAD.lock"));
        assert!(!valid_worktree_name("feature.lock"));
    }

    #[test]
    fn slash_in_name_rejected() {
        assert!(!valid_worktree_name("feat/scope"));
        assert!(!valid_worktree_name("a/b"));
    }

    #[test]
    fn double_dot_inside_rejected() {
        assert!(!valid_worktree_name("a..b"));
        assert!(!valid_worktree_name("..bad"));
    }

    #[test]
    fn at_brace_rejected() {
        assert!(!valid_worktree_name("ref@{0}"));
        assert!(!valid_worktree_name("a@{b}"));
    }

    #[test]
    fn shell_metacharacters_and_invalid_whitespace_rejected() {
        let bad = [
            "   ",
            " leading",
            "trailing ",
            "a\tb",
            "a\nb",
            "a\\b",
            "a;b",
            "a|b",
            "a&b",
            "a>b",
            "a<b",
            "a`b",
            "a$b",
            "a!b",
        ];
        for name in &bad {
            assert!(
                !valid_worktree_name(name),
                "{name:?} should be rejected (whitespace/metachar)"
            );
        }
    }

    #[test]
    fn remove_worktree_refuses_to_remove_project_root() {
        let path = "/nonexistent/path/that/does/not/exist";
        let result = remove_worktree(path, path);
        assert!(
            result.is_err(),
            "remove_worktree must refuse when wt_path == project_path"
        );
        let msg = format!("{}", result.unwrap_err());
        assert!(
            msg.contains("refusing"),
            "error message should mention refusing, got: {msg}"
        );
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WorktreeGitState {
    pub dirty: bool,
    pub ahead: u32,
    pub behind: u32,
    /// Only populated when `dirty`; a clean worktree skips the second git invocation.
    pub added: u32,
    pub removed: u32,
}

/// Share a status sample between tree chips and the checkout panel. Action
/// guards request a fresh sample (`max_age = ZERO`) instead of trusting a poll.
pub(crate) fn worktree_status(
    path: &std::path::Path,
    max_age: std::time::Duration,
) -> Result<String, String> {
    type Sample = std::sync::Arc<std::sync::Mutex<Option<(std::time::Instant, String)>>>;
    static CACHE: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<std::path::PathBuf, Sample>>,
    > = std::sync::OnceLock::new();
    let key = fs_err::canonicalize(path).map_err(|_| "Could not inspect checkout folder")?;
    let sample = {
        let mut cache = CACHE
            .get_or_init(Default::default)
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if cache.len() >= 128 && !cache.contains_key(&key) {
            cache.clear();
        }
        cache.entry(key).or_default().clone()
    };
    let mut sample = sample
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((at, value)) = sample.as_ref().filter(|(at, _)| at.elapsed() < max_age) {
        let _ = at;
        return Ok(value.clone());
    }
    let value = crate::checkout_git::git(
        path,
        &[
            "status",
            "--porcelain=v2",
            "--branch",
            "--no-renames",
            "--untracked-files=normal",
            "-z",
        ],
    )?;
    *sample = Some((std::time::Instant::now(), value.clone()));
    Ok(value)
}

pub fn worktree_git_state(path: &str) -> Option<WorktreeGitState> {
    worktree_git_state_with_age(path, std::time::Duration::ZERO)
}

pub fn worktree_git_state_for_poll(path: &str) -> Option<WorktreeGitState> {
    worktree_git_state_with_age(path, std::time::Duration::from_secs(5))
}

fn worktree_git_state_with_age(
    path: &str,
    max_age: std::time::Duration,
) -> Option<WorktreeGitState> {
    tracing::debug!(
        args = "status --porcelain=v2 -b",
        cwd = %path,
        "running git command"
    );
    let status = worktree_status(std::path::Path::new(path), max_age).ok()?;
    Some(parse_worktree_status(&status, || worktree_diff_stat(path)))
}

fn parse_worktree_status(status: &str, diff_stat: impl FnOnce() -> (u32, u32)) -> WorktreeGitState {
    let mut state = WorktreeGitState::default();
    let mut tracked_changes = false;
    for record in status.split('\0') {
        if let Some(counts) = record.strip_prefix("# branch.ab ") {
            for token in counts.split_whitespace() {
                if let Some(ahead) = token.strip_prefix('+') {
                    state.ahead = ahead.parse().unwrap_or(0);
                }
                if let Some(behind) = token.strip_prefix('-') {
                    state.behind = behind.parse().unwrap_or(0);
                }
            }
        } else if !record.starts_with('#') && !record.is_empty() {
            state.dirty = true;
            // Untracked entries do not contribute to git diff HEAD.
            tracked_changes |= !record.starts_with("? ");
        }
    }
    if tracked_changes {
        let (added, removed) = diff_stat();
        state.added = added;
        state.removed = removed;
    }
    state
}

#[test]
fn untracked_only_status_skips_diff_but_still_marks_dirty() {
    let state = parse_worktree_status("# branch.ab +2 -1\0? new file\0", || {
        panic!("unexpected diff")
    });
    assert!(state.dirty);
    assert_eq!(
        (state.ahead, state.behind, state.added, state.removed),
        (2, 1, 0, 0)
    );
    let mixed = parse_worktree_status("1 .M tracked\0? new file\0", || (4, 5));
    assert_eq!((mixed.added, mixed.removed), (4, 5));
}

/// Any failure yields `(0, 0)` rather than a stale or bogus number.
fn worktree_diff_stat(path: &str) -> (u32, u32) {
    tracing::debug!(
        args = "diff --shortstat HEAD",
        cwd = %path,
        "running git command"
    );
    let Ok(out) = Command::new("git")
        .args(["-C", path, "diff", "--shortstat", "HEAD"])
        .output()
    else {
        return (0, 0);
    };
    if !out.status.success() {
        tracing::warn!(
            status = ?out.status,
            stderr = %String::from_utf8_lossy(&out.stderr),
            "git command failed"
        );
        return (0, 0);
    }
    parse_shortstat(&String::from_utf8_lossy(&out.stdout))
}

/// Either clause may be absent; anything unrecognised contributes 0.
fn parse_shortstat(out: &str) -> (u32, u32) {
    let mut added = 0;
    let mut removed = 0;
    for clause in out.split(',') {
        let clause = clause.trim();
        let mut toks = clause.split_whitespace();
        let (Some(n), Some(word)) = (toks.next(), toks.next()) else {
            continue;
        };
        let Ok(n) = n.parse::<u32>() else { continue };
        if word.starts_with("insertion") {
            added = n;
        } else if word.starts_with("deletion") {
            removed = n;
        }
    }
    (added, removed)
}

/// `# branch.ab +N -M` supplies ahead/behind; any other non-`#` line means dirty.
#[cfg(test)]
fn parse_porcelain_v2(out: &str) -> WorktreeGitState {
    let mut state = WorktreeGitState::default();
    for line in out.lines() {
        if let Some(rest) = line.strip_prefix("# branch.ab ") {
            for tok in rest.split_whitespace() {
                if let Some(n) = tok.strip_prefix('+') {
                    state.ahead = n.parse().unwrap_or(0);
                } else if let Some(n) = tok.strip_prefix('-') {
                    state.behind = n.parse().unwrap_or(0);
                }
            }
        } else if !line.starts_with('#') && !line.is_empty() {
            state.dirty = true;
        }
    }
    state
}

/// e.g. `* ↑1 ↓2`, or `None` when clean and in sync.
pub fn git_state_suffix(state: &WorktreeGitState) -> Option<String> {
    let mut parts: Vec<String> = Vec::with_capacity(3);
    if state.dirty {
        parts.push("*".to_string());
    }
    if state.ahead > 0 {
        parts.push(format!("↑{}", state.ahead));
    }
    if state.behind > 0 {
        parts.push(format!("↓{}", state.behind));
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" "))
    }
}

#[cfg(test)]
mod git_state_tests {
    use super::*;

    #[test]
    fn clean_no_upstream() {
        let out = "# branch.oid abc123\n# branch.head main\n";
        let state = parse_porcelain_v2(out);
        assert_eq!(state, WorktreeGitState::default());
        assert_eq!(git_state_suffix(&state), None);
    }

    #[test]
    fn clean_with_upstream_in_sync() {
        let out = "# branch.oid abc123\n# branch.head main\n# branch.upstream origin/main\n# branch.ab +0 -0\n";
        let state = parse_porcelain_v2(out);
        assert!(!state.dirty);
        assert_eq!(state.ahead, 0);
        assert_eq!(state.behind, 0);
        assert_eq!(git_state_suffix(&state), None);
    }

    #[test]
    fn ahead_only() {
        let out = "# branch.ab +2 -0\n";
        let state = parse_porcelain_v2(out);
        assert_eq!(state.ahead, 2);
        assert_eq!(state.behind, 0);
        assert_eq!(git_state_suffix(&state).as_deref(), Some("↑2"));
    }

    #[test]
    fn behind_only() {
        let out = "# branch.ab +0 -3\n";
        let state = parse_porcelain_v2(out);
        assert_eq!(state.ahead, 0);
        assert_eq!(state.behind, 3);
        assert_eq!(git_state_suffix(&state).as_deref(), Some("↓3"));
    }

    #[test]
    fn ahead_and_behind() {
        let out = "# branch.ab +1 -2\n";
        let state = parse_porcelain_v2(out);
        assert_eq!(state.ahead, 1);
        assert_eq!(state.behind, 2);
        assert_eq!(git_state_suffix(&state).as_deref(), Some("↑1 ↓2"));
    }

    #[test]
    fn dirty_detection_tracked_change() {
        let out =
            "# branch.oid abc123\n1 .M N... 100644 100644 100644 abcd1234 abcd5678 src/main.rs\n";
        let state = parse_porcelain_v2(out);
        assert!(state.dirty);
        assert_eq!(git_state_suffix(&state).as_deref(), Some("*"));
    }

    #[test]
    fn dirty_detection_untracked() {
        let out = "# branch.oid abc123\n? new_file.txt\n";
        let state = parse_porcelain_v2(out);
        assert!(state.dirty);
        assert_eq!(git_state_suffix(&state).as_deref(), Some("*"));
    }

    #[test]
    fn dirty_and_ahead_combine() {
        let out =
            "# branch.ab +1 -0\n1 .M N... 100644 100644 100644 abcd1234 abcd5678 src/main.rs\n";
        let state = parse_porcelain_v2(out);
        assert!(state.dirty);
        assert_eq!(state.ahead, 1);
        assert_eq!(git_state_suffix(&state).as_deref(), Some("* ↑1"));
    }

    #[test]
    fn shortstat_both_clauses() {
        let out = " 3 files changed, 128 insertions(+), 9 deletions(-)\n";
        assert_eq!(parse_shortstat(out), (128, 9));
    }

    #[test]
    fn shortstat_insertions_only() {
        let out = " 1 file changed, 5 insertions(+)\n";
        assert_eq!(parse_shortstat(out), (5, 0));
    }

    #[test]
    fn shortstat_deletions_only() {
        let out = " 1 file changed, 7 deletions(-)\n";
        assert_eq!(parse_shortstat(out), (0, 7));
    }

    #[test]
    fn shortstat_singular_wording() {
        let out = " 1 file changed, 1 insertion(+), 1 deletion(-)\n";
        assert_eq!(parse_shortstat(out), (1, 1));
    }

    #[test]
    fn shortstat_empty() {
        assert_eq!(parse_shortstat(""), (0, 0));
        assert_eq!(parse_shortstat("\n"), (0, 0));
    }

    #[test]
    fn shortstat_garbage() {
        assert_eq!(parse_shortstat("fatal: not a git repository"), (0, 0));
        assert_eq!(parse_shortstat(",,,"), (0, 0));
        assert_eq!(parse_shortstat("many insertions(+)"), (0, 0));
        assert_eq!(parse_shortstat(" 99999999999999 insertions(+)"), (0, 0));
    }
}

pub fn init_if_needed(project_path: &str) -> Result<()> {
    let git_dir = std::path::Path::new(project_path).join(".git");
    if git_dir.exists() {
        return Ok(());
    }
    tracing::debug!(args = "init -q", cwd = %project_path, "running git command");
    let out = Command::new("git")
        .args(["-C", project_path, "init", "-q"])
        .output()?;
    if !out.status.success() {
        tracing::warn!(
            status = ?out.status,
            stderr = %String::from_utf8_lossy(&out.stderr),
            "git command failed"
        );
        return Err(GitError::Command {
            cmd: "init".into(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod branch_tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tempfile::TempDir;

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    // Exercise the production implementation with a root owned by the fixture's
    // TempDir, even when an assertion panics. Never mutate global environment.
    fn add_worktree(
        project: &str,
        directory: &str,
        name: &str,
        base: Option<&str>,
    ) -> Result<String> {
        add_worktree_impl(
            project,
            directory,
            name,
            &name.replace(' ', "-"),
            base,
            false,
            Some(&Path::new(project).join(".test-worktrees")),
        )
    }
    fn add_worktree_with_branch(
        project: &str,
        directory: &str,
        name: &str,
        branch: &str,
        base: Option<&str>,
    ) -> Result<String> {
        add_worktree_impl(
            project,
            directory,
            name,
            branch,
            base,
            true,
            Some(&Path::new(project).join(".test-worktrees")),
        )
    }

    fn unique_worktree_dir() -> String {
        format!(
            "grove-branch-test-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        )
    }

    /// Builds a hermetic git invocation: signing disabled, default branch pinned to `main`,
    /// and ambient global/system config blanked so the machine's real git setup (in
    /// particular commit/tag signing) never leaks into these fixtures.
    fn git_cmd(dir: &Path) -> Command {
        let mut cmd = Command::new("git");
        cmd.arg("-C")
            .arg(dir)
            .arg("-c")
            .arg("commit.gpgsign=false")
            .arg("-c")
            .arg("tag.gpgsign=false")
            .arg("-c")
            .arg("init.defaultBranch=main")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .env("GIT_TERMINAL_PROMPT", "0");
        cmd
    }

    fn run(dir: &Path, args: &[&str]) {
        let out = git_cmd(dir).args(args).output().expect("spawn git");
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn init_repo() -> TempDir {
        let dir = TempDir::new().expect("tempdir");
        run(dir.path(), &["init", "-q", "-b", "main"]);
        run(dir.path(), &["config", "user.name", "Grove Test"]);
        run(dir.path(), &["config", "user.email", "test@grove.invalid"]);
        run(dir.path(), &["commit", "--allow-empty", "-q", "-m", "init"]);
        dir
    }

    fn head_sha(dir: &Path) -> String {
        let out = git_cmd(dir)
            .args(["rev-parse", "HEAD"])
            .output()
            .expect("spawn git");
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn rev_parse(dir: &Path, rev: &str) -> String {
        let out = git_cmd(dir)
            .args(["rev-parse", rev])
            .output()
            .expect("spawn git");
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn cleanup(added_path: &str) {
        assert!(Path::new(added_path)
            .components()
            .any(|part| part.as_os_str() == ".test-worktrees"));
        fs::remove_dir_all(added_path).expect("remove test worktree");
        fs::remove_dir(Path::new(added_path).parent().expect("project directory"))
            .expect("remove empty project directory");
    }

    #[test]
    fn list_branches_reports_local_and_remote() {
        let repo = init_repo();
        run(repo.path(), &["branch", "feature-a"]);
        let sha = head_sha(repo.path());
        run(
            repo.path(),
            &["update-ref", "refs/remotes/origin/main", &sha],
        );
        run(
            repo.path(),
            &[
                "symbolic-ref",
                "refs/remotes/origin/HEAD",
                "refs/remotes/origin/main",
            ],
        );

        let repo_str = repo.path().to_string_lossy().to_string();
        let branches = list_branches(&repo_str).expect("list_branches");

        assert!(
            !branches
                .iter()
                .any(|b| b.is_remote && b.name.ends_with("/HEAD")),
            "origin/HEAD symref must be excluded: {branches:?}"
        );
        let heads: Vec<_> = branches.iter().filter(|b| b.is_head).collect();
        assert_eq!(heads.len(), 1, "exactly one branch should be HEAD");

        let names: Vec<&str> = branches.iter().map(|b| b.name.as_str()).collect();
        assert!(names.contains(&"feature-a"));
        assert!(branches
            .iter()
            .any(|b| b.is_remote && b.name == "origin/main"));
        assert!(branches
            .iter()
            .filter(|b| !b.is_remote)
            .any(|b| b.name == "feature-a"));
    }

    #[test]
    fn default_base_picks_main() {
        let repo = init_repo();
        run(repo.path(), &["branch", "-m", "main"]);
        let repo_str = repo.path().to_string_lossy().to_string();
        assert_eq!(default_base(&repo_str), Some("main".to_string()));
    }

    #[test]
    fn default_base_falls_back_to_current_branch() {
        let repo = init_repo();
        run(repo.path(), &["branch", "-m", "trunk"]);
        let repo_str = repo.path().to_string_lossy().to_string();
        assert_eq!(default_base(&repo_str), Some("trunk".to_string()));
    }

    #[test]
    fn add_worktree_with_base_branches_from_base() {
        let repo = init_repo();
        run(repo.path(), &["branch", "-m", "main"]);
        run(repo.path(), &["checkout", "-q", "-b", "other"]);
        run(
            repo.path(),
            &["commit", "-q", "--allow-empty", "-m", "other-tip"],
        );
        let other_tip = head_sha(repo.path());
        run(repo.path(), &["checkout", "-q", "main"]);
        let main_tip = head_sha(repo.path());
        assert_ne!(other_tip, main_tip);

        let repo_str = repo.path().to_string_lossy().to_string();
        let wt_dir = unique_worktree_dir();
        let path = add_worktree(&repo_str, &wt_dir, "new-branch", Some("other"))
            .expect("add_worktree with base");
        let wt_head = rev_parse(Path::new(&path), "HEAD");
        assert_eq!(wt_head, other_tip);
        assert_ne!(wt_head, main_tip);
        cleanup(&path);
    }

    #[test]
    fn add_worktree_without_base_uses_current_head() {
        let repo = init_repo();
        run(repo.path(), &["branch", "-m", "main"]);
        let main_tip = head_sha(repo.path());

        let repo_str = repo.path().to_string_lossy().to_string();
        let wt_dir = unique_worktree_dir();
        let path =
            add_worktree(&repo_str, &wt_dir, "new-branch-2", None).expect("add_worktree no base");
        let wt_head = rev_parse(Path::new(&path), "HEAD");
        assert_eq!(wt_head, main_tip);
        cleanup(&path);
    }

    #[test]
    fn add_worktree_existing_branch_ignores_base() {
        let repo = init_repo();
        run(repo.path(), &["branch", "-m", "main"]);
        run(repo.path(), &["checkout", "-q", "-b", "elsewhere"]);
        run(
            repo.path(),
            &["commit", "-q", "--allow-empty", "-m", "elsewhere-tip"],
        );
        run(repo.path(), &["checkout", "-q", "main"]);
        run(repo.path(), &["checkout", "-q", "-b", "existing-branch"]);
        run(repo.path(), &["commit", "-q", "--allow-empty", "-m", "x"]);
        let existing_tip = head_sha(repo.path());
        run(repo.path(), &["checkout", "-q", "main"]);

        let repo_str = repo.path().to_string_lossy().to_string();
        let wt_dir = unique_worktree_dir();
        let path = add_worktree(&repo_str, &wt_dir, "existing-branch", Some("elsewhere"))
            .expect("add_worktree existing branch");
        let wt_head = rev_parse(Path::new(&path), "HEAD");
        assert_eq!(wt_head, existing_tip);
        cleanup(&path);
    }

    #[test]
    fn named_worktree_uses_distinct_branch_and_base_and_rejects_conflicts() {
        let repo = init_repo();
        run(repo.path(), &["checkout", "-q", "-b", "base"]);
        run(
            repo.path(),
            &["commit", "-q", "--allow-empty", "-m", "base-tip"],
        );
        let base_tip = head_sha(repo.path());
        run(repo.path(), &["checkout", "-q", "main"]);
        let repo_str = repo.path().to_string_lossy().into_owned();
        let directory = unique_worktree_dir();
        let path = add_worktree_with_branch(
            &repo_str,
            &directory,
            "billing retry",
            "feat/billing",
            Some("base"),
        )
        .expect("create named worktree");
        assert!(path.ends_with("/billing retry"));
        assert_eq!(current_branch(&path), "feat/billing");
        assert_eq!(head_sha(Path::new(&path)), base_tip);
        let before = list_worktrees(&repo_str).len();
        assert!(add_worktree_with_branch(
            &repo_str,
            &directory,
            "other",
            "feat/billing",
            Some("main")
        )
        .is_err());
        assert!(add_worktree_with_branch(
            &repo_str,
            &directory,
            "billing retry",
            "feat/other",
            Some("main")
        )
        .is_err());
        assert_eq!(list_worktrees(&repo_str).len(), before);
        let absent = git_cmd(repo.path())
            .args(["show-ref", "--verify", "refs/heads/feat/other"])
            .output()
            .expect("query branch");
        assert!(!absent.status.success());
        remove_worktree(&repo_str, &path).expect("remove test worktree");
        let _ = fs::remove_dir(Path::new(&path).parent().expect("worktree parent"));
    }

    #[test]
    fn add_worktree_invalid_base_errors() {
        let repo = init_repo();
        let repo_str = repo.path().to_string_lossy().to_string();
        let wt_dir = unique_worktree_dir();
        let result = add_worktree(&repo_str, &wt_dir, "new-branch-3", Some("no-such-ref"));
        assert!(result.is_err(), "invalid base should error, not panic");
    }
}
