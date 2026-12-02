//! Durable inbox projection for dormant bots. The full response stays in the transcript.
use crate::codex::{self, Snapshot};
use serde::{Deserialize, Serialize};

/// Only a scheduler-owned turn with a purely quiet final result is transparent
/// to the shared session review. Ordinary chat can discuss the marker literally.
pub(crate) fn quiet_check_period(items: &[crate::provider::TranscriptItem], key: &str) -> bool {
    let mut users = items.iter().filter(|item| item["type"] == "userMessage");
    let Some(prompt) = users
        .next()
        .and_then(|item| item["content"].as_array())
        .and_then(|parts| parts.first())
        .and_then(|part| part["text"].as_str())
    else {
        return false;
    };
    if !super::is_check_request(prompt) || users.next().is_some() {
        return false;
    }
    let mut replies = items
        .iter()
        .filter(|item| item["type"] == "agentMessage" && item["phase"] != "commentary")
        .peekable();
    replies.peek().is_some()
        && replies.all(|item| {
            item["text"].as_str().is_some_and(|text| {
                crate::review_brief::display_text(text).trim() == "GROVE_BOT_QUIET"
            })
        })
        && super::existing_job_path(key).is_some()
}

pub fn display_message(kind: &str, raw: &str) -> String {
    let workflow = if super::is_check_request(raw) {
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
        let visible = crate::review_brief::display_text(&visible);
        return match super::RunOutcome::from_marker(&visible) {
            Some(super::RunOutcome::Quiet) => String::new(),
            Some(
                super::RunOutcome::NeedsAttention { reason }
                | super::RunOutcome::EndConditionMet { reason },
            ) => reason,
            _ => visible,
        };
    }
    visible
}

const PREVIEW_VERSION: u8 = 3;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub received_ms: u64,
    pub preview: String,
    pub unread: bool,
    id: String,
    #[serde(default)]
    preview_version: u8,
}

fn compact_preview(text: &str) -> String {
    text.split_whitespace()
        .flat_map(|word| word.chars().chain(std::iter::once(' ')))
        .take(280)
        .collect::<String>()
        .trim_end()
        .to_owned()
}

pub fn markdown_preview(text: &str) -> String {
    use markdown::mdast::Node;
    fn append(node: &Node, out: &mut String) {
        match node {
            Node::Break(_) => out.push(' '),
            Node::Image(image) => out.push_str(&image.alt),
            Node::ImageReference(image) => out.push_str(&image.alt),
            _ => {
                if let Some(children) = node.children() {
                    for child in children {
                        append(child, out);
                    }
                } else {
                    out.push_str(&node.to_string());
                }
                if matches!(
                    node,
                    Node::Heading(_) | Node::Paragraph(_) | Node::Code(_) | Node::TableCell(_)
                ) {
                    out.push(' ');
                }
            }
        }
    }
    let Ok(root) = markdown::to_mdast(text, &markdown::ParseOptions::gfm()) else {
        return compact_preview(text);
    };
    let mut out = String::new();
    append(&root, &mut out);
    compact_preview(&out)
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
        // Starting also describes a provider reconnecting to completed history.
        // The closed period is stronger evidence than its temporary busy state.
        let delivered_end = state
            .saved
            .work_periods
            .iter()
            .rev()
            .find_map(|period| period.end_item)
            .unwrap_or(0);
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
                        || (index >= delivered_end
                            && active_start.is_some_and(|start| index > start)))
                {
                    return None;
                }
                // An older delivered answer cannot be streaming in this turn.
                if assistant && active_start.is_some_and(|start| index < start) {
                    if let Some(old) = previous.filter(|old| {
                        old.preview_version == PREVIEW_VERSION && old.matches_item(index, item)
                    }) {
                        return Some(old.clone());
                    }
                }
                let text = crate::provider::item_text(item);
                if !assistant && super::is_check_request(&text) {
                    return None;
                }
                let mut visible = display_message(kind, &text);
                if assistant && !visible.is_empty() {
                    visible = markdown_preview(&visible);
                } else if assistant {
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
                let preview = compact_preview(text);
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
                    preview_version: PREVIEW_VERSION,
                })
            })
    }

    pub fn save(&self, key: &str) -> Result<(), String> {
        let path = super::job_path(key)?.with_extension("inbox.json");
        let _guard = super::edit_guard(&path).map_err(|error| error.to_string())?;
        self.save_at(&path)
    }

    fn save_at(&self, path: &std::path::Path) -> Result<(), String> {
        let bytes = serde_json::to_vec(self).map_err(|error| error.to_string())?;
        crate::storage::write_atomic_private(path, &bytes).map_err(|error| error.to_string())
    }

    pub fn load(key: &str) -> Option<Self> {
        let path = super::job_path(key).ok()?.with_extension("inbox.json");
        let bytes = fs_err::read(&path).ok()?;
        let old: Self = serde_json::from_slice(&bytes).ok()?;
        if old.preview_version == PREVIEW_VERSION {
            return Some(old);
        }
        // Legacy receipts have no author field. Recover from the originating message
        // so literal user text survives and quiet runs never become unread again.
        let saved = codex::load_active_session(key).or_else(|_| codex::load_history_session(key));
        let Ok(saved) = saved else {
            return Some(old);
        };
        let projected = old.restore_preview(saved)?;
        // Reprojection can read a long transcript. Take the receipt writer lock
        // only to compare and replace, so a concurrent read or delivery wins.
        if projected.preview_version == PREVIEW_VERSION {
            if let Ok(_guard) = super::edit_guard(&path) {
                if let Ok(current) = fs_err::read(&path) {
                    if current != bytes {
                        return serde_json::from_slice(&current).ok();
                    }
                    if let Err(error) = projected.save_at(&path) {
                        tracing::warn!(%error, "Unable to migrate bot inbox preview");
                    }
                }
            }
        }
        Some(projected)
    }

    // Match the delivered receipt to the exact scheduler-owned turn. A later quiet
    // check does not replace the last visible update, but an ordinary reply does.
    pub fn is_check_update(&self, state: &Snapshot, job: &super::Job) -> bool {
        if job.runs.is_empty() {
            return false;
        }
        let mut items = state.saved.items.iter().enumerate().rev();
        let Some((_, message)) = items.find(|(index, item)| self.matches_item(*index, item)) else {
            return false;
        };
        message["type"] == "agentMessage"
            && items
                .find(|(_, item)| item["type"] == "userMessage")
                .and_then(|(_, item)| item["content"].as_array())
                .is_some_and(|parts| {
                    parts.iter().any(|part| {
                        part["text"]
                            .as_str()
                            .is_some_and(|text| job.runs.iter().rev().any(|run| run.prompt == text))
                    })
                })
    }

    fn matches_item(&self, index: usize, item: &serde_json::Value) -> bool {
        item["id"].as_str().map_or_else(
            || {
                item["type"]
                    .as_str()
                    .is_some_and(|kind| self.id == format!("{kind}-{index}"))
            },
            |id| self.id == id,
        )
    }

    fn restore_preview(self, mut saved: codex::SavedSession) -> Option<Self> {
        let Some(index) = saved
            .items
            .iter()
            .enumerate()
            .rposition(|(index, item)| self.matches_item(index, item))
        else {
            return Some(self);
        };
        // Older reconnects could replace a delivered reply with its user prompt.
        // Recover that same completed turn without reading a later turn into it.
        let mut end = index + 1;
        if saved.items[index]["type"] == "userMessage" {
            if let Some(period_end) = saved.work_periods.iter().find_map(|period| {
                period
                    .end_item
                    .filter(|end| period.start_item <= index && index < *end)
            }) {
                end = saved
                    .items
                    .iter()
                    .enumerate()
                    .take(period_end)
                    .skip(index + 1)
                    .find(|(_, item)| item["type"] == "userMessage")
                    .map_or(period_end, |(i, _)| i);
            }
        }
        saved.items.truncate(end);
        let mut state = Snapshot::new(saved);
        state.status = codex::Status::Done;
        let mut message = Self::from_transcript(&state, Some(&self))?;
        if message.id != self.id {
            message.unread = false;
        }
        Some(message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codex::{Provider, SavedSession, Status};
    use serde_json::json;

    #[test]
    fn restored_legacy_preview_uses_the_author_and_preserves_read_state() {
        let mut saved =
            SavedSession::empty("id".into(), Provider::Codex, "".into(), "/work".into());
        let text = "Public text <grove-review-summary>Private details</grove-review-summary>";
        saved
            .items
            .push(json!({"type":"userMessage","id":"u","content":[{"type":"text","text":text}]}));
        saved
            .items
            .push(json!({"type":"agentMessage","id":"a","phase":"final_answer","text":text}));
        let legacy = |id| {
            serde_json::from_value::<Message>(json!({
            "received_ms": 0, "preview":"Public text <grove-review-sum", "unread": false, "id": id
        })).unwrap()
        };

        assert_eq!(
            legacy("u").restore_preview(saved.clone()).unwrap().preview,
            text
        );
        let restored = legacy("a").restore_preview(saved).unwrap();
        assert_eq!(restored.preview, "Public text");
        assert!(!restored.unread);
    }

    #[test]
    fn reconnect_preserves_completed_reply_and_repairs_its_stale_user_receipt() {
        for provider in [Provider::Claude, Provider::Codex] {
            let mut state = Snapshot::new(SavedSession::empty(
                "id".into(),
                provider,
                "".into(),
                "/work".into(),
            ));
            let user = |id, text| json!({"id":id,"type":"userMessage","content":[{"type":"text","text":text}]});
            let reply = |id, text| json!({"id":id,"type":"agentMessage","phase":"final_answer","text":text,"groveReceivedAt":42});
            state
                .saved
                .items
                .push(json!({"type":"providerNotice","id":"notice"}));
            state.saved.items.push(user("u", "Write about a robin"));
            state
                .saved
                .items
                .push(reply("a", "Here is the draft titled **Robin**."));
            state.saved.work_periods.push(crate::provider::WorkPeriod {
                start_item: 1,
                end_item: Some(3),
                duration_ms: Some(10),
                subagents: vec![],
            });
            state.status = Status::Starting;
            state.reconnecting = true;
            let stale = serde_json::from_value::<Message>(json!({"id":"u","received_ms":35,"preview":"Write about a robin","unread":false,"preview_version":2})).unwrap();
            let restored = stale.restore_preview(state.saved.clone()).unwrap();
            assert_eq!(restored.preview, "Here is the draft titled Robin.");
            assert!(!restored.unread);
            assert_eq!(
                Message::from_transcript(&state, Some(&restored)).unwrap(),
                restored
            );
            state.saved.items.push(user("u2", "Make it shorter"));
            state.saved.work_periods.push(crate::provider::WorkPeriod {
                start_item: 3,
                end_item: None,
                duration_ms: None,
                subagents: vec![],
            });
            state.status = Status::Working;
            state.turn_id = Some("new".into());
            state.saved.items.push(reply("stream", "Partial answer"));
            assert_eq!(
                Message::from_transcript(&state, Some(&restored))
                    .unwrap()
                    .id,
                "u2"
            );
            state.saved.items.truncate(2);
            state.saved.work_periods.clear();
            assert_eq!(
                Message::from_transcript(&state, Some(&restored))
                    .unwrap()
                    .id,
                "u"
            );
        }
    }

    #[test]
    fn scheduled_result_markers_accept_multiline_reports_and_preserve_literal_prefixes() {
        use crate::bots::RunOutcome;
        let report = "Sunrise\n\nThe first scheduled check has reported Sunrise.";
        let finished = format!("GROVE_BOT_FINISHED\n\n{report}");
        assert_eq!(
            RunOutcome::from_response(Ok(finished.clone())),
            RunOutcome::EndConditionMet {
                reason: report.into()
            }
        );
        assert_eq!(display_message("agentMessage", &finished), report);
        let blocked = "GROVE_BOT_BLOCKED\n\nAdd the missing source.";
        assert_eq!(
            RunOutcome::from_response(Ok(blocked.into())),
            RunOutcome::NeedsAttention {
                reason: "Add the missing source.".into()
            }
        );
        assert_eq!(
            display_message("assistant", blocked),
            "Add the missing source."
        );
        for literal in ["GROVE_BOT_BLOCKED_BY_DESIGN", "GROVE_BOT_FINISHEDNESS"] {
            assert_eq!(display_message("agentMessage", literal), literal);
            assert_eq!(
                RunOutcome::from_response(Ok(literal.into())),
                RunOutcome::Completed {
                    summary: Some(literal.into())
                }
            );
        }
        let mut saved =
            SavedSession::empty("id".into(), Provider::Codex, "".into(), "/work".into());
        saved
            .items
            .push(json!({"id":"a","type":"agentMessage","phase":"final_answer","text":finished}));
        let old:Message = serde_json::from_value(json!({"received_ms":32,"preview":compact_preview(&finished),"plain_preview":true,"unread":false,"id":"a"})).unwrap();
        assert_eq!(old.preview_version, 0);
        let migrated = old.restore_preview(saved).unwrap();
        assert_eq!(migrated.preview, compact_preview(report));
        assert!(!migrated.unread);
    }

    #[test]
    fn preview_formats_assistant_markdown_and_preserves_user_literals() {
        let mut state = Snapshot::new(SavedSession::empty(
            "id".into(),
            Provider::Claude,
            "".into(),
            "/work".into(),
        ));
        state.status = Status::Done;
        let text = "Here is **Robin**.\n\n> Read [the note](https://example.com).\n\n- Keep `**literal**`.\n- Visit ![Garden](garden.png).";
        state
            .saved
            .items
            .push(json!({"type":"userMessage","id":"u","content":[{"type":"text","text":text}]}));
        let user = Message::from_transcript(&state, None).unwrap();
        assert!(user.preview.contains("**Robin**"));
        state
            .saved
            .items
            .push(json!({"type":"agentMessage","id":"a","phase":"final_answer","text":text}));
        let delivered = Message::from_transcript(&state, None).unwrap();
        assert_eq!(
            delivered.preview,
            "Here is Robin. Read the note. Keep **literal**. Visit Garden."
        );
        assert_eq!(
            delivered.clone().restore_preview(state.saved).unwrap(),
            delivered
        );
    }

    #[test]
    fn why_this_update_follows_the_last_delivered_scheduled_answer() {
        let mut state = Snapshot::new(SavedSession::empty(
            "id".into(),
            Provider::Codex,
            "".into(),
            "/work".into(),
        ));
        state.status = Status::Done;
        let prompt =
            crate::conversation_result::compose_request("bot run", "Check", "time-id", "internal");
        let job = super::super::Job {
            runs: vec![super::super::Run {
                prompt: prompt.clone(),
                started: 100,
                causes: vec!["Check".into()],
                outcome: super::super::RunOutcome::Completed {
                    summary: Some("Ready".into()),
                },
            }],
            ..Default::default()
        };
        for (id, input, reply, expected) in [
            ("a", "hello", "Welcome", false),
            ("b", prompt.as_str(), "Report", true),
            ("c", prompt.as_str(), "GROVE_BOT_QUIET", true),
            ("d", "follow up", "Of course.", false),
        ] {
            state.saved.items.push(json!({"type":"userMessage","id":format!("u-{id}"),"content":[{"type":"text","text":input}]}));
            state
                .saved
                .items
                .push(json!({"type":"agentMessage","id":id,"phase":"final_answer","text":reply}));
            let receipt = Message::from_transcript(&state, None).unwrap();
            assert_eq!(receipt.is_check_update(&state, &job), expected);
        }
    }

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
            let literal = "Explain <grove-review-summary> in this file.";
            assert_eq!(display_message("userMessage", literal), literal);
            assert!(!user.unread);
            state.saved.items.push(json!({"type":"agentMessage","id":"a","phase":"final_answer","groveReceivedAt":1200,"text":"Draft ready.\n```grove-bot\n{}\n```\n<grove-review-summary>Launch report</grove-review-summary>"}));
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
            state.saved.items.push(json!({"type":"agentMessage","id":"result","phase":"final_answer","text":"GROVE_BOT_QUIET\n<grove-review-summary>Quiet</grove-review-summary>"}));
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
