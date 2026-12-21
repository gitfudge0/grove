//! Observed subagent activity and the checkout section that displays it.

use super::{
    c, checkout_action, checkout_row, icon, rpx, status_icon_sized, Agent, Selection, Sidebar,
};
use crate::views::tokens::{
    ICON_MD, ICON_SM, SPACE_2XL, SPACE_LG, SPACE_SM, TEXT_BODY, TEXT_MICRO, TEXT_SMALL,
};
use gpui::prelude::{
    FluentBuilder, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled,
};
use gpui::{div, AnyElement, App, Context, SharedString, Window};

pub(super) const AGENT_STATUS_W: f32 = 82.;
pub(super) const AGENT_LINE_H: f32 = 18.;

impl Sidebar {
    pub(super) fn render_checkout_agents(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let Some(Selection::Session(id)) = self.selection else {
            self.checkout_panel.agent_observer = None;
            return None;
        };
        let Some(session) = self.runtime.read(cx).registry.read(cx).codex(id).cloned() else {
            self.checkout_panel.agent_observer = None;
            return None;
        };
        let saved = &session.read(cx).state.saved;
        let provider = saved.provider.agent().icon_name();
        let periods = saved.work_periods.clone();
        let disclosure = *self.checkout_panel.agent_disclosures.entry(id).or_default();
        let mut peek_visible = false;
        let section = disclosure.render(
            &periods,
            window,
            cx,
            |agent, cx| {
                peek_visible |= self
                    .checkout_panel
                    .peek
                    .as_ref()
                    .is_some_and(|peek| peek.child == agent.id);
                self.agent_peek_row(id, agent, provider, cx)
            },
            move |this, value| {
                this.checkout_panel.agent_disclosures.insert(id, value);
            },
        );
        if self.checkout_panel.peek.is_some() && !peek_visible {
            self.checkout_panel.peek = None;
            self.checkout_panel.peek_task = None;
            self.checkout_panel.peek_hover_target = None;
        }
        section.map(IntoElement::into_any_element)
    }
}

impl super::AgentDisclosure {
    pub(in crate::views) fn render<T: 'static>(
        self,
        periods: &[grove_core::codex::WorkPeriod],
        window: &Window,
        cx: &mut Context<T>,
        mut row: impl FnMut(&grove_core::codex::Subagent, &mut Context<T>) -> gpui::Stateful<gpui::Div>,
        change: impl Fn(&mut T, Self) + Clone + 'static,
    ) -> Option<gpui::Stateful<gpui::Div>> {
        let Self {
            show_all,
            previous: show_previous,
        } = self;
        let agents = checkout_agents(periods);
        if agents.is_empty() {
            return None;
        }
        let running = agents
            .iter()
            .filter(|agent| agent.status == grove_core::codex::SubagentStatus::Working)
            .count();
        let (active, previous) = checkout_agent_groups(&agents, periods);
        let mut section = div()
            .id("checkout-agents")
            .debug_selector(|| "checkout-agents".into())
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .child(
                div()
                    .h(rpx(AGENT_ROW_H))
                    .px(rpx(SPACE_2XL))
                    .flex()
                    .items_center()
                    .text_size(rpx(TEXT_MICRO))
                    .text_color(c::FG_DIM())
                    .justify_between()
                    .child(
                        div()
                            .text_color(c::FG())
                            .text_size(rpx(TEXT_SMALL))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child("Agents"),
                    )
                    .child(format!("{running} running")),
            )
            .children(
                active
                    .iter()
                    .take(if show_all { usize::MAX } else { AGENTS_VISIBLE })
                    .map(|agent| row(agent, cx)),
            );
        if active.len() > AGENTS_VISIBLE {
            let more = change.clone();
            section = section.child(
                checkout_row(
                    "checkout-agents-more",
                    if show_all {
                        "Show fewer".to_owned()
                    } else {
                        format!("Show {} more", active.len() - AGENTS_VISIBLE)
                    },
                    "plus",
                    window,
                    cx,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    more(
                        this,
                        Self {
                            show_all: !show_all,
                            ..self
                        },
                    );
                    cx.notify();
                })),
            );
        }
        if !previous.is_empty() {
            section = section.child(
                checkout_action(
                    "checkout-agents-previous",
                    format!(
                        "{} previous agents ({})",
                        if show_previous { "Collapse" } else { "Expand" },
                        previous.len()
                    ),
                    false,
                    window,
                    cx,
                )
                .debug_selector(|| "checkout-agents-previous".into())
                .icon_only()
                .w_full()
                .h(rpx(AGENT_ROW_H))
                .px(rpx(SPACE_2XL))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(rpx(SPACE_SM))
                        .w_full()
                        .min_w_0()
                        .text_size(rpx(TEXT_MICRO))
                        .text_color(c::FG_DIM())
                        .child(icon("chev-down", ICON_SM, c::FG_DIM()).when(
                            show_previous,
                            |glyph| {
                                glyph.with_transformation(gpui::Transformation::rotate(
                                    gpui::percentage(0.5),
                                ))
                            },
                        ))
                        .child(format!("Previous agents ({})", previous.len()))
                        .child(
                            div()
                                .flex_1()
                                .min_w(rpx(SPACE_LG))
                                .border_t_1()
                                .border_color(c::BORDER_SOFT()),
                        ),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    change(
                        this,
                        Self {
                            previous: !show_previous,
                            ..self
                        },
                    );
                    cx.notify();
                })),
            );
            if show_previous {
                section = section.children(previous.iter().map(|agent| row(agent, cx)));
            }
        }
        Some(section)
    }
}

const AGENTS_VISIBLE: usize = 5;
const AGENT_ROW_H: f32 = 32.;

/// Later work periods replace earlier observations, including terminal states.
pub(in crate::views) fn checkout_agents(
    periods: &[grove_core::codex::WorkPeriod],
) -> Vec<grove_core::codex::Subagent> {
    let mut latest: Vec<grove_core::codex::Subagent> = Vec::new();
    for agent in periods.iter().flat_map(|period| &period.subagents) {
        if let Some(previous) = latest.iter_mut().find(|previous| previous.id == agent.id) {
            *previous = agent.clone();
        } else {
            latest.push(agent.clone());
        }
    }
    latest
}

pub(super) fn checkout_agent_groups<'a>(
    agents: &'a [grove_core::codex::Subagent],
    periods: &[grove_core::codex::WorkPeriod],
) -> (
    Vec<&'a grove_core::codex::Subagent>,
    Vec<&'a grove_core::codex::Subagent>,
) {
    let latest_ids: std::collections::HashSet<_> = periods
        .last()
        .into_iter()
        .flat_map(|period| &period.subagents)
        .map(|agent| agent.id.as_str())
        .collect();
    agents.iter().partition(|agent| {
        latest_ids.contains(agent.id.as_str())
            || matches!(
                agent.status,
                grove_core::codex::SubagentStatus::Working
                    | grove_core::codex::SubagentStatus::Unknown
            )
    })
}

/// Presentation uses only observed provider text; terminal activity is not an outcome.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::views::sidebar) struct AgentPresentation {
    pub(in crate::views::sidebar) name: String,
    pub(in crate::views::sidebar) activity: Option<String>,
    pub(in crate::views::sidebar) is_command: bool,
    pub(in crate::views::sidebar) status: &'static str,
    pub(super) detail: String,
}

fn normalized_agent_text(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn informative_agent_activity(text: &str) -> Option<String> {
    let text = normalized_agent_text(text);
    (!text.is_empty() && !text.eq_ignore_ascii_case("Activity unavailable")).then_some(text)
}

// Only collapse a single quoted command argument. Keep ambiguous invocations intact.
fn command_body(text: &str) -> Option<&str> {
    let (shell, args) = text.trim().split_once(' ')?;
    if !matches!(
        shell,
        "sh" | "bash" | "zsh" | "/bin/sh" | "/bin/bash" | "/bin/zsh" | "/usr/bin/bash"
    ) {
        return None;
    }
    let arg = args
        .strip_prefix("-lc ")
        .or_else(|| args.strip_prefix("-c "))?;
    let quote = arg.chars().next()?;
    if !matches!(quote, '\'' | '"') {
        return None;
    }
    let body = arg.strip_prefix(quote)?.strip_suffix(quote)?;
    (!body.trim().is_empty() && !body.contains(quote)).then_some(body)
}

pub(in crate::views::sidebar) fn checkout_agent_presentation(
    agent: &grove_core::codex::Subagent,
) -> AgentPresentation {
    use grove_core::codex::SubagentStatus;
    let status = match agent.status {
        SubagentStatus::Working => "Working",
        SubagentStatus::Completed => "Done",
        SubagentStatus::Failed => "Failed",
        SubagentStatus::Interrupted => "Interrupted",
        SubagentStatus::Unknown => "Unknown",
    };
    let name = normalized_agent_text(&agent.name);
    let name = if name.is_empty() {
        "Agent".into()
    } else {
        name
    };
    let task = agent
        .task
        .as_deref()
        .map(normalized_agent_text)
        .filter(|s| !s.is_empty());
    let observed = informative_agent_activity(&agent.activity);
    let command = command_body(&agent.activity);
    let activity = command
        .map(normalized_agent_text)
        .or_else(|| observed.clone())
        .or_else(|| task.clone());
    let mut detail = format!("{name} · {status}");
    if let Some(task) = task {
        detail.push_str(" · Task: ");
        detail.push_str(&task);
    }
    if let Some(observed) = observed {
        detail.push_str(" · Latest observed activity: ");
        detail.push_str(&observed);
    }
    AgentPresentation {
        name,
        activity,
        is_command: command.is_some(),
        status,
        detail,
    }
}

pub(in crate::views) fn checkout_agent_row(
    agent: &grove_core::codex::Subagent,
    provider: &'static str,
    cx: &App,
) -> gpui::Stateful<gpui::Div> {
    let presentation = checkout_agent_presentation(agent);
    let glyph_id = agent.id.clone();
    let name_id = agent.id.clone();
    let activity_id = agent.id.clone();
    let status_id = agent.id.clone();
    let provider_label = if provider == Agent::Claude.icon_name() {
        "Claude"
    } else {
        "Codex"
    };
    let detail = format!("{provider_label} · {}", presentation.detail);
    div()
        .id(SharedString::from(format!("checkout-agent-{}", agent.id)))
        .role(gpui::Role::Button)
        .group("neutral-control")
        .tab_index(0)
        .focus_visible(|style| style.bg(c::BG_HOVER()))
        .hover(|style| style.text_color(c::FG()))
        .aria_label(detail.clone())
        .px(rpx(SPACE_2XL))
        .py(rpx(SPACE_SM))
        .flex()
        .items_center()
        .gap(rpx(SPACE_SM))
        .min_w_0()
        .text_size(rpx(TEXT_BODY))
        .font_weight(gpui::FontWeight::NORMAL)
        .text_color(c::FG_DIM())
        .line_height(rpx(AGENT_LINE_H))
        .child(
            crate::views::components::description_icon(icon(provider, ICON_SM, c::FG()))
                .debug_selector(move || format!("checkout-agent-glyph-{glyph_id}")),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(rpx(SPACE_SM))
                        .min_w_0()
                        .child(
                            div()
                                .debug_selector(move || format!("checkout-agent-name-{name_id}"))
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(c::FG())
                                .child(presentation.name),
                        )
                        .child(
                            div()
                                .debug_selector(move || {
                                    format!("checkout-agent-status-{status_id}")
                                })
                                .w(rpx(AGENT_STATUS_W))
                                .flex_shrink_0()
                                .h(rpx(AGENT_LINE_H))
                                .flex()
                                .items_center()
                                .justify_end()
                                .gap(rpx(SPACE_SM))
                                .text_size(rpx(TEXT_MICRO))
                                .child(status_icon_sized(
                                    format!("checkout-agent-{}", agent.id).into(),
                                    presentation.status,
                                    ICON_MD,
                                    cx,
                                ))
                                .child(presentation.status),
                        ),
                )
                // Reserve one compact supporting line so activity updates keep rows stable.
                .child(
                    div()
                        .debug_selector(move || format!("checkout-agent-activity-{activity_id}"))
                        .h(rpx(AGENT_LINE_H))
                        .w_full()
                        .min_w_0()
                        .truncate()
                        .text_size(rpx(TEXT_SMALL))
                        .when(presentation.is_command, |line| {
                            line.font_family(crate::fonts::MONO_FAMILY)
                        })
                        .text_color(c::FG_DIM())
                        .group_hover("neutral-control", |text| text.text_color(c::FG()))
                        .child(presentation.activity.unwrap_or_default()),
                ),
        )
}
