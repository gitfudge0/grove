//! Translate a provider's proposed monitoring configuration into host-owned state.
use super::{Job, Trigger, Watch};
use serde::Deserialize;
use std::{num::NonZeroU64, path::Path};

pub const CONFIG_FENCE: &str = "grove-bot";

pub fn creation_request(description: &str) -> String {
    let body = format!(
        r#"Configure a Grove bot for the job below. This turn only configures monitoring. Use the current checkout context. Explain in one short first-person message what you will do and when. Ask a question only when a missing detail materially affects the job. If the source is unsupported, explain what is missing and omit the configuration. Grove watches while the app and local checkout are available. Supported observations are local Git HEAD changes, elapsed intervals in seconds and a checkout-relative file appearing. Multiple triggers are alternatives. Do not substitute a different source or imply external write access. When ready, append exactly one grove-bot fenced JSON object with name, instructions, required_tools (strings), stop_after_success (boolean), optional stop_when (a user-specified end condition), and triggers. Each trigger has one of these shapes: {{"kind":"git_head"}}, {{"kind":"interval","seconds":3600}}, {{"kind":"file_exists","path":"report.txt"}}. Use stop_after_success only for a job ending after its first successful action.

User's job:
{description}"#
    );
    crate::conversation_result::compose_request("bot setup", description, "", &body)
}

pub fn conversation_request(message: &str, existing: Option<&Job>) -> String {
    let context = existing.map_or("The job is awaiting clarification.", |job| {
        job.instructions.as_str()
    });
    let body = format!("Respond to this message in the bot's conversation. Current standing instructions: {context}. If the user is clarifying or revising the job, return a complete replacement configuration using the grove-bot schema from setup. Preserve all requirements the user has not changed, and explain the change. For a question about the job, answer normally and omit the configuration.\n\n{message}");
    crate::conversation_result::compose_request("bot setup", message, "", &body)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Definition {
    name: String,
    instructions: String,
    required_tools: Vec<String>,
    triggers: Vec<Source>,
    stop_after_success: bool,
    #[serde(default)]
    stop_when: Option<String>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Source {
    GitHead,
    Interval { seconds: NonZeroU64 },
    FileExists { path: String },
}

pub fn from_reply(reply: &str, now: u64) -> Result<Job, String> {
    let value = crate::conversation_result::json_payload(reply, CONFIG_FENCE)?;
    let spec: Definition = serde_json::from_value(value).map_err(|e| e.to_string())?;
    if spec.name.trim().is_empty()
        || spec.name.chars().count() > 80
        || spec.instructions.trim().is_empty()
        || spec.triggers.is_empty()
    {
        return Err("A bot needs a name, instructions and a supported trigger.".into());
    }
    let watches = spec
        .triggers
        .into_iter()
        .map(|source| {
            let trigger = match source {
                Source::GitHead => Trigger::GitHead { previous: None },
                Source::Interval { seconds } => Trigger::Interval {
                    seconds,
                    next: now
                        .checked_add(seconds.get())
                        .ok_or("Interval is too large")?,
                },
                Source::FileExists { path } => {
                    if !super::valid_relative_path(Path::new(&path)) {
                        return Err("Use a path within the checkout".to_string());
                    }
                    Trigger::FileExists {
                        relative_path: path,
                        was_true: false,
                    }
                }
            };
            Ok(Watch {
                trigger,
                pending: None,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(Job {
        name: spec.name,
        instructions: spec.instructions,
        required_tools: spec.required_tools,
        watches,
        stop_after_success: spec.stop_after_success,
        stop_when: spec.stop_when.filter(|s| !s.trim().is_empty()),
        paused: false,
        finished: false,
        runs: vec![],
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    #[test]
    fn provider_configuration_carries_no_operational_state() {
        let reply = "I'll check every hour.\n```grove-bot\n{\"name\":\"Check reports\",\"instructions\":\"Summarize new reports\",\"required_tools\":[],\"stop_after_success\":false,\"triggers\":[{\"kind\":\"interval\",\"seconds\":3600}]}\n```";
        let job = from_reply(reply, 100).unwrap();
        assert!(matches!(
            job.watches[0].trigger,
            Trigger::Interval { next: 3700, .. }
        ));
        assert!(from_reply(&reply.replace("interval", "webhook"), 0).is_err());
    }
}
