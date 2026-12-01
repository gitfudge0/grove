//! Saved bot responsibilities, monitoring, and profile edits.
use super::bot_controls::glyph;
use super::*;
use grove_core::bots::Trigger;

pub(super) struct BotProfile {
    sources: Entity<InputState>,
    rule: Entity<InputState>,
    pub(super) memory: Entity<InputState>,
    error: Option<String>,
}

impl CodexView {
    pub(crate) fn toggle_bot_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.bot_profile.take().is_none() {
            let Some(job) = &self.session.read(cx).bot else {
                return;
            };
            let (sources, rule, memory) = (
                job.sources.clone(),
                job.standing_rule.clone(),
                job.memory.clone(),
            );
            self.bot_profile = Some(BotProfile {
                sources: cx.new(|cx| InputState::new(window, cx).default_value(sources)),
                rule: cx.new(|cx| {
                    InputState::new(window, cx)
                        .multi_line(true)
                        .default_value(rule)
                }),
                memory: cx.new(|cx| {
                    InputState::new(window, cx)
                        .multi_line(true)
                        .default_value(memory)
                }),
                error: None,
            });
            if let Some(profile) = &self.bot_profile {
                profile.sources.focus_handle(cx).focus(window, cx);
            }
        } else {
            self.input.focus_handle(cx).focus(window, cx);
        }
        cx.notify();
    }

    fn save_bot_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(profile) = &mut self.bot_profile else {
            return;
        };
        let (sources, rule, memory) = (
            profile.sources.read(cx).value().to_string(),
            profile.rule.read(cx).value().to_string(),
            profile.memory.read(cx).value().to_string(),
        );
        match self
            .session
            .update(cx, |s, cx| s.save_bot_profile(sources, rule, memory, cx))
        {
            Ok(()) => {
                self.bot_profile = None;
                self.input.focus_handle(cx).focus(window, cx);
            }
            Err(error) => profile.error = Some(error),
        }
        cx.notify();
    }

    pub(super) fn profile_panel(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        use crate::views::components;
        let session = self.session.read(cx);
        let Some((profile, job)) = self.bot_profile.as_ref().zip(session.bot.as_ref()) else {
            return div().into_any_element();
        };
        let triggers = job
            .watches
            .iter()
            .map(|watch| match &watch.trigger {
                Trigger::GitHead { .. } => "When the checkout revision changes".into(),
                Trigger::Interval { seconds, .. } => format!("Every {seconds} seconds"),
                Trigger::FileExists { relative_path, .. } => {
                    format!("When {relative_path} appears")
                }
            })
            .collect::<Vec<String>>();
        let checks = if job.finished {
            "Completed".to_owned()
        } else if job.paused {
            "Paused".to_owned()
        } else if triggers.is_empty() {
            "Available in chat".to_owned()
        } else {
            format!("{} · Grove must be running", session.bot_status)
        };
        let detail = |label: &'static str, value: String| {
            div()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(rpx(SPACE_XS))
                .child(
                    div()
                        .text_size(rpx(TEXT_SMALL))
                        .text_color(c::FG_DIM())
                        .child(label),
                )
                .child(div().text_size(rpx(TEXT_BODY)).child(value))
        };
        let mut panel = div()
            .debug_selector(|| "bot-profile-panel".into())
            .w_full()
            .min_w_0()
            .max_w(rpx(FORM_CONTENT_MAX_W))
            .flex()
            .flex_col()
            .gap(rpx(SPACE_2XL))
            .child(
                div().child(
                    components::back_action("bot-profile-back", "Conversation", window, cx)
                        .debug_selector(|| "bot-profile-back".into())
                        .on_click(
                            cx.listener(|view, _, window, cx| view.toggle_bot_profile(window, cx)),
                        ),
                ),
            )
            .child(components::content_header_title("Bot profile"))
            .child(detail("Responsibility", job.instructions.clone()))
            .when(!session.state.saved.project.is_empty(), |p| {
                p.child(detail("Project", session.state.saved.project.clone()))
            })
            .child(detail("Activity", checks));
        if !triggers.is_empty() {
            panel = panel.child(detail("Checks", triggers.join(" · ")));
            if job
                .runs
                .iter()
                .any(|run| run.outcome == grove_core::bots::RunOutcome::Running)
            {
                panel = panel.child(detail(
                    "Current check",
                    "The current check will finish. Use Stop in the conversation to interrupt it."
                        .into(),
                ));
            }
            if !job.finished {
                panel = panel.child(
                    div().flex().items_start().child(
                        transcript_action(
                            "bot-pause",
                            if job.paused {
                                "Resume checks"
                            } else {
                                "Pause future checks"
                            },
                            false,
                            window,
                            cx,
                        )
                        .icon(glyph(if job.paused { "play" } else { "stop" }))
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.session.update(cx, CodexSession::toggle_bot_pause);
                        })),
                    ),
                );
            }
        }
        if let Some(end) = &job.stop_when {
            panel = panel.child(detail("Stops when", end.clone()));
        }
        if job.stop_after_success {
            panel = panel.child(detail(
                "Stopping rule",
                "Stop after one successful report".into(),
            ));
        }
        if !job.required_tools.is_empty() {
            panel = panel.child(detail("Required tools", job.required_tools.join(", ")));
        }
        if session.bot_status == "Needs attention" && !job.paused && !job.finished {
            if session.state.status == codex::Status::Disconnected {
                panel = panel.child(
                    transcript_action("bot-reconnect", "Reconnect provider", false, window, cx)
                        .icon(glyph("refresh"))
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.session.update(cx, |s, cx| s.send(Action::Reconnect, cx));
                        })),
                );
            } else if !matches!(
                session.state.resolved_access.as_deref(),
                Some("read-only" | "plan")
            ) {
                let (label, access) = if session.state.saved.provider == codex::Provider::Claude {
                    ("Use Plan mode", "plan")
                } else {
                    ("Use read-only access", "read-only")
                };
                panel = panel.child(
                    transcript_action("bot-access", label, false, window, cx)
                        .icon(glyph("list"))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.session.update(cx, |s, cx| {
                                s.send(
                                    Action::Configure {
                                        model: None,
                                        effort: None,
                                        access: Some(access.into()),
                                    },
                                    cx,
                                );
                            });
                        })),
                );
            }
        }
        panel = panel
            .child(components::form_field(
                "bot-profile-sources",
                "Sources (optional)",
                &profile.sources,
                None,
                window,
                cx,
            ))
            .child(components::form_textarea(
                "bot-profile-rule",
                "Standing rule",
                &profile.rule,
                None,
                window,
                cx,
            ))
            .child(components::form_textarea(
                "bot-profile-memory",
                "Memory",
                &profile.memory,
                None,
                window,
                cx,
            ))
            .when_some(profile.error.clone(), |panel, error| {
                panel.child(
                    div()
                        .id("bot-profile-error")
                        .role(gpui::Role::Alert)
                        .text_color(c::STATUS_ERROR())
                        .child(error),
                )
            })
            .child(
                components::form_actions()
                    .child(
                        form_action("bot-profile-cancel", "Cancel", false, window, cx)
                            .icon(glyph("close"))
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.toggle_bot_profile(window, cx);
                            })),
                    )
                    .child(
                        form_action("bot-profile-save", "Save changes", true, window, cx)
                            .debug_selector(|| "bot-profile-save".into())
                            .icon(glyph("check"))
                            .on_click(cx.listener(|view, _, window, cx| {
                                view.save_bot_profile(window, cx);
                            })),
                    ),
            );
        div()
            .id("bot-profile-scroll")
            .size_full()
            .overflow_y_scroll()
            .child(
                div()
                    .w_full()
                    .flex()
                    .justify_center()
                    .p(rpx(SPACE_3XL))
                    .child(panel),
            )
            .into_any_element()
    }
}
