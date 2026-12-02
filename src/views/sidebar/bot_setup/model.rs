//! Draft-only model selection for the active bot setup form.
use super::*;
use crate::views::codex_view::{
    composer_model_name, effort_label,
    model_picker::{ModelPicker, PickerEvent},
};
use gpui_component::{popover::Popover, Disableable as _};
use grove_core::{codex::Snapshot, storage::DashboardModel};
use serde_json::Value;

pub(super) struct BotModelSettings {
    pub(super) state: Snapshot,
    explicit_model: bool,
    picker: Option<(Entity<ModelPicker>, gpui::Subscription)>,
    catalogs: [Vec<Value>; 2],
    generation: u64,
    focus: FocusHandle,
}

impl BotModelSettings {
    pub(super) fn new(fallback: Provider, cx: &mut Context<Self>) -> Self {
        let mut settings = Self {
            state: Snapshot::new(SavedSession::empty(
                String::new(),
                fallback,
                String::new(),
                String::new(),
            )),
            explicit_model: false,
            picker: None,
            catalogs: Default::default(),
            generation: 0,
            focus: cx.focus_handle().tab_stop(true),
        };
        settings.update_scope(None, fallback, None, cx);
        settings
    }

    pub(super) fn picker_open(&self) -> bool {
        self.picker.is_some()
    }

    pub(super) fn update_scope(
        &mut self,
        path: Option<&str>,
        fallback: Provider,
        preference: Option<&DashboardModel>,
        cx: &mut Context<Self>,
    ) {
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        self.picker = None;
        self.catalogs = Default::default();
        self.state.models = Default::default();
        self.state.resolved_model = None;
        if !self.explicit_model {
            let previous = (self.state.saved.provider, self.state.model.clone());
            self.state.saved.provider = preference.map_or(fallback, |m| m.provider);
            self.state.model = preference.map(|m| m.model.clone());
            if (self.state.saved.provider, self.state.model.clone()) != previous {
                self.state.effort = None;
            }
        }
        let Ok(cwd) = path.map_or_else(
            || bots::workspace_path("model-discovery"),
            |path| Ok(path.into()),
        ) else {
            cx.notify();
            return;
        };
        self.state.saved.cwd = cwd.to_string_lossy().into_owned();
        let saved = self.state.saved.clone();
        let args = saved.provider.agent().launch_args_for_backend(
            true,
            false,
            cx.global::<SettingsState>()
                .store
                .chrome_enabled
                .unwrap_or(false),
        );
        let discovery =
            cx.background_spawn(async move { grove_core::composer_catalog::discover(saved, args) });
        cx.spawn(async move |this, cx| {
            let Ok(snapshot) = discovery.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if this.generation == generation
                    && this.state.saved.provider == snapshot.saved.provider
                {
                    this.state.resolved_model = snapshot.resolved_model;
                    this.state.models = snapshot.models;
                    this.reconcile_effort();
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn reconcile_effort(&mut self) {
        if self
            .state
            .effort
            .as_ref()
            .is_some_and(|effort| !CodexView::effort_choices(&self.state).contains(effort))
        {
            self.state.effort = None;
        }
    }

    fn select_model(&mut self, provider: Provider, model: String) {
        self.generation = self.generation.wrapping_add(1);
        if self.state.saved.provider != provider || self.state.model.as_ref() != Some(&model) {
            self.state.effort = None;
        }
        self.explicit_model = true;
        self.state.saved.provider = provider;
        self.state.model = Some(model);
        self.state.resolved_model = None;
        self.state.models = self.catalogs[usize::from(provider == Provider::Claude)]
            .clone()
            .into();
        self.reconcile_effort();
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        if self.explicit_model || self.state.effort.is_some() {
            if self.state.models.is_empty() {
                return Err("Model options are unavailable for this project. Open the model picker to load them.".into());
            }
            if let Some(model) = &self.state.model {
                if !self
                    .state
                    .models
                    .iter()
                    .any(|row| row["model"].as_str() == Some(model))
                {
                    return Err(
                        "This model is unavailable for the selected project. Choose another model."
                            .into(),
                    );
                }
            }
        }
        Ok(())
    }

    fn toggle_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.picker.take().is_some() {
            self.focus.focus(window, cx);
            cx.notify();
            return;
        }
        let picker = cx.new(|cx| ModelPicker::for_bot_setup(&self.state, window, cx));
        let events = cx.subscribe_in(&picker, window, |this, source, event, window, cx| {
            if !this
                .picker
                .as_ref()
                .is_some_and(|(current, _)| current == source)
            {
                return;
            }
            match event {
                PickerEvent::CatalogUpdated(provider, models, _) => {
                    this.catalogs[usize::from(*provider == Provider::Claude)].clone_from(models);
                    if *provider == this.state.saved.provider {
                        this.state.models = models.clone().into();
                        this.reconcile_effort();
                    }
                }
                PickerEvent::Select(provider, model) => {
                    this.select_model(*provider, model.clone());
                    this.picker = None;
                    this.focus.focus(window, cx);
                }
                PickerEvent::Dismiss => {
                    this.picker = None;
                    this.focus.focus(window, cx);
                }
            }
            cx.notify();
        });
        picker.update(cx, ModelPicker::discover);
        self.picker = Some((picker, events));
        cx.notify();
    }
}

impl Render for BotModelSettings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let provider = self.state.saved.provider;
        let label = format!(
            "{} · {}",
            provider.label(),
            composer_model_name(&self.state)
        );
        let trigger = form_action("bot-model-choice", label, false, window, cx)
            .debug_selector(|| "bot-model-choice".into())
            .icon(
                gpui_component::Icon::default()
                    .path(format!("icons/{}.svg", provider.agent().icon_name()))
                    .text_color(if provider == Provider::Claude {
                        c::CLAUDE_BRAND()
                    } else {
                        c::OPENAI_BRAND()
                    })
                    .size(rpx(ICON_SM)),
            )
            .with_focus_handle(self.focus.clone())
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    this.toggle_picker(window, cx);
                    cx.stop_propagation();
                }
            }));
        let owner = cx.entity().downgrade();
        let picker = self.picker.as_ref().map(|(p, _)| p.clone());
        let model = Popover::new("bot-model-popover")
            .anchor(gpui::Anchor::TopLeft)
            .appearance(false)
            .overlay_closable(false)
            .open(picker.is_some())
            .on_open_change(move |open, window, cx| {
                let _ = owner.update(cx, |this, cx| {
                    if *open != this.picker_open() {
                        this.toggle_picker(window, cx);
                    }
                });
            })
            .trigger(trigger)
            .content(move |_, _, _| div().children(picker.clone()));

        let choices = CodexView::effort_choices(&self.state);
        let current = self.state.effort.clone();
        let owner = cx.entity().downgrade();
        let effort = form_action(
            "bot-effort-choice",
            current.as_deref().map_or_else(
                || "Default effort".into(),
                |v| format!("{} effort", effort_label(v)),
            ),
            false,
            window,
            cx,
        )
        .debug_selector(|| "bot-effort-choice".into())
        .icon(
            gpui_component::Icon::default()
                .path("icons/chev-down.svg")
                .size(rpx(ICON_SM)),
        )
        .disabled(choices.is_empty());
        let effort = if choices.is_empty() {
            effort.into_any_element()
        } else {
            effort
                .dropdown_menu(move |menu, window, _| {
                    let mut menu = components::dropdown_menu(menu, window);
                    for value in std::iter::once(None).chain(choices.iter().cloned().map(Some)) {
                        let label = value
                            .as_deref()
                            .map_or_else(|| "Default effort".into(), effort_label);
                        let owner = owner.clone();
                        menu = menu.item(
                            PopupMenuItem::new(label)
                                .checked(current == value)
                                .on_click(move |_, _, cx| {
                                    let _ = owner.update(cx, |this, cx| {
                                        this.state.effort.clone_from(&value);
                                        cx.notify();
                                    });
                                }),
                        );
                    }
                    menu
                })
                .into_any_element()
        };
        components::project_field_well(false, false)
            .items_start()
            .child(
                div()
                    .text_size(rpx(TEXT_SMALL))
                    .text_color(c::FG_DIM())
                    .child("Provider and model"),
            )
            .child(components::form_actions().child(model).child(effort))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[gpui::test]
    fn bot_setup_selects_provider_model_and_effort_through_the_form(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(SettingsState::new(Default::default()));
            cx.set_global(crate::zoom::CurrentPtyDims::default());
        });
        let mut sidebar = None;
        let (_, cx) = cx.add_window_view(|window, cx| {
            let runtime = cx.new(Runtime::new);
            let view = cx.new(|cx| Sidebar::new(runtime, window, cx));
            view.update(cx, |s, cx| s.act(Action::NewBot, window, cx));
            sidebar = Some(view.clone());
            gpui_component::Root::new(view, window, cx)
        });
        cx.simulate_resize(gpui::size(gpui::px(1240.), gpui::px(1000.)));
        let sidebar = sidebar.unwrap();
        let settings = cx.update(|_, cx| {
            let s = sidebar.read(cx);
            s.bot_setups[&s.active_workspace].settings.clone()
        });
        fn click(cx: &mut gpui::VisualTestContext, id: &'static str) {
            cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear();
            });
            let bounds = cx
                .debug_bounds(id)
                .unwrap_or_else(|| panic!("missing {id}"));
            cx.simulate_click(bounds.center(), gpui::Modifiers::default());
            cx.run_until_parked();
        }
        click(cx, "bot-model-choice");
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        cx.update(|window, cx| {
            assert!(sidebar.read(cx).bot_setup_is_open());
            assert!(!settings.read(cx).picker_open());
            assert!(settings.read(cx).focus.is_focused(window));
        });
        click(cx, "bot-model-choice");
        let provider = cx.update(|_, cx| {
            let settings = settings.read(cx);
            let provider = if settings.state.saved.provider == Provider::Codex {
                Provider::Claude
            } else {
                Provider::Codex
            };
            let picker = settings.picker.as_ref().unwrap().0.clone();
            let model = serde_json::json!({
                "model": "advertised-model",
                "displayName": "Advertised model",
                "supportedReasoningEfforts": [
                    {"reasoningEffort": "low"},
                    {"reasoningEffort": "high"}
                ]
            });
            picker.update(cx, |p, _| p.fixture_provider_models(provider, vec![model]));
            provider
        });
        click(
            cx,
            if provider == Provider::Claude {
                "model-provider-2"
            } else {
                "model-provider-1"
            },
        );
        click(cx, "model-picker-row-0");
        click(cx, "bot-effort-choice");
        click(cx, "popup-menu-item-Integer(2)");
        cx.update(|_, cx| {
            let settings = settings.read(cx);
            assert_eq!(settings.state.saved.provider, provider);
            assert_eq!(settings.state.model.as_deref(), Some("advertised-model"));
            assert_eq!(settings.state.effort.as_deref(), Some("high"));
            assert!(settings.validate().is_ok());
        });
    }
}
