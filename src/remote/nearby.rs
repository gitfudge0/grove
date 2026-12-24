//! Discovery contains no capabilities. Only the encrypted connection supplies
//! the verification number and the public key to which access is granted.
mod mdns;
mod search;
mod tailscale;
use super::*;
use if_addrs::{IfAddr, Ifv4Addr};
pub(super) use search::start as scan_code;
#[cfg(not(grove_server))]
pub use search::watch;
pub use search::Update;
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
        self.0.store(false, Ordering::Release);
    }
}
impl Beacon {
    pub fn live(&self) -> bool {
        self.1.elapsed() < Duration::from_secs(300)
    }
    pub fn start(key: String) -> Result<Self> {
        Self::listen(key, None)
    }
    pub(super) fn code(key: String, bucket: u8) -> Result<Self> {
        Self::listen(key, Some(bucket))
    }
    fn listen(key: String, bucket: Option<u8>) -> Result<Self> {
        let socket = UdpSocket::bind(("0.0.0.0", DISCOVERY))?;
        socket.set_read_timeout(Some(Duration::from_millis(250)))?;
        let start = Instant::now();
        let enabled = Arc::new(AtomicBool::new(true));
        let running = enabled.clone();
        let name = computer_name();
        let response = serde_json::to_vec(&(&key, &name))?;
        thread::spawn(move || {
            let query = bucket.map_or_else(|| QUERY.to_vec(), code_query);
            let _advertisement = mdns::advertise(&key, &name, bucket);
            let mut peers = tailscale::current();
            let mut refresh = Instant::now();
            let mut buf = [0; 128];
            while running.load(Ordering::Acquire) && start.elapsed() < Duration::from_secs(300) {
                if refresh.elapsed() >= Duration::from_millis(250) {
                    peers = tailscale::current();
                    refresh = Instant::now();
                }
                if let Ok((n, from)) = socket.recv_from(&mut buf) {
                    if running.load(Ordering::Acquire)
                        && start.elapsed() < Duration::from_secs(300)
                        && buf[..n] == query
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
                SocketAddr::V6(_) => None,
            }
        });
    let addresses = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(if_addrs::Interface::is_oper_up)
        .filter_map(|i| match i.addr {
            IfAddr::V4(a) => Some(a),
            IfAddr::V6(_) => None,
        })
        .collect();
    candidates(addresses, default)
}

// Bind only scoped link-local addresses. A wildcard IPv6 listener would
// also expose the service on globally routed and unrelated interfaces.
pub(super) fn refresh_links(links: &mut BTreeMap<std::net::SocketAddrV6, TcpListener>) {
    let Ok(interfaces) = if_addrs::get_if_addrs() else {
        return;
    };
    let active = interfaces
        .into_iter()
        .filter(if_addrs::Interface::is_oper_up)
        .filter_map(|i| {
            let IfAddr::V6(a) = i.addr else { return None };
            let index = i.index.filter(|index| *index != 0)?;
            a.ip.is_unicast_link_local()
                .then(|| std::net::SocketAddrV6::new(a.ip, PORT, 0, index))
        })
        .take(12)
        .collect::<std::collections::BTreeSet<_>>();
    links.retain(|address, _| active.contains(address));
    for address in active {
        if let std::collections::btree_map::Entry::Vacant(entry) = links.entry(address) {
            if let Ok(socket) = TcpListener::bind(address) {
                if socket.set_nonblocking(true).is_ok() {
                    entry.insert(socket);
                }
            }
        }
    }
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

fn code_query(bucket: u8) -> Vec<u8> {
    format!("grove-code/1/{}", char::from(bucket)).into_bytes()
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
    let mut probes = vec![probe(Ipv4Addr::LOCALHOST, Ipv4Addr::LOCALHOST).unwrap()];
    let (tx, rx) = mpsc::sync_channel(8);
    let (stop, cancel) = mpsc::channel();
    let start = Instant::now();
    let worker = thread::spawn(move || {
        search::round(
            &"a".repeat(43),
            &mut probes,
            port,
            &tx,
            &cancel,
            None,
            false,
        )
    });
    let Update::Found(key, name, route) = rx.recv_timeout(Duration::from_secs(1)).unwrap() else {
        panic!("expected host")
    };
    eprintln!("first result {:?}", start.elapsed());
    assert_eq!(
        (key, name, route),
        ("b".repeat(43), "Host".into(), format!("127.0.0.1:{PORT}"))
    );
    assert!(rx.recv_timeout(Duration::from_millis(40)).is_err());
    stop.send(()).unwrap();
    assert!(!worker.join().unwrap());
    responder.join().unwrap();
}
