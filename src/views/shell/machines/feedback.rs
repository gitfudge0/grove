//! Controller-side requests describe intent only. Provider activity, outcomes
//! and the canonical transcript always come from the host.
use super::*;
use crate::{
    remote::{
        archive::Request as Archive,
        artifacts::{
            plan::{ChangeAction, Command as Plan},
            Request as Artifact,
        },
        interactions::{QueueAction, Reply},
    },
    views::status::{self, StatusKind},
};

pub(super) fn completion_status(op: Option<&Op>, message: String) -> String {
    if message == "Dispatched to host" {
        return String::new();
    }
    match op {
        Some(Op::Continue(_, true) | Op::Queue(_, QueueAction::Steer(_))) => String::new(),
        _ => message,
    }
}

pub(super) fn working(
    id: &'static str,
    label: impl Into<gpui::SharedString>,
    cx: &App,
) -> gpui::Div {
    status::label(id, StatusKind::Working, label, ICON_SM, cx).text_size(rpx(TEXT_SMALL))
}

impl Machines {
    pub(crate) fn pending_label(&self) -> Option<&'static str> {
        if !self.online || self.pending_workspace != self.target.local_workspace {
            return None;
        }
        let op = self.pending.as_ref()?;
        // The projected bubble represents delivery until host history replaces it.
        // Keep explicit transfers and unrelated actions visible.
        let attachments = self
            .draft
            .as_ref()
            .is_some_and(|d| !d.captured.selection.empty());
        operation_label(op, attachments)
    }

    pub(crate) fn conversation_pending_label(&self) -> Option<&'static str> {
        if !self.online {
            return None;
        }
        if matches!(self.pending, Some(Op::FinishSession)) && !self.closing(self.target.session) {
            return None;
        }
        match self.pending.as_ref() {
            Some(
                Op::Queue(..)
                | Op::Session(_)
                | Op::Respond(_)
                | Op::Approve(..)
                | Op::ReplyQuestion(..)
                | Op::Answer(..)
                | Op::Prompt(_)
                | Op::Continue(..)
                | Op::Configure { .. }
                | Op::RefreshModels
                | Op::History { .. }
                | Op::Plan(..)
                | Op::FinishSession,
            ) => self.pending_label(),
            _ if self.pending_prompt().is_some() => self.pending_label(),
            _ => None,
        }
    }
}

fn operation_label(op: &Op, attachments: bool) -> Option<&'static str> {
    Some(match op {
        Op::RegisterProject { .. } => "Adding project…",
        Op::Receipt(_) | Op::Inspect | Op::InspectDelta => return None,
        Op::Session(command) => match command {
            SessionCommand::MarkReviewed(_) => "Marking reviewed…",
            SessionCommand::Compact => "Compacting context…",
            SessionCommand::Clear => "Clearing conversation…",
            SessionCommand::Reconnect => "Reconnecting agent…",
            SessionCommand::RefreshContext => "Refreshing context…",
            SessionCommand::Rename(_) => "Saving title…",
            SessionCommand::RegenerateTitle => "Regenerating title…",
            SessionCommand::Fork { .. } => "Forking session…",
            SessionCommand::Rewind { .. } => "Rewinding session…",
            SessionCommand::Changes(_) | SessionCommand::ChangeMenu { .. } => "Loading changes…",
        },
        Op::Suggest(_) => "Loading suggestions…",
        Op::History { .. } => "Loading earlier messages…",
        Op::Archive(Archive::List(_) | Archive::Search(..) | Archive::Preview(..)) => {
            "Loading closed sessions…"
        }
        Op::Archive(Archive::Reopen(_)) => "Reopening session…",
        Op::Artifacts(Artifact::List { .. }) => "Loading artifacts…",
        Op::Artifacts(Artifact::Read { .. }) => "Opening artifact…",
        Op::Plan(_, command) => match command {
            Plan::Annotation(_)
            | Plan::Change(ChangeAction::Feedback(_))
            | Plan::Feedback { .. } => "Sending feedback…",
            Plan::Change(ChangeAction::Regenerate) => "Requesting regeneration…",
            Plan::Change(ChangeAction::Publish(_)) => "Updating pull request…",
            Plan::Approve => "Sending plan approval…",
            Plan::ChangeDecisions => "Reopening decisions…",
        },
        Op::Launch(name) if name == "Terminal" => "Opening terminal…",
        Op::Configure { .. } => "Saving settings…",
        Op::RefreshModels | Op::Catalog { refresh: true, .. } => "Refreshing models…",
        Op::Catalog { .. } => "Loading models…",
        // The provisional sidebar card and transcript already represent startup.
        Op::Start { .. } => return None,
        Op::Prompt(_) | Op::Continue(..) if attachments => "Sending attachments…",
        Op::Launch(_) | Op::LaunchRoots(..) => "Starting session…",
        Op::Prompt(_) | Op::Continue(_, true) => return None,
        Op::SideQuestion(_) => "Sending question…",
        Op::OlderSide(_) => "Loading earlier messages…",
        Op::StopSideChat(_) => "Stopping response…",
        Op::Queue(_, QueueAction::Steer(_)) => "Sending direction…",
        Op::Continue(_, false) => "Adding to queue…",
        Op::Upload(..) | Op::Outgoing(..) => "Sending attachments…",
        Op::Stop => "Requesting stop…",
        Op::FinishSession => "Closing session…",
        Op::Respond(Reply::Approval { choice, .. }) => match choice.as_str() {
            "allow_once" => "Sending one-time approval…",
            "allow_session" | "permission_session" => "Sending session approval…",
            "permission_turn" => "Sending turn approval…",
            "deny" => "Sending denial…",
            "cancel" => "Sending cancellation…",
            _ => "Sending decision…",
        },
        Op::Respond(Reply::Form { .. }) | Op::Answer(..) | Op::ReplyQuestion(..) => {
            "Sending answer…"
        }
        Op::Queue(_, QueueAction::Edit(..)) => "Saving queued message…",
        Op::Queue(_, QueueAction::Remove(_)) => "Removing queued message…",
        Op::Queue(_, QueueAction::Dismiss(_)) => "Dismissing message…",
        Op::Queue(_, QueueAction::Resume) => "Resuming queue…",
        Op::Approve(_, _, true) => "Sending one-time approval…",
        Op::Approve(_, _, false) => "Sending denial…",
        Op::Snippet { .. } => "Sending snippet…",
        Op::TerminalPage(_) => "Loading terminal history…",
        Op::Input(_) => "Sending terminal input…",
        Op::Resize(..) => "Resizing terminal…",
        Op::Script(_) => "Starting script…",
        Op::Repository(repo) => checkout_label(repo),
    })
}

fn checkout_label(repo: &Repo) -> &'static str {
    match repo {
        Repo::Browse(Browse::Directory(_), _) => "Loading folder…",
        Repo::Browse(Browse::Find(_), _) | Repo::Files(_) => "Finding files…",
        Repo::Browse(Browse::File(_), _) | Repo::Read(_) => "Reading file…",
        Repo::Browse(Browse::Branches, _) => "Loading branches…",
        Repo::Browse(Browse::PullRequest, _) => "Loading pull request…",
        Repo::Browse(Browse::DiscardScope, _) => "Checking affected files…",
        Repo::Browse(Browse::Changes, _) | Repo::Status => "Refreshing changes…",
        Repo::Browse(Browse::Diff(_) | Browse::Hunk(..), _) | Repo::Diff => "Loading diff…",
        Repo::Browse(..) => "Loading commit history…",
        Repo::Edit(Edit::Files { staged: false, .. } | Edit::Stage(_)) | Repo::Stage => {
            "Staging changes…"
        }
        Repo::Edit(Edit::Files { staged: true, .. } | Edit::Unstage(_)) | Repo::Unstage => {
            "Unstaging changes…"
        }
        Repo::Edit(Edit::Hunk { staged: true, .. }) => "Unstaging hunk…",
        Repo::Edit(Edit::Hunk { staged: false, .. }) => "Staging hunk…",
        Repo::Edit(Edit::Publish(_)) => "Publishing branch…",
        Repo::Edit(Edit::Revert(_)) => "Reverting commit…",
        Repo::Edit(Edit::RestoreEdits(_)) => "Restoring changes…",
        Repo::Edit(Edit::Discard(_) | Edit::SaveEdits) => "Discarding changes…",
        Repo::Edit(Edit::Merge(_)) => "Merging pull request…",
        Repo::Commit(_) => "Creating commit…",
        Repo::Fetch => "Fetching…",
        Repo::Pull => "Pulling changes…",
        Repo::Push => "Pushing changes…",
        Repo::Worktrees => "Loading worktrees…",
        Repo::PickerBases | Repo::PickerInspect => "Checking worktree…",
        Repo::Create(_) | Repo::PickerCreate(..) => "Creating worktree…",
        Repo::Remove | Repo::PickerRemove(..) => "Removing worktree…",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatch_receipts_stay_out_of_checkout() {
        assert_eq!(
            completion_status(
                Some(&Op::Session(crate::remote::SessionCommand::RefreshContext)),
                "Dispatched to host".into()
            ),
            ""
        );
        assert_eq!(completion_status(None, "Dispatched to host".into()), "");
    }

    #[test]
    fn steering_acknowledgments_stay_out_of_checkout() {
        for op in [
            Op::Continue("adjust".into(), true),
            Op::Queue(4, QueueAction::Steer(1)),
        ] {
            assert_eq!(completion_status(Some(&op), "Sent".into()), "");
        }
        assert_eq!(
            completion_status(Some(&Op::Queue(4, QueueAction::Resume)), "Resumed".into()),
            "Resumed"
        );
    }

    #[test]
    fn dashboard_launch_is_quiet_with_or_without_attachments() {
        for agent in ["codex", "claude"] {
            let start = Op::Start {
                roots: Vec::new(),
                agent: agent.into(),
                model: None,
                settings: ModelSettings::default(),
                prompt: "Review this image".into(),
            };
            assert_eq!(operation_label(&start, true), None);
            assert_eq!(operation_label(&start, false), None);
        }
    }

    #[test]
    fn keep_prompt_delivery_quiet_but_show_transfers_and_queue_actions() {
        let message = "private".to_owned();
        let queued = Op::Continue(message.clone(), false);
        assert_eq!(operation_label(&queued, true), Some("Sending attachments…"));
        assert_eq!(operation_label(&queued, false), Some("Adding to queue…"));
        for op in [Op::Prompt(message.clone()), Op::Continue(message, true)] {
            assert_eq!(operation_label(&op, false), None);
            assert_eq!(operation_label(&op, true), Some("Sending attachments…"));
        }
        for op in [Op::Receipt("id".into()), Op::Inspect, Op::InspectDelta] {
            assert_eq!(operation_label(&op, false), None);
        }
        assert_eq!(
            operation_label(&Op::Queue(4, QueueAction::Edit(1, "private".into())), false),
            Some("Saving queued message…")
        );
    }
}
