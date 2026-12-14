//! Paged, checkout-relative file and Git reads. Mutations rebuild their scope
//! from the current host checkout before acting on an explicit confirmation.
use super::*;
use grove_core::{checkout_git as local, checkout_pr as pr};
use std::io::{Seek, SeekFrom};

const ROWS: usize = 50;
const BYTES: usize = 96 * 1024;

#[derive(Clone, Serialize, Deserialize, Debug)]
pub(crate) enum Browse {
    Directory(String),
    File(String),
    Find(String),
    History,
    Commit(String),
    Branches,
    Changes,
    Diff(String),
    Hunk(String, bool),
    PullRequest,
    DiscardScope,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub(crate) enum Edit {
    Stage(String),
    Hunk {
        path: String,
        staged: bool,
        index: usize,
        digest: [u8; 32],
    },
    Unstage(String),
    Publish(String),
    Revert(String),
    Discard(Vec<String>),
    Merge(String),
}

#[derive(Clone, Serialize, Deserialize, Default)]
pub(crate) struct CheckoutPage {
    #[serde(default)]
    pub preview: Option<String>,
    pub text: String,
    pub rows: Vec<(String, String)>,
    pub next: Option<usize>,
    pub merge: Option<String>,
}

fn git_result<T>(r: Result<T, String>) -> Result<T> {
    r.map_err(anyhow::Error::msg)
}

fn relative(root: &Path, name: &str) -> Result<std::path::PathBuf> {
    ensure!(
        Path::new(name).components().all(|c| matches!(
            c,
            std::path::Component::Normal(_) | std::path::Component::CurDir
        )),
        "Select a relative checkout path"
    );
    let root = root.canonicalize()?;
    let path = root.join(name).canonicalize()?;
    ensure!(path.starts_with(&root), "Outside checkout");
    Ok(path)
}

fn directory(root: &Path, name: &str) -> Result<Vec<(String, String)>> {
    let mut rows = Vec::new();
    for entry in std::fs::read_dir(relative(root, name)?)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if !(kind.is_dir() || kind.is_file()) {
            continue;
        }
        let Ok(base) = entry.file_name().into_string() else {
            continue;
        };
        let path = Path::new(name).join(&base);
        rows.push((
            path.to_string_lossy().into_owned(),
            if kind.is_dir() { "folder" } else { "file" }.to_string(),
        ));
    }
    rows.sort_unstable_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    Ok(rows)
}

fn read_page(mut reader: impl Read, offset: usize) -> Result<CheckoutPage> {
    let mut buf = Vec::new();
    reader
        .by_ref()
        .take((BYTES + 1) as u64)
        .read_to_end(&mut buf)?;
    let more = buf.len() > BYTES;
    if more {
        buf.truncate(BYTES);
    }
    ensure!(!buf.contains(&0), "Select a UTF-8 text file");
    let text = match std::str::from_utf8(&buf) {
        Ok(s) => s,
        Err(e) if more && e.error_len().is_none() => std::str::from_utf8(&buf[..e.valid_up_to()])?,
        Err(_) => bail!("Select a UTF-8 text file"),
    };
    Ok(CheckoutPage {
        next: more.then_some(offset.saturating_add(text.len())),
        text: text.to_owned(),
        ..Default::default()
    })
}

fn merge_label(pr: &pr::PullRequest) -> String {
    format!(
        "#{} {}\n{} → {}\n{}\n{}",
        pr.number,
        pr.title(),
        pr.head_ref_name,
        pr.base_ref_name,
        pr.head_ref_oid,
        pr.url
    )
}

impl Browse {
    pub(super) fn read(&self, root: &Path, offset: usize) -> Result<CheckoutPage> {
        let cwd = root.to_str().context("Invalid checkout")?;
        let mut page = CheckoutPage::default();
        let rows = match self {
            Self::Directory(name) => directory(root, name)?,
            Self::File(name) => {
                let path = relative(root, name)?;
                ensure!(path.is_file(), "Choose a file");
                if offset == 0
                    && image::ImageFormat::from_path(&path).is_ok_and(|f| f.reading_enabled())
                {
                    use base64::{engine::general_purpose::STANDARD, Engine};
                    let reader = image::ImageReader::open(&path)?.with_guessed_format()?;
                    let (width, height) = reader.into_dimensions()?;
                    ensure!(
                        u64::from(width) * u64::from(height) <= 32_000_000,
                        "Image too large for a preview"
                    );
                    let image = image::ImageReader::open(path)?
                        .with_guessed_format()?
                        .decode()?;
                    let mut bytes = std::io::Cursor::new(Vec::new());
                    image
                        .thumbnail(320, 320)
                        .write_to(&mut bytes, image::ImageFormat::Png)?;
                    page.preview = Some(STANDARD.encode(bytes.into_inner()));
                    page.text = format!("{width} × {height}");
                    return Ok(page);
                }
                let mut file = std::fs::File::open(path)?;
                ensure!(
                    offset as u64 <= file.metadata()?.len(),
                    "File changed. Reopen it."
                );
                file.seek(SeekFrom::Start(offset as u64))?;
                return read_page(file, offset);
            }
            Self::Find(term) => {
                let term = term.trim().to_lowercase();
                ensure!(!term.is_empty(), "Enter part of a file name");
                git_output(
                    cwd,
                    &[
                        "ls-files",
                        "-z",
                        "--cached",
                        "--others",
                        "--exclude-standard",
                    ],
                )?
                .split(|&b| b == 0)
                .filter_map(|s| std::str::from_utf8(s).ok())
                .filter(|s| s.to_lowercase().contains(&term))
                .map(|s| (s.to_owned(), "file".to_string()))
                .collect()
            }
            Self::Hunk(path, staged) => return hunks::page(root, path, *staged, offset),
            Self::Changes => {
                let state = git_result(local::inspect(root))?;
                state
                    .changed_files
                    .into_iter()
                    .map(|name| {
                        let status = if state.staged_files.contains(&name) {
                            "staged"
                        } else {
                            "changed"
                        };
                        (name, status.to_string())
                    })
                    .collect()
            }
            Self::History => {
                let data = git_output(
                    cwd,
                    &[
                        "log",
                        "--format=%H %ad · %an · %s",
                        "--date=short",
                        &format!("--skip={offset}"),
                        &format!("-n{}", ROWS + 1),
                        "HEAD",
                        "--",
                    ],
                )?;
                let entries = String::from_utf8_lossy(&data);
                page.rows = entries
                    .lines()
                    .filter_map(|s| s.split_once(' '))
                    .take(ROWS)
                    .map(|(sha, label)| (sha.to_owned(), label.chars().take(512).collect()))
                    .collect();
                page.next = (entries.lines().count() > ROWS).then_some(offset.saturating_add(ROWS));
                return Ok(page);
            }
            Self::Branches | Self::Commit(_) | Self::Diff(_) => {
                let data = match self {
                    Self::Commit(sha) => {
                        ensure!(
                            matches!(sha.len(), 40 | 64)
                                && sha.bytes().all(|b| b.is_ascii_hexdigit()),
                            "Select a commit"
                        );
                        git_output(cwd, &["merge-base", "--is-ancestor", sha, "HEAD"])?;
                        git_output(
                            cwd,
                            &[
                                "show",
                                "--no-ext-diff",
                                "--no-textconv",
                                "--format=fuller",
                                sha,
                                "--",
                            ],
                        )?
                    }
                    Self::Diff(name) => {
                        ensure!(
                            git_result(local::inspect(root))?
                                .changed_files
                                .contains(name),
                            "File changed. Refresh changes."
                        );
                        let mut data = git_output(
                            cwd,
                            &[
                                "--literal-pathspecs",
                                "diff",
                                "--no-ext-diff",
                                "--no-textconv",
                                "--cached",
                                "--",
                                name,
                            ],
                        )?;
                        data.extend(git_output(
                            cwd,
                            &[
                                "--literal-pathspecs",
                                "diff",
                                "--no-ext-diff",
                                "--no-textconv",
                                "--",
                                name,
                            ],
                        )?);
                        if data.is_empty() {
                            return Self::File(name.clone()).read(root, offset);
                        }
                        data
                    }
                    _ => git_output(cwd, &["branch", "-avv", "--no-color"])?,
                };
                return read_page(data.get(offset..).context("Refresh the selection")?, offset);
            }
            Self::PullRequest => {
                let state = git_result(local::inspect(root))?;
                let Some(pr) = git_result(pr::inspect(root, &state))? else {
                    page.text = "No pull request for this branch".to_string();
                    return Ok(page);
                };
                let label = merge_label(&pr);
                page.text = format!(
                    "{label}\n{} · {} · {}",
                    pr.lifecycle(),
                    pr.checks(),
                    pr.merge_state_status
                );
                page.merge = pr.can_merge(&state).then_some(label);
                for check in pr.status_check_rollup.iter().flatten().take(100) {
                    let name = check["name"]
                        .as_str()
                        .or_else(|| check["context"].as_str())
                        .unwrap_or("Check");
                    let status = check["conclusion"]
                        .as_str()
                        .or_else(|| check["state"].as_str())
                        .filter(|s| !s.is_empty())
                        .unwrap_or("Pending");
                    page.text.push_str(&format!("\n{name} · {status}"));
                }
                return Ok(page);
            }
            Self::DiscardScope => {
                let state = git_result(local::prepare_commit(root))?;
                let paths = git_result(local::discard_tracked_paths(root, &state))?;
                ensure!(
                    paths.len() <= ROWS,
                    "Too many tracked changes to confirm remotely"
                );
                paths.into_iter().map(|p| (p, String::new())).collect()
            }
        };
        page.rows = rows.into_iter().skip(offset).take(ROWS + 1).collect();
        if page.rows.len() > ROWS {
            page.rows.pop();
            page.next = Some(offset.saturating_add(ROWS));
        }
        Ok(page)
    }
}

impl Edit {
    pub(crate) fn label(&self) -> &'static str {
        match self {
            Self::Hunk { staged: true, .. } => "Unstage hunk",
            Self::Hunk { .. } => "Stage hunk",
            Self::Stage(_) => "Stage file",
            Self::Unstage(_) => "Unstage file",
            Self::Publish(_) => "Publish branch",
            Self::Revert(_) => "Revert commit",
            Self::Discard(_) => "Discard tracked edits",
            Self::Merge(_) => "Merge pull request",
        }
    }
    pub(crate) fn preview(&self) -> String {
        let scope = match self {
            Self::Stage(s)
            | Self::Unstage(s)
            | Self::Publish(s)
            | Self::Revert(s)
            | Self::Merge(s) => s.clone(),
            Self::Hunk { path, index, .. } => format!("{path} · hunk {}", index.saturating_add(1)),
            Self::Discard(paths) => paths.join("\n"),
        };
        format!("{}\n{scope}", self.label())
    }

    pub(super) fn apply(&self, root: &Path, revision: &str) -> Result<()> {
        let cwd = root.to_str().context("Invalid checkout")?;
        let state = if matches!(self, Self::Discard(_)) {
            git_result(local::prepare_commit(root))?
        } else {
            git_result(local::inspect(root))?
        };
        ensure!(
            status(cwd)?.1 == revision,
            "Checkout changed. Refresh before continuing."
        );
        match self {
            Self::Hunk {
                path,
                staged,
                index,
                digest,
            } => hunks::apply(root, path, *staged, *index, digest)?,
            Self::Stage(name) | Self::Unstage(name) => {
                ensure!(state.changed_files.contains(name), "Refresh changed files");
                if matches!(self, Self::Stage(_)) {
                    git_output(cwd, &["--literal-pathspecs", "add", "-A", "--", name])?;
                } else {
                    ensure!(
                        state.staged_files.contains(name),
                        "File is no longer staged"
                    );
                    git_output(
                        cwd,
                        &["--literal-pathspecs", "reset", "--quiet", "--", name],
                    )?;
                }
            }
            Self::Revert(commit) => git_result(local::revert_commit(root, &state, commit))?,
            Self::Discard(paths) => {
                ensure!(
                    paths == &git_result(local::discard_tracked_paths(root, &state))?,
                    "Discard scope changed"
                );
                git_result(local::discard_tracked(root, &state))?;
            }
            Self::Publish(remote) => git_result(local::execute(
                root,
                &state,
                local::GitAction::Publish {
                    remote: remote.clone(),
                },
            ))?,
            Self::Merge(label) => {
                let pr =
                    git_result(pr::inspect(root, &state))?.context("Pull request unavailable")?;
                ensure!(&merge_label(&pr) == label, "Pull request changed");
                git_result(pr::merge(root, &state, &pr))?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browse_keeps_utf8_and_directory_scope() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        for i in 0..=ROWS {
            std::fs::write(root.join(format!("file-{i:02}")), "")?;
        }
        let query = Browse::Directory(String::new());
        let first = query.read(root, 0)?;
        assert_eq!(first.rows.len(), ROWS);
        let last = query.read(root, first.next.unwrap())?;
        assert_eq!(last.rows.len(), 1);
        assert!(last.next.is_none());
        let full = format!("{}🪵more", "x".repeat(BYTES - 1));
        std::fs::write(root.join("data"), &full)?;
        let q = Browse::File("data".into());
        let start = q.read(root, 0)?;
        let end = q.read(root, start.next.unwrap())?;
        assert_eq!(format!("{}{}", start.text, end.text), full);
        assert!(Browse::Directory("..".into()).read(root, 0).is_err());
        assert!(
            Browse::File(temp.path().join("data").to_string_lossy().into_owned())
                .read(root, 0)
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn stage_exact_path_and_reject_stale_edits() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let cwd = root.to_str().unwrap();
        git_output(cwd, &["init", "-b", "main"])?;
        let name = "one[1]";
        for path in [name, "one1"] {
            std::fs::write(root.join(path), "hello")?;
        }
        let state = status(cwd)?.1;
        std::fs::write(root.join(name), "changed")?;
        assert!(Edit::Stage(name.into()).apply(root, &state).is_err());
        let state = status(cwd)?.1;
        Edit::Stage(name.into()).apply(root, &state)?;
        assert_eq!(git_result(local::inspect(root))?.staged_files, [name]);
        let undo = Edit::Unstage(name.into());
        assert!(undo.apply(root, &state).is_err());
        undo.apply(root, &status(cwd)?.1)?;
        assert!(git_result(local::inspect(root))?.staged_files.is_empty());
        assert!(Edit::Stage(".".into())
            .apply(root, &status(cwd)?.1)
            .is_err());
        Ok(())
    }
}
