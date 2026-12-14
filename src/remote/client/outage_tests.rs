use super::*;
use futures::StreamExt;

fn accept(listener: &TcpListener, host: &Identity) -> Link {
    let mut link = Link::handshake(listener.accept().unwrap().0, host, None).unwrap();
    let code: String = link.get().unwrap();
    assert!(code.is_empty());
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
        )
    });
    let mut times = vec![];
    let mut dropped = None;
    for (index, listener) in listeners.into_iter().enumerate() {
        let mut link = accept(&listener, &host);
        link.put(&Response::State(Box::default())).unwrap();
        if index > 0 {
            assert!(matches!(block_on(updates.next()), Some(Update::Offline(_))));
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
        )
    });
    drop(accept(&listener, &host));
    while let Some(update) = block_on(updates.next()) {
        if matches!(update, Update::Offline(msg) if msg.contains("retrying")) {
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
