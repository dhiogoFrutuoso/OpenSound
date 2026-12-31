use std::f32::consts::{FRAC_1_SQRT_2, FRAC_PI_2, TAU};

use crate::audio::dsp::{db_to_linear, ramp_frames, GainRamp, TARGET_CHANNELS, TARGET_SAMPLE_RATE};
use crate::models::{CrossfaderCurve, DjFxType, WaveformPeak};

pub const WAVEFORM_BUCKET_COUNT: usize = 1_200;

#[inline]
fn flush_denormal(x: f32) -> f32 {
    if x.abs() < 1e-20 || !x.is_finite() {
        0.0
    } else {
        x
    }
}

// =============================================================================
// 1. 4-Point Cubic Hermite Stereo Interpolator (Turntable Scratch & Pitch)
// =============================================================================

/// Reads a stereo sample at fractional frame position `pos` using 4-point Cubic Hermite
/// (Catmull-Rom) interpolation. Eliminates metallic aliasing during vinyl scratch,
/// backspin, brake, and variable-rate reverse playback.
#[inline]
pub fn sample_hermite_stereo(samples: &[f32], total_frames: usize, pos: f64) -> (f32, f32) {
    if total_frames == 0 || samples.len() < TARGET_CHANNELS {
        return (0.0, 0.0);
    }
    let max_idx = (total_frames - 1) as isize;
    let floor_pos = pos.floor();
    let i1 = (floor_pos as isize).clamp(0, max_idx);
    let i0 = (i1 - 1).clamp(0, max_idx);
    let i2 = (i1 + 1).clamp(0, max_idx);
    let i3 = (i1 + 2).clamp(0, max_idx);
    let t = (pos - floor_pos).clamp(0.0, 1.0);

    let b0 = (i0 as usize) * TARGET_CHANNELS;
    let b1 = (i1 as usize) * TARGET_CHANNELS;
    let b2 = (i2 as usize) * TARGET_CHANNELS;
    let b3 = (i3 as usize) * TARGET_CHANNELS;

    let l = hermite_4pt(
        f64::from(samples[b0]),
        f64::from(samples[b1]),
        f64::from(samples[b2]),
        f64::from(samples[b3]),
        t,
    );
    let r = hermite_4pt(
        f64::from(samples[b0 + 1]),
        f64::from(samples[b1 + 1]),
        f64::from(samples[b2 + 1]),
        f64::from(samples[b3 + 1]),
        t,
    );
    (l as f32, r as f32)
}

#[inline]
fn hermite_4pt(y0: f64, y1: f64, y2: f64, y3: f64, t: f64) -> f64 {
    let c0 = y1;
    let c1 = 0.5 * (y2 - y0);
    let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
    let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
    ((c3 * t + c2) * t + c1) * t + c0
}

// =============================================================================
// 2. Crossfader Curve Laws (Smooth Equal-Power & Scratch Cut 5%)
// =============================================================================

/// Maps crossfader position `pos` (`-1.0` = Full Deck A, `0.0` = Center, `+1.0` = Full Deck B)
/// to `(gain_a, gain_b)` according to the selected curve.
#[inline]
pub fn crossfader_gains(pos: f32, curve: CrossfaderCurve) -> (f32, f32) {
    let t = ((pos.clamp(-1.0, 1.0)) + 1.0) * 0.5; // 0.0 ..= 1.0
    match curve {
        CrossfaderCurve::Smooth => {
            let gain_a = (t * FRAC_PI_2).cos();
            let gain_b = (t * FRAC_PI_2).sin();
            (gain_a, gain_b)
        }
        CrossfaderCurve::ScratchCut => {
            // Sharp turntablist cut inside the first/last 5% of travel
            const CUT: f32 = 0.05;
            let gain_b = if t <= CUT { t / CUT } else { 1.0 };
            let gain_a = if t >= (1.0 - CUT) {
                (1.0 - t) / CUT
            } else {
                1.0
            };
            (gain_a.clamp(0.0, 1.0), gain_b.clamp(0.0, 1.0))
        }
    }
}

// =============================================================================
// 3. Offline BPM Auto-Detection & Frequency-Colored Waveform Peak Builder
// =============================================================================

/// Computes `WAVEFORM_BUCKET_COUNT` frequency-tinted studio waveform peaks and estimates
/// track BPM via onset-energy flux + lag autocorrelation (65..185 BPM).
/// Runs strictly off the audio thread during track load.
pub fn analyze_track_peaks_and_bpm(samples: &[f32], sample_rate: u32) -> (Vec<WaveformPeak>, f32) {
    let total_frames = samples.len() / TARGET_CHANNELS;
    if total_frames == 0 {
        return (Vec::new(), 120.0);
    }

    // 1. Waveform peak extraction with fast 1-pole low/high energy tinting
    let bucket_count = WAVEFORM_BUCKET_COUNT.min(total_frames.max(1));
    let mut peaks = Vec::with_capacity(bucket_count);
    let sr = sample_rate.max(8_000) as f32;
    let lp_alpha = (TAU * 260.0 / sr).min(0.5);
    let hp_alpha = (TAU * 2_400.0 / sr).min(0.8);
    let mut lp_state = 0.0_f32;
    let mut hp_prev_in = 0.0_f32;
    let mut hp_state = 0.0_f32;

    for b in 0..bucket_count {
        let start = (b * total_frames) / bucket_count;
        let end = (((b + 1) * total_frames) / bucket_count).max(start + 1).min(total_frames);
        let mut max_amp = 0.0_f32;
        let mut low_sum = 0.0_f32;
        let mut high_sum = 0.0_f32;
        let mut tot_sum = 0.0_f32;

        // Stride lightly for very long tracks to keep load time under ~15 ms
        let step = ((end - start) / 256).max(1);
        let mut f = start;
        while f < end {
            let base = f * TARGET_CHANNELS;
            let mono = (samples[base] + samples[base + 1]) * 0.5;
            let abs_m = mono.abs();
            if abs_m > max_amp {
                max_amp = abs_m;
            }
            lp_state += lp_alpha * (mono - lp_state);
            hp_state = (1.0 - hp_alpha) * (hp_state + mono - hp_prev_in);
            hp_prev_in = mono;

            low_sum += lp_state.abs();
            high_sum += hp_state.abs();
            tot_sum += abs_m + 1e-6;
            f += step;
        }

        peaks.push(WaveformPeak {
            peak: max_amp.clamp(0.0, 1.0),
            low: (low_sum / tot_sum).clamp(0.0, 1.0),
            high: (high_sum / tot_sum).clamp(0.0, 1.0),
        });
    }

    // 2. BPM detection via 10 ms hop onset flux + autocorrelation in [65..185] BPM
    let bpm = estimate_bpm_autocorr(samples, sample_rate);
    (peaks, bpm)
}

/// Normalizes a raw detected BPM into the standard musical beat octave range (`75.0..=155.0 BPM`).
/// - Values above `160.0` are repeatedly halved (`bpm / 2.0`) until `<= 155.0` (e.g. `210.0 -> 105.0`).
/// - Values below `72.0` are repeatedly doubled (`bpm * 2.0`) until `>= 75.0` (e.g. `58.6 -> 117.2`).
/// - Result is rounded to `0.1 BPM` precision.
pub fn normalize_bpm_octave(raw_bpm: f32) -> f32 {
    if !raw_bpm.is_finite() || raw_bpm <= 0.0 {
        return 120.0;
    }
    let mut bpm = raw_bpm;
    if bpm > 160.0 {
        let mut guard = 0;
        while bpm > 155.0 && guard < 8 {
            bpm *= 0.5;
            guard += 1;
        }
    } else if bpm < 72.0 {
        let mut guard = 0;
        while bpm < 75.0 && guard < 8 {
            bpm *= 2.0;
            guard += 1;
        }
    }
    (bpm.clamp(35.0, 300.0) * 10.0).round() / 10.0
}

/// Computes the pitch adjustment (`-50.0..=+50.0%`) required to sync `my_base_bpm`
/// to `master_effective_bpm`, automatically selecting the closest musical octave multiple
/// (`0.25x`, `0.5x`, `1.0x`, `2.0x`, `4.0x`) so half-time/double-time tracks stay near unity
/// instead of stretching toward `-50%` or `+50%`.
pub fn compute_smart_sync_pitch_percent(my_base_bpm: f32, master_effective_bpm: f32) -> f32 {
    if !my_base_bpm.is_finite()
        || !master_effective_bpm.is_finite()
        || my_base_bpm <= 1.0
        || master_effective_bpm <= 1.0
    {
        return 0.0;
    }

    let mut best_ratio = master_effective_bpm / my_base_bpm;
    let mut best_dist = best_ratio.ln().abs();

    for mult in [0.25_f32, 0.5, 1.0, 2.0, 4.0] {
        let ratio = (master_effective_bpm * mult) / my_base_bpm;
        if ratio > 0.0 {
            let dist = ratio.ln().abs();
            if dist < best_dist {
                best_dist = dist;
                best_ratio = ratio;
            }
        }
    }

    let clamped_ratio = best_ratio.clamp(0.5, 1.5);
    ((clamped_ratio - 1.0) * 100.0).clamp(-50.0, 50.0)
}

pub fn estimate_bpm_autocorr(samples: &[f32], sample_rate: u32) -> f32 {
    let total_frames = samples.len() / TARGET_CHANNELS;
    let hop = ((sample_rate as usize) / 100).max(1); // 10 ms hop -> 100 Hz onset envelope
    if total_frames < hop * 200 {
        return 120.0;
    }

    // Analyze up to the first 90 seconds (skips silent intros up to 20s if needed)
    let max_hops = (total_frames / hop).clamp(200, 9_000);
    let mut env = Vec::with_capacity(max_hops);
    let mut prev_energy = 0.0_f32;
    let sr = sample_rate.max(8_000) as f32;
    let lp_a = (TAU * 220.0 / sr).min(0.4);
    let mut lp = 0.0_f32;

    for h in 0..max_hops {
        let start = h * hop;
        let end = (start + hop).min(total_frames);
        let mut energy = 0.0_f32;
        for f in start..end {
            let base = f * TARGET_CHANNELS;
            let mono = (samples[base] + samples[base + 1]) * 0.5;
            lp += lp_a * (mono - lp);
            // Weight kick/bass transient strongly + overall energy
            let weighted = lp * 1.4 + mono * 0.6;
            energy += weighted * weighted;
        }
        energy = (energy / ((end - start).max(1) as f32)).sqrt();
        let flux = (energy - prev_energy).max(0.0);
        prev_energy = energy;
        env.push(flux);
    }

    // Normalize onset envelope
    let mean: f32 = env.iter().sum::<f32>() / (env.len() as f32);
    if mean < 1e-6 {
        return 120.0;
    }
    for v in &mut env {
        *v = (*v - mean * 0.5).max(0.0);
    }

    let env_rate = (sample_rate as f32) / (hop as f32); // ~100.0 Hz
    let min_lag = ((60.0 / 220.0) * env_rate).round().max(1.0) as usize;
    let max_lag = ((60.0 / 50.0) * env_rate).round() as usize;

    let mut best_lag = min_lag;
    let mut best_score = 0.0_f32;

    for lag in min_lag..=max_lag.min(env.len() / 2) {
        let mut sum = 0.0_f32;
        let n = env.len() - lag;
        for i in 0..n {
            sum += env[i] * env[i + lag];
        }
        let mut score = sum / (n as f32);

        // Add harmonic reinforcement at 2x lag (half-time bar confirmation)
        let lag2 = lag * 2;
        if lag2 < env.len() / 2 {
            let mut sum2 = 0.0_f32;
            let n2 = env.len() - lag2;
            for i in 0..n2 {
                sum2 += env[i] * env[i + lag2];
            }
            score += 0.35 * (sum2 / (n2 as f32));
        }

        // Mild Gaussian tempo prior centered at 112 BPM (favors 75..155 BPM standard beat range)
        let bpm_cand = (60.0 * env_rate) / (lag as f32);
        let prior = (-0.5 * ((bpm_cand - 112.0) / 40.0).powi(2)).exp();
        let weighted = score * (0.72 + 0.28 * prior);

        if weighted > best_score {
            best_score = weighted;
            best_lag = lag;
        }
    }

    if best_score <= 1e-9 || best_lag == 0 {
        return 120.0;
    }

    let raw_bpm = (60.0 * env_rate) / (best_lag as f32);
    normalize_bpm_octave(raw_bpm)
}

// =============================================================================
// 4. Stereo 2-Pole Resonant Biquad (LPF / HPF / Crossover for DJ Isolator & Filter)
// =============================================================================

#[derive(Debug, Clone, Copy)]
struct StereoBiquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1_l: f32,
    z2_l: f32,
    z1_r: f32,
    z2_r: f32,
}

impl StereoBiquad {
    const fn identity() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            z1_l: 0.0,
            z2_l: 0.0,
            z1_r: 0.0,
            z2_r: 0.0,
        }
    }

    fn set_lowpass(&mut self, sr: f32, freq: f32, q: f32) {
        let w0 = TAU * freq.clamp(20.0, sr * 0.45) / sr;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q.max(0.2));
        let b0 = (1.0 - cos_w0) * 0.5;
        let b1 = 1.0 - cos_w0;
        let b2 = b0;
        let a0 = 1.0 + alpha;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha;
        self.apply(b0, b1, b2, a0, a1, a2);
    }

    fn set_highpass(&mut self, sr: f32, freq: f32, q: f32) {
        let w0 = TAU * freq.clamp(20.0, sr * 0.45) / sr;
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q.max(0.2));
        let b0 = (1.0 + cos_w0) * 0.5;
        let b1 = -(1.0 + cos_w0);
        let b2 = b0;
        let a0 = 1.0 + alpha;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha;
        self.apply(b0, b1, b2, a0, a1, a2);
    }

    fn apply(&mut self, b0: f32, b1: f32, b2: f32, a0: f32, a1: f32, a2: f32) {
        if !a0.is_finite() || a0.abs() < 1e-12 {
            return;
        }
        let inv = 1.0 / a0;
        self.b0 = b0 * inv;
        self.b1 = b1 * inv;
        self.b2 = b2 * inv;
        self.a1 = a1 * inv;
        self.a2 = a2 * inv;
    }

    #[inline]
    fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let out_l = self.b0 * l + self.z1_l;
        self.z1_l = flush_denormal(self.b1 * l - self.a1 * out_l + self.z2_l);
        self.z2_l = flush_denormal(self.b2 * l - self.a2 * out_l);

        let out_r = self.b0 * r + self.z1_r;
        self.z1_r = flush_denormal(self.b1 * r - self.a1 * out_r + self.z2_r);
        self.z2_r = flush_denormal(self.b2 * r - self.a2 * out_r);
        (out_l, out_r)
    }

    fn reset(&mut self) {
        self.z1_l = 0.0;
        self.z2_l = 0.0;
        self.z1_r = 0.0;
        self.z2_r = 0.0;
    }
}

/// True 3-Band DJ Isolator EQ (Low < 250 Hz, Mid 250..3,800 Hz, High > 3,800 Hz)
/// with smooth click-free Full Kill switches (`-∞ dB`) per band.
pub struct DjThreeBandIsolator {
    lp_low_1: StereoBiquad,
    lp_low_2: StereoBiquad,
    hp_low_1: StereoBiquad,
    hp_low_2: StereoBiquad,
    lp_mid_1: StereoBiquad,
    lp_mid_2: StereoBiquad,
    hp_high_1: StereoBiquad,
    hp_high_2: StereoBiquad,
    low_ramp: GainRamp,
    mid_ramp: GainRamp,
    high_ramp: GainRamp,
    ramp_len: usize,
}

impl DjThreeBandIsolator {
    pub fn new(sample_rate: u32) -> Self {
        let sr = sample_rate as f32;
        let q = FRAC_1_SQRT_2; // Cascaded 2x Butterworth = 4th-order Linkwitz-Riley (flat sum!)
        let mut s = Self {
            lp_low_1: StereoBiquad::identity(),
            lp_low_2: StereoBiquad::identity(),
            hp_low_1: StereoBiquad::identity(),
            hp_low_2: StereoBiquad::identity(),
            lp_mid_1: StereoBiquad::identity(),
            lp_mid_2: StereoBiquad::identity(),
            hp_high_1: StereoBiquad::identity(),
            hp_high_2: StereoBiquad::identity(),
            low_ramp: GainRamp::new(1.0),
            mid_ramp: GainRamp::new(1.0),
            high_ramp: GainRamp::new(1.0),
            ramp_len: ramp_frames(sample_rate, 3.0),
        };
        s.lp_low_1.set_lowpass(sr, 250.0, q);
        s.lp_low_2.set_lowpass(sr, 250.0, q);
        s.hp_low_1.set_highpass(sr, 250.0, q);
        s.hp_low_2.set_highpass(sr, 250.0, q);

        s.lp_mid_1.set_lowpass(sr, 3_800.0, q);
        s.lp_mid_2.set_lowpass(sr, 3_800.0, q);
        s.hp_high_1.set_highpass(sr, 3_800.0, q);
        s.hp_high_2.set_highpass(sr, 3_800.0, q);
        s
    }

    #[inline]
    pub fn update(
        &mut self,
        low_db: f32,
        mid_db: f32,
        high_db: f32,
        kill_low: bool,
        kill_mid: bool,
        kill_high: bool,
    ) {
        let g_low = if kill_low || low_db <= -23.5 {
            0.0
        } else {
            db_to_linear(low_db.clamp(-24.0, 12.0))
        };
        let g_mid = if kill_mid || mid_db <= -23.5 {
            0.0
        } else {
            db_to_linear(mid_db.clamp(-24.0, 12.0))
        };
        let g_high = if kill_high || high_db <= -23.5 {
            0.0
        } else {
            db_to_linear(high_db.clamp(-24.0, 12.0))
        };
        self.low_ramp.set_target(g_low, self.ramp_len);
        self.mid_ramp.set_target(g_mid, self.ramp_len);
        self.high_ramp.set_target(g_high, self.ramp_len);
    }

    #[inline]
    pub fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let gl = self.low_ramp.next_value();
        let gm = self.mid_ramp.next_value();
        let gh = self.high_ramp.next_value();

        // Low band (< 250 Hz)
        let (low_l, low_r) = self.lp_low_1.process(l, r);
        let (low_l, low_r) = self.lp_low_2.process(low_l, low_r);

        // Mid + High (> 250 Hz)
        let (mh_l, mh_r) = self.hp_low_1.process(l, r);
        let (mh_l, mh_r) = self.hp_low_2.process(mh_l, mh_r);

        // Mid (250..3800 Hz)
        let (mid_l, mid_r) = self.lp_mid_1.process(mh_l, mh_r);
        let (mid_l, mid_r) = self.lp_mid_2.process(mid_l, mid_r);

        // High (> 3800 Hz)
        let (hi_l, hi_r) = self.hp_high_1.process(mh_l, mh_r);
        let (hi_l, hi_r) = self.hp_high_2.process(hi_l, hi_r);

        // Fast bypass when all 3 gains are unity
        if (gl - 1.0).abs() < 1e-4 && (gm - 1.0).abs() < 1e-4 && (gh - 1.0).abs() < 1e-4 {
            return (l, r);
        }

        (
            low_l * gl + mid_l * gm + hi_l * gh,
            low_r * gl + mid_r * gm + hi_r * gh,
        )
    }
}

/// Bipolar resonant Color Filter: `-1.0` = Low-Pass, `0.0` = Bypass, `+1.0` = High-Pass.
pub struct DjBipolarFilter {
    sample_rate: f32,
    filter: StereoBiquad,
    current_val: f32,
    last_calc_val: f32,
}

impl DjBipolarFilter {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate: sample_rate as f32,
            filter: StereoBiquad::identity(),
            current_val: 0.0,
            last_calc_val: 0.0,
        }
    }

    #[inline]
    pub fn process(&mut self, l: f32, r: f32, target: f32) -> (f32, f32) {
        let clamped = if target.is_finite() {
            target.clamp(-1.0, 1.0)
        } else {
            0.0
        };
        // Smooth knob sweeps at audio rate (prevents zipper/click)
        self.current_val += 0.004 * (clamped - self.current_val);

        let v = self.current_val;
        if v.abs() < 0.015 {
            if self.last_calc_val != 0.0 {
                self.filter.reset();
                self.last_calc_val = 0.0;
            }
            return (l, r);
        }

        if (v - self.last_calc_val).abs() > 0.004 {
            if v < 0.0 {
                // Low-pass sweep: 18,000 Hz -> 90 Hz (log scale) with subtle club resonance
                let amt = (-v).clamp(0.0, 1.0);
                let freq = 18_000.0 * (90.0_f32 / 18_000.0).powf(amt);
                let q = 0.85 + 1.45 * amt;
                self.filter.set_lowpass(self.sample_rate, freq, q);
            } else {
                // High-pass sweep: 35 Hz -> 10,500 Hz (log scale) with subtle club resonance
                let amt = v.clamp(0.0, 1.0);
                let freq = 35.0 * (10_500.0_f32 / 35.0).powf(amt);
                let q = 0.85 + 1.45 * amt;
                self.filter.set_highpass(self.sample_rate, freq, q);
            }
            self.last_calc_val = v;
        }

        self.filter.process(l, r)
    }
}

/// Dynamic 2-pole Butterworth anti-aliasing low-pass filter for high-speed vinyl scratches.
/// When `|velocity| > 1.4`, smoothly sets cutoff to `min(19_000.0, 20_000.0 / |velocity|)` Hz
/// to eliminate metallic aliasing during fast "wiki-wiki" scratch pulls.
pub struct ScratchAntiAliasFilter {
    sample_rate: f32,
    biquad: StereoBiquad,
    smoothed_cutoff: f32,
    last_calc_cutoff: f32,
    active: bool,
}

impl ScratchAntiAliasFilter {
    const BYPASS_FREQ_HZ: f32 = 21_500.0;
    const ENGAGE_SPEED_THRESHOLD: f32 = 1.4;

    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate: sample_rate as f32,
            biquad: StereoBiquad::identity(),
            smoothed_cutoff: Self::BYPASS_FREQ_HZ,
            last_calc_cutoff: Self::BYPASS_FREQ_HZ,
            active: false,
        }
    }

    pub fn reset(&mut self) {
        self.biquad.reset();
        self.smoothed_cutoff = Self::BYPASS_FREQ_HZ;
        self.last_calc_cutoff = Self::BYPASS_FREQ_HZ;
        self.active = false;
    }

    #[inline]
    pub fn process(&mut self, l: f32, r: f32, abs_velocity: f32) -> (f32, f32) {
        let target_cutoff = if abs_velocity > Self::ENGAGE_SPEED_THRESHOLD {
            (20_000.0 / abs_velocity).clamp(1_200.0, 19_000.0)
        } else {
            Self::BYPASS_FREQ_HZ
        };

        // ~1.4 ms smoothing so fast flicks filter immediately without clicks
        self.smoothed_cutoff += 0.015 * (target_cutoff - self.smoothed_cutoff);

        if self.smoothed_cutoff >= 20_800.0 && abs_velocity <= Self::ENGAGE_SPEED_THRESHOLD {
            if self.active {
                self.biquad.reset();
                self.active = false;
                self.last_calc_cutoff = Self::BYPASS_FREQ_HZ;
            }
            return (l, r);
        }

        self.active = true;
        if (self.smoothed_cutoff - self.last_calc_cutoff).abs() > 60.0 {
            let fc = self.smoothed_cutoff.clamp(1_200.0, 19_000.0);
            self.biquad.set_lowpass(self.sample_rate, fc, FRAC_1_SQRT_2);
            self.last_calc_cutoff = self.smoothed_cutoff;
        }
        self.biquad.process(l, r)
    }
}

// =============================================================================
// 5. Pure Rust WSOLA Key Lock (Pitch-Preserving Time-Stretch, Zero RT Allocs)
// =============================================================================

const WSOLA_WIN: usize = 1_024; // ~21.3 ms Hann window @ 48 kHz
const WSOLA_HOP: usize = 512; // 50% overlap-add (constant-gain Hann property)
const WSOLA_SEARCH: usize = 192; // ±4 ms cross-correlation search window

pub struct WsolaKeyLock {
    hann: [f32; WSOLA_WIN],
    out_l: [f32; WSOLA_WIN],
    out_r: [f32; WSOLA_WIN],
    ref_l: [f32; WSOLA_HOP],
    read_idx: usize,
    initialized: bool,
    last_src_pos: f64,
}

impl Default for WsolaKeyLock {
    fn default() -> Self {
        Self::new()
    }
}

impl WsolaKeyLock {
    pub fn new() -> Self {
        let mut hann = [0.0_f32; WSOLA_WIN];
        for (i, w) in hann.iter_mut().enumerate() {
            *w = 0.5 * (1.0 - (TAU * (i as f32) / (WSOLA_WIN as f32)).cos());
        }
        Self {
            hann,
            out_l: [0.0; WSOLA_WIN],
            out_r: [0.0; WSOLA_WIN],
            ref_l: [0.0; WSOLA_HOP],
            read_idx: WSOLA_HOP,
            initialized: false,
            last_src_pos: 0.0,
        }
    }

    pub fn reset(&mut self) {
        self.out_l.fill(0.0);
        self.out_r.fill(0.0);
        self.ref_l.fill(0.0);
        self.read_idx = WSOLA_HOP;
        self.initialized = false;
    }

    /// Synthesizes one pitch-locked stereo sample at `playhead` without heap allocations.
    #[inline]
    pub fn next_frame(
        &mut self,
        samples: &[f32],
        total_frames: usize,
        playhead: f64,
    ) -> (f32, f32) {
        if total_frames < WSOLA_WIN + WSOLA_SEARCH + 4 {
            return sample_hermite_stereo(samples, total_frames, playhead);
        }

        // Reset cleanly if the user jumped playhead (Hot Cue / Loop / Seek)
        if !self.initialized || (playhead - self.last_src_pos).abs() > (WSOLA_WIN as f64 * 2.5) {
            self.reset();
            self.seed_window(samples, total_frames, playhead as usize);
            self.initialized = true;
        }
        self.last_src_pos = playhead;

        if self.read_idx >= WSOLA_HOP {
            self.overlap_next_grain(samples, total_frames, playhead as usize);
            self.read_idx = 0;
        }

        let l = self.out_l[self.read_idx];
        let r = self.out_r[self.read_idx];
        self.read_idx += 1;
        (l, r)
    }

    fn seed_window(&mut self, samples: &[f32], total_frames: usize, start_frame: usize) {
        let base = start_frame.min(total_frames.saturating_sub(WSOLA_WIN));
        for i in 0..WSOLA_WIN {
            let idx = (base + i) * TARGET_CHANNELS;
            self.out_l[i] = samples[idx];
            self.out_r[i] = samples[idx + 1];
        }
        for (i, slot) in self.ref_l.iter_mut().enumerate().take(WSOLA_HOP) {
            let idx = (base + WSOLA_HOP + i) * TARGET_CHANNELS;
            *slot = samples[idx];
        }
        self.read_idx = 0;
    }

    fn overlap_next_grain(&mut self, samples: &[f32], total_frames: usize, target_frame: usize) {
        // Shift second half of overlap buffer into first half
        for i in 0..WSOLA_HOP {
            self.out_l[i] = self.out_l[i + WSOLA_HOP];
            self.out_r[i] = self.out_r[i + WSOLA_HOP];
            self.out_l[i + WSOLA_HOP] = 0.0;
            self.out_r[i + WSOLA_HOP] = 0.0;
        }

        let max_start = total_frames.saturating_sub(WSOLA_WIN + WSOLA_HOP + 1);
        let nominal = target_frame.min(max_start);
        let lo = nominal.saturating_sub(WSOLA_SEARCH / 2);
        let hi = (nominal + WSOLA_SEARCH / 2).min(max_start);

        // Coarse-stepped cross-correlation (stride 4 -> ultra fast inside RT audio callback!)
        let mut best_offset = nominal;
        let mut best_corr = f32::NEG_INFINITY;
        let mut cand = lo;
        while cand <= hi {
            let mut dot = 0.0_f32;
            let mut energy = 1e-6_f32;
            let mut i = 0;
            while i < WSOLA_HOP {
                let s = samples[(cand + i) * TARGET_CHANNELS];
                dot += s * self.ref_l[i];
                energy += s * s;
                i += 4;
            }
            let norm = dot / energy.sqrt();
            if norm > best_corr {
                best_corr = norm;
                best_offset = cand;
            }
            cand += 4;
        }

        // Overlap-add Hann-windowed grain
        for i in 0..WSOLA_WIN {
            let w = self.hann[i];
            let idx = (best_offset + i) * TARGET_CHANNELS;
            if i < WSOLA_HOP {
                // Fade out existing tail with descending Hann half + add rising Hann half
                let w_prev = self.hann[i + WSOLA_HOP];
                self.out_l[i] = self.out_l[i] * w_prev + samples[idx] * w;
                self.out_r[i] = self.out_r[i] * w_prev + samples[idx + 1] * w;
            } else {
                self.out_l[i] = samples[idx];
                self.out_r[i] = samples[idx + 1];
            }
        }

        // Store natural continuation template for next WSOLA search
        let cont = (best_offset + WSOLA_HOP).min(total_frames.saturating_sub(WSOLA_HOP));
        for i in 0..WSOLA_HOP {
            self.ref_l[i] = samples[(cont + i) * TARGET_CHANNELS];
        }
    }
}

// =============================================================================
// 6. Pure Rust DJ FX Rack (Echo/Delay + Echo Out, Freeverb, Flanger, Gater)
// =============================================================================

const ECHO_MAX_FRAMES: usize = (TARGET_SAMPLE_RATE as usize) * 2; // 2.0 s @ 48 kHz
const FLANGER_MAX_FRAMES: usize = 512; // ~10.6 ms @ 48 kHz

// Freeverb Schroeder comb/allpass prime buffer sizes scaled for 48 kHz
const COMB_LENS_L: [usize; 8] = [1216, 1293, 1390, 1478, 1550, 1625, 1696, 1762];
const COMB_LENS_R: [usize; 8] = [1241, 1318, 1415, 1503, 1575, 1650, 1721, 1787];
const AP_LENS_L: [usize; 4] = [605, 480, 371, 245];
const AP_LENS_R: [usize; 4] = [630, 505, 396, 270];

struct CombFilter {
    buf: Vec<f32>,
    idx: usize,
    filter_store: f32,
}

impl CombFilter {
    fn new(size: usize) -> Self {
        Self {
            buf: vec![0.0; size],
            idx: 0,
            filter_store: 0.0,
        }
    }

    #[inline]
    fn process(&mut self, input: f32, feedback: f32, damp: f32) -> f32 {
        let out = self.buf[self.idx];
        self.filter_store = flush_denormal(out * (1.0 - damp) + self.filter_store * damp);
        self.buf[self.idx] = flush_denormal(input + self.filter_store * feedback);
        self.idx += 1;
        if self.idx >= self.buf.len() {
            self.idx = 0;
        }
        out
    }

    fn clear(&mut self) {
        self.buf.fill(0.0);
        self.filter_store = 0.0;
    }
}

struct AllpassFilter {
    buf: Vec<f32>,
    idx: usize,
}

impl AllpassFilter {
    fn new(size: usize) -> Self {
        Self {
            buf: vec![0.0; size],
            idx: 0,
        }
    }

    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        let buf_out = self.buf[self.idx];
        let out = -input + buf_out;
        self.buf[self.idx] = flush_denormal(input + buf_out * 0.5);
        self.idx += 1;
        if self.idx >= self.buf.len() {
            self.idx = 0;
        }
        out
    }

    fn clear(&mut self) {
        self.buf.fill(0.0);
    }
}

pub struct DjFxRack {
    // Echo / Delay (pre-allocated)
    echo_l: Vec<f32>,
    echo_r: Vec<f32>,
    echo_write: usize,

    // Freeverb (pre-allocated)
    combs_l: Vec<CombFilter>,
    combs_r: Vec<CombFilter>,
    allpasses_l: Vec<AllpassFilter>,
    allpasses_r: Vec<AllpassFilter>,

    // Flanger (pre-allocated)
    flanger_l: [f32; FLANGER_MAX_FRAMES],
    flanger_r: [f32; FLANGER_MAX_FRAMES],
    flanger_write: usize,
    flanger_phase: f32,

    // Gater / Slicer
    gater_phase: f64,
    gater_env: f32,

    wet_ramp: GainRamp,
    ramp_len: usize,
}

impl DjFxRack {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            echo_l: vec![0.0; ECHO_MAX_FRAMES],
            echo_r: vec![0.0; ECHO_MAX_FRAMES],
            echo_write: 0,
            combs_l: COMB_LENS_L.iter().map(|&n| CombFilter::new(n)).collect(),
            combs_r: COMB_LENS_R.iter().map(|&n| CombFilter::new(n)).collect(),
            allpasses_l: AP_LENS_L.iter().map(|&n| AllpassFilter::new(n)).collect(),
            allpasses_r: AP_LENS_R.iter().map(|&n| AllpassFilter::new(n)).collect(),
            flanger_l: [0.0; FLANGER_MAX_FRAMES],
            flanger_r: [0.0; FLANGER_MAX_FRAMES],
            flanger_write: 0,
            flanger_phase: 0.0,
            gater_phase: 0.0,
            gater_env: 1.0,
            wet_ramp: GainRamp::new(0.0),
            ramp_len: ramp_frames(sample_rate, 5.0),
        }
    }

    pub fn clear_tails(&mut self) {
        self.echo_l.fill(0.0);
        self.echo_r.fill(0.0);
        for c in &mut self.combs_l {
            c.clear();
        }
        for c in &mut self.combs_r {
            c.clear();
        }
        for a in &mut self.allpasses_l {
            a.clear();
        }
        for a in &mut self.allpasses_r {
            a.clear();
        }
        self.flanger_l.fill(0.0);
        self.flanger_r.fill(0.0);
    }

    /// Processes an interleaved 48 kHz stereo block in-place (zero allocations).
    #[allow(clippy::too_many_arguments)]
    pub fn process_block(
        &mut self,
        buffer: &mut [f32],
        fx_type: DjFxType,
        enabled: bool,
        dry_wet: f32,
        bpm: f32,
        beat_division: f32,
        echo_out_feed_only: bool,
    ) {
        let target_wet = if enabled {
            dry_wet.clamp(0.0, 1.0)
        } else if echo_out_feed_only && fx_type == DjFxType::Echo {
            0.75
        } else {
            0.0
        };
        self.wet_ramp.set_target(target_wet, self.ramp_len);

        let safe_bpm = bpm.clamp(40.0, 260.0);
        let beat_frames = ((TARGET_SAMPLE_RATE as f32) * 60.0 / safe_bpm)
            .clamp(4_800.0, (ECHO_MAX_FRAMES - 64) as f32);
        let div = beat_division.clamp(0.125, 4.0);

        match fx_type {
            DjFxType::Echo => {
                let delay_frames = ((beat_frames * div).round() as usize)
                    .clamp(256, ECHO_MAX_FRAMES - 1);
                let feedback = if echo_out_feed_only { 0.62 } else { 0.48 };

                for frame in buffer.as_chunks_mut::<TARGET_CHANNELS>().0 {
                    let wet = self.wet_ramp.next_value();
                    let in_l = frame[0];
                    let in_r = frame[1];

                    let read_idx = (self.echo_write + ECHO_MAX_FRAMES - delay_frames)
                        % ECHO_MAX_FRAMES;
                    let d_l = self.echo_l[read_idx];
                    let d_r = self.echo_r[read_idx];

                    let feed_l = if echo_out_feed_only { 0.0 } else { in_l };
                    let feed_r = if echo_out_feed_only { 0.0 } else { in_r };
                    self.echo_l[self.echo_write] = flush_denormal(feed_l + d_l * feedback);
                    self.echo_r[self.echo_write] = flush_denormal(feed_r + d_r * feedback);
                    self.echo_write = (self.echo_write + 1) % ECHO_MAX_FRAMES;

                    frame[0] = in_l * (1.0 - wet * 0.45) + d_l * wet;
                    frame[1] = in_r * (1.0 - wet * 0.45) + d_r * wet;
                }
            }
            DjFxType::Reverb => {
                if target_wet < 1e-4 && self.wet_ramp.current() < 1e-4 {
                    return;
                }
                let room_fb = 0.84;
                let damp = 0.28;
                for frame in buffer.as_chunks_mut::<TARGET_CHANNELS>().0 {
                    let wet = self.wet_ramp.next_value();
                    let in_l = frame[0];
                    let in_r = frame[1];
                    let mono_in = (in_l + in_r) * 0.015;

                    let mut acc_l = 0.0_f32;
                    for c in &mut self.combs_l {
                        acc_l += c.process(mono_in, room_fb, damp);
                    }
                    for a in &mut self.allpasses_l {
                        acc_l = a.process(acc_l);
                    }

                    let mut acc_r = 0.0_f32;
                    for c in &mut self.combs_r {
                        acc_r += c.process(mono_in, room_fb, damp);
                    }
                    for a in &mut self.allpasses_r {
                        acc_r = a.process(acc_r);
                    }

                    frame[0] = in_l * (1.0 - wet * 0.5) + acc_l * wet;
                    frame[1] = in_r * (1.0 - wet * 0.5) + acc_r * wet;
                }
            }
            DjFxType::Flanger => {
                if target_wet < 1e-4 && self.wet_ramp.current() < 1e-4 {
                    return;
                }
                // LFO cycle spans 4 * div beats
                let lfo_hz = (safe_bpm / 60.0) / (4.0 * div).max(0.5);
                let phase_inc = TAU * lfo_hz / (TARGET_SAMPLE_RATE as f32);
                for frame in buffer.as_chunks_mut::<TARGET_CHANNELS>().0 {
                    let wet = self.wet_ramp.next_value();
                    let in_l = frame[0];
                    let in_r = frame[1];

                    // Delay sweep between 0.6 ms and 6.2 ms (29..298 frames @ 48 kHz)
                    let lfo = 0.5 + 0.5 * self.flanger_phase.sin();
                    self.flanger_phase += phase_inc;
                    if self.flanger_phase >= TAU {
                        self.flanger_phase -= TAU;
                    }
                    let delay_f = 29.0 + lfo * 260.0;
                    let d_i = delay_f.floor() as usize;
                    let frac = delay_f - (d_i as f32);

                    let idx0 = (self.flanger_write + FLANGER_MAX_FRAMES - d_i) % FLANGER_MAX_FRAMES;
                    let idx1 =
                        (self.flanger_write + FLANGER_MAX_FRAMES - d_i - 1) % FLANGER_MAX_FRAMES;
                    let fl_l = self.flanger_l[idx0]
                        + (self.flanger_l[idx1] - self.flanger_l[idx0]) * frac;
                    let fl_r = self.flanger_r[idx0]
                        + (self.flanger_r[idx1] - self.flanger_r[idx0]) * frac;

                    self.flanger_l[self.flanger_write] = flush_denormal(in_l + fl_l * 0.45);
                    self.flanger_r[self.flanger_write] = flush_denormal(in_r + fl_r * 0.45);
                    self.flanger_write = (self.flanger_write + 1) % FLANGER_MAX_FRAMES;

                    frame[0] = in_l * (1.0 - wet * 0.35) + fl_l * wet * 0.75;
                    frame[1] = in_r * (1.0 - wet * 0.35) + fl_r * wet * 0.75;
                }
            }
            DjFxType::Gater => {
                if target_wet < 1e-4 && self.wet_ramp.current() < 1e-4 {
                    return;
                }
                // Rhythmic BPM slicer (1/4..1/16 step chop with 2 ms click-free smoothing)
                let step_frames = (beat_frames * div.min(0.5)).max(600.0) as f64;
                let env_coeff = 1.0 - (-1.0 / (0.002 * TARGET_SAMPLE_RATE as f32)).exp();
                for frame in buffer.as_chunks_mut::<TARGET_CHANNELS>().0 {
                    let wet = self.wet_ramp.next_value();
                    self.gater_phase += 1.0 / step_frames;
                    if self.gater_phase >= 1.0 {
                        self.gater_phase -= 1.0;
                    }
                    let gate_open = if self.gater_phase < 0.52 { 1.0_f32 } else { 0.0_f32 };
                    self.gater_env += env_coeff * (gate_open - self.gater_env);
                    let gain = (1.0 - wet) + wet * self.gater_env;
                    frame[0] *= gain;
                    frame[1] *= gain;
                }
            }
        }
    }

    /// Directly feeds a deck's stereo sample into the Echo delay line for smooth Echo Out tails.
    #[inline]
    pub fn prime_echo_from_block(&mut self, block: &[f32], bpm: f32, beat_division: f32) {
        let safe_bpm = bpm.clamp(40.0, 260.0);
        let beat_frames = ((TARGET_SAMPLE_RATE as f32) * 60.0 / safe_bpm)
            .clamp(4_800.0, (ECHO_MAX_FRAMES - 64) as f32);
        let delay_frames = ((beat_frames * beat_division.clamp(0.125, 4.0)).round() as usize)
            .clamp(256, ECHO_MAX_FRAMES - 1);
        for frame in block.as_chunks::<TARGET_CHANNELS>().0 {
            let read_idx = (self.echo_write + ECHO_MAX_FRAMES - delay_frames) % ECHO_MAX_FRAMES;
            let d_l = self.echo_l[read_idx];
            let d_r = self.echo_r[read_idx];
            self.echo_l[self.echo_write] = flush_denormal(frame[0] + d_l * 0.52);
            self.echo_r[self.echo_write] = flush_denormal(frame[1] + d_r * 0.52);
            self.echo_write = (self.echo_write + 1) % ECHO_MAX_FRAMES;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hermite_interpolator_matches_exact_samples_and_smooth_midpoints() {
        // 4 stereo frames of a ramp 0.0, 0.25, 0.5, 0.75
        let samples = vec![0.0, 0.0, 0.25, -0.25, 0.5, -0.5, 0.75, -0.75];
        let (l, r) = sample_hermite_stereo(&samples, 4, 1.0);
        assert!((l - 0.25).abs() < 1e-5);
        assert!((r + 0.25).abs() < 1e-5);

        let (ml, mr) = sample_hermite_stereo(&samples, 4, 1.5);
        assert!((ml - 0.375).abs() < 1e-4);
        assert!((mr + 0.375).abs() < 1e-4);
    }

    #[test]
    fn crossfader_curves_follow_equal_power_and_scratch_cut_5pct() {
        let (a_mid, b_mid) = crossfader_gains(0.0, CrossfaderCurve::Smooth);
        assert!((a_mid * a_mid + b_mid * b_mid - 1.0).abs() < 1e-4);

        // Scratch cut: at -0.88 (t = 0.06 > 0.05), both decks should be at full 1.0
        let (sa, sb) = crossfader_gains(-0.88, CrossfaderCurve::ScratchCut);
        assert_eq!(sa, 1.0);
        assert_eq!(sb, 1.0);

        // At hard left (-1.0), B is muted
        let (la, lb) = crossfader_gains(-1.0, CrossfaderCurve::ScratchCut);
        assert_eq!(la, 1.0);
        assert_eq!(lb, 0.0);
    }

    #[test]
    fn bpm_detector_finds_120_bpm_synthetic_kick_train() {
        let sr = TARGET_SAMPLE_RATE;
        let duration_secs = 8usize;
        let total_frames = (sr as usize) * duration_secs;
        let mut samples = vec![0.0_f32; total_frames * TARGET_CHANNELS];
        let beat_interval = (sr as usize) / 2; // 120 BPM = 2 beats/sec

        for beat in 0..(duration_secs * 2) {
            let start = beat * beat_interval;
            for k in 0..1200 {
                if start + k < total_frames {
                    let env = (-(k as f32) / 300.0).exp();
                    let s = (TAU * 75.0 * (k as f32) / (sr as f32)).sin() * env * 0.9;
                    samples[(start + k) * 2] = s;
                    samples[(start + k) * 2 + 1] = s;
                }
            }
        }

        let (peaks, bpm) = analyze_track_peaks_and_bpm(&samples, sr);
        assert_eq!(peaks.len(), WAVEFORM_BUCKET_COUNT);
        assert!(
            (bpm - 120.0).abs() < 2.5,
            "Expected ~120 BPM, got {bpm}"
        );
    }

    #[test]
    fn bpm_octave_normalization_folds_double_and_half_time_into_standard_range() {
        assert!((normalize_bpm_octave(210.0) - 105.0).abs() < 0.05);
        assert!((normalize_bpm_octave(58.6) - 117.2).abs() < 0.05);
        assert!((normalize_bpm_octave(320.0) - 80.0).abs() < 0.05);
        assert!((normalize_bpm_octave(36.0) - 144.0).abs() < 0.05);
        assert!((normalize_bpm_octave(120.0) - 120.0).abs() < 0.05);
        assert!((normalize_bpm_octave(155.0) - 155.0).abs() < 0.05);
        assert!((normalize_bpm_octave(75.0) - 75.0).abs() < 0.05);
        assert!((normalize_bpm_octave(0.0) - 120.0).abs() < 0.05);
        assert!((normalize_bpm_octave(f32::NAN) - 120.0).abs() < 0.05);
    }

    #[test]
    fn smart_sync_selects_closest_musical_octave_multiple() {
        // 210 BPM synced to 103.4 BPM -> matches 206.8 BPM (-1.52%), NOT -50%
        let pitch_double = compute_smart_sync_pitch_percent(210.0, 103.4);
        assert!(
            (pitch_double - (-1.5238)).abs() < 0.1,
            "Expected ~-1.52% pitch for 210 vs 103.4, got {pitch_double}"
        );

        // 58.6 BPM synced to 120.0 BPM -> matches 60.0 BPM (+2.39%), NOT +50%
        let pitch_half = compute_smart_sync_pitch_percent(58.6, 120.0);
        assert!(
            (pitch_half - 2.389).abs() < 0.1,
            "Expected ~+2.39% pitch for 58.6 vs 120.0, got {pitch_half}"
        );

        // Same-octave tracks sync directly (100.0 -> 105.0 = +5.0%)
        let pitch_same = compute_smart_sync_pitch_percent(100.0, 105.0);
        assert!(
            (pitch_same - 5.0).abs() < 0.05,
            "Expected +5.0% pitch for 100 vs 105, got {pitch_same}"
        );
    }
}
