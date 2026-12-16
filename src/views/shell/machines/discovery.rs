//! Nearby replies are short-lived address hints. They never authorize a host
//! or change the saved address book before a pinned handshake succeeds.
use super::*;
use std::time::Duration;

const NO_RESULTS: &str = "Still looking… Choose Show nearby on the other computer.";
const LIVE_FOR: Duration = Duration::from_secs(15);

pub(super) struct Computer {
    pub key: String,
    pub name: String,
    routes: Vec<(String, Instant)>,
}

impl Computer {
    pub fn primary(&self) -> &str {
        &self.routes[0].0
    }

    pub fn addresses(&self) -> Vec<String> {
        self.routes.iter().map(|(addr, _)| addr.clone()).collect()
    }
}

fn expire(rows: &mut Vec<Computer>, now: Instant) -> bool {
    let mut changed = false;
    rows.retain_mut(|row| {
        let n = row.routes.len();
        row.routes
            .retain(|(_, seen)| now.duration_since(*seen) < LIVE_FOR);
        changed |= n != row.routes.len();
        !row.routes.is_empty()
    });
    changed
}

fn observe(
    rows: &mut Vec<Computer>,
    key: String,
    name: String,
    route: String,
    now: Instant,
) -> Option<&Computer> {
    if let Some(index) = rows.iter().position(|row| row.key == key) {
        let row = &mut rows[index];
        if let Some((_, seen)) = row.routes.iter_mut().find(|(addr, _)| *addr == route) {
            *seen = now;
            return None;
        }
        if row.routes.len() >= 8 {
            return None;
        }
        row.routes.push((route, now));
        return Some(row);
    }
    if rows.len() >= 24 {
        return None;
    }
    rows.push(Computer {
        key,
        name: if name.trim().is_empty() {
            "Nearby computer".into()
        } else {
            name
        },
        routes: vec![(route, now)],
    });
    rows.last()
}

fn refresh_monitor(row: &Computer, cx: &App) {
    let Some(fleet) = fleet::fleet(cx) else {
        return;
    };
    let Some(panel) = fleet.read(cx).clients.get(&row.key) else {
        return;
    };
    let client = panel.read(cx);
    if !client.online && client.phase != LinkPhase::Denied && client.key == row.key {
        if let Some(monitor) = &client.monitor {
            let routes = row.addresses();
            if routes.iter().any(|r| !client.routes.contains(r)) {
                monitor.suggest_routes(routes);
            }
        }
    }
}

impl Machines {
    pub(super) fn scan(&mut self, cx: &mut Context<Self>) {
        self.number = None;
        self.epoch += 1;
        let epoch = self.epoch;
        expire(&mut self.found, Instant::now());
        self.status = if self.found.is_empty() {
            "Looking for nearby computers…"
        } else {
            "Refreshing nearby computers…"
        }
        .into();
        let host = &self.service.read(cx).host;
        let local = host.identity.public.clone();
        let saved = host.book.hosts.values().flatten().cloned().collect();
        self.discovery = Some(cx.spawn(async move |this, cx| {
            let updates = nearby::watch(local, saved);
            let start = Instant::now();
            let mut next_expiry_check = start + Duration::from_millis(500);
            loop {
                let mut batch = Vec::new();
                let mut closed = false;
                for _ in 0..128 {
                    match updates.try_recv() {
                        Ok(update) => batch.push(update),
                        Err(mpsc::TryRecvError::Empty) => break,
                        Err(mpsc::TryRecvError::Disconnected) => {
                            closed = true;
                            break;
                        }
                    }
                }
                // Discovery rounds can be silent for several seconds.
                if !batch.is_empty() || closed || Instant::now() >= next_expiry_check {
                    next_expiry_check = Instant::now() + Duration::from_millis(500);
                    let active = this.update(cx, |this, cx| {
                        if epoch != this.epoch {
                            return false;
                        }
                        #[cfg(test)]
                        if this.found.is_empty()
                            && batch.iter().any(|u| matches!(u, nearby::Update::Found(..)))
                        {
                            eprintln!("First nearby result reached panel in {:?}", start.elapsed());
                        }
                        this.apply_discovery(batch, closed, cx);
                        !closed
                    });
                    if !active.unwrap_or(false) {
                        return;
                    }
                }
                let ms = if start.elapsed() < Duration::from_secs(2) {
                    16
                } else {
                    80
                };
                cx.background_executor()
                    .timer(Duration::from_millis(ms))
                    .await;
            }
        }));
    }
    fn apply_discovery(
        &mut self,
        batch: Vec<nearby::Update>,
        closed: bool,
        cx: &mut Context<Self>,
    ) {
        let now = Instant::now();
        let mut changed = expire(&mut self.found, now);
        let old_status = self.status.clone();
        if changed && self.found.is_empty() && self.status.is_empty() {
            self.status = NO_RESULTS.into();
        }
        for update in batch {
            match update {
                nearby::Update::Found(key, name, route) => {
                    if let Some(row) = observe(&mut self.found, key, name, route, now) {
                        refresh_monitor(row, cx);
                        changed = true;
                    }
                    self.status.clear();
                }
                nearby::Update::Finished(usable) => {
                    self.status = if !usable {
                        "Discovery unavailable. Search again or use an invitation."
                    } else if self.found.is_empty() {
                        NO_RESULTS
                    } else {
                        ""
                    }
                    .into();
                }
            }
        }
        if closed {
            self.status = "Discovery stopped. Search again or use an invitation.".into();
        }
        if changed || self.status != old_status {
            cx.notify();
        }
    }
}

#[test]
fn nearby_keeps_row_order_and_expires_only_stale_addresses() {
    let now = Instant::now();
    let mut rows = vec![];
    let mut add = |key: &str, addr: &str, at| {
        observe(&mut rows, key.into(), key.into(), addr.into(), at).is_some()
    };
    assert!(add("a", "lan", now));
    assert!(add("b", "lan", now));
    assert!(add("a", "vpn", now));
    assert!(!add("a", "vpn", now + Duration::from_secs(5)));
    assert_eq!(rows[0].addresses(), ["lan", "vpn"]);
    assert_eq!(rows[1].key, "b");
    assert!(expire(&mut rows, now + LIVE_FOR));
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].primary(), "vpn");
    assert!(expire(&mut rows, now + LIVE_FOR + Duration::from_secs(5)));
    assert!(rows.is_empty());
}

#[test]
fn discovery_keeps_all_eight_transport_candidates_for_one_identity() {
    let mut rows = vec![];
    let now = Instant::now();
    for n in 0..9 {
        observe(
            &mut rows,
            "key".into(),
            "Studio".into(),
            format!("10.0.0.{n}:47219"),
            now,
        );
    }
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].addresses().len(), 8);
    assert_eq!(rows[0].primary(), "10.0.0.0:47219");
}
