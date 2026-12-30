//! JNI bridge exposing `tinyasr` (pure-Rust on-device speech-to-text) to Android.
//!
//! Package/class: `com.tinyasr.stt.NativeAsr`
//! Audio format: 16 kHz mono float32 PCM in `[-1.0, 1.0]`.

use std::fmt::Write;
use std::path::Path;
use std::sync::{Arc, Mutex};

use jni::JNIEnv;
use jni::objects::{JClass, JFloatArray, JString};
use jni::sys::{jfloat, jint, jlong, jstring};

use tinyasr::lid;
use tinyasr::{Event, Models, Options, Session, Transcription, Word};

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

fn get_string(env: &mut JNIEnv, s: &JString) -> Result<String, String> {
    if s.is_null() {
        return Ok(String::new());
    }
    env.get_string(s)
        .map(|js| js.into())
        .map_err(|e| format!("Invalid JNI string: {e}"))
}

fn make_jstring(env: &JNIEnv, s: &str) -> jstring {
    env.new_string(s)
        .map(|js| js.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

fn read_pcm(env: &JNIEnv, arr: &JFloatArray) -> Result<Vec<f32>, String> {
    if arr.is_null() {
        return Ok(Vec::new());
    }
    let len = env
        .get_array_length(arr)
        .map_err(|e| format!("Failed to get PCM array length: {e}"))?;
    if len <= 0 {
        return Ok(Vec::new());
    }
    let mut buf: Vec<jfloat> = vec![0.0; len as usize];
    env.get_float_array_region(arr, 0, &mut buf)
        .map_err(|e| format!("Failed to read PCM samples: {e}"))?;
    Ok(buf)
}

// ------------------------------------------------------------------ JSON formatting (zero extra deps)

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

fn events_to_json(events: &[Event]) -> String {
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

fn words_to_json(words: &[Word]) -> String {
    let mut out = String::with_capacity(128);
    push_words_json(&mut out, words);
    out
}

// ------------------------------------------------------------------ Handle wrappers

struct ModelsBox {
    models: Arc<Models>,
}

/// SAFETY invariant:
/// - `session` borrows the heap-allocated `Models` inside `_models: Arc<Models>`.
/// - `Models` is immutable behind `Arc` and never moved while `_models` is alive.
/// - Field declaration order ensures `session` is dropped strictly BEFORE `_models`.
struct SessionBox {
    session: Session<'static>,
    _models: Arc<Models>,
}

/// Same lifetime invariant as `SessionBox`.
struct FileBox {
    file: Transcription<'static>,
    _models: Arc<Models>,
}

struct LidBox {
    lid: lid::Model,
}

// ------------------------------------------------------------------ JNI exports

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_tinyasr_stt_NativeAsr_nativeVersion(
    _env: JNIEnv,
    _class: JClass,
) -> jint {
    tinyasr::version() as jint
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_tinyasr_stt_NativeAsr_nativeLastError(
    env: JNIEnv,
    _class: JClass,
) -> jstring {
    let msg = LAST_ERROR.lock().map(|e| e.clone()).unwrap_or_default();
    make_jstring(&env, &msg)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_tinyasr_stt_NativeAsr_nativeLoad(
    mut env: JNIEnv,
    _class: JClass,
    asr_path: JString,
    vad_path: JString,
    para_path: JString,
    threads: jint,
) -> jlong {
    clear_error();
    let asr = match get_string(&mut env, &asr_path) {
        Ok(s) => s,
        Err(e) => {
            set_error(e);
            return 0;
        }
    };
    let vad = match get_string(&mut env, &vad_path) {
        Ok(s) => s,
        Err(e) => {
            set_error(e);
            return 0;
        }
    };
    let para = match get_string(&mut env, &para_path) {
        Ok(s) => s,
        Err(e) => {
            set_error(e);
            return 0;
        }
    };

    let mut models = match Models::load_file(&asr, &vad) {
        Ok(m) => m,
        Err(e) => {
            set_error(format!("Failed to load ASR/VAD models: {e}"));
            return 0;
        }
    };

    if !para.is_empty() && Path::new(&para).exists() {
        if let Err(e) = models.set_para_file(Some(Path::new(&para))) {
            set_error(format!("Failed to load paragraph model: {e}"));
            return 0;
        }
    }

    let n_threads = if threads > 0 { threads as usize } else { 2 };
    models.set_threads(n_threads);

    let boxed = Box::new(ModelsBox {
        models: Arc::new(models),
    });
    Box::into_raw(boxed) as jlong
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_tinyasr_stt_NativeAsr_nativeFree(
    _env: JNIEnv,
    _class: JClass,
    handle: jlong,
) {
    if handle == 0 {
        return;
    }
    unsafe {
        drop(Box::from_raw(handle as *mut ModelsBox));
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_tinyasr_stt_NativeAsr_nativeGetLangs(
    env: JNIEnv,
    _class: JClass,
    handle: jlong,
) -> jstring {
    if handle == 0 {
        return make_jstring(&env, "");
    }
    let m = unsafe { &*(handle as *const ModelsBox) };
    let joined = m.models.langs().join(",");
    make_jstring(&env, &joined)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_tinyasr_stt_NativeAsr_nativeSessionNew(
    mut env: JNIEnv,
    _class: JClass,
    models_handle: jlong,
    lang: JString,
    beam: jint,
    low_cpu: jint,
) -> jlong {
    clear_error();
    if models_handle == 0 {
        set_error("Models handle is null");
        return 0;
    }
    let lang_str = match get_string(&mut env, &lang) {
        Ok(s) => s,
        Err(e) => {
            set_error(e);
            return 0;
        }
    };

    let m_box = unsafe { &*(models_handle as *const ModelsBox) };
    let models_arc = Arc::clone(&m_box.models);
    let models_static: &'static Models = unsafe {
        let ptr: *const Models = Arc::as_ptr(&models_arc);
        &*ptr
    };

    let mut opt = Options::default();
    if beam > 0 {
        opt.beam = beam as usize;
    }
    opt.low_cpu = low_cpu != 0;

    match Session::new(models_static, &lang_str, opt) {
        Ok(session) => Box::into_raw(Box::new(SessionBox {
            session,
            _models: models_arc,
        })) as jlong,
        Err(e) => {
            set_error(e);
            0
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_tinyasr_stt_NativeAsr_nativeSessionPush(
    env: JNIEnv,
    _class: JClass,
    session_handle: jlong,
    pcm: JFloatArray,
) -> jstring {
    if session_handle == 0 {
        return make_jstring(&env, "[]");
    }
    let samples = match read_pcm(&env, &pcm) {
        Ok(v) => v,
        Err(e) => {
            set_error(e);
            return make_jstring(&env, "[]");
        }
    };
    if samples.is_empty() {
        return make_jstring(&env, "[]");
    }
    let s_box = unsafe { &mut *(session_handle as *mut SessionBox) };
    let events = s_box.session.push(&samples);
    let json = events_to_json(&events);
    make_jstring(&env, &json)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_tinyasr_stt_NativeAsr_nativeSessionFinish(
    env: JNIEnv,
    _class: JClass,
    session_handle: jlong,
) -> jstring {
    if session_handle == 0 {
        return make_jstring(&env, "[]");
    }
    let s_box = unsafe { &mut *(session_handle as *mut SessionBox) };
    let events = s_box.session.finish();
    let json = events_to_json(&events);
    make_jstring(&env, &json)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_tinyasr_stt_NativeAsr_nativeSessionFree(
    _env: JNIEnv,
    _class: JClass,
    session_handle: jlong,
) {
    if session_handle == 0 {
        return;
    }
    unsafe {
        drop(Box::from_raw(session_handle as *mut SessionBox));
    }
}

// ------------------------------------------------------------------ File transcription

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_tinyasr_stt_NativeAsr_nativeFileNew(
    mut env: JNIEnv,
    _class: JClass,
    models_handle: jlong,
    lang: JString,
    beam: jint,
) -> jlong {
    clear_error();
    if models_handle == 0 {
        set_error("Models handle is null");
        return 0;
    }
    let lang_str = match get_string(&mut env, &lang) {
        Ok(s) => s,
        Err(e) => {
            set_error(e);
            return 0;
        }
    };

    let m_box = unsafe { &*(models_handle as *const ModelsBox) };
    let models_arc = Arc::clone(&m_box.models);
    let models_static: &'static Models = unsafe {
        let ptr: *const Models = Arc::as_ptr(&models_arc);
        &*ptr
    };

    let beam_w = if beam > 0 { beam as usize } else { 4 };
    match Transcription::new(models_static, &lang_str, beam_w) {
        Ok(file) => Box::into_raw(Box::new(FileBox {
            file,
            _models: models_arc,
        })) as jlong,
        Err(e) => {
            set_error(e);
            0
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_tinyasr_stt_NativeAsr_nativeFilePush(
    env: JNIEnv,
    _class: JClass,
    file_handle: jlong,
    pcm: JFloatArray,
) {
    if file_handle == 0 {
        return;
    }
    if let Ok(samples) = read_pcm(&env, &pcm) {
        if !samples.is_empty() {
            let f_box = unsafe { &mut *(file_handle as *mut FileBox) };
            f_box.file.push(&samples);
        }
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_tinyasr_stt_NativeAsr_nativeFileFinish(
    _env: JNIEnv,
    _class: JClass,
    file_handle: jlong,
) {
    if file_handle == 0 {
        return;
    }
    let f_box = unsafe { &mut *(file_handle as *mut FileBox) };
    f_box.file.finish();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_tinyasr_stt_NativeAsr_nativeFileNext(
    env: JNIEnv,
    _class: JClass,
    file_handle: jlong,
) -> jstring {
    if file_handle == 0 {
        return make_jstring(&env, "");
    }
    let f_box = unsafe { &mut *(file_handle as *mut FileBox) };
    match f_box.file.next() {
        Some(words) => make_jstring(&env, &words_to_json(&words)),
        None => make_jstring(&env, ""),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_tinyasr_stt_NativeAsr_nativeFileFree(
    _env: JNIEnv,
    _class: JClass,
    file_handle: jlong,
) {
    if file_handle == 0 {
        return;
    }
    unsafe {
        drop(Box::from_raw(file_handle as *mut FileBox));
    }
}

// ------------------------------------------------------------------ Language identification (tinylid)

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_tinyasr_stt_NativeAsr_nativeLidLoad(
    mut env: JNIEnv,
    _class: JClass,
    lid_path: JString,
    vad_path: JString,
    threads: jint,
) -> jlong {
    clear_error();
    let lid_p = match get_string(&mut env, &lid_path) {
        Ok(s) => s,
        Err(e) => {
            set_error(e);
            return 0;
        }
    };
    let vad_p = match get_string(&mut env, &vad_path) {
        Ok(s) => s,
        Err(e) => {
            set_error(e);
            return 0;
        }
    };

    let lid_bytes = match std::fs::read(&lid_p) {
        Ok(b) => b,
        Err(e) => {
            set_error(format!("Cannot read tinylid file: {e}"));
            return 0;
        }
    };
    let vad_bytes = match std::fs::read(&vad_p) {
        Ok(b) => b,
        Err(e) => {
            set_error(format!("Cannot read silero_vad file: {e}"));
            return 0;
        }
    };

    let mut model = match lid::Model::from_bytes(&lid_bytes) {
        Ok(m) => m,
        Err(e) => {
            set_error(format!("Failed to load tinylid: {e}"));
            return 0;
        }
    };
    if let Err(e) = model.set_vad(&vad_bytes) {
        set_error(format!("Failed to set VAD for tinylid: {e}"));
        return 0;
    }
    if threads > 1 {
        model.set_threads(threads as usize);
    }
    Box::into_raw(Box::new(LidBox { lid: model })) as jlong
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_tinyasr_stt_NativeAsr_nativeLidDetect(
    mut env: JNIEnv,
    _class: JClass,
    lid_handle: jlong,
    pcm: JFloatArray,
    candidates: JString,
) -> jstring {
    if lid_handle == 0 {
        return make_jstring(&env, "");
    }
    let cand_str = get_string(&mut env, &candidates).unwrap_or_default();
    let cand_list: Vec<&str> = cand_str
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let samples = match read_pcm(&env, &pcm) {
        Ok(v) => v,
        Err(_) => return make_jstring(&env, ""),
    };
    if samples.is_empty() {
        return make_jstring(&env, "");
    }

    let l_box = unsafe { &*(lid_handle as *const LidBox) };
    match l_box.lid.detect(&samples, &cand_list) {
        Some((lang, prob)) => make_jstring(&env, &format!("{lang}:{prob:.4}")),
        None => make_jstring(&env, ""),
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_tinyasr_stt_NativeAsr_nativeLidFree(
    _env: JNIEnv,
    _class: JClass,
    lid_handle: jlong,
) {
    if lid_handle == 0 {
        return;
    }
    unsafe {
        drop(Box::from_raw(lid_handle as *mut LidBox));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_escaping_and_events() {
        let ev = vec![
            Event::Commit(vec![Word {
                text: "Xin \"chào\",\n".into(),
                start: 0.5,
                end: 1.25,
                join: false,
            }]),
            Event::Partial {
                open: vec![],
                tail: vec![Word {
                    text: "bạn".into(),
                    start: 1.3,
                    end: 1.7,
                    join: false,
                }],
            },
            Event::Eou { at: 2.0, p: 0.91 },
        ];
        let j = events_to_json(&ev);
        assert!(j.contains(r#""type":"commit""#));
        assert!(j.contains(r#"Xin \"chào\",\n"#));
        assert!(j.contains(r#""type":"partial""#));
        assert!(j.contains(r#""type":"eou""#));
    }
}
