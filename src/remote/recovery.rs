//! Share one interface sample across host registration and all controllers.
//! Wall time advances through suspend even on platforms where Instant pauses.
use super::*;
use std::{net::IpAddr, sync::Mutex, time::SystemTime};

struct Sample {
    at: SystemTime,
    addresses: Vec<IpAddr>,
    generation: u64,
}

static SAMPLE: Mutex<Option<Sample>> = Mutex::new(None);

pub(super) fn generation() -> u64 {
    let mut sample = SAMPLE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let now = SystemTime::now();
    if let Some(previous) = sample.as_ref() {
        if now
            .duration_since(previous.at)
            .is_ok_and(|d| d < Duration::from_secs(1))
        {
            return previous.generation;
        }
    }
    let Ok(interfaces) = if_addrs::get_if_addrs() else {
        return sample.as_ref().map_or(0, |s| s.generation);
    };
    let mut addresses: Vec<_> = interfaces
        .into_iter()
        .filter(if_addrs::Interface::is_oper_up)
        .map(|i| i.ip())
        .collect();
    addresses.sort_unstable();
    let generation = sample
        .as_ref()
        .map_or(0, |s| s.generation + u64::from(s.addresses != addresses));
    *sample = Some(Sample {
        at: now,
        addresses,
        generation,
    });
    generation
}

pub(super) struct Network {
    generation: u64,
    last: SystemTime,
}

impl Network {
    pub(super) fn new() -> Self {
        Self {
            generation: generation(),
            last: SystemTime::now(),
        }
    }
    pub(super) fn changed(&mut self) -> bool {
        let current = generation();
        let now = SystemTime::now();
        let changed = self.generation != current
            || now
                .duration_since(self.last)
                .is_ok_and(|d| d >= Duration::from_secs(3));
        self.last = now;
        self.generation = current;
        changed
    }
}

// Equal jitter prevents synchronized retry bursts while retaining a lower bound.
pub(super) fn delay(seconds: u64) -> Duration {
    use ring::rand::{SecureRandom, SystemRandom};
    let mut bytes = [0; 4];
    let _ = SystemRandom::new().fill(&mut bytes);
    let half = seconds * 500;
    Duration::from_millis(half + u64::from(u32::from_ne_bytes(bytes)) % (half + 1))
}

#[test]
fn retry_bounds_and_resume() {
    for cap in [1, 2, 4, 8, 16, 30] {
        let wait = delay(cap);
        assert!(wait >= Duration::from_millis(cap * 500) && wait <= Duration::from_secs(cap));
    }
    let mut network = Network::new();
    network.last -= Duration::from_secs(120);
    assert!(network.changed());
    assert!(!network.changed());
}
