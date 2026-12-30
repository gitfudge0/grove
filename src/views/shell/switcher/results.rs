//! Project the same local session inventory used for activation. Previewing a
//! workspace must never select it or acknowledge any of its activity.
use super::*;
use crate::views::status::{session_kind, StatusKind};
use std::fmt::Write as _;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::views::shell) enum Filter {
    All,
    Needs,
    Unread,
}

#[derive(Default)]
pub(super) struct Counts {
    pub total: usize,
    pub needs: usize,
    pub unread: usize,
}

impl Counts {
    fn add(&mut self, row: &SwitcherRow) {
        self.total += 1;
        self.needs += usize::from(row.section == Section::Needs);
        self.unread += usize::from(row.unread);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Section {
    Workspaces,
    Titles,
    Sessions,
    Needs,
    Unread,
    Working,
    Review,
    Ready,
}

pub(in crate::views::shell) struct SwitcherRow {
    pub(super) section: Section,
    pub(in crate::views::shell) workspace: u64,
    pub(in crate::views::shell) target: SwitchTarget,
    pub(in crate::views::shell) title: String,
    pub(in crate::views::shell) context: String,
    pub(in crate::views::shell) icon: &'static str,
    pub(super) status: String,
    pub(super) tasks: Option<(usize, usize)>,
    pub(super) detail: String,
    pub(super) project: String,
    pub(super) project_path: String,
    pub(super) worktree: String,
    pub(super) age: Option<Duration>,
    pub(super) unread: bool,
}

impl SwitcherRow {
    pub(in crate::views::shell) fn identity(&self) -> (u64, SwitchTarget) {
        (self.workspace, self.target.clone())
    }

    fn categorize(&mut self) {
        self.section = match session_kind(&self.status) {
            StatusKind::NeedsInput
            | StatusKind::Approval
            | StatusKind::Answer
            | StatusKind::Failed
            | StatusKind::Disconnected
            | StatusKind::Limited => Section::Needs,
            _ if self.status == "Reconnecting" => Section::Needs,
            _ if self.unread => Section::Unread,
            StatusKind::Success => Section::Review,
            StatusKind::Working | StatusKind::Running | StatusKind::Pending => Section::Working,
            _ => Section::Ready,
        };
    }
}

#[derive(Default)]
pub(super) struct Results {
    pub rows: Vec<SwitcherRow>,
    pub counts: Counts,
    pub empty_workspace: bool,
}

fn matches(terms: &[String], value: &str) -> bool {
    if terms.is_empty() {
        return true;
    }
    let value = value.to_lowercase();
    terms.iter().all(|term| value.contains(term))
}
fn terms(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_lowercase).collect()
}

fn age(timestamp: Option<u64>) -> Option<Duration> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    timestamp.map(|seconds| now.saturating_sub(Duration::from_secs(seconds)))
}

fn checkout_name<'a>(path: &'a str, branch: &'a str) -> &'a str {
    std::path::Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(branch)
}

fn context(workspace: &str, project: &str, path: &str, branch: &str) -> String {
    let checkout = checkout_name(path, branch);
    let mut parts = vec![workspace];
    for part in [project, checkout, branch] {
        if !part.is_empty() && parts.last() != Some(&part) {
            parts.push(part);
        }
    }
    parts.join(" / ")
}

impl Shell {
    fn session_inventory(&self, scope: Option<u64>, cx: &App) -> Vec<SwitcherRow> {
        let workspaces = workspaces(cx);
        let sidebar = self.sidebar.read(cx);
        let runtime = self.runtime.read(cx);
        let registry = runtime.registry.read(cx);
        let activity = runtime.activity.read(cx);
        let mut rows = Vec::new();
        for (workspace, id, title) in sidebar.switcher_session_targets(scope, cx) {
            let Some(meta) = registry.meta(id) else {
                continue;
            };
            let status = sidebar.status(meta, cx).0;
            let (detail, timestamp) = registry
                .codex(id)
                .map_or_default(|s| crate::remote::local::activity_preview(&s.read(cx).state));
            let status = if meta.agent == Agent::Terminal && status == "Ready" {
                "Running"
            } else {
                status
            };
            rows.push(SwitcherRow {
                section: Section::Sessions,
                workspace,
                target: SwitchTarget::Session(id),
                title,
                context: context(workspaces.name(workspace), &meta.project, &meta.wt_path, ""),
                project: meta.project.clone(),
                project_path: meta.wt_path.clone(),
                worktree: checkout_name(&meta.wt_path, "").to_owned(),
                icon: session_icon(meta.agent),
                status: status.into(),
                tasks: sidebar.switcher_task_counts(id),
                detail,
                age: age(timestamp).or_else(|| activity.since_of(id).map(|t| t.elapsed())),
                unread: activity.state_of(id) == ActivityState::Done,
            });
        }
        let mut updates = fleet::switcher_activity(cx);
        for (destination, card) in fleet::local_sessions(scope, cx) {
            let target = destination.target;
            let Some(workspace) = target.local_workspace else {
                continue;
            };
            let name = workspaces.name(workspace);
            if name.is_empty() {
                continue;
            }
            let (unread, detail, timestamp) = updates.remove(&target.session).unwrap_or_default();
            let checkout = if target.project.is_empty() {
                ""
            } else {
                &target.checkout
            };
            rows.push(SwitcherRow {
                section: Section::Sessions,
                workspace,
                target: SwitchTarget::LocalServer {
                    generation: target.generation,
                    session: target.session,
                },
                title: card.title,
                context: context(name, &card.project, checkout, &card.branch),
                project: card.project,
                project_path: target.project,
                worktree: checkout_name(checkout, &card.branch).to_owned(),
                icon: session_icon(card.agent),
                status: card.status,
                tasks: card.tasks,
                detail,
                age: age(timestamp),
                unread,
            });
        }
        rows
    }

    pub(super) fn exact_workspace(&self, cx: &App) -> Option<u64> {
        let query = self.switcher_query.trim().to_lowercase();
        if query.is_empty() {
            return None;
        }
        workspaces(cx)
            .rows
            .iter()
            .find(|w| w.name.to_lowercase() == query)
            .map(|w| w.id)
    }

    pub(super) fn switcher_results(&self, cx: &App) -> Results {
        let workspaces = workspaces(cx);
        let menu = self.switcher_menu.as_ref();
        let query = self
            .switcher_query
            .strip_prefix('@')
            .unwrap_or(&self.switcher_query)
            .trim();
        let search = terms(query);
        let mut folders = Vec::new();
        let exact = if menu.is_none() && self.switcher_preview_workspace.is_none() {
            self.exact_workspace(cx)
        } else {
            None
        };
        if menu.is_some()
            || (self.switcher_preview_workspace.is_none()
                && !search.is_empty()
                && self.switcher_filter == Filter::All)
        {
            for workspace in &workspaces.rows {
                if exact.is_some_and(|id| id != workspace.id) || !matches(&search, &workspace.name)
                {
                    continue;
                }
                folders.push(SwitcherRow {
                    section: Section::Workspaces,
                    workspace: workspace.id,
                    target: SwitchTarget::Workspace(workspace.id),
                    title: workspace.name.clone(),
                    context: String::new(),
                    project: String::new(),
                    project_path: String::new(),
                    worktree: String::new(),
                    icon: "folder",
                    status: String::new(),
                    tasks: None,
                    detail: String::new(),
                    age: None,
                    unread: false,
                });
            }
        }
        let mut rows = self.session_inventory(
            if menu.is_some() {
                None
            } else {
                self.switcher_preview_workspace
            },
            cx,
        );
        let mut by_workspace = std::collections::HashMap::<u64, Counts>::new();
        for row in &mut rows {
            row.categorize();
            by_workspace.entry(row.workspace).or_default().add(row);
        }
        for folder in &mut folders {
            let n = by_workspace.remove(&folder.workspace).unwrap_or_default();
            folder.context = format!("{} session{}", n.total, if n.total == 1 { "" } else { "s" });
            if n.needs > 0 {
                let _ = write!(
                    folder.context,
                    " · {} need{} input",
                    n.needs,
                    if n.needs == 1 { "s" } else { "" }
                );
            }
            if n.unread > 0 {
                let _ = write!(folder.context, " · {} unread", n.unread);
            }
        }
        if menu.is_some() {
            return Results {
                rows: folders,
                ..Default::default()
            };
        }
        let scope = self.switcher_preview_workspace.or(exact);
        let session_terms = search;
        rows.retain(|row| scope.is_none_or(|id| id == row.workspace));
        let empty_workspace =
            rows.is_empty() && session_terms.is_empty() && self.switcher_filter == Filter::All;
        let mut counts = Counts::default();
        rows.retain(|row| {
            if !session_terms.is_empty()
                && !matches(
                    &session_terms,
                    &format!(
                        "{} {} {} {} {} {}",
                        row.title,
                        row.context,
                        row.icon,
                        row.status,
                        row.detail,
                        if row.unread { "unread" } else { "" }
                    ),
                )
            {
                return false;
            }
            counts.add(row);
            match self.switcher_filter {
                Filter::All => true,
                Filter::Needs => row.section == Section::Needs,
                Filter::Unread => row.unread,
            }
        });
        // Stable ties keep sidebar order. Never use a position as an activation identity.
        rows.sort_by_key(|row| (row.section, row.age.unwrap_or(Duration::MAX)));
        if !session_terms.is_empty() {
            for row in &mut rows {
                row.section = if exact.is_none() && matches(&session_terms, &row.title) {
                    Section::Titles
                } else {
                    Section::Sessions
                };
            }
            rows.append(&mut folders);
            rows.sort_by_key(|row| row.section);
        }
        Results {
            rows,
            counts,
            empty_workspace,
        }
    }

    #[cfg(test)]
    pub(in crate::views::shell) fn switcher_rows(&self, cx: &App) -> Vec<SwitcherRow> {
        self.switcher_results(cx).rows
    }
}
