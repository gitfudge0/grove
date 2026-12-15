//! The diff viewer's gpui-side state, loaded off the main thread. All diff arithmetic lives in `grove_core::diff`.

use std::collections::{HashMap, VecDeque};
use std::time::{Instant, SystemTime};

use crate::{remote::Browse, views::shell::machines::fleet::RemoteCheckout};
use gpui::{AppContext as _, Context};
use grove_core::diff::{self, FileChange, Patch};
use grove_core::render_rows::{self, UnifiedRenderRow};
use grove_core::storage::DiffMode;

/// Matched to `ProjectTree`'s `GIT_POLL_INTERVAL` so the file list refreshes on the same rhythm as the git-state chips it's opened from.
const LIVE_REFRESH_INTERVAL: std::time::Duration = std::time::Duration::from_secs(5);

/// Each patch already has line/byte guards in grove-core; bound how many baked
/// patch and row representations a viewer retains while browsing files.
const PATCH_CACHE_ENTRIES: usize = 8;

/// Touch an entry and return the least recently used path when capacity is exceeded.
fn touch_cached_path(order: &mut VecDeque<String>, path: &str) -> Option<String> {
    order.retain(|cached| cached != path);
    order.push_back(path.to_string());
    (order.len() > PATCH_CACHE_ENTRIES)
        .then(|| order.pop_front())
        .flatten()
}

/// Session-only, scoped per worktree — switching worktrees does not carry an expansion set over.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FileListStyle {
    #[default]
    Flat,
    Tree,
}

/// One cached patch, keyed by the file's mtime at load time so a later poll can tell a stale entry from a fresh one.
#[derive(Clone, Debug)]
pub struct CachedPatch {
    pub patch: std::rc::Rc<Patch>,
    pub mtime: Option<SystemTime>,
    /// `Rc`, not `Arc`: the row vectors never cross a thread boundary.
    pub unified: std::rc::Rc<Vec<UnifiedRenderRow>>,
    /// Exact painted width, invalidated with the patch and keyed by resolved font size.
    pub width_cache: std::rc::Rc<std::cell::RefCell<Option<(gpui::Pixels, gpui::Pixels)>>>,
}

/// Constructed fresh each time the modal opens rather than kept warm, so a stale file list can never leak into a different worktree's session.
pub struct DiffViewerState {
    pub wt_path: String,
    remote: Option<RemoteCheckout>,
    patch_generation: u64,
    pub files_failed: bool,
    pub patch_failed: bool,
    pub branch: Option<String>,
    pub files: std::rc::Rc<Vec<FileChange>>,
    pub group: Option<diff::ChangeGroup>,
    pub subcategory: Option<String>,
    classifier: diff::ChangeClassifier,
    /// Follows the *path*, not an index, so a file that stops changing shows "No longer changed" in place instead of the selection snapping elsewhere.
    pub selected_path: Option<String>,
    pub mode: DiffMode,
    pub list_style: FileListStyle,
    /// Directories default to expanded; this holds only the ones explicitly collapsed.
    pub tree_expanded: std::collections::HashSet<String>,
    pub patch_cache: HashMap<String, CachedPatch>,
    patch_cache_order: VecDeque<String>,
    pub loading: bool,
    /// Throttle for [`Self::maybe_refresh_live`], on [`LIVE_REFRESH_INTERVAL`]'s cadence rather than firing every render.
    last_live_refresh: Option<Instant>,
    /// Guards against a second render frame overlapping an in-flight refresh.
    live_refresh_inflight: bool,
    #[cfg(test)]
    captured_fixture: bool,
    /// True once Enter has moved keyboard focus from the file list to the scrolling body.
    pub body_focused: bool,
    /// Shared [`gpui::UniformListScrollHandle`]: unified and split are both `uniform_list`s now, so there is only one scroll target.
    pub body_scroll: gpui::UniformListScrollHandle,
    /// Shared by both halves so a line and its counterpart stay column-aligned; clamped on read, not write, so it survives a file switch.
    pub pan_x: f32,
}

impl DiffViewerState {
    /// Opens the viewer for `wt_path`: seeds empty state, then kicks off the
    /// background load of the file list (and the branch name alongside it).
    /// `mode` comes from `SettingsState.store.diff_mode` — the caller reads
    /// the global, this entity does not.
    pub fn new(wt_path: String, mode: DiffMode, cx: &mut Context<Self>) -> Self {
        let mut this = Self::initial(wt_path, mode);
        this.load_files(cx);
        this
    }

    pub(crate) fn remote(source: RemoteCheckout, mode: DiffMode, cx: &mut Context<Self>) -> Self {
        let mut this = Self::initial(source.path().to_owned(), mode);
        this.branch = Some(source.branch.clone());
        this.remote = Some(source);
        this.load_files(cx);
        this
    }

    fn initial(wt_path: String, mode: DiffMode) -> Self {
        Self {
            wt_path,
            remote: None,
            patch_generation: 0,
            files_failed: false,
            patch_failed: false,
            branch: None,
            files: std::rc::Rc::default(),
            group: None,
            subcategory: None,
            classifier: diff::ChangeClassifier::default(),
            selected_path: None,
            mode,
            list_style: FileListStyle::Flat,
            tree_expanded: std::collections::HashSet::new(),
            patch_cache: HashMap::new(),
            patch_cache_order: VecDeque::new(),
            loading: true,
            last_live_refresh: None,
            live_refresh_inflight: false,
            #[cfg(test)]
            captured_fixture: false,
            body_focused: false,
            body_scroll: gpui::UniformListScrollHandle::new(),
            pan_x: 0.0,
        }
    }

    #[cfg(test)]
    pub(crate) fn fixture(patch: Patch) -> Self {
        let mut this = Self::initial("/isolated-diff-fixture".into(), DiffMode::Unified);
        this.captured_fixture = true;
        let unified = render_rows::unified_render_rows(&patch, &[], &[]);
        let path = "fixture.rs".to_owned();
        this.files = vec![FileChange {
            path: path.clone(),
            status: diff::Status::Modified,
            added: unified.len() as u32,
            removed: 0,
        }]
        .into();
        this.selected_path = Some(path.clone());
        this.loading = false;
        this.last_live_refresh = Some(Instant::now());
        this.patch_cache.insert(
            path,
            CachedPatch {
                patch: std::rc::Rc::new(patch),
                mtime: None,
                unified: std::rc::Rc::new(unified),
                width_cache: std::rc::Rc::default(),
            },
        );
        this
    }

    pub fn set_category(
        &mut self,
        group: diff::ChangeGroup,
        subcategory: Option<String>,
        classifier: diff::ChangeClassifier,
        cx: &mut Context<Self>,
    ) {
        self.group = Some(group);
        self.subcategory = subcategory;
        self.classifier = classifier;
        std::rc::Rc::make_mut(&mut self.files).retain(|f| {
            self.classifier
                .matches(&f.path, group, self.subcategory.as_deref())
        });
        self.selected_path = None;
        if !self.loading {
            self.load_files(cx);
        } else {
            cx.notify();
        }
    }

    /// Kick off `changed_files` on the background executor; on completion,
    /// select the first file (if any) and start loading its patch.
    pub fn load_files(&mut self, cx: &mut Context<Self>) {
        if self.remote.is_some() {
            self.load_remote_files(cx);
            return;
        }
        self.loading = true;
        cx.notify();
        let wt_path = self.wt_path.clone();
        cx.spawn(async move |this, cx| {
            let (files, branch, classifier) = cx
                .background_spawn(async move {
                    let files = diff::changed_files(&wt_path);
                    let branch = grove_core::git::current_branch(&wt_path);
                    (files, branch, diff::ChangeClassifier::load(&wt_path))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.loading = false;
                this.classifier = classifier;
                this.files = files
                    .into_iter()
                    .filter(|f| {
                        this.group.is_none_or(|g| {
                            this.classifier
                                .matches(&f.path, g, this.subcategory.as_deref())
                        })
                    })
                    .collect::<Vec<_>>()
                    .into();
                this.branch = Some(branch).filter(|b| !b.is_empty());
                if this.selected_path.is_none() {
                    this.selected_path = this.files.first().map(|f| f.path.clone());
                }
                if let Some(path) = this.selected_path.clone() {
                    this.load_patch(&path, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    // Manual and live refresh share one in-flight read. Never stat the
    // controller's filesystem, even when its path happens to match the host.
    fn load_remote_files(&mut self, cx: &mut Context<Self>) {
        let Some(source) = &self.remote else { return };
        if self.live_refresh_inflight {
            return;
        }
        let read = source.working_files(cx);
        self.live_refresh_inflight = true;
        self.loading = self.files.is_empty();
        self.files_failed = false;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(read).await;
            let _ = this.update(cx, |this, cx| {
                this.live_refresh_inflight = false;
                this.last_live_refresh = Some(Instant::now());
                this.loading = false;
                if this.remote.as_ref().is_none_or(|s| !s.is_current(cx)) {
                    return;
                }
                match result {
                    Ok((files, classifier)) => {
                        this.classifier = classifier;
                        // Counts alone cannot prove content is unchanged. Keep
                        // the visible patch while reloading it, and discard
                        // other entries before navigating a new snapshot.
                        this.patch_generation += 1;
                        this.patch_failed = false;
                        this.patch_cache
                            .retain(|p, _| Some(p) == this.selected_path.as_ref());
                        this.patch_cache_order
                            .retain(|p| Some(p) == this.selected_path.as_ref());
                        this.apply_live_update(files, None, cx);
                    }
                    Err(_) => {
                        this.files_failed = true;
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// Rides `ProjectTree`'s own poll cadence rather than a second timer; self-throttled and guarded against overlap.
    pub fn maybe_refresh_live(&mut self, cx: &mut Context<Self>) {
        #[cfg(test)]
        if self.captured_fixture {
            // Captured patch fixtures have no backing checkout to poll.
            return;
        }
        let now = Instant::now();
        let due = self
            .last_live_refresh
            .is_none_or(|t| now.duration_since(t) >= LIVE_REFRESH_INTERVAL);
        if !due || self.live_refresh_inflight {
            return;
        }
        if self.remote.is_some() {
            self.load_remote_files(cx);
            return;
        }
        self.last_live_refresh = Some(now);
        self.live_refresh_inflight = true;

        let wt_path = self.wt_path.clone();
        // Only the selected file's mtime is worth a fresh `stat`; other cached patches stay valid or get evicted.
        let watched_path = self.selected_path.clone();
        cx.spawn(async move |this, cx| {
            let (files, fresh_mtime, classifier) = cx
                .background_spawn(async move {
                    let files = diff::changed_files(&wt_path);
                    let fresh_mtime = watched_path.and_then(|path| {
                        fs_err::metadata(std::path::Path::new(&wt_path).join(&path))
                            .ok()
                            .and_then(|m| m.modified().ok())
                    });
                    (files, fresh_mtime, diff::ChangeClassifier::load(&wt_path))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.live_refresh_inflight = false;
                this.classifier = classifier;
                this.apply_live_update(files, fresh_mtime, cx);
            });
        })
        .detach();
    }

    /// Local patches use mtimes. A remote refresh rechecks the selected file on the host.
    fn apply_live_update(
        &mut self,
        new_files: Vec<FileChange>,
        fresh_mtime: Option<SystemTime>,
        cx: &mut Context<Self>,
    ) {
        let new_files = new_files
            .into_iter()
            .filter(|f| {
                self.group.is_none_or(|g| {
                    self.classifier
                        .matches(&f.path, g, self.subcategory.as_deref())
                })
            })
            .collect::<Vec<_>>();
        let prev_selected = self.selected_path.clone();
        let reconciled = diff::reconcile(&self.files, &new_files, prev_selected.as_deref());
        for path in &reconciled.evicted {
            self.patch_cache.remove(path);
            self.patch_cache_order.retain(|cached| cached != path);
        }
        self.files = std::rc::Rc::new(new_files);
        self.selected_path.clone_from(&reconciled.selected);
        cx.notify();

        let Some(path) = self.selected_path.clone() else {
            return;
        };
        let selection_changed = prev_selected.as_deref() != Some(path.as_str());
        let stale = self
            .patch_cache
            .get(&path)
            .is_none_or(|cached| !selection_changed && cached.mtime != fresh_mtime);
        if self.remote.is_some() || stale {
            self.load_patch(&path, cx);
        }
    }

    pub fn select(&mut self, path: String, cx: &mut Context<Self>) {
        if self.selected_path.as_deref() == Some(path.as_str()) {
            return;
        }
        self.selected_path = Some(path.clone());
        self.patch_failed = false;
        cx.notify();
        if self.remote.is_none() && self.patch_cache.contains_key(&path) {
            let _ = touch_cached_path(&mut self.patch_cache_order, &path);
        } else {
            self.load_patch(&path, cx);
        }
    }

    fn load_patch(&mut self, path: &str, cx: &mut Context<Self>) {
        let Some(file) = self.files.iter().find(|f| f.path == path) else {
            return;
        };
        let wt_path = self.wt_path.clone();
        let path = path.to_string();
        let status = file.status.clone();
        let insert_key = path.clone();
        let remote = self
            .remote
            .as_ref()
            .map(|source| source.read::<Patch>(Browse::WorkingPatch(path.clone()), cx));
        self.patch_generation += 1;
        let generation = self.patch_generation;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let (patch, mtime) = match remote {
                        Some(read) => (read.await.ok()?, None),
                        None => {
                            let patch = diff::file_patch(&wt_path, &path, &status);
                            let mtime =
                                fs_err::metadata(std::path::Path::new(&wt_path).join(&path))
                                    .ok()
                                    .and_then(|m| m.modified().ok());
                            (patch, mtime)
                        }
                    };
                    // This surface paints unified plain rows. Do not bake unused
                    // split rows or syntax spans for an unmounted representation.
                    let unified = render_rows::unified_render_rows(&patch, &[], &[]);
                    Some((patch, mtime, unified))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.finish_patch(generation, insert_key, result, cx);
            });
        })
        .detach();
    }

    fn finish_patch(
        &mut self,
        generation: u64,
        path: String,
        result: Option<(Patch, Option<SystemTime>, Vec<UnifiedRenderRow>)>,
        cx: &mut Context<Self>,
    ) {
        // The same path may have been reselected or refreshed since this read.
        if self.patch_generation != generation
            || self.selected_path.as_deref() != Some(path.as_str())
            || self.remote.as_ref().is_some_and(|s| !s.is_current(cx))
        {
            return;
        }
        let Some((patch, mtime, unified)) = result else {
            self.patch_failed = true;
            self.patch_cache.remove(&path);
            self.patch_cache_order.retain(|p| p != &path);
            cx.notify();
            return;
        };
        self.patch_failed = false;
        if let Some(evicted) = touch_cached_path(&mut self.patch_cache_order, &path) {
            self.patch_cache.remove(&evicted);
        }
        self.patch_cache.insert(
            path,
            CachedPatch {
                patch: std::rc::Rc::new(patch),
                mtime,
                unified: std::rc::Rc::new(unified),
                width_cache: std::rc::Rc::default(),
            },
        );
        cx.notify();
    }

    pub fn selected_patch(&self) -> Option<&std::rc::Rc<Patch>> {
        let path = self.selected_path.as_deref()?;
        self.patch_cache.get(path).map(|c| &c.patch)
    }

    pub fn selected_unified(&self) -> Option<&std::rc::Rc<Vec<UnifiedRenderRow>>> {
        let path = self.selected_path.as_deref()?;
        self.patch_cache.get(path).map(|c| &c.unified)
    }

    pub fn toggle_list_style(&mut self, cx: &mut Context<Self>) {
        self.list_style = match self.list_style {
            FileListStyle::Flat => FileListStyle::Tree,
            FileListStyle::Tree => FileListStyle::Flat,
        };
        cx.notify();
    }

    pub fn toggle_dir(&mut self, path: String, cx: &mut Context<Self>) {
        if !self.tree_expanded.remove(&path) {
            self.tree_expanded.insert(path);
        }
        cx.notify();
    }

    /// Tree mode skips a collapsed directory's contents, matching what's on-screen.
    fn visible_file_order(&self) -> Vec<String> {
        match self.list_style {
            FileListStyle::Flat => self.files.iter().map(|f| f.path.clone()).collect(),
            FileListStyle::Tree => diff::flatten_file_tree(&self.files, &self.tree_expanded)
                .into_iter()
                .filter_map(|node| match node {
                    diff::TreeNode::File { file, .. } => Some(file.path),
                    diff::TreeNode::Dir { .. } => None,
                })
                .collect(),
        }
    }

    /// Wraps neither end — hitting an edge simply stays put.
    pub fn move_selection(&mut self, delta: i32, cx: &mut Context<Self>) {
        let order = self.visible_file_order();
        if order.is_empty() {
            return;
        }
        let cur = self
            .selected_path
            .as_ref()
            .and_then(|p| order.iter().position(|f| f == p))
            .unwrap_or(0);
        let next = (cur as i32 + delta).clamp(0, order.len() as i32 - 1) as usize;
        self.select(order[next].clone(), cx);
    }

    pub fn focus_body(&mut self, cx: &mut Context<Self>) {
        self.body_focused = true;
        cx.notify();
    }

    /// gpui's scroll offset is negative as content moves up; clamping against `+max_offset.y` would pin the body at zero.
    pub fn scroll_body(&mut self, delta: i32, cx: &mut Context<Self>) {
        let step = crate::views::tokens::DIFF_BODY_LINE_H * delta as f32;
        let base = self.base_scroll();
        let mut offset = base.offset();
        offset.y = (offset.y - gpui::px(step))
            .max(-base.max_offset().y)
            .min(gpui::px(0.0));
        base.set_offset(offset);
        cx.notify();
    }

    /// The only way the view should read [`Self::pan_x`] — clamped to what the layout can show.
    pub fn split_pan(&self, left_content_w: f32, right_content_w: f32, half_w: f32) -> f32 {
        render_rows::clamp_split_pan(self.pan_x, left_content_w, right_content_w, half_w)
    }
    /// Keyboard Left/Right while the body is focused is deliberately left unwired here.
    pub fn pan_split(
        &mut self,
        delta_x: f32,
        left_content_w: f32,
        right_content_w: f32,
        half_w: f32,
        cx: &mut Context<Self>,
    ) {
        let next = render_rows::clamp_split_pan(
            self.split_pan(left_content_w, right_content_w, half_w) + delta_x,
            left_content_w,
            right_content_w,
            half_w,
        );
        if next == self.pan_x {
            return;
        }
        self.pan_x = next;
        cx.notify();
    }

    /// [`Self::scroll_body`] needs the real offset/extent underneath the `UniformListScrollHandle` wrapper.
    pub fn base_scroll(&self) -> gpui::ScrollHandle {
        self.body_scroll.0.borrow().base_handle.clone()
    }

    /// Persistence is the caller's — the click and key paths both write `SettingsState` before reaching here.
    pub fn set_mode(&mut self, mode: DiffMode, cx: &mut Context<Self>) {
        self.mode = mode;
        cx.notify();
    }
}

#[cfg(test)]
mod cache_tests {
    use super::*;

    #[gpui::test]
    fn late_working_patch_cannot_replace_a_refresh_or_its_failure(cx: &mut gpui::TestAppContext) {
        let state = cx.new(|_| DiffViewerState::fixture(Patch::Binary));
        state.update(cx, |state, cx| {
            let path = state.selected_path.clone().unwrap();
            let first = state.patch_generation;
            state.patch_generation += 1;
            let current = state.patch_generation;
            state.finish_patch(first, path.clone(), None, cx);
            assert!(!state.patch_failed);
            assert!(state.selected_patch().is_some());
            state.finish_patch(current, path.clone(), None, cx);
            assert!(state.patch_failed);
            assert!(state.selected_patch().is_none());
            let success = || Some((Patch::Binary, None, vec![]));
            state.finish_patch(first, path.clone(), success(), cx);
            assert!(state.patch_failed);
            assert!(state.selected_patch().is_none());
            state.patch_generation += 1;
            state.finish_patch(state.patch_generation, path, success(), cx);
            assert!(!state.patch_failed);
            assert!(state.selected_patch().is_some());
        });
    }

    #[test]
    fn patch_cache_keeps_recently_selected_files_and_bounds_browsing_history() {
        let mut order = VecDeque::new();
        for index in 0..PATCH_CACHE_ENTRIES {
            assert_eq!(
                touch_cached_path(&mut order, &format!("file-{index}")),
                None
            );
        }
        assert_eq!(touch_cached_path(&mut order, "file-0"), None);
        assert_eq!(
            touch_cached_path(&mut order, "next-file"),
            Some("file-1".to_string())
        );
        assert_eq!(order.len(), PATCH_CACHE_ENTRIES);
        assert_eq!(order.back().map(String::as_str), Some("next-file"));
        assert!(order.iter().any(|path| path == "file-0"));
        for index in 0..100 {
            let _ = touch_cached_path(&mut order, &format!("later-{index}"));
            assert_eq!(order.len(), PATCH_CACHE_ENTRIES);
        }
    }
}
