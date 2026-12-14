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
    revision: Option<u64>,
    rows: Vec<Row>,
    expanded: HashSet<String>,
    pending: Option<(String, Read)>,
    download: Option<Download>,
    error: Option<String>,
}

#[derive(Default)]
struct Download {
    bytes: Vec<u8>,
    identity: Option<(usize, [u8; 32])>,
    hash: Sha256,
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
    }

    fn artifacts_available(&self) -> bool {
        self.online
            && self.checkout_open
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
            && self
                .worker
                .as_ref()
                .is_some_and(|tx| tx.try_send((self.connection, request)).is_ok())
        {
            self.artifacts.pending = Some((id, read));
            self.artifacts.error = None;
        } else {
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
            self.artifacts.download = None;
            self.artifacts.error = Some(error.to_string());
        } else {
            self.sync_artifacts();
        }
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
                    panel
                        .expanded
                        .retain(|key| panel.rows.iter().any(|r| r.group == *key));
                }
            }
            (
                Read::Read { id, offset },
                Response::Artifacts(Reply::Chunk {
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
            return section.child(render::note(progress));
        }
        if panel.pending.is_some() {
            return section.child(render::note("Loading artifacts…"));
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
            if this.artifacts.pending.is_none() && this.artifacts.rows.iter().any(|r| r.id == id) {
                this.artifacts.download = Some(Download::default());
                this.request_artifact(Read::Read {
                    id: id.clone(),
                    offset: 0,
                });
                cx.notify();
            }
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
