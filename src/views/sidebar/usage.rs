use super::*;
use crate::views::usage_panel::{DismissUsage, UsageChecked, UsagePanel, UsageSource};
use grove_core::account_usage::{self, AccountUsage};
use grove_core::provider::Provider;

const RING_STROKE: f32 = 2.;
const RING_DIAMETER: f32 = 14.6;
const EMPTY_MARK_WIDTH: f32 = 6.;
const EMPTY_MARK_HEIGHT: f32 = 1.;

#[derive(Clone, Copy)]
struct Allowance {
    percent: u8,
    expires: u64,
}

fn five_hour(usage: &AccountUsage) -> Option<Allowance> {
    // Codex can also return separate model quotas. Never take an arbitrary
    // model or weekly bucket just because it appears first.
    let window = usage
        .windows
        .iter()
        .find(|w| w.name == "5 hours" || w.name.eq_ignore_ascii_case("codex · 5 hours"))?;
    let percent = window
        .remaining_percent
        .filter(|p| (0.0..=100.0).contains(p))?;
    let latest = usage.observed_at.saturating_add(5 * 3600);
    Some(Allowance {
        percent: percent.round_ties_even() as u8,
        expires: window
            .resets_at
            .map_or(latest, |t| latest.min(t.max(0) as u64)),
    })
}

pub(super) struct FooterUsage {
    owner: gpui::EntityId,
    provider: Provider,
    cwd: String,
    args: Vec<String>,
    baseline: Option<AccountUsage>,
    allowance: Option<Allowance>,
    _observer: gpui::Subscription,
    panel_check: Option<gpui::Subscription>,
    expiry: Option<gpui::Task<()>>,
}

impl FooterUsage {
    fn set(&mut self, allowance: Option<Allowance>, cx: &mut Context<Sidebar>) {
        let now = account_usage::now();
        self.allowance = allowance.filter(|a| a.expires > now);
        self.expiry = self.allowance.map(|a| {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_secs(a.expires - now))
                    .await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
        });
    }
}

impl Sidebar {
    pub(super) fn usage_icon(&mut self, cx: &mut Context<Self>) -> (String, AnyElement) {
        let fallback = || {
            (
                "Usage".to_owned(),
                icon("chart-pie", ICON_LG, c::FG_DIM()).into_any_element(),
            )
        };
        let session = self
            .selected_session()
            .filter(|_| !self.dashboard_open)
            .and_then(|id| self.runtime.read(cx).registry.read(cx).codex(id).cloned());
        let Some(session) = session else {
            self.footer_usage = None;
            return fallback();
        };
        let state = &session.read(cx).state;
        let saved = &state.saved;
        let owner = session.entity_id();
        let provider = saved.provider;
        if self.footer_usage.as_ref().is_none_or(|f| {
            f.owner != owner
                || f.provider != saved.provider
                || f.cwd != saved.cwd
                || f.args != saved.config_args
        }) {
            // A provider/configuration change on the same entity must wait for a new reading.
            let initial = if self.footer_usage.as_ref().is_some_and(|f| f.owner == owner) {
                None
            } else {
                state.account_usage.as_ref().and_then(five_hour)
            };
            let mut footer = FooterUsage {
                owner,
                provider: saved.provider,
                cwd: saved.cwd.clone(),
                args: saved.config_args.clone(),
                baseline: state.account_usage.clone(),
                allowance: None,
                expiry: None,
                panel_check: None,
                _observer: cx.observe(&session, |this, session, cx| {
                    let Some(f) = &mut this.footer_usage else {
                        return;
                    };
                    let state = &session.read(cx).state;
                    if f.owner == session.entity_id() && f.baseline != state.account_usage {
                        f.baseline.clone_from(&state.account_usage);
                        f.set(f.baseline.as_ref().and_then(five_hour), cx);
                        cx.notify();
                    }
                }),
            };
            footer.set(initial, cx);
            self.footer_usage = Some(footer);
        }
        let Some(a) = self
            .footer_usage
            .as_ref()
            .and_then(|f| f.allowance)
            .filter(|a| a.expires > account_usage::now())
        else {
            return fallback();
        };
        let ring = div()
            .id("sidebar-usage-ring")
            .debug_selector(|| "sidebar-usage-ring".into())
            .size(rpx(ICON_LG))
            .flex()
            .items_center()
            .justify_center()
            .relative()
            .child(crate::views::components::fraction_ring(
                f32::from(a.percent) / 100.,
                RING_DIAMETER,
                RING_STROKE,
                c::BORDER_STRONG(),
            ))
            .when(a.percent == 0, |ring| {
                ring.child(
                    div()
                        .absolute()
                        .w(rpx(EMPTY_MARK_WIDTH))
                        .h(rpx(EMPTY_MARK_HEIGHT))
                        .bg(c::FG_DIM())
                        .group_hover("neutral-control", |s| s.bg(c::FG())),
                )
            });
        (
            format!("Usage, {}, 5 hours, {}% left", provider.label(), a.percent),
            ring.into_any_element(),
        )
    }

    pub(super) fn dismiss_usage(
        &mut self,
        restore_focus: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.usage_panel = None;
        self.usage_subscription = None;
        if let Some(footer) = &mut self.footer_usage {
            footer.panel_check = None;
        }
        self.usage_open_task = None;
        self.usage_hide_task = None;
        self.usage_hover_open = false;
        self.usage_hover_suppressed = self.usage_anchor.get().contains(&window.mouse_position());
        if restore_focus {
            self.usage_button_focus.focus(window, cx);
        }
        cx.notify();
    }
    pub(super) fn toggle_usage(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.usage_panel.is_some() && !self.usage_hover_open {
            self.dismiss_usage(true, window, cx);
        } else {
            self.open_usage(false, window, cx);
        }
    }
    fn open_usage(&mut self, hover: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.usage_open_task = None;
        self.usage_hide_task = None;
        if let Some(panel) = &self.usage_panel {
            if !hover {
                self.usage_hover_open = false;
                panel.focus_handle(cx).focus(window, cx);
            }
            return;
        }
        if !self.navigation_available()
            || self
                .workspace_selector
                .as_ref()
                .is_some_and(|selector| selector.read(cx).is_open())
        {
            return;
        }
        let sources = self.usage_sources(cx);
        let panel = cx.new(|cx| UsagePanel::new(sources, cx));
        // Replacing the selected session or configuration drops this subscription,
        // so a late check cannot update another account's ring.
        if let Some(footer) = &mut self.footer_usage {
            footer.panel_check = Some(cx.subscribe(&panel, |this, _, event: &UsageChecked, cx| {
                if let Some(footer) = &mut this.footer_usage {
                    if event.0 == footer.provider {
                        footer.set(event.1.as_ref().and_then(five_hour), cx);
                        cx.notify();
                    }
                }
            }));
        }
        self.usage_subscription = Some(cx.subscribe_in(
            &panel,
            window,
            |this, _, event: &DismissUsage, window, cx| {
                if event
                    .1
                    .is_some_and(|position| this.usage_anchor.get().contains(&position))
                {
                    return;
                }
                this.dismiss_usage(event.0, window, cx);
            },
        ));
        if !hover {
            panel.focus_handle(cx).focus(window, cx);
        }
        self.usage_hover_open = hover;
        self.usage_panel = Some(panel);
        cx.notify();
    }
    pub(super) fn hover_usage(
        &mut self,
        hovered: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !hovered {
            self.usage_open_task = None;
            self.usage_hover_suppressed = false;
            self.track_usage_pointer(window.mouse_position(), window, cx);
            return;
        }
        self.usage_hide_task = None;
        if self.usage_hover_suppressed || self.usage_panel.is_some() {
            return;
        }
        self.usage_open_task = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(MOTION_BASE_MS))
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.usage_anchor.get().contains(&window.mouse_position())
                    && !this.usage_hover_suppressed
                {
                    this.open_usage(true, window, cx);
                }
            });
        }));
    }
    fn usage_contains_pointer(&self, point: gpui::Point<gpui::Pixels>, cx: &App) -> bool {
        let anchor = self.usage_anchor.get();
        let popup = self
            .usage_panel
            .as_ref()
            .map_or_default(|p| p.read(cx).bounds.get());
        anchor.contains(&point)
            || popup.contains(&point)
            || (point.x >= anchor.left().max(popup.left())
                && point.x <= anchor.right().min(popup.right())
                && point.y >= popup.bottom()
                && point.y <= anchor.top())
    }
    pub(super) fn track_usage_pointer(
        &mut self,
        point: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.usage_hover_open || self.usage_panel.is_none() {
            return;
        }
        if self.usage_contains_pointer(point, cx) {
            self.usage_hide_task = None;
        } else if self.usage_hide_task.is_none() {
            self.usage_hide_task = Some(cx.spawn_in(window, async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(MOTION_SLOW_MS))
                    .await;
                let _ = this.update_in(cx, |this, window, cx| {
                    let keyboard_inside = this
                        .usage_panel
                        .as_ref()
                        .is_some_and(|panel| panel.focus_handle(cx).contains_focused(window, cx));
                    if this.usage_hover_open
                        && !this.usage_contains_pointer(window.mouse_position(), cx)
                        && !keyboard_inside
                    {
                        this.dismiss_usage(false, window, cx);
                    }
                    this.usage_hide_task = None;
                });
            }));
        }
    }
    fn usage_sources(&self, cx: &App) -> Vec<UsageSource> {
        let registry = self.runtime.read(cx).registry.read(cx);
        let selected = if self.dashboard_open {
            self.dashboard.as_ref().map(|d| d.session.clone())
        } else {
            match self.selection {
                Some(Selection::Session(id)) => registry.codex(id).cloned(),
                _ => None,
            }
        };
        let cwd = if self.dashboard_open {
            self.dashboard
                .as_ref()
                .map(|d| d.tray.read(cx).path.clone())
        } else {
            selected
                .as_ref()
                .map(|s| s.read(cx).state.saved.cwd.clone())
                .or_else(|| self.selected_worktree().map(|(_, path)| path))
        }
        .unwrap_or_else(crate::entities::session_registry::home_dir);
        [Provider::Codex, Provider::Claude]
            .into_iter()
            .map(|provider| {
                let args = selected
                    .as_ref()
                    .filter(|s| s.read(cx).state.saved.provider == provider)
                    .map_or_default(|s| s.read(cx).state.saved.config_args.clone());
                // An alternate provider uses this checkout's default configuration,
                // never an arbitrary matching session's account override.
                let session = selected
                    .as_ref()
                    .filter(|s| {
                        let s = s.read(cx);
                        s.has_transport()
                            && s.state.saved.provider == provider
                            && s.state.saved.cwd == cwd
                            && s.state.saved.config_args == args
                    })
                    .cloned()
                    .or_else(|| {
                        registry
                            .all()
                            .iter()
                            .filter_map(|m| registry.codex(m.id))
                            .find(|s| {
                                let s = s.read(cx);
                                s.has_transport()
                                    && s.state.saved.provider == provider
                                    && s.state.saved.cwd == cwd
                                    && s.state.saved.config_args == args
                            })
                            .cloned()
                    });
                UsageSource {
                    provider,
                    cwd: cwd.clone(),
                    args,
                    session,
                }
            })
            .collect()
    }
    pub(super) fn render_usage_popup(&self, window: &Window, _: &App) -> Option<AnyElement> {
        let panel = self.usage_panel.clone()?;
        Some(
            gpui::deferred(
                gpui::anchored()
                    .anchor(gpui::Anchor::BottomLeft)
                    .position(gpui::point(
                        self.usage_anchor.get().left(),
                        self.usage_anchor.get().top() - rpx(SPACE_LG).to_pixels(window.rem_size()),
                    ))
                    .snap_to_window_with_margin(rpx(SPACE_LG).to_pixels(window.rem_size()))
                    .child(panel),
            )
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn setup(cx: &mut App) {
        gpui_component::init(cx);
        cx.set_reduce_motion(true);
        cx.set_global(SettingsState::new(grove_core::storage::Store::default()));
        cx.set_global(crate::zoom::ZoomState::new(1.));
        cx.set_global(crate::zoom::CurrentPtyDims::default());
        c::sync_component_theme(cx);
    }
    fn attach(
        sidebar: &mut Sidebar,
        provider: Provider,
        cx: &mut Context<Sidebar>,
    ) -> Entity<crate::entities::codex_session::CodexSession> {
        use grove_core::provider::{Handle, SavedSession};
        let registry = sidebar.runtime.read(cx).registry.clone();
        let id = registry.update(cx, |registry, _| {
            registry.insert_meta(String::new(), "/tmp".into(), provider.agent())
        });
        let saved = SavedSession::empty(
            format!("usage-{}", id.raw()),
            provider,
            String::new(),
            "/tmp".into(),
        );
        let session = cx.new(|cx| crate::entities::codex_session::CodexSession::history(saved, cx));
        registry.update(cx, |registry, _| {
            registry.attach_codex(id, session.clone(), Handle::channel().0);
        });
        sidebar.selection = Some(Selection::Session(id));
        sidebar.dashboard_open = false;
        session
    }

    #[gpui::test]
    fn usage_ring_follows_the_selected_account_and_keeps_the_button_in_place(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(setup);
        let (sidebar, cx) = cx.add_window_view(|window, cx| {
            let runtime = cx.new(Runtime::new);
            let mut sidebar = Sidebar::new(runtime, window, cx);
            sidebar.initial_selection_pending = false;
            sidebar
        });
        cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(900.)));
        let draw = |cx: &mut gpui::VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, cx| {
                let _ = window.draw(cx);
            });
        };
        draw(cx);
        let button = cx.debug_bounds("sidebar-usage").unwrap();
        let settings = cx.debug_bounds("sidebar-settings").unwrap();
        let now = account_usage::now();
        let codex = sidebar.update(cx, |sidebar, cx| {
            let session = attach(sidebar, Provider::Codex, cx);
            let limits = serde_json::json!({"rateLimitsByLimitId":{
                "other":{"primary":{"windowDurationMins":300,"usedPercent":99}},
                "codex":{"primary":{"windowDurationMins":300,"usedPercent":28},"secondary":{"windowDurationMins":10080,"usedPercent":90}}
            }});
            session.update(cx, |s, _| s.state.account_usage = account_usage::codex(&limits, now));
            cx.notify();
            session
        });
        draw(cx);
        assert_eq!(
            cx.debug_bounds("sidebar-usage-ring").unwrap().center(),
            button.center()
        );
        assert_eq!(
            sidebar.update(cx, |s, cx| s.usage_icon(cx).0),
            "Usage, Codex, 5 hours, 72% left"
        );
        cx.simulate_click(button.center(), gpui::Modifiers::default());
        draw(cx);
        let panel = sidebar.read_with(cx, |s, _| s.usage_panel.clone().unwrap());
        let checked = account_usage::codex(
            &serde_json::json!({"primary":{"windowDurationMins":300,"usedPercent":43}}),
            now,
        );
        panel.update(cx, |_, cx| cx.emit(UsageChecked(Provider::Codex, checked)));
        draw(cx);
        assert_eq!(
            sidebar.update(cx, |s, cx| s.usage_icon(cx).0),
            "Usage, Codex, 5 hours, 57% left"
        );
        let claude = sidebar.update(cx, |s, cx| {
            let session = attach(s, Provider::Claude, cx);
            cx.notify();
            session
        });
        draw(cx);
        assert!(cx.debug_bounds("sidebar-usage-ring").is_none());
        let late = account_usage::claude(
            &serde_json::json!({"unifiedWindows":{"five_hour":{"utilization":0.5}}}),
            now,
        );
        panel.update(cx, |_, cx| cx.emit(UsageChecked(Provider::Claude, late)));
        draw(cx);
        assert!(cx.debug_bounds("sidebar-usage-ring").is_none());
        cx.simulate_keystrokes("escape");
        for (session, used) in [(&claude, 1.), (&codex, 0.)] {
            session.update(cx, |s, cx| {
                s.state.account_usage = account_usage::claude(
                    &serde_json::json!({"unifiedWindows":{"five_hour":{"utilization":used}}}),
                    now,
                );
                cx.notify();
            });
        }
        draw(cx);
        assert_eq!(
            sidebar.update(cx, |s, cx| s.usage_icon(cx).0),
            "Usage, Claude Code, 5 hours, 0% left"
        );
        assert_eq!(cx.debug_bounds("sidebar-usage").unwrap(), button);
        assert_eq!(cx.debug_bounds("sidebar-settings").unwrap(), settings);
        for bucket in [
            serde_json::json!({"seven_day":{"utilization":0.2}}),
            serde_json::json!({"five_hour":{"resetsAt":now-1,"utilization":0.1}}),
            serde_json::json!({"five_hour":{"resetsAt":now+100}}),
        ] {
            claude.update(cx, |s, cx| {
                s.state.account_usage =
                    account_usage::claude(&serde_json::json!({"unifiedWindows":bucket}), now);
                cx.notify();
            });
            draw(cx);
            assert!(cx.debug_bounds("sidebar-usage-ring").is_none());
        }
    }
    #[gpui::test]
    fn usage_opens_over_settings_without_closing_it(cx: &mut gpui::TestAppContext) {
        cx.update(setup);
        let mut sidebar = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let runtime = cx.new(Runtime::new);
            let settings =
                cx.new(|cx| crate::views::settings_panel::SettingsPanel::new(runtime.clone(), cx));
            let view = cx.new(|cx| {
                let mut view = Sidebar::new(runtime, window, cx);
                view.set_settings_panel(settings.clone(), cx);
                view
            });
            sidebar = Some(view.clone());
            gpui_component::Root::new(view, window, cx)
        });
        let sidebar = sidebar.unwrap();
        cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(900.)));
        cx.run_until_parked();
        cx.update(|window, cx| {
            let settings = sidebar.read(cx).settings_panel.clone().unwrap();
            settings.update(cx, |settings, cx| settings.open(window, cx));
        });
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        let anchor = cx.debug_bounds("sidebar-usage").unwrap();
        cx.simulate_mouse_move(anchor.center(), None, gpui::Modifiers::default());
        cx.executor()
            .advance_clock(Duration::from_millis(MOTION_BASE_MS + 1));
        cx.run_until_parked();
        cx.update(|window, cx| {
            let _ = window.draw(cx);
            let sidebar = sidebar.read(cx);
            assert!(sidebar.usage_panel.is_some());
            assert!(sidebar.usage_hover_open);
            let settings = sidebar.settings_panel.as_ref().unwrap();
            assert!(settings.read(cx).is_open());
            assert!(settings.focus_handle(cx).contains_focused(window, cx));
        });
        assert!(cx.debug_bounds("provider-usage-panel").is_some());
        cx.simulate_click(anchor.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        cx.update(|window, cx| {
            let sidebar = sidebar.read(cx);
            assert!(!sidebar.usage_hover_open);
            assert!(sidebar
                .usage_panel
                .as_ref()
                .unwrap()
                .focus_handle(cx)
                .contains_focused(window, cx));
        });
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        cx.update(|window, cx| {
            let sidebar = sidebar.read(cx);
            assert!(sidebar.usage_panel.is_none());
            assert!(sidebar.settings_panel.as_ref().unwrap().read(cx).is_open());
            assert!(sidebar.usage_button_focus.is_focused(window));
        });
    }
    #[gpui::test]
    fn usage_icon_opens_by_keyboard_and_escape_restores_focus(cx: &mut gpui::TestAppContext) {
        cx.update(setup);
        let mut sidebar = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let runtime = cx.new(Runtime::new);
            let view = cx.new(|cx| Sidebar::new(runtime, window, cx));
            sidebar = Some(view.clone());
            gpui_component::Root::new(view, window, cx)
        });
        let sidebar = sidebar.unwrap();
        cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(900.)));
        cx.run_until_parked();
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        sidebar.update(cx, |sidebar, cx| {
            let dashboard = sidebar.dashboard.as_ref().unwrap();
            let old_path = dashboard.tray.read(cx).path.clone();
            let old_args = dashboard.session.read(cx).state.saved.config_args.clone();
            let provider = dashboard.session.read(cx).state.saved.provider;
            dashboard.tray.update(cx, |tray, _| {
                tray.path = "/visible-dashboard-checkout".into();
            });
            dashboard.session.update(cx, |session, _| {
                session.state.saved.config_args = vec!["dashboard-configuration".into()];
            });
            let sources = sidebar.usage_sources(cx);
            assert!(sources
                .iter()
                .all(|source| source.cwd == "/visible-dashboard-checkout"));
            assert_eq!(
                sources
                    .iter()
                    .find(|source| source.provider == provider)
                    .unwrap()
                    .args,
                ["dashboard-configuration"]
            );
            assert_eq!(
                sources
                    .iter()
                    .find(|source| source.provider != provider)
                    .unwrap()
                    .args,
                [] as [String; 0]
            );
            dashboard.tray.update(cx, |tray, _| tray.path = old_path);
            dashboard
                .session
                .update(cx, |session, _| session.state.saved.config_args = old_args);
        });
        let usage = cx.debug_bounds("sidebar-usage").unwrap();
        let settings = cx.debug_bounds("sidebar-settings").unwrap();
        assert!(usage.right() <= settings.left());
        cx.update(|window, cx| {
            let focus = sidebar.read(cx).usage_button_focus.clone();
            focus.focus(window, cx);
        });
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        cx.update(|window, cx| {
            let _ = window.draw(cx);
            assert!(sidebar.read(cx).usage_panel.is_some());
            assert!(sidebar.read(cx).html_overlay_open());
        });
        assert!(cx.debug_bounds("provider-usage-panel").is_some());
        // A second pointer activation closes rather than reopening after outside-dismiss.
        cx.simulate_click(usage.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        cx.update(|_, cx| assert!(sidebar.read(cx).usage_panel.is_none()));
        cx.simulate_click(usage.center(), gpui::Modifiers::default());
        cx.run_until_parked();
        cx.update(|window, cx| {
            assert!(sidebar.read(cx).usage_panel.is_some());
            let focus = sidebar.read(cx).settings_button_focus.clone();
            focus.focus(window, cx);
        });
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        cx.update(|window, cx| {
            assert!(sidebar.read(cx).usage_panel.is_none());
            assert!(sidebar.read(cx).usage_button_focus.is_focused(window));
        });
    }
    #[gpui::test]
    fn usage_hover_keeps_focus_and_allows_pointer_crossing(cx: &mut gpui::TestAppContext) {
        cx.update(setup);
        let mut sidebar = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let runtime = cx.new(Runtime::new);
            let view = cx.new(|cx| Sidebar::new(runtime, window, cx));
            sidebar = Some(view.clone());
            gpui_component::Root::new(view, window, cx)
        });
        let sidebar = sidebar.unwrap();
        cx.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(900.)));
        cx.run_until_parked();
        cx.update(|window, cx| {
            let _ = window.draw(cx);
            let focus = sidebar.read(cx).settings_button_focus.clone();
            focus.focus(window, cx);
        });
        let anchor = cx.debug_bounds("sidebar-usage").unwrap();
        cx.simulate_mouse_move(anchor.center(), None, gpui::Modifiers::default());
        cx.run_until_parked();
        cx.executor()
            .advance_clock(Duration::from_millis(MOTION_BASE_MS + 1));
        cx.run_until_parked();
        cx.update(|window, cx| {
            let _ = window.draw(cx);
            assert!(sidebar.read(cx).usage_hover_open);
            assert!(sidebar.read(cx).settings_button_focus.is_focused(window));
        });
        let popup = cx.debug_bounds("provider-usage-panel").unwrap();
        let bridge = gpui::point(anchor.center().x, (popup.bottom() + anchor.top()) / 2.);
        cx.simulate_mouse_move(bridge, None, gpui::Modifiers::default());
        cx.run_until_parked();
        cx.executor()
            .advance_clock(Duration::from_millis(MOTION_SLOW_MS + 1));
        cx.run_until_parked();
        cx.update(|_, cx| assert!(sidebar.read(cx).usage_panel.is_some()));
        cx.simulate_mouse_move(popup.center(), None, gpui::Modifiers::default());
        cx.run_until_parked();
        cx.executor()
            .advance_clock(Duration::from_millis(MOTION_SLOW_MS + 1));
        cx.run_until_parked();
        cx.update(|_, cx| assert!(sidebar.read(cx).usage_panel.is_some()));
        cx.simulate_mouse_move(
            gpui::point(gpui::px(1200.), gpui::px(60.)),
            None,
            gpui::Modifiers::default(),
        );
        cx.run_until_parked();
        cx.executor()
            .advance_clock(Duration::from_millis(MOTION_SLOW_MS + 1));
        cx.run_until_parked();
        cx.update(|window, cx| {
            assert!(sidebar.read(cx).usage_panel.is_none());
            assert!(sidebar.read(cx).settings_button_focus.is_focused(window));
        });
        // Passing over the icon must not start a provider read.
        cx.simulate_mouse_move(anchor.center(), None, gpui::Modifiers::default());
        cx.run_until_parked();
        cx.simulate_mouse_move(
            gpui::point(gpui::px(1200.), gpui::px(60.)),
            None,
            gpui::Modifiers::default(),
        );
        cx.run_until_parked();
        cx.executor()
            .advance_clock(Duration::from_millis(MOTION_BASE_MS + 1));
        cx.run_until_parked();
        cx.update(|_, cx| assert!(sidebar.read(cx).usage_panel.is_none()));
    }
}
