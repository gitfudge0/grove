//! One worker owns one wasm instance, its model, audio buffer and session.
//! All allocations are reclaimed together when the worker terminates.
#[path = "../../../src/speech/transcript.rs"]
mod transcript;
use std::cell::RefCell;
use tinyasr::{Files, Models, Session};
use transcript::Transcript;

struct Recording {
    session: Session<'static>,
    transcript: Transcript,
    len: usize,
}
thread_local! {
    static STATE: RefCell<Option<Recording>>=const{RefCell::new(None)};
}

#[no_mangle]
pub extern "C" fn alloc(bytes: usize) -> *mut f32 {
    vec![0f32; bytes.div_ceil(4)].leak().as_mut_ptr()
}

/// # Safety
/// Pointers refer to distinct buffers returned by alloc with their original lengths.
#[no_mangle]
pub unsafe extern "C" fn init(
    asr: *const u8,
    n: usize,
    vad: *const u8,
    m: usize,
    language: *const u8,
    length: usize,
) -> u32 {
    let Ok(language) = std::str::from_utf8(std::slice::from_raw_parts(language, length)) else {
        return 0;
    };
    let Ok(models) = Models::load(Files {
        asr: std::slice::from_raw_parts(asr, n),
        vad: std::slice::from_raw_parts(vad, m),
    }) else {
        return 0;
    };
    let Ok(session) = Session::new(Box::leak(Box::new(models)), language, Default::default())
    else {
        return 0;
    };
    STATE.with(|state| {
        state.replace(Some(Recording {
            session,
            transcript: Transcript::default(),
            len: 0,
        }));
    });
    1
}

fn decode(input: Option<&[f32]>) -> *const u8 {
    STATE.with_borrow_mut(|state| {
        let recording = state.as_mut().unwrap();
        let events = match input {
            Some(audio) => recording.session.push(audio),
            None => recording.session.finish(),
        };
        let text = recording.transcript.update(events);
        recording.len = text.len();
        text.as_ptr()
    })
}

/// # Safety
/// Input is the aligned audio allocation, with count measured in samples.
#[no_mangle]
pub unsafe extern "C" fn push(input: *const f32, count: usize) -> *const u8 {
    decode(Some(std::slice::from_raw_parts(input, count)))
}

#[no_mangle]
pub extern "C" fn finish() -> *const u8 {
    decode(None)
}

#[no_mangle]
pub extern "C" fn text_len() -> usize {
    STATE.with_borrow(|state| state.as_ref().unwrap().len)
}
