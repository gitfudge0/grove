//! Each consumer owns its search. Closing the page stops socket work and browsing.
use super::*;
use std::collections::BTreeSet;

pub enum Update {
    Found(String, String, String),
    Finished(bool),
}

pub struct Watch {
    updates: mpsc::Receiver<Update>,
    stop: mpsc::Sender<()>,
}
impl std::ops::Deref for Watch {
    type Target = mpsc::Receiver<Update>;
    fn deref(&self) -> &Self::Target {
        &self.updates
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.stop.send(());
    }
}

pub fn watch(local: String, saved: Vec<String>) -> Watch {
    start(local, saved, None)
}

pub(in crate::remote) fn start(local: String, saved: Vec<String>, bucket: Option<u8>) -> Watch {
    let (tx, updates) = mpsc::sync_channel(24 * 8 + 1);
    let (stop, cancel) = mpsc::channel();
    thread::spawn(move || {
        let saved = saved_ips(&saved);
        loop {
            if cancel.try_recv().is_ok() {
                break;
            }
            let mut probes = lan();
            for ip in &saved {
                add_peer(&mut probes, *ip);
            }
            if !round(&local, &mut probes, DISCOVERY, &tx, &cancel, bucket, true)
                || bucket.is_some()
                || cancel.recv_timeout(Duration::from_secs(3)).is_ok()
            {
                break;
            }
        }
    });
    Watch { updates, stop }
}

fn saved_ips(saved: &[String]) -> BTreeSet<Ipv4Addr> {
    let mut peers = BTreeSet::new();
    for ip in saved
        .iter()
        .filter_map(|r| r.parse::<std::net::SocketAddrV4>().ok())
        .filter(|a| a.ip().is_private() && a.port() == PORT)
        .map(|a| *a.ip())
    {
        peers.insert(ip);
        if peers.len() == 64 {
            break;
        }
    }
    peers
}

type Probes = Vec<(UdpSocket, Ipv4Addr)>;
fn lan() -> Probes {
    let mut probes: Probes = interfaces()
        .into_iter()
        .filter_map(|a| {
            let target = a
                .broadcast
                .filter(Ipv4Addr::is_private)
                .unwrap_or(Ipv4Addr::BROADCAST);
            probe(a.ip, target).ok()
        })
        .collect();
    if probes.is_empty() {
        probes.extend(probe(Ipv4Addr::UNSPECIFIED, Ipv4Addr::BROADCAST));
    }
    probes.extend(probe(Ipv4Addr::LOCALHOST, Ipv4Addr::LOCALHOST));
    probes
}

fn add_peer(probes: &mut Probes, ip: Ipv4Addr) {
    if probes.iter().any(|(_, target)| *target == ip) {
        return;
    }
    if let Ok((socket, target)) = probe(Ipv4Addr::UNSPECIFIED, ip) {
        if socket.connect((ip, DISCOVERY)).is_ok() {
            probes.push((socket, target));
        }
    }
}

#[derive(Default)]
struct Results(BTreeMap<String, BTreeSet<SocketAddr>>);
impl Results {
    fn record(
        &mut self,
        local: &str,
        key: String,
        name: String,
        addr: SocketAddr,
        tx: &mpsc::SyncSender<Update>,
    ) {
        if key == local || !valid_key(&key) || (self.0.len() >= 24 && !self.0.contains_key(&key)) {
            return;
        }
        let routes = self.0.entry(key.clone()).or_default();
        if routes.len() < 8 && routes.insert(addr) {
            let _ = tx.try_send(Update::Found(key, label(&name), addr.to_string()));
        }
    }
}

pub(super) fn round(
    local: &str,
    probes: &mut Probes,
    port: u16,
    tx: &mpsc::SyncSender<Update>,
    cancel: &mpsc::Receiver<()>,
    bucket: Option<u8>,
    adapters: bool,
) -> bool {
    let query = bucket.map(code_query).unwrap_or_else(|| QUERY.to_vec());
    let start = Instant::now();
    let mut results = Results::default();
    let mut buf = [0; 512];
    let mut browser = None;
    let (ready, pending) = mpsc::channel();
    if adapters {
        thread::spawn(move || {
            let _ = ready.send(mdns::browse(bucket));
        });
    }
    let mut sent = false;
    let mut retries = [0, 180, 650, 1200].into_iter().peekable();
    let mut next_lookup = Duration::ZERO;
    while start.elapsed() < Duration::from_millis(1750) {
        let elapsed = start.elapsed();
        let mut first = probes.len();
        if adapters && elapsed >= next_lookup {
            for ip in tailscale::current() {
                add_peer(probes, ip);
            }
            next_lookup = elapsed + Duration::from_millis(100);
        }
        if retries.next_if(|ms| elapsed.as_millis() >= *ms).is_some() {
            first = 0;
        }
        for (socket, target) in &probes[first..] {
            let result = if socket.peer_addr().is_ok() {
                socket.send(&query)
            } else {
                socket.send_to(&query, (*target, port))
            };
            sent |= result.is_ok() && !target.is_loopback();
        }
        if let Ok(result) = pending.try_recv() {
            browser = result;
        }
        for (socket, _) in probes.iter() {
            for _ in 0..8 {
                let Ok((n, mut addr)) = socket.recv_from(&mut buf) else {
                    break;
                };
                if addr.port() != port
                    || !(local_peer(addr) || socket.peer_addr().ok() == Some(addr))
                {
                    continue;
                }
                if let Ok((key, name)) = serde_json::from_slice::<(String, String)>(&buf[..n]) {
                    addr.set_port(PORT);
                    results.record(local, key, name, addr, tx);
                }
            }
        }
        if let Some(events) = &mut browser {
            for (key, name, addr) in events.take(24) {
                results.record(local, key, name, addr, tx);
            }
        }
        let wait = if elapsed < Duration::from_millis(50) {
            2
        } else {
            15
        };
        if cancel.recv_timeout(Duration::from_millis(wait)).is_ok() {
            return false;
        }
    }
    tx.try_send(Update::Finished(
        !results.0.is_empty() || sent || browser.is_some(),
    ))
    .is_ok()
}

#[test]
fn only_saved_private_grove_endpoints_receive_unicast() {
    let saved = [
        "10.0.0.2:47219",
        "10.0.0.2:47219",
        "ssh:dev",
        "relay:key",
        "100.64.0.1:47219",
        "10.0.0.1:22",
        "192.0.2.1:47219",
    ];
    assert_eq!(
        saved_ips(&saved.map(str::to_owned)),
        BTreeSet::from([Ipv4Addr::new(10, 0, 0, 2)])
    );
}

#[test]
fn duplicate_saved_routes_do_not_exhaust_the_peer_budget() {
    let mut saved = vec!["10.0.0.1:47219".to_owned(); 64];
    saved.extend((2..=65).map(|n| format!("10.0.0.{n}:47219")));
    let ips = saved_ips(&saved);
    assert_eq!(ips.len(), 64);
    assert!(ips.contains(&Ipv4Addr::new(10, 0, 0, 64)));
    assert!(!ips.contains(&Ipv4Addr::new(10, 0, 0, 65)));
}
