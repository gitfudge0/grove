//! Durable inbox projection for dormant bots. The full response stays in the transcript.
use crate::codex::Snapshot;
use serde::{Deserialize, Serialize};

pub fn display_message(kind: &str, raw: &str) -> String {
    let workflow = if raw.starts_with("Grove captured bot run request.\n") {
        "bot run"
    } else {
        "bot setup"
    };
    let visible = crate::conversation_result::display_text(
        workflow,
        super::creation::CONFIG_FENCE,
        kind,
        raw,
    );
    if matches!(kind, "agentMessage" | "assistant") {
        let visible = if super::output::from_message(&visible).is_some() {
            crate::conversation_result::display_text(workflow, super::output::FENCE, kind, &visible)
        } else {
            visible
        };
        if visible.trim() == "GROVE_BOT_QUIET" {
            return String::new();
        }
        for prefix in ["GROVE_BOT_BLOCKED ", "GROVE_BOT_FINISHED "] {
            if let Some(rest) = visible.trim_start().strip_prefix(prefix) {
                return rest.trim().to_owned();
            }
        }
        return visible;
    }
    visible
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub received_ms: u64,
    pub preview: String,
    pub unread: bool,
    id: String,
}

impl Message {
    pub fn from_transcript(state: &Snapshot, previous: Option<&Self>) -> Option<Self> {
        // A streaming response is not a delivered inbox message. Earlier finished turns
        // remain eligible even when a scheduled quiet check is in progress.
        let active_start = (state.status.busy() || state.turn_id.is_some())
            .then(|| {
                state
                    .saved
                    .items
                    .iter()
                    .rposition(|i| i["type"] == "userMessage")
            })
            .flatten();
        state
            .saved
            .items
            .iter()
            .enumerate()
            .rev()
            .find_map(|(index, item)| {
                let kind = item["type"].as_str()?;
                if kind != "userMessage" && kind != "agentMessage" {
                    return None;
                }
                let assistant = kind == "agentMessage";
                if assistant
                    && (item["phase"] == "commentary"
                        || active_start.is_some_and(|start| index > start))
                {
                    return None;
                }
                let text = crate::provider::item_text(item);
                if !assistant && text.starts_with("Grove captured bot run request.\n") {
                    return None;
                }
                let mut visible = display_message(kind, &text);
                if assistant && visible.is_empty() {
                    if let Some(output) = super::output::from_message(&text) {
                        visible = output
                            .attachments
                            .into_iter()
                            .map(|a| a.title)
                            .collect::<Vec<_>>()
                            .join(" · ");
                    }
                }
                let text = visible;
                let text = text.trim();
                if text.is_empty() {
                    return None;
                }
                let id = item["id"]
                    .as_str()
                    .map_or_else(|| format!("{kind}-{index}"), str::to_string);
                let received_ms = item["groveReceivedAt"].as_u64().unwrap_or_default();
                let preview = text
                    .chars()
                    .take(280)
                    .collect::<String>()
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                let unread = if let Some(old) = previous.filter(|old| old.id == id) {
                    old.unread
                } else {
                    assistant && received_ms > 0
                };
                Some(Self {
                    received_ms,
                    preview,
                    unread,
                    id,
                })
            })
    }

    pub fn save(&self, key: &str) -> Result<(), String> {
        let path = super::job_path(key)?.with_extension("inbox.json");
        let bytes = serde_json::to_vec(self).map_err(|error| error.to_string())?;
        crate::storage::write_atomic_private(&path, &bytes).map_err(|error| error.to_string())
    }

    pub fn load(key: &str) -> Option<Self> {
        let path = super::job_path(key).ok()?.with_extension("inbox.json");
        serde_json::from_slice(&fs_err::read(path).ok()?).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codex::{Provider, SavedSession, Status};
    use serde_json::json;

    #[test]
    fn inbox_tracks_only_delivered_messages_for_both_providers() {
        for provider in [Provider::Codex, Provider::Claude] {
            let mut state = Snapshot::new(SavedSession::empty(
                "id".into(),
                provider,
                "".into(),
                "/work".into(),
            ));
            state.status = Status::Done;
            let setup = crate::conversation_result::compose_request(
                "bot setup",
                "My brief",
                "",
                "internal",
            );
            state.saved.items.push(json!({"type":"userMessage","id":"u","groveReceivedAt":1100,"content":[{"type":"text","text":setup}]}));
            let user = Message::from_transcript(&state, None).unwrap();
            assert_eq!(user.preview, "My brief");
            assert!(!user.unread);
            state.saved.items.push(json!({"type":"agentMessage","id":"a","phase":"final_answer","groveReceivedAt":1200,"text":"Draft ready.\n```grove-bot\n{}\n```"}));
            let mut delivered = Message::from_transcript(&state, Some(&user)).unwrap();
            assert_eq!(delivered.preview, "Draft ready.");
            assert_eq!(delivered.received_ms, 1200);
            assert!(delivered.unread);
            delivered.unread = false;
            let check = crate::conversation_result::compose_request(
                "bot run",
                "A scheduled check",
                "",
                "internal",
            );
            state.saved.items.push(
                json!({"type":"userMessage","id":"run","content":[{"type":"text","text":check}]}),
            );
            state.saved.items.push(json!({"type":"agentMessage","id":"comment","phase":"commentary","text":"checking sources"}));
            state.saved.items.push(json!({"type":"agentMessage","id":"result","phase":"final_answer","text":"GROVE_BOT_QUIET"}));
            assert_eq!(
                Message::from_transcript(&state, Some(&delivered)),
                Some(delivered)
            );
            assert_eq!(
                display_message("assistant", "GROVE_BOT_BLOCKED Supply a source."),
                "Supply a source."
            );
        }
    }
}
