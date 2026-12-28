//! Controllers can address a plan only by its opaque publication identity.
//! The host owns the actual reference, current revision and delivery state.
use super::{anchor, Access};
use anyhow::{bail, ensure, Context, Result};
use grove_core::{
    provider::{Action, SavedSession},
    rich_plan::{decision_key, DecisionOption, PlanRevision, ResponseDelivery},
    visuals::Reference,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Write as _;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    pub token: Option<String>,
    // Separate from workflow authority, even when both actions are available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub annotation_token: Option<String>,
    pub revision: String,
    // Browser viewers cannot run document scripts. Send display data only
    // for the exact actionable revision, separate from its authority token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub controls: Option<Box<PlanControls>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<Change>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlanControls {
    decisions: Vec<PlanDecision>,
    feedback: bool,
    approve: bool,
    change_decisions: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct PlanDecision {
    key: String,
    prompt: String,
    options: Vec<DecisionOption>,
}

fn controls(saved: &SavedSession, plan: &PlanRevision) -> Option<Box<PlanControls>> {
    let doc = &plan.document;
    let approve = saved
        .rich_plans
        .approval_error(&doc.plan_id, &doc.revision_id)
        .is_none();
    let controls = PlanControls {
        decisions: doc
            .all_decisions()
            .into_iter()
            .map(|d| PlanDecision {
                key: decision_key(&d.id),
                prompt: d.prompt.clone(),
                options: d.options.clone(),
            })
            .collect(),
        feedback: matches!(
            plan.review.delivery,
            ResponseDelivery::Draft | ResponseDelivery::Failed { .. }
        ),
        approve,
        change_decisions: approve && doc.finalized_from.is_some(),
    };
    // Leave room for the final base64 chunk and framing in a 2 MiB record.
    (serde_json::to_vec(&controls).ok()?.len() <= 1024 * 1024).then(|| Box::new(controls))
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub markdown: String,
    pub preview: Option<(String, String)>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ChangeAction {
    Feedback(String),
    Regenerate,
    Publish(String),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Command {
    Change(ChangeAction),
    Annotation(String),
    Approve,
    ChangeDecisions,
    Feedback {
        answers: BTreeMap<String, String>,
        response: String,
    },
}

fn current(saved: &SavedSession, plan: &PlanRevision) -> bool {
    use ResponseDelivery::{Draft, Failed, Sent};
    let state = &plan.review;
    plan.actionable_in(&saved.key)
        && saved
            .rich_plans
            .revisions
            .iter()
            .rev()
            .find(|r| r.document.plan_id == plan.document.plan_id)
            .is_some_and(|latest| latest.document.revision_id == plan.document.revision_id)
        && matches!(state.approval, Draft | Failed { .. })
        && (matches!(state.delivery, Draft | Failed { .. })
            || (!plan.needs_finalization() && matches!(state.delivery, Sent { .. })))
        && !state.request_decision_revision
}

pub(crate) fn metadata(
    saved: &SavedSession,
    reference: &Reference,
    access: Access,
) -> Option<Plan> {
    if access == Access::Development {
        if let Some(doc) = grove_core::artifacts::current_change(saved, reference) {
            use grove_core::{change_artifacts::ResultDocument as D, change_description::Scope};
            let (markdown, preview) = match &doc {
                D::Review(r) => (r.markdown(), None),
                D::Description(d) => (
                    d.markdown(),
                    match &d.snapshot.scope {
                        Scope::Local => None,
                        Scope::PullRequest { url } => Some((url.clone(), d.pr_body())),
                    },
                ),
            };
            let change = Change { markdown, preview };
            if serde_json::to_vec(&change).ok()?.len() > 512 * 1024 {
                return None;
            }
            return Some(Plan {
                annotation_token: Some(artifact_token(reference)),
                controls: None,
                token: Some(change_token(reference, &doc)),
                revision: doc.snapshot().fingerprint.clone(),
                change: Some(change),
            });
        }
    }
    let plan = saved
        .rich_plans
        .revisions
        .iter()
        .find(|r| r.publication.as_ref() == Some(reference))?;
    let actionable = access >= Access::Agents && current(saved, plan);
    Some(Plan {
        annotation_token: actionable.then(|| artifact_token(reference)),
        controls: if actionable {
            controls(saved, plan)
        } else {
            None
        },
        token: actionable.then(|| anchor(&reference.publication_id)),
        revision: plan.document.revision_id.clone(),
        change: None,
    })
}

pub(crate) fn can_annotate_workflow(saved: &SavedSession, reference: &Reference) -> bool {
    if let Some(plan) = saved
        .rich_plans
        .revisions
        .iter()
        .find(|r| r.publication.as_ref() == Some(reference))
    {
        return current(saved, plan);
    }
    grove_core::artifacts::current_change(saved, reference).is_some()
}

// Called only after reading a non-workflow publication with verified provenance.
pub(super) fn annotation_metadata(
    saved: &SavedSession,
    reference: &Reference,
    access: Access,
) -> Option<Plan> {
    (access >= Access::Agents
        && reference.scope == grove_core::visuals::digest(saved.key.as_bytes())
        && saved.visuals.contains(reference))
    .then(|| Plan {
        token: None,
        annotation_token: Some(artifact_token(reference)),
        controls: None,
        revision: reference.revision_id.clone(),
        change: None,
    })
}

pub(crate) fn artifact_token(reference: &Reference) -> String {
    format!(
        "{}.{}",
        reference.scope,
        anchor(&format!(
            "annotation:{}:{}:{}",
            reference.publication_id, reference.revision_id, reference.source_digest
        ))
    )
}

pub(crate) fn annotation_message(
    saved: &SavedSession,
    access: Access,
    token: &str,
    text: &str,
) -> Result<String> {
    ensure!(
        !text.trim().is_empty() && text.len() <= 65536,
        "Enter a shorter, non-empty review"
    );
    ensure!(access >= Access::Agents, "Read-only artifact");
    let scope = grove_core::visuals::digest(saved.key.as_bytes());
    let publications = || {
        saved.visuals.iter().chain(
            saved
                .rich_plans
                .revisions
                .iter()
                .filter_map(|plan| plan.publication.as_ref()),
        )
    };
    let matches = |r: &&Reference| r.scope == scope && artifact_token(r) == token;
    // The host can publish a verified change just before the provider saves
    // its receipt. Resolve that short-lived case through the same catalog as Open.
    let retained;
    let reference = if let Some(r) = publications().find(matches) {
        r
    } else {
        ensure!(
            access == Access::Development,
            "Reopen the original artifact"
        );
        retained = grove_core::artifacts::remote_artifacts(saved, true);
        retained
            .iter()
            .filter_map(|a| a.published_reference())
            .find(matches)
            .context("Reopen the artifact in its original session")?
    };
    let (_, workflow) =
        grove_core::visuals::read_with_provenance(reference).map_err(anyhow::Error::msg)?;
    if workflow {
        ensure!(
            metadata(saved, reference, access)
                .and_then(|m| m.annotation_token)
                .as_deref()
                == Some(token),
            "Reopen the latest artifact with permission to comment"
        );
    } else {
        ensure!(
            saved.visuals.contains(reference),
            "Reopen the original artifact"
        );
    }
    let mut title = reference.title.clone();
    if title
        .rsplit_once(" · Revision ")
        .is_none_or(|(_, n)| n.parse::<usize>().is_err())
    {
        let position = publications()
            .filter(|r| r.visual_id == reference.visual_id)
            .position(|r| r == reference)
            .unwrap_or_default()
            + 1;
        let _ = write!(title, " · Revision {position}");
    }
    let message = format!(
        "Feedback on artifact {} (revision {}):\n\n{}",
        title,
        reference.revision_id,
        text.trim()
    );
    grove_core::provider::validate_prompt(&message, &[]).map_err(anyhow::Error::msg)?;
    Ok(message)
}

fn change_token(
    reference: &Reference,
    doc: &grove_core::change_artifacts::ResultDocument,
) -> String {
    // Invalidate an open editable preview after a successful publish, even when analysis is unchanged.
    anchor(&format!(
        "{}:{:?}",
        reference.publication_id,
        doc.snapshot().original_body
    ))
}
pub(crate) fn resolve(
    saved: &SavedSession,
    token: &str,
) -> Result<grove_core::change_artifacts::ResultDocument> {
    let document = saved
        .visuals
        .iter()
        .rev()
        .find_map(|reference| {
            let doc = grove_core::artifacts::current_change(saved, reference)?;
            (change_token(reference, &doc) == token
                && grove_core::visuals::read_with_provenance(reference).ok()?.1)
                .then_some(doc)
        })
        .context("Result changed. Reopen the latest artifact.")?;
    Ok(document)
}
impl Command {
    pub(crate) fn action(self, saved: &SavedSession, token: &str) -> Result<Action> {
        let plan = saved
            .rich_plans
            .revisions
            .iter()
            .find_map(|plan| {
                let reference = plan.publication.as_ref()?;
                (anchor(&reference.publication_id) == token).then_some(plan)
            })
            .context("Plan unavailable")?;
        self.for_revision(saved, plan)
    }

    /// Both native viewers must check eligibility before acknowledging a handoff.
    /// A finalized revision can still be approved after feedback was submitted.
    pub(crate) fn for_revision(self, saved: &SavedSession, plan: &PlanRevision) -> Result<Action> {
        ensure!(current(saved, plan), "Open the current plan revision");
        let reference = plan.publication.clone().context("Plan unavailable")?;
        match self {
            Self::Change(_) | Self::Annotation(_) => bail!("Not a plan action"),
            Self::Approve | Self::ChangeDecisions => {
                if let Some(error) = saved
                    .rich_plans
                    .approval_error(&plan.document.plan_id, &plan.document.revision_id)
                {
                    bail!(error)
                }
                if matches!(self, Self::Approve) {
                    Ok(Action::ApprovePlanArtifact { reference })
                } else {
                    ensure!(
                        plan.document.finalized_from.is_some(),
                        "No decisions to change"
                    );
                    Ok(Action::ChangePlanArtifactDecisions { reference })
                }
            }
            Self::Feedback { answers, response } => {
                ensure!(
                    response.len()
                        + answers
                            .iter()
                            .map(|(a, b)| a.len() + b.len())
                            .sum::<usize>()
                        <= 65536,
                    "Plan response too large"
                );
                let mut plans = saved.rich_plans.clone();
                let (_, _, complete) = plans
                    .record_artifact_feedback(&reference, &answers, &response)
                    .map_err(anyhow::Error::msg)?;
                ensure!(
                    !response.trim().is_empty() || (complete && !answers.is_empty()),
                    "Enter feedback or answer the plan decisions before sending"
                );
                Ok(Action::PlanArtifactFeedback {
                    reference,
                    answers,
                    response,
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use grove_core::provider::Provider;
    use serde_json::json;

    #[test]
    fn remote_plan_uses_original_message_and_rejects_stale_or_inherited_approval() {
        for provider in [Provider::Codex, Provider::Claude] {
            let mut saved =
                SavedSession::empty("key".into(), provider, "project".into(), "/checkout".into());
            let revision:PlanRevision=serde_json::from_value(json!({
                "message_id":"answer","source":"plan","assets":[],
                "document":{"schema_version":1,"plan_id":"test","revision_id":"r1","title":"Test plan","markdown":"Ship"},
                "publication":{
                    "scope":grove_core::visuals::digest(saved.key.as_bytes()),
                    "visual_id":"series","revision_id":"r1","publication_id":"publication",
                    "source_digest":"digest","item_id":"synthetic-plan-id","turn_id":"turn",
                    "title":"Test plan"
                }
            })).unwrap();
            let reference = revision.publication.clone().unwrap();
            saved.rich_plans.revisions.push(revision.clone());
            let inventory = grove_core::artifacts::remote_artifacts(&saved, false);
            let row = super::super::row(&inventory[0], &saved).unwrap();
            assert_eq!(row.anchor, Some(anchor("answer")));
            let current = metadata(&saved, &reference, Access::Agents).unwrap();
            assert!(can_annotate_workflow(&saved, &reference));
            assert_eq!(current.annotation_token, Some(artifact_token(&reference)));
            assert_ne!(current.annotation_token, current.token);
            assert!(metadata(&saved, &reference, Access::View)
                .unwrap()
                .annotation_token
                .is_none());
            assert!(Command::Approve
                .action(&saved, current.annotation_token.as_deref().unwrap())
                .is_err());
            let controls = current.controls.as_ref().unwrap();
            assert!(controls.approve && controls.feedback && !controls.change_decisions);
            assert!(metadata(&saved, &reference, Access::View)
                .unwrap()
                .controls
                .is_none());
            let mut undecided = saved.clone();
            undecided.rich_plans.revisions[0].document.decisions.push(
                serde_json::from_value(json!({
                    "id":"rollout","prompt":"Start with which team?","default":"eng",
                    "options":[{"id":"eng","label":"Engineering"}]
                }))
                .unwrap(),
            );
            let open = metadata(&undecided, &reference, Access::Agents).unwrap();
            let controls = open.controls.unwrap();
            assert!(!controls.approve && !controls.change_decisions);
            let key = decision_key("rollout");
            assert_eq!(controls.decisions[0].key, key);
            assert!(!serde_json::to_string(&controls)
                .unwrap()
                .contains("default"));
            let token = open.token.unwrap();
            assert!(Command::Approve.action(&undecided, &token).is_err());
            assert!(Command::Feedback {
                answers: BTreeMap::from([(key, "option:eng".to_owned())]),
                response: String::new()
            }
            .action(&undecided, &token)
            .is_ok());
            let mut approved = saved.clone();
            let (_, payload) = approved
                .rich_plans
                .prepare_approval("test", "r1")
                .unwrap()
                .unwrap();
            let message = json!({"type":"userMessage","content":[{"type":"text","text":payload}]});
            let receipt = super::super::approval(&approved, &message, &payload).unwrap();
            assert_eq!(receipt["artifact"], row.id);
            let attached = json!({"type":"userMessage","content":[{"type":"text","text":payload},{"type":"image"}]});
            assert!(super::super::approval(&approved, &attached, &payload).is_none());
            assert!(metadata(&saved, &reference, Access::View)
                .unwrap()
                .token
                .is_none());
            let token = metadata(&saved, &reference, Access::Agents)
                .unwrap()
                .token
                .unwrap();
            assert!(
                matches!(Command::Approve.action(&saved,&token),Ok(Action::ApprovePlanArtifact { reference: r }) if r==reference)
            );
            assert!(Command::Approve.action(&saved, "unrelated").is_err());
            let feedback = Command::Feedback {
                answers: BTreeMap::new(),
                response: "Explain the next step".into(),
            };
            assert!(feedback.clone().action(&saved, &token).is_ok());
            let mut submitted = saved.clone();
            submitted.rich_plans.revisions[0].review.delivery = ResponseDelivery::Sent { id: 1 };
            let controls = metadata(&submitted, &reference, Access::Agents)
                .unwrap()
                .controls
                .unwrap();
            assert!(!controls.feedback && controls.approve);
            assert!(feedback.action(&submitted, &token).is_err());
            assert!(Command::Approve.action(&submitted, &token).is_ok());
            saved.rich_plans.revisions[0].inherited = true;
            assert!(Command::Approve.action(&saved, &token).is_err());
            saved.rich_plans.revisions[0].inherited = false;
            let mut newer = revision;
            newer.document.revision_id = "r2".into();
            newer.publication.as_mut().unwrap().publication_id = "publication2".into();
            saved.rich_plans.revisions.push(newer);
            assert!(!can_annotate_workflow(&saved, &reference));
            assert!(metadata(&saved, &reference, Access::Agents)
                .unwrap()
                .annotation_token
                .is_none());
            assert!(metadata(&saved, &reference, Access::Agents)
                .unwrap()
                .controls
                .is_none());
            assert!(Command::Approve.action(&saved, &token).is_err());
        }
    }
}

#[test]
fn remote_change_actions_require_full_access_and_current_host_result() {
    use crate::remote::Op;
    use grove_core::provider::Provider;
    for action in [
        ChangeAction::Publish("edited".into()),
        ChangeAction::Regenerate,
        ChangeAction::Feedback("note".into()),
    ] {
        let op = Op::Plan("expired".into(), Command::Change(action));
        assert_eq!(op.access(), Access::Development);
    }
    for provider in [Provider::Codex, Provider::Claude] {
        let saved =
            SavedSession::empty("session".into(), provider, "project".into(), "/repo".into());
        assert!(resolve(&saved, "expired").is_err());
    }
}

#[cfg(test)]
#[test]
fn annotation_tokens_require_the_owned_publication_and_agent_access() {
    for provider in [
        grove_core::provider::Provider::Codex,
        grove_core::provider::Provider::Claude,
    ] {
        let mut saved =
            SavedSession::empty("key".into(), provider, "project".into(), "/checkout".into());
        let reference:Reference=serde_json::from_value(serde_json::json!({
            "scope":grove_core::visuals::digest(saved.key.as_bytes()), "visual_id":"series","revision_id":"r1",
            "publication_id":"pub","source_digest":"body","item_id":"tool","turn_id":"turn","title":"Guide"
        })).unwrap();
        assert!(annotation_metadata(&saved, &reference, Access::Development).is_none());
        saved.visuals.push(reference.clone());
        assert!(annotation_metadata(&saved, &reference, Access::View).is_none());
        let control = annotation_metadata(&saved, &reference, Access::Agents).unwrap();
        assert!(control.token.is_none());
        let token = control.annotation_token.unwrap();
        assert!(annotation_message(&saved, Access::Agents, &token, "  ").is_err());
        assert!(Command::Approve.action(&saved, &token).is_err());
        saved.visuals[0].revision_id = "r2".into();
        assert_ne!(token, artifact_token(&saved.visuals[0]));
        assert!(annotation_message(&saved, Access::Agents, &token, "Review").is_err());
        saved.key = "fork".into();
        assert!(annotation_metadata(&saved, &saved.visuals[0], Access::Agents).is_none());
    }
}
