use super::*;

#[derive(Clone)]
pub(in crate::remote::service) struct Browser {
    pub peer: String,
    pub grant: Grant,
    pub live: Arc<AtomicBool>,
    pub expires: Instant,
}
impl Browser {
    pub fn active(&self) -> bool {
        self.live.load(Ordering::Acquire) && Instant::now() < self.expires
    }
}
struct Challenge {
    code: String,
    workspace: u64,
    expires: Instant,
    attempts: u8,
}
struct Pending {
    token: String,
    number: String,
    workspace: u64,
    expires: Instant,
}

#[derive(Default)]
pub(super) struct Auth {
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

impl Auth {
    pub fn sweep(&mut self) {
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
    pub fn begin(&mut self, code: &str) -> Result<(String, String)> {
        self.sweep();
        let challenge = self.challenge.as_mut().context("Pairing disabled")?;
        challenge.attempts -= 1;
        ensure!(code == challenge.code, "Invalid pairing code");
        let token = random();
        let number = digits()?;
        self.pending = Some(Pending {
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
        self.sessions.get(token).cloned()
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
        if let Some(session) = self.sessions.remove(token) {
            session.live.store(false, Ordering::Release);
        }
    }

    pub fn command(&mut self, args: &[&str], workspace: u64) -> Result<String> {
        self.sweep();
        match args {
            ["web-code"]=>{
                ensure!(self.pending.is_none(),"Respond to the pending request first");
                let code=digits()?;
                self.challenge=Some(Challenge{code:code.clone(),workspace,expires:Instant::now()+Duration::from_secs(300),attempts:5});
                return Ok(code)
            }
            ["web-status"]=>return Ok(serde_json::json!({
                "pending":self.pending.as_ref().map(|p|&p.number),
                "workspace":self.pending.as_ref().map(|p|p.workspace),
                "sessions":self.sessions.values().map(|s|serde_json::json!({"id":s.peer,"workspace":s.grant.workspace,"access":s.grant.access})).collect::<Vec<_>>()
            }).to_string()),
            ["web-deny"]=>{self.pending=None;self.challenge=None;}
            ["web-approve",number,level]=>{
                let access=admin::access(level)?;
                ensure!(self.sessions.len()<16,"Too many connected browsers");
                let pending=self.pending.as_ref().filter(|p|p.number==*number&&p.workspace==workspace).context("Pairing request changed")?;
                let peer=format!("browser-{}",random());
                self.sessions.insert(pending.token.clone(),Browser{peer:peer.clone(),grant:Grant{workspace,access},live:Arc::new(AtomicBool::new(true)),expires:Instant::now()+Duration::from_secs(28_800)});
                self.pending=None;
                return Ok(peer)
            }
            ["web-revoke",peer]=>{
                let token=self.sessions.iter().find(|(_,s)|s.peer==*peer).context("Unknown browser")?.0.clone();
                self.logout(&token);
            }
            ["web-stop"]=>{
                self.pending=None;self.challenge=None;
                for s in self.sessions.values(){s.live.store(false,Ordering::Release);}
                self.sessions.clear();
            }
            _=>bail!("Unknown browser command")
        }
        Ok("OK".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_is_limited_single_use_and_bound_to_workspace() {
        let mut auth = Auth::default();
        let code = auth.command(&["web-code"], 1).unwrap();
        for _ in 0..5 {
            assert!(auth.begin("invalid").is_err());
        }
        assert!(auth.begin(&code).is_err());
        let code = auth.command(&["web-code"], 1).unwrap();
        let (token, number) = auth.begin(&code).unwrap();
        assert!(auth.begin(&code).is_err());
        let approve = ["web-approve", &number, "view"];
        assert!(auth.command(&approve, 2).is_err());
        assert!(auth.get(&token).is_none());
        auth.command(&approve, 1).unwrap();
        assert!(auth.command(&approve, 1).is_err());
        let browser = auth.get(&token).unwrap();
        assert!(browser.active());
        auth.sessions.get_mut(&token).unwrap().expires = Instant::now();
        assert!(auth.get(&token).is_none());
        assert!(!browser.active());
    }
}
