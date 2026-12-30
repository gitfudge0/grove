//! Decorative Home leaf. No provider, session or editor state lives here.
mod artwork;
mod flight;
mod sky;

use super::components::isolated_animation;
use crate::theme::campfire::Palette;
use gpui::{AnyElement, App, Window};
use std::{
    cell::Cell,
    time::{Duration, Instant},
};

#[derive(Clone, Copy)]
struct Moment {
    minute: i64,
    sky: sky::Sky,
    colors: Palette,
}

thread_local! {
    static CURRENT: Cell<Option<Moment>> = const { Cell::new(None) };
    #[cfg(test)]
    static CAPTURE: Cell<Option<(Moment,f32)>> = const { Cell::new(None) };
}
fn current() -> Moment {
    #[cfg(test)]
    if let Some((moment, _)) = CAPTURE.get() {
        return moment;
    }
    let minute = jiff::Timestamp::now().as_second().div_euclid(60);
    if let Some(moment) = CURRENT.get().filter(|m| m.minute == minute) {
        return moment;
    }
    let sky = sky::now();
    let colors = crate::theme::campfire::palette(sky.sun_altitude as f32, sky.rising);
    let moment = Moment {
        minute,
        sky,
        colors,
    };
    CURRENT.set(Some(moment));
    moment
}

pub(crate) fn palette() -> Palette {
    current().colors
}

#[cfg(test)]
pub(crate) fn fixture(time: i64, zone: &str, offset: i32, phase: f32) {
    let sky = sky::at(time, zone, offset);
    CAPTURE.set(Some((
        Moment {
            minute: time.div_euclid(60),
            sky,
            colors: crate::theme::campfire::palette(sky.sun_altitude as f32, sky.rising),
        },
        phase,
    )));
}

struct Scene {
    moment: Moment,
    artwork: artwork::Artwork,
    start: Instant,
    pending: Cell<bool>,
    flights: std::cell::RefCell<flight::Flights>,
}

impl Scene {
    fn new(moment: &Moment) -> Self {
        let flights = flight::Flights::default();
        #[cfg(test)]
        let flights = if CAPTURE.get().is_some() {
            flight::Flights::snapshot()
        } else {
            flights
        };
        Self {
            moment: *moment,
            artwork: artwork::Artwork::new(moment),
            start: Instant::now(),
            pending: Cell::new(false),
            flights: std::cell::RefCell::new(flights),
        }
    }
}

/// The keyed holder lives only while Home is mounted. The minute timer refreshes
/// the surrounding controls, while motion invalidates only the artwork.
pub(crate) fn landscape(window: &mut Window, cx: &mut App) -> AnyElement {
    let now = current();
    let state = window.use_keyed_state("home-sky", cx, |_, cx| {
        cx.on_release(|scene: &mut Scene, cx| scene.artwork.release(cx))
            .detach();
        cx.spawn(async move |this, cx| loop {
            let seconds = 60 - jiff::Timestamp::now().as_second().rem_euclid(60);
            cx.background_executor()
                .timer(Duration::from_secs(seconds as u64))
                .await;
            if this.update(cx, |_, cx| cx.notify()).is_err() {
                break;
            }
        })
        .detach();
        Scene::new(&now)
    });
    if state.read(cx).moment.minute != now.minute {
        state.update(cx, |scene, cx| {
            scene.artwork.refresh(&now, cx);
            scene.moment = now;
        });
    }
    isolated_animation("campfire-motion".into(), move |window, cx| {
        let scene = state.read(cx);
        let moving = !cx.reduce_motion() && window.is_window_active();
        let t = if moving {
            scene.start.elapsed().as_secs_f32()
        } else {
            0.
        };
        #[cfg(test)]
        let t = CAPTURE.get().map_or(t, |(_, phase)| phase);
        #[cfg(test)]
        let fly = CAPTURE.get().map_or(moving, |(_, phase)| phase > 0.);
        #[cfg(not(test))]
        let fly = moving;
        let result = scene.artwork.draw(
            &scene.moment,
            t,
            fly.then_some(&mut *scene.flights.borrow_mut()),
        );
        if moving && !scene.pending.replace(true) {
            let weak = state.downgrade();
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
                let _ = this.update(cx, |_, cx| {
                    if let Some(scene) = weak.upgrade() {
                        scene.read(cx).pending.set(false);
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        result
    })
}
