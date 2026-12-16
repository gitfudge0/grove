use super::*;

#[derive(Clone)]
pub(in crate::remote::service) struct Browser {
    pub peer: String,
    name: String,
    pub grant: Grant,
    pub live: Arc<AtomicBool>,
    pub expires: Instant,
}
impl Browser {
    pub fn active(&self) -> bool {
        self.live.load(Ordering::Acquire) && Instant::now() < self.expires
    }
}
struct Launch {
    secret: String,
    workspace: u64,
    expires: Instant,
}
struct Challenge {
    invite_id: Option<String>,
    code: String,
    workspace: u64,
    expires: Instant,
    attempts: u8,
}
struct Pending {
    name: String,
    token: String,
    number: String,
    workspace: u64,
    expires: Instant,
}

#[derive(Default)]
pub(super) struct Auth {
    launch: Option<Launch>,
    challenge: Option<Challenge>,
    pending: Option<Pending>,
    sessions: BTreeMap<String, Browser>,
}
fn digits() -> Result<String> {
    use ring::rand::{SecureRandom, SystemRandom};
    let rng = SystemRandom::new();
    let mut value = String::new();
    while value.len() < 6 {
        let mut byte = [0];
        rng.fill(&mut byte)
            .map_err(|_| anyhow::anyhow!("No random source"))?;
        if byte[0] < 250 {
            value.push(char::from(b'0' + byte[0] % 10));
        }
    }
    Ok(value)
}

// These labels are hints only. Never display an arbitrary user-agent string
// or rely on it for approval. The host compares the pending number.
fn browser_name(agent: &str) -> String {
    let browser = [
        ("Edg/", "Edge"),
        ("Firefox/", "Firefox"),
        ("FxiOS/", "Firefox"),
        ("Chrome/", "Chrome"),
        ("CriOS/", "Chrome"),
        ("Safari/", "Safari"),
    ]
    .into_iter()
    .find(|(key, _)| agent.contains(key))
    .map_or("Browser", |(_, name)| name);
    let os = ["iPhone", "iPad", "Android", "Windows", "Macintosh", "Linux"]
        .into_iter()
        .find(|key| agent.contains(key));
    match os {
        Some("Macintosh") => format!("{browser} on Mac"),
        Some(name) => format!("{browser} on {name}"),
        None => browser.to_owned(),
    }
}

fn verifier(token: &str) -> String {
    grove_core::visuals::digest(token.as_bytes())
}

impl Auth {
    pub(super) fn handover(&mut self) -> Vec<local::BrowserResume> {
        self.sweep();
        let now = std::time::SystemTime::now();
        std::mem::take(&mut self.sessions)
            .into_iter()
            .map(|(verifier, browser)| {
                browser.live.store(false, Ordering::Release);
                local::BrowserResume {
                    verifier,
                    name: browser.name,
                    grant: browser.grant,
                    peer: browser.peer,
                    expires: now + browser.expires.saturating_duration_since(Instant::now()),
                }
            })
            .collect()
    }

    pub(super) fn resume(browsers: Vec<local::BrowserResume>) -> Self {
        let mut auth = Self::default();
        for b in browsers {
            let now = Instant::now();
            let Ok(left) = b.expires.duration_since(std::time::SystemTime::now()) else {
                continue;
            };
            auth.sessions.insert(
                b.verifier,
                Browser {
                    peer: b.peer,
                    grant: b.grant,
                    name: b.name,
                    live: Arc::new(AtomicBool::new(true)),
                    expires: now + left.min(Duration::from_secs(28_800)),
                },
            );
        }
        auth
    }

    pub(super) fn in_use(&mut self) -> bool {
        self.sweep();
        self.pending.is_some() || !self.sessions.is_empty() || self.launch.is_some()
    }

    pub fn sweep(&mut self) {
        if self
            .launch
            .as_ref()
            .is_some_and(|l| l.expires <= Instant::now())
        {
            self.launch = None;
        }
        self.sessions.retain(|_, session| {
            if session.active() {
                true
            } else {
                session.live.store(false, Ordering::Release);
                false
            }
        });
        if self
            .pending
            .as_ref()
            .is_some_and(|p| Instant::now() >= p.expires)
        {
            self.pending = None;
        }
        if self
            .challenge
            .as_ref()
            .is_some_and(|c| c.attempts == 0 || Instant::now() >= c.expires)
        {
            self.challenge = None;
        }
    }
    pub fn launch(&mut self, workspace: u64) -> String {
        let secret = random();
        self.launch = Some(Launch {
            secret: secret.clone(),
            workspace,
            expires: Instant::now() + Duration::from_secs(30),
        });
        secret
    }

    pub fn redeem(&mut self, secret: &str, agent: &str, cookie: &str) -> Result<String> {
        self.sweep();
        let launch = self
            .launch
            .as_ref()
            .filter(|l| l.secret == secret)
            .context("Invalid launch link")?;
        let workspace = launch.workspace;
        self.launch = None;
        // Reopening in the same browser must preserve tab drafts and avoid
        // accumulating sessions. Never upgrade an existing restricted token.
        if self.sessions.get(&verifier(cookie)).is_some_and(|s| {
            s.grant.workspace == workspace && s.grant.access == Access::Development
        }) {
            return Ok(cookie.to_owned());
        }
        let token = random();
        self.grant(
            token.clone(),
            browser_name(agent),
            workspace,
            Access::Development,
        )?;
        self.logout(cookie);
        Ok(token)
    }

    fn grant(
        &mut self,
        token: String,
        name: String,
        workspace: u64,
        access: Access,
    ) -> Result<String> {
        ensure!(self.sessions.len() < 16, "Too many connected browsers");
        let peer = format!("browser-{}", random());
        self.sessions.insert(
            verifier(&token),
            Browser {
                name,
                peer: peer.clone(),
                grant: Grant { workspace, access },
                live: Arc::new(AtomicBool::new(true)),
                expires: Instant::now() + Duration::from_secs(28_800),
            },
        );
        Ok(peer)
    }

    pub fn challenge(&mut self, workspace: u64, invite: bool) -> Result<(String, Option<String>)> {
        self.sweep();
        ensure!(
            self.pending.is_none(),
            "Respond to the pending request first"
        );
        let code = if invite { random() } else { digits()? };
        let invite_id = invite.then(random);
        self.challenge = Some(Challenge {
            invite_id: invite_id.clone(),
            code: code.clone(),
            workspace,
            expires: Instant::now() + Duration::from_secs(300),
            attempts: 5,
        });
        Ok((code, invite_id))
    }

    pub fn begin(&mut self, code: &str, agent: &str) -> Result<(String, String)> {
        self.sweep();
        let challenge = self.challenge.as_mut().context("Pairing disabled")?;
        challenge.attempts -= 1;
        ensure!(code == challenge.code, "Invalid pairing code");
        let token = random();
        let number = digits()?;
        self.pending = Some(Pending {
            name: browser_name(agent),
            token: token.clone(),
            number: number.clone(),
            workspace: challenge.workspace,
            expires: Instant::now() + Duration::from_secs(90),
        });
        self.challenge = None;
        Ok((token, number))
    }

    pub fn get(&mut self, token: &str) -> Option<Browser> {
        self.sweep();
        self.sessions.get(&verifier(token)).cloned()
    }

    pub fn waiting(&self, token: &str) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|p| p.token == token && p.expires > Instant::now())
    }

    pub fn logout(&mut self, token: &str) {
        if self.waiting(token) {
            self.pending = None;
        }
        self.revoke(&verifier(token));
    }

    fn revoke(&mut self, token: &str) {
        if let Some(session) = self.sessions.remove(token) {
            session.live.store(false, Ordering::Release);
        }
    }

    pub fn status(&mut self, workspace: u64) -> serde_json::Value {
        self.sweep();
        let now = Instant::now();
        let invite = self.challenge.as_ref().filter(|c| c.invite_id.is_some());
        json!({
            "active_workspace": workspace,
            "pending":self.pending.as_ref().map(|p|&p.number),
            "pending_name":self.pending.as_ref().map(|p|&p.name),
            "workspace":self.pending.as_ref().map(|p|p.workspace),
            "invite_id":invite.and_then(|c|c.invite_id.as_ref()),
            "invite_seconds_left":invite.map_or(0,|c|c.expires.saturating_duration_since(now).as_secs()),
            "sessions":self.sessions.values().map(|s|json!({
                "id":s.peer,"name":s.name,"workspace":s.grant.workspace,"access":s.grant.access,
                "seconds_left":s.expires.saturating_duration_since(now).as_secs()
            })).collect::<Vec<_>>()
        })
    }

    pub fn command(&mut self, args: &[&str], workspace: u64) -> Result<String> {
        self.sweep();
        match args {
            ["web-code"] => return Ok(self.challenge(workspace, false)?.0),
            ["web-deny"] => {
                self.pending = None;
                self.challenge = None;
            }
            ["web-deny", number] | ["web-approve", number, _] => {
                let pending = self
                    .pending
                    .as_ref()
                    .filter(|p| p.number == *number && p.workspace == workspace)
                    .context("Pairing request changed")?;
                if let ["web-approve", _, level] = args {
                    let peer = self.grant(
                        pending.token.clone(),
                        pending.name.clone(),
                        workspace,
                        admin::access(level)?,
                    )?;
                    self.pending = None;
                    return Ok(peer);
                }
                self.pending = None;
            }
            ["web-revoke", peer] => {
                let token = self
                    .sessions
                    .iter()
                    .find(|(_, s)| s.peer == *peer)
                    .context("Unknown browser")?
                    .0
                    .clone();
                self.revoke(&token);
            }
            ["web-stop"] => {
                self.launch = None;
                self.pending = None;
                self.challenge = None;
                for s in self.sessions.values() {
                    s.live.store(false, Ordering::Release);
                }
                self.sessions.clear();
            }
            _ => bail!("Unknown browser command"),
        }
        Ok("OK".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn managed_handover_preserves_scope_without_replaying_secrets() {
        let mut auth = Auth::default();
        let token = random();
        let peer = auth
            .grant(token.clone(), "Browser".into(), 7, Access::View)
            .unwrap();
        let old = auth.get(&token).unwrap();
        let expired = random();
        auth.grant(expired.clone(), "Other".into(), 3, Access::Development)
            .unwrap();
        let launch = auth.launch(7);
        let mut grants = auth.handover();
        assert!(!old.active());
        assert!(!serde_json::to_string(&grants).unwrap().contains(&token));
        grants
            .iter_mut()
            .find(|b| b.verifier == verifier(&expired))
            .unwrap()
            .expires = std::time::UNIX_EPOCH;
        let mut resumed = Auth::resume(grants);
        assert!(resumed.get(&expired).is_none());
        assert!(resumed.redeem(&launch, "", "").is_err());
        let browser = resumed.get(&token).unwrap();
        assert_eq!(browser.peer, peer);
        assert_eq!(browser.grant.workspace, 7);
        assert_eq!(browser.grant.access, Access::View);
        assert!(browser.expires <= old.expires + Duration::from_millis(1));
        resumed.command(&["web-revoke", &peer], 7).unwrap();
        assert!(!browser.active());
        assert!(resumed.handover().is_empty());
    }

    #[test]
    fn pairing_is_limited_single_use_and_bound_to_workspace() {
        let mut auth = Auth::default();
        let code = auth.command(&["web-code"], 1).unwrap();
        for _ in 0..5 {
            assert!(auth.begin("invalid", "").is_err());
        }
        assert!(auth.begin(&code, "").is_err());
        let code = auth.command(&["web-code"], 1).unwrap();
        let (token, number) = auth.begin(&code, "").unwrap();
        assert!(auth.begin(&code, "").is_err());
        let approve = ["web-approve", &number, "view"];
        assert!(auth.command(&approve, 2).is_err());
        assert!(auth.get(&token).is_none());
        auth.command(&approve, 1).unwrap();
        assert!(auth.command(&approve, 1).is_err());
        let browser = auth.get(&token).unwrap();
        assert!(browser.active());
        auth.sessions.get_mut(&verifier(&token)).unwrap().expires = Instant::now();
        assert!(auth.get(&token).is_none());
        assert!(!browser.active());
    }

    #[test]
    fn launch_is_single_use_short_lived_and_distinct_from_the_cookie() {
        let mut auth = Auth::default();
        let stale = auth.launch(2);
        let secret = auth.launch(3);
        assert!(auth.redeem(&stale, "", "").is_err());
        assert!(auth.begin(&secret, "").is_err());
        assert!(!auth.status(3).to_string().contains(&secret));
        let token = auth.redeem(&secret, "Linux Chrome/120", "").unwrap();
        assert_ne!(token, secret);
        assert!(auth.redeem(&secret, "", "").is_err());
        let session = auth.get(&token).unwrap();
        assert_eq!(session.grant.workspace, 3);
        assert_eq!(session.grant.access, Access::Development);
        let status = auth.status(3);
        assert_eq!(status["sessions"][0]["name"], "Chrome on Linux");
        assert!(!status.to_string().contains(&token));

        let again = auth.launch(3);
        assert_eq!(auth.redeem(&again, "", &token).unwrap(), token);
        assert_eq!(auth.sessions.len(), 1);
        let expired = auth.launch(3);
        auth.launch.as_mut().unwrap().expires = Instant::now();
        assert!(auth.redeem(&expired, "", "").is_err());
        let stopped = auth.launch(3);
        auth.command(&["web-stop"], 3).unwrap();
        assert!(auth.redeem(&stopped, "", "").is_err());
        assert!(!session.active());
    }

    #[test]
    fn qr_requests_require_matching_approval_and_never_grant_direct_access() {
        let mut auth = Auth::default();
        let (secret, id) = auth.challenge(1, true).unwrap();
        let status = auth.status(1);
        assert_eq!(status["invite_id"], id.unwrap());
        assert!(!status.to_string().contains(&secret));
        assert!(auth.redeem(&secret, "", "").is_err());
        let (token, number) = auth.begin(&secret, "iPhone Safari/1").unwrap();
        assert!(auth.begin(&secret, "").is_err());
        let status = auth.status(1);
        assert!(status["invite_id"].is_null());
        assert_eq!(status["pending_name"], "Safari on iPhone");
        assert!(auth.get(&token).is_none());
        assert!(auth.command(&["web-deny", &number], 2).is_err());
        assert!(auth.command(&["web-deny", "stale"], 1).is_err());
        assert!(auth.waiting(&token));
        auth.command(&["web-deny", &number], 1).unwrap();
        assert!(!auth.waiting(&token));

        let (secret, _) = auth.challenge(1, true).unwrap();
        let (token, number) = auth.begin(&secret, "").unwrap();
        auth.command(&["web-approve", &number, "view"], 1).unwrap();
        let session = auth.get(&token).unwrap();
        assert_eq!(session.grant.access, Access::View);
        let secret = auth.launch(1);
        let fresh = auth.redeem(&secret, "", &token).unwrap();
        assert_ne!(token, fresh);
        assert!(!session.active());
        assert!(auth.get(&token).is_none());
    }
}
