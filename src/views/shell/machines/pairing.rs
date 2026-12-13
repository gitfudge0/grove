use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    Hub,
    Connect,
    Share,
    Manual,
}
impl Service {
    pub(super) fn discoverable(&self) -> bool {
        self.direct
            && self.host.listener.is_some()
            && self.beacon.as_ref().is_some_and(nearby::Beacon::live)
    }
    pub(super) fn advertise(&mut self, cx: &mut Context<Self>) -> Result<()> {
        ensure!(
            self.direct && self.host.listener.is_some(),
            "Enable private network sharing first"
        );
        if !self.discoverable() {
            self.beacon = Some(nearby::Beacon::start(self.host.identity.public.clone())?);
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(301))
                    .await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }
        cx.notify();
        Ok(())
    }
    pub(super) fn allow(
        &mut self,
        number: String,
        access: Option<Access>,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        ensure!(self.discoverable(), "Nearby sharing has expired");
        ensure!(
            self.request.as_ref().is_some_and(|r| r.number == number),
            "Compare the new number"
        );
        let request = self.request.take().unwrap();
        cx.notify();
        ensure!(
            request.created.elapsed().as_secs() < 90,
            "Request expired. Connect again."
        );
        if let Some(access) = access {
            let workspace = cx
                .global::<crate::settings::SettingsState>()
                .store
                .workspaces
                .active;
            let mut book = self.host.book.clone();
            book.grants
                .insert(request.peer.clone(), Grant { workspace, access });
            book.names.insert(request.peer.clone(), request.name);
            book.save()?;
            self.host.invalidate(&request.peer);
            self.host.book = book;
            self.beacon = None;
        }
        let _ = request.reply.send(access.is_some());
        Ok(())
    }
}
impl Machines {
    pub(super) fn scan(&mut self, cx: &mut Context<Self>) {
        self.found.clear();
        self.number = None;
        self.epoch += 1;
        let epoch = self.epoch;
        self.status = "Looking for nearby computers…".into();
        let local = self.service.read(cx).host.identity.public.clone();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move { nearby::scan(&local) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if epoch != this.epoch {
                    return;
                }
                this.found = found.unwrap_or_default();
                this.status = if this.found.is_empty() {
                    "No computers found. Check Wi-Fi or use an invitation.".into()
                } else {
                    String::new()
                };
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn nearby(
        &mut self,
        key: String,
        route: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.epoch += 1;
        let epoch = self.epoch;
        let identity = self.service.read(cx).host.identity.clone();
        let (address, pin) = (route.clone(), key.clone());
        self.status = "Connecting…".into();
        cx.spawn_in(w, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    let mut link = Link::connect(&address, &identity, &pin)?;
                    link.put(&format!(
                        "nearby/{}",
                        computer_name().chars().take(14).collect::<String>()
                    ))?;
                    let number = link.compare(true)?;
                    Ok::<_, anyhow::Error>((link, number))
                })
                .await;
            let Ok((mut link, number)) = result else {
                let _ = this.update(cx, |this, cx| {
                    if this.epoch == epoch {
                        this.status = "Could not verify the computer. Search again.".into();
                        cx.notify()
                    }
                });
                return;
            };
            if !this
                .update(cx, |this, cx| {
                    if this.epoch != epoch {
                        return false;
                    }
                    this.number = Some(number);
                    this.status.clear();
                    cx.notify();
                    true
                })
                .unwrap_or(false)
            {
                return;
            }
            let accepted = cx
                .background_executor()
                .spawn(async move { link.wait_for_approval().unwrap_or(false) })
                .await;
            let _ = this.update_in(cx, |this, w, cx| {
                if this.epoch != epoch {
                    return;
                }
                this.number = None;
                if accepted {
                    this.page = Page::Hub;
                    this.connect(key, vec![route], String::new(), w, cx)
                } else {
                    this.status = "Request declined or expired. Try again.".into()
                }
                cx.notify()
            });
        })
        .detach();
    }
}
