//! A single local capture per desktop process. Dropping the owner cancels the
//! worker even when an asynchronous permission prompt outlives the composer.
mod capture;
mod transcript;

use crate::speech_assets::Asset;
use async_channel::{Receiver, Sender};
use std::{
    sync::{
        mpsc::{self, RecvTimeoutError},
        Mutex,
    },
    time::{Duration, Instant},
};
use tinyasr::{Files, Models, Session};
use transcript::Transcript;

#[derive(Debug)]
pub enum Event {
    Preparing,
    NeedsDownload,
    Downloading,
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
    approve: mpsc::Sender<()>,
}

impl Recording {
    pub fn download(&self) {
        let _ = self.approve.send(());
    }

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
    let (approve, approval) = mpsc::channel();
    let errors = send.clone();
    if std::thread::Builder::new()
        .name("grove-dictation".into())
        .spawn(move || {
            let _ = send.try_send(Event::Preparing);
            if let Err(message) = listen(&send, &requested, approval) {
                let _ = send.try_send(Event::Error(message));
            }
        })
        .is_err()
    {
        let _ = errors.try_send(Event::Error("Could not start dictation. Try again.".into()));
    }
    Recording {
        events,
        finish,
        approve,
    }
}

fn english(mut allow_download: impl FnMut() -> bool) -> Result<Models, String> {
    let mut load = |asset: Asset| {
        asset.load(&mut allow_download).map_err(|error| {
            tracing::warn!(%error,"English speech assets unavailable");
            "Could not load English dictation. Check your connection and disk space, then retry."
                .to_owned()
        })
    };
    Models::load(Files {
        asr: &load(Asset::English)?,
        vad: &load(Asset::Vad)?,
    })
    .map_err(|_| "Could not read the English speech model.".to_owned())
}

fn download_permission(
    send: &Sender<Event>,
    approval: mpsc::Receiver<()>,
) -> impl FnMut() -> bool + '_ {
    let mut approved = false;
    move || {
        if !approved {
            if send.try_send(Event::NeedsDownload).is_err() || approval.recv().is_err() {
                return false;
            }
            approved = true;
            let _ = send.try_send(Event::Downloading);
        }
        !send.is_closed()
    }
}

fn listen(
    send: &Sender<Event>,
    requested: &mpsc::Receiver<()>,
    approval: mpsc::Receiver<()>,
) -> Result<(), String> {
    static MIC: Mutex<()> = Mutex::new(());
    capture::check_input()?;
    if send.is_closed() {
        return Ok(());
    }
    let models = english(download_permission(send, approval))?;
    if send.is_closed() {
        return Ok(());
    }
    let mut session = Session::new(&models, "en", tinyasr::Options::default())?;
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
    fn one_download_decision_per_attempt() {
        let (tx, events) = async_channel::unbounded();
        let (approve, approval) = mpsc::channel();
        let mut allow = download_permission(&tx, approval);
        approve.send(()).unwrap();
        drop(approve);
        assert!(allow());
        assert!(allow());
        assert!(matches!(events.try_recv(), Ok(Event::NeedsDownload)));
        assert!(matches!(events.try_recv(), Ok(Event::Downloading)));
        assert!(events.is_empty());
        let (cancel, approval) = mpsc::channel();
        drop(cancel);
        assert!(!download_permission(&tx, approval)());
        assert!(matches!(events.try_recv(), Ok(Event::NeedsDownload)));
        assert!(events.is_empty());
    }

    #[test]
    fn dropping_owner_invalidates_all_event_receivers() {
        let (tx, events) = async_channel::unbounded();
        let (finish, _) = mpsc::channel();
        let observer = events.clone();
        let (approve, approval) = mpsc::channel();
        drop(Recording {
            events,
            finish,
            approve,
        });
        assert!(tx.try_send(Event::Final("stale".into())).is_err());
        assert!(observer.is_closed());
        assert!(approval.recv().is_err());
    }

    #[test]
    #[ignore = "downloads the pinned speech assets and reads a 16 kHz mono f32le sample"]
    fn english_recording() {
        let samples = fs_err::read(std::env::var_os("GROVE_TEST_SPEECH_F32").unwrap()).unwrap();
        let models = english(|| true).unwrap();
        let mut session = Session::new(&models, "en", tinyasr::Options::default()).unwrap();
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

#[cfg(all(test, target_os = "linux"))]
#[test]
#[ignore = "requires an isolated ALSA configuration feeding Front_Center.wav"]
fn speech_paced_input() {
    assert!(std::env::var_os("ALSA_CONFIG_PATH").is_some());
    let recording = start();
    let mut started = None;
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut finishing = false;
    loop {
        assert!(Instant::now() < deadline, "capture stalled");
        match recording.events.try_recv() {
            Ok(Event::NeedsDownload) => recording.download(),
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
