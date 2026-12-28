//! Home checkout traffic stays off the selected session's command and reply path.
use super::*;
pub(crate) use crate::remote::HomeGitSnapshot as Snapshot;

impl RemoteCheckout {
    pub(crate) fn supports_home_git(&self, cx: &App) -> bool {
        !self.connected
            && self.target.session == 0
            && self.history_support
            && self.panel.read(cx).state.home_git
    }

    pub(crate) fn git_status(
        &self,
        cx: &App,
    ) -> impl std::future::Future<Output = Result<Snapshot, String>> + use<> {
        let reply = self
            .supports_home_git(cx)
            .then(|| self.read::<Snapshot>(Browse::HomeStatus, cx));
        async move {
            let status = reply
                .ok_or("Update Grove on the other computer to manage changes")?
                .await?;
            if status.revision.is_empty() {
                return Err("Checkout status is incomplete. Refresh changes.".into());
            }
            Ok(status)
        }
    }

    pub(crate) fn git_run(
        &self,
        revision: String,
        op: Repo,
        cx: &App,
    ) -> impl std::future::Future<Output = Result<(), String>> + use<> {
        let queued = self.queue_git(revision, op, cx);
        async move {
            match queued?.await {
                Ok(Response::Done(_)) => Ok(()),
                Ok(Response::Error(message)) => Err(message),
                Ok(Response::Denied) => {
                    Err("Full access is required to update this checkout.".into())
                }
                _ => Err("Git result unknown. Refresh changes before retrying.".into()),
            }
        }
    }

    fn queue_git(
        &self,
        revision: String,
        op: Repo,
        cx: &App,
    ) -> Result<futures::channel::oneshot::Receiver<Response>, String> {
        if revision.is_empty() || !self.is_current(cx) || !self.supports_home_git(cx) {
            return Err("Checkout changed. Refresh changes before retrying.".into());
        }
        // Home commands execute directly. Keep operations that still require
        // the full checkout workflow (e.g. removing a worktree) out of it.
        if !matches!(
            op,
            Repo::Commit(_)
                | Repo::Fetch
                | Repo::Pull
                | Repo::Push
                | Repo::Edit(
                    Edit::Files { .. }
                        | Edit::Hunk { .. }
                        | Edit::Revert(_)
                        | Edit::Publish(_)
                        | Edit::SaveEdits
                        | Edit::RestoreEdits(_)
                )
        ) {
            return Err("This action is unavailable in Changes.".into());
        }
        let panel = self.panel.read(cx);
        if panel.pending.is_some() || panel.confirm.is_some() || panel.draft.is_some() {
            return Err("Computer busy. Try again.".into());
        }
        let mut target = self.target.clone();
        target.revision = revision;
        let request = Request {
            target,
            id: random(),
            op: Op::Repository(op),
        };
        let (send, recv) = futures::channel::oneshot::channel();
        panel
            .worker
            .as_ref()
            .ok_or("Computer unavailable.")?
            .try_send((
                self.connection,
                client::Job::Picker(Box::new(request), send),
            ))
            .map_err(|_| "Computer busy. Try again.")?;
        Ok(recv)
    }
}
