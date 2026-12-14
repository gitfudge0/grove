//! Blocking I/O is confined to a cancellable worker. Only snapshots may be
//! retried. Commands never survive a failed route or a dropped acknowledgement.
use super::*;
use futures::{executor::block_on, SinkExt};

pub enum Update {
    Connected(String, Access, u64),
    Reply(Response),
    Artifact(String, Response),
    Suggestions(Target, String, Vec<String>),
    Offline(String),
}
pub fn monitor(
    routes: Vec<String>,
    identity: Identity,
    key: String,
    mut code: String,
    rx: mpsc::Receiver<(u64, Request)>,
    mut events: channel::Sender<Update>,
) {
    let mut target = Target::default();
    let mut backoff = 1;
    let mut uncertain = None;
    let mut connection = 0u64;
    loop {
        let mut last = String::new();
        for route in &routes {
            let mut client = match Client::connect(route, &identity, &key, &code) {
                Ok(c) => c,
                Err(e) if e.is::<AccessDenied>() => {
                    // An authenticated refusal applies to this key on every transport.
                    let _ = block_on(events.send(Update::Reply(Response::Denied)));
                    return;
                }
                Err(e) => {
                    last = e.to_string();
                    continue;
                }
            };
            code.clear();
            connection += 1;
            backoff = 1;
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
            let mut probe: Option<thread::JoinHandle<Option<(String, Client)>>> = None;
            loop {
                if let Some(id) = uncertain.take() {
                    let lookup = Request {
                        op: Op::Receipt(id),
                        target: Target::default(),
                        id: String::new(),
                    };
                    match client.call(&lookup) {
                        Ok(response) => {
                            if block_on(events.send(Update::Reply(response))).is_err() {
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
                        if state.parity
                            && state.selected != 0
                            && state.selected == target.session
                            && state.generation == target.generation
                        {
                            // Show the tail immediately while older display records arrive.
                            if !history.ready(&target)
                                && state.conversation.is_some()
                                && block_on(
                                    events.send(Update::Reply(Response::State(state.clone()))),
                                )
                                .is_err()
                            {
                                return;
                            }
                            if let Some(data) = state.conversation.as_mut() {
                                if let Err(error) = history.sync(&mut client, &target, data) {
                                    last = error.to_string();
                                    break;
                                }
                            }
                        } else {
                            history = history::Mirror::default();
                        }
                        if block_on(events.send(Update::Reply(Response::State(state)))).is_err() {
                            return;
                        }
                    }
                    Ok(_) => {
                        let _ = block_on(events.send(Update::Reply(Response::Denied)));
                        return;
                    }
                    Err(e) => {
                        last = e.to_string();
                        break;
                    }
                }
                match rx.recv_timeout(Duration::from_millis(750)) {
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    Err(_) if on_relay => {
                        // Only switch between requests. An old, queued mutation is
                        // rejected by the generation check below, never replayed.
                        if probe.as_ref().is_some_and(|p| p.is_finished()) {
                            if let Some((addr, direct)) =
                                probe.take().unwrap().join().ok().flatten()
                            {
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
                            probe = Some(thread::spawn(move || {
                                routes
                                    .into_iter()
                                    .filter(|r| {
                                        r.parse::<std::net::SocketAddrV4>()
                                            .is_ok_and(|a| a.ip().is_private() && a.port() == PORT)
                                    })
                                    .take(12)
                                    .find_map(|addr| {
                                        Client::connect(&addr, &identity, &key, "")
                                            .ok()
                                            .map(|c| (addr, c))
                                    })
                            }));
                        }
                        continue;
                    }
                    Err(_) => continue,
                    Ok((generation, call)) => {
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
                        // Closing a background card must not retarget subsequent polls.
                        if !matches!(call.op, Op::FinishSession) {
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
            // Never send a queued mutation on another route.
            if block_on(events.send(Update::Offline(format!("Disconnected. {last}")))).is_err() {
                return;
            }
            // Fence the old connection before considering any alternative.
            while let Ok((_, req)) = rx.try_recv() {
                if !req.op.passive() {
                    uncertain = Some(req.id);
                }
            }
        }
        if block_on(events.send(Update::Offline(format!("{last} · retrying in {backoff}s"))))
            .is_err()
        {
            return;
        }
        match rx.recv_timeout(Duration::from_secs(backoff)) {
            Err(mpsc::RecvTimeoutError::Timeout) => backoff = (backoff * 2).min(30),
            Ok((_, req)) => {
                if !req.op.passive() {
                    uncertain = Some(req.id);
                }
            }
            Err(_) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt;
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
            drop(a);
            let mut b = attach(second);
            assert!(matches!(b.get::<Request>().unwrap().op,Op::Receipt(value) if value==expected));
            b.put(&Response::Done("seen".into())).unwrap();
            assert!(matches!(b.get::<Request>().unwrap().op, Op::Inspect));
            b.put(&Response::Denied).unwrap();
        });
        let (tx, rx) = mpsc::sync_channel(1);
        let (events, mut updates) = channel::channel(8);
        let worker = thread::spawn(move || {
            monitor(
                routes,
                Identity::generate().unwrap(),
                key,
                String::new(),
                rx,
                events,
            )
        });
        tx.send((
            1,
            Request {
                id,
                target: Target::default(),
                op: Op::Input(vec![65]),
            },
        ))
        .unwrap();
        let mut seen = false;
        while let Some(event) = block_on(updates.next()) {
            if let Update::Reply(Response::Done(result)) = event {
                seen = result == "seen";
            }
        }
        assert!(seen);
        worker.join().unwrap();
        server.join().unwrap();
    }
}
