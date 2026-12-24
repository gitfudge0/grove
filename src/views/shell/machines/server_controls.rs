use super::*;

pub(super) fn snapshot(id: &Identity) -> Result<local::Sharing> {
    Ok(serde_json::from_str(&local::admin(
        id,
        vec!["sharing".into()],
    )?)?)
}

impl Machines {
    pub(super) fn apply_sharing(&mut self, mut state: local::Sharing, cx: &mut Context<Self>) {
        self.service.update(cx, |service, cx| {
            service.direct = state.direct;
            service.host.book = std::mem::take(&mut state.book);
            service.host.invitation = state.invitation.take().and_then(|(token, g, seconds)| {
                let created =
                    Instant::now().checked_sub(std::time::Duration::from_secs(seconds))?;
                Some((token, g, created))
            });
            service.server = state;
            cx.notify();
        });
        cx.notify();
    }

    pub(super) fn server_control(&mut self, action: &Ui, cx: &mut Context<Self>) -> bool {
        let level = |a: Access| match a {
            Access::View => "view",
            Access::Agents => "agents",
            Access::Development => "full",
        };
        let mut args: Vec<String> = match action {
            Ui::ShowCode => vec!["pair"],
            Ui::Share(true) => vec!["share"],
            Ui::Share(false) => vec!["ssh-only"],
            Ui::Disable => vec!["unshare"],
            Ui::Invite => vec!["invite", level(self.invite_access)],
            Ui::CopyInvite => vec!["copy-invite", level(self.invite_access)],
            Ui::Advertise => vec!["nearby"],
            Ui::Allow(number, Some(a)) => vec!["approve", number, level(*a)],
            Ui::Allow(_, None) => vec!["deny"],
            Ui::Change(key, a) => vec!["change", key, level(*a)],
            Ui::Revoke(key) => vec!["revoke", key],
            _ => return false,
        }
        .into_iter()
        .map(str::to_owned)
        .collect();
        let invite = matches!(action, Ui::Invite | Ui::CopyInvite);
        // The default persisted workspace can lag behind a desktop selection.
        // Bind a grant to the workspace visible when the user authorized it.
        if (invite || matches!(action, Ui::Allow(_, Some(_))))
            && fleet::fleet(cx).is_some_and(|hub| {
                hub.read(cx)
                    .clients
                    .get(local::KEY)
                    .is_some_and(|p| p.read(cx).state.local_sidebar.is_some())
            })
        {
            args.push(
                cx.global::<crate::settings::SettingsState>()
                    .store
                    .workspaces
                    .active
                    .to_string(),
            );
        }
        let nearby = matches!(action, Ui::Share(true));
        let id = self.service.read(cx).host.identity.clone();
        self.status = "Updating sharing…".into();
        cx.spawn(async move |this, cx| {
            let (result, status) = cx
                .background_spawn(async move {
                    let result = local::admin(&id, args).and_then(|msg| {
                        if nearby {
                            local::admin(&id, vec!["nearby".into()])
                        } else {
                            Ok(msg)
                        }
                    });
                    (result, snapshot(&id))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(status) = status {
                    this.apply_sharing(status, cx);
                }
                this.status = match result {
                    Ok(link) if invite => {
                        cx.write_to_clipboard(ClipboardItem::new_string(link));
                        "Invitation copied".into()
                    }
                    Ok(_) => String::new(),
                    Err(e) => e.to_string(),
                };
                this.refresh_countdown(cx);
                cx.notify();
            });
        })
        .detach();
        true
    }
}
