//! Exercise the packaged protocol against a separate OS process. All key and
//! browser fixtures live under a disposable, unshared configuration.
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    net::TcpStream,
    path::Path,
    process::{Child, Command},
    time::{Duration, Instant},
};
use tungstenite::{client::IntoClientRequest, Message, WebSocket};

struct Server {
    root: tempfile::TempDir,
    process: Child,
    url: String,
}
fn command(root: &Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_grove-server"));
    c.env("GROVE_CONFIG_DIR", root.join("private"))
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .current_dir(root);
    c
}
impl Server {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let child = command(root.path())
            .args(["serve", "--web", "127.0.0.1:0"])
            .spawn()
            .unwrap();
        let mut s = Self {
            root,
            process: child,
            url: String::new(),
        };
        s.wait();
        s
    }
    fn wait(&mut self) {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            if self.root.path().join("private/runtime.sock").exists() {
                let out = command(self.root.path()).arg("web-url").output().unwrap();
                if out.status.success() {
                    self.url = String::from_utf8(out.stdout).unwrap().trim().to_owned();
                    break;
                }
            }
            assert!(self.process.try_wait().unwrap().is_none());
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(40));
        }
    }
    fn run(&self, args: &[&str]) -> String {
        let out = command(self.root.path()).args(args).output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    }
    fn list(&self) -> Value {
        let value: Value = serde_json::from_str(&self.run(&["list"])).unwrap();
        value["State"].clone()
    }
    fn restart(&mut self) {
        self.run(&["stop"]);
        assert!(self.process.wait().unwrap().success());
        self.process = command(self.root.path())
            .args(["serve", "--web", "127.0.0.1:0"])
            .spawn()
            .unwrap();
        self.wait();
    }
    fn address(&self) -> &str {
        self.url.strip_prefix("http://").unwrap()
    }
    fn post(&self, path: &str, origin: &str, body: &str, cookie: &str) -> String {
        let mut tcp = TcpStream::connect(self.address()).unwrap();
        tcp.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
        write!(tcp,"POST /api/v1/{path} HTTP/1.1\r\nHost: {}\r\nOrigin: {origin}\r\nCookie: {cookie}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",self.address(),body.len()).unwrap();
        let mut response = String::new();
        tcp.read_to_string(&mut response).unwrap();
        response
    }
    fn pair(&self, level: &str) -> (String, String) {
        let code = self.run(&["web-code"]);
        let body = json!({"code":code}).to_string();
        let r = self.post("pair", &self.url, &body, "");
        assert!(r.starts_with("HTTP/1.1 200"));
        assert!(r.contains("HttpOnly; SameSite=Strict"));
        let cookie = r
            .split("Set-Cookie: ")
            .nth(1)
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_owned();
        let number: Value = serde_json::from_str(r.split("\r\n\r\n").nth(1).unwrap()).unwrap();
        assert!(self
            .post("pair", &self.url, &body, "")
            .contains("403 Forbidden"));
        assert!(self
            .post("session", &self.url, "{}", &cookie)
            .contains("waiting"));
        let peer = self.run(&["web-approve", number["number"].as_str().unwrap(), level]);
        (cookie, peer)
    }
    fn socket(&self, cookie: &str) -> Browser {
        let mut r = format!("ws://{}/api/v1/ws", self.address())
            .into_client_request()
            .unwrap();
        r.headers_mut().insert("Origin", self.url.parse().unwrap());
        r.headers_mut().insert("Cookie", cookie.parse().unwrap());
        let tcp = TcpStream::connect(self.address()).unwrap();
        tcp.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let (socket, _) = tungstenite::client(r, tcp).unwrap();
        Browser { socket, seq: 0 }
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

struct Browser {
    socket: WebSocket<TcpStream>,
    seq: u64,
}
impl Browser {
    fn call(&mut self, target: &Value, op: Value, id: &str) -> Value {
        self.seq += 1;
        let msg =
            json!({"version":1,"sequence":self.seq,"request":{"op":op,"id":id,"target":target}});
        self.socket.send(Message::Text(msg.to_string())).unwrap();
        let msg = self.socket.read().unwrap().into_text().unwrap();
        let reply: Value = serde_json::from_str(&msg).unwrap();
        assert_eq!(reply["sequence"], self.seq);
        reply["response"].clone()
    }
}

#[test]
fn identity_origin_expiry_and_exclusion() {
    let s = Server::new();
    let second = command(s.root.path()).arg("serve").output().unwrap();
    assert!(!second.status.success());
    assert!(String::from_utf8_lossy(&second.stderr).contains("already owns"));
    assert!(s
        .post("pair", "https://unrelated.invalid", "{}", "")
        .contains("403 Forbidden"));
    let (cookie, peer) = s.pair("view");
    assert!(s
        .post("session", "https://unrelated.invalid", "{}", &cookie)
        .contains("403 Forbidden"));
    let mut browser = s.socket(&cookie);
    s.run(&["web-revoke", &peer]);
    assert!(s
        .post("session", &s.url, "{}", &cookie)
        .contains("403 Forbidden"));
    assert!(matches!(
        browser.socket.read(),
        Err(_) | Ok(Message::Close(_))
    ));
}

#[cfg(unix)]
#[test]
fn detached_work_grants_leases_receipts_and_restart() {
    let mut s = Server::new();
    let repo = s.root.path().join("work");
    assert!(Command::new("git")
        .args(["init", "-q"])
        .arg(&repo)
        .status()
        .unwrap()
        .success());
    let path = repo.to_str().unwrap();
    s.run(&["add", path]);
    let state = s.list();
    let mut t = json!({"generation":state["generation"],"session":0,"project":path,"checkout":path,"revision":"","turn":null});
    let (view, _) = s.pair("view");
    let (agents, _) = s.pair("agents");
    let (full, _) = s.pair("full");
    let mut reader = s.socket(&view);
    let mut agent = s.socket(&agents);
    let mut writer = s.socket(&full);
    let op = json!({"Launch":"Terminal"});
    let id = "a".repeat(43);
    for browser in [&mut reader, &mut agent] {
        let denial = browser.call(&t, op.clone(), &id);
        assert_eq!(denial["Error"], "Access denied");
    }
    let started = writer.call(&t, op.clone(), &id);
    let sid = started["Started"][1].as_u64().unwrap();
    assert_eq!(writer.call(&t, json!({"Receipt":id}), ""), started);
    assert!(writer.call(&t, op.clone(), &id)["Error"]
        .as_str()
        .unwrap()
        .contains("Already dispatched"));
    let mut second = s.socket(&full);
    assert!(second.call(&t, op.clone(), &"b".repeat(43))["Error"]
        .as_str()
        .unwrap()
        .contains("control"));
    t["session"] = sid.into();
    assert_eq!(
        reader.call(&t, json!("Inspect"), "")["State"]["sessions"],
        json!([])
    );
    let input = b"sleep 0.3; printf detached > marker\r";
    let r = writer.call(&t, json!({"Input":input.as_slice()}), &"c".repeat(43));
    assert!(r.get("Done").is_some(), "{r}");
    drop(writer);
    drop(second);
    drop(reader);
    drop(agent);
    let end = Instant::now() + Duration::from_secs(6);
    while !repo.join("marker").exists() {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(40));
    }
    assert_eq!(
        fs_err::read_to_string(repo.join("marker")).unwrap(),
        "detached"
    );
    let mut again = s.socket(&full);
    let r = again.call(&t, json!("Inspect"), "");
    assert_eq!(r["State"]["selected"], sid);
    assert!(r["State"]["terminal_frame"].is_object());
    assert_eq!(s.list()["sessions"][0][0], sid);
    s.restart();
    assert_eq!(s.list()["projects"][0], path);
    assert_ne!(s.list()["generation"], t["generation"]);
    assert!(s
        .post("session", &s.url, "{}", &full)
        .contains("403 Forbidden"));
    let (fresh, _) = s.pair("full");
    assert!(s.socket(&fresh).call(&t, op, &id)["Error"]
        .as_str()
        .unwrap()
        .contains("restarted"));
}
