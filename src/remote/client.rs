//! Blocking I/O is confined to a cancellable worker. Only snapshots may be
//! retried. Commands never survive a failed route or a dropped acknowledgement.
use super::*;
use futures::{executor::block_on, SinkExt};

mod control;
mod dial;
mod local_reads;
#[cfg(test)]
mod outage_tests;
pub use control::Control;
#[cfg(any(not(grove_server), test))]
pub use control::Handle;

pub enum Job {
    Wake,
    Command(Request),
    // A manager review must not change the monitored checkout or claim a command reply.
    Picker(Box<Request>, futures::channel::oneshot::Sender<Response>),
    WorktreeRevision(
        Target,
        futures::channel::oneshot::Sender<Result<String, String>>,
    ),
    PromptReceipt(Target, String),
    Check(futures::channel::oneshot::Sender<()>),
    // Home reads must never retarget session polling or consume command replies.
    HomeBrowse(
        Target,
        Browse,
        futures::channel::oneshot::Sender<CheckoutPage>,
    ),
    Preview(Target, String, PreviewSender),
    Files(
        Target,
        Browse,
        usize,
        futures::channel::oneshot::Sender<Result<CheckoutPage, String>>,
    ),
}

pub enum Update {
    Connected(String, Access, u64),
    Reply(Response),
    ActionReceipt(String, String),
    PromptReceipt(String, bool),
    Artifact(String, Response),
    Suggestions(Target, String, Vec<String>),
    RefreshFailed(Target, String),
    Offline {
        reason: String,
        // Only commands discarded before transmission may be retried as unsent.
        unsent: Vec<String>,
    },
}
type PreviewSender = futures::channel::oneshot::Sender<Result<Vec<u8>, String>>;

/// None is an explicit grant denial. Transport errors break the connection.
fn read_preview(
    client: &mut Client,
    target: Target,
    id: String,
    reply: &PreviewSender,
) -> Result<Option<Result<Vec<u8>, String>>> {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine as _};
    use sha2::{Digest, Sha256};
    let invalid = || Ok(Some(Err("Invalid remote image.".to_owned())));
    let mut bytes = Vec::new();
    loop {
        if reply.is_canceled() {
            return Ok(Some(Err("Cancelled".into())));
        }
        let request = Request {
            target: target.clone(),
            id: random(),
            op: Op::Artifacts(artifacts::Request::Read {
                id: id.clone(),
                offset: bytes.len(),
            }),
        };
        match client.call(&request)? {
            Response::Denied => return Ok(None),
            Response::Error(message) => return Ok(Some(Err(message))),
            Response::Artifacts(artifacts::Reply::Chunk {
                id: received,
                offset,
                total,
                data,
                sha256,
                ..
            }) => {
                if received != id
                    || offset != bytes.len()
                    || total > artifacts::previews::LIMIT
                    || data.is_empty()
                    || B64.decode_vec(data, &mut bytes).is_err()
                    || bytes.len() > total
                {
                    return invalid();
                }
                if bytes.len() == total {
                    if <[u8; 32]>::from(Sha256::digest(&bytes)) != sha256
                        || !bytes.starts_with(b"\x89PNG\r\n\x1a\n")
                    {
                        return invalid();
                    }
                    return Ok(Some(Ok(bytes)));
                }
            }
            _ => return invalid(),
        }
    }
}

pub fn monitor(
    mut routes: Vec<String>,
    identity: Identity,
    key: String,
    mut code: String,
    rx: mpsc::Receiver<(u64, Job)>,
    mut events: channel::Sender<Update>,
    control: Arc<Control>,
) {
    let mut target = Target::default();
    let mut backoff = 1;
    let mut uncertain: Option<String> = None;
    let mut connection = 0u64;
    let mut preferred = None;
    let desktop = key == local::KEY && code.is_empty() && routes.as_slice() == [local::ROUTE];
    let mut local_outage_reported = false;
    #[cfg(not(grove_server))]
    let mut last_restart: Option<Instant> = None;
    let mut network = (!desktop).then(recovery::Network::new);
    let mut health = dial::Health::default();
    let mut checkout_reads = None;
    'reconnect: loop {
        control.take_retry();
        if control.stopped() {
            return;
        }
        if let Some(updated) = control.take_routes() {
            routes = updated;
            preferred = None;
            health = dial::Health::default();
        }
        let mut last = String::new();
        let mut candidates = if code.is_empty() {
            health.candidates(&routes, control.take_hints(), preferred.as_ref())
        } else {
            routes.clone()
        };
        while !candidates.is_empty() {
            let (route, mut client, mut socket) = match dial::connect(
                &mut candidates,
                &identity,
                &key,
                &code,
                &control,
                Some(&mut health),
            ) {
                Ok(c) => c,
                Err(e) if e.is::<dial::Refresh>() => {
                    preferred = None;
                    health = dial::Health::default();
                    backoff = 1;
                    continue 'reconnect;
                }
                Err(e) if e.is::<AccessDenied>() => {
                    // An authenticated refusal applies to this key on every transport.
                    let _ = block_on(events.send(Update::Reply(Response::Denied)));
                    return;
                }
                Err(e) => {
                    #[cfg(not(grove_server))]
                    if desktop
                        && !control.stopped()
                        && last_restart.is_none_or(|at| at.elapsed() >= Duration::from_secs(30))
                    {
                        match local::recover_managed(&target.generation, &e) {
                            Ok(true) => {
                                last_restart = Some(Instant::now());
                                backoff = 1;
                                continue 'reconnect;
                            }
                            Ok(false) => {}
                            Err(error) => tracing::warn!(%error, "Local server recovery failed"),
                        }
                    }
                    last = e.to_string();
                    break;
                }
            };
            if !routes.contains(&route) {
                // Only keep a discovered route after the pinned connection succeeds.
                routes.insert(0, route.clone());
            }
            code.clear();
            connection += 1;
            let mut check: Option<futures::channel::oneshot::Sender<()>> = None;
            let mut healthy_since = None;
            let mut current_route = route.clone();
            control.take_retry();
            if block_on(events.send(Update::Connected(
                route.clone(),
                client.grant.access,
                connection,
            )))
            .is_err()
            {
                return;
            }
            let mut history = history::Mirror::default();
            let mut on_relay = route.starts_with("relay:");
            let mut next_probe = Instant::now() + Duration::from_secs(30);
            let mut probe: Option<thread::JoinHandle<Option<dial::Connected>>> = None;
            loop {
                if control.stopped() {
                    return;
                }
                if let Some(id) = uncertain.take() {
                    let lookup = Request {
                        op: Op::Receipt(id.clone()),
                        target: Target::default(),
                        id: String::new(),
                    };
                    match client.call(&lookup) {
                        Ok(response) => {
                            let update = match response {
                                Response::Done(message) => Update::ActionReceipt(id, message),
                                other => Update::Reply(other),
                            };
                            if block_on(events.send(update)).is_err() {
                                return;
                            }
                        }
                        Err(e) => {
                            last = e.to_string();
                            if let Op::Receipt(id) = lookup.op {
                                uncertain = Some(id);
                            }
                            break;
                        }
                    }
                }
                if let Some(selection) = control.take_selection() {
                    target = selection;
                }
                let request = Request {
                    op: if history.ready(&target) {
                        Op::InspectDelta
                    } else {
                        Op::Inspect
                    },
                    target: target.clone(),
                    id: String::new(),
                };
                match client.call(&request) {
                    Ok(Response::State(mut state)) => {
                        if control.selection_pending() {
                            continue;
                        }
                        if let Some(reply) = check.take() {
                            let _ = reply.send(());
                        }
                        if healthy_since.get_or_insert_with(Instant::now).elapsed()
                            >= Duration::from_secs(5)
                        {
                            backoff = 1;
                            preferred = Some(current_route.clone());
                        }
                        if state.parity
                            && state.selected != 0
                            && state.selected == target.session
                            && state.generation == target.generation
                        {
                            // Publish the preview once per selection. Replaying it before
                            // each retry would clear the previous history error.
                            if !history.matches(&target)
                                && state.conversation.as_ref().is_some_and(|c| c.revision != 0)
                                && block_on(
                                    events.send(Update::Reply(Response::State(state.clone()))),
                                )
                                .is_err()
                            {
                                return;
                            }
                            if let Some(data) = state.conversation.as_mut() {
                                if let Err(error) =
                                    history.sync(&mut client, &target, data, &control)
                                {
                                    last = error.to_string();
                                    break;
                                }
                                if control.selection_pending() {
                                    continue;
                                }
                            }
                        } else {
                            history = history::Mirror::default();
                        }
                        if block_on(events.send(Update::Reply(Response::State(state)))).is_err() {
                            return;
                        }
                    }
                    Ok(Response::Denied) => {
                        let _ = block_on(events.send(Update::Reply(Response::Denied)));
                        return;
                    }
                    Ok(Response::Error(message)) => {
                        // An authenticated application error is not a broken link.
                        if control.selection_pending() {
                            continue;
                        }
                        if block_on(events.send(Update::RefreshFailed(target.clone(), message)))
                            .is_err()
                        {
                            return;
                        }
                    }
                    Ok(_) => {
                        last = "Host state unavailable".into();
                        break;
                    }
                    Err(e) => {
                        last = e.to_string();
                        break;
                    }
                }
                if let Some(updated) = control.take_routes() {
                    routes = updated;
                    candidates = routes
                        .iter()
                        .filter(|r| **r != current_route)
                        .cloned()
                        .collect();
                    next_probe = Instant::now();
                    control.take_retry();
                }
                if network.as_mut().is_some_and(recovery::Network::changed) {
                    next_probe = Instant::now();
                    preferred = None;
                    health = dial::Health::default();
                }
                // A selection arriving during the previous read may already
                // have been inspected. Discard its wakeup without polling twice.
                let job = loop {
                    if desktop {
                        if let Some((generation, request)) = control.take_local_draft() {
                            break Ok((generation, Job::Command(request)));
                        }
                    }
                    let received = rx.recv_timeout(Duration::from_millis(750));
                    if !matches!(received, Ok((_, Job::Wake))) || control.selection_pending() {
                        break received;
                    }
                };
                match job {
                    Ok((_, Job::Wake)) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    Err(_) if on_relay => {
                        // Only switch between requests. An old, queued mutation is
                        // rejected by the generation check below, never replayed.
                        if probe
                            .as_ref()
                            .is_some_and(std::thread::JoinHandle::is_finished)
                        {
                            if let Some((addr, direct, token)) =
                                probe.take().and_then(|p| p.join().ok()).flatten()
                            {
                                socket.cancel();
                                socket = token;
                                current_route.clone_from(&addr);
                                healthy_since = None;
                                candidates.retain(|r| r != &addr);
                                candidates.push(route.clone());
                                client = direct;
                                history = history::Mirror::default();
                                on_relay = false;
                                connection += 1;
                                if block_on(events.send(Update::Connected(
                                    addr,
                                    client.grant.access,
                                    connection,
                                )))
                                .is_err()
                                {
                                    return;
                                }
                            }
                        } else if probe.is_none() && Instant::now() >= next_probe {
                            next_probe = Instant::now() + Duration::from_secs(30);
                            let (routes, identity, key) =
                                (routes.clone(), identity.clone(), key.clone());
                            let control = control.clone();
                            probe = Some(thread::spawn(move || {
                                let mut direct = routes
                                    .into_iter()
                                    .filter(|r| {
                                        r.parse::<std::net::SocketAddrV4>()
                                            .is_ok_and(|a| a.ip().is_private() && a.port() == PORT)
                                    })
                                    .take(12)
                                    .collect();
                                dial::connect(&mut direct, &identity, &key, "", &control, None).ok()
                            }));
                        }
                    }
                    Err(_) => {}
                    Ok((generation, Job::Check(reply))) => {
                        // Let the next authenticated poll prove liveness without
                        // retargeting the session or issuing a second request.
                        if generation == connection {
                            check = Some(reply);
                        }
                    }
                    // A background receipt read must not redirect the foreground history mirror.
                    Ok((generation, Job::PromptReceipt(source, operation))) => {
                        if generation != connection {
                            continue;
                        }
                        let request = Request {
                            target: source,
                            op: Op::InspectDelta,
                            id: String::new(),
                        };
                        match client.call(&request) {
                            Ok(Response::State(state))
                                if state.generation == request.target.generation
                                    && state.selected == request.target.session =>
                            {
                                if let Some(&accepted) = state.prompt_receipts.get(&operation) {
                                    if block_on(
                                        events.send(Update::PromptReceipt(operation, accepted)),
                                    )
                                    .is_err()
                                    {
                                        return;
                                    }
                                }
                            }
                            Ok(_) => (),
                            Err(error) => {
                                last = error.to_string();
                                break;
                            }
                        }
                    }
                    Ok((generation, Job::Picker(request, reply))) => {
                        if generation != connection || reply.is_canceled() {
                            continue;
                        }
                        // Never retarget monitoring or replay a mutation on another connection.
                        match client.call(&request) {
                            Ok(response) => {
                                let _ = reply.send(response);
                            }
                            Err(error) => {
                                last = error.to_string();
                                break;
                            }
                        }
                    }
                    Ok((generation, Job::WorktreeRevision(target, reply))) => {
                        if generation != connection || reply.is_canceled() {
                            continue;
                        }
                        let request = Request {
                            target,
                            id: random(),
                            op: Op::Repository(Repo::Status),
                        };
                        let result = match client.call(&request) {
                            Ok(Response::Repository(_, revision, _)) if !revision.is_empty() => {
                                Ok(revision)
                            }
                            Ok(Response::Error(message)) => Err(message),
                            Ok(_) => Err("Checkout unavailable".into()),
                            Err(error) => {
                                last = error.to_string();
                                break;
                            }
                        };
                        let _ = reply.send(result);
                    }
                    Ok((generation, Job::HomeBrowse(target, query, reply))) => {
                        if generation != connection || reply.is_canceled() {
                            continue;
                        }
                        let read = local_reads::BrowseRequest {
                            target,
                            query,
                            reply,
                        };
                        if desktop {
                            let reads = checkout_reads
                                .get_or_insert_with(|| local_reads::start(identity.clone()));
                            let _ = reads.try_send((socket.clone(), read));
                        } else if let Err(error) = read.run(&mut client, &socket) {
                            last = error.to_string();
                            break;
                        }
                    }
                    Ok((generation, Job::Preview(source, id, reply))) => {
                        if generation != connection || reply.is_canceled() {
                            continue;
                        }
                        // Serialize a whole immutable image on this connection without
                        // replacing the monitored target or the artifact panel's download.
                        match read_preview(&mut client, source, id, &reply) {
                            Ok(None) => {
                                let _ = block_on(events.send(Update::Reply(Response::Denied)));
                                return;
                            }
                            Ok(Some(result)) => {
                                let _ = reply.send(result);
                            }
                            Err(error) => {
                                last = error.to_string();
                                break;
                            }
                        }
                    }
                    Ok((generation, Job::Files(source, query, offset, reply))) => {
                        if generation != connection || reply.is_canceled() {
                            continue;
                        }
                        if !matches!(query, Browse::Directory(_) | Browse::File(_)) {
                            let _ = reply.send(Err("Unsupported file request".into()));
                            continue;
                        }
                        // Do not replace the session poll target or consume a command receipt.
                        let request = Request {
                            target: source,
                            id: random(),
                            op: Op::Repository(Repo::Browse(query, offset)),
                        };
                        let page = match client.call(&request) {
                            Ok(Response::Repository(text, _, _)) => serde_json::from_str(&text)
                                .map_err(|_| "Invalid remote file response".to_owned()),
                            Ok(Response::Error(message)) => Err(message),
                            Ok(Response::Denied) => {
                                let _ = block_on(events.send(Update::Reply(Response::Denied)));
                                return;
                            }
                            Ok(_) => Err("Unexpected remote file response".into()),
                            Err(error) => {
                                last = error.to_string();
                                break;
                            }
                        };
                        let _ = reply.send(page);
                    }
                    Ok((generation, Job::Command(call))) => {
                        if generation != connection {
                            // A late UI command can race the disconnect notification.
                            // It was authorized on a different link, so never transmit it.
                            if !matches!(call.op, Op::Inspect | Op::Suggest(_) | Op::Artifacts(_)) {
                                let _ = block_on(events.send(Update::Reply(Response::Error(
                                    "Connection changed. Action not sent.".into(),
                                ))));
                            }
                            continue;
                        }
                        if let Op::Suggest(query) = &call.op {
                            let choices = match client.call(&call) {
                                Ok(Response::Suggestions(q, choices)) if &q == query => choices,
                                Ok(_) => vec![],
                                Err(error) => {
                                    last = error.to_string();
                                    break;
                                }
                            };
                            if block_on(events.send(Update::Suggestions(
                                call.target,
                                query.clone(),
                                choices,
                            )))
                            .is_err()
                            {
                                return;
                            }
                            continue;
                        }
                        // Artifact reads are independent of mutation acknowledgements and
                        // must never change the session being monitored or trigger receipts.
                        if matches!(call.op, Op::Artifacts(_)) {
                            match client.call(&call) {
                                Ok(response) => {
                                    if block_on(events.send(Update::Artifact(call.id, response)))
                                        .is_err()
                                    {
                                        return;
                                    }
                                    continue;
                                }
                                Err(error) => {
                                    last = error.to_string();
                                    break;
                                }
                            }
                        }
                        // Background actions must not redirect session monitoring.
                        if !desktop
                            && !matches!(
                                call.op,
                                Op::FinishSession
                                    | Op::RegisterProject { .. }
                                    | Op::Catalog { detailed: true, .. }
                                    | Op::Repository(Repo::Create(_) | Repo::Remove)
                            )
                        {
                            target = call.target.clone();
                        }
                        if matches!(call.op, Op::Inspect) {
                            continue;
                        }
                        match client.call(&call) {
                            Ok(response) => {
                                if block_on(events.send(Update::Reply(response))).is_err() {
                                    return;
                                }
                            }
                            Err(error) if call.op.passive() => {
                                last = error.to_string();
                                break;
                            }
                            Err(_) => {
                                uncertain = Some(call.id);
                                last = "Checking the last action".into();
                                break;
                            }
                        }
                    }
                }
            }
            socket.cancel();
            // Only a transmitted request owns a receipt. A queued command
            // never reached the host, even if it has a locally allocated ID.
            let mut unsent = Vec::new();
            if desktop {
                unsent.extend(control.close_local(connection));
            }
            while let Ok((_, job)) = rx.try_recv() {
                if let Job::Command(req) = job {
                    if !req.op.passive() {
                        unsent.push(req.id);
                    }
                }
            }
            if desktop && (!unsent.is_empty() || uncertain.is_some()) {
                tracing::warn!(
                    unsent_count = unsent.len(),
                    awaiting_receipt = uncertain.is_some(),
                    "Local connection interrupted during an action"
                );
            }
            if block_on(events.send(Update::Offline {
                reason: format!("Disconnected. {last}"),
                unsent,
            }))
            .is_err()
            {
                return;
            }
            local_outage_reported = desktop;
        }
        let wait = if desktop {
            Duration::from_millis((backoff * 25).min(750))
        } else {
            recovery::delay(backoff)
        };
        // A fast local retry loop must not invalidate the whole desktop on
        // every attempt. The next successful handshake publishes Connected.
        if !local_outage_reported {
            let seconds = wait.as_millis().div_ceil(1000);
            if block_on(events.send(Update::Offline {
                reason: format!("{last} · retrying in {seconds}s"),
                unsent: Vec::new(),
            }))
            .is_err()
            {
                return;
            }
            local_outage_reported = desktop;
        }
        let until = Instant::now() + wait;
        // A slow dial is not evidence of suspend. Watch gaps during the wait.
        network = (!desktop).then(recovery::Network::new);
        while !control.take_retry() && !control.stopped() {
            if network.as_mut().is_some_and(recovery::Network::changed) {
                preferred = None;
                health = dial::Health::default();
                backoff = 1;
                break;
            }
            let remaining = until.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                backoff = (backoff * 2).min(30);
                break;
            }
            match rx.recv_timeout(remaining.min(Duration::from_millis(100))) {
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Ok((_, Job::Command(req))) if !req.op.passive() => {
                    let _ = block_on(events.send(Update::Offline {
                        reason: "Connection changed. Action not sent.".into(),
                        unsent: vec![req.id],
                    }));
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt;
    #[test]
    fn home_changes_read_host_git_without_retargeting_session_polls() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().canonicalize().unwrap();
        assert!(std::process::Command::new("git")
            .current_dir(&path)
            .args(["init", "-q", "-b", "remote-branch"])
            .status()
            .unwrap()
            .success());
        fs_err::write(path.join("remote-only.txt"), "remote").unwrap();
        let project: grove_core::storage::Project =
            serde_json::from_value(serde_json::json!({"name":"Grove","path":path})).unwrap();
        let target = Target {
            project: project.path.clone(),
            checkout: project.path.clone(),
            generation: "host".into(),
            ..Default::default()
        };
        let host = Identity::generate().unwrap();
        let key = host.public.clone();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let route = listener.local_addr().unwrap().to_string();
        let (tx, rx) = mpsc::sync_channel(2);
        let (events, _updates) = channel::channel(8);
        let (reply, page) = futures::channel::oneshot::channel();
        tx.send((
            1,
            Job::Command(Request {
                target: Target {
                    session: 7,
                    ..Default::default()
                },
                id: random(),
                op: Op::Inspect,
            }),
        ))
        .unwrap();
        tx.send((1, Job::HomeBrowse(target.clone(), Browse::Changes, reply)))
            .unwrap();
        let worker = thread::spawn(move || {
            monitor(
                vec![route],
                Identity::generate().unwrap(),
                key,
                String::new(),
                rx,
                events,
                Arc::default(),
            );
        });
        let mut link = Link::handshake(listener.accept().unwrap().0, &host, None).unwrap();
        let _: String = link.get().unwrap();
        link.put(&Some(Grant {
            workspace: 1,
            access: Access::Development,
        }))
        .unwrap();
        for session in [0, 7] {
            assert_eq!(link.get::<Request>().unwrap().target.session, session);
            link.put(&Response::State(Box::default())).unwrap();
        }
        let call: Request = link.get().unwrap();
        assert!(call.target == target);
        let Op::Repository(op @ Repo::Browse(Browse::Changes, 0)) = call.op else {
            panic!("expected changes")
        };
        link.put(&checkout::run(&project, &target, op).unwrap())
            .unwrap();
        let (send, revision) = futures::channel::oneshot::channel();
        tx.send((1, Job::WorktreeRevision(target.clone(), send)))
            .unwrap();
        assert_eq!(link.get::<Request>().unwrap().target.session, 7);
        link.put(&Response::State(Box::default())).unwrap();
        let review: Request = link.get().unwrap();
        assert!(review.target == target && matches!(review.op, Op::Repository(Repo::Status)));
        link.put(&checkout::run(&project, &target, Repo::Status).unwrap())
            .unwrap();
        assert_ne!(block_on(revision).unwrap().unwrap(), "");
        let mut read_page = |query, offset| {
            let (reply, result) = futures::channel::oneshot::channel();
            tx.send((1, Job::Files(target.clone(), query, offset, reply)))
                .unwrap();
            let poll: Request = link.get().unwrap();
            assert_eq!(poll.target.session, 7);
            link.put(&Response::State(Box::default())).unwrap();
            let read: Request = link.get().unwrap();
            assert!(read.target == target && read.op.passive());
            let Op::Repository(op @ Repo::Browse(_, actual)) = read.op else {
                panic!("expected a passive file request")
            };
            assert_eq!(actual, offset);
            let response = checkout::run(&project, &target, op)
                .unwrap_or_else(|error| Response::Error(error.to_string()));
            link.put(&response).unwrap();
            block_on(result).unwrap()
        };
        let directory = read_page(Browse::Directory(String::new()), 0).unwrap();
        assert!(directory
            .rows
            .contains(&("remote-only.txt".into(), "file".into())));
        let suffix = read_page(Browse::File("remote-only.txt".into()), 3).unwrap();
        assert_eq!(suffix.text, "ote");
        let outside = read_page(Browse::File("../outside".into()), 0);
        assert_eq!(
            outside.err().as_deref(),
            Some("Select a relative checkout path")
        );
        let poll: Request = link.get().unwrap();
        assert_eq!(poll.target.session, 7);
        link.put(&Response::Denied).unwrap();
        worker.join().unwrap();
        let page = block_on(page).unwrap();
        assert_eq!(page.rows.len(), 1);
        assert_eq!(page.rows[0].0, "remote-only.txt");
    }

    // Lose the command reply after the server has read the mutation. A second
    // route must see a lookup for the exact operation, followed by a fresh view.
    #[test]
    fn reconnect_queries_receipt_instead_of_resubmitting() {
        let host = Identity::generate().unwrap();
        let key = host.public.clone();
        let first = TcpListener::bind("127.0.0.1:0").unwrap();
        let second = TcpListener::bind("127.0.0.1:0").unwrap();
        let routes = vec![
            first.local_addr().unwrap().to_string(),
            second.local_addr().unwrap().to_string(),
        ];
        let id = random();
        let expected = id.clone();
        let unsent_id = random();
        let queued_id = unsent_id.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        let queued = tx.clone();
        let server = thread::spawn(move || {
            let attach = |listener: TcpListener| {
                let mut link = Link::handshake(listener.accept().unwrap().0, &host, None).unwrap();
                let _: String = link.get().unwrap();
                link.put(&Some(Grant {
                    workspace: 1,
                    access: Access::Development,
                }))
                .unwrap();
                link
            };
            let mut a = attach(first);
            assert!(matches!(a.get::<Request>().unwrap().op, Op::Inspect));
            a.put(&Response::State(Box::default())).unwrap();
            let action: Request = a.get().unwrap();
            assert_eq!(action.id, expected);
            assert!(matches!(action.op, Op::Input(_)));
            queued
                .send((
                    1,
                    Job::Command(Request {
                        id: queued_id,
                        target: Target::default(),
                        op: Op::Input(vec![66]),
                    }),
                ))
                .unwrap();
            drop(a);
            let mut b = attach(second);
            assert!(matches!(b.get::<Request>().unwrap().op,Op::Receipt(value) if value==expected));
            b.put(&Response::Done("seen".into())).unwrap();
            assert!(matches!(b.get::<Request>().unwrap().op, Op::Inspect));
            b.put(&Response::Denied).unwrap();
        });
        let (events, mut updates) = channel::channel(8);
        let worker = thread::spawn(move || {
            monitor(
                routes,
                Identity::generate().unwrap(),
                key,
                String::new(),
                rx,
                events,
                Arc::default(),
            );
        });
        tx.send((
            1,
            Job::Command(Request {
                id: id.clone(),
                target: Target::default(),
                op: Op::Input(vec![65]),
            }),
        ))
        .unwrap();
        let mut seen = false;
        let mut discarded = Vec::new();
        while let Some(event) = block_on(updates.next()) {
            match event {
                Update::Offline { unsent, .. } => discarded.extend(unsent),
                Update::ActionReceipt(operation, result) => {
                    assert_eq!(operation, id);
                    seen = result == "seen";
                }
                _ => {}
            }
        }
        assert!(seen);
        assert_eq!(discarded, [unsent_id]);
        worker.join().unwrap();
        server.join().unwrap();
    }
}
