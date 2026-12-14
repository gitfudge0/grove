//! A client per paired computer. Selections are keyed by the pinned device key,
//! never a display name, project index or host path alone.
use super::*;
use crate::views::{components, status};
use gpui_component::menu::{DropdownMenu, PopupMenuItem};

#[derive(Default, Clone)]
struct Choice {
    target: Target,
    agent: String,
    model: Option<String>,
}
impl Choice {
    fn reconcile(&mut self, s: &State) {
        if s.generation.is_empty() {
            return;
        }
        self.target.generation = s.generation.clone();
        if self.target.project.is_empty() {
            if let Some(p) = s.projects.first() {
                self.project(p.clone())
            }
        }
        if self.agent.is_empty() {
            self.agent = s.agents.first().cloned().unwrap_or_default()
        }
    }
    fn project(&mut self, p: String) {
        self.target.project = p.clone();
        self.target.checkout = p;
        self.model = None;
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
        if let Some(m) = &self.model {
            ensure!(self.models(s).contains(m), "Choose an available model")
        }
        Ok(())
    }
    fn models(&self, s: &State) -> Vec<String> {
        s.models
            .get(&format!("{}:{}", self.agent, self.target.checkout))
            .cloned()
            .unwrap_or_default()
    }
}
pub(crate) struct Computers(pub Entity<Fleet>);
impl gpui::Global for Computers {}
pub(crate) struct Fleet {
    pub(super) clients: std::collections::BTreeMap<String, Entity<Machines>>,
    choices: HashMap<String, Choice>,
    selected: Option<String>,
    filter: Option<String>,
    pub(super) note: String,
    pub(super) service: Entity<Service>,
}
enum Navigate {
    Open(Entity<Machines>),
    Home,
    Local,
    Manage,
}
impl EventEmitter<Navigate> for Fleet {}
pub(super) fn use_computer(key: String, cx: &mut App) {
    if let Some(hub) = fleet(cx) {
        hub.update(cx, |this, cx| {
            this.selected = Some(key);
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
                selected: None,
                filter: None,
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
                Navigate::Local => (),
                Navigate::Manage => this.open_machines(w, cx),
                Navigate::Open(panel) => {
                    this.sidebar.update(cx, |s, cx| {
                        s.connected = Some(panel.clone());
                        cx.notify()
                    });
                    this.machines_open = false;
                    panel.read(cx).focus.clone().focus(w, cx);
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
            cx.notify()
        })
        .detach();
        fleet.update(cx, |f, cx| f.sync(window, cx));
    }
}
impl Fleet {
    fn sync(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let hosts = self.service.read(cx).host.book.hosts.clone();
        self.clients.retain(|key, _| hosts.contains_key(key));
        if self.filter.as_ref().is_some_and(|k| !hosts.contains_key(k)) {
            self.filter = None
        }
        for (key, routes) in hosts {
            if let Some(panel) = self.clients.get(&key) {
                let client = panel.read(cx);
                if client.pending.is_none() && (client.key.is_empty() || client.routes != routes) {
                    panel.update(cx, |p, cx| {
                        p.connect(key, routes, String::new(), w, cx);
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
                        .reconcile(&client.state)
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
    pub(crate) fn submit(
        &mut self,
        input: gpui::WeakEntity<InputState>,
        prompt: String,
        extra: bool,
        open: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let result = (|| -> Result<()> {
            ensure!(
                !extra,
                "Remove local attachments and references before sending to another computer."
            );
            ensure!(!prompt.trim().is_empty(), "Enter a prompt");
            ensure!(
                !prompt.trim_start().starts_with('/'),
                "Local slash commands cannot run in a remote draft."
            );
            let (panel, choice) = self.ready(cx)?;
            let panel = panel.clone();
            let choice = choice.clone();
            panel.update(cx, |p, cx| {
                p.checkout_open = false;
                p.launched = None;
                p.remember(cx);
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
                p.draft = Some(HomeDraft {
                    input,
                    text: prompt.clone(),
                    generation: p.target.generation.clone(),
                    session: None,
                });
                let result = p.send(Op::Start {
                    agent: choice.agent,
                    model: choice.model,
                    prompt,
                });
                if result.is_err() {
                    p.draft = None;
                }
                result
            })?;
            if open {
                cx.emit(Navigate::Open(panel));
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
    Agent(String),
    Model(Option<String>),
    Manage,
    Retry,
    Refresh,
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
                    Pick::Agent(name) if name == "Claude" => "claude",
                    Pick::Agent(_) => "codex",
                    Pick::Manage => "cog",
                    Pick::Checkout => "panel-right",
                    Pick::Retry | Pick::Refresh => "refresh",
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
                                            Pick::Project(p) => choice.project(p),
                                            Pick::Tree(p) => {
                                                choice.target.checkout = p;
                                                choice.model = None
                                            }
                                            Pick::Agent(a) => {
                                                choice.agent = a;
                                                choice.model = None
                                            }
                                            Pick::Refresh => {
                                                if let Some(p) = this.clients.get(k) {
                                                    let op = Op::Catalog {
                                                        agent: choice.agent.clone(),
                                                        project: choice.target.project.clone(),
                                                        checkout: choice.target.checkout.clone(),
                                                    };
                                                    p.update(cx, |p, cx| {
                                                        p.target.generation =
                                                            choice.target.generation.clone();
                                                        if let Err(e) = p.send(op) {
                                                            this.note = e.to_string()
                                                        }
                                                        cx.notify();
                                                    })
                                                }
                                            }
                                            Pick::Retry => {
                                                if let (Some(p), Some(routes)) = (
                                                    this.clients.get(k),
                                                    this.service
                                                        .read(cx)
                                                        .host
                                                        .book
                                                        .hosts
                                                        .get(k)
                                                        .cloned(),
                                                ) {
                                                    p.update(cx, |p, cx| {
                                                        if !p.online {
                                                            p.connect(
                                                                k.clone(),
                                                                routes,
                                                                String::new(),
                                                                w,
                                                                cx,
                                                            );
                                                            cx.notify()
                                                        }
                                                    });
                                                }
                                            }
                                            Pick::Model(m) => choice.model = m,
                                            Pick::Checkout => {
                                                if let Some(p) = this.clients.get(k) {
                                                    let target = choice.target.clone();
                                                    p.update(cx, |p, cx| {
                                                        if let Err(e) =
                                                            p.action(Ui::Select(target), w, cx)
                                                        {
                                                            p.status = e.to_string()
                                                        }
                                                        cx.notify()
                                                    });
                                                    cx.emit(Navigate::Open(p.clone()));
                                                }
                                            }
                                            _ => (),
                                        }
                                    }
                                }
                                cx.notify()
                            });
                        }),
                );
            }
            menu.scrollable(false)
        })
        .into_any_element()
}
pub(crate) fn controls(provider: bool, w: &mut Window, cx: &mut App) -> Vec<gpui::AnyElement> {
    let Some(hub) = fleet(cx) else { return vec![] };
    let f = hub.read(cx);

    let key = f.selected.clone();
    let mut pcs = vec![(
        format!("This computer · {}", computer_name()),
        Pick::Computer(None),
        key.is_none(),
    )];
    for (k, p) in &f.clients {
        pcs.push((
            format!(
                "{} · {}",
                f.name(k, cx),
                if p.read(cx).online {
                    "Online"
                } else {
                    "Offline"
                }
            ),
            Pick::Computer(Some(k.clone())),
            key.as_ref() == Some(k),
        ));
    }
    if key
        .as_ref()
        .and_then(|k| f.clients.get(k))
        .is_some_and(|p| !p.read(cx).online)
    {
        pcs.push(("Reconnect now".into(), Pick::Retry, false))
    }
    pcs.push(("Connect or manage computers…".into(), Pick::Manage, false));
    let name = key
        .as_ref()
        .map_or_else(|| "This computer".to_owned(), |k| f.name(k, cx));
    let mut controls = vec![picker("computer-choice", "laptop", name, pcs, w, cx)];
    let Some(k) = key else { return controls };
    if provider {
        controls.clear();
    }
    let f = hub.read(cx);
    let err = f.ready(cx).err().map(|e| e.to_string());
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
        let agents = s
            .agents
            .iter()
            .map(|a| (a.clone(), Pick::Agent(a.clone()), a == &choice.agent))
            .collect();
        let mut models = vec![(
            "Default".to_owned(),
            Pick::Model(None),
            choice.model.is_none(),
        )];
        models.extend(choice.models(s).into_iter().map(|m| {
            (
                m.clone(),
                Pick::Model(Some(m.clone())),
                choice.model.as_ref() == Some(&m),
            )
        }));
        models.push(("Refresh models from computer".into(), Pick::Refresh, false));
        let (agent, model, project) = (
            choice.agent.clone(),
            choice.model.clone().unwrap_or_else(|| "Default".into()),
            crate::paths::path_basename(&t.project),
        );
        if !provider {
            controls.push(picker("remote-project", "folder", project, projects, w, cx));
            controls.push(
                div()
                    .ml_auto()
                    .child(picker("remote-tree", "git-branch", tree, trees, w, cx))
                    .into_any_element(),
            );
        }
        if provider && !agent.is_empty() {
            controls.push(picker(
                "remote-agent",
                if agent == "Claude" { "claude" } else { "codex" },
                agent,
                agents,
                w,
                cx,
            ));
            controls.push(picker("remote-model", "cog", model, models, w, cx));
        }
    }
    if !provider {
        if let Some(panel) = hub.read(cx).clients.get(&k) {
            let client = panel.read(cx);
            if let Some((generation, sid)) = &client.launched {
                if let Some((_, _, wt, project)) = client.state.sessions.iter().find(|row| {
                    row.0 == *sid
                        && generation == &client.state.generation
                        && client.online
                        && hub.read(cx).choices.get(&k).is_some_and(|c| {
                            c.target.project == row.3 && c.target.checkout == row.2
                        })
                }) {
                    let target = Target {
                        generation: generation.clone(),
                        session: *sid,
                        checkout: wt.clone(),
                        project: project.clone(),
                        ..Default::default()
                    };
                    let panel = panel.clone();
                    let hub = hub.clone();
                    controls.push(
                        components::form_action("last-session", "Open session", false, w, cx)
                            .icon(gpui_component::Icon::default().path("icons/arrow-right.svg"))
                            .on_click(move |_, w, cx| open_target(&panel, &hub, &target, w, cx))
                            .into_any_element(),
                    );
                }
            }
        }
    }
    if let Some(note) = note.filter(|_| !provider) {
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

pub(crate) fn activity(home: bool, w: &Window, cx: &mut App) -> Option<gpui::AnyElement> {
    let hub = fleet(cx)?;
    let f = hub.read(cx);
    if f.clients.is_empty() {
        return None;
    }
    let mut list = div()
        .flex()
        .flex_col()
        .gap(rpx(SPACE_XS))
        .pt(rpx(SPACE_LG))
        .text_size(rpx(TEXT_SMALL));
    if home {
        let label = f
            .filter
            .as_ref()
            .map_or_else(|| "All connected computers".into(), |k| f.name(k, cx));
        let mut choices = vec![("All connected computers".to_owned(), None)];
        choices.extend(f.clients.keys().map(|k| (f.name(k, cx), Some(k.clone()))));
        let selected = f.filter.clone();
        let h = hub.clone();
        list = list.child(div().child(
            picker_trigger("activity-computers", "laptop", label, w, cx).dropdown_menu(
                move |menu, w, _| {
                    let mut menu =
                        components::dropdown_menu(menu, w).check_side(gpui_component::Side::Right);
                    for (name, key) in &choices {
                        let h = h.clone();
                        let key = key.clone();
                        menu = menu.item(
                            PopupMenuItem::new(name.clone())
                                .checked(key == selected)
                                .on_click(move |_, _, cx| {
                                    h.update(cx, |f, cx| {
                                        f.filter = key.clone();
                                        cx.notify()
                                    })
                                }),
                        )
                    }
                    menu
                },
            ),
        ));
    }
    for (key, panel) in &f.clients {
        if home && f.filter.as_ref().is_some_and(|v| v != key) {
            continue;
        }
        let client = panel.read(cx);
        let s = &client.state;
        let title = f.name(key, cx);
        let h = hub.clone();
        let p = panel.clone();
        let state = if !client.online {
            "Offline"
        } else if s.sessions.is_empty() {
            "No sessions"
        } else {
            "Online"
        };
        list = list.child(
            div()
                .id(gpui::SharedString::from(format!("host-{home}-{key}")))
                .cursor_pointer()
                .rounded(rpx(RADIUS_CONTROL))
                .px(rpx(SPACE_SM))
                .h(rpx(MENU_ROW_H))
                .flex()
                .items_center()
                .gap(rpx(SPACE_SM))
                .hover(|r| r.bg(c::BG_HOVER()))
                .child(icon("laptop", ICON_SM, c::FG_DIM()))
                .child(div().min_w_0().flex_1().truncate().child(title))
                .child(div().text_color(c::FG_DIM()).child(state))
                .on_click(move |_, _, cx| {
                    h.update(cx, |_, cx| {
                        cx.emit(if p.read(cx).key.is_empty() {
                            Navigate::Manage
                        } else {
                            Navigate::Open(p.clone())
                        })
                    })
                }),
        );
        let mut rows = s.sessions.iter().collect::<Vec<_>>();
        rows.sort_by_key(|(sid, _, _, project)| {
            (
                project.as_str(),
                !s.activity.get(sid).is_some_and(|v| v == "Needs you"),
            )
        });
        let mut group = None;
        for (sid, title, wt, project) in rows {
            if group != Some(project) {
                group = Some(project);
                list = list.child(
                    div()
                        .px(rpx(SPACE_SM))
                        .pt(rpx(SPACE_MD))
                        .text_size(rpx(TEXT_SMALL))
                        .text_color(c::FG_DIM())
                        .child(crate::paths::path_basename(project)),
                );
            }
            let status = s
                .activity
                .get(sid)
                .map(String::as_str)
                .unwrap_or("Terminal")
                .to_owned();
            let target = Target {
                generation: s.generation.clone(),
                session: *sid,
                project: project.clone(),
                checkout: wt.clone(),
                ..Default::default()
            };
            let h = hub.clone();
            let p = panel.clone();
            list = list.child(
                div()
                    .id(gpui::SharedString::from(format!(
                        "remote-{home}-{key}-{sid}"
                    )))
                    .flex()
                    .items_center()
                    .gap(rpx(SPACE_SM))
                    .h(rpx(MENU_ROW_H))
                    .rounded(rpx(RADIUS_CONTROL))
                    .px(rpx(SPACE_SM))
                    .child(icon(
                        if status == "Terminal" {
                            "terminal"
                        } else {
                            "message-circle"
                        },
                        ICON_SM,
                        c::FG_DIM(),
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(title.splitn(3, " · ").nth(2).unwrap_or(title).to_owned()),
                    )
                    .child(icon("laptop", ICON_SM, c::FG_DIM()))
                    .child(if client.online && status != "Terminal" {
                        status::label(
                            format!("remote-status-{home}-{key}-{sid}"),
                            status::session_kind(&status),
                            status,
                            ICON_SM,
                            cx,
                        )
                        .text_size(rpx(TEXT_MICRO))
                    } else {
                        div()
                            .text_size(rpx(TEXT_MICRO))
                            .text_color(c::FG_DIM())
                            .child(if client.online {
                                status
                            } else {
                                "Last seen".into()
                            })
                    })
                    .when(client.online, |row| {
                        row.cursor_pointer()
                            .hover(|r| r.bg(c::BG_HOVER()))
                            .on_click(move |_, w, cx| {
                                open_target(&p, &h, &target, w, cx);
                            })
                    }),
            );
        }
    }
    Some(list.into_any_element())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn remote_destination_never_falls_back_after_inventory_changes() {
        let mut s = State {
            generation: random(),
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
        choice.validate(&s).unwrap();
        choice.target.checkout = "branch".into();
        choice.model = Some("host-model".into());
        assert!(choice.validate(&s).is_err());
        s.models
            .insert("Claude:branch".into(), vec!["host-model".into()]);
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
