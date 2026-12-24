//! The fragment stays on the receiving desktop. Never accept relay endpoints,
//! arbitrary ports, SSH commands or public addresses from an invitation.
use super::{nearby, relay, Identity, PORT};
use anyhow::{ensure, Context, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;

const PREFIX: &str = "grove://invite/1#";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Invite {
    host: String,
    token: String,
    lan: Vec<Ipv4Addr>,
    relay: Option<String>,
}

pub fn create(identity: &Identity, code: &str) -> Result<String> {
    let lan = nearby::routes()
        .iter()
        .filter_map(|route| {
            route
                .parse::<std::net::SocketAddrV4>()
                .ok()
                .map(|s| *s.ip())
        })
        .collect::<Vec<_>>();
    let relay = relay::configured()
        .then(|| relay::key(identity))
        .transpose()?;
    ensure!(
        !lan.is_empty() || relay.is_some(),
        "Connect to a private network to share this computer"
    );
    let invite = Invite {
        host: identity.public.clone(),
        token: code.into(),
        lan,
        relay,
    };
    Ok(format!(
        "{PREFIX}{}",
        B64.encode(serde_json::to_vec(&invite)?)
    ))
}

pub fn parse(link: &str) -> Result<(String, Vec<String>, String)> {
    ensure!(link.len() <= 2048, "Invitation too long");
    let body = link
        .strip_prefix(PREFIX)
        .context("Unsupported invitation. Update Grove or ask for a new link.")?;
    let invite: Invite = B64
        .decode(body)
        .ok()
        .and_then(|raw| serde_json::from_slice(&raw).ok())
        .context("Paste the entire invitation")?;
    for field in [&invite.host, &invite.token]
        .into_iter()
        .chain(invite.relay.as_ref())
    {
        ensure!(
            field.len() == 43 && B64.decode(field).is_ok_and(|v| v.len() == 32),
            "Invalid invitation"
        );
    }
    ensure!(invite.lan.len() <= 12, "Too many addresses");
    let mut routes = Vec::new();
    for ip in invite.lan {
        ensure!(ip.is_private(), "Invalid local address");
        let route = format!("{ip}:{PORT}");
        if !routes.contains(&route) {
            routes.push(route);
        }
    }
    if let Some(key) = invite.relay {
        routes.push(format!("relay:{key}"));
    }
    ensure!(
        !routes.is_empty(),
        "No connection available. Ask for a new invitation."
    );
    Ok((invite.host, routes, invite.token))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_fixed_port_lan_and_managed_relay_routes() {
        let mut i = Invite {
            host: super::super::random(),
            token: super::super::random(),
            lan: vec![Ipv4Addr::new(192, 168, 0, 5); 2],
            relay: Some(super::super::random()),
        };
        let encode = |i: &Invite| format!("{PREFIX}{}", B64.encode(serde_json::to_vec(i).unwrap()));
        let (key, routes, token) = parse(&encode(&i)).unwrap();
        assert_eq!((key, token), (i.host.clone(), i.token.clone()));
        assert_eq!(
            routes,
            vec![
                format!("192.168.0.5:{PORT}"),
                format!("relay:{}", i.relay.as_ref().unwrap())
            ]
        );
        i.lan = vec![Ipv4Addr::LOCALHOST];
        assert!(parse(&encode(&i)).is_err());
        i.lan.clear();
        assert!(parse(&encode(&i)).is_ok());
        i.relay = Some("ssh:untrusted".into());
        assert!(parse(&encode(&i)).is_err());
        i.relay = None;
        assert!(parse(&encode(&i)).is_err());
        assert!(parse(&format!("{PREFIX}{}", "x".repeat(4096))).is_err());
    }
}
