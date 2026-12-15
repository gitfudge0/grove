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
const VERSION: &str = concat!("grove-ipc/1/", env!("CARGO_PKG_VERSION"));

pub fn path() -> Result<PathBuf> {
    Ok(config_dir()?.join("runtime.sock"))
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

fn open(identity: &Identity) -> Result<Link> {
    let socket = ipc::UnixStream::connect(path()?)?;
    let mut link = Link::local_handshake(socket, identity, Some(&identity.public))?;
    let version: String = link.get()?;
    ensure!(
        version == VERSION,
        "Incompatible Grove server {version}. Stop it before updating."
    );
    Ok(link)
}
pub fn connect(identity: &Identity) -> Result<Client> {
    let mut link = open(identity)?;
    let grant = link
        .exchange::<Option<Grant>>(&VERSION, Duration::from_secs(5))?
        .context("Server denied access")?;
    Ok(Client { link, grant })
}

pub fn admin(identity: &Identity, command: Vec<String>) -> Result<String> {
    let mut link = open(identity)?;
    link.put(&"admin")?;
    link.exchange::<Result<String, String>>(&command, Duration::from_secs(20))?
        .map_err(anyhow::Error::msg)
}

pub type Admin = (Vec<String>, mpsc::Sender<Result<String, String>>);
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
    thread::spawn(move || {
        let mut workers = Vec::<thread::JoinHandle<Result<()>>>::new();
        while live.load(Ordering::Acquire) {
            workers.retain(|w| !w.is_finished());
            if workers.len() < 24 {
                if let Ok((mut stream, _)) = listener.accept() {
                    let control = admin.clone();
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
                            control
                                .try_send((request, reply))
                                .map_err(|_| anyhow::anyhow!("Server busy"))?;
                            return link.put(&rx.recv_timeout(Duration::from_secs(15))?);
                        }
                        ensure!(version == VERSION, "Incompatible client");
                        serve_authenticated(link, String::new(), &mut sender, &alive)
                    }));
                    continue;
                }
            }
            thread::sleep(Duration::from_millis(30));
        }
    });
    Ok(())
}

#[cfg(not(grove_server))]
mod desktop {
    use super::*;
    use grove_core::storage::{self, Store};
    use std::{
        process::{Command, Stdio},
        sync::{Mutex, OnceLock},
    };

    static SERVER: OnceLock<Identity> = OnceLock::new();
    static BASE: Mutex<Option<String>> = Mutex::new(None);

    pub fn enabled() -> bool {
        SERVER.get().is_some()
    }

    pub fn bootstrap() -> Result<()> {
        let exe = std::env::current_exe()?;
        let key = config_dir()?.join("machine-key.json");
        let ready = || -> Result<Identity> {
            let identity = serde_json::from_slice(&fs_err::read(&key)?)?;
            admin(&identity, vec!["status".into()])?;
            Ok(identity)
        };
        let identity = match ready() {
            Ok(id) => id,
            Err(error) => {
                if path()?.exists()
                    && !error.chain().any(|cause| {
                        cause.downcast_ref::<io::Error>().is_some_and(|e| {
                            matches!(
                                e.kind(),
                                io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound
                            )
                        })
                    })
                {
                    return Err(error.context("Cannot attach to the existing Grove server"));
                }
                let mut cmd = Command::new(&exe);
                cmd.args(["server", "serve"])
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
                let mut child = cmd
                    .spawn()
                    .with_context(|| format!("Cannot start {}.", exe.display()))?;
                thread::spawn(move || {
                    let _ = child.wait();
                });
                let until = Instant::now() + Duration::from_secs(20);
                loop {
                    match ready() {
                        Ok(id) => break id,
                        Err(e) if Instant::now() >= until => {
                            return Err(e.context("Grove server did not start"))
                        }
                        _ => thread::sleep(Duration::from_millis(60)),
                    }
                }
            }
        };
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
    pub fn set_base(store: &Store) {
        if enabled() {
            *BASE.lock().unwrap_or_else(|e| e.into_inner()) = serde_json::to_string(store).ok();
        }
    }
    pub fn save(store: &Store) -> storage::Result<()> {
        let Some(id) = SERVER.get() else {
            return storage::save(store);
        };
        let mut base = BASE.lock().unwrap_or_else(|e| e.into_inner());
        let next = serde_json::to_string(store).map_err(storage::StoreError::Serialize)?;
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
