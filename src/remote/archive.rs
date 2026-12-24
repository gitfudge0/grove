//! Closed native sessions only. Opaque IDs are bound to a host generation,
//! workspace and exact checkout. Reopen hydrates only the chosen transcript.
use super::Target;
#[cfg(not(grove_server))]
use super::{Access, Connection, Grant, Response};
#[cfg(not(grove_server))]
use crate::{runtime::Runtime, settings::SettingsState};
#[cfg(not(grove_server))]
use anyhow::ensure;
use anyhow::{Context as _, Result};
#[cfg(not(grove_server))]
use gpui::{App, Entity};
use grove_core::provider::{self, SavedSession};
use serde::{Deserialize, Serialize};
#[cfg(not(grove_server))]
use std::sync::mpsc;

pub const PAGE: usize = 12;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum Request {
    List(usize),
    Search(String, usize),
    Preview(String, usize),
    Reopen(String),
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Entry {
    pub token: String,
    pub title: String,
    pub provider: String,
    pub excerpt: Option<String>,
    pub target: Target,
    pub reopen: bool,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Row {
    pub token: String,
    pub label: String,
}
#[derive(Serialize, Deserialize, Clone)]
pub struct Page {
    pub offset: usize,
    pub rows: Vec<Row>,
    pub more: bool,
}

pub(super) fn token(workspace: u64, target: &Target, key: &str) -> String {
    grove_core::visuals::digest(
        format!(
            "{workspace}\0{}\0{}\0{}\0{key}",
            target.generation, target.project, target.checkout
        )
        .as_bytes(),
    )
}

pub(super) fn permitted(
    saved: &SavedSession,
    target: &Target,
    allowed: impl Fn(&str) -> bool,
) -> bool {
    saved.cwd == target.checkout
        && !saved.project.is_empty()
        && allowed(&saved.cwd)
        && saved.roots.iter().all(|root| allowed(&root.wt_path))
}

pub(super) enum Loaded {
    Inventory(Vec<SavedSession>, usize),
    Reopen(Box<SavedSession>),
}

pub(super) fn load(request: Request, workspace: u64, target: &Target) -> Result<Loaded> {
    let metadata = provider::load_session_history_metadata()
        .map_err(|_| anyhow::anyhow!("Session history unavailable"))?;
    let mut matching = metadata
        .sessions
        .into_iter()
        .filter(|s| s.cwd == target.checkout);
    match request {
        Request::Search(..) | Request::Preview(..) => {
            anyhow::bail!("Workspace history requires a managed host")
        }
        Request::List(offset) => Ok(Loaded::Inventory(matching.collect(), offset)),
        Request::Reopen(id) => {
            let row = matching
                .find(|s| token(workspace, target, &s.key) == id)
                .context("Session unavailable")?;
            let saved = provider::load_history_session(&row.key)
                .map_err(|_| anyhow::anyhow!("Session unavailable"))?;
            Ok(Loaded::Reopen(Box::new(saved)))
        }
    }
}

#[cfg(not(grove_server))]
fn finish(
    loaded: Loaded,
    target: &Target,
    workspace: u64,
    runtime: &Entity<Runtime>,
    operation: String,
    cx: &mut App,
) -> Result<Response> {
    let store = &cx.global::<SettingsState>().store;
    let rt = runtime.read(cx);
    let tree = rt.tree.read(cx);
    let active = rt.state.read(cx).proj_idx();
    let registry = rt.registry.read(cx);
    let active_keys = registry
        .all()
        .iter()
        .filter_map(|m| {
            registry
                .codex(m.id)
                .map(|session| session.read(cx).state.saved.key.clone())
        })
        .collect::<std::collections::HashSet<_>>();
    let allowed = |path: &str| {
        super::host::checkout_owner(&store.projects, path, |index| {
            tree.worktrees_for_project(index, active)
                .iter()
                .any(|t| t.path == path)
        })
        .is_some_and(|index| {
            store.workspace_projects(workspace).any(|(i, p)| {
                i == index && !p.archived && (path != target.checkout || p.path == target.project)
            })
        })
    };
    let eligible = |saved: &SavedSession| {
        !active_keys.contains(&saved.key) && permitted(saved, target, allowed)
    };
    match loaded {
        Loaded::Inventory(records, offset) => {
            let mut rows = records
                .iter()
                .filter(|s| eligible(s))
                .skip(offset)
                .take(PAGE + 1)
                .map(|saved| {
                    let title = saved.title.as_deref().unwrap_or(&saved.label);
                    let title: String = title
                        .chars()
                        .filter(|c| !c.is_control())
                        .take(160)
                        .collect();
                    Row {
                        token: token(workspace, target, &saved.key),
                        label: format!("{} · {title}", saved.provider.label()),
                    }
                })
                .collect::<Vec<_>>();
            let more = rows.len() > PAGE;
            rows.truncate(PAGE);
            Ok(Response::Archive(Page { offset, rows, more }))
        }
        Loaded::Reopen(saved) => {
            ensure!(
                eligible(&saved),
                "Session no longer available for this checkout"
            );
            let id = runtime
                .update(cx, |rt, cx| rt.reopen_session_history(*saved, cx))
                .map_err(|_| anyhow::anyhow!("Could not reopen this session on the host."))?;
            Ok(Response::Started(
                target.generation.clone(),
                id.raw(),
                operation,
            ))
        }
    }
}

#[cfg(not(grove_server))]
pub(super) struct Query {
    pub target: Target,
    pub operation: String,
    pub request: Request,
}

#[cfg(not(grove_server))]
pub(super) fn dispatch(
    runtime: &Entity<Runtime>,
    grant: &Grant,
    connection: Connection,
    query: Query,
    reply: mpsc::Sender<Response>,
    cx: &mut App,
) {
    let Query {
        target,
        operation,
        request,
    } = query;
    let workspace = grant.workspace;
    let access = grant.access;
    let runtime = runtime.clone();
    let checkout = target.clone();
    let started = std::time::Instant::now();
    let timeout = if matches!(request, Request::Reopen(_)) {
        5
    } else {
        15
    };
    let job = cx
        .background_executor()
        .spawn(async move { load(request, workspace, &checkout) });
    cx.spawn(async move |cx| {
        let loaded = job.await;
        let response = cx.update(|cx| {
            if !connection.active()
                || access < Access::Agents
                || started.elapsed().as_secs() >= timeout
            {
                return Response::Error("Session history request expired".into());
            }
            loaded
                .and_then(|data| finish(data, &target, workspace, &runtime, operation, cx))
                .unwrap_or_else(|e| Response::Error(e.to_string()))
        });
        let _ = reply.send(response);
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use grove_core::{provider::Provider, session_meta::ContextRoot};
    #[test]
    fn history_is_scoped_to_the_current_checkout_and_all_roots() {
        for provider in [Provider::Codex, Provider::Claude] {
            let mut saved = SavedSession::empty(
                "private-key".into(),
                provider,
                "Shared".into(),
                "/shared".into(),
            );
            let mut target = Target {
                generation: "g".into(),
                checkout: "/shared".into(),
                project: "/shared".into(),
                ..Default::default()
            };
            assert!(permitted(&saved, &target, |p| p == "/shared"));
            saved.roots.push(ContextRoot {
                project: "Other".into(),
                wt_path: "/other".into(),
            });
            assert!(!permitted(&saved, &target, |p| p == "/shared"));
            assert!(permitted(&saved, &target, |_| true));
            let first = token(1, &target, &saved.key);
            assert!(!first.contains("private-key"));
            assert_ne!(first, token(2, &target, &saved.key));
            target.generation = "g2".into();
            assert_ne!(first, token(1, &target, &saved.key));
            target.checkout = "/other".into();
            assert!(!permitted(&saved, &target, |_| true));
        }
    }
}
