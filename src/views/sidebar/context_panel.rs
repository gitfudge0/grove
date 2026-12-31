//! Selected-session context occupancy and provider allowances.
use super::*;
use crate::views::components::form_action;
use gpui_component::Disableable;
use grove_core::provider::{self, ContextMeasurement, Provider, Status};

use crate::views::session_pane::usage::{self, WARNING_PERCENT};

const REFRESH_W: f32 = 28.;
#[derive(Default)]
pub(super) struct ContextPanel {
    observer: Option<(gpui::EntityId, gpui::Subscription)>,
    measured: HashMap<SessionId, (gpui::EntityId, u64)>,
    feedback: super::action_feedback::Feedbacks,
    expiry: HashMap<SessionId, gpui::Task<()>>,
}

fn text(value: impl Into<SharedString>) -> Div {
    div()
        .text_size(rpx(TEXT_SMALL))
        .text_color(c::FG_DIM())
        .child(value.into())
}
impl Sidebar {
    pub(super) fn render_context_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.dashboard_open {
            self.context_panel.observer = None;
            return None;
        }
        let Some(Selection::Session(id) | Selection::Home(id)) = self.selection else {
            self.context_panel.observer = None;
            return None;
        };
        let session = self.runtime.read(cx).registry.read(cx).codex(id).cloned();
        let Some(session) = session else {
            self.context_panel.observer = None;
            return None;
        };
        if self
            .context_panel
            .observer
            .as_ref()
            .is_none_or(|(owner, _)| *owner != session.entity_id())
        {
            self.context_panel.observer = Some((
                session.entity_id(),
                cx.observe(&session, |_, _, cx| cx.notify()),
            ));
        }
        let has_transport = session.read(cx).has_transport();
        let state = session.read(cx).state.shared();
        // Provider events update occupancy during work. Count full Claude categories only
        // once per new idle generation; idle time/redraws alone never poll the counter API.
        let generation = (session.entity_id(), state.context_measurement_revision());
        if has_transport
            && state.saved.provider == Provider::Claude
            && matches!(state.status, Status::Idle | Status::Done)
            && !state.compacting
            && !state.reconnecting
            && !state.context_query_pending
            && (!state.context_measurement_live
                || state
                    .saved
                    .context_details
                    .as_ref()
                    .is_none_or(|details| details.source == ContextMeasurement::ProviderUsage))
            && self.context_panel.measured.get(&id) != Some(&generation)
        {
            self.context_panel.measured.insert(id, generation);
            let target = session.clone();
            cx.defer(move |cx| {
                target.update(cx, |session, cx| {
                    session.send(provider::Action::RefreshContext, cx);
                });
            });
        }
        let usage = state.saved.context.filter(|u| u.window > 0);
        let details = state.saved.context_details.as_ref();
        let disconnected =
            matches!(state.status, Status::Disconnected | Status::Starting) || state.reconnecting;
        let mut panel = div()
            .flex_shrink_0()
            .id("session-context")
            .debug_selector(|| "session-context".into())
            .w_full()
            .min_w_0()
            .h_auto()
            .flex()
            .flex_col()
            .p(rpx(SPACE_3XL))
            .gap(rpx(SPACE_LG));
        let title = if state.compacting {
            "Compacting context"
        } else {
            "Context"
        };
        let mut header = div()
            .debug_selector(|| "session-context-header".into())
            .flex()
            .w_full()
            .items_center()
            .gap(rpx(SPACE_LG))
            .child(icon("chart-pie", ICON_MD, c::FG_DIM()).flex_shrink_0())
            .child(
                div()
                    .min_w_0()
                    .text_size(rpx(TEXT_SMALL))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(title),
            );
        if state.saved.provider == Provider::Claude {
            let owner = format!("context-{}-{:?}", id.raw(), session.entity_id());
            let previous = self.context_panel.feedback.get(&owner, "context");
            if state.context_query_pending
                && previous.as_ref().is_none_or(|f| f.completed.is_some())
            {
                self.context_panel
                    .feedback
                    .begin(&owner, "context", "Measuring context");
            } else if !state.context_query_pending {
                if let Some(previous) = previous.filter(|f| f.completed.is_none()) {
                    let success = state.context_query_error.is_none()
                        && state.context_measurement_live
                        && details.is_some_and(|d| d.source == ContextMeasurement::Full);
                    self.context_panel.feedback.finish(
                        &owner,
                        "context",
                        previous.token,
                        success.then_some("Context measured"),
                        Instant::now(),
                    );
                    if success {
                        self.context_panel.expiry.insert(
                            id,
                            cx.spawn(async |this, cx| {
                                cx.background_executor()
                                    .timer(super::action_feedback::LIFETIME)
                                    .await;
                                let _ = this.update(cx, |_, cx| cx.notify());
                            }),
                        );
                    }
                }
            }
            let feedback = self.context_panel.feedback.get(&owner, "context");
            let refresh_session = session.clone();
            header = header.child(
                form_action("context-refresh", "Refresh context", false, window, cx)
                    .debug_selector(|| "context-refresh".into())
                    .w(rpx(REFRESH_W))
                    .icon_only()
                    .disabled(
                        !has_transport
                            || disconnected
                            || state.context_query_pending
                            || state.compacting
                            || state.status.busy(),
                    )
                    .child(feedback.as_ref().map_or_else(
                        || icon("refresh", ICON_SM, c::FG_DIM()).into_any_element(),
                        |feedback| {
                            super::action_feedback::mark(
                                "context-refresh-feedback",
                                feedback,
                                ICON_SM,
                                cx,
                            )
                        },
                    ))
                    .tooltip("Measure context details")
                    .on_click(cx.listener(move |_, _, _, cx| {
                        refresh_session.update(cx, |session, cx| {
                            session.send(provider::Action::RefreshContext, cx);
                        });
                    })),
            );
        }
        if let Some(usage) = usage {
            header = header.child(
                div()
                    .ml_auto()
                    .flex_shrink_0()
                    .text_size(rpx(TEXT_SMALL))
                    .text_color(if usage.percent() >= WARNING_PERCENT {
                        c::AMBER()
                    } else {
                        c::FG()
                    })
                    .child(format!("{}% used", usage.percent())),
            );
        }
        panel = panel.child(header);
        let source = match details.map(|details| details.source) {
            Some(ContextMeasurement::Estimate) => "Estimated usage",
            None if usage.is_none() => "Waiting for measurement",
            _ => "",
        };
        panel = panel.child(usage::identity(&state));
        if !source.is_empty() && !disconnected && state.context_measurement_live {
            panel = panel.child(text(source));
        }
        if let Some(usage) = usage {
            panel = panel.child(usage::occupancy(usage));
        } else {
            panel = panel.child(text("Usage unavailable"));
        }
        if state.compacting {
            panel = panel.child(text(
                "Summarizing older conversation. Waiting for a new measurement.",
            ));
        } else if (usage.is_some() || details.is_some())
            && (disconnected || !state.context_measurement_live)
        {
            panel = panel.child(text("Last known usage. Reconnect to update."));
        }
        if let Some(error) = &state.context_query_error {
            panel = panel.child(text(format!("Could not measure details: {error}")));
        }
        panel = panel.children(usage::allowances(&state));
        Some(panel.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::AppContext as _;
    use grove_core::provider::{
        ContextCategory, ContextCategoryKind, ContextDetails, ContextEntry, ContextUsage,
        SavedSession,
    };
    use usage::context_model;

    fn attach(
        sidebar: &mut Sidebar,
        provider: Provider,
        cx: &mut Context<Sidebar>,
    ) -> (
        SessionId,
        Entity<crate::entities::codex_session::CodexSession>,
    ) {
        let registry = sidebar.runtime.read(cx).registry.clone();
        let id = registry.update(cx, |registry, _| {
            registry.insert_meta(String::new(), "/tmp".into(), provider.agent())
        });
        let mut saved = SavedSession::empty(
            format!("context-{}", id.raw()),
            provider,
            String::new(),
            "/tmp".into(),
        );
        saved.context = Some(ContextUsage {
            used: 128_000,
            window: 200_000,
        });
        if provider == Provider::Claude {
            saved.context_details = Some(ContextDetails {
                model: Some("claude-test-model".into()),
                measured_at: std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_secs(),
                source: ContextMeasurement::Full,
                categories: vec![
                    ContextCategory {
                        id: "messages".into(),
                        label: "Messages with a long category name".into(),
                        tokens: 94000,
                        kind: ContextCategoryKind::Used,
                        entries: vec![ContextEntry {
                            label: "Tool results".into(),
                            tokens: 68000,
                        }],
                    },
                    ContextCategory {
                        id: "memory_files".into(),
                        label: "Memory files".into(),
                        tokens: 6000,
                        kind: ContextCategoryKind::Used,
                        entries: vec![ContextEntry {
                            label: "/project/CLAUDE.md".into(),
                            tokens: 6000,
                        }],
                    },
                    ContextCategory {
                        id: "system_prompt".into(),
                        label: "System prompt".into(),
                        tokens: 12000,
                        kind: ContextCategoryKind::Used,
                        entries: vec![],
                    },
                    ContextCategory {
                        id: "system_tools".into(),
                        label: "System tools".into(),
                        tokens: 6000,
                        kind: ContextCategoryKind::Used,
                        entries: vec![],
                    },
                    ContextCategory {
                        id: "mcp_tools".into(),
                        label: "MCP tools".into(),
                        tokens: 6000,
                        kind: ContextCategoryKind::Used,
                        entries: vec![],
                    },
                    ContextCategory {
                        id: "mcp_instructions".into(),
                        label: "MCP instructions".into(),
                        tokens: 2000,
                        kind: ContextCategoryKind::Used,
                        entries: vec![],
                    },
                    ContextCategory {
                        id: "skills".into(),
                        label: "Skills".into(),
                        tokens: 1500,
                        kind: ContextCategoryKind::Used,
                        entries: vec![],
                    },
                    ContextCategory {
                        id: "custom_agents".into(),
                        label: "Agents".into(),
                        tokens: 500,
                        kind: ContextCategoryKind::Used,
                        entries: vec![],
                    },
                    ContextCategory {
                        id: "free_space".into(),
                        label: "Free space".into(),
                        tokens: 72000,
                        kind: ContextCategoryKind::Free,
                        entries: vec![],
                    },
                ],
                auto_compact_enabled: Some(true),
                auto_compact_threshold: None,
                accounting: None,
            });
        }
        if provider == Provider::Codex {
            let counters = provider::ContextTokenCounters {
                input_tokens: Some(120000),
                cached_input_tokens: Some(90000),
                cache_write_input_tokens: Some(0),
                output_tokens: Some(8000),
                reasoning_output_tokens: Some(2000),
                total_tokens: Some(128000),
            };
            saved.context_details = Some(ContextDetails {
                model: Some("codex-test-model".into()),
                measured_at: std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_secs(),
                source: ContextMeasurement::ProviderUsage,
                categories: Vec::new(),
                auto_compact_enabled: None,
                auto_compact_threshold: None,
                accounting: Some(provider::ContextTokenAccounting {
                    last: Some(counters),
                    total: Some(provider::ContextTokenCounters {
                        input_tokens: Some(240000),
                        cached_input_tokens: Some(180000),
                        output_tokens: Some(16000),
                        reasoning_output_tokens: Some(4000),
                        total_tokens: Some(256000),
                        ..counters
                    }),
                }),
            });
            saved.items.push(serde_json::json!({"id":"shell","type":"commandExecution","status":"completed","durationMs":1200}));
            saved.items.push(serde_json::json!({"id":"mcp","type":"mcpToolCall","server":"repository","tool":"search","status":"completed","durationMs":800}));
        }
        let session = cx.new(|cx| {
            use grove_core::account_usage::{AccountUsage, UsageStatus, UsageWindow};
            let mut session = crate::entities::codex_session::CodexSession::history(saved, cx);
            session.state.status = Status::Idle;
            session.state.context_measurement_live = true;
            session.state.account_usage = Some(AccountUsage {
                observed_at: grove_core::account_usage::now(),
                windows: [("5-hour", 82.), ("Weekly", 64.)]
                    .into_iter()
                    .map(|(name, remaining)| UsageWindow {
                        name: name.into(),
                        remaining_percent: Some(remaining),
                        resets_at: None,
                    })
                    .collect(),
                status: UsageStatus::Allowed,
            });
            session
        });
        registry.update(cx, |registry, _| {
            registry.attach_codex(id, session.clone(), provider::Handle::channel().0);
        });
        sidebar.selection = Some(Selection::Session(id));
        sidebar.dashboard_open = false;
        (id, session)
    }

    #[test]
    fn context_model_follows_codex_selection_without_relabeling_claude_measurements() {
        let mut state = provider::Snapshot::new(SavedSession::empty(
            "model-switch".into(),
            Provider::Codex,
            String::new(),
            "/tmp".into(),
        ));
        state.saved.context = Some(ContextUsage {
            used: 85000,
            window: 475000,
        });
        state.saved.context_details = Some(ContextDetails {
            model: Some("gpt-6.1-terra".into()),
            measured_at: 1,
            source: ContextMeasurement::ProviderUsage,
            categories: Vec::new(),
            accounting: None,
            auto_compact_enabled: None,
            auto_compact_threshold: None,
        });
        let measurement = state.saved.context_details.clone();
        let usage = state.saved.context;
        assert_eq!(context_model(&state), Some("gpt-6.1-terra"));
        state.resolved_model = Some("gpt-6.1-terra".into());
        state.model = Some("gpt-6.1-sol".into());
        assert_eq!(context_model(&state), Some("gpt-6.1-sol"));
        assert_eq!(state.saved.context_details, measurement);
        assert_eq!(state.saved.context, usage);
        state.model = None;
        state.resolved_model = Some("configured-model".into());
        assert_eq!(context_model(&state), Some("configured-model"));
        state.saved.provider = Provider::Claude;
        state.model = Some("sonnet".into());
        state.saved.context_details.as_mut().unwrap().model = Some("claude-sonnet-resolved".into());
        assert_eq!(context_model(&state), Some("claude-sonnet-resolved"));
        state.saved.context_details = None;
        assert_eq!(context_model(&state), None);
    }

    #[gpui::test]
    fn codex_and_claude_context_panel_follows_selected_session_without_breakdown(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_reduce_motion(true);
            cx.set_global(SettingsState::new(grove_core::storage::Store::default()));
            cx.set_global(crate::zoom::CurrentPtyDims::default());
            cx.set_global(crate::zoom::ZoomState::new(1.0));
        });
        let (sidebar, cx) = cx.add_window_view(|window, cx| {
            let runtime = cx.new(crate::runtime::Runtime::new);
            let mut sidebar = Sidebar::new(runtime, window, cx);
            sidebar.initial_selection_pending = false;
            attach(&mut sidebar, Provider::Claude, cx);
            sidebar
        });
        cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(1000.)));
        cx.run_until_parked();
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        let assert_context_layout = |cx: &mut gpui::VisualTestContext| {
            let heading = cx.debug_bounds("session-context-header").unwrap();
            let meter = cx.debug_bounds("session-context-meter").unwrap();
            let identity = cx.debug_bounds("session-context-identity").unwrap();
            let age = cx.debug_bounds("session-context-age").unwrap();
            assert!(identity.right() <= age.left() && age.bottom() <= meter.top());
            assert!(heading.bottom() <= identity.top() && identity.bottom() <= meter.top());
            let limits = cx.debug_bounds("session-context-allowances").unwrap();
            assert!(limits.top() > meter.bottom());
            // Only the remaining-token line belongs between the meter and limits.
            assert!(limits.top() - meter.bottom() < gpui::px(48.));
            assert_eq!(heading.left(), meter.left());
            assert_eq!(heading.right(), meter.right());
        };
        assert!(cx.debug_bounds("session-context").is_some());
        assert_context_layout(cx);
        assert!(cx.debug_bounds("context-category-Messages").is_none());
        assert!(cx.debug_bounds("context-entries-0").is_none());
        assert!(cx.debug_bounds("context-category-Memory files").is_none());
        assert!(cx.debug_bounds("context-entries-1").is_none());
        let first = sidebar.read_with(cx, |sidebar, _| match sidebar.selection {
            Some(Selection::Session(id)) => id,
            _ => panic!(),
        });
        let second = cx.update(|_, cx| {
            sidebar.update(cx, |sidebar, cx| attach(sidebar, Provider::Codex, cx).0)
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        assert!(cx.debug_bounds("session-context").is_some());
        assert_context_layout(cx);
        assert!(cx.debug_bounds("context-refresh").is_none());
        assert!(cx.debug_bounds("context-accounting-latest").is_none());
        assert!(cx.debug_bounds("context-accounting-total").is_none());
        assert!(cx.debug_bounds("context-tool-activity").is_none());
        assert!(cx.debug_bounds("context-entries-0").is_none());
        assert_ne!(first, second);
        cx.update(|_, cx| {
            sidebar.update(cx, |sidebar, cx| {
                sidebar.selection = Some(Selection::Session(first));
                cx.notify();
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        assert!(cx.debug_bounds("context-refresh").is_some());
        assert!(cx.debug_bounds("context-accounting-latest").is_none());
        assert!(cx.debug_bounds("context-tool-activity").is_none());
        assert!(cx.debug_bounds("context-category-Messages").is_none());
        assert!(cx.debug_bounds("context-entries-0").is_none());
        // Incoming provider updates redraw the selected panel without changing sessions.
        cx.update(|_, cx| {
            sidebar.update(cx, |sidebar, cx| {
                let session = sidebar
                    .runtime
                    .read(cx)
                    .registry
                    .read(cx)
                    .codex(first)
                    .unwrap()
                    .clone();
                session.update(cx, |session, cx| {
                    session.state.saved.context = None;
                    session.state.saved.context_details = None;
                    cx.notify();
                });
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        assert!(cx.debug_bounds("session-context-meter").is_none());
        assert!(cx.debug_bounds("context-entries-0").is_none());
        // A selected idle transport is measured once, not on every redraw.
        let (handle, actions) = provider::Handle::channel();
        let (_updates, receive) = std::sync::mpsc::channel();
        let saved = SavedSession::empty(
            "live-context-fixture".into(),
            Provider::Claude,
            String::new(),
            "/tmp".into(),
        );
        let mut snapshot = provider::Snapshot::new(saved);
        snapshot.status = Status::Idle;
        let live = cx.new(|cx| {
            crate::entities::codex_session::CodexSession::from_connection(
                snapshot,
                provider::Connection {
                    handle: handle.clone(),
                    updates: receive.into(),
                },
                cx,
            )
        });
        cx.update(|_, cx| {
            sidebar.update(cx, |sidebar, cx| {
                sidebar
                    .runtime
                    .read(cx)
                    .registry
                    .clone()
                    .update(cx, |registry, _| {
                        registry.attach_codex(first, live.clone(), handle);
                    });
                cx.notify();
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        cx.run_until_parked();
        assert!(matches!(
            actions.try_recv().unwrap(),
            provider::Action::RefreshContext
        ));
        for _ in 0..3 {
            cx.update(|window, cx| {
                window.refresh();
                let _ = window.draw(cx);
            });
            cx.run_until_parked();
        }
        assert!(
            actions.try_recv().is_err(),
            "redraw must not repeat full token-counting queries"
        );
        // Occupancy updates arrive while working; full measurement waits for idle.
        // Use the shared normalized event boundary; this is a fixture, not a Claude wire event.
        cx.update(|_, cx| {
            live.update(cx, |session, cx| {
                session.state.status = Status::Working;
                session.state.saved.thread_id = Some("context-thread".into());
                assert!(session.state.apply(&serde_json::json!({"method":"thread/tokenUsage/updated","params":{"threadId":"context-thread","tokenUsage":{"last":{"totalTokens":12000},"modelContextWindow":200000}}})));
                cx.notify();
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        cx.run_until_parked();
        assert!(
            actions.try_recv().is_err(),
            "working must not trigger a full context query"
        );
        assert_eq!(
            live.read_with(cx, |session, _| session.state.saved.context.unwrap().used),
            12000
        );
        cx.update(|_, cx| {
            live.update(cx, |session, cx| {
                session.state.status = Status::Done;
                cx.notify();
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        cx.run_until_parked();
        assert!(matches!(
            actions.try_recv().unwrap(),
            provider::Action::RefreshContext
        ));
        // Same reported count is still a new generation and must refresh after the next turn.
        cx.update(|_, cx| { live.update(cx, |session, cx| {
            session.state.status = Status::Working;
            session.state.apply(&serde_json::json!({"method":"thread/tokenUsage/updated","params":{"threadId":"context-thread","tokenUsage":{"last":{"totalTokens":12000},"modelContextWindow":200000}}}));
            session.state.context_query_pending = true;
            cx.notify();
        }); });
        cx.run_until_parked();
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        cx.run_until_parked();
        assert!(actions.try_recv().is_err());
        cx.update(|_, cx| {
            live.update(cx, |session, cx| {
                session.state.status = Status::Done;
                cx.notify();
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        cx.run_until_parked();
        assert!(
            actions.try_recv().is_err(),
            "in-flight measurements must coalesce"
        );
        cx.update(|_, cx| {
            live.update(cx, |session, cx| {
                session.state.context_query_pending = false;
                cx.notify();
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        cx.run_until_parked();
        assert!(matches!(
            actions.try_recv().unwrap(),
            provider::Action::RefreshContext
        ));
        assert!(actions.try_recv().is_err());
        cx.update(|_, cx| {
            sidebar.update(cx, |sidebar, cx| {
                sidebar.dashboard_open = true;
                cx.notify();
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        assert!(cx.debug_bounds("session-context").is_none());
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires native X11 display; captures the real context panel"]
    fn context_panel_linux_capture() {
        struct Probe(Entity<Sidebar>, ScrollHandle, f32);
        impl gpui::Render for Probe {
            fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                let body = self
                    .0
                    .update(cx, |sidebar, cx| sidebar.render_context_panel(window, cx));
                div()
                    .id("context-qa-scroll")
                    .track_scroll(&self.1)
                    .w_full()
                    .h_full()
                    .overflow_y_scroll()
                    .p(rpx(SPACE_3XL))
                    .bg(c::BG())
                    .font_family(crate::fonts::UI_FAMILY)
                    .child(div().w(rpx(self.2)).children(body))
            }
        }
        gpui_platform::application()
            .with_assets(crate::assets::Assets)
            .run(|cx| {
                gpui_component::init(cx);
                crate::fonts::register(cx).unwrap();
                cx.set_global(SettingsState::new(grove_core::storage::Store::default()));
                cx.set_global(crate::zoom::CurrentPtyDims::default());
                cx.set_global(crate::zoom::ZoomState::new(1.0));
                cx.set_reduce_motion(true);
                let mut owner = None;
                let mut probe_owner = None;
                let capture_scroll = ScrollHandle::new();
                let view_scroll = capture_scroll.clone();
                let window = cx
                    .open_window(
                        gpui::WindowOptions {
                            window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::new(
                                gpui::point(gpui::px(40.), gpui::px(40.)),
                                gpui::size(gpui::px(440.), gpui::px(420.)),
                            ))),
                            ..Default::default()
                        },
                        |window, cx| {
                            window.set_window_title("Grove context panel QA");
                            let runtime = cx.new(crate::runtime::Runtime::new);
                            let sidebar = cx.new(|cx| {
                                let mut sidebar = Sidebar::new(runtime, window, cx);
                                attach(&mut sidebar, Provider::Claude, cx);
                                sidebar
                            });
                            owner = Some(sidebar.clone());
                            let probe = cx.new(|_| Probe(sidebar, view_scroll, 380.));
                            probe_owner = Some(probe.clone());
                            cx.new(|cx| gpui_component::Root::new(probe, window, cx))
                        },
                    )
                    .unwrap();
                let owner = owner.unwrap();
                let probe = probe_owner.unwrap();
                cx.activate(true);
                cx.spawn(async move |cx| {
                    for (name, theme, rem, provider, width) in [
                        ("claude-dark", "grove-dark", 16., Provider::Claude, 312.),
                        (
                            "claude-light-zoom",
                            "grove-light",
                            20.,
                            Provider::Claude,
                            300.,
                        ),
                        ("codex-dark", "grove-dark", 16., Provider::Codex, 312.),
                        (
                            "codex-light-zoom",
                            "grove-light",
                            20.,
                            Provider::Codex,
                            300.,
                        ),
                    ] {
                        cx.update(|cx| {
                            probe.update(cx, |probe, cx| {
                                probe.2 = width;
                                cx.notify();
                            });
                            grove_core::theme::set_by_name(theme);
                            c::sync_component_theme(cx);
                            gpui_component::Theme::global_mut(cx).font_size = gpui::px(rem);
                            owner.update(cx, |sidebar, cx| {
                                attach(sidebar, provider, cx);
                                cx.notify();
                            });
                        });
                        cx.update_window(window.into(), |_, window, _| {
                            capture_scroll.set_offset(gpui::point(gpui::px(0.), gpui::px(0.)));
                            window.set_rem_size(gpui::px(rem));
                            window.refresh();
                        })
                        .unwrap();
                        cx.background_executor()
                            .timer(Duration::from_millis(500))
                            .await;
                        let output = format!(
                            "{}/.grove-artifacts/context-panel/native-{name}.png",
                            env!("CARGO_MANIFEST_DIR")
                        );
                        assert!(std::process::Command::new("import")
                            .args(["-window", "Grove context panel QA", &output])
                            .status()
                            .unwrap()
                            .success());
                        if provider == Provider::Codex {
                            cx.update_window(window.into(), |_, window, _| {
                                capture_scroll.scroll_to_bottom();
                                window.refresh();
                            })
                            .unwrap();
                            cx.background_executor()
                                .timer(Duration::from_millis(250))
                                .await;
                            let output = format!(
                                "{}/.grove-artifacts/context-panel/native-{name}-bottom.png",
                                env!("CARGO_MANIFEST_DIR")
                            );
                            assert!(std::process::Command::new("import")
                                .args(["-window", "Grove context panel QA", &output])
                                .status()
                                .unwrap()
                                .success());
                        }
                    }
                    cx.update(|cx| cx.quit());
                })
                .detach();
            });
    }
}
