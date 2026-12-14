//! Workspace-wide browsing of outputs from retained conversations.
use super::*;
use gpui_component::input::InputEvent;
use grove_core::artifacts::{artifact_groups, Artifact};
use std::collections::BTreeMap;

mod loading;
mod view;

struct CatalogRow {
    artifact: Artifact,
    search_text: SearchText,
    project_path: String,
    checkout_name: String,
}
struct ResultRow {
    index: usize,
    excerpt: Option<String>,
}

pub(super) struct WorkspaceArtifacts {
    input: Entity<InputState>,
    _input_events: gpui::Subscription,
    rows: Vec<CatalogRow>,
    results: Vec<Vec<ResultRow>>,
    expanded: HashSet<String>,
    // Search opens matching histories without changing the unfiltered view.
    search_collapsed: HashSet<String>,
    last_query: String,
    project: Option<String>,
    checkout: Option<String>,
    loading: bool,
    error: Option<String>,
    generation: u64,
    ownership_key: u64,
    registry_revision: u64,
    observers: Vec<gpui::Subscription>,
    refresh: Option<gpui::Task<()>>,
    scroll: ScrollHandle,
}

impl WorkspaceArtifacts {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Sidebar>) -> Self {
        let input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Search titles and content across versions")
        });
        let events = cx.subscribe(&input, |sidebar, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                sidebar.workspace_artifacts.filter(cx);
                cx.notify();
            }
        });
        Self {
            input,
            _input_events: events,
            rows: Vec::new(),
            results: Vec::new(),
            expanded: HashSet::new(),
            search_collapsed: HashSet::new(),
            last_query: String::new(),
            project: None,
            checkout: None,
            loading: false,
            error: None,
            generation: 0,
            ownership_key: 0,
            registry_revision: 0,
            observers: Vec::new(),
            refresh: None,
            scroll: ScrollHandle::new(),
        }
    }

    pub(super) fn reset(&mut self, window: &mut Window, cx: &mut Context<Sidebar>) {
        self.observers.clear();
        self.refresh = None;
        self.rows.clear();
        self.results.clear();
        self.expanded.clear();
        self.generation += 1;
        self.loading = false;
        self.error = None;
        self.clear_filters(window, cx);
    }

    pub(super) fn clear_filters(&mut self, window: &mut Window, cx: &mut Context<Sidebar>) {
        self.project = None;
        self.checkout = None;
        self.input
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.filter(cx);
    }

    fn filter(&mut self, cx: &App) {
        let query = self.query(cx);
        if self.last_query != query {
            self.search_collapsed.clear();
            self.last_query.clone_from(&query);
        }
        self.results = artifact_groups(self.rows.iter().map(|row| &row.artifact))
            .into_iter()
            .filter_map(|indices| {
                let latest = &self.rows[*indices.first()?];
                if self
                    .project
                    .as_ref()
                    .is_some_and(|p| p != &latest.project_path)
                    || self
                        .checkout
                        .as_ref()
                        .is_some_and(|p| p != &latest.artifact.worktree)
                {
                    return None;
                }
                let mut matches = query.is_empty();
                let versions = indices
                    .into_iter()
                    .map(|index| {
                        let row = &self.rows[index];
                        let excerpt = row.search_text.excerpt(&query);
                        matches = matches
                            || excerpt.is_some()
                            || row.artifact.title.to_lowercase().contains(&query);
                        ResultRow { index, excerpt }
                    })
                    .collect();
                matches.then_some(versions)
            })
            .collect();
        self.scroll
            .set_offset(gpui::point(gpui::px(0.), gpui::px(0.)));
    }

    fn is_expanded(&self, key: &str) -> bool {
        if self.last_query.is_empty() {
            self.expanded.contains(key)
        } else {
            !self.search_collapsed.contains(key)
        }
    }

    fn versioned_ids(&self) -> impl Iterator<Item = &str> {
        self.results
            .iter()
            .filter(|versions| versions.len() > 1)
            .map(|versions| self.rows[versions[0].index].artifact.group_id())
    }

    pub(super) fn set_expanded(&mut self, group: Option<String>, expanded: bool) {
        let keys = match group {
            Some(key) => vec![key],
            None => self.versioned_ids().map(str::to_owned).collect(),
        };
        let (set, insert) = if self.last_query.is_empty() {
            (&mut self.expanded, expanded)
        } else {
            (&mut self.search_collapsed, !expanded)
        };
        for key in keys {
            if insert {
                set.insert(key);
            } else {
                set.remove(&key);
            }
        }
    }

    fn select_filter(&mut self, project: bool, key: Option<String>, cx: &App) {
        if project {
            self.project = key;
            self.checkout = None;
        } else {
            self.checkout = key;
        }
        self.filter(cx);
    }
    fn query(&self, cx: &App) -> String {
        self.input.read(cx).value().trim().to_lowercase()
    }

    fn choices(&self, project: bool) -> BTreeMap<String, String> {
        let mut choices = BTreeMap::new();
        for row in &self.rows {
            let name = if row.artifact.project.is_empty() {
                "No project"
            } else {
                &row.artifact.project
            };
            if project {
                choices.insert(row.project_path.clone(), name.to_string());
            } else if self
                .project
                .as_ref()
                .is_none_or(|path| path == &row.project_path)
            {
                choices.insert(
                    row.artifact.worktree.clone(),
                    format!("{name} / {}", row.checkout_name),
                );
            }
        }
        let mut counts = HashMap::new();
        for label in choices.values() {
            *counts.entry(label.clone()).or_insert(0usize) += 1;
        }
        for (path, label) in &mut choices {
            if counts[label] > 1 {
                *label = format!("{label} · {path}");
            }
        }
        choices
    }
}

struct SearchText {
    original: String,
    folded: String,
}
impl SearchText {
    fn new(content: &str) -> Self {
        let original = content.split_whitespace().collect::<Vec<_>>().join(" ");
        let folded = original.to_lowercase();
        Self { original, folded }
    }

    fn excerpt(&self, query: &str) -> Option<String> {
        if query.is_empty() {
            return None;
        }
        let byte = self.folded.find(query)?;
        // Case folding can expand a character, so offsets into the folded copy
        // need mapping back before slicing the original UTF-8 text.
        let mut folded = 0;
        let matched = self.original.char_indices().find_map(|(offset, ch)| {
            folded += ch.to_lowercase().map(char::len_utf8).sum::<usize>();
            (folded > byte).then_some(offset)
        })?;
        let start = self.original[..matched]
            .char_indices()
            .rev()
            .nth(35)
            .map_or(0, |(offset, _)| offset);
        let mut excerpt = String::from(if start > 0 { "…" } else { "" });
        excerpt.extend(
            self.original[start..]
                .chars()
                .take(210.max(query.chars().count() + 36)),
        );
        Some(excerpt)
    }
}

#[cfg(test)]
mod tests;
