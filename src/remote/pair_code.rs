//! The first digit selects a public discovery bucket. The other five stay
//! private. Prove possession using SPAKE2 bound to this Noise handshake,
//! then require a separate, explicit decision on the sharing computer.
use super::*;
use ring::{
    hmac,
    rand::{SecureRandom, SystemRandom},
};
use spake2::{Ed25519Group, Identity as Party, Password, Spake2};

pub struct Window {
    digits: String,
    generation: String,
    start: Instant,
    remaining: u8,
    claimed: bool,
    active: Arc<AtomicBool>,
    pub local: bool,
    beacon: Option<nearby::Beacon>,
}
impl Drop for Window {
    fn drop(&mut self) {
        self.active.store(false, Ordering::Release);
    }
}
impl Window {
    pub fn open(id: &Identity, tx: channel::Sender<Event>) -> Result<Self> {
        let mut digits = String::new();
        let rng = SystemRandom::new();
        while digits.len() < 6 {
            let mut b = [0];
            rng.fill(&mut b)
                .map_err(|_| anyhow::anyhow!("Cannot generate a pairing code"))?;
            if b[0] < 250 {
                digits.push(char::from(b'0' + b[0] % 10));
            }
        }
        let bucket = digits.as_bytes()[0];
        let beacon = nearby::Beacon::code(id.public.clone(), bucket);
        let active = Arc::new(AtomicBool::new(true));
        let generation = random();
        if relay::configured() {
            relay::listen_code(
                Identity::generate()?,
                tx,
                active.clone(),
                bucket,
                generation.clone(),
            );
        } else if beacon.is_err() {
            bail!("Nearby discovery unavailable. Use an invitation instead.")
        }
        Ok(Self {
            digits,
            generation,
            start: Instant::now(),
            remaining: 5,
            claimed: false,
            active,
            local: beacon.is_ok(),
            beacon: beacon.ok(),
        })
    }
    pub fn seconds(&self) -> u64 {
        300u64.saturating_sub(self.start.elapsed().as_secs())
    }
    pub fn live(&self) -> bool {
        self.seconds() > 0
    }
    pub fn display(&self) -> String {
        format!("{} {}", &self.digits[..3], &self.digits[3..])
    }
    pub fn matches(&self, generation: &str) -> bool {
        self.live() && self.generation == generation
    }
    pub fn attempt(&mut self, alias: Option<&str>, id: &Identity) -> Option<Attempt> {
        if !self.live() || self.remaining == 0 || alias.is_some_and(|a| a != self.generation) {
            return None;
        }
        self.remaining -= 1;
        if self.exhausted() {
            self.stop_advertising();
        }
        Some(Attempt {
            digits: self.digits.clone(),
            generation: self.generation.clone(),
            pin: id.public.clone(),
            relay: relay::configured()
                .then(|| relay::key(id))
                .transpose()
                .ok()?,
        })
    }
    fn stop_advertising(&mut self) {
        self.active.store(false, Ordering::Release);
        self.beacon = None;
    }
    pub fn claim(&mut self) -> bool {
        if self.claimed {
            return false;
        }
        self.claimed = true;
        self.remaining = 0;
        self.stop_advertising();
        true
    }
    pub fn exhausted(&self) -> bool {
        self.remaining == 0
    }
}
pub struct Attempt {
    digits: String,
    generation: String,
    pin: String,
    relay: Option<String>,
}
pub fn parse(input: &str) -> Result<String> {
    let digits = input.replace(' ', "");
    ensure!(
        digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_digit()),
        "Enter the six digits shown on the other computer."
    );
    Ok(digits)
}

fn prove(link: &mut Link, digits: &str, client: bool) -> Result<()> {
    let password = Password::new(digits);
    let a = Party::new(b"grove/pair/controller/1");
    let b = Party::new(&link.binding);
    let (state, hello) = if client {
        Spake2::<Ed25519Group>::start_a(&password, &a, &b)
    } else {
        Spake2::<Ed25519Group>::start_b(&password, &a, &b)
    };
    link.put(&hello)?;
    let other: Vec<u8> = link.get()?;
    ensure!(other.len() == hello.len());
    let secret = state
        .finish(&other)
        .map_err(|_| anyhow::anyhow!("Invalid pairing exchange"))?;
    let key = hmac::Key::new(hmac::HMAC_SHA256, &secret);
    let (mine, theirs) = if client {
        (b"controller".as_slice(), b"host".as_slice())
    } else {
        (b"host".as_slice(), b"controller".as_slice())
    };
    let tag = hmac::sign(&key, mine);
    if client {
        link.put(&tag.as_ref())?;
    }
    let proof: Vec<u8> = link.get()?;
    hmac::verify(&key, theirs, &proof).map_err(|_| anyhow::anyhow!("Wrong pairing code"))?;
    if !client {
        link.put(&tag.as_ref())?;
    }
    Ok(())
}

pub(super) fn receive(
    mut link: Link,
    tx: &mut channel::Sender<Event>,
    alias: Option<String>,
) -> Result<()> {
    let (reply, rx) = mpsc::channel();
    tx.try_send(Event::CodeAttempt(alias, reply))
        .map_err(|_| anyhow::anyhow!("Busy"))?;
    let attempt = rx
        .recv_timeout(Duration::from_secs(3))?
        .context("Code unavailable")?;
    prove(&mut link, &attempt.digits, false)?;
    link.put(&(attempt.pin, attempt.relay))?;
    let name: String = link.get()?;
    let (reply, rx) = mpsc::channel();
    let socket = link.pairing_socket()?;
    socket.set_read_timeout(Some(Duration::from_millis(100)))?;
    let canceled = Arc::new(AtomicBool::new(false));
    let started = Instant::now();
    tx.try_send(Event::Nearby(nearby::Request {
        canceled: Some(canceled.clone()),
        peer: link.peer.clone(),
        name: nearby::label(&name),
        number: random(),
        generation: Some(attempt.generation),
        created: Instant::now(),
        reply,
    }))
    .map_err(|_| anyhow::anyhow!("Busy"))?;
    // While the prompt is open no more bytes are expected. Notice a closed
    // controller immediately, including when the user backs out of pairing.
    loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(allow) => return link.put(&allow),
            Err(mpsc::RecvTimeoutError::Disconnected) => return link.put(&false),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if started.elapsed().as_secs() >= 90 {
            return link.put(&false);
        }
        match socket.peek(&mut [0]) {
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) => {}
            _ => {
                canceled.store(true, Ordering::Release);
                return Ok(());
            }
        }
    }
}

pub struct Cancel(std::net::TcpStream);
impl Drop for Cancel {
    fn drop(&mut self) {
        let _ = self.0.shutdown(std::net::Shutdown::Both);
    }
}
pub struct Pending {
    pub cancel: Cancel,
    pub link: Link,
    pub key: String,
    pub routes: Vec<String>,
}
fn request(
    mut link: Link,
    id: &Identity,
    digits: &str,
    pin: &str,
    route: String,
) -> Result<Pending> {
    link.put(&"pair-code/1")?;
    prove(&mut link, digits, true)?;
    let (key, relay): (String, Option<String>) = link.get()?;
    ensure!(key != id.public && nearby::valid_key(&key));
    let mut routes = Vec::new();
    if !route.starts_with("relay:") {
        ensure!(key == pin);
        routes.push(route);
    }
    if let Some(r) = relay {
        ensure!(nearby::valid_key(&r));
        routes.push(format!("relay:{r}"));
    }
    ensure!(!routes.is_empty());
    let cancel = Cancel(link.pairing_socket()?);
    Ok(Pending {
        cancel,
        link,
        key,
        routes,
    })
}

pub fn find(id: &Identity, digits: &str, saved: Vec<String>) -> Result<Pending> {
    let digits = parse(digits)?;
    let bucket = digits.as_bytes()[0];
    let start = Instant::now();
    let search = nearby::scan_code(id.public.clone(), saved, Some(bucket));
    let mut attempted = std::collections::BTreeSet::new();
    while start.elapsed() < Duration::from_secs(6) {
        let Ok(nearby::Update::Found(pin, _, route)) = search.recv_timeout(Duration::from_secs(2))
        else {
            break;
        };
        if attempted.contains(&pin) {
            continue;
        }
        // An unreachable endpoint may have a working alternate. Once a proof
        // starts, never spend another guess on the same direct identity.
        if let Ok(link) = Link::connect(&route, id, &pin) {
            attempted.insert(pin.clone());
            if let Ok(pending) = request(link, id, &digits, &pin, route) {
                return Ok(pending);
            }
        }
    }
    drop(search);
    if relay::configured() {
        for (pin, route) in relay::lookup(bucket)? {
            if start.elapsed().as_secs() > 25 {
                break;
            }
            let Ok(link) = Link::connect(&route, id, &pin) else {
                continue;
            };
            if let Ok(pending) = request(link, id, &digits, &pin, route) {
                return Ok(pending);
            }
        }
    }
    bail!("No match. Check the code and network, or use an invitation.")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn codes_preserve_leading_zeroes_and_reject_other_input() {
        assert_eq!(parse("012 345").unwrap(), "012345");
        for bad in ["", "12345", "1234567", "00a111", "１23456", "123\n456"] {
            assert!(parse(bad).is_err());
        }
    }
    #[test]
    fn guesses_and_lifetime_are_bounded() {
        let mut window = Window {
            digits: "012345".into(),
            generation: "test".into(),
            start: Instant::now(),
            remaining: 5,
            claimed: false,
            active: Arc::new(AtomicBool::new(true)),
            local: false,
            beacon: None,
        };
        let id = Identity::generate().unwrap();
        assert!(window.attempt(Some("old"), &id).is_none());
        for _ in 0..5 {
            assert!(window.attempt(Some("test"), &id).is_some());
        }
        assert!(window.attempt(None, &id).is_none());
        assert!(window.claim());
        assert!(!window.claim());
        window.start -= Duration::from_secs(301);
        assert!(!window.matches("test"));
    }
    #[test]
    fn proof_requires_matching_code_and_same_noise_session() {
        for (digits, tamper, expected) in [
            ("012345", false, true),
            ("012346", false, false),
            ("012345", true, false),
        ] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let host = Identity::generate().unwrap();
            let pin = host.public.clone();
            let worker = thread::spawn(move || {
                let mut link = Link::handshake(listener.accept().unwrap().0, &host, None).unwrap();
                prove(&mut link, "012345", false).is_ok()
            });
            let mut link =
                Link::connect(&addr.to_string(), &Identity::generate().unwrap(), &pin).unwrap();
            if tamper {
                link.binding[0] ^= 1;
            }
            assert_eq!(prove(&mut link, digits, true).is_ok(), expected);
            assert_eq!(worker.join().unwrap(), expected);
        }
    }
}
