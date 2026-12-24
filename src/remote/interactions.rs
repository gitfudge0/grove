//! Host-validated interaction responses and peer-owned queue operations.
use super::Access;
use anyhow::{ensure, Context as _, Result};
use grove_core::{
    elicitation::{ElicitationMode, ElicitationRequest},
    provider::{Action, QuestionAnswerAck, QuestionAnswers, QuestionRequest, Snapshot},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub(crate) fn fingerprint(value: &impl Serialize) -> Option<[u8; 32]> {
    Some(Sha256::digest(serde_json::to_vec(value).ok()?).into())
}

fn bounded<T: Serialize + Clone>(items: &[T], allowed: impl Fn(&T) -> bool) -> Vec<T> {
    let mut remaining = 32 * 1024;
    items
        .iter()
        .filter(|item| {
            if !allowed(item) {
                return false;
            }
            let Ok(bytes) = serde_json::to_vec(item) else {
                return false;
            };
            if bytes.len() > remaining {
                return false;
            }
            remaining -= bytes.len();
            true
        })
        .cloned()
        .collect()
}

fn shareable(q: &QuestionRequest) -> bool {
    !q.questions.is_empty() && !q.questions.iter().any(|item| item.secret)
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Requests {
    pub approvals: Vec<Value>,
    pub questions: Vec<QuestionRequest>,
    pub(super) forms: Vec<ElicitationRequest>,
    acknowledgements: Vec<(u64, Value, Option<String>)>,
    can_redirect: bool,
}
impl Requests {
    pub fn capture(s: &Snapshot, access: Access) -> Self {
        if access < Access::Agents {
            return Self::default();
        }
        Self {
            approvals: bounded(&s.approvals, |_| true),
            questions: bounded(&s.questions, shareable),
            forms: bounded(&s.elicitations, |e| {
                access == Access::Development && matches!(e.mode, ElicitationMode::Form(_))
            }),
            acknowledgements: s
                .question_answer_acks
                .iter()
                .rev()
                .take(32)
                .filter(|ack| {
                    serde_json::to_vec(&ack.id).is_ok_and(|b| b.len() <= 256)
                        && ack.turn_id.as_ref().is_none_or(|t| t.len() <= 256)
                })
                .map(|ack| (ack.sequence, ack.id.clone(), ack.turn_id.clone()))
                .collect(),
            can_redirect: s.can_redirect,
        }
    }
    pub fn needs_host(&self, s: &Snapshot) -> bool {
        self.questions.len() != s.questions.len()
            || self.approvals.len() != s.approvals.len()
            || self.forms.len() != s.elicitations.len()
    }
    pub fn apply(&self, s: &mut Snapshot) {
        s.approvals.extend_from_slice(&self.approvals);
        s.questions.extend_from_slice(&self.questions);
        s.elicitations.clone_from(&self.forms);
        s.can_redirect = self.can_redirect;
        s.question_answer_acks = self
            .acknowledgements
            .iter()
            .rev()
            .map(|(sequence, id, turn_id)| QuestionAnswerAck {
                sequence: *sequence,
                id: id.clone(),
                turn_id: turn_id.clone(),
                thread_id: s.saved.thread_id.clone(),
            })
            .collect();
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Reply {
    Approval {
        epoch: u64,
        id: Value,
        choice: String,
        input: Option<Value>,
        feedback: Option<String>,
        fingerprint: [u8; 32],
    },
    Form {
        epoch: u64,
        id: Value,
        action: String,
        content: Option<Value>,
        fingerprint: [u8; 32],
    },
}
impl Reply {
    pub fn access(&self) -> Access {
        match self {
            Self::Approval {
                choice,
                input: None,
                ..
            } if matches!(
                choice.as_str(),
                "deny" | "cancel" | "allow_once" | "permission_turn"
            ) =>
            {
                Access::Agents
            }
            _ => Access::Development,
        }
    }
    pub(super) fn action(self, s: &Snapshot, access: Access) -> Result<Action> {
        ensure!(access >= self.access(), "Full access required");
        let offered = Requests::capture(s, access);
        let (epoch, action) = match self {
            Self::Approval {
                epoch,
                id,
                choice,
                input,
                feedback,
                fingerprint: expected,
            } => {
                let request = offered
                    .approvals
                    .iter()
                    .find(|a| a["id"] == id && fingerprint(a) == Some(expected))
                    .context("Approval changed")?;
                grove_core::controls::approval_response(
                    request,
                    &choice,
                    input.clone(),
                    feedback.clone(),
                )
                .map_err(anyhow::Error::msg)?;
                (
                    epoch,
                    Action::RespondApproval {
                        id,
                        choice,
                        input,
                        feedback,
                    },
                )
            }
            Self::Form {
                epoch,
                id,
                action,
                content,
                fingerprint: expected,
            } => {
                let request = offered
                    .forms
                    .iter()
                    .find(|r| r.id == id && fingerprint(r) == Some(expected))
                    .context("Form changed")?;
                match (action.as_str(), content.as_ref()) {
                    ("accept", Some(data)) => {
                        request.validate_content(data).map_err(anyhow::Error::msg)?;
                    }
                    ("cancel" | "decline", None) => {}
                    _ => anyhow::bail!("Invalid form response"),
                }
                (
                    epoch,
                    Action::RespondElicitation {
                        id,
                        action,
                        content,
                    },
                )
            }
        };
        ensure!(epoch == s.interaction_epoch, "Request changed");
        Ok(Action::Interaction {
            epoch,
            action: Box::new(action),
        })
    }
}

pub(super) fn validate_question(
    s: &Snapshot,
    epoch: u64,
    instance: u64,
    id: &Value,
    answers: Option<&QuestionAnswers>,
) -> Result<()> {
    let offered = Requests::capture(s, Access::Agents);
    let q = offered
        .questions
        .iter()
        .find(|q| &q.id == id && q.instance() == instance && epoch == s.interaction_epoch)
        .context("Question changed")?;
    if let Some(values) = answers {
        q.validate(values).map_err(anyhow::Error::msg)?;
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum QueueAction {
    Edit(u64, String),
    Remove(u64),
    Steer(u64),
    Dismiss(u64),
    Resume,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Queue {
    pub revision: u64,
    pub resume: bool,
    #[serde(default)]
    pub can_steer: bool,
    pub editable: Vec<u64>,
    pub attached: Vec<u64>,
    pub sending: Vec<u64>,
    pub uncertain: Vec<u64>,
    pub steering: Vec<u64>,
    pub held: Option<u64>,
}
impl Queue {
    pub fn apply(&self, s: &mut Snapshot) {
        s.queue_sending.clone_from(&self.sending);
        s.queue_uncertain.clone_from(&self.uncertain);
        s.queue_steering.clone_from(&self.steering);
        s.queue_edit = self.held;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::{ConversationState, Op};
    use grove_core::provider::{Provider, SavedSession};
    use serde_json::json;

    fn state(provider: Provider) -> Snapshot {
        Snapshot::new(SavedSession::empty(
            "local".into(),
            provider,
            "test".into(),
            "/repo".into(),
        ))
    }
    #[test]
    fn grouped_answers_validate_all_fields_and_reject_private_or_stale_requests() {
        for provider in [Provider::Codex, Provider::Claude] {
            let mut s = state(provider);
            let q = QuestionRequest::from_codex(
                json!(1),
                &json!({"questions":[
                    {"id":"a","question":"What?"},{"id":"b","question":"Where?"}
                ]}),
            )
            .unwrap();
            s.questions.push(q.clone());
            let data = ConversationState::capture(&s, Access::Agents);
            let mut client = state(provider);
            serde_json::from_slice::<ConversationState>(&serde_json::to_vec(&data).unwrap())
                .unwrap()
                .apply(&mut client, None);
            assert_eq!(client.questions[0].questions.len(), 2);
            let mut answers = QuestionAnswers::from([("a".into(), vec!["test".into()])]);
            let check = |s: &Snapshot, answers: &QuestionAnswers| {
                validate_question(s, s.interaction_epoch, q.instance(), &q.id, Some(answers))
            };
            assert!(check(&s, &answers).is_err());
            answers.insert("b".into(), vec!["here".into()]);
            assert!(check(&s, &answers).is_ok());
            assert!(validate_question(
                &s,
                s.interaction_epoch + 1,
                q.instance(),
                &q.id,
                Some(&answers)
            )
            .is_err());
            assert!(
                validate_question(&s, s.interaction_epoch, q.instance() + 1, &q.id, None).is_err()
            );
            s.questions[0].questions[1].secret = true;
            assert!(check(&s, &answers).is_err());
            assert!(ConversationState::capture(&s, Access::Development)
                .question
                .is_none());
        }
    }
    #[test]
    fn approval_changes_require_current_request_and_permission() {
        let mut s = state(Provider::Claude);
        let approval = json!({"id":5,"claudeInput":{"text":"old"},"claudeRequest":{"permission_suggestions":[{"type":"addRules"}]}});
        s.approvals.push(approval.clone());
        let reply = Reply::Approval {
            epoch: s.interaction_epoch,
            id: json!(5),
            choice: "claude_suggestion_0".into(),
            input: Some(json!({"text":"new"})),
            feedback: None,
            fingerprint: fingerprint(&approval).unwrap(),
        };
        assert_eq!(Op::Respond(reply.clone()).access(), Access::Development);
        assert!(reply.clone().action(&s, Access::Agents).is_err());
        assert!(reply.clone().action(&s, Access::Development).is_ok());
        s.approvals[0]["claudeInput"]["text"] = json!("changed");
        assert!(reply.action(&s, Access::Development).is_err());
        let mut s = state(Provider::Codex);
        s.approvals.push(json!({"id": "a","method":"item/commandExecution/requestApproval","params":{"availableDecisions":["decline"]}}));
        let mut reply = Reply::Approval {
            epoch: s.interaction_epoch,
            id: json!("a"),
            choice: "allow_session".into(),
            input: None,
            feedback: None,
            fingerprint: fingerprint(&s.approvals[0]).unwrap(),
        };
        assert!(reply.clone().action(&s, Access::Development).is_err());
        if let Reply::Approval { choice, .. } = &mut reply {
            *choice = "deny".into();
        }
        assert!(reply.action(&s, Access::Agents).is_ok());
    }

    #[test]
    fn full_access_forms_are_validated_and_url_challenges_stay_on_host() {
        for provider in [Provider::Codex, Provider::Claude] {
            let mut s = state(provider);
            let form=ElicitationRequest::parse_codex(json!(9),&json!({"message":"Pick","requestedSchema":{"type":"object","properties":{"yes":{"type":"boolean"}},"required":["yes"]}})).unwrap();
            s.elicitations.push(form.clone());
            s.elicitations.push(ElicitationRequest {
                mode: ElicitationMode::Url {
                    url: "https://private.example".into(),
                    elicitation_id: "secret-token".into(),
                },
                id: json!(10),
                ..form.clone()
            });
            assert_eq!(
                Requests::capture(&s, Access::Agents).forms,
                [] as [grove_core::elicitation::ElicitationRequest; 0]
            );
            let data = Requests::capture(&s, Access::Development);
            assert_eq!(data.forms.len(), 1);
            assert!(!serde_json::to_string(&data)
                .unwrap()
                .contains("secret-token"));
            let reply = |content| Reply::Form {
                epoch: s.interaction_epoch,
                id: form.id.clone(),
                action: "accept".into(),
                content: Some(content),
                fingerprint: fingerprint(&form).unwrap(),
            };
            assert!(reply(json!({})).action(&s, Access::Development).is_err());
            assert!(reply(json!({"yes":true}))
                .action(&s, Access::Development)
                .is_ok());
            assert!(reply(json!({"yes":true}))
                .action(&s, Access::Agents)
                .is_err());
        }
    }
}
