//! Cross-platform Rust SDK & C ABI (`tinyasr_sdk.dll` on Windows, `libtinyasr_sdk.so` on Linux)
//! for connecting TinyASR speech-to-text models and input audio filtering into any language.

pub mod filter;

use std::ffi::{CStr, CString, c_char, c_float, c_int};
use std::fmt::Write;
use std::path::Path;
use std::ptr;
use std::slice;
use std::sync::{Arc, Mutex};

pub use filter::{AudioFilter, FilterConfig, FilterPreset};
pub use tinyasr::{Event, Models, Options, SAMPLE_RATE, Session, Transcription, Word, lid};

static LAST_ERROR: Mutex<String> = Mutex::new(String::new());

fn set_error(msg: impl Into<String>) {
    if let Ok(mut e) = LAST_ERROR.lock() {
        *e = msg.into();
    }
}

fn clear_error() {
    if let Ok(mut e) = LAST_ERROR.lock() {
        e.clear();
    }
}

unsafe fn cstr_to_string(ptr: *const c_char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(ptr).to_string_lossy().into_owned() }
}

fn into_c_string(s: String) -> *mut c_char {
    CString::new(s)
        .map(CString::into_raw)
        .unwrap_or(ptr::null_mut())
}

// ------------------------------------------------------------------ JSON helpers

fn push_json_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn push_words_json(out: &mut String, words: &[Word]) {
    out.push('[');
    for (i, w) in words.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str("{\"text\":");
        push_json_str(out, &w.text);
        let _ = write!(
            out,
            ",\"start\":{:.3},\"end\":{:.3},\"join\":{}}}",
            w.start, w.end, w.join
        );
    }
    out.push(']');
}

pub fn events_to_json(events: &[Event]) -> String {
    let mut out = String::with_capacity(256);
    out.push('[');
    for (i, ev) in events.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        match ev {
            Event::Commit(words) => {
                out.push_str("{\"type\":\"commit\",\"words\":");
                push_words_json(&mut out, words);
                out.push('}');
            }
            Event::Replace(words) => {
                out.push_str("{\"type\":\"replace\",\"words\":");
                push_words_json(&mut out, words);
                out.push('}');
            }
            Event::Partial { open, tail } => {
                out.push_str("{\"type\":\"partial\",\"open\":");
                push_words_json(&mut out, open);
                out.push_str(",\"tail\":");
                push_words_json(&mut out, tail);
                out.push('}');
            }
            Event::Eou { at, p } => {
                let _ = write!(out, "{{\"type\":\"eou\",\"at\":{at:.3},\"p\":{p:.4}}}");
            }
        }
    }
    out.push(']');
    out
}

pub fn words_to_json(words: &[Word]) -> String {
    let mut out = String::with_capacity(128);
    push_words_json(&mut out, words);
    out
}

// ------------------------------------------------------------------ Opaque handle types

pub struct TinyAsrModels {
    models: Arc<Models>,
}

/// Lifetime invariant: `session` borrows the heap-allocated `Models` inside `_models`.
/// Field order guarantees `session` is dropped strictly before `_models`.
pub struct TinyAsrSession {
    session: Session<'static>,
    filter: AudioFilter,
    _models: Arc<Models>,
}

/// Lifetime invariant: same as `TinyAsrSession`.
pub struct TinyAsrFile {
    file: Transcription<'static>,
    filter: AudioFilter,
    _models: Arc<Models>,
}

pub struct TinyAsrLid {
    lid: lid::Model,
}

// ------------------------------------------------------------------ General API

/// Return SDK / underlying tinyasr version (matches `tinyasr::version()`).
#[unsafe(no_mangle)]
pub extern "C" fn tinyasr_sdk_version() -> u32 {
    tinyasr::version()
}

/// Return a newly allocated UTF-8 string describing the last error.
/// Caller must free with `tinyasr_sdk_string_free`.
#[unsafe(no_mangle)]
pub extern "C" fn tinyasr_sdk_last_error() -> *mut c_char {
    let msg = LAST_ERROR.lock().map(|e| e.clone()).unwrap_or_default();
    into_c_string(msg)
}

/// Free any string returned by `tinyasr_sdk_*`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tinyasr_sdk_string_free(s: *mut c_char) {
    if !s.is_null() {
        unsafe {
            drop(CString::from_raw(s));
        }
    }
}

// ------------------------------------------------------------------ Standalone Audio Filter API

/// Create a stateful input audio filter from a preset:
/// `0` = Off, `1` = Speech (default), `2` = Noisy.
#[unsafe(no_mangle)]
pub extern "C" fn tinyasr_filter_new(sample_rate: c_float, preset: c_int) -> *mut AudioFilter {
    let sr = if sample_rate > 0.0 {
        sample_rate
    } else {
        SAMPLE_RATE as f32
    };
    let f = AudioFilter::from_preset(sr, FilterPreset::from_i32(preset));
    Box::into_raw(Box::new(f))
}

/// Create a stateful input audio filter with custom DSP parameters.
#[unsafe(no_mangle)]
pub extern "C" fn tinyasr_filter_new_custom(
    sample_rate: c_float,
    hpf_hz: c_float,
    lpf_hz: c_float,
    gate_db: c_float,
    agc_enabled: c_int,
    target_rms: c_float,
    max_gain: c_float,
) -> *mut AudioFilter {
    let cfg = FilterConfig {
        enabled: true,
        sample_rate: if sample_rate > 0.0 {
            sample_rate
        } else {
            SAMPLE_RATE as f32
        },
        dc_removal: true,
        hpf_hz,
        lpf_hz,
        gate_db,
        agc_enabled: agc_enabled != 0,
        target_rms: if target_rms > 0.0 { target_rms } else { 0.12 },
        max_gain: if max_gain >= 1.0 { max_gain } else { 1.0 },
    };
    Box::into_raw(Box::new(AudioFilter::new(cfg)))
}

/// Process float32 PCM samples in-place.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tinyasr_filter_process(
    filter: *mut AudioFilter,
    pcm: *mut c_float,
    len: usize,
) {
    if filter.is_null() || pcm.is_null() || len == 0 {
        return;
    }
    let f = unsafe { &mut *filter };
    let samples = unsafe { slice::from_raw_parts_mut(pcm, len) };
    f.process_in_place(samples);
}

/// Reset filter internal state (e.g. between recordings).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tinyasr_filter_reset(filter: *mut AudioFilter) {
    if !filter.is_null() {
        unsafe { (*filter).reset() };
    }
}

/// Free a filter created by `tinyasr_filter_new` or `tinyasr_filter_new_custom`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tinyasr_filter_free(filter: *mut AudioFilter) {
    if !filter.is_null() {
        unsafe {
            drop(Box::from_raw(filter));
        }
    }
}

// ------------------------------------------------------------------ Models API

/// Load ASR (`.tzf`), Silero VAD (`.onnx`), and optional paragraph model (`.tpar`, pass NULL or "" to skip).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tinyasr_sdk_load(
    asr_path: *const c_char,
    vad_path: *const c_char,
    para_path: *const c_char,
    threads: c_int,
) -> *mut TinyAsrModels {
    clear_error();
    let asr = unsafe { cstr_to_string(asr_path) };
    let vad = unsafe { cstr_to_string(vad_path) };
    let para = unsafe { cstr_to_string(para_path) };

    let mut models = match Models::load_file(&asr, &vad) {
        Ok(m) => m,
        Err(e) => {
            set_error(format!("Failed to load ASR/VAD models: {e}"));
            return ptr::null_mut();
        }
    };

    if !para.is_empty() && Path::new(&para).exists() {
        if let Err(e) = models.set_para_file(Some(Path::new(&para))) {
            set_error(format!("Failed to load paragraph model: {e}"));
            return ptr::null_mut();
        }
    }

    let n_threads = if threads > 0 { threads as usize } else { 2 };
    models.set_threads(n_threads);

    Box::into_raw(Box::new(TinyAsrModels {
        models: Arc::new(models),
    }))
}

/// Return comma-separated language codes supported by the loaded model.
/// Caller must free with `tinyasr_sdk_string_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tinyasr_sdk_langs(models: *const TinyAsrModels) -> *mut c_char {
    if models.is_null() {
        return into_c_string(String::new());
    }
    let m = unsafe { &*models };
    into_c_string(m.models.langs().join(","))
}

/// Free loaded models.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tinyasr_sdk_free(models: *mut TinyAsrModels) {
    if !models.is_null() {
        unsafe {
            drop(Box::from_raw(models));
        }
    }
}

// ------------------------------------------------------------------ Streaming Session API

/// Create a live streaming session with optional built-in input audio filter (`0`=Off, `1`=Speech, `2`=Noisy).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tinyasr_sdk_session_new(
    models: *const TinyAsrModels,
    lang: *const c_char,
    beam: c_int,
    low_cpu: c_int,
    filter_preset: c_int,
) -> *mut TinyAsrSession {
    clear_error();
    if models.is_null() {
        set_error("Models handle is null");
        return ptr::null_mut();
    }
    let lang_str = unsafe { cstr_to_string(lang) };
    let m_box = unsafe { &*models };
    let models_arc = Arc::clone(&m_box.models);
    let models_static: &'static Models = unsafe { &*Arc::as_ptr(&models_arc) };

    let mut opt = Options::default();
    if beam > 0 {
        opt.beam = beam as usize;
    }
    opt.low_cpu = low_cpu != 0;

    let filter = AudioFilter::from_preset(SAMPLE_RATE as f32, FilterPreset::from_i32(filter_preset));
    match Session::new(models_static, &lang_str, opt) {
        Ok(session) => Box::into_raw(Box::new(TinyAsrSession {
            session,
            filter,
            _models: models_arc,
        })),
        Err(e) => {
            set_error(e);
            ptr::null_mut()
        }
    }
}

/// Push 16 kHz mono float32 PCM samples into a streaming session.
/// Applies the session's audio filter automatically. Returns JSON array of events.
/// Caller must free the returned string with `tinyasr_sdk_string_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tinyasr_sdk_session_push(
    session: *mut TinyAsrSession,
    pcm: *const c_float,
    len: usize,
) -> *mut c_char {
    if session.is_null() || pcm.is_null() || len == 0 {
        return into_c_string("[]".to_string());
    }
    let s_box = unsafe { &mut *session };
    let mut buf = unsafe { slice::from_raw_parts(pcm, len) }.to_vec();
    s_box.filter.process_in_place(&mut buf);
    let events = s_box.session.push(&buf);
    into_c_string(events_to_json(&events))
}

/// Finish the session and return final JSON events.
/// Caller must free with `tinyasr_sdk_string_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tinyasr_sdk_session_finish(
    session: *mut TinyAsrSession,
) -> *mut c_char {
    if session.is_null() {
        return into_c_string("[]".to_string());
    }
    let s_box = unsafe { &mut *session };
    let events = s_box.session.finish();
    into_c_string(events_to_json(&events))
}

/// Free a streaming session.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tinyasr_sdk_session_free(session: *mut TinyAsrSession) {
    if !session.is_null() {
        unsafe {
            drop(Box::from_raw(session));
        }
    }
}

// ------------------------------------------------------------------ File Transcription API

/// Create a full-context file transcription object with optional input audio filter (`0`=Off, `1`=Speech, `2`=Noisy).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tinyasr_sdk_file_new(
    models: *const TinyAsrModels,
    lang: *const c_char,
    beam: c_int,
    filter_preset: c_int,
) -> *mut TinyAsrFile {
    clear_error();
    if models.is_null() {
        set_error("Models handle is null");
        return ptr::null_mut();
    }
    let lang_str = unsafe { cstr_to_string(lang) };
    let m_box = unsafe { &*models };
    let models_arc = Arc::clone(&m_box.models);
    let models_static: &'static Models = unsafe { &*Arc::as_ptr(&models_arc) };

    let beam_w = if beam > 0 { beam as usize } else { 4 };
    let filter = AudioFilter::from_preset(SAMPLE_RATE as f32, FilterPreset::from_i32(filter_preset));
    match Transcription::new(models_static, &lang_str, beam_w) {
        Ok(file) => Box::into_raw(Box::new(TinyAsrFile {
            file,
            filter,
            _models: models_arc,
        })),
        Err(e) => {
            set_error(e);
            ptr::null_mut()
        }
    }
}

/// Push 16 kHz mono float32 PCM samples into a file transcription.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tinyasr_sdk_file_push(
    file: *mut TinyAsrFile,
    pcm: *const c_float,
    len: usize,
) {
    if file.is_null() || pcm.is_null() || len == 0 {
        return;
    }
    let f_box = unsafe { &mut *file };
    let mut buf = unsafe { slice::from_raw_parts(pcm, len) }.to_vec();
    f_box.filter.process_in_place(&mut buf);
    f_box.file.push(&buf);
}

/// Signal end of audio stream for file transcription.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tinyasr_sdk_file_finish(file: *mut TinyAsrFile) {
    if !file.is_null() {
        unsafe { (*file).file.finish() };
    }
}

/// Return next decoded JSON array of words, or NULL when more audio is needed / finished.
/// Caller must free non-NULL result with `tinyasr_sdk_string_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tinyasr_sdk_file_next(file: *mut TinyAsrFile) -> *mut c_char {
    if file.is_null() {
        return ptr::null_mut();
    }
    let f_box = unsafe { &mut *file };
    match f_box.file.next() {
        Some(words) => into_c_string(words_to_json(&words)),
        None => ptr::null_mut(),
    }
}

/// Free a file transcription object.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tinyasr_sdk_file_free(file: *mut TinyAsrFile) {
    if !file.is_null() {
        unsafe {
            drop(Box::from_raw(file));
        }
    }
}

// ------------------------------------------------------------------ Language ID (tinylid)

/// Load `tinylid.bin` and `silero_vad.onnx` for automatic language detection.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tinyasr_sdk_lid_load(
    lid_path: *const c_char,
    vad_path: *const c_char,
    threads: c_int,
) -> *mut TinyAsrLid {
    clear_error();
    let lid_p = unsafe { cstr_to_string(lid_path) };
    let vad_p = unsafe { cstr_to_string(vad_path) };

    let lid_bytes = match std::fs::read(&lid_p) {
        Ok(b) => b,
        Err(e) => {
            set_error(format!("Cannot read tinylid file: {e}"));
            return ptr::null_mut();
        }
    };
    let vad_bytes = match std::fs::read(&vad_p) {
        Ok(b) => b,
        Err(e) => {
            set_error(format!("Cannot read silero_vad file: {e}"));
            return ptr::null_mut();
        }
    };

    let mut model = match lid::Model::from_bytes(&lid_bytes) {
        Ok(m) => m,
        Err(e) => {
            set_error(format!("Failed to load tinylid: {e}"));
            return ptr::null_mut();
        }
    };
    if let Err(e) = model.set_vad(&vad_bytes) {
        set_error(format!("Failed to set VAD for tinylid: {e}"));
        return ptr::null_mut();
    }
    if threads > 1 {
        model.set_threads(threads as usize);
    }
    Box::into_raw(Box::new(TinyAsrLid { lid: model }))
}

/// Detect spoken language among comma-separated candidate codes.
/// Returns `"lang:prob"` or NULL if no speech detected. Free with `tinyasr_sdk_string_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tinyasr_sdk_lid_detect(
    lid: *const TinyAsrLid,
    pcm: *const c_float,
    len: usize,
    candidates: *const c_char,
) -> *mut c_char {
    if lid.is_null() || pcm.is_null() || len == 0 {
        return ptr::null_mut();
    }
    let cand_str = unsafe { cstr_to_string(candidates) };
    let cand_list: Vec<&str> = cand_str
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let samples = unsafe { slice::from_raw_parts(pcm, len) };
    let l_box = unsafe { &*lid };
    match l_box.lid.detect(samples, &cand_list) {
        Some((lang, prob)) => into_c_string(format!("{lang}:{prob:.4}")),
        None => ptr::null_mut(),
    }
}

/// Free language detector handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tinyasr_sdk_lid_free(lid: *mut TinyAsrLid) {
    if !lid.is_null() {
        unsafe {
            drop(Box::from_raw(lid));
        }
    }
}
