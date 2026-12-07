//! Native authorization-code flow with a single-use loopback callback and PKCE.
use super::agent;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use ring::{
    digest,
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    time::{Duration, Instant},
};
use url::Url;

#[derive(Clone)]
pub struct Config {
    pub(super) origin: Url,
    issuer: Url,
    client_id: String,
    audience: String,
}

macro_rules! setting {
    ($name:literal) => {
        std::env::var($name)
            .ok()
            .or_else(|| option_env!($name).map(str::to_owned))
            .filter(|s| !s.trim().is_empty())
            .ok_or(concat!("Hosting setup is missing ", $name, "."))?
    };
}

fn secure_url(value: &str) -> Result<Url, String> {
    let url = Url::parse(value).map_err(|_| "Invalid sharing configuration URL.")?;
    let local = matches!(url.host_str(), Some("127.0.0.1" | "[::1]" | "localhost"));
    if !url.has_host()
        || !(url.scheme() == "https" || local && url.scheme() == "http")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(
            "Sharing requires an HTTPS endpoint or a loopback development endpoint.".into(),
        );
    }
    Ok(url)
}
impl Config {
    pub fn load() -> Result<Self, String> {
        let origin = secure_url(&setting!("GROVE_SHARE_ORIGIN"))?;
        if origin.path() != "/" {
            return Err("GROVE_SHARE_ORIGIN must contain only an origin.".into());
        }
        Ok(Self {
            origin,
            issuer: secure_url(&setting!("GROVE_SHARE_OIDC_ISSUER"))?,
            client_id: setting!("GROVE_SHARE_OIDC_CLIENT_ID"),
            audience: setting!("GROVE_SHARE_OIDC_AUDIENCE"),
        })
    }
    fn credential(&self) -> Result<keyring::Entry, String> {
        let key = crate::visuals::digest(
            format!(
                "{}\n{}\n{}\n{}",
                self.origin, self.issuer, self.client_id, self.audience
            )
            .as_bytes(),
        );
        keyring::Entry::new("Grove artifact sharing", &key)
            .map_err(|_| "OS credential storage is unavailable.".into())
    }
    pub fn session(&self) -> Result<Option<Session>, String> {
        match self.credential()?.get_password() {
            Ok(raw) => {
                let saved: Saved = serde_json::from_str(&raw)
                    .map_err(|_| "Could not read saved publisher credentials.")?;
                if saved.expires_at <= now() + 15 {
                    return Ok(None);
                }
                Ok(Some(Session {
                    config: self.clone(),
                    token: saved.token,
                    publisher: saved.publisher,
                }))
            }
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err("Unlock the OS credential store to use artifact sharing.".into()),
        }
    }
    pub fn authorize(&self) -> Result<Authorization, String> {
        #[derive(Deserialize)]
        struct Discovery {
            issuer: String,
            authorization_endpoint: String,
            token_endpoint: String,
        }
        let doc: Discovery = agent()
            .get(format!(
                "{}/.well-known/openid-configuration",
                self.issuer.as_str().trim_end_matches('/')
            ))
            .call()
            .map_err(|_| "Could not reach the publisher sign-in service.")?
            .body_mut()
            .read_json()
            .map_err(|_| "Invalid sign-in discovery response.")?;
        if secure_url(&doc.issuer)? != self.issuer {
            return Err("Sign-in issuer does not match the configured issuer.".into());
        }
        let mut url = secure_url(&doc.authorization_endpoint)?;
        let token_url = secure_url(&doc.token_endpoint)?;
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .map_err(|_| "Could not open the local sign-in callback.")?;
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let redirect = format!(
            "http://{}/callback",
            listener.local_addr().map_err(|e| e.to_string())?
        );
        let verifier = random()?;
        let state = random()?;
        let challenge =
            URL_SAFE_NO_PAD.encode(digest::digest(&digest::SHA256, verifier.as_bytes()));
        url.query_pairs_mut().extend_pairs([
            ("response_type", "code"),
            ("scope", "openid"),
            ("client_id", &self.client_id),
            ("redirect_uri", &redirect),
            ("state", &state),
            ("code_challenge_method", "S256"),
            ("code_challenge", &challenge),
            ("audience", &self.audience),
        ]);
        Ok(Authorization {
            url,
            token_url,
            config: self.clone(),
            listener,
            redirect,
            state,
            verifier,
        })
    }
}

pub(super) fn random() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| "System randomness is unavailable.")?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
#[derive(Serialize, Deserialize)]
struct Saved {
    token: String,
    publisher: String,
    expires_at: u64,
}
#[derive(Clone)]
pub struct Session {
    pub(super) config: Config,
    pub(super) token: String,
    pub(super) publisher: String,
}
pub struct Authorization {
    pub url: Url,
    token_url: Url,
    config: Config,
    listener: TcpListener,
    redirect: String,
    state: String,
    verifier: String,
}
impl Authorization {
    pub fn finish(self, cancelled: &std::sync::atomic::AtomicBool) -> Result<Session, String> {
        let saved = self.exchange(cancelled)?;
        if cancelled.load(std::sync::atomic::Ordering::Acquire) {
            return Err("Sign-in was cancelled.".into());
        }
        self.config
            .credential()?
            .set_password(
                &serde_json::to_string(&saved)
                    .map_err(|_| "Could not encode publisher credentials.")?,
            )
            .map_err(|_| "Unlock the OS credential store and sign in again.")?;
        Ok(Session {
            config: self.config,
            publisher: saved.publisher,
            token: saved.token,
        })
    }
    fn exchange(&self, cancelled: &std::sync::atomic::AtomicBool) -> Result<Saved, String> {
        let deadline = Instant::now() + Duration::from_secs(180);
        let code = loop {
            if cancelled.load(std::sync::atomic::Ordering::Acquire) {
                return Err("Sign-in was cancelled.".into());
            }
            if Instant::now() >= deadline {
                return Err("Sign-in timed out. Start sign-in again.".into());
            }
            let (mut stream, _) = match self.listener.accept() {
                Ok(pair) => pair,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                }
                Err(_) => return Err("Could not receive the sign-in callback.".into()),
            };
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .map_err(|e| e.to_string())?;
            let mut line = String::new();
            if BufReader::new((&stream).take(8192))
                .read_line(&mut line)
                .is_err()
            {
                continue;
            }
            let mut parts = line.split_whitespace();
            if parts.next() != Some("GET") {
                continue;
            }
            let Some(path) = parts.next().filter(|p| p.starts_with("/callback?")) else {
                continue;
            };
            let Ok(callback) = Url::parse(&format!("http://127.0.0.1{path}")) else {
                continue;
            };
            let params = callback
                .query_pairs()
                .collect::<std::collections::HashMap<_, _>>();
            if params.get("state").map(|v| v.as_ref()) != Some(&self.state) {
                continue;
            }
            let _=stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nCache-Control: no-store\r\nConnection: close\r\n\r\nReturn to Grove to continue.");
            break params
                .get("code")
                .filter(|v| !v.is_empty())
                .ok_or("Publisher sign-in was cancelled.")?
                .to_string();
        };
        #[derive(Deserialize)]
        struct Tokens {
            access_token: String,
            expires_in: u64,
            token_type: String,
        }
        let tokens: Tokens = agent()
            .post(self.token_url.as_str())
            .send_form([
                ("grant_type", "authorization_code"),
                ("client_id", &self.config.client_id),
                ("code", &code),
                ("redirect_uri", &self.redirect),
                ("code_verifier", &self.verifier),
            ])
            .map_err(|_| "The sign-in service could not complete authorization.")?
            .body_mut()
            .read_json()
            .map_err(|_| "Invalid publisher credential response.")?;
        if !tokens.token_type.eq_ignore_ascii_case("bearer") {
            return Err("The sign-in service must issue bearer access tokens.".into());
        }
        // Only the Worker authorizes API operations. The subject here namespaces local retry state.
        let claims = tokens
            .access_token
            .split('.')
            .nth(1)
            .and_then(|p| URL_SAFE_NO_PAD.decode(p).ok())
            .and_then(|v| serde_json::from_slice::<serde_json::Value>(&v).ok())
            .ok_or("The service requires a JWT access token.")?;
        let subject = claims["sub"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("Publisher identity is missing.")?;
        let saved = Saved {
            token: tokens.access_token,
            publisher: subject.to_owned(),
            expires_at: now().saturating_add(tokens.expires_in),
        };
        Ok(saved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpStream;

    fn reply(stream: &mut TcpStream, body: serde_json::Value) {
        let json = body.to_string();
        write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",json.len(),json).unwrap();
    }

    #[test]
    fn loopback_publisher_sign_in_binds_callback_state_and_pkce_to_token_exchange() {
        let issuer = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", issuer.local_addr().unwrap());
        let config = Config {
            origin: secure_url(&base).unwrap(),
            issuer: secure_url(&base).unwrap(),
            client_id: "desktop".into(),
            audience: "artifacts".into(),
        };
        let server = std::thread::spawn(move || {
            let (mut discovery, _) = issuer.accept().unwrap();
            let mut reader = BufReader::new(&discovery);
            let mut first = String::new();
            reader.read_line(&mut first).unwrap();
            assert!(first.starts_with("GET /.well-known/openid-configuration "));
            reply(
                &mut discovery,
                serde_json::json!({"issuer":base,"authorization_endpoint":format!("{base}/authorize"),"token_endpoint":format!("{base}/token")}),
            );
            let (mut exchange, _) = issuer.accept().unwrap();
            let mut reader = BufReader::new(&exchange);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert!(line.starts_with("POST /token "));
            let mut len = 0usize;
            loop {
                line.clear();
                reader.read_line(&mut line).unwrap();
                if line.trim().is_empty() {
                    break;
                }
                if let Some((key, v)) = line.split_once(':') {
                    if key.eq_ignore_ascii_case("content-length") {
                        len = v.trim().parse().unwrap();
                    }
                }
            }
            let mut form = vec![0; len];
            reader.read_exact(&mut form).unwrap();
            let pairs =
                url::form_urlencoded::parse(&form).collect::<std::collections::HashMap<_, _>>();
            assert_eq!(pairs["code"], "example-code");
            assert_eq!(pairs["client_id"], "desktop");
            assert_eq!(pairs["grant_type"], "authorization_code");
            let challenge = URL_SAFE_NO_PAD.encode(digest::digest(
                &digest::SHA256,
                pairs["code_verifier"].as_bytes(),
            ));
            let token = format!(
                "header.{}.sig",
                URL_SAFE_NO_PAD.encode(br#"{"sub":"publisher-fixture"}"#)
            );
            reply(
                &mut exchange,
                serde_json::json!({"access_token":token,"token_type":"Bearer","expires_in":600}),
            );
            challenge
        });
        let auth = config.authorize().unwrap();
        let params = auth
            .url
            .query_pairs()
            .into_owned()
            .collect::<std::collections::HashMap<_, _>>();
        assert_eq!(params["audience"], "artifacts");
        assert_eq!(params["code_challenge_method"], "S256");
        let redirect = Url::parse(&params["redirect_uri"]).unwrap();
        let address = format!("127.0.0.1:{}", redirect.port().unwrap());
        for state in ["irrelevant", params["state"].as_str()] {
            let mut stream = TcpStream::connect(&address).unwrap();
            write!(
                stream,
                "GET /callback?code=example-code&state={state} HTTP/1.1\r\nHost: localhost\r\n\r\n"
            )
            .unwrap();
        }
        let saved = auth
            .exchange(&std::sync::atomic::AtomicBool::new(false))
            .unwrap();
        assert_eq!(saved.publisher, "publisher-fixture");
        assert_eq!(server.join().unwrap(), params["code_challenge"]);
    }

    #[test]
    fn host_and_credentials_must_stay_on_secure_endpoints() {
        for invalid in [
            "http://service.example",
            "https://person:token@example.org",
            "file:///tmp/issuer",
            "https://example.org/?password=secret",
        ] {
            assert!(secure_url(invalid).is_err());
        }
        assert!(secure_url("https://accounts.example.org/tenant").is_ok());
        assert!(secure_url("http://127.0.0.1:52111").is_ok());
    }
}
