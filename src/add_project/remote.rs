//! Validated remote inputs and a cancellable clone published without replacing user files.
use std::{
    io,
    io::{Read, Seek},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

const BAD_URL: &str =
    "Enter an HTTPS or SSH repository URL without passwords, tokens or query parameters.";
pub const CANCELLED: &str = "Clone canceled.";

pub fn repository_name(remote: &str) -> Result<String, String> {
    let remote = remote.trim();
    if remote.is_empty()
        || remote.contains(|c: char| c.is_control() || c.is_whitespace())
        || remote.starts_with('-')
        || remote.contains(['?', '#', '\\'])
    {
        return Err(BAD_URL.into());
    }
    let path = if remote.starts_with("https://") || remote.starts_with("ssh://") {
        let url = url::Url::parse(remote).map_err(|_| BAD_URL)?;
        if url.host().is_none()
            || url.password().is_some()
            || url.scheme() == "https" && !url.username().is_empty()
        {
            return Err(BAD_URL.into());
        }
        url.path().to_owned()
    } else {
        let (authority, path) = remote.split_once(':').ok_or(BAD_URL)?;
        let (user, host) = authority.split_once('@').ok_or(BAD_URL)?;
        if user.is_empty()
            || host.is_empty()
            || host.starts_with('-')
            || !user
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            || !host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
        {
            return Err(BAD_URL.into());
        }
        path.to_owned()
    };
    let last = path.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    let name = last.strip_suffix(".git").unwrap_or(last);
    if name.is_empty() || matches!(name, "." | "..") || name.contains(':') {
        return Err(BAD_URL.into());
    }
    Ok(name.to_owned())
}

pub fn destination(input: &str) -> Result<String, String> {
    let path = PathBuf::from(super::shellexpand_tilde(input.trim()));
    let name = path
        .file_name()
        .ok_or("Choose a new folder for the checkout.")?;
    if !path.is_absolute()
        || path
            .components()
            .any(|c| c == std::path::Component::ParentDir)
    {
        return Err("Enter an absolute checkout path.".into());
    }
    let parent = path
        .parent()
        .and_then(|p| fs_err::canonicalize(p).ok())
        .filter(|p| p.is_dir())
        .ok_or("Choose an existing parent folder.")?;
    #[cfg(unix)]
    {
        use rustix::fs::{accessat, Access, AtFlags, CWD};
        accessat(
            CWD,
            &parent,
            Access::WRITE_OK | Access::EXEC_OK,
            AtFlags::empty(),
        )
        .map_err(|_| "Choose a parent folder where you can create a checkout.")?;
    }
    let target = parent.join(name);
    match target.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(target.to_string_lossy().into_owned()),
        Ok(_) => Err(
            "This destination already exists. Choose a new path or add it as a local folder."
                .into(),
        ),
        Err(_) => Err("Cannot access the destination. Choose another folder.".into()),
    }
}

fn stop(child: &mut Child) {
    #[cfg(unix)]
    {
        use rustix::process::{kill_process_group, Pid, Signal};
        let _ = kill_process_group(Pid::from_child(child), Signal::KILL);
    }
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &child.id().to_string()])
            .output();
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn publish(source: &Path, target: &Path) -> io::Result<()> {
    use rustix::fs::{renameat_with, RenameFlags, CWD};
    renameat_with(CWD, source, CWD, target, RenameFlags::NOREPLACE).map_err(Into::into)
}

#[cfg(windows)]
fn publish(source: &Path, target: &Path) -> io::Result<()> {
    // MoveFileEx cannot replace an existing directory or replace a file with a directory.
    fs_err::rename(source, target)
}

pub fn clone_repository(remote: &str, path: &str, cancel: &AtomicBool) -> Result<(), String> {
    repository_name(remote)?;
    if cancel.load(Ordering::Acquire) {
        return Err(CANCELLED.into());
    }
    let target = PathBuf::from(destination(path)?);
    let temp = tempfile::Builder::new()
        .prefix(".grove-clone-")
        .tempdir_in(target.parent().ok_or("Choose a parent folder.")?)
        .map_err(|_| "Cannot create the checkout. Check folder permissions.")?;
    let mut errors = tempfile::tempfile().map_err(|e| e.to_string())?;
    let mut command = Command::new("git");
    command
        .current_dir(temp.path())
        .args([
            "-c",
            "credential.interactive=false",
            "clone",
            "--",
            remote.trim(),
            ".",
        ])
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("SSH_ASKPASS_REQUIRE", "never")
        .env("GIT_ALLOW_PROTOCOL", "https:ssh")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(errors.try_clone().map_err(|e| e.to_string())?);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command
        .spawn()
        .map_err(|_| "Cannot start Git. Check that Git is installed.")?;
    loop {
        if cancel.load(Ordering::Acquire) {
            stop(&mut child);
            return Err(CANCELLED.into());
        }
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => {
                let mut detail = String::new();
                let _ = errors.rewind();
                let _ = errors.take(16384).read_to_string(&mut detail);
                if detail.contains("Permission denied")
                    || detail.contains("Authentication failed")
                    || detail.contains("could not read Username")
                {
                    return Err("Git could not authenticate. Check your Git credentials or SSH access, then retry.".into());
                }
                return Err(
                    "Could not clone the repository. Check the URL, network and repository access."
                        .into(),
                );
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(80)),
            Err(e) => {
                stop(&mut child);
                return Err(format!("Could not wait for Git: {e}"));
            }
        }
    }
    if cancel.load(Ordering::Acquire) {
        return Err(CANCELLED.into());
    }
    if let Err(e) = publish(temp.path(), &target) {
        let saved = temp.keep();
        return Err(format!(
            "Could not move the checkout to {}: {e}. Add {} as a local folder to recover it.",
            target.display(),
            saved.display()
        ));
    }
    // Disarm cleanup immediately after moving the directory out of its temporary name.
    let _ = temp.keep();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_clone_links_and_rejects_secrets_and_helpers() {
        for remote in [
            "https://example.org/team/atlas.git",
            "ssh://git@example.org:222/team/atlas",
            "git@example.org:team/atlas.git",
        ] {
            assert_eq!(repository_name(remote).unwrap(), "atlas");
        }
        for remote in [
            "file:///tmp/repo",
            "ext::cmd",
            "https://user:secret@example.org/repo",
            "https://example.org/repo?token=secret",
            "-x",
            "git@host:..",
        ] {
            assert!(repository_name(remote).is_err());
        }
    }

    #[test]
    fn late_collision_keeps_both_directories() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("atlas");
        assert!(destination(target.to_str().unwrap()).is_ok());
        let source = tempfile::tempdir_in(dir.path()).unwrap();
        fs_err::create_dir(&target).unwrap();
        assert!(publish(source.path(), &target).is_err());
        assert!(target.is_dir() && source.path().is_dir());
        assert!(destination(target.to_str().unwrap()).is_err());
    }
}
