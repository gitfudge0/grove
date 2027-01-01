//! The controller chooses an opaque row, never a host path. Every request
//! reaches this worker only after re-checking the grant and selected session.
pub(crate) mod plan;
pub(crate) mod previews;
use super::{Access, Connection, Grant, Response};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine as _};
use grove_core::{
    artifacts::{
        artifact_groups, conversation_artifact_key, remote_artifacts, Artifact, OpenDocument,
    },
    provider::{SavedSession, Snapshot},
    rich_plan::PlanRevision,
    visuals::Reference,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::hash::{DefaultHasher, Hash, Hasher};

pub const MAX_BYTES: usize = 64 * 1024 * 1024;
// Encoded responses must fit in the existing 2 MiB encrypted message limit.
const CHUNK: usize = 512 * 1024;
const PAGE: usize = 128;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Request {
    List { offset: usize },
    Read { id: String, offset: usize },
}
impl Request {
    pub(super) fn starts(&self) -> bool {
        matches!(
            self,
            Self::List { offset: 0 } | Self::Read { offset: 0, .. }
        )
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Row {
    /// Opaque anchor for the transcript. Older hosts only exposed the panel.
    #[serde(default)]
    pub anchor: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub delivery_links: Vec<String>,
    #[serde(default)]
    pub is_plan: bool,
    /// Only published documents can be addressed by screenshot requests.
    #[serde(default)]
    pub screenshot: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_label: Option<String>,
    pub id: String,
    pub group: String,
    pub title: String,
    pub kind: String,
    pub updated_at: u64,
    pub extension: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Reply {
    List {
        rows: Vec<Row>,
        next: Option<usize>,
    },
    Chunk {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        plan: Option<Box<plan::Plan>>,
        id: String,
        offset: usize,
        data: String,
        total: usize,
        sha256: [u8; 32],
    },
}

pub(super) fn revision(snap: &Snapshot) -> u64 {
    let mut hash = DefaultHasher::new();
    conversation_artifact_key(&snap.saved).hash(&mut hash);
    // Tool output can add many items per turn. Only refresh linked files
    // when a response settles. Structured publications still refresh live.
    if snap.status != grove_core::provider::Status::Working {
        snap.saved.items.len().hash(&mut hash);
    }
    snap.status.label().hash(&mut hash);
    hash.finish()
}

#[derive(PartialEq)]
pub(super) struct Scope {
    workspace: u64,
    access: Access,
    session: u64,
    key: String,
}
impl Scope {
    pub(super) fn new(grant: &Grant, session: u64, saved: &SavedSession) -> Self {
        Self {
            workspace: grant.workspace,
            access: grant.access,
            session,
            key: saved.key.clone(),
        }
    }
}

struct Download {
    plan: Option<plan::Plan>,
    id: String,
    bytes: Vec<u8>,
    sha256: [u8; 32],
    next: usize,
}

// Keep image loads independent from explicit artifact opens. Each stream
// has one immutable download. Both are discarded on grant or owner change.
#[derive(Default)]
pub(super) struct Transfer {
    scope: Option<Scope>,
    list: Option<(usize, std::vec::IntoIter<Row>)>,
    download: Option<Download>,
    preview: Option<Download>,
    changes: Vec<(String, grove_core::change_artifacts::ResultDocument)>,
}

// A published plan is immutable. Both the receipt and the inventory can
// address its exact revision without scanning the filesystem on each poll.
fn plan_id(reference: &Reference) -> String {
    let mut digest = Sha256::new();
    digest.update(b"plan-row\0");
    digest.update(reference.scope.as_bytes());
    digest.update(reference.publication_id.as_bytes());
    B64.encode(digest.finalize())
}

fn published_plan<'a>(a: &Artifact, saved: &'a SavedSession) -> Option<&'a PlanRevision> {
    let reference = a.published_reference()?;
    saved
        .rich_plans
        .revisions
        .iter()
        .find(|plan| plan.publication.as_ref() == Some(reference))
}

fn id(a: &Artifact, plan: Option<&PlanRevision>) -> String {
    if let Some(reference) = plan.and_then(|plan| plan.publication.as_ref()) {
        return plan_id(reference);
    }
    let mut digest = Sha256::new();
    digest.update(a.updated_at.to_be_bytes());
    digest.update(a.id.as_bytes());
    B64.encode(digest.finalize())
}

/// Only a journaled approval can decorate a user message. Never forward
/// provider-supplied receipt fields or conceal attachments behind a receipt.
pub(super) fn approval(
    saved: &SavedSession,
    item: &serde_json::Value,
    text: &str,
) -> Option<serde_json::Value> {
    if item["type"] != "userMessage"
        || !text.starts_with("# Explicit plan approval: ")
        || item["content"].as_array()?.iter().any(|part| {
            matches!(
                part["type"].as_str(),
                Some("image" | "input_image" | "localImage")
            )
        })
    {
        return None;
    }
    let plan = saved.rich_plans.approval_for_payload(text)?;
    let mut receipt = serde_json::json!({
        "title": plan.document.title,
        "revision": plan.document.revision_id,
    });
    if let Some(reference) = &plan.publication {
        receipt["artifact"] = plan_id(reference).into();
    }
    Some(receipt)
}

pub fn anchor(item: &str) -> String {
    B64.encode(Sha256::digest(item.as_bytes()))
}

fn row(a: &Artifact, saved: &SavedSession) -> Option<Row> {
    let extension = if a.file_opening().is_some() {
        Some(
            a.local_file()
                .ok()?
                .extension()?
                .to_str()?
                .to_ascii_lowercase(),
        )
    } else {
        None
    };
    let plan = published_plan(a, saved);
    Some(Row {
        // Plans have a synthetic publication item distinct from the message
        // which introduced that revision.
        anchor: plan
            .map(|plan| plan.message_id.as_str())
            .or_else(|| a.transcript_item())
            .filter(|s| !s.is_empty())
            .map(anchor),
        delivery_links: a.delivery_links.clone(),
        is_plan: plan.is_some(),
        screenshot: a.published_reference().is_some(),
        id: id(a, plan),
        group: B64.encode(Sha256::digest(a.group_id().as_bytes())),
        title: a
            .title
            .chars()
            .filter(|c| !c.is_control())
            .take(256)
            .collect(),
        kind: a.session_kind().to_owned(),
        plan_label: plan.map(|p| saved.rich_plans.attachment_label(p, &saved.key, false)),
        updated_at: a.updated_at,
        extension,
    })
}

const STALE: &str = "Artifact unavailable or changed. Refresh the list.";
const TOO_LARGE: &str = "Artifact exceeds the 64 MiB transfer limit.";

// A document screenshot inherits the publication grant. It never uses a
// file path, a reply-image token, or the inventory of a different session.
fn screenshot_reference(saved: &SavedSession, access: Access, selected: &str) -> Option<Reference> {
    remote_artifacts(saved, access == Access::Development)
        .into_iter()
        .find(|a| id(a, published_plan(a, saved)) == selected)?
        .published_reference()
        .cloned()
}

impl Transfer {
    pub(super) fn set_changes(
        &mut self,
        scope: Scope,
        changes: Vec<(String, grove_core::change_artifacts::ResultDocument)>,
    ) {
        if self.scope.as_ref() != Some(&scope) {
            *self = Self {
                scope: Some(scope),
                ..Default::default()
            };
        }
        self.changes = changes;
    }

    fn respond(
        &mut self,
        scope: Scope,
        request: Request,
        snapshot: Option<&SavedSession>,
    ) -> Result<Reply, &'static str> {
        let access = scope.access;
        let full = access == Access::Development;
        if self.scope.as_ref() != Some(&scope) {
            *self = Self {
                scope: Some(scope),
                ..Default::default()
            };
        }
        match request {
            Request::List { offset } => {
                if offset == 0 {
                    let saved = snapshot.ok_or(STALE)?;
                    let entries = remote_artifacts(saved, full);
                    let rows: Vec<_> = artifact_groups(&entries)
                        .into_iter()
                        .flatten()
                        .filter_map(|i| row(&entries[i], saved))
                        .collect();
                    self.list = Some((0, rows.into_iter()));
                }
                let (cursor, pending) = self.list.as_mut().ok_or(STALE)?;
                if offset != *cursor {
                    return Err(STALE);
                }
                let rows: Vec<_> = pending.by_ref().take(PAGE).collect();
                *cursor += rows.len();
                let next = (pending.len() != 0).then_some(*cursor);
                if next.is_none() {
                    self.list = None;
                }
                Ok(Reply::List { rows, next })
            }
            Request::Read {
                id: selected,
                offset,
            } => {
                let image = selected.starts_with(previews::PREFIX);
                let screenshot = selected
                    .strip_prefix("screenshot:")
                    .map(|id| (id, false))
                    .or_else(|| {
                        selected
                            .strip_prefix("screenshot-full:")
                            .map(|id| (id, true))
                    });
                let slot = if image || screenshot.is_some() {
                    &mut self.preview
                } else {
                    &mut self.download
                };
                if offset == 0 {
                    *slot = None;
                    let saved = snapshot.ok_or(STALE)?;
                    let (plan, bytes) = if image {
                        (None, previews::read(saved, access, &selected)?)
                    } else if let Some((id, original)) = screenshot {
                        let reference = screenshot_reference(saved, access, id).ok_or(STALE)?;
                        let bytes = grove_core::visuals::screenshot(&reference, original).map_err(
                            |error| match error.as_str() {
                                grove_core::visuals::PREPARING => grove_core::visuals::PREPARING,
                                _ => "Screenshot unavailable on the host.",
                            },
                        )?;
                        if bytes.len() > previews::LIMIT {
                            return Err(TOO_LARGE);
                        }
                        (None, bytes)
                    } else if let Some((_, doc)) =
                        self.changes.iter().find(|(id, _)| full && *id == selected)
                    {
                        (None, doc.html().into_bytes())
                    } else {
                        let entry = remote_artifacts(saved, full)
                            .into_iter()
                            .find(|a| id(a, published_plan(a, saved)) == selected)
                            .ok_or(STALE)?;
                        let plan;
                        let document = if let Some(reference) = entry.published_reference() {
                            let (html, workflow) =
                                grove_core::visuals::read_with_provenance(reference)
                                    .map_err(|_| STALE)?;
                            if workflow {
                                plan = plan::metadata(
                                    saved,
                                    reference,
                                    self.scope.as_ref().ok_or(STALE)?.access,
                                );
                            } else {
                                plan = plan::annotation_metadata(
                                    saved,
                                    reference,
                                    self.scope.as_ref().ok_or(STALE)?.access,
                                );
                            }
                            OpenDocument::Html(html)
                        } else {
                            plan = None;
                            entry.open_document().map_err(|_| STALE)?
                        };
                        let bytes = match document {
                            OpenDocument::Html(html) => html.into_bytes(),
                            OpenDocument::Local(path) if full => {
                                if path.metadata().map_err(|_| STALE)?.len() > MAX_BYTES as u64 {
                                    return Err(TOO_LARGE);
                                }
                                entry.read_linked_file(MAX_BYTES).map_err(|_| STALE)?
                            }
                            OpenDocument::Local(_) => return Err(STALE),
                        };
                        (plan, bytes)
                    };
                    if bytes.len() > MAX_BYTES {
                        return Err(TOO_LARGE);
                    }
                    *slot = Some(Download {
                        plan,
                        id: selected.clone(),
                        sha256: Sha256::digest(&bytes).into(),
                        bytes,
                        next: 0,
                    });
                }
                let download = slot.as_mut().ok_or(STALE)?;
                if download.id != selected || download.next != offset {
                    return Err(STALE);
                }
                let total = download.bytes.len();
                download.next = (offset + CHUNK).min(total);
                let reply = Reply::Chunk {
                    plan: if download.next == total {
                        download.plan.take().map(Box::new)
                    } else {
                        None
                    },
                    id: selected,
                    offset,
                    data: B64.encode(&download.bytes[offset..download.next]),
                    total,
                    sha256: download.sha256,
                };
                if download.next == total {
                    *slot = None;
                }
                Ok(reply)
            }
        }
    }
}

pub(super) fn serve(
    connection: &Connection,
    scope: Scope,
    request: Request,
    snapshot: Option<&SavedSession>,
) -> Response {
    if !connection.active() {
        return Response::Denied;
    }
    let Ok(mut transfer) = connection.artifacts.lock() else {
        return Response::Error(STALE.into());
    };
    match transfer.respond(scope, request, snapshot) {
        _ if !connection.active() => Response::Denied,
        Ok(reply) => Response::Artifacts(reply),
        Err(message) => Response::Error(message.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use grove_core::provider::Provider;
    use serde_json::json;

    fn scope(saved: &SavedSession, access: Access) -> Scope {
        Scope::new(
            &Grant {
                workspace: 1,
                access,
            },
            2,
            saved,
        )
    }

    #[test]
    fn page_history_is_stable_and_omits_private_host_data() {
        for provider in [Provider::Codex, Provider::Claude] {
            let mut saved = SavedSession::empty(
                "private-key".into(),
                provider,
                "private-project".into(),
                "/private-path".into(),
            );
            for version in 0..=PAGE {
                saved.visuals.push(
                    serde_json::from_value(json!({
                        "scope":"private-scope","visual_id":"private-series",
                        "revision_id":version.to_string(),"publication_id":version.to_string(),
                        "source_digest":"private-digest","item_id":"private-item","turn_id":"turn",
                        "title": format!("Version {version}")
                    }))
                    .unwrap(),
                );
            }
            let mut imported = saved.visuals[0].clone();
            imported.publication_id = "legacy".into();
            imported.turn_id =
                grove_core::artifacts::legacy_reports::link_revision("/private-path/old.html");
            imported.title = "private linked document".into();
            saved.visuals.push(imported);
            let mut transfer = Transfer::default();
            let mut page = |offset| {
                transfer.respond(
                    scope(&saved, Access::View),
                    Request::List { offset },
                    (offset == 0).then_some(&saved),
                )
            };
            let Reply::List { rows, next } = page(0).unwrap() else {
                panic!()
            };
            assert_eq!(rows.len(), PAGE);
            assert!(rows.iter().all(|row| row.screenshot));
            for access in [Access::View, Access::Agents, Access::Development] {
                assert_eq!(
                    screenshot_reference(&saved, access, &rows[0].id),
                    Some(saved.visuals[PAGE].clone())
                );
                assert!(screenshot_reference(&saved, access, "private-path").is_none());
            }
            let legacy = remote_artifacts(&saved, true)
                .into_iter()
                .find(|a| a.title == "private linked document")
                .unwrap();
            let linked = id(&legacy, None);
            assert!(screenshot_reference(&saved, Access::Development, &linked).is_some());
            assert!(screenshot_reference(&saved, Access::View, &linked).is_none());
            assert!(screenshot_reference(&saved, Access::Agents, &linked).is_none());
            assert!(rows
                .iter()
                .all(|row| row.kind == "Dashboard" && row.extension.is_none()));
            assert!(rows
                .iter()
                .all(|row| row.anchor == Some(anchor("private-item"))));
            let mut old = serde_json::to_value(&rows[0]).unwrap();
            old.as_object_mut().unwrap().remove("anchor");
            old.as_object_mut().unwrap().remove("screenshot");
            assert!(
                !serde_json::from_value::<Row>(old.clone())
                    .unwrap()
                    .screenshot
            );
            assert!(serde_json::from_value::<Row>(old).unwrap().anchor.is_none());
            assert!(!serde_json::to_string(&rows).unwrap().contains("private"));
            assert_eq!(rows[0].title, format!("Version {PAGE}"));
            assert!(page(1).is_err());
            let Reply::List {
                rows: last,
                next: None,
            } = page(next.unwrap()).unwrap()
            else {
                panic!()
            };
            assert_eq!(last.len(), 1);
            assert_eq!(last[0].title, "Version 0");
            assert_eq!(last[0].group, rows[0].group);
            assert_ne!(last[0].id, rows[0].id);
            assert!(page(PAGE).is_err());
        }
    }

    #[test]
    #[ignore = "requires a sandboxed system browser"]
    fn published_images_cross_the_read_only_transfer_boundary() {
        use grove_core::visuals;
        let _config = crate::settings::lock_test_config();
        let mut saved = SavedSession::empty(
            grove_core::identity::random_id().unwrap(),
            Provider::Codex,
            String::new(),
            String::new(),
        );
        let input =
            serde_json::from_value(json!({"title":"Published mock","width":1200,"height":320}))
                .unwrap();
        let r = visuals::publish(
            &visuals::directory().unwrap(),
            &saved.key,
            "tool",
            "turn",
            &input,
            "<html><style>body{background:#008844}</style></html>".into(),
        )
        .unwrap();
        saved.visuals.push(r);
        let mut transfer = Transfer::default();
        let Reply::List { rows, .. } = transfer
            .respond(
                scope(&saved, Access::View),
                Request::List { offset: 0 },
                Some(&saved),
            )
            .unwrap()
        else {
            panic!()
        };
        assert!(rows[0].screenshot);
        for (prefix, width) in [("screenshot:", 960), ("screenshot-full:", 1200)] {
            let start = std::time::Instant::now();
            let mut bytes = Vec::new();
            loop {
                let request = Request::Read {
                    id: format!("{prefix}{}", rows[0].id),
                    offset: bytes.len(),
                };
                match transfer.respond(scope(&saved, Access::View), request, Some(&saved)) {
                    Err(visuals::PREPARING) if start.elapsed().as_secs() < 30 => {
                        std::thread::sleep(std::time::Duration::from_millis(150))
                    }
                    Ok(Reply::Chunk { data, total, .. }) => {
                        B64.decode_vec(data, &mut bytes).unwrap();
                        if bytes.len() == total {
                            break;
                        }
                    }
                    _ => panic!("unexpected image transfer response"),
                }
            }
            let pixels = image::load_from_memory(&bytes).unwrap().to_rgb8();
            assert_eq!(pixels.width(), width);
            assert_eq!(pixels.get_pixel(100, 100).0, [0, 136, 68]);
        }
        saved.visuals.clear();
        let request = Request::Read {
            id: format!("screenshot:{}", rows[0].id),
            offset: 0,
        };
        assert!(transfer
            .respond(scope(&saved, Access::View), request, Some(&saved))
            .is_err());
    }

    #[test]
    fn file_reads_recheck_grant_and_freeze_bytes_across_chunks() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sample.txt");
        let mut saved = SavedSession::empty(
            "owner".into(),
            Provider::Claude,
            "Project".into(),
            dir.path().display().to_string(),
        );
        saved.items.push(json!({"id":"msg","type":"agentMessage","text":"<grove-review-summary>Done\nDeliverable: [Sample](sample.txt)</grove-review-summary>"}));
        let bytes = vec![42; CHUNK + 13];
        fs_err::write(&path, &bytes).unwrap();
        let mut transfer = Transfer::default();
        let full = Access::Development;
        let Reply::List { rows, .. } = transfer
            .respond(
                scope(&saved, full),
                Request::List { offset: 0 },
                Some(&saved),
            )
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(rows[0].extension.as_deref(), Some("txt"));
        assert!(!rows[0].screenshot);
        assert!(screenshot_reference(&saved, full, &rows[0].id).is_none());
        assert_eq!(rows[0].anchor, Some(anchor("msg")));
        let mut read = |access, offset| {
            transfer.respond(
                scope(&saved, access),
                Request::Read {
                    id: rows[0].id.clone(),
                    offset,
                },
                (offset == 0).then_some(&saved),
            )
        };
        for access in [Access::View, Access::Agents] {
            assert!(read(full, 0).is_ok());
            assert!(read(access, CHUNK).is_err());
            assert!(read(full, CHUNK).is_err());
            assert!(read(access, 0).is_err());
        }
        let Reply::Chunk { sha256, total, .. } = read(full, 0).unwrap() else {
            panic!()
        };
        assert_eq!(total, bytes.len());
        assert_eq!(sha256, <[u8; 32]>::from(Sha256::digest(&bytes)));
        fs_err::remove_file(&path).unwrap();
        assert!(read(full, usize::MAX).is_err());
        let Reply::Chunk { data, .. } = read(full, CHUNK).unwrap() else {
            panic!()
        };
        assert_eq!(B64.decode(data).unwrap(), bytes[CHUNK..]);
        assert!(read(full, CHUNK).is_err());
        assert!(read(full, 0).is_err());
    }
}
