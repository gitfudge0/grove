//! Host-owned desktop sessions. Only typed, explicitly authorized requests
//! cross from network workers to the GPUI thread.
mod checkout;
pub mod client;
mod host;
pub mod invitation;
pub mod nearby;
pub mod pair_code;
pub mod relay;
mod wire;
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
pub use wire::{random, Identity, Link};
pub fn computer_name() -> String {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        std::env::var("COMPUTERNAME")
            .or_else(|_| std::env::var("HOSTNAME"))
            .ok()
            .or_else(|| std::fs::read_to_string("/etc/hostname").ok())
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
    pub names: BTreeMap<String, String>,
    pub hosts: BTreeMap<String, Vec<String>>,
    pub grants: BTreeMap<String, Grant>,
}
impl Book {
    pub fn saved() -> Result<Self> {
        let path = config_dir()?.join("machines.json");
        if path.try_exists()? {
            Ok(serde_json::from_slice(&std::fs::read(path)?)?)
        } else {
            Ok(Self::default())
        }
    }
    pub fn load() -> Result<(Self, Identity)> {
        let root = config_dir()?;
        std::fs::create_dir_all(&root)?;
        let path = root.join("machine-key.json");
        let id = if path.try_exists()? {
            serde_json::from_slice(&std::fs::read(path)?)?
        } else {
            let id = Identity::generate()?;
            write_atomic_private(&path, &serde_json::to_vec(&id)?)?;
            id
        };
        let book = Self::saved()?;
        Ok((book, id))
    }
    pub fn save(&self) -> Result<()> {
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
    Launch(String),
    Catalog {
        agent: String,
        project: String,
        checkout: String,
    },
    Start {
        agent: String,
        model: Option<String>,
        prompt: String,
    },
    Prompt(String),
    Stop,
    Approve(u64, serde_json::Value, bool),
    Answer(u64, serde_json::Value, String),
    Input(Vec<u8>),
    Resize(u16, u16),
    Script(String),
    Repository(Repo),
}
#[derive(Clone, Serialize, Deserialize, Debug)]
pub enum Repo {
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
}
impl Op {
    pub fn access(&self) -> Access {
        match self {
            Self::Inspect | Self::Receipt(_) => Access::View,
            Self::Launch(name) if name == "Codex" || name == "Claude" => Access::Agents,
            Self::Catalog { .. }
            | Self::Start { .. }
            | Self::Prompt(_)
            | Self::Stop
            | Self::Approve(..)
            | Self::Answer(..) => Access::Agents,
            _ => Access::Development,
        }
    }
}
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Target {
    pub generation: String,
    pub session: u64,
    pub project: String,
    pub checkout: String,
    pub revision: String,
    pub turn: Option<String>,
}
#[derive(Serialize, Deserialize)]
pub struct Request {
    pub target: Target,
    pub op: Op,
    pub id: String,
}
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub first_prompt: Option<[u8; 32]>,
    pub computer: String,
    pub agents: Vec<String>,
    pub models: BTreeMap<String, Vec<String>>,
    pub checkouts: BTreeMap<String, Vec<(String, String)>>,
    pub activity: BTreeMap<u64, String>,
    pub selected: u64,
    pub app_cursor: bool,
    pub generation: String,
    pub workspace: String,
    pub sessions: Vec<(u64, String, String, String)>,
    pub projects: Vec<String>,
    pub scripts: Vec<(String, String)>,
    pub text: String,
    pub terminal: bool,
    pub approval: Option<(u64, serde_json::Value, String)>,
    pub question: Option<(u64, serde_json::Value, String)>,
    pub turn: Option<String>,
}
#[derive(Serialize, Deserialize, Clone)]
pub enum Response {
    Started(String, u64, String),
    State(Box<State>),
    Done(String),
    Repository(String, String, Vec<String>),
    Error(String),
    Denied,
}
// Shared only within the host. The UI can invalidate an open stream while a
// checkout worker is still producing an answer.
#[derive(Clone)]
pub struct Connection {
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
pub struct Listener(Arc<AtomicBool>);
impl Drop for Listener {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release)
    }
}
impl Listener {
    pub fn start(id: Identity, direct: bool, tx: channel::Sender<Event>) -> Result<Self> {
        let listener = TcpListener::bind((if direct { "0.0.0.0" } else { "127.0.0.1" }, PORT))?;
        listener.set_nonblocking(true)?;
        let running = Arc::new(AtomicBool::new(true));
        if direct && relay::configured() {
            relay::listen(id.clone(), tx.clone(), running.clone());
        }
        let live = running.clone();
        thread::spawn(move || {
            let mut workers = Vec::<thread::JoinHandle<()>>::new();
            while live.load(Ordering::Acquire) {
                workers.retain(|w| !w.is_finished());
                if workers.len() < 12 {
                    if let Ok((socket, _)) = listener.accept() {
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
        Ok(Self(running))
    }
}
fn serve(
    socket: impl wire::Stream + 'static,
    id: &Identity,
    tx: &mut channel::Sender<Event>,
    live: &Arc<AtomicBool>,
) -> Result<()> {
    let direct = socket.is_direct();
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
    let (reply, rx) = mpsc::channel();
    let connection = Connection {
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
    let grant = rx.recv_timeout(Duration::from_secs(5))?;
    link.put(&grant)?;
    ensure!(grant.is_some());

    loop {
        let call: Request = link.get()?;
        let repo_id =
            matches!(call.op, Op::Repository(_) | Op::Catalog { .. }).then(|| call.id.clone());
        ensure!(live.load(Ordering::Acquire));
        let (reply, rx) = mpsc::channel();
        tx.try_send(Event::Call(
            link.peer.clone(),
            connection.clone(),
            Box::new(call),
            reply,
        ))
        .map_err(|_| anyhow::anyhow!("Busy"))?;
        let result = rx.recv_timeout(Duration::from_secs(18))?;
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
        link.put(&result)?;
        if matches!(result, Response::Denied) {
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

pub struct Client {
    pub link: Link,
    pub grant: Grant,
}
impl Client {
    pub fn connect(route: &str, identity: &Identity, key: &str, code: &str) -> Result<Self> {
        let mut link = Link::connect(route, identity, key)?;
        link.put(&code)?;
        let grant = link.get::<Option<Grant>>()?.ok_or(AccessDenied)?;
        Ok(Self { link, grant })
    }
    pub fn call(&mut self, req: &Request) -> Result<Response> {
        self.link.put(req)?;
        self.link.get()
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
            Self::Inspect => "Refresh",
            Self::Catalog { .. } => "List models",
            Self::Receipt(_) => "Check receipt",
            Self::Launch(_) | Self::Start { .. } => "Launch",
            Self::Prompt(_) => "Send message",
            Self::Answer(..) => "Send answer",
            Self::Approve(_, _, true) => "Allow once",
            Self::Approve(..) => "Deny",
            Self::Stop => "Interrupt",
            Self::Script(_) => "Run script",
            Self::Input(_) => "Terminal input",
            Self::Resize(..) => "Resize terminal",
            Self::Repository(op) => match op {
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
                Repo::Create(_) => "Create worktree",
                Repo::Remove => "Remove worktree",
            },
        }
    }
    pub fn preview(&self) -> String {
        match self {
            Self::Launch(name) => format!("Start {name}"),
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
    launches: BTreeMap<(String, String), u64>,
    controller: Option<(String, String, Instant)>,
}
impl Host {
    pub fn load() -> Result<Self> {
        let (book, identity) = Book::load()?;
        let path = config_dir()?.join("machine-activity.json");
        let receipts = if path.try_exists()? {
            serde_json::from_slice(&std::fs::read(path)?)?
        } else {
            Default::default()
        };
        Ok(Self {
            listener: None,
            identity,
            book,
            invitation: None,
            connections: Default::default(),
            generation: random(),
            receipts,
            catalogs: Default::default(),
            launches: Default::default(),
            controller: None,
        })
    }
    pub fn invalidate(&mut self, peer: &str) {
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
        self.controller = None;
    }
    pub fn authorize(&mut self, peer: &str, connection: &str, req: &Request) -> Result<Grant> {
        ensure!(self.listener.is_some(), "Sharing off");
        let grant = self.book.grants.get(peer).context("Revoked")?.clone();
        ensure!(grant.access >= req.op.access(), "Access denied");
        if matches!(req.op, Op::Inspect | Op::Receipt(_)) {
            // Passive Home monitors must never hold a control lease.
            return Ok(grant);
        }
        ensure!(
            req.target.generation == self.generation,
            "Host restarted. Refresh before acting."
        );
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
    fn host() -> Host {
        Host {
            listener: Some(Listener(Arc::new(AtomicBool::new(true)))),
            identity: Identity::generate().unwrap(),
            book: Book::default(),
            invitation: None,
            connections: Default::default(),
            generation: random(),
            receipts: Default::default(),
            catalogs: Default::default(),
            launches: Default::default(),
            controller: None,
        }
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
            })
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
