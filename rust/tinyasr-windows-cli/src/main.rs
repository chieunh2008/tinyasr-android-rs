//! TinyASR Speech-to-Text CLI for Windows / Linux (zero extra dependencies).
//!
//! Features:
//! - Reads `.wav` audio (16-bit PCM or 32-bit IEEE float, mono or stereo, any sample rate)
//! - Resamples to 16 kHz mono float32
//! - Applies real-time input audio filter (`--filter off|speech|noisy`)
//! - Optionally writes filtered audio to `--save-filtered <out.wav>`
//! - Runs full-context transcription using `tinyasr-sdk`

use std::env;
use std::fs;
use std::path::Path;
use std::process;

use tinyasr_sdk::filter::rms;
use tinyasr_sdk::{AudioFilter, FilterPreset, Models, SAMPLE_RATE, Transcription};

fn print_usage() {
    eprintln!(
        r#"TinyASR STT CLI (Rust) — Windows & Linux
Usage:
  tinyasr-stt --wav <input.wav> --asr <model.tzf> --vad <silero_vad.onnx> --lang <code> [options]
  tinyasr-stt --wav <input.wav> --filter-only --save-filtered <out.wav> [--filter speech|noisy|off]

Options:
  --wav <path>            Input WAV file (PCM16 or Float32)
  --asr <path>            Model file (.tzf, uncompressed)
  --vad <path>            Silero VAD file (silero_vad.onnx)
  --para <path>           Optional paragraph model (tinypar.tpar)
  --lang <code>           Language code (e.g. vi, en, ja, zh-Hans)
  --threads <n>           CPU threads (default: 4)
  --beam <n>              Beam width (default: 4, 1 = greedy/fastest)
  --filter <preset>       Input audio filter: off | speech | noisy (default: speech)
  --save-filtered <path>  Write filtered 16 kHz mono PCM16 WAV for inspection
  --filter-only           Only run audio filter (no model required)
  --help                  Show this help"#
    );
}

fn read_wav(path: &Path) -> Result<(Vec<f32>, u32), String> {
    let data = fs::read(path).map_err(|e| format!("Cannot read WAV '{}': {e}", path.display()))?;
    if data.len() < 44 || &data[0..4] != b"RIFF" || &data[8..12] != b"WAVE" {
        return Err("Not a valid RIFF/WAVE file".into());
    }

    let mut pos = 12;
    let mut audio_format = 0u16;
    let mut channels = 0u16;
    let mut sample_rate = 0u32;
    let mut bits_per_sample = 0u16;
    let mut pcm_data: Option<&[u8]> = None;

    while pos + 8 <= data.len() {
        let id = &data[pos..pos + 4];
        let size = u32::from_le_bytes([data[pos + 4], data[pos + 5], data[pos + 6], data[pos + 7]]) as usize;
        pos += 8;
        if pos + size > data.len() {
            break;
        }
        let chunk = &data[pos..pos + size];
        if id == b"fmt " && chunk.len() >= 16 {
            audio_format = u16::from_le_bytes([chunk[0], chunk[1]]);
            channels = u16::from_le_bytes([chunk[2], chunk[3]]);
            sample_rate = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
            bits_per_sample = u16::from_le_bytes([chunk[14], chunk[15]]);
        } else if id == b"data" {
            pcm_data = Some(chunk);
        }
        pos += size + (size & 1);
    }

    let raw = pcm_data.ok_or("WAV file missing 'data' chunk")?;
    if channels == 0 || sample_rate == 0 {
        return Err("Invalid WAV format metadata".into());
    }

    let ch = channels as usize;
    let samples = match (audio_format, bits_per_sample) {
        (1, 16) => {
            let frame_bytes = 2 * ch;
            let n_frames = raw.len() / frame_bytes;
            let mut out = Vec::with_capacity(n_frames);
            for f in 0..n_frames {
                let mut sum = 0.0f32;
                for c in 0..ch {
                    let off = f * frame_bytes + c * 2;
                    let s = i16::from_le_bytes([raw[off], raw[off + 1]]);
                    sum += s as f32 / 32768.0;
                }
                out.push(sum / ch as f32);
            }
            out
        }
        (3, 32) => {
            let frame_bytes = 4 * ch;
            let n_frames = raw.len() / frame_bytes;
            let mut out = Vec::with_capacity(n_frames);
            for f in 0..n_frames {
                let mut sum = 0.0f32;
                for c in 0..ch {
                    let off = f * frame_bytes + c * 4;
                    let s = f32::from_le_bytes([raw[off], raw[off + 1], raw[off + 2], raw[off + 3]]);
                    sum += s;
                }
                out.push(sum / ch as f32);
            }
            out
        }
        _ => {
            return Err(format!(
                "Unsupported WAV format: format={audio_format}, bits={bits_per_sample} (supported: PCM16, Float32)"
            ));
        }
    };

    Ok((samples, sample_rate))
}

fn resample_linear(input: &[f32], from_sr: u32, to_sr: u32) -> Vec<f32> {
    if from_sr == to_sr || input.is_empty() {
        return input.to_vec();
    }
    let ratio = from_sr as f64 / to_sr as f64;
    let out_len = ((input.len() as f64) / ratio).round().max(1.0) as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let src = i as f64 * ratio;
        let idx = src.floor() as usize;
        let frac = (src - idx as f64) as f32;
        let a = input[idx.min(input.len() - 1)];
        let b = input[(idx + 1).min(input.len() - 1)];
        out.push(a + (b - a) * frac);
    }
    out
}

fn write_wav_pcm16(path: &Path, samples: &[f32], sample_rate: u32) -> Result<(), String> {
    let data_bytes = (samples.len() * 2) as u32;
    let riff_size = 36 + data_bytes;
    let mut out = Vec::with_capacity((44 + data_bytes) as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // Mono
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        let q = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        out.extend_from_slice(&q.to_le_bytes());
    }
    fs::write(path, out).map_err(|e| format!("Cannot write WAV '{}': {e}", path.display()))
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() <= 1 || args.iter().any(|a| a == "--help" || a == "-h") {
        print_usage();
        return;
    }

    let mut wav_path: Option<String> = None;
    let mut asr_path: Option<String> = None;
    let mut vad_path: Option<String> = None;
    let mut para_path: Option<String> = None;
    let mut lang = String::from("vi");
    let mut threads = 4usize;
    let mut beam = 4usize;
    let mut filter_preset = FilterPreset::Speech;
    let mut save_filtered: Option<String> = None;
    let mut filter_only = false;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--wav" => { i += 1; wav_path = args.get(i).cloned(); }
            "--asr" => { i += 1; asr_path = args.get(i).cloned(); }
            "--vad" => { i += 1; vad_path = args.get(i).cloned(); }
            "--para" => { i += 1; para_path = args.get(i).cloned(); }
            "--lang" => { i += 1; if let Some(v) = args.get(i) { lang = v.clone(); } }
            "--threads" => { i += 1; if let Some(v) = args.get(i) { threads = v.parse().unwrap_or(4); } }
            "--beam" => { i += 1; if let Some(v) = args.get(i) { beam = v.parse().unwrap_or(4); } }
            "--filter" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    filter_preset = FilterPreset::from_name(v).unwrap_or_else(|| {
                        eprintln!("Unknown filter preset: {v} (use off | speech | noisy)");
                        process::exit(1);
                    });
                }
            }
            "--save-filtered" => { i += 1; save_filtered = args.get(i).cloned(); }
            "--filter-only" => { filter_only = true; }
            other => {
                eprintln!("Unknown argument: {other}");
                print_usage();
                process::exit(1);
            }
        }
        i += 1;
    }

    let wav = wav_path.unwrap_or_else(|| {
        eprintln!("Missing --wav <input.wav>");
        process::exit(1);
    });

    let (raw_samples, sr) = read_wav(Path::new(&wav)).unwrap_or_else(|e| {
        eprintln!("Error: {e}");
        process::exit(1);
    });
    let mut pcm = resample_linear(&raw_samples, sr, SAMPLE_RATE);

    let rms_before = rms(&pcm);
    let mut filter = AudioFilter::from_preset(SAMPLE_RATE as f32, filter_preset);
    filter.process_in_place(&mut pcm);
    let rms_after = rms(&pcm);

    eprintln!(
        "[tinyasr-stt] audio: {:.2}s ({} Hz -> {} Hz) | filter: {:?} | RMS: {:.4} -> {:.4}",
        pcm.len() as f32 / SAMPLE_RATE as f32,
        sr,
        SAMPLE_RATE,
        filter_preset,
        rms_before,
        rms_after
    );

    if let Some(out_wav) = save_filtered {
        write_wav_pcm16(Path::new(&out_wav), &pcm, SAMPLE_RATE).unwrap_or_else(|e| {
            eprintln!("Error: {e}");
            process::exit(1);
        });
        eprintln!("[tinyasr-stt] saved filtered audio to {out_wav}");
    }

    if filter_only {
        return;
    }

    let asr = asr_path.unwrap_or_else(|| {
        eprintln!("Missing --asr <model.tzf>");
        process::exit(1);
    });
    let vad = vad_path.unwrap_or_else(|| {
        eprintln!("Missing --vad <silero_vad.onnx>");
        process::exit(1);
    });

    let mut models = Models::load_file(&asr, &vad).unwrap_or_else(|e| {
        eprintln!("Failed to load models: {e}");
        process::exit(1);
    });
    if let Some(p) = para_path {
        models.set_para_file(Some(Path::new(&p))).unwrap_or_else(|e| {
            eprintln!("Failed to load paragraph model: {e}");
            process::exit(1);
        });
    }
    models.set_threads(threads);

    let mut tx = Transcription::new(&models, &lang, beam).unwrap_or_else(|e| {
        eprintln!("Failed to start transcription: {e}");
        process::exit(1);
    });

    let step = (5 * SAMPLE_RATE) as usize;
    let mut text = String::new();
    for chunk in pcm.chunks(step) {
        tx.push(chunk);
        for words in &mut tx {
            for w in words {
                if !w.join && !text.is_empty() && !text.ends_with('\n') {
                    text.push(' ');
                }
                text.push_str(&w.text);
            }
        }
    }
    tx.finish();
    for words in &mut tx {
        for w in words {
            if !w.join && !text.is_empty() && !text.ends_with('\n') {
                text.push(' ');
            }
            text.push_str(&w.text);
        }
    }

    println!("{text}");
}
