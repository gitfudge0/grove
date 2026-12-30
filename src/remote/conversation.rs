//! The controller receives display data, never the host's saved session, credentials,
//! pending drafts, provider resume tokens, local file handles or configuration args.
use super::{Access, ModelCatalog};
use grove_core::provider::{ContextUsage, Provider, QuestionRequest, Snapshot, Status, WorkPeriod};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fmt::Write as _;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct ConversationState {
    pub provider: Provider,
    pub status: Status,
    pub error: Option<String>,
    pub items: Vec<Value>,
    #[serde(default)]
    pub revision: u64,
    #[serde(skip)]
    pub history: Option<super::history::Display>,
    pub periods: Vec<(usize, Option<usize>, Option<u64>)>,
    pub context: Option<ContextUsage>,
    /// Opaque publication anchors, never the host's plan source or response draft.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pending_plan_anchors: Vec<String>,
    pub catalog: Option<ModelCatalog>,
    #[serde(default)]
    pub queued: Vec<(u64, String)>,
    #[serde(default)]
    pub requests: super::interactions::Requests,
    #[serde(default)]
    pub queue: super::interactions::Queue,
    pub epoch: u64,
    pub approval: Option<Value>,
    pub question: Option<QuestionRequest>,
    /// Index in the full history, which can arrive after the browser has
    /// already displayed (or answered) a newly announced question.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub question_anchor: Option<usize>,
}

impl ConversationState {
    pub(crate) fn latest_user_id(&self) -> Option<&str> {
        let user = |item: &&Value| item["type"] == "userMessage";
        let item = match &self.history {
            Some(history) => history.items().rfind(user),
            None => self.items.iter().rfind(user),
        }?;
        item["id"].as_str()
    }

    pub fn capture(s: &Snapshot, access: Access) -> Self {
        Self::capture_for_poll(s, access, true)
    }
    pub(super) fn capture_for_poll(s: &Snapshot, access: Access, include_recent: bool) -> Self {
        let control = access >= Access::Agents;
        let mut remaining = 384 * 1024usize;
        let mut items = Vec::new();
        for (index, item) in s
            .saved
            .items
            .iter()
            .enumerate()
            .rev()
            .take(if include_recent { 160 } else { 0 })
        {
            let mut v = match item["type"].as_str() {
                Some("userMessage" | "agentMessage") => {
                    let text = grove_core::provider::item_text(item);
                    let approval = super::artifacts::approval(&s.saved, item, &text);
                    let review = if item["type"] == "userMessage" {
                        s.saved.rich_plans.response_receipt(&text)
                    } else {
                        None
                    };
                    // A receipt must always disclose the exact payload. Larger
                    // messages still obey the total recent-history byte budget.
                    let mut text = if approval.is_some() || review.is_some() {
                        text
                    } else {
                        text.chars().take(32000).collect::<String>()
                    };
                    if item["type"] == "userMessage" {
                        let count = item["content"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter(|v| {
                                matches!(
                                    v["type"].as_str(),
                                    Some("image" | "localImage" | "input_image")
                                )
                            })
                            .count();
                        if count > 0 {
                            if !text.is_empty() {
                                text.push('\n');
                            }
                            if count == 1 {
                                text.push_str("[Attached image]");
                            } else {
                                let _ = write!(text, "[{count} attached images]");
                            }
                        }
                    }
                    if text.is_empty() {
                        Value::Null
                    } else if item["type"] == "userMessage" {
                        let mut row = json!({"type":"userMessage","id":item["id"],"content":[{"type":"text","text":text}]});
                        super::history::project_answer(item, &text, &mut row);
                        if let Some(receipt) = review {
                            row["grovePlanReview"] = json!(receipt);
                        }
                        super::history::project_reply_context(
                            &mut row,
                            s.saved.thread_id.as_deref(),
                        );
                        if let Some(receipt) = approval {
                            row["groveApproval"] = receipt;
                        }
                        row
                    } else {
                        let mut row = json!({"type":"agentMessage","id":item["id"],"text":text});
                        super::artifacts::previews::project(&s.saved, index, access, &mut row);
                        row
                    }
                }
                Some("reasoning") => super::activity::project(item, access),
                Some("plan") => {
                    json!({"id":item["id"],"type":"plan","plan":item["plan"],"explanation":item["explanation"]})
                }
                Some("providerNotice") => super::history::project(item, access, false),
                Some(
                    "commandExecution" | "fileChange" | "mcpToolCall" | "webSearch"
                    | "dynamicToolCall",
                ) if control => {
                    // Only send the summary. Paths, command output and tool arguments
                    // can contain secrets and are not part of the summary.
                    json!({"type":item["type"],"id":item["id"],"status":item["status"],"tool":item["tool"]})
                }
                _ => Value::Null,
            };
            if let Some(id) = item["turnId"].as_str().filter(|_| !v.is_null()) {
                v["turnId"] = json!(id);
            }
            let size = serde_json::to_vec(&v).map_or(usize::MAX, |bytes| bytes.len());
            if size > remaining && !items.is_empty() {
                break;
            }
            if size > remaining {
                v = Value::Null;
            }
            remaining = remaining.saturating_sub(size);
            items.push(v);
        }
        // Retain the host's half-open turn boundaries while filtering hidden items.
        items.reverse();
        let start = s.saved.items.len() - items.len();
        let mut offsets = Vec::with_capacity(items.len() + 1);
        let mut visible = 0;
        offsets.push(visible);
        for item in &items {
            visible += usize::from(!item.is_null());
            offsets.push(visible);
        }
        let offset = |index: usize| offsets[index.saturating_sub(start).min(items.len())];
        let periods = s
            .saved
            .work_periods
            .iter()
            .filter_map(|p| {
                let from = offset(p.start_item);
                let to = p.end_item.map(offset);
                (to != Some(from)).then_some((from, to, p.duration_ms))
            })
            .collect();
        items.retain(|v| !v.is_null());
        let mut requests = super::interactions::Requests::capture(s, access);
        let needs_host = requests.needs_host(s);
        // Preserve the single-request fields used by older controllers.
        let approval = (!requests.approvals.is_empty()).then(|| requests.approvals.remove(0));
        let question = (!requests.questions.is_empty()).then(|| requests.questions.remove(0));
        let catalog = control
            .then(|| ModelCatalog::from_snapshot(s))
            .filter(|c| serde_json::to_vec(c).is_ok_and(|v| v.len() < 1_048_576));
        Self {
            provider: s.saved.provider,
            status: s.status,
            items,
            revision: super::history::revision(s, access),
            history: None,
            periods,
            context: s.saved.context,
            pending_plan_anchors: if control {
                s.pending_plans()
                    .map(|plan| super::artifacts::anchor(&plan.message_id))
                    .collect()
            } else {
                Vec::new()
            },
            catalog,
            queued: vec![],
            queue: super::interactions::Queue::default(),
            requests,
            epoch: s.interaction_epoch,
            approval,
            question_anchor: question.as_ref().map(|_| s.saved.items.len()),
            question,
            error: if needs_host {
                Some("Review this request on the host computer.".into())
            } else {
                s.error.as_ref().map(|e| e.chars().take(4096).collect())
            },
        }
    }
    pub fn apply(&self, s: &mut Snapshot, turn: Option<String>) {
        s.status = self.status;
        s.queued_prompts = self
            .queued
            .iter()
            .map(|(id, text)| grove_core::provider::QueuedPrompt {
                id: *id,
                text: text.clone(),
                images: vec![],
            })
            .collect();
        s.saved.provider = self.provider;
        s.turn_id = turn;
        if let Some(history) = &self.history {
            history.apply(s);
        } else {
            if s.saved.items != self.items {
                s.saved.items = self.items.clone().into();
            }
            s.saved.work_periods = self
                .periods
                .iter()
                .map(|&(start_item, end_item, duration_ms)| WorkPeriod {
                    start_item,
                    end_item,
                    duration_ms,
                    subagents: vec![],
                })
                .collect();
        }
        s.saved.context = self.context;
        s.error.clone_from(&self.error);
        s.interaction_epoch = self.epoch;
        s.approvals = self.approval.clone().into_iter().collect();
        s.questions = self.question.clone().into_iter().collect();
        self.requests.apply(s);
        self.queue.apply(s);
        s.remote_yolo_access = false;
        if let Some(catalog) = &self.catalog {
            catalog.apply(s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use grove_core::provider::{item_text, SavedSession};
    fn session(provider: Provider) -> Snapshot {
        Snapshot::new(SavedSession::empty(
            "local-key".into(),
            provider,
            "Grove".into(),
            "/private/path".into(),
        ))
    }
    #[test]
    fn warning_titles_and_validated_answer_pairs_match_history() {
        for provider in [Provider::Codex, Provider::Claude] {
            let mut host = session(provider);
            let answer = "Tree?\n楓";
            let digest = grove_core::visuals::digest(answer.as_bytes());
            host.saved.items.push(json!({"id":"warning","type":"providerNotice","title":"Tools unavailable","text":"Check access","severity":"warning","private":"local"}));
            host.saved.items.push(
                json!({"id":"echo","type":"userMessage","content":[{"type":"text","text":answer}],
                "groveAnswerLayout":{"digest":digest,"pairs":[[5,3]],"private":"local"}}),
            );
            host.saved.items.push(json!({"id":"other","type":"userMessage","content":[{"type":"text","text":"Edited"}],
                "groveAnswerLayout":{"digest":digest,"pairs":[[5,3]]}}));
            let recent = ConversationState::capture(&host, Access::View);
            for (row, item) in recent.items.iter().zip(host.saved.items.iter()) {
                let paged = crate::remote::history::project(item, Access::View, false);
                assert_eq!(row, &paged);
                assert!(!row.to_string().contains("private"));
            }
            assert_eq!(recent.items[0]["title"], "Tools unavailable");
            assert_eq!(
                recent.items[1]["groveAnswerLayout"]["pairs"],
                json!([[5, 3]])
            );
            assert!(recent.items[2].get("groveAnswerLayout").is_none());
        }
    }
    #[test]
    fn remote_followups_distinguish_repeated_text_from_prior_turns() {
        for provider in [Provider::Codex, Provider::Claude] {
            let mut host = session(provider);
            for id in ["first", "second"] {
                host.saved.items.push(json!({"type":"userMessage","id":id,"content":[{"type":"text","text":"Continue"}]}));
                host.saved
                    .items
                    .push(json!({"type":"agentMessage","id":format!("reply-{id}"),"text":"OK"}));
                let data = ConversationState::capture(&host, Access::Agents);
                assert_eq!(data.latest_user_id(), Some(id));
            }
        }
    }
    #[test]
    fn thinking_survives_recent_and_paged_history_without_private_content() {
        for provider in [Provider::Codex, Provider::Claude] {
            let mut host = session(provider);
            let mut item = json!({"type":"reasoning","id":"r","summary":[],"content":["private"]});
            if provider == Provider::Codex {
                item["status"] = json!("inProgress");
            }
            host.saved.items.push(item.clone());
            for access in [Access::Agents, Access::Development] {
                let recent = ConversationState::capture(&host, access);
                let paged = super::super::history::project(&item, access, false);
                assert_eq!(recent.items, vec![paged.clone()]);
                assert_eq!(paged["type"], "reasoning");
                assert_eq!(paged.get("status"), item.get("status"));
                assert!(paged.get("content").is_none());
            }
            assert_eq!(
                ConversationState::capture(&host, Access::View).items,
                [] as [serde_json::Value; 0]
            );
        }
    }

    #[test]
    fn projected_turns_preserve_roles_tasks_and_client_drafts_for_both_providers() {
        for provider in [Provider::Codex, Provider::Claude] {
            let mut host = session(provider);
            host.saved.draft = "private-host-draft".into();
            host.saved.config_args = vec!["private-launch-arg".into()];
            host.saved.items.push(json!({"type":"userMessage","id":"u","content":[{"type":"text","text":"Fix drafts"}]}));
            host.saved
                .items
                .push(json!({"type":"reasoning","content":["private-reasoning"]}));
            host.saved.items.push(json!({"type":"plan","id":"p","plan":[{"step":"Inspect","status":"completed"},{"step":"Test","status":"in_progress"}]}));
            host.saved
                .items
                .push(json!({"type":"agentMessage","id":"a","text":"Testing now"}));
            host.saved.work_periods.push(WorkPeriod {
                start_item: 1,
                end_item: Some(4),
                duration_ms: Some(3150),
                subagents: vec![],
            });
            host.status = Status::Working;
            let data = ConversationState::capture(&host, Access::Agents);
            let wire = serde_json::to_string(&data).unwrap();
            assert!(!wire.contains("private"));
            let data: ConversationState = serde_json::from_str(&wire).unwrap();
            let mut client = session(provider);
            client.saved.draft = "still typing".into();
            data.apply(&mut client, Some("turn".into()));
            assert_eq!(client.saved.draft, "still typing");
            assert_eq!(client.saved.items.len(), 3);
            assert_eq!(item_text(&client.saved.items[0]), "Fix drafts");
            assert_eq!(item_text(&client.saved.items[2]), "Testing now");
            assert_eq!(client.saved.work_periods[0].end_item, Some(3));
            assert_eq!(
                grove_core::tasks::current(&client.saved.items)
                    .unwrap()
                    .done(),
                1
            );
            assert_eq!(client.status, Status::Working);
        }
    }

    #[test]
    fn session_plan_shortcuts_are_grant_scoped_and_bound_to_the_pending_revision() {
        for provider in [Provider::Codex, Provider::Claude] {
            let mut host = session(provider);
            host.saved
                .items
                .push(json!({"id":"published","type":"agentMessage","text":"Plan"}));
            host.saved.work_periods.push(WorkPeriod {
                start_item: 0,
                end_item: Some(1),
                duration_ms: Some(10),
                subagents: vec![],
            });
            host.status = Status::Done;
            host.saved.session_review.pending =
                Some(grove_core::provider::ReviewCompletion { id: 1, period: 0 });
            let plan: grove_core::rich_plan::PlanRevision = serde_json::from_value(json!({
                "message_id":"published","source":"private.grove-plan.json","assets":[],
                "document":{"schema_version":1,"plan_id":"pane","revision_id":"r1","title":"Pane","claims":[{"id":"result","text":"Show status"}]}
            })).unwrap();
            host.saved.rich_plans.revisions.push(plan.clone());
            let project = |host: &Snapshot, access| {
                ConversationState::capture_for_poll(host, access, false).pending_plan_anchors
            };
            assert_eq!(project(&host, Access::View), Vec::<String>::new());
            assert_eq!(
                project(&host, Access::Agents),
                [super::super::artifacts::anchor("published")]
            );
            let mut sent = plan;
            sent.document.revision_id = "r2".into();
            sent.review.delivery = grove_core::rich_plan::ResponseDelivery::Sent { id: 1 };
            host.saved.rich_plans.revisions.push(sent);
            assert_eq!(project(&host, Access::Development), Vec::<String>::new());
        }
    }

    #[test]
    fn image_only_and_mixed_messages_keep_a_safe_indicator() {
        for provider in [Provider::Codex, Provider::Claude] {
            let mut host = session(provider);
            for text in ["", "Check this"] {
                host.saved.items.push(json!({"type":"userMessage","content":[{"type":"text","text":text},{"type":"image","url":"private-data"}]}));
            }
            let data = ConversationState::capture(&host, Access::Agents);
            assert_eq!(item_text(&data.items[0]), "[Attached image]");
            assert_eq!(item_text(&data.items[1]), "Check this\n[Attached image]");
            assert!(!serde_json::to_string(&data)
                .unwrap()
                .contains("private-data"));
        }
    }
    #[test]
    fn read_only_and_secret_questions_never_expose_action_inputs() {
        let mut s = session(Provider::Claude);
        s.questions.push(
            QuestionRequest::from_codex(
                json!(1),
                &json!({"questions":[{"id":"q","question":"Private prompt","isSecret":true}]}),
            )
            .unwrap(),
        );
        s.approvals
            .push(json!({"id":2,"params":{"command":"private command"}}));
        let view = ConversationState::capture(&s, Access::View);
        assert!(view.question.is_none() && view.approval.is_none() && view.catalog.is_none());
        assert!(view.question_anchor.is_none());
        let agent = ConversationState::capture(&s, Access::Agents);
        assert!(agent.question.is_none() && agent.approval.is_some());
        assert!(agent.question_anchor.is_none());
        s.questions[0].questions[0].secret = false;
        let ordinary = ConversationState::capture(&s, Access::Agents);
        assert_eq!(
            ordinary.question.unwrap().instance(),
            s.questions[0].instance()
        );
    }

    #[test]
    fn browser_question_position_uses_full_history_without_exposing_hidden_requests() {
        for provider in [Provider::Codex, Provider::Claude] {
            let mut state = session(provider);
            state.saved.items = (0..171)
                .map(|id| json!({"type":"userMessage","id":id.to_string(),"content":[{"type":"text","text":"Tree"}]}))
                .collect::<Vec<_>>()
                .into();
            state.questions.push(
                QuestionRequest::from_codex(
                    json!(1),
                    &json!({"questions":[{"id":"tree","question":"Which tree?"}]}),
                )
                .unwrap(),
            );
            for recent in [false, true] {
                let c = ConversationState::capture_for_poll(&state, Access::Agents, recent);
                assert_eq!(c.question_anchor, Some(171));
                assert_eq!(c.items.len(), if recent { 160 } else { 0 });
            }
            let view = ConversationState::capture(&state, Access::View);
            assert!(serde_json::to_value(view)
                .unwrap()
                .get("question_anchor")
                .is_none());
        }
    }
}
