//! Session-owned, read-only child activity preview.
use super::checkout_panel::{checkout_agent_presentation, checkout_agent_row, AgentPeek};
use super::*;
const PEEK_WIDTH: f32 = 360.;
const PEEK_HEIGHT: f32 = 360.;
const COMMAND_PREVIEW_MAX_HEIGHT: f32 = 54.;
pub(in crate::views) const HOVER_INTENT: Duration = Duration::from_millis(220);
pub(in crate::views) const HOVER_GRACE: Duration = Duration::from_millis(260);

impl Sidebar {
    pub(super) fn selected_session_has_agents(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(Selection::Session(id)) = self.selection else {
            self.checkout_panel.agent_observer = None;
            return false;
        };
        let session = self.runtime.read(cx).registry.read(cx).codex(id).cloned();
        let Some(session) = session else {
            self.checkout_panel.agent_observer = None;
            return false;
        };
        if self
            .checkout_panel
            .agent_observer
            .as_ref()
            .is_none_or(|(owner, _)| *owner != session.entity_id())
        {
            let observer = cx.observe(&session, |_, _, cx| cx.notify());
            self.checkout_panel.agent_observer = Some((session.entity_id(), observer));
        }
        session
            .read(cx)
            .state
            .saved
            .work_periods
            .iter()
            .any(|period| !period.subagents.is_empty())
    }

    pub(super) fn dismiss_agent_peek(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.checkout_panel.peek_task = None;
        self.checkout_panel.peek_hover_target = None;
        if let Some(peek) = self.checkout_panel.peek.as_mut() {
            if peek.closing {
                return;
            }
            peek.closing = true;
            if peek.focus.contains_focused(window, cx) {
                if let Some(source) = self.checkout_panel.agent_focus.get(&peek.child) {
                    source.focus(window, cx);
                }
            }
            self.checkout_panel.peek_presence.set(false, cx);
            if cx.reduce_motion() {
                self.checkout_panel.peek = None;
            } else {
                let duration = self.checkout_panel.peek_presence.transition_duration();
                self.checkout_panel.peek_close_task = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(duration).await;
                    let _ = this.update(cx, |this, cx| {
                        this.checkout_panel.peek = None;
                        cx.notify();
                    });
                }));
            }
        }
        cx.notify();
    }

    pub(super) fn open_agent_peek(
        &mut self,
        session: SessionId,
        child: String,
        explicit: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dismiss_branch_peek(window, cx);
        self.dismiss_script_peek(window, cx);
        self.checkout_panel.peek_task = None;
        if self.confirmation_open()
            || self.menu.is_some()
            || self.project_panel.is_some()
            || self
                .settings_panel
                .as_ref()
                .is_some_and(|panel| panel.read(cx).is_open())
        {
            return;
        }
        self.checkout_panel.peek_close_task = None;
        if self.checkout_panel.peek.is_none() {
            self.checkout_panel.peek_presence = motion::Presence::fast();
        }
        self.checkout_panel.peek_presence.set(true, cx);
        let focus = cx.focus_handle();
        if explicit {
            crate::platform::inline_html::NativeDocument::focus_host(window);
            focus.focus(window, cx);
        }
        let Some(owner) = self
            .runtime
            .read(cx)
            .registry
            .read(cx)
            .codex(session)
            .cloned()
        else {
            return;
        };
        let preview_child = child.clone();
        let transcript = cx.new(|cx| {
            super::super::codex_view::CodexView::child_preview(owner, preview_child, window, cx)
        });
        let tick = cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            if !this
                .update(cx, |this, cx| {
                    cx.notify();
                    this.checkout_panel.peek.is_some()
                })
                .unwrap_or(false)
            {
                break;
            }
        });
        self.checkout_panel.peek = Some(AgentPeek {
            session,
            child,
            explicit,
            closing: false,
            focus,
            transcript,
            _tick: tick,
        });
        cx.notify();
    }

    pub(super) fn agent_peek_hover(
        &mut self,
        session: SessionId,
        child: String,
        hovered: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // GPUI can deliver the next row's enter before the old row (or preview)
        // leaves. An old source must not cancel the new source's intent timer.
        if !hovered
            && self
                .checkout_panel
                .peek_hover_target
                .as_ref()
                .is_some_and(|(owner, target)| *owner != session || *target != child)
        {
            return;
        }
        self.checkout_panel.peek_hover_target = hovered.then(|| (session, child.clone()));
        self.checkout_panel.peek_task = None;
        if self
            .checkout_panel
            .peek
            .as_ref()
            .is_some_and(|peek| peek.explicit)
        {
            return;
        }
        self.checkout_panel.peek_task = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(if hovered { HOVER_INTENT } else { HOVER_GRACE })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.selection != Some(Selection::Session(session)) {
                    return;
                }
                if hovered {
                    this.open_agent_peek(session, child, false, window, cx);
                } else {
                    this.dismiss_agent_peek(window, cx);
                }
            });
        }));
    }

    pub(super) fn agent_peek_row(
        &mut self,
        session: SessionId,
        agent: &grove_core::codex::Subagent,
        provider: &'static str,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let focus = self
            .checkout_panel
            .agent_focus
            .entry(agent.id.clone())
            .or_insert_with(|| cx.focus_handle())
            .clone();
        let bounds = self
            .checkout_panel
            .agent_bounds
            .entry(agent.id.clone())
            .or_default()
            .clone();
        let hover_child = agent.id.clone();
        let click_child = agent.id.clone();
        let key_child = agent.id.clone();
        checkout_agent_row(agent, provider, cx)
            .role(gpui::Role::Button)
            .aria_expanded(self.checkout_panel.peek.as_ref().is_some_and(|peek| {
                !peek.closing && peek.session == session && peek.child == agent.id
            }))
            .debug_selector({
                let id = agent.id.clone();
                move || format!("checkout-agent-{id}")
            })
            .track_focus(&focus)
            .relative()
            .cursor_pointer()
            .child(
                gpui::canvas(move |rect, _, _| bounds.set(rect), |_, (), _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                this.agent_peek_hover(session, hover_child.clone(), *hovered, window, cx);
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_agent_peek(session, click_child.clone(), true, window, cx);
            }))
            .on_key_down(
                cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        this.dismiss_agent_peek(window, cx);
                        cx.stop_propagation();
                    }
                    if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                        this.open_agent_peek(session, key_child.clone(), true, window, cx);
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                }),
            )
    }

    pub(super) fn render_agent_peek(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let peek = self.checkout_panel.peek.as_ref()?;
        if self.selection != Some(Selection::Session(peek.session))
            || !self.checkout_panel.agents_visible
        {
            self.checkout_panel.peek = None;
            self.checkout_panel.peek_task = None;
            self.checkout_panel.peek_hover_target = None;
            return None;
        }
        if peek.closing && cx.reduce_motion() {
            self.checkout_panel.peek = None;
            return None;
        }
        let closing = peek.closing;
        let child = peek.child.clone();
        let session_id = peek.session;
        let session = self
            .runtime
            .read(cx)
            .registry
            .read(cx)
            .codex(session_id)
            .cloned();
        let Some(session) = session else {
            self.checkout_panel.peek = None;
            self.checkout_panel.peek_task = None;
            self.checkout_panel.peek_hover_target = None;
            return None;
        };
        let state = &session.read(cx).state;
        let agent = state
            .saved
            .work_periods
            .iter()
            .rev()
            .flat_map(|period| period.subagents.iter())
            .find(|agent| agent.id == child)
            .cloned();
        let Some(agent) = agent else {
            self.checkout_panel.peek = None;
            self.checkout_panel.peek_task = None;
            self.checkout_panel.peek_hover_target = None;
            return None;
        };
        let focus = peek.focus.clone();
        let transcript = peek.transcript.clone();
        let source = self.checkout_panel.agent_bounds.get(&child)?.get();
        // The transcript excludes the dock/composer; use its measured rectangle,
        // never a viewport fraction, to keep previews inside the conversation.
        let pane = self
            .codex_views
            .get(&session_id)?
            .read(cx)
            .transcript_bounds
            .get();
        ChildPanel {
            agent,
            transcript,
            focus,
            source,
            pane,
            closing,
        }
        .render(state, Some(&self.checkout_panel.peek_presence), window, cx)
    }
}

pub(in crate::views) trait PreviewOwner: Sized + 'static {
    fn close_preview(&mut self, window: &mut Window, cx: &mut Context<Self>);
    fn preview_hover(&mut self, hovered: &bool, window: &mut Window, cx: &mut Context<Self>);
}

impl PreviewOwner for Sidebar {
    fn close_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dismiss_agent_peek(window, cx);
    }
    fn preview_hover(&mut self, hovered: &bool, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .checkout_panel
            .peek
            .as_ref()
            .is_some_and(|peek| peek.closing)
        {
            return;
        }
        if *hovered {
            self.checkout_panel.peek_task = None;
        } else if let Some(peek) = &self.checkout_panel.peek {
            self.agent_peek_hover(peek.session, peek.child.clone(), false, window, cx);
        }
    }
}

pub(in crate::views) struct ChildPanel {
    pub agent: grove_core::codex::Subagent,
    pub transcript: Entity<super::super::codex_view::CodexView>,
    pub focus: FocusHandle,
    pub source: gpui::Bounds<gpui::Pixels>,
    pub pane: gpui::Bounds<gpui::Pixels>,
    pub closing: bool,
}
impl ChildPanel {
    pub(in crate::views) fn render<T: PreviewOwner>(
        self,
        state: &grove_core::codex::Snapshot,
        presence: Option<&motion::Presence>,
        window: &Window,
        cx: &Context<T>,
    ) -> Option<AnyElement> {
        let Self {
            agent,
            transcript,
            focus,
            source,
            pane,
            closing,
        } = self;
        let child = agent.id.clone();
        let margin = rpx(SPACE_LG).to_pixels(window.rem_size());
        let activity = state.subagent_activity.get(&child).cloned();
        let provider = if state.saved.provider == grove_core::codex::Provider::Claude {
            "Claude"
        } else {
            "Codex"
        };
        let presentation = checkout_agent_presentation(&agent);
        if pane.size.width <= margin * 2. || pane.size.height <= margin * 2. {
            return None;
        }
        let height = rpx(PEEK_HEIGHT)
            .to_pixels(window.rem_size())
            .min(pane.size.height - margin * 2.);
        let width = rpx(PEEK_WIDTH)
            .to_pixels(window.rem_size())
            .min(pane.size.width - margin * 2.);
        let y = source
            .top()
            .min(pane.bottom() - height - margin)
            .max(pane.top() + margin);
        let right = (source.left() - margin)
            .max(pane.left() + width + margin)
            .min(pane.right() - margin);
        let mut content = div()
            .id("agent-peek")
            .debug_selector(|| "agent-peek".into())
            .role(gpui::Role::Dialog)
            .aria_label(format!(
                "{provider} · {}{} · {} activity preview",
                presentation.name,
                agent
                    .role
                    .as_ref()
                    .map_or(String::new(), |role| format!(" · {role}")),
                presentation.status
            ))
            .when(!closing, |panel| panel.track_focus(&focus).tab_index(0))
            .when(!closing, gpui::InteractiveElement::occlude)
            .w(width)
            .h(height)
            .overflow_hidden()
            .p(rpx(SPACE_3XL))
            .flex()
            .flex_col()
            .gap(rpx(SPACE_LG))
            .rounded(rpx(RADIUS_PANEL))
            .border_1()
            .border_color(c::BORDER_SOFT())
            .bg(c::SURFACE_RAISED())
            .text_size(rpx(TEXT_SMALL))
            .text_color(c::FG())
            .on_hover(cx.listener(|this, hovered: &bool, window, cx| {
                this.preview_hover(hovered, window, cx);
            }))
            .on_mouse_down_out(cx.listener(|this, _, window, cx| this.close_preview(window, cx)))
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    this.close_preview(window, cx);
                    cx.stop_propagation();
                }
            }))
            .child(
                super::super::components::content_header()
                    .items_start()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(rpx(SPACE_XS))
                            .child(
                                div()
                                    .min_w_0()
                                    .flex()
                                    .items_center()
                                    .gap(rpx(SPACE_SM))
                                    .text_size(rpx(TEXT_MICRO))
                                    .text_color(c::FG_DIM())
                                    .child(div().flex_shrink_0().child(icon(
                                        state.saved.provider.agent().icon_name(),
                                        ICON_SM,
                                        c::FG(),
                                    )))
                                    .when_some(agent.role.as_ref(), |row, role| {
                                        row.child(div().min_w_0().truncate().child(role.clone()))
                                    }),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .flex()
                                    .items_center()
                                    .gap(rpx(SPACE_MD))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .font_weight(gpui::FontWeight::SEMIBOLD)
                                            .child(presentation.name.clone()),
                                    )
                                    .child(
                                        super::super::status::label(
                                            format!("agent-preview-status-{}", agent.id),
                                            super::super::status::session_kind(presentation.status),
                                            presentation.status,
                                            ICON_SM,
                                            cx,
                                        )
                                        .items_center()
                                        .flex_shrink_0(),
                                    ),
                            ),
                    )
                    .child(
                        super::super::components::header_control_with_label_tooltip(
                            "agent-peek-close",
                            "Close preview",
                        )
                        .debug_selector(|| "agent-peek-close".into())
                        .tab_index(0)
                        .focus_visible(|style| style.bg(c::BG_HOVER()))
                        .child(icon("close", ICON_SM, c::FG_DIM()))
                        .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                            if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                                this.close_preview(window, cx);
                                window.prevent_default();
                                cx.stop_propagation();
                            }
                        }))
                        .on_click(
                            cx.listener(|this, _, window, cx| this.close_preview(window, cx)),
                        ),
                    ),
            );

        let (freshness, empty_message) = child_transcript_labels(state, &child);
        if let Some(activity) = &activity {
            if activity.refresh_error {
                content = content.child(div().text_color(c::FG_DIM()).child(
                    super::super::status::label(
                        "child-refresh-error",
                        super::super::status::StatusKind::Warning,
                        "Child activity could not be refreshed",
                        ICON_SM,
                        cx,
                    ),
                ));
            } else if activity.refreshing {
                content = content.child(div().text_color(c::FG_DIM()).child(
                    super::super::status::label(
                        "child-refreshing",
                        super::super::status::StatusKind::Working,
                        "Refreshing child activity…",
                        ICON_SM,
                        cx,
                    ),
                ));
            }
        }
        if let Some(task) = &agent.task {
            content = content.child(
                div()
                    .flex_shrink_0()
                    .text_color(c::FG_DIM())
                    .child(task.clone()),
            );
        }
        if presentation.is_command {
            content = content.child(
                div()
                    .id("agent-peek-command")
                    .max_h(rpx(COMMAND_PREVIEW_MAX_HEIGHT))
                    .flex_shrink_0()
                    .overflow_y_scroll()
                    .font_family(crate::fonts::MONO_FAMILY)
                    .text_size(rpx(TEXT_SMALL))
                    .child(agent.activity.clone()),
            );
        }
        if let Some(empty_message) = empty_message {
            content = content.child(
                div()
                    .debug_selector(|| "agent-peek-empty".into())
                    .text_color(c::FG_DIM())
                    .child(empty_message),
            );
        }
        content = content
            .child(
                div()
                    .id("agent-peek-body")
                    .min_h_0()
                    .flex_1()
                    .child(transcript),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(rpx(TEXT_MICRO))
                    .text_color(c::FG_DIM())
                    .debug_selector(|| "agent-peek-freshness".into())
                    .child(freshness),
            );
        // Measure after anchoring, pixel rounding and window clamping. All
        // prepaint callbacks finish before any native HTML surface is painted.
        content = content.relative().when(closing, |panel| {
            panel.child(
                div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .capture_any_mouse_down(|_, _, cx| cx.stop_propagation())
                    .capture_any_mouse_up(|_, _, cx| cx.stop_propagation()),
            )
        });
        // The borderless wrapper measures the full panel, including its hairline
        // border; a canvas inside the bordered panel measures only its padding box.
        let panel = div()
            .relative()
            .w(width)
            .h(height)
            .child(
                gpui::canvas(
                    |bounds, _, cx| {
                        super::super::inline_html::exclude_native_html(Some(bounds), cx);
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(content);
        Some(
            gpui::deferred(
                gpui::anchored()
                    .position_mode(gpui::AnchoredPositionMode::Window)
                    .anchor(gpui::Anchor::TopRight)
                    .position(gpui::point(right, y))
                    .snap_to_window_with_margin(margin)
                    .child(if let Some(presence) = presence {
                        presence.render(panel, "agent-peek-presence", cx)
                    } else {
                        panel.into_any_element()
                    }),
            )
            .into_any_element(),
        )
    }
}

/// Historical retention and live receipt are distinct states; a restored record
/// has no meaningful monotonic observation timestamp from the previous process.
pub(super) fn child_transcript_labels(
    state: &grove_core::codex::Snapshot,
    child: &str,
) -> (String, Option<&'static str>) {
    use grove_core::codex::SubagentTranscriptAvailability;
    let activity = state.subagent_activity.get(child);
    let availability = state.subagent_transcript_availability(child);
    let freshness = activity
        .and_then(|activity| {
            activity.observed_at.map(|observed| {
                format!(
                    "Observed {}s ago · {} messages and tool calls",
                    observed.elapsed().as_secs(),
                    activity.items.len()
                )
            })
        })
        .unwrap_or_else(|| match availability {
            SubagentTranscriptAvailability::Restored => {
                "Saved child transcript · observation time unavailable".into()
            }
            _ => "Observation time unavailable".into(),
        });
    let empty = activity
        .is_none_or(|activity| activity.items.is_empty())
        .then(|| {
            if state.subagent_activity_evicted.contains(child) {
                "Child transcript is no longer retained"
            } else if availability == SubagentTranscriptAvailability::Unavailable {
                "Historical child messages are unavailable"
            } else {
                "No child messages received yet"
            }
        });
    (freshness, empty)
}

#[cfg(test)]
mod tests {
    use super::child_transcript_labels;
    use grove_core::codex::{
        Provider, SavedSession, Snapshot, Subagent, SubagentActivity, SubagentStatus, WorkPeriod,
    };

    #[test]
    fn codex_and_claude_preview_distinguish_live_waiting_from_restored_history() {
        for provider in [Provider::Codex, Provider::Claude] {
            let saved: SavedSession = serde_json::from_value(serde_json::json!({
                "key":"peek", "project":"test", "cwd":"/tmp", "label":"test",
                "roots":[], "thread_id":"parent", "items":[]
            }))
            .unwrap();
            let mut live = Snapshot::new(saved);
            live.saved.provider = provider;
            live.saved.work_periods.push(WorkPeriod {
                start_item: 0,
                end_item: None,
                duration_ms: None,
                subagents: vec![Subagent {
                    id: "child".into(),
                    name: "Reviewer".into(),
                    role: None,
                    task: Some("Inspect source".into()),
                    activity: String::new(),
                    status: SubagentStatus::Working,
                }],
            });
            assert_eq!(
                child_transcript_labels(&live, "child").1,
                Some("No child messages received yet")
            );
            // Saving the roster alone does not retain its child transcript.
            let restored = Snapshot::new(live.saved.clone());
            assert_eq!(
                child_transcript_labels(&restored, "child").1,
                Some("Historical child messages are unavailable")
            );
            let mut activity = SubagentActivity::default();
            activity.items = vec![
                serde_json::json!({"id":"reply", "type":"agentMessage", "text":"Found the issue"}),
            ]
            .into();
            live.subagent_activity.insert("child".into(), activity);
            let (freshness, empty) = child_transcript_labels(&live, "child");
            assert_eq!(empty, None);
            assert_eq!(
                freshness,
                "Saved child transcript · observation time unavailable"
            );
            live.subagent_activity.get_mut("child").unwrap().observed_at =
                Some(std::time::Instant::now());
            assert!(child_transcript_labels(&live, "child")
                .0
                .starts_with("Observed 0s ago · 1 messages and tool calls"));
            live.subagent_activity.clear();
            live.subagent_activity_evicted.insert("child".into());
            assert_eq!(
                child_transcript_labels(&live, "child").1,
                Some("Child transcript is no longer retained")
            );
        }
    }
}
