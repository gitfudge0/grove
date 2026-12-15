//! Session-scoped remote artifact inventory and local open requests.
use super::*;
use crate::remote::artifacts::{Reply, Request as Read, Row, MAX_BYTES};
use crate::views::components::transcript_action;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine as _};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct Panel {
    lifetime: std::rc::Rc<()>,
    drafts: HashMap<
        String,
        std::rc::Rc<std::cell::RefCell<Option<grove_core::rich_plan::ArtifactDraft>>>,
    >,
    revision: Option<u64>,
    rows: Vec<Row>,
    transcript: std::rc::Rc<HashMap<String, Vec<Row>>>,
    expanded: HashSet<String>,
    pending: Option<(String, Read)>,
    queued_open: Option<String>,
    download: Option<Download>,
    error: Option<String>,
}

#[derive(Default)]
struct Download {
    bytes: Vec<u8>,
    identity: Option<(usize, [u8; 32])>,
    hash: Sha256,
}

impl Panel {
    fn opening_id(&self) -> Option<&str> {
        match &self.pending {
            Some((_, Read::Read { id, .. })) => Some(id),
            Some((_, Read::List { .. })) => self.queued_open.as_deref(),
            None => None,
        }
    }
}

impl Download {
    fn append(&mut self, total: usize, digest: [u8; 32], data: &str) -> Result<bool> {
        ensure!(total <= MAX_BYTES, "Artifact too large");
        ensure!(
            *self.identity.get_or_insert((total, digest)) == (total, digest),
            "Artifact changed"
        );
        let chunk = B64.decode(data).context("Invalid artifact data")?;
        ensure!(
            self.bytes.len() + chunk.len() <= total && (total == 0 || !chunk.is_empty()),
            "Invalid artifact size"
        );
        self.hash.update(&chunk);
        self.bytes.extend(chunk);
        if self.bytes.len() != total {
            return Ok(false);
        }
        ensure!(
            self.hash.finalize_reset()[..] == digest,
            "Artifact integrity check failed"
        );
        Ok(true)
    }
}

impl Machines {
    // Fleet monitors survive navigation, but an in-flight open belongs to the
    // visible session. Drop its request identity when the sidebar moves away.
    pub(crate) fn watch_artifact_navigation(
        &mut self,
        sidebar: &Entity<crate::views::sidebar::Sidebar>,
        cx: &mut Context<Self>,
    ) {
        self.artifact_navigation = Some(cx.observe(sidebar, |this, sidebar, cx| {
            if sidebar.read(cx).connected.as_ref() != Some(&cx.entity()) {
                this.artifacts = Panel::default();
                this.checkout_open = false;
                this.artifact_navigation = None;
            }
        }));
        self.sync_artifacts();
    }

    fn artifacts_available(&self) -> bool {
        self.online
            && (self.checkout_open || self.artifact_navigation.is_some())
            && self.state.artifact_support
            && self.active_conversation().is_some()
    }

    pub(super) fn sync_artifacts(&mut self) {
        if !self.artifacts_available() {
            self.artifacts = Panel::default();
        } else if self.artifacts.revision != Some(self.state.artifact_revision)
            && self.artifacts.pending.is_none()
        {
            self.refresh_artifacts();
        }
    }

    fn refresh_artifacts(&mut self) {
        self.artifacts.rows.clear();
        self.artifacts.revision = Some(self.state.artifact_revision);
        self.request_artifact(Read::List { offset: 0 });
    }

    fn request_artifact(&mut self, read: Read) {
        let id = random();
        let request = Request {
            target: self.target.clone(),
            id: id.clone(),
            op: Op::Artifacts(read.clone()),
        };
        if self.artifacts_available()
            && self.worker.as_ref().is_some_and(|tx| {
                tx.try_send((self.connection, client::Job::Command(request)))
                    .is_ok()
            })
        {
            self.artifacts.pending = Some((id, read));
            self.artifacts.error = None;
        } else {
            self.artifacts.queued_open = None;
            self.artifacts.download = None;
            self.artifacts.error = Some("Connection busy. Try again.".into());
        }
    }

    pub(super) fn artifact_reply(
        &mut self,
        id: String,
        response: Response,
        cx: &mut Context<Self>,
    ) {
        if !self.artifacts_available()
            || self
                .artifacts
                .pending
                .as_ref()
                .is_none_or(|(key, _)| key != &id)
        {
            return;
        }
        let Some((_, read)) = self.artifacts.pending.take() else {
            return;
        };
        if let Err(error) = self.apply_artifact_reply(read, response, cx) {
            self.artifacts.queued_open = None;
            self.artifacts.download = None;
            self.artifacts.error = Some(error.to_string());
            if !self.checkout_open {
                self.service
                    .read(cx)
                    .toast
                    .clone()
                    .update(cx, |toast, cx| toast.set_error(error.to_string(), cx));
            }
        } else {
            self.sync_artifacts();
        }
        if let Some(view) = self.conversation_view() {
            view.update(cx, |_, cx| cx.notify());
        }
    }

    pub(crate) fn transcript_artifacts(
        &self,
        view: gpui::EntityId,
    ) -> (std::rc::Rc<HashMap<String, Vec<Row>>>, Option<String>) {
        if self.artifacts_available()
            && self
                .conversation_view()
                .is_some_and(|v| v.entity_id() == view)
        {
            (
                self.artifacts.transcript.clone(),
                self.artifacts.opening_id().map(str::to_owned),
            )
        } else {
            Default::default()
        }
    }

    pub(crate) fn open_transcript_artifact(
        &mut self,
        view: gpui::EntityId,
        id: String,
        cx: &mut Context<Self>,
    ) {
        if self.artifacts_available()
            && self
                .conversation_view()
                .is_some_and(|v| v.entity_id() == view)
        {
            self.start_download(id, cx);
        }
    }

    fn start_download(&mut self, id: String, cx: &mut Context<Self>) {
        if self.artifacts.opening_id() == Some(&id) {
            return;
        }
        if matches!(self.artifacts.pending, Some((_, Read::List { .. }))) {
            // The transcript still shows the last complete inventory during pagination.
            self.artifacts.queued_open = Some(id);
        } else if self.artifacts.rows.iter().any(|r| r.id == id) {
            // The host supports one download. Retire the old request so late
            // chunks cannot open a previous selection or update the new one.
            self.artifacts.pending = None;
            self.artifacts.download = Some(Download::default());
            self.request_artifact(Read::Read { id, offset: 0 });
        } else {
            return;
        }
        if let Some(view) = self.conversation_view() {
            gpui::App::notify(cx, view.entity_id());
        }
        cx.notify();
    }

    fn apply_artifact_reply(
        &mut self,
        read: Read,
        response: Response,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let panel = &mut self.artifacts;
        match (read, response) {
            (Read::List { offset }, Response::Artifacts(Reply::List { rows, next })) => {
                ensure!(
                    offset == panel.rows.len() && offset + rows.len() <= 16384,
                    "Invalid artifact list size"
                );
                ensure!(
                    self.access == Access::Development
                        || rows.iter().all(|r| r.extension.is_none()),
                    "File access denied"
                );
                panel.rows.extend(rows);
                if let Some(n) = next {
                    ensure!(n > offset && n == panel.rows.len(), "Invalid artifact page");
                    self.request_artifact(Read::List { offset: n });
                } else {
                    let mut transcript = HashMap::<_, Vec<_>>::new();
                    for row in &panel.rows {
                        if let Some(anchor) = &row.anchor {
                            transcript
                                .entry(anchor.clone())
                                .or_default()
                                .push(row.clone());
                        }
                    }
                    panel.transcript = std::rc::Rc::new(transcript);
                    panel
                        .expanded
                        .retain(|key| panel.rows.iter().any(|r| r.group == *key));
                    if let Some(id) = panel.queued_open.take() {
                        ensure!(
                            panel.rows.iter().any(|r| r.id == id),
                            "Artifact unavailable"
                        );
                        self.start_download(id, cx);
                    }
                }
            }
            (
                Read::Read { id, offset },
                Response::Artifacts(Reply::Chunk {
                    plan,
                    id: actual,
                    offset: start,
                    total,
                    sha256,
                    data,
                }),
            ) => {
                let download = panel.download.as_mut().context("Download canceled")?;
                ensure!(
                    id == actual && start == offset && start == download.bytes.len(),
                    "Unexpected artifact data"
                );
                if download.append(total, sha256, &data)? {
                    let row = panel
                        .rows
                        .iter()
                        .find(|r| r.id == id)
                        .context("Artifact unavailable")?;
                    let bytes = panel.download.take().context("Download canceled")?.bytes;
                    let toast = self.service.read(cx).toast.clone();
                    if let Some(mut plan) = plan {
                        ensure!(row.extension.is_none(), "Unexpected plan file");
                        if self.access < Access::Agents || !self.state.parity {
                            plan.token = None;
                        }
                        let lifetime = std::rc::Rc::downgrade(&panel.lifetime);
                        let machines = cx.weak_entity();
                        let target = self.target.clone();
                        let token = plan.token.clone();
                        let controls = crate::views::inline_html::RemotePlan {
                            metadata: plan,
                            draft: panel.drafts.entry(id).or_default().clone(),
                            dispatch: std::rc::Rc::new(move |command, cx| {
                                let token = token.clone().ok_or("Read-only plan")?;
                                machines
                                    .update(cx, |host, cx| {
                                        if lifetime.upgrade().is_none()
                                            || !host.matches_session(&target)
                                        {
                                            return Err("Session changed. Reopen the plan.".into());
                                        }
                                        host.send(Op::Plan(token, command))
                                            .map_err(|e| e.to_string())?;
                                        cx.notify();
                                        Ok(())
                                    })
                                    .map_err(|_| "Connection closed".to_string())?
                            }),
                        };
                        crate::views::inline_html::open_remote_publication(
                            row.title.clone(),
                            bytes,
                            Some(controls),
                            cx,
                        )
                        .map_err(anyhow::Error::msg)?;
                        return Ok(());
                    }
                    crate::views::artifact_open::open_remote(
                        row.title.clone(),
                        row.extension.clone(),
                        bytes,
                        std::rc::Rc::downgrade(&panel.lifetime),
                        toast,
                        cx,
                    );
                } else {
                    let offset = download.bytes.len();
                    self.request_artifact(Read::Read { id, offset });
                }
            }
            (_, Response::Error(message)) => anyhow::bail!(message),
            _ => anyhow::bail!("Could not retrieve remote artifact"),
        }
        Ok(())
    }

    pub(super) fn render_artifacts(&self, w: &Window, cx: &Context<Self>) -> gpui::Div {
        let panel = &self.artifacts;
        let mut section = render::panel().child(
            div()
                .flex()
                .items_center()
                .gap(rpx(SPACE_SM))
                .child(icon("gallery", ICON_MD, c::FG_DIM()))
                .child(render::heading("Artifacts")),
        );
        if !self.online {
            return section.child(render::note("Disconnected"));
        }
        if let Some(error) = &panel.error {
            return section.child(render::note(error.clone())).child(
                form_action("remote-artifact-retry", "Retry", false, w, cx)
                    .icon(gpui_component::Icon::default().path("icons/refresh.svg"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.refresh_artifacts();
                        cx.notify()
                    })),
            );
        }
        if let Some(download) = &panel.download {
            let progress = download.identity.map_or_else(
                || "Opening artifact…".into(),
                |(total, _)| {
                    format!(
                        "Downloading… {}%",
                        download.bytes.len() * 100 / total.max(1)
                    )
                },
            );
            return section.child(feedback::working("remote-artifact-open", progress, cx));
        }
        if panel.pending.is_some() {
            return section.child(feedback::working(
                "remote-artifact-list",
                "Loading artifacts…",
                cx,
            ));
        }
        if panel.rows.is_empty() {
            return section.child(render::note("No artifacts yet"));
        }
        for versions in panel.rows.chunk_by(|a, b| a.group == b.group) {
            let latest = &versions[0];
            let count = versions.len();
            let expanded = panel.expanded.contains(&latest.group);
            let mut row = div()
                .flex()
                .items_center()
                .min_w_0()
                .child(self.artifact_button(latest, None, w, cx));
            if count > 1 {
                let group = latest.group.clone();
                let verb = if expanded { "Collapse" } else { "Expand" };
                row = row.child(
                    transcript_action(
                        format!("remote-versions-{group}"),
                        format!("{verb} {count} versions of {}", latest.title),
                        false,
                        w,
                        cx,
                    )
                    .icon_only()
                    .flex_shrink_0()
                    .gap(rpx(SPACE_SM))
                    .child(format!("v{count}"))
                    .child(icon(
                        if expanded { "chev-down" } else { "chev-right" },
                        ICON_SM,
                        c::FG_DIM(),
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.artifacts.expanded.remove(&group) {
                            this.artifacts.expanded.insert(group.clone());
                        }
                        cx.notify()
                    })),
                );
            }
            section = section.child(row);
            if expanded && count > 1 {
                for (index, item) in versions.iter().enumerate() {
                    let label = format!(
                        "v{}{}",
                        count - index,
                        if index == 0 { " · Latest" } else { "" }
                    );
                    section =
                        section.child(div().flex().pl(rpx(SPACE_2XL)).child(self.artifact_button(
                            item,
                            Some(label),
                            w,
                            cx,
                        )));
                }
            }
        }
        section
    }

    fn artifact_button(
        &self,
        row: &Row,
        version: Option<String>,
        w: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        use grove_core::artifacts::{Artifact, FileOpening};
        let mut detail = version.clone().unwrap_or_else(|| row.kind.clone());
        if let Some(ext) = row.extension.as_deref() {
            match Artifact::download_opening(ext) {
                Some(FileOpening::Browser) => detail = format!("Open in browser · {detail}"),
                Some(FileOpening::External) => detail = format!("Open in app · {detail}"),
                _ => {}
            }
        }
        if row.updated_at > 0 {
            detail.push_str(" · ");
            detail.push_str(&crate::views::codex_view::relative_message_time(
                row.updated_at,
            ));
        }
        let id = row.id.clone();
        transcript_action(
            format!("remote-artifact-{}-{id}", version.is_some()),
            format!("Open {} · {detail}", row.title),
            false,
            w,
            cx,
        )
        .icon_only()
        .min_w_0()
        .flex_1()
        .justify_start()
        .gap(rpx(SPACE_MD))
        .h(rpx(CONTROL_H * 2.))
        .child(crate::views::components::description_icon(icon(
            "file",
            ICON_MD,
            c::FG_DIM(),
        )))
        .child(
            div()
                .min_w_0()
                .flex_1()
                .flex()
                .flex_col()
                .child(
                    div()
                        .truncate()
                        .text_color(c::FG())
                        .child(row.title.clone()),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(rpx(TEXT_SMALL))
                        .text_color(c::FG_DIM())
                        .child(detail),
                ),
        )
        .on_click(cx.listener(move |this, _, _, cx| {
            this.start_download(id.clone(), cx);
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_requested_revision_loads_across_pages_and_chunks() {
        let mut panel = Panel::default();
        panel.pending = Some(("list".into(), Read::List { offset: 128 }));
        assert_eq!(panel.opening_id(), None);
        panel.queued_open = Some("v1".into());
        assert_eq!(panel.opening_id(), Some("v1"));
        for offset in [0, 512] {
            panel.pending = Some((
                "read".into(),
                Read::Read {
                    id: "v2".into(),
                    offset,
                },
            ));
            assert_eq!(panel.opening_id(), Some("v2"));
        }
        panel.pending = None;
        assert_eq!(panel.opening_id(), None);
    }

    #[test]
    fn download_verifies_the_complete_revision() {
        let digest = Sha256::digest(b"firstsecond").into();
        let mut download = Download::default();
        assert!(!download.append(11, digest, &B64.encode("first")).unwrap());
        assert!(download.append(11, digest, &B64.encode("second")).unwrap());
        assert_eq!(download.bytes, b"firstsecond");
    }

    #[test]
    fn download_rejects_changed_corrupt_oversized_and_empty_chunks() {
        let digest = Sha256::digest(b"data").into();
        let mut download = Download::default();
        assert!(download.append(MAX_BYTES + 1, digest, "").is_err());
        assert!(download.append(4, digest, "").is_err());
        assert!(download.append(4, digest, &B64.encode("overflow")).is_err());
        assert!(!download.append(4, digest, &B64.encode("da")).unwrap());
        assert!(download.append(5, digest, &B64.encode("ta")).is_err());
        assert!(download.append(4, [0; 32], &B64.encode("ta")).is_err());
        assert!(download.append(4, digest, &B64.encode("te")).is_err());
    }
}
