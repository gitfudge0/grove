//! Standalone Grove host. No window system or GPUI runtime is linked here.
mod icon_catalog;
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

    #[test]
    fn recover_only_the_same_saved_conversation() {
        use super::remote::{State, Target};
        let old = State {
            generation: "old".into(),
            workspace_identity: "scope".into(),
            session_identities: [(1, "saved".into())].into(),
            ..Default::default()
        };
        let target = Target {
            generation: "old".into(),
            project: "repo".into(),
            checkout: "wt".into(),
            session: 1,
            turn: Some("stale".into()),
            revision: "old".into(),
        };
        let row = |id| (id, "same title".into(), "wt".into(), "repo".into());
        let mut next = State {
            generation: "new".into(),
            workspace_identity: "scope".into(),
            sessions: vec![row(1), row(9)],
            checkouts: [("repo".into(), vec![("wt".into(), String::new())])].into(),
            session_identities: [(1, "other".into()), (9, "saved".into())].into(),
            ..Default::default()
        };
        let recovered = next.recover_target(&old, &target).unwrap();
        assert_eq!(recovered.session, 9);
        assert!(recovered.turn.is_none() && recovered.revision.is_empty());
        next.session_identities.insert(1, "saved".into());
        assert!(next.recover_target(&old, &target).is_none());
        next.session_identities.clear();
        assert!(next.recover_target(&old, &target).is_none());
        next.session_identities.insert(9, "saved".into());
        next.workspace_identity = "different".into();
        assert!(next.recover_target(&old, &target).is_none());
    }

    struct Host(Child);
    impl Drop for Host {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[test]
    #[ignore = "Needs the unified GROVE_QA_EXECUTABLE"]
    fn managed_upgrade_is_generation_bound_and_waits_for_terminals() {
        use std::io::Write;
        use std::process::Stdio;
        let root = tempfile::tempdir().unwrap();
        let repo = root.path().join("repo");
        assert!(Command::new("git")
            .args(["init", "-q"])
            .arg(&repo)
            .status()
            .unwrap()
            .success());
        let exe = std::env::var_os("GROVE_QA_EXECUTABLE").unwrap();
        let command = || {
            let mut cmd = Command::new(&exe);
            cmd.arg("server")
                .env("GROVE_CONFIG_DIR", root.path())
                .env("HOME", root.path());
            cmd
        };
        let mut host = Host(command().args(["serve", "--desktop"]).spawn().unwrap());
        let status = || command().arg("status").output().unwrap();
        for _ in 0..100 {
            if status().status.success() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let info: serde_json::Value = serde_json::from_slice(&status().stdout).unwrap();
        assert_eq!(info["managed"], true);
        let generation = info["generation"].as_str().unwrap();
        let retire = |id: &str| command().args(["retire-if-idle", id]).output().unwrap();
        assert!(!retire("stale").status.success());
        assert!(command().arg("add").arg(&repo).status().unwrap().success());
        let request = |op, session| {
            let mut child = command()
                .arg("request")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let req = Request {
                op,
                id: super::remote::random(),
                target: super::remote::Target {
                    project: repo.to_string_lossy().into_owned(),
                    checkout: repo.to_string_lossy().into_owned(),
                    generation: generation.into(),
                    session,
                    ..Default::default()
                },
            };
            child
                .stdin
                .take()
                .unwrap()
                .write_all(&serde_json::to_vec(&req).unwrap())
                .unwrap();
            let out = child.wait_with_output().unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stdout)
            );
            serde_json::from_slice::<Response>(&out.stdout).unwrap()
        };
        let Response::Started(_, id, _) = request(Op::Launch("Terminal".into()), 0) else {
            panic!()
        };
        for mode in ["update-if-idle", "update-confirmed"] {
            assert!(!command()
                .args([mode, "stale"])
                .output()
                .unwrap()
                .status
                .success());
        }
        assert_eq!(
            command()
                .args(["update-if-idle", generation])
                .output()
                .unwrap()
                .stdout
                .trim_ascii(),
            b"deferred"
        );
        assert_eq!(retire(generation).stdout.trim_ascii(), b"deferred");
        // Outlast both the idle grace period and the previous CLI controller lease.
        std::thread::sleep(Duration::from_secs(6));
        assert!(host.0.try_wait().unwrap().is_none());
        request(Op::FinishSession, id);
        for _ in 0..100 {
            if let Some(exit) = host.0.try_wait().unwrap() {
                assert!(exit.success());
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("idle server did not retire");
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
        // A standalone server must reject even a fresh desktop confirmation.
        for mode in ["update-if-idle", "update-confirmed"] {
            assert!(!command()
                .args([mode, status["generation"].as_str().unwrap()])
                .output()
                .unwrap()
                .status
                .success());
        }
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
        // Project registration is scoped to this paired device's workspace.
        let repo = root.path().join("shared");
        assert!(Command::new("git")
            .args(["init", "-q"])
            .arg(&repo)
            .status()
            .unwrap()
            .success());
        let path = repo.canonicalize().unwrap().to_str().unwrap().to_owned();
        let register = |workspace: String| Request {
            target: super::remote::Target {
                generation: again.generation.clone(),
                ..Default::default()
            },
            op: Op::RegisterProject {
                workspace,
                path: path.clone(),
                name: "Shared".into(),
            },
            id: super::remote::random(),
        };
        assert!(!again.project_registration);
        assert!(matches!(
            second.call(&register(again.workspace_identity.clone())),
            Ok(Response::Error(_))
        ));
        drop(second);
        admin(&["change", &peer.public, "full"]);
        let mut second = connect("").unwrap();
        let Response::State(full) = second.call(&inspect).unwrap() else {
            panic!()
        };
        assert!(full.project_registration && full.scoped_start);
        assert!(matches!(
            second.call(&register("other".into())),
            Ok(Response::Error(_))
        ));
        assert!(
            matches!(second.call(&register(full.workspace_identity.clone())),Ok(Response::Done(root)) if root==path)
        );
        assert!(matches!(
            second.call(&register(full.workspace_identity.clone())),
            Ok(Response::Error(_))
        ));
        let Response::State(after) = second.call(&inspect).unwrap() else {
            panic!()
        };
        assert_eq!(after.projects, vec![path.clone()]);
        assert!(after.checkouts[&path].iter().any(|(p, _)| p == &path));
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
