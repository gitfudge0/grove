use super::*;
use futures::StreamExt;

fn accept(listener: &TcpListener, host: &Identity) -> Link {
    let mut link = Link::handshake(listener.accept().unwrap().0, host, None).unwrap();
    let code: String = link.get().unwrap();
    assert_eq!(code, "");
    link.put(&Some(Grant {
        workspace: 1,
        access: Access::Development,
    }))
    .unwrap();
    assert!(matches!(link.get::<Request>().unwrap().op, Op::Inspect));
    link
}

#[test]
#[ignore = "100 actual idle poll intervals, run with an isolated test process"]
fn repeated_disconnects() {
    let host = Identity::generate().unwrap();
    let key = host.public.clone();
    let listeners: Vec<_> = (0..101)
        .map(|_| TcpListener::bind("127.0.0.1:0").unwrap())
        .collect();
    let routes = listeners
        .iter()
        .map(|l| l.local_addr().unwrap().to_string())
        .collect();
    let (_tx, rx) = mpsc::sync_channel(2);
    let (events, mut updates) = channel::channel(8);
    let control = Arc::new(Control::default());
    let handle = Handle(control.clone());
    let worker = thread::spawn(move || {
        monitor(
            routes,
            Identity::generate().unwrap(),
            key,
            String::new(),
            rx,
            events,
            control,
        );
    });
    let mut times = vec![];
    let mut dropped = None;
    for (index, listener) in listeners.into_iter().enumerate() {
        let mut link = accept(&listener, &host);
        link.put(&Response::State(Box::default())).unwrap();
        if index > 0 {
            assert!(matches!(
                block_on(updates.next()),
                Some(Update::Offline { .. })
            ));
        }
        assert!(
            matches!(block_on(updates.next()),Some(Update::Connected(_,_,n)) if n==index as u64+1)
        );
        assert!(matches!(
            block_on(updates.next()),
            Some(Update::Reply(Response::State(_)))
        ));
        if let Some(at) = dropped {
            times.push(Instant::now().duration_since(at));
        }
        assert_eq!(Arc::strong_count(&handle.0), 2);
        dropped = Some(Instant::now());
        drop(link);
    }
    drop(handle);
    worker.join().unwrap();
    times.sort();
    eprintln!(
        "100 automatic route recoveries: median {:?}, p95 {:?}, worst {:?}",
        times[49], times[94], times[99]
    );
    assert!(times[94] < Duration::from_secs(3));
}

#[test]
fn retry_during_backoff_retains_monitor() {
    let host = Identity::generate().unwrap();
    let key = host.public.clone();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let routes = vec![listener.local_addr().unwrap().to_string()];
    let (_tx, rx) = mpsc::sync_channel(2);
    let (events, mut updates) = channel::channel(8);
    let control = Arc::new(Control::default());
    let handle = Handle(control.clone());
    let worker = thread::spawn(move || {
        monitor(
            routes,
            Identity::generate().unwrap(),
            key,
            String::new(),
            rx,
            events,
            control,
        );
    });
    drop(accept(&listener, &host));
    while let Some(update) = block_on(updates.next()) {
        if matches!(update, Update::Offline { reason, .. } if reason.contains("retrying")) {
            break;
        }
    }
    let start = Instant::now();
    for _ in 0..10 {
        handle.retry();
    }
    let mut second = accept(&listener, &host);
    assert!(start.elapsed() < Duration::from_millis(450));
    assert!(matches!(
        block_on(updates.next()),
        Some(Update::Connected(_, _, 2))
    ));
    second.put(&Response::Denied).unwrap();
    assert!(matches!(
        block_on(updates.next()),
        Some(Update::Reply(Response::Denied))
    ));
    worker.join().unwrap();
}

#[test]
fn remote_history_pending_errors_and_recovery_publish_once_per_poll() {
    use grove_core::provider::{Provider, SavedSession, Snapshot, Status};
    let host = Identity::generate().unwrap();
    let key = host.public.clone();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let route = listener.local_addr().unwrap().to_string();
    let (tx, rx) = mpsc::sync_channel(8);
    let (events, mut updates) = channel::channel(16);
    let target = Target {
        session: 7,
        generation: "host".into(),
        ..Default::default()
    };
    for _ in 0..5 {
        tx.send((
            1,
            Job::Command(Request {
                target: target.clone(),
                id: random(),
                op: Op::Inspect,
            }),
        ))
        .unwrap();
    }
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
    let mut link = accept(&listener, &host);
    link.put(&Response::State(Box::default())).unwrap();
    let access = Access::Development;
    let mut snapshot = Snapshot::new(SavedSession::empty(
        "saved".into(),
        Provider::Codex,
        "test".into(),
        "/host".into(),
    ));
    snapshot
        .saved
        .items
        .push(serde_json::json!({"type":"agentMessage","text":"Recovered"}));
    for index in 0..5 {
        assert_eq!(link.get::<Request>().unwrap().target.session, 7);
        let mut conversation = ConversationState::capture(&snapshot, access);
        if index == 0 {
            conversation.revision = 0;
            conversation.status = Status::Starting;
            conversation.items.clear();
        }
        link.put(&Response::State(Box::new(State {
            parity: true,
            selected: 7,
            generation: "host".into(),
            conversation: Some(Box::new(conversation)),
            ..Default::default()
        })))
        .unwrap();
        if index == 0 {
            continue;
        }
        assert!(matches!(
            link.get::<Request>().unwrap().op,
            Op::History {
                base: 0,
                offset: 0,
                ..
            }
        ));
        let response = if index < 4 {
            Response::Error("Session unavailable".into())
        } else {
            history::Transfer::default()
                .serve(
                    artifacts::Scope::new(
                        &Grant {
                            workspace: 1,
                            access,
                        },
                        7,
                        &snapshot.saved,
                    ),
                    access,
                    0,
                    0,
                    true,
                    Some(&snapshot),
                )
                .unwrap()
        };
        link.put(&response).unwrap();
    }
    drop(tx);
    worker.join().unwrap();
    let mut states = vec![];
    while let Some(update) = block_on(updates.next()) {
        if let Update::Reply(Response::State(s)) = update {
            if let Some(c) = s.conversation {
                states.push(c);
            }
        }
    }
    assert_eq!(states.len(), 5);
    assert_eq!(states[0].status, Status::Starting);
    for state in &states[1..4] {
        assert_eq!(state.error.as_deref(), Some("Session unavailable"));
    }
    assert!(states[4].error.is_none() && states[4].history.is_some());
}

#[test]
fn fresh_route_interrupts_silent_saved_handshake() {
    let stale = TcpListener::bind("127.0.0.1:0").unwrap();
    let fresh = TcpListener::bind("127.0.0.1:0").unwrap();
    let host = Identity::generate().unwrap();
    let key = host.public.clone();
    let routes = vec![stale.local_addr().unwrap().to_string()];
    let (_tx, rx) = mpsc::sync_channel(2);
    let (events, _updates) = channel::channel(8);
    let control = Arc::new(Control::default());
    let handle = Handle(control.clone());
    let worker = thread::spawn(move || {
        monitor(
            routes,
            Identity::generate().unwrap(),
            key,
            String::new(),
            rx,
            events,
            control,
        );
    });
    let _silent = stale.accept().unwrap();
    let start = Instant::now();
    handle.suggest_routes(vec![fresh.local_addr().unwrap().to_string()]);
    fresh.set_nonblocking(true).unwrap();
    let socket = loop {
        match fresh.accept() {
            Ok((socket, _)) => break socket,
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    && start.elapsed() < Duration::from_secs(16) =>
            {
                thread::sleep(Duration::from_millis(2));
            }
            Err(e) => panic!("fresh route unavailable after {:?}: {e}", start.elapsed()),
        }
    };
    let elapsed = start.elapsed();
    eprintln!("fresh route latency {elapsed:?}");
    drop(handle);
    drop(socket);
    worker.join().unwrap();
    assert!(elapsed < Duration::from_millis(250));
}

#[test]
fn authenticated_snapshot_error_retries_on_the_same_connection() {
    let host = Identity::generate().unwrap();
    let key = host.public.clone();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let routes = vec![listener.local_addr().unwrap().to_string()];
    let (tx, rx) = mpsc::sync_channel(2);
    let (events, mut updates) = channel::channel(8);
    let control = Arc::new(Control::default());
    let handle = Handle(control.clone());
    let worker = thread::spawn(move || {
        monitor(
            routes,
            Identity::generate().unwrap(),
            key,
            String::new(),
            rx,
            events,
            control,
        );
    });
    let mut link = accept(&listener, &host);
    link.put(&Response::Error("Workspace unavailable".into()))
        .unwrap();
    assert!(matches!(
        block_on(updates.next()),
        Some(Update::Connected(_, _, 1))
    ));
    assert!(
        matches!(block_on(updates.next()), Some(Update::RefreshFailed(_, reason)) if reason == "Workspace unavailable")
    );
    let (reply, checked) = futures::channel::oneshot::channel();
    tx.send((1, Job::Check(reply))).unwrap();
    assert!(matches!(link.get::<Request>().unwrap().op, Op::Inspect));
    link.put(&Response::State(Box::default())).unwrap();
    assert!(matches!(
        block_on(updates.next()),
        Some(Update::Reply(Response::State(_)))
    ));
    block_on(checked).unwrap();
    drop(handle);
    drop(tx);
    worker.join().unwrap();
}

#[test]
fn connection_check_waits_for_a_new_authenticated_snapshot() {
    let host = Identity::generate().unwrap();
    let key = host.public.clone();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let routes = vec![listener.local_addr().unwrap().to_string()];
    let (tx, rx) = mpsc::sync_channel(2);
    let (events, _updates) = channel::channel(8);
    let control = Arc::new(Control::default());
    let handle = Handle(control.clone());
    let worker = thread::spawn(move || {
        monitor(
            routes,
            Identity::generate().unwrap(),
            key,
            String::new(),
            rx,
            events,
            control,
        );
    });
    let mut link = accept(&listener, &host);
    let (reply, mut checked) = futures::channel::oneshot::channel();
    tx.send((1, Job::Check(reply))).unwrap();
    link.put(&Response::State(Box::default())).unwrap();
    let poll = link.get::<Request>().unwrap();
    assert!(matches!(poll.op, Op::Inspect | Op::InspectDelta));
    assert!(checked.try_recv().unwrap().is_none());
    link.put(&Response::State(Box::default())).unwrap();
    block_on(checked).unwrap();
    drop(handle);
    drop(tx);
    worker.join().unwrap();
}

#[test]
fn background_prompt_receipt_preserves_foreground_poll() {
    let host = Identity::generate().unwrap();
    let key = host.public.clone();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let route = listener.local_addr().unwrap().to_string();
    let (tx, rx) = mpsc::sync_channel(2);
    let (events, updates) = channel::channel(8);
    let source = Target {
        generation: "host".into(),
        session: 1,
        ..Default::default()
    };
    tx.send((
        1,
        Job::Command(Request {
            target: Target {
                session: 2,
                ..source.clone()
            },
            op: Op::Inspect,
            id: random(),
        }),
    ))
    .unwrap();
    tx.send((1, Job::PromptReceipt(source.clone(), "sent".into())))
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
    let mut link = accept(&listener, &host);
    link.put(&Response::State(Box::default())).unwrap();
    assert_eq!(link.get::<Request>().unwrap().target.session, 2);
    link.put(&Response::State(Box::default())).unwrap();
    let read = link.get::<Request>().unwrap();
    assert!(read.target == source && matches!(read.op, Op::InspectDelta));
    link.put(&Response::State(Box::new(State {
        generation: "host".into(),
        selected: 1,
        prompt_receipts: [("sent".into(), true)].into(),
        ..Default::default()
    })))
    .unwrap();
    assert_eq!(link.get::<Request>().unwrap().target.session, 2);
    link.put(&Response::Denied).unwrap();
    worker.join().unwrap();
    assert!(block_on(updates.any(|event| futures::future::ready(
        matches!(event,Update::PromptReceipt(id,true) if id=="sent")
    ))));
}

#[test]
fn local_launch_does_not_wait_for_home_checkout() {
    local_checkout_during_submission(false);
}

#[test]
fn local_chat_survives_checkout_disconnect() {
    local_checkout_during_submission(true);
}

fn local_checkout_during_submission(chat: bool) {
    // Use the actual authenticated IPC transport without sharing a socket or
    // environment with other tests (or a running desktop).
    const CHILD: &str = "GROVE_TEST_LOCAL_LAUNCH";
    if std::env::var_os(CHILD).is_none() {
        let root = tempfile::tempdir().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", thread::current().name().unwrap(), "--nocapture"])
            .env(CHILD, root.path())
            .env("GROVE_CONFIG_DIR", root.path())
            .env("GROVE_TEST_CONFIG_DIR", root.path())
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let root = config_dir().unwrap();
    assert_eq!(
        root,
        std::path::PathBuf::from(std::env::var_os(CHILD).unwrap())
    );
    assert!(root.read_dir().unwrap().next().is_none());
    let identity = Identity::generate().unwrap();
    let (admin, _admin_rx) = mpsc::sync_channel(1);
    let (requests, mut calls) = channel::channel(8);
    let live = Arc::new(AtomicBool::new(true));
    local::listen(admin, identity.clone(), requests, live.clone()).unwrap();
    let (dispatch, dispatched) = mpsc::channel();
    thread::spawn(move || {
        while let Some(event) = block_on(calls.next()) {
            match event {
                Event::Join(_, _, _, reply) => {
                    reply
                        .send(Some(Grant {
                            workspace: 1,
                            access: Access::Development,
                        }))
                        .unwrap();
                }
                Event::Call(_, connection, request, reply) => {
                    if matches!(request.op, Op::Inspect | Op::InspectDelta) {
                        let _ = reply.send(Response::State(Box::new(State {
                            generation: "host".into(),
                            selected: request.target.session,
                            ..Default::default()
                        })));
                    } else if dispatch.send((connection.id, request, reply)).is_err() {
                        break;
                    }
                }
                _ => {}
            }
        }
    });
    let (tx, rx) = mpsc::sync_channel(2);
    let (events, mut updates) = channel::channel(16);
    let control = Arc::new(Control::default());
    let handle = Handle(control.clone());
    let worker = thread::spawn(move || {
        monitor(
            vec![local::ROUTE.into()],
            identity,
            local::KEY.into(),
            String::new(),
            rx,
            events,
            control,
        );
    });
    let target = Target {
        local_workspace: Some(1),
        session: if chat { 7 } else { 0 },
        generation: "host".into(),
        project: "/repo".into(),
        checkout: "/repo".into(),
        ..Default::default()
    };
    let (reply, page) = futures::channel::oneshot::channel();
    tx.send((
        1,
        Job::HomeBrowse(target.clone(), Browse::WorkingFiles, reply),
    ))
    .unwrap();
    let wait = Duration::from_secs(3);
    let (read_link, read, finish_read) = dispatched.recv_timeout(wait).unwrap();
    assert!(matches!(
        read.op,
        Op::Repository(Repo::Browse(Browse::WorkingFiles, 0))
    ));
    assert!(read.target == target);
    let id = random();
    let op = if chat {
        Op::Continue("follow up".into(), false)
    } else {
        Op::Start {
            agent: "Codex".into(),
            prompt: "hello".into(),
            model: None,
            roots: vec![],
            settings: ModelSettings::default(),
        }
    };
    handle
        .submit_local(
            1,
            Request {
                target: target.clone(),
                id: id.clone(),
                op,
            },
            &tx,
        )
        .unwrap();
    let (finish_read, page) = if chat {
        // Simulate a server that closes the connection on a checkout timeout.
        drop(finish_read);
        assert!(block_on(page).is_err());
        let (link, queued, reply) = dispatched.recv_timeout(wait).unwrap_or_else(|_| {
            while let Ok(event) = updates.try_recv() {
                if let Update::Offline { unsent, .. } = event {
                    assert!(
                        !unsent.contains(&id),
                        "checkout failure discarded queued chat"
                    );
                }
            }
            panic!("chat request did not reach the host");
        });
        assert_ne!(read_link, link);
        assert!(queued.target == target && queued.id == id);
        assert!(matches!(queued.op, Op::Continue(text, false) if text == "follow up"));
        reply.send(Response::Done(id.clone())).unwrap();

        // The panel's next refresh must still work on the same session connection.
        let (send, page) = futures::channel::oneshot::channel();
        tx.send((
            1,
            Job::HomeBrowse(target.clone(), Browse::WorkingFiles, send),
        ))
        .unwrap();
        let (refresh_link, refresh, finish_read) = dispatched.recv_timeout(wait).unwrap();
        assert_ne!(refresh_link, link);
        assert!(refresh.target == target);
        assert!(matches!(
            refresh.op,
            Op::Repository(Repo::Browse(Browse::WorkingFiles, 0))
        ));
        (finish_read, page)
    } else {
        handle.select_local(target.clone(), &tx);
        let (launch_link, launch, started) = dispatched
            .recv_timeout(wait)
            .expect("Home checkout blocked session creation");
        assert!(launch.target == target && launch.id == id);
        assert!(matches!(launch.op, Op::Start { prompt, .. } if prompt == "hello"));
        assert_ne!(read_link, launch_link);
        started
            .send(Response::Started("host".into(), 7, id.clone()))
            .unwrap();
        (finish_read, page)
    };
    finish_read
        .send(Response::Repository(
            serde_json::to_string(&CheckoutPage {
                text: "[]".into(),
                ..Default::default()
            })
            .unwrap(),
            String::new(),
            vec![],
        ))
        .unwrap();
    assert_eq!(block_on(page).unwrap().text, "[]");
    loop {
        match block_on(updates.next()).unwrap() {
            Update::Reply(Response::Started(_, 7, received)) if !chat => {
                assert_eq!(received, id);
                break;
            }
            Update::Reply(Response::Done(received)) if chat => {
                assert_eq!(received, id);
                break;
            }
            Update::Connected(_, _, 1) | Update::Reply(Response::State(_)) => {}
            _ => panic!("unexpected connection change or response"),
        }
    }
    drop(handle);
    drop(tx);
    worker.join().unwrap();
    assert!(dispatched.try_recv().is_err(), "duplicate session request");
    live.store(false, Ordering::Release);
}
