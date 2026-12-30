//! Connection recovery, context usage, review summary, and provider notices.

use super::{
    action_key, c, codex, literal_notice_text, rpx, status, Action, CodexView, CodexViewEvent,
    StatusKind, CHAT_MAX_W, TOOL_DETAIL_MAX_H,
};
use crate::views::tokens::{
    CHROME_CONTROL_H, CONTROL_H, ICON_MD, ICON_SM, RADIUS_CONTROL, SPACE_3XL, SPACE_LG, SPACE_SM,
    SPACE_XS, TEXT_BODY, TEXT_MICRO, TEXT_SMALL,
};
use gpui::prelude::{
    FluentBuilder, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled,
};
use gpui::{div, Context, Focusable, FontWeight, ScrollHandle, Window};

/// Context share, in whole percent, at which the meter switches to the warning colour.
const CONTEXT_WARN_PERCENT: u32 = 80;
/// The context ring's stroke, the icon catalog's optical stroke.
const CONTEXT_RING_STROKE: f32 = 1.5;
const TOOL_WARNING_COPY_BASIS: f32 = 270.0;
const TOOL_WARNING_LIST_MAX_H: f32 = 90.0;
const TOOL_WARNING_INSET: f32 = ICON_SM + ICON_MD + 2.0 * SPACE_SM;

struct ToolWarnings<'a> {
    servers: Vec<(&'a str, bool)>,
    sign_in_count: usize,
}

impl<'a> ToolWarnings<'a> {
    fn from_notices(notices: &'a [codex::TranscriptItem]) -> Option<Self> {
        let mut servers = Vec::<(&str, bool)>::new();
        for notice in notices {
            let name = notice["title"]
                .as_str()?
                .strip_prefix("MCP server ")?
                .strip_suffix(" is unavailable")?;
            let needs_sign_in = notice["text"]
                .as_str()
                .and_then(|text| text.rsplit("\n\n").next())
                .is_some_and(|guidance| guidance.starts_with("Authenticate this MCP server"));
            if let Some((_, sign_in)) = servers.iter_mut().find(|(server, _)| *server == name) {
                *sign_in = needs_sign_in;
            } else {
                servers.push((name, needs_sign_in));
            }
        }
        let sign_in_count = servers.iter().filter(|(_, sign_in)| *sign_in).count();
        Some(Self {
            servers,
            sign_in_count,
        })
    }

    fn label(&self) -> String {
        let count = self.servers.len();
        if count == 1 && self.sign_in_count == 1 {
            "1 tool connection needs sign-in".into()
        } else if count == 1 {
            "1 tool connection unavailable".into()
        } else if self.sign_in_count == count {
            format!("{count} tool connections need sign-in")
        } else if self.sign_in_count == 0 {
            format!("{count} tool connections unavailable")
        } else {
            let verb = if self.sign_in_count == 1 {
                "needs"
            } else {
                "need"
            };
            format!(
                "{count} tool connections unavailable · {} {verb} sign-in",
                self.sign_in_count
            )
        }
    }
}

#[test]
fn tool_warnings_count_distinct_servers_and_latest_sign_in_reason() {
    use serde_json::json;

    let notices = [
        json!({"title":"MCP server Docs is unavailable", "text":"Authenticate this MCP server"}),
        json!({"title":"MCP server Drive is unavailable", "text":"Token expired\n\nAuthenticate this MCP server"}),
        json!({"title":"MCP server Docs is unavailable", "text":"Previously: Authenticate this MCP server\n\nCheck this server"}),
    ]
    .map(codex::TranscriptItem::from);
    assert_eq!(
        ToolWarnings::from_notices(&notices[..1]).unwrap().label(),
        "1 tool connection needs sign-in"
    );
    assert_eq!(
        ToolWarnings::from_notices(&notices[..2]).unwrap().label(),
        "2 tool connections need sign-in"
    );
    let summary = ToolWarnings::from_notices(&notices).unwrap();
    assert_eq!(summary.servers, [("Docs", false), ("Drive", true)]);
    assert_eq!(
        summary.label(),
        "2 tool connections unavailable · 1 needs sign-in"
    );
}
/// Keep the review dock an overview; detailed evidence stays in the transcript.
pub(super) fn review_overview(response: &str) -> String {
    super::super::review_summary::ReviewSummary::parse(response, std::path::Path::new("/")).text
}

/// The meter's whole percent and colour: muted at rest, warning at the threshold.
pub(super) fn context_tone(usage: codex::ContextUsage) -> (u32, gpui::Hsla) {
    let percent = usage.percent();
    let color = if percent >= CONTEXT_WARN_PERCENT {
        c::AMBER()
    } else {
        c::FG_MUTE()
    };
    (percent, color)
}

/// The meter's hover detail, e.g. "76k / 200k tokens".
pub(super) fn context_detail(usage: codex::ContextUsage) -> String {
    format!(
        "{} / {} tokens",
        codex::compact_tokens(usage.used),
        codex::compact_tokens(usage.window)
    )
}

/// Context-window occupancy: a vector progress ring and its percentage.
pub(super) fn context_meter(usage: codex::ContextUsage, show_percent: bool) -> impl IntoElement {
    let (percent, color) = context_tone(usage);
    let detail = context_detail(usage);
    div()
        .id("codex-context-meter")
        .debug_selector(|| "codex-context-meter".into())
        .role(gpui::Role::Meter)
        .aria_label(format!("Context {percent}% used, {detail}"))
        .flex_shrink_0()
        .h(rpx(CONTROL_H))
        .flex()
        .items_center()
        .gap(rpx(SPACE_SM))
        .text_size(rpx(TEXT_SMALL))
        .text_color(color)
        .child(crate::views::components::fraction_ring(
            percent as f32 / 100.0,
            ICON_MD,
            CONTEXT_RING_STROKE,
            c::BORDER(),
        ))
        .when(show_percent, |meter| meter.child(format!("{percent}%")))
}

impl CodexView {
    /// Current session feedback shares the attached composer tray inset.
    pub(super) fn session_review(
        &self,
        state: &codex::Snapshot,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        // Keep the full copy width. On compact panes actions follow the brief.
        const STACK_ACTIONS_AT: f32 = 568.;
        if self.transcript_only() || state.session_status() != "Review" {
            return None;
        }
        let work_period = state.review_completion()?;
        let summary = self.transcript_cache.as_ref().map_or_else(
            || {
                super::super::review_summary::ReviewSummary::from_snapshot(state)
                    .map(|summary| review_overview(&summary.session_text()))
                    .filter(|summary| !summary.is_empty())
            },
            |cache| {
                cache
                    .review_overview
                    .get_or_init(|| {
                        super::super::review_summary::ReviewSummary::from_snapshot(state)
                            .map(|summary| review_overview(&summary.session_text()))
                            .filter(|summary| !summary.is_empty())
                    })
                    .clone()
            },
        );
        let expanded = summary.is_some() && self.expanded.contains("session-review-disclosure");
        let mut actions = vec![];
        if summary.is_some() {
            actions.push(
                crate::views::components::notice_action(
                    "session-review-disclosure",
                    if expanded {
                        "Hide summary"
                    } else {
                        "View summary"
                    },
                    true,
                    window,
                    cx,
                )
                .debug_selector(|| "session-review-disclosure".into())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.toggle_expansion("session-review-disclosure", cx);
                }))
                .into_any_element(),
            );
        }
        actions.push(
            crate::views::components::notice_action(
                "session-mark-reviewed",
                "Mark reviewed",
                false,
                window,
                cx,
            )
            .debug_selector(|| "session-mark-reviewed".into())
            .on_click(cx.listener(move |this, _, window, cx| {
                let current = &this.session.read(cx).state;
                if current.session_status() == "Review"
                    && current.review_completion() == Some(work_period)
                {
                    if this.remote.is_some() {
                        this.session_command(
                            crate::remote::SessionCommand::MarkReviewed(work_period),
                            cx,
                        );
                        return;
                    }
                    this.session.update(cx, |session, cx| {
                        session.send(Action::MarkReviewed { work_period }, cx);
                    });
                    this.input.focus_handle(cx).focus(window, cx);
                }
            }))
            .into_any_element(),
        );
        let layout = if width <= STACK_ACTIONS_AT {
            status::NoticeLayout::Stacked
        } else {
            status::NoticeLayout::FullWidth
        };
        let brief = summary.filter(|_| expanded).map(|text| {
            div()
                .id("session-review-summary")
                .debug_selector(|| "session-review-summary".into())
                .w_full()
                .min_w_0()
                .when(layout == status::NoticeLayout::Stacked, |row| {
                    row.mt(rpx(SPACE_SM))
                })
                .line_clamp(2)
                .text_ellipsis()
                .line_height(rpx(crate::views::tokens::CARD_LINE_SM_H))
                .text_size(rpx(TEXT_SMALL))
                .text_color(c::FG_DIM())
                .child(text)
                .into_any_element()
        });
        Some(
            status::notice_row(
                "session-review".into(),
                StatusKind::Success,
                "Ready for review".into(),
                brief,
                actions,
                layout,
                cx,
            )
            .into_any_element(),
        )
    }

    /// Only promote a current warning. Older diagnostics remain in the transcript.
    pub(super) fn tool_notice(
        &self,
        state: &codex::Snapshot,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::Div> {
        use crate::views::components::notice_action;
        let items = &state.saved.items;
        let count = items
            .iter()
            .rev()
            .take_while(|item| item["type"] == "providerNotice")
            .count();
        if count == 0 || self.dashboard_tray.is_some() {
            return None;
        }
        let notices = &items[items.len() - count..];
        let tools = ToolWarnings::from_notices(notices)?;
        let key = format!(
            "dismiss-tools-{}-{}-{}",
            state.saved.thread_id.as_deref().unwrap_or_default(),
            items.len(),
            notices.last()?["id"]
        );
        if self.expanded.contains(&key) {
            return None;
        }
        let (title, description) = match tools.servers.as_slice() {
            [(name, true)] => (
                format!("{name} needs sign-in"),
                format!("The agent can keep working without {name}."),
            ),
            [(name, false)] => (
                format!("{name} is unavailable"),
                format!("The agent can keep working without {name}."),
            ),
            _ => (
                tools.label(),
                "The agent can keep working without these tools.".into(),
            ),
        };
        let provider = state.saved.provider;
        let cwd = state.saved.cwd.clone();
        let args = state.saved.config_args.clone();
        let open = notice_action("notice-connections", "Open Connections", true, window, cx)
            .on_click(cx.listener(move |_, _, window, cx| {
                cx.emit(CodexViewEvent::OpenConnections(
                    provider,
                    cwd.clone(),
                    args.clone(),
                    window.focused(cx),
                ));
            }));
        let dismiss = notice_action("notice-dismiss-tools", "Dismiss", false, window, cx)
            .debug_selector(|| "notice-dismiss-tools".into())
            .on_click(cx.listener(move |this, _, window, cx| {
                this.expanded.insert(key.clone());
                this.input.focus_handle(cx).focus(window, cx);
                cx.notify();
            }));
        let mut actions = vec![open.into_any_element(), dismiss.into_any_element()];
        if self.attachment_blocked(cx) {
            actions.push(
                notice_action("notice-other", "1 more", false, window, cx)
                    .debug_selector(|| "notice-other".into())
                    .on_click(
                        cx.listener(|this, _, _, cx| this.toggle_expansion("attachment-tools", cx)),
                    )
                    .into_any_element(),
            );
        }
        Some(status::compact_notice(
            "notice-tools",
            StatusKind::Warning,
            title,
            Some(description),
            actions,
            window,
            cx,
        ))
    }

    pub(super) fn session_notice(
        &self,
        state: &codex::Snapshot,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        // Catalog failures already have an actionable home in the Dashboard slot.
        if self.dashboard_tray.is_some()
            && self.session.read(cx).catalog_error.is_some()
            && self.session.read(cx).catalog_error == state.error
        {
            return None;
        }
        let disconnected = state.status == codex::Status::Disconnected;
        let notice = state.effective_notice();
        if !disconnected && notice.is_some_and(|n| n.kind == codex::SessionNoticeKind::Retrying) {
            return None;
        }
        let body = state
            .error
            .as_deref()
            .or(disconnected.then_some("The session is disconnected."))?;
        let provider = state.saved.provider.label();
        let limit_title = format!("{provider} usage limit reached");
        let unavailable = !disconnected
            && notice.is_none()
            && body
                .to_ascii_lowercase()
                .contains("selected model is unavailable");
        let title = if disconnected {
            "Connection lost"
        } else if notice.is_some_and(|n| n.kind == codex::SessionNoticeKind::UsageLimit) {
            limit_title.as_str()
        } else if unavailable {
            "Choose another model"
        } else if state.status.busy() {
            "Provider error"
        } else {
            "Request stopped"
        };
        let notice_kind = if notice.is_some_and(|n| n.kind == codex::SessionNoticeKind::UsageLimit)
        {
            StatusKind::Warning
        } else {
            StatusKind::Failed
        };
        let expanded = self.expanded.contains("session-notice-details");
        let (summary, details) =
            if notice.is_some_and(|n| n.kind == codex::SessionNoticeKind::UsageLimit) {
                (
                    "The provider’s usage limit prevents this request from continuing.",
                    Some(body),
                )
            } else if notice.is_some() {
                body.split_once('\n')
                    .map_or((body, None), |(first, rest)| (first, Some(rest)))
            } else {
                (body, None)
            };
        let mut content = div().w_full().min_w_0().flex().flex_col().when(
            notice.and_then(|n| n.reset_at).is_none()
                || !matches!(notice_kind, StatusKind::Warning),
            |row| row.child(literal_notice_text("session-notice-body", summary)),
        );
        if let Some(reset) = notice.and_then(|n| n.reset_at) {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs() as i64;
            let seconds = reset.saturating_sub(now).max(0);
            let reset_text = if seconds == 0 {
                "The reported reset time has passed.".to_owned()
            } else if seconds < 60 {
                "Usage resets in less than a minute.".to_owned()
            } else if seconds <= 60 {
                "Usage resets in a minute.".to_owned()
            } else if seconds < 3600 {
                format!("Usage resets in {} minutes.", (seconds + 59) / 60)
            } else if seconds == 3600 {
                "Usage resets in about an hour.".to_owned()
            } else {
                format!("Usage resets in about {} hours.", (seconds + 3599) / 3600)
            };
            content = content.child(
                div()
                    .text_size(rpx(TEXT_SMALL))
                    .text_color(c::FG_DIM())
                    .child(reset_text),
            );
        }
        let copy_body = body.to_owned();
        let mut actions = Vec::new();
        if unavailable {
            actions.push(
                crate::views::components::notice_action(
                    "notice-model",
                    "Choose model",
                    true,
                    window,
                    cx,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_menu(super::ComposerMenu::Model, window, cx);
                }))
                .into_any_element(),
            );
        }
        let copy = crate::views::components::notice_action(
            "session-notice-copy",
            "Copy message",
            false,
            window,
            cx,
        )
        .debug_selector(|| "session-notice-copy".into())
        .on_click(move |_, _, cx| {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy_body.clone()));
        });
        let lower = body.to_ascii_lowercase();
        if [
            "sign in",
            "login",
            "log in",
            "not logged",
            "authentication",
            "unauthorized",
            "oauth",
        ]
        .iter()
        .any(|word| lower.contains(word))
        {
            let provider = state.saved.provider;
            let cwd = state.saved.cwd.clone();
            let args = state.saved.config_args.clone();
            actions.push(
                crate::views::components::notice_action(
                    "session-connections",
                    "Sign in",
                    true,
                    window,
                    cx,
                )
                .on_click(cx.listener(move |_, _, window, cx| {
                    cx.emit(CodexViewEvent::OpenConnections(
                        provider,
                        cwd.clone(),
                        args.clone(),
                        window.focused(cx),
                    ));
                }))
                .into_any_element(),
            );
        }
        if disconnected {
            actions.push(
                crate::views::components::notice_action(
                    "codex-reconnect",
                    "Reconnect",
                    true,
                    window,
                    cx,
                )
                .debug_selector(|| "codex-reconnect".into())
                .on_click(cx.listener(|this, _, _, cx| {
                    if this.session.read(cx).state.status == codex::Status::Disconnected {
                        if this.remote.is_some() {
                            this.session_command(crate::remote::SessionCommand::Reconnect, cx);
                            return;
                        }
                        this.session
                            .update(cx, |session, cx| session.send(Action::Reconnect, cx));
                    }
                }))
                .into_any_element(),
            );
        } else if let Some(url) = notice.and_then(|n| n.usage_url) {
            actions.push(
                crate::views::components::notice_action(
                    "session-notice-usage",
                    "Manage usage",
                    true,
                    window,
                    cx,
                )
                .on_click(move |_, _, cx| cx.open_url(url))
                .into_any_element(),
            );
        }
        if details.is_some() {
            actions.push(
                crate::views::components::notice_action(
                    "session-notice-details",
                    if expanded {
                        "Hide details"
                    } else {
                        "Show details"
                    },
                    false,
                    window,
                    cx,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    if !this.expanded.remove("session-notice-details") {
                        this.expanded.insert("session-notice-details".into());
                    }
                    cx.notify();
                }))
                .into_any_element(),
            );
        }
        if actions.is_empty() || expanded || details.is_none() && body.contains('\n') {
            actions.push(copy.into_any_element());
        }
        if expanded {
            if let Some(details) = details {
                content = content.child(
                    div()
                        .id("session-notice-diagnostic-scroll")
                        .max_h(rpx(TOOL_DETAIL_MAX_H))
                        .overflow_y_scroll()
                        .child(literal_notice_text("session-notice-diagnostic", details)),
                );
            }
        }
        Some(
            status::notice_row(
                "codex-error".into(),
                notice_kind,
                title.into(),
                (!disconnected || body != "The session is disconnected.")
                    .then(|| content.into_any_element()),
                actions,
                status::NoticeLayout::Adaptive,
                cx,
            )
            .into_any_element(),
        )
    }
    pub(super) fn render_provider_notices(
        &mut self,
        index: usize,
        end: usize,
        state: &codex::Snapshot,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let notices = &state.saved.items[index..end];
        let key = format!(
            "provider-notices:{}:{}",
            state.saved.thread_id.as_deref().unwrap_or_default(),
            notices[0]["id"]
                .as_str()
                .map_or_else(|| index.to_string(), str::to_owned)
        );
        let expanded = self.expanded.contains(&key);
        let tools = ToolWarnings::from_notices(notices);
        let label = if let Some(tools) = &tools {
            tools.label()
        } else if notices.len() == 1 {
            notices[0]["title"]
                .as_str()
                .unwrap_or("Provider warning")
                .to_owned()
        } else {
            format!("{} provider warnings", notices.len())
        };
        let focus = self
            .ensure_message_focus(&key, window, cx)
            .tab_stop(true)
            .tab_index(0);
        let keyboard_key = key.clone();
        let pointer_key = key.clone();
        let toggle =
            super::super::components::inline_disclosure("provider-notice-toggle", label.clone())
                .id(("provider-notice-toggle", index))
                .debug_selector(move || format!("provider-notice-toggle-{index}"))
                .track_focus(&focus)
                .tab_index(0)
                .aria_expanded(expanded)
                .h_auto()
                .min_h(rpx(CHROME_CONTROL_H))
                .justify_start()
                .gap(rpx(SPACE_SM))
                .text_size(rpx(TEXT_SMALL))
                .text_color(c::FG_DIM())
                .focus_visible(|style| style.bg(c::BG_HOVER()))
                .child(crate::icons::icon(
                    if expanded { "chev-down" } else { "chev-right" },
                    ICON_SM,
                    c::FG_DIM(),
                ))
                .child(crate::icons::icon("message-warning", ICON_MD, c::AMBER()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(label)
                        .when(tools.is_some(), |text| {
                            text.text_size(rpx(TEXT_BODY))
                                .font_weight(FontWeight::MEDIUM)
                        }),
                )
                .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, _, cx| {
                    if action_key(event) {
                        this.toggle_expansion(&keyboard_key, cx);
                        cx.stop_propagation();
                    }
                }))
                .on_click(cx.listener(move |this, _, window, cx| {
                    focus.focus(window, cx);
                    this.toggle_expansion(&pointer_key, cx);
                }));
        let mut group = div()
            .id(("provider-notice", index))
            .debug_selector(move || format!("provider-notice-{index}"))
            .w_full()
            .max_w(rpx(CHAT_MAX_W))
            .min_w_0()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(rpx(SPACE_LG));
        if tools.is_some() {
            let action_focus = self.ensure_message_focus(&format!("{key}:connections"), window, cx);
            let provider = state.saved.provider;
            let cwd = state.saved.cwd.clone();
            let args = state.saved.config_args.clone();
            group = group.child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_start()
                    .gap_y(rpx(SPACE_LG))
                    .child(
                        div()
                            .flex_1()
                            .flex_basis(rpx(TOOL_WARNING_COPY_BASIS))
                            .min_w_0()
                            .max_w_full()
                            .child(toggle.w_full())
                            .child(
                                div()
                                    .pl(rpx(TOOL_WARNING_INSET))
                                    .text_size(rpx(TEXT_SMALL))
                                    .text_color(c::FG_DIM())
                                    .child("The agent can keep working without these tools."),
                            ),
                    )
                    .child(
                        div().ml(rpx(TOOL_WARNING_INSET)).flex_none().child(
                            super::super::components::transcript_action(
                                ("provider-connections", index),
                                "Open Connections",
                                false,
                                window,
                                cx,
                            )
                            .with_focus_handle(action_focus.clone())
                            .icon(
                                gpui_component::Icon::default()
                                    .path("icons/cog.svg")
                                    .size(rpx(ICON_SM)),
                            )
                            .debug_selector(move || format!("provider-connections-{index}"))
                            .on_click(cx.listener(
                                move |_, _, window, cx| {
                                    action_focus.focus(window, cx);
                                    cx.emit(CodexViewEvent::OpenConnections(
                                        provider,
                                        cwd.clone(),
                                        args.clone(),
                                        Some(action_focus.clone()),
                                    ));
                                },
                            )),
                        ),
                    ),
            );
        } else {
            group = group.child(toggle.w_full());
        }
        // Expansion is immediate input feedback, matching the transcript tool disclosures.
        // Keep literal details intact and show identical recovery text once per group.
        if expanded {
            let mut details = div()
                .w_full()
                .min_w_0()
                .pl(rpx(if tools.is_some() {
                    TOOL_WARNING_INSET
                } else {
                    ICON_MD + SPACE_LG
                }))
                .flex()
                .flex_col()
                .gap(rpx(SPACE_LG));
            if let Some(tools) = &tools {
                let scroll = window
                    .use_keyed_state(
                        gpui::SharedString::from(format!("{key}:scroll")),
                        cx,
                        |_, _| ScrollHandle::new(),
                    )
                    .read(cx)
                    .clone();
                let mut list = div()
                    .id(("affected-tools", index))
                    .debug_selector(move || format!("affected-tools-{index}"))
                    .role(gpui::Role::Group)
                    .aria_label("Affected tools")
                    .max_h(rpx(TOOL_WARNING_LIST_MAX_H))
                    .overflow_y_scroll()
                    .track_scroll(&scroll)
                    .rounded(rpx(RADIUS_CONTROL))
                    .tab_index(0)
                    .focus_visible(|style| style.bg(c::BG_HOVER()))
                    .on_key_down(move |event: &gpui::KeyDownEvent, window, cx| {
                        let line = rpx(SPACE_3XL).to_pixels(window.rem_size());
                        let page = scroll.bounds().size.height;
                        let mut offset = scroll.offset();
                        offset.y += match event.keystroke.key.as_str() {
                            "up" => line,
                            "down" => -line,
                            "pageup" => page,
                            "pagedown" => -page,
                            _ => return,
                        };
                        scroll.set_offset(offset);
                        window.refresh();
                        cx.stop_propagation();
                    });
                for &(name, sign_in) in &tools.servers {
                    list = list.child(
                        div()
                            .flex()
                            .items_start()
                            .justify_between()
                            .gap(rpx(SPACE_LG))
                            .py(rpx(SPACE_SM))
                            .border_b_1()
                            .border_color(c::BORDER_SOFT())
                            .child(div().min_w_0().text_color(c::FG()).child(name.to_owned()))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .text_size(rpx(TEXT_MICRO))
                                    .text_color(c::FG_DIM())
                                    .child(if sign_in {
                                        "Sign-in required"
                                    } else {
                                        "Unavailable"
                                    }),
                            ),
                    );
                }
                details =
                    details
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(rpx(SPACE_SM))
                                .border_t_1()
                                .border_color(c::BORDER_SOFT())
                                .pt(rpx(SPACE_LG))
                                .text_size(rpx(TEXT_SMALL))
                                .child(
                                    div()
                                        .flex()
                                        .justify_between()
                                        .text_size(rpx(TEXT_MICRO))
                                        .text_color(c::FG_DIM())
                                        .child("Affected tools")
                                        .child(tools.servers.len().to_string()),
                                )
                                .child(list)
                                .when(tools.sign_in_count > 0, |summary| {
                                    summary.child(
                                div()
                                    .pt(rpx(SPACE_XS))
                                    .text_size(rpx(TEXT_MICRO))
                                    .text_color(c::FG_DIM())
                                    .child("After signing in, reconnect when the agent finishes."),
                            )
                                }),
                        )
                        .child(
                            div()
                                .text_size(rpx(TEXT_MICRO))
                                .text_color(c::FG_DIM())
                                .child("Provider diagnostics"),
                        );
            }
            let shared_text = notices
                .iter()
                .all(|notice| notice["text"] == notices[0]["text"]);
            for (offset, notice) in notices.iter().enumerate() {
                let item_index = index + offset;
                if tools.is_none() || !shared_text {
                    details = details.child(
                        div().w_full().min_w_0().text_size(rpx(TEXT_SMALL)).child(
                            notice["title"]
                                .as_str()
                                .unwrap_or("Provider warning")
                                .to_owned(),
                        ),
                    );
                }
                if !shared_text || offset + 1 == notices.len() {
                    details = details.child(literal_notice_text(
                        gpui::SharedString::from(format!("provider-notice-text-{item_index}")),
                        notice["text"].as_str().unwrap_or_default(),
                    ));
                }
            }
            group = group.child(details);
        }
        group.into_any_element()
    }
}
