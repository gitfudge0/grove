//! Native microphone input. Only the dictation worker opens the default route.
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample, Stream};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, SyncSender, TrySendError},
    Arc,
};

const NO_DEVICE: &str = "No microphone found. Connect one or select a default input and try again.";
#[cfg(target_os = "windows")]
const UNAVAILABLE: &str =
    "Check the default input and allow desktop apps to use your microphone in Windows Settings.";
#[cfg(not(target_os = "windows"))]
const UNAVAILABLE: &str =
    "Cannot open the microphone. Check input settings and microphone access, then try again.";
const LOST: &str = "Microphone disconnected. Check your input and try again.";
const OVERRUN: &str = "Audio capture fell behind. Try dictating again.";
const RATE: u32 = 16_000;
const PACKET: usize = 512;
type Samples = Result<Vec<f32>, String>;

/// Do not probe stream formats here. Some backends open the device to do so.
/// ALSA may report a virtual default even when the hardware is disconnected.
pub(super) fn check_input() -> Result<(), String> {
    default_input().map(drop)
}

fn default_input() -> Result<cpal::Device, String> {
    cpal::default_host()
        .default_input_device()
        .ok_or_else(|| NO_DEVICE.into())
}

/// Request access before opening a stream, so the caller can recheck cancellation
/// if a system prompt delayed startup. Other platforms check access on open.
pub(super) fn authorize() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        macos_access()
    }
    #[cfg(not(target_os = "macos"))]
    Ok(())
}

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn macos_access() -> Result<(), String> {
    use objc::runtime::{Object, BOOL, YES};
    use objc::{class, msg_send, sel, sel_impl};
    use std::time::Duration;

    #[link(name = "AVFoundation", kind = "framework")]
    extern "C" {
        static AVMediaTypeAudio: *mut Object;
    }

    // SAFETY: AVFoundation's audio type is a process-lifetime NSString. The
    // copied completion block accepts BOOL and owns only its channel sender.
    // An unbundled executable may lack the usage key required for a TCC prompt.
    let granted = unsafe {
        let status: isize =
            msg_send![class!(AVCaptureDevice), authorizationStatusForMediaType: AVMediaTypeAudio];
        match status {
            3 => true, // AVAuthorizationStatusAuthorized
            0 => {
                let bundle: *mut Object = msg_send![class!(NSBundle), mainBundle];
                let key: *mut Object = msg_send![class!(NSString), stringWithUTF8String: c"NSMicrophoneUsageDescription".as_ptr()];
                let usage: *mut Object = msg_send![bundle, objectForInfoDictionaryKey: key];
                if usage.is_null() {
                    return Err("Open Grove.app to enable microphone access.".into());
                }
                let (tx, rx) = mpsc::channel();
                let callback = block::ConcreteBlock::new(move |allowed: BOOL| {
                    let _ = tx.send(allowed == YES);
                })
                .copy();
                let _: () = msg_send![class!(AVCaptureDevice), requestAccessForMediaType: AVMediaTypeAudio completionHandler: &*callback];
                rx.recv_timeout(Duration::from_secs(60)).map_err(|_| {
                    "Microphone access request timed out. Respond to the prompt and try again."
                })?
            }
            _ => false,
        }
    };
    if granted {
        Ok(())
    } else {
        Err(
            "Allow Grove microphone access in System Settings → Privacy & Security → Microphone."
                .into(),
        )
    }
}

pub(super) fn open() -> Result<(Stream, Receiver<Samples>), String> {
    let device = default_input()?;
    let format = device.default_input_config().map_err(|err| match err {
        cpal::DefaultStreamConfigError::DeviceNotAvailable => NO_DEVICE,
        _ => UNAVAILABLE,
    })?;
    let config = format.config();
    if config.channels == 0 || !(8_000..=384_000).contains(&config.sample_rate.0) {
        return Err("Choose a microphone with a supported sample rate.".into());
    }
    match format.sample_format() {
        SampleFormat::F32 => start::<f32>(&device, &config),
        SampleFormat::F64 => start::<f64>(&device, &config),
        SampleFormat::I8 => start::<i8>(&device, &config),
        SampleFormat::I16 => start::<i16>(&device, &config),
        SampleFormat::I24 => start::<cpal::I24>(&device, &config),
        SampleFormat::I32 => start::<i32>(&device, &config),
        SampleFormat::I64 => start::<i64>(&device, &config),
        SampleFormat::U8 => start::<u8>(&device, &config),
        SampleFormat::U16 => start::<u16>(&device, &config),
        SampleFormat::U32 => start::<u32>(&device, &config),
        SampleFormat::U64 => start::<u64>(&device, &config),
        _ => Err("Choose a microphone with a supported audio format.".into()),
    }
}

// Fixed-size packets keep allocation and waiting out of the device callback.
struct Packet {
    data: [f32; PACKET],
    len: usize,
}

fn mix<T: Sample>(frames: &[T], channels: usize) -> Packet
where
    f32: FromSample<T>,
{
    let mut data = [0.0; PACKET];
    let len = frames.len() / channels;
    for (out, frame) in data.iter_mut().zip(frames.chunks_exact(channels)) {
        let sum = frame.iter().map(|&s| s.to_sample::<f32>()).sum::<f32>();
        if sum.is_finite() {
            *out = (sum / channels as f32).clamp(-1.0, 1.0);
        }
    }
    Packet { data, len }
}

#[derive(Clone)]
struct Input {
    tx: SyncSender<Result<Packet, &'static str>>,
    overrun: Arc<AtomicBool>,
}

impl Input {
    fn send(&self, packet: Result<Packet, &'static str>) {
        if let Err(TrySendError::Full(_)) = self.tx.try_send(packet) {
            // Never silently produce a transcript from a truncated recording.
            self.overrun.store(true, Ordering::Release);
        }
    }
}

fn start<T: SizedSample>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
) -> Result<(Stream, Receiver<Samples>), String>
where
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels);
    let (tx, rx) = mpsc::sync_channel(128);
    let overrun = Arc::new(AtomicBool::new(false));
    let input = Input {
        tx,
        overrun: overrun.clone(),
    };
    let errors = input.clone();
    let stream = device
        .build_input_stream(
            config,
            move |data: &[T], _| {
                for frames in data.chunks(PACKET * channels) {
                    input.send(Ok(mix(frames, channels)));
                }
            },
            move |err| {
                errors.send(Err(match err {
                    cpal::StreamError::DeviceNotAvailable => LOST,
                    cpal::StreamError::BackendSpecific { .. } => UNAVAILABLE,
                }));
            },
            None,
        )
        .map_err(|err| match err {
            cpal::BuildStreamError::DeviceNotAvailable => NO_DEVICE,
            _ => UNAVAILABLE,
        })?;
    let (tx, samples) = mpsc::sync_channel(32);
    let rate = config.sample_rate.0;
    std::thread::Builder::new()
        .name("microphone-resampler".into())
        .spawn(move || convert(rate, rx, &overrun, &tx))
        .map_err(|_| UNAVAILABLE)?;
    stream.play().map_err(|_| UNAVAILABLE)?;
    Ok((stream, samples))
}

// Integrate each output interval over the corresponding input frames. Integer
// phase preserves fractional boundaries across callbacks (notably 44.1 kHz).
fn convert(
    rate: u32,
    input: Receiver<Result<Packet, &'static str>>,
    overrun: &AtomicBool,
    output: &SyncSender<Samples>,
) {
    let mut remaining = rate;
    let mut sum = 0.0;
    for packet in input {
        if overrun.load(Ordering::Acquire) {
            let _ = output.send(Err(OVERRUN.into()));
            return;
        }
        let packet = match packet {
            Ok(packet) => packet,
            Err(message) => {
                let _ = output.send(Err(message.into()));
                return;
            }
        };
        let mut samples = Vec::with_capacity((packet.len * RATE as usize).div_ceil(rate as usize));
        for &sample in &packet.data[..packet.len] {
            let mut weight = RATE;
            while weight != 0 {
                let take = remaining.min(weight);
                sum += sample * take as f32;
                weight -= take;
                remaining -= take;
                if remaining == 0 {
                    samples.push(sum / rate as f32);
                    remaining = rate;
                    sum = 0.0;
                }
            }
        }
        if !samples.is_empty() && output.send(Ok(samples)).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stereo_downmix_normalizes_integer_and_float_input() {
        let samples = mix(&[i16::MIN, i16::MIN, 16384, -16384, 0, 16384], 2);
        assert_eq!(&samples.data[..samples.len], &[-1.0, 0.0, 0.25]);
        let samples = mix(&[f32::NAN, 1.0, -2.0, -2.0], 2);
        assert_eq!(&samples.data[..samples.len], &[0.0, -1.0]);
    }

    #[test]
    fn conversion_keeps_sample_count_across_uneven_packets() {
        for rate in [8_000, 16_000, 44_100, 48_000, 96_000] {
            let (tx, input) = mpsc::sync_channel(256);
            for chunk in vec![0.5f32; rate as usize].chunks(413) {
                tx.send(Ok(mix(chunk, 1))).unwrap();
            }
            drop(tx);
            let (output, rx) = mpsc::sync_channel(256);
            convert(rate, input, &AtomicBool::new(false), &output);
            let samples: Vec<_> = rx.try_iter().flat_map(Result::unwrap).collect();
            assert_eq!(samples, vec![0.5; RATE as usize]);
        }
    }

    #[test]
    fn lost_device_and_full_queue_both_terminate_conversion() {
        for overflow in [false, true] {
            let (tx, input) = mpsc::sync_channel(1);
            let overrun = Arc::new(AtomicBool::new(false));
            let sender = Input {
                tx,
                overrun: overrun.clone(),
            };
            if overflow {
                sender.send(Ok(mix(&[1.0f32], 1)));
            }
            sender.send(Err(LOST));
            let (output, rx) = mpsc::sync_channel(1);
            convert(RATE, input, &overrun, &output);
            assert_eq!(
                rx.try_recv().unwrap().unwrap_err(),
                if overflow { OVERRUN } else { LOST }
            );
        }
    }
}
