//! Explicit display allowlists. Never copy private reasoning or provider state.
use super::*;
use grove_core::provider::{self, SessionNoticeKind, SessionReview, Snapshot, TranscriptItems};
use serde_json::{json, Value};
use std::collections::HashMap;

pub(super) fn project(item: &Value, access: Access) -> Value {
    if access == Access::View {
        return Value::Null;
    }
    let mut out = json!({});
    let fields: &[&str] = match item["type"].as_str().unwrap_or_default() {
        "reasoning" if item["summary"].as_array().is_some_and(|a| !a.is_empty()) => &["summary"],
        // An identified block can show Thinking even without a public summary.
        "reasoning" if item["id"].is_string() => &[],
        "subAgentActivity" => &["name", "activity", "agentId", "role", "text", "task"],
        "commandExecution" => &["command", "aggregatedOutput", "exitCode", "commandActions"],
        "fileChange" => &["changes", "diff", "output"],
        "mcpToolCall" | "dynamicToolCall" => &[
            "server",
            "arguments",
            "progress",
            "result",
            "error",
            "contentItems",
            "success",
        ],
        "webSearch" => &["query", "action"],
        "collabAgentToolCall" => &["agentsStates", "receiverThreadIds", "prompt"],
        "imageGeneration" => &["revisedPrompt", "result"],
        "imageView" => &["path"],
        _ => return Value::Null,
    };
    for key in [
        "id",
        "type",
        "turnId",
        "status",
        "tool",
        "groveReceivedAt",
        "durationMs",
    ] {
        if let Some(v) = item.get(key) {
            out[key] = v.clone();
        }
    }
    if access == Access::Development
        || grove_core::activity::is_internal(item)
        || item["type"] == "reasoning"
    {
        for &key in fields {
            if let Some(v) = item.get(key) {
                out[key] = v.clone();
            }
        }
    }
    out
}

// Send elapsed time, not a wall clock from a different machine. Reconstruct
// once at receipt so reapplying the same history cannot reset the timer.
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(into = "u64", try_from = "u64")]
struct Observation(Instant);
impl From<Observation> for u64 {
    fn from(value: Observation) -> Self {
        value.0.elapsed().as_millis() as u64
    }
}
impl TryFrom<u64> for Observation {
    type Error = &'static str;
    fn try_from(ms: u64) -> Result<Self, Self::Error> {
        Instant::now()
            .checked_sub(Duration::from_millis(ms))
            .map(Self)
            .ok_or("Invalid observation age")
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Details {
    pub review: SessionReview,
    editable: Vec<(String, bool)>,
    edited: u64,
    attempts: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    reused_items: Vec<String>,
    children: HashMap<String, (TranscriptItems, bool, bool, bool)>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    observed_ms: HashMap<String, Observation>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    refreshing: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    evicted: Vec<String>,
    skills: Vec<Value>,
    context: Option<provider::ContextDetails>,
    compacting: bool,
    cleared: u64,
    reconnecting: bool,
    notice: Option<(u8, String, Option<i64>)>,
    usage: Option<grove_core::account_usage::AccountUsage>,
}
impl Details {
    pub(super) fn restore_children(&mut self, previous: &Self) -> Result<()> {
        for id in self.reused_items.drain(..) {
            let old = previous
                .children
                .get(&id)
                .context("Missing previous child")?;
            let child = self
                .children
                .get_mut(&id)
                .context("Missing child metadata")?;
            ensure!(child.0.is_empty(), "Conflicting child history");
            child.0 = old.0.clone();
        }
        Ok(())
    }
    pub(super) fn capture(
        s: &Snapshot,
        access: Access,
        previous: Option<&HashMap<String, u64>>,
    ) -> Self {
        let mut reused_items = vec![];
        let control = access >= Access::Agents;
        let mut children = HashMap::new();
        let mut observed_ms = HashMap::new();
        let mut refreshing = Vec::new();
        if control {
            for (id, child) in &s.subagent_activity {
                if let Some(at) = child.observed_at {
                    observed_ms.insert(id.clone(), Observation(at));
                }
                if child.refreshing {
                    refreshing.push(id.clone());
                }
                let items = if previous.and_then(|p| p.get(id)) == Some(&child.items.revision()) {
                    reused_items.push(id.clone());
                    Vec::new()
                } else {
                    child
                        .items
                        .iter()
                        .map(|i| super::history::project(i, access, false))
                        .filter(|i| !i.is_null())
                        .collect::<Vec<_>>()
                };
                children.insert(
                    id.clone(),
                    (
                        items.into(),
                        child.observed_at.is_some(),
                        child.refresh_error,
                        child.truncated,
                    ),
                );
            }
        }
        Self {
            review: s.saved.session_review.clone(),
            children,
            observed_ms,
            refreshing,
            evicted: if control {
                s.subagent_activity_evicted.iter().cloned().collect()
            } else {
                Vec::new()
            },
            reused_items,
            edited: s.edited_messages,
            attempts: s.rewind_attempts,
            editable: if control
                && s.edit_supported
                && !s.status.busy()
                && s.queued_prompts.is_empty()
                && s.saved.pending_edit.is_none()
            {
                s.saved
                    .edit_checkpoints
                    .iter()
                    .filter(|c| c.turn_id.is_some())
                    .filter_map(|c| {
                        let item = s
                            .saved
                            .items
                            .get(c.start_item..)?
                            .iter()
                            .find(|v| v["type"] == "userMessage")?;
                        if s.saved.provider == provider::Provider::Claude
                            && item["claudeHumanUuid"].as_str().is_none()
                        {
                            return None;
                        }
                        Some((
                            item["id"].as_str()?.to_owned(),
                            access == Access::Development && c.files.is_some(),
                        ))
                    })
                    .collect()
            } else {
                vec![]
            },
            skills: if control {
                s.skills.iter().map(|v|json!({"name":v["name"],"description":v["description"],"enabled":v["enabled"]})).collect()
            } else {
                vec![]
            },
            context: control.then(|| s.saved.context_details.clone()).flatten(),
            cleared: s.cleared_conversations,
            compacting: s.compacting,
            reconnecting: s.reconnecting,
            notice: s.notice.as_ref().map(|n| {
                (
                    match n.kind {
                        SessionNoticeKind::Retrying => 0,
                        SessionNoticeKind::Stopped => 1,
                        SessionNoticeKind::UsageLimit => 2,
                    },
                    n.body.clone(),
                    n.reset_at,
                )
            }),
            usage: control.then(|| s.account_usage.clone()).flatten(),
        }
    }
    pub(super) fn checkpoint(&self, id: &str) -> Option<bool> {
        self.editable
            .iter()
            .find(|(k, _)| k == id)
            .map(|(_, files)| *files)
    }
    pub(super) fn apply(&self, s: &mut Snapshot) {
        s.rewind_attempts = self.attempts;
        s.edited_messages = self.edited;
        s.saved.session_review.clone_from(&self.review);
        s.subagent_activity.clear();
        s.subagent_activity_evicted = self.evicted.iter().cloned().collect();
        for (id, (items, live, error, truncated)) in &self.children {
            let a = s.subagent_activity.entry(id.clone()).or_default();
            a.items = items.clone();
            a.observed_at = self
                .observed_ms
                .get(id)
                .map(|at| at.0)
                .or_else(|| live.then(Instant::now));
            a.refreshing = self.refreshing.contains(id);
            a.refresh_error = *error;
            a.truncated = *truncated;
        }
        s.skills = self.skills.clone().into();
        s.saved.context_details.clone_from(&self.context);
        s.compacting = self.compacting;
        s.cleared_conversations = self.cleared;
        s.reconnecting = self.reconnecting;
        s.account_usage.clone_from(&self.usage);
        s.notice = self
            .notice
            .as_ref()
            .map(|(kind, body, reset_at)| provider::SessionNotice {
                kind: match kind {
                    0 => SessionNoticeKind::Retrying,
                    1 => SessionNoticeKind::Stopped,
                    _ => SessionNoticeKind::UsageLimit,
                },
                provider: s.saved.provider.label(),
                body: body.clone(),
                reset_at: *reset_at,
                usage_url: None,
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn display_data_tracks_grants_and_review_receipts_for_both_providers() {
        for provider in [provider::Provider::Codex, provider::Provider::Claude] {
            let mut host = Snapshot::new(provider::SavedSession::empty(
                "host".into(),
                provider,
                "test".into(),
                "/host".into(),
            ));
            host.saved.session_review.summary = "Ready for review".into();
            host.skills =
                vec![json!({"name":"review","path":"/private","description":"Review changes"})]
                    .into();
            host.subagent_activity
                .entry("child".into())
                .or_default()
                .items
                .push(json!({"type":"agentMessage","text":"Tests passed"}));
            let mut mirror = host.clone();
            Details::capture(&host, Access::Development, None).apply(&mut mirror);
            assert_eq!(mirror.saved.session_review.summary, "Ready for review");
            assert_eq!(
                mirror.subagent_activity["child"].items[0]["text"],
                "Tests passed"
            );
            assert!(mirror.skills[0].get("path").is_none());
            Details::capture(&host, Access::View, None).apply(&mut mirror);
            assert!(mirror.skills.is_empty() && mirror.subagent_activity.is_empty());
            let item = json!({"type":"commandExecution","command":"run","aggregatedOutput":"output","exitCode":1});
            assert_eq!(
                project(&item, Access::Development)["aggregatedOutput"],
                "output"
            );
            assert!(project(&item, Access::Agents).get("command").is_none());
            assert!(project(&item, Access::View).is_null());
            let thought = json!({"type":"reasoning","content":["private"],"summary":["summary"]});
            let row = project(&thought, Access::Development);
            assert!(row.get("content").is_none());
            assert_eq!(row["summary"][0], "summary");
        }
    }
}
