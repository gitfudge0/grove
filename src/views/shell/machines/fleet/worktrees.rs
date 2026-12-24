//! Project-scoped inventory for the computer selected in the Home composer.
use super::*;
use grove_core::diff::FileChange;
use std::rc::Rc;

mod actions;
mod render;
#[cfg(test)]
mod tests;

const SEARCH_HINT: &str = "Find a branch, project or folder";
const PROJECT_HINT: &str = "Find project";

#[derive(Clone, PartialEq, Eq, Hash)]
struct Tree {
    root: String,
    path: String,
    branch: String,
}

impl Tree {
    fn main(&self) -> bool {
        self.path == self.root
    }
    fn matches(&self, target: &Target) -> bool {
        self.root == target.project && self.path == target.checkout
    }
}

#[derive(Clone, PartialEq)]
struct ProjectGroup {
    root: String,
    name: String,
    trees: Vec<Tree>,
}

fn inventory(state: &State, current: &Target) -> Vec<ProjectGroup> {
    let mut projects = state
        .projects
        .iter()
        .map(|root| {
            let name = project_details(state, root).0;
            let mut trees = state
                .checkouts
                .get(root)
                .into_iter()
                .flatten()
                .map(|(path, branch)| Tree {
                    root: root.clone(),
                    path: path.clone(),
                    branch: if branch.is_empty() {
                        crate::paths::path_basename(path)
                    } else {
                        branch.clone()
                    },
                })
                .collect::<Vec<_>>();
            trees.sort_by_key(|t| (!t.matches(current), !t.main()));
            ProjectGroup {
                root: root.clone(),
                name,
                trees,
            }
        })
        .collect::<Vec<_>>();
    projects.sort_by_key(|p| p.root != current.project);
    projects
}

enum Sheet {
    Projects,
    Files(Tree, Rc<Vec<FileChange>>),
    Create(Tree),
    Remove(Tree),
}

pub(crate) struct Manager {
    key: String,
    epoch: u64,
    connection: u64,
    workspace: String,
    current: Target,
    projects: Vec<ProjectGroup>,
    selected: Option<String>,
    search: Entity<InputState>,
    filter: Entity<InputState>,
    short_hints: bool,
    name: Entity<InputState>,
    dialog_focus: FocusHandle,
    scroll: gpui::UniformListScrollHandle,
    sheet: Option<Sheet>,
    stats: HashMap<Tree, Option<Rc<Vec<FileChange>>>>,
    loading: Option<(Tree, gpui::Task<()>)>,
    review: Option<gpui::Task<()>>,
    revision: Option<String>,
    waiting: bool,
    notice: String,
}
impl Manager {
    pub(in crate::views::shell) fn sheet_open(&self) -> bool {
        self.sheet.is_some()
    }

    pub(super) fn new(
        key: String,
        panel: Entity<Machines>,
        current: Target,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&panel, |this, p, cx| {
            this.changed(p.read(cx));
            cx.notify();
        })
        .detach();
        let mut manager = Self::build(key, current, w, cx);
        let p = panel.read(cx);
        manager.epoch = p.epoch;
        manager.connection = p.connection;
        manager.workspace.clone_from(&p.state.workspace_identity);
        manager.projects = inventory(&p.state, &manager.current);
        manager
    }
    fn build(key: String, current: Target, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(w, cx).placeholder(SEARCH_HINT));
        let filter = cx.new(|cx| InputState::new(w, cx).placeholder(PROJECT_HINT));
        let name = cx.new(|cx| InputState::new(w, cx).placeholder("sidebar polish"));
        for (ix, field) in [&search, &filter, &name].into_iter().enumerate() {
            cx.subscribe(field, move |this, _, e: &InputEvent, cx| {
                if ix == 0 && matches!(e, InputEvent::Change) {
                    this.scroll = gpui::UniformListScrollHandle::default();
                }
                if matches!(e, InputEvent::Change | InputEvent::Focus | InputEvent::Blur) {
                    cx.notify();
                }
            })
            .detach();
        }
        search.read(cx).focus_handle(cx).focus(w, cx);

        Self {
            key,
            epoch: 0,
            connection: 0,
            workspace: String::new(),
            projects: vec![],
            current,
            dialog_focus: cx.focus_handle(),
            search,
            filter,
            short_hints: false,
            name,
            selected: None,
            scroll: gpui::UniformListScrollHandle::default(),
            sheet: None,
            stats: HashMap::default(),
            loading: None,
            review: None,
            revision: None,
            waiting: false,
            notice: String::new(),
        }
    }

    fn valid(&self, p: &Machines) -> bool {
        p.online
            && p.access == Access::Development
            && p.connection == self.connection
            && p.epoch == self.epoch
            && p.state.workspace_identity == self.workspace
            && p.state.generation == self.current.generation
            && !self.current.generation.is_empty()
    }

    fn panel(&self, cx: &App) -> Option<Entity<Machines>> {
        let f = fleet(cx)?;
        let f = f.read(cx);
        if f.selected.as_ref() != Some(&self.key) {
            return None;
        }
        f.clients
            .get(&self.key)
            .filter(|p| self.valid(p.read(cx)))
            .cloned()
    }

    fn changed(&mut self, p: &Machines) {
        if !self.valid(p) {
            self.loading = None;
            self.review = None;
            self.revision = None;
            self.waiting = false;
            self.sheet = None;
            self.projects.clear();
            self.stats.clear();
            self.notice =
                "Computer or workspace changed. Return to the composer and reopen Worktrees."
                    .into();

            return;
        }
        if self.waiting && p.pending.is_none() {
            self.waiting = false;
            self.notice.clone_from(&p.status);
            self.sheet = None;
            self.revision = None;
            self.stats.clear();
            self.loading = None;
        }
        let next = inventory(&p.state, &self.current);
        if next != self.projects {
            self.loading = None;
            self.stats
                .retain(|tree, _| next.iter().any(|g| g.trees.contains(tree)));
            self.projects = next;
            if self
                .selected
                .as_ref()
                .is_some_and(|root| !self.projects.iter().any(|g| g.root == *root))
            {
                self.selected = None;
            }
        }
    }

    fn target(&self, t: &Tree) -> Target {
        Target {
            local_workspace: self.current.local_workspace,
            project: t.root.clone(),
            checkout: t.path.clone(),
            generation: self.current.generation.clone(),
            ..Default::default()
        }
    }

    // Queue only one visible read at a time, so a large inventory cannot fill
    // the computer's command queue or keep reading rows after scrolling away.
    fn load(&mut self, t: &Tree, cx: &mut Context<Self>) {
        if self.loading.is_some()
            || self.stats.contains_key(t)
            || self.waiting
            || self.sheet.is_some()
        {
            return;
        }
        let Some(panel) = self.panel(cx) else { return };
        let p = panel.read(cx);
        if !p.state.history_support {
            self.stats.insert(t.clone(), None);
            return;
        }
        let Some(worker) = &p.worker else {
            self.stats.insert(t.clone(), None);
            return;
        };
        let (tx, rx) = futures::channel::oneshot::channel();
        if let Err(err) = worker.try_send((
            self.connection,
            client::Job::HomeBrowse(self.target(t), Browse::WorkingFiles, tx),
        )) {
            if matches!(err, mpsc::TrySendError::Disconnected(_)) {
                self.stats.insert(t.clone(), None);
            }
            return;
        }
        let tree = t.clone();
        let task = cx.spawn(async move |this, cx| {
            let result = rx
                .await
                .ok()
                .and_then(|page| serde_json::from_str::<Vec<FileChange>>(&page.text).ok())
                .map(Rc::new);
            let _ = this.update(cx, |s, cx| {
                s.loading = None;
                s.stats.insert(tree, result);
                cx.notify();
            });
        });
        self.loading = Some((t.clone(), task));
    }
}
