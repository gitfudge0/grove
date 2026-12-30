//! Scene-local scheduling. Do not tie encounters to render count or the solar refresh.
use std::{collections::hash_map::RandomState, hash::BuildHasher};

#[derive(Default)]
pub(super) struct Flights {
    seed: RandomState,
    #[cfg(test)]
    snapshot: bool,
    roll_at: f32,
    sighting: Option<(f32, f32, f32, f32)>,
}

const BIRD: [&str; 3] = ["bird0", "bird1", "bird2"];
const BAT: [&str; 3] = ["bat0", "bat1", "bat2"];
const OWL: [&str; 3] = ["owl0", "owl1", "owl2"];

impl Flights {
    #[cfg(test)]
    pub(super) fn snapshot() -> Self {
        Self {
            snapshot: true,
            ..Self::default()
        }
    }

    fn sample(&self, index: u32, channel: u8) -> f32 {
        #[cfg(test)]
        if self.snapshot {
            return 0.02;
        }
        (self.seed.hash_one((index, channel)) >> 40) as f32 / 16777216.
    }

    fn encounter(&mut self, t: f32, minute: u16, roll: f32) {
        if minute >= 240 {
            self.sighting = None;
            return;
        }
        if self.sighting.is_some_and(|(start, ..)| t - start >= 4.5) {
            self.sighting = None;
        }
        if t < self.roll_at {
            return;
        }
        self.roll_at = t + 10.;
        if roll < 0.05 {
            let r = |k| self.sample(t.to_bits(), k);
            self.sighting = Some((
                t,
                if r(1) < 0.5 { 38. } else { 722. },
                158. + 87. * r(2),
                -34. + 11. * r(3),
            ));
            self.roll_at = t + 45.;
        }
    }

    pub(super) fn draw(
        &mut self,
        t: f32,
        minute: u16,
        mut add: impl FnMut(&str, f32, f32, f32, f32),
    ) {
        #[cfg(test)]
        if self.snapshot && self.roll_at == 0. {
            self.encounter(0., minute, 0.02);
        }
        let roll = self.sample(self.roll_at.to_bits(), 0);
        self.encounter(t, minute, roll);
        if let Some((start, from, target, h)) = self.sighting {
            let u = t - start;
            let x = target
                + (from - target) * (1. - u / 1.55).max(0.).powi(3)
                + (760. - from - target) * ((u - 3.55) / 0.95).max(0.).powi(3);
            let y = h + 2.1 * (4. * u).sin()
                - 13. * (1. - u / 1.55).max(0.).powi(2)
                - 22. * ((u - 3.55) / 0.95).max(0.).powi(2);
            let alpha = 1f32.min(u * 3.).min((4.5 - u) * 3.);
            add("aura", x, y, 1., alpha);
            add(
                "beam",
                x + 4. * (u * 3.).sin(),
                y,
                1.,
                ((u - 1.46) * 5.).min((3.44 - u) * 5.),
            );
            add("saucer", x, y, 1., alpha);
            add("portholes", x, y, 1., alpha * (0.5 + 0.5 * (u * 20.).cos()));
        }
        // One flock per interval, randomized independently of the frame rate.
        let night = !(330..1110).contains(&minute);
        let cycle = if night { 10. } else { 11. };
        let index = (t / cycle) as u32;
        let r = |channel| self.sample(index, channel);
        let owl = night && (index.is_multiple_of(2) == (self.sample(0, 9) < 0.5));
        let bat = night && !owl;
        let frames = if owl {
            OWL
        } else if bat {
            BAT
        } else {
            BIRD
        };
        let duration = if owl { 8. } else { 5. } + 1.4 * r(1);
        let count = if owl {
            1
        } else if bat {
            2
        } else {
            2 + (3. * r(2)) as usize
        };
        let dir = if r(3) < 0.5 { -1. } else { 1. };
        for (i, offset) in [0., 10., -9., 16.].into_iter().take(count).enumerate() {
            let age = t % cycle - i as f32 * 0.25;
            let u = age / duration;
            if !(0.0..1.0).contains(&u) {
                continue;
            }
            let phase = r(10 + i as u8) * std::f32::consts::TAU;
            let x = 380. + dir * (u - 0.5) * 640. + if bat { 6. * (5. * age).sin() } else { 0. };
            let y = -19.
                + 10. * r(4)
                + offset
                + (22. * r(5) - 11.) * (u - 0.5)
                + if bat {
                    8. * (4. * age + phase).sin()
                } else {
                    3. * (1.6 * age + phase).sin()
                };
            let speed = if owl {
                1.25
            } else if bat {
                4.5
            } else {
                3.
            };
            let beat = (age * std::f32::consts::TAU * speed + phase).sin();
            let wing = if owl && (age * 1.65 + phase).sin() > 0.05 {
                1
            } else if beat > 0.35 {
                0
            } else if beat < -0.35 {
                2
            } else {
                1
            };
            add(
                frames[wing],
                x,
                y.clamp(-44., 5.),
                0.98 + r(6) * 0.2,
                (u * 7.).min((1. - u) * 7.),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn midnight_window_probability_and_cooldown() {
        let mut flights = Flights::default();
        flights.encounter(0., 1439, 0.);
        assert!(flights.sighting.is_none());
        flights.encounter(1., 0, 0.05);
        assert!(flights.sighting.is_none());
        flights.encounter(10., 1, 0.);
        assert!(flights.sighting.is_none());
        flights.encounter(11., 1, 0.049);
        assert!(flights.sighting.is_some());
        flights.encounter(16., 1, 0.);
        assert!(flights.sighting.is_none());
        flights.encounter(55., 1, 0.);
        assert!(flights.sighting.is_none());
        flights.encounter(56., 239, 0.);
        assert!(flights.sighting.is_some());
        flights.encounter(57., 240, 0.);
        assert!(flights.sighting.is_none());
    }
    #[test]
    fn wildlife_switches_with_local_time() {
        let mut flights = Flights::default();
        for minute in [329, 330, 1109, 1110] {
            let mut seen = String::new();
            for t in [2., 12.] {
                flights.draw(t, minute, |id, _, _, _, _| seen.push_str(id));
            }
            let day = (330..1110).contains(&minute);
            assert_eq!(seen.contains("bird"), day);
            assert_eq!(seen.contains("bat"), !day);
            assert_eq!(seen.contains("owl"), !day);
        }
    }
}
