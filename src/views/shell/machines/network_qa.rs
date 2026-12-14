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
    let title = format!("Grove network QA {role}");
    gpui_platform::application()
        .with_assets(crate::assets::Assets)
        .run(move |cx| {
            gpui_component::init(cx);
            cx.set_global(SettingsState::new(grove_core::storage::Store::default()));
            cx.set_global(ZoomState::new(1.0));
            cx.set_global(crate::zoom::CurrentPtyDims::default());
            cx.set_global(ThemeState::new(
                false,
                DEFAULT_DARK_THEME.into(),
                DEFAULT_LIGHT_THEME.into(),
            ));
            if nearby {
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
                            gpui::size(gpui::px(if nearby { 490. } else { 840. }), gpui::px(740.)),
                        ))),
                        ..Default::default()
                    },
                    |w, cx| {
                        w.set_window_title(&title);
                        let runtime = cx.new(Runtime::new);
                        let service = cx.new(|cx| Service::new(Host::load().unwrap(), runtime, cx));
                        let panel = cx.new(|cx| Machines::new(service, true, w, cx));
                        retained = Some(panel.clone());
                        cx.new(|cx| gpui_component::Root::new(panel, w, cx))
                    },
                )
                .unwrap();
            let panel = retained.unwrap();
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
                            cx.notify()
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
                            if nearby {
                                p.action(Ui::Share(true), w, cx).unwrap();
                                std::fs::write(out.join("link"), "nearby").unwrap();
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
                        })
                    })
                    .unwrap();
                } else {
                    cx.background_executor().timer(Duration::from_secs(2)).await;
                    let link = std::fs::read_to_string(out.join("link")).unwrap();
                    cx.update_window(win.into(), |_, w, cx| {
                        panel.update(cx, |p, cx| {
                            if nearby {
                                let (key, _, addr) =
                                    p.found.first().expect("missing nearby host").clone();
                                p.action(Ui::Nearby(key, addr), w, cx).unwrap();
                                return;
                            }
                            p.invitation.update(cx, |i, cx| i.set_value(link, w, cx));
                            p.action(Ui::Pair, w, cx).unwrap();
                            cx.notify();
                        })
                    })
                    .unwrap();
                }
                for _ in 0..200 {
                    cx.background_executor()
                        .timer(Duration::from_millis(100))
                        .await;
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
                                    (number, std::fs::read_to_string(out.join("number")))
                                {
                                    assert_eq!(number, other);
                                    p.action(Ui::Allow(number, Some(Access::View)), w, cx)
                                        .unwrap();
                                }
                            })
                        })
                        .unwrap();
                    }
                    if role == "client" {
                        let done = cx.update(|cx| {
                            let p = panel.read(cx);
                            if !p.online || p.state.generation.is_empty() {
                                return false;
                            }
                            assert_eq!(p.route.starts_with("relay:"), relay::configured());
                            assert_eq!(p.access, Access::View);
                            assert!(!p.state.workspace.is_empty());
                            true
                        });
                        if done {
                            std::fs::write(out.join("done"), "ok").unwrap();
                            break;
                        }
                    } else if out.join("done").exists() {
                        break;
                    }
                }
                assert!(out.join("done").exists(), "no live workspace state");
                if role == "host" && !nearby {
                    let link = std::fs::read_to_string(out.join("link")).unwrap();
                    let (_, _, code) = invitation::parse(&link).unwrap();
                    cx.update(|cx| {
                        panel.read(cx).service.clone().update(cx, |s, _| {
                            assert!(s.host.invitation.is_none());
                            assert!(s.host.join("replay", &code).is_none());
                        })
                    });
                }
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
}
