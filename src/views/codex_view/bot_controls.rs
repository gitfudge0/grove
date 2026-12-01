//! Compact controls for jobs attached to a retained conversation.
use super::*;
use grove_core::bots::Trigger;

fn glyph(name: &str) -> gpui_component::Icon {
    gpui_component::Icon::default()
        .path(format!("icons/{name}.svg"))
        .size(rpx(ICON_SM))
}

impl CodexView {
    pub(super) fn bot_controls(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let session = self.session.read(cx);
        if self.dashboard_tray.is_some() {
            let creating = self.creating_bot;
            let label = if creating {
                "Cancel bot setup"
            } else {
                "New bot"
            };
            return Some(
                div()
                    .flex()
                    .items_center()
                    .gap(rpx(SPACE_MD))
                    .when(creating, |row| {
                        row.child("Describe the job and when it should run.")
                    })
                    .child(
                        div()
                            .flex()
                            .debug_selector(|| "new-bot-button".into())
                            .child(
                                transcript_action("new-bot", label, false, window, cx)
                                    .icon(glyph(if creating { "close" } else { "plus" }))
                                    .on_click(cx.listener(|view, _, window, cx| {
                                        view.creating_bot = !view.creating_bot;
                                        let placeholder = if view.creating_bot {
                                            "Describe the job…"
                                        } else {
                                            composer_placeholder(
                                                view.session.read(cx).state.saved.provider,
                                            )
                                        };
                                        view.input.update(cx, |input, cx| {
                                            input.set_placeholder(placeholder, window, cx)
                                        });
                                        view.input.focus_handle(cx).focus(window, cx);
                                        cx.notify();
                                    })),
                            ),
                    )
                    .into_any_element(),
            );
        }
        let job = session.bot.as_ref()?;
        let sources = job
            .watches
            .iter()
            .map(|w| match &w.trigger {
                Trigger::GitHead { .. } => "Checkout revision changes".to_owned(),
                Trigger::Interval { seconds, .. } => format!("Every {seconds} seconds"),
                Trigger::FileExists { relative_path, .. } => {
                    format!("When {relative_path} appears")
                }
            })
            .collect::<Vec<_>>()
            .join(" · ");
        let row = div()
            .flex()
            .items_center()
            .gap(rpx(SPACE_MD))
            .child(format!("{} · {}", job.name, session.bot_status))
            .child(
                transcript_action("bot-about", "About", false, window, cx)
                    .icon(glyph("list"))
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.bot_about = !view.bot_about;
                        cx.notify();
                    })),
            );
        Some(
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(rpx(SPACE_SM))
                .text_size(rpx(TEXT_SMALL))
                .text_color(c::FG_DIM())
                .child(row)
                .when(
                    session.bot_status == "Needs attention" && !job.paused && !job.finished,
                    |panel| {
                        if session.state.status == codex::Status::Disconnected {
                            panel.child(
                                transcript_action(
                                    "bot-reconnect",
                                    "Reconnect provider",
                                    true,
                                    window,
                                    cx,
                                )
                                .icon(glyph("refresh"))
                                .on_click(cx.listener(
                                    |view, _, _, cx| {
                                        view.session
                                            .update(cx, |s, cx| s.send(Action::Reconnect, cx))
                                    },
                                )),
                            )
                        } else if !matches!(
                            session.state.resolved_access.as_deref(),
                            Some("plan" | "read-only")
                        ) {
                            let (label, access) =
                                if session.state.saved.provider == codex::Provider::Claude {
                                    ("Use Plan mode", "plan")
                                } else {
                                    ("Use read-only access", "read-only")
                                };
                            panel.child(
                                transcript_action("bot-access", label, true, window, cx)
                                    .icon(glyph("list"))
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.session.update(cx, |s, cx| {
                                            s.send(
                                                Action::Configure {
                                                    model: None,
                                                    effort: None,
                                                    access: Some(access.into()),
                                                },
                                                cx,
                                            )
                                        })
                                    })),
                            )
                        } else {
                            panel
                        }
                    },
                )
                .when(self.bot_about, |panel| {
                    panel
                        .child(job.instructions.clone())
                        .child(sources)
                        .when_some(job.stop_when.as_ref(), |panel, end| {
                            panel.child(format!("Stops when {end}"))
                        })
                        .child("Watches while Grove is open on this host.")
                        .when(!job.required_tools.is_empty(), |panel| {
                            panel.child(format!("Tools: {}", job.required_tools.join(", ")))
                        })
                        .when(!job.finished, |panel| {
                            panel.child(
                                transcript_action(
                                    "bot-pause",
                                    if job.paused { "Resume" } else { "Pause" },
                                    false,
                                    window,
                                    cx,
                                )
                                .icon(glyph(if job.paused { "play" } else { "stop" }))
                                .on_click(cx.listener(
                                    |view, _, _, cx| {
                                        view.session.update(cx, |s, cx| s.toggle_bot_pause(cx))
                                    },
                                )),
                            )
                        })
                })
                .into_any_element(),
        )
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::super::tests::{draw, fixture};
    use super::*;

    #[gpui::test]
    fn quiet_bot_run_leaves_no_transcript_rows(cx: &mut gpui::TestAppContext) {
        let (view, cx, _, _) = fixture(cx);
        let file = tempfile::tempdir().unwrap();
        let mut job = grove_core::bots::creation::from_reply(r#"{"name":"Check","instructions":"Report changes","required_tools":[],"triggers":[{"kind":"interval","seconds":10}],"stop_after_success":false}"#,0).unwrap();
        job.observe(file.path(), 10);
        let id = job.claim(&file.path().join("job"), 10).unwrap().unwrap();
        let prompt = job.runs[id].prompt.clone();
        cx.update(|_,cx| view.read(cx).session.clone().update(cx,|session,cx|{
            session.bot=Some(job);
            session.state.saved.items = vec![
                serde_json::json!({"id":"home","type":"agentMessage","phase":"final_answer","text":"I will report changes."}),
                serde_json::json!({"id":"check","type":"userMessage","content":[{"type":"text","text":prompt}]}),
                serde_json::json!({"id":"quiet","type":"agentMessage","phase":"final_answer","text":"GROVE_BOT_QUIET"}),
            ].into();
            session.state.status=codex::Status::Done;
            cx.notify();
        }));
        draw(cx);
        assert!(cx.debug_bounds("codex-message-anchor-0").is_some());
        assert!(cx.debug_bounds("codex-message-anchor-1").is_none());
        assert!(cx.debug_bounds("codex-message-anchor-2").is_none());
    }

    #[gpui::test]
    fn bot_creation_mode_preserves_dashboard_input(cx: &mut gpui::TestAppContext) {
        let (view, cx, _, _) = fixture(cx);
        cx.update(|window, cx| {
            let tray = cx.new(|_| {
                crate::views::sidebar::dashboard::DestinationTray::picker_test_tray(
                    "/unused".into(),
                )
            });
            view.update(cx, |view, cx| {
                view.attach_dashboard_tray(tray, cx);
                view.input
                    .update(cx, |input, cx| input.set_value("Watch commits", window, cx));
            });
        });
        for expected in [true, false] {
            draw(cx);
            let bounds = cx.debug_bounds("new-bot-button").expect("New bot control");
            cx.simulate_click(bounds.center(), gpui::Modifiers::default());
            cx.update(|_, cx| {
                assert_eq!(view.read(cx).creating_bot, expected);
                assert_eq!(
                    view.read(cx).input.read(cx).value().as_ref(),
                    "Watch commits"
                );
            });
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
#[test]
#[ignore = "captures Linux native bot creation and chat in isolated QA configuration"]
#[allow(clippy::unwrap_used)]
fn bot_native_linux_capture() {
    use std::{path::PathBuf, time::Duration};
    let dir = PathBuf::from(std::env::var("GROVE_CONFIG_DIR").unwrap());
    assert!(dir
        .to_string_lossy()
        .contains(".grove-artifacts/bot-native-"));
    gpui_platform::application().with_assets(crate::assets::Assets).run(move |cx|{
        gpui_component::init(cx);
        crate::fonts::register(cx).unwrap();
        cx.set_reduce_motion(true);
        cx.set_global(crate::zoom::CurrentPtyDims::default());
        cx.set_global(crate::zoom::ZoomState::new(1.));
        cx.set_global(crate::settings::SettingsState::new(Default::default()));
        grove_core::theme::set_by_name("grove-dark");
        c::sync_component_theme(cx);
        let mut retained=None;
        let window=cx.open_window(gpui::WindowOptions{
            app_id:Some("dev.grove.bot-qa".into()),kind:gpui::WindowKind::PopUp,
            window_bounds:Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(gpui::point(gpui::px(40.),gpui::px(40.)),gpui::size(gpui::px(920.),gpui::px(680.))))),
            ..Default::default()
        },|window,cx|{
            window.set_window_title("Grove Bot Native QA");
            window.set_rem_size(gpui::px(16.));
            let saved=codex::SavedSession::empty("bot-native".into(),codex::Provider::Codex,"Reports".into(),dir.to_string_lossy().into_owned());
            let session=cx.new(|cx|CodexSession::history(saved,cx));
            let view=cx.new(|cx|CodexView::new(session.clone(),window,cx));
            let tray=cx.new(|_|crate::views::sidebar::dashboard::DestinationTray::picker_test_tray(dir.to_string_lossy().into_owned()));
            view.update(cx,|view,cx|{view.attach_dashboard_tray(tray,cx);view.creating_bot=true;view.input.update(cx,|input,cx|input.set_value("Summarize new commits in this checkout.",window,cx));});
            retained=Some((session,view.clone()));
            cx.new(|cx| gpui_component::Root::new(view,window,cx).bordered(false).bg(c::BG()))
        }).unwrap();
        let(session,view)=retained.unwrap();
        cx.activate(true);
        cx.spawn(async move |cx|{
            for stage in ["creation","about"] {
                if stage=="about" {
                    cx.update_window(window.into(),|_,window,cx|{
                        let job=grove_core::bots::creation::from_reply(r#"{"name":"Commit summaries","instructions":"Summarize each new checkout revision in this chat.","required_tools":["Git"],"stop_after_success":false,"triggers":[{"kind":"git_head"}]}"#,0).unwrap();
                        session.update(cx,|s,cx|{s.bot=Some(job);s.bot_status="Watching".into();s.state.saved.items.push(serde_json::json!({"id":"first","type":"agentMessage","phase":"final_answer","text":"I’ll summarize new commits here when the checkout revision changes."}));cx.notify()});
                        view.update(cx,|v,cx|{v.creating_bot=false;v.dashboard_tray=None;v.bot_about=true;v.input.update(cx,|input,cx|input.set_value("",window,cx));cx.notify()});
                    }).unwrap();
                }
                cx.background_executor().timer(Duration::from_millis(700)).await;
                if let Some(expose) = std::env::var_os("GROVE_QA_EXPOSE_HELPER") {
                    for _ in 0..4 {
                        assert!(std::process::Command::new(&expose).arg("Grove Bot Native QA").status().unwrap().success());
                        cx.background_executor().timer(Duration::from_millis(150)).await;
                    }
                }
                assert!(std::process::Command::new("import").args(["-window","Grove Bot Native QA"]).arg(dir.join(format!("{stage}.png"))).status().unwrap().success());
            }
            drop(view);
            drop(session);
            cx.update_window(window.into(),|_,window,_|window.remove_window()).unwrap();
            cx.background_executor().timer(Duration::from_millis(500)).await;
            cx.update(|cx|cx.quit());
        }).detach();
    });
}
