//! Discovery contains no capabilities. Only the encrypted connection supplies
//! the verification number and the public key to which access is granted.
mod tailscale;
use super::*;
use if_addrs::{IfAddr, Ifv4Addr};
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
const DISCOVERY: u16 = PORT + 1;
const QUERY: &[u8] = b"grove-nearby/1";
pub struct Request {
    pub generation: Option<String>,
    pub canceled: Option<Arc<AtomicBool>>,
    pub peer: String,
    pub name: String,
    pub number: String,
    pub created: Instant,
    pub reply: mpsc::Sender<bool>,
}
pub fn label(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric() || " ._-".contains(*c))
        .take(40)
        .collect()
}
pub struct Beacon(Arc<AtomicBool>, Instant);
impl Drop for Beacon {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release)
    }
}
impl Beacon {
    pub fn live(&self) -> bool {
        self.1.elapsed() < Duration::from_secs(300)
    }
    pub fn start(key: String) -> Result<Self> {
        Self::listen(key, QUERY.to_vec())
    }
    pub(super) fn code(key: String, bucket: u8) -> Result<Self> {
        Self::listen(key, code_query(bucket))
    }
    fn listen(key: String, query: Vec<u8>) -> Result<Self> {
        let socket = UdpSocket::bind(("0.0.0.0", DISCOVERY))?;
        socket.set_read_timeout(Some(Duration::from_millis(250)))?;
        let start = Instant::now();
        let enabled = Arc::new(AtomicBool::new(true));
        let running = enabled.clone();
        thread::spawn(move || {
            let peers = tailscale::peers();
            let response = serde_json::to_vec(&(key, computer_name())).unwrap();
            let mut buf = [0; 128];
            while running.load(Ordering::Acquire) && start.elapsed() < Duration::from_secs(300) {
                if let Ok((n, from)) = socket.recv_from(&mut buf) {
                    if buf[..n] == query
                        && (local_peer(from)
                            || matches!(from, SocketAddr::V4(a) if peers.contains(a.ip())))
                    {
                        let _ = socket.send_to(&response, from);
                        thread::sleep(Duration::from_millis(30));
                    }
                }
            }
        });
        Ok(Self(enabled, start))
    }
}
fn local_peer(addr: SocketAddr) -> bool {
    matches!(addr, SocketAddr::V4(v4) if v4.ip().is_private() || v4.ip().is_loopback())
}

// A VPN can own the default route. Prefer an active broadcast network for
// the legacy single-address link and keep the other candidates for invites.
fn candidates(mut addresses: Vec<Ifv4Addr>, default: Option<Ipv4Addr>) -> Vec<Ifv4Addr> {
    addresses.retain(|a| a.ip.is_private());
    addresses.sort_by_key(|a| (a.broadcast.is_none(), Some(a.ip) != default, a.ip));
    let mut seen = std::collections::BTreeSet::new();
    addresses.retain(|a| seen.insert(a.ip));
    addresses.truncate(12);
    addresses
}

fn interfaces() -> Vec<Ifv4Addr> {
    // UDP connect only asks the OS for a route. Offline LANs need no gateway.
    let default = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .ok()
        .and_then(|s| {
            s.connect(("192.0.2.1", DISCOVERY)).ok()?;
            match s.local_addr().ok()? {
                SocketAddr::V4(addr) => Some(*addr.ip()),
                _ => None,
            }
        });
    let addresses = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| i.is_oper_up())
        .filter_map(|i| match i.addr {
            IfAddr::V4(a) => Some(a),
            _ => None,
        })
        .collect();
    candidates(addresses, default)
}

pub fn routes() -> Vec<String> {
    interfaces()
        .into_iter()
        .map(|a| format!("{}:{PORT}", a.ip))
        .collect()
}

fn probe(ip: Ipv4Addr, destination: Ipv4Addr) -> std::io::Result<(UdpSocket, Ipv4Addr)> {
    let socket = UdpSocket::bind((ip, 0))?;
    socket.set_nonblocking(true)?;
    socket.set_broadcast(true)?;
    Ok((socket, destination))
}

pub fn scan(local: &str) -> Result<Vec<(String, String, String)>> {
    scan_query(local, QUERY)
}
fn code_query(bucket: u8) -> Vec<u8> {
    format!("grove-code/1/{}", char::from(bucket)).into_bytes()
}
pub(super) fn scan_code(local: &str, bucket: u8) -> Result<Vec<(String, String, String)>> {
    scan_query(local, &code_query(bucket))
}
fn scan_query(local: &str, query: &[u8]) -> Result<Vec<(String, String, String)>> {
    let mut probes = interfaces()
        .into_iter()
        .filter_map(|a| {
            let target = a
                .broadcast
                .filter(Ipv4Addr::is_private)
                .unwrap_or(Ipv4Addr::BROADCAST);
            probe(a.ip, target).ok()
        })
        .collect::<Vec<_>>();
    // Keep the original limited broadcast as a fallback for platforms
    // without interface information, plus loopback for same-host pairing.
    if probes.is_empty() {
        probes.push(probe(Ipv4Addr::UNSPECIFIED, Ipv4Addr::BROADCAST)?);
    }
    if let Ok(local) = probe(Ipv4Addr::LOCALHOST, Ipv4Addr::LOCALHOST) {
        probes.push(local);
    }
    for ip in tailscale::peers() {
        if let Ok((socket, target)) = probe(Ipv4Addr::UNSPECIFIED, ip) {
            if socket.connect((target, DISCOVERY)).is_ok() {
                probes.push((socket, target));
            }
        }
    }
    Ok(discover(local, &probes, DISCOVERY, query))
}

fn discover(
    local: &str,
    probes: &[(UdpSocket, Ipv4Addr)],
    port: u16,
    query: &[u8],
) -> Vec<(String, String, String)> {
    let mut found = BTreeMap::new();
    let mut buf = [0; 512];
    for _ in 0..2 {
        for (socket, target) in probes {
            if socket.peer_addr().is_ok() {
                let _ = socket.send(query);
            } else {
                let _ = socket.send_to(query, (*target, port));
            }
        }
        // One time budget for all interfaces. Bound work per socket so
        // a noisy adapter cannot starve the remaining networks.
        let round = Instant::now();
        while round.elapsed() < Duration::from_millis(650) && found.len() < 24 {
            for (rank, (socket, _)) in probes.iter().enumerate() {
                let Ok((n, addr)) = socket.recv_from(&mut buf) else {
                    continue;
                };
                if addr.port() != port
                    || !(local_peer(addr) || socket.peer_addr().ok() == Some(addr))
                {
                    continue;
                }
                let Ok((key, name)) = serde_json::from_slice::<(String, String)>(&buf[..n]) else {
                    continue;
                };
                if key != local
                    && valid_key(&key)
                    && found.get(&key).is_none_or(|&(old, _, _)| rank < old)
                {
                    found.insert(key, (rank, label(&name), format!("{}:{PORT}", addr.ip())));
                    if found.len() == 24 {
                        break;
                    }
                }
            }
            thread::sleep(Duration::from_millis(15));
        }
    }
    found
        .into_iter()
        .map(|(key, (_, name, route))| (key, name, route))
        .collect()
}

pub(super) fn valid_key(key: &str) -> bool {
    key.len() == 43
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

// A link pins the host key, never authorizes access. The host still compares
// numbers and grants a role during the active visibility window.
pub fn pairing_link(key: &str) -> Result<String> {
    let address = routes()
        .into_iter()
        .next()
        .context("Connect to a private network to copy a nearby link")?;
    let link = format!("grove://pair/{address}#{key}");
    parse_link(&link)?;
    Ok(link)
}

pub fn parse_link(link: &str) -> Result<(&str, &str)> {
    let (address, key) = link
        .strip_prefix("grove://pair/")
        .and_then(|s| s.split_once('#'))
        .context("Paste a Grove pairing link")?;
    let socket: std::net::SocketAddrV4 = address.parse().context("Invalid computer address")?;
    ensure!(
        socket.ip().is_private() && socket.port() == PORT,
        "Use a private Wi-Fi address or an advanced invitation"
    );
    ensure!(valid_key(key), "Invalid computer key");
    Ok((address, key))
}

#[test]
fn pairing_links_pin_only_private_grove_endpoints() {
    let key = "k".repeat(43);
    let good = format!("grove://pair/192.168.1.11:{PORT}#{key}");
    assert_eq!(parse_link(&good).unwrap().1, key);
    for bad in [
        "ssh:alias",
        "192.168.1.11:80",
        "127.0.0.1:47219",
        "192.0.2.2:47219",
    ] {
        assert!(parse_link(&format!("grove://pair/{bad}#{key}")).is_err());
    }
    assert!(parse_link(&good[..good.len() - 1]).is_err());
}

#[test]
fn lan_routes_prefer_broadcast_over_vpn_and_work_without_a_gateway() {
    let wifi = Ifv4Addr {
        ip: Ipv4Addr::new(192, 168, 0, 10),
        netmask: Ipv4Addr::new(255, 255, 255, 0),
        prefixlen: 24,
        broadcast: Some(Ipv4Addr::new(192, 168, 0, 255)),
    };
    let vpn = Ifv4Addr {
        ip: Ipv4Addr::new(10, 0, 0, 5),
        broadcast: None,
        ..wifi
    };
    let mut all = vec![vpn.clone(), wifi.clone(), wifi.clone()];
    for ip in [
        Ipv4Addr::LOCALHOST,
        Ipv4Addr::UNSPECIFIED,
        Ipv4Addr::new(192, 0, 2, 3),
    ] {
        all.push(Ifv4Addr { ip, ..wifi });
    }
    let expected = vec![wifi.clone(), vpn.clone()];
    assert_eq!(candidates(all.clone(), Some(vpn.ip)), expected);
    all.reverse();
    assert_eq!(candidates(all, None), expected);
    let aliases = (1..100)
        .map(|n| Ifv4Addr {
            ip: Ipv4Addr::new(192, 168, 0, n),
            ..wifi
        })
        .collect();
    let selected = candidates(aliases, Some(Ipv4Addr::new(192, 168, 0, 99)));
    assert_eq!(selected.len(), 12);
    assert_eq!(selected[0].ip, Ipv4Addr::new(192, 168, 0, 99));
}

#[test]
fn discovery_ignores_self_and_deduplicates_repeated_responses() {
    let server = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = server.local_addr().unwrap().port();
    server
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let responder = thread::spawn(move || {
        let mut buf = [0; 64];
        let (len, peer) = server.recv_from(&mut buf).unwrap();
        assert_eq!(&buf[..len], QUERY);
        for key in ["bad".into(), "a".repeat(43), "b".repeat(43), "b".repeat(43)] {
            let reply = serde_json::to_vec(&(key, "Host!")).unwrap();
            server.send_to(&reply, peer).unwrap();
        }
    });
    let probes = [probe(Ipv4Addr::LOCALHOST, Ipv4Addr::LOCALHOST).unwrap()];
    let results = discover(&"a".repeat(43), &probes, port, QUERY);
    responder.join().unwrap();
    assert_eq!(
        results,
        vec![("b".repeat(43), "Host".into(), format!("127.0.0.1:{PORT}"))]
    );
}
