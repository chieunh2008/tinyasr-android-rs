use std::f32::consts::PI;
use tinyasr_sdk::filter::rms;
use tinyasr_sdk::{AudioFilter, FilterPreset, Models};

fn main() {
    println!("[Rust Demo] TinyASR SDK version: {}", tinyasr_sdk::tinyasr_sdk_version());

    // 1. Demo input audio filter (DC offset + 20 Hz rumble)
    let mut pcm: Vec<f32> = (0..8000)
        .map(|i| 0.30 + 0.20 * (2.0 * PI * 20.0 * i as f32 / 16000.0).sin())
        .collect();
    let before = rms(&pcm[4000..]);

    let mut filter = AudioFilter::from_preset(16000.0, FilterPreset::Speech);
    filter.process_in_place(&mut pcm);
    let after = rms(&pcm[4000..]);

    println!("[Rust Demo] Rumble+DC filter RMS: {before:.4} -> {after:.4}");

    // 2. Optional model loading
    let args: Vec<String> = std::env::args().collect();
    if args.len() >= 3 {
        let models = Models::load_file(&args[1], &args[2]).expect("Failed to load models");
        println!("[Rust Demo] Loaded model languages: {}", models.langs().join(","));
    } else {
        println!("[Rust Demo] Pass <model.tzf> <silero_vad.onnx> to also test model loading.");
    }
}
