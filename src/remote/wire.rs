//! One ordered, authenticated stream per connection. Both transports pin the
//! same Noise responder key, even on a forwarded loopback connection.
use anyhow::{bail, ensure, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use serde::{de::DeserializeOwned, Serialize};
use std::{
    io::{self, Read, Write},
    net::{Shutdown, TcpListener, TcpStream, ToSocketAddrs},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, Weak},
    time::{Duration, Instant},
};

const READ_TIMEOUT: Duration = Duration::from_secs(20);
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_RECORD: usize = 2_097_152;

/// One token per route attempt. A weak reference lets a failed attempt release
/// its socket even if the supervisor has yet to collect the result.
#[derive(Clone, Default)]
pub(super) struct Cancellation(Arc<Mutex<CancelState>>);

#[derive(Default)]
struct CancelState {
    cancelled: bool,
    socket: Weak<TcpStream>,
}

impl Cancellation {
    fn state(&self) -> std::sync::MutexGuard<'_, CancelState> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub(super) fn cancel(&self) {
        let mut state = self.state();
        state.cancelled = true;
        if let Some(socket) = state.socket.upgrade() {
            let _ = socket.shutdown(Shutdown::Both);
        }
    }
    pub(super) fn cancelled(&self) -> bool {
        self.state().cancelled
    }
    pub(super) fn attach(&self, tcp: TcpStream) -> Result<TimedSocket> {
        let mut state = self.state();
        ensure!(!state.cancelled, "Connection cancelled");
        let tcp = Arc::new(tcp);
        state.socket = Arc::downgrade(&tcp);
        Ok(TimedSocket {
            tcp,
            deadline: None,
        })
    }
}

/// Enforce the same absolute deadline on every partial read and write, even
/// inside a TLS record. Per-syscall timeouts alone restart on every byte.
pub(super) struct TimedSocket {
    tcp: Arc<TcpStream>,
    deadline: Option<Instant>,
}
impl TimedSocket {
    fn remaining(end: Instant, limit: Duration) -> io::Result<Duration> {
        end.checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            .map(|d| d.min(limit))
            .ok_or_else(|| io::Error::new(io::ErrorKind::TimedOut, "Connection deadline exceeded"))
    }
}
impl Read for TimedSocket {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if let Some(end) = self.deadline {
            self.tcp
                .set_read_timeout(Some(Self::remaining(end, READ_TIMEOUT)?))?;
        }
        self.tcp.as_ref().read(buf)
    }
}
impl Write for TimedSocket {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if let Some(end) = self.deadline {
            self.tcp
                .set_write_timeout(Some(Self::remaining(end, WRITE_TIMEOUT)?))?;
        }
        self.tcp.as_ref().write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.tcp.as_ref().flush()
    }
}

fn builder() -> Result<snow::Builder<'static>> {
    Ok(snow::Builder::new(
        "Noise_IK_25519_ChaChaPoly_BLAKE2s".parse()?,
    ))
}
pub fn random() -> String {
    use ring::rand::{SecureRandom, SystemRandom};
    let mut bytes = [0; 32];
    // Never issue predictable invitation or operation tokens if the OS RNG fails.
    SystemRandom::new()
        .fill(&mut bytes)
        .unwrap_or_else(|_| panic!("OS randomness unavailable"));
    B64.encode(bytes)
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Identity {
    pub(super) secret: Vec<u8>,
    pub public: String,
}
impl Identity {
    pub fn generate() -> Result<Self> {
        let pair = builder()?.generate_keypair()?;
        Ok(Self {
            secret: pair.private.clone(),
            public: B64.encode(pair.public),
        })
    }
}
struct Tunnel(Child);
impl Drop for Tunnel {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
pub(super) trait Stream: Read + Write + Send {
    fn is_direct(&self) -> bool {
        false
    }
    fn tcp(&self) -> io::Result<&TcpStream>;
    fn deadline(&mut self, _deadline: Option<Instant>) -> io::Result<()> {
        Ok(()) // Raw accepted sockets are host-owned.
    }
}
impl Stream for TimedSocket {
    fn tcp(&self) -> io::Result<&TcpStream> {
        Ok(&self.tcp)
    }
    fn deadline(&mut self, deadline: Option<Instant>) -> io::Result<()> {
        self.deadline = deadline;
        if deadline.is_none() {
            self.tcp.set_read_timeout(Some(READ_TIMEOUT))?;
            self.tcp.set_write_timeout(Some(WRITE_TIMEOUT))?;
        }
        Ok(())
    }
}
impl Stream for TcpStream {
    fn is_direct(&self) -> bool {
        true
    }
    fn tcp(&self) -> io::Result<&TcpStream> {
        Ok(self)
    }
}
pub struct Link {
    socket: Box<dyn Stream>,
    state: snow::TransportState,
    pub peer: String,
    pub(super) binding: Vec<u8>,
    tunnel: Option<Tunnel>,
}
fn receive(s: &mut impl Read) -> Result<Vec<u8>> {
    let mut len = [0; 2];
    s.read_exact(&mut len)?;
    let mut buf = vec![0; u16::from_be_bytes(len) as usize];
    s.read_exact(&mut buf)?;
    Ok(buf)
}
fn send(s: &mut impl Write, data: &[u8]) -> Result<()> {
    s.write_all(&u16::try_from(data.len())?.to_be_bytes())?;
    s.write_all(data)?;
    Ok(())
}
impl Link {
    pub fn connect(route: &str, local: &Identity, host: &str) -> Result<Self> {
        Self::connect_monitored(route, local, host, &Cancellation::default())
    }
    pub(super) fn connect_monitored(
        route: &str,
        local: &Identity,
        host: &str,
        cancel: &Cancellation,
    ) -> Result<Self> {
        ensure!(!cancel.cancelled(), "Connection cancelled");
        if let Some(key) = route.strip_prefix("relay:") {
            let stream = super::relay::connect(key, cancel)?;
            return Self::handshake(stream, local, Some(host));
        }
        let (socket, tunnel) = if let Some(alias) = route.strip_prefix("ssh:") {
            ensure!(
                !alias.is_empty()
                    && !alias.starts_with('-')
                    && alias
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"_@.-".contains(&c)),
                "Use ssh:user@host or an SSH alias"
            );
            let port = TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
            let mut ssh = Command::new("ssh");
            #[cfg(test)]
            if let Some(config) = std::env::var_os("GROVE_TEST_SSH_CONFIG") {
                ssh.arg("-F").arg(config);
            }
            let mut tunnel = Tunnel(
                ssh.args([
                    "-N",
                    "-T",
                    "-oBatchMode=yes",
                    "-oStrictHostKeyChecking=yes",
                    "-oExitOnForwardFailure=yes",
                    "-oConnectTimeout=8",
                    "-L",
                    &format!("127.0.0.1:{port}:127.0.0.1:{}", super::PORT),
                    "--",
                    alias,
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()?,
            );
            let mut connected = None;
            let end = Instant::now() + Duration::from_secs(10);
            while Instant::now() < end {
                ensure!(!cancel.cancelled(), "Connection cancelled");
                if tunnel.0.try_wait()?.is_some() {
                    bail!("SSH failed. Verify your alias, known hosts and key agent.")
                }
                if let Ok(s) = TcpStream::connect_timeout(
                    &([127, 0, 0, 1], port).into(),
                    Duration::from_millis(100),
                ) {
                    connected = Some(s);
                    break;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            (
                connected.ok_or_else(|| anyhow::anyhow!("SSH timed out"))?,
                Some(tunnel),
            )
        } else {
            let end = Instant::now() + Duration::from_secs(5);
            let mut addresses = route
                .to_socket_addrs()?
                .take(8)
                .take_while(|_| !cancel.cancelled());
            let socket = addresses
                .find_map(|addr| {
                    let timeout = if addr.port() == super::PORT {
                        Duration::from_millis(1200)
                    } else {
                        Duration::from_secs(5)
                    };
                    TcpStream::connect_timeout(
                        &addr,
                        timeout.min(end.saturating_duration_since(Instant::now())),
                    )
                    .ok()
                })
                .ok_or_else(|| {
                    anyhow::anyhow!("Computer unreachable. Check sharing and network access.")
                })?;
            (socket, None)
        };
        let mut link = Self::handshake(cancel.attach(socket)?, local, Some(host))?;
        link.tunnel = tunnel;
        Ok(link)
    }
    pub(super) fn handshake(
        socket: impl Stream + 'static,
        local: &Identity,
        host: Option<&str>,
    ) -> Result<Self> {
        Self::handshake_with(socket, local, host, b"grove/machines/1")
    }
    pub(super) fn local_handshake(
        socket: impl Stream + 'static,
        local: &Identity,
        host: Option<&str>,
    ) -> Result<Self> {
        Self::handshake_with(socket, local, host, b"grove/local/1")
    }
    pub(super) fn handshake_with(
        mut socket: impl Stream + 'static,
        local: &Identity,
        host: Option<&str>,
        domain: &[u8],
    ) -> Result<Self> {
        if let Ok(tcp) = socket.tcp() {
            tcp.set_nodelay(true)?;
            tcp.set_read_timeout(Some(READ_TIMEOUT))?;
            tcp.set_write_timeout(Some(WRITE_TIMEOUT))?;
        }
        if host.is_some() {
            socket.deadline(Some(Instant::now() + READ_TIMEOUT))?;
        }
        let b = builder()?
            .prologue(domain)?
            .local_private_key(&local.secret)?;
        let key;
        let mut h = if let Some(pin) = host {
            key = B64.decode(pin)?;
            b.remote_public_key(&key)?.build_initiator()?
        } else {
            b.build_responder()?
        };
        let mut buf = vec![0; u16::MAX as usize];
        while !h.is_handshake_finished() {
            if h.is_my_turn() {
                let n = h.write_message(&[], &mut buf)?;
                send(&mut socket, &buf[..n])?;
            } else {
                h.read_message(&receive(&mut socket)?, &mut buf)?;
            }
        }
        if host.is_some() {
            socket.deadline(None)?;
        }
        let peer = B64.encode(
            h.get_remote_static()
                .ok_or_else(|| anyhow::anyhow!("Missing identity"))?,
        );
        Ok(Self {
            socket: Box::new(socket),
            binding: h.get_handshake_hash().to_vec(),
            state: h.into_transport_mode()?,
            peer,
            tunnel: None,
        })
    }
    // Commit before revealing either nonce so a relay cannot choose its
    // handshake or last nonce to force a match on two different links.
    pub fn compare(&mut self, client: bool) -> Result<String> {
        use sha2::{Digest, Sha256};
        let nonce = random();
        let binding = self.binding.clone();
        let commitment = |n: &str| {
            Sha256::new()
                .chain_update(&binding)
                .chain_update(n.as_bytes())
                .finalize()
                .to_vec()
        };
        let (a, b) = if client {
            self.put(&commitment(&nonce))?;
            let other: String = self.get()?;
            ensure!(other.len() == 43);
            self.put(&nonce)?;
            (nonce, other)
        } else {
            let digest: Vec<u8> = self.get()?;
            ensure!(digest.len() == 32);
            self.put(&nonce)?;
            let other: String = self.get()?;
            ensure!(other.len() == 43 && commitment(&other) == digest);
            (other, nonce)
        };
        let hash = Sha256::new()
            .chain_update(&self.binding)
            .chain_update(a)
            .chain_update(b)
            .finalize();
        Ok(format!(
            "{:06}",
            u32::from_be_bytes(hash[..4].try_into()?) % 1_000_000
        ))
    }
    pub(super) fn pairing_socket(&self) -> std::io::Result<TcpStream> {
        self.socket.tcp()?.try_clone()
    }
    pub fn wait_for_approval(&mut self) -> Result<bool> {
        self.socket
            .tcp()?
            .set_read_timeout(Some(Duration::from_secs(95)))?;
        self.get()
    }
    // The peer can close immediately after replying. On macOS, restoring
    // timeouts on that closed socket can replace the reply with EINVAL.
    pub(super) fn exchange_once<T: DeserializeOwned>(
        mut self,
        request: &impl Serialize,
        budget: Duration,
    ) -> Result<T> {
        self.socket.deadline(Some(Instant::now() + budget))?;
        self.put(request)?;
        self.get()
    }

    pub(super) fn exchange<T: DeserializeOwned>(
        &mut self,
        request: &impl Serialize,
        budget: Duration,
    ) -> Result<T> {
        self.socket.deadline(Some(Instant::now() + budget))?;
        let response = self.put(request).and_then(|()| self.get());
        // Restoring socket options on a closed peer can itself fail (EINVAL on
        // macOS). Never replace an authenticated reply or the original I/O error.
        let _ = self.socket.deadline(None);
        response
    }
    pub fn put(&mut self, record: &impl Serialize) -> Result<()> {
        self.put_bytes(&serde_json::to_vec(record)?)
    }

    /// Optional local navigation data must never crowd the current workspace
    /// off the wire. Decide before writing any part of the encrypted record.
    pub(super) fn put_response(&mut self, mut response: super::Response) -> Result<()> {
        let body = serde_json::to_vec(&response)?;
        if body.len() <= MAX_RECORD {
            return self.put_bytes(&body);
        }
        if let super::Response::State(state) = &mut response {
            if let Some(index) = state
                .local_sidebar
                .as_mut()
                .filter(|i| !i.activity.is_empty())
            {
                index.activity.clear();
                let body = serde_json::to_vec(&response)?;
                if body.len() <= MAX_RECORD {
                    return self.put_bytes(&body);
                }
            }
        }
        if let super::Response::State(state) = &mut response {
            if let Some(index) = state.local_sidebar.as_mut() {
                index.others.clear();
                index.truncated = true;
                let body = serde_json::to_vec(&response)?;
                if body.len() <= MAX_RECORD {
                    return self.put_bytes(&body);
                }
            }
            return self.put(&super::Response::Error(
                "Workspace snapshot too large".into(),
            ));
        }
        anyhow::bail!("Response too large")
    }

    fn put_bytes(&mut self, body: &[u8]) -> Result<()> {
        ensure!(body.len() <= MAX_RECORD, "Response too large");
        let mut output = vec![0; u16::MAX as usize];
        for chunk in body.chunks(60000) {
            let n = self.state.write_message(chunk, &mut output)?;
            send(&mut self.socket, &output[..n])?;
        }
        if body.len().is_multiple_of(60000) {
            let n = self.state.write_message(&[], &mut output)?;
            send(&mut self.socket, &output[..n])?;
        }
        Ok(())
    }
    pub fn get<T: DeserializeOwned>(&mut self) -> Result<T> {
        Self::read_record(&mut self.state, &mut self.socket)
    }

    pub(super) fn finish_local_handshake(&mut self) -> Result<()> {
        Ok(self.socket.deadline(None)?)
    }

    /// Only authenticated local sessions may wait indefinitely *between*
    /// requests. Never retry a partial header, frame or attachment.
    pub(super) fn local_request(&mut self, live: &super::AtomicBool) -> Result<super::Request> {
        let mut first = [0];
        loop {
            match self.socket.read_exact(&mut first) {
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                    ) && live.load(super::Ordering::Acquire) =>
                {
                    continue
                }
                result => result?,
            }
            return Self::read_record(
                &mut self.state,
                &mut first.as_slice().chain(&mut self.socket),
            );
        }
    }

    fn read_record<T: DeserializeOwned>(
        state: &mut snow::TransportState,
        reader: &mut impl Read,
    ) -> Result<T> {
        let mut body = Vec::new();
        let mut buf = vec![0; u16::MAX as usize];
        loop {
            let n = state.read_message(&receive(reader)?, &mut buf)?;
            ensure!(
                n <= 60000 && body.len() + n <= MAX_RECORD,
                "Invalid record size"
            );
            body.extend_from_slice(&buf[..n]);
            if n < 60000 {
                break;
            }
        }
        Ok(serde_json::from_slice(&body)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn idle_local_read_waits_but_a_partial_record_expires() {
        use crate::remote::{AtomicBool, Op, Request, Target};
        let (client, server) = std::os::unix::net::UnixStream::pair().unwrap();
        let id = Identity::generate().unwrap();
        let pin = id.public.clone();
        let worker = std::thread::spawn(move || {
            let mut link = Link::local_handshake(server, &id, None).unwrap();
            link.socket
                .deadline(Some(Instant::now() + Duration::from_millis(50)))
                .unwrap();
            let live = AtomicBool::new(true);
            assert!(matches!(link.local_request(&live).unwrap().op, Op::Inspect));
            link.local_request(&live).err().unwrap()
        });
        let mut link =
            Link::local_handshake(client, &Identity::generate().unwrap(), Some(&pin)).unwrap();
        std::thread::sleep(Duration::from_millis(160));
        link.put(&Request {
            target: Target::default(),
            op: Op::Inspect,
            id: String::new(),
        })
        .unwrap();
        link.socket.write_all(&[0]).unwrap();
        let error = worker.join().unwrap();
        assert!(matches!(
            error.downcast_ref::<io::Error>().unwrap().kind(),
            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
        ));
    }

    #[cfg(unix)]
    #[test]
    fn oversized_local_preview_keeps_current_state_and_stream_in_sync() {
        use crate::remote::{local, Response, SessionCard, State};
        let (client, server) = std::os::unix::net::UnixStream::pair().unwrap();
        let id = Identity::generate().unwrap();
        let pin = id.public.clone();
        let worker = std::thread::spawn(move || {
            let mut link = Link::local_handshake(server, &id, None).unwrap();
            let row = local::Row {
                session: 2,
                checkout: "/second".into(),
                project: "/second".into(),
                card: SessionCard {
                    title: "x".repeat(MAX_RECORD),
                    agent: grove_core::agent::Agent::Claude,
                    identity: grove_core::storage::identity::ProjectIdentity::for_path("/second"),
                    project: "Second".into(),
                    branch: String::new(),
                    status: "Ready".into(),
                    tasks: None,
                },
            };
            let state = State {
                workspace: "First".into(),
                local_sidebar: Some(local::Sidebar {
                    workspace: 1,
                    others: [(2, vec![row])].into(),
                    activity: std::collections::BTreeMap::default(),
                    truncated: false,
                }),
                ..Default::default()
            };
            let mut metadata_only = state.clone();
            let index = metadata_only.local_sidebar.as_mut().unwrap();
            index.others.get_mut(&2).unwrap()[0].card.title = "Second".into();
            index.activity.insert(
                2,
                local::NavigationActivity {
                    preview: "x".repeat(MAX_RECORD),
                    completion: None,
                    updated_at: None,
                },
            );
            link.put_response(Response::State(Box::new(metadata_only)))
                .unwrap();
            link.put_response(Response::State(Box::new(state))).unwrap();
            link.put_response(Response::State(Box::new(State {
                text: "x".repeat(MAX_RECORD),
                ..Default::default()
            })))
            .unwrap();
            link.put_response(Response::Done("next".into())).unwrap();
        });
        let mut link =
            Link::local_handshake(client, &Identity::generate().unwrap(), Some(&pin)).unwrap();
        let Response::State(state) = link.get::<Response>().unwrap() else {
            panic!()
        };
        assert_eq!(state.workspace, "First");
        let index = state.local_sidebar.unwrap();
        assert!(index.activity.is_empty() && !index.truncated);
        assert_eq!(index.others[&2][0].card.title, "Second");
        let Response::State(state) = link.get::<Response>().unwrap() else {
            panic!()
        };
        assert_eq!(state.workspace, "First");
        let index = state.local_sidebar.unwrap();
        assert!(index.truncated && index.others.is_empty());
        assert!(matches!(
            link.get::<Response>().unwrap(),
            Response::Error(_)
        ));
        assert!(matches!(link.get::<Response>().unwrap(), Response::Done(s) if s == "next"));
        worker.join().unwrap();
    }

    #[test]
    fn trickling_frame_cannot_extend_deadline() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut peer = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let mut socket = Cancellation::default()
            .attach(listener.accept().unwrap().0)
            .unwrap();
        peer.write_all(&[0, 100]).unwrap();
        let feeder = std::thread::spawn(move || {
            for _ in 0..100 {
                if peer.write_all(&[0]).is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        });
        let start = Instant::now();
        socket
            .deadline(Some(start + Duration::from_millis(150)))
            .unwrap();
        let error = receive(&mut socket).unwrap_err();
        assert!(matches!(
            error.downcast_ref::<io::Error>().unwrap().kind(),
            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
        ));
        assert!(start.elapsed() < Duration::from_secs(1));
        drop(socket);
        feeder.join().unwrap();
    }

    #[test]
    fn cancellation_interrupts_an_established_link() {
        let host = Identity::generate().unwrap();
        let pin = host.public.clone();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let cancel = Cancellation::default();
        let other = cancel.clone();
        let worker = std::thread::spawn(move || {
            let mut server = Link::handshake(listener.accept().unwrap().0, &host, None).unwrap();
            assert_eq!(server.get::<u8>().unwrap(), 7);
            other.cancel();
            assert!(server.get::<u8>().is_err());
        });
        let mut link = Link::connect_monitored(
            &addr.to_string(),
            &Identity::generate().unwrap(),
            &pin,
            &cancel,
        )
        .unwrap();
        let start = Instant::now();
        assert!(link.exchange::<u8>(&7u8, READ_TIMEOUT).is_err());
        assert!(start.elapsed() < Duration::from_secs(2));
        assert!(cancel.cancelled());
        worker.join().unwrap();
    }

    #[test]
    fn authenticated_chunked_round_trip() {
        let host = Identity::generate().unwrap();
        let client = Identity::generate().unwrap();
        let pin = host.public.clone();
        let peer = client.public.clone();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let worker = std::thread::spawn(move || {
            let mut link = Link::handshake(listener.accept().unwrap().0, &host, None).unwrap();
            assert_eq!(link.peer, peer);
            let number = link.compare(false).unwrap();
            link.put(&number).unwrap();
            let data: String = link.get().unwrap();
            link.put(&data).unwrap();
        });
        let mut link = Link::connect(&addr.to_string(), &client, &pin).unwrap();
        let number = link.compare(true).unwrap();
        assert_eq!(number.len(), 6);
        assert_eq!(link.get::<String>().unwrap(), number);
        let data = "x".repeat(119998);
        assert_eq!(
            link.exchange::<String>(&data, Duration::from_secs(5))
                .unwrap(),
            data
        );
        assert_eq!(
            link.socket.tcp().unwrap().read_timeout().unwrap(),
            Some(READ_TIMEOUT)
        );
        assert_eq!(
            link.socket.tcp().unwrap().write_timeout().unwrap(),
            Some(WRITE_TIMEOUT)
        );
        worker.join().unwrap();
    }
    #[test]
    fn mismatch_rejected() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let worker = std::thread::spawn(move || {
            assert!(Link::handshake(
                listener.accept().unwrap().0,
                &Identity::generate().unwrap(),
                None
            )
            .is_err());
        });
        assert!(Link::connect(
            &addr.to_string(),
            &Identity::generate().unwrap(),
            &Identity::generate().unwrap().public
        )
        .is_err());
        worker.join().unwrap();
    }
}
