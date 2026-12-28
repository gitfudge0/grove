//! Run repository work off the GPUI thread. Commands are fixed argument lists.
//! No force push, automatic conflict resolution or forced checkout removal.
pub(crate) mod home;
mod hunks;
mod pages;
use super::*;
use grove_core::{git, storage::Project};
pub(crate) use pages::{Browse, CheckoutPage, Edit};
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    path::Path,
    process::{Command, Stdio},
};

pub(super) fn git_output(path: &str, args: &[&str]) -> Result<Vec<u8>> {
    let output = Command::new("git")
        .arg("-C")
        .arg(path)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .output()?;
    // Never copy credentials, helper output or hook diagnostics to peers.
    ensure!(
        output.status.success(),
        "Git operation failed. Refresh the checkout or check the host."
    );
    Ok(output.stdout)
}
pub(super) fn status(path: &str) -> Result<(String, String)> {
    let (summary, revision, _) = capture_status(path)?;
    Ok((summary, revision))
}

fn capture_status(
    path: &str,
) -> Result<(String, String, grove_core::checkout_git::CheckoutGitState)> {
    let bytes = git_output(
        path,
        &[
            "status",
            "--porcelain=v2",
            "--branch",
            "--untracked-files=all",
        ],
    )?;
    let mut hash = Sha256::new();
    hash.update(path);
    hash.update(&bytes);
    let state =
        grove_core::checkout_git::prepare_commit(Path::new(path)).map_err(anyhow::Error::msg)?;
    hash.update(
        state
            .captured_identity()
            .context("Could not verify the working tree")?,
    );
    Ok((
        String::from_utf8_lossy(&bytes).into_owned(),
        format!("{:x}", hash.finalize()),
        state,
    ))
}
fn files(root: &str, name: &str, read: bool) -> Result<String> {
    let root = Path::new(root).canonicalize()?;
    let path = root.join(name).canonicalize()?;
    ensure!(path.starts_with(&root), "Outside checkout");
    if read {
        ensure!(
            path.is_file() && path.metadata()?.len() <= 128 * 1024,
            "Select a text file up to 128 KiB"
        );
        let mut text = String::new();
        fs_err::File::open(path)?
            .take(131073)
            .read_to_string(&mut text)?;
        ensure!(
            text.len() <= 131072 && !text.contains('\0'),
            "Unsupported file"
        );
        return Ok(text);
    }
    let mut names = Vec::new();
    for entry in fs_err::read_dir(path)?.take(500) {
        let e = entry?;
        let ty = e.file_type()?;
        if ty.is_symlink() {
            continue;
        }
        names.push(format!(
            "{}{}",
            e.path().strip_prefix(&root)?.display(),
            if ty.is_dir() { "/" } else { "" }
        ));
    }
    names.sort();
    Ok(names.join("\n"))
}
pub(super) fn run(p: &Project, t: &Target, op: Repo) -> Result<Response> {
    let cwd = t.checkout.as_str();
    let trees = git::list_worktrees_checked(&p.path)?;
    let current = trees
        .iter()
        .find(|w| w.path == cwd)
        .context("Unknown checkout")?;
    if let Repo::Browse(query, offset) = &op {
        let revision = if matches!(
            query,
            Browse::Directory(_) | Browse::File(_) | Browse::Find(_)
                // Viewer reads never authorize subsequent edits.
                | Browse::BranchHistory(_) | Browse::CommitDetails(_) | Browse::CommitPatch(..)
                | Browse::WorkingFiles | Browse::WorkingPatch(_) | Browse::PickerInfo
                // HomeStatus bounds its editable snapshot with its own revision checks.
                | Browse::HomeStatus
        ) {
            String::new()
        } else {
            status(cwd)?.1
        };
        ensure!(
            *offset == 0 || revision.is_empty() || t.revision == revision,
            "Checkout changed. Reopen the first page."
        );
        let page = query.read(Path::new(cwd), *offset)?;
        if !revision.is_empty() {
            ensure!(
                status(cwd)?.1 == revision,
                "Checkout changed. Refresh the selection."
            );
        }
        let payload = serde_json::to_string(&page)?;
        ensure!(
            payload.len() <= 768 * 1024,
            "Page exceeds the transfer limit"
        );
        return Ok(Response::Repository(
            payload,
            revision,
            trees.iter().map(|w| w.path.clone()).collect(),
        ));
    }
    let (summary, revision) = status(cwd)?;
    let paths = trees.iter().map(|w| w.path.clone()).collect();
    let result = match op {
        Repo::Status | Repo::Worktrees => summary,
        Repo::Files(path) => files(cwd, &path, false)?,
        Repo::Read(path) => files(cwd, &path, true)?,
        Repo::Diff => [
            git_output(cwd, &["diff", "--no-ext-diff", "--cached"])?,
            git_output(cwd, &["diff", "--no-ext-diff"])?,
        ]
        .into_iter()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .collect::<Vec<_>>()
        .join("\n"),
        _ => {
            ensure!(
                t.revision == revision,
                "Checkout changed. Review Status before continuing."
            );
            let bytes = match op {
                Repo::Edit(edit) => {
                    edit.apply(Path::new(cwd), &revision)?;
                    Vec::new()
                }
                Repo::Stage => git_output(cwd, &["add", "-A", "--", "."])?,
                Repo::Unstage => git_output(cwd, &["restore", "--staged", "--", "."])?,
                Repo::Commit(message) => {
                    ensure!(!message.trim().is_empty(), "Enter a commit message");
                    git_output(cwd, &["commit", "-m", &message])?
                }
                Repo::Fetch => git_output(cwd, &["fetch"])?,
                Repo::Pull => git_output(cwd, &["pull", "--ff-only"])?,
                Repo::Push => git_output(cwd, &["push"])?,
                Repo::Create(name) => {
                    ensure!(git::valid_worktree_name(&name), "Invalid worktree name");
                    git::add_worktree(&p.path, p.worktree_dir(), &name, None)?.into_bytes()
                }
                Repo::Remove => {
                    ensure!(
                        !current.is_main && cwd != p.path,
                        "Cannot remove the main checkout"
                    );
                    ensure!(
                        git_output(cwd, &["status", "--porcelain", "--ignored"])?.is_empty(),
                        "Checkout contains changes or ignored files"
                    );
                    git_output(&p.path, &["worktree", "remove", "--", cwd])?
                }
                _ => unreachable!(),
            };
            return Ok(Response::Done(format!(
                "Completed. Refresh Status. {}",
                String::from_utf8_lossy(&bytes)
                    .chars()
                    .take(2048)
                    .collect::<String>()
            )));
        }
    };
    Ok(Response::Repository(
        result.chars().take(131072).collect(),
        revision,
        paths,
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disposable_checkout_roundtrip() {
        let dir = std::env::temp_dir().join(random());
        fs_err::create_dir(&dir).unwrap();
        // Git reports a physical worktree path, including macOS /private/var.
        let dir = dir.canonicalize().unwrap();
        let root = dir.to_str().unwrap();
        git_output(root, &["init", "-b", "main"]).unwrap();
        for (k, v) in [
            ("user.email", "qa@example.invalid"),
            ("user.name", "QA"),
            ("commit.gpgsign", "false"),
            ("core.hooksPath", "disabled"),
        ] {
            git_output(root, &["config", k, v]).unwrap();
        }
        let project: Project =
            serde_json::from_value(serde_json::json!({"name":"test","path":root})).unwrap();
        let mut target = Target {
            checkout: root.into(),
            ..Default::default()
        };
        let perform = |t: &Target, op| run(&project, t, op);
        target.revision = status(root).unwrap().1;
        fs_err::write(dir.join("test.txt"), "hello").unwrap();
        assert!(perform(&target, Repo::Stage).is_err());
        for op in [Repo::Stage, Repo::Commit("initial".into())] {
            target.revision = status(root).unwrap().1;
            perform(&target, op).unwrap();
        }
        assert_eq!(files(root, "test.txt", true).unwrap(), "hello");
        assert!(files(root, "..", false).is_err());
        target.revision = status(root).unwrap().1;
        assert!(perform(&target, Repo::Remove).is_err());
        let remote = tempfile::tempdir().unwrap();
        let bare = remote.path().join("origin.git");
        git_output(
            root,
            &["init", "--bare", "-b", "main", bare.to_str().unwrap()],
        )
        .unwrap();
        git_output(root, &["remote", "add", "origin", bare.to_str().unwrap()]).unwrap();
        git_output(root, &["push", "-u", "origin", "main"]).unwrap();
        fs_err::write(dir.join("test.txt"), "outbound").unwrap();
        for op in [Repo::Stage, Repo::Commit("outbound".into())] {
            target.revision = home::snapshot(&dir).unwrap().revision;
            perform(&target, op).unwrap();
        }
        let outgoing = home::snapshot(&dir).unwrap();
        assert_eq!((outgoing.ahead, outgoing.behind), (1, 0));
        assert!(outgoing.outgoing[0].ends_with(" outbound"));
        target.revision = outgoing.revision;
        perform(&target, Repo::Push).unwrap();
        let peer = remote.path().join("peer");
        let peer = peer.to_str().unwrap();
        git_output(root, &["clone", bare.to_str().unwrap(), peer]).unwrap();
        git_output(
            peer,
            &[
                "-c",
                "user.email=qa@example.invalid",
                "-c",
                "user.name=QA",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=disabled",
                "commit",
                "--allow-empty",
                "-m",
                "inbound",
            ],
        )
        .unwrap();
        git_output(peer, &["push", "origin", "main"]).unwrap();
        target.revision = home::snapshot(&dir).unwrap().revision;
        perform(&target, Repo::Fetch).unwrap();
        let incoming = home::snapshot(&dir).unwrap();
        assert_eq!((incoming.ahead, incoming.behind), (0, 1));
        assert!(incoming.incoming[0].ends_with(" inbound"));
        target.revision = incoming.revision;
        perform(&target, Repo::Pull).unwrap();
        let clean = home::snapshot(&dir).unwrap();
        assert_eq!((clean.ahead, clean.behind), (0, 0));
        assert_eq!(clean.files.len(), 0);
        let linked = dir.join("linked");
        git_output(
            root,
            &["worktree", "add", "-b", "test", linked.to_str().unwrap()],
        )
        .unwrap();
        target.checkout = linked.to_str().unwrap().into();
        fs_err::write(linked.join("dirty"), "x").unwrap();
        target.revision = status(&target.checkout).unwrap().1;
        assert!(perform(&target, Repo::Remove).is_err());
        fs_err::remove_file(linked.join("dirty")).unwrap();
        target.revision = status(&target.checkout).unwrap().1;
        perform(&target, Repo::Remove).unwrap();
        fs_err::remove_dir_all(dir).unwrap();
    }
}
