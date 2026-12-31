//! Host-owned sessions. Only typed, explicitly authorized requests cross
//! from transport workers to the runtime owner.
// Stable wire message shared with older clients and the browser.
pub(crate) const TURN_CHANGED: &str = "Turn changed. Refresh first.";
pub(crate) mod archive;
pub(crate) mod artifacts;
pub mod attachments;
mod catalog;
pub use catalog::{ModelCatalog, ModelSettings};
mod checkout;
pub(crate) mod picker;
#[cfg(not(grove_server))]
pub(crate) use checkout::home::Snapshot as HomeGitSnapshot;
pub(crate) use checkout::{Browse, CheckoutPage, Edit};
/// Index side, side-relative hunk ordinal and digest of the exact Git patch.
pub(crate) type WorkingHunk = (bool, usize, [u8; 32]);
mod conversation;
mod dispatch;
pub(crate) use conversation::ConversationState;
pub mod client;
mod history;
#[cfg(not(grove_server))]
mod host;
pub(crate) mod interactions;
pub mod local;
pub mod service;
mod session;
pub(crate) mod suggestions;
pub(crate) use session::Command as SessionCommand;
mod activity;
pub mod invitation;
pub mod nearby;
pub mod pair_code;
mod recovery;
pub mod relay;
mod side_chat;
pub(crate) use side_chat::SideChatState;
mod terminal_frame;
mod wire;
pub(crate) mod worktrees;
use anyhow::{bail, ensure, Context as _, Result};
use futures::channel::mpsc as channel;
use grove_core::storage::{config_dir, write_atomic_private};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    net::TcpListener,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
    time::{Duration, Instant},
};
pub(crate) use terminal_frame::TerminalFrame;
pub use wire::{random, Identity, Link};
pub fn computer_name() -> String {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        std::env::var("COMPUTERNAME")
            .or_else(|_| std::env::var("HOSTNAME"))
            .ok()
            .or_else(|| fs_err::read_to_string("/etc/hostname").ok())
            .map(|s| {
                s.trim()
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(48)
                    .collect::<String>()
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Computer".into())
    })
    .clone()
}
pub fn prompt_digest(text: &str) -> [u8; 32] {
    use sha2::Digest;
    sha2::Sha256::digest(text.trim().as_bytes()).into()
}
pub const PORT: u16 = 47219;
pub(crate) fn workspace_identity(host: &str, peer: &str, workspace: u64) -> Result<String> {
    Ok(grove_core::visuals::digest(&serde_json::to_vec(&(
        host, peer, workspace,
    ))?))
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Access {
    View,
    Agents,
    Development,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Grant {
    pub workspace: u64,
    pub access: Access,
}
#[derive(Clone, Serialize, Deserialize, Default)]
pub struct Book {
    #[serde(default)]
    pub aliases: BTreeMap<String, String>,
    #[serde(default)]
    pub names: BTreeMap<String, String>,
    pub hosts: BTreeMap<String, Vec<String>>,
    pub grants: BTreeMap<String, Grant>,
}
impl Book {
    pub fn rename(&mut self, key: &str, value: &str) -> Result<()> {
        ensure!(self.hosts.contains_key(key), "Computer removed");
        let value = value.trim();
        ensure!(
            value.chars().count() <= 64 && !value.chars().any(char::is_control),
            "Use up to 64 characters on one line"
        );
        if value.is_empty() {
            self.aliases.remove(key);
        } else {
            self.aliases.insert(key.to_owned(), value.to_owned());
        }
        Ok(())
    }

    #[cfg(not(grove_server))]
    pub fn label(&self, key: &str) -> Option<&String> {
        self.aliases.get(key).or_else(|| self.names.get(key))
    }

    pub fn saved() -> Result<Self> {
        let path = config_dir()?.join("machines.json");
        if path.try_exists()? {
            Ok(serde_json::from_slice(&fs_err::read(path)?)?)
        } else {
            Ok(Self::default())
        }
    }
    pub fn load() -> Result<(Self, Identity)> {
        let root = config_dir()?;
        fs_err::create_dir_all(&root)?;
        let path = root.join("machine-key.json");
        let id = if path.try_exists()? {
            serde_json::from_slice(&fs_err::read(path)?)?
        } else {
            let id = Identity::generate()?;
            write_atomic_private(&path, &serde_json::to_vec(&id)?)?;
            id
        };
        let book = Self::saved()?;
        Ok((book, id))
    }
    pub fn save(&self) -> Result<()> {
        #[cfg(not(grove_server))]
        if local::enabled() {
            return local::save_routes(self);
        }
        Ok(write_atomic_private(
            &config_dir()?.join("machines.json"),
            &serde_json::to_vec(self)?,
        )?)
    }
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub enum Op {
    Receipt(String),
    Inspect,
    InspectDelta,
    Session(SessionCommand),
    Suggest(String),
    History {
        #[serde(default)]
        child_deltas: bool,
        base: u64,
        offset: usize,
    },
    Archive(archive::Request),
    Artifacts(artifacts::Request),
    Plan(String, artifacts::plan::Command),
    RegisterProject {
        workspace: String,
        path: String,
        name: String,
    },
    Launch(String),
    LaunchRoots(grove_core::agent::Agent, Vec<String>),
    Configure {
        model: Option<String>,
        settings: ModelSettings,
    },
    RefreshModels,
    Catalog {
        #[serde(default)]
        detailed: bool,
        #[serde(default)]
        refresh: bool,
        agent: String,
        project: String,
        checkout: String,
    },
    Start {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        roots: Vec<String>,
        #[serde(default)]
        settings: ModelSettings,
        agent: String,
        model: Option<String>,
        prompt: String,
    },
    Prompt(String),
    SideQuestion(String),
    OlderSide(usize),
    StopSideChat(String),
    // true steers, false queues. Plain Send retains the legacy Prompt shape.
    Continue(String, bool),
    Upload(usize, [u8; 32]),
    #[serde(skip)]
    Outgoing(Box<Op>, Arc<attachments::Selection>),
    Stop,
    FinishSession,
    Respond(interactions::Reply),
    Queue(u64, interactions::QueueAction),
    Approve(u64, serde_json::Value, bool),
    Answer(u64, serde_json::Value, String),
    ReplyQuestion(
        u64,
        u64,
        serde_json::Value,
        Option<grove_core::provider::QuestionAnswers>,
    ),
    Snippet {
        command: String,
        checkout: String,
        source_id: String,
        source_digest: [u8; 32],
    },
    TerminalPage(usize),
    Input(Vec<u8>),
    Resize(u16, u16),
    Script(String),
    Repository(Repo),
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub enum Repo {
    Browse(Browse, usize),
    Edit(Edit),
    Status,
    Diff,
    Stage,
    Unstage,
    Commit(String),
    Fetch,
    Pull,
    Push,
    Worktrees,
    Create(String),
    Remove,
    Files(String),
    Read(String),
    PickerBases,
    PickerInspect,
    PickerCreate(String, picker::Base),
    PickerRemove(picker::Review, bool),
}
impl Op {
    /// Passive reads do not claim control, record a receipt, or write the
    /// activity journal. Grant and generation checks still apply.
    pub(crate) fn passive(&self) -> bool {
        matches!(
            self,
            Self::Inspect
                | Self::Session(SessionCommand::ChangeMenu { .. })
                | Self::InspectDelta
                | Self::Receipt(_)
                | Self::OlderSide(_)
                | Self::Suggest(_)
                | Self::History { .. }
                | Self::TerminalPage(_)
                | Self::Repository(
                    Repo::Browse(..)
                        | Repo::Diff
                        | Repo::Status
                        | Repo::PickerBases
                        | Repo::PickerInspect
                        | Repo::Files(_)
                        | Repo::Read(_)
                )
                | Self::Archive(
                    archive::Request::List(_)
                        | archive::Request::Search(..)
                        | archive::Request::Preview(..)
                )
                | Self::Artifacts(_)
                | Self::Catalog { detailed: true, .. }
        )
    }

    pub fn access(&self) -> Access {
        match self {
            Self::Session(command) => command.access(),
            Self::History { .. }
            | Self::InspectDelta
            | Self::Inspect
            | Self::Receipt(_)
            | Self::Artifacts(_) => Access::View,
            Self::Launch(name) if name == "Codex" || name == "Claude" => Access::Agents,
            Self::Start { roots, .. } if !roots.is_empty() => Access::Development,
            Self::Configure { settings, .. } | Self::Start { settings, .. }
                if settings.needs_development() =>
            {
                Access::Development
            }
            Self::Plan(_, artifacts::plan::Command::Change(_)) => Access::Development,
            Self::Respond(reply) => reply.access(),
            Self::Archive(_)
            | Self::Queue(..)
            | Self::Plan(..)
            | Self::RefreshModels
            | Self::Configure { .. }
            | Self::Catalog { .. }
            | Self::Start { .. }
            | Self::Prompt(_)
            | Self::Continue(..)
            | Self::Upload(..)
            | Self::Outgoing(..)
            | Self::OlderSide(_)
            | Self::SideQuestion(_)
            | Self::StopSideChat(_)
            | Self::Stop
            | Self::FinishSession
            | Self::Approve(..)
            | Self::Answer(..)
            | Self::ReplyQuestion(..) => Access::Agents,
            _ => Access::Development,
        }
    }
}
#[derive(Default, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Target {
    /// Only the authenticated desktop adapter may choose a local workspace.
    /// Absent for network clients and older desktops that follow the saved default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_workspace: Option<u64>,
    pub generation: String,
    pub session: u64,
    pub project: String,
    pub checkout: String,
    /// Side chat can use another worktree already attached to this session.
    /// The ordinary conversation and every checkout operation stay on checkout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub side_checkout: Option<String>,
    pub revision: String,
    pub turn: Option<String>,
}
#[derive(Serialize, Deserialize)]
pub struct Request {
    pub target: Target,
    pub op: Op,
    pub id: String,
}
/// Host-owned presentation facts. Paths are never resolved against the controller's projects.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionCard {
    pub project: String,
    pub identity: grove_core::storage::identity::ProjectIdentity,
    pub title: String,
    pub branch: String,
    pub agent: grove_core::agent::Agent,
    pub status: String,
    pub tasks: Option<(usize, usize)>,
}
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_sidebar: Option<local::Sidebar>,
    pub parity: bool,
    pub history_support: bool,
    pub home_git: bool,
    pub draft_identity: String,
    /// Opaque, peer-scoped identities for persisted conversations only.
    pub session_identities: BTreeMap<u64, String>,
    pub workspace_identity: String,
    pub side_chat: Option<SideChatState>,
    /// Host-confirmed checkout and private history identity for Side chat.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub side_scope: Option<(String, String)>,
    pub conversation: Option<Box<ConversationState>>,
    /// Only advertised by hosts that validate scoped first prompts.
    pub scoped_start: bool,
    pub project_registration: bool,
    pub picker_support: bool,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub session_roots: BTreeMap<u64, Vec<String>>,
    pub session_cards: BTreeMap<u64, SessionCard>,
    /// Only for grant-visible sessions. Never include the desktop's cross-workspace index.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub switcher_updates: BTreeMap<u64, local::NavigationActivity>,
    pub finishable_sessions: Vec<u64>,
    pub attachment_support: bool,
    pub artifact_support: bool,
    pub artifact_revision: u64,
    pub prompt_receipts: BTreeMap<String, bool>,
    pub first_prompt: Option<[u8; 32]>,
    pub computer: String,
    pub agents: Vec<String>,
    pub detailed_catalogs: bool,
    pub dashboard_models: BTreeMap<String, grove_core::storage::DashboardModel>,
    pub models: BTreeMap<String, Vec<String>>,
    pub checkouts: BTreeMap<String, Vec<(String, String)>>,
    pub activity: BTreeMap<u64, String>,
    pub selected: u64,
    pub app_cursor: bool,
    pub generation: String,
    pub workspace: String,
    pub sessions: Vec<(u64, String, String, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub projectless_home: Option<String>,
    pub projects: Vec<String>,
    /// Host-assigned display names and symbols, keyed by the unchanged request path.
    pub project_details: BTreeMap<String, (String, grove_core::storage::identity::ProjectIdentity)>,
    pub scripts: Vec<(String, String)>,
    pub project_scripts: BTreeMap<String, Vec<(String, String)>>,
    pub text: String,
    pub terminal: bool,
    pub terminal_frame: Option<TerminalFrame>,
    pub approval: Option<(u64, serde_json::Value, String)>,
    pub question: Option<(u64, serde_json::Value, String)>,
    pub turn: Option<String>,
}
impl State {
    /// Never match by runtime ID, title or position across generations.
    pub fn recover_target(&self, previous: &State, target: &Target) -> Option<Target> {
        if previous.generation != target.generation
            || self.workspace_identity.is_empty()
            || previous.workspace_identity != self.workspace_identity
            || if target.project.is_empty() {
                self.projectless_home.as_ref() != Some(&target.checkout)
            } else {
                !self
                    .checkouts
                    .get(&target.project)?
                    .iter()
                    .any(|(path, _)| path == &target.checkout)
            }
        {
            return None;
        }
        let session = if target.session == 0 {
            0
        } else {
            let identity = previous
                .session_identities
                .get(&target.session)
                .filter(|id| !id.is_empty())?;
            let mut matches = self.sessions.iter().filter(|(id, _, cwd, project)| {
                project == &target.project
                    && cwd == &target.checkout
                    && self.session_identities.get(id) == Some(identity)
            });
            let id = matches.next()?.0;
            if matches.next().is_some() {
                return None;
            }
            id
        };
        Some(Target {
            local_workspace: target.local_workspace,
            generation: self.generation.clone(),
            session,
            project: target.project.clone(),
            checkout: target.checkout.clone(),
            ..Default::default()
        })
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub enum Response {
    SideHistory(String, usize, Vec<(String, String)>),
    TerminalPage(TerminalFrame),
    Archive(archive::Page),
    Closed(Vec<archive::Entry>, bool),
    Artifacts(artifacts::Reply),
    History(String, bool),
    Suggestions(String, Vec<String>),
    Catalog(Box<ModelCatalog>),
    Started(String, u64, String),
    State(Box<State>),
    Done(String),
    Repository(String, String, Vec<String>),
    PickerReview(picker::Review),
    PickerBases(Vec<picker::Base>),
    PickerDone(String),
    Error(String),
    Denied,
}
// Shared only within the host. The UI can invalidate an open stream while a
// checkout worker is still producing an answer.
#[derive(Clone)]
pub struct Connection {
    history: Arc<std::sync::Mutex<history::Transfer>>,
    artifacts: Arc<std::sync::Mutex<artifacts::Transfer>>,
    peer: String,
    upload: Option<Arc<attachments::Staged>>,
    id: String,
    enabled: Arc<AtomicBool>,
    sharing: Arc<AtomicBool>,
}
impl Connection {
    fn active(&self) -> bool {
        self.enabled.load(Ordering::Acquire) && self.sharing.load(Ordering::Acquire)
    }
}
pub enum Event {
    CodeAttempt(Option<String>, mpsc::Sender<Option<pair_code::Attempt>>),
    Nearby(nearby::Request),
    Finished(String, String, bool),
    Join(String, String, Connection, mpsc::Sender<Option<Grant>>),
    Call(String, Connection, Box<Request>, mpsc::Sender<Response>),
}
pub struct Listener(Arc<AtomicBool>, u16);
impl Drop for Listener {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}
impl Listener {
    pub fn start(id: Identity, direct: bool, tx: channel::Sender<Event>) -> Result<Self> {
        Self::start_on(id, direct, tx, PORT)
    }
    fn start_on(id: Identity, direct: bool, tx: channel::Sender<Event>, port: u16) -> Result<Self> {
        ensure!(
            !direct || port == PORT,
            "Direct discovery requires the standard port"
        );
        let listener = TcpListener::bind((if direct { "0.0.0.0" } else { "127.0.0.1" }, port))?;
        let bound = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;
        let running = Arc::new(AtomicBool::new(true));
        if direct && relay::configured() {
            relay::listen(id.clone(), tx.clone(), running.clone());
        }
        let live = running.clone();
        thread::spawn(move || {
            let mut workers = Vec::<thread::JoinHandle<()>>::new();
            let mut links = BTreeMap::new();
            let mut refresh = Instant::now();
            while live.load(Ordering::Acquire) {
                if direct && Instant::now() >= refresh {
                    nearby::refresh_links(&mut links);
                    refresh = Instant::now() + Duration::from_secs(5);
                }
                workers.retain(|w| !w.is_finished());
                if workers.len() < 12 {
                    if let Some((socket, _)) = std::iter::once(&listener)
                        .chain(links.values())
                        .find_map(|socket| socket.accept().ok())
                    {
                        let (id, mut tx, live) = (id.clone(), tx.clone(), live.clone());
                        workers.push(thread::spawn(move || {
                            let _ = serve(socket, &id, &mut tx, &live);
                        }));
                        continue;
                    }
                }
                thread::sleep(Duration::from_millis(75));
            }
        });
        Ok(Self(running, bound))
    }
}
fn serve(
    socket: impl wire::Stream + 'static,
    id: &Identity,
    tx: &mut channel::Sender<Event>,
    live: &Arc<AtomicBool>,
) -> Result<()> {
    let direct = socket.is_direct();
    // Accepted streams can inherit O_NONBLOCK from the discovery listener
    // (notably on macOS). The worker uses blocking, timeout-bounded records.
    if direct {
        socket.tcp()?.set_nonblocking(false)?;
    }
    let mut link = Link::handshake(socket, id, None)?;
    let code: String = link.get()?;
    ensure!(code.len() <= 64 && live.load(Ordering::Acquire));
    if code == "pair-code/1" && direct {
        return pair_code::receive(link, tx, None);
    }
    if let Some(name) = code.strip_prefix("nearby/") {
        ensure!(direct, "Nearby pairing requires a direct connection");
        let (reply, rx) = mpsc::channel();
        tx.try_send(Event::Nearby(nearby::Request {
            peer: link.peer.clone(),
            generation: None,
            canceled: None,
            name: nearby::label(name),
            number: link.compare(false)?,
            created: Instant::now(),
            reply,
        }))
        .map_err(|_| anyhow::anyhow!("Busy"))?;
        return link.put(&rx.recv_timeout(Duration::from_secs(90)).unwrap_or(false));
    }
    serve_authenticated(link, code, tx, live, None)
}

fn serve_authenticated(
    mut link: Link,
    code: String,
    tx: &mut channel::Sender<Event>,
    live: &Arc<AtomicBool>,
    local_owner: Option<&thread::Thread>,
) -> Result<()> {
    let (reply, rx) = mpsc::channel();
    let connection = Connection {
        history: Arc::default(),
        artifacts: Arc::default(),
        peer: link.peer.clone(),
        upload: None,
        id: random(),
        enabled: Arc::new(AtomicBool::new(true)),
        sharing: live.clone(),
    };
    tx.try_send(Event::Join(
        link.peer.clone(),
        code,
        connection.clone(),
        reply,
    ))
    .map_err(|_| anyhow::anyhow!("Busy"))?;
    if let Some(owner) = local_owner {
        owner.unpark();
    }
    let grant = rx.recv_timeout(Duration::from_secs(5))?;
    link.put(&grant)?;
    ensure!(grant.is_some());

    loop {
        let call: Request = if local_owner.is_some() {
            link.local_request(live)?
        } else {
            link.get()?
        };
        let mut current = connection.clone();
        let call = if matches!(call.op, Op::Upload(..)) {
            ensure!(grant.as_ref().is_some_and(|g| g.access >= Access::Agents) && current.active());
            let Some(request) = attachments::receive(
                &mut link,
                &mut current,
                call,
                &config_dir()?.join("received-files"),
            )?
            else {
                continue;
            };
            request
        } else {
            call
        };
        let repo_id = matches!(
            call.op,
            Op::Repository(_)
                | Op::Archive(archive::Request::Reopen(_))
                | Op::Catalog {
                    detailed: false,
                    ..
                }
                | Op::RefreshModels
        )
        .then(|| call.id.clone());
        let passive = call.op.passive();
        // Leave time to report a busy runtime over the same authenticated
        // connection before a remote controller's four-second poll expires.
        let timeout = if local_owner.is_none() && matches!(call.op, Op::Inspect | Op::InspectDelta)
        {
            REMOTE_INSPECTION_TIMEOUT.saturating_sub(Duration::from_secs(1))
        } else {
            HOST_REPLY_TIMEOUT
        };
        ensure!(live.load(Ordering::Acquire));
        let (reply, rx) = mpsc::channel();
        if let Err(error) = tx.try_send(Event::Call(
            link.peer.clone(),
            current,
            Box::new(call),
            reply,
        )) {
            ensure!(error.is_full() && connection.active(), "Server stopped");
            link.put(&Response::Error("The server is busy. Try again.".into()))?;
            continue;
        }
        if let Some(owner) = local_owner {
            owner.unpark();
        }
        let result = match rx.recv_timeout(timeout) {
            Err(mpsc::RecvTimeoutError::Timeout) if passive => {
                // Reject late replies before the client can observe the timeout.
                drop(rx);
                Response::Error("The server took too long to respond. Try again.".into())
            }
            result => result?,
        };
        if let Some(id) = repo_id {
            let _ = tx.try_send(Event::Finished(
                link.peer.clone(),
                id,
                !matches!(result, Response::Error(_) | Response::Denied),
            ));
        }
        ensure!(live.load(Ordering::Acquire));
        if !connection.active() {
            link.put(&Response::Denied)?;
            break;
        }
        let denied = matches!(result, Response::Denied);
        link.put_response(result)?;
        if denied {
            break;
        }
    }
    Ok(())
}
#[derive(Debug)]
struct AccessDenied;
impl std::fmt::Display for AccessDenied {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Access denied. Request a new invitation.")
    }
}
impl std::error::Error for AccessDenied {}

const HOST_REPLY_TIMEOUT: Duration = Duration::from_secs(18);
const REMOTE_INSPECTION_TIMEOUT: Duration = Duration::from_secs(4);
// Allow the local runtime its full reply window plus IPC and scheduling overhead.
const LOCAL_INSPECTION_TIMEOUT: Duration =
    HOST_REPLY_TIMEOUT.saturating_add(Duration::from_secs(2));

pub struct Client {
    local: bool,
    pub link: Link,
    pub grant: Grant,
}
impl Client {
    #[cfg(test)]
    pub fn connect(route: &str, identity: &Identity, key: &str, code: &str) -> Result<Self> {
        Self::connect_monitored(route, identity, key, code, &wire::Cancellation::default())
    }
    fn connect_monitored(
        route: &str,
        identity: &Identity,
        key: &str,
        code: &str,
        cancel: &wire::Cancellation,
    ) -> Result<Self> {
        if route == local::ROUTE && key == local::KEY && code.is_empty() {
            return local::connect(identity);
        }
        let mut link = Link::connect_monitored(route, identity, key, cancel)?;
        let grant = link
            .exchange::<Option<Grant>>(&code, Duration::from_secs(10))?
            .ok_or(AccessDenied)?;
        Ok(Self {
            link,
            grant,
            local: false,
        })
    }
    pub fn call(&mut self, req: &Request) -> Result<Response> {
        if let Op::Outgoing(op, selection) = &req.op {
            ensure!(self.grant.access >= Access::Agents);
            return attachments::transmit(&mut self.link, req, op, selection);
        }
        if !matches!(req.op, Op::Inspect | Op::InspectDelta) {
            return self.link.exchange(req, Duration::from_secs(30));
        }
        let start = Instant::now();
        let budget = if self.local {
            LOCAL_INSPECTION_TIMEOUT
        } else {
            REMOTE_INSPECTION_TIMEOUT
        };
        let result = self.link.exchange(req, budget);
        let elapsed = start.elapsed();
        if result.is_err() || elapsed >= REMOTE_INSPECTION_TIMEOUT {
            tracing::warn!(
                local = self.local,
                delta = matches!(req.op, Op::InspectDelta),
                elapsed_ms = elapsed.as_millis() as u64,
                budget_ms = budget.as_millis() as u64,
                failed = result.is_err(),
                io_kind = ?result.as_ref().err().and_then(|e| e.downcast_ref::<std::io::Error>()).map(std::io::Error::kind),
                "Slow or failed runtime inspection"
            );
        }
        result
    }
}
#[derive(Serialize, Deserialize, Clone)]
pub struct Receipt {
    pub peer: String,
    pub id: String,
    pub kind: String,
    pub outcome: String,
    pub time: u64,
}
impl Op {
    pub fn label(&self) -> &'static str {
        match self {
            Self::RegisterProject { .. } => "Add project",
            Self::Session(_) => "Update session",
            Self::Suggest(_) => "Find files",
            Self::History { .. } => "Read conversation",
            Self::Inspect | Self::InspectDelta => "Refresh",
            Self::Archive(
                archive::Request::List(_)
                | archive::Request::Search(..)
                | archive::Request::Preview(..),
            ) => "Read session history",
            Self::Archive(archive::Request::Reopen(_)) => "Reopen session",
            Self::Artifacts(_) => "Read artifacts",
            Self::Plan(
                _,
                artifacts::plan::Command::Change(artifacts::plan::ChangeAction::Publish(_)),
            ) => "Update PR description",
            Self::Plan(_, artifacts::plan::Command::Change(_)) => "Respond to change artifact",
            Self::Plan(_, artifacts::plan::Command::Annotation(_)) => "Send artifact feedback",
            Self::Plan(..) => "Respond to plan",
            Self::RefreshModels | Self::Catalog { .. } => "List models",
            Self::Configure { .. } => "Configure model",
            Self::Receipt(_) => "Check receipt",
            Self::Launch(_) | Self::LaunchRoots(..) | Self::Start { .. } => "Launch",
            Self::Prompt(_) | Self::Continue(..) => "Send message",
            Self::Upload(..) => "Upload attachments",
            Self::Outgoing(op, _) => op.label(),
            Self::Answer(..) | Self::ReplyQuestion(..) => "Send answer",
            Self::Respond(_) => "Respond to request",
            Self::Queue(..) => "Update queue",
            Self::Approve(_, _, true) => "Allow once",
            Self::Approve(..) => "Deny",
            Self::OlderSide(_) => "Load earlier Side chat",
            Self::SideQuestion(_) => "Ask in Side chat",
            Self::StopSideChat(_) => "Stop Side chat",
            Self::Stop => "Interrupt",
            Self::FinishSession => "Close session",
            Self::Script(_) => "Run script",
            Self::Snippet { .. } => "Run shell snippet",
            Self::TerminalPage(_) => "Terminal scrollback",
            Self::Input(_) => "Terminal input",
            Self::Resize(..) => "Resize terminal",
            Self::Repository(op) => match op {
                Repo::Browse(..) => "Inspect checkout",
                Repo::Edit(edit) => edit.label(),
                Repo::Status => "Status",
                Repo::Diff => "Diff",
                Repo::Files(_) => "List directory",
                Repo::Read(_) => "Read file",
                Repo::Stage => "Stage all changes",
                Repo::Unstage => "Unstage all changes",
                Repo::Commit(_) => "Commit staged changes",
                Repo::Fetch => "Fetch",
                Repo::Pull => "Pull fast-forward only",
                Repo::Push => "Push to upstream",
                Repo::Worktrees => "Worktrees",
                Repo::PickerInspect | Repo::PickerBases => "Inspect worktree",
                Repo::Create(_) | Repo::PickerCreate(..) => "Create worktree",
                Repo::Remove | Repo::PickerRemove(..) => "Remove worktree",
            },
        }
    }
    pub fn preview(&self) -> String {
        match self {
            Self::Snippet {
                command, checkout, ..
            } => format!("Run in {checkout}\n{command}"),
            Self::Launch(name) => format!("Start {name}"),
            Self::LaunchRoots(agent, roots) => format!("Start {agent:?} in {}", roots.join(", ")),
            Self::Repository(Repo::Edit(edit)) => edit.preview(),
            Self::Answer(_, _, answer) => format!("Send answer · {answer}"),
            Self::Repository(Repo::Commit(value) | Repo::Create(value)) => {
                format!("{} · {value}", self.label())
            }
            _ => self.label().into(),
        }
    }
}
pub struct Host {
    pub listener: Option<Listener>,
    pub book: Book,
    pub identity: Identity,
    pub invitation: Option<(String, Grant, Instant)>,
    connections: BTreeMap<String, Vec<std::sync::Weak<AtomicBool>>>,
    generation: String,
    pub receipts: std::collections::VecDeque<Receipt>,
    catalogs: Arc<std::sync::Mutex<BTreeMap<String, Vec<String>>>>,
    side_chats: std::cell::RefCell<side_chat::Chats>,
    submissions: attachments::Submissions,
    launches: BTreeMap<(String, String), u64>,
    controller: Option<(String, String, Instant)>,
}
impl Host {
    pub fn load() -> Result<Self> {
        let (book, identity) = Book::load()?;
        let path = config_dir()?.join("machine-activity.json");
        let receipts = if path.try_exists()? {
            serde_json::from_slice(&fs_err::read(path)?)?
        } else {
            std::collections::VecDeque::default()
        };
        Ok(Self {
            listener: None,
            identity,
            book,
            invitation: None,
            connections: BTreeMap::default(),
            generation: random(),
            receipts,
            catalogs: Arc::default(),
            side_chats: std::cell::RefCell::default(),
            submissions: attachments::Submissions::default(),
            launches: BTreeMap::default(),
            controller: None,
        })
    }
    pub fn invalidate(&mut self, peer: &str) {
        self.side_chats.get_mut().revoke(peer);
        if self.controller() == Some(peer) {
            self.release();
        }
        for flag in self.connections.remove(peer).unwrap_or_default() {
            if let Some(flag) = flag.upgrade() {
                flag.store(false, Ordering::Release);
            }
        }
    }
    pub fn join(&mut self, peer: &str, token: &str) -> Option<Grant> {
        self.listener.as_ref()?;
        if token.is_empty() {
            return self.book.grants.get(peer).cloned();
        }
        let (code, grant, time) = self.invitation.as_ref()?;
        if code != token || time.elapsed() > Duration::from_secs(300) {
            return None;
        }
        let grant = grant.clone();
        let mut book = self.book.clone();
        book.grants.insert(peer.into(), grant.clone());
        book.save().ok()?;
        self.invalidate(peer);
        self.book = book;
        self.invitation = None;
        Some(grant)
    }
    pub fn controller(&self) -> Option<&str> {
        self.controller
            .as_ref()
            .filter(|(_, _, time)| time.elapsed() < Duration::from_secs(5))
            .map(|(peer, _, _)| peer.as_str())
    }
    pub fn release(&mut self) {
        if self.listener.is_none() {
            *self.side_chats.get_mut() = side_chat::Chats::default();
        }
        self.controller = None;
    }
    pub fn authorize(&mut self, peer: &str, connection: &str, req: &Request) -> Result<Grant> {
        ensure!(self.listener.is_some(), "Sharing off");
        let grant = self.book.grants.get(peer).context("Revoked")?.clone();
        self.authorize_grant(peer, connection, req, grant)
    }
    fn authorize_grant(
        &mut self,
        peer: &str,
        connection: &str,
        req: &Request,
        grant: Grant,
    ) -> Result<Grant> {
        ensure!(
            req.target.local_workspace.is_none() || peer == local::KEY,
            "Workspace unavailable"
        );
        ensure!(grant.access >= req.op.access(), "Access denied");
        if matches!(req.op, Op::Inspect | Op::InspectDelta | Op::Receipt(_)) {
            // Passive Home monitors must never hold a control lease.
            return Ok(grant);
        }
        ensure!(
            req.target.generation == self.generation,
            "Host restarted. Refresh before acting."
        );
        if req.op.passive() {
            return Ok(grant);
        }
        if let Some((_, owner, last)) = &self.controller {
            if owner != connection && last.elapsed() < Duration::from_secs(5) {
                bail!("Another window has control. Try again in five seconds.")
            }
        }
        ensure!(req.id.len() == 43, "Invalid operation ID");
        ensure!(
            !self
                .receipts
                .iter()
                .any(|r| r.peer == peer && r.id == req.id),
            "Already dispatched. Check host state."
        );
        self.controller = Some((peer.into(), connection.into(), Instant::now()));
        self.receipts.push_back(Receipt {
            peer: peer.into(),
            id: req.id.clone(),
            kind: req.op.label().into(),
            outcome: "Outcome unknown".into(),
            time: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
        });
        if self.receipts.len() > 512 {
            self.receipts.pop_front();
        }
        Ok(grant)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    pub(super) fn host() -> Host {
        Host {
            listener: Some(Listener(Arc::new(AtomicBool::new(true)), PORT)),
            identity: Identity::generate().unwrap(),
            book: Book::default(),
            invitation: None,
            connections: BTreeMap::default(),
            generation: random(),
            receipts: std::collections::VecDeque::default(),
            catalogs: Arc::default(),
            side_chats: std::cell::RefCell::default(),
            submissions: attachments::Submissions::default(),
            launches: BTreeMap::default(),
            controller: None,
        }
    }
    #[test]
    fn archive_reads_check_grant_and_reopen_requires_control() {
        let mut h = host();
        h.book.grants.insert(
            "reader".into(),
            Grant {
                workspace: 1,
                access: Access::View,
            },
        );
        let mut request = Request {
            op: Op::Archive(archive::Request::List(0)),
            target: Target {
                generation: h.generation.clone(),
                ..Default::default()
            },
            id: random(),
        };
        assert!(h.authorize("reader", "link", &request).is_err());
        h.book.grants.get_mut("reader").unwrap().access = Access::Agents;
        h.controller = Some(("other".into(), "another".into(), Instant::now()));
        assert!(h.authorize("reader", "link", &request).is_ok());
        for read in [
            archive::Request::Search("selection".into(), 0),
            archive::Request::Preview("record".into(), 0),
        ] {
            request.op = Op::Archive(read);
            assert!(h.authorize("reader", "link", &request).is_ok());
            h.book.grants.get_mut("reader").unwrap().access = Access::View;
            assert!(h.authorize("reader", "link", &request).is_err());
            h.book.grants.get_mut("reader").unwrap().access = Access::Agents;
        }
        request.op = Op::Archive(archive::Request::Reopen("record".into()));
        assert!(h.authorize("reader", "link", &request).is_err());
        assert!(h.receipts.is_empty());
        h.controller = None;
        assert!(h.authorize("reader", "link", &request).is_ok());
        assert_eq!(h.receipts.len(), 1);
    }
    #[test]
    fn artifact_reads_check_generation_without_claiming_control() {
        let mut h = host();
        h.book.grants.insert(
            "reader".into(),
            Grant {
                workspace: 1,
                access: Access::View,
            },
        );
        let mut req = Request {
            op: Op::Artifacts(artifacts::Request::List { offset: 0 }),
            target: Target::default(),
            id: String::new(),
        };
        assert!(h.authorize("reader", "link", &req).is_err());
        req.target.generation = h.generation.clone();
        h.authorize("reader", "link", &req).unwrap();
        assert!(h.controller.is_none());
        h.controller = Some(("other".into(), "another".into(), Instant::now()));
        req.op = Op::Artifacts(artifacts::Request::Read {
            id: random(),
            offset: 0,
        });
        h.authorize("reader", "link", &req).unwrap();
        assert_eq!(h.controller.as_ref().unwrap().1, "another");
        assert!(h.receipts.is_empty());
        h.book.grants.clear();
        assert!(h.authorize("reader", "link", &req).is_err());
    }
    #[test]
    fn authorization_is_bound_to_grant_generation_and_operation() {
        let mut h = host();
        let mut req = Request {
            op: Op::Input(vec![65]),
            id: random(),
            target: Target::default(),
        };
        assert!(h.authorize("client", "link", &req).is_err());
        h.book.grants.insert(
            "client".into(),
            Grant {
                workspace: 1,
                access: Access::View,
            },
        );
        req.target.generation = h.generation.clone();
        assert!(h.authorize("client", "link", &req).is_err());
        h.book.grants.get_mut("client").unwrap().access = Access::Agents;
        assert!(h.authorize("client", "link", &req).is_err());
        req.op = Op::Start {
            roots: Vec::new(),
            settings: ModelSettings::default(),
            agent: "Claude".into(),
            model: None,
            prompt: "hello".into(),
        };
        assert_eq!(req.op.access(), Access::Agents);
        h.authorize("client", "link", &req).unwrap();
        req.id = random();
        req.op = Op::Prompt("hello".into());
        h.authorize("client", "link", &req).unwrap();
        assert!(h.authorize("client", "link", &req).is_err());
        req.id = random();
        assert!(h.authorize("client", "other", &req).is_err());
        req.target.generation = random();
        assert!(h.authorize("client", "link", &req).is_err());
        h.book.grants.clear();
        req.op = Op::Inspect;
        assert!(h.authorize("client", "link", &req).is_err());
    }
    #[test]
    #[ignore = "Requires GROVE_TEST_SSH_CONFIG with a disposable grove-local-qa alias and port 47219 free"]
    fn ssh_and_direct_share_host_identity() {
        let host = Identity::generate().unwrap();
        let id = Identity::generate().unwrap();
        let (tx, mut rx) = channel::channel(8);
        let _listener = Listener::start(host.clone(), false, tx).unwrap();
        let peer = id.public.clone();
        let worker = thread::spawn(move || {
            use futures::StreamExt;
            futures::executor::block_on(async move {
                for _ in 0..2 {
                    let Some(Event::Join(key, _, _, reply)) = rx.next().await else {
                        panic!("Missing join")
                    };
                    assert_eq!(key, peer);
                    reply
                        .send(Some(Grant {
                            workspace: 1,
                            access: Access::Development,
                        }))
                        .unwrap();
                    let Some(Event::Call(key, _, req, reply)) = rx.next().await else {
                        panic!("Missing request")
                    };
                    assert!(matches!(req.op, Op::Inspect));
                    assert_eq!(peer, key);
                    reply.send(Response::Done("ok".into())).unwrap();
                }
            });
        });
        for route in ["127.0.0.1:47219", "ssh:grove-local-qa"] {
            let mut client = Client::connect(route, &id, &host.public, "").unwrap();
            let result = client
                .call(&Request {
                    id: random(),
                    op: Op::Inspect,
                    target: Target::default(),
                })
                .unwrap();
            assert!(matches!(result,Response::Done(msg) if msg=="ok"));
        }
        worker.join().unwrap();
    }
}

#[test]
fn saved_computer_alias_is_local_to_the_key() {
    let mut book: Book = serde_json::from_str(r#"{"hosts":{"a":["addr"]},"grants":{}}"#).unwrap();
    book.rename("a", " Studio ").unwrap();
    book.names.insert("a".into(), "Host".into());
    let mut restored: Book = serde_json::from_slice(&serde_json::to_vec(&book).unwrap()).unwrap();
    assert_eq!(restored.aliases["a"], "Studio");
    assert!(restored.rename("b", "Other").is_err());
    assert!(restored.rename("a", "bad\nname").is_err());
    restored.rename("a", "").unwrap();
    assert!(restored.aliases.is_empty());
    assert_eq!(restored.names["a"], "Host");
    assert_eq!(restored.hosts["a"], ["addr"]);
}

#[cfg(test)]
#[test]
fn accepted_native_socket_waits_for_handshake_and_survives_a_slow_runtime() {
    use futures::{executor::block_on, StreamExt};
    let host = Identity::generate().unwrap();
    let pin = host.public.clone();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let tcp = std::net::TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (server, _) = listener.accept().unwrap();
    // Reproduce a BSD-style inherited nonblocking socket on all platforms.
    server.set_nonblocking(true).unwrap();
    let (mut tx, mut rx) = channel::channel(1);
    let worker = thread::spawn(move || {
        let _ = serve(server, &host, &mut tx, &Arc::new(AtomicBool::new(true)));
    });
    thread::sleep(Duration::from_millis(100));
    let mut link = Link::handshake(tcp, &Identity::generate().unwrap(), Some(&pin)).unwrap();
    link.put(&String::new()).unwrap();
    let Event::Join(_, _, _, reply) = block_on(rx.next()).unwrap() else {
        panic!()
    };
    reply
        .send(Some(Grant {
            access: Access::View,
            workspace: 1,
        }))
        .unwrap();
    assert_eq!(link.get::<Option<Grant>>().unwrap().unwrap().workspace, 1);
    let inspect = Request {
        op: Op::Inspect,
        target: Target::default(),
        id: String::new(),
    };
    link.put(&inspect).unwrap();
    let Event::Call(_, _, _, late) = block_on(rx.next()).unwrap() else {
        panic!()
    };
    assert!(matches!(
        link.get::<Response>().unwrap(),
        Response::Error(_)
    ));
    assert!(late.send(Response::State(Box::default())).is_err());
    link.put(&inspect).unwrap();
    let Event::Call(_, _, _, next) = block_on(rx.next()).unwrap() else {
        panic!()
    };
    next.send(Response::State(Box::default())).unwrap();
    assert!(matches!(
        link.get::<Response>().unwrap(),
        Response::State(_)
    ));
    drop(link);
    worker.join().unwrap();
}

#[cfg(test)]
#[test]
fn remote_inspection_still_times_out_before_five_second_reply() {
    let host = Identity::generate().unwrap();
    let pin = host.public.clone();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let route = listener.local_addr().unwrap().to_string();
    let worker = std::thread::spawn(move || {
        let mut link = Link::handshake(listener.accept().unwrap().0, &host, None).unwrap();
        let _ = link.get::<String>().unwrap();
        link.put(&Some(Grant {
            workspace: 1,
            access: Access::Agents,
        }))
        .unwrap();
        assert!(matches!(
            link.get::<Request>().unwrap().op,
            Op::InspectDelta
        ));
        std::thread::sleep(Duration::from_secs(5));
        let _ = link.put(&Response::Done("late".into()));
    });
    let mut client = Client::connect(&route, &Identity::generate().unwrap(), &pin, "").unwrap();
    let req = Request {
        op: Op::InspectDelta,
        target: Target::default(),
        id: String::new(),
    };
    let error = client
        .call(&req)
        .err()
        .expect("remote poll should time out");
    assert!(matches!(
        error.downcast_ref::<std::io::Error>().unwrap().kind(),
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
    ));
    worker.join().unwrap();
}
