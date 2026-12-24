//! Tailscale does not forward LAN broadcasts. Ask the local client for
//! explicit destinations, without querying arbitrary shared-address space.
use std::{
    net::Ipv4Addr,
    process::{Command, Stdio},
    time::Duration,
};

fn shared(ip: Ipv4Addr) -> bool {
    matches!(ip.octets(), [100, 64..=127, _, _])
}

fn destinations(data: &[u8]) -> Option<Vec<Ipv4Addr>> {
    let status: serde_json::Value = serde_json::from_slice(data).ok()?;
    let owner = status["Self"]["UserID"].as_u64().filter(|id| *id != 0)?;
    Some(
        status["Peer"]
            .as_object()?
            .values()
            .filter(|p| p["Online"] == true && p["UserID"].as_u64() == Some(owner))
            .filter_map(|p| {
                p["TailscaleIPs"].as_array()?.iter().find_map(|v| {
                    v.as_str()?
                        .parse::<Ipv4Addr>()
                        .ok()
                        .filter(|ip| shared(*ip))
                })
            })
            .take(64)
            .collect(),
    )
}

pub(super) fn peers() -> Vec<Ipv4Addr> {
    let mut programs = vec!["tailscale"];
    #[cfg(target_os = "macos")]
    programs.extend([
        "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
        "/opt/homebrew/bin/tailscale",
        "/usr/local/bin/tailscale",
    ]);
    for program in programs.drain(..) {
        let Ok(mut child) = Command::new(program)
            .args(["status", "--json"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        else {
            continue;
        };
        // Drain stdout concurrently so a large status cannot fill the pipe.
        let Some(stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            continue;
        };
        let reader = std::thread::spawn(move || {
            use std::io::Read;
            let mut buf = Vec::new();
            stdout.take(4 * 1024 * 1024).read_to_end(&mut buf).ok()?;
            destinations(&buf)
        });
        for _ in 0..50 {
            if let Ok(Some(status)) = child.try_wait() {
                return if status.success() {
                    reader.join().ok().flatten().unwrap_or_default()
                } else {
                    Vec::new()
                };
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        let _ = child.kill();
        let _ = child.wait();
        break;
    }
    Vec::new()
}

#[test]
fn limits_discovery_to_online_owned_tailnet_addresses() {
    let status = br#"{"Self":{"UserID":1},"Peer":{
        "mac":{"UserID":1,"Online":true,"TailscaleIPs":["::1","100.64.41.123"]},
        "offline":{"UserID":1,"Online":false,"TailscaleIPs":["100.127.0.2"]},
        "other":{"UserID":2,"Online":true,"TailscaleIPs":["100.65.0.2"]},
        "outside":{"UserID":1,"Online":true,"TailscaleIPs":["100.128.0.2","100.63.0.2"]}
    }}"#;
    assert_eq!(
        destinations(status).unwrap(),
        [Ipv4Addr::new(100, 64, 41, 123)]
    );
    assert!(destinations(b"{}").is_none());
}

#[test]
#[ignore = "Requires a live same-account GROVE_TEST_TAILSCALE_PEER IPv4 address"]
fn live_peer_is_a_discovery_destination() {
    let expected = std::env::var("GROVE_TEST_TAILSCALE_PEER")
        .unwrap()
        .parse()
        .unwrap();
    assert!(peers().contains(&expected));
}

// Never wait for the CLI in the LAN or beacon loop. Share a single outstanding
// refresh across scans. Expire old membership even if a refresh fails.
pub(super) fn current() -> Vec<Ipv4Addr> {
    use std::sync::Mutex;
    use std::time::Instant;
    struct Cache {
        value: Vec<Ipv4Addr>,
        updated: Option<Instant>,
        busy: bool,
    }
    static CACHE: Mutex<Cache> = Mutex::new(Cache {
        value: Vec::new(),
        updated: None,
        busy: false,
    });
    let mut cache = CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let age = cache.updated.map_or(Duration::MAX, |t| t.elapsed());
    if !cache.busy && age >= Duration::from_secs(5) {
        cache.busy = true;
        if std::thread::Builder::new()
            .name("grove-peer-refresh".into())
            .spawn(|| {
                let value = peers();
                *CACHE
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Cache {
                    value,
                    updated: Some(Instant::now()),
                    busy: false,
                };
            })
            .is_err()
        {
            cache.busy = false;
        }
    }
    if age >= Duration::from_secs(6) {
        Vec::new()
    } else {
        cache.value.clone()
    }
}
