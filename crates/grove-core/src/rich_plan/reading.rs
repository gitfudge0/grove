//! Derive reader-facing context without changing the plan or its approval identity.
use super::{PlanDocument, PlanRevision, PlanStore, ResponseDelivery as Delivery};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, fmt::Write as _};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Settled {
    pub(super) prompt: String,
    pub(super) answer: String,
}

impl PlanRevision {
    fn pending_answers(&self) -> usize {
        let Some(draft) = &self.review.artifact_draft else {
            return self.unanswered_decisions().len();
        };
        // The reader restores this complete, validated snapshot, including cleared answers.
        self.document
            .all_decisions()
            .iter()
            .filter(|d| {
                let key = super::decision_key(&d.id);
                draft.answers.get(&key).is_none_or(|value| {
                    value
                        .strip_prefix("custom:")
                        .is_some_and(|text| text.trim().is_empty())
                })
            })
            .count()
    }
}

impl PlanStore {
    /// Only confirmed submissions count. A draft, even with every radio selected,
    /// must not turn into a settled decision on a later revision.
    pub(super) fn settled_before(&self, doc: &PlanDocument) -> Vec<Settled> {
        // Scan newest first so reopened or superseded answers never enter the snapshot.
        let mut seen: HashSet<_> = doc
            .all_decisions()
            .into_iter()
            .map(|d| d.id.as_str())
            .collect();
        let mut rows = Vec::new();
        for previous in self
            .revisions
            .iter()
            .rev()
            .filter(|p| p.document.plan_id == doc.plan_id)
        {
            if !matches!(previous.review.delivery, Delivery::Sent { .. }) {
                continue;
            }
            let Some(answers) = &previous.review.submitted_answers else {
                continue;
            };
            for d in previous.document.all_decisions().into_iter().rev() {
                if let Some(answer) = answers.get(&d.id) {
                    if !seen.insert(d.id.as_str()) {
                        continue;
                    }
                    rows.push(Settled {
                        prompt: d.prompt.clone(),
                        answer: answer.clone(),
                    });
                }
            }
        }
        rows.reverse();
        rows
    }

    pub fn attachment_label(&self, plan: &PlanRevision, owner: &str, readonly: bool) -> String {
        let doc = &plan.document;
        let revision: String = doc
            .revision_id
            .chars()
            .filter(|c| !c.is_control())
            .take(64)
            .collect();
        let mut label = format!("Plan · {revision}");
        let count = plan
            .settled
            .len()
            .max(doc.finalized_from.as_ref().map_or(0, |f| f.answers.len()));
        if count > 0 {
            let _ = write!(
                label,
                " · {count} {} settled",
                if count == 1 { "decision" } else { "decisions" }
            );
        }
        let latest = self
            .revisions
            .iter()
            .rev()
            .find(|r| r.document.plan_id == doc.plan_id);
        let status = if latest.is_none_or(|r| r.document.revision_id != doc.revision_id) {
            "Historical revision"
        } else if readonly || !plan.actionable_in(owner) {
            "Read only"
        } else {
            match (&plan.review.approval, &plan.review.delivery) {
                (Delivery::Sent { .. }, _) => "Approved",
                (Delivery::Queued { .. }, _) => "Approval queued",
                (Delivery::Uncertain { .. }, _) => "Approval unconfirmed",
                (Delivery::Failed { .. }, _) => "Approval failed",
                (_, Delivery::Uncertain { .. }) => "Feedback unconfirmed",
                (_, Delivery::Queued { .. }) => "Feedback queued",
                (_, Delivery::Failed { .. }) => "Feedback failed",
                (_, Delivery::Sent { .. }) if plan.needs_finalization() => "Awaiting revision",
                _ if plan.review.request_decision_revision => "Awaiting revised decisions",
                _ if plan.needs_finalization() => match plan.pending_answers() {
                    0 => "Review answers",
                    1 => "1 answer needed",
                    n => return format!("{label} · {n} answers needed"),
                },
                _ => "Awaiting approval",
            }
        };
        format!("{label} · {status}")
    }
}
