//! A client per paired computer. Selections are keyed by the pinned device key,
//! never a display name, project index or host path alone.
pub(crate) mod catalog;
mod files;
use super::*;
use crate::views::components;
pub(crate) use files::{home_files, FilesSource, RemoteFiles};
use gpui_component::menu::{DropdownMenu, PopupMenuItem};

#[derive(Default, Clone)]
struct Choice {
    target: Target,
    agent: String,
    model: Option<String>,
    settings: ModelSettings,
    checked: HashMap<String, Instant>,
    catalogs: HashMap<String, Result<std::rc::Rc<ModelCatalog>, String>>,
}
impl Choice {
    fn reconcile(&mut self, s: &State) {
        if s.generation.is_empty() {
            return;
        }
        if self.target.generation != s.generation {
            self.agent.clear();
            self.clear_catalogs()
        }
        if !s
            .checkouts
            .get(&self.target.project)
            .is_some_and(|rows| rows.iter().any(|(p, _)| p == &self.target.checkout))
        {
            self.catalogs.clear();
        }
        self.catalogs.retain(|k, _| s.agents.contains(k));
        self.target.generation = s.generation.clone();
        if self.target.project.is_empty() {
            if let Some(p) = s.projects.first() {
                self.project(p.clone())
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
                self.agent = s.agents.first().cloned().unwrap_or_default()
            }
        }
    }
    fn project(&mut self, p: String) {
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
        ensure!(
            s.projects.contains(&self.target.project),
            "Choose a shared project"
        );
        ensure!(
            s.checkouts
                .get(&self.target.project)
                .is_some_and(|v| v.iter().any(|(p, _)| p == &self.target.checkout)),
            "Choose an available worktree"
        );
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
            )
        }
        Ok(())
    }
}
pub(crate) struct Computers(pub Entity<Fleet>);
impl gpui::Global for Computers {}
pub(crate) struct Fleet {
    pub(super) clients: std::collections::BTreeMap<String, Entity<Machines>>,
    choices: HashMap<String, Choice>,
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
    Closed(Entity<Machines>),
    LaunchFailed(Entity<Machines>),
    Launched(Entity<Machines>),
    Open(Entity<Machines>),
    Diff(RemoteCheckout),
    Home,
    Local,
    LocalLaunch(RemoteCheckout, Op),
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
                            p.connect(key.clone(), routes, String::new(), w, cx)
                        });
                    }
                }
            }
            this.selected = Some(key);
            this.prepare_models(cx);
            this.note.clear();
            cx.emit(Navigate::Home);
            cx.notify()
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
/// Keep Home's launch controls and draft in place. Never promise a ready
/// destination for disconnected, view-only or incomplete selections.
pub(crate) fn home_heading(cx: &App) -> Option<gpui::Div> {
    let entity = fleet(cx)?;
    let fleet = entity.read(cx);
    let key = fleet.selected.as_ref()?;
    let name = fleet.name(key, cx);
    if let Some(label) = fleet
        .clients
        .get(key)
        .and_then(|p| p.read(cx).pending_label())
    {
        return Some(
            super::render::pairing_ui::guide(
                false,
                &name,
                "Your draft stays here until delivery is confirmed.",
            )
            .child(feedback::working("remote-home-request", label, cx)),
        );
    }
    // The local server also has a fleet key. Keep Home's standard heading
    // once any pending request feedback has cleared.
    if key == local::KEY {
        return None;
    }
    let (title, detail) = match fleet.ready(cx) {
        Ok(_) => (
            "Ready to work",
            format!("{name} is selected for your next session."),
        ),
        Err(_) => ("Remote computer", format!("{name} is selected.")),
    };
    Some(super::render::pairing_ui::guide(false, title, &detail))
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
            cx.observe_in(&service, window, |this, _, w, cx| this.sync(w, cx))
                .detach();
            Fleet {
                service,
                clients: Default::default(),
                choices: HashMap::new(),
                selected: local::enabled().then(|| local::KEY.to_owned()),
                note: String::new(),
            }
        });
        cx.set_global(Computers(fleet.clone()));
        let toast = runtime.read(cx).toast.clone();
        cx.subscribe(&fleet, move |_, _, event: &Attention, cx| {
            toast.update(cx, |t, cx| t.set_toast(event.0.clone(), cx))
        })
        .detach();
        sidebar.update(cx, |_, cx| {
            cx.observe(&fleet, |_, _, cx| cx.notify()).detach()
        });
        cx.subscribe_in(&fleet, window, |this, _, event: &Navigate, w, cx| {
            match event {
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
                        cx.notify()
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
            cx.notify()
        })
        .detach();
        fleet.update(cx, |f, cx| f.sync(window, cx));
    }
}
impl Fleet {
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
                p.disconnect(cx);
                cx.notify();
            });
            false
        });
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
                        cx.notify()
                    });
                }
                continue;
            }
            let panel = cx.new(|cx| Machines::new(self.service.clone(), false, w, cx));
            let id = key.clone();
            let mut last = None;
            cx.observe(&panel, move |this, panel, cx| {
                let client = panel.read(cx);
                let mut notices = Vec::new();
                if client.online {
                    let s = &client.state;
                    if let Some((generation, previous)) =
                        last.replace((s.generation.clone(), s.activity.clone()))
                    {
                        for (sid, title, _, _) in &s.sessions {
                            if generation == s.generation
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
                    this.choices
                        .entry(id.clone())
                        .or_default()
                        .reconcile(&client.state);
                    if this.selected.as_ref() == Some(&id) {
                        this.prepare_models(cx)
                    }
                }
                for n in notices {
                    cx.emit(n)
                }
                cx.notify()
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
        cx.notify()
    }
    fn name(&self, key: &str, cx: &App) -> String {
        if key == local::KEY {
            return "This computer".into();
        }
        let book = &self.service.read(cx).host.book;
        let label = book
            .names
            .get(key)
            .or_else(|| book.hosts.get(key).and_then(|v| v.first()))
            .cloned()
            .unwrap_or_else(|| "Removed computer".into());
        if book.names.values().filter(|n| **n == label).count() > 1 {
            format!("{} · {}", label, key.chars().take(6).collect::<String>())
        } else {
            label
        }
    }
    fn ready(&self, cx: &App) -> Result<(&Entity<Machines>, &Choice)> {
        let key = self.selected.as_ref().context("Choose a computer")?;
        let panel = self
            .clients
            .get(key)
            .context("Computer removed. Choose another computer.")?;
        let client = panel.read(cx);
        ensure!(client.online, "{} · {}", self.name(key, cx), client.status);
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
        let t = &self.choices.get(key)?.target;
        Some(format!(
            "{key}\0{}\0{}\0{}",
            t.generation, t.project, t.checkout
        ))
    }
    pub(crate) fn submit(
        &mut self,
        draft: RemoteDraft,
        open: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A repeated keyboard submission must not leave a stale busy error.
        if self
            .selected
            .as_ref()
            .and_then(|k| self.clients.get(k))
            .is_some_and(|panel| panel.read(cx).draft.is_some())
        {
            return;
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
                p.checkout_open = false;
                p.files_open = false;
                p.remember(cx);
                let snapshot = choice.snapshot(&p.key);
                let agent = match choice.agent.as_str() {
                    "Claude" | "Claude Code" => grove_core::agent::Agent::Claude,
                    "OpenCode" => grove_core::agent::Agent::OpenCode,
                    _ => grove_core::agent::Agent::Codex,
                };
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
                p.send_draft(
                    draft,
                    Op::Start {
                        agent: choice.agent,
                        model: choice.model,
                        settings: choice.settings,
                        prompt,
                    },
                )?;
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
        self.note = result.err().map(|e| e.to_string()).unwrap_or_default();
        cx.notify()
    }
}
#[derive(Clone)]
enum Pick {
    Computer(Option<String>),
    Project(String),
    Tree(String),
    Manage,
    Retry,
    Checkout,
}
fn picker_trigger(
    id: &'static str,
    glyph: &'static str,
    label: String,
    w: &Window,
    cx: &App,
) -> gpui_component::button::Button {
    components::dense_disclosure_action(id, label.clone(), w, cx)
        .icon_only()
        .max_w(rpx(MODAL_W_SM))
        .child(icon(glyph, ICON_SM, c::FG_DIM()))
        .child(
            div()
                .min_w_0()
                .max_w(rpx(MODAL_W_MD / 2.))
                .truncate()
                .child(label),
        )
        .child(icon("chev-down", ICON_SM, c::FG_DIM()))
}

fn picker(
    id: &'static str,
    glyph: &'static str,
    label: String,
    items: Vec<(String, Pick, bool)>,
    w: &mut Window,
    cx: &mut App,
) -> gpui::AnyElement {
    let hub = fleet(cx).unwrap();
    let key = hub.read(cx).selected.clone();
    picker_trigger(id, glyph, label, w, cx)
        .dropdown_menu(move |menu, w, _| {
            let mut menu =
                components::dropdown_menu(menu, w).check_side(gpui_component::Side::Right);
            for (label, action, checked) in &items {
                let (hub, action, key) = (hub.clone(), action.clone(), key.clone());
                let mark = match &action {
                    Pick::Manage => "cog",
                    Pick::Checkout => "panel-right",
                    Pick::Retry => "refresh",
                    _ => glyph,
                };
                menu = menu.item(
                    PopupMenuItem::new(label.clone())
                        .icon(gpui_component::Icon::default().path(format!("icons/{mark}.svg")))
                        .checked(*checked)
                        .on_click(move |_, w, cx| {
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
                                    action => {
                                        let Some(k) = key.as_ref() else { return };
                                        let choice = this.choices.entry(k.clone()).or_default();
                                        match action {
                                            Pick::Project(p) => {
                                                choice.project(p);
                                                if let Some(panel) = this.clients.get(k) {
                                                    choice.reconcile(&panel.read(cx).state);
                                                }
                                            }
                                            Pick::Tree(p) => {
                                                choice.target.checkout = p;
                                                choice.clear_catalogs()
                                            }
                                            Pick::Retry => {
                                                if let Some(panel) = this.clients.get(k) {
                                                    panel.update(cx, |p, cx| {
                                                        if !p.online {
                                                            let _ = p.action(Ui::Retry, w, cx);
                                                            cx.notify()
                                                        }
                                                    });
                                                }
                                            }
                                            Pick::Checkout => {
                                                if let Some(p) = this.clients.get(k) {
                                                    open_checkout(
                                                        p,
                                                        &choice.target,
                                                        Destination::Overview,
                                                        w,
                                                        cx,
                                                    );
                                                }
                                            }
                                            _ => (),
                                        }
                                    }
                                }
                                this.prepare_models(cx);
                                cx.notify()
                            });
                        }),
                );
            }
            menu.scrollable(false)
        })
        .into_any_element()
}
pub(crate) fn controls(w: &mut Window, cx: &mut App) -> Vec<gpui::AnyElement> {
    let Some(hub) = fleet(cx) else { return vec![] };
    let f = hub.read(cx);

    let key = f.selected.clone();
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
        pcs.push(("Reconnect now".into(), Pick::Retry, false))
    }
    pcs.push(("Connect or manage computers…".into(), Pick::Manage, false));
    let name = key
        .as_ref()
        .map_or_else(|| "This computer".to_owned(), |k| f.name(k, cx));
    let mut controls = vec![picker("computer-choice", "laptop", name, pcs, w, cx)];
    let Some(k) = key else { return controls };
    let f = hub.read(cx);
    let browsing = f.clients.get(&k).is_some_and(|p| {
        let p = p.read(cx);
        p.online && (p.pending.is_some() || p.draft.is_some())
    });
    let err = f
        .ready(cx)
        .err()
        .filter(|_| !browsing)
        .map(|e| e.to_string());
    let note = if !f.note.is_empty() {
        Some(f.note.clone())
    } else {
        err
    };
    if let (Some(panel), Some(choice)) = (f.clients.get(&k), f.choices.get(&k)) {
        let s = &panel.read(cx).state;
        let t = &choice.target;
        let projects = s
            .projects
            .iter()
            .map(|p| (p.clone(), Pick::Project(p.clone()), p == &t.project))
            .collect();
        let mut trees = vec![];
        let mut tree = "Select worktree".to_owned();
        for (path, branch) in s.checkouts.get(&t.project).into_iter().flatten() {
            let title = if branch.is_empty() {
                crate::paths::path_basename(path)
            } else {
                branch.clone()
            };
            if path == &t.checkout {
                tree = title.clone()
            }
            trees.push((title, Pick::Tree(path.clone()), path == &t.checkout));
        }
        if panel.read(cx).access == Access::Development {
            trees.push((
                "Manage checkout and worktrees…".into(),
                Pick::Checkout,
                false,
            ))
        }
        let project = crate::paths::path_basename(&t.project);
        controls.push(picker("remote-project", "folder", project, projects, w, cx));
        controls.push(
            div()
                .ml_auto()
                .child(picker("remote-tree", "git-branch", tree, trees, w, cx))
                .into_any_element(),
        );
    }
    if let Some(note) = note {
        controls.push(
            div()
                .text_color(c::FG_DIM())
                .text_size(rpx(TEXT_SMALL))
                .child(note)
                .into_any_element(),
        )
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
) {
    let opened = panel.update(cx, |p, cx| {
        if !p.online
            || p.state.generation != target.generation
            || !p.state.sessions.iter().any(|t| t.0 == target.session)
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
        hub.update(cx, |_, cx| cx.emit(Navigate::Open(panel.clone())))
    }
}

/// Only the pinned host and captured target can resolve a sidebar action.
/// A remote id must never enter the local session registry.
#[derive(Clone)]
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

    pub fn open(&self, window: &mut Window, cx: &mut App) {
        let Some(hub) = fleet(cx) else { return };
        let Some(panel) = hub.read(cx).clients.get(&self.key).cloned() else {
            return;
        };
        let client = panel.read(cx);
        if client.draft.as_ref().is_some_and(|d| {
            d.launch.is_some()
                && d.generation == self.target.generation
                && d.session.unwrap_or_default() == self.target.session
        }) {
            hub.update(cx, |_, cx| cx.emit(Navigate::Open(panel)));
            return;
        }
        open_target(&panel, &hub, &self.target, window, cx);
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
fn legacy_card(s: &State, sid: u64, title: &str, wt: &str, project: &str) -> SessionCard {
    use grove_core::{agent::Agent, storage::identity::ProjectIdentity};
    let mut parts = title.splitn(3, " · ");
    let name = parts.next().unwrap_or_default();
    let agent = match parts.next() {
        Some("Codex") => Agent::Codex,
        Some("Claude" | "Claude Code") => Agent::Claude,
        _ => Agent::Terminal,
    };
    let parsed = parts.next();
    SessionCard {
        project: if parsed.is_some() {
            name.to_owned()
        } else {
            crate::paths::path_basename(project)
        },
        identity: ProjectIdentity::for_path(project),
        title: parsed.unwrap_or(title).to_owned(),
        branch: crate::paths::path_basename(wt),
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
    let Some(hub) = fleet(cx) else {
        return Vec::new();
    };
    let f = hub.read(cx);
    let mut rows = Vec::new();
    for (key, panel) in &f.clients {
        let client = panel.read(cx);
        let s = &client.state;
        let computer = f.name(key, cx);
        let launch = client
            .draft
            .as_ref()
            .filter(|d| d.launch.is_some() && d.generation == s.generation);
        if let Some(d) = launch {
            if let Some((card, _)) = &d.launch {
                let mut target = client.target.clone();
                target.session = d.session.unwrap_or_default();
                let mut card = card.clone();
                if !client.online {
                    card.status = client.connection_label().into();
                }
                rows.push(RemoteRow {
                    can_finish: false,
                    destination: RemoteTarget {
                        key: key.clone(),
                        target,
                    },
                    selected: selected == Some(panel),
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
            if !client.online {
                card.status = client.connection_label().into();
            } else if client.closing(*sid) {
                card.status = "Closing".into();
            }
            rows.push(RemoteRow {
                can_finish: client.can_finish(*sid),
                destination: RemoteTarget {
                    key: key.clone(),
                    target: Target {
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
    #[test]
    fn provisional_title_uses_visible_text_and_handles_attachment_only_launches() {
        assert_eq!(launch_title("  Fix search\nmore context"), "Fix search");
        assert_eq!(launch_title(" "), "New session");
        assert_eq!(launch_title(&"界".repeat(101)).chars().count(), 100);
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
            .insert("Claude".into(), Ok(Default::default()));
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
        generation: state.generation.clone(),
        project: root.clone(),
        checkout: checkout.into(),
        ..Target::default()
    };
    let source = checkout_source(panel, &target, f.name(local::KEY, cx), false, cx)
        .map_err(anyhow::Error::msg)?;
    hub.update(cx, |_, cx| cx.emit(Navigate::LocalLaunch(source, op)));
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
        || (client.target.session != 0 && !client.checkout_open)
        || client.files_open
        || client.confirm.is_some()
    {
        return None;
    }
    let mut target = client.target.clone();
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
        return Err("Computer offline");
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

    fn read_page(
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
        async move {
            rx.await.map_err(|_| {
                "Couldn’t load remote checkout data. Check the connection and retry.".to_owned()
            })
        }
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

    /// Open the existing confirmation on the exact selected host. No process
    /// starts until the user confirms from that destination.
    pub(crate) fn review_launch(&self, script: Option<&str>, w: &mut Window, cx: &mut App) {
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
    pub(crate) fn git_actions(&self, w: &mut Window, cx: &mut App) {
        self.open(Destination::Git, w, cx);
    }

    pub(crate) fn browse(&self, query: Browse, w: &mut Window, cx: &mut App) {
        self.open(Destination::Browse(query), w, cx);
    }

    fn open(&self, destination: Destination, w: &mut Window, cx: &mut App) {
        if home_checkout(cx).as_ref() != Ok(self) {
            return;
        }
        let Some(hub) = fleet(cx) else { return };
        hub.update(cx, |_, cx| {
            open_checkout(&self.panel, &self.target, destination, w, cx)
        });
    }
}

enum Destination {
    Overview,
    Git,
    Browse(Browse),
}

fn open_checkout(
    panel: &Entity<Machines>,
    target: &Target,
    destination: Destination,
    w: &mut Window,
    cx: &mut Context<Fleet>,
) {
    let result = panel.update(cx, |p, cx| {
        ensure!(
            p.pending.is_none() && p.draft.is_none(),
            "Waiting for the computer"
        );
        match destination {
            Destination::Browse(query) => {
                p.action(Ui::OpenCheckoutBrowse(target.clone(), query), w, cx)?
            }
            Destination::Overview | Destination::Git => {
                ensure!(
                    p.confirm.is_none()
                        && p.access == Access::Development
                        && target.session == 0
                        && target.generation == p.state.generation
                        && p.state
                            .checkouts
                            .get(&target.project)
                            .is_some_and(|rows| rows.iter().any(|row| row.0 == target.checkout)),
                    "Choose an available checkout"
                );
                p.action(Ui::Select(target.clone()), w, cx)?;
                p.checkout_tool =
                    matches!(destination, Destination::Git).then_some(CheckoutTool::Git);
                // Status establishes the revision for Git actions. The shared
                // summary and viewer issue their own non-authorizing reads.
                p.send(Op::Repository(Repo::Status))?;
            }
        }
        cx.notify();
        Ok::<_, anyhow::Error>(())
    });
    match result {
        Ok(()) => cx.emit(Navigate::Open(panel.clone())),
        Err(error) => cx.emit(Attention(error.to_string())),
    }
}
