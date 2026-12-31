//! One attachment batch travels immediately before its prompt on the same
//! authenticated stream. Controller paths are never part of the wire format.
use super::*;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use fs_err as fs;
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    path::{Path, PathBuf},
    sync::Mutex,
};

const MAX_FILES: usize = 256;
const MAX_BYTES: usize = 20 * 1024 * 1024;
const MAX_BODY: usize = 30 * 1024 * 1024;
const CHUNK: usize = 512 * 1024;

#[derive(Default, Debug, Clone, PartialEq)]
pub struct Selection {
    pub files: Vec<PathBuf>,
    pub images: Vec<String>,
}
impl Selection {
    pub fn empty(&self) -> bool {
        self.files.is_empty() && self.images.is_empty()
    }
}

#[derive(Serialize, Deserialize)]
struct File {
    // Components, not a path. The receiver validates each one independently.
    name: Vec<String>,
    data: Option<String>,
}
#[derive(Serialize, Deserialize)]
struct Batch<I = Vec<String>> {
    files: Vec<File>,
    images: I,
}

fn valid_component(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 255
        && !s.ends_with(['.', ' '])
        && !s.chars().any(|c| {
            c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
        && !matches!(
            s.split('.')
                .next()
                .unwrap_or_default()
                .to_ascii_uppercase()
                .as_str(),
            "CON"
                | "PRN"
                | "AUX"
                | "NUL"
                | "COM1"
                | "COM2"
                | "COM3"
                | "COM4"
                | "COM5"
                | "COM6"
                | "COM7"
                | "COM8"
                | "COM9"
                | "LPT1"
                | "LPT2"
                | "LPT3"
                | "LPT4"
                | "LPT5"
                | "LPT6"
                | "LPT7"
                | "LPT8"
                | "LPT9"
        )
}

fn collect(
    path: &Path,
    mut name: Vec<String>,
    files: &mut Vec<File>,
    remaining: &mut usize,
) -> Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_dir() && !meta.is_file() {
        ensure!(
            !name.is_empty(),
            "Only regular files and folders can be attached"
        );
        return Ok(());
    }
    let component = path
        .file_name()
        .and_then(|v| v.to_str())
        .filter(|v| valid_component(v))
        .context("Unsupported attachment name")?;
    name.push(component.to_owned());
    ensure!(
        files.len() < MAX_FILES && name.len() <= 16,
        "Attach at most 256 files and folders, up to 16 levels deep"
    );
    if meta.is_dir() {
        files.push(File {
            name: name.clone(),
            data: None,
        });
        for child in fs::read_dir(path)? {
            let child = child?;
            if child.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            collect(&child.path(), name.clone(), files, remaining)?;
        }
    } else {
        ensure!(
            meta.len() <= *remaining as u64,
            "Attach at most 20 MiB per message"
        );
        let mut bytes = Vec::new();
        let mut options = fs::OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use fs_err::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        let f = options.open(path)?;
        ensure!(f.metadata()?.is_file(), "Attachment is no longer a file");
        f.take(*remaining as u64 + 1).read_to_end(&mut bytes)?;
        *remaining = remaining
            .checked_sub(bytes.len())
            .context("Attach at most 20 MiB per message")?;
        files.push(File {
            name,
            data: Some(STANDARD.encode(bytes)),
        });
    }
    Ok(())
}

fn budget(images: &[String]) -> Result<usize> {
    grove_core::codex::validate_images(images).map_err(anyhow::Error::msg)?;
    let mut remaining = MAX_BYTES;
    for image in images {
        let (_, data) = image.split_once(',').context("Invalid image")?;
        remaining = remaining
            .checked_sub(STANDARD.decode(data)?.len())
            .context("Attach at most 20 MiB per message")?;
    }
    Ok(remaining)
}
fn pack(selection: &Selection) -> Result<Vec<u8>> {
    let mut remaining = budget(&selection.images)?;
    let mut files = Vec::new();
    let mut names = std::collections::HashSet::new();
    for path in &selection.files {
        // Strip a presentation-only trailing separator before lstat. Leaving
        // it on a symlink to a folder would otherwise follow the link.
        let leaf = path.file_name().context("Choose a named file or folder")?;
        ensure!(
            names.insert(leaf.to_string_lossy().to_lowercase()),
            "Two attachments have the same name. Rename one before sending."
        );
        let path = path.with_file_name(leaf);
        collect(&path, Vec::new(), &mut files, &mut remaining)?;
    }
    let bytes = serde_json::to_vec(&Batch {
        files,
        images: &selection.images,
    })?;
    ensure!(bytes.len() <= MAX_BODY, "Attachments too large");
    Ok(bytes)
}

pub(super) fn transmit(
    link: &mut Link,
    req: &Request,
    op: &Op,
    selection: &Selection,
) -> Result<Response> {
    let bytes = match pack(selection) {
        Ok(v) => v,
        Err(e) => {
            return Ok(Response::Error(format!(
                "Couldn't prepare attachments. {e}"
            )))
        }
    };
    link.put(&Request {
        target: req.target.clone(),
        id: req.id.clone(),
        op: Op::Upload(bytes.len(), Sha256::digest(&bytes).into()),
    })?;
    for chunk in bytes.chunks(CHUNK) {
        link.put(&STANDARD.encode(chunk))?;
    }
    link.put(&Request {
        target: req.target.clone(),
        id: req.id.clone(),
        op: op.clone(),
    })?;
    link.get()
}

#[derive(Default)]
pub(super) struct Staged {
    root: Mutex<Option<tempfile::TempDir>>,
    references: Vec<String>,
    pub images: Vec<String>,
}
impl Staged {
    pub(super) fn retain(&self) {
        if let Some(root) = self
            .root
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        {
            let _ = root.keep();
        }
    }
    pub fn prompt(&self, mut text: String) -> String {
        for path in &self.references {
            if !text.is_empty() {
                text.push('\n');
            }
            text.push('@');
            text.push_str(path);
        }
        text
    }
    // A successful channel write only dispatches the request. Keep the staging
    // guard on the host session until the actor confirms this exact submission,
    // independently of whether the controller is still polling or connected.
    #[cfg(not(grove_server))]
    pub fn track(
        &self,
        submission: u64,
        cx: &mut gpui::Context<crate::entities::codex_session::CodexSession>,
    ) {
        let mut pending = self
            .root
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if pending.is_none() {
            return;
        }
        let observer = std::rc::Rc::new(std::cell::Cell::new(None::<gpui::Subscription>));
        let stop = observer.clone();
        observer.set(Some(cx.observe_self(move |session, cx| {
            let Some(accepted) = outcome(&session.state, submission) else {
                return;
            };
            drop(stop.take());
            if let Some(root) = pending.take() {
                if accepted {
                    let _ = root.keep();
                } else {
                    cx.background_executor()
                        .spawn(async move { drop(root) })
                        .detach();
                }
            }
        })));
    }
}

pub(super) fn outcome(snapshot: &grove_core::provider::Snapshot, submission: u64) -> Option<bool> {
    if snapshot.submission_accepted(submission)
        || snapshot.queued_prompts.iter().any(|q| q.id == submission)
    {
        Some(true)
    } else if snapshot.rejected_submission == Some(submission) {
        Some(false)
    } else {
        None
    }
}

pub(super) fn unpack(bytes: &[u8], base: &Path) -> Result<Staged> {
    let batch: Batch = serde_json::from_slice(bytes)?;
    ensure!(batch.files.len() <= MAX_FILES, "Too many attachments");
    let mut remaining = budget(&batch.images)?;
    let mut staged = Staged {
        images: batch.images,
        ..Default::default()
    };
    if batch.files.is_empty() {
        return Ok(staged);
    }
    fs::create_dir_all(base)?;
    let mut builder = tempfile::Builder::new();
    builder.prefix("message-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    let root = builder.tempdir_in(base)?;
    for file in batch.files {
        ensure!(
            (1..=16).contains(&file.name.len()) && file.name.iter().all(|s| valid_component(s)),
            "Invalid attachment name"
        );
        let mut path = root.path().to_owned();
        path.extend(&file.name);
        if let Some(data) = file.data {
            use std::io::Write as _;
            let bytes = STANDARD.decode(data)?;
            remaining = remaining
                .checked_sub(bytes.len())
                .context("Attachment limit exceeded")?;
            fs::File::create_new(&path)?.write_all(&bytes)?;
        } else {
            fs::create_dir(&path)?;
        }
        if file.name.len() == 1 {
            staged
                .references
                .push(path.to_str().context("Invalid host path")?.to_owned());
        }
    }
    staged.root = Mutex::new(Some(root));
    Ok(staged)
}

pub(super) fn receive(
    link: &mut Link,
    connection: &mut Connection,
    header: Request,
    base: &Path,
) -> Result<Option<Request>> {
    let Op::Upload(size, digest) = header.op else {
        unreachable!()
    };
    ensure!((1..=MAX_BODY).contains(&size));
    let mut data = Vec::new();
    while data.len() < size {
        ensure!(connection.active());
        let chunk = STANDARD.decode(link.get::<String>()?)?;
        ensure!(chunk.len() == CHUNK.min(size - data.len()));
        data.extend(chunk);
    }
    ensure!(Sha256::digest(&data)[..] == digest);
    let req: Request = link.get()?;
    ensure!(
        matches!(req.op, Op::Start { .. } | Op::Prompt(_) | Op::Continue(..))
            && req.id == header.id
            && req.target == header.target
            && connection.active()
    );
    // Framing is complete. A filesystem rejection can safely reuse the link.
    let Ok(batch) = unpack(&data, base) else {
        link.put(&Response::Error(
            "Could not save attachments on the host. Check file names and available space.".into(),
        ))?;
        return Ok(None);
    };
    connection.upload = Some(Arc::new(batch));
    Ok(Some(req))
}

// Only the controller's operation IDs are returned. A transport receipt by
// itself does not mean that a provider accepted (or queued) a prompt.
#[derive(Clone, Default)]
pub(super) struct Submissions(Arc<Mutex<std::collections::VecDeque<Entry>>>);
struct Entry {
    peer: String,
    session: u64,
    operation: String,
    preview: Option<String>,
    file_suffix: String,
    draft: Option<[u8; 32]>,
    submission: u64,
}
pub(super) fn occupied(saved: &grove_core::provider::SavedSession) -> bool {
    !saved.draft.is_empty() || !saved.draft_images.is_empty() || saved.draft_reference.is_some()
}
pub(super) fn fingerprint(saved: &grove_core::provider::SavedSession) -> [u8; 32] {
    let mut digest = Sha256::new();
    for value in std::iter::once(&saved.draft).chain(saved.draft_images.iter()) {
        digest.update(value.len().to_be_bytes());
        digest.update(value.as_bytes());
    }
    digest.finalize().into()
}
impl Submissions {
    pub(super) fn unsettled(&self, session: u64, snap: &grove_core::provider::Snapshot) -> bool {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .filter(|entry| entry.session == session)
            .any(|entry| outcome(snap, entry.submission).is_none())
    }

    /// The authenticated desktop uses a private composer. A legacy recovery draft
    /// must survive a follow-up, but cannot prevent it. This applies only to the
    /// server's ControllerSubmit path, never to an embedded host's shared composer.
    pub fn may_send_from_controller(
        &self,
        peer: &str,
        session: u64,
        snap: &grove_core::provider::Snapshot,
    ) -> bool {
        peer == local::KEY || self.may_send(peer, session, snap)
    }

    // Only a rejected Send from this controller may replace its own unchanged
    // retry draft. A fresh upload can have different temporary host paths.
    pub fn may_send(
        &self,
        peer: &str,
        session: u64,
        snap: &grove_core::provider::Snapshot,
    ) -> bool {
        if !occupied(&snap.saved) {
            return true;
        }
        if snap.saved.draft_reference.is_some() {
            return false;
        }
        let Some(rejected) = snap.rejected_submission else {
            return false;
        };
        let digest = fingerprint(&snap.saved);
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .any(|e| {
                e.peer == peer
                    && e.session == session
                    && e.submission == rejected
                    && e.draft == Some(digest)
            })
    }

    pub fn record(
        &self,
        peer: &str,
        session: u64,
        operation: &str,
        submission: u64,
        preview: Option<String>,
        draft: Option<[u8; 32]>,
    ) {
        let mut ids = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        ids.push_back(Entry {
            peer: peer.into(),
            session,
            operation: operation.into(),
            preview,
            file_suffix: String::new(),
            submission,
            draft,
        });
        while ids.len() > 512 {
            ids.pop_front();
        }
    }
    pub fn remember_files(&self, operation: &str, suffix: String) {
        let mut ids = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(entry) = ids.back_mut().filter(|e| e.operation == operation) {
            entry.file_suffix = suffix;
        }
    }
    pub fn queue_state(
        &self,
        peer: &str,
        session: u64,
        snap: &grove_core::provider::Snapshot,
        rows: &mut [(u64, String)],
    ) -> interactions::Queue {
        let mut state = interactions::Queue::default();
        if rows.is_empty() {
            return state;
        }
        state.revision = snap.queue_revision();
        state.can_steer = snap.can_redirect_active_turn();
        state.resume = rows.len() == snap.queued_prompts.len() && snap.queue_edit.is_none();
        let ids = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut remaining = 48 * 1024;
        for (id, label) in rows {
            let Some(entry) = ids.iter().rev().find(|e| {
                e.peer == peer && e.session == session && e.submission == *id && e.preview.is_some()
            }) else {
                continue;
            };
            let Some(item) = snap.queued_prompts.iter().find(|q| q.id == *id) else {
                continue;
            };
            if snap.queue_sending.contains(id) {
                state.sending.push(*id);
            }
            if snap.queue_steering.contains(id) {
                state.steering.push(*id);
            }
            if snap.queue_uncertain.contains(id) {
                state.uncertain.push(*id);
            }
            if snap.queue_edit == Some(*id) {
                state.held = Some(*id);
            }
            let Some(text) = item.text.strip_suffix(&entry.file_suffix) else {
                continue;
            };
            let text = if entry.file_suffix.is_empty() {
                text
            } else {
                text.strip_suffix('\n').unwrap_or(text)
            };
            let Ok(encoded) = serde_json::to_vec(text) else {
                continue;
            };
            if encoded.len() > remaining {
                continue;
            }
            remaining -= encoded.len();
            text.clone_into(label);
            if !entry.file_suffix.is_empty() || !item.images.is_empty() {
                state.attached.push(*id);
            }
            if snap.queue_edit.is_none() && snap.queue_editable(*id) {
                state.editable.push(*id);
            }
        }
        state
    }

    pub fn queue_action(
        &self,
        peer: &str,
        session: u64,
        snap: &grove_core::provider::Snapshot,
        revision: u64,
        command: interactions::QueueAction,
    ) -> Result<grove_core::provider::Action> {
        use grove_core::provider::Action;
        use interactions::QueueAction;
        let mut rows = self.queued(peer, session, snap);
        let state = self.queue_state(peer, session, snap, &mut rows);
        ensure!(
            !rows.is_empty() && state.revision == revision && snap.queue_edit.is_none(),
            "Queue changed. Check the host."
        );
        let action = match command {
            QueueAction::Edit(id, mut text) if state.editable.contains(&id) => {
                let ids = self
                    .0
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                let entry = ids
                    .iter()
                    .rev()
                    .find(|e| {
                        e.peer == peer
                            && e.session == session
                            && e.submission == id
                            && e.preview.is_some()
                    })
                    .context("Queue changed")?;
                if !entry.file_suffix.is_empty() {
                    if !text.is_empty() {
                        text.push('\n');
                    }
                    text.push_str(&entry.file_suffix);
                }
                let images = snap
                    .queued_prompts
                    .iter()
                    .find(|p| p.id == id)
                    .context("Queue changed")?
                    .images
                    .clone();
                grove_core::provider::validate_prompt(&text, &images)
                    .map_err(anyhow::Error::msg)?;
                Action::SaveQueuedEdit { id, text, images }
            }
            QueueAction::Remove(id) if state.editable.contains(&id) => Action::RemoveQueued(id),
            QueueAction::Steer(id)
                if state.editable.contains(&id) && snap.can_redirect_active_turn() =>
            {
                Action::SteerQueued(id)
            }
            QueueAction::Dismiss(id) if state.uncertain.contains(&id) => {
                Action::DismissUncertainQueued(id)
            }
            QueueAction::Resume if state.resume => Action::ResumeQueue,
            _ => bail!("This queue action is unavailable. Refresh or use the host."),
        };
        Ok(Action::CheckedQueue {
            revision,
            action: Box::new(action),
        })
    }

    pub fn queued(
        &self,
        peer: &str,
        session: u64,
        snap: &grove_core::provider::Snapshot,
    ) -> Vec<(u64, String)> {
        let ids = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        snap.queued_prompts
            .iter()
            .filter_map(|q| {
                ids.iter()
                    .rev()
                    .find(|e| e.peer == peer && e.session == session && e.submission == q.id)
                    .and_then(|e| e.preview.clone())
                    .map(|text| (q.id, text))
            })
            .take(32)
            .collect()
    }
    pub fn observe(
        &self,
        peer: &str,
        session: u64,
        snap: &grove_core::provider::Snapshot,
    ) -> BTreeMap<String, bool> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .filter(|e| e.peer == peer && e.session == session)
            .filter_map(|e| outcome(snap, e.submission).map(|result| (e.operation.clone(), result)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypted_batch_spans_records_and_preserves_image_and_folder() -> Result<()> {
        let controller = tempfile::tempdir()?;
        let folder = controller.path().join("examples");
        fs::create_dir(&folder)?;
        let bytes = vec![37; 2_200_000];
        fs::write(folder.join("report.bin"), &bytes)?;
        fs::write(folder.join(".env"), "not selected")?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(folder.join(".env"), folder.join("link"))?;
        let image="data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/w8AAwMCAO+jRZkAAAAASUVORK5CYII=".to_string();
        let selected = Selection {
            files: vec![folder],
            images: vec![image.clone()],
        };
        let host = Identity::generate()?;
        let pin = host.public.clone();
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let addr = listener.local_addr()?;
        let operation = random();
        let id = operation.clone();
        let worker = thread::spawn(move || -> Result<()> {
            let mut link = Link::handshake(listener.accept()?.0, &host, None)?;
            let base = tempfile::tempdir()?;
            let mut conn = Connection {
                history: Arc::default(),
                artifacts: Arc::default(),
                id: random(),
                peer: link.peer.clone(),
                upload: None,
                enabled: Arc::new(AtomicBool::new(true)),
                sharing: Arc::new(AtomicBool::new(true)),
            };
            let header = link.get()?;
            let req = receive(&mut link, &mut conn, header, base.path())?.unwrap();
            assert_eq!(req.id, id);
            assert!(matches!(req.op,Op::Prompt(s) if s=="read"));
            let batch = conn.upload.take().unwrap();
            assert_eq!(batch.images, vec![image]);
            let path = PathBuf::from(&batch.references[0]);
            assert!(path.starts_with(base.path()));
            assert!(!path.join(".env").exists());
            assert!(!path.join("link").exists());
            assert_eq!(fs::read(path.join("report.bin"))?, bytes);
            assert_eq!(
                batch.prompt("read".into()),
                format!("read\n@{}", path.display())
            );
            drop(batch);
            assert!(!path.exists());
            link.put(&Response::Done("received".into()))
        });
        let mut link = Link::connect(&addr.to_string(), &Identity::generate()?, &pin)?;
        let req = Request {
            target: Target::default(),
            id: operation,
            op: Op::Prompt("read".into()),
        };
        assert!(
            matches!(transmit(&mut link,&req,&req.op,&selected)?,Response::Done(s) if s=="received")
        );
        worker.join().unwrap()?;
        Ok(())
    }

    #[test]
    fn invalid_names_duplicates_and_oversize_leave_no_partial_uploads() -> Result<()> {
        let base = tempfile::tempdir()?;
        for name in [
            "..",
            ".",
            "/escape",
            "C:evil",
            "a\\b",
            "NUL.txt",
            "file\nname",
            "duplicate",
        ] {
            let batch: Batch = Batch {
                images: vec![],
                files: ["duplicate", name]
                    .into_iter()
                    .map(|n| File {
                        name: vec![n.into()],
                        data: Some(STANDARD.encode("x")),
                    })
                    .collect(),
            };
            assert!(unpack(&serde_json::to_vec(&batch)?, base.path()).is_err());
            assert_eq!(fs::read_dir(base.path())?.count(), 0);
        }
        let path = base.path().join("large");
        fs::File::create(&path)?.set_len((MAX_BYTES + 1) as u64)?;
        assert!(pack(&Selection {
            files: vec![path],
            images: vec![]
        })
        .is_err());
        assert_eq!(Op::Upload(1, [0; 32]).access(), Access::Agents);
        Ok(())
    }

    #[test]
    fn remote_queue_controls_are_peer_scoped_and_reject_stale_edits() {
        use grove_core::provider::{Action, Provider, QueuedPrompt, SavedSession, Snapshot};
        use interactions::QueueAction;
        for provider in [Provider::Codex, Provider::Claude] {
            let mut snap = Snapshot::new(SavedSession::empty(
                random(),
                provider,
                "repo".into(),
                "/repo".into(),
            ));
            let ids = Submissions::default();
            ids.record("alice", 7, "a", 1, Some("old [Attachment]".into()), None);
            ids.remember_files("a", "@/private-file".into());
            ids.record("bob", 7, "b", 2, Some("private".into()), None);
            snap.queued_prompts = vec![
                QueuedPrompt {
                    id: 1,
                    text: "old\n@/private-file".into(),
                    images: vec![],
                },
                QueuedPrompt {
                    id: 2,
                    text: "private".into(),
                    images: vec![],
                },
            ];
            let revision = snap.queue_revision();
            let mut rows = ids.queued("alice", 7, &snap);
            let queue = ids.queue_state("alice", 7, &snap, &mut rows);
            assert_eq!(rows, vec![(1, "old".into())]);
            assert!(!queue.resume);
            assert_eq!(queue.attached, vec![1]);
            assert!(!queue.can_steer);
            snap.status = grove_core::provider::Status::Working;
            snap.turn_id = Some("turn".into());
            snap.can_redirect = true;
            assert!(ids.queue_state("alice", 7, &snap, &mut rows).can_steer);
            snap.compacting = true;
            assert!(!ids.queue_state("alice", 7, &snap, &mut rows).can_steer);
            snap.compacting = false;
            snap.turn_id = None;
            snap.status = grove_core::provider::Status::Idle;
            let apply = |snap: &Snapshot, cmd| ids.queue_action("alice", 7, snap, revision, cmd);
            assert!(apply(&snap, QueueAction::Remove(2)).is_err());
            assert!(apply(&snap, QueueAction::Remove(1)).is_ok());
            assert!(apply(&snap, QueueAction::Resume).is_err());
            let Action::CheckedQueue { action, .. } =
                apply(&snap, QueueAction::Edit(1, "new".into())).unwrap()
            else {
                panic!()
            };
            assert!(
                matches!(*action,Action::SaveQueuedEdit{id:1,text,..} if text=="new\n@/private-file")
            );
            snap.queued_prompts[0].text = "changed".into();
            assert!(apply(&snap, QueueAction::Remove(1)).is_err());
            snap.queued_prompts.remove(1);
            let revision = snap.queue_revision();
            assert!(ids
                .queue_action("alice", 7, &snap, revision, QueueAction::Resume)
                .is_ok());
            snap.queue_edit = Some(1);
            assert!(ids
                .queue_action(
                    "alice",
                    7,
                    &snap,
                    snap.queue_revision(),
                    QueueAction::Resume
                )
                .is_err());
        }
    }

    #[test]
    fn provider_receipts_require_matching_client_session_and_submission() {
        use grove_core::provider::{Provider, SavedSession, Snapshot};
        for provider in [Provider::Codex, Provider::Claude] {
            let mut snap = Snapshot::new(SavedSession::empty(
                random(),
                provider,
                "project".into(),
                "/checkout".into(),
            ));
            let ids = Submissions::default();
            ids.record(
                "peer",
                7,
                "operation",
                3,
                Some("Check [Attachment]".into()),
                None,
            );
            for id in [3, 4] {
                snap.queued_prompts
                    .push(grove_core::provider::QueuedPrompt {
                        id,
                        text: "private".into(),
                        images: vec![],
                    });
            }
            assert_eq!(
                ids.queued("peer", 7, &snap),
                vec![(3, "Check [Attachment]".into())]
            );
            assert_eq!(ids.queued("other", 7, &snap), [] as [(u64, String); 0]);
            snap.queued_prompts.clear();
            snap.accept_submission(4);
            assert!(ids.observe("peer", 7, &snap).is_empty());
            snap.accept_submission(3);
            assert_eq!(ids.observe("peer", 7, &snap).get("operation"), Some(&true));
            assert!(ids.observe("other", 7, &snap).is_empty());
            assert!(ids.observe("peer", 8, &snap).is_empty());
        }
    }
    #[cfg(not(grove_server))]
    #[gpui::test]
    fn staging_follows_host_submission_without_controller(cx: &mut gpui::TestAppContext) {
        use crate::entities::codex_session::CodexSession;
        use gpui::AppContext as _;
        use grove_core::provider::{Provider, QueuedPrompt, SavedSession};
        for provider in [Provider::Codex, Provider::Claude] {
            let saved =
                SavedSession::empty(random(), provider, "project".into(), "/checkout".into());
            let session = cx.new(|cx| CodexSession::draft_pending(saved, cx));
            let base = tempfile::tempdir().unwrap();
            let data = serde_json::to_vec(&Batch::<Vec<String>> {
                files: vec![File {
                    name: vec!["notes.md".into()],
                    data: Some(STANDARD.encode("draft")),
                }],
                images: vec![],
            })
            .unwrap();
            let mut paths = Vec::new();
            for id in 1..=3 {
                let staged = unpack(&data, base.path()).unwrap();
                paths.push(PathBuf::from(&staged.references[0]));
                session.update(cx, |_, cx| staged.track(id, cx));
            }
            session.update(cx, |s, cx| {
                s.state.accept_submission(123);
                cx.notify();
            });
            cx.run_until_parked();
            assert!(paths.iter().all(|p| p.exists()));
            session.update(cx, |s, cx| {
                s.state.accept_submission(1);
                s.state.queued_prompts.push(QueuedPrompt {
                    id: 2,
                    text: "example".into(),
                    images: vec![],
                });
                s.state.rejected_submission = Some(3);
                cx.notify();
            });
            cx.run_until_parked();
            assert!(!paths[2].exists());
            drop(session);
            cx.run_until_parked();
            assert!(paths[0].exists() && paths[1].exists());
        }
    }

    #[test]
    fn controller_send_after_legacy_interruption_preserves_host_protection() {
        use grove_core::provider::{Provider, SavedSession, Snapshot, Status};
        for provider in [Provider::Codex, Provider::Claude] {
            let mut snap = Snapshot::new(SavedSession::empty(
                random(),
                provider,
                "project".into(),
                "/checkout".into(),
            ));
            let ids = Submissions::default();
            ids.record(local::KEY, 7, "op", 3, None, Some(fingerprint(&snap.saved)));
            snap.rejected_submission = Some(3);
            snap.status = Status::Interrupted;
            snap.saved.draft = "interrupted prompt".into();
            // The legacy host recorded the empty fingerprint before recovery.
            assert!(!ids.may_send(local::KEY, 7, &snap));
            assert!(ids.may_send_from_controller(local::KEY, 7, &snap));
            assert!(!ids.may_send_from_controller("another-controller", 7, &snap));
            assert_eq!(snap.saved.draft, "interrupted prompt");
        }
    }

    #[test]
    fn host_draft_protection_and_remote_retry() {
        use grove_core::provider::{Provider, ReferenceDraft, SavedSession, Snapshot};
        for provider in [Provider::Codex, Provider::Claude] {
            let mut snap = Snapshot::new(SavedSession::empty(
                random(),
                provider,
                "project".into(),
                "/checkout".into(),
            ));
            let ids = Submissions::default();
            assert!(ids.may_send("a", 7, &snap));
            snap.saved.draft_reference = Some(ReferenceDraft {
                reply: String::new(),
                additional: Vec::new(),
                id: "r".into(),
                thread_id: None,
                sources: vec![],
                text: "selection".into(),
            });
            assert!(!ids.may_send("a", 7, &snap));
            snap.saved.draft_reference = None;
            snap.saved.draft_images.push("image".into());
            assert!(!ids.may_send("a", 7, &snap));
            snap.saved.draft_images.clear();
            snap.saved.draft = "retry".into();
            assert!(!ids.may_send("a", 7, &snap));
            ids.record("a", 7, "op", 3, None, Some(fingerprint(&snap.saved)));
            snap.rejected_submission = Some(3);
            assert!(ids.may_send("a", 7, &snap));
            assert!(!ids.may_send("b", 7, &snap));
            snap.saved.draft.push('!');
            assert!(!ids.may_send("a", 7, &snap));
        }
    }
    #[test]
    fn duplicate_top_level_names_fail_before_transfer() {
        let base = tempfile::tempdir().unwrap();
        let mut selected = Selection::default();
        for sub in ["a", "b"] {
            let folder = base.path().join(sub);
            fs::create_dir(&folder).unwrap();
            let file = folder.join("notes.txt");
            fs::write(&file, "data").unwrap();
            selected.files.push(file);
        }
        assert!(pack(&selected)
            .unwrap_err()
            .to_string()
            .contains("same name"));
    }
}
