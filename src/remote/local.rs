//! Same-installation IPC. The endpoint alone grants nothing. Both peers
//! must prove possession of this configuration's private machine key.
use super::*;
#[cfg(unix)]
use std::os::unix::net as ipc;
use std::{io, net::TcpStream, path::PathBuf};
#[cfg(windows)]
use uds_windows as ipc;

pub const ROUTE: &str = "grove-local:1";
pub const KEY: &str = "local-runtime";

/// Navigation metadata only. The selected workspace still owns all checkout,
/// transcript, attachment, prompt and action data in the regular snapshot.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Sidebar {
    pub workspace: u64,
    pub others: BTreeMap<u64, Vec<Row>>,
    /// Trusted local desktop only. Session ids are scoped to State::generation.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub activity: BTreeMap<u64, NavigationActivity>,
    #[serde(default)]
    pub truncated: bool,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct NavigationActivity {
    /// Conversation reset counter and successful result receipt, independent of Review.
    pub completion: Option<(u64, usize)>,
    pub preview: String,
    pub updated_at: Option<u64>,
}

/// Only the request prompt or persisted brief belongs in navigation. Never
/// copy raw commands, tool inputs, response options, drafts or transcript text.
pub(crate) fn activity_preview(state: &grove_core::provider::Snapshot) -> (String, Option<u64>) {
    // Tool and status rows can follow the last time-stamped message. Do not
    // walk an unbounded transcript for every session on every desktop poll.
    let updated_at = state
        .saved
        .items
        .iter()
        .rev()
        .take(16)
        .find_map(|item| item["groveReceivedAt"].as_u64())
        .map(|ms| ms / 1000);
    let title;
    let text: &str = if let Some(approval) = state.approvals.first() {
        title = grove_core::controls::approval_title(approval);
        approval["params"]["reason"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&title)
    } else if let Some(question) = state.questions.first().and_then(|r| r.questions.first()) {
        if question.secret {
            "Private input requested"
        } else {
            &question.text
        }
    } else if let Some(request) = state.elicitations.first() {
        &request.message
    } else if state.review_completion().is_some() {
        state
            .saved
            .session_review
            .summary
            .lines()
            .next()
            .unwrap_or_default()
    } else {
        ""
    };
    let brief: String = text.chars().take(240).collect();
    (
        brief.split_whitespace().collect::<Vec<_>>().join(" "),
        updated_at,
    )
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Row {
    pub session: u64,
    pub project: String,
    pub checkout: String,
    pub card: SessionCard,
}

// The protocol major determines compatibility. Package versions can change
// without changing the wire format. Echo the exact banner for older hosts.
const PROTOCOL: &str = "grove-ipc/1/";
pub(super) const BUILD: &str = match option_env!("GROVE_BUILD_ID") {
    Some(build) => build,
    None => "standalone",
};
const VERSION: &str = concat!("grove-ipc/1/", env!("CARGO_PKG_VERSION"));

pub fn path() -> Result<PathBuf> {
    Ok(config_dir()?.join("runtime.sock"))
}

// A failed socket call alone cannot authorize a restart. The runtime lock
// carries the generation of the managed server until an orderly shutdown.
// Never replace the locked file or publish credentials in it.
pub(super) fn record_owner(owner: &grove_runtime::Ownership, managed: Option<&str>) -> Result<()> {
    use std::io::{Seek, Write};
    let mut file = owner.file();
    file.set_len(0)?;
    if let Some(generation) = managed {
        file.rewind()?;
        write!(file, "{BUILD} {generation}")?;
    }
    Ok(())
}

#[cfg(any(not(grove_server), test))]
fn claim_stopped_owner(root: &std::path::Path, generation: &str) -> Result<bool> {
    use std::io::Read;
    let Ok(owner) = grove_runtime::Ownership::acquire(root) else {
        // The server is still running, possibly busy or replacing its socket.
        return Ok(false);
    };
    let mut marker = String::new();
    owner.file().take(256).read_to_string(&mut marker)?;
    if generation.is_empty() || marker != format!("{BUILD} {generation}") {
        return Ok(false);
    }
    // Only one window may recover this generation, even if spawning fails.
    record_owner(&owner, None)?;
    Ok(true)
}

impl wire::Stream for ipc::UnixStream {
    fn tcp(&self) -> io::Result<&TcpStream> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn deadline(&mut self, end: Option<Instant>) -> io::Result<()> {
        let timeout = end.map_or(Duration::from_secs(30), |d| {
            d.saturating_duration_since(Instant::now())
                .max(Duration::from_millis(1))
        });
        self.set_read_timeout(Some(timeout))?;
        self.set_write_timeout(Some(timeout))
    }
}

fn open(identity: &Identity) -> Result<(Link, String)> {
    let socket = ipc::UnixStream::connect(path()?)?;
    let mut link = Link::local_handshake(socket, identity, Some(&identity.public))?;
    let version: String = link.get()?;
    // Management stays available across session protocol upgrades.
    ensure!(version.starts_with("grove-ipc/"), "Unknown local service");
    Ok((link, version))
}
pub fn connect(identity: &Identity) -> Result<Client> {
    let (mut link, version) = open(identity)?;
    ensure!(
        version.starts_with(PROTOCOL),
        "Incompatible Grove session protocol"
    );
    let grant = link
        .exchange::<Option<Grant>>(&version, Duration::from_secs(5))?
        .context("Server denied access")?;
    Ok(local_client(link, grant))
}

fn local_client(link: Link, grant: Grant) -> Client {
    Client {
        link,
        grant,
        local: true,
    }
}

pub fn admin(identity: &Identity, command: Vec<String>) -> Result<String> {
    let (link, version) = open(identity)?;
    ensure!(
        version.starts_with(PROTOCOL)
            || matches!(
                command.first().map(String::as_str),
                Some("status" | "retire-if-idle" | "update-if-idle" | "update-confirmed" | "stop")
            ),
        "Incompatible Grove session protocol"
    );
    admin_request(link, command)
}

fn admin_request(mut link: Link, command: Vec<String>) -> Result<String> {
    link.put(&"admin")?;
    link.exchange_once::<Result<String, String>>(&command, Duration::from_secs(20))?
        .map_err(anyhow::Error::msg)
}

pub type Admin = (
    Vec<String>,
    mpsc::Sender<Result<String, String>>,
    mpsc::Receiver<()>,
);
pub fn listen(
    admin: mpsc::SyncSender<Admin>,
    identity: Identity,
    tx: channel::Sender<Event>,
    live: Arc<AtomicBool>,
) -> Result<()> {
    use wire::Stream;
    let path = path()?;
    // Only the owner of runtime.lock may replace a stale endpoint.
    if path.try_exists()? {
        #[cfg(unix)]
        {
            use std::os::unix::fs::FileTypeExt;
            ensure!(
                fs_err::symlink_metadata(&path)?.file_type().is_socket(),
                "Invalid IPC endpoint"
            );
        }
        fs_err::remove_file(&path)?;
    }
    let listener = ipc::UnixListener::bind(&path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs_err::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    }
    listener.set_nonblocking(true)?;
    let owner = thread::current();
    thread::spawn(move || {
        let mut workers = Vec::<thread::JoinHandle<Result<()>>>::new();
        while live.load(Ordering::Acquire) {
            workers.retain(|w| !w.is_finished());
            if workers.len() < 24 {
                if let Ok((mut stream, _)) = listener.accept() {
                    let control = admin.clone();
                    let owner = owner.clone();
                    let (mut sender, id, alive) = (tx.clone(), identity.clone(), live.clone());
                    workers.push(thread::spawn(move || {
                        stream.set_nonblocking(false)?;
                        stream.deadline(Some(Instant::now() + Duration::from_secs(5)))?;
                        let mut link = Link::local_handshake(stream, &id, None)?;
                        ensure!(link.peer == id.public, "Wrong installation");
                        link.peer = KEY.into();
                        link.put(&VERSION)?;
                        let version: String = link.get()?;
                        if version == "admin" {
                            let request: Vec<String> = link.get()?;
                            // Run shell startup on this authenticated worker so a
                            // slow profile never stalls the session owner.
                            if request == ["refresh-environment"] {
                                let result = grove_core::env_path::refresh_login_environment()
                                    .map(|()| "Refreshed".to_owned());
                                return link.put(&result);
                            }
                            let (reply, rx) = mpsc::channel();
                            let (sent, delivered) = mpsc::channel();
                            control
                                .try_send((request, reply, delivered))
                                .map_err(|_| anyhow::anyhow!("Server busy"))?;
                            owner.unpark();
                            link.put(&rx.recv_timeout(Duration::from_secs(15))?)?;
                            let _ = sent.send(());
                            return Ok(());
                        }
                        ensure!(version == VERSION, "Incompatible client");
                        link.finish_local_handshake()?;
                        serve_authenticated(link, String::new(), &mut sender, &alive, Some(&owner))
                    }));
                    continue;
                }
            }
            thread::sleep(Duration::from_millis(30));
        }
    });
    Ok(())
}

/// Only a verifier crosses authenticated IPC and the replacement child's pipe.
/// No plaintext cookies, invitations or one-use login links.
#[derive(Serialize, Deserialize)]
pub(super) struct BrowserResume {
    pub verifier: String,
    pub peer: String,
    pub name: String,
    pub grant: Grant,
    pub expires: std::time::SystemTime,
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Listeners {
    pub direct: Option<bool>,
    pub web: Option<Vec<String>>,
    #[serde(default)]
    pub browsers: Vec<BrowserResume>,
}

#[cfg(not(grove_server))]
mod desktop {
    use super::*;
    use grove_core::storage::{self, Store};
    use std::{
        process::{Command, Stdio},
        sync::{Mutex, OnceLock},
    };

    #[derive(Deserialize)]
    struct Status {
        generation: String,
        #[serde(skip)]
        compatible: bool,
        build: Option<String>,
        #[serde(default)]
        managed: bool,
        #[serde(default)]
        package_update: bool,
        #[serde(default)]
        sessions: usize,
        #[serde(default)]
        sharing: bool,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Update {
        Current,
        Deferred,
        Legacy,
        External,
    }

    static UPDATE: OnceLock<(Update, String, usize)> = OnceLock::new();

    static APPLIED: AtomicBool = AtomicBool::new(false);

    pub fn server_update() -> Update {
        if APPLIED.load(Ordering::Acquire) {
            return Update::Current;
        }
        UPDATE.get().map_or(Update::Current, |v| v.0)
    }

    fn status(identity: &Identity) -> Result<Status> {
        let (link, version) = open(identity)?;
        let mut state: Status = serde_json::from_str(&admin_request(link, vec!["status".into()])?)?;
        state.compatible = version.starts_with(PROTOCOL);
        Ok(state)
    }

    pub fn pending_sessions() -> Option<usize> {
        let (_, _, sessions) = UPDATE.get()?;
        let update = server_update();
        matches!(update, Update::Deferred | Update::Legacy).then_some(*sessions)
    }

    // The first update from an older build cannot export listener arguments.
    // Recover only known modes and exact loopback URLs, never infer TLS or
    // broaden an SSH-only listener to a network listener.
    fn previous_listeners(id: &Identity, current: &Status) -> Result<Listeners> {
        let direct = if current.sharing {
            let info: serde_json::Value =
                serde_json::from_str(&admin(id, vec!["sharing".into()])?)?;
            if info["enabled"].as_bool().context("Unknown sharing state")? {
                Some(info["direct"].as_bool().context("Unknown sharing mode")?)
            } else {
                None
            }
        } else {
            None
        };
        let web = match admin(id, vec!["web-url".into()]) {
            Ok(url) => {
                let addr = url.strip_prefix("http://")
                    .and_then(|v| v.parse::<std::net::SocketAddr>().ok())
                    .filter(|addr| addr.ip().is_loopback())
                    .context("Turn off custom web access before updating Grove, then re-enable it afterwards.")?;
                Some(vec!["web-start".into(), "--web".into(), addr.to_string()])
            }
            Err(e) if e.to_string() == "Web access disabled" => None,
            Err(e) => return Err(e),
        };
        Ok(Listeners {
            direct,
            web,
            ..Default::default()
        })
    }

    pub fn finish_update() -> Result<()> {
        let (update, generation, _) = UPDATE.get().context("No pending update")?;
        ensure!(pending_sessions().is_some(), "No pending update");
        let id = SERVER.get().context("Local server unavailable")?;
        let current = status(id)?;
        ensure!(
            current.generation == *generation
                && (current.managed || (*update == Update::Legacy && current.build.is_none())),
            "Grove has changed. Reopen the app to check for updates."
        );
        let listeners = if current.package_update {
            serde_json::from_str(&admin(
                id,
                vec!["update-confirmed".into(), generation.clone()],
            )?)?
        } else {
            let listeners = if *update == Update::Legacy {
                Listeners::default()
            } else {
                previous_listeners(id, &current)?
            };
            // Pin the stop request to a single authenticated connection before
            // rechecking the generation. A replacement cannot receive this stop.
            let (link, _) = open(id)?;
            ensure!(
                status(id)?.generation == *generation,
                "Grove changed during the update"
            );
            admin_request(link, vec!["stop".into()])?;
            listeners
        };
        start(Some(generation), listeners)?;
        APPLIED.store(true, Ordering::Release);
        Ok(())
    }

    enum Handover {
        Attach(Update),
        Replace(Listeners),
    }

    fn handover(identity: &Identity, current: &Status) -> Result<Handover> {
        use Handover::{Attach, Replace};
        let Some(build) = &current.build else {
            return Ok(Attach(Update::Legacy));
        };
        if !current.managed {
            return Ok(Attach(Update::External));
        }
        if build == BUILD || build.parse::<u128>()? > BUILD.parse::<u128>()? {
            return Ok(Attach(Update::Current));
        }
        let command = if current.package_update {
            "update-if-idle"
        } else {
            "retire-if-idle"
        };
        let response = admin(identity, vec![command.into(), current.generation.clone()])?;
        match response.as_str() {
            "deferred" => Ok(Attach(Update::Deferred)),
            "retiring" => Ok(Replace(Listeners::default())),
            _ if current.package_update => Ok(Replace(serde_json::from_str(&response)?)),
            _ => bail!("Unexpected Grove update response"),
        }
    }

    static SERVER: OnceLock<Identity> = OnceLock::new();
    static BASE: Mutex<Option<String>> = Mutex::new(None);

    pub fn enabled() -> bool {
        SERVER.get().is_some()
    }

    pub(in crate::remote) fn recover_managed(
        generation: &str,
        error: &anyhow::Error,
    ) -> Result<bool> {
        if !error.downcast_ref::<io::Error>().is_some_and(|e| {
            matches!(
                e.kind(),
                io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound
            )
        }) || server_update() != Update::Current
        {
            return Ok(false);
        }
        let Some(identity) = SERVER.get() else {
            return Ok(false);
        };
        // The first inspect can itself be interrupted after bootstrap.
        let generation = if generation.is_empty() {
            UPDATE.get().map_or("", |(_, id, _)| id.as_str())
        } else {
            generation
        };
        let root = config_dir()?;
        if !claim_stopped_owner(&root, generation)? {
            return Ok(false);
        }
        let current: Identity =
            serde_json::from_slice(&fs_err::read(root.join("machine-key.json"))?)?;
        ensure!(
            current.public == identity.public,
            "The local Grove installation changed"
        );
        // A crash loses the listener handover. Recover local conversations
        // without enabling network sharing or resubmitting a user operation.
        start(Some(generation), Listeners::default())?;
        Ok(true)
    }

    fn ready() -> Result<(Identity, Status)> {
        let key = config_dir()?.join("machine-key.json");
        let identity = serde_json::from_slice(&fs_err::read(&key)?)?;
        let current = status(&identity)?;
        Ok((identity, current))
    }

    fn start(previous: Option<&str>, listeners: Listeners) -> Result<(Identity, Status, Update)> {
        let exe = std::env::current_exe()?;
        let mut cmd = Command::new(&exe);
        cmd.args(["server", "serve", "--desktop"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        let resume = !listeners.browsers.is_empty();
        if resume {
            cmd.arg("--resume-web").stdin(Stdio::piped());
        }
        let mut child = cmd
            .spawn()
            .with_context(|| format!("Cannot start {}.", exe.display()))?;
        let pipe = child.stdin.take();
        thread::spawn(move || {
            let _ = child.wait();
        });
        if let Some(pipe) = pipe {
            serde_json::to_writer(pipe, &(&listeners.web, &listeners.browsers))?;
        }
        let until = Instant::now() + Duration::from_secs(20);
        loop {
            match ready() {
                Ok((id, current)) if Some(current.generation.as_str()) != previous => {
                    ensure!(
                        current.compatible
                            && current.managed
                            && current.build.as_deref() == Some(BUILD),
                        "A different Grove instance started during the update. Reopen Grove."
                    );
                    if let Some(direct) = listeners.direct {
                        admin(&id, vec![if direct { "share" } else { "ssh-only" }.into()])
                            .context("Grove updated but could not restore computer sharing")?;
                    }
                    if resume {
                        admin(&id, vec!["web-url".into()])
                            .context("Grove updated but could not restore web access")?;
                    } else if let Some(web) = listeners.web {
                        ensure!(
                            web.first().is_some_and(|arg| arg == "web-start"),
                            "Invalid web listener"
                        );
                        admin(&id, web)
                            .context("Grove updated but could not restore web access")?;
                    }
                    return Ok((id, current, Update::Current));
                }
                _ if Instant::now() >= until => bail!("Grove did not finish restarting"),
                _ => thread::sleep(Duration::from_millis(60)),
            }
        }
    }

    pub fn bootstrap() -> Result<()> {
        let existing = match ready() {
            Ok((id, current)) => match handover(&id, &current)? {
                Handover::Attach(update) => {
                    ensure!(current.compatible, "The local server uses a different session protocol. Finish active work and close other Grove windows before retrying. Separately managed servers need a matching update.");
                    Some((id, current, update))
                }
                Handover::Replace(listeners) => Some(start(Some(&current.generation), listeners)?),
            },
            Err(error)
                if path()?.exists()
                    && !error.chain().any(|cause| {
                        cause.downcast_ref::<io::Error>().is_some_and(|e| {
                            matches!(
                                e.kind(),
                                io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound
                            )
                        })
                    }) =>
            {
                return Err(error.context("Cannot attach to the existing Grove server"))
            }
            Err(_) => None,
        };
        let (identity, current, update) = match existing {
            Some(existing) => existing,
            None => start(None, Listeners::default())?,
        };
        let _ = UPDATE.set((update, current.generation, current.sessions));
        SERVER
            .set(identity)
            .map_err(|_| anyhow::anyhow!("Already attached"))?;
        Ok(())
    }

    pub fn manage(args: Vec<String>) -> Result<String, String> {
        let identity = SERVER.get().ok_or("Local server unavailable")?;
        admin(identity, args).map_err(|e| e.to_string())
    }

    pub fn save_routes(book: &Book) -> Result<()> {
        let id = SERVER.get().context("Not attached")?;
        admin(
            id,
            vec![
                "routes".into(),
                serde_json::to_string(&(&book.hosts, &book.names))?,
            ],
        )?;
        Ok(())
    }
    // Match the server's to_value(&rt.store) before encoding both sides of
    // the edit. Direct serialization shortens f32 values like 1.1, which
    // then compare unequal to the server's widened JSON numbers.
    fn settings_snapshot(store: &Store) -> serde_json::Result<String> {
        serde_json::to_string(&serde_json::to_value(store)?)
    }

    #[test]
    fn zoom_snapshots_match_server_numbers_at_every_step() {
        let mut previous = None;
        for step in 6..=20 {
            let store = Store {
                ui_zoom: Some(step as f32 / 10.0),
                ..Store::default()
            };
            let server = serde_json::to_value(&store).unwrap();
            let wire: serde_json::Value =
                serde_json::from_str(&settings_snapshot(&store).unwrap()).unwrap();
            assert_eq!(wire["ui_zoom"], server["ui_zoom"]);
            assert_ne!(previous.as_ref(), server.get("ui_zoom"));
            previous = Some(wire["ui_zoom"].clone());
        }
    }

    pub fn set_base(store: &Store) {
        if enabled() {
            *BASE
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = settings_snapshot(store).ok();
        }
    }
    pub fn save(store: &Store) -> storage::Result<()> {
        let Some(id) = SERVER.get() else {
            return storage::save(store);
        };
        let mut base = BASE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let next = settings_snapshot(store).map_err(storage::StoreError::Serialize)?;
        let before = base
            .as_ref()
            .ok_or_else(|| io::Error::other("Missing settings baseline"))?;
        admin(id, vec!["settings".into(), before.clone(), next.clone()])
            .map_err(io::Error::other)?;
        *base = Some(next);
        Ok(())
    }
}
#[cfg(not(grove_server))]
pub use desktop::*;

#[test]
fn recovery_requires_exclusive_ownership_and_an_unclean_matching_generation() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let owner = grove_runtime::Ownership::acquire(root)?;
    record_owner(&owner, Some("current"))?;
    assert!(!claim_stopped_owner(root, "current")?);
    drop(owner);
    assert!(!claim_stopped_owner(root, "previous")?);
    // A concurrent process launch can briefly retain the descriptor until
    // exec. As in the monitor, require exclusive ownership before restarting.
    let deadline = Instant::now() + Duration::from_secs(2);
    while !claim_stopped_owner(root, "current")? {
        assert!(
            Instant::now() < deadline,
            "the stopped generation was never released"
        );
        thread::sleep(Duration::from_millis(25));
    }
    assert!(!claim_stopped_owner(root, "current")?);
    let owner = grove_runtime::Ownership::acquire(root)?;
    record_owner(&owner, Some("next"))?;
    record_owner(&owner, None)?;
    drop(owner);
    assert!(!claim_stopped_owner(root, "next")?);
    Ok(())
}

/// A display snapshot, never a second listening endpoint in the desktop.
#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Sharing {
    pub enabled: bool,
    pub direct: bool,
    pub nearby: bool,
    pub code: Option<Code>,
    pub request: Option<Pending>,
    pub invitation: Option<(String, Grant, u64)>,
    pub book: Book,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Pending {
    pub name: String,
    pub number: String,
    pub generation: Option<String>,
}
#[derive(Serialize, Deserialize, Clone)]
pub struct Code {
    pub digits: String,
    pub remaining: u64,
    pub local: bool,
    pub exhausted: bool,
}
impl From<&pair_code::Window> for Code {
    fn from(c: &pair_code::Window) -> Self {
        Self {
            digits: c.display(),
            remaining: c.seconds(),
            local: c.local,
            exhausted: c.exhausted(),
        }
    }
}

#[cfg(unix)]
#[test]
fn admin_preserves_reply_when_server_closes_immediately() {
    let identity = Identity::generate().unwrap();
    let pin = identity.public.clone();
    let (client, server) = ipc::UnixStream::pair().unwrap();
    let worker = std::thread::spawn(move || {
        let mut link = Link::local_handshake(server, &identity, None).unwrap();
        assert_eq!(link.get::<String>().unwrap(), "admin");
        assert_eq!(link.get::<Vec<String>>().unwrap(), ["web-status"]);
        link.put(&Result::<String, String>::Err("Web access disabled".into()))
            .unwrap();
    });
    let client = Link::local_handshake(client, &Identity::generate().unwrap(), Some(&pin)).unwrap();
    let result = admin_request(client, vec!["web-status".into()]);
    worker.join().unwrap();
    assert_eq!(result.unwrap_err().to_string(), "Web access disabled");
}

#[cfg(all(test, unix))]
#[test]
fn slow_local_inspection_keeps_the_same_connection() {
    let identity = Identity::generate().unwrap();
    let pin = identity.public.clone();
    let (client, server) = ipc::UnixStream::pair().unwrap();
    let worker = std::thread::spawn(move || {
        let mut link = Link::local_handshake(server, &identity, None).unwrap();
        assert!(matches!(link.get::<Request>().unwrap().op, Op::Inspect));
        std::thread::sleep(Duration::from_secs(5));
        link.put(&Response::Done("snapshot".into())).unwrap();
        assert!(matches!(
            link.get::<Request>().unwrap().op,
            Op::InspectDelta
        ));
        link.put(&Response::Done("delta".into())).unwrap();
    });
    let link = Link::local_handshake(client, &Identity::generate().unwrap(), Some(&pin)).unwrap();
    let grant = Grant {
        workspace: 1,
        access: Access::Agents,
    };
    let mut client = local_client(link, grant);
    for (op, expected) in [(Op::Inspect, "snapshot"), (Op::InspectDelta, "delta")] {
        let req = Request {
            op,
            target: Target::default(),
            id: String::new(),
        };
        assert!(matches!(client.call(&req).unwrap(), Response::Done(s) if s == expected));
    }
    worker.join().unwrap();
}

#[test]
fn local_activity_previews_use_briefs_and_safe_request_labels() {
    use grove_core::provider::{Provider, QuestionRequest, SavedSession, Snapshot};
    use serde_json::json;
    for provider in [Provider::Codex, Provider::Claude] {
        let mut saved = SavedSession::empty(random(), provider, "demo".into(), "/demo".into());
        saved.thread_id = Some("thread-1".into());
        let mut state = Snapshot::new(saved);
        state.apply(&json!({"method":"turn/started","params":{"threadId":"thread-1","turn":{"id":"first"}}}));
        let item = json!({
            "id":"reply","type":"agentMessage","groveReceivedAt":1700000000123u64,
            "text":"Private transcript\n<grove-review-summary>Updated two files.\nVerification: Pending</grove-review-summary>"
        });
        state.apply(
            &json!({"method":"item/completed","params":{"threadId":"thread-1","item":item}}),
        );
        state.apply(&json!({"method":"turn/completed","params":{"threadId":"thread-1","turn":{"id":"first","status":"completed"}}}));
        assert!(state.live_review_completion().is_some());
        state.saved.items.push(json!({"type":"plan"}));
        assert_eq!(
            activity_preview(&state),
            ("Updated two files.".into(), Some(1700000000))
        );
        state.questions.push(
            QuestionRequest::from_codex(
                json!(1),
                &json!({"questions":[{"id":"q","question":"Which\n  file?"}]}),
            )
            .unwrap(),
        );
        assert_eq!(activity_preview(&state).0, "Which file?");
        state.questions[0].questions[0].secret = true;
        assert_eq!(activity_preview(&state).0, "Private input requested");
        state
            .approvals
            .push(json!({"params":{"reason":"✓".repeat(300)}}));
        assert_eq!(activity_preview(&state).0.chars().count(), 240);
    }
}
