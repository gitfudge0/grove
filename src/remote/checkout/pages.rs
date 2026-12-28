//! Paged, checkout-relative file and Git reads. Mutations rebuild their scope
//! from the current host checkout before applying a revision-bound edit.
use super::*;
use grove_core::{checkout_git as local, checkout_pr as pr, diff, history};
use std::fmt::Write as _;
use std::io::{Seek, SeekFrom};

const ROWS: usize = 50;
const BYTES: usize = 96 * 1024;

#[derive(Clone, Serialize, Deserialize, Debug)]
pub(crate) enum Browse {
    Directory(String),
    File(String),
    Find(String),
    History,
    BranchHistory(usize),
    CommitDetails(String),
    CommitPatch(String, String),
    Commit(String),
    Branches,
    Changes,
    WorkingFiles,
    HomeStatus,
    PickerInfo,
    WorkingPatch(String),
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
    Files {
        paths: Vec<String>,
        staged: bool,
    },
    SaveEdits,
    RestoreEdits(String),
    Publish(String),
    Revert(String),
    Discard(Vec<String>),
    Merge(String),
}

#[derive(Clone, Serialize, Deserialize, Default)]
pub(crate) struct CheckoutPage {
    #[serde(default)]
    pub preview: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull_request: Option<(u64, String)>,
    /// For each displayed hunk, the side, side-relative index and host digest.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub working_hunks: Vec<Option<crate::remote::WorkingHunk>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub classifier: Option<diff::ChangeClassifier>,
    pub text: String,
    pub rows: Vec<(String, String)>,
    pub next: Option<usize>,
    pub merge: Option<String>,
}

fn git_result<T>(r: Result<T, String>) -> Result<T> {
    r.map_err(anyhow::Error::msg)
}

pub(super) fn relative(root: &Path, name: &str) -> Result<std::path::PathBuf> {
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
    for entry in fs_err::read_dir(relative(root, name)?)? {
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
                let mut file = fs_err::File::open(path)?;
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
            Self::PickerInfo => {
                let status = git_output(
                    cwd,
                    &[
                        "status",
                        "--porcelain=v2",
                        "--branch",
                        "--no-renames",
                        "-z",
                        "--untracked-files=all",
                    ],
                )?;
                let mut count = 0;
                for record in status.split(|b| *b == 0).filter(|r| !r.is_empty()) {
                    if let Some(hash) = record.strip_prefix(b"# branch.oid ") {
                        if hash.len() >= 7 && hash.iter().all(u8::is_ascii_hexdigit) {
                            page.preview = Some(String::from_utf8(hash[..7].to_vec())?);
                        }
                    } else if !record.starts_with(b"# ") {
                        count += 1;
                    }
                }
                page.text = count.to_string();
                vec![]
            }
            Self::HomeStatus => {
                ensure!(offset == 0, "Invalid checkout status range");
                page.text = serde_json::to_string(&home::snapshot(root)?)?;
                return Ok(page);
            }
            Self::WorkingFiles | Self::WorkingPatch(_) => {
                ensure!(offset == 0, "Invalid working changes range");
                let files = diff::checked_changed_files(cwd).map_err(|_| {
                    anyhow::anyhow!("Could not read working changes. Refresh the checkout.")
                })?;
                page.text = if let Self::WorkingPatch(path) = self {
                    let Some(file) = files.iter().find(|file| file.path == *path) else {
                        // The index can differ while the working copy matches HEAD.
                        // Return no net hunks only for a current staged path.
                        ensure!(git_result(local::inspect(root))?.staged_files.contains(path)
                            && !files.iter().any(|f|matches!(&f.status,diff::Status::Renamed{from} if from==path)),
                            "File changed. Refresh working changes.");
                        page.text = serde_json::to_string(&diff::Patch::Text {
                            hunks: Vec::new(),
                            no_newline_at_eof: false,
                        })?;
                        return Ok(page);
                    };
                    if file.status == diff::Status::Untracked {
                        let resolved = relative(root, path)?;
                        ensure!(
                            resolved.is_file() && root.join(path).symlink_metadata()?.is_file(),
                            "Select a regular file in the checkout"
                        );
                    }
                    let patch = diff::checked_file_patch(cwd, file)
                        .map_err(|_| anyhow::anyhow!("Could not read this working diff."))?;
                    if file.status == diff::Status::Modified {
                        page.working_hunks = hunks::targets(root, path, &patch);
                    }
                    serde_json::to_string(&patch)?
                } else {
                    // Keep the file array compatible with older controllers.
                    // Resolve optional checkout mappings inside the host root.
                    page.classifier = relative(root, ".grove/change-categories.json")
                        .ok()
                        .filter(|path| path.is_file())
                        .map(|path| diff::ChangeClassifier::load_file(&path));
                    // Keep labels parallel to the file array so web and native use
                    // the same category rules, including checkout overrides.
                    let classifier = page.classifier.clone().unwrap_or_default();
                    page.rows = files
                        .iter()
                        .map(|file| {
                            let (group, child) = classifier.classify(&file.path);
                            (group.label().to_owned(), child.unwrap_or_default())
                        })
                        .collect();
                    serde_json::to_string(&files)?
                };
                return Ok(page);
            }
            Self::BranchHistory(limit) => {
                ensure!(
                    offset == 0 && (1..=500).contains(limit),
                    "Invalid history range"
                );
                let snapshot = history::load(cwd, *limit).map_err(|_| {
                    anyhow::anyhow!("Could not read branch history. Refresh the checkout.")
                })?;
                page.text = serde_json::to_string(&snapshot)?;
                return Ok(page);
            }
            Self::CommitDetails(id) | Self::CommitPatch(id, _) => {
                ensure!(offset == 0, "Invalid commit range");
                let details = history::reachable_details(cwd, id)
                    .map_err(|_| anyhow::anyhow!("Commit unavailable. Refresh branch history."))?;
                page.text = if let Self::CommitPatch(_, path) = self {
                    // Rebuild the exact change on the host. A controller may
                    // select a path, never supply its rename source or counts.
                    let file = details
                        .files
                        .iter()
                        .find(|file| file.path == *path)
                        .context("Select a changed file in this commit")?;
                    let patch = history::file_patch(cwd, id, file)
                        .map_err(|_| anyhow::anyhow!("Could not read this commit's diff."))?;
                    serde_json::to_string(&patch)?
                } else {
                    serde_json::to_string(&details)?
                };
                return Ok(page);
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
                page.pull_request = Some((pr.number, pr.lifecycle().to_string()));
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
                    let _ = write!(page.text, "\n{name} · {status}");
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
            Self::Files { staged: true, .. } => "Unstage matching files",
            Self::Files { staged: false, .. } => "Stage matching files",
            Self::SaveEdits => "Discard tracked edits",
            Self::RestoreEdits(_) => "Undo discard",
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
            Self::SaveEdits | Self::RestoreEdits(_) => return self.label().to_owned(),
            Self::Files { paths, .. } | Self::Discard(paths) => paths.join("\n"),
        };
        format!("{}\n{scope}", self.label())
    }

    pub(super) fn apply(&self, root: &Path, revision: &str) -> Result<()> {
        let cwd = root.to_str().context("Invalid checkout")?;
        let state = if matches!(self, Self::Discard(_) | Self::SaveEdits) {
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
            Self::Files { paths, staged } => home::edit_files(cwd, &state, paths, *staged)?,
            Self::SaveEdits => home::save_edits(root, &state)?,
            Self::RestoreEdits(oid) => home::restore_edits(root, &state, oid)?,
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

    fn passive_reader(cwd: &str) -> Result<impl Fn(Browse) -> Result<String>> {
        git_output(cwd, &["init", "-b", "main"])?;
        for (k, v) in [
            ("user.email", "qa@example.invalid"),
            ("user.name", "QA"),
            ("commit.gpgsign", "false"),
            ("core.hooksPath", "disabled"),
        ] {
            git_output(cwd, &["config", k, v])?;
        }
        let project: Project =
            serde_json::from_value(serde_json::json!({"name":"test","path":cwd}))?;
        let target = Target {
            checkout: cwd.into(),
            ..Default::default()
        };
        Ok(move |query| -> Result<String> {
            let op = Repo::Browse(query, 0);
            let request = Op::Repository(op.clone());
            assert!(request.passive());
            assert_eq!(request.access(), Access::Development);
            let Response::Repository(data, revision, _) = run(&project, &target, op)? else {
                bail!("Expected a repository response")
            };
            assert_eq!(revision, "");
            Ok(serde_json::from_str::<CheckoutPage>(&data)?.text)
        })
    }

    #[test]
    fn typed_history_is_passive_and_scoped_to_head() -> Result<()> {
        let legacy: State = serde_json::from_str(r#"{"parity":true}"#)?;
        assert!(!legacy.history_support);
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let cwd = root.to_str().unwrap();
        let read = passive_reader(cwd)?;
        assert!(read(Browse::BranchHistory(501)).is_err());
        let name = "one[1]";
        fs_err::write(root.join(name), "added content")?;
        git_output(cwd, &["add", "-A"])?;
        git_output(cwd, &["commit", "-m", "first"])?;
        git_output(cwd, &["commit", "--allow-empty", "-m", "second"])?;
        let snapshot: history::BranchHistory =
            serde_json::from_str(&read(Browse::BranchHistory(1))?)?;
        assert!(snapshot.has_more);
        assert_eq!(snapshot.commits.len(), 1);
        let tip = &snapshot.commits[0];
        let parent = &tip.parents[0];
        let details: history::CommitDetails =
            serde_json::from_str(&read(Browse::CommitDetails(parent.clone()))?)?;
        assert_eq!(details.files[0].path, name);
        let patch: grove_core::diff::Patch =
            serde_json::from_str(&read(Browse::CommitPatch(parent.clone(), name.into()))?)?;
        assert!(matches!(patch, grove_core::diff::Patch::Text { .. }));
        assert!(read(Browse::CommitPatch(tip.id.clone(), name.into())).is_err());
        assert!(read(Browse::CommitDetails("HEAD".into())).is_err());
        git_output(cwd, &["checkout", "--detach", parent])?;
        for query in [
            Browse::CommitDetails(tip.id.clone()),
            Browse::CommitPatch(tip.id.clone(), name.into()),
        ] {
            let err = read(query).unwrap_err();
            assert_eq!(
                err.to_string(),
                "Commit unavailable. Refresh branch history."
            );
        }
        Ok(())
    }

    #[test]
    fn working_files_include_only_checkout_scoped_categories() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("repo");
        fs_err::create_dir(&root)?;
        let _reader = passive_reader(root.to_str().unwrap())?;
        fs_err::create_dir(root.join(".grove"))?;
        let config = root.join(".grove/change-categories.json");
        fs_err::write(
            &config,
            r#"{"rules":[{"path":"src/","category":"docs","subcategory":"Examples"}]}"#,
        )?;
        fs_err::create_dir(root.join("src"))?;
        fs_err::write(root.join("src/main.rs"), "fn main() {}")?;
        let page = Browse::WorkingFiles.read(&root, 0)?;
        let decoded: CheckoutPage = serde_json::from_str(&serde_json::to_string(&page)?)?;
        let files: Vec<diff::FileChange> = serde_json::from_str(&decoded.text)?;
        let index = files
            .iter()
            .position(|file| file.path == "src/main.rs")
            .unwrap();
        assert_eq!(decoded.rows[index], ("Docs".into(), "Examples".into()));
        let classifier = decoded.classifier.unwrap();
        assert!(classifier.matches("src/main.rs", diff::ChangeGroup::Docs, Some("Examples")));
        assert_eq!(
            diff::summarize_with(&files, classifier),
            diff::summarize_checkout(root.to_str().unwrap())
        );
        #[cfg(unix)]
        {
            let outside = temp.path().join("outside");
            fs_err::rename(&config, &outside)?;
            std::os::unix::fs::symlink(outside, config)?;
            assert!(Browse::WorkingFiles.read(&root, 0)?.classifier.is_none());
        }
        Ok(())
    }

    #[test]
    fn working_diff_reads_exact_current_changes_without_authorizing_writes() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        let cwd = root.to_str().unwrap();
        let read = passive_reader(cwd)?;
        for name in ["one[1]", "one1", "untouched"] {
            fs_err::write(root.join(name), "original\n")?;
        }
        git_output(cwd, &["add", "-A"])?;
        git_output(cwd, &["commit", "-m", "first"])?;
        fs_err::write(root.join("one[1]"), "literal\n")?;
        fs_err::write(root.join("one1"), "unrelated\n")?;
        fs_err::write(root.join("new file"), "first\nsecond\n")?;
        let files: Vec<diff::FileChange> = serde_json::from_str(&read(Browse::WorkingFiles)?)?;
        assert_eq!(files.len(), 3);
        assert_eq!(files.iter().map(|f| f.added).sum::<u32>(), 4);
        assert_eq!(files.iter().map(|f| f.removed).sum::<u32>(), 2);
        let patch: diff::Patch =
            serde_json::from_str(&read(Browse::WorkingPatch("one[1]".into()))?)?;
        let diff::Patch::Text { hunks, .. } = patch else {
            bail!("Expected text changes")
        };
        assert_eq!(hunks.len(), 1);
        assert_eq!(hunks[0].lines.last().unwrap().text, "literal");
        assert!(read(Browse::WorkingPatch("untouched".into())).is_err());
        assert!(read(Browse::WorkingPatch("../outside".into())).is_err());
        fs_err::write(root.join("one[1]"), "original\n")?;
        assert!(read(Browse::WorkingPatch("one[1]".into())).is_err());
        #[cfg(unix)]
        {
            let outside = tempfile::NamedTempFile::new()?;
            std::os::unix::fs::symlink(outside.path(), root.join("link"))?;
            assert!(read(Browse::WorkingPatch("link".into())).is_err());
        }
        Ok(())
    }

    #[test]
    fn browse_keeps_utf8_and_directory_scope() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        for i in 0..=ROWS {
            fs_err::write(root.join(format!("file-{i:02}")), "")?;
        }
        let query = Browse::Directory(String::new());
        let first = query.read(root, 0)?;
        assert_eq!(first.rows.len(), ROWS);
        let last = query.read(root, first.next.unwrap())?;
        assert_eq!(last.rows.len(), 1);
        assert!(last.next.is_none());
        let full = format!("{}🪵more", "x".repeat(BYTES - 1));
        fs_err::write(root.join("data"), &full)?;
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
            fs_err::write(root.join(path), "hello")?;
        }
        let state = status(cwd)?.1;
        fs_err::write(root.join(name), "changed")?;
        assert!(Edit::Stage(name.into()).apply(root, &state).is_err());
        let state = status(cwd)?.1;
        Edit::Stage(name.into()).apply(root, &state)?;
        assert_eq!(git_result(local::inspect(root))?.staged_files, [name]);
        let undo = Edit::Unstage(name.into());
        assert!(undo.apply(root, &state).is_err());
        undo.apply(root, &status(cwd)?.1)?;
        assert_eq!(
            git_result(local::inspect(root))?.staged_files,
            [] as [String; 0]
        );
        assert!(Edit::Stage(".".into())
            .apply(root, &status(cwd)?.1)
            .is_err());
        Ok(())
    }
}
