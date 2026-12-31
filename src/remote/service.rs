use super::*;
use grove_core::provider::{self, Action, Provider, SavedSession};
use grove_runtime::{Ownership, Process, Runtime};

pub fn run(args: Vec<String>) -> Result<()> {
    if args
        .first()
        .is_some_and(|a| a != "serve" && !a.starts_with("--"))
    {
        return admin::client(args);
    }
    if args.iter().any(|a| a == "--version") {
        println!("grove-server {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if args.iter().any(|a| a == "--help") {
        println!("{}", admin::USAGE);
        return Ok(());
    }
    let ssh_only = args.iter().any(|a| a == "--ssh-only");
    ensure!(
        !ssh_only || !args.iter().any(|a| a == "--share"),
        "Choose one sharing mode"
    );
    let port = if let Some(index) = args.iter().position(|a| a == "--ssh-port") {
        ensure!(ssh_only, "--ssh-port requires --ssh-only");
        args.get(index + 1)
            .context("Missing loopback port")?
            .parse::<u16>()?
    } else {
        PORT
    };
    let resume = args == ["serve", "--desktop", "--resume-web"];
    let desktop = resume || args == ["serve", "--desktop"];
    let restored: Option<(Vec<String>, Vec<local::BrowserResume>)> = if resume {
        use std::io::Read;
        Some(serde_json::from_reader(
            std::io::stdin().lock().take(128 * 1024),
        )?)
    } else {
        None
    };
    let root = config_dir()?;
    let deadline = Instant::now() + Duration::from_secs(12);
    let owner = loop {
        match Ownership::acquire(&root) {
            Ok(owner) => break owner,
            Err(_) if desktop && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(100));
            }
            Err(e) => return Err(e),
        }
    };
    // Capture once on the host before recovery can start a provider.
    grove_core::env_path::prepare_initial_environment();
    grove_core::env_path::initialize_login_environment();
    let mut runtime = Runtime::recover()?;
    let mut host = Host::load()?;
    if let Err(error) = local::record_owner(&owner, desktop.then_some(host.generation.as_str())) {
        tracing::warn!(%error, "Cannot record the local server owner for crash recovery");
    }
    let (tx, mut rx) = channel::channel(64);
    let live = Arc::new(AtomicBool::new(true));
    let (controls, admin_rx) = mpsc::sync_channel(16);
    local::listen(controls, host.identity.clone(), tx.clone(), live.clone())?;
    let (network, mut native) = channel::channel(64);
    let (web_tx, web_rx) = mpsc::sync_channel(32);
    let mut gateway = if let Some((web_args, browsers)) = restored {
        // Keep local access working even if a listener cannot be rebound.
        // The launching desktop checks web-url before reporting success.
        web::Gateway::resume(&web_args, web_tx.clone(), browsers).ok()
    } else if args.iter().any(|a| a == "--web") {
        Some(web::Gateway::start(&args, web_tx.clone())?)
    } else {
        None
    };
    let mut control = admin::Control::default();
    control.desktop_managed = desktop;
    let mut deferred = false;
    let mut idle_since = None;
    control.direct = args.iter().any(|a| a == "--share");
    if args.iter().any(|a| a == "--share" || a == "--ssh-only") {
        host.listener = Some(Listener::start_on(
            host.identity.clone(),
            args.iter().any(|a| a == "--share"),
            network.clone(),
            port,
        )?);
    }
    let mut jobs = Jobs::default();
    while live.load(Ordering::Acquire) {
        if let Ok((args, reply, delivered)) = admin_rx.try_recv() {
            let result = match args.first().map(String::as_str) {
                // Decide and stop on the command owner. No new job can slip between
                // an idle check and shutdown, or inherit an earlier confirmation.
                Some(mode @ ("update-if-idle" | "update-confirmed"))
                    if desktop && args.len() == 2 && args[1] == host.generation =>
                {
                    if jobs.3.active() {
                        Err(anyhow::anyhow!("Wait for worktree removal to finish"))
                    } else if mode == "update-if-idle"
                        && (!jobs.idle(&host, &runtime)
                            || gateway.as_ref().is_some_and(web::Gateway::in_use))
                    {
                        Ok("deferred".into())
                    } else {
                        let resume = local::Listeners {
                            direct: host.listener.as_ref().map(|_| control.direct),
                            web: gateway.as_ref().map(|g| g.restart_args.clone()),
                            browsers: gateway
                                .as_ref()
                                .map(web::Gateway::handover)
                                .transpose()?
                                .unwrap_or_default(),
                        };
                        let reply = serde_json::to_string(&resume)?;
                        live.store(false, Ordering::Release);
                        Ok(reply)
                    }
                }
                Some("retire-if-idle") if desktop && args.get(1) == Some(&host.generation) => {
                    // The same thread admits commands and decides when to retire.
                    // A stale probe can never stop a newer generation.
                    if gateway.is_none() && jobs.can_retire(&host, &runtime) {
                        live.store(false, Ordering::Release);
                        Ok("retiring".into())
                    } else {
                        deferred = true;
                        Ok("deferred".into())
                    }
                }
                Some(command) if command.starts_with("tree-") => {
                    jobs.3.manage(&mut runtime, &args, &jobs.0)
                }
                Some("settings" | "add" | "stop") if jobs.3.active() => {
                    Err(anyhow::anyhow!("Wait for worktree removal to finish"))
                }
                Some("web-start") if gateway.is_none() => {
                    web::Gateway::start(&args, web_tx.clone()).map(|server| {
                        gateway = Some(server);
                        "Started".into()
                    })
                }
                Some(command) if command.starts_with("web-") => {
                    let result = gateway
                        .as_ref()
                        .context("Web access disabled")
                        .and_then(|server| server.admin(&args, runtime.store.workspaces.active));
                    if command == "web-stop" {
                        gateway = None;
                    }
                    result
                }
                _ => control.run(&args, &mut host, &mut runtime, &network, &live),
            };
            let _ = reply.send(result.map_err(|e| e.to_string()));
            if !live.load(Ordering::Acquire) {
                // The admin worker must flush the shutdown acknowledgement
                // before the process returns and drops its worker threads.
                let _ = delivered.recv_timeout(Duration::from_secs(2));
                break;
            }
        }
        runtime.poll();
        jobs.poll(&mut host, &mut runtime);
        for (input, desktop) in [(&mut rx, true), (&mut native, false)] {
            if let Ok(event) = input.try_recv() {
                if !desktop && control.pairing(&event, &host) {
                    if let Event::Nearby(request) = event {
                        control.pending = Some(request);
                    }
                    continue;
                }
                let changed = matches!(&event, Event::Finished(..))
                    || matches!(&event,Event::Call(_,_,r,_) if !r.op.passive());
                // Only the installation-authenticated socket enters this branch.
                // A paired device or browser can never override its grant.
                let grant = desktop.then(|| Grant {
                    workspace: match &event {
                        Event::Call(_, _, req, _) => req.target.local_workspace,
                        _ => None,
                    }
                    .unwrap_or(runtime.store.workspaces.active),
                    access: Access::Development,
                });
                host.route(
                    event,
                    grant.as_ref(),
                    |host, grant, connection, req, reply| {
                        jobs.handle(host, &mut runtime, grant, connection, req, reply)
                    },
                );
                if changed {
                    runtime.changed();
                    journal(&host);
                }
            }
        }
        if let Ok(call) = web_rx.try_recv() {
            if call.browser.active() {
                let changed = matches!(&call.event,Event::Call(_,_,r,_) if !r.op.passive());
                host.route(
                    call.event,
                    Some(&call.browser.grant),
                    |host, g, c, r, reply| jobs.handle(host, &mut runtime, g, c, r, reply),
                );
                if changed {
                    runtime.changed();
                    journal(&host);
                }
            }
        }
        if let Some(web) = &gateway {
            web.revision.store(runtime.revision(), Ordering::Release);
        }
        // A client owns its current generation until it detaches. Do not
        // invalidate a live view, its drafts or a pending confirmation.
        if deferred {
            if gateway.is_some() || !jobs.can_retire(&host, &runtime) {
                idle_since = None;
            } else if idle_since.get_or_insert_with(Instant::now).elapsed()
                >= Duration::from_secs(5)
            {
                live.store(false, Ordering::Release);
            }
        }
        // Local IPC wakes the runtime immediately. Continue polling providers,
        // PTYs and network clients at the existing cadence while idle.
        thread::park_timeout(Duration::from_millis(10));
    }
    host.listener = None;
    if let Err(error) = local::record_owner(&owner, None) {
        tracing::warn!(%error, "Cannot clear local server ownership");
    }
    let _ = fs_err::remove_file(local::path()?);
    runtime.shutdown()
}

mod admin;
mod changes;
mod closed;
mod feedback;
mod inspect;
pub(super) mod picker_sessions;
mod registration;
mod sessions;
mod web;
mod workspace;
fn journal(host: &Host) {
    if let Err(error) = Host::persist_activity(&host.receipts) {
        tracing::error!(%error,"Unable to persist action outcomes");
    }
}

#[derive(Default)]
struct Jobs(
    Vec<Job>,
    Uploads,
    changes::Analyses,
    workspace::Removals,
    Vec<feedback::Pending>,
);
type Uploads = Vec<(u64, u64, Arc<attachments::Staged>)>;
struct Job {
    project: Option<String>,
    receipt: Option<(String, String)>,
    worker: thread::JoinHandle<Result<Response>>,
    reply: mpsc::Sender<Response>,
}

impl Jobs {
    fn can_retire(&self, host: &Host, runtime: &Runtime) -> bool {
        host.listener.is_none() && self.idle(host, runtime)
    }

    fn idle(&self, host: &Host, runtime: &Runtime) -> bool {
        !host
            .connections
            .values()
            .flatten()
            .any(|flag| flag.strong_count() > 0)
            && self.0.is_empty()
            && self.1.is_empty()
            && !self.2.active()
            && self.4.is_empty()
            && !self.3.active()
            && !host.side_chats.borrow().busy()
            && runtime
                .sessions
                .iter()
                .all(|(id, session)| match &session.process {
                    Process::Terminal(term) => term.exit.is_some(),
                    Process::Agent(agent) => {
                        !agent.blocks_upgrade() && !host.submissions.unsettled(*id, &agent.state)
                    }
                })
    }

    fn poll(&mut self, host: &mut Host, rt: &mut Runtime) {
        self.4.retain_mut(|p| !p.poll(host, rt));
        self.3.poll(rt);
        self.2.poll(rt);
        self.1.retain(|(id, submission, upload)| {
            let Some(Process::Agent(agent)) = rt.sessions.get(id).map(|s| &s.process) else {
                return false;
            };
            match attachments::outcome(&agent.state, *submission) {
                Some(true) => {
                    upload.retain();
                    false
                }
                Some(false) => false,
                None => true,
            }
        });
        while let Some(i) = self.0.iter().position(|job| job.worker.is_finished()) {
            let job = self.0.swap_remove(i);
            let result = job
                .worker
                .join()
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Worker stopped")));
            if let Some((peer, id)) = job.receipt {
                host.finish(&peer, &id, result.is_ok());
                rt.changed();
                journal(host);
            }
            let _ = job
                .reply
                .send(result.unwrap_or_else(|e| Response::Error(e.to_string())));
        }
    }

    fn handle(
        &mut self,
        host: &Host,
        rt: &mut Runtime,
        g: &Grant,
        c: Connection,
        mut req: Request,
        reply: mpsc::Sender<Response>,
    ) -> Result<Option<Response>> {
        if req.target.local_workspace.is_some() {
            ensure!(
                c.peer == local::KEY
                    && req.target.local_workspace == Some(g.workspace)
                    && rt.store.workspaces.rows.iter().any(|w| w.id == g.workspace),
                "Workspace unavailable"
            );
        }
        if let Op::RegisterProject {
            workspace,
            path,
            name,
        } = &req.op
        {
            ensure!(!self.3.active(), "Worktree removal in progress");
            ensure!(
                req.target.session == 0
                    && *workspace == registration::workspace_identity(host, &c, g)?,
                "Workspace changed. Reopen Add project."
            );
            return registration::register(rt, g, &c, path, name).map(Some);
        }
        if matches!(req.op, Op::Inspect | Op::InspectDelta) {
            return inspect::inspect(
                host,
                rt,
                g,
                &c,
                &req.target,
                matches!(req.op, Op::InspectDelta),
            )
            .map(Some);
        }
        if let Op::Archive(op @ (archive::Request::Search(..) | archive::Request::Preview(..))) =
            req.op
        {
            ensure!(
                self.0.len() < 8 && g.access >= Access::Agents,
                "History unavailable"
            );
            let scope = closed::Scope::new(rt, g.workspace, host.generation.clone());
            let access = g.access;
            let worker = thread::Builder::new().spawn(move || scope.read(&c, access, op))?;
            self.0.push(Job {
                project: None,
                receipt: None,
                worker,
                reply,
            });
            return Ok(None);
        }
        if let Op::Catalog {
            project, checkout, ..
        } = &req.op
        {
            req.target.project.clone_from(project);
            req.target.checkout.clone_from(checkout);
        }
        let t = &req.target;
        let p = if t.project.is_empty() {
            ensure!(
                sessions::allows_home(&req.op)
                    && sessions::home(rt, g.workspace).as_ref() == Some(&t.checkout),
                "Checkout unavailable"
            );
            None
        } else {
            Some(
                rt.owner(g.workspace, &t.checkout)
                    .filter(|p| p.path == t.project && !p.archived)
                    .context("Checkout unavailable")?
                    .clone(),
            )
        };
        if let Some(session) = rt.sessions.get(&t.session) {
            ensure!(
                session.projectless() == t.project.is_empty() && rt.visible(g.workspace, session),
                "Session unavailable"
            );
        }

        if matches!(
            req.op,
            Op::Launch(_)
                | Op::LaunchRoots(..)
                | Op::Start { .. }
                | Op::Repository(_)
                | Op::Script(_)
                | Op::Snippet { .. }
                | Op::Archive(archive::Request::Reopen(_))
        ) {
            ensure!(!self.3.busy(&t.project), "Worktree removal in progress");
        }
        if let Op::LaunchRoots(_, roots) | Op::Start { roots, .. } = &req.op {
            ensure!(
                !roots.iter().any(|root| rt
                    .owner(g.workspace, root)
                    .is_some_and(|p| self.3.busy(&p.path))),
                "Worktree removal in progress"
            );
        }
        if matches!(req.op, Op::Plan(_, artifacts::plan::Command::Annotation(_))) {
            ensure!(
                !self.4.iter().any(|pending| pending.session == t.session),
                "Waiting for the previous feedback"
            );
            self.4.push(feedback::Pending::start(rt, g, c, req, reply)?);
            return Ok(None);
        }
        if let Some(response) = self.2.handle(host, rt, g, &c, &req)? {
            return Ok(Some(response));
        }
        let receipt = (!req.op.passive()).then(|| (c.peer.clone(), req.id.clone()));
        let busy = self
            .0
            .iter()
            .any(|job| job.project.as_ref() == Some(&t.project));
        let project = matches!(req.op, Op::Repository(_)).then(|| t.project.clone());
        let worker = match req.op {
            Op::Session(SessionCommand::ChangeMenu { pull_request }) => {
                ensure!(
                    self.0.len() < 8 && g.access == Access::Development,
                    "Checkout unavailable"
                );
                let session = rt
                    .sessions
                    .get(&t.session)
                    .filter(|s| s.cwd == t.checkout)
                    .context("Session unavailable")?;
                let Process::Agent(agent) = &session.process else {
                    bail!("Agent required")
                };
                let scope = artifacts::Scope::new(g, t.session, &agent.state.saved);
                let running = self.2.running(rt, g.workspace);
                thread::Builder::new().spawn(move || {
                    changes::menu(&c, scope, req.target.checkout, pull_request, running)
                })?
            }
            Op::Suggest(query) => {
                ensure!(
                    self.0.len() < 8 && query.len() <= 1024,
                    "Suggestion unavailable"
                );
                // Home has no session. The development grant and checkout
                // ownership check above scope both kinds of completion.
                if t.session != 0 {
                    ensure!(
                        rt.sessions
                            .get(&t.session)
                            .is_some_and(|s| s.cwd == t.checkout
                                && rt.visible(g.workspace, s)
                                && matches!(s.process, Process::Agent(_))),
                        "Session unavailable"
                    );
                }
                thread::Builder::new().spawn(move || {
                    ensure!(c.active(), "Disconnected");
                    let paths = suggestions::file_choices(&req.target.checkout, &query);
                    Ok(Response::Suggestions(query, paths))
                })?
            }
            Op::Catalog {
                agent,
                refresh,
                detailed,
                ..
            } => {
                ensure!(self.0.len() < 8, "Host is busy");
                let saved = sessions::fresh(
                    &agent,
                    p.as_ref().map_or("", |p| p.name.as_str()),
                    &t.checkout,
                )?;
                let args = sessions::args(&rt.store, &saved)?;
                thread::Builder::new().spawn(move || {
                    ensure!(c.active(), "Disconnected");
                    let snap = if refresh {
                        grove_core::composer_catalog::retry(saved, args)
                    } else {
                        grove_core::composer_catalog::discover(saved, args)
                    }
                    .map_err(anyhow::Error::msg)?;
                    if !detailed {
                        return Ok(Response::Done("Models refreshed".into()));
                    }
                    let catalog = ModelCatalog::from_snapshot(&snap);
                    ensure!(
                        serde_json::to_vec(&catalog)?.len() < 1_048_576,
                        "Catalog too large"
                    );
                    Ok(Response::Catalog(Box::new(catalog)))
                })?
            }
            Op::Repository(op @ (Repo::PickerInspect | Repo::PickerBases)) => {
                ensure!(self.0.len() < 8 && !busy, "Checkout is busy");
                let project = p.context("Project required")?;
                let sessions = if matches!(op, Repo::PickerInspect) {
                    Some(picker_sessions::affected(rt, g, t)?.entries)
                } else {
                    None
                };
                thread::Builder::new().spawn(move || {
                    ensure!(c.active(), "Disconnected");
                    if let Some(sessions) = sessions {
                        let mut review = picker::inspect(&project, &req.target)?;
                        review.sessions = sessions;
                        Ok(Response::PickerReview(review))
                    } else {
                        picker::bases(&project, &req.target).map(Response::PickerBases)
                    }
                })?
            }
            Op::Repository(op)
                if !matches!(
                    op,
                    Repo::Create(_)
                        | Repo::Remove
                        | Repo::Worktrees
                        | Repo::PickerCreate(..)
                        | Repo::PickerRemove(..)
                ) =>
            {
                ensure!(self.0.len() < 8 && !busy, "Checkout is busy");
                thread::Builder::new().spawn(move || {
                    ensure!(c.active(), "Disconnected");
                    checkout::run(p.as_ref().context("Project required")?, &req.target, op)
                })?
            }
            _ => {
                ensure!(
                    !busy || !matches!(req.op, Op::Repository(_)),
                    "Checkout is busy"
                );
                return dispatch(host, rt, g, c, req, p, &mut self.1).map(Some);
            }
        };
        self.0.push(Job {
            project,
            receipt,
            worker,
            reply,
        });
        Ok(None)
    }
}
fn dispatch(
    host: &Host,
    rt: &mut Runtime,
    g: &Grant,
    c: Connection,
    req: Request,
    p: Option<grove_core::storage::Project>,
    uploads: &mut Uploads,
) -> Result<Response> {
    let t = &req.target;
    let started = |id| Response::Started(host.generation.clone(), id, req.id.clone());
    let done = || Response::Done("Dispatched to host".into());
    match req.op {
        Op::Repository(Repo::PickerCreate(name, base)) => {
            ensure!(c.active(), "Disconnected");
            let result = picker::create(p.as_ref().context("Project required")?, t, &name, &base);
            rt.refresh();
            return result.map(Response::PickerDone);
        }
        Op::Repository(Repo::PickerRemove(review, discard)) => {
            ensure!(
                !host.side_chats.borrow().busy_in(&t.checkout),
                "Wait for side chat to finish."
            );
            let result = picker_sessions::remove(
                rt,
                g,
                &c,
                p.as_ref().context("Project required")?,
                t,
                &review,
                discard,
            );
            rt.refresh();
            return result;
        }
        Op::Repository(op) => {
            if matches!(op, Repo::Remove) {
                ensure!(
                    !rt.sessions
                        .values()
                        .any(|s| s.paths().any(|path| path == t.checkout)),
                    "Close sessions before removing this checkout"
                );
            }
            let refresh = matches!(op, Repo::Create(_) | Repo::Remove | Repo::Worktrees);
            let response = checkout::run(p.as_ref().context("Project required")?, t, op)?;
            if refresh {
                rt.refresh();
            }
            return Ok(response);
        }
        Op::Archive(request) => return sessions::archive(rt, g, t, request, req.id),
        Op::LaunchRoots(agent, roots) => {
            ensure!(c.active(), "Disconnected");
            return Ok(started(sessions::launch_roots(rt, g, t, agent, roots)?));
        }
        Op::Launch(ref name) if name == "Terminal" => {
            return Ok(started(sessions::shell(rt, &t.checkout, None)?))
        }
        Op::Script(id) => {
            let e = p
                .context("Project required")?
                .scripts
                .effective_entries()
                .into_iter()
                .find(|e| e.id == id)
                .context("Unknown script")?;
            let grove_core::storage::ProjectActionKind::Shell { command } = e.kind else {
                bail!("Not a shell command")
            };
            return Ok(started(sessions::shell(rt, &t.checkout, Some(&command))?));
        }
        Op::Launch(_) | Op::Start { .. } => {
            let (agent, model, settings, prompt, roots) = match req.op {
                Op::Start {
                    agent,
                    model,
                    settings,
                    prompt,
                    roots,
                } => (agent, model, settings, Some(prompt), roots),
                Op::Launch(agent) => (agent, None, ModelSettings::default(), None, Vec::new()),
                _ => unreachable!(),
            };
            let mut saved = sessions::fresh(
                &agent,
                p.as_ref().map_or("", |p| p.name.as_str()),
                &t.checkout,
            )?;
            if !roots.is_empty() {
                saved.roots = sessions::checked_roots(rt, g, t, &roots)?;
                ensure!(
                    !grove_core::connections::credentials_busy(saved.provider.agent()),
                    "Provider credentials are being updated"
                );
            }
            if t.project.is_empty() {
                saved.projectless_workspace = Some(g.workspace);
            }
            let args = sessions::args(&rt.store, &saved)?;
            if model.is_some()
                || settings.effort.is_some()
                || settings.speed.is_some()
                || settings.access.is_some()
            {
                let catalog = grove_core::composer_catalog::discover(saved.clone(), args.clone())
                    .map_err(anyhow::Error::msg)?;
                settings.actions(model.clone(), &catalog)?;
                saved.composer.model = model;
                saved.composer.effort = settings.effort;
                saved.composer.speed = settings.speed;
                saved.composer.access = settings.access;
            }
            ensure!(c.active(), "Disconnected");
            let mut agent = grove_runtime::Agent::dormant(saved);
            let upload = c.upload.clone().unwrap_or_default();
            let permission = c.clone();
            let submission = if let Some(text) = prompt {
                let text = upload.prompt(text);
                ensure!(
                    !text.trim().is_empty() || !upload.images.is_empty(),
                    "Empty prompt"
                );
                Some(agent.submit(
                    args,
                    text,
                    upload.images.clone(),
                    provider::SubmissionMode::Send,
                    (&c.peer, &req.id),
                    move || permission.active(),
                )?)
            } else {
                agent.activate(args);
                None
            };
            let id = rt.insert(t.checkout.clone(), Process::Agent(Box::new(agent)));
            if let Some(submission) = submission {
                host.submissions
                    .record(&c.peer, id, &req.id, submission, None, None);
                if c.upload.is_some() {
                    uploads.push((id, submission, upload));
                }
            }
            return Ok(started(id));
        }
        _ => {}
    }
    let session = rt
        .sessions
        .get(&t.session)
        .filter(|s| s.cwd == t.checkout && rt.visible(g.workspace, s))
        .context("Session unavailable")?;
    if let Op::Snippet {
        command,
        checkout,
        source_id,
        source_digest,
    } = &req.op
    {
        let Process::Agent(a) = &session.process else {
            bail!("Session unavailable")
        };
        ensure!(
            !command.trim().is_empty() && !command.contains('\0') && command.len() <= 128 * 1024,
            "Invalid command"
        );
        ensure!(
            a.state.turn_id == t.turn
                && a.state.saved.items.iter().any(|item| item["id"].as_str()
                    == Some(source_id.as_str())
                    && item["type"] == "agentMessage"
                    && (item["groveCompleted"] == true || item["status"] == "completed")
                    && item["status"] != "inProgress"
                    && item["text"]
                        .as_str()
                        .is_some_and(|s| prompt_digest(s) == *source_digest)),
            "Message changed. Refresh the conversation."
        );
        ensure!(
            rt.owner(g.workspace, checkout)
                .is_some_and(|owner| owner.path == t.project),
            "Checkout unavailable"
        );
        return Ok(started(sessions::shell(rt, checkout, Some(command))?));
    }
    if let Op::Session(SessionCommand::Rewind { id, files }) = &req.op {
        let Process::Agent(a) = &session.process else {
            bail!("Session unavailable")
        };
        let snap = &a.state;
        ensure!(snap.turn_id == t.turn, "Conversation changed");
        let index = session::position(snap, id)?;
        let checkpoint = snap.rewind_target(index).map_err(anyhow::Error::msg)?;
        let reservation = if *files {
            if let Some(error) = snap.rewind_files_unavailable(index) {
                bail!(error)
            }
            let roots = checkpoint.files.context("Checkpoint unavailable")?.roots();
            for (&sid, other) in &rt.sessions {
                if sid == t.session {
                    continue;
                }
                for path in other.paths() {
                    let path = fs_err::canonicalize(path).context("Cannot check other sessions")?;
                    let paths =
                        grove_core::checkpoint::repository_roots(std::slice::from_ref(&path))
                            .unwrap_or_else(|_| vec![path]);
                    ensure!(
                        !roots
                            .iter()
                            .any(|r| paths.iter().any(|p| p.starts_with(r) || r.starts_with(p))),
                        "Another session uses this checkout"
                    );
                }
            }
            Some(grove_core::checkpoint::acquire_restore(&roots).map_err(anyhow::Error::msg)?)
        } else {
            None
        };
        let args = sessions::args(&rt.store, &snap.saved)?;
        let Process::Agent(agent) = &mut rt
            .sessions
            .get_mut(&t.session)
            .context("Session closed")?
            .process
        else {
            bail!("Session unavailable")
        };
        agent
            .activate(args)
            .send(Action::RemoteRewind {
                index,
                message_id: id.clone(),
                reservation,
            })
            .map_err(anyhow::Error::msg)?;
        return Ok(done());
    }
    if matches!(req.op, Op::FinishSession) {
        ensure!(
            g.access == Access::Development || matches!(session.process, Process::Agent(_)),
            "Terminal requires full access"
        );
        if let Process::Agent(a) = &mut rt
            .sessions
            .get_mut(&t.session)
            .context("Session closed")?
            .process
        {
            ensure!(a.state.turn_id == t.turn, TURN_CHANGED);
            a.archive()?;
        }
        rt.sessions.remove(&t.session);
        return Ok(done());
    }
    let session = rt.sessions.get_mut(&t.session).context("Session closed")?;
    match &mut session.process {
        Process::Terminal(term) => {
            ensure!(g.access == Access::Development);
            match req.op {
                Op::Resize(r, c) => term.resize(r, c)?,
                Op::Input(bytes) => term.write(&bytes)?,
                Op::TerminalPage(offset) => {
                    return Ok(Response::TerminalPage(
                        TerminalFrame::capture(&term.screen, offset)
                            .context("Terminal unavailable")?,
                    ))
                }
                _ => bail!("Not a terminal operation"),
            }
        }
        Process::Agent(agent) => {
            let snap = &agent.state;
            let scope = artifacts::Scope::new(g, t.session, &snap.saved);
            let side = side_chat::Key::new(&c.peer, g.workspace, t, &snap.saved);
            match req.op {
                Op::History {
                    base,
                    offset,
                    child_deltas,
                } => {
                    return c
                        .history
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .serve(scope, g.access, base, offset, child_deltas, Some(snap))
                }
                Op::Artifacts(request) => {
                    return Ok(artifacts::serve(&c, scope, request, Some(&snap.saved)))
                }
                Op::OlderSide(before) => {
                    let side = side.selected(t, &snap.saved)?;
                    return Ok(Response::SideHistory(
                        side.identity(),
                        before,
                        host.side_chats.borrow().older(&side, before)?,
                    ));
                }
                Op::SideQuestion(text) => {
                    let side = side.selected(t, &snap.saved)?;
                    host.side_chats
                        .borrow_mut()
                        .ask(side, &snap.saved, req.id, text)?;
                    return Ok(done());
                }
                Op::StopSideChat(id) => {
                    let side = side.selected(t, &snap.saved)?;
                    host.side_chats.borrow().stop(&side, &id)?;
                    return Ok(done());
                }
                _ => ensure!(snap.turn_id == t.turn, TURN_CHANGED),
            }
            let args = sessions::args(&rt.store, &snap.saved)?;
            let actions = match req.op {
                Op::Prompt(_) | Op::Continue(..) => {
                    use grove_core::codex::SubmissionMode;
                    let (text, mode) = match req.op {
                        Op::Prompt(text) => (text, SubmissionMode::Send),
                        Op::Continue(text, true) => (text, SubmissionMode::Steer),
                        Op::Continue(text, false) => (text, SubmissionMode::Queue),
                        _ => unreachable!(),
                    };
                    let upload = c.upload.clone().unwrap_or_default();
                    let permission = c.clone();
                    ensure!(
                        mode != SubmissionMode::Send
                            || host
                                .submissions
                                .may_send_from_controller(&c.peer, t.session, snap),
                        "Unsent draft on host"
                    );
                    let preview =
                        (mode == SubmissionMode::Queue).then(|| text.chars().take(512).collect());
                    let submission = agent.submit(
                        args,
                        upload.prompt(text),
                        upload.images.clone(),
                        mode,
                        (&c.peer, &req.id),
                        move || permission.active(),
                    )?;
                    if c.upload.is_some() {
                        uploads.push((t.session, submission, upload.clone()));
                    }
                    host.submissions.record(
                        &c.peer,
                        t.session,
                        &req.id,
                        submission,
                        preview,
                        (mode == SubmissionMode::Send)
                            .then(|| attachments::fingerprint(&agent.state.saved)),
                    );
                    host.submissions
                        .remember_files(&req.id, upload.prompt(String::new()));
                    return Ok(done());
                }
                Op::RefreshModels => {
                    let mut saved = SavedSession::empty(
                        random(),
                        snap.saved.provider,
                        snap.saved.project.clone(),
                        snap.saved.cwd.clone(),
                    );
                    saved.config_args.clone_from(&snap.saved.config_args);
                    saved.native_config_version = snap.saved.native_config_version;
                    let models = grove_core::composer_catalog::retry(saved, args.clone())
                        .map_err(anyhow::Error::msg)?
                        .models
                        .to_vec();
                    ensure!(c.active(), "Disconnected");
                    vec![Action::UpdateModels(models)]
                }
                Op::Configure { settings, model } => settings.actions(model, snap)?,
                Op::Plan(token, command) => vec![command.action(&snap.saved, &token)?],
                Op::Session(SessionCommand::Fork { id, restore }) => {
                    let boundary = session::fork_boundary(snap, &id, restore)?;
                    // The initiating controller owns the restored draft.
                    let saved = snap
                        .saved
                        .fork_at(boundary, false)
                        .map_err(anyhow::Error::msg)?;
                    saved.persist_recovery().map_err(anyhow::Error::msg)?;
                    return Ok(started(rt.restore(saved)));
                }
                Op::Session(SessionCommand::Clear) => {
                    ensure!(!attachments::occupied(&snap.saved), "Unsent draft");
                    vec![Action::ClearConversation]
                }
                Op::Session(SessionCommand::Compact) => vec![Action::Compact],
                Op::Session(SessionCommand::Reconnect) => {
                    agent.reconnect(args)?;
                    return Ok(done());
                }
                Op::Session(cmd) => vec![cmd.action(snap)?],
                Op::Stop => vec![Action::Interrupt],
                Op::Respond(reply) => vec![reply.action(snap, g.access)?],
                Op::Queue(revision, command) => vec![host
                    .submissions
                    .queue_action(&c.peer, t.session, snap, revision, command)?],
                op => vec![Host::interaction(op, snap)?],
            };
            let handle = agent.activate(args);
            for action in actions {
                handle.send(action).map_err(anyhow::Error::msg)?;
            }
        }
    }
    Ok(done())
}
