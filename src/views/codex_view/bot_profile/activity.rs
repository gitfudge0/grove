//! Supervision of the checks owned by this bot.
use super::*;
use chrono::{DateTime, Local, Utc};
use grove_core::bots::{Run, RunOutcome, Trigger};

pub(crate) fn bot_activity_status(job: &Job, session: &CodexSession) -> (StatusKind, &'static str) {
    if job.finished {
        return (StatusKind::Success, "Finished");
    }
    if job.paused {
        return (StatusKind::Stopped, "Checks paused");
    }
    if session.state.status == codex::Status::Disconnected {
        return (StatusKind::Disconnected, "Connection lost");
    }
    match session.bot_status.as_str() {
        "Unable to watch" => (StatusKind::Warning, "Unable to watch"),
        "Needs attention" => (StatusKind::NeedsInput, "Needs attention"),
        "Running" => (StatusKind::Working, "Checking now"),
        "Recovering run" => (StatusKind::Working, "Recovering check"),
        "Connecting" => (StatusKind::Working, "Connecting"),
        _ if session.bot_source_error.is_some() => (StatusKind::Warning, "Source unavailable"),
        _ if job.watches.is_empty() => (StatusKind::Idle, "On demand"),
        "Checking sources" => (StatusKind::Working, "Checking sources"),
        _ if job.watches.iter().any(|watch| watch.pending.is_some()) => {
            (StatusKind::Pending, "Check pending")
        }
        _ => (StatusKind::Idle, "Watching"),
    }
}

fn interval(seconds: u64) -> String {
    for (unit, name) in [
        (86400, "day"),
        (3600, "hour"),
        (60, "minute"),
        (1, "second"),
    ] {
        if seconds.is_multiple_of(unit) {
            let count = seconds / unit;
            return if count == 1 {
                format!("Every {name}")
            } else {
                format!("Every {count} {name}s")
            };
        }
    }
    unreachable!("an interval is a whole number of seconds")
}

fn local_time(seconds: u64) -> Option<String> {
    let time =
        DateTime::<Utc>::from_timestamp(i64::try_from(seconds).ok()?, 0)?.with_timezone(&Local);
    Some(time.format("%b %-d, %H:%M:%S").to_string())
}

fn describe_cause(cause: &str) -> &str {
    if cause
        .strip_prefix("Scheduled check due at ")
        .is_some_and(|timestamp| timestamp.parse::<u64>().is_ok())
    {
        "Scheduled check"
    } else {
        cause
    }
}

fn result(run: &Run) -> (&'static str, Option<String>) {
    match &run.outcome {
        RunOutcome::Running => (
            "In progress",
            Some("To interrupt this check, use Stop in the conversation.".into()),
        ),
        RunOutcome::Quiet => ("Nothing new to report", None),
        RunOutcome::Completed { summary } => (
            "Update posted",
            summary
                .as_deref()
                .map(|text| {
                    grove_core::bots::inbox::markdown_preview(&grove_core::bots::display_message(
                        "agentMessage",
                        text,
                    ))
                    .trim()
                    .to_owned()
                })
                .filter(|text| !text.is_empty()),
        ),
        RunOutcome::NeedsAttention { reason } => (
            "Needs attention",
            Some(reason.clone()).filter(|s| !s.is_empty()),
        ),
        RunOutcome::EndConditionMet { reason } => (
            "Stopping condition met",
            Some(reason.clone()).filter(|s| !s.is_empty()),
        ),
    }
}

fn detail(label: &'static str, value: String) -> impl IntoElement {
    div()
        .id(label)
        .role(gpui::Role::Group)
        .aria_label(format!("{label}. {value}"))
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
}

impl CodexView {
    pub(super) fn profile_activity(
        &self,
        job: &Job,
        session: &CodexSession,
        window: &Window,
        cx: &Context<Self>,
    ) -> gpui::Div {
        let (kind, state) = bot_activity_status(job, session);
        let active = !job.paused && !job.finished;
        let mut panel = div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(rpx(SPACE_LG))
            .pb(rpx(SPACE_2XL))
            .border_b_1()
            .border_color(c::BORDER_SOFT())
            .child(
                status::label("bot-check-status", kind, state, ICON_SM, cx)
                    .id("bot-check-status")
                    .role(gpui::Role::Status)
                    .aria_label(state),
            );
        let triggers = job
            .watches
            .iter()
            .map(|watch| match &watch.trigger {
                Trigger::GitHead { .. } => "When the checkout revision changes".into(),
                Trigger::Interval { seconds, .. } => interval(seconds.get()),
                Trigger::FileExists { relative_path, .. } => {
                    format!("When {relative_path} appears")
                }
            })
            .collect::<Vec<_>>();
        if state == "On demand" {
            let hint = if session.state.saved.project.is_empty() {
                "Ask in the conversation to check a source every hour."
            } else {
                "Ask in the conversation to check every hour or when a file appears."
            };
            panel = panel.child(
                div()
                    .id("bot-checks-hint")
                    .role(gpui::Role::Group)
                    .aria_label(hint)
                    .text_size(rpx(TEXT_SMALL))
                    .text_color(c::FG_DIM())
                    .child(hint),
            );
        }
        if !triggers.is_empty() {
            let mut schedule = triggers.join(" · ");
            if active {
                let due = job
                    .watches
                    .iter()
                    .filter_map(|watch| match watch.trigger {
                        Trigger::Interval { next, .. } => Some(next),
                        _ => None,
                    })
                    .min();
                if state == "Watching" {
                    if let Some(time) = due.and_then(local_time) {
                        schedule.push_str(&format!(" · Next scheduled check {time}"));
                    }
                }
                schedule.push_str(" · While Grove is open");
            }
            panel = panel.child(detail("Checks", schedule));
        }
        let current_error = match session.bot_status.as_str() {
            "Needs attention" => session
                .state
                .error
                .as_deref()
                .and_then(|e| e.strip_prefix("Bot needs attention: ")),
            "Unable to watch" if session.bot_source_error.is_none() => {
                session.state.error.as_deref()
            }
            _ => None,
        };
        if let Some(reason) = session.bot_source_error.as_deref().filter(|_| active) {
            panel = panel.child(detail("Source unavailable", reason.to_owned()));
        }
        if let Some(reason) = current_error.filter(|_| active) {
            panel = panel.child(detail("Check blocked", reason.to_owned()));
        }
        if let Some(run) = job.runs.last() {
            let (outcome, body) = result(run);
            let mut line = vec![outcome.to_owned()];
            if let Some(time) = local_time(run.started) {
                line.push(format!("Started {time}"));
            }
            for cause in &run.causes {
                let cause = describe_cause(cause);
                if !line.iter().any(|s| s == cause) {
                    line.push(cause.to_owned());
                }
            }
            let title = line.join(" · ");
            panel = panel.child(detail(
                if matches!(run.outcome, RunOutcome::Running) {
                    "Current check"
                } else {
                    "Last check"
                },
                title,
            ));
            if let Some(body) = body.filter(|body| Some(body.as_str()) != current_error) {
                // Full reports stay with the message; never truncate the reason for a blocker.
                panel = panel.child(
                    div()
                        .id("bot-last-check-result")
                        .role(gpui::Role::Group)
                        .aria_label(body.clone())
                        .text_size(rpx(TEXT_BODY))
                        .when(matches!(run.outcome, RunOutcome::Completed { .. }), |d| {
                            d.line_clamp(2).text_ellipsis()
                        })
                        .child(body),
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
        if !session.state.saved.project.is_empty() {
            panel = panel.child(detail("Project", session.state.saved.project.clone()));
        }
        let mut actions = crate::views::components::form_actions();
        let pause = !triggers.is_empty() && !job.finished;
        let reconnect = session.state.status == codex::Status::Disconnected;
        let correct_access = active
            && !reconnect
            && session.bot_status == "Needs attention"
            && !session.permits_bot_check();
        if reconnect {
            actions = actions.child(
                transcript_action("bot-reconnect", "Reconnect provider", false, window, cx)
                    .debug_selector(|| "bot-reconnect".into())
                    .icon(glyph("refresh"))
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.session.update(cx, |s, cx| s.send(Action::Reconnect, cx));
                    })),
            );
        } else if correct_access {
            let (label, access) = if session.state.saved.provider == codex::Provider::Claude {
                ("Use Plan mode", "plan")
            } else {
                ("Use read-only access", "read-only")
            };
            actions = actions.child(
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
                            )
                        });
                    })),
            );
        }
        if pause {
            actions = actions.child(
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
                .debug_selector(|| "bot-pause".into())
                .on_click(
                    cx.listener(|v, _, _, cx| v.session.update(cx, CodexSession::toggle_bot_pause)),
                ),
            );
        }
        panel.when(pause || reconnect || correct_access, |d| d.child(actions))
    }
}
