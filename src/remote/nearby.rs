//! Discovery contains no capabilities. Only the encrypted connection supplies
//! the verification number and the public key to which access is granted.
use super::*;
use std::net::UdpSocket;
const DISCOVERY: u16 = PORT + 1;
const QUERY: &[u8] = b"grove-nearby/1";
pub struct Request {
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
        let socket = UdpSocket::bind(("0.0.0.0", DISCOVERY))?;
        socket.set_read_timeout(Some(Duration::from_millis(250)))?;
        let start = Instant::now();
        let enabled = Arc::new(AtomicBool::new(true));
        let running = enabled.clone();
        thread::spawn(move || {
            let response = serde_json::to_vec(&(key, computer_name())).unwrap();
            let mut buf = [0; 128];
            while running.load(Ordering::Acquire) && start.elapsed() < Duration::from_secs(300) {
                if let Ok((n, from)) = socket.recv_from(&mut buf) {
                    if &buf[..n] == QUERY {
                        let _ = socket.send_to(&response, from);
                        thread::sleep(Duration::from_millis(30));
                    }
                }
            }
        });
        Ok(Self(enabled, start))
    }
}
pub fn scan(local: &str) -> Result<Vec<(String, String, String)>> {
    let s = UdpSocket::bind(("0.0.0.0", 0))?;
    s.set_broadcast(true)?;
    s.set_read_timeout(Some(Duration::from_millis(150)))?;
    let start = Instant::now();
    let mut found = BTreeMap::new();
    let mut buf = [0; 512];
    for _ in 0..2 {
        let _ = s.send_to(QUERY, ("255.255.255.255", DISCOVERY));
        let _ = s.send_to(QUERY, ("127.0.0.1", DISCOVERY));
        let round = Instant::now();
        while round.elapsed() < Duration::from_millis(650)
            && start.elapsed() < Duration::from_secs(2)
            && found.len() < 24
        {
            if let Ok((n, addr)) = s.recv_from(&mut buf) {
                if let Ok((key, name)) = serde_json::from_slice::<(String, String)>(&buf[..n]) {
                    if key.len() == 43
                        && key != local
                        && key
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                    {
                        found.insert(key, (label(&name), format!("{}:{PORT}", addr.ip())));
                    }
                }
            }
        }
    }
    Ok(found
        .into_iter()
        .map(|(key, (name, route))| (key, name, route))
        .collect())
}
