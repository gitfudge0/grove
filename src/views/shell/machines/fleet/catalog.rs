//! Remote picker data is owned by the destination, never the controller's local draft.
use super::*;
use grove_core::provider::{Provider, SavedSession, Snapshot};
use std::rc::Rc;

fn agent(provider: Provider) -> &'static str {
    match provider {
        Provider::Codex => "Codex",
        Provider::Claude => "Claude",
    }
}

impl Choice {
    pub(super) fn launch_settings(&self, snapshot: &Snapshot) -> ModelSettings {
        let mut settings = self.settings.clone();
        // Home displays the selected model's default, which can differ from
        // the host's Codex configuration. Keep resets and explicit choices intact.
        if self.agent == "Codex" && self.model.is_some() && settings.effort.is_none() {
            settings.effort.clone_from(&snapshot.resolved_effort);
        }
        settings
    }

    pub(super) fn clear_catalogs(&mut self) {
        self.model = None;
        self.settings = ModelSettings::default();
        self.catalogs.clear();
        self.checked.clear();
    }
    pub(super) fn snapshot(&self, key: &str) -> Snapshot {
        let provider = if self.agent == "Claude" {
            Provider::Claude
        } else {
            Provider::Codex
        };
        let mut state = Snapshot::new(SavedSession::empty(
            format!(
                "remote:{}:{}:{}",
                key, self.target.generation, self.target.project
            ),
            provider,
            self.target.project.clone(),
            self.target.checkout.clone(),
        ));
        if let Some(Ok(catalog)) = self.catalogs.get(&self.agent) {
            catalog.apply(&mut state);
        }
        if let Some(model) = &self.model {
            state.model = Some(model.clone());
            state.resolved_effort = state
                .speed_model()
                .and_then(|m| m["defaultReasoningEffort"].as_str())
                .map(str::to_owned);
            state.effort = None;
        }
        if let Some(effort) = &self.settings.effort {
            state.effort = Some(effort.clone());
        }
        if let Some(access) = &self.settings.access {
            state.access = Some(access.clone());
        }
        state.saved.composer.speed = self
            .settings
            .speed
            .or(Some(grove_core::provider::Speed::Standard));
        state
    }
}
pub(crate) fn draft(cx: &App) -> Option<Rc<Snapshot>> {
    let hub = fleet(cx)?;
    let f = hub.read(cx);
    let key = f.selected.as_ref()?;
    let empty = Choice::default();
    let choice = f.choices.get(key).unwrap_or(&empty);
    Some(Rc::new(choice.snapshot(key)))
}
impl Fleet {
    pub(super) fn prepare_models(&mut self, cx: &mut Context<Self>) {
        let Some(choice) = self.selected.as_ref().and_then(|key| self.choices.get(key)) else {
            return;
        };
        self.query_models(choice.agent.clone(), false, cx);
    }
    fn query_models(&mut self, agent: String, refresh: bool, cx: &mut Context<Self>) {
        let Some(key) = self.selected.as_ref() else {
            return;
        };
        let Some(panel) = self.clients.get(key) else {
            return;
        };
        let Some(choice) = self.choices.get(key) else {
            return;
        };
        let client = panel.read(cx);
        let t = &choice.target;
        if !client.online
            || client.pending.is_some()
            || client.draft.is_some()
            || !client.state.detailed_catalogs
            || !client.state.agents.contains(&agent)
            || !choice.available(&client.state)
            || (!refresh
                && choice.catalogs.contains_key(&agent)
                && choice
                    .checked
                    .get(&agent)
                    .is_none_or(|t| t.elapsed() < grove_core::composer_catalog::MODEL_MAX_AGE))
        {
            return;
        }
        let op = Op::Catalog {
            agent,
            project: t.project.clone(),
            checkout: t.checkout.clone(),
            detailed: true,
            refresh,
        };
        // Detailed catalogs are passive even on local servers predating
        // workspace previews. Never hold a session action open for discovery.
        if key == local::KEY {
            self.query_local_models(t.clone(), op, cx);
            return;
        }
        panel.update(cx, |p, cx| {
            if let Err(error) = p.send(op) {
                self.note = error.to_string();
            } else {
                cx.notify();
            }
        });
    }

    // A provider may take seconds to start. Keep this passive read off the
    // ordered session stream. At most one lookup runs per desktop, and only
    // the current checkout can consume its answer.
    fn query_local_models(&mut self, target: Target, op: Op, cx: &mut Context<Self>) {
        if self.loading_local_models {
            return;
        }
        self.loading_local_models = true;
        let identity = self.service.read(cx).host.identity.clone();
        let request = Request {
            target: target.clone(),
            op: op.clone(),
            id: String::new(),
        };
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    match local::connect(&identity).and_then(|mut client| client.call(&request)) {
                        Ok(Response::Catalog(rows)) => Ok(*rows),
                        Ok(Response::Error(message)) => Err(message),
                        Err(error) => Err(error.to_string()),
                        _ => Err("The local server did not return a model catalog.".into()),
                    }
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.loading_local_models = false;
                let current = this
                    .choices
                    .get(local::KEY)
                    .filter(|choice| choice.target == target);
                let requested_current = current.is_some_and(
                    |choice| matches!(&op, Op::Catalog { agent, .. } if *agent == choice.agent),
                );
                if current.is_some() {
                    this.receive_catalog(local::KEY, &target.generation, &op, result, cx);
                }
                if !requested_current && this.selected.as_deref() == Some(local::KEY) {
                    this.prepare_models(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(in crate::views::shell::machines) fn receive_catalog(
        &mut self,
        key: &str,
        generation: &str,
        op: &Op,
        result: Result<ModelCatalog, String>,
        cx: &mut Context<Self>,
    ) {
        let Op::Catalog {
            agent: requested,
            project,
            checkout,
            ..
        } = op
        else {
            return;
        };
        let Some(choice) = self.choices.get_mut(key) else {
            return;
        };
        let t = &choice.target;
        if generation != t.generation || project != &t.project || checkout != &t.checkout {
            return;
        }
        if result
            .as_ref()
            .is_ok_and(|c| agent(c.provider) != requested)
        {
            return;
        }
        choice.checked.insert(requested.clone(), Instant::now());
        choice
            .catalogs
            .insert(requested.clone(), result.map(Rc::new));
        if self.selected.as_deref() == Some(key) {
            self.note.clear();
        }
        cx.notify();
    }
}

pub(crate) fn available(provider: Provider, cx: &App) -> bool {
    fleet(cx).is_some_and(|hub| {
        let f = hub.read(cx);
        f.selected
            .as_ref()
            .and_then(|k| f.clients.get(k))
            .is_some_and(|p| {
                let p = p.read(cx);
                p.online && p.state.agents.iter().any(|a| a == agent(provider))
            })
    })
}
pub(crate) fn catalog_rows(
    provider: Provider,
    refresh: bool,
    cx: &mut App,
) -> Option<Result<Rc<ModelCatalog>, String>> {
    let hub = fleet(cx)?;
    hub.update(cx, |f, cx| {
        let name = agent(provider);
        f.query_models(name.to_owned(), refresh, cx);
        let key = f.selected.as_ref()?;
        if !f.clients.get(key)?.read(cx).state.detailed_catalogs {
            return Some(Err(
                "Update Grove on the other computer to browse models.".into()
            ));
        }
        f.choices.get(key)?.catalogs.get(name).cloned()
    })
}

pub(crate) fn configure_draft(
    provider: Provider,
    model: Option<String>,
    settings: ModelSettings,
    cx: &mut App,
) {
    let Some(hub) = fleet(cx) else { return };
    hub.update(cx, |f, cx| {
        let Some(key) = f.selected.as_ref() else {
            return;
        };
        let Some(choice) = f.choices.get_mut(key) else {
            return;
        };
        let Some(p) = f.clients.get(key) else { return };
        let client = p.read(cx);
        let name = agent(provider);
        if !client.online || !client.state.agents.iter().any(|a| a == name) {
            return;
        }
        if settings.needs_development() && client.access < Access::Development {
            f.note = "Changing access requires development access on this computer.".into();
            cx.notify();
            return;
        }
        if let Some(m) = model {
            if !choice.catalogs.get(name).is_some_and(|r| {
                r.as_ref()
                    .is_ok_and(|c| c.models.iter().any(|v| v["model"].as_str() == Some(&m)))
            }) {
                return;
            }
            if choice.agent != name {
                choice.settings = ModelSettings::default();
            }
            name.clone_into(&mut choice.agent);
            choice.model = Some(m);
            choice.settings.effort = None;
        }
        if settings.reset || settings.reset_access {
            choice.model = None;
            choice.settings.effort = None;
            if settings.reset_access {
                choice.settings.access = None;
            }
        }
        if settings.access.is_some() {
            choice.settings.access = settings.access;
        }
        if settings.effort.is_some() {
            choice.settings.effort = settings.effort;
        }
        if settings.speed.is_some() {
            choice.settings.speed = settings.speed;
        }
        f.note.clear();
        cx.notify();
    });
}

#[test]
fn home_launch_matches_displayed_astra_effort() {
    let mut choice = Choice {
        agent: "Codex".into(),
        model: Some("astra".into()),
        ..Default::default()
    };
    let mut catalog = ModelCatalog::default();
    catalog.models.push(serde_json::json!({
        "model":"astra", "defaultReasoningEffort":"medium",
        "supportedReasoningEfforts":[{"reasoningEffort":"medium"},{"reasoningEffort":"persistent"}]
    }));
    choice.catalogs.insert("Codex".into(), Ok(Rc::new(catalog)));
    let snapshot = choice.snapshot("local");
    assert_eq!(snapshot.resolved_effort.as_deref(), Some("medium"));
    assert_eq!(
        choice.launch_settings(&snapshot).effort.as_deref(),
        Some("medium")
    );
    assert!(choice.settings.effort.is_none());
    choice.settings.effort = Some("persistent".into());
    assert_eq!(
        choice
            .launch_settings(&choice.snapshot("local"))
            .effort
            .as_deref(),
        Some("persistent")
    );
    choice.settings.effort = None;
    choice.model = None;
    let mut configured = choice.snapshot("local");
    configured.resolved_effort = Some("persistent".into());
    assert!(choice.launch_settings(&configured).effort.is_none());
    choice.agent = "Claude".into();
    choice.model = Some("claude".into());
    assert!(choice.launch_settings(&configured).effort.is_none());
}
