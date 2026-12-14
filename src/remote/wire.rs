//! One ordered, authenticated stream per connection. Both transports pin the
//! same Noise responder key, even on a forwarded loopback connection.
use anyhow::{bail, ensure, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use serde::{de::DeserializeOwned, Serialize};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream, ToSocketAddrs},
    process::{Child, Command, Stdio},
    time::Duration,
};

fn builder() -> snow::Builder<'static> {
    snow::Builder::new(
        "Noise_IK_25519_ChaChaPoly_BLAKE2s"
            .parse()
            .expect("fixed Noise suite"),
    )
}
pub fn random() -> String {
    use ring::rand::{SecureRandom, SystemRandom};
    let mut bytes = [0; 32];
    SystemRandom::new().fill(&mut bytes).expect("OS randomness");
    B64.encode(bytes)
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Identity {
    pub(super) secret: Vec<u8>,
    pub public: String,
}
impl Identity {
    pub fn generate() -> Result<Self> {
        let pair = builder().generate_keypair()?;
        Ok(Self {
            secret: pair.private.to_vec(),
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
    fn tcp(&self) -> &TcpStream;
}
impl Stream for TcpStream {
    fn is_direct(&self) -> bool {
        true
    }
    fn tcp(&self) -> &TcpStream {
        self
    }
}
pub struct Link {
    socket: Box<dyn Stream>,
    state: snow::TransportState,
    pub peer: String,
    pub(super) binding: Vec<u8>,
    _tunnel: Option<Tunnel>,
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
        if let Some(key) = route.strip_prefix("relay:") {
            let stream = super::relay::connect(key)?;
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
            for _ in 0..100 {
                if tunnel.0.try_wait()?.is_some() {
                    bail!("SSH failed. Verify your alias, known hosts and key agent.")
                }
                if let Ok(s) = TcpStream::connect(("127.0.0.1", port)) {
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
            let mut addresses = route.to_socket_addrs()?.take(8);
            let socket = addresses
                .find_map(|addr| {
                    let timeout = if addr.is_ipv4() && addr.port() == super::PORT {
                        Duration::from_millis(1200)
                    } else {
                        Duration::from_secs(5)
                    };
                    TcpStream::connect_timeout(&addr, timeout).ok()
                })
                .ok_or_else(|| {
                    anyhow::anyhow!("Computer unreachable. Check sharing and network access.")
                })?;
            (socket, None)
        };
        let mut link = Self::handshake(socket, local, Some(host))?;
        link._tunnel = tunnel;
        Ok(link)
    }
    pub(super) fn handshake(
        mut socket: impl Stream + 'static,
        local: &Identity,
        host: Option<&str>,
    ) -> Result<Self> {
        socket.tcp().set_nodelay(true)?;
        socket
            .tcp()
            .set_read_timeout(Some(Duration::from_secs(20)))?;
        socket
            .tcp()
            .set_write_timeout(Some(Duration::from_secs(10)))?;
        let b = builder()
            .prologue(b"grove/machines/1")?
            .local_private_key(&local.secret)?;
        let key;
        let mut h = if let Some(pin) = host {
            key = B64.decode(pin)?;
            b.remote_public_key(&key)?.build_initiator()?
        } else {
            b.build_responder()?
        };
        let mut buf = [0; 65535];
        while !h.is_handshake_finished() {
            if h.is_my_turn() {
                let n = h.write_message(&[], &mut buf)?;
                send(&mut socket, &buf[..n])?
            } else {
                h.read_message(&receive(&mut socket)?, &mut buf)?;
            }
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
            _tunnel: None,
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
        self.socket.tcp().try_clone()
    }
    pub fn wait_for_approval(&mut self) -> Result<bool> {
        self.socket
            .tcp()
            .set_read_timeout(Some(Duration::from_secs(95)))?;
        self.get()
    }
    pub fn put(&mut self, record: &impl Serialize) -> Result<()> {
        let body = serde_json::to_vec(record)?;
        ensure!(body.len() <= 2_097_152, "Response too large");
        let mut output = [0; 65535];
        for chunk in body.chunks(60000) {
            let n = self.state.write_message(chunk, &mut output)?;
            send(&mut self.socket, &output[..n])?;
        }
        if body.len() % 60000 == 0 {
            let n = self.state.write_message(&[], &mut output)?;
            send(&mut self.socket, &output[..n])?
        }
        Ok(())
    }
    pub fn get<T: DeserializeOwned>(&mut self) -> Result<T> {
        let mut body = Vec::new();
        let mut buf = [0; 65535];
        loop {
            let n = self
                .state
                .read_message(&receive(&mut self.socket)?, &mut buf)?;
            ensure!(
                n <= 60000 && body.len() + n <= 2_097_152,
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
        link.put(&data).unwrap();
        assert_eq!(link.get::<String>().unwrap(), data);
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
            .is_err())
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
