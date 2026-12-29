//! Native session actions are executed by the owner of the provider actor.
use super::*;
use grove_core::provider::{Action, Snapshot};

#[derive(Clone, Serialize, Deserialize, Debug)]
pub enum Command {
    MarkReviewed(usize),
    Compact,
    Clear,
    Reconnect,
    RefreshContext,
    Rename(String),
    RegenerateTitle,
    Fork { id: String, restore: bool },
    Rewind { id: String, files: bool },
    Changes(String),
    ChangeMenu { pull_request: bool },
}
impl Command {
    pub(super) fn access(&self) -> Access {
        match self {
            Self::Changes(_) | Self::ChangeMenu { .. } | Self::Rewind { files: true, .. } => {
                Access::Development
            }
            _ => Access::Agents,
        }
    }
    pub(super) fn action(self, s: &Snapshot) -> Result<Action> {
        Ok(match self {
            Self::MarkReviewed(work_period) => {
                ensure!(
                    s.review_completion() == Some(work_period),
                    "This review has changed"
                );
                Action::MarkReviewed { work_period }
            }
            Self::Reconnect => {
                ensure!(
                    matches!(
                        s.status,
                        grove_core::provider::Status::Disconnected
                            | grove_core::provider::Status::Failed
                    ),
                    "Already connected"
                );
                Action::Reconnect
            }
            Self::RefreshContext => Action::RefreshContext,
            Self::Rename(title) => {
                let title = title.trim();
                ensure!(
                    !title.is_empty() && title.len() <= 512 && !title.chars().any(char::is_control),
                    "Choose a shorter, single-line title"
                );
                Action::SetTitle(title.to_owned())
            }
            Self::RegenerateTitle => Action::RegenerateTitle,
            _ => bail!("Unsupported session command"),
        })
    }
}

pub(super) fn position(s: &Snapshot, id: &str) -> Result<usize> {
    let mut matches = s
        .saved
        .items
        .iter()
        .enumerate()
        .filter(|(_, item)| !id.is_empty() && item["id"].as_str() == Some(id));
    let (index, _) = matches.next().context("Message changed")?;
    ensure!(matches.next().is_none(), "Ambiguous message");
    Ok(index)
}

pub(super) fn fork_boundary(s: &Snapshot, id: &str, restore: bool) -> Result<usize> {
    let boundary = position(s, id)? + usize::from(!restore);
    ensure!(
        s.can_fork_at(boundary, restore)
            && (!restore || s.saved.items[boundary]["type"] == "userMessage"),
        "Fork unavailable"
    );
    Ok(boundary)
}

use grove_core::change_description::Scope;
pub(super) fn workflow(text: &str) -> Result<(bool, Option<Scope>)> {
    use grove_core::{describe_skill as d, review_skill as r};
    if r::is_invocation(text) {
        Ok((
            true,
            match r::invocation(text).context(r::USAGE)? {
                r::ScopePreference::Current | r::ScopePreference::Local => Some(Scope::Local),
                r::ScopePreference::PullRequest => None,
                r::ScopePreference::PullRequestUrl(url) => Some(Scope::PullRequest { url }),
            },
        ))
    } else {
        Ok((
            false,
            match d::invocation(text).context(d::USAGE)? {
                d::ScopePreference::Current | d::ScopePreference::Local => Some(Scope::Local),
                d::ScopePreference::PullRequest => None,
                d::ScopePreference::PullRequestUrl(url) => Some(Scope::PullRequest { url }),
            },
        ))
    }
}
pub(super) fn attached(path: &str) -> std::result::Result<Scope, String> {
    let path = std::path::Path::new(path);
    let before = grove_core::checkout_git::inspect(path)?;
    let pr = grove_core::checkout_pr::inspect(path, &before)?
        .ok_or("No pull request attached to this checkout")?;
    if grove_core::checkout_git::inspect(path)?.target_identity() != before.target_identity() {
        return Err("Checkout changed. Try again.".into());
    }
    Ok(Scope::PullRequest { url: pr.url })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn forks_exclude_the_restored_prompt_and_include_the_selected_response() {
        use grove_core::provider::{Provider, SavedSession, Status};
        for provider in [Provider::Codex, Provider::Claude] {
            let mut s = Snapshot::new(SavedSession::empty(
                "key".into(),
                provider,
                "project".into(),
                "/checkout".into(),
            ));
            s.status = Status::Done;
            s.saved
                .items
                .push(serde_json::json!({"id":"u","type":"userMessage","text":"draft"}));
            s.saved
                .items
                .push(serde_json::json!({"id":"a","type":"agentMessage","text":"done"}));
            let before = fork_boundary(&s, "u", true).unwrap();
            assert_eq!(before, 0);
            assert_eq!(s.saved.fork_at(before, false).unwrap().draft, "");
            assert_eq!(fork_boundary(&s, "a", false).unwrap(), 2);
            assert!(fork_boundary(&s, "a", true).is_err());
            assert!(fork_boundary(&s, "missing", false).is_err());
            s.status = Status::Working;
            assert!(fork_boundary(&s, "u", true).is_err());
            assert!(fork_boundary(&s, "a", false).is_err());
        }
    }

    #[test]
    fn commands_use_native_parsers_and_reject_ambiguous_anchors() {
        assert!(matches!(
            workflow("/review local"),
            Ok((true, Some(Scope::Local)))
        ));
        assert!(matches!(
            workflow("/describe-changes pr"),
            Ok((false, None))
        ));
        assert!(workflow("/review invalid").is_err());
        assert_eq!(
            Command::Changes("/review".into()).access(),
            Access::Development
        );
        assert_eq!(
            Command::Rewind {
                id: "u".into(),
                files: true
            }
            .access(),
            Access::Development
        );
        for provider in [
            grove_core::provider::Provider::Codex,
            grove_core::provider::Provider::Claude,
        ] {
            let mut s = Snapshot::new(grove_core::provider::SavedSession::empty(
                "k".into(),
                provider,
                "project".into(),
                "/checkout".into(),
            ));
            assert!(Command::MarkReviewed(1).action(&s).is_err());
            assert!(Command::Rename("bad\ntitle".into()).action(&s).is_err());
            s.saved
                .items
                .push(serde_json::json!({"id":"u","type":"userMessage"}));
            assert_eq!(position(&s, "u").unwrap(), 0);
            s.saved
                .items
                .push(serde_json::json!({"id":"u","type":"userMessage"}));
            assert!(position(&s, "u").is_err());
        }
    }
}
