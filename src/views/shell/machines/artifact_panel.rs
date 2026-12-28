//! Session-scoped remote artifact inventory and local open requests.
use super::*;
use crate::remote::artifacts::{Reply, Request as Read, Row, MAX_BYTES};
use crate::views::{
    components::transcript_action,
    inline_html::RemoteHandoff,
    session_pane::{
        self as pane,
        artifacts::{self as outputs, OutputState, Revision},
    },
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine as _};
use sha2::{Digest, Sha256};

// A command can outlive selection of its session. Keep the window identity
// alongside the pending command, independent of the current artifact list.
pub(super) struct PendingHandoff {
    viewer: RemoteHandoff,
    session: std::rc::Weak<()>,
    page: Option<pane::Page>,
}

#[derive(Default)]
pub(super) struct Panel {
    lifetime: std::rc::Rc<()>,
    // A pane-initiated transfer can outlive the network reply while a linked
    // file is validated locally. Closing the pane revokes just that handoff.
    pane_open: Option<std::rc::Rc<()>>,
    drafts: HashMap<
        String,
        std::rc::Rc<std::cell::RefCell<Option<grove_core::rich_plan::ArtifactDraft>>>,
    >,
    revision: Option<u64>,
    rows: Vec<Row>,
    transcript: std::rc::Rc<HashMap<String, Vec<Row>>>,
    fresh: bool,
    pending: Option<(String, Read)>,
    queued_open: Option<String>,
    destination: Destination,
    download: Option<Download>,
    error: Option<String>,
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Destination {
    #[default]
    Viewer,
    Browser,
    Pane,
}

fn browser_export(mut bytes: Vec<u8>, access: Access, extension: Option<&str>) -> Result<Vec<u8>> {
    // Only an explicit browser action can move publication bytes out of the
    // offline viewer. Never use the host's extension, path, or workflow controls.
    ensure!(
        access == Access::Development && extension.is_none(),
        "File access denied"
    );
    ensure!(
        !bytes.is_empty() && bytes.len() <= grove_core::visuals::BUNDLE_LIMIT,
        "Invalid publication size"
    );
    std::str::from_utf8(&bytes).context("Invalid publication encoding")?;
    bytes.extend_from_slice(crate::views::inline_html::ACTIVATE_VIEW.as_bytes());
    Ok(bytes)
}

#[derive(Default)]
struct Download {
    bytes: Vec<u8>,
    identity: Option<(usize, [u8; 32])>,
    hash: Sha256,
}

impl Panel {
    fn close_pane(&mut self) {
        if self.pane_open.take().is_some() {
            if matches!(self.pending, Some((_, Read::Read { .. }))) {
                self.pending = None;
            }
            self.queued_open = None;
            self.download = None;
        }
    }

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
    pub(super) fn interrupt_artifact_handoff(&mut self, cx: &mut Context<Self>) {
        if let Some(pending) = self.pending_artifact.take() {
            pending.viewer.fail(
                "Connection changed. Check the session before retrying.".into(),
                false,
                cx,
            );
        }
    }

    /// Return false if a late regeneration reply must not change the selection.
    pub(super) fn finish_artifact_handoff(
        &mut self,
        response: &Response,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(pending) = self.pending_artifact.take() else {
            return false;
        };
        match response {
            Response::Done(message) if message.starts_with("Previous action") => {
                pending.viewer.fail(
                    message.clone(),
                    message.starts_with("Previous action · Rejected"),
                    cx,
                );
                return false;
            }
            Response::Done(_) => {}
            Response::Started(generation, ..) if *generation == self.target.generation => {}
            Response::Error(error) => {
                pending.viewer.fail(error.clone(), true, cx);
                return false;
            }
            _ => return false,
        }
        let current = pending.session.upgrade().is_some()
            && self.pending_workspace == self.target.local_workspace;
        let Some(active) = pending.viewer.finish(cx) else {
            return false;
        };
        if !current {
            return false;
        }
        if self.narrow_conversation()
            && self.checkout_visible()
            && pending.page == Some(self.pane_page())
        {
            self.pane_action(&pane::Action::Back, window, cx);
        }
        if active {
            window.activate_window();
        }
        true
    }

    // Fleet monitors survive navigation, but an in-flight open belongs to the
    // visible session. Drop its request identity when the sidebar moves away.
    pub(crate) fn watch_artifact_navigation(
        &mut self,
        sidebar: &Entity<crate::views::sidebar::Sidebar>,
        cx: &mut Context<Self>,
    ) {
        if self.artifact_navigation.is_none() && !self.side_chat_open && !self.files_open {
            self.checkout_open = true;
        }
        self.artifact_navigation = Some(cx.observe(sidebar, |this, sidebar, cx| {
            if sidebar.read(cx).connected.as_ref() != Some(&cx.entity()) {
                this.artifacts = Panel::default();
                this.checkout_open = false;
                this.checkout_width_override = false;
                this.artifact_navigation = None;
            }
        }));
        self.sync_artifacts();
    }

    fn artifacts_available(&self) -> bool {
        self.online
            && (self.checkout_visible() || self.artifact_navigation.is_some())
            && self.state.artifact_support
            && self.active_conversation().is_some()
    }

    pub(super) fn sync_artifacts(&mut self) {
        if !self.has_right_pane() {
            self.artifacts.close_pane();
        }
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
        self.artifacts.fresh = false;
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
            if !self.checkout_visible()
                || self.pane_page() != crate::views::session_pane::Page::Artifacts
            {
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
            self.start_download(id, Destination::Viewer, cx);
        }
    }

    pub(crate) fn can_export_publication(&self) -> bool {
        self.access == Access::Development && self.artifacts_available()
    }

    pub(crate) fn open_transcript_browser(
        &mut self,
        view: gpui::EntityId,
        id: String,
        cx: &mut Context<Self>,
    ) {
        if self.can_export_publication()
            && self
                .conversation_view()
                .is_some_and(|v| v.entity_id() == view)
        {
            self.start_download(id, Destination::Browser, cx);
        }
    }

    fn start_download(&mut self, id: String, destination: Destination, cx: &mut Context<Self>) {
        let from_pane = destination == Destination::Pane;
        if self.artifacts.opening_id() == Some(&id) {
            if !from_pane {
                self.artifacts.pane_open = None;
            }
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
        self.artifacts.destination = destination;
        self.artifacts.pane_open = from_pane.then(Default::default);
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
                    panel.fresh = true;
                    if let Some(id) = panel.queued_open.take() {
                        ensure!(
                            panel.rows.iter().any(|r| r.id == id),
                            "Artifact unavailable"
                        );
                        let destination = panel.destination;
                        self.start_download(id, destination, cx);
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
                    if panel.destination == Destination::Browser {
                        let bytes = browser_export(bytes, self.access, row.extension.as_deref())?;
                        crate::views::artifact_open::open_remote(
                            row.title.clone(),
                            Some("html".into()),
                            bytes,
                            std::rc::Rc::downgrade(&panel.lifetime),
                            toast,
                            cx,
                        );
                        return Ok(());
                    }
                    if let Some(mut plan) = plan {
                        ensure!(row.extension.is_none(), "Unexpected plan file");
                        if self.access < Access::Agents || !self.state.parity {
                            plan.token = None;
                            plan.annotation_token = None;
                        }
                        let lifetime = std::rc::Rc::downgrade(&panel.lifetime);
                        let machines = cx.weak_entity();
                        let target = self.target.clone();
                        let annotation_token = plan.annotation_token.clone();
                        let token = plan.token.clone();
                        let root = plan.annotation_token.as_deref().and_then(|token| {
                            let scope = token
                                .split_once('.')
                                .map_or(self.state.draft_identity.as_str(), |(scope, _)| scope);
                            if scope.is_empty() {
                                return None;
                            }
                            let owner = if self.key == local::KEY {
                                scope.into()
                            } else {
                                format!("{}:{scope}", self.key)
                            };
                            grove_core::visuals::comment_directory(&owner)
                        });
                        if let Some(path) = &root {
                            self.comment_roots
                                .insert((target.generation.clone(), target.session), path.clone());
                        }
                        let controls = crate::views::inline_html::RemotePlan {
                            metadata: *plan,
                            annotation_draft: root,
                            draft: panel.drafts.entry(id).or_default().clone(),
                            dispatch: std::rc::Rc::new(move |command, handoff, cx| {
                                let token = match &command {
                                    crate::remote::artifacts::plan::Command::Annotation(_) => {
                                        &annotation_token
                                    }
                                    _ => &token,
                                }
                                .clone()
                                .ok_or("Read-only artifact")?;
                                machines
                                    .update(cx, |host, cx| {
                                        if lifetime.upgrade().is_none()
                                            || !host.matches_session(&target)
                                        {
                                            return Err(
                                                "Session changed. Reopen the artifact.".into()
                                            );
                                        }
                                        host.send(Op::Plan(token, command))
                                            .map_err(|e| e.to_string())?;
                                        host.pending_artifact =
                                            handoff.map(|viewer| PendingHandoff {
                                                viewer,
                                                session: lifetime.clone(),
                                                page: host
                                                    .checkout_visible()
                                                    .then(|| host.pane_page()),
                                            });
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
                        std::rc::Rc::downgrade(panel.pane_open.as_ref().unwrap_or(&panel.lifetime)),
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

    /// View-only connections can open published documents too. Approval
    /// commands still require the stronger session check in apply_artifact_reply.
    fn output_action(
        &self,
    ) -> impl Fn(&mut Self, &str, &mut Window, &mut Context<Self>) + Clone + use<> {
        let lifetime = std::rc::Rc::downgrade(&self.artifacts.lifetime);
        let session = self.target.session;
        move |this, id, _, cx| {
            if lifetime.upgrade().is_some()
                && this.target.session == session
                && this.checkout_visible()
                && this.artifacts_available()
            {
                this.start_download(id.to_owned(), Destination::Pane, cx);
            }
        }
    }

    pub(super) fn render_session_artifacts(
        &mut self,
        output: &OutputState,
        visible: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        if self.artifacts.fresh {
            output.observe(self.artifacts.rows.iter().map(|row| row.id.as_str()));
            self.artifacts.fresh = false;
        }
        if !visible {
            return None;
        }
        if !self.online {
            return Some(
                outputs::empty(
                    "gallery",
                    "Disconnected",
                    "Reconnect to view session artifacts.",
                )
                .into_any_element(),
            );
        }
        if !self.state.artifact_support {
            return Some(
                outputs::empty(
                    "gallery",
                    "Artifacts unavailable",
                    "This host does not support session artifacts.",
                )
                .into_any_element(),
            );
        }
        let panel = &self.artifacts;
        let section = render::checkout_body().py(rpx(SPACE_3XL));
        if let Some(error) = &panel.error {
            let lifetime = std::rc::Rc::downgrade(&panel.lifetime);
            return Some(
                section
                    .child(render::note(error.clone()))
                    .child(
                        form_action("remote-artifact-retry", "Retry", false, w, cx)
                            .icon(gpui_component::Icon::default().path("icons/refresh.svg"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if lifetime.upgrade().is_some()
                                    && this.artifacts_available()
                                    && this.artifacts.pending.is_none()
                                {
                                    this.refresh_artifacts();
                                    cx.notify();
                                }
                            })),
                    )
                    .into_any_element(),
            );
        }
        if matches!(panel.pending, Some((_, Read::List { .. })))
            || self.active_conversation().is_none()
        {
            return Some(
                section
                    .child(feedback::working(
                        "remote-artifact-list",
                        "Loading artifacts…",
                        cx,
                    ))
                    .into_any_element(),
            );
        }
        let rows = panel
            .rows
            .iter()
            .map(|row| Revision {
                id: &row.id,
                group: &row.group,
                title: &row.title,
                kind: if row.is_plan { "Plan" } else { &row.kind },
                updated_at: row.updated_at,
                file: row
                    .extension
                    .as_deref()
                    .and_then(grove_core::artifacts::Artifact::download_opening),
                stale: false,
            })
            .collect::<Vec<_>>();
        let outputs = output.render(&rows, w, cx, self.output_action());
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
            return Some(
                div()
                    .flex()
                    .flex_col()
                    .w_full()
                    .min_w_0()
                    .child(section.child(feedback::working("remote-artifact-open", progress, cx)))
                    .child(outputs)
                    .into_any_element(),
            );
        }
        Some(outputs)
    }

    /// An actionable plan can also be reached from Session. All prior versions
    /// remain in Artifacts. The host decides which actions the opened plan grants.
    pub(super) fn render_session_plan(
        &self,
        w: &Window,
        cx: &Context<Self>,
    ) -> Option<gpui::AnyElement> {
        if !self.artifacts_available()
            || matches!(self.artifacts.pending, Some((_, Read::List { .. })))
        {
            return None;
        }
        let pending = &self.state.conversation.as_ref()?.pending_plan_anchors;
        if self.access < Access::Agents || pending.is_empty() {
            return None;
        }
        let mut plans = self
            .artifacts
            .rows
            .chunk_by(|a, b| a.group == b.group)
            .map(|versions| &versions[0])
            .filter(|row| row.is_plan && row.anchor.as_ref().is_some_and(|a| pending.contains(a)))
            .peekable();
        plans.peek()?;
        let mut section = render::checkout_body();
        for plan in plans {
            let open = self.output_action();
            let id = plan.id.clone();
            section = section.child(
                transcript_action(
                    format!("remote-plan-{id}"),
                    format!("Open plan {}", plan.title),
                    false,
                    w,
                    cx,
                )
                .icon_only()
                .justify_start()
                .w_full()
                .min_w_0()
                .gap(rpx(SPACE_LG))
                .child(crate::icons::icon("list", ICON_MD, c::FG_DIM()).flex_shrink_0())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(c::FG())
                        .child(plan.title.clone()),
                )
                .on_click(cx.listener(move |this, _, window, cx| open(this, &id, window, cx))),
            );
        }
        Some(section.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_the_pane_retires_its_own_opens_without_disabling_transcript_requests() {
        let mut panel = Panel {
            pane_open: Some(std::rc::Rc::default()),
            pending: Some(("list".into(), Read::List { offset: 128 })),
            queued_open: Some("v1".into()),
            ..Default::default()
        };
        panel.close_pane();
        assert!(panel.pending.is_some());
        assert_eq!(panel.opening_id(), None);
        panel.pending = Some((
            "read".into(),
            Read::Read {
                id: "v2".into(),
                offset: 0,
            },
        ));
        panel.download = Some(Download::default());
        panel.close_pane();
        assert_eq!(panel.opening_id(), Some("v2"));
        assert!(panel.download.is_some());
        panel.pane_open = Some(std::rc::Rc::default());
        let handoff = std::rc::Rc::downgrade(panel.pane_open.as_ref().unwrap());
        panel.close_pane();
        assert_eq!(panel.opening_id(), None);
        assert!(panel.download.is_none());
        assert!(handoff.upgrade().is_none());
    }

    #[test]
    fn only_the_requested_revision_loads_across_pages_and_chunks() {
        let mut panel = Panel {
            pending: Some(("list".into(), Read::List { offset: 128 })),
            ..Panel::default()
        };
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
    fn browser_handoff_exports_only_full_access_publication_bytes() {
        let source = b"<html>Revision 2</html>";
        let result = browser_export(source.to_vec(), Access::Development, None).unwrap();
        assert!(result.starts_with(source));
        assert!(result.ends_with(crate::views::inline_html::ACTIVATE_VIEW.as_bytes()));
        assert!(browser_export(source.to_vec(), Access::Agents, None).is_err());
        assert!(browser_export(source.to_vec(), Access::Development, Some("html")).is_err());
        assert!(browser_export(vec![255], Access::Development, None).is_err());
        assert!(browser_export(vec![], Access::Development, None).is_err());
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
