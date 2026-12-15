//! Standalone Grove host. No window system or GPUI runtime is linked here.
#[allow(dead_code)]
mod launcher;
#[allow(dead_code)]
mod remote;
fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();
    remote::service::run(std::env::args().skip(1).collect())
}

#[cfg(test)]
mod tests {
    use super::remote::{Client, Identity, Op, Request, Response};
    use std::{
        process::{Child, Command},
        time::Duration,
    };

    struct Host(Child);
    impl Drop for Host {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[test]
    #[ignore = "Needs the unified GROVE_QA_EXECUTABLE"]
    fn unified_native_reconnect() {
        let root = tempfile::tempdir().unwrap();
        let exe = std::env::var_os("GROVE_QA_EXECUTABLE").unwrap();
        let command = || {
            let mut cmd = Command::new(&exe);
            cmd.arg("server")
                .env("GROVE_CONFIG_DIR", root.path())
                .env("HOME", root.path())
                .env_remove("DISPLAY")
                .env_remove("WAYLAND_DISPLAY");
            cmd
        };
        let mut host = Host(
            command()
                .args(["serve", "--ssh-only", "--ssh-port", "0"])
                .spawn()
                .unwrap(),
        );
        for _ in 0..100 {
            if command().arg("status").output().unwrap().status.success() {
                break;
            }
            assert!(host.0.try_wait().unwrap().is_none());
            std::thread::sleep(Duration::from_millis(50));
        }
        let admin = |args: &[&str]| {
            let out = command().args(args).output().unwrap();
            assert!(out.status.success());
            String::from_utf8(out.stdout).unwrap().trim().to_owned()
        };
        let invite = admin(&["invite", "view"]);
        let (key, code) = invite.split_once('.').unwrap();
        let peer = Identity::generate().unwrap();
        let status: serde_json::Value = serde_json::from_str(&admin(&["status"])).unwrap();
        let route = format!("127.0.0.1:{}", status["native_port"]);
        let connect = |secret| Client::connect(&route, &peer, key, secret);
        let inspect = Request {
            op: Op::Inspect,
            id: String::new(),
            target: Default::default(),
        };
        let mut first = connect(code).unwrap();
        let Response::State(state) = first.call(&inspect).unwrap() else {
            panic!()
        };
        assert_eq!(
            state.generation,
            serde_json::from_str::<serde_json::Value>(&admin(&["status"])).unwrap()["generation"]
        );
        drop(first);
        let mut second = connect("").unwrap();
        let Response::State(again) = second.call(&inspect).unwrap() else {
            panic!()
        };
        assert_eq!(state.generation, again.generation);
        assert!(matches!(
            second.call(&Request {
                op: Op::Launch("Terminal".into()),
                id: super::remote::random(),
                target: Default::default()
            }),
            Ok(Response::Error(_))
        ));
        admin(&["revoke", &peer.public]);
        assert!(!matches!(second.call(&inspect), Ok(Response::State(_))));
        assert!(connect("").is_err());
        admin(&["stop"]);
        assert!(host.0.wait().unwrap().success());
    }
}

#[cfg(all(test, target_os = "linux"))]
#[path = "server/network_tests.rs"]
mod network_tests;
