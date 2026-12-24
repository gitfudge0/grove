//! Outbound TLS rendezvous. The relay signs no grants and terminates no Noise
//! sessions. Only a trusted build can select the relay, never a pasted link.
use super::wire::Stream as _;
use super::*;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use ring::signature::{Ed25519KeyPair, KeyPair};
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use std::{
    io::{Read, Write},
    net::{TcpStream, ToSocketAddrs},
};

type Socket = StreamOwned<ClientConnection, wire::TimedSocket>;
impl wire::Stream for Socket {
    fn tcp(&self) -> std::io::Result<&TcpStream> {
        self.sock.tcp()
    }
    fn deadline(&mut self, deadline: Option<Instant>) -> std::io::Result<()> {
        self.sock.deadline(deadline)
    }
}

fn endpoint() -> Option<String> {
    #[cfg(test)]
    if let Ok(endpoint) = std::env::var("GROVE_TEST_RELAY_ENDPOINT") {
        return Some(endpoint);
    }
    option_env!("GROVE_RELAY_ENDPOINT")
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

pub fn configured() -> bool {
    endpoint().is_some()
}

fn signing_key(identity: &Identity) -> Result<Ed25519KeyPair> {
    use sha2::{Digest, Sha256};
    let seed = Sha256::new()
        .chain_update(b"grove/relay/registration/1")
        .chain_update(&identity.secret)
        .finalize();
    Ed25519KeyPair::from_seed_unchecked(&seed)
        .map_err(|_| anyhow::anyhow!("Invalid relay signing key"))
}

pub fn key(identity: &Identity) -> Result<String> {
    Ok(B64.encode(signing_key(identity)?.public_key().as_ref()))
}

fn open(cancel: &wire::Cancellation) -> Result<(Socket, [u8; 32])> {
    let address = endpoint().context("Internet sharing unavailable in this build")?;
    let (host, _) = address.rsplit_once(':').context("Invalid relay address")?;
    let mut roots = RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    #[cfg(test)]
    if let Ok(path) = std::env::var("GROVE_TEST_RELAY_CA") {
        roots.add(fs_err::read(path)?.into())?;
    }
    let config =
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()?
            .with_root_certificates(roots)
            .with_no_client_auth();
    let client = ClientConnection::new(Arc::new(config), host.to_owned().try_into()?)?;
    let end = Instant::now() + Duration::from_secs(6);
    let tcp = address
        .to_socket_addrs()?
        .take(6)
        .take_while(|_| !cancel.cancelled())
        .find_map(|a| {
            TcpStream::connect_timeout(
                &a,
                Duration::from_secs(4).min(end.saturating_duration_since(Instant::now())),
            )
            .ok()
        })
        .context("Cannot reach Grove relay")?;
    tcp.set_nodelay(true)?;
    let mut stream = StreamOwned::new(client, cancel.attach(tcp)?);
    stream.deadline(Some(Instant::now() + Duration::from_secs(6)))?;
    let mut challenge = [0; 32];
    stream.read_exact(&mut challenge)?;
    Ok((stream, challenge))
}

fn expect(stream: &mut Socket, marker: u8) -> Result<()> {
    let mut byte = [0];
    stream.read_exact(&mut byte)?;
    ensure!(byte[0] == marker, "Unexpected relay response");
    Ok(())
}

pub(super) fn connect(key: &str, cancel: &wire::Cancellation) -> Result<Socket> {
    ensure!(
        key.len() == 43 && B64.decode(key).is_ok_and(|v| v.len() == 32),
        "Invalid relay address"
    );
    ensure!(configured(), "Internet sharing unavailable in this build");
    let (mut stream, _) =
        open(cancel).context("Cannot reach Grove relay. Check your internet connection.")?;
    writeln!(stream, "C {key}")?;
    stream.flush()?;
    expect(&mut stream, b'P').context("Computer offline. Check that Grove is open and sharing.")?;
    Ok(stream)
}

pub(super) fn lookup(bucket: u8) -> Result<Vec<(String, String)>> {
    let (mut stream, _) = open(&wire::Cancellation::default())
        .context("Could not reach the relay. Check your network or use an invitation.")?;
    writeln!(stream, "F {}", char::from(bucket))?;
    stream.flush()?;
    let mut count = [0];
    stream
        .read_exact(&mut count)
        .context("Relay lookup unavailable. Try an invitation.")?;
    ensure!(count[0] <= 12);
    let mut matches = Vec::new();
    for _ in 0..count[0] {
        let mut bytes = [0; 86];
        stream.read_exact(&mut bytes)?;
        let pin = std::str::from_utf8(&bytes[..43])?;
        let route = std::str::from_utf8(&bytes[43..])?;
        ensure!(nearby::valid_key(pin) && nearby::valid_key(route));
        matches.push((pin.to_owned(), format!("relay:{route}")));
    }
    Ok(matches)
}

fn register(id: &Identity, live: &AtomicBool, bucket: Option<u8>) -> Result<Socket> {
    let (mut stream, challenge) = open(&wire::Cancellation::default())?;
    let signer = signing_key(id)?;
    let public = B64.encode(signer.public_key().as_ref());
    if let Some(bucket) = bucket {
        let hint = format!("{}{}", char::from(bucket), id.public);
        let signature = B64.encode(
            signer
                .sign(&[challenge.as_slice(), hint.as_bytes()].concat())
                .as_ref(),
        );
        writeln!(
            stream,
            "B {} {} {} {signature}",
            char::from(bucket),
            id.public,
            public
        )?;
    } else {
        let signature = B64.encode(signer.sign(&challenge).as_ref());
        writeln!(stream, "H {public} {signature}")?;
    }
    stream.flush()?;
    expect(&mut stream, b'R')?;
    stream.deadline(None)?;
    stream
        .tcp()?
        .set_read_timeout(Some(Duration::from_secs(1)))?;
    let mut network = recovery::Network::new();
    let start = Instant::now();
    while live.load(Ordering::Acquire) && start.elapsed() < Duration::from_secs(65) {
        let mut marker = [0];
        match stream.read_exact(&mut marker) {
            Ok(()) if marker == *b"P" => return Ok(stream),
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) =>
            {
                if network.changed() {
                    break;
                }
            }
            _ => break,
        }
    }
    bail!("Relay registration closed")
}

pub(super) fn listen(id: Identity, tx: channel::Sender<Event>, live: Arc<AtomicBool>) {
    run(id, tx, live, None);
}
pub(super) fn listen_code(
    id: Identity,
    tx: channel::Sender<Event>,
    live: Arc<AtomicBool>,
    bucket: u8,
    generation: String,
) {
    run(id, tx, live, Some((bucket, generation)));
}
fn run(
    id: Identity,
    tx: channel::Sender<Event>,
    live: Arc<AtomicBool>,
    code: Option<(u8, String)>,
) {
    thread::spawn(move || {
        let start = Instant::now();
        let mut workers = Vec::<thread::JoinHandle<()>>::new();
        let mut delay = 1;
        while live.load(Ordering::Acquire) {
            if code.is_some() && start.elapsed().as_secs() >= 300 {
                break;
            }
            workers.retain(|w| !w.is_finished());
            if workers.len() >= 12 {
                thread::sleep(Duration::from_millis(250));
                continue;
            }
            let before = recovery::generation();
            let started = Instant::now();
            match register(&id, &live, code.as_ref().map(|c| c.0)) {
                Ok(stream) => {
                    delay = 1;
                    let (id, mut tx, live) = (id.clone(), tx.clone(), live.clone());
                    let alias = code.as_ref().map(|c| c.1.clone());
                    workers.push(thread::spawn(move || {
                        if live.load(Ordering::Acquire) {
                            if let Some(alias) = alias {
                                let _ = receive_code(stream, &id, &mut tx, alias);
                            } else {
                                let _ = serve(stream, &id, &mut tx, &live);
                            }
                        }
                    }));
                }
                Err(_)
                    if recovery::generation() != before
                        || started.elapsed() >= Duration::from_secs(50) =>
                {
                    delay = 1;
                }
                Err(_) => {
                    let mut network = recovery::Network::new();
                    let until = Instant::now() + recovery::delay(delay);
                    while live.load(Ordering::Acquire)
                        && Instant::now() < until
                        && !network.changed()
                    {
                        thread::sleep(Duration::from_millis(250));
                    }
                    delay = (delay * 2).min(30);
                }
            }
        }
    });
}

fn receive_code(
    socket: Socket,
    id: &Identity,
    tx: &mut channel::Sender<Event>,
    alias: String,
) -> Result<()> {
    let mut link = Link::handshake(socket, id, None)?;
    ensure!(link.get::<String>()? == "pair-code/1");
    pair_code::receive(link, tx, Some(alias))
}
