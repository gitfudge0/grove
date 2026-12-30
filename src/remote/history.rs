//! Per-connection history. A delta reuses only the unchanged prefix of the
//! host's previous immutable snapshot. No controller supplies display data.
use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use grove_core::provider::{self, Snapshot, TranscriptItems, WorkPeriod};
use serde_json::{json, Value};
use std::hash::{DefaultHasher, Hash, Hasher};

// Leave room for the JSON envelope after base64 expansion under the
// encrypted transport's 2 MiB record limit.
const PAGE: usize = 1440 * 1024;
const LIMIT: usize = 128 * 1024 * 1024;

// Approval provenance and publication can arrive after the transcript item.
// A changed projection must invalidate both the poll and delta prefix.
fn projection_key(s: &Snapshot) -> u64 {
    let mut h = DefaultHasher::new();
    s.saved.thread_id.hash(&mut h);
    s.saved.visuals.len().hash(&mut h);
    for plan in &s.saved.rich_plans.revisions {
        plan.approval_digest.hash(&mut h);
        std::mem::discriminant(&plan.review.delivery).hash(&mut h);
        if plan.approval_digest.is_none() {
            std::mem::discriminant(&plan.review.approval).hash(&mut h);
        }
        plan.publication
            .as_ref()
            .map(|r| &r.publication_id)
            .hash(&mut h);
    }
    h.finish()
}

pub(super) fn revision(s: &Snapshot, access: Access) -> u64 {
    let mut h = DefaultHasher::new();
    (access as u8).hash(&mut h);
    s.saved.items.revision().hash(&mut h);
    s.status.label().hash(&mut h);
    s.cleared_conversations.hash(&mut h);
    s.edit_supported.hash(&mut h);
    s.rewind_attempts.hash(&mut h);
    s.edited_messages.hash(&mut h);
    s.saved.edit_checkpoints.len().hash(&mut h);
    s.reconnecting.hash(&mut h);
    s.compacting.hash(&mut h);
    s.saved
        .context_details
        .as_ref()
        .map(|d| d.measured_at)
        .hash(&mut h);
    s.account_usage.as_ref().map(|d| d.observed_at).hash(&mut h);
    s.notice
        .as_ref()
        .map(|n| (&n.body, n.reset_at))
        .hash(&mut h);
    s.skills.len().hash(&mut h);
    s.queued_prompts.is_empty().hash(&mut h);
    s.saved.pending_edit.is_some().hash(&mut h);
    s.saved
        .session_review
        .pending
        .as_ref()
        .map(|p| p.id)
        .hash(&mut h);
    for skill in &s.skills {
        skill["name"].as_str().hash(&mut h);
        skill["enabled"].as_bool().hash(&mut h);
    }
    s.saved.session_review.sequence.hash(&mut h);
    s.saved.session_review.reviewed_through.hash(&mut h);
    projection_key(s).hash(&mut h);
    for p in &s.saved.work_periods {
        p.end_item.hash(&mut h);
        p.duration_ms.hash(&mut h);
        for a in &p.subagents {
            a.id.hash(&mut h);
            a.name.hash(&mut h);
            a.task.hash(&mut h);
            a.role.hash(&mut h);
            a.activity.hash(&mut h);
            (a.status as u8).hash(&mut h);
        }
    }
    for id in &s.subagent_activity_evicted {
        id.hash(&mut h);
    }
    for (key, child) in &s.subagent_activity {
        key.hash(&mut h);
        child.items.revision().hash(&mut h);
        child.refreshing.hash(&mut h);
        child.observed_at.hash(&mut h);
        child.refresh_error.hash(&mut h);
        child.truncated.hash(&mut h);
    }
    h.finish().max(1)
}

// Only project verified byte boundaries for text already visible to this peer.
// Rebuild the layout instead of forwarding any unrecognized saved metadata.
pub(super) fn project_answer(item: &Value, text: &str, out: &mut Value) {
    if let Some(layout) = item.get("groveAnswerLayout") {
        if let Some(pairs) = provider::echoed_question_pairs(text, layout) {
            let lengths: Vec<_> = pairs.iter().map(|(q, a)| [q.len(), a.len()]).collect();
            out["groveAnswerLayout"] = json!({"digest":layout["digest"],"pairs":lengths});
        }
    }
}

// The browser does not receive the session's provider resume token. Match
// thread-bound native passages here and project only the matching indices.
// Browser-authored passages are unbound and resolve within their visible session.
pub(super) fn project_reply_context(row: &mut Value, thread: Option<&str>) {
    let Some(thread) = thread else { return };
    let Some((draft, _)) = row["content"][0]["text"]
        .as_str()
        .and_then(provider::ReferenceDraft::parse_prompt)
    else {
        return;
    };
    let matches: Vec<usize> = draft
        .passages()
        .enumerate()
        .filter_map(|(i, p)| (p.thread_id.as_deref() == Some(thread)).then_some(i))
        .collect();
    if !matches.is_empty() {
        row["groveReplySources"] = json!(matches);
    }
}

pub(super) fn project(item: &Value, access: Access, publication: bool) -> Value {
    let mut out = json!({});
    let kind = item["type"].as_str().unwrap_or_default();
    let fields: &[&str] = match kind {
        "userMessage" => {
            let mut content = vec![];
            let text = provider::item_text(item);
            project_answer(item, &text, &mut out);
            if !text.is_empty() {
                content.push(json!({"type":"text","text":text}));
            }
            for part in item["content"].as_array().into_iter().flatten() {
                if !matches!(
                    part["type"].as_str(),
                    Some("image" | "input_image" | "localImage")
                ) {
                    continue;
                }
                if let Some(url) = part["url"]
                    .as_str()
                    .or_else(|| part["image_url"].as_str())
                    .filter(|u| u.starts_with("data:image/") && u.contains(";base64,"))
                {
                    content.push(json!({"type":"image","url":url}));
                } else {
                    content.push(json!({"type":"text","text":"[Attached image]"}));
                }
            }
            out["content"] = Value::Array(content);
            &[]
        }
        "agentMessage" => &["text", "phase", "groveCompleted"],
        "providerNotice" => &["text", "severity", "title", "message"],
        "plan" => &["plan", "explanation", "text"],
        "contextCompaction" => &["status", "text"],
        _ if publication && access == Access::View => {
            return json!({"type":"remotePublication","id":item["id"],"turnId":item["turnId"]});
        }
        _ => return super::activity::project(item, access),
    };
    for &key in ["id", "type", "turnId", "groveReceivedAt", "status"]
        .iter()
        .chain(fields)
    {
        if let Some(v) = item.get(key) {
            out[key] = v.clone();
        }
    }
    out
}

#[derive(Serialize, Deserialize)]
struct Delta {
    revision: u64,
    prefix: usize,
    rows: Vec<Value>,
    periods: Vec<WorkPeriod>,
    activity: super::activity::Details,
}

#[derive(Default)]
pub(super) struct Transfer {
    scope: Option<artifacts::Scope>,
    revision: u64,
    source: TranscriptItems,
    projection: u64,
    child_revisions: std::collections::HashMap<String, u64>,
    bytes: Vec<u8>,
    next: usize,
}
impl Transfer {
    pub(super) fn serve(
        &mut self,
        scope: artifacts::Scope,
        access: Access,
        base: u64,
        offset: usize,
        child_deltas: bool,
        snapshot: Option<&Snapshot>,
    ) -> Result<Response> {
        if self.scope.as_ref() != Some(&scope) {
            *self = Self {
                scope: Some(scope),
                ..Default::default()
            };
        }
        if offset == 0 {
            let s = snapshot.context("Missing snapshot")?;
            let items = &s.saved.items;
            let projection = projection_key(s);
            let matches_base = base != 0 && base == self.revision && self.projection == projection;
            let prefix = if matches_base {
                items.common_prefix_len(&self.source)
            } else {
                0
            };
            let anchors = s
                .saved
                .visuals
                .iter()
                .map(|r| r.item_id.as_str())
                .collect::<std::collections::HashSet<_>>();
            let rows = items[prefix..]
                .iter()
                .enumerate()
                .map(|(offset, i)| {
                    let mut row = project(
                        i,
                        access,
                        i["id"].as_str().is_some_and(|id| anchors.contains(id)),
                    );
                    artifacts::previews::project(&s.saved, prefix + offset, access, &mut row);
                    if row["type"] == "userMessage" {
                        project_reply_context(&mut row, s.saved.thread_id.as_deref());
                    }
                    if let Some(receipt) = row["content"][0]["text"]
                        .as_str()
                        .and_then(|text| artifacts::approval(&s.saved, i, text))
                    {
                        row["groveApproval"] = receipt;
                    }
                    if row["type"] == "userMessage" {
                        if let Some(receipt) = row["content"][0]["text"]
                            .as_str()
                            .and_then(|text| s.saved.rich_plans.response_receipt(text))
                        {
                            row["grovePlanReview"] = json!(receipt);
                        }
                    }
                    row
                })
                .collect();
            let mut periods = s.saved.work_periods.clone();
            if access == Access::View {
                for p in &mut periods {
                    p.subagents.clear();
                }
            }
            let delta = Delta {
                revision: revision(s, access),
                prefix,
                rows,
                periods,
                activity: super::activity::Details::capture(
                    s,
                    access,
                    (child_deltas && matches_base).then_some(&self.child_revisions),
                ),
            };
            let bytes = serde_json::to_vec(&delta)?;
            ensure!(
                bytes.len() <= LIMIT,
                "Conversation exceeds the history transfer limit"
            );
            self.child_revisions.clear();
            if child_deltas && access >= Access::Agents {
                self.child_revisions.extend(
                    s.subagent_activity
                        .iter()
                        .map(|(id, child)| (id.clone(), child.items.revision())),
                );
            }
            self.source = items.clone();
            self.revision = delta.revision;
            self.projection = projection;
            self.bytes = bytes;
            self.next = 0;
        }
        ensure!(
            offset == self.next && offset < self.bytes.len(),
            "History expired"
        );
        self.next = (offset + PAGE).min(self.bytes.len());
        let encoded = STANDARD.encode(&self.bytes[offset..self.next]);
        let more = self.next < self.bytes.len();
        if !more {
            self.bytes = Vec::new();
        }
        Ok(Response::History(encoded, more))
    }
}

#[derive(Clone, Default)]
pub(crate) struct Display {
    revision: u64,
    items: TranscriptItems,
    periods: Vec<WorkPeriod>,
    activity: super::activity::Details,
}
impl PartialEq for Display {
    fn eq(&self, other: &Self) -> bool {
        self.revision == other.revision
    }
}
impl Display {
    pub(super) fn items(&self) -> impl DoubleEndedIterator<Item = &Value> {
        self.items.iter().map(AsRef::as_ref)
    }

    pub(crate) fn checkpoint(&self, id: &str) -> Option<bool> {
        self.activity.checkpoint(id)
    }
    pub(super) fn apply(&self, s: &mut Snapshot) {
        s.saved.items = self.items.clone();
        s.saved.work_periods.clone_from(&self.periods);
        self.activity.apply(s);
    }
}
#[derive(Default)]
pub(super) struct Mirror {
    session: u64,
    generation: String,
    source_len: usize,
    // Source offsets of visible rows, including gaps left by access filtering.
    indices: Vec<usize>,
    display: Display,
}
impl Mirror {
    pub(super) fn matches(&self, target: &Target) -> bool {
        self.session == target.session && self.generation == target.generation
    }
    pub(super) fn ready(&self, target: &Target) -> bool {
        self.matches(target) && self.display.revision != 0
    }
    fn merge(&mut self, mut delta: Delta) -> Result<()> {
        ensure!(delta.prefix <= self.source_len, "Invalid history prefix");
        delta.activity.restore_children(&self.display.activity)?;
        self.source_len = delta.prefix + delta.rows.len();
        let retained = self.indices.partition_point(|&i| i < delta.prefix);
        self.indices.truncate(retained);
        let mut items = std::mem::take(&mut self.display.items);
        if retained == 0 && !items.is_empty() {
            items.clear();
        } else if retained < items.len() {
            items.truncate(retained);
        }
        for (offset, item) in delta.rows.into_iter().enumerate() {
            if !item.is_null() {
                self.indices.push(delta.prefix + offset);
                items.push(item);
            }
        }
        let pos = |n| self.indices.partition_point(|&i| i < n);
        let mut periods = delta.periods;
        for p in &mut periods {
            p.start_item = pos(p.start_item);
            p.end_item = p.end_item.map(pos);
        }
        let mut activity = delta.activity;
        activity.review.reviewed_through = pos(activity.review.reviewed_through);
        self.display = Display {
            revision: delta.revision,
            items,
            periods,
            activity,
        };
        Ok(())
    }
    pub(super) fn sync(
        &mut self,
        client: &mut Client,
        target: &Target,
        data: &mut ConversationState,
        control: &client::Control,
    ) -> Result<()> {
        if !self.matches(target) {
            *self = Self {
                session: target.session,
                generation: target.generation.clone(),
                ..Default::default()
            };
        }
        // The host has only metadata until the saved transcript is readable.
        // Keep any previous display and let the normal poll observe recovery.
        if data.revision == 0 {
            if self.ready(target) {
                data.history = Some(self.display.clone());
            }
            return Ok(());
        }
        if self.display.revision != data.revision {
            let mut bytes = Vec::new();
            loop {
                if control.selection_pending() {
                    // The next target starts a fresh transfer. Don't drain pages
                    // for a conversation the desktop has already left.
                    return Ok(());
                }
                let req = Request {
                    target: target.clone(),
                    id: String::new(),
                    op: Op::History {
                        child_deltas: true,
                        base: self.display.revision,
                        offset: bytes.len(),
                    },
                };
                match client.call(&req)? {
                    Response::History(chunk, more) => {
                        let part = STANDARD.decode(chunk)?;
                        ensure!(
                            !part.is_empty() && bytes.len() + part.len() <= LIMIT,
                            "Invalid history page"
                        );
                        bytes.extend(part);
                        if !more {
                            break;
                        }
                    }
                    Response::Error(msg) => {
                        if self.ready(target) {
                            data.history = Some(self.display.clone());
                        }
                        data.error = Some(msg);
                        return Ok(());
                    }
                    _ => bail!("History unavailable"),
                }
            }
            self.merge(serde_json::from_slice(&bytes)?)?;
        }
        data.history = Some(self.display.clone());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use provider::{Provider, SavedSession};
    fn sync(s: &Snapshot, access: Access, transfer: &mut Transfer, mirror: &mut Mirror) -> usize {
        let mut bytes = vec![];
        loop {
            let scope = artifacts::Scope::new(
                &Grant {
                    workspace: 1,
                    access,
                },
                7,
                &s.saved,
            );
            let Response::History(part, more) = transfer
                .serve(
                    scope,
                    access,
                    mirror.display.revision,
                    bytes.len(),
                    true,
                    bytes.is_empty().then_some(s),
                )
                .unwrap()
            else {
                panic!()
            };
            bytes.extend(STANDARD.decode(part).unwrap());
            if !more {
                break;
            }
        }
        let delta: Delta = serde_json::from_slice(&bytes).unwrap();
        let prefix = delta.prefix;
        mirror.merge(delta).unwrap();
        prefix
    }
    #[test]
    fn reply_source_links_follow_thread_ownership_in_recent_and_paged_history() {
        for provider in [Provider::Codex, Provider::Claude] {
            let mut s = Snapshot::new(SavedSession::empty(
                "session".into(),
                provider,
                "project".into(),
                "checkout".into(),
            ));
            let passage = |id: &str| provider::ReferenceDraft {
                id: id.into(),
                thread_id: Some(id.into()),
                sources: vec![provider::ReferenceSource {
                    message_id: "answer".into(),
                    role: "Assistant".into(),
                }],
                text: "An exact passage".into(),
                reply: "Follow up".into(),
                additional: vec![],
            };
            let mut draft = passage("first");
            draft.additional.push(passage("second"));
            s.saved
                .items
                .push(json!({"type":"userMessage","id":"question",
                "content":[{"type":"text","text":draft.serialize("Check both")}],
                "groveReplySources":[0,1]}));
            let mut mirror = Mirror::default();
            let mut transfer = Transfer::default();
            for (owner, expected) in [
                ("first", json!([0])),
                ("second", json!([1])),
                ("unrelated", Value::Null),
            ] {
                s.saved.thread_id = Some(owner.into());
                let recent = ConversationState::capture(&s, Access::Agents);
                assert_eq!(recent.items[0]["groveReplySources"], expected);
                assert_eq!(sync(&s, Access::Agents, &mut transfer, &mut mirror), 0);
                assert_eq!(mirror.display.items[0]["groveReplySources"], expected);
            }
        }
    }
    #[test]
    fn incremental_history_keeps_filtered_offsets_and_reuses_child_items() {
        for provider in [Provider::Codex, Provider::Claude] {
            let mut s = Snapshot::new(SavedSession::empty(
                "private".into(),
                provider,
                "test".into(),
                "/host".into(),
            ));
            let mut transfer = Transfer::default();
            let mut mirror = Mirror::default();
            let id = "child";
            s.saved.items.extend([
                json!({"type":"unknown"}),
                json!({"type":"agentMessage","text":"A"}),
            ]);
            s.subagent_activity
                .entry(id.into())
                .or_default()
                .items
                .push(json!({"type":"agentMessage","text":"child A"}));
            let mut snapshot = s.clone();
            sync(&s, Access::Development, &mut transfer, &mut mirror);
            mirror.display.apply(&mut snapshot);
            let child_revision = snapshot.subagent_activity[id].items.revision();
            let previous = mirror.display.clone();
            let child = s.subagent_activity.get_mut(id).unwrap();
            child.observed_at = Instant::now().checked_sub(Duration::from_secs(42));
            child.refreshing = true;
            s.subagent_activity_evicted.insert("old-child".into());
            let view =
                serde_json::to_value(activity::Details::capture(&s, Access::View, None)).unwrap();
            for key in ["observed_ms", "refreshing", "evicted"] {
                assert!(view.get(key).is_none());
            }
            sync(&s, Access::Development, &mut transfer, &mut mirror);
            mirror.display.apply(&mut snapshot);
            assert!(snapshot.subagent_activity_evicted.contains("old-child"));
            let child = &snapshot.subagent_activity[id];
            assert!(child.refreshing);
            let observed = child.observed_at.unwrap();
            assert!(observed.elapsed() >= Duration::from_secs(42));
            mirror.display.apply(&mut snapshot);
            assert_eq!(snapshot.subagent_activity[id].observed_at, Some(observed));
            let child = s.subagent_activity.get_mut(id).unwrap();
            child.refreshing = false;
            child.refresh_error = true;
            s.saved.items.push(json!({"type":"unknown"}));
            assert_eq!(sync(&s, Access::Development, &mut transfer, &mut mirror), 2);
            assert_eq!(mirror.display.items.revision(), previous.items.revision());
            mirror.display.apply(&mut snapshot);
            assert_eq!(
                snapshot.subagent_activity[id].items.revision(),
                child_revision
            );
            assert!(snapshot.subagent_activity[id].refresh_error);
            s.saved
                .items
                .push(json!({"type":"agentMessage","text":"B"}));
            s.saved.session_review.reviewed_through = 4;
            s.subagent_activity.get_mut(id).unwrap().items[0]["text"] = json!("child B");
            assert_eq!(sync(&s, Access::Development, &mut transfer, &mut mirror), 3);
            mirror.display.apply(&mut snapshot);
            assert_eq!(snapshot.subagent_activity[id].items[0]["text"], "child B");
            assert_eq!(snapshot.saved.session_review.reviewed_through, 2);
            assert_eq!(mirror.indices, [1, 3]);
            assert_eq!(previous.items.len(), 1);
            s.subagent_activity.clear();
            s.saved.items.truncate(2);
            assert_eq!(sync(&s, Access::Development, &mut transfer, &mut mirror), 2);
            mirror.display.apply(&mut snapshot);
            assert!(snapshot.subagent_activity.is_empty());
            assert_eq!(mirror.indices, [1]);
        }
    }

    #[test]
    fn history_pages_preserve_long_messages_and_reconcile_edits() {
        for provider in [Provider::Codex, Provider::Claude] {
            let mut s = Snapshot::new(SavedSession::empty(
                "private".into(),
                provider,
                "test".into(),
                "/host".into(),
            ));
            s.saved
                .items
                .push(json!({"type":"plan","plan":[{"step":"Read","status":"completed"}]}));
            s.saved
                .items
                .push(json!({"type":"reasoning","content":["private"]}));
            for id in 0..210 {
                s.saved
                    .items
                    .push(json!({"type":"agentMessage","id":id,"text":"hello"}));
            }
            s.saved
                .items
                .push(json!({"type":"agentMessage","text":"世".repeat(PAGE / 3 + 1)}));
            s.saved.items.push(json!({"type":"userMessage","content":[{"type":"image","url":"data:image/png;base64,AAAA"}]}));
            s.saved.work_periods.push(WorkPeriod {
                start_item: 2,
                end_item: Some(214),
                duration_ms: Some(1),
                subagents: vec![],
            });
            let mut transfer = Transfer::default();
            let mut mirror = Mirror::default();
            assert_eq!(sync(&s, Access::Development, &mut transfer, &mut mirror), 0);
            assert_eq!(mirror.display.items.len(), 213);
            assert_eq!(mirror.display.items[0]["type"], "plan");
            assert_eq!(mirror.display.items[211]["text"], "世".repeat(PAGE / 3 + 1));
            assert_eq!(
                mirror.display.items[212]["content"][0]["url"],
                "data:image/png;base64,AAAA"
            );
            assert_eq!(mirror.display.periods[0].start_item, 1);
            assert_eq!(mirror.display.periods[0].end_item, Some(213));
            s.saved.items[212]["text"] = json!("replacement");
            assert_eq!(
                sync(&s, Access::Development, &mut transfer, &mut mirror),
                212
            );
            assert_eq!(mirror.display.items[211]["text"], "replacement");
            s.saved.items.truncate(4);
            assert_eq!(sync(&s, Access::View, &mut transfer, &mut mirror), 0);
            assert_eq!(mirror.display.items.len(), 3);
        }
    }
    #[test]
    fn plan_review_receipt_uses_only_verified_remote_history() {
        for provider in [Provider::Codex, Provider::Claude] {
            let mut s = Snapshot::new(SavedSession::empty(
                "session".into(),
                provider,
                "project".into(),
                "/host".into(),
            ));
            let plans = &mut s.saved.rich_plans;
            plans.revisions.push(serde_json::from_value(json!({
                "message_id":"answer","source":"plan","assets":[],
                "document":{"schema_version":1,"plan_id":"task","revision_id":"r1","title":"Example","markdown":"Test"}
            })).unwrap());
            // Larger than the ordinary recent-message truncation threshold.
            let comment = "Please clarify. ".repeat(2100);
            plans.revisions[0]
                .review
                .comments
                .insert("Document".into(), comment.clone());
            let (id, text) = plans.prepare_delivery("task", "r1").unwrap().unwrap();
            for (key, value) in [("exact", text.clone()), ("edited", format!("{text}!"))] {
                s.saved.items.push(json!({"id":key,"type":"userMessage","grovePlanReview":{"title":"forged"},"content":[{"type":"text","text":value}]}));
            }
            let mut transfer = Transfer::default();
            let mut mirror = Mirror::default();
            sync(&s, Access::View, &mut transfer, &mut mirror);
            assert_eq!(mirror.display.items[0]["grovePlanReview"]["sent"], false);
            s.saved.rich_plans.confirm_delivery(id);
            assert_eq!(sync(&s, Access::View, &mut transfer, &mut mirror), 0);
            let recent = ConversationState::capture(&s, Access::View);
            for (exact, edited) in [
                (&recent.items[0], &recent.items[1]),
                (
                    mirror.display.items[0].as_ref(),
                    mirror.display.items[1].as_ref(),
                ),
            ] {
                assert_eq!(exact["grovePlanReview"]["sent"], true);
                assert_eq!(exact["grovePlanReview"]["comments"][0][1], comment);
                assert_eq!(provider::item_text(exact), text);
                assert!(edited.get("grovePlanReview").is_none());
            }
        }
    }

    #[test]
    fn plan_approval_receipt_requires_exact_journaled_text_in_recent_and_paged_history() {
        for provider in [Provider::Codex, Provider::Claude] {
            let mut s = Snapshot::new(SavedSession::empty(
                "private".into(),
                provider,
                "test".into(),
                "/host".into(),
            ));
            // Exceed the ordinary recent-message truncation threshold.
            s.saved.rich_plans.revisions.push(
                serde_json::from_value(json!({
                    "message_id":"answer", "source":"plan","assets":[],
                    "document":{"schema_version":1,"plan_id":"task","revision_id":"r1",
                        "title":"Test plan","markdown":"x".repeat(33000)}
                }))
                .unwrap(),
            );
            let text = s.saved.rich_plans.revisions[0].approval_text().unwrap();
            for (id, value) in [("exact", text.clone()), ("edited", format!("{text}!"))] {
                s.saved.items.push(json!({
                    "id":id,"type":"userMessage","groveApproval":{"title":"forged"},
                    "content":[{"type":"text","text":value}]
                }));
            }
            let mut transfer = Transfer::default();
            let mut mirror = Mirror::default();
            sync(&s, Access::View, &mut transfer, &mut mirror);
            assert!(mirror.display.items[0].get("groveApproval").is_none());
            let (id, sent) = s
                .saved
                .rich_plans
                .prepare_approval("task", "r1")
                .unwrap()
                .unwrap();
            assert_eq!(sent, text);
            s.saved.rich_plans.confirm_delivery(id);
            assert_ne!(revision(&s, Access::View), mirror.display.revision);
            assert_eq!(sync(&s, Access::View, &mut transfer, &mut mirror), 0);
            let recent = ConversationState::capture(&s, Access::View);
            for (exact, edited) in [
                (&recent.items[0], &recent.items[1]),
                (
                    mirror.display.items[0].as_ref(),
                    mirror.display.items[1].as_ref(),
                ),
            ] {
                assert_eq!(provider::item_text(exact), text);
                assert_eq!(
                    exact["groveApproval"],
                    json!({"title":"Test plan","revision":"r1"})
                );
                assert!(edited.get("groveApproval").is_none());
            }
            s.saved.rich_plans.revisions[0].publication = Some(
                serde_json::from_value(json!({
                    "scope":"private", "publication_id":"immutable", "visual_id":"series",
                    "revision_id":"r1","source_digest":"digest","item_id":"plan",
                    "turn_id":"turn","title":"Test plan"
                }))
                .unwrap(),
            );
            assert_ne!(revision(&s, Access::View), mirror.display.revision);
            assert_eq!(sync(&s, Access::View, &mut transfer, &mut mirror), 0);
            assert!(mirror.display.items[0]["groveApproval"]["artifact"].is_string());
            assert_eq!(sync(&s, Access::View, &mut transfer, &mut mirror), 2);
        }
    }

    #[test]
    fn view_publications_have_anchors_without_arguments() {
        let item = json!({"type":"mcpToolCall","id":"a","arguments":{"private":true}});
        assert!(project(&item, Access::View, false).is_null());
        let row = project(&item, Access::View, true);
        assert_eq!(row["id"], "a");
        assert!(row.get("arguments").is_none());
    }
}
