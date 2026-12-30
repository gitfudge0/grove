//! A client per paired computer. Selections are keyed by the pinned device key,
//! never a display name, project index or host path alone.
pub(crate) mod catalog;
mod files;
pub(crate) mod home_git;
mod local_workspace;
mod picker;
pub(super) mod registration;
mod scope;
pub(crate) mod worktrees;
use super::*;
use crate::views::components;
use crate::views::sidebar::dashboard::worktree_scope::{
    ScopePicker, ScopePickerEvent, ScopeTarget,
};
pub(crate) use files::{home_files, FilesSource, RemoteFiles};
use gpui_component::menu::{DropdownMenu, PopupMenuItem};
use grove_core::storage::identity::ProjectIdentity;
pub(crate) use local_workspace::{local_sessions, select_workspace, switcher_activity};

#[derive(Default, Clone)]
struct Choice {
    target: Target,
    roots: Vec<ScopeTarget>,
    agent: String,
    model: Option<String>,
    settings: ModelSettings,
    checked: HashMap<String, Instant>,
    catalogs: HashMap<String, Result<std::rc::Rc<ModelCatalog>, String>>,
}
impl Choice {
    fn selected_agent(&self) -> grove_core::agent::Agent {
        match self.agent.as_str() {
            "Claude" | "Claude Code" => grove_core::agent::Agent::Claude,
            "OpenCode" => grove_core::agent::Agent::OpenCode,
            _ => grove_core::agent::Agent::Codex,
        }
    }

    fn projectless(&self) -> bool {
        self.target.project.is_empty() && !self.target.checkout.is_empty()
    }

    fn available(&self, s: &State) -> bool {
        if self.target.project.is_empty() {
            self.projectless() && s.projectless_home.as_ref() == Some(&self.target.checkout)
        } else {
            s.projects.contains(&self.target.project)
                && s.checkouts
                    .get(&self.target.project)
                    .is_some_and(|rows| rows.iter().any(|(p, _)| p == &self.target.checkout))
        }
    }

    fn reconcile(&mut self, s: &State) {
        if s.generation.is_empty() {
            return;
        }
        if self.target.generation != s.generation {
            self.agent.clear();
            self.clear_catalogs();
        }
        if !self.available(s) {
            self.catalogs.clear();
        }
        self.catalogs.retain(|k, _| s.agents.contains(k));
        self.target.generation.clone_from(&s.generation);
        // A nonempty checkout with an empty project is an explicit host Home
        // choice. Never substitute a project if support or the home path changes.
        if self.target.project.is_empty() && self.target.checkout.is_empty() {
            if let Some(p) = s.projects.first() {
                self.project(p.clone());
            } else if let Some(home) = &s.projectless_home {
                self.target.checkout.clone_from(home);
            }
        }
        if self.agent.is_empty() {
            if let Some(default) = s.dashboard_models.get(&self.target.project) {
                self.agent = match default.provider {
                    grove_core::provider::Provider::Claude => "Claude",
                    grove_core::provider::Provider::Codex => "Codex",
                }
                .into();
                self.model = Some(default.model.clone());
            } else {
                self.agent = s.agents.first().cloned().unwrap_or_default();
            }
        }
    }
    fn project(&mut self, p: String) {
        self.roots.clear();
        self.agent.clear();
        self.target.project = p.clone();
        self.target.checkout = p;
        self.clear_catalogs();
    }
    fn validate(&self, s: &State) -> Result<()> {
        ensure!(
            self.target.generation == s.generation && !s.generation.is_empty(),
            "Waiting for this computer"
        );
        self.validate_scope(s)?;
        if !self.available(s) {
            anyhow::bail!(if self.projectless() {
                "No project is unavailable on this computer. Choose a destination."
            } else if !s.projects.contains(&self.target.project) {
                "Choose a shared project"
            } else {
                "Choose an available worktree"
            });
        }
        ensure!(
            s.agents.contains(&self.agent),
            "Choose an available agent on this computer"
        );
        ensure!(
            s.detailed_catalogs,
            "Update Grove on the other computer to choose models"
        );
        let catalog = self
            .catalogs
            .get(&self.agent)
            .context("Waiting for host models")?
            .as_ref()
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        if let Some(m) = &self.model {
            ensure!(
                catalog
                    .models
                    .iter()
                    .any(|v| v["model"].as_str() == Some(m)),
                "Choose an available model"
            );
        }
        Ok(())
    }
}
pub(crate) struct Computers(pub Entity<Fleet>);
impl gpui::Global for Computers {}
pub(crate) struct Fleet {
    pub(super) clients: std::collections::BTreeMap<String, Entity<Machines>>,
    pub(super) offline_since: HashMap<String, Instant>,
    choices: HashMap<String, Choice>,
    local_choices: HashMap<u64, Choice>,
    loading_local_models: bool,
    checkout_focus: FocusHandle,
    tree_picker: Option<Entity<picker::PickerView>>,
    scope_picker: Option<Entity<ScopePicker>>,
    registration: Option<Entity<registration::Registration>>,
    selected: Option<String>,
    pub(super) note: String,
    pub(super) service: Entity<Service>,
}
pub(super) fn launch_failed(panel: Entity<Machines>, cx: &mut App) {
    if let Some(hub) = fleet(cx) {
        hub.update(cx, |_, cx| cx.emit(Navigate::LaunchFailed(panel)));
    }
}
pub(super) fn session_closed(panel: Entity<Machines>, cx: &mut App) {
    if let Some(hub) = fleet(cx) {
        hub.update(cx, |_, cx| cx.emit(Navigate::Closed(panel)));
    }
}

pub(super) fn finish_error(key: &str, error: &str, cx: &mut App) {
    if let Some(hub) = fleet(cx) {
        hub.update(cx, |f, cx| {
            cx.emit(Attention(format!(
                "{} · Could not close session: {error}",
                f.name(key, cx)
            )));
        });
    }
}

enum Navigate {
    Worktrees(Option<Entity<worktrees::Manager>>),
    Closed(Entity<Machines>),
    LaunchFailed(Entity<Machines>),
    Launched(Entity<Machines>),
    Open(Entity<Machines>),
    Diff(RemoteCheckout),
    Home,
    Local,
    LocalLaunch(Box<RemoteCheckout>, Op),
    AddProject,
    Manage,
}
impl EventEmitter<Navigate> for Fleet {}
pub(super) fn use_computer(key: String, w: &mut Window, cx: &mut App) {
    if let Some(hub) = fleet(cx) {
        hub.update(cx, |this, cx| {
            // Explicit pairing may restore a revoked grant on identical routes.
            if let Some(panel) = this.clients.get(&key) {
                if panel.read(cx).phase == LinkPhase::Denied {
                    let routes = this.service.read(cx).host.book.hosts.get(&key).cloned();
                    if let Some(routes) = routes {
                        panel.update(cx, |p, cx| {
                            p.connect(key.clone(), routes, String::new(), w, cx);
                        });
                    }
                }
            }
            this.selected = Some(key);
            this.prepare_models(cx);
            this.note.clear();
            cx.emit(Navigate::Home);
            cx.notify();
        });
    }
}
/// Navigation can precede the selected workspace's checkout inventory.
/// Hold the requested checkout until the scoped response arrives.
pub(crate) fn use_local_checkout(root: &str, path: &str, cx: &mut App) {
    if !local::enabled() {
        return;
    }
    if let Some(hub) = fleet(cx) {
        hub.update(cx, |this, cx| {
            this.choose_checkout(local::KEY, root, path, cx);
        });
    }
}

pub(crate) fn return_local(cx: &mut App) {
    if let Some(hub) = fleet(cx) {
        hub.update(cx, |_, cx| cx.emit(Navigate::Local));
    }
}
pub(crate) fn fleet(cx: &App) -> Option<Entity<Fleet>> {
    cx.try_global::<Computers>().map(|v| v.0.clone())
}

pub(crate) fn home_pending_label(cx: &App) -> Option<&'static str> {
    let hub = fleet(cx)?;
    let fleet = hub.read(cx);
    fleet
        .clients
        .get(fleet.selected.as_ref()?)?
        .read(cx)
        .pending_label()
}

pub(crate) fn has_unsent_input(cx: &App) -> bool {
    fleet(cx).is_some_and(|fleet| {
        fleet.read(cx).clients.values().any(|client| {
            let client = client.read(cx);
            client.draft.is_some()
                || client.pending.as_ref().is_some_and(|op| !op.passive())
                || client.conversations.values().any(|conversation| {
                    conversation.view.read(cx).has_unsent_input(cx)
                        || !conversation.side_chat.input.read(cx).value().is_empty()
                })
        })
    })
}

pub(crate) fn projectless_home(cx: &App) -> bool {
    fleet(cx).is_some_and(|hub| {
        let f = hub.read(cx);
        f.selected
            .as_ref()
            .and_then(|key| f.choices.get(key))
            .is_some_and(Choice::projectless)
    })
}

pub(crate) fn remote(cx: &App) -> bool {
    fleet(cx).is_some_and(|f| f.read(cx).selected.is_some())
}

impl Shell {
    pub(in crate::views::shell) fn init_computers(
        runtime: &Entity<Runtime>,
        sidebar: &Entity<crate::views::sidebar::Sidebar>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Ok(host) = Host::load() else { return };
        let service = cx.new(|cx| Service::new(host, runtime.clone(), cx));
        let fleet = cx.new(|cx: &mut Context<Fleet>| {
            cx.observe_global_in::<crate::settings::SettingsState>(window, |this, w, cx| {
                this.sync_local_workspace(w, cx);
            })
            .detach();
            cx.observe_in(&service, window, |this, _, w, cx| this.sync(w, cx))
                .detach();
            Fleet {
                service,
                clients: std::collections::BTreeMap::default(),
                offline_since: HashMap::new(),
                choices: HashMap::new(),
                local_choices: HashMap::new(),
                loading_local_models: false,
                checkout_focus: cx.focus_handle(),
                tree_picker: None,
                scope_picker: None,
                registration: None,
                selected: local::enabled().then(|| local::KEY.to_owned()),
                note: String::new(),
            }
        });
        cx.set_global(Computers(fleet.clone()));
        let toast = runtime.read(cx).toast.clone();
        cx.subscribe(&fleet, move |_, _, event: &Attention, cx| {
            toast.update(cx, |t, cx| t.set_toast(event.0.clone(), cx));
        })
        .detach();
        sidebar.update(cx, |_, cx| {
            cx.observe(&fleet, |_, _, cx| cx.notify()).detach();
        });
        cx.subscribe_in(&fleet, window, |this, _, event: &Navigate, w, cx| {
            match event {
                Navigate::Worktrees(page) => {
                    this.worktrees.clone_from(page);
                    cx.notify();
                    return;
                }
                Navigate::Closed(panel) => {
                    if this.sidebar.read(cx).connected.as_ref() == Some(panel)
                        && panel.read(cx).target.session == 0
                    {
                        this.sidebar.update(cx, |s, cx| {
                            s.connected = None;
                            s.open_landing_page(w, cx);
                            cx.notify();
                        });
                    }
                }
                Navigate::LaunchFailed(panel) => {
                    if this.sidebar.read(cx).connected.as_ref() != Some(panel) {
                        return;
                    }
                    this.sidebar.update(cx, |s, cx| {
                        s.connected = None;
                        s.open_dashboard(w, cx);
                        cx.notify();
                    });
                }
                Navigate::Local => (),
                Navigate::AddProject => this
                    .sidebar
                    .update(cx, |s, cx| s.add_project_from_palette(w, cx)),
                Navigate::LocalLaunch(source, op) => {
                    source.present_launch(op.clone(), w, cx);
                }
                Navigate::Manage => this.open_machines(w, cx),
                Navigate::Launched(_) if !this.sidebar.read(cx).dashboard_visible() => return,
                Navigate::Open(panel) | Navigate::Launched(panel) => {
                    this.sidebar
                        .update(cx, |s, cx| s.present_remote(panel.clone(), cx));
                    this.machines_open = false;
                    panel.read(cx).focus.clone().focus(w, cx);
                }
                Navigate::Diff(source) => {
                    if !source.is_current(cx) {
                        return;
                    }
                    this.sidebar.update(cx, |s, cx| {
                        s.connected = None;
                        s.open_dashboard(w, cx);
                        s.sync_checkout_source(true, Some(source.clone()));
                        s.open_remote_diff(source, w, cx);
                    });
                    this.machines_open = false;
                    w.activate_window();
                }
                Navigate::Home => {
                    this.sidebar.update(cx, |s, cx| {
                        s.connected = None;
                        s.open_dashboard(w, cx);
                        cx.notify();
                    });
                    this.machines_open = false;
                    this.focus.focus(w, cx);
                }
            }
            if !this.machines_open {
                if let Some(panel) = &this.machines {
                    panel.update(cx, |p, _| {
                        if p.discovery.take().is_some() {
                            p.found.clear();
                            p.status.clear();
                            p.alternatives = false;
                        }
                    });
                }
            }
            cx.notify();
        })
        .detach();
        fleet.update(cx, |f, cx| f.sync(window, cx));
    }
}
impl Fleet {
    fn choose_checkout(&mut self, key: &str, root: &str, path: &str, cx: &mut Context<Self>) {
        let choice = self.choices.entry(key.to_owned()).or_default();
        choice.project(root.into());
        choice.target.checkout = path.into();
        if let Some(panel) = self.clients.get(key) {
            choice.reconcile(&panel.read(cx).state);
        }
        self.selected = Some(key.to_owned());
        self.note.clear();
        self.prepare_models(cx);
        cx.notify();
    }

    fn sync(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let mut hosts = self.service.read(cx).host.book.hosts.clone();
        if local::enabled() {
            hosts.insert(local::KEY.into(), vec![local::ROUTE.into()]);
        }
        self.clients.retain(|key, panel| {
            if hosts.contains_key(key) {
                return true;
            }
            panel.update(cx, |p, cx| {
                p.disconnect(w, cx);
                cx.notify();
            });
            false
        });
        self.offline_since.retain(|key, _| hosts.contains_key(key));
        self.choices.retain(|key, _| hosts.contains_key(key));
        for (key, routes) in hosts {
            if let Some(panel) = self.clients.get(&key) {
                let client = panel.read(cx);
                if client.phase != LinkPhase::Denied
                    && (client.key.is_empty() || client.routes != routes)
                {
                    panel.update(cx, |p, cx| {
                        if let Some(monitor) = &p.monitor {
                            monitor.update_routes(routes.clone());
                            p.routes = routes;
                        } else {
                            p.connect(key, routes, String::new(), w, cx);
                        }
                        cx.notify();
                    });
                }
                continue;
            }
            let panel = cx.new(|cx| Machines::new(self.service.clone(), false, w, cx));
            let id = key.clone();
            let mut last = None;
            cx.observe(&panel, move |this, panel, cx| {
                let client = panel.read(cx);
                // Record only a transition from an established session. A failed
                // startup attempt tells us nothing about the last successful link.
                if client.online || client.key.is_empty() || client.phase == LinkPhase::Denied {
                    this.offline_since.remove(&id);
                } else if last.is_some() && !this.offline_since.contains_key(&id) {
                    this.offline_since.insert(id.clone(), Instant::now());
                }
                let mut notices = Vec::new();
                if client.online && !client.awaiting_workspace() {
                    let s = &client.state;
                    if let Some((generation, workspace, previous)) = last.replace((
                        s.generation.clone(),
                        s.workspace_identity.clone(),
                        s.activity.clone(),
                    )) {
                        for (sid, title, _, _) in &s.sessions {
                            if generation == s.generation
                                && workspace == s.workspace_identity
                                && s.activity.get(sid) != previous.get(sid)
                                && s.activity.get(sid).is_some_and(|v| {
                                    matches!(v.as_str(), "Needs you" | "Failed" | "Done")
                                })
                            {
                                notices.push(Attention(format!(
                                    "{} · {} · {}",
                                    this.name(&id, cx),
                                    title,
                                    s.activity[sid]
                                )));
                            }
                        }
                    }
                    let choice = this.choices.entry(id.clone()).or_default();
                    choice.target.local_workspace = client.target.local_workspace;
                    choice.reconcile(&client.state);
                    if this.selected.as_ref() == Some(&id) {
                        this.prepare_models(cx);
                    }
                }
                for n in notices {
                    cx.emit(n);
                }
                cx.notify();
            })
            .detach();
            cx.subscribe(&panel, |_, _, _: &Back, cx| cx.emit(Navigate::Home))
                .detach();
            panel.update(cx, |p, cx| {
                p.managed = true;
                p.connect(key.clone(), routes, String::new(), w, cx);
            });
            self.clients.insert(key, panel);
        }
        cx.notify();
    }
    fn name(&self, key: &str, cx: &App) -> String {
        if key == local::KEY {
            return "This computer".into();
        }
        remote_name(&self.service.read(cx).host.book, key, "Removed computer")
    }
    fn ready(&self, cx: &App) -> Result<(&Entity<Machines>, &Choice)> {
        let key = self.selected.as_ref().context("Choose a computer")?;
        let panel = self
            .clients
            .get(key)
            .context("Computer removed. Choose another computer.")?;
        let client = panel.read(cx);
        ensure!(client.online, "{} · {}", self.name(key, cx), client.status);
        ensure!(!client.awaiting_workspace(), "Loading workspace…");
        ensure!(
            client.access >= Access::Agents,
            "View only. Request agent access on the other computer."
        );
        ensure!(client.pending.is_none(), "Waiting for the computer");
        ensure!(
            client.draft.is_none(),
            "Waiting for the first message on the other computer"
        );
        let choice = self.choices.get(key).context("Waiting for projects")?;
        ensure!(
            choice.roots.is_empty() || client.access == Access::Development,
            "Across worktrees requires Full access"
        );
        choice.validate(&client.state)?;
        Ok((panel, choice))
    }
    pub(crate) fn blocked(&self, cx: &App) -> bool {
        self.selected.is_some() && self.ready(cx).is_err()
    }
    pub(crate) fn sending_attachments(&self, id: gpui::EntityId, cx: &App) -> bool {
        self.selected
            .as_ref()
            .and_then(|key| self.clients.get(key))
            .is_some_and(|p| p.read(cx).sending_attachments(id))
    }
    pub(crate) fn attachment_destination(&self) -> Option<String> {
        let key = self.selected.as_ref()?;
        self.attachment_destination_for(key)
    }

    fn attachment_destination_for(&self, key: &str) -> Option<String> {
        let t = &self.choices.get(key)?.target;
        Some(format!(
            "{key}\0{}\0{:?}\0{}\0{}",
            t.generation, t.local_workspace, t.project, t.checkout
        ))
    }
    // Resolve a saved binding against the live inventory. Never treat the
    // machine key or paths embedded in a stale binding as a display name.
    fn attachment_computer(&self, key: Option<&str>, cx: &App) -> Option<String> {
        let Some(key) = key else {
            return (!local::enabled()).then(|| "This computer".to_owned());
        };
        let client = self.clients.get(key)?.read(cx);
        let choice = self.choices.get(key)?;
        if !client.online
            || client.awaiting_workspace()
            || client.access < Access::Agents
            || client.draft.is_some()
            || choice.target.generation.is_empty()
            || choice.target.generation != client.state.generation
            || !choice.available(&client.state)
            || (key != local::KEY && !self.service.read(cx).host.book.hosts.contains_key(key))
        {
            return None;
        }
        Some(self.name(key, cx))
    }

    pub(crate) fn attachment_computers(
        &self,
        source: Option<&str>,
        cx: &App,
    ) -> Option<(String, String)> {
        let origin = match source {
            Some(binding) => {
                let (key, _) = binding.split_once('\0')?;
                if self.attachment_destination_for(key)?.as_str() != binding {
                    return None;
                }
                Some(key)
            }
            None => None,
        };
        if origin == self.selected.as_deref() {
            return None;
        }
        let before = self.attachment_computer(origin, cx)?;
        let after = self.attachment_computer(self.selected.as_deref(), cx)?;
        (before != after).then_some((before, after))
    }

    pub(crate) fn restore_attachment_computer(
        &mut self,
        source: Option<&str>,
        expected: &(String, String),
        cx: &mut Context<Self>,
    ) {
        if self.attachment_computers(source, cx).as_ref() != Some(expected) {
            return;
        }
        self.selected =
            source.and_then(|binding| binding.split_once('\0').map(|(key, _)| key.to_owned()));
        self.note.clear();
        self.prepare_models(cx);
        cx.notify();
    }

    pub(crate) fn submit(
        &mut self,
        draft: RemoteDraft,
        open: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // A repeated keyboard submission must not leave a stale busy error.
        if self
            .selected
            .as_ref()
            .and_then(|k| self.clients.get(k))
            .is_some_and(|panel| panel.read(cx).draft.is_some())
        {
            return false;
        }
        let result = (|| -> Result<()> {
            let prompt = draft.prompt.clone();
            ensure!(
                !prompt.trim().is_empty() || !draft.selection.empty(),
                "Enter a prompt"
            );
            ensure!(
                !prompt.trim_start().starts_with('/'),
                "Local slash commands cannot run in a remote draft."
            );
            let (panel, choice) = self.ready(cx)?;
            let panel = panel.clone();
            let choice = choice.clone();
            panel.update(cx, |p, cx| {
                p.side_chat_open = false;
                p.checkout_open = true;
                p.checkout_width_override = false;
                p.files_open = false;
                p.remember(cx);
                let snapshot = choice.snapshot(&p.key);
                let settings = choice.launch_settings(&snapshot);
                let agent = choice.selected_agent();
                p.target = choice.target;
                p.restore(w, cx);
                p.state.text.clear();
                p.state.selected = 0;
                p.state.terminal = false;
                p.confirm = None;
                p.result = None;
                p.buffer.clear();
                p.state.approval = None;
                p.state.question = None;
                let submitted = p.send_draft(
                    draft,
                    Op::Start {
                        roots: choice.roots.into_iter().map(|t| t.path).collect(),
                        agent: choice.agent,
                        model: choice.model,
                        settings,
                        prompt,
                    },
                );
                // A launch changes the selected checkout even when it fails.
                // Only explicit navigation retargets the local monitor.
                if p.key == local::KEY {
                    p.select_local_target(&p.target);
                }
                submitted?;
                if let Some(draft) = &mut p.draft {
                    let mut card = legacy_card(
                        &p.state,
                        0,
                        "New session",
                        &p.target.checkout,
                        &p.target.project,
                    );
                    card.agent = agent;
                    card.title = launch_title(&draft.captured.text);
                    card.status = "Starting".into();
                    if let Some((_, branch)) =
                        p.state.checkouts.get(&p.target.project).and_then(|trees| {
                            trees
                                .iter()
                                .find(|(path, name)| path == &p.target.checkout && !name.is_empty())
                        })
                    {
                        card.branch.clone_from(branch);
                    }
                    let conversation = conversation::Conversation::launch(
                        snapshot,
                        &draft.captured,
                        &p.target,
                        &card,
                        w,
                        cx,
                    );
                    draft.launch = Some((card, conversation));
                    draft.cleared_on_home = !open;
                }
                cx.notify();
                Ok::<_, anyhow::Error>(())
            })?;
            // Navigate once at local acceptance. Late receipts only settle the draft.
            if open {
                cx.emit(Navigate::Launched(panel));
            }
            Ok(())
        })();
        let accepted = result.is_ok();
        self.note = result.err().map_or_default(|e| e.to_string());
        cx.notify();
        accepted
    }
}
#[derive(Clone)]
enum Pick {
    Computer(Option<String>),
    Project(String, ProjectIdentity),
    Home(String),
    Tree(String),
    Across,
    AddProject,
    Manage,
    Retry,
    Checkout,
}
fn project_details(state: &State, path: &str) -> (String, ProjectIdentity) {
    state.project_details.get(path).cloned().unwrap_or_else(|| {
        // Older hosts may use a different path separator than this computer.
        let name = path
            .trim_end_matches(['/', '\\'])
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(path);
        (name.to_owned(), ProjectIdentity::for_path(path))
    })
}

fn picker_trigger(
    id: &'static str,
    mark: impl IntoElement,
    label: String,
    w: &Window,
    cx: &App,
) -> gpui_component::button::Button {
    components::dense_disclosure_action(id, label.clone(), w, cx)
        .icon_only()
        .max_w(rpx(MODAL_W_SM))
        .child(mark)
        .child(
            div()
                .min_w_0()
                .max_w(rpx(MODAL_W_MD / 2.))
                .truncate()
                .child(label),
        )
        .child(icon("chev-down", ICON_SM, c::FG_DIM()))
}

struct Picker {
    id: &'static str,
    glyph: &'static str,
    label: String,
    items: Vec<(String, Pick, bool)>,
}

impl Picker {
    fn render(self, hub: Entity<Fleet>, w: &mut Window, cx: &App) -> gpui::AnyElement {
        let key = hub.read(cx).selected.clone();
        let mark = self
            .items
            .iter()
            .find_map(|(_, action, checked)| match action {
                Pick::Project(_, identity) if *checked => {
                    Some(components::project_symbol(*identity, ICON_SM).into_any_element())
                }
                _ => None,
            })
            .unwrap_or_else(|| icon(self.glyph, ICON_SM, c::FG_DIM()).into_any_element());
        let anchor = if self.id == "remote-tree" {
            gpui::Anchor::TopRight
        } else {
            gpui::Anchor::TopLeft
        };
        let button = picker_trigger(self.id, mark, self.label.clone(), w, cx).when(
            self.id == "remote-tree",
            |button| {
                button
                    .debug_selector(|| "remote-tree".into())
                    .with_focus_handle(hub.read(cx).checkout_focus.clone())
            },
        );
        if self.id == "remote-tree" {
            if let Some(k) = key.as_ref().filter(|k| {
                hub.read(cx).clients.get(*k).is_some_and(|panel| {
                    let p = panel.read(cx);
                    p.online && p.access == Access::Development && p.state.picker_support
                })
            }) {
                return picker::attach(button, hub.clone(), k.clone(), cx);
            }
        }
        button
            .dropdown_menu_with_anchor(anchor, move |menu, w, _| {
                let mut menu =
                    components::dropdown_menu(menu, w).check_side(gpui_component::Side::Right);
                if self.id == "remote-project" {
                    menu = components::project_menu(menu, w);
                }
                for item in self.rows(&hub, &key) {
                    menu = menu.item(item);
                }
                menu.scrollable(false)
            })
            .into_any_element()
    }

    fn rows(&self, hub: &Entity<Fleet>, key: &Option<String>) -> Vec<PopupMenuItem> {
        let mut rows = Vec::with_capacity(self.items.len());
        for (idx, (label, action, checked)) in self.items.iter().enumerate() {
            let (hub, action, key) = (hub.clone(), action.clone(), key.clone());
            let mark = match &action {
                Pick::Across => "across-worktrees",
                Pick::AddProject => "plus",
                Pick::Home(_) => "home",
                Pick::Manage => "cog",
                Pick::Checkout => "panel-right",
                Pick::Retry => "refresh",
                _ => self.glyph,
            };
            if idx > 0 && matches!(action, Pick::Across | Pick::AddProject) {
                rows.push(PopupMenuItem::separator());
            }
            let item = if let Pick::Project(_, identity) = &action {
                components::project_picker_item(label.clone(), *identity)
            } else {
                components::project_menu_action(label.clone(), mark)
            };
            let separate = matches!(action, Pick::Home(_))
                && self
                    .items
                    .get(idx + 1)
                    .is_some_and(|(_, action, _)| matches!(action, Pick::Project(..)));
            rows.push(item.checked(*checked).on_click(move |_, w, cx| {
                hub.update(cx, |this, cx| {
                    if this.selected != key {
                        return;
                    }
                    this.note.clear();
                    match action.clone() {
                        Pick::Computer(k) => {
                            this.selected = k;
                        }
                        Pick::Manage => cx.emit(Navigate::Manage),
                        Pick::Across => {
                            this.open_scope(w, cx);
                            return;
                        }
                        Pick::AddProject => {
                            if let Some(k) = key.as_deref() {
                                if k == local::KEY {
                                    cx.emit(Navigate::AddProject);
                                } else {
                                    this.open_registration(k, w, cx);
                                }
                            }
                            return;
                        }
                        action => {
                            let Some(k) = key.as_ref() else { return };
                            let choice = this.choices.entry(k.clone()).or_default();
                            match action {
                                Pick::Project(p, _) => {
                                    let Some(panel) = this.clients.get(k) else {
                                        return;
                                    };
                                    let state = &panel.read(cx).state;
                                    if !state.projects.contains(&p) {
                                        return;
                                    }
                                    choice.project(p);
                                    choice.reconcile(state);
                                }
                                Pick::Home(home) => {
                                    let Some(panel) = this.clients.get(k) else {
                                        return;
                                    };
                                    let state = &panel.read(cx).state;
                                    if state.projectless_home.as_ref() != Some(&home) {
                                        return;
                                    }
                                    choice.project(String::new());
                                    choice.target.checkout = home;
                                    choice.reconcile(state);
                                }
                                Pick::Tree(p) => {
                                    if !this
                                        .clients
                                        .get(k)
                                        .and_then(|panel| {
                                            panel
                                                .read(cx)
                                                .state
                                                .checkouts
                                                .get(&choice.target.project)
                                        })
                                        .is_some_and(|rows| {
                                            rows.iter().any(|(checkout, _)| *checkout == p)
                                        })
                                    {
                                        return;
                                    }
                                    choice.roots.clear();
                                    choice.target.checkout = p;
                                    choice.clear_catalogs();
                                }
                                Pick::Retry => {
                                    if let Some(panel) = this.clients.get(k) {
                                        panel.update(cx, |p, cx| {
                                            if !p.online {
                                                let _ = p.action(Ui::Retry, w, cx);
                                                cx.notify();
                                            }
                                        });
                                    }
                                }
                                Pick::Checkout => {
                                    if let Some(p) = this.clients.get(k) {
                                        let page = cx.new(|cx| {
                                            worktrees::Manager::new(
                                                k.clone(),
                                                p.clone(),
                                                choice.target.clone(),
                                                w,
                                                cx,
                                            )
                                        });
                                        cx.emit(Navigate::Worktrees(Some(page)));
                                        return;
                                    }
                                }
                                _ => (),
                            }
                        }
                    }
                    this.prepare_models(cx);
                    cx.notify();
                });
            }));
            if separate {
                rows.push(PopupMenuItem::separator());
            }
        }
        rows
    }
}

fn scope_label(n: usize) -> String {
    format!("{n} worktree{}", if n == 1 { "" } else { "s" })
}

fn destinations(k: &str, panel: &Machines, choice: &Choice) -> Vec<Picker> {
    let s = &panel.state;
    let t = &choice.target;
    let scoped = !choice.roots.is_empty();
    let mut projects = Vec::new();
    if let Some(home) = s.projectless_home.as_ref().filter(|path| !path.is_empty()) {
        projects.push((
            "No project".to_owned(),
            Pick::Home(home.clone()),
            choice.projectless() && &t.checkout == home,
        ));
    }
    projects.extend(s.projects.iter().map(|p| {
        let (name, identity) = project_details(s, p);
        (
            name,
            Pick::Project(p.clone(), identity),
            !scoped && p == &t.project,
        )
    }));
    if scope::show_scope_action(k, panel.access, s) && (!s.projects.is_empty() || scoped) {
        projects.push(("Across worktrees…".into(), Pick::Across, scoped));
    }
    if k == local::KEY || (s.project_registration && panel.access == Access::Development) {
        projects.push(("Add project".into(), Pick::AddProject, false));
    }
    let (project, glyph) = if scoped {
        (scope_label(choice.roots.len()), "across-worktrees")
    } else if choice.projectless() {
        ("No project".to_owned(), "home")
    } else if t.project.is_empty() {
        ("Select project".to_owned(), "folder")
    } else {
        (project_details(s, &t.project).0, "folder")
    };
    let mut specs = vec![Picker {
        id: "remote-project",
        glyph,
        label: project,
        items: projects,
    }];
    if !scoped && !t.project.is_empty() {
        let mut trees = vec![];
        let mut tree = "Select worktree".to_owned();
        for (path, branch) in s.checkouts.get(&t.project).into_iter().flatten() {
            let title = if branch.is_empty() {
                crate::paths::path_basename(path)
            } else {
                branch.clone()
            };
            if path == &t.checkout {
                tree.clone_from(&title);
            }
            trees.push((title, Pick::Tree(path.clone()), path == &t.checkout));
        }
        if panel.access == Access::Development {
            trees.push((
                "Manage checkout and worktrees…".into(),
                Pick::Checkout,
                false,
            ));
        }
        specs.push(Picker {
            id: "remote-tree",
            glyph: "git-branch",
            label: tree,
            items: trees,
        });
    }
    specs
}

impl Machines {
    pub(super) fn session_computer(&self, cx: &App) -> String {
        if self.key == local::KEY {
            return crate::views::session_pane::header::LOCAL_COMPUTER.into();
        }
        let fallback = if self.state.computer.is_empty() {
            "Remote computer"
        } else {
            &self.state.computer
        };
        remote_name(&self.service.read(cx).host.book, &self.key, fallback)
    }
}

fn remote_name(book: &crate::remote::Book, key: &str, fallback: &str) -> String {
    let label = book
        .label(key)
        .or_else(|| book.hosts.get(key).and_then(|v| v.first()))
        .cloned()
        .unwrap_or_else(|| fallback.to_owned());
    if book
        .hosts
        .keys()
        .filter(|k| book.label(k) == Some(&label))
        .count()
        > 1
    {
        format!("{} · {}", label, key.chars().take(6).collect::<String>())
    } else {
        label
    }
}

fn computer_picker(f: &Fleet, cx: &App) -> Picker {
    let key = &f.selected;
    let mut pcs = if local::enabled() {
        Vec::new()
    } else {
        vec![(
            format!("This computer · {}", computer_name()),
            Pick::Computer(None),
            key.is_none(),
        )]
    };
    for (k, p) in &f.clients {
        pcs.push((
            format!("{} · {}", f.name(k, cx), p.read(cx).connection_label()),
            Pick::Computer(Some(k.clone())),
            key.as_ref() == Some(k),
        ));
    }
    if key
        .as_ref()
        .and_then(|k| f.clients.get(k))
        .is_some_and(|p| !p.read(cx).online && p.read(cx).monitor.is_some())
    {
        let label = if key.as_deref() == Some(local::KEY) {
            "Retry local server"
        } else {
            "Reconnect now"
        };
        pcs.push((label.into(), Pick::Retry, false));
    }
    pcs.push(("Connect or manage computers…".into(), Pick::Manage, false));
    let name = key
        .as_ref()
        .map_or_else(|| "This computer".to_owned(), |k| f.name(k, cx));
    Picker {
        id: "computer-choice",
        glyph: "laptop",
        label: name,
        items: pcs,
    }
}

pub(crate) fn offline_notice(w: &mut Window, cx: &mut App) -> Option<gpui::Div> {
    use crate::views::status::{compact_notice, StatusKind};
    let hub = fleet(cx)?;
    let f = hub.read(cx);
    let key = f.selected.clone()?;
    let panel = f.clients.get(&key);
    let mut actions = Vec::new();
    let (kind, title, description) = if let Some(panel) = panel {
        let client = panel.read(cx);
        if client.online {
            return None;
        }
        if client.monitor.is_some() && client.phase == LinkPhase::Recovering {
            let panel = panel.clone();
            let hub = hub.clone();
            let expected = key.clone();
            let label = if key == local::KEY {
                "Retry local server"
            } else {
                "Reconnect"
            };
            actions.push(
                components::notice_action("home-reconnect", label, true, w, cx)
                    .debug_selector(|| "home-reconnect".into())
                    .on_click(move |_, w, cx| {
                        let f = hub.read(cx);
                        if f.selected.as_ref() != Some(&expected)
                            || f.clients.get(&expected) != Some(&panel)
                        {
                            return;
                        }
                        panel.update(cx, |p, cx| {
                            if !p.online && p.phase == LinkPhase::Recovering && p.monitor.is_some()
                            {
                                if let Err(error) = p.action(Ui::Retry, w, cx) {
                                    p.status = error.to_string();
                                }
                                cx.notify();
                            }
                        });
                    })
                    .into_any_element(),
            );
        }
        let name = f.name(&key, cx);
        let details = (!client.status.is_empty()
            && !matches!(
                client.status.as_str(),
                "Reconnecting…" | "Waiting for the local Grove server…"
            ))
        .then(|| client.status.clone());
        match client.phase {
            LinkPhase::Connecting | LinkPhase::Syncing => return None,
            LinkPhase::Recovering if key == local::KEY => (
                StatusKind::Failed,
                "Local server unavailable".into(),
                details,
            ),
            LinkPhase::Recovering => (StatusKind::Failed, format!("{name} is offline"), details),
            LinkPhase::Denied => (
                StatusKind::Failed,
                format!("Access denied on {name}"),
                details,
            ),
        }
    } else {
        (StatusKind::Failed, "Computer removed".into(), None)
    };
    let picker = computer_picker(f, cx);
    let selected = f.selected.clone();
    actions.push(
        components::notice_action("home-choose-computer", "Choose computer", false, w, cx)
            .debug_selector(|| "home-choose-computer".into())
            .dropdown_menu_with_anchor(gpui::Anchor::TopRight, move |menu, w, _| {
                let mut menu =
                    components::dropdown_menu(menu, w).check_side(gpui_component::Side::Right);
                for item in picker.rows(&hub, &selected) {
                    menu = menu.item(item);
                }
                menu.scrollable(false)
            })
            .into_any_element(),
    );
    Some(compact_notice(
        "home-offline",
        kind,
        title,
        description,
        actions,
        w,
        cx,
    ))
}

pub(crate) fn controls(w: &mut Window, cx: &mut App) -> Vec<gpui::AnyElement> {
    let Some(hub) = fleet(cx) else { return vec![] };
    let f = hub.read(cx);

    let key = f.selected.clone();
    let mut controls = vec![computer_picker(f, cx).render(hub.clone(), w, cx)];
    let Some(k) = key else { return controls };
    let f = hub.read(cx);
    let browsing = f.clients.get(&k).is_some_and(|p| {
        let p = p.read(cx);
        p.online
            && (p.awaiting_workspace()
                || p.pending.is_some()
                || p.draft.is_some()
                || (k == local::KEY && f.loading_local_models))
    });
    // Offline and removed computer notices have their own Home row.
    let in_tray = f.clients.get(&k).is_some_and(|p| {
        let p = p.read(cx);
        p.online || matches!(p.phase, LinkPhase::Connecting | LinkPhase::Syncing)
    });
    let err = f
        .ready(cx)
        .err()
        .filter(|_| !browsing && in_tray)
        .map(|e| e.to_string());
    let note = if !f.note.is_empty() {
        Some(f.note.clone())
    } else {
        err
    };
    if let (Some(panel), Some(choice)) = (f.clients.get(&k), f.choices.get(&k)) {
        for picker in destinations(&k, panel.read(cx), choice) {
            let right = picker.id == "remote-tree";
            let control = picker.render(hub.clone(), w, cx);
            controls.push(if right {
                div().ml_auto().child(control).into_any_element()
            } else {
                control
            });
        }
    }
    if let Some(form) = &f.registration {
        controls.push(gpui::deferred(form.clone()).into_any_element());
    }
    if let Some(picker) = &f.scope_picker {
        controls.push(gpui::deferred(picker.clone()).into_any_element());
    }
    if let Some(note) = note {
        controls.push(
            div()
                .text_color(c::FG_DIM())
                .text_size(rpx(TEXT_SMALL))
                .child(note)
                .into_any_element(),
        );
    }
    controls
}

struct Attention(String);
impl EventEmitter<Attention> for Fleet {}

// Remote rows carry the host identity and snapshot generation through the click.
fn open_target(
    panel: &Entity<Machines>,
    hub: &Entity<Fleet>,
    target: &Target,
    w: &mut Window,
    cx: &mut App,
) -> bool {
    let opened =
        panel.update(cx, |p, cx| {
            if !p.online
                || p.target.local_workspace != target.local_workspace
                || p.state.generation != target.generation
                || (!p.state.sessions.iter().any(|t| {
                    t.0 == target.session && t.2 == target.checkout && t.3 == target.project
                }) && !p.draft.as_ref().is_some_and(|d| d.matches_launch(target)))
            {
                return false;
            }
            let result = p.action(Ui::Select(target.clone()), w, cx);
            cx.notify();
            match result {
                Ok(()) => true,
                Err(e) => {
                    p.status = e.to_string();
                    false
                }
            }
        });
    if opened {
        hub.update(cx, |_, cx| cx.emit(Navigate::Open(panel.clone())));
    }
    opened
}

/// Only the pinned host and captured target can resolve a sidebar action.
/// A remote id must never enter the local session registry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RemoteTarget {
    pub key: String,
    pub target: Target,
}

impl RemoteTarget {
    pub fn finish(&self, cx: &mut App) {
        let Some(hub) = fleet(cx) else { return };
        let Some(panel) = hub.read(cx).clients.get(&self.key).cloned() else {
            return;
        };
        let result = panel.update(cx, |p, cx| -> Result<()> {
            ensure!(
                p.key == self.key
                    && p.state.generation == self.target.generation
                    && p.can_finish(self.target.session),
                "Session unavailable"
            );
            p.send_to(&self.target, Op::FinishSession)?;
            cx.notify();
            Ok(())
        });
        if let Err(e) = result {
            finish_error(&self.key, &e.to_string(), cx);
        }
    }

    pub fn open(&self, window: &mut Window, cx: &mut App) -> bool {
        let Some(hub) = fleet(cx) else { return false };
        let Some(panel) = hub.read(cx).clients.get(&self.key).cloned() else {
            return false;
        };
        open_target(&panel, &hub, &self.target, window, cx)
    }
}

impl Machines {
    fn can_finish(&self, id: u64) -> bool {
        self.online
            && self.access >= Access::Agents
            && self.pending.is_none()
            && self.draft.is_none()
            && self.state.finishable_sessions.contains(&id)
    }
}

pub(crate) struct RemoteRow {
    pub can_finish: bool,
    pub destination: RemoteTarget,
    pub computer: String,
    pub card: SessionCard,
    pub selected: bool,
    pub online: bool,
}

// Old hosts sent a combined title. Keep their rows navigable without letting
// display strings participate in session identity or dispatch.
pub(super) fn legacy_card(
    s: &State,
    sid: u64,
    title: &str,
    wt: &str,
    project: &str,
) -> SessionCard {
    use grove_core::agent::Agent;
    let mut parts = title.splitn(3, " · ");
    let name = parts.next().unwrap_or_default();
    let agent = match parts.next() {
        Some("Codex") => Agent::Codex,
        Some("Claude" | "Claude Code") => Agent::Claude,
        _ => Agent::Terminal,
    };
    let parsed = parts.next();
    SessionCard {
        project: if project.is_empty() {
            "No project".into()
        } else if parsed.is_some() {
            name.to_owned()
        } else {
            crate::paths::path_basename(project)
        },
        identity: ProjectIdentity::for_path(project),
        title: parsed.unwrap_or(title).to_owned(),
        branch: if project.is_empty() {
            String::new()
        } else {
            crate::paths::path_basename(wt)
        },
        status: s
            .activity
            .get(&sid)
            .cloned()
            .unwrap_or_else(|| "Terminal".into()),
        agent,
        tasks: None,
    }
}

fn launch_title(text: &str) -> String {
    let first = text.trim_start().lines().next().unwrap_or("New session");
    first.chars().take(100).collect()
}

pub(crate) fn session_rows(selected: Option<&Entity<Machines>>, cx: &App) -> Vec<RemoteRow> {
    collect_session_rows(selected, |_| true, cx)
}

/// The switcher already reads all local workspaces through the desktop adapter.
pub(in crate::views::shell) fn remote_session_rows(cx: &App) -> Vec<RemoteRow> {
    collect_session_rows(None, |key| key != local::KEY, cx)
}

fn collect_session_rows(
    selected: Option<&Entity<Machines>>,
    include: impl Fn(&str) -> bool,
    cx: &App,
) -> Vec<RemoteRow> {
    let Some(hub) = fleet(cx) else {
        return Vec::new();
    };
    let f = hub.read(cx);
    let mut rows = Vec::new();
    for (key, panel) in &f.clients {
        if !include(key) {
            continue;
        }
        let client = panel.read(cx);
        let s = &client.state;
        let computer = client.session_computer(cx);
        let launch = client.draft.as_ref().filter(|d| {
            d.launch.is_some()
                && d.generation == s.generation
                && d.source.local_workspace == client.target.local_workspace
        });
        if let Some(d) = launch {
            if let Some((card, _)) = &d.launch {
                let mut target = d.source.clone();
                target.session = d.session.unwrap_or_default();
                let mut card = card.clone();
                if !client.online && key != local::KEY {
                    card.status = client.connection_label().into();
                }
                rows.push(RemoteRow {
                    can_finish: false,
                    destination: RemoteTarget {
                        key: key.clone(),
                        target,
                    },
                    selected: selected == Some(panel) && client.active_launch().is_some(),
                    online: client.online,
                    computer: computer.clone(),
                    card,
                });
            }
        }
        for (sid, title, wt, project) in &s.sessions {
            if launch.and_then(|d| d.session) == Some(*sid) {
                continue;
            }
            let mut card = s
                .session_cards
                .get(sid)
                .cloned()
                .unwrap_or_else(|| legacy_card(s, *sid, title, wt, project));
            if !client.online && key != local::KEY {
                card.status = client.connection_label().into();
            } else if client.closing(*sid) {
                card.status = "Closing".into();
            }
            rows.push(RemoteRow {
                can_finish: client.can_finish(*sid),
                destination: RemoteTarget {
                    key: key.clone(),
                    target: Target {
                        local_workspace: client.target.local_workspace,
                        generation: s.generation.clone(),
                        session: *sid,
                        project: project.clone(),
                        checkout: wt.clone(),
                        ..Default::default()
                    },
                },
                selected: selected == Some(panel)
                    && client.target.generation == s.generation
                    && client.target.session == *sid,
                online: client.online,
                computer: computer.clone(),
                card,
            });
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[gpui::test]
    fn switcher_pins_remote_session_to_computer_and_generation(cx: &mut gpui::TestAppContext) {
        cx.update(crate::views::shell::tests::init);
        let (shell, cx) = cx.add_window_view(Shell::new);
        cx.run_until_parked();
        let [(first, first_jobs), (second, second_jobs)] = cx.update(|w, cx| {
            cx.global_mut::<crate::settings::SettingsState>()
                .store
                .workspaces
                .rename(1, "Studio")
                .unwrap();
            let hub = fleet(cx).unwrap();
            ["Office", "Studio"].map(|name| {
                let service = hub.read(cx).service.clone();
                let panel = cx.new(|cx| Machines::new(service, false, w, cx));
                let (worker, jobs) = mpsc::sync_channel(2);
                panel.update(cx, |p, _| {
                    p.key = name.into();
                    p.online = true;
                    p.worker = Some(worker);
                    p.state.computer = name.into();
                    p.state.generation = "g".into();
                    p.state.sessions.push((
                        7,
                        "Repo · Claude · Review".into(),
                        "/repo/topic".into(),
                        "/repo".into(),
                    ));
                });
                hub.update(cx, |f, _| {
                    f.clients.insert(name.into(), panel.clone());
                });
                (panel, jobs)
            })
        });
        cx.update(|w, cx| {
            shell.update(cx, |s, cx| {
                s.open_switcher(w, cx);
                assert_eq!(s.switcher_rows(cx).len(), 2);
                s.switcher_preview_workspace = Some(1);
                assert!(s.switcher_rows(cx).is_empty());
                s.switcher_preview_workspace = None;
                s.switcher_query = "Studio".into();
                let matches = s.switcher_rows(cx);
                assert_eq!(matches.len(), 2);
                assert_eq!(matches[0].context, "0 sessions");
                assert!(matches[1].context.contains("Studio"));
                s.switcher_input
                    .update(cx, |input, cx| input.replace_all("studio review", w, cx));
            })
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            let rows = shell.read(cx).switcher_rows(cx);
            assert_eq!(rows.len(), 1);
            assert!(rows[0].context.contains("Studio"));
            assert_eq!(rows[0].icon, "claude");
            second.update(cx, |p, _| p.state.generation = "restarted".into());
        });
        cx.simulate_keystrokes("enter");
        cx.update(|_, cx| {
            let s = shell.read(cx);
            assert!(s.switcher_open && s.switcher_error.is_some());
            assert!(first_jobs.try_recv().is_err() && second_jobs.try_recv().is_err());
            second.update(cx, |p, _| p.online = false);
        });
        cx.simulate_keystrokes("down enter");
        cx.update(|_, cx| {
            let s = shell.read(cx);
            assert!(s.switcher_open && s.switcher_error.is_some());
            assert!(second_jobs.try_recv().is_err());
            second.update(cx, |p, _| p.online = true);
        });
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        cx.update(|_, cx| {
            let s = shell.read(cx);
            assert!(!s.switcher_open);
            assert_eq!(s.sidebar.read(cx).connected.as_ref(), Some(&second));
            assert_eq!(first.read(cx).target.session, 0);
            assert!(first_jobs.try_recv().is_err());
            let (_, client::Job::Command(request)) = second_jobs.try_recv().unwrap() else {
                panic!("expected inspect")
            };
            assert!(matches!(request.op, Op::Inspect));
            assert_eq!(request.target.session, 7);
            assert_eq!(request.target.generation, "restarted");
            assert_eq!(request.target.checkout, "/repo/topic");
            assert_eq!(request.target.local_workspace, None);
        });
    }

    #[test]
    fn session_computer_follows_saved_names_and_distinguishes_duplicates() {
        let mut book = crate::remote::Book::default();
        let key = "abcdef123";
        assert_eq!(remote_name(&book, key, "Studio Mac"), "Studio Mac");
        for id in [key, "ghijkl456"] {
            book.hosts.insert(id.into(), vec!["address".into()]);
            book.names.insert(id.into(), "Studio Mac".into());
        }
        assert_eq!(remote_name(&book, key, "fallback"), "Studio Mac · abcdef");
        book.rename(key, "Office").unwrap();
        assert_eq!(remote_name(&book, key, "fallback"), "Office");
    }

    #[gpui::test]
    fn home_offline_notice_tracks_the_selected_computer(cx: &mut gpui::TestAppContext) {
        cx.update(crate::views::shell::tests::init);
        let (_shell, cx) = cx.add_window_view(Shell::new);
        cx.update(|w, cx| {
            let hub = fleet(cx).unwrap();
            let service = hub.read(cx).service.clone();
            let panel = cx.new(|cx| Machines::new(service, false, w, cx));
            panel.update(cx, |p, _| {
                p.key = "qa".into();
                p.online = false;
                p.phase = LinkPhase::Recovering;
                p.monitor = Some(client::Handle(std::sync::Arc::default()));
            });
            hub.update(cx, |f, _| {
                f.clients.insert("qa".into(), panel.clone());
                f.selected = Some("qa".into());
            });
            assert!(offline_notice(w, cx).is_some());
            // The same failure must not be appended to the destination controls.
            assert_eq!(controls(w, cx).len(), 1);
            panel.update(cx, |p, _| p.online = true);
            assert!(offline_notice(w, cx).is_none());
            panel.update(cx, |p, _| {
                p.online = false;
                p.phase = LinkPhase::Denied;
            });
            assert!(offline_notice(w, cx).is_some());
            hub.update(cx, |f, _| {
                f.selected = None;
            });
            assert!(offline_notice(w, cx).is_none());
        });
    }

    #[gpui::test]
    fn connected_home_leads_with_available_tools_and_rechecks_access(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(crate::views::shell::tests::init);
        let (shell, cx) = cx.add_window_view(Shell::new);
        cx.simulate_resize(gpui::size(gpui::px(1340.), gpui::px(900.)));
        let (tx, rx) = mpsc::sync_channel(8);
        let (hub, panel) = cx.update(|w, cx| {
            let hub = fleet(cx).unwrap();
            let service = hub.read(cx).service.clone();
            let panel = cx.new(|cx| Machines::new(service, false, w, cx));
            let target = Target {
                generation: "host".into(),
                project: "/repo".into(),
                checkout: "/repo".into(),
                ..Default::default()
            };
            panel.update(cx, |p, _| {
                p.key = "qa".into();
                p.managed = true;
                p.online = true;
                p.access = Access::Development;
                p.worker = Some(tx);
                p.state.generation.clone_from(&target.generation);
                p.state.parity = true;
                p.state.history_support = true;
                p.state.projects.push(target.project.clone());
                p.state.checkouts.insert(
                    target.project.clone(),
                    vec![(target.checkout.clone(), "main".into())],
                );
                p.state.project_scripts.insert(
                    target.project.clone(),
                    vec![("install".into(), "Install".into())],
                );
            });
            shell
                .read(cx)
                .sidebar
                .clone()
                .update(cx, |side, _| side.seed_contributions());
            hub.update(cx, |f, cx| {
                f.clients.insert("qa".into(), panel.clone());
                f.choices.insert(
                    "qa".into(),
                    Choice {
                        target,
                        ..Choice::default()
                    },
                );
                f.selected = Some("qa".into());
                cx.emit(Navigate::Home);
                cx.notify();
            });
            (hub, panel)
        });
        let draw = |cx: &mut gpui::VisualTestContext| {
            cx.run_until_parked();
            cx.update(|w, cx| {
                w.simulate_next_frame(cx);
                let _ = w.draw(cx);
            });
        };
        draw(cx);
        let pane = cx.debug_bounds("session-pane").unwrap();
        let mut bottom = cx.debug_bounds("session-pane-heading").unwrap().bottom();
        assert!(cx.debug_bounds("remote-home-files").is_none());
        for id in [
            "checkout-branch-history",
            "checkout-changes-heading",
            "remote-home-pr",
            "checkout-terminal",
            "remote-home-scripts-heading",
            "remote-script-action",
        ] {
            let row = cx
                .debug_bounds(id)
                .unwrap_or_else(|| panic!("missing {id}"));
            assert!(row.top() >= bottom, "{id} is out of order");
            bottom = row.bottom();
        }
        assert_eq!(
            cx.debug_bounds("commit-activity-footer").unwrap().bottom(),
            pane.bottom()
        );
        assert!(cx.debug_bounds("session-tab-files").is_some());
        assert!(cx.debug_bounds("dashboard-header").is_none());
        assert!(cx.debug_bounds("session-tab-session").is_none());
        let composer = cx
            .debug_bounds("codex-composer-input")
            .expect("Home composer");
        cx.simulate_click(composer.center(), gpui::Modifiers::default());
        cx.simulate_input("Keep this draft");
        draw(cx);
        let check_draft = |cx: &mut gpui::VisualTestContext| {
            cx.update(|_, cx| {
                let side = shell.read(cx).sidebar.read(cx);
                assert!(side.dashboard_visible());
                assert_eq!(
                    side.dashboard_draft_for_test(cx).as_deref(),
                    Some("Keep this draft")
                );
            });
        };
        check_draft(cx);
        // Enabling the host capability replaces the legacy summary in place.
        while rx.try_recv().is_ok() {}
        cx.update(|_, cx| {
            panel.update(cx, |p, _| p.state.home_git = true);
            hub.update(cx, |_, cx| cx.notify());
        });
        draw(cx);
        let status = |snapshot: &home_git::Snapshot| {
            let (_, client::Job::HomeBrowse(target, Browse::HomeStatus, reply)) =
                rx.try_recv().unwrap()
            else {
                panic!("expected Home status")
            };
            assert_eq!(target.session, 0);
            assert!(reply
                .send(CheckoutPage {
                    text: serde_json::to_string(snapshot).unwrap(),
                    ..Default::default()
                })
                .is_ok());
        };
        let path = "src/main.rs";
        let mut snapshot = home_git::Snapshot {
            revision: "one".into(),
            head: "tip".into(),
            files: vec![grove_core::diff::FileChange {
                path: path.into(),
                status: grove_core::diff::Status::Modified,
                added: 400,
                removed: 0,
            }],
            unstaged: vec![path.into()],
            upstream: Some("origin/main".into()),
            ..Default::default()
        };
        for i in 1..30 {
            let mut file = snapshot.files[0].clone();
            file.path = format!("src/peer-{i}.rs");
            file.added = 1;
            snapshot.files.push(file);
        }
        status(&snapshot);
        draw(cx);
        let click = |id: &'static str, cx: &mut gpui::VisualTestContext| {
            let center = cx
                .debug_bounds(id)
                .unwrap_or_else(|| panic!("missing {id}"))
                .center();
            cx.simulate_click(center, gpui::Modifiers::default());
            draw(cx);
        };
        let (_, client::Job::HomeBrowse(_, Browse::PullRequest, reply)) = rx.try_recv().unwrap()
        else {
            panic!("expected attached PR lookup")
        };
        assert!(reply
            .send(CheckoutPage {
                pull_request: Some((42, "Open".into())),
                text: "#42 Keep SIP connections alive".into(),
                ..Default::default()
            })
            .is_ok());
        draw(cx);
        click("home-pr", cx);
        click("home-pr", cx);
        click("home-filter", cx);
        cx.simulate_input("main.rs");
        draw(cx);
        assert!(cx.debug_bounds("changes-file-src/peer-1.rs").is_none());
        cx.simulate_keystrokes("down right");
        draw(cx);
        let patch = || {
            let (_, client::Job::HomeBrowse(_, Browse::WorkingPatch(file), reply)) =
                rx.try_recv().unwrap()
            else {
                panic!("expected a working diff")
            };
            assert_eq!(file, path);
            assert!(reply
                .send(CheckoutPage {
                    text: serde_json::to_string(&grove_core::diff::Patch::TooLarge {
                        added: 400,
                        removed: 0
                    })
                    .unwrap(),
                    ..Default::default()
                })
                .is_ok());
        };
        patch();
        draw(cx);
        assert!(cx.debug_bounds("home-inline-diff").is_some());
        click("changes-stage-src/main.rs", cx);
        let (_, client::Job::Picker(request, reply)) = rx.try_recv().unwrap() else {
            panic!("expected direct staging")
        };
        assert_eq!(request.target.checkout, "/repo");
        assert_eq!(request.target.revision, "one");
        assert!(
            matches!(request.op, Op::Repository(Repo::Edit(Edit::Files {paths, staged:false})) if paths==[path])
        );
        assert!(reply.send(Response::Done("staged".into())).is_ok());
        draw(cx);
        snapshot.revision = "two".into();
        snapshot.staged = std::mem::take(&mut snapshot.unstaged);
        status(&snapshot);
        draw(cx);
        patch();
        draw(cx);
        for id in ["home-inline-diff", "home-commit", "checkout-terminal"] {
            assert!(cx.debug_bounds(id).is_some(), "missing {id} after staging");
        }
        check_draft(cx);
        let list = cx.debug_bounds("changed-files").unwrap();
        let commit = cx.debug_bounds("home-commit").unwrap();
        assert!(list.bottom() <= commit.top(), "commit overlaps file list");
        assert!(
            commit.bottom() <= cx.debug_bounds("commit-activity-footer").unwrap().top(),
            "commit unreachable"
        );
        assert!(cx.debug_bounds("remote-home-git").is_none());
        assert!(rx.try_recv().is_err());
        cx.update(|_, cx| {
            panel.update(cx, |p, _| p.access = Access::Agents);
            hub.update(cx, |_, cx| cx.notify());
        });
        draw(cx);
        for id in [
            "remote-home-files",
            "home-inline-diff",
            "home-commit",
            "checkout-terminal",
            "remote-script-action",
            "session-tab-files",
            "checkout-branch-history",
        ] {
            assert!(
                cx.debug_bounds(id).is_none(),
                "stale {id} after access changed"
            );
        }
        assert!(cx.debug_bounds("dashboard-page").is_some());
        assert!(cx.debug_bounds("commit-activity-footer").is_some());
    }

    #[gpui::test]
    fn session_changes_survive_turns_but_not_checkout_switches(cx: &mut gpui::TestAppContext) {
        cx.update(crate::views::shell::tests::init);
        let (shell, cx) = cx.add_window_view(Shell::new);
        cx.simulate_resize(gpui::size(gpui::px(1340.), gpui::px(760.)));
        let (tx, rx) = mpsc::sync_channel(8);
        let panel = cx.update(|w, cx| {
            let service = fleet(cx).unwrap().read(cx).service.clone();
            let panel = cx.new(|cx| Machines::new(service, false, w, cx));
            panel.update(cx, |p, _| {
                p.online = true;
                p.managed = true;
                p.key = local::KEY.into();
                p.access = Access::Development;
                p.worker = Some(tx);
                p.checkout_open = true;
                p.target = Target {
                    generation: "host".into(),
                    session: 7,
                    project: "/repo".into(),
                    checkout: "/repo".into(),
                    ..Default::default()
                };
                p.state.generation.clone_from(&p.target.generation);
                p.state.selected = p.target.session;
                p.state.history_support = true;
                p.state.parity = true;
                p.state.projects.push(p.target.project.clone());
                p.state.checkouts.insert(
                    p.target.project.clone(),
                    vec![
                        ("/repo".into(), "main".into()),
                        ("/linked".into(), "fix".into()),
                    ],
                );
            });
            let sidebar = shell.read(cx).sidebar.clone();
            sidebar.update(cx, |s, cx| s.present_remote(panel.clone(), cx));
            panel
        });
        let draw = |cx: &mut gpui::VisualTestContext| {
            cx.run_until_parked();
            cx.update(|w, cx| {
                let _ = w.draw(cx);
            });
        };
        draw(cx);
        let (_, client::Job::HomeBrowse(target, Browse::WorkingFiles, reply)) =
            rx.try_recv().unwrap()
        else {
            panic!("expected the session checkout read");
        };
        assert_eq!(target.session, 7);
        assert_eq!(target.checkout, "/repo");
        assert!(cx
            .debug_bounds("session-spinner-phase-checkout-changes-0")
            .is_some());
        cx.update(|_, cx| {
            panel.update(cx, |p, cx| {
                p.target.turn = Some("first".into());
                cx.notify();
            });
        });
        draw(cx);
        assert!(
            rx.try_recv().is_err(),
            "starting a turn restarted the checkout read"
        );
        assert!(reply
            .send(CheckoutPage {
                text: r#"[{"path":"src/main.rs","status":"Modified","added":2,"removed":1}]"#
                    .into(),
                ..Default::default()
            })
            .is_ok());
        draw(cx);
        assert!(cx.debug_bounds("Code").is_some());
        cx.update(|_, cx| {
            panel.update(cx, |p, cx| {
                p.target.turn = None;
                cx.notify();
            });
        });
        draw(cx);
        assert!(
            cx.debug_bounds("Code").is_some(),
            "ending the turn lost the summary"
        );
        assert!(rx.try_recv().is_err());
        cx.update(|_, cx| {
            panel.update(cx, |p, cx| {
                p.target.checkout = "/linked".into();
                cx.notify();
            });
        });
        draw(cx);
        assert!(cx.debug_bounds("Code").is_none());
        assert!(cx
            .debug_bounds("session-spinner-phase-checkout-changes-0")
            .is_some());
        let (_, client::Job::HomeBrowse(target, Browse::WorkingFiles, _)) = rx.try_recv().unwrap()
        else {
            panic!("expected a new worktree read");
        };
        assert_eq!(target.checkout, "/linked");
    }

    #[test]
    fn provisional_title_uses_visible_text_and_handles_attachment_only_launches() {
        assert_eq!(launch_title("  Fix search\nmore context"), "Fix search");
        assert_eq!(launch_title(" "), "New session");
        assert_eq!(launch_title(&"界".repeat(101)).chars().count(), 100);
    }

    #[test]
    fn project_menu_respects_the_host_registration_and_legacy_path_separator() {
        let mut s = State::default();
        let path = r"C:\src\private\api";
        assert_eq!(project_details(&s, path).0, "api");
        let saved = (
            "Payments service".to_owned(),
            ProjectIdentity {
                symbol: 3,
                color: 1,
            },
        );
        s.project_details.insert(path.into(), saved.clone());
        assert_eq!(project_details(&s, path), saved);
    }

    #[test]
    fn projectless_home_requires_the_advertised_path_and_never_falls_back() {
        let mut s = State {
            generation: random(),
            detailed_catalogs: true,
            projectless_home: Some("/home/host".into()),
            agents: vec!["Codex".into()],
            ..Default::default()
        };
        let mut choice = Choice::default();
        choice.reconcile(&s);
        assert!(choice.projectless());
        choice
            .catalogs
            .insert("Codex".into(), Ok(std::rc::Rc::default()));
        s.projects.push("/repo".into());
        choice.reconcile(&s);
        choice.validate(&s).unwrap();
        for path in [None, Some("/elsewhere".into())] {
            s.projectless_home = path;
            choice.reconcile(&s);
            assert_eq!(choice.target.project, "");
            assert_eq!(choice.target.checkout, "/home/host");
            assert!(!choice.available(&s));
            assert!(choice.validate(&s).is_err());
        }
        choice.project("/repo".into());
        assert!(!choice.projectless());
    }

    #[test]
    fn remote_destination_never_falls_back_after_inventory_changes() {
        let mut s = State {
            generation: random(),
            detailed_catalogs: true,
            projects: vec!["main".into()],
            agents: vec!["Claude".into()],
            ..Default::default()
        };
        s.checkouts.insert(
            "main".into(),
            vec![
                ("main".into(), "main".into()),
                ("branch".into(), "feature".into()),
            ],
        );
        let mut choice = Choice::default();
        choice.reconcile(&s);
        choice
            .catalogs
            .insert("Claude".into(), Ok(std::rc::Rc::default()));
        choice.validate(&s).unwrap();
        choice.target.checkout = "branch".into();
        choice.model = Some("host-model".into());
        assert!(choice.validate(&s).is_err());
        let mut catalog = ModelCatalog::default();
        catalog
            .models
            .push(serde_json::json!({"model":"host-model"}));
        choice
            .catalogs
            .insert("Claude".into(), Ok(std::rc::Rc::new(catalog)));
        choice.validate(&s).unwrap();
        s.checkouts.get_mut("main").unwrap().pop();
        choice.reconcile(&s);
        assert!(choice.validate(&s).is_err());
        assert_eq!(choice.target.checkout, "branch");
        choice.project("main".into());
        assert!(choice.model.is_none());
        s.agents.clear();
        assert!(choice.validate(&s).is_err());
    }
}

#[cfg(all(test, target_os = "linux"))]
mod native_qa;

/// The client entity pins the computer even when two hosts share identical paths.
#[derive(Clone, PartialEq)]
pub(crate) struct RemoteCheckout {
    panel: Entity<Machines>,
    epoch: u64,
    connection: u64,
    target: Target,
    pub branch: String,
    connected: bool,
    pub history_support: bool,
    home_git: bool,
    pub computer: String,
}

/// A detached Computers window has no workspace sidebar. Hand off the
/// selected host checkout to the main window's native viewer.
pub(super) fn show_changes(key: &str, target: &Target, cx: &mut App) -> Result<()> {
    let hub = fleet(cx).context("Open the workspace to view changes")?;
    hub.update(cx, |f, cx| {
        let panel = f.clients.get(key).context("Computer unavailable")?;
        let mut target = target.clone();
        target.session = 0;
        target.revision.clear();
        let source = checkout_source(panel, &target, f.name(key, cx), false, cx)
            .map_err(anyhow::Error::msg)?;
        ensure!(
            source.history_support,
            "Update Grove on the other computer to view changes"
        );
        let choice = f.choices.entry(key.to_owned()).or_default();
        if choice.target.project != target.project {
            choice.project(target.project.clone());
        }
        if choice.target != target {
            choice.clear_catalogs();
            choice.roots.clear();
            choice.target = target;
        }
        f.selected = Some(key.to_owned());
        f.prepare_models(cx);
        cx.emit(Navigate::Diff(source));
        cx.notify();
        Ok(())
    })
}

/// A local action from a worktree row must never follow the Home machine picker.
/// Capture the exact connection, generation, project and checkout before emitting.
pub(crate) fn local_launch(
    checkout: &str,
    project: Option<&str>,
    op: Op,
    cx: &mut App,
) -> Result<()> {
    let hub = fleet(cx).context("Local server unavailable")?;
    let f = hub.read(cx);
    let panel = f
        .clients
        .get(local::KEY)
        .context("Local server unavailable")?;
    let state = &panel.read(cx).state;
    let mut matches = state.checkouts.iter().filter(|(root, trees)| {
        project.is_none_or(|p| p == root.as_str()) && trees.iter().any(|(path, _)| path == checkout)
    });
    let (root, _) = matches
        .next()
        .context("Wait for the local server to refresh this checkout")?;
    ensure!(matches.next().is_none(), "Choose an unambiguous checkout");
    let target = Target {
        local_workspace: panel.read(cx).target.local_workspace,
        generation: state.generation.clone(),
        project: root.clone(),
        checkout: checkout.into(),
        ..Target::default()
    };
    let source = checkout_source(panel, &target, f.name(local::KEY, cx), false, cx)
        .map_err(anyhow::Error::msg)?;
    hub.update(cx, |_, cx| {
        cx.emit(Navigate::LocalLaunch(Box::new(source), op));
    });
    Ok(())
}

pub(crate) fn home_checkout(cx: &App) -> Result<RemoteCheckout, &'static str> {
    let hub = fleet(cx).ok_or("Computer unavailable")?;
    let f = hub.read(cx);
    let key = f.selected.as_ref().ok_or("Choose a computer")?;
    let panel = f.clients.get(key).ok_or("Computer unavailable")?;
    let target = &f.choices.get(key).ok_or("Waiting for projects")?.target;
    checkout_source(panel, target, f.name(key, cx), false, cx)
}

pub(crate) fn connected_checkout(panel: &Entity<Machines>, cx: &App) -> Option<RemoteCheckout> {
    let client = panel.read(cx);
    if !client.state.history_support
        || client.target.session != client.state.selected
        || (client.target.session != 0 && !client.checkout_visible())
        || client.files_open
        || client.confirm.is_some()
    {
        return None;
    }
    let mut target = client.target.clone();
    // Agent turns and Git write preconditions can change while a passive read
    // is pending. Neither changes which session and worktree own its result.
    target.turn = None;
    target.revision.clear();
    checkout_source(panel, &target, client.state.computer.clone(), true, cx).ok()
}

fn checkout_source(
    panel: &Entity<Machines>,
    target: &Target,
    computer: String,
    connected: bool,
    cx: &App,
) -> Result<RemoteCheckout, &'static str> {
    let client = panel.read(cx);
    if !client.online {
        return Err(client.unavailable_label());
    }
    if client.access != Access::Development {
        return Err("Full access required to browse this checkout");
    }
    if !client.state.parity {
        return Err("Update Grove on the other computer to browse this checkout");
    }
    let state = &client.state;
    if state.generation.is_empty()
        || state.generation != target.generation
        || !state.projects.contains(&target.project)
    {
        return Err("Choose a shared project");
    }
    let (_, branch) = state
        .checkouts
        .get(&target.project)
        .and_then(|rows| rows.iter().find(|(path, _)| path == &target.checkout))
        .ok_or("Choose an available worktree")?;
    Ok(RemoteCheckout {
        panel: panel.clone(),
        epoch: client.epoch,
        connection: client.connection,
        target: target.clone(),
        history_support: state.history_support,
        home_git: !connected && state.home_git,
        computer,
        connected,
        branch: if branch.is_empty() {
            crate::paths::path_basename(&target.checkout)
        } else {
            branch.clone()
        },
    })
}

impl RemoteCheckout {
    pub(crate) fn path(&self) -> &str {
        &self.target.checkout
    }

    pub(crate) fn is_current(&self, cx: &App) -> bool {
        let current = if self.connected {
            connected_checkout(&self.panel, cx)
        } else {
            home_checkout(cx).ok()
        };
        current.as_ref() == Some(self)
    }

    pub(crate) fn read<T: serde::de::DeserializeOwned>(
        &self,
        query: Browse,
        cx: &App,
    ) -> impl std::future::Future<Output = Result<T, String>> + use<T> {
        let page = self.read_page(query, cx);
        async move {
            serde_json::from_str(&page.await?.text)
                .map_err(|_| "Invalid remote checkout response.".to_owned())
        }
    }

    pub(crate) fn working_files(
        &self,
        cx: &App,
    ) -> impl std::future::Future<
        Output = Result<
            (
                Vec<grove_core::diff::FileChange>,
                grove_core::diff::ChangeClassifier,
            ),
            String,
        >,
    > + use<> {
        let page = self.read_page(Browse::WorkingFiles, cx);
        async move {
            let page = page.await?;
            let files = serde_json::from_str(&page.text)
                .map_err(|_| "Invalid remote checkout response.".to_owned())?;
            Ok((files, page.classifier.unwrap_or_default()))
        }
    }

    pub(crate) fn read_page(
        &self,
        query: Browse,
        cx: &App,
    ) -> impl std::future::Future<Output = Result<CheckoutPage, String>> + use<> {
        let (tx, rx) = futures::channel::oneshot::channel();
        if self.history_support && self.is_current(cx) {
            if let Some(worker) = &self.panel.read(cx).worker {
                let _ = worker.try_send((
                    self.connection,
                    client::Job::HomeBrowse(self.target.clone(), query, tx),
                ));
            }
        }
        let unavailable = if self.panel.read(cx).key == local::KEY {
            "Couldn’t load checkout data from the local server. Try again."
        } else {
            "Couldn’t load remote checkout data. Check the connection and retry."
        };
        async move { rx.await.map_err(|_| unavailable.to_owned()) }
    }

    pub(crate) fn scripts(&self, cx: &App) -> Vec<(String, String)> {
        self.panel
            .read(cx)
            .state
            .project_scripts
            .get(&self.target.project)
            .cloned()
            .unwrap_or_default()
    }

    /// Revalidate the selected host before opening a terminal or reviewing a script.
    pub(crate) fn launch_from_home(&self, script: Option<&str>, w: &mut Window, cx: &mut App) {
        if home_checkout(cx).as_ref() != Ok(self) {
            return;
        }
        let op = script.map_or_else(|| Op::Launch("Terminal".into()), |id| Op::Script(id.into()));
        self.present_launch(op, w, cx);
    }

    fn present_launch(&self, op: Op, w: &mut Window, cx: &mut App) {
        let Some(hub) = fleet(cx) else { return };
        let result = self.panel.update(cx, |p, cx| {
            ensure!(
                p.online
                    && p.epoch == self.epoch
                    && p.connection == self.connection
                    && p.state.generation == self.target.generation,
                "Connection changed. Select the checkout again."
            );
            ensure!(
                p.pending.is_none() && p.draft.is_none() && p.confirm.is_none(),
                "Waiting for the computer"
            );
            if let Op::Script(id) = &op {
                let scripts = p
                    .state
                    .project_scripts
                    .get(&self.target.project)
                    .context("Project scripts unavailable")?;
                ensure!(
                    scripts.iter().any(|(key, _)| key == id),
                    "Script unavailable"
                );
            }
            p.action(Ui::Select(self.target.clone()), w, cx)?;
            p.state.scripts = p
                .state
                .project_scripts
                .get(&self.target.project)
                .cloned()
                .unwrap_or_default();
            p.action(Ui::Call(op), w, cx)?;
            cx.notify();
            Ok::<_, anyhow::Error>(())
        });
        hub.update(cx, |_, cx| match result {
            Ok(()) => cx.emit(Navigate::Open(self.panel.clone())),
            Err(e) => cx.emit(Attention(e.to_string())),
        });
    }
    pub(crate) fn browse(&self, query: Browse, w: &mut Window, cx: &mut App) {
        if home_checkout(cx).as_ref() != Ok(self) {
            return;
        }
        let Some(hub) = fleet(cx) else { return };
        hub.update(cx, |_, cx| {
            open_checkout(&self.panel, &self.target, query, w, cx);
        });
    }
}

fn open_checkout(
    panel: &Entity<Machines>,
    target: &Target,
    query: Browse,
    w: &mut Window,
    cx: &mut Context<Fleet>,
) {
    let result = panel.update(cx, |p, cx| {
        ensure!(
            p.pending.is_none() && p.draft.is_none(),
            "Waiting for the computer"
        );
        p.action(Ui::OpenCheckoutBrowse(target.clone(), query), w, cx)?;
        cx.notify();
        Ok::<_, anyhow::Error>(())
    });
    match result {
        Ok(()) => cx.emit(Navigate::Open(panel.clone())),
        Err(error) => cx.emit(Attention(error.to_string())),
    }
}
