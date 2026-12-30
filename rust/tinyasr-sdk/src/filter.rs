//! Pure-Rust real-time streaming input audio filter for speech recognition.
//!
//! Pipeline order:
//! 1. DC offset removal (1st-order high-pass tracker)
//! 2. High-pass filter (2nd-order Butterworth biquad) — removes low rumble / AC hum
//! 3. Low-pass filter (2nd-order Butterworth biquad) — removes ultrasonic hiss
//! 4. Noise gate (smooth RMS envelope follower) — suppresses background noise during pauses
//! 5. Optional RMS Automatic Gain Control (AGC) + soft limiter (`tanh`)

use std::f32::consts::PI;

/// Pre-tuned filter presets matching C enum values in `tinyasr_sdk.h`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum FilterPreset {
    /// Bypass all filtering (pass-through).
    Off = 0,
    /// Balanced preset for typical microphone speech (DC + HPF 80 Hz + LPF 7500 Hz + gate -48 dB + AGC).
    Speech = 1,
    /// Aggressive preset for noisy rooms / fans / street noise (DC + HPF 120 Hz + LPF 7000 Hz + gate -38 dB + AGC).
    Noisy = 2,
}

impl FilterPreset {
    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::Speech,
            2 => Self::Noisy,
            _ => Self::Off,
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "off" | "none" | "0" => Some(Self::Off),
            "speech" | "default" | "1" => Some(Self::Speech),
            "noisy" | "strong" | "2" => Some(Self::Noisy),
            _ => None,
        }
    }
}

/// Custom configuration for [`AudioFilter`].
#[derive(Clone, Copy, Debug)]
pub struct FilterConfig {
    pub enabled: bool,
    pub sample_rate: f32,
    pub dc_removal: bool,
    /// High-pass cutoff frequency in Hz (`0.0` disables HPF).
    pub hpf_hz: f32,
    /// Low-pass cutoff frequency in Hz (`0.0` disables LPF).
    pub lpf_hz: f32,
    /// Noise gate threshold in dBFS (e.g. `-48.0`; `<= -100.0` disables gate).
    pub gate_db: f32,
    /// Enable Automatic Gain Control (AGC).
    pub agc_enabled: bool,
    /// Desired RMS level when speech is present (e.g. `0.12`).
    pub target_rms: f32,
    /// Maximum gain multiplier for AGC (e.g. `6.0`).
    pub max_gain: f32,
}

impl FilterConfig {
    pub fn from_preset(sample_rate: f32, preset: FilterPreset) -> Self {
        match preset {
            FilterPreset::Off => Self {
                enabled: false,
                sample_rate,
                dc_removal: false,
                hpf_hz: 0.0,
                lpf_hz: 0.0,
                gate_db: -120.0,
                agc_enabled: false,
                target_rms: 0.12,
                max_gain: 1.0,
            },
            FilterPreset::Speech => Self {
                enabled: true,
                sample_rate,
                dc_removal: true,
                hpf_hz: 80.0,
                lpf_hz: 7500.0,
                gate_db: -48.0,
                agc_enabled: true,
                target_rms: 0.12,
                max_gain: 6.0,
            },
            FilterPreset::Noisy => Self {
                enabled: true,
                sample_rate,
                dc_removal: true,
                hpf_hz: 120.0,
                lpf_hz: 7000.0,
                gate_db: -38.0,
                agc_enabled: true,
                target_rms: 0.14,
                max_gain: 8.0,
            },
        }
    }
}

/// Direct Form II Transposed biquad filter.
#[derive(Clone, Copy, Debug)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    fn bypass() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn highpass(sample_rate: f32, cutoff_hz: f32) -> Self {
        if cutoff_hz <= 0.0 || sample_rate <= 0.0 || cutoff_hz >= sample_rate * 0.49 {
            return Self::bypass();
        }
        let w0 = 2.0 * PI * cutoff_hz / sample_rate;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let q = std::f32::consts::FRAC_1_SQRT_2; // Butterworth
        let alpha = sin_w0 / (2.0 * q);
        let a0 = 1.0 + alpha;
        Self {
            b0: ((1.0 + cos_w0) * 0.5) / a0,
            b1: -(1.0 + cos_w0) / a0,
            b2: ((1.0 + cos_w0) * 0.5) / a0,
            a1: (-2.0 * cos_w0) / a0,
            a2: (1.0 - alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn lowpass(sample_rate: f32, cutoff_hz: f32) -> Self {
        if cutoff_hz <= 0.0 || sample_rate <= 0.0 || cutoff_hz >= sample_rate * 0.49 {
            return Self::bypass();
        }
        let w0 = 2.0 * PI * cutoff_hz / sample_rate;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let q = std::f32::consts::FRAC_1_SQRT_2; // Butterworth
        let alpha = sin_w0 / (2.0 * q);
        let a0 = 1.0 + alpha;
        Self {
            b0: ((1.0 - cos_w0) * 0.5) / a0,
            b1: (1.0 - cos_w0) / a0,
            b2: ((1.0 - cos_w0) * 0.5) / a0,
            a1: (-2.0 * cos_w0) / a0,
            a2: (1.0 - alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }

    fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }
}

/// Stateful streaming input audio filter.
#[derive(Clone, Debug)]
pub struct AudioFilter {
    cfg: FilterConfig,
    // DC blocker state
    dc_r: f32,
    dc_x1: f32,
    dc_y1: f32,
    // Biquad stages
    hpf: Biquad,
    lpf: Biquad,
    // Noise gate envelope state
    gate_thresh: f32,
    gate_gain: f32,
    env: f32,
    attack_coeff: f32,
    release_coeff: f32,
    // AGC state
    agc_rms: f32,
    agc_gain: f32,
}

impl AudioFilter {
    pub fn from_preset(sample_rate: f32, preset: FilterPreset) -> Self {
        Self::new(FilterConfig::from_preset(sample_rate, preset))
    }

    pub fn new(cfg: FilterConfig) -> Self {
        let sr = cfg.sample_rate.max(1000.0);
        let gate_thresh = if cfg.gate_db <= -100.0 {
            0.0
        } else {
            10.0_f32.powf(cfg.gate_db / 20.0)
        };

        // ~5 ms attack, ~80 ms release for smooth speech gating without chopping syllables
        let attack_coeff = (-1.0 / (0.005 * sr)).exp();
        let release_coeff = (-1.0 / (0.080 * sr)).exp();

        Self {
            cfg,
            dc_r: 0.995,
            dc_x1: 0.0,
            dc_y1: 0.0,
            hpf: Biquad::highpass(sr, cfg.hpf_hz),
            lpf: Biquad::lowpass(sr, cfg.lpf_hz),
            gate_thresh,
            gate_gain: 1.0,
            env: 0.0,
            attack_coeff,
            release_coeff,
            agc_rms: cfg.target_rms.max(0.01),
            agc_gain: 1.0,
        }
    }

    pub fn config(&self) -> FilterConfig {
        self.cfg
    }

    pub fn reset(&mut self) {
        self.dc_x1 = 0.0;
        self.dc_y1 = 0.0;
        self.hpf.reset();
        self.lpf.reset();
        self.gate_gain = 1.0;
        self.env = 0.0;
        self.agc_rms = self.cfg.target_rms.max(0.01);
        self.agc_gain = 1.0;
    }

    /// Filter PCM samples in-place (`f32` in `[-1.0, 1.0]`).
    pub fn process_in_place(&mut self, samples: &mut [f32]) {
        if !self.cfg.enabled || samples.is_empty() {
            return;
        }

        let dc_enabled = self.cfg.dc_removal;
        let gate_enabled = self.gate_thresh > 0.0;
        let agc_enabled = self.cfg.agc_enabled && self.cfg.max_gain > 1.0;
        let target_rms = self.cfg.target_rms.max(0.01);
        let max_gain = self.cfg.max_gain.max(1.0);
        let agc_floor = (self.gate_thresh * 1.5).max(0.008);

        for s in samples.iter_mut() {
            let mut x = *s;
            if !x.is_finite() {
                x = 0.0;
            }

            // 1. DC offset blocker
            if dc_enabled {
                let y = x - self.dc_x1 + self.dc_r * self.dc_y1;
                self.dc_x1 = x;
                self.dc_y1 = y;
                x = y;
            }

            // 2. High-pass filter (removes rumble / 50-60 Hz hum)
            x = self.hpf.process(x);

            // 3. Low-pass filter (removes ultrasonic hiss / aliasing)
            x = self.lpf.process(x);

            // 4. Smooth noise gate
            let abs_x = x.abs();
            let env_coeff = if abs_x > self.env {
                self.attack_coeff
            } else {
                self.release_coeff
            };
            self.env = env_coeff * self.env + (1.0 - env_coeff) * abs_x;

            if gate_enabled {
                let target_gate = if self.env >= self.gate_thresh {
                    1.0
                } else {
                    // Gentle soft-knee attenuation instead of harsh digital zeroing
                    (self.env / self.gate_thresh).powi(2).clamp(0.0, 1.0)
                };
                let g_coeff = if target_gate > self.gate_gain {
                    self.attack_coeff
                } else {
                    self.release_coeff
                };
                self.gate_gain = g_coeff * self.gate_gain + (1.0 - g_coeff) * target_gate;
                x *= self.gate_gain;
            }

            // 5. RMS AGC + soft limiter
            if agc_enabled {
                let sq = x * x;
                if self.env > agc_floor {
                    let alpha = 0.9995_f32;
                    self.agc_rms = (alpha * self.agc_rms * self.agc_rms + (1.0 - alpha) * sq).sqrt();
                    let desired = (target_rms / self.agc_rms.max(1e-4)).clamp(0.5, max_gain);
                    self.agc_gain = 0.999 * self.agc_gain + 0.001 * desired;
                } else {
                    // Drift gain slowly back toward 1.0 during silence so background noise isn't amplified
                    self.agc_gain = 0.9998 * self.agc_gain + 0.0002 * 1.0;
                }
                x *= self.agc_gain;
                // Soft limiter to prevent harsh clipping
                if x.abs() > 0.95 {
                    x = x.tanh();
                }
            }

            *s = x.clamp(-1.0, 1.0);
        }
    }
}

/// Compute RMS amplitude of a slice.
pub fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f32 = samples.iter().map(|s| s * s).sum();
    (sum / samples.len() as f32).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(sr: f32, freq: f32, amp: f32, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| amp * (2.0 * PI * freq * i as f32 / sr).sin())
            .collect()
    }

    #[test]
    fn preset_off_is_passthrough() {
        let mut f = AudioFilter::from_preset(16000.0, FilterPreset::Off);
        let orig = sine(16000.0, 440.0, 0.25, 1600);
        let mut buf = orig.clone();
        f.process_in_place(&mut buf);
        assert_eq!(orig, buf);
    }

    #[test]
    fn removes_dc_and_low_rumble() {
        let mut cfg = FilterConfig::from_preset(16000.0, FilterPreset::Speech);
        cfg.agc_enabled = false;
        cfg.gate_db = -120.0;
        let mut f = AudioFilter::new(cfg);

        // 20 Hz rumble + DC offset 0.3
        let mut rumble: Vec<f32> = sine(16000.0, 20.0, 0.2, 8000)
            .into_iter()
            .map(|x| x + 0.3)
            .collect();
        let in_rms = rms(&rumble[4000..]);
        f.process_in_place(&mut rumble);
        let out_rms = rms(&rumble[4000..]);
        assert!(out_rms < in_rms * 0.15, "rumble should be heavily attenuated: {in_rms} -> {out_rms}");
    }

    #[test]
    fn preserves_speech_band_and_attenuates_high_hiss() {
        let mut cfg = FilterConfig::from_preset(16000.0, FilterPreset::Speech);
        cfg.agc_enabled = false;
        cfg.gate_db = -120.0;
        let mut f = AudioFilter::new(cfg);

        let mut speech = sine(16000.0, 1000.0, 0.2, 8000);
        let in_speech = rms(&speech[4000..]);
        f.process_in_place(&mut speech);
        let out_speech = rms(&speech[4000..]);
        assert!(out_speech > in_speech * 0.85, "1 kHz speech must pass through cleanly");

        f.reset();
        let mut hiss = sine(16000.0, 7850.0, 0.2, 8000);
        let in_hiss = rms(&hiss[4000..]);
        f.process_in_place(&mut hiss);
        let out_hiss = rms(&hiss[4000..]);
        assert!(out_hiss < in_hiss * 0.5, "7.85 kHz tone should be attenuated: {in_hiss} -> {out_hiss}");
    }

    #[test]
    fn noise_gate_suppresses_quiet_background() {
        let mut f = AudioFilter::from_preset(16000.0, FilterPreset::Noisy);
        let mut quiet = sine(16000.0, 500.0, 0.002, 8000); // ~ -54 dBFS
        let in_rms = rms(&quiet[4000..]);
        f.process_in_place(&mut quiet);
        let out_rms = rms(&quiet[4000..]);
        assert!(out_rms < in_rms * 0.2, "quiet noise should be gated down: {in_rms} -> {out_rms}");
    }

    #[test]
    fn agc_boosts_quiet_speech_without_clipping() {
        let mut f = AudioFilter::from_preset(16000.0, FilterPreset::Speech);
        let mut quiet_speech = sine(16000.0, 440.0, 0.03, 16000);
        let in_rms = rms(&quiet_speech[8000..]);
        f.process_in_place(&mut quiet_speech);
        let out_rms = rms(&quiet_speech[8000..]);
        assert!(out_rms > in_rms * 2.0, "AGC should boost quiet speech: {in_rms} -> {out_rms}");
        assert!(quiet_speech.iter().all(|s| s.abs() <= 1.0 && s.is_finite()));
    }
}
