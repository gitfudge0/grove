//! Revision-bound status and scoped edits for the Changes pane.
use super::*;
use grove_core::{checkout_git as local, diff};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(crate) struct Snapshot {
    pub revision: String,
    pub files: Vec<diff::FileChange>,
    pub classifier: diff::ChangeClassifier,
    pub staged: Vec<String>,
    pub unstaged: Vec<String>,
    pub staged_lines: Option<usize>,
    pub ahead: usize,
    pub behind: usize,
    pub incoming: Vec<String>,
    pub outgoing: Vec<String>,
    pub upstream: Option<String>,
    pub head: String,
    pub tracked: bool,
    pub undo: Option<String>,
}

pub(super) fn snapshot(root: &Path) -> Result<Snapshot> {
    let cwd = root.to_str().context("Invalid checkout")?;
    let (_, revision, mut state) = capture_status(cwd)?;
    let mut files = diff::checked_changed_files(cwd).map_err(anyhow::Error::msg)?;
    // Git reports both a staged deletion and its untracked replacement.
    // Keep the first row, matching the path lookup in WorkingPatch.
    files.dedup_by(|a, b| a.path == b.path);
    // A staged edit can be cancelled by the working copy. A HEAD-only
    // diff then omits a path which the commit would still include.
    let rename_sources: std::collections::HashSet<_> = files
        .iter()
        .filter_map(|f| match &f.status {
            diff::Status::Renamed { from } => Some(from),
            _ => None,
        })
        .collect();
    state
        .staged_files
        .retain(|path| !rename_sources.contains(path));
    let shown: std::collections::HashSet<_> = files.iter().map(|f| &f.path).collect();
    let hidden = state
        .staged_files
        .iter()
        .filter(|p| !shown.contains(*p))
        .cloned()
        .collect::<Vec<_>>();
    files.extend(hidden.into_iter().map(|path| diff::FileChange {
        path,
        status: diff::Status::Modified,
        added: 0,
        removed: 0,
    }));
    let classifier = pages::relative(root, ".grove/change-categories.json")
        .ok()
        .filter(|p| p.is_file())
        .map_or_default(|p| diff::ChangeClassifier::load_file(&p));
    let changed = git_output(
        cwd,
        &[
            "ls-files",
            "-z",
            "--modified",
            "--deleted",
            "--others",
            "--exclude-standard",
        ],
    )?;
    let mut unstaged = std::str::from_utf8(&changed)?
        .split_terminator('\0')
        .map(str::to_owned)
        .collect::<Vec<_>>();
    unstaged.sort();
    unstaged.dedup();
    let staged_lines = if state.staged_files.is_empty() {
        Some(0)
    } else {
        let stats = git_output(
            cwd,
            &[
                "diff",
                "--cached",
                "--no-ext-diff",
                "--no-textconv",
                "--find-renames",
                "--numstat",
            ],
        )?;
        std::str::from_utf8(&stats)?
            .lines()
            .try_fold(0usize, |total, row| {
                let mut parts = row.splitn(3, '\t');
                total
                    .checked_add(parts.next()?.parse().ok()?)?
                    .checked_add(parts.next()?.parse().ok()?)
            })
    };
    let tracked =
        !state.staged_files.is_empty() || files.iter().any(|f| f.status != diff::Status::Untracked);
    let undo = if tracked {
        None
    } else {
        saved_edits(cwd, &state)
    };
    let subjects = |count: Option<usize>, range: &str| -> Result<Vec<String>> {
        if count.unwrap_or_default() == 0 {
            return Ok(Vec::new());
        }
        let log = git_output(
            cwd,
            &[
                "log",
                "--no-show-signature",
                "-n10",
                "--format=%h %s",
                range,
                "--",
            ],
        )?;
        Ok(String::from_utf8_lossy(&log)
            .lines()
            .map(|s| s.chars().take(256).collect())
            .collect())
    };
    let incoming = subjects(state.behind, "HEAD..@{upstream}")?;
    let outgoing = subjects(state.ahead, "@{upstream}..HEAD")?;
    ensure!(
        status(cwd)?.1 == revision,
        "Changes updated during refresh. Try again."
    );
    Ok(Snapshot {
        revision,
        files,
        classifier,
        staged: state.staged_files,
        unstaged,
        staged_lines,
        ahead: state.ahead.unwrap_or(0),
        behind: state.behind.unwrap_or(0),
        incoming,
        outgoing,
        upstream: state.upstream,
        head: state.head.unwrap_or_default(),
        tracked,
        undo,
    })
}

// Use a per-worktree ref. A linked checkout must never offer another
// worktree's Undo, and Grove must not pop the user's own stash.
fn backup_ref(state: &local::CheckoutGitState) -> String {
    format!(
        "refs/worktree/grove-discard-{:x}",
        Sha256::digest(state.branch.as_deref().unwrap_or_default().as_bytes())
    )
}

fn saved_edits(cwd: &str, state: &local::CheckoutGitState) -> Option<String> {
    let head = state.head.as_ref()?;
    let data = git_output(
        cwd,
        &["log", "-1", "--format=%H %P", &backup_ref(state), "--"],
    )
    .ok()?;
    let mut fields = std::str::from_utf8(&data).ok()?.split_whitespace();
    let oid = fields.next()?;
    (fields.next()? == head && fields.next().is_some()).then(|| oid.to_owned())
}

// A path removed from the index can already contain an untracked (or
// ignored) replacement. Neither saving nor undoing owns those new bytes.
fn require_absent(root: &Path, paths: &[u8]) -> Result<()> {
    for path in std::str::from_utf8(paths)?.split_terminator('\0') {
        ensure!(
            matches!(fs_err::symlink_metadata(root.join(path)), Err(e) if e.kind() == std::io::ErrorKind::NotFound),
            "An untracked path would be overwritten. Move it aside and refresh changes."
        );
    }
    Ok(())
}

pub(super) fn save_edits(root: &Path, state: &local::CheckoutGitState) -> Result<()> {
    let cwd = root.to_str().context("Invalid checkout")?;
    local::discard_tracked_paths(root, state).map_err(anyhow::Error::msg)?;
    require_absent(
        root,
        &git_output(
            cwd,
            &[
                "diff",
                "--cached",
                "--no-renames",
                "--diff-filter=D",
                "--name-only",
                "-z",
                "--",
            ],
        )?,
    )?;
    let id = git_output(cwd, &["stash", "create", "Grove tracked edits"])?;
    let oid = std::str::from_utf8(&id)?.trim();
    ensure!(
        matches!(oid.len(), 40 | 64) && oid.bytes().all(|b| b.is_ascii_hexdigit()),
        "Could not save changes. Refresh first."
    );
    git_output(cwd, &["update-ref", "--no-deref", &backup_ref(state), oid])?;
    ensure!(
        saved_edits(cwd, state).as_deref() == Some(oid),
        "Could not verify the saved changes"
    );
    // This checks both the worktree contents and index again before restoring HEAD.
    local::discard_tracked(root, state).map_err(anyhow::Error::msg)
}

pub(super) fn restore_edits(root: &Path, state: &local::CheckoutGitState, oid: &str) -> Result<()> {
    let cwd = root.to_str().context("Invalid checkout")?;
    ensure!(
        saved_edits(cwd, state).as_deref() == Some(oid),
        "Saved changes are no longer available for this checkout"
    );
    ensure!(
        state.staged_files.is_empty()
            && git_output(cwd, &["diff", "--no-ext-diff", "--name-only", "-z"])?.is_empty(),
        "Tracked files changed. Refresh before restoring edits."
    );
    require_absent(
        root,
        &git_output(
            cwd,
            &[
                "diff",
                "--no-renames",
                "--diff-filter=A",
                "--name-only",
                "-z",
                "HEAD",
                oid,
                "--",
            ],
        )?,
    )?;
    git_output(cwd, &["stash", "apply", "--index", oid])?;
    git_output(
        cwd,
        &["update-ref", "--no-deref", "-d", &backup_ref(state), oid],
    )
    .context("Edits restored, but the recovery reference could not be cleared.")?;
    Ok(())
}

pub(super) fn edit_files(
    cwd: &str,
    state: &local::CheckoutGitState,
    paths: &[String],
    staged: bool,
) -> Result<()> {
    let allowed = if staged {
        &state.staged_files
    } else {
        &state.changed_files
    };
    ensure!(
        !paths.is_empty() && paths.iter().all(|name| allowed.binary_search(name).is_ok()),
        "Changed files no longer match the selection"
    );
    // A rename is one row in the viewer, but its staged deletion and
    // addition are distinct index entries. Reset both in the same command.
    let mut selected = paths.to_vec();
    if staged {
        for file in diff::checked_changed_files(cwd).map_err(anyhow::Error::msg)? {
            if let diff::Status::Renamed { from } = file.status {
                if paths.contains(&file.path) && allowed.binary_search(&from).is_ok() {
                    selected.push(from);
                }
            }
        }
    }
    let mut args = if staged {
        vec!["--literal-pathspecs", "reset", "--quiet", "--"]
    } else {
        vec!["--literal-pathspecs", "add", "-A", "--"]
    };
    args.extend(selected.iter().map(String::as_str));
    git_output(cwd, &args)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scoped_edits_and_recovery_keep_index_worktree_and_untracked_separate() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().canonicalize()?;
        let cwd = root.to_str().unwrap();
        let git = |args: &[&str]| git_output(cwd, args);
        git(&["init", "-b", "main"])?;
        for (k, v) in [
            ("user.email", "qa@example.invalid"),
            ("user.name", "QA"),
            ("commit.gpgsign", "false"),
            ("core.hooksPath", "disabled"),
        ] {
            git(&["config", k, v])?;
        }
        let project: Project =
            serde_json::from_value(serde_json::json!({"name":"test","path":cwd}))?;
        let send = |revision: &str, op| {
            run(
                &project,
                &Target {
                    checkout: cwd.into(),
                    revision: revision.to_owned(),
                    ..Default::default()
                },
                op,
            )
        };
        let capture = || -> Result<Snapshot> {
            let Response::Repository(page, _, _) = send("", Repo::Browse(Browse::HomeStatus, 0))?
            else {
                bail!("Missing Home checkout status")
            };
            let page: CheckoutPage = serde_json::from_str(&page)?;
            Ok(serde_json::from_str(&page.text)?)
        };
        let path = root.join("1[2].txt");
        let other = root.join("12.txt");
        let loose = root.join("notes.txt");
        fs_err::write(&path, "base\n")?;
        fs_err::write(&other, "original\n")?;
        git(&["add", "."])?;
        git(&["commit", "-m", "base"])?;
        git(&["mv", "12.txt", "other.txt"])?;
        let rename = capture()?;
        assert_eq!(rename.staged, ["other.txt"]);
        send(
            &rename.revision,
            Repo::Edit(Edit::Files {
                paths: vec!["other.txt".into()],
                staged: true,
            }),
        )?;
        assert_eq!(git(&["diff", "--cached", "--name-only"])?, [] as [u8; 0]);
        fs_err::rename(root.join("other.txt"), &other)?;
        fs_err::write(&path, "indexed\n")?;
        fs_err::write(&other, "changed\n")?;
        fs_err::write(&loose, "private")?;

        let bulk = |staged| {
            Repo::Edit(Edit::Files {
                paths: vec!["1[2].txt".into()],
                staged,
            })
        };
        let edits = capture()?;
        assert_eq!(edits.files.len(), 3);
        assert!(edits.tracked && edits.staged.is_empty());
        assert!(send(
            &edits.revision,
            Repo::Edit(Edit::Files {
                paths: vec!["1[2].txt".into(), ".".into()],
                staged: false
            })
        )
        .is_err());
        assert_eq!(git(&["diff", "--cached", "--name-only"])?, [] as [u8; 0]);
        send(&edits.revision, bulk(false))?;
        let staged = capture()?;
        assert_eq!(staged.staged, ["1[2].txt"]);
        assert_eq!(staged.staged_lines, Some(2));
        send(&staged.revision, bulk(true))?;
        assert_eq!(git(&["diff", "--cached", "--name-only"])?, [] as [u8; 0]);
        send(&capture()?.revision, bulk(false))?;
        fs_err::write(&path, "base\n")?;
        let cancelled = capture()?;
        assert!(cancelled
            .files
            .iter()
            .any(|file| file.path == "1[2].txt" && file.added == 0 && file.removed == 0));
        let page = Browse::WorkingPatch("1[2].txt".into()).read(&root, 0)?;
        assert!(
            matches!(serde_json::from_str::<diff::Patch>(&page.text)?,diff::Patch::Text{hunks,..} if hunks.is_empty())
        );
        fs_err::write(&path, "working\n")?;
        assert!(send(&staged.revision, Repo::Edit(Edit::SaveEdits)).is_err());
        let mixed = capture()?;
        assert!(mixed.unstaged.contains(&"1[2].txt".to_string()));
        send(&mixed.revision, Repo::Edit(Edit::SaveEdits))?;
        assert_eq!(fs_err::read_to_string(&path)?, "base\n");
        assert_eq!(fs_err::read_to_string(&other)?, "original\n");
        assert_eq!(fs_err::read_to_string(&loose)?, "private");
        let saved = capture()?;
        assert!(!saved.tracked);
        let undo = Repo::Edit(Edit::RestoreEdits(saved.undo.clone().unwrap()));
        assert!(send(
            &saved.revision,
            Repo::Edit(Edit::RestoreEdits("HEAD".into()))
        )
        .is_err());
        fs_err::write(&other, "later\n")?;
        assert!(send(&saved.revision, undo.clone()).is_err());
        assert_eq!(fs_err::read_to_string(&other)?, "later\n");
        fs_err::write(&other, "original\n")?;
        send(&saved.revision, undo)?;
        assert_eq!(git(&["show", ":1[2].txt"])?, b"indexed\n");
        assert_eq!(fs_err::read_to_string(&path)?, "working\n");
        assert_eq!(fs_err::read_to_string(&other)?, "changed\n");
        assert_eq!(fs_err::read_to_string(&loose)?, "private");
        assert_eq!(git(&["stash", "list"])?, [] as [u8; 0]);
        assert_eq!(capture()?.revision, mixed.revision);
        git(&["rm", "--cached", "--", "12.txt"])?;
        let replacement = capture()?;
        assert_eq!(
            replacement
                .files
                .iter()
                .filter(|f| f.path == "12.txt")
                .count(),
            1
        );
        assert!(send(&replacement.revision, Repo::Edit(Edit::SaveEdits)).is_err());
        assert_eq!(fs_err::read_to_string(&other)?, "changed\n");
        Ok(())
    }
}
