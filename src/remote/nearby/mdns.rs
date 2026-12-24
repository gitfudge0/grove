//! Optional link-local DNS-SD discovery. Advertisements are untrusted hints.
//! The direct connection still pins the key and performs the pairing protocol.
use super::{label, random, valid_key, PORT};
use mdns_sd::{
    IfKind, IfPredicate, ResolvedService, ScopedIp, ServiceDaemon, ServiceEvent, ServiceInfo,
};
use std::net::{IpAddr, SocketAddr, SocketAddrV6};

fn service_type(bucket: Option<u8>) -> Option<String> {
    match bucket {
        None => Some("_grove-v1._tcp.local.".into()),
        Some(d @ b'0'..=b'9') => Some(format!("_grove-c1-{}._tcp.local.", char::from(d))),
        _ => None,
    }
}

fn eligible(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => a.is_private(),
        IpAddr::V6(a) => a.is_unicast_link_local(),
    }
}

fn interfaces() -> IfKind {
    IfKind::Predicate(IfPredicate::new(|i| eligible(i.ip())))
}

struct Session {
    daemon: ServiceDaemon,
    registration: Option<String>,
}

impl Session {
    fn start() -> Option<Self> {
        if !if_addrs::get_if_addrs()
            .ok()?
            .iter()
            .any(|i| i.is_oper_up() && eligible(i.ip()))
        {
            return None;
        }
        let session = Self {
            daemon: ServiceDaemon::new().ok()?,
            registration: None,
        };
        session.daemon.disable_interface(IfKind::All).ok()?;
        session.daemon.enable_interface(interfaces()).ok()?;
        Some(session)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Some(fullname) = &self.registration {
            let _ = self.daemon.unregister(fullname);
        }
        let _ = self.daemon.shutdown();
    }
}

pub(super) fn advertise(key: &str, name: &str, bucket: Option<u8>) -> Option<impl Drop> {
    let ty = service_type(bucket)?;
    // New names for each visibility window, independent of the machine hostname.
    let id = format!("grove-{}", random().replace('_', "a"));
    let name = label(name);
    let properties = [("key", key), ("name", name.as_str())];
    let mut service =
        ServiceInfo::new(&ty, &id, &format!("{id}.local."), "", PORT, &properties[..])
            .ok()?
            .enable_addr_auto();
    // Random 256-bit identifiers make a collision negligible. Do not spend
    // most of a short code lookup waiting for hostname conflict probes.
    service.set_requires_probe(false);
    service.set_interfaces(vec![interfaces()]);
    service.set_host_ttl(ServiceInfo::MIN_TTL).ok()?;
    service.set_other_ttl(ServiceInfo::MIN_TTL).ok()?;
    let mut session = Session::start()?;
    let fullname = service.get_fullname().to_owned();
    session.daemon.register(service).ok()?;
    session.registration = Some(fullname);
    Some(session)
}

fn endpoint(ip: IpAddr, index: u32) -> Option<SocketAddr> {
    if !eligible(ip) {
        return None;
    }
    match ip {
        IpAddr::V4(addr) => Some(SocketAddr::from((addr, PORT))),
        IpAddr::V6(addr) if index != 0 => Some(SocketAddrV6::new(addr, PORT, 0, index).into()),
        IpAddr::V6(_) => None,
    }
}

type Candidate = (String, String, SocketAddr);

fn candidates(service: &ResolvedService, ty: &str) -> Vec<Candidate> {
    let key = service.get_property_val_str("key").unwrap_or_default();
    if service.port != PORT || service.ty_domain != ty || !valid_key(key) {
        return Vec::new();
    }
    let name = label(service.get_property_val_str("name").unwrap_or_default());
    service
        .get_addresses()
        .iter()
        .take(16)
        .filter_map(|addr| {
            let scope = match addr {
                ScopedIp::V6(ip) => ip.scope_id().index,
                _ => 0,
            };
            Some((
                key.to_owned(),
                name.clone(),
                endpoint(addr.to_ip_addr(), scope)?,
            ))
        })
        .collect()
}

/// A temporary empty poll is not the end of the search. Bound work per poll
/// even if the link is busy with other DNS-SD traffic.
pub(super) fn browse(bucket: Option<u8>) -> Option<impl Iterator<Item = Candidate>> {
    let ty = service_type(bucket)?;
    let session = Session::start()?;
    let events = session.daemon.browse(&ty).ok()?;
    let mut pending = Vec::new();
    Some(std::iter::from_fn(move || {
        let _keep_alive = &session;
        if let Some(item) = pending.pop() {
            return Some(item);
        }
        for _ in 0..16 {
            if let ServiceEvent::ServiceResolved(info) = events.try_recv().ok()? {
                pending = candidates(&info, &ty);
                if let Some(item) = pending.pop() {
                    return Some(item);
                }
            }
        }
        None
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_is_required_and_public_addresses_are_excluded() {
        for address in [
            "127.0.0.1",
            "100.64.0.1",
            "192.0.2.1",
            "::1",
            "2001:db8::1",
            "fd00::1",
        ] {
            assert_eq!(endpoint(address.parse().unwrap(), 3), None);
        }
        let ip = "fe80::5".parse().unwrap();
        assert_eq!(endpoint(ip, 0), None);
        assert_eq!(
            endpoint(ip, 3).unwrap().to_string(),
            format!("[fe80::5%3]:{PORT}")
        );
    }

    #[test]
    fn only_matching_services_with_a_valid_pin_and_fixed_port_are_candidates() {
        let ty = service_type(Some(b'1')).unwrap();
        let key = "a".repeat(43);
        let resolve = |pin: &str, port| {
            let properties = [("key", pin), ("name", "Host!")];
            ServiceInfo::new(
                &ty,
                "test",
                "test.local.",
                "10.0.0.1,192.0.2.1",
                port,
                &properties[..],
            )
            .unwrap()
            .as_resolved_service()
        };
        let service = resolve(&key, PORT);
        assert_eq!(
            candidates(&service, &ty),
            vec![(
                key.clone(),
                "Host".into(),
                format!("10.0.0.1:{PORT}").parse().unwrap()
            )]
        );
        assert_eq!(
            candidates(&service, &service_type(None).unwrap()),
            [] as [Candidate; 0]
        );
        assert_eq!(
            candidates(&service, &service_type(Some(b'2')).unwrap()),
            [] as [Candidate; 0]
        );
        assert_eq!(candidates(&resolve("bad", PORT), &ty), [] as [Candidate; 0]);
        assert_eq!(candidates(&resolve(&key, 22), &ty), [] as [Candidate; 0]);
        assert!(service_type(Some(b'/')).is_none());
    }

    #[test]
    #[ignore = "requires an isolated multicast-capable private interface"]
    fn multicast_round_trip() {
        use std::time::{Duration, Instant};
        let key = random();
        let mut browser = browse(None).unwrap();
        let _registration = advertise(&key, "Test Host", None).unwrap();
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            if let Some((pin, name, addr)) = browser.next() {
                if pin == key {
                    assert_eq!(name, "Test Host");
                    assert_eq!(addr.port(), PORT);
                    assert!(eligible(addr.ip()));
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("Grove mDNS announcement was not received");
    }
}
