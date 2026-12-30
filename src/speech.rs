//! A single local capture per desktop process. Dropping the owner cancels the
//! worker even when an asynchronous permission prompt outlives the composer.
mod capture;
mod transcript;

use crate::speech_assets::desktop::selected_model;
use async_channel::{Receiver, Sender};
use std::{
    sync::{
        mpsc::{self, RecvTimeoutError},
        Mutex,
    },
    time::{Duration, Instant},
};
use tinyasr::Session;
use transcript::Transcript;

#[derive(Debug)]
pub enum Event {
    Preparing,
    NeedsDownload,
    Authorizing,
    Listening,
    Level(f32),
    Partial(String),
    Final(String),
    Error(String),
}

pub struct Recording {
    pub events: Receiver<Event>,
    finish: mpsc::Sender<()>,
}

impl Recording {
    pub fn finish(&self) {
        let _ = self.finish.send(());
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        self.events.close();
    }
}

pub fn start() -> Recording {
    let (send, events) = async_channel::unbounded();
    let (finish, requested) = mpsc::channel();
    let errors = send.clone();
    if std::thread::Builder::new()
        .name("grove-dictation".into())
        .spawn(move || {
            let _ = send.try_send(Event::Preparing);
            if let Err(message) = listen(&send, &requested) {
                let _ = send.try_send(Event::Error(message));
            }
        })
        .is_err()
    {
        let _ = errors.try_send(Event::Error("Could not start dictation. Try again.".into()));
    }
    Recording { events, finish }
}

fn listen(send: &Sender<Event>, requested: &mpsc::Receiver<()>) -> Result<(), String> {
    static MIC: Mutex<()> = Mutex::new(());
    capture::check_input()?;
    if send.is_closed() {
        return Ok(());
    }
    let Some((language, models)) = selected_model().map_err(|error| {
        tracing::warn!(%error, "Dictation model unavailable");
        "Could not load the dictation model. Reinstall it in Settings and try again.".to_owned()
    })?
    else {
        let _ = send.try_send(Event::NeedsDownload);
        return Ok(());
    };
    if send.is_closed() {
        return Ok(());
    }
    let mut session = Session::new(&models, &language, tinyasr::Options::default())?;
    let _owner = MIC
        .try_lock()
        .map_err(|_| "Finish dictation in the other composer first.")?;
    let _ = send.try_send(Event::Authorizing);
    capture::authorize()?;
    if send.is_closed() {
        return Ok(());
    }
    let (stream, input) = capture::open()?;
    let _ = send.try_send(Event::Listening);
    let mut transcript = Transcript::default();
    let mut last = Instant::now();
    let mut meter = last;
    while !send.is_closed() {
        if requested.try_recv().is_ok() {
            // Stop the input first, then drain already captured samples.
            drop(stream);
            for packet in input {
                if send.is_closed() {
                    return Ok(());
                }
                transcript.update(session.push(&packet?));
            }
            let text = transcript.update(session.finish());
            let _ = send.try_send(Event::Final(text.to_owned()));
            return Ok(());
        }
        let packet = match input.recv_timeout(Duration::from_millis(50)) {
            Ok(packet) => packet?,
            Err(RecvTimeoutError::Timeout) if last.elapsed() < Duration::from_secs(4) => continue,
            Err(_) => {
                return Err("Microphone stopped responding. Check your input and retry.".into())
            }
        };
        last = Instant::now();
        if meter.elapsed() >= Duration::from_millis(64) {
            meter = last;
            let peak = packet.iter().fold(0_f32, |p, x| p.max(x.abs()));
            let _ = send.try_send(Event::Level(peak.sqrt().min(1.)));
        }
        let events = session.push(&packet);
        if !events.is_empty() {
            let _ = send.try_send(Event::Partial(transcript.update(events).to_owned()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropping_owner_invalidates_all_event_receivers() {
        let (tx, events) = async_channel::unbounded();
        let (finish, _) = mpsc::channel();
        let observer = events.clone();
        drop(Recording { events, finish });
        assert!(tx.try_send(Event::Final("stale".into())).is_err());
        assert!(observer.is_closed());
    }

    #[test]
    #[ignore = "downloads the pinned speech assets and reads a 16 kHz mono f32le sample"]
    fn english_recording() {
        let samples = fs_err::read(std::env::var_os("GROVE_TEST_SPEECH_F32").unwrap()).unwrap();
        super::prepare_english_fixture();
        let (language, models) = selected_model().unwrap().unwrap();
        assert_eq!(language, "en");
        let mut session = Session::new(&models, &language, tinyasr::Options::default()).unwrap();
        let mut transcript = Transcript::default();
        for block in samples.chunks(512 * 4) {
            let packet: Vec<_> = block
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b))
                .collect();
            transcript.update(session.push(&packet));
        }
        let result = transcript.update(session.finish());
        eprintln!("English fixture: {result}");
        assert!(result.to_lowercase().contains("front"));
        let mut silent = Session::new(&models, "en", tinyasr::Options::default()).unwrap();
        silent.push(&vec![0.; 32000]);
        assert_eq!(Transcript::default().update(silent.finish()), "");
    }
}

#[cfg(test)]
fn prepare_english_fixture() {
    use crate::speech_assets::desktop::{apply, Action};
    assert!(std::env::var_os("GROVE_CONFIG_DIR").is_some_and(|s| !s.is_empty()));
    apply(Action::Install("en".into())).unwrap();
    apply(Action::Select("en".into())).unwrap();
}

#[cfg(all(test, target_os = "linux"))]
#[test]
#[ignore = "requires an isolated ALSA configuration feeding Front_Center.wav"]
fn speech_paced_input() {
    assert!(std::env::var_os("ALSA_CONFIG_PATH").is_some());
    prepare_english_fixture();
    let recording = start();
    let mut started = None;
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut finishing = false;
    loop {
        assert!(Instant::now() < deadline, "capture stalled");
        match recording.events.try_recv() {
            Ok(Event::NeedsDownload) => panic!("Installed English pack was not available"),
            Ok(Event::Listening) => started = Some(Instant::now()),
            Ok(Event::Final(text)) => {
                eprintln!("Captured {text}");
                assert!(text.to_lowercase().contains("front"));
                return;
            }
            Ok(Event::Error(message)) => panic!("{message}"),
            _ => std::thread::sleep(Duration::from_millis(10)),
        }
        if !finishing && started.is_some_and(|t| t.elapsed() > Duration::from_secs(3)) {
            recording.finish();
            finishing = true;
        }
    }
}
