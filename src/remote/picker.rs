//! Git facts for the composer picker. The controller sends choices back by value;
//! the host rechecks them against the registered project before any mutation.
use super::{
    checkout::{git_output, status},
    worktrees::{removable_worktree, ReviewedWorktree},
    Target,
};
use anyhow::{ensure, Context as _, Result};
use grove_core::{git, storage::Project};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{io::Read as _, path::Path};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Base {
    pub(crate) name: String,
    pub(crate) sha: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Review {
    pub(crate) branch: String,
    pub(crate) revision: String,
    /// Total paths, including both untracked and ignored files.
    pub(crate) changed: usize,
    pub(crate) untracked: usize,
    pub(crate) ignored: usize,
    pub(crate) bases: Vec<Base>,
    pub(crate) sessions: Vec<(String, String)>,
}

fn checkout(p: &Project, t: &Target) -> Result<git::Worktree> {
    ensure!(t.project == p.path, "Project changed. Reopen the picker.");
    let mut trees = git::list_worktrees_checked(&p.path)
        .map_err(|_| anyhow::anyhow!("Unable to list worktrees"))?;
    let index = trees
        .iter()
        .position(|tree| tree.path == t.checkout)
        .context("Worktree unavailable. Refresh the project.")?;
    Ok(trees.swap_remove(index))
}

fn head(tree: &git::Worktree) -> Result<Base> {
    let output = git_output(&tree.path, &["rev-parse", "--verify", "HEAD^{commit}"])
        .map_err(|_| anyhow::anyhow!("A worktree needs a first commit."))?;
    Ok(Base {
        name: tree.branch.clone(),
        sha: std::str::from_utf8(&output)?.trim().to_owned(),
    })
}

pub(crate) fn bases(p: &Project, t: &Target) -> Result<Vec<Base>> {
    let tree = checkout(p, t)?;
    let mut choices = vec![head(&tree)?];
    // Keep the response bounded even on hosts with very large ref catalogs.
    let refs = git_output(&tree.path, &[
        "for-each-ref", "--count=3000",
        "--format=%(refname:short)%00%(objecttype)%00%(objectname)%00%(*objecttype)%00%(*objectname)",
        "refs/heads", "refs/remotes", "refs/tags",
    ])?;
    for line in refs.split(|b| *b == b'\n') {
        let Ok(line) = std::str::from_utf8(line) else {
            continue;
        };
        let mut fields = line.split('\0');
        let Some(name) = fields.next().filter(|s| !s.is_empty() && s.len() <= 256) else {
            continue;
        };
        let ((Some("commit"), Some(sha), _, _) | (_, _, Some("commit"), Some(sha))) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let base = Base {
            name: name.to_owned(),
            sha: sha.to_owned(),
        };
        if choices[0] != base {
            choices.push(base);
        }
    }
    let log = git_output(&tree.path, &["rev-list", "--max-count=128", "HEAD"])?;
    for sha in std::str::from_utf8(&log)?.lines().skip(1) {
        choices.push(Base {
            name: format!("Commit {sha:.7}"),
            sha: sha.to_owned(),
        });
    }
    Ok(choices)
}

pub(crate) fn create(p: &Project, t: &Target, name: &str, base: &Base) -> Result<String> {
    ensure!(
        git::valid_worktree_name(name),
        "Enter a valid worktree name."
    );
    ensure!(
        bases(p, t)?.contains(base),
        "Base changed. Choose the base again."
    );
    // Pin the verified object ID, never a client-supplied rev expression. The
    // strict helper must reject a reused branch, even if no checkout owns it.
    git::add_worktree_with_branch(
        &p.path,
        p.worktree_dir(),
        name,
        &name.replace(' ', "-"),
        Some(&base.sha),
    )
    .map_err(|_| {
        anyhow::anyhow!("Could not create worktree. Check the name and existing branches.")
    })
}

// Commit preparation intentionally skips ignored files. A deletion review has
// a wider scope: include them in both the count and the stale-review guard.
fn removal_snapshot(path: &str, hash: &mut Sha256) -> Result<(usize, usize, usize)> {
    let output = git_output(
        path,
        &[
            "status",
            "--porcelain=v1",
            "--no-renames",
            "-z",
            "--ignored",
            "--untracked-files=all",
            "--ignore-submodules=none",
        ],
    )?;
    let (mut count, mut untracked, mut ignored) = (0, 0, 0);
    let mut remaining = 512 * 1024 * 1024_u64;
    hash.update(&output);
    for entry in output.split(|b| *b == 0).filter(|entry| !entry.is_empty()) {
        count += 1;
        ensure!(
            count <= 20_000,
            "Too many changes to verify. Clean the worktree first."
        );
        let name = std::str::from_utf8(entry.get(3..).context("Invalid Git status")?)?;
        ensure!(
            !name.ends_with('/'),
            "Move nested repositories out before deleting."
        );
        if entry.starts_with(b"?? ") {
            untracked += 1;
        }
        if !entry.starts_with(b"!! ") {
            continue;
        }
        ignored += 1;
        let file = Path::new(path).join(name);
        let meta = std::fs::symlink_metadata(&file)?;
        hash.update([u8::from(meta.is_symlink())]);
        if meta.is_symlink() {
            hash.update(Sha256::digest(
                std::fs::read_link(file)?.as_os_str().as_encoded_bytes(),
            ));
        } else {
            ensure!(
                meta.is_file(),
                "Only regular files and links can be reviewed."
            );
            ensure!(
                meta.len() <= remaining,
                "Too much ignored data to verify. Clean the worktree first."
            );
            let mut input = fs_err::File::open(file)?.take(meta.len() + 1);
            let mut content = Sha256::new();
            ensure!(
                std::io::copy(&mut input, &mut content)? == meta.len(),
                "File changed during review."
            );
            remaining -= meta.len();
            hash.update(content.finalize());
        }
    }
    Ok((count, untracked, ignored))
}

pub(crate) fn inspect(p: &Project, t: &Target) -> Result<Review> {
    let tree = checkout(p, t)?;
    let path = &tree.path;
    ensure!(
        removable_worktree(&p.path, path, tree.is_main),
        "Cannot delete the main checkout."
    );
    let identity = ReviewedWorktree::from_checkout(&tree)
        .map_err(|_| anyhow::anyhow!("Worktree unavailable."))?;
    ensure!(
        Path::new(path).symlink_metadata()?.is_dir()
            && Path::new(path).join(".git").symlink_metadata()?.is_file(),
        "Expected a linked worktree."
    );
    let git_dir = git_output(path, &["rev-parse", "--absolute-git-dir"])?;
    let git_dir = Path::new(std::str::from_utf8(&git_dir)?.trim_end());
    ensure!(
        !git_dir.join("locked").try_exists()?,
        "Unlock the worktree before deleting."
    );
    ensure!(
        !git_output(path, &["ls-files", "--stage", "-z"])?
            .split(|b| *b == 0)
            .any(|record| record.starts_with(b"160000 ")),
        "Review submodules outside Grove before deleting this worktree."
    );
    for other in git::list_worktrees_checked(&p.path)? {
        ensure!(
            other.path == *path || !Path::new(&other.path).starts_with(path),
            "Another checkout is inside this worktree."
        );
    }
    let base = head(&tree)?;
    let mut hash = Sha256::new();
    hash.update(serde_json::to_vec(&identity)?);
    let (changed, untracked, ignored) = removal_snapshot(path, &mut hash)?;
    hash.update(status(path)?.1);
    identity.verify(&p.path).map_err(anyhow::Error::msg)?;
    Ok(Review {
        branch: tree.branch,
        revision: format!("{:x}", hash.finalize()),
        changed,
        untracked,
        ignored,
        bases: vec![base],
        sessions: Vec::new(),
    })
}

// Host session ownership is independently rechecked before stopping sessions.
// Recheck Git once before stopping and again immediately before removal.
pub(crate) fn validate_remove(
    p: &Project,
    t: &Target,
    review: &Review,
    discard: bool,
) -> Result<()> {
    let actual = inspect(p, t)?;
    ensure!(
        actual.branch == review.branch
            && actual.revision == review.revision
            && actual.changed == review.changed
            && actual.untracked == review.untracked
            && actual.ignored == review.ignored
            && actual.bases == review.bases,
        "Worktree changed. Review deletion again."
    );
    ensure!(
        actual.changed == 0 || discard,
        "Confirm discarding changes before deleting."
    );
    Ok(())
}

pub(crate) fn remove(p: &Project, t: &Target, review: &Review, discard: bool) -> Result<()> {
    validate_remove(p, t, review, discard)?;
    let mut args = vec!["worktree", "remove"];
    if review.changed > 0 && discard {
        args.push("--force");
    }
    args.extend(["--", &t.checkout]);
    git_output(&p.path, &args)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Result<(tempfile::TempDir, Project, Target)> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().canonicalize()?.join("repo");
        fs_err::create_dir(&path)?;
        let root = path.to_str().context("fixture path")?;
        git_output(root, &["init", "-b", "main"])?;
        for (key, value) in [
            ("user.name", "Grove QA"),
            ("user.email", "qa@example.invalid"),
            ("core.hooksPath", "disabled"),
            ("commit.gpgsign", "false"),
            ("tag.gpgsign", "false"),
        ] {
            git_output(root, &["config", key, value])?;
        }
        fs_err::write(path.join(".gitignore"), "ignored\n")?;
        git_output(root, &["add", ".gitignore"])?;
        git_output(root, &["commit", "-m", "initial"])?;
        let project = serde_json::from_value(serde_json::json!({"name":"sample","path":root}))?;
        let target = Target {
            project: root.to_owned(),
            checkout: root.to_owned(),
            ..Target::default()
        };
        Ok((directory, project, target))
    }

    #[test]
    #[cfg(unix)]
    fn create_uses_an_exact_base_and_rejects_stale_or_reused_names() -> Result<()> {
        // Grove's normal worktree root is relative to HOME. Isolate it from
        // the user and other concurrent tests without mutating process globals.
        const CHILD: &str = "GROVE_PICKER_BASE_CHILD";
        let Some(home) = std::env::var_os(CHILD) else {
            let root = tempfile::tempdir()?;
            // Exercise the path alias used by macOS temporary directories on all Unix hosts.
            let home = root.path().join("home");
            let real_home = root.path().join("real-home");
            fs_err::create_dir(&real_home)?;
            std::os::unix::fs::symlink(&real_home, &home)?;
            let status = std::process::Command::new(std::env::current_exe()?)
                .args([
                    "--exact",
                    std::thread::current().name().context("test name")?,
                ])
                .env(CHILD, &home)
                .env("HOME", &home)
                .status()?;
            ensure!(status.success(), "Isolated test failed");
            return Ok(());
        };
        assert!(git::worktrees_root()?.starts_with(home));
        let (_dir, p, t) = fixture()?;
        git_output(&p.path, &["tag", "-a", "release", "-m", "first"])?;
        git_output(
            &p.path,
            &["update-ref", "refs/remotes/origin/topic", "HEAD"],
        )?;
        let old = bases(&p, &t)?;
        let main = &old[0];
        assert_eq!(main.name, "main");
        let release = old.iter().find(|b| b.name == "release").context("tag")?;
        assert_eq!(release.sha, main.sha);
        assert!(old.iter().any(|b| b.name == "origin/topic"));
        git_output(&p.path, &["commit", "--allow-empty", "-m", "next"])?;
        assert!(create(&p, &t, "stale", main).is_err());
        assert!(create(&p, &t, "main", release).is_err());
        let path = create(&p, &t, "test task", release)?;
        let linked = Target {
            checkout: path,
            ..t
        };
        let current = bases(&p, &linked)?;
        assert_eq!(current[0].name, "test-task");
        assert_eq!(current[0].sha, release.sha);
        let review = inspect(&p, &linked)?;
        remove(&p, &linked, &review, false)?;
        assert!(git_output(&p.path, &["show-ref", "--verify", "refs/heads/test-task"]).is_ok());
        Ok(())
    }

    #[test]
    fn removal_requires_current_review_of_dirty_untracked_and_ignored_files() -> Result<()> {
        let (directory, p, t) = fixture()?;
        assert!(inspect(&p, &t).is_err());
        let folder = directory.path().canonicalize()?.join("nested worktree");
        let path = folder.to_str().context("linked path")?;
        git_output(&p.path, &["worktree", "add", "--detach", path])?;
        let linked = Target {
            checkout: path.to_owned(),
            ..t.clone()
        };
        let clean = inspect(&p, &linked)?;
        assert_eq!(clean.branch, "(detached)");
        assert_eq!(clean.changed, 0);
        git_output(&p.path, &["worktree", "remove", "--", path])?;
        git_output(&p.path, &["worktree", "add", "--detach", path])?;
        assert!(validate_remove(&p, &linked, &clean, false).is_err());
        let clean = inspect(&p, &linked)?;
        assert!(remove(&p, &t, &clean, true).is_err());
        git_output(&p.path, &["worktree", "lock", path])?;
        assert!(validate_remove(&p, &linked, &clean, false).is_err());
        git_output(&p.path, &["worktree", "unlock", path])?;
        fs_err::write(folder.join(".gitignore"), "ignored\nother\n")?;
        fs_err::write(folder.join("new"), "first")?;
        fs_err::write(folder.join("ignored"), "first")?;
        assert!(remove(&p, &linked, &clean, true).is_err());
        let review = inspect(&p, &linked)?;
        assert_eq!(
            (review.changed, review.untracked, review.ignored),
            (3, 1, 1)
        );
        let mut altered = review.clone();
        altered.ignored = 0;
        assert!(validate_remove(&p, &linked, &altered, true).is_err());
        assert!(remove(&p, &linked, &review, false).is_err());
        for file in ["new", "ignored"] {
            let before = inspect(&p, &linked)?;
            fs_err::write(folder.join(file), "other")?;
            assert!(remove(&p, &linked, &before, true).is_err());
            assert!(folder.is_dir());
        }
        let checked = inspect(&p, &linked)?;
        remove(&p, &linked, &checked, true)?;
        assert!(!folder.exists());
        assert!(Path::new(&p.path).is_dir());
        Ok(())
    }
}
