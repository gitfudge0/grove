//! Linux-only isolated two-process QA. Never use an existing app configuration.
use super::*;
use crate::{
    settings::SettingsState,
    theme::{ThemeState, DEFAULT_DARK_THEME, DEFAULT_LIGHT_THEME},
    zoom::ZoomState,
};
use std::{path::PathBuf, time::Duration};

#[test]
#[ignore = "requires two disposable network namespaces, isolated configs and X11"]
fn computers_network_qa() {
    let out = PathBuf::from(std::env::var_os("GROVE_NETWORK_QA").unwrap());
    let role = std::env::var("GROVE_NETWORK_ROLE").unwrap();
    let dir = PathBuf::from(std::env::var_os("GROVE_CONFIG_DIR").unwrap());
    assert!(matches!(role.as_str(), "host" | "client"));
    assert_eq!(dir, out.join(&role));
    assert!(!dir.exists());
    assert_eq!(
        std::env::var_os("GROVE_TEST_CONFIG_DIR").unwrap(),
        dir.as_os_str()
    );
    let nearby = std::env::var_os("GROVE_NETWORK_NEARBY").is_some();
    let mode = std::env::var("GROVE_NETWORK_MODE").unwrap_or_default();
    let code = mode.starts_with("code");
    let work = matches!(mode.as_str(), "code-work" | "code-providers");
    let narrow = nearby || mode == "code-udp";
    let failure = matches!(
        mode.as_str(),
        "code-blocked" | "code-wrong" | "code-decline" | "code-cancel" | "code-offline"
    );
    let capture = std::env::var_os("GROVE_NETWORK_CAPTURE").is_some();
    let title = format!("Grove network QA {role}");
    gpui_platform::application()
        .with_assets(crate::assets::Assets)
        .run(move |cx| {
            gpui_component::init(cx);
            let mut store = grove_core::storage::Store::default();
            if work && role == "host" {
                assert_eq!(
                    PathBuf::from(std::env::var_os("HOME").unwrap()),
                    out.join("home")
                );
                store.tmux_enabled = Some(false);
                store.native_agents_enabled = true;
                store.projects.push(
                    serde_json::from_value(
                        serde_json::json!({"name":"Demo","path":out.join("project")}),
                    )
                    .unwrap(),
                );
            }
            cx.set_global(SettingsState::new(store));
            cx.set_global(ZoomState::new(1.0));
            cx.set_global(crate::zoom::CurrentPtyDims::default());
            cx.set_global(ThemeState::new(
                false,
                DEFAULT_DARK_THEME.into(),
                DEFAULT_LIGHT_THEME.into(),
            ));
            if narrow {
                grove_core::theme::set_by_name("grove-light");
            }
            c::sync_component_theme(cx);
            crate::fonts::register(cx).unwrap();
            cx.set_reduce_motion(true);
            let mut retained = None;
            let win = cx
                .open_window(
                    gpui::WindowOptions {
                        app_id: Some(format!("dev.grove.network-qa-{role}")),
                        kind: gpui::WindowKind::PopUp,
                        window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(
                            gpui::point(gpui::px(20.), gpui::px(20.)),
                            gpui::size(
                                gpui::px(if code {
                                    if narrow {
                                        360.
                                    } else {
                                        660.
                                    }
                                } else if narrow {
                                    490.
                                } else {
                                    840.
                                }),
                                gpui::px(740.),
                            ),
                        ))),
                        ..Default::default()
                    },
                    |w, cx| {
                        w.set_window_title(&title);
                        let runtime = cx.new(Runtime::new);
                        let service =
                            cx.new(|cx| Service::new(Host::load().unwrap(), runtime.clone(), cx));
                        let panel = cx.new(|cx| Machines::new(service, true, w, cx));
                        retained = Some((panel.clone(), runtime));
                        cx.new(|cx| gpui_component::Root::new(panel, w, cx))
                    },
                )
                .unwrap();
            let (panel, runtime) = retained.unwrap();
            cx.spawn(async move |cx| {
                for page in [
                    Page::Hub,
                    if role == "host" {
                        Page::Share
                    } else {
                        Page::Connect
                    },
                ] {
                    cx.update_window(win.into(), |_, w, cx| {
                        panel.update(cx, |p, cx| {
                            p.action(Ui::Page(page), w, cx).unwrap();
                            if page == Page::Connect && !code {
                                p.action(Ui::Alternatives, w, cx).unwrap();
                            }
                            cx.notify();
                        });
                        w.refresh();
                    })
                    .unwrap();
                    cx.background_executor()
                        .timer(Duration::from_millis(600))
                        .await;
                    if std::env::var_os("GROVE_NETWORK_CAPTURE").is_some() {
                        let name = if page == Page::Hub { "hub" } else { "detail" };
                        assert!(std::process::Command::new("import")
                            .arg("-window")
                            .arg(&title)
                            .arg(out.join(format!("{role}-{name}.png")))
                            .status()
                            .unwrap()
                            .success());
                    }
                }
                if role == "host" {
                    cx.update_window(win.into(), |_, w, cx| {
                        panel.update(cx, |p, cx| {
                            if code {
                                p.action(Ui::ShowCode, w, cx).unwrap();
                                assert_eq!(p.invite_access, Access::Development);
                                let digits = p.service.read(cx).code.as_ref().unwrap().display();
                                grove_core::storage::write_atomic_private(
                                    &out.join("link"),
                                    digits.as_bytes(),
                                )
                                .unwrap();
                                cx.notify();
                            } else if nearby {
                                p.action(Ui::Share(true), w, cx).unwrap();
                                fs_err::write(out.join("link"), "nearby").unwrap();
                            } else {
                                p.invite_access = Access::Development;
                                let old = p.invitation_link(false, cx).unwrap();
                                p.invite_access = Access::View;
                                assert!(p.invitation_link(true, cx).is_err());
                                let link = p.invitation_link(false, cx).unwrap();
                                assert_ne!(old, link);
                                grove_core::storage::write_atomic_private(
                                    &out.join("link"),
                                    link.as_bytes(),
                                )
                                .unwrap();
                            }
                        });
                    })
                    .unwrap();
                } else {
                    cx.background_executor().timer(Duration::from_secs(2)).await;
                    if nearby {
                        cx.update_window(win.into(), |_, w, cx| {
                            panel.update(cx, |p, cx| {
                                assert_eq!(p.found.len(), 1);
                                p.action(Ui::Scan, w, cx).unwrap();
                                assert_eq!(p.found.len(), 1, "refresh cleared the live row");
                                cx.notify();
                            });
                        })
                        .unwrap();
                        cx.background_executor()
                            .timer(Duration::from_millis(350))
                            .await;
                        if capture {
                            assert!(std::process::Command::new("import")
                                .arg("-window")
                                .arg(&title)
                                .arg(out.join("client-refreshed.png"))
                                .status()
                                .unwrap()
                                .success());
                        }
                    }
                    let link = fs_err::read_to_string(out.join("link")).unwrap();
                    cx.update_window(win.into(), |_, w, cx| {
                        if mode == "code" {
                            for digit in link.chars().filter(char::is_ascii_digit) {
                                assert!(w.dispatch_keystroke(
                                    gpui::Keystroke::parse(
                                        ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"]
                                            [digit as usize - 48]
                                    )
                                    .unwrap(),
                                    cx
                                ));
                            }
                            return;
                        }
                        panel.update(cx, |p, cx| {
                            if code {
                                let mut digits = link;
                                if mode == "code-wrong" {
                                    let last = digits.pop().unwrap();
                                    digits.push(if last == '0' { '1' } else { '0' });
                                }
                                p.code_input.update(cx, |i, cx| i.set_value(digits, w, cx));
                                cx.notify();
                                return;
                            }
                            if nearby {
                                let host = p.found.first().expect("missing nearby host");
                                p.action(
                                    Ui::Nearby(host.key.clone(), host.primary().to_owned()),
                                    w,
                                    cx,
                                )
                                .unwrap();
                                return;
                            }
                            p.invitation.update(cx, |i, cx| i.set_value(link, w, cx));
                            p.action(Ui::Pair, w, cx).unwrap();
                            cx.notify();
                        });
                    })
                    .unwrap();
                }
                let snapshot = |name: &str| {
                    if capture {
                        assert!(std::process::Command::new("import")
                            .arg("-window")
                            .arg(&title)
                            .arg(out.join(format!("{role}-{name}.png")))
                            .status()
                            .unwrap()
                            .success());
                    }
                };
                if code {
                    cx.background_executor()
                        .timer(Duration::from_millis(400))
                        .await;
                    snapshot("code");
                    if role == "client" {
                        cx.update_window(win.into(), |_, w, cx| {
                            if mode == "code" {
                                assert!(w.dispatch_keystroke(
                                    gpui::Keystroke::parse("enter").unwrap(),
                                    cx
                                ));
                                return;
                            }
                            panel.update(cx, |p, cx| {
                                p.action(Ui::FindCode, w, cx).unwrap();
                                cx.notify();
                            });
                        })
                        .unwrap();
                    }
                }
                let mut original = None;
                let mut dropped = None;
                let mut restored = None;
                for _ in 0..if work { 500 } else { 300 } {
                    cx.background_executor()
                        .timer(Duration::from_millis(100))
                        .await;
                    if mode == "code-cancel" && role == "client" && out.join("waiting").exists() {
                        cx.update_window(win.into(), |_, w, cx| {
                            panel.update(cx, |p, cx| {
                                p.action(Ui::Page(Page::Connect), w, cx).unwrap();
                            });
                        })
                        .unwrap();
                        cx.background_executor().timer(Duration::from_secs(1)).await;
                        fs_err::write(out.join("done"), "ok").unwrap();
                        break;
                    }
                    if mode == "code-providers" && role == "host" {
                        for access in [Access::Development, Access::Agents, Access::View] {
                            let marker = out.join(format!("grant-{access:?}"));
                            let ack = marker.with_extension("ready");
                            if marker.exists() && !ack.exists() {
                                cx.update(|cx| {
                                    if access == Access::Development {
                                        add_artifact_fixtures(&runtime, cx);
                                    }
                                    panel.read(cx).service.clone().update(cx, |service, _| {
                                        let grants = &mut service.host.book.grants;
                                        assert_eq!(grants.len(), 1);
                                        grants.values_mut().next().unwrap().access = access;
                                    });
                                });
                                fs_err::write(ack, "ok").unwrap();
                            }
                        }
                    }
                    if code && role == "host" {
                        let request = cx.update(|cx| {
                            panel
                                .read(cx)
                                .service
                                .read(cx)
                                .pending_request()
                                .map(|r| r.number.clone())
                        });
                        if let Some(number) = request {
                            if mode == "code-cancel" {
                                fs_err::write(out.join("waiting"), "ok").unwrap();
                                assert!(
                                    !out.join("done").exists(),
                                    "cancel did not withdraw request"
                                );
                                continue;
                            }
                            assert!(!failure || mode == "code-decline");
                            cx.background_executor()
                                .timer(Duration::from_millis(300))
                                .await;
                            snapshot("approval");
                            cx.update_window(win.into(), |_, w, cx| {
                                panel.update(cx, |p, cx| {
                                    assert!(p.service.read(cx).host.book.grants.is_empty());
                                    let access =
                                        (mode != "code-decline").then_some(p.invite_access);
                                    p.action(Ui::Allow(number.clone(), access), w, cx).unwrap();
                                    assert!(p.service.read(cx).code.is_none());
                                    assert!(p.action(Ui::Allow(number, access), w, cx).is_err());
                                    cx.notify();
                                });
                            })
                            .unwrap();
                        }
                    }
                    if nearby {
                        cx.update_window(win.into(), |_, w, cx| {
                            panel.update(cx, |p, cx| {
                                if let Some(number) = &p.number {
                                    grove_core::storage::write_atomic_private(
                                        &out.join("number"),
                                        number.as_bytes(),
                                    )
                                    .unwrap();
                                }
                                let number = p
                                    .service
                                    .read(cx)
                                    .request
                                    .as_ref()
                                    .map(|r| r.number.clone());
                                if let (Some(number), Ok(other)) =
                                    (number, fs_err::read_to_string(out.join("number")))
                                {
                                    assert_eq!(number, other);
                                    p.action(Ui::Allow(number, Some(Access::View)), w, cx)
                                        .unwrap();
                                }
                            });
                        })
                        .unwrap();
                    }
                    if role == "client" {
                        let done = cx.update(|cx| {
                            let p = panel.read(cx);
                            if let Some(error) = &p.code_error {
                                assert!(failure, "unexpected pairing error: {error}");
                                assert!(!p.online && p.key.is_empty());
                                assert!(error.contains(if mode == "code-decline" {
                                    "declined"
                                } else if mode == "code-offline" {
                                    "relay"
                                } else {
                                    "No match"
                                }));
                                return true;
                            }
                            if !p.online || p.state.generation.is_empty() {
                                return false;
                            }
                            assert!(!failure);
                            if mode == "code-ip6" {
                                let addr = p.route.parse::<std::net::SocketAddrV6>().unwrap();
                                assert!(addr.ip().is_unicast_link_local() && addr.scope_id() != 0);
                            }
                            assert_eq!(
                                p.route.starts_with("relay:"),
                                relay::configured() && mode != "code-direct"
                            );
                            assert_eq!(
                                p.access,
                                if code {
                                    Access::Development
                                } else {
                                    Access::View
                                }
                            );
                            assert_ne!(p.state.workspace, "");
                            true
                        });
                        if mode.ends_with("-recovery") {
                            let (key, generation, connection, label) = cx.update(|cx| {
                                let p = panel.read(cx);
                                (
                                    p.key.clone(),
                                    p.state.generation.clone(),
                                    p.connection,
                                    p.connection_label(),
                                )
                            });
                            if original.is_none() && done {
                                original = Some((key.clone(), generation.clone(), connection));
                                fs_err::write(out.join("ready"), "ok").unwrap();
                            }
                            if out.join("dropped").exists() {
                                let since = dropped.get_or_insert_with(Instant::now);
                                if label == "Reconnecting" && !out.join("offline").exists() {
                                    eprintln!("Loss detected in {:?}", since.elapsed());
                                    snapshot("reconnecting");
                                    fs_err::write(out.join("offline"), "ok").unwrap();
                                }
                            }
                            if !out.join("restored").exists() {
                                continue;
                            }
                            let since = restored.get_or_insert_with(Instant::now);
                            if done {
                                let (old_key, old_generation, old_connection) =
                                    original.as_ref().unwrap();
                                assert_eq!(&key, old_key);
                                assert_eq!(&generation, old_generation);
                                assert!(connection > *old_connection);
                                assert!(out.join("offline").exists());
                                eprintln!("Fresh state after restoration in {:?}", since.elapsed());
                                snapshot("recovered");
                            }
                        }
                        if done {
                            if work {
                                let (id, pin, route) = cx.update(|cx| {
                                    let p = panel.read(cx);
                                    (
                                        p.service.read(cx).host.identity.clone(),
                                        p.key.clone(),
                                        p.route.clone(),
                                    )
                                });
                                let dir = out.clone();
                                let agents = mode == "code-providers";
                                cx.background_executor()
                                    .spawn(async move { exercise(id, pin, route, dir, agents) })
                                    .await;
                            }
                            fs_err::write(out.join("done"), "ok").unwrap();
                            break;
                        }
                    } else if work && out.join("revoke").exists() && !out.join("revoked").exists() {
                        cx.update_window(win.into(), |_, w, cx| {
                            panel.update(cx, |p, cx| {
                                let key = p
                                    .service
                                    .read(cx)
                                    .host
                                    .book
                                    .grants
                                    .keys()
                                    .next()
                                    .unwrap()
                                    .clone();
                                p.action(Ui::Revoke(key), w, cx).unwrap();
                            });
                        })
                        .unwrap();
                        fs_err::write(out.join("revoked"), "ok").unwrap();
                    } else if out.join("done").exists() {
                        break;
                    }
                }
                assert!(out.join("done").exists(), "no live workspace state");
                if role == "host" && failure {
                    cx.update(|cx| {
                        assert!(panel.read(cx).service.read(cx).host.book.grants.is_empty());
                    });
                }
                if role == "host" && !nearby && !code {
                    let link = fs_err::read_to_string(out.join("link")).unwrap();
                    let (_, _, code) = invitation::parse(&link).unwrap();
                    cx.update(|cx| {
                        panel.read(cx).service.clone().update(cx, |s, _| {
                            assert!(s.host.invitation.is_none());
                            assert!(s.host.join("replay", &code).is_none());
                        });
                    });
                }
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
}

// Use a second authenticated connection, without the original one-time code.
fn exercise(id: Identity, pin: String, route: String, out: PathBuf, agents: bool) {
    // Pair normally, then exercise the same pinned host through the isolated SSH alias.
    let route = if std::env::var_os("GROVE_TEST_SSH_CONFIG").is_some() {
        "ssh:grove-local-qa"
    } else {
        &route
    };
    let client = Client::connect(route, &id, &pin, "").unwrap();
    assert_eq!(client.grant.access, Access::Development);
    let mut client = Some(client);
    let reconnect = std::cell::Cell::new(false);
    let mut call = |target: &Target, op| {
        if reconnect.replace(false) {
            drop(client.take());
            client = Some(Client::connect(route, &id, &pin, "").unwrap());
            assert_eq!(client.as_ref().unwrap().grant.access, Access::Development);
        }
        let client = client.as_mut().unwrap();
        let allow_error = matches!(
            &op,
            Op::Catalog { .. } | Op::Artifacts(_) | Op::FinishSession
        );
        let op = if matches!(op, Op::Start { .. } | Op::Continue(..) | Op::Prompt(_)) {
            let name = if matches!(op, Op::Start { .. }) {
                "launch.txt"
            } else {
                "follow-up.txt"
            };
            let path = out.join("client").join(name);
            fs_err::write(&path, name).unwrap();
            Op::Outgoing(
                Box::new(op),
                std::sync::Arc::new(attachments::Selection {
                    files: vec![path],
                    images: vec![],
                }),
            )
        } else {
            op
        };
        match client
            .call(&Request {
                target: target.clone(),
                op,
                id: random(),
            })
            .unwrap()
        {
            response @ (Response::Error(_) | Response::Denied) if allow_error => response,
            Response::Error(reason) => panic!("remote request failed: {reason}"),
            Response::Denied => panic!("request unexpectedly denied"),
            response => response,
        }
    };
    let Response::State(state) = call(&Target::default(), Op::Inspect) else {
        panic!("missing state")
    };
    let path = out.join("project").to_string_lossy().into_owned();
    assert_eq!(state.projects, std::slice::from_ref(&path));
    let mut target = Target {
        generation: state.generation,
        checkout: path.clone(),
        project: path,
        ..Default::default()
    };
    if agents {
        assert!(state.artifact_support);
        let mut sessions = vec![];
        for name in ["Codex", "Claude"] {
            target.session = 0;
            assert!(state.detailed_catalogs);
            let provider = if name == "Claude" {
                grove_core::provider::Provider::Claude
            } else {
                grove_core::provider::Provider::Codex
            };
            let model = match call(
                &target,
                Op::Catalog {
                    agent: name.into(),
                    checkout: target.checkout.clone(),
                    project: target.project.clone(),
                    detailed: true,
                    refresh: false,
                },
            ) {
                Response::Catalog(catalog) => {
                    assert_eq!(catalog.provider, provider);
                    let mut projection = grove_core::provider::Snapshot::new(
                        grove_core::provider::SavedSession::empty(
                            random(),
                            provider,
                            "qa".into(),
                            target.checkout.clone(),
                        ),
                    );
                    catalog.apply(&mut projection);
                    let preferred = projection
                        .speed_model()
                        .or_else(|| catalog.models.iter().find(|m| m["isDefault"] == true))
                        .or_else(|| catalog.models.first())
                        .and_then(|m| m["model"].as_str())
                        .map(str::to_owned);
                    eprintln!(
                        "{name}: host advertised {} models, requesting {preferred:?}",
                        catalog.models.len()
                    );
                    preferred
                }
                Response::Error(reason) => {
                    eprintln!(
                        "{name}: host discovery unavailable ({reason}), testing host default only"
                    );
                    None
                }
                _ => panic!("unexpected model catalog reply"),
            };
            let prompt = "Reply with just OK. Do not use tools.";
            let Response::Started(_, session, _) = call(
                &target,
                Op::Start {
                    roots: Vec::new(),
                    settings: ModelSettings::default(),
                    agent: name.into(),
                    prompt: prompt.into(),
                    model: model.clone(),
                },
            ) else {
                panic!("missing provider session")
            };
            target.session = session;
            let mut observed = false;
            for _ in 0..40 {
                std::thread::sleep(Duration::from_millis(200));
                let Response::State(s) = call(&target, Op::Inspect) else {
                    panic!("missing snapshot")
                };
                if s.first_prompt.is_some() && s.prompt_receipts.values().any(|v| *v) {
                    let conversation = s
                        .conversation
                        .as_ref()
                        .expect("missing native conversation");
                    assert_eq!(conversation.provider, provider);
                    let first = conversation
                        .items
                        .iter()
                        .find(|v| v["type"] == "userMessage")
                        .expect("missing projected message");
                    let text = grove_core::provider::item_text(first);
                    let file = text
                        .strip_prefix(&format!("{prompt}\n@"))
                        .expect("missing attached file");
                    assert!(std::path::Path::new(file).starts_with(out.join("host")));
                    assert_eq!(fs_err::read_to_string(file).unwrap(), "launch.txt");
                    assert_eq!(s.first_prompt, Some(prompt_digest(&text)));
                    if let Some(model) = model.as_deref() {
                        let catalog = conversation
                            .catalog
                            .as_ref()
                            .expect("missing active catalog");
                        assert!(catalog
                            .models
                            .iter()
                            .any(|v| v["model"].as_str() == Some(model)));
                    }
                    eprintln!("{name}: first prompt visible in paired session and matched native conversation");
                    target.turn.clone_from(&s.turn);
                    let follow = if conversation.status.busy() {
                        Op::Continue("Follow up".into(), false)
                    } else {
                        Op::Prompt("Follow up".into())
                    };
                    call(&target, follow);
                    for _ in 0..30 {
                        std::thread::sleep(Duration::from_millis(100));
                        let Response::State(next) = call(&target, Op::Inspect) else {
                            panic!("missing follow-up state")
                        };
                        if next.prompt_receipts.values().filter(|v| **v).count() >= 2 {
                            observed = true;
                            eprintln!("{name}: host confirmed launch and follow-up attachments");
                            break;
                        }
                    }
                    break;
                }
            }
            assert!(
                observed,
                "unconfirmed attachment submission in {name} session"
            );
            target.turn = None;
            sessions.push(target.clone());
        }
        // Cut the controller stream while both real host sessions still exist.
        reconnect.set(true);
        for session in &sessions {
            let Response::State(state) = call(session, Op::Inspect) else {
                panic!("missing restored session");
            };
            assert_eq!(state.generation, session.generation);
            assert_eq!(state.selected, session.session);
            assert!(state.prompt_receipts.values().filter(|v| **v).count() >= 2);
            eprintln!(
                "{:?}: restored selected session and both prompt receipts after reconnect",
                state.session_cards[&session.session].agent
            );
        }
        // A replacement connection must respect the old control lease.
        std::thread::sleep(Duration::from_secs(5));
        exercise_artifacts(&out, &sessions, &mut call);
        for (index, closing) in sessions.iter().enumerate() {
            let Response::State(before) = call(closing, Op::Inspect) else {
                panic!("missing inventory")
            };
            assert!(before.finishable_sessions.contains(&closing.session));
            let mut stale = closing.clone();
            stale.checkout.push_str("/moved");
            assert!(matches!(
                call(&stale, Op::FinishSession),
                Response::Error(_)
            ));
            assert!(matches!(
                call(closing, Op::FinishSession),
                Response::Done(_)
            ));
            let Response::State(after) = call(&Target::default(), Op::Inspect) else {
                panic!("missing inventory")
            };
            assert!(!after.sessions.iter().any(|row| row.0 == closing.session));
            eprintln!(
                "Closed {:?} on host",
                before.session_cards[&closing.session].agent
            );
            for other in &sessions[index + 1..] {
                assert!(after.sessions.iter().any(|row| row.0 == other.session));
            }
        }
    } else {
        let Response::Started(_, session, _) = call(&target, Op::Launch("Terminal".into())) else {
            panic!("missing terminal")
        };
        target.session = session;
        std::thread::sleep(Duration::from_millis(500));
        call(
            &target,
            Op::Input(b"printf paired > pairing-check.txt\r".to_vec()),
        );
        for _ in 0..30 {
            // The shell creates the file before printf writes its contents.
            if fs_err::read(out.join("project/pairing-check.txt"))
                .is_ok_and(|data| data == b"paired")
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert_eq!(
            fs_err::read(out.join("project/pairing-check.txt")).unwrap(),
            b"paired"
        );
        for id in [session, 0] {
            target.session = id;
            for query in [
                Browse::Directory(String::new()),
                Browse::File("pairing-check.txt".into()),
            ] {
                let Response::Repository(payload, revision, _) =
                    call(&target, Op::Repository(Repo::Browse(query.clone(), 0)))
                else {
                    panic!("missing remote Files response");
                };
                assert_eq!(revision, "");
                let page = serde_json::from_str::<CheckoutPage>(&payload).unwrap();
                if matches!(query, Browse::Directory(_)) {
                    assert!(page
                        .rows
                        .iter()
                        .any(|(path, kind)| path == "pairing-check.txt" && kind == "file"));
                } else {
                    assert_eq!(page.text, "paired");
                }
            }
        }
        eprintln!("Verified session and Home file reads against the paired host");
        let Response::Repository(status, _, _) = call(&target, Op::Repository(Repo::Status)) else {
            panic!("missing status")
        };
        assert!(status.contains("pairing-check.txt"));
        assert!(state.history_support);
        let mut read = |query| {
            let Response::Repository(payload, revision, _) =
                call(&target, Op::Repository(Repo::Browse(query, 0)))
            else {
                panic!("missing passive checkout response")
            };
            assert_eq!(revision, "");
            serde_json::from_str::<CheckoutPage>(&payload).unwrap().text
        };
        let history: grove_core::history::BranchHistory =
            serde_json::from_str(&read(Browse::BranchHistory(5))).unwrap();
        assert!(history.valid_snapshot(5));
        let files: Vec<grove_core::diff::FileChange> =
            serde_json::from_str(&read(Browse::WorkingFiles)).unwrap();
        assert!(files.iter().any(|f| f.path == "pairing-check.txt"));
        let patch: grove_core::diff::Patch =
            serde_json::from_str(&read(Browse::WorkingPatch("pairing-check.txt".into()))).unwrap();
        assert!(
            matches!(patch,grove_core::diff::Patch::Text{hunks,..} if hunks.iter().flat_map(|h| &h.lines).any(|l|l.text=="paired"))
        );
        eprintln!("Verified paired host branch history, changed files and working patch");
    }
    fs_err::write(out.join("revoke"), "ok").unwrap();
    for _ in 0..30 {
        if out.join("revoked").exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(out.join("revoked").exists());
    assert!(!matches!(
        client.as_mut().unwrap().call(&Request {
            target,
            op: Op::Inspect,
            id: random()
        }),
        Ok(Response::State(_))
    ));
    assert!(Client::connect(route, &id, &pin, "").is_err());
}

// The disposable network has no provider credentials or Internet route. After both
// native launches, add known publications and deliverables to the host sessions.
// This checks the real network and grant boundary, not signed-in model generation.
fn add_artifact_fixtures(runtime: &Entity<Runtime>, cx: &mut gpui::App) {
    use grove_core::visuals;
    let registry = runtime.read(cx).registry.clone();
    let sessions: Vec<_> = registry.read(cx).all().iter().map(|m| m.id).collect();
    assert_eq!(sessions.len(), 2);
    for session_id in sessions {
        // Freeze the paired session snapshot so late provider updates cannot
        // replace our test data between list and read.
        let id = session_id.raw();
        let mut saved = registry
            .read(cx)
            .codex(session_id)
            .unwrap()
            .read(cx)
            .state
            .saved
            .clone();
        // Use a separate recovery key so the old actor cannot overwrite the fixture.
        saved.key = format!("remote-qa-{id}");
        let mut series = None;
        for version in 1..=2 {
            let html = qa_html(id, version);
            let input: visuals::Input = serde_json::from_value(serde_json::json!({
                "title": format!("Report {version}"),
                "visual_id": series,
                "html": html
            }))
            .unwrap();
            let reference = visuals::publish(
                &visuals::directory().unwrap(),
                &saved.key,
                &format!("qa-{version}"),
                "fixture",
                &input,
                html,
            )
            .unwrap();
            series = Some(reference.visual_id.clone());
            saved.items.push(serde_json::json!({"id":reference.item_id,"type":"mcpToolCall","server":"grove_visuals","tool":"render_html","arguments":{"title":"fixture"},"status":"completed"}));
            saved.visuals.push(reference);
        }
        let file = format!("qa-{id}.txt");
        fs_err::write(PathBuf::from(&saved.cwd).join(&file), qa_file(id)).unwrap();
        let text = format!(
            "<grove-review-summary>\nDeliverable: [Results]({file})\n</grove-review-summary>"
        );
        saved.items.push(serde_json::json!({
            "type": "agentMessage", "id": "fixture-file", "text": text
        }));
        saved.persist_recovery().unwrap();
        saved.items.clear();
        saved.visuals.clear();
        let session = cx.new(|cx| {
            crate::entities::codex_session::CodexSession::restored_checked(
                saved,
                vec![],
                std::sync::Arc::new(|| panic!("remote browsing launched a provider")),
                cx,
            )
        });
        let handle = session.read(cx).handle.clone();
        registry.update(cx, |registry, _| {
            registry.attach_codex(session_id, session, handle);
        });
    }
}

fn qa_html(session: u64, version: u8) -> String {
    format!("<!doctype html><html><body>Session {session} revision {version}</body></html>")
}

fn qa_file(session: u64) -> String {
    format!("Session {session}\n{}", "0123456789".repeat(225_000))
}

fn exercise_artifacts(
    out: &std::path::Path,
    sessions: &[Target],
    call: &mut impl FnMut(&Target, Op) -> Response,
) {
    use crate::remote::artifacts::{Reply, Request};
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    use sha2::{Digest, Sha256};
    let mut files = HashMap::new();
    for access in [Access::Development, Access::View, Access::Agents] {
        let marker = out.join(format!("grant-{access:?}"));
        fs_err::write(&marker, "ok").unwrap();
        let ack = marker.with_extension("ready");
        for _ in 0..60 {
            if ack.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(ack.exists());
        for target in sessions {
            let session = target.session;
            if access == Access::Development {
                for attempt in 0..60 {
                    let Response::State(view) = call(target, Op::Inspect) else {
                        panic!("missing session")
                    };
                    let data = view.conversation.unwrap();
                    if data.revision != 0 {
                        assert!(attempt > 0);
                        eprintln!("{:?} restored dormant remote transcript", data.provider);
                        break;
                    }
                    assert_eq!(data.status, grove_core::provider::Status::Starting);
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
            if access == Access::View {
                let Response::State(view) = call(target, Op::Inspect) else {
                    panic!("missing inventory")
                };
                assert_eq!(view.finishable_sessions, Vec::<u64>::new());
                assert!(matches!(
                    call(target, Op::FinishSession),
                    Response::Error(_) | Response::Denied
                ));
            }
            let Response::Artifacts(Reply::List { rows, next: None }) =
                call(target, Op::Artifacts(Request::List { offset: 0 }))
            else {
                panic!("missing artifact inventory for {access:?}");
            };
            let full = access == Access::Development;
            assert_eq!(rows.len(), if full { 3 } else { 2 });
            let publications: Vec<_> = rows.iter().filter(|row| row.extension.is_none()).collect();
            assert_eq!(publications.len(), 2);
            let mut history = Vec::new();
            loop {
                let Response::History(encoded, more) = call(
                    target,
                    Op::History {
                        child_deltas: false,
                        base: 0,
                        offset: history.len(),
                    },
                ) else {
                    panic!("missing history page")
                };
                history.extend(
                    base64::engine::general_purpose::STANDARD
                        .decode(encoded)
                        .unwrap(),
                );
                if !more {
                    break;
                }
            }
            let history: serde_json::Value = serde_json::from_slice(&history).unwrap();
            for row in &publications {
                let item = history["rows"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|item| {
                        item["id"].as_str().is_some_and(|id| {
                            Some(crate::remote::artifacts::anchor(id)) == row.anchor
                        })
                    })
                    .expect("publication without transcript row");
                if access == Access::View {
                    assert_eq!(item["type"], "remotePublication");
                }
                if !full {
                    assert!(item.get("arguments").is_none());
                }
            }
            assert_eq!(publications[0].group, publications[1].group);
            let mut expected = vec![
                (publications[0], qa_html(session, 2)),
                (publications[1], qa_html(session, 1)),
            ];
            if full {
                let row = rows
                    .iter()
                    .find(|r| r.extension.as_deref() == Some("txt"))
                    .unwrap();
                files.insert(session, row.id.clone());
                expected.push((row, qa_file(session)));
            } else {
                let denied = call(
                    target,
                    Op::Artifacts(Request::Read {
                        id: files[&session].clone(),
                        offset: 0,
                    }),
                );
                assert!(matches!(denied, Response::Error(_) | Response::Denied));
            }
            for (row, source) in expected {
                let mut bytes = Vec::new();
                let hash: [u8; 32] = Sha256::digest(source.as_bytes()).into();
                while bytes.len() < source.len() {
                    let Response::Artifacts(Reply::Chunk {
                        id,
                        offset,
                        data,
                        total,
                        sha256,
                        ..
                    }) = call(
                        target,
                        Op::Artifacts(Request::Read {
                            id: row.id.clone(),
                            offset: bytes.len(),
                        }),
                    )
                    else {
                        panic!("missing chunk for {access:?} {}", row.title);
                    };
                    assert_eq!(id, row.id);
                    assert_eq!(offset, bytes.len());
                    assert_eq!(total, source.len());
                    assert_eq!(sha256, hash);
                    assert_ne!(data, "");
                    bytes.extend(URL_SAFE_NO_PAD.decode(data).unwrap());
                }
                assert!(bytes == source.as_bytes());
            }
            eprintln!("Session {session}: {access:?} verified publication revisions and linked-file access");
        }
    }
}
