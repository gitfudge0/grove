use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Page {
    Hub,
    Connect,
    Share,
    Manual,
}
impl Service {
    pub(super) fn valid_request(&self, request: &nearby::Request) -> bool {
        !request
            .canceled
            .as_ref()
            .is_some_and(|c| c.load(std::sync::atomic::Ordering::Acquire))
            && request.created.elapsed().as_secs() < 90
            && match &request.generation {
                Some(id) => self.code.as_ref().is_some_and(|code| code.matches(id)),
                None => self.discoverable(),
            }
    }
    pub(super) fn pending_request(&self) -> Option<&nearby::Request> {
        self.request.as_ref().filter(|r| self.valid_request(r))
    }
    pub(super) fn show_code(&mut self, cx: &mut Context<Self>) -> Result<()> {
        ensure!(
            self.pending_request().is_none(),
            "Respond to the current request first."
        );
        ensure!(
            !self.discoverable(),
            "Stop nearby sharing before showing a code."
        );
        ensure!(
            self.direct || self.host.listener.is_none(),
            "Stop SSH sharing first."
        );
        let listener = if self.host.listener.is_none() {
            Some(Listener::start(
                self.host.identity.clone(),
                true,
                self.tx.clone(),
            )?)
        } else {
            None
        };
        let code = pair_code::Window::open(&self.host.identity, self.tx.clone())?;
        if let Some(listener) = listener {
            self.host.listener = Some(listener);
        }
        self.direct = true;
        self.request = None;
        self.code = Some(code);
        cx.notify();
        Ok(())
    }

    pub(super) fn discoverable(&self) -> bool {
        if local::enabled() {
            return self.server.nearby;
        }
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
        ensure!(
            self.pending_request().is_some(),
            "Request expired. Connect again."
        );
        ensure!(
            self.request.as_ref().is_some_and(|r| r.number == number),
            "Compare the new number"
        );
        let request = self
            .request
            .take()
            .context("Request expired. Connect again.")?;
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
        if request.generation.is_some() {
            self.code = None;
        }
        let _ = request.reply.send(access.is_some());
        Ok(())
    }
}
impl Machines {
    pub(super) fn find_code(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        ensure!(
            self.page == Page::Connect && !self.finding,
            "Already looking for a computer."
        );
        let digits = pair_code::parse(&self.code_input.read(cx).value())?;
        self.epoch += 1;
        let epoch = self.epoch;
        self.finding = true;
        self.code_error = None;
        self.status.clear();
        self.focus.focus(w, cx);
        let host = &self.service.read(cx).host;
        let id = host.identity.clone();
        let saved = host.book.hosts.values().flatten().cloned().collect();
        cx.spawn_in(w, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { pair_code::find(&id, &digits, saved) })
                .await;
            let mut pending = match result {
                Ok(pending) => pending,
                Err(error) => {
                    let _ = this.update_in(cx, |this, w, cx| {
                        if this.epoch == epoch {
                            this.finding = false;
                            this.code_error = Some(error.to_string());
                            this.code_input.update(cx, |input, cx| {
                                input.focus(w, cx);
                                input.set_selected_range(0..input.value().len(), cx);
                            });
                            cx.notify();
                        }
                    });
                    return;
                }
            };
            if !this
                .update_in(cx, |this, w, cx| {
                    if this.epoch != epoch {
                        return false;
                    }
                    this.code_input.update(cx, |i, cx| i.set_value("", w, cx));
                    this.cancel_pairing = Some(pending.cancel);
                    this.status = "Waiting for approval on the other computer…".into();
                    cx.notify();
                    true
                })
                .unwrap_or(false)
            {
                return;
            }
            let accepted = cx
                .background_executor()
                .spawn(async move {
                    pending
                        .link
                        .put(&computer_name())
                        .and_then(|()| pending.link.wait_for_approval())
                })
                .await;
            let _ = this.update_in(cx, |this, w, cx| {
                if this.epoch != epoch {
                    return;
                }
                this.finding = false;
                this.cancel_pairing = None;
                this.status.clear();
                if matches!(accepted, Ok(true)) {
                    this.page = Page::Hub;
                    this.connect(pending.key, pending.routes, String::new(), w, cx);
                } else {
                    this.code_error = Some(if accepted.is_err() {
                        "Approval could not be confirmed. Check the connection and request a new code."
                    } else {
                        "Request declined or expired. Ask for a new code."
                    }.into());
                    this.code_input.read(cx).focus_handle(cx).focus(w, cx);
                }
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }
    pub(super) fn nearby(
        &mut self,
        key: String,
        routes: Vec<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.epoch += 1;
        let epoch = self.epoch;
        let identity = self.service.read(cx).host.identity.clone();
        self.discovery = None;
        let pin = key.clone();
        self.status = "Connecting…".into();
        cx.spawn_in(w, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    // Only retry before submitting a request. A failed comparison
                    // or declined request must never cause another prompt.
                    let (mut link, route) = routes
                        .into_iter()
                        .find_map(|address| {
                            Link::connect(&address, &identity, &pin)
                                .ok()
                                .map(|link| (link, address))
                        })
                        .context("No reachable address for this computer")?;
                    link.put(&format!(
                        "nearby/{}",
                        computer_name().chars().take(14).collect::<String>()
                    ))?;
                    let number = link.compare(true)?;
                    Ok::<_, anyhow::Error>((link, number, route))
                })
                .await;
            let Ok((mut link, number, route)) = result else {
                let _ = this.update(cx, |this, cx| {
                    if this.epoch == epoch {
                        this.status = "Could not verify the computer. Search again.".into();
                        cx.notify();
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
                .spawn(async move { link.wait_for_approval() })
                .await;
            let _ = this.update_in(cx, |this, w, cx| {
                if this.epoch != epoch {
                    return;
                }
                this.number = None;
                if matches!(accepted, Ok(true)) {
                    this.page = Page::Hub;
                    this.connect(key, vec![route], String::new(), w, cx);
                } else {
                    this.status = if accepted.is_err() {
                        "Approval could not be confirmed. Check the connection and search again."
                    } else {
                        "Request declined or expired. Try again."
                    }
                    .into();
                }
                cx.notify();
            });
        })
        .detach();
    }
}
