//! Driven by scripts/test-headless-network.sh inside disposable network namespaces.
use crate::remote::{invitation, random, Client, Identity, Op, Request, Response, Target};
use anyhow::{ensure, Context, Result};
use std::{env, path::PathBuf, process::Command, thread, time::Duration};

fn fixture() -> Result<PathBuf> {
    let root = PathBuf::from(env::var("GROVE_NETWORK_FIXTURE")?);
    ensure!(root.join("private") == PathBuf::from(env::var("GROVE_CONFIG_DIR")?));
    ensure!(root.join("home") == PathBuf::from(env::var("HOME")?));
    ensure!(fs_err::read_link("/proc/self/ns/net")? != PathBuf::from(env::var("GROVE_OUTER_NET")?));
    Ok(root)
}

fn admin(args: &[&str]) -> Result<String> {
    let out = Command::new(env::var("GROVE_QA_EXECUTABLE")?)
        .arg("server")
        .args(args)
        .output()?;
    ensure!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(String::from_utf8(out.stdout)?.trim().to_owned())
}

// Only this test binary can trust the temporary relay CA. The shipping
// executable never accepts endpoint overrides or extra trust roots.
#[test]
#[ignore = "requires an isolated private relay"]
fn relay_host() -> Result<()> {
    fixture()?;
    ensure!(env::var("GROVE_TEST_RELAY_ENDPOINT")? == "10.52.1.1:8443");
    crate::remote::service::run(vec!["serve".into(), "--share".into()])
}

#[test]
#[ignore = "requires isolated Linux host and client networks"]
fn network_control() -> Result<()> {
    let root = fixture()?;
    let path = root.join("project");
    let project = path.to_str().context("non-UTF8 fixture")?.to_owned();
    let (key, routes, code) = invitation::parse(&admin(&["invite", "full"])?)?;
    let direct = routes
        .iter()
        .find(|s| s.starts_with("10.52.1.1:"))
        .context("no direct address")?;
    let (start, reconnect) = if env::var_os("GROVE_TEST_RELAY_ENDPOINT").is_some() {
        let relay = routes
            .iter()
            .find(|r| r.starts_with("relay:"))
            .context("no relay route")?;
        (relay.as_str(), relay.as_str())
    } else {
        (direct.as_str(), "ssh:grove-local-qa")
    };
    let peer = Identity::generate()?;
    // An outbound relay registration can take a moment after the last
    // controller consumes the waiting connection.
    let connect = |route: &str, secret: &str| {
        for _ in 0..40 {
            match Client::connect(route, &peer, &key, secret) {
                Err(e) if route.starts_with("relay:") && e.to_string().contains("offline") => {
                    thread::sleep(Duration::from_millis(100));
                }
                other => return other,
            }
        }
        anyhow::bail!("No relay registration")
    };
    let mut first = connect(start, &code)?;
    let mut inspect = Request {
        op: Op::Inspect,
        id: String::new(),
        target: Target::default(),
    };
    let Response::State(state) = first.call(&inspect)? else {
        anyhow::bail!("missing host state")
    };
    ensure!(state.projects == [project.clone()] && state.sessions.is_empty());
    let target = &mut inspect.target;
    target.project.clone_from(&project);
    target.checkout = project;
    target.generation.clone_from(&state.generation);
    let Response::Started(_, sid, _) = first.call(&Request {
        op: Op::Launch("Terminal".into()),
        target: target.clone(),
        id: random(),
    })?
    else {
        anyhow::bail!("launch rejected")
    };
    target.session = sid;
    let input = Request {
        op: Op::Input(b"sleep 1; echo kept > marker\r".to_vec()),
        target: target.clone(),
        id: random(),
    };
    ensure!(matches!(first.call(&input)?, Response::Done(_)));
    drop(first);
    let mut second = connect(reconnect, "")?;
    let Response::State(again) = second.call(&inspect)? else {
        anyhow::bail!("reattach failed")
    };
    ensure!(again.generation == state.generation && again.selected == sid && again.terminal);
    for _ in 0..80 {
        if path.join("marker").exists() {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    ensure!(fs_err::read_to_string(path.join("marker"))?.trim() == "kept");
    admin(&["revoke", &peer.public])?;
    ensure!(!matches!(second.call(&inspect), Ok(Response::State(_))));
    ensure!(Client::connect(direct, &peer, &key, "").is_err());
    Ok(())
}
