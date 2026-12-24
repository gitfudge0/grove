//! Metadata only. Credentials, command arguments, roots and provider state stay on the host.
use super::*;
use grove_core::provider::{Action, Provider, Snapshot, Speed};
use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ModelCatalog {
    pub provider: Provider,
    pub models: grove_core::provider::SharedValues,
    model: Option<String>,
    resolved_model: Option<String>,
    effort: Option<String>,
    resolved_effort: Option<String>,
    access: Option<String>,
    resolved_access: Option<String>,
    #[serde(default)]
    yolo_access: bool,
    speed: Option<Speed>,
    reported_speed: Option<String>,
    speed_disabled_reason: Option<String>,
    permission_modes: Vec<String>,
    sandbox: Option<String>,
    approval: Option<String>,
}
impl ModelCatalog {
    pub fn from_snapshot(s: &Snapshot) -> Self {
        let models = s
            .models
            .iter()
            .map(|row| {
                let mut value = serde_json::Map::new();
                for key in [
                    "model",
                    "id",
                    "displayName",
                    "resolvedModel",
                    "isLegacy",
                    "isDefault",
                    "defaultReasoningEffort",
                    "supportedReasoningEfforts",
                    "serviceTiers",
                    "additionalSpeedTiers",
                    "supportsFastMode",
                ] {
                    if let Some(v) = row.get(key) {
                        value.insert(key.into(), v.clone());
                    }
                }
                Value::Object(value)
            })
            .collect();
        Self {
            provider: s.saved.provider,
            models,
            model: s.model.clone(),
            resolved_model: s.resolved_model.clone(),
            effort: s.effort.clone(),
            resolved_effort: s.resolved_effort.clone(),
            access: s.access.clone(),
            resolved_access: s.resolved_access.clone(),
            yolo_access: s.has_yolo_access(),
            speed: s.saved.composer.speed,
            reported_speed: s.reported_speed.clone(),
            speed_disabled_reason: s.speed_disabled_reason.clone(),
            permission_modes: s
                .permission_modes
                .iter()
                .filter(|m| grove_core::claude::can_select_permission_mode(&s.saved, m))
                .cloned()
                .collect(),
            sandbox: s
                .sandbox
                .as_ref()
                .and_then(|v| v["type"].as_str())
                .map(str::to_owned),
            approval: s
                .approval_policy
                .as_ref()
                .and_then(Value::as_str)
                .map(str::to_owned),
        }
    }
    pub fn apply(&self, s: &mut Snapshot) {
        s.saved.provider = self.provider;
        s.models = self.models.clone();
        s.model.clone_from(&self.model);
        s.resolved_model.clone_from(&self.resolved_model);
        s.effort.clone_from(&self.effort);
        s.resolved_effort.clone_from(&self.resolved_effort);
        s.access.clone_from(&self.access);
        s.resolved_access.clone_from(&self.resolved_access);
        s.remote_yolo_access = self.yolo_access;
        s.saved.composer.speed = self.speed;
        s.reported_speed.clone_from(&self.reported_speed);
        s.speed_disabled_reason
            .clone_from(&self.speed_disabled_reason);
        s.permission_modes.clone_from(&self.permission_modes);
        s.sandbox = self
            .sandbox
            .as_ref()
            .map(|kind| serde_json::json!({"type":kind}));
        s.approval_policy = self.approval.clone().map(Value::String);
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ModelSettings {
    pub effort: Option<String>,
    pub access: Option<String>,
    pub speed: Option<Speed>,
    pub reset: bool,
    pub reset_access: bool,
}
impl ModelSettings {
    pub fn needs_development(&self) -> bool {
        self.access.is_some() || self.reset_access
    }
    /// Check a complete request against the current transport before emitting any actions.
    pub fn actions(&self, model: Option<String>, s: &Snapshot) -> Result<Vec<Action>> {
        let mut actions = Vec::new();
        if self.reset_access {
            actions.push(Action::ResetConfiguration);
        } else if self.reset {
            actions.push(Action::ResetModelEffort);
        }
        if let Some(name) = &model {
            ensure!(
                name.len() <= 256
                    && s.models
                        .iter()
                        .any(|row| row["model"].as_str() == Some(name)),
                "Selected model unavailable"
            );
        }
        let mut next = s.clone();
        if model.is_some() {
            next.model.clone_from(&model);
        }
        if let Some(effort) = &self.effort {
            ensure!(
                next.speed_model()
                    .and_then(|m| m["supportedReasoningEfforts"].as_array())
                    .is_some_and(|choices| choices
                        .iter()
                        .any(|v| v["reasoningEffort"].as_str() == Some(effort))),
                "Selected effort unavailable"
            );
        }
        if let Some(access) = &self.access {
            let valid = match s.saved.provider {
                Provider::Codex => matches!(
                    access.as_str(),
                    "read-only" | "workspace-write" | "full-access"
                ),
                Provider::Claude => {
                    s.permission_modes.contains(access)
                        && grove_core::claude::can_select_permission_mode(&s.saved, access)
                }
            };
            ensure!(valid, "Selected access unavailable");
        }
        if model.is_some() || self.effort.is_some() || self.access.is_some() {
            actions.push(Action::Configure {
                model,
                effort: self.effort.clone(),
                access: self.access.clone(),
            });
        }
        if let Some(speed) = self.speed {
            ensure!(
                next.speed_unavailable(speed).is_none(),
                "Selected speed unavailable"
            );
            actions.push(Action::SetSpeed(speed));
        }
        Ok(actions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn codex_and_claude_mirror_actual_yolo_access_without_launch_arguments() {
        for (provider, mode) in [
            (Provider::Codex, "full-access"),
            (Provider::Claude, "bypassPermissions"),
        ] {
            let saved = grove_core::provider::SavedSession::empty(
                "key".into(),
                provider,
                "repo".into(),
                "/repo".into(),
            );
            let mut mirror = Snapshot::new(saved.clone());
            let mut host = Snapshot::new(saved);
            host.access = Some(mode.into());
            assert!(!ModelCatalog::from_snapshot(&host).yolo_access);
            host.saved.config_args = provider
                .launch_options(&provider.agent().launch_args_for_backend(true, true, false))
                .unwrap()
                .0;
            let mut wire = serde_json::to_value(ModelCatalog::from_snapshot(&host)).unwrap();
            assert_eq!(wire["yolo_access"], true);
            assert!(wire.get("config_args").is_none());
            serde_json::from_value::<ModelCatalog>(wire.clone())
                .unwrap()
                .apply(&mut mirror);
            assert!(mirror.has_yolo_access());
            assert_eq!(mirror.saved.config_args, [] as [String; 0]);
            wire.as_object_mut().unwrap().remove("yolo_access");
            serde_json::from_value::<ModelCatalog>(wire)
                .unwrap()
                .apply(&mut mirror);
            assert!(!mirror.has_yolo_access());
            host.access = Some(
                if provider == Provider::Codex {
                    "read-only"
                } else {
                    "default"
                }
                .into(),
            );
            assert!(!ModelCatalog::from_snapshot(&host).yolo_access);
        }
    }

    #[test]
    fn advertised_settings_round_trip_without_host_launch_args() {
        for provider in [Provider::Codex, Provider::Claude] {
            let mut s = Snapshot::new(grove_core::provider::SavedSession::empty(
                "key".into(),
                provider,
                "repo".into(),
                "/repo".into(),
            ));
            s.saved.config_args.push("private".into());
            s.models=vec![serde_json::json!({"model":"on-host","displayName":"Host label","supportedReasoningEfforts":[{"reasoningEffort":"high"}],"secret":"private"})].into();
            let wire = serde_json::to_string(&ModelCatalog::from_snapshot(&s)).unwrap();
            assert!(!wire.contains("private"));
            let catalog: ModelCatalog = serde_json::from_str(&wire).unwrap();
            assert_eq!(catalog.models[0]["displayName"], "Host label");
            let mut settings = ModelSettings {
                effort: Some("high".into()),
                ..Default::default()
            };
            assert!(settings.actions(Some("on-host".into()), &s).is_ok());
            assert!(settings.actions(Some("local".into()), &s).is_err());
            settings.speed = Some(Speed::Fast);
            assert!(settings.actions(Some("on-host".into()), &s).is_err());
            settings.access = Some("full-access".into());
            assert_eq!(
                Op::Configure {
                    model: None,
                    settings
                }
                .access(),
                Access::Development
            );
        }
    }
}
