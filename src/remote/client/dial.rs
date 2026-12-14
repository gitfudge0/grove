//! Race saved routes only. An invitation is single-use and must never be
//! submitted concurrently. No session requests are sent by dial workers.
use super::*;
use std::sync::atomic::AtomicUsize;

static DIALS: AtomicUsize = AtomicUsize::new(0);
struct Permit;
impl Permit {
    fn acquire() -> Option<Self> {
        DIALS
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < 12).then_some(n + 1)
            })
            .ok()
            .map(|_| Self)
    }
}
impl Drop for Permit {
    fn drop(&mut self) {
        DIALS.fetch_sub(1, Ordering::AcqRel);
    }
}

pub(super) type Connected = (String, Client, Arc<wire::Cancellation>);

struct Attempts(Vec<(Instant, Arc<wire::Cancellation>)>);
impl Drop for Attempts {
    fn drop(&mut self) {
        for (_, token) in &self.0 {
            token.cancel();
        }
    }
}

pub(super) fn connect(
    routes: &mut Vec<String>,
    identity: &Identity,
    key: &str,
    code: &str,
    control: &Control,
) -> Result<Connected> {
    let (send, recv) = mpsc::channel();
    let mut active = Attempts(Vec::new());
    let mut next = Instant::now();
    let mut last = anyhow::anyhow!("Computer unreachable");
    let limit = if code.is_empty() { 2 } else { 1 };
    // Try a different transport second, even with many stale LAN addresses.
    if limit == 2 && routes.len() > 2 && !routes[0].starts_with("relay:") {
        if let Some(i) = routes.iter().position(|r| r.starts_with("relay:")) {
            routes[1..=i].rotate_right(1);
        }
    }
    while !routes.is_empty() {
        ensure!(!control.stopped(), "Connection cancelled");
        let now = Instant::now();
        if active.0.len() < limit
            && routes.len() > active.0.len()
            && (active.0.is_empty() || now >= next)
        {
            if let Some(permit) = Permit::acquire() {
                let route = routes[active.0.len()].clone();
                let (id, key, code, send) = (
                    identity.clone(),
                    key.to_owned(),
                    code.to_owned(),
                    send.clone(),
                );
                let token = control.track();
                active.0.push((now, token.clone()));
                thread::Builder::new()
                    .name("grove-dial".into())
                    .spawn(move || {
                        let _permit = permit;
                        let result = Client::connect_monitored(&route, &id, &key, &code, &token);
                        let _ = send.send((token, result));
                    })?;
                next = now + Duration::from_millis(350);
            } else if active.0.is_empty() {
                bail!("Waiting for available connection capacity");
            }
        }
        let Ok((token, result)) = recv.recv_timeout(Duration::from_millis(100)) else {
            // A system resolver may outlive its deadline. The permit remains
            // with that thread, so repeated retries cannot spawn unbounded work.
            if active
                .0
                .first()
                .is_some_and(|(start, _)| start.elapsed() >= Duration::from_secs(15))
            {
                let (_, token) = active.0.remove(0);
                token.cancel();
                routes.remove(0);
                last = anyhow::anyhow!("Connection attempt timed out");
            }
            continue;
        };
        let Some(index) = active.0.iter().position(|(_, t)| Arc::ptr_eq(t, &token)) else {
            continue;
        };
        active.0.remove(index);
        let route = routes.remove(index);
        match result {
            Ok(client) => return Ok((route, client, token)),
            Err(e) if e.is::<AccessDenied>() => return Err(e),
            Err(e) => last = e,
        }
    }
    Err(last)
}

#[test]
fn healthy_route_wins_over_silent_handshake() {
    use std::io::Read;
    let slow = TcpListener::bind("127.0.0.1:0").unwrap();
    let fast = TcpListener::bind("127.0.0.1:0").unwrap();
    let expected = fast.local_addr().unwrap().to_string();
    let mut routes = vec![slow.local_addr().unwrap().to_string(), expected.clone()];
    let host = Identity::generate().unwrap();
    let key = host.public.clone();
    let server = thread::spawn(move || {
        let mut link = Link::handshake(fast.accept().unwrap().0, &host, None).unwrap();
        let _: String = link.get().unwrap();
        link.put(&Some(Grant {
            workspace: 1,
            access: Access::Development,
        }))
        .unwrap();
    });
    let start = Instant::now();
    let (route, _, _) = connect(
        &mut routes,
        &Identity::generate().unwrap(),
        &key,
        "",
        &Control::default(),
    )
    .unwrap();
    assert_eq!(route, expected);
    assert!(start.elapsed() < Duration::from_secs(2));
    let mut pending = slow.accept().unwrap().0;
    pending
        .set_read_timeout(Some(Duration::from_secs(1)))
        .unwrap();
    pending.read_to_end(&mut Vec::new()).unwrap();
    server.join().unwrap();
}
