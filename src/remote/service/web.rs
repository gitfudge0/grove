//! HTTP terminates here. Only authenticated, scoped calls enter the runtime.
use super::*;
use crate::speech_assets;
pub(super) use auth::Browser;
use base64::Engine;
use serde_json::json;
use std::{
    io::{self, Read, Write},
    net::{SocketAddr, TcpStream},
    sync::{atomic::AtomicU64, Mutex},
};
use tungstenite::{
    protocol::{Role, WebSocketConfig},
    Message, WebSocket,
};
mod assets;
mod auth;
mod socket;
use auth::Auth;

pub(super) struct Call {
    pub browser: Browser,
    pub event: Event,
}
#[derive(Clone)]
pub(super) struct Gateway {
    auth: Arc<Mutex<Auth>>,
    tx: mpsc::SyncSender<Call>,
    pub revision: Arc<AtomicU64>,
    live: Arc<AtomicBool>,
    origin: String,
    local: bool,
    network: bool,
    authority: String,
    pub(super) restart_args: Vec<String>,
    tls: Option<Arc<rustls::ServerConfig>>,
}

fn tls(cert: &str, key: &str) -> Result<Arc<rustls::ServerConfig>> {
    use rustls::pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer};

    let certificates = CertificateDer::pem_file_iter(cert)
        .with_context(|| format!("Opening TLS certificate chain {cert}"))?
        .collect::<Result<Vec<_>, _>>()
        .context("Reading TLS certificate chain")?;
    let key = PrivateKeyDer::from_pem_file(key)
        .with_context(|| format!("Reading TLS private key {key}"))?;
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()?
    .with_no_client_auth()
    .with_single_cert(certificates, key)?;
    Ok(Arc::new(config))
}

impl Gateway {
    pub fn start(args: &[String], tx: mpsc::SyncSender<Call>) -> Result<Self> {
        Self::resume(args, tx, Vec::new())
    }

    pub(super) fn handover(&self) -> Result<Vec<local::BrowserResume>> {
        let mut auth = self
            .auth
            .lock()
            .map_err(|_| anyhow::anyhow!("Browser authorization unavailable"))?;
        self.live.store(false, Ordering::Release);
        Ok(auth.handover())
    }

    pub(super) fn resume(
        args: &[String],
        tx: mpsc::SyncSender<Call>,
        browsers: Vec<local::BrowserResume>,
    ) -> Result<Self> {
        let value = |flag: &str| {
            args.iter()
                .position(|s| s == flag)
                .and_then(|i| args.get(i + 1))
        };
        let address: SocketAddr = value("--web").context("Specify --web IP:PORT")?.parse()?;
        let secure = match (value("--cert"), value("--key")) {
            (Some(cert), Some(key)) => Some(tls(cert, key)?),
            (None, None) if address.ip().is_loopback() => None,
            _ => bail!("Network access requires a TLS certificate and key"),
        };
        let scheme = if secure.is_some() { "https" } else { "http" };
        let listener = TcpListener::bind(address)?;
        listener.set_nonblocking(true)?;
        let bound = listener.local_addr()?;
        let origin = value("--origin")
            .cloned()
            .unwrap_or_else(|| format!("{scheme}://{bound}"));
        let url = url::Url::parse(&origin)?;
        ensure!(
            url.scheme() == scheme
                && url.origin().ascii_serialization() == origin
                && (!address.ip().is_unspecified() || value("--origin").is_some()),
            "Use an exact origin without a path"
        );
        if secure.is_none() {
            ensure!(
                url.host_str() == Some("localhost")
                    || url.host_str() == Some("127.0.0.1")
                    || url.host_str() == Some("[::1]"),
                "HTTP only on loopback"
            );
        }
        // Retain only listener configuration, never grants, pairing secrets or PEM contents.
        let mut restart_args = vec!["web-start".into(), "--web".into(), bound.to_string()];
        for flag in ["--origin", "--cert", "--key"] {
            if let Some(input) = value(flag) {
                let path = if flag == "--origin" {
                    input.clone()
                } else {
                    std::path::absolute(input)?
                        .into_os_string()
                        .into_string()
                        .map_err(|_| anyhow::anyhow!("Invalid TLS path"))?
                };
                restart_args.extend([flag.to_owned(), path]);
            }
        }
        let gateway = Self {
            restart_args,
            auth: Arc::new(Mutex::new(Auth::resume(browsers))),
            tx,
            revision: Arc::new(AtomicU64::new(1)),
            live: Arc::new(AtomicBool::new(true)),
            authority: origin[scheme.len() + 3..].to_owned(),
            // A user-specified origin can point at a reverse proxy or even
            // another service on this host. Never send a login secret there.
            local: secure.is_none()
                && bound.ip().is_loopback()
                && origin == format!("http://{bound}"),
            network: secure.is_some()
                && !bound.ip().is_loopback()
                && match url.host() {
                    Some(url::Host::Ipv4(ip)) => !(ip.is_loopback() || ip.is_unspecified()),
                    Some(url::Host::Ipv6(ip)) => !(ip.is_loopback() || ip.is_unspecified()),
                    Some(url::Host::Domain(name)) => {
                        name != "localhost" && !name.ends_with(".localhost")
                    }
                    None => false,
                },
            origin,
            tls: secure,
        };
        let server = gateway.clone();
        thread::spawn(move || {
            let mut workers = Vec::<thread::JoinHandle<()>>::new();
            while server.live.load(Ordering::Acquire) {
                workers.retain(|worker| !worker.is_finished());
                if workers.len() < 32 {
                    if let Ok((tcp, _)) = listener.accept() {
                        let server = server.clone();
                        workers.push(thread::spawn(move || {
                            let _ = server.accept(tcp);
                        }));
                        continue;
                    }
                }
                thread::sleep(Duration::from_millis(20));
            }
        });
        Ok(gateway)
    }
    pub(super) fn in_use(&self) -> bool {
        self.auth.lock().map_or(true, |mut auth| auth.in_use())
    }

    pub fn admin(&self, args: &[String], workspace: u64) -> Result<String> {
        let args = args.iter().map(String::as_str).collect::<Vec<_>>();
        if args == ["web-url"] {
            return Ok(self.origin.clone());
        }
        if args == ["web-stop"] {
            self.live.store(false, Ordering::Release);
        }
        let mut auth = self
            .auth
            .lock()
            .map_err(|_| anyhow::anyhow!("Browser authorization unavailable"))?;
        // A settings page may outlive the selected workspace. Check its
        // expected ID on the host before minting either kind of link.
        let command = match args.as_slice() {
            ["web-open" | "web-invite-details", expected] => {
                ensure!(
                    expected.parse::<u64>()? == workspace,
                    "Active workspace changed"
                );
                &args[..1]
            }
            _ => args.as_slice(),
        };
        match command {
            ["web-open"] => {
                ensure!(
                    self.local,
                    "One-click login requires a direct loopback address"
                );
                Ok(format!("{}/#open={}", self.origin, auth.launch(workspace)))
            }
            ["web-invite" | "web-invite-details"] => {
                ensure!(
                    self.network,
                    "Pairing links require a network HTTPS address"
                );
                let (code, id) = auth.challenge(workspace, true)?;
                let url = format!("{}/#pair={code}", self.origin);
                if args[0] == "web-invite-details" {
                    Ok(json!({"url":url,"id":id}).to_string())
                } else {
                    Ok(url)
                }
            }
            ["web-status"] => {
                let mut status = auth.status(workspace);
                status["origin"] = json!(self.origin);
                status["local"] = json!(self.local);
                status["network"] = json!(self.network);
                Ok(status.to_string())
            }
            _ => auth.command(&args, workspace),
        }
    }
    fn accept(&self, tcp: TcpStream) -> Result<()> {
        tcp.set_nonblocking(false)?;
        tcp.set_nodelay(true)?;
        tcp.set_read_timeout(Some(Duration::from_secs(5)))?;
        tcp.set_write_timeout(Some(Duration::from_secs(5)))?;
        let control = tcp.try_clone()?;
        if let Some(config) = &self.tls {
            self.http(
                rustls::StreamOwned::new(rustls::ServerConnection::new(config.clone())?, tcp),
                control,
            )
        } else {
            self.http(tcp, control)
        }
    }
    fn http(&self, mut stream: impl Read + Write, control: TcpStream) -> Result<()> {
        let mut input = [0u8; 16384];
        let mut len = 0;
        let deadline = Instant::now() + Duration::from_secs(6);
        let mut headers = [httparse::EMPTY_HEADER; 48];
        let mut request = httparse::Request::new(&mut headers);
        while !input[..len].windows(4).any(|w| w == b"\r\n\r\n") {
            ensure!(len < input.len() && Instant::now() < deadline);
            let n = stream.read(&mut input[len..])?;
            ensure!(n > 0);
            len += n;
        }
        let httparse::Status::Complete(head) = request.parse(&input[..len])? else {
            bail!("Incomplete request")
        };
        let field = |name: &str| -> Result<&str> {
            let mut fields = request
                .headers
                .iter()
                .filter(|h| h.name.eq_ignore_ascii_case(name));
            let value = fields.next().map_or(&[][..], |h| h.value);
            ensure!(fields.next().is_none(), "Duplicate header");
            Ok(std::str::from_utf8(value)?)
        };
        let reject =
            |s: &mut dyn Write| respond(s, "403 Forbidden", "text/plain", "Access denied", "");
        if field("host")? != self.authority
            || request.version != Some(1)
            || !field("transfer-encoding")?.is_empty()
        {
            return reject(&mut stream);
        }
        let path = request.path.unwrap_or("");
        if request.method == Some("GET") && assets::serve(&mut stream, path)? {
            return Ok(());
        }
        if field("origin")? != self.origin || !self.live.load(Ordering::Acquire) {
            return reject(&mut stream);
        }
        let secure = self.tls.is_some();
        let name = if secure {
            "__Host-grove"
        } else {
            "grove-local"
        };
        let cookies = field("cookie")?
            .split(';')
            .filter_map(|c| c.trim().split_once('='))
            .filter(|(key, _)| *key == name)
            .collect::<Vec<_>>();
        let token = if cookies.len() == 1 { cookies[0].1 } else { "" };
        // A browser may retain multiple independently approved workspace grants.
        // The opaque peer is only a selector. Each socket still requires its
        // own live token and is bound to that grant for its entire lifetime.
        let tokens = || {
            token
                .split('.')
                .filter(|t| {
                    t.len() == 43
                        && t.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
                })
                .take(16)
        };
        // Model distribution is opt-in. No audio travels through the gateway.
        if request.method == Some("POST") && path.starts_with("/speech/") {
            let authorized = {
                let mut auth = self
                    .auth
                    .lock()
                    .map_err(|_| anyhow::anyhow!("Authorization unavailable"))?;
                tokens().any(|token| {
                    auth.get(token)
                        .is_some_and(|b| b.active() && b.grant.access >= Access::Agents)
                })
            };
            if !authorized || !matches!(field("content-length")?, "" | "0") {
                return reject(&mut stream);
            }
            let kind = "application/json";
            let (result, kind) = match path {
                "/speech/catalog" => (Ok(serde_json::to_vec(&speech_assets::pinned())?), kind),
                "/speech/check" => (
                    speech_assets::check().and_then(|c| Ok(serde_json::to_vec(&c)?)),
                    kind,
                ),
                _ => {
                    let Some(file) = path.strip_prefix("/speech/file/") else {
                        return reject(&mut stream);
                    };
                    let blob = field("x-grove-download")?;
                    if blob.len() != 40 || !blob.bytes().all(|c| c.is_ascii_hexdigit()) {
                        return reject(&mut stream);
                    }
                    (
                        speech_assets::serve_file(file, blob),
                        "application/octet-stream",
                    )
                }
            };
            return match result {
                Ok(bytes) => respond_bytes(&mut stream, "200 OK", kind, &bytes, ""),
                Err(_) => respond(
                    &mut stream,
                    "503 Service Unavailable",
                    "text/plain",
                    "Speech model unavailable",
                    "",
                ),
            };
        }
        let cookie = |value: &str, age: u32| {
            format!("Set-Cookie: {name}={value}; HttpOnly; SameSite=Strict; Path=/; Max-Age={age}{}\r\n",if secure{"; Secure"}else{""})
        };
        if request.method == Some("POST") && field("content-type")? == "application/json" {
            let count = field("content-length")?.parse::<usize>()?;
            ensure!(count <= 256 && len - head <= count);
            let mut body = input[head..len].to_vec();
            body.resize(count, 0);
            stream.read_exact(&mut body[len - head..])?;
            let json = |s: &mut dyn Write, data: serde_json::Value, extra: &str| {
                respond(s, "200 OK", "application/json", &data.to_string(), extra)
            };
            let agent = field("user-agent")?;
            match path {
                "/api/v1/open" if self.local => {
                    let input: serde_json::Value = serde_json::from_slice(&body)?;
                    let mut auth = self
                        .auth
                        .lock()
                        .map_err(|_| anyhow::anyhow!("Browser authorization unavailable"))?;
                    if let Ok(session) = auth.redeem(
                        input["secret"].as_str().unwrap_or_default(),
                        agent,
                        tokens().next().unwrap_or_default(),
                    ) {
                        let mut bundle = vec![session.as_str()];
                        bundle.extend(tokens().skip(1).filter(|t| auth.get(t).is_some()));
                        drop(auth);
                        return json(&mut stream, json!({}), &cookie(&bundle.join("."), 28800));
                    }
                }
                "/api/v1/pair" => {
                    let input: serde_json::Value = serde_json::from_slice(&body)?;
                    let result = {
                        let mut auth = self
                            .auth
                            .lock()
                            .map_err(|_| anyhow::anyhow!("Browser authorization unavailable"))?;
                        let pair = auth.begin(input["code"].as_str().unwrap_or_default(), agent);
                        pair.map(|(mut session, number)| {
                            for previous in tokens() {
                                if input["add"] == true {
                                    if auth.get(previous).is_some() {
                                        session.push('.');
                                        session.push_str(previous);
                                    }
                                } else {
                                    auth.logout(previous);
                                }
                            }
                            (session, number)
                        })
                    };
                    if let Ok((session, number)) = result {
                        return json(
                            &mut stream,
                            json!({"number":number}),
                            &cookie(&session, 28800),
                        );
                    }
                }
                "/api/v1/session" => {
                    let mut auth = self
                        .auth
                        .lock()
                        .map_err(|_| anyhow::anyhow!("Browser authorization unavailable"))?;
                    let input: serde_json::Value = serde_json::from_slice(&body)?;
                    let peer = input["peer"].as_str();
                    let grants = tokens().filter_map(|t| auth.get(t)).collect::<Vec<_>>();
                    let first = tokens().next().and_then(|t| auth.get(t));
                    let waiting =
                        peer.is_none() && tokens().next().is_some_and(|t| auth.waiting(t));
                    drop(auth);
                    if waiting {
                        return json(&mut stream, json!({"waiting":true}), "");
                    }
                    let describe = |s: &Browser| json!({"access":s.grant.access,"peer":s.peer,"workspace":s.grant.workspace});
                    let selected = match peer {
                        Some(id) => grants.iter().find(|s| s.peer == id),
                        None if input["pairing"] == true => grants
                            .first()
                            .filter(|s| first.is_some_and(|b| b.peer == s.peer)),
                        None => grants.first(),
                    };
                    if let Some(session) = selected {
                        let mut data = describe(session);
                        data["grants"] = grants.iter().map(describe).collect();
                        return json(&mut stream, data, "");
                    }
                }
                "/api/v1/logout" => {
                    let mut auth = self
                        .auth
                        .lock()
                        .map_err(|_| anyhow::anyhow!("Browser authorization unavailable"))?;
                    ensure!(self.live.load(Ordering::Acquire), "Reconnecting");
                    for previous in tokens() {
                        auth.logout(previous);
                    }
                    drop(auth);
                    return json(&mut stream, json!({}), &cookie("", 0));
                }
                _ => {}
            }
        }
        let peer = path.strip_prefix("/api/v1/ws/");
        if (path == "/api/v1/ws" || peer.is_some())
            && request.method == Some("GET")
            && field("upgrade")?.eq_ignore_ascii_case("websocket")
            && field("connection")?
                .split(',')
                .any(|s| s.trim().eq_ignore_ascii_case("upgrade"))
            && field("sec-websocket-version")? == "13"
            && head == len
        {
            let mut auth = self
                .auth
                .lock()
                .map_err(|_| anyhow::anyhow!("Browser authorization unavailable"))?;
            let browser = tokens()
                .filter_map(|t| auth.get(t))
                .find(|browser| peer.is_none_or(|id| browser.peer == id));
            drop(auth);
            if let Some(browser) = browser {
                let key = field("sec-websocket-key")?;
                ensure!(base64::engine::general_purpose::STANDARD.decode(key)?.len() == 16);
                let accept = tungstenite::handshake::derive_accept_key(key.as_bytes());
                write!(stream,"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n")?;
                stream.flush()?;
                control.set_read_timeout(Some(Duration::from_millis(250)))?;
                return self.socket(stream, browser);
            }
        }
        reject(&mut stream)
    }
}

fn respond(s: &mut dyn Write, status: &str, kind: &str, body: &str, extra: &str) -> Result<()> {
    respond_bytes(s, status, kind, body.as_bytes(), extra)
}

fn respond_bytes(
    s: &mut dyn Write,
    status: &str,
    kind: &str,
    body: &[u8],
    extra: &str,
) -> Result<()> {
    respond_with_policy(s, status, kind, body, extra, false)
}

fn respond_with_policy(
    s: &mut dyn Write,
    status: &str,
    kind: &str,
    body: &[u8],
    extra: &str,
    speech_worker: bool,
) -> Result<()> {
    let wasm = if speech_worker {
        " 'wasm-unsafe-eval'"
    } else {
        ""
    };
    write!(s,"HTTP/1.1 {status}\r\nConnection: close\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; frame-ancestors 'none'; script-src 'self'{wasm}; style-src 'self'; font-src 'self'; img-src 'self' data: blob:; connect-src 'self'; frame-src blob:; object-src 'none'; base-uri 'none'; form-action 'none'\r\n{extra}\r\n",body.len())?;
    s.write_all(body)?;
    s.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_click_login_requires_exact_local_listener_and_expected_workspace() {
        let start = |extra: &[&str]| {
            let mut args = vec!["--web".into(), "127.0.0.1:0".into()];
            args.extend(extra.iter().map(std::string::ToString::to_string));
            Gateway::start(&args, mpsc::sync_channel(1).0).unwrap()
        };
        let local = start(&[]);
        assert!(local.admin(&["web-open".into(), "3".into()], 2).is_err());
        assert!(local
            .admin(&["web-open".into(), "2".into()], 2)
            .unwrap()
            .starts_with(&format!("{}/#open=", local.origin)));
        assert!(local.admin(&["web-invite".into()], 2).is_err());
        local.admin(&["web-stop".into()], 2).unwrap();

        let proxy = start(&["--origin", "http://localhost:12345"]);
        assert!(proxy.admin(&["web-open".into()], 2).is_err());
        proxy.admin(&["web-stop".into()], 2).unwrap();
    }
}
