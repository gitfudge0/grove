//! Machine picker, sharing, and isolated remote views. Never put the remote
//! runtime in Shell's local shortcut path.
mod agent_panel;
mod artifact_panel;
mod conversation;
mod discovery;
mod drafts;
mod feedback;
pub(crate) mod fleet;
#[cfg(test)]
mod pane_tests;
mod server_controls;
mod side_chat;
mod terminal_panel;
use super::*;
use crate::{
    remote::{client::Update, *},
    views::components::{form_actions, form_field},
};
use anyhow::{ensure, Context as _, Result};
use futures::channel::mpsc as channel;
use gpui::{ClipboardItem, EventEmitter};
use std::{collections::HashMap, sync::mpsc, time::Instant};

pub(super) struct Back;
impl EventEmitter<Back> for Machines {}
struct Service {
    toast: Entity<crate::entities::toast::ToastState>,
    host: Host,
    server: local::Sharing,
    beacon: Option<nearby::Beacon>,
    code: Option<pair_code::Window>,
    request: Option<nearby::Request>,
    direct: bool,
    tx: channel::Sender<Event>,
}
impl Service {
    fn new(host: Host, runtime: Entity<Runtime>, cx: &mut Context<Self>) -> Self {
        let toast = runtime.read(cx).toast.clone();
        let (tx, mut rx) = channel::channel(12);
        cx.spawn(async move |this, cx| {
            while let Some(event) = rx.next().await {
                let result = this.update(cx, |this, cx| {
                    if let Event::CodeAttempt(alias, reply) = event {
                        let attempt = this
                            .code
                            .as_mut()
                            .and_then(|code| code.attempt(alias.as_deref(), &this.host.identity));
                        let _ = reply.send(attempt);
                        cx.notify();
                        return None;
                    }
                    if let Event::Nearby(request) = event {
                        if this.valid_request(&request)
                            && this.pending_request().is_none()
                            && (request.generation.is_none()
                                || this.code.as_mut().is_some_and(pair_code::Window::claim))
                        {
                            this.request = Some(request);
                            cx.notify();
                        }
                        return None;
                    }
                    let changed = !matches!(&event, Event::Call(_, _, req, _) if req.op.passive());
                    this.host.handle(&runtime, event, cx);
                    if changed {
                        cx.notify();
                        Some(this.host.receipts.clone())
                    } else {
                        None
                    }
                });
                let Ok(snapshot) = result else { break };
                // Preserve write ordering without running file I/O on the UI thread.
                if let Some(records) = snapshot {
                    let saved = cx
                        .background_executor()
                        .spawn(async move { Host::persist_activity(&records) })
                        .await;
                    if let Err(error) = saved {
                        tracing::warn!("machine activity unavailable: {error}");
                    }
                }
            }
        })
        .detach();
        Self {
            toast,
            host,
            server: local::Sharing::default(),
            tx,
            beacon: None,
            code: None,
            request: None,
            direct: false,
        }
    }
}
impl Shell {
    pub(super) fn open_machines(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sidebar.update(cx, |s, cx| {
            s.connected = None;
            cx.notify();
        });
        if self.machines.is_none() {
            let service = if let Some(f) = fleet::fleet(cx) {
                f.read(cx).service.clone()
            } else {
                let host = match Host::load() {
                    Ok(host) => host,
                    Err(error) => {
                        self.runtime
                            .read(cx)
                            .toast
                            .clone()
                            .update(cx, |t, cx| t.set_error(error.to_string(), cx));
                        return;
                    }
                };
                cx.new(|cx| Service::new(host, self.runtime.clone(), cx))
            };
            let panel = cx.new(|cx| Machines::new(service, false, window, cx));
            cx.subscribe_in(&panel, window, |this, _, _: &Back, window, cx| {
                this.machines_open = false;
                this.machine_return
                    .take()
                    .unwrap_or_else(|| this.focus.clone())
                    .focus(window, cx);
                cx.notify();
            })
            .detach();
            self.machines = Some(panel);
        }
        self.machine_return = window.focused(cx);
        self.machines_open = true;
        if let Some(panel) = &self.machines {
            panel.read(cx).focus.clone().focus(window, cx);
        }
        cx.notify();
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum CheckoutTool {
    Git,
    Worktrees,
    Files,
    Commit,
    Publish,
    Create,
}

#[derive(Clone)]
enum Ui {
    Page(Page),
    Scan,
    Alternatives,
    ShowCode,
    FindCode,
    Retry,
    Advertise,
    CopyLink,
    Checkout,
    Files,
    SideChat,
    Nearby(String, String),
    Allow(String, Option<Access>),
    Change(String, Access),
    Keyboard,
    CopyTerminal,
    LiveTerminal,
    SnippetDestination(String),
    Back,
    Window,
    Share(bool),
    Disable,
    Invite,
    CopyInvite,
    Revoke(String),
    Rename(String),
    SaveName,
    Forget(String),
    Pair,
    Route(String),
    Open(String),
    Disconnect,
    Select(Target),
    OpenCheckoutBrowse(Target, Browse),
    CheckoutTool(CheckoutTool),
    Call(Op),
    Confirm,
    Cancel,
    CloseResult,
}
#[derive(Clone)]
pub(crate) struct RemoteDraft {
    pub destination: Option<String>,
    pub view: gpui::WeakEntity<crate::views::codex_view::CodexView>,
    pub text: String,
    pub prompt: String,
    pub selection: std::sync::Arc<attachments::Selection>,
}
struct HomeDraft {
    source: Target,
    last_probe: Option<Instant>,
    cleared_on_home: bool,
    captured: RemoteDraft,
    operation: String,
    generation: String,
    session: Option<u64>,
    launch: Option<(SessionCard, conversation::Conversation)>,
    // Only direct sends appear in the transcript. Queue and steer keep host ordering.
    outgoing: Option<serde_json::Value>,
    previous_user: Option<String>,
    accepted: bool,
    since: Instant,
}
impl HomeDraft {
    fn accept(&mut self, w: &mut Window, cx: &mut Context<Machines>) {
        // History may lag acceptance. Never clear a second, identical draft on echo.
        if !self.accepted && !self.cleared_on_home {
            let _ = self
                .captured
                .view
                .update(cx, |v, cx| v.acknowledge_remote(&self.captured, w, cx));
        }
        self.accepted = true;
    }

    fn matches_launch(&self, target: &Target) -> bool {
        self.launch.is_some()
            && self.source.local_workspace == target.local_workspace
            && self.generation == target.generation
            && self.session.unwrap_or_default() == target.session
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LinkPhase {
    Connecting,
    Syncing,
    Recovering,
    Denied,
}

// A projectless checkout can be the same home directory in multiple workspaces.
type DraftKey = (String, Option<u64>, String, u64, String);

pub(crate) struct Machines {
    fork_draft: Option<(String, u64, grove_core::provider::SavedComposerDraft)>,
    pending_context: Option<(String, u64)>,
    conversations: HashMap<(String, u64), conversation::Conversation>,
    pub(crate) header_insets: Option<(f32, f32)>,
    pub(crate) session_header_inset: f32,
    side_chat_open: bool,
    artifact_navigation: Option<gpui::Subscription>,
    artifacts: artifact_panel::Panel,
    archive: Option<archive::Page>,
    agent_panel: agent_panel::AgentPanel,
    checkout_open: bool,
    session_width: Option<f32>,
    checkout_width_override: bool,
    pane_width: Option<f32>,
    files_open: bool,
    remote_files: Option<fleet::RemoteFiles>,
    draft: Option<HomeDraft>,
    service: Entity<Service>,
    managed: bool,
    page: Page,
    found: Vec<discovery::Computer>,
    discovery: Option<gpui::Task<()>>,
    number: Option<String>,
    separate: bool,
    focus: FocusHandle,
    keyboard: FocusHandle,
    buffer: Vec<u8>,
    address: Entity<InputState>,
    renaming: Option<String>,
    alias: Entity<InputState>,
    invitation: Entity<InputState>,
    code_input: Entity<InputState>,
    code_error: Option<String>,
    finding: bool,
    cancel_pairing: Option<pair_code::Cancel>,
    alternatives: bool,
    invite_access: Access,
    invite_error: Option<String>,
    countdown: Option<gpui::Task<()>>,
    checking: bool,
    check_result: Option<&'static str>,
    diagnostic: Option<String>,
    show_diagnostic: bool,
    input: Entity<InputState>,
    pub(crate) checkout_sidebar: Option<gpui::WeakEntity<crate::views::sidebar::Sidebar>>,
    checkout_tool: Option<CheckoutTool>,
    file_path: Entity<InputState>,
    commit_message: Entity<InputState>,
    publish_remote: Entity<InputState>,
    worktree_name: Entity<InputState>,
    key: String,
    route: String,
    routes: Vec<String>,
    access: Access,
    phase: LinkPhase,
    monitor: Option<client::Handle>,
    online: bool,
    status: String,
    worker: Option<mpsc::SyncSender<(u64, client::Job)>>,
    epoch: u64,
    connection: u64,
    target: Target,
    state: State,
    seen_local_results: HashMap<u64, (String, (u64, usize))>,
    trees: Vec<String>,
    result: Option<String>,
    checkout_page: Option<(Browse, usize, CheckoutPage)>,
    // A passive result may be dismissed while its host request is still in flight.
    awaiting_checkout: bool,
    screen: terminal_panel::Screen,
    pending: Option<Op>,
    pending_artifact: Option<artifact_panel::PendingHandoff>,
    pending_workspace: Option<u64>,
    closing_session: Option<u64>,
    comment_roots: HashMap<(String, u64), std::path::PathBuf>,
    closing_comments: Option<std::path::PathBuf>,
    confirm: Option<Op>,
    drafts: HashMap<DraftKey, String>,
    positions: HashMap<String, Target>,
}
impl Machines {
    fn new(
        service: Entity<Service>,
        separate: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&service, |this: &mut Self, _, cx| {
            this.refresh_countdown(cx);
            cx.notify();
        })
        .detach();
        if let Some(fleet) = fleet::fleet(cx) {
            cx.observe(&fleet, |this: &mut Self, _, cx| {
                if !this.managed && this.page == Page::Hub && this.key.is_empty() {
                    cx.notify();
                }
            })
            .detach();
        }
        let code_input = cx.new(|cx| render::digits::state(w, cx));
        cx.observe(&code_input, |_: &mut Self, _, cx| cx.notify())
            .detach();
        cx.subscribe_in(&code_input, w, |this, _, event: &InputEvent, w, cx| {
            if this.page != Page::Connect || this.alternatives || this.finding {
                return;
            }
            let submit = match event {
                InputEvent::Change => {
                    render::digits::normalize(&this.code_input, w, cx);
                    this.code_error = None;
                    pair_code::parse(&this.code_input.read(cx).value()).is_ok()
                }
                InputEvent::PressEnter { shift: false, .. } => true,
                _ => false,
            };
            if submit {
                if let Err(e) = this.action(Ui::FindCode, w, cx) {
                    this.code_error = Some(e.to_string());
                }
            }
            cx.notify();
        })
        .detach();
        let invitation = cx.new(|cx| {
            InputState::new(w, cx)
                .masked(true)
                .placeholder("Paste a Grove invitation")
        });
        cx.subscribe_in(&invitation, w, |this, _, event: &InputEvent, w, cx| {
            if matches!(event, InputEvent::PressEnter { shift: false, .. }) {
                if let Err(e) = this.action(Ui::Pair, w, cx) {
                    this.invite_error = Some(e.to_string());
                }
            } else if matches!(event, InputEvent::Change) {
                this.invite_error = None;
            }
            cx.notify();
        })
        .detach();
        let input = cx.new(|cx| InputState::new(w, cx));
        cx.subscribe_in(&input, w, |this, _, event: &InputEvent, w, cx| {
            if matches!(event, InputEvent::PressEnter { shift: false, .. })
                && this.online
                && this.access != Access::View
                && this.confirm.is_none()
                && this.pending.is_none()
                && this.target.session != 0
                && this.target.session == this.state.selected
                && this.state.approval.is_none()
                && this.state.question.is_none()
            {
                let text = this.input.read(cx).value().to_string();
                if this.state.terminal || !text.trim().is_empty() {
                    let op = if this.state.terminal {
                        Op::Input(format!("{text}\r").into_bytes())
                    } else {
                        Op::Prompt(text)
                    };
                    if let Err(err) = this.action(Ui::Call(op), w, cx) {
                        this.status = err.to_string();
                    }
                }
            }
            cx.notify();
        })
        .detach();
        // Never reuse a draft as a different operation's argument.
        let mut checkout_input = || {
            let input = cx.new(|cx| InputState::new(w, cx));
            cx.subscribe(&input, |_, _, _: &InputEvent, cx| cx.notify())
                .detach();
            input
        };
        let file_path = checkout_input();
        let commit_message = checkout_input();
        let publish_remote = checkout_input();
        let worktree_name = checkout_input();
        Self {
            draft: None,
            fork_draft: None,
            pending_context: None,
            conversations: HashMap::new(),
            header_insets: None,
            session_header_inset: 0.,
            side_chat_open: false,
            artifact_navigation: None,
            artifacts: artifact_panel::Panel::default(),
            archive: None,
            agent_panel: agent_panel::AgentPanel::default(),
            checkout_open: false,
            session_width: None,
            checkout_width_override: false,
            pane_width: None,
            files_open: false,
            remote_files: None,
            service,
            managed: false,
            page: Page::Hub,
            found: vec![],
            discovery: None,
            number: None,
            separate,
            checkout_sidebar: None,
            checkout_tool: None,
            file_path,
            commit_message,
            publish_remote,
            worktree_name,
            keyboard: cx.focus_handle(),
            buffer: Vec::new(),
            focus: cx.focus_handle(),
            address: cx.new(|cx| {
                InputState::new(w, cx).placeholder("computer.local:47219 or ssh:computer")
            }),
            renaming: None,
            alias: cx
                .new(|cx| InputState::new(w, cx).placeholder("Use the computer’s original name")),
            invitation,
            code_input,
            code_error: None,
            finding: false,
            cancel_pairing: None,
            alternatives: false,
            invite_access: Access::Development,
            invite_error: None,
            countdown: None,
            checking: false,
            check_result: None,
            diagnostic: None,
            show_diagnostic: false,
            input,
            key: String::new(),
            route: String::new(),
            routes: vec![],
            access: Access::View,
            phase: LinkPhase::Connecting,
            monitor: None,
            online: false,
            status: String::new(),
            worker: None,
            epoch: 0,
            connection: 0,
            target: Target::default(),
            state: State::default(),
            seen_local_results: HashMap::new(),
            trees: vec![],
            result: None,
            checkout_page: None,
            awaiting_checkout: false,
            screen: terminal_panel::Screen::default(),
            pending: None,
            pending_artifact: None,
            pending_workspace: None,
            closing_session: None,
            comment_roots: HashMap::default(),
            closing_comments: None,
            confirm: None,
            drafts: HashMap::new(),
            positions: HashMap::new(),
        }
    }
    fn refresh_countdown(&mut self, cx: &mut Context<Self>) {
        self.countdown = None;
        let service = self.service.read(cx);
        if self.page == Page::Share
            && (local::enabled()
                || service.code.as_ref().is_some_and(pair_code::Window::live)
                || service.pending_request().is_some()
                || service
                    .host
                    .invitation
                    .as_ref()
                    .is_some_and(|(_, _, start)| start.elapsed().as_secs() < 300))
        {
            let identity = service.host.identity.clone();
            self.countdown = Some(cx.spawn(async move |this, cx| {
                if local::enabled() {
                    let status = cx
                        .background_spawn(async move { server_controls::snapshot(&identity) })
                        .await;
                    if let Ok(status) = status {
                        let _ = this.update(cx, |this, cx| this.apply_sharing(status, cx));
                    }
                }
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(1))
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.refresh_countdown(cx);
                    cx.notify();
                });
            }));
        }
    }
    fn draft_key(&self) -> DraftKey {
        (
            self.key.clone(),
            self.target.local_workspace,
            self.target.generation.clone(),
            self.target.session,
            self.target.checkout.clone(),
        )
    }
    pub(super) fn open_saved(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) {
        if let Err(error) = self.action(Ui::Open(key.into()), w, cx) {
            self.status = error.to_string();
        }
        cx.notify();
    }
    fn remember(&mut self, cx: &App) {
        if self.key.is_empty() {
            return;
        }
        self.positions.insert(self.key.clone(), self.target.clone());
        self.drafts
            .insert(self.draft_key(), self.input.read(cx).value().to_string());
    }
    fn restore(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.checkout_tool = None;
        self.trees.clear();
        self.awaiting_checkout = false;
        self.checkout_page = None;
        self.result = None;
        for field in [
            &self.file_path,
            &self.commit_message,
            &self.publish_remote,
            &self.worktree_name,
        ] {
            field.update(cx, |i, cx| i.set_value("", w, cx));
        }
        let draft = self
            .drafts
            .get(&self.draft_key())
            .cloned()
            .unwrap_or_default();
        self.input.update(cx, |i, cx| i.set_value(draft, w, cx));
    }
    fn unavailable_label(&self) -> &'static str {
        if self.key == local::KEY {
            "Local server unavailable"
        } else {
            "Computer offline"
        }
    }
    fn connection_label(&self) -> &'static str {
        if self.online {
            return "Online";
        }
        if self.key == local::KEY {
            return match self.phase {
                LinkPhase::Recovering | LinkPhase::Denied => self.unavailable_label(),
                _ => "Loading workspace",
            };
        }
        match self.phase {
            LinkPhase::Connecting => "Connecting",
            LinkPhase::Syncing => "Synchronizing",
            LinkPhase::Recovering => "Reconnecting",
            LinkPhase::Denied => "Access removed",
        }
    }

    fn disconnect(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.remember(cx);
        self.buffer.clear();
        self.discovery = None;
        self.found.clear();
        self.monitor = None;
        self.phase = LinkPhase::Connecting;
        self.worker = None;
        self.archive = None;
        self.artifacts = artifact_panel::Panel::default();
        self.conversations.clear();
        if let Some(d) = self
            .draft
            .take()
            .filter(|d| d.cleared_on_home && !d.accepted)
        {
            let _ = d.captured.view.update(cx, |view, cx| {
                view.recover_home_draft(&d.captured, w, cx);
                view.transfer_failed(
                    "Connection closed. Check the conversation before retrying.",
                    cx,
                );
            });
        }
        self.epoch += 1;
        self.key.clear();
        self.route.clear();
        self.diagnostic = None;
        self.show_diagnostic = false;
        self.online = false;
        self.state = State::default();
        self.screen = terminal_panel::Screen::default();
        self.target = Target::default();
        self.awaiting_checkout = false;
        self.checkout_page = None;
        self.result = None;
        self.trees.clear();
        self.confirm = None;
        self.pending_context = None;
        self.interrupt_artifact_handoff(cx);
        self.status = if self.pending.take().is_some() {
            "Outcome unknown. Check host state before repeating the action.".into()
        } else {
            String::new()
        };
    }
    fn connect(
        &mut self,
        key: String,
        routes: Vec<String>,
        code: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.disconnect(w, cx);
        self.routes.clone_from(&routes);
        self.key.clone_from(&key);
        self.target = self.positions.get(&key).cloned().unwrap_or_default();
        if key == local::KEY {
            self.target.local_workspace = Some(
                cx.global::<crate::settings::SettingsState>()
                    .store
                    .workspaces
                    .active,
            );
        }
        self.restore(w, cx);
        let epoch = self.epoch;
        let identity = self.service.read(cx).host.identity.clone();
        let (tx, rx) = mpsc::sync_channel(2);
        self.worker = Some(tx);
        let (send, mut events) = channel::channel(2);
        self.status = if key == local::KEY {
            "Loading workspace…"
        } else {
            "Connecting…"
        }
        .into();
        let control = std::sync::Arc::new(client::Control::default());
        self.monitor = Some(client::Handle(control.clone()));
        if key == local::KEY {
            self.select_local_target(&self.target);
        }
        std::thread::spawn(move || client::monitor(routes, identity, key, code, rx, send, control));
        cx.spawn_in(w, async move |this, cx| {
            while let Some(update) = events.next().await {
                if !this
                    .update_in(cx, |this, w, cx| {
                        if epoch != this.epoch {
                            return false;
                        }
                        if matches!(&update, Update::Reply(Response::State(s)) if this.snapshot_current(s)) {
                            return true;
                        }
                        this.receive(update, w, cx);
                        cx.notify();
                        true
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        })
        .detach();
    }
    fn acknowledge_before_switch(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        // The receipt is authoritative even if history hasn't echoed the
        // message yet. Only clear the captured composer if it still matches.
        if let Some(mut d) = self.draft.take() {
            d.accept(w, cx);
        }
    }

    fn fail_draft(&mut self, error: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.finish_failed_draft(error, false, w, cx);
    }
    fn finish_failed_draft(
        &mut self,
        error: &str,
        rejected: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(d) = self.draft.take() {
            if d.accepted {
                return;
            }
            if d.matches_launch(&self.target) {
                fleet::launch_failed(cx.entity(), cx);
            }
            let _ = d.captured.view.update(cx, |view, cx| {
                if d.cleared_on_home {
                    view.recover_home_draft(&d.captured, w, cx);
                }
                if rejected {
                    view.transfer_rejected(error, &d.captured, d.source.turn, cx);
                } else {
                    view.transfer_failed(error, cx);
                }
            });
        }
    }
    fn active_launch(&self) -> Option<&(SessionCard, conversation::Conversation)> {
        self.draft
            .as_ref()
            .filter(|d| d.matches_launch(&self.target))?
            .launch
            .as_ref()
    }

    fn check_background_prompt(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = self.draft.as_mut() else { return };
        let Some(session) = d.session else { return };
        if session == self.target.session || self.pending.is_some() {
            return;
        }
        if d.since.elapsed() > std::time::Duration::from_secs(90) {
            self.fail_draft(
                "Prompt not confirmed. Check the conversation before retrying.",
                w,
                cx,
            );
            return;
        }
        if d.last_probe
            .is_some_and(|last| last.elapsed() < std::time::Duration::from_secs(1))
        {
            return;
        }
        if let Some(worker) = &self.worker {
            let mut source = d.source.clone();
            source.session = session;
            if worker
                .try_send((
                    self.connection,
                    client::Job::PromptReceipt(source, d.operation.clone()),
                ))
                .is_ok()
            {
                d.last_probe = Some(Instant::now());
            }
        }
    }

    // Selecting a sidebar row can replace the action target independently of
    // the cached snapshot. Never skip a poll needed to repair that target.
    fn snapshot_current(&self, s: &State) -> bool {
        self.online
            && self.draft.is_none()
            && self.target.generation == s.generation
            && self.target.session == s.selected
            && self.target.turn == s.turn
            && self.state == *s
    }

    fn receive(&mut self, event: Update, w: &mut Window, cx: &mut Context<Self>) {
        match event {
            Update::RefreshFailed(target, error) => {
                if self.key == local::KEY
                    && (target.local_workspace != self.target.local_workspace
                        || target.generation != self.target.generation
                        || target.session != self.target.session)
                {
                    return;
                }
                self.online = false;
                self.phase = LinkPhase::Syncing;
                self.status = error;
            }
            Update::ActionReceipt(operation, message) => {
                // Dispatch and provider acceptance are separate acknowledgments.
                // A lost launch response needs Started to identify the new session.
                if let Some(d) = self.draft.as_ref().filter(|d| d.operation == operation) {
                    if d.session.is_some() && !message.starts_with("Previous action · Rejected") {
                        return;
                    }
                    self.fail_draft(&message, w, cx);
                }
                self.status = message;
            }
            Update::PromptReceipt(operation, accepted) => {
                if self
                    .draft
                    .as_ref()
                    .is_some_and(|d| d.operation == operation)
                {
                    if accepted {
                        if let Some(d) = self
                            .draft
                            .as_mut()
                            .filter(|d| d.session == Some(self.target.session))
                        {
                            // Back on the source, retain the pending bubble until history arrives.
                            d.accept(w, cx);
                        } else {
                            self.acknowledge_before_switch(w, cx);
                        }
                    } else {
                        self.fail_draft(
                            "Prompt not confirmed. Check the conversation before retrying.",
                            w,
                            cx,
                        );
                    }
                }
            }
            Update::Suggestions(target, query, choices) => {
                if self.matches_session(&target) && self.supports_development() {
                    if let Some(view) = self.conversation_view() {
                        view.update(cx, |v, cx| v.receive_suggestions(query, choices, cx));
                    }
                }
            }
            Update::Artifact(id, reply) => self.artifact_reply(id, reply, cx),
            Update::Connected(route, access, connection) => {
                self.archive = None;
                self.artifacts = artifact_panel::Panel::default();
                self.online = false;
                self.phase = LinkPhase::Syncing;
                self.connection = connection;
                self.checking = false;
                self.check_result = None;
                self.route = route;
                self.diagnostic = None;
                self.show_diagnostic = false;
                self.screen = terminal_panel::Screen::default();
                if self.access != access {
                    self.checkout_page = None;
                    self.result = None;
                    self.trees.clear();
                    self.target.revision.clear();
                    self.files_open = false;
                    self.confirm = None;
                }
                self.access = access;
                self.status = if self.key == local::KEY {
                    "Loading workspace…"
                } else {
                    "Synchronizing…"
                }
                .into();
                if self.managed {
                    // Only remember an authenticated discovery result if the saved
                    // entry still exists and has not changed during the dial.
                    if !self.routes.contains(&self.route)
                        && self
                            .route
                            .parse::<std::net::SocketAddrV4>()
                            .is_ok_and(|a| a.port() == crate::remote::PORT && a.ip().is_private())
                    {
                        self.service.update(cx, |s, cx| {
                            let mut book = s.host.book.clone();
                            let Some(saved) = book.hosts.get_mut(&self.key) else {
                                return;
                            };
                            if *saved != self.routes || saved.len() >= 16 {
                                return;
                            }
                            saved.insert(0, self.route.clone());
                            if book.save().is_ok() {
                                s.host.book = book;
                                cx.notify();
                            }
                        });
                    }
                    return;
                }
                let key = self.key.clone();
                if let Err(e) = self.service.update(cx, |s, cx| {
                    // Persist every validated candidate after authenticating the host.
                    // A direct connection today should also work remotely tomorrow.
                    let mut book = s.host.book.clone();
                    let routes = book.hosts.entry(key).or_default();
                    let merged = merged_routes(&self.routes, routes);
                    if *routes != merged {
                        *routes = merged;
                        book.save()?;
                        s.host.book = book;
                    }
                    cx.notify();
                    Ok::<_, anyhow::Error>(())
                }) {
                    self.status = e.to_string();
                } else if !self.separate {
                    let key = self.key.clone();
                    self.disconnect(w, cx);
                    self.page = Page::Hub;
                    fleet::use_computer(key, w, cx);
                }
            }
            Update::Offline {
                reason: msg,
                unsent,
            } => {
                let not_sent = if self.key == local::KEY {
                    "Local server unavailable. Action not sent."
                } else {
                    "Connection changed. Action not sent."
                };
                if self
                    .draft
                    .as_ref()
                    .is_some_and(|d| unsent.contains(&d.operation))
                {
                    // The worker positively identified an untransmitted request.
                    // Only this case can offer the same explicit retry as a rejection.
                    self.finish_failed_draft(not_sent, true, w, cx);
                }
                if matches!(self.pending, Some(Op::RegisterProject { .. })) {
                    fleet::registration::reply(&self.key, &Response::Denied, w, cx);
                }
                self.archive = None;
                self.artifacts = artifact_panel::Panel::default();
                self.buffer.clear();
                self.pending_context = None;
                self.interrupt_artifact_handoff(cx);
                self.pending = None;
                self.awaiting_checkout = false;
                self.online = false;
                self.confirm = None;
                self.phase = LinkPhase::Recovering;
                self.target.revision.clear();
                self.status = if !unsent.is_empty() {
                    not_sent.into()
                } else if self.key == local::KEY {
                    "Waiting for the local Grove server…".into()
                } else if let Some((_, delay)) = msg.rsplit_once(" · retrying in ") {
                    format!("Connection lost. Retrying in {delay}.")
                } else {
                    "Reconnecting…".into()
                };
                if self.key != local::KEY {
                    self.conversation_error(self.status.clone(), cx);
                }
                self.diagnostic = Some(msg);
            }
            // Picker replies are normally delivered directly to the owning view.
            Update::Reply(
                Response::PickerReview(_) | Response::PickerBases(_) | Response::PickerDone(_),
            ) => {}
            Update::Reply(Response::Denied) => {
                let desktop = self.key == local::KEY;
                if matches!(self.pending, Some(Op::RegisterProject { .. })) {
                    fleet::registration::reply(&self.key, &Response::Denied, w, cx);
                }
                self.disconnect(w, cx);
                self.phase = LinkPhase::Denied;
                if desktop {
                    self.key = local::KEY.into();
                    self.status = "The local server denied access. Reopen Grove to retry.".into();
                } else {
                    self.status =
                        "Access removed or invitation expired. Pair again on the host.".into();
                }
            }
            Update::Reply(Response::State(mut s)) => {
                if !self.current_workspace(&s, cx) {
                    return;
                }
                s.computer = s
                    .computer
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(48)
                    .collect();
                if self.snapshot_current(&s) {
                    return;
                }
                let initial = !self.online;
                if initial && !self.status.starts_with("Previous action") {
                    self.status.clear();
                }
                if self.target.generation == s.generation
                    && self.target.session != s.selected
                    && (self.target.session == 0
                        || s.sessions.iter().any(|row| row.0 == self.target.session))
                {
                    if initial {
                        if self.key == local::KEY {
                            self.select_local_target(&self.target);
                        } else if let Some(tx) = &self.worker {
                            let _ = tx.try_send((
                                self.connection,
                                client::Job::Command(Request {
                                    target: self.target.clone(),
                                    op: Op::Inspect,
                                    id: String::new(),
                                }),
                            ));
                        }
                    }
                    return;
                }
                self.online = true;
                if self.draft.as_ref().is_some_and(|d| {
                    d.generation != s.generation
                        || d.source.local_workspace == self.target.local_workspace
                            && d.session
                                .is_some_and(|id| !s.sessions.iter().any(|r| r.0 == id))
                }) {
                    self.fail_draft("Host or session changed. Your draft is still here.", w, cx);
                }
                if self.target.generation != s.generation {
                    self.remember(cx);
                    let interrupted = self.target.session != 0;
                    if let Some(next) = s.recover_target(&self.state, &self.target) {
                        let draft = self.drafts.remove(&self.draft_key());
                        self.target = next;
                        if let Some(text) = draft {
                            self.drafts.insert(self.draft_key(), text);
                        }
                        if !initial {
                            let _ = self.send(Op::Inspect);
                        }
                    } else {
                        self.target = Target {
                            local_workspace: self.target.local_workspace,
                            generation: s.generation.clone(),
                            ..Default::default()
                        };
                        if interrupted {
                            self.status = if self.key == local::KEY {
                                "The local server restarted. The previous session is unavailable."
                            } else {
                                "Reconnected. The previous session is unavailable."
                            }
                            .into();
                            if self.managed {
                                fleet::session_closed(cx.entity(), cx);
                            }
                        }
                    }
                    self.restore(w, cx);
                    self.checkout_page = None;
                    self.result = None;
                    self.trees.clear();
                    self.confirm = None;
                }
                if let Some(path) = s.projects.first().filter(|_| {
                    self.target.project.is_empty()
                        && self.target.checkout.is_empty()
                        && self.target.session == 0
                }) {
                    self.target.project = path.clone();
                    self.target.checkout = path.clone();
                    self.restore(w, cx);
                }
                if self.target.turn != s.turn {
                    self.confirm = None;
                }
                if self.target.session != 0
                    && !s.sessions.iter().any(|row| row.0 == self.target.session)
                {
                    self.remember(cx);
                    self.target.session = 0;
                    self.restore(w, cx);
                    self.confirm = None;
                    self.status = "Session closed on the host.".into();
                    if self.managed {
                        fleet::session_closed(cx.entity(), cx);
                    }
                    let _ = self.send(Op::Inspect);
                }
                self.target.turn.clone_from(&s.turn);
                if self.key != local::KEY
                    && !s.computer.is_empty()
                    && self.service.read(cx).host.book.names.get(&self.key) != Some(&s.computer)
                {
                    let key = self.key.clone();
                    self.service.update(cx, |service, cx| {
                        service.host.book.names.insert(key, s.computer.clone());
                        let _ = service.host.book.save();
                        cx.notify();
                    });
                }
                if let Some(d) = self
                    .draft
                    .as_ref()
                    .filter(|d| d.session == Some(s.selected) && d.generation == s.generation)
                {
                    let accepted = s.prompt_receipts.get(&d.operation).copied().or_else(|| {
                        (d.launch.is_some()
                            && !s.attachment_support
                            && s.first_prompt == Some(prompt_digest(&d.captured.prompt)))
                        .then_some(true)
                    });
                    // Session activity can still describe a previous turn.
                    // Receipts can precede the corresponding history update. Keep
                    // the same view and row until the host can replace them.
                    let ready = if d.launch.is_some() || d.outgoing.is_some() {
                        s.session_cards.contains_key(&s.selected)
                            && s.conversation
                                .as_ref()
                                .and_then(|c| c.latest_user_id())
                                .is_some_and(|id| {
                                    d.launch.is_some() || Some(id) != d.previous_user.as_deref()
                                })
                    } else {
                        true
                    };
                    let confirmed = accepted == Some(true) || d.accepted;
                    let timed_out = d.since.elapsed() > std::time::Duration::from_secs(90);
                    if confirmed && (ready || timed_out) {
                        if let Some(mut d) = self.draft.take() {
                            d.accept(w, cx);
                            if let Some((_, conversation)) = d.launch {
                                if self.access >= Access::Agents
                                    && s.conversation.is_some()
                                    && s.session_cards.contains_key(&s.selected)
                                {
                                    conversation.view.update(cx, |v, cx| {
                                        v.confirm_remote_target(self.target.clone(), cx);
                                    });
                                    self.conversations
                                        .insert((s.generation.clone(), s.selected), conversation);
                                }
                            }
                        }
                        self.status.clear();
                    } else if confirmed {
                        // Do not report an accepted prompt as failed or offer to send it again.
                        if let Some(draft) = self.draft.as_mut() {
                            draft.accept(w, cx);
                        }
                    } else if accepted == Some(false) || timed_out {
                        self.fail_draft(
                            "Prompt not confirmed. Check the conversation before retrying.",
                            w,
                            cx,
                        );
                        self.status="Prompt not confirmed. Check the conversation before retrying. Your draft is still here.".into();
                    }
                }
                if self.access == Access::Development
                    && s.terminal
                    && s.selected == self.target.session
                {
                    self.screen.sync(s.terminal_frame.as_ref());
                } else {
                    self.screen = terminal_panel::Screen::default();
                }
                self.check_background_prompt(w, cx);
                if let Some(index) = s
                    .local_sidebar
                    .as_ref()
                    .filter(|i| !i.truncated && !i.activity.is_empty())
                {
                    self.seen_local_results.retain(|id, (generation, _)| {
                        *generation == s.generation && index.activity.contains_key(id)
                    });
                }
                self.state = *s;
                self.sync_conversation(w, cx);
                if initial {
                    // Lost acknowledgements must not lock a still-pending request.
                    // The fresh snapshot retires expired cards before any new click.
                    if let Some(view) = self.conversation_view() {
                        view.update(cx, |v, cx| v.reconcile_approvals_after_reconnect(cx));
                    }
                }
                self.sync_artifacts();
                if initial {
                    let _ = self.send(Op::Inspect);
                }
            }
            Update::Reply(response) => {
                let sent = self.pending.take();
                if matches!(sent, Some(Op::FinishSession)) {
                    let confirmed = matches!(&response, Response::Done(msg) if !msg.starts_with("Previous action"));
                    if let Some(root) = self.closing_comments.take().filter(|_| confirmed) {
                        self.comment_roots.retain(|_, path| path != &root);
                        if let Err(error) = fs_err::remove_dir_all(root) {
                            if error.kind() != std::io::ErrorKind::NotFound {
                                eprintln!("Could not remove closed session comments: {error}");
                            }
                        }
                    }
                }
                if matches!(sent, Some(Op::Plan(..)))
                    && !self.finish_artifact_handoff(&response, w, cx)
                    && matches!(response, Response::Started(..))
                {
                    self.status.clear();
                    return;
                }
                if self.pending_workspace != self.target.local_workspace
                    && (sent.is_some() || matches!(response, Response::Started(..)))
                {
                    self.background_workspace_reply(sent.as_ref(), response, w, cx);
                    return;
                }
                if matches!(
                    sent,
                    Some(Op::Session(crate::remote::SessionCommand::RefreshContext))
                ) {
                    if let Some(conversation) = self
                        .pending_context
                        .take()
                        .and_then(|key| self.conversations.get_mut(&key))
                    {
                        if let Response::Error(error) = response {
                            conversation.refresh_error = Some(error);
                            self.status.clear();
                            cx.notify();
                            return;
                        }
                        if matches!(response, Response::Done(_)) {
                            conversation.refresh_error = None;
                        }
                    }
                }
                if matches!(sent, Some(Op::RegisterProject { .. })) {
                    fleet::registration::reply(&self.key, &response, w, cx);
                    self.status.clear();
                    let _ = self.send(Op::Inspect);
                    cx.notify();
                    return;
                }
                if sent
                    .as_ref()
                    .is_some_and(|op| matches!(op, Op::Repository(_)) && op.passive())
                    && !std::mem::take(&mut self.awaiting_checkout)
                {
                    self.status.clear();
                    return;
                }
                if matches!(sent, Some(Op::FinishSession)) {
                    if let Response::Error(e) = response {
                        fleet::finish_error(&self.key, &e, cx);
                        self.status = e;
                    } else {
                        self.status.clear();
                    }
                    return;
                }
                if matches!(
                    &sent,
                    Some(Op::OlderSide(_) | Op::SideQuestion(_) | Op::StopSideChat(_))
                ) {
                    self.side_chat_reply(response, cx);
                    return;
                }
                if let Some(op @ Op::Catalog { detailed: true, .. }) = &sent {
                    let result = match response {
                        Response::Catalog(rows) => Ok(*rows),
                        Response::Error(message) => Err(message),
                        _ => Err("The host did not return a model catalog.".into()),
                    };
                    self.status.clear();
                    if let Some(hub) = fleet::fleet(cx) {
                        hub.update(cx, |f, cx| {
                            f.receive_catalog(&self.key, &self.target.generation, op, result, cx);
                        });
                    }
                    return;
                }
                match response {
                    Response::Archive(page) => {
                        if matches!(sent, Some(Op::Archive(archive::Request::List(offset))) if offset == page.offset)
                            && page.rows.len() <= archive::PAGE
                        {
                            self.archive = Some(page);
                            self.status.clear();
                        }
                    }
                    Response::Started(generation, session, operation) => {
                        if generation == self.target.generation {
                            if let Some(d) = self.draft.as_mut().filter(|d| {
                                d.operation == operation
                                    && d.source.local_workspace != self.target.local_workspace
                            }) {
                                d.session = Some(session);
                                return;
                            }
                            // A launch may finish after the user has already switched sessions.
                            if let Some(d) = self.draft.as_mut().filter(|d| {
                                d.launch.is_some()
                                    && d.session.is_none()
                                    && self.target.session != 0
                            }) {
                                d.session = Some(session);
                                return;
                            }
                            if let Some(Op::Session(crate::remote::SessionCommand::Fork {
                                id,
                                restore: true,
                            })) = &sent
                            {
                                self.fork_draft = self
                                    .fork_message(id, cx)
                                    .map(|d| (generation.clone(), session, d));
                            }
                            if matches!(
                                sent,
                                Some(Op::Session(crate::remote::SessionCommand::Fork { .. }))
                            ) {
                                self.acknowledge_before_switch(w, cx);
                            }
                            // Terminal creation also reports Started. Keep the source
                            // conversation's text under its original session identity.
                            self.remember(cx);
                            self.side_chat_open = false;
                            // Preserve a dismissal during launch, but open for a newly forked session.
                            if self.draft.is_none() && self.target.session != session {
                                self.checkout_open = true;
                                self.checkout_width_override = false;
                            }
                            self.archive = None;
                            self.artifacts = artifact_panel::Panel::default();
                            self.files_open = false;
                            self.checkout_page = None;
                            self.result = None;
                            self.trees.clear();
                            if let Some(Op::Snippet { checkout, .. }) = &sent {
                                self.target.checkout.clone_from(checkout);
                                self.target.revision.clear();
                            }
                            self.target.session = session;
                            self.state.text.clear();
                            self.state.approval = None;
                            self.state.question = None;
                            self.state.terminal = false;
                            self.screen = terminal_panel::Screen::default();
                            self.restore(w, cx);
                            if let Some(d) = &mut self.draft {
                                d.session = Some(session);
                            }
                            self.status.clear();
                            self.online = true;
                            let _ = self.send(Op::Inspect);
                        }
                    }
                    Response::Error(e) => {
                        if e == TURN_CHANGED {
                            // Request the current state only. An approval is never replayed.
                            let _ = self.send(Op::Inspect);
                        }
                        if let Some(
                            op @ (Op::Approve(..)
                            | Op::Respond(interactions::Reply::Approval { .. })),
                        ) = &sent
                        {
                            if let Some(view) = self.conversation_view() {
                                view.update(cx, |v, cx| v.approval_rejected(op, &e, cx));
                                self.status.clear();
                            } else {
                                // Legacy session controls have no conversation card.
                                self.status = e;
                            }
                            cx.notify();
                            return;
                        }
                        let draft_rejected = self.draft.is_some()
                            && matches!(
                                sent,
                                Some(Op::Start { .. } | Op::Prompt(_) | Op::Continue(..))
                            );
                        if draft_rejected {
                            self.finish_failed_draft(&e, true, w, cx);
                        }
                        if matches!(sent, Some(Op::Catalog { .. } | Op::Start { .. })) {
                            if let Some(h) = fleet::fleet(cx) {
                                h.update(cx, |f, cx| {
                                    f.note.clone_from(&e);
                                    cx.notify();
                                });
                            }
                        }
                        self.buffer.clear();
                        if matches!(
                            sent,
                            Some(Op::Session(crate::remote::SessionCommand::Rewind { .. }))
                        ) {
                            if let Some(view) = self.conversation_view() {
                                view.update(cx, |v, _| v.cancel_remote_rewind());
                            }
                        }
                        // The originating composer owns delivery failures. The visible
                        // session may have switched or still be running another turn.
                        if !draft_rejected {
                            self.conversation_error(e.clone(), cx);
                        }
                        self.status = e;
                    }
                    Response::TerminalPage(frame)
                        if matches!(sent, Some(Op::TerminalPage(_)))
                            && self.state.terminal
                            && self.access == Access::Development =>
                    {
                        self.screen.show(&frame);
                        self.status.clear();
                    }
                    Response::Repository(text, revision, paths) => {
                        if self.access != Access::Development
                            || !matches!(sent, Some(Op::Repository(_)))
                        {
                            return;
                        }
                        let overview = self.managed
                            && self.state.parity
                            && matches!(sent, Some(Op::Repository(Repo::Status)));
                        self.checkout_page = match sent {
                            Some(Op::Repository(Repo::Browse(query, offset))) => {
                                serde_json::from_str(&text)
                                    .ok()
                                    .map(|page| (query, offset, page))
                            }
                            _ => None,
                        };
                        self.result = (!overview).then_some(text);
                        self.trees = paths;
                        self.target.revision = revision;
                        self.status.clear();
                    }
                    Response::Done(msg) => {
                        if !self.state.attachment_support && matches!(sent, Some(Op::Prompt(_))) {
                            if let Some(d) = self.draft.take() {
                                let _ = d
                                    .captured
                                    .view
                                    .update(cx, |v, cx| v.acknowledge_remote(&d.captured, w, cx));
                            }
                        }
                        self.status = feedback::completion_status(sent.as_ref(), msg);
                        if matches!(sent, Some(Op::Repository(_))) {
                            let submitted = match &sent {
                                Some(Op::Repository(Repo::Commit(value))) => {
                                    Some((&self.commit_message, value))
                                }
                                Some(Op::Repository(Repo::Create(value))) => {
                                    Some((&self.worktree_name, value))
                                }
                                Some(Op::Repository(Repo::Edit(Edit::Publish(value)))) => {
                                    Some((&self.publish_remote, value))
                                }
                                _ => None,
                            };
                            if let Some((input, _)) = submitted.filter(|(input, value)| {
                                input.read(cx).value().as_ref() == value.as_str()
                            }) {
                                input.update(cx, |i, cx| i.set_value("", w, cx));
                            }
                            self.checkout_tool = None;
                            self.target.revision.clear();
                            self.checkout_page = None;
                            self.result = None;
                        }
                        let submitted = match sent {
                            Some(Op::Prompt(text) | Op::Answer(_, _, text)) => Some(text),
                            Some(Op::Input(bytes)) if bytes.last() == Some(&13) => {
                                String::from_utf8(bytes)
                                    .ok()
                                    .map(|s| s.trim_end_matches('\r').to_string())
                            }
                            _ => None,
                        };
                        if !self.buffer.is_empty() {
                            let bytes = std::mem::take(&mut self.buffer);
                            if let Err(error) = self.send(Op::Input(bytes)) {
                                self.status = error.to_string();
                            }
                        }
                        if self
                            .draft
                            .as_ref()
                            .is_none_or(|d| d.session == Some(self.target.session))
                            && submitted.as_deref() == Some(self.input.read(cx).value().as_ref())
                        {
                            self.input.update(cx, |i, cx| i.set_value("", w, cx));
                        }
                    }
                    _ => (),
                }
            }
        }
    }
    fn type_key(&mut self, event: &gpui::KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        use crate::terminal::{clipboard, keys};
        if !self.keyboard.is_focused(w) || !self.online || !self.state.terminal {
            return;
        }
        let key = &event.keystroke;
        if key.key == "escape" && key.modifiers.shift {
            self.focus.focus(w, cx);
        } else if keys::is_copy_shortcut(key) {
            if let Some(text) = self.screen.copy_text() {
                clipboard::copy(&text);
            }
        } else if let (Some((up, amount)), Some((offset, history, step, _))) =
            (keys::keyboard_scroll_intent(key), self.screen.controls())
        {
            let step = if amount == keys::ScrollAmount::All {
                history
            } else {
                step
            };
            let target = if up {
                offset.saturating_add(step).min(history)
            } else {
                offset.saturating_sub(step)
            };
            if target == 0 {
                self.screen.live(self.state.terminal_frame.as_ref());
            } else if target != offset && self.pending.is_none() {
                if let Err(e) = self.send(Op::TerminalPage(target)) {
                    self.status = e.to_string();
                }
            }
        } else if let Some(bytes) = if keys::is_paste_shortcut(key) {
            clipboard::paste().map(|s| clipboard::bracketed_paste(&s))
        } else {
            keys::key_to_bytes(key, self.state.app_cursor)
        } {
            if bytes.len() > 16384 {
                self.status = "Terminal input exceeds 16 KiB".into();
                cx.stop_propagation();
                cx.notify();
                return;
            }
            if matches!(self.pending, Some(Op::Input(_))) {
                if self.buffer.len() + bytes.len() <= 16384 {
                    self.buffer.extend(bytes);
                } else {
                    self.status = "Input buffer full".into();
                }
            } else if let Err(e) = self.send(Op::Input(bytes)) {
                self.status = e.to_string();
            }
        }
        cx.stop_propagation();
        cx.notify();
    }
    pub(crate) fn snippet_enabled(&self, target: &Target) -> bool {
        self.matches_session(target) && self.state.parity && self.access == Access::Development
    }

    pub(crate) fn review_snippet(
        &mut self,
        target: &Target,
        op: Op,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        ensure!(
            self.snippet_enabled(target) && self.pending.is_none() && self.confirm.is_none(),
            "Session changed or busy"
        );
        ensure!(
            matches!(&op,Op::Snippet{checkout,..} if checkout==&target.checkout),
            "Checkout changed"
        );
        self.action(Ui::Call(op), w, cx)?;
        cx.notify();
        Ok(())
    }

    fn closing(&self, session: u64) -> bool {
        matches!(self.pending, Some(Op::FinishSession)) && self.closing_session == Some(session)
    }

    pub(crate) fn pending_message(&self, view: gpui::EntityId) -> Option<&serde_json::Value> {
        let d = self.draft.as_ref()?;
        if d.captured.view.entity_id() != view || self.pending_prompt().is_none() {
            return None;
        }
        let current = self
            .state
            .conversation
            .as_ref()
            .and_then(|c| c.latest_user_id());
        if current.is_some() && current != d.previous_user.as_deref() {
            return None;
        }
        d.outgoing.as_ref()
    }

    pub(crate) fn pending_prompt(&self) -> Option<&str> {
        self.draft
            .as_ref()
            .filter(|d| {
                d.launch.is_none()
                    && d.generation == self.target.generation
                    && d.session == Some(self.target.session)
            })
            .map(|d| d.captured.text.as_str())
    }

    pub(crate) fn sending_attachments(&self, id: gpui::EntityId) -> bool {
        self.draft
            .as_ref()
            .is_some_and(|d| !d.captured.selection.empty() && d.captured.view.entity_id() == id)
    }
    pub(crate) fn can_retry_prompt(&self, target: &Target, turn: &Option<String>) -> bool {
        self.matches_session(target)
            && &self.target.turn == turn
            && self.pending.is_none()
            && self.draft.is_none()
    }
    pub(crate) fn follow_up(
        &mut self,
        target: &Target,
        draft: RemoteDraft,
        mode: grove_core::codex::SubmissionMode,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        use grove_core::codex::SubmissionMode;
        ensure!(
            self.matches_session(target) && self.access >= Access::Agents,
            "Session changed or unavailable"
        );
        let op = match mode {
            SubmissionMode::Send => Op::Prompt(draft.prompt.clone()),
            SubmissionMode::Queue | SubmissionMode::Steer => {
                ensure!(
                    self.state.attachment_support,
                    "Update Grove on the host to queue or steer prompts"
                );
                Op::Continue(draft.prompt.clone(), mode == SubmissionMode::Steer)
            }
        };
        self.send_draft(draft, op)?;
        cx.notify();
        Ok(())
    }
    fn send_draft(&mut self, draft: RemoteDraft, op: Op) -> Result<()> {
        ensure!(
            self.draft.is_none(),
            "Waiting for the last message on this computer"
        );
        ensure!(
            self.state.attachment_support || draft.selection.empty(),
            "Update Grove on the host to send attachments"
        );
        let operation = random();
        let launch = matches!(op, Op::Start { .. });
        let outgoing = if draft.selection.empty() {
            op.clone()
        } else {
            Op::Outgoing(Box::new(op.clone()), draft.selection.clone())
        };
        self.enqueue(&self.target, outgoing, operation.clone())?;
        // Queued prompts stay in the queue. A steer enters the transcript
        // immediately and follows the same receipt/echo lifecycle as a send.
        let outgoing = matches!(op, Op::Prompt(_) | Op::Continue(_, true)).then(|| {
            let mut message = draft.pending_bubble(&format!("remote-pending-{operation}"));
            if matches!(op, Op::Continue(_, true)) {
                message["localSteering"] = true.into();
            }
            message
        });
        let previous_user = self
            .state
            .conversation
            .as_ref()
            .and_then(|c| c.latest_user_id())
            .map(str::to_owned);
        self.pending = Some(op);
        self.pending_workspace = self.target.local_workspace;
        self.draft = Some(HomeDraft {
            source: self.target.clone(),
            last_probe: None,
            cleared_on_home: false,
            outgoing,
            previous_user,
            accepted: false,
            captured: draft,
            generation: self.target.generation.clone(),
            session: (!launch).then_some(self.target.session),
            operation,
            launch: None,
            since: Instant::now(),
        });
        self.status = self.pending_label().unwrap_or_default().into();
        Ok(())
    }
    pub(crate) fn send(&mut self, op: Op) -> Result<()> {
        self.send_to(&self.target.clone(), op)
    }
    fn send_to(&mut self, target: &Target, op: Op) -> Result<()> {
        if matches!(op, Op::Session(crate::remote::SessionCommand::Fork { .. })) {
            ensure_send_confirmed(self.draft.as_ref().map(|d| d.accepted))?;
        }
        self.enqueue(target, op.clone(), random())?;
        if matches!(op, Op::Input(_) | Op::Resize(..)) {
            self.screen.live(self.state.terminal_frame.as_ref());
        }
        if !matches!(op, Op::Inspect) {
            self.awaiting_checkout = matches!(op, Op::Repository(_)) && op.passive();
            self.closing_session = matches!(op, Op::FinishSession).then_some(target.session);
            self.closing_comments = self.closing_session.and_then(|id| {
                self.comment_roots
                    .get(&(target.generation.clone(), id))
                    .cloned()
            });
            self.pending = Some(op);
            self.pending_workspace = self.target.local_workspace;
            self.status = self.pending_label().unwrap_or_default().into();
        }
        Ok(())
    }
    pub(crate) fn suggest(&self, target: &Target, query: String) -> bool {
        self.supports_development()
            && self.matches_session(target)
            && self.enqueue(target, Op::Suggest(query), random()).is_ok()
    }
    fn enqueue(&self, target: &Target, op: Op, id: String) -> Result<()> {
        ensure!(
            self.online && self.pending.is_none(),
            "Wait for the current action"
        );
        self.queue_request(target, op, id)
    }
    fn queue_request(&self, target: &Target, op: Op, id: String) -> Result<()> {
        ensure!(self.online, self.unavailable_label());
        let mut target = target.clone();
        if self.key == local::KEY {
            ensure!(
                target.local_workspace.is_none()
                    || target.local_workspace == self.target.local_workspace,
                "Workspace changed"
            );
            target.local_workspace = self.target.local_workspace;
            if matches!(op, Op::Inspect) {
                self.select_local_target(&target);
                return Ok(());
            }
        }
        let worker = self.worker.as_ref().context(self.unavailable_label())?;
        let request = Request { target, op, id };
        if self.key == local::KEY
            && matches!(
                request.op,
                Op::Start { .. } | Op::Prompt(_) | Op::Continue(..) | Op::Outgoing(..)
            )
        {
            if let Some(handle) = &self.monitor {
                return handle.submit_local(self.connection, request, worker);
            }
        }
        worker
            .try_send((self.connection, client::Job::Command(request)))
            .map_err(|_| anyhow::anyhow!("The server is busy. Try again."))?;
        Ok(())
    }
    fn invitation_link(&mut self, copy: bool, cx: &mut Context<Self>) -> Result<String> {
        self.service.update(cx, |s, cx| -> Result<String> {
            let workspace = cx
                .global::<crate::settings::SettingsState>()
                .store
                .workspaces
                .active;
            let code = if copy {
                let (code, grant, started) = s
                    .host
                    .invitation
                    .as_ref()
                    .context("Create a new invitation")?;
                ensure!(
                    grant.workspace == workspace
                        && grant.access == self.invite_access
                        && started.elapsed().as_secs() < 300,
                    "Create a new invitation"
                );
                code.clone()
            } else {
                random()
            };
            let link = if s.direct || s.host.listener.is_none() {
                invitation::create(&s.host.identity, &code)?
            } else {
                format!("{}.{}", s.host.identity.public, code)
            };
            if s.host.listener.is_none() {
                s.host.listener = Some(Listener::start(
                    s.host.identity.clone(),
                    true,
                    s.tx.clone(),
                )?);
                s.direct = true;
            }
            if !copy {
                s.host.invitation = Some((
                    code,
                    Grant {
                        workspace,
                        access: self.invite_access,
                    },
                    Instant::now(),
                ));
            }
            self.status.clear();
            cx.notify();
            Ok(link)
        })
    }
    fn action(&mut self, action: Ui, w: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        if local::enabled() && self.server_control(&action, cx) {
            return Ok(());
        }
        match action {
            Ui::Page(page) => {
                self.focus.focus(w, cx);
                self.epoch += 1;
                self.discovery = None;
                self.found.clear();
                self.page = page;
                self.renaming = None;
                self.finding = false;
                self.cancel_pairing = None;
                self.alternatives = false;
                self.code_error = None;
                self.code_input.update(cx, |i, cx| i.set_value("", w, cx));
                self.invite_error = None;
                if page == Page::Share {
                    self.invite_access = Access::Development;
                }
                self.refresh_countdown(cx);
                self.status.clear();
                self.number = None;
                if page == Page::Connect {
                    self.code_input.read(cx).focus_handle(cx).focus(w, cx);
                }
            }
            Ui::ShowCode => {
                self.service.update(cx, Service::show_code)?;
                self.status.clear();
                self.alternatives = false;
            }
            Ui::FindCode => self.find_code(w, cx)?,
            Ui::Alternatives => {
                self.alternatives = !self.alternatives;
                if self.page == Page::Connect {
                    if self.alternatives {
                        self.scan(cx);
                        self.invitation.read(cx).focus_handle(cx).focus(w, cx);
                    } else {
                        self.epoch += 1;
                        self.discovery = None;
                        self.found.clear();
                        self.status.clear();
                        self.code_input.read(cx).focus_handle(cx).focus(w, cx);
                    }
                }
            }
            Ui::Scan => self.scan(cx),
            Ui::Retry => {
                // Wake the existing worker so a pending invite or operation receipt survives.
                ensure!(!self.online, "Already connected");
                self.monitor
                    .as_ref()
                    .context("Reconnect from Computers")?
                    .retry();
                self.phase = LinkPhase::Recovering;
                self.status = if self.key == local::KEY {
                    "Waiting for the local Grove server…"
                } else {
                    "Reconnecting…"
                }
                .into();
                self.diagnostic = None;
            }
            Ui::SideChat => {
                self.awaiting_checkout = false;
                self.result = None;
                self.checkout_page = None;
                self.files_open = false;
                self.remote_files = None;
                self.side_chat_open = !self.side_chat_open;
            }
            Ui::Files => {
                ensure!(
                    self.access == Access::Development,
                    "File access is unavailable"
                );
                if self.files_open {
                    self.awaiting_checkout = false;
                    self.files_open = false;
                    self.checkout_page = None;
                    self.result = None;
                } else {
                    if self.state.parity {
                        let source = fleet::FilesSource::session(self, cx.entity_id())
                            .context("Choose an available worktree")?;
                        let restore_checkout = self.checkout_open;
                        self.remote_files = Some(fleet::RemoteFiles::new(
                            source,
                            w,
                            cx,
                            move |this, w, cx| {
                                this.files_open = false;
                                this.remote_files = None;
                                this.checkout_open = restore_checkout;
                                this.focus.focus(w, cx);
                            },
                        ));
                    } else {
                        self.send(Op::Repository(Repo::Files(String::new())))?;
                    }
                    self.awaiting_checkout = false;
                    self.file_path.update(cx, |i, cx| i.set_value("", w, cx));
                    self.side_chat_open = false;
                    self.checkout_page = None;
                    self.result = None;
                    self.files_open = true;
                }
            }
            Ui::Checkout => {
                let show = !self.checkout_visible();
                self.awaiting_checkout = false;
                self.checkout_page = None;
                self.result = None;
                self.files_open = false;
                self.remote_files = None;
                self.side_chat_open = false;
                if self.narrow_conversation() {
                    self.checkout_width_override = show;
                } else {
                    self.checkout_open = show;
                }
                // Artifact-only browsing must not acquire the host control lease.
                // On capable hosts Status remains an explicit checkout action.
                if show
                    && !self.state.artifact_support
                    && self.pending.is_none()
                    && self.access == Access::Development
                    && self.online
                {
                    self.send(Op::Repository(Repo::Status))?;
                }
                self.sync_artifacts();
            }
            Ui::CopyLink => {
                let service = self.service.read(cx);
                ensure!(
                    service.discoverable(),
                    "Make this computer visible again first."
                );
                let link = nearby::pairing_link(&service.host.identity.public)?;
                cx.write_to_clipboard(ClipboardItem::new_string(link));
                self.status =
                    "Link copied. Paste it on the other computer, then compare numbers.".into();
            }
            Ui::Advertise => self.service.update(cx, Service::advertise)?,
            Ui::Nearby(key, route) => {
                let computer = self
                    .found
                    .iter()
                    .find(|row| row.key == key && row.primary() == route)
                    .context("Computer changed. Select it again.")?;
                self.nearby(key, computer.addresses(), w, cx);
            }
            Ui::Allow(number, access) => self
                .service
                .update(cx, |s, cx| s.allow(number, access, cx))?,
            Ui::Change(key, access) => self.service.update(cx, |s, cx| -> Result<()> {
                let mut book = s.host.book.clone();
                book.grants
                    .get_mut(&key)
                    .context("Access already removed")?
                    .access = access;
                book.save()?;
                s.host.invalidate(&key);
                s.host.book = book;
                cx.notify();
                Ok(())
            })?,
            Ui::SnippetDestination(value) => {
                ensure!(
                    self.state
                        .checkouts
                        .get(&self.target.project)
                        .is_some_and(|rows| rows.iter().any(|(p, _)| p == &value)),
                    "Checkout changed"
                );
                if let Some(Op::Snippet { checkout, .. }) = &mut self.confirm {
                    *checkout = value;
                }
            }
            Ui::CopyTerminal => {
                if let Some(text) = self.screen.copy_text() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
            }
            Ui::LiveTerminal => self.screen.live(self.state.terminal_frame.as_ref()),
            Ui::Keyboard => {
                self.screen.live(self.state.terminal_frame.as_ref());
                self.keyboard.focus(w, cx);
            }
            Ui::Back if self.key.is_empty() && self.page != Page::Hub => {
                self.action(Ui::Page(Page::Hub), w, cx)?;
            }
            Ui::Back => {
                self.awaiting_checkout = false;
                if !self.managed {
                    self.disconnect(w, cx);
                }
                if self.separate {
                    w.remove_window();
                } else {
                    cx.emit(Back);
                }
            }
            Ui::Window => {
                let service = self.service.clone();
                cx.open_window(gpui::WindowOptions::default(), move |w, cx| {
                    w.set_window_title("Grove · Computers");
                    let panel = cx.new(|cx| Self::new(service, true, w, cx));
                    panel.read(cx).focus.clone().focus(w, cx);
                    cx.new(|cx| gpui_component::Root::new(panel, w, cx))
                })?;
            }
            Ui::Share(direct) => self.service.update(cx, |s, cx| -> Result<()> {
                ensure!(s.host.listener.is_none(), "Sharing already enabled");
                s.host.listener = Some(Listener::start(
                    s.host.identity.clone(),
                    direct,
                    s.tx.clone(),
                )?);
                s.direct = direct;
                if direct && s.advertise(cx).is_err() {
                    self.status =
                        "Sharing on. Nearby discovery unavailable. Use a private invitation."
                            .into();
                    cx.notify();
                    return Ok(());
                }
                self.status = if direct {
                    "Nearby sharing enabled"
                } else {
                    "Sharing via SSH only"
                }
                .into();
                cx.notify();
                Ok(())
            })?,
            Ui::Disable => self.service.update(cx, |s, cx| {
                self.alternatives = false;
                s.code = None;
                s.beacon = None;
                s.request = None;
                s.direct = false;
                s.host.listener = None;
                s.host.invitation = None;
                s.host.release();
                self.status = "Sharing stopped".into();
                cx.notify();
            }),
            Ui::Invite | Ui::CopyInvite => {
                let link = self.invitation_link(matches!(action, Ui::CopyInvite), cx)?;
                cx.write_to_clipboard(ClipboardItem::new_string(link));
            }
            Ui::Rename(key) => {
                let book = &self.service.read(cx).host.book;
                ensure!(book.hosts.contains_key(&key), "Computer removed");
                let name = book.label(&key).cloned().unwrap_or_default();
                self.renaming = Some(key);
                self.status.clear();
                self.alias.update(cx, |input, cx| {
                    input.set_value(name, w, cx);
                    input.focus(w, cx);
                    input.set_selected_range(0..input.value().len(), cx);
                });
            }
            Ui::SaveName => {
                let key = self.renaming.clone().context("Choose a computer")?;
                let value = self.alias.read(cx).value().to_string();
                self.service.update(cx, |s, cx| -> Result<()> {
                    let mut book = s.host.book.clone();
                    book.rename(&key, &value)?;
                    if local::enabled() {
                        local::manage(vec!["rename-computer".into(), key, value])
                            .map_err(anyhow::Error::msg)?;
                    } else {
                        book.save()?;
                    }
                    s.host.book = book;
                    cx.notify();
                    Ok(())
                })?;
                self.action(Ui::Page(Page::Hub), w, cx)?;
            }
            Ui::Revoke(ref key) | Ui::Forget(ref key) => {
                self.service.update(cx, |s, cx| -> Result<()> {
                    let mut book = s.host.book.clone();
                    if matches!(action, Ui::Revoke(_)) {
                        book.grants.remove(key);
                        s.host.invalidate(key);
                    } else {
                        book.hosts.remove(key);
                        book.names.remove(key);
                        book.aliases.remove(key);
                    }
                    book.save()?;
                    s.host.book = book;
                    cx.notify();
                    Ok(())
                })?;
            }
            Ui::Route(key) => {
                let route = self.address.read(cx).value().trim().to_owned();
                ensure!(route.len() <= 255, "Address too long");
                ensure!(!route.is_empty(), "Enter a new address below first");
                self.connect(key, vec![route], String::new(), w, cx);
            }
            Ui::Pair => {
                let route = self.address.read(cx).value().trim().to_owned();
                let invite = self.invitation.read(cx).value().trim().to_owned();
                self.invite_error = None;
                if invite.starts_with("grove://invite/") {
                    let (key, routes, code) = invitation::parse(&invite)?;
                    ensure!(
                        key != self.service.read(cx).host.identity.public,
                        "Use this invitation on another computer"
                    );
                    self.invitation.update(cx, |i, cx| i.set_value("", w, cx));
                    self.connect(key, routes, code, w, cx);
                    return Ok(());
                }
                if invite.starts_with("grove://") {
                    let (address, key) = nearby::parse_link(&invite)?;
                    ensure!(
                        key != self.service.read(cx).host.identity.public,
                        "Use the link on the other computer"
                    );
                    self.invitation.update(cx, |i, cx| i.set_value("", w, cx));
                    self.page = Page::Connect;
                    self.nearby(key.to_owned(), vec![address.to_owned()], w, cx);
                    return Ok(());
                }
                ensure!(
                    self.page == Page::Manual,
                    "Paste a Grove invitation. For an older code, use Advanced."
                );
                ensure!(route.len() <= 255, "Address too long");
                let (key, token) = invite
                    .split_once('.')
                    .context("Paste the invitation from the host")?;
                ensure!(
                    key.len() == 43 && token.len() == 43 && !route.is_empty(),
                    "Check the address and invitation"
                );
                ensure!(
                    key != self.service.read(cx).host.identity.public,
                    "Choose another Grove instance"
                );
                self.invitation.update(cx, |i, cx| i.set_value("", w, cx));
                self.connect(key.into(), vec![route], token.into(), w, cx);
            }
            Ui::Open(key) => {
                let routes = self
                    .service
                    .read(cx)
                    .host
                    .book
                    .hosts
                    .get(&key)
                    .context("Machine no longer saved")?
                    .clone();
                self.connect(key, routes, String::new(), w, cx);
            }
            Ui::Disconnect => self.disconnect(w, cx),
            Ui::OpenCheckoutBrowse(target, query) => {
                ensure!(
                    self.online
                        && self.access == Access::Development
                        && self.state.parity
                        && self.draft.is_none()
                        && self.confirm.is_none()
                        && target.session == 0
                        && target.generation == self.state.generation
                        && self
                            .state
                            .checkouts
                            .get(&target.project)
                            .is_some_and(|rows| rows.iter().any(|row| row.0 == target.checkout)),
                    "Choose an available checkout"
                );
                // Inspect retargets the worker's poll without an acknowledgement.
                // Queue the scoped passive read immediately behind it.
                self.action(Ui::Select(target), w, cx)?;
                if matches!(
                    query,
                    Browse::Directory(_) | Browse::Find(_) | Browse::File(_)
                ) {
                    self.checkout_tool = Some(CheckoutTool::Files);
                }
                self.send(Op::Repository(Repo::Browse(query, 0)))?;
            }
            Ui::CheckoutTool(tool) => {
                ensure!(
                    self.access == Access::Development
                        && self.online
                        && self.pending.is_none()
                        && self.confirm.is_none(),
                    "Checkout unavailable"
                );
                self.checkout_tool = (self.checkout_tool != Some(tool)).then_some(tool);
                let field = match self.checkout_tool {
                    Some(CheckoutTool::Files) => Some(&self.file_path),
                    Some(CheckoutTool::Commit) => Some(&self.commit_message),
                    Some(CheckoutTool::Publish) => Some(&self.publish_remote),
                    Some(CheckoutTool::Create) => Some(&self.worktree_name),
                    _ => None,
                };
                if let Some(field) = field {
                    field.read(cx).focus_handle(cx).focus(w, cx);
                } else {
                    self.focus.focus(w, cx);
                }
            }
            Ui::Select(mut target) => {
                if self.key == local::KEY && target.local_workspace.is_none() {
                    target.local_workspace = self.target.local_workspace;
                }
                // Sidebar cards carry no turn. Reselecting the live session
                // may produce an identical snapshot and no further refresh.
                if self.key == local::KEY && self.matches_session(&target) {
                    target.turn.clone_from(&self.target.turn);
                }
                let navigating_during_send = self.managed
                    && self.draft.is_some()
                    && (target.session != 0
                        || self
                            .draft
                            .as_ref()
                            .is_some_and(|d| d.matches_launch(&target)))
                    && target.generation == self.target.generation
                    && matches!(
                        self.pending,
                        None | Some(Op::Start { .. } | Op::Prompt(_) | Op::Continue(..))
                    );
                let background = self.key == local::KEY
                    && self.pending.is_some()
                    && (self.pending_workspace != self.target.local_workspace
                        || matches!(self.pending, Some(Op::Catalog { detailed: true, .. })));
                if !navigating_during_send && !background {
                    ensure!(self.pending.is_none(), "Wait for the current action");
                    ensure_send_confirmed(self.draft.as_ref().map(|d| d.accepted))?;
                }
                if self.draft.is_some()
                    && target.session == self.target.session
                    && target.generation == self.target.generation
                {
                    return Ok(());
                }
                if self.draft.as_ref().is_some_and(|d| d.accepted) {
                    self.acknowledge_before_switch(w, cx);
                }
                // Queue the read before changing selection. It never consumes a command reply.
                self.queue_request(&target, Op::Inspect, random())?;
                self.buffer.clear();
                self.focus.focus(w, cx);
                self.remember(cx);
                self.status.clear();
                self.side_chat_open = false;
                if self.target.session != target.session
                    || self.target.generation != target.generation
                {
                    self.checkout_width_override = false;
                }
                self.checkout_open =
                    checkout_on_selection(&self.target, &target, self.checkout_open);
                self.archive = None;
                self.artifacts = artifact_panel::Panel::default();
                self.files_open = false;
                if self.key == local::KEY && target.session != self.target.session {
                    // Returning to the previous row before the next poll must
                    // not make its old turn actionable again.
                    self.state.selected = 0;
                    self.state.conversation = None;
                    self.state.side_chat = None;
                    self.state.turn = None;
                }
                self.target = target;
                self.restore(w, cx);
                self.checkout_page = None;
                self.result = None;
                self.confirm = None;
                self.state.text.clear();
                self.state.approval = None;
                self.state.question = None;
                self.state.terminal = false;
                self.screen = terminal_panel::Screen::default();
            }
            Ui::Call(op) => {
                if can_send_directly(&op) {
                    self.send(op)?;
                } else {
                    self.focus.focus(w, cx);
                    self.confirm = Some(op);
                }
            }
            Ui::Confirm => {
                let op = self.confirm.take().context("Action expired")?;
                self.send(op)?;
            }
            Ui::Cancel => self.confirm = None,
            Ui::CloseResult => {
                if self.pending.is_none() && self.online {
                    if let Some(parent) = self
                        .checkout_page
                        .as_ref()
                        .and_then(|(query, _, _)| checkout_parent(query))
                    {
                        return self.send(Op::Repository(Repo::Browse(parent, 0)));
                    }
                }
                self.awaiting_checkout = false;
                self.checkout_page = None;
                self.result = None;
                self.focus.focus(w, cx);
                if self.managed && self.target.session == 0 {
                    self.action(Ui::Back, w, cx)?;
                }
            }
        }
        Ok(())
    }
}
fn can_send_directly(op: &Op) -> bool {
    matches!(op, Op::Launch(name) if name == "Terminal")
        || matches!(
            op,
            Op::Repository(
                Repo::Status
                    | Repo::Diff
                    | Repo::Worktrees
                    | Repo::Files(_)
                    | Repo::Read(_)
                    | Repo::Browse(..)
            ) | Op::TerminalPage(_)
                | Op::Input(_)
                | Op::Resize(..)
                | Op::Prompt(_)
        )
}

#[test]
fn terminal_launch_skips_confirmation_but_scripts_and_agents_require_it() {
    assert!(can_send_directly(&Op::Launch("Terminal".into())));
    assert!(!can_send_directly(&Op::Script("build".into())));
    for agent in ["Codex", "Claude"] {
        assert!(!can_send_directly(&Op::Launch(agent.into())));
    }
}

fn checkout_parent(query: &Browse) -> Option<Browse> {
    match query {
        Browse::Hunk(..) => Some(Browse::Changes),
        Browse::Commit(_) => Some(Browse::History),
        Browse::Directory(path) | Browse::File(path) if !path.is_empty() => {
            // A Windows host uses backslashes even on a Unix controller.
            let parent = path
                .trim_end_matches(['/', '\\'])
                .rsplit_once(['/', '\\'])
                .map_or("", |(p, _)| p);
            Some(Browse::Directory(parent.into()))
        }
        _ => None,
    }
}

// Switching the inspected session also switches which receipts the host reports.
fn ensure_send_confirmed(accepted: Option<bool>) -> Result<()> {
    ensure!(
        accepted != Some(false),
        "Waiting for the host to confirm your message"
    );
    Ok(())
}

fn checkout_on_selection(current: &Target, next: &Target, open: bool) -> bool {
    if current.session == next.session && current.generation == next.generation {
        open
    } else {
        next.session != 0
    }
}

#[test]
fn remote_checkout_opens_on_entry_and_respects_dismissal() {
    let home = Target::default();
    let first = Target {
        session: 1,
        ..Default::default()
    };
    let second = Target {
        session: 2,
        ..Default::default()
    };
    assert!(checkout_on_selection(&home, &first, false));
    assert!(!checkout_on_selection(&first, &first, false));
    assert!(checkout_on_selection(&first, &first, true));
    assert!(checkout_on_selection(&first, &second, false));
    assert!(!checkout_on_selection(&second, &home, true));
}

#[test]
fn remote_checkout_back_tracks_the_host_hierarchy() {
    let query = Browse::Hunk("src/main.rs".into(), true);
    assert!(matches!(checkout_parent(&query), Some(Browse::Changes)));
    assert!(matches!(
        checkout_parent(&Browse::Commit("f".repeat(40))),
        Some(Browse::History)
    ));
    for path in ["src/main.rs", r"src\main.rs"] {
        assert!(
            matches!(checkout_parent(&Browse::File(path.into())), Some(Browse::Directory(p)) if p == "src")
        );
    }
    assert!(checkout_parent(&Browse::Directory(String::new())).is_none());
    assert!(checkout_parent(&Browse::Changes).is_none());
}

/// Keep fresh LAN candidates ahead of stale routes, and try the relay last.
/// Addresses added explicitly (including SSH) survive a new invitation.
fn merged_routes(fresh: &[String], saved: &[String]) -> Vec<String> {
    let mut routes = Vec::new();
    for route in fresh.iter().chain(saved) {
        if !routes.contains(route) {
            routes.push(route.clone());
        }
    }
    routes.sort_by_key(|route| route.starts_with("relay:"));
    routes
}

#[test]
fn pairing_keeps_manual_routes_and_prioritizes_new_local_addresses() {
    let old = [
        "192.168.0.2:47219".into(),
        "relay:host".into(),
        "ssh:studio".into(),
    ];
    let fresh = ["192.168.1.2:47219".into(), "relay:host".into()];
    let routes = merged_routes(&fresh, &old);
    assert_eq!(
        routes,
        [
            "192.168.1.2:47219",
            "192.168.0.2:47219",
            "ssh:studio",
            "relay:host"
        ]
    );
    assert_eq!(merged_routes(&fresh, &routes), routes);
}

mod pairing;
mod render;
use pairing::Page;

#[cfg(all(test, target_os = "linux"))]
mod network_qa;

#[cfg(test)]
#[gpui::test]
fn local_reselection_keeps_steering_bound_to_the_current_turn(cx: &mut gpui::TestAppContext) {
    use grove_core::codex::SubmissionMode;
    cx.update(super::tests::init);
    let (shell, cx) = cx.add_window_view(Shell::new);
    cx.run_until_parked();
    cx.update(|w, cx| {
        let view = shell.read(cx).sidebar.read(cx).remote_home_view();
        shell.update(cx, |shell, cx| shell.open_machines(w, cx));
        let panel = shell.read(cx).machines.clone().unwrap();
        panel.update(cx, |p, cx| {
            let (tx, rx) = mpsc::sync_channel(2);
            p.worker = Some(tx);
            p.key = local::KEY.into();
            p.online = true;
            p.managed = true;
            p.access = Access::Development;
            p.state.attachment_support = true;
            p.state.generation = "host".into();
            p.state.selected = 7;
            let row = Target {
                generation: p.state.generation.clone(),
                session: p.state.selected,
                local_workspace: Some(1),
                ..Default::default()
            };
            let turn = Some("busy-turn".to_owned());
            p.target = row.clone();
            p.target.turn.clone_from(&turn);
            p.state.turn.clone_from(&turn);
            p.action(Ui::Select(row.clone()), w, cx).unwrap();
            let draft = RemoteDraft {
                destination: None,
                view: view.downgrade(),
                text: "pause".into(),
                prompt: "pause".into(),
                selection: std::sync::Arc::default(),
            };
            p.follow_up(&row, draft, SubmissionMode::Steer, cx).unwrap();
            let (_, client::Job::Command(send)) = rx.try_recv().unwrap() else {
                panic!()
            };
            assert!(matches!(send.op, Op::Continue(_, true)));
            assert_eq!(send.target.turn, turn);
            p.receive(
                Update::Offline {
                    reason: "offline".into(),
                    unsent: vec![send.id],
                },
                w,
                cx,
            );
            assert!(p.draft.is_none());
            assert!(!p.can_retry_prompt(&row, &turn));
            p.online = true;
            assert!(p.can_retry_prompt(&row, &turn));
            p.target.turn = Some("another-turn".into());
            assert!(!p.can_retry_prompt(&row, &turn));
            assert!(rx.try_recv().is_err(), "never automatically replay a steer");
        });
    });
}

#[cfg(test)]
#[gpui::test]
fn remote_selection_during_send_keeps_receipt_on_source(cx: &mut gpui::TestAppContext) {
    cx.update(super::tests::init);
    let (shell, cx) = cx.add_window_view(Shell::new);
    cx.run_until_parked();
    cx.update(|w, cx| {
        let sidebar = shell.read(cx).sidebar.clone();
        let view = sidebar.read(cx).remote_home_view();
        shell.update(cx, |shell, cx| shell.open_machines(w, cx));
        let panel = shell.read(cx).machines.clone().unwrap();
        panel.update(cx, |p, cx| {
            let (tx, rx) = mpsc::sync_channel(4);
            p.worker = Some(tx);
            p.online = true;
            p.managed = true;
            p.state.attachment_support = true;
            p.target = Target {
                session: 1,
                generation: "host".into(),
                ..Default::default()
            };
            let next = Target {
                session: 2,
                ..p.target.clone()
            };
            let draft = RemoteDraft {
                destination: None,
                view: view.downgrade(),
                text: "hello".into(),
                prompt: "hello".into(),
                selection: std::sync::Arc::default(),
            };
            p.send_draft(draft.clone(), Op::Prompt("hello".into()))
                .unwrap();
            let (_, client::Job::Command(send)) = rx.try_recv().unwrap() else {
                panic!()
            };
            p.action(Ui::Select(next.clone()), w, cx).unwrap();
            assert_eq!(p.target.session, 2);
            assert!(p.pending_prompt().is_none());
            assert!(matches!(p.pending, Some(Op::Prompt(_))));
            assert!(ensure_send_confirmed(p.draft.as_ref().map(|d| d.accepted)).is_err());
            let (_, client::Job::Command(read)) = rx.try_recv().unwrap() else {
                panic!()
            };
            assert!(matches!(read.op, Op::Inspect) && read.target == next);
            p.pending = None; // Disconnect drops the in-flight command.
            let unknown = "Previous action · Outcome unknown. Check host state before repeating.";
            p.receive(Update::ActionReceipt("other".into(), unknown.into()), w, cx);
            assert!(p.draft.is_some());
            p.status.clear();
            p.receive(
                Update::ActionReceipt(send.id.clone(), unknown.into()),
                w,
                cx,
            );
            assert_eq!(p.status, "");
            p.check_background_prompt(w, cx);
            let (_, client::Job::PromptReceipt(source, id)) = rx.try_recv().unwrap() else {
                panic!()
            };
            assert!(source == send.target && id == send.id);
            p.receive(Update::PromptReceipt("stale".into(), true), w, cx);
            assert!(p.draft.is_some());
            p.receive(Update::PromptReceipt(id, true), w, cx);
            assert!(p.draft.is_none());
            assert_eq!(p.target.session, 2);

            // A late launch reply belongs to the provisional row, even after navigating away.
            p.target.session = 0;
            let card = fleet::legacy_card(&p.state, 0, "New session · Claude", "", "");
            let snapshot =
                grove_core::provider::Snapshot::new(grove_core::provider::SavedSession::empty(
                    "test".into(),
                    grove_core::provider::Provider::Claude,
                    "project".into(),
                    "/project".into(),
                ));
            let conversation =
                conversation::Conversation::launch(snapshot, &draft, &p.target, &card, w, cx);
            p.send_draft(
                draft,
                Op::Start {
                    roots: vec![],
                    settings: ModelSettings::default(),
                    agent: "Claude".into(),
                    model: None,
                    prompt: "hello".into(),
                },
            )
            .unwrap();
            p.draft.as_mut().unwrap().launch = Some((card, conversation));
            assert!(p.active_launch().is_some());
            p.action(Ui::Select(next), w, cx).unwrap();
            assert!(p.active_launch().is_none());
            p.receive(
                Update::Reply(Response::Started("host".into(), 3, String::new())),
                w,
                cx,
            );
            assert_eq!(p.target.session, 2);
            assert_eq!(p.draft.as_ref().unwrap().session, Some(3));
        });
    });
}

#[cfg(test)]
#[gpui::test]
fn identical_snapshot_repairs_stale_approval_target(cx: &mut gpui::TestAppContext) {
    cx.update(super::tests::init);
    let (shell, cx) = cx.add_window_view(Shell::new);
    cx.run_until_parked();
    cx.update(|w, cx| {
        shell.update(cx, |shell, cx| shell.open_machines(w, cx));
        let panel = shell.read(cx).machines.clone().unwrap();
        panel.update(cx, |p, cx| {
            let (tx, rx) = mpsc::sync_channel(4);
            p.worker = Some(tx);
            p.key = "qa".into();
            p.online = true;
            p.access = Access::Development;
            p.state.generation = "host".into();
            p.state.selected = 7;
            p.state.turn = Some("waiting".into());
            p.state
                .sessions
                .push((7, "Test".into(), String::new(), String::new()));
            p.target = Target {
                generation: "host".into(),
                session: 7,
                ..Default::default()
            };
            for allow in [true, false] {
                p.target.turn = None;
                assert!(!p.snapshot_current(&p.state));
                p.receive(
                    Update::Reply(Response::State(Box::new(p.state.clone()))),
                    w,
                    cx,
                );
                p.send(Op::Approve(4, serde_json::json!(12), allow))
                    .unwrap();
                let (_, client::Job::Command(call)) = rx.try_recv().unwrap() else {
                    panic!()
                };
                assert_eq!(call.target.turn.as_deref(), Some("waiting"));
                p.receive(
                    Update::Reply(Response::Error("Turn changed. Refresh first.".into())),
                    w,
                    cx,
                );
                let (_, client::Job::Command(refresh)) = rx.try_recv().unwrap() else {
                    panic!()
                };
                assert!(matches!(refresh.op, Op::Inspect));
                assert!(rx.try_recv().is_err(), "never replay an approval");
            }
        });
    });
}
