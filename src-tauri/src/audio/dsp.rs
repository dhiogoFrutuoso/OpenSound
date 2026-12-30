use std::f32::consts::PI;

/// Internal canonical audio format across the OpenSound DSP pipeline:
/// 48,000 Hz, 32-bit floating-point, interleaved stereo (L, R).
pub const TARGET_SAMPLE_RATE: u32 = 48_000;
pub const TARGET_CHANNELS: usize = 2;

/// Decibel floor treated as digital silence (`-∞`).
pub const MIN_DB_MUTE: f32 = -60.0;

/// Default anti-click smoothing duration (~4 ms at 48 kHz = 192 frames).
pub const RAMP_DURATION_MS: f32 = 4.0;

/// Default center/corner frequencies for the 3-band studio EQ.
pub const EQ_LOW_FREQ_HZ: f32 = 120.0;
pub const EQ_MID_FREQ_HZ: f32 = 1_000.0;
pub const EQ_HIGH_FREQ_HZ: f32 = 6_000.0;

/// Converts decibels (dB) to linear amplitude gain (`10^(dB/20)`).
/// Values at or below `-60 dB` (or non-finite inputs) map cleanly to `0.0`.
#[inline]
pub fn db_to_linear(db: f32) -> f32 {
    if !db.is_finite() || db <= MIN_DB_MUTE {
        0.0
    } else {
        10.0_f32.powf(db / 20.0)
    }
}

/// Converts decibels (dB) to linear threshold amplitude without muting at `-60 dB`
/// (used by the Noise Gate where thresholds can reach `-80 dB`).
#[inline]
pub fn threshold_db_to_linear(db: f32) -> f32 {
    if !db.is_finite() || db <= -96.0 {
        0.0
    } else {
        10.0_f32.powf(db / 20.0)
    }
}

/// Converts a linear amplitude scalar into decibels (clamped at `MIN_DB_MUTE`).
#[inline]
pub fn linear_to_db(linear: f32) -> f32 {
    if !linear.is_finite() || linear <= 0.001 {
        MIN_DB_MUTE
    } else {
        (20.0 * linear.log10()).max(MIN_DB_MUTE)
    }
}

/// Computes the number of audio frames needed for a smooth click-free ramp at `sample_rate`.
#[inline]
pub fn ramp_frames(sample_rate: u32, duration_ms: f32) -> usize {
    let frames = ((sample_rate as f32) * (duration_ms / 1000.0)).round() as usize;
    frames.max(16)
}

/// Computes a one-pole smoothing coefficient from a time constant in milliseconds.
#[inline]
fn time_constant_coeff(ms: f32, sample_rate: f32) -> f32 {
    let secs = (ms.max(0.5)) * 0.001;
    (-1.0 / (secs * sample_rate.max(1.0))).exp()
}

/// Flushes tiny subnormal floating-point values to zero to avoid x86 denormal stalls.
#[inline]
fn flush_denormal(x: f32) -> f32 {
    if x.abs() < 1e-20 || !x.is_finite() {
        0.0
    } else {
        x
    }
}

/// Sample-accurate linear gain ramp used to prevent clicks/zipper noise
/// when changing master volume, strip faders, mute/solo, seeking, or `Stop All`.
#[derive(Debug, Clone, Copy)]
pub struct GainRamp {
    current: f32,
    target: f32,
    step: f32,
    remaining: usize,
}

impl GainRamp {
    pub fn new(initial: f32) -> Self {
        let clamped = if initial.is_finite() {
            initial.max(0.0)
        } else {
            0.0
        };
        Self {
            current: clamped,
            target: clamped,
            step: 0.0,
            remaining: 0,
        }
    }

    /// Sets a new target gain to reach smoothly over `frames` samples.
    #[inline]
    pub fn set_target(&mut self, target: f32, frames: usize) {
        let next = if target.is_finite() {
            target.max(0.0)
        } else {
            0.0
        };
        if (next - self.target).abs() < 1e-6 && self.remaining > 0 {
            return;
        }
        if (next - self.current).abs() < 1e-6 {
            self.current = next;
            self.target = next;
            self.step = 0.0;
            self.remaining = 0;
            return;
        }
        let n = frames.max(1);
        self.target = next;
        self.step = (next - self.current) / (n as f32);
        self.remaining = n;
    }

    /// Advances the ramp by one frame and returns the current gain value.
    #[inline]
    pub fn next_value(&mut self) -> f32 {
        if self.remaining > 0 {
            self.current += self.step;
            self.remaining -= 1;
            if self.remaining == 0 {
                self.current = self.target;
                self.step = 0.0;
            }
        }
        self.current
    }

    #[inline]
    pub fn is_finished(&self) -> bool {
        self.remaining == 0
    }

    #[inline]
    pub fn current(&self) -> f32 {
        self.current
    }
}

/// Transparent soft-clipping safety limiter (`tanh` knee) for summed Master outputs.
/// Passes signals cleanly below `0.88` and smoothly saturates peaks asymptotically below `0.99`
/// so multi-strip/polyphonic summing never produces harsh digital clipping.
#[inline]
pub fn soft_limit(sample: f32) -> f32 {
    if !sample.is_finite() {
        return 0.0;
    }
    const KNEE: f32 = 0.88;
    const HEADROOM: f32 = 0.11; // Asymptotic ceiling at 0.99
    let abs = sample.abs();
    if abs <= KNEE {
        sample
    } else {
        let excess = (abs - KNEE) / HEADROOM;
        sample.signum() * (KNEE + HEADROOM * excess.tanh())
    }
}

// -----------------------------------------------------------------------------
// Pure-Rust Stereo Biquad Filter & 3-Band Equalizer (Zero Heap Allocations)
// -----------------------------------------------------------------------------

/// Direct Form II Transposed stereo biquad filter (Audio EQ Cookbook).
#[derive(Debug, Clone, Copy)]
pub struct BiquadFilter {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1_l: f32,
    z2_l: f32,
    z1_r: f32,
    z2_r: f32,
    bypass: bool,
}

impl Default for BiquadFilter {
    fn default() -> Self {
        Self::identity()
    }
}

impl BiquadFilter {
    pub const fn identity() -> Self {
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
            bypass: true,
        }
    }

    pub fn set_low_shelf(&mut self, sample_rate: f32, freq_hz: f32, q: f32, gain_db: f32) {
        if !gain_db.is_finite() || gain_db.abs() < 0.05 {
            self.set_bypass_coeffs();
            return;
        }
        let a = 10.0_f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * freq_hz.clamp(20.0, sample_rate * 0.45) / sample_rate;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / (2.0 * q.max(0.1));
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;

        let b0 = a * ((a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha);
        let b1 = 2.0 * a * ((a - 1.0) - (a + 1.0) * cos_w0);
        let b2 = a * ((a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha);
        let a0 = (a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
        let a1 = -2.0 * ((a - 1.0) + (a + 1.0) * cos_w0);
        let a2 = (a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha;

        self.apply_normalized_coeffs(b0, b1, b2, a0, a1, a2);
    }

    pub fn set_peaking_eq(&mut self, sample_rate: f32, freq_hz: f32, q: f32, gain_db: f32) {
        if !gain_db.is_finite() || gain_db.abs() < 0.05 {
            self.set_bypass_coeffs();
            return;
        }
        let a = 10.0_f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * freq_hz.clamp(20.0, sample_rate * 0.45) / sample_rate;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / (2.0 * q.max(0.1));

        let b0 = 1.0 + alpha * a;
        let b1 = -2.0 * cos_w0;
        let b2 = 1.0 - alpha * a;
        let a0 = 1.0 + alpha / a;
        let a1 = -2.0 * cos_w0;
        let a2 = 1.0 - alpha / a;

        self.apply_normalized_coeffs(b0, b1, b2, a0, a1, a2);
    }

    pub fn set_high_shelf(&mut self, sample_rate: f32, freq_hz: f32, q: f32, gain_db: f32) {
        if !gain_db.is_finite() || gain_db.abs() < 0.05 {
            self.set_bypass_coeffs();
            return;
        }
        let a = 10.0_f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * freq_hz.clamp(20.0, sample_rate * 0.45) / sample_rate;
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let alpha = sin_w0 / (2.0 * q.max(0.1));
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;

        let b0 = a * ((a + 1.0) + (a - 1.0) * cos_w0 + two_sqrt_a_alpha);
        let b1 = -2.0 * a * ((a - 1.0) + (a + 1.0) * cos_w0);
        let b2 = a * ((a + 1.0) + (a - 1.0) * cos_w0 - two_sqrt_a_alpha);
        let a0 = (a + 1.0) - (a - 1.0) * cos_w0 + two_sqrt_a_alpha;
        let a1 = 2.0 * ((a - 1.0) - (a + 1.0) * cos_w0);
        let a2 = (a + 1.0) - (a - 1.0) * cos_w0 - two_sqrt_a_alpha;

        self.apply_normalized_coeffs(b0, b1, b2, a0, a1, a2);
    }

    fn set_bypass_coeffs(&mut self) {
        self.b0 = 1.0;
        self.b1 = 0.0;
        self.b2 = 0.0;
        self.a1 = 0.0;
        self.a2 = 0.0;
        self.bypass = true;
    }

    fn apply_normalized_coeffs(&mut self, b0: f32, b1: f32, b2: f32, a0: f32, a1: f32, a2: f32) {
        if !a0.is_finite() || a0.abs() < 1e-12 {
            self.set_bypass_coeffs();
            return;
        }
        let inv_a0 = 1.0 / a0;
        self.b0 = b0 * inv_a0;
        self.b1 = b1 * inv_a0;
        self.b2 = b2 * inv_a0;
        self.a1 = a1 * inv_a0;
        self.a2 = a2 * inv_a0;
        self.bypass = false;
    }

    #[inline]
    pub fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        if self.bypass {
            return (l, r);
        }

        let out_l = self.b0 * l + self.z1_l;
        self.z1_l = flush_denormal(self.b1 * l - self.a1 * out_l + self.z2_l);
        self.z2_l = flush_denormal(self.b2 * l - self.a2 * out_l);

        let out_r = self.b0 * r + self.z1_r;
        self.z1_r = flush_denormal(self.b1 * r - self.a1 * out_r + self.z2_r);
        self.z2_r = flush_denormal(self.b2 * r - self.a2 * out_r);

        (out_l, out_r)
    }
}

/// 3-Band Studio Biquad Equalizer: Low Shelf (120 Hz), Mid Peak (1 kHz), High Shelf (6 kHz).
#[derive(Debug, Clone, Copy)]
pub struct ThreeBandEq {
    sample_rate: f32,
    low: BiquadFilter,
    mid: BiquadFilter,
    high: BiquadFilter,
    last_low_db: f32,
    last_mid_db: f32,
    last_high_db: f32,
    enabled: bool,
}

impl ThreeBandEq {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            sample_rate: sample_rate.max(8_000) as f32,
            low: BiquadFilter::identity(),
            mid: BiquadFilter::identity(),
            high: BiquadFilter::identity(),
            last_low_db: 0.0,
            last_mid_db: 0.0,
            last_high_db: 0.0,
            enabled: true,
        }
    }

    /// Updates EQ parameters lock-free; recomputes biquad coefficients only when values change.
    #[inline]
    pub fn update(&mut self, enabled: bool, low_db: f32, mid_db: f32, high_db: f32) {
        self.enabled = enabled;
        let low_c = if low_db.is_finite() {
            low_db.clamp(-12.0, 12.0)
        } else {
            0.0
        };
        let mid_c = if mid_db.is_finite() {
            mid_db.clamp(-12.0, 12.0)
        } else {
            0.0
        };
        let high_c = if high_db.is_finite() {
            high_db.clamp(-12.0, 12.0)
        } else {
            0.0
        };

        if (low_c - self.last_low_db).abs() > 1e-3 {
            self.low
                .set_low_shelf(self.sample_rate, EQ_LOW_FREQ_HZ, 0.707, low_c);
            self.last_low_db = low_c;
        }
        if (mid_c - self.last_mid_db).abs() > 1e-3 {
            self.mid
                .set_peaking_eq(self.sample_rate, EQ_MID_FREQ_HZ, 1.0, mid_c);
            self.last_mid_db = mid_c;
        }
        if (high_c - self.last_high_db).abs() > 1e-3 {
            self.high
                .set_high_shelf(self.sample_rate, EQ_HIGH_FREQ_HZ, 0.707, high_c);
            self.last_high_db = high_c;
        }
    }

    #[inline]
    pub fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        if !self.enabled {
            return (l, r);
        }
        let (l, r) = self.low.process(l, r);
        let (l, r) = self.mid.process(l, r);
        self.high.process(l, r)
    }
}

// -----------------------------------------------------------------------------
// Stereo-Linked Smooth Noise Gate (Hysteresis + Hold + Click-Free Attack/Release)
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
pub struct NoiseGate {
    sample_rate: f32,
    enabled: bool,
    open_thresh: f32,
    close_thresh: f32,
    attack_coeff: f32,
    release_coeff: f32,
    hold_samples: usize,
    hold_counter: usize,
    is_open: bool,
    envelope: f32,
    last_thresh_db: f32,
    last_attack_ms: f32,
    last_release_ms: f32,
}

impl NoiseGate {
    pub fn new(sample_rate: u32) -> Self {
        let sr = sample_rate.max(8_000) as f32;
        Self {
            sample_rate: sr,
            enabled: false,
            open_thresh: threshold_db_to_linear(-45.0),
            close_thresh: threshold_db_to_linear(-48.0),
            attack_coeff: time_constant_coeff(5.0, sr),
            release_coeff: time_constant_coeff(80.0, sr),
            hold_samples: ((sr * 0.030) as usize).max(64), // 30 ms syllable hold
            hold_counter: 0,
            is_open: true,
            envelope: 1.0,
            last_thresh_db: -45.0,
            last_attack_ms: 5.0,
            last_release_ms: 80.0,
        }
    }

    #[inline]
    pub fn update(&mut self, enabled: bool, threshold_db: f32, attack_ms: f32, release_ms: f32) {
        self.enabled = enabled;
        let thresh = if threshold_db.is_finite() {
            threshold_db.clamp(-80.0, 0.0)
        } else {
            -45.0
        };
        if (thresh - self.last_thresh_db).abs() > 1e-3 {
            self.open_thresh = threshold_db_to_linear(thresh);
            self.close_thresh = threshold_db_to_linear(thresh - 3.0); // 3 dB hysteresis
            self.last_thresh_db = thresh;
        }

        let atk = if attack_ms.is_finite() {
            attack_ms.clamp(1.0, 100.0)
        } else {
            5.0
        };
        if (atk - self.last_attack_ms).abs() > 1e-3 {
            self.attack_coeff = time_constant_coeff(atk, self.sample_rate);
            self.last_attack_ms = atk;
        }

        let rel = if release_ms.is_finite() {
            release_ms.clamp(10.0, 500.0)
        } else {
            80.0
        };
        if (rel - self.last_release_ms).abs() > 1e-3 {
            self.release_coeff = time_constant_coeff(rel, self.sample_rate);
            self.last_release_ms = rel;
        }
    }

    #[inline]
    pub fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        if !self.enabled {
            self.is_open = true;
            self.envelope = 1.0;
            return (l, r);
        }

        let level = l.abs().max(r.abs());
        if level >= self.open_thresh {
            self.is_open = true;
            self.hold_counter = self.hold_samples;
        } else if self.is_open {
            if level >= self.close_thresh {
                self.hold_counter = self.hold_samples;
            } else if self.hold_counter > 0 {
                self.hold_counter -= 1;
            } else {
                self.is_open = false;
            }
        }

        let target = if self.is_open { 1.0 } else { 0.0 };
        let coeff = if target > self.envelope {
            self.attack_coeff
        } else {
            self.release_coeff
        };
        self.envelope = flush_denormal(target + coeff * (self.envelope - target));

        (l * self.envelope, r * self.envelope)
    }

    #[inline]
    pub fn is_open(&self) -> bool {
        self.is_open
    }
}

// -----------------------------------------------------------------------------
// Lightweight Feed-Forward Stereo Compressor (Threshold, Ratio, Makeup Gain)
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
pub struct Compressor {
    enabled: bool,
    threshold_db: f32,
    ratio: f32,
    makeup_linear: f32,
    last_makeup_db: f32,
    attack_coeff: f32,
    release_coeff: f32,
    env_level: f32,
    current_gr_db: f32,
}

impl Compressor {
    pub fn new(sample_rate: u32) -> Self {
        let sr = sample_rate.max(8_000) as f32;
        Self {
            enabled: false,
            threshold_db: -18.0,
            ratio: 3.0,
            makeup_linear: 1.0,
            last_makeup_db: 0.0,
            attack_coeff: time_constant_coeff(8.0, sr),
            release_coeff: time_constant_coeff(120.0, sr),
            env_level: 0.0,
            current_gr_db: 0.0,
        }
    }

    #[inline]
    pub fn update(&mut self, enabled: bool, threshold_db: f32, ratio: f32, makeup_db: f32) {
        self.enabled = enabled;
        self.threshold_db = if threshold_db.is_finite() {
            threshold_db.clamp(-48.0, 0.0)
        } else {
            -18.0
        };
        self.ratio = if ratio.is_finite() {
            ratio.clamp(1.0, 12.0)
        } else {
            3.0
        };
        let mk = if makeup_db.is_finite() {
            makeup_db.clamp(0.0, 18.0)
        } else {
            0.0
        };
        if (mk - self.last_makeup_db).abs() > 1e-3 {
            self.makeup_linear = 10.0_f32.powf(mk / 20.0);
            self.last_makeup_db = mk;
        }
    }

    #[inline]
    pub fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        if !self.enabled {
            self.current_gr_db = 0.0;
            return (l, r);
        }

        let detector = l.abs().max(r.abs());
        let coeff = if detector > self.env_level {
            self.attack_coeff
        } else {
            self.release_coeff
        };
        self.env_level = flush_denormal(detector + coeff * (self.env_level - detector));

        let env_db = if self.env_level <= 1e-5 {
            -100.0
        } else {
            20.0 * self.env_level.log10()
        };

        let gr_db = if env_db > self.threshold_db && self.ratio > 1.001 {
            (env_db - self.threshold_db) * (1.0 - 1.0 / self.ratio)
        } else {
            0.0
        };

        self.current_gr_db = gr_db;
        let gain = 10.0_f32.powf(-gr_db / 20.0) * self.makeup_linear;
        (l * gain, r * gain)
    }

    #[inline]
    pub fn gain_reduction_db(&self) -> f32 {
        self.current_gr_db
    }
}

// -----------------------------------------------------------------------------
// Complete Strip & Master Bus DSP Chains
// -----------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
pub struct StripDspParams {
    pub gain_db: f32,
    pub muted: bool,
    pub mono: bool,
    pub gate_enabled: bool,
    pub gate_threshold_db: f32,
    pub gate_attack_ms: f32,
    pub gate_release_ms: f32,
    pub comp_enabled: bool,
    pub comp_threshold_db: f32,
    pub comp_ratio: f32,
    pub comp_makeup_db: f32,
    pub eq_enabled: bool,
    pub eq_low_db: f32,
    pub eq_mid_db: f32,
    pub eq_high_db: f32,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct BlockMeterStats {
    pub peak_l: f32,
    pub peak_r: f32,
    pub rms_l: f32,
    pub rms_r: f32,
    pub gate_open: bool,
    pub gain_reduction_db: f32,
}

/// Complete real-time DSP chain per mixer input strip:
/// Mono sum -> Noise Gate -> Compressor -> 3-Band Biquad EQ -> Anti-click Gain/Mute Ramp.
pub struct StripDspChain {
    gate: NoiseGate,
    compressor: Compressor,
    eq: ThreeBandEq,
    gain_ramp: GainRamp,
    ramp_len: usize,
}

impl StripDspChain {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            gate: NoiseGate::new(sample_rate),
            compressor: Compressor::new(sample_rate),
            eq: ThreeBandEq::new(sample_rate),
            gain_ramp: GainRamp::new(1.0),
            ramp_len: ramp_frames(sample_rate, RAMP_DURATION_MS),
        }
    }

    /// Processes an interleaved stereo f32 block in-place and returns peak/RMS/dynamics telemetry.
    pub fn process_block(
        &mut self,
        buffer: &mut [f32],
        params: &StripDspParams,
        silenced_by_solo: bool,
    ) -> BlockMeterStats {
        self.gate.update(
            params.gate_enabled,
            params.gate_threshold_db,
            params.gate_attack_ms,
            params.gate_release_ms,
        );
        self.compressor.update(
            params.comp_enabled,
            params.comp_threshold_db,
            params.comp_ratio,
            params.comp_makeup_db,
        );
        self.eq.update(
            params.eq_enabled,
            params.eq_low_db,
            params.eq_mid_db,
            params.eq_high_db,
        );

        let target_gain = if params.muted || silenced_by_solo {
            0.0
        } else {
            db_to_linear(params.gain_db)
        };
        self.gain_ramp.set_target(target_gain, self.ramp_len);

        let mut peak_l = 0.0_f32;
        let mut peak_r = 0.0_f32;
        let mut sum_sq_l = 0.0_f32;
        let mut sum_sq_r = 0.0_f32;
        let mut max_gr_db = 0.0_f32;
        let mut frame_count = 0usize;

        for frame in buffer.as_chunks_mut::<TARGET_CHANNELS>().0 {
            let mut l = frame[0];
            let mut r = frame[1];

            if params.mono {
                let m = (l + r) * 0.5;
                l = m;
                r = m;
            }

            let (l, r) = self.gate.process(l, r);
            let (l, r) = self.compressor.process(l, r);
            max_gr_db = max_gr_db.max(self.compressor.gain_reduction_db());
            let (l, r) = self.eq.process(l, r);

            let g = self.gain_ramp.next_value();
            let out_l = l * g;
            let out_r = r * g;

            frame[0] = out_l;
            frame[1] = out_r;

            peak_l = peak_l.max(out_l.abs());
            peak_r = peak_r.max(out_r.abs());
            sum_sq_l += out_l * out_l;
            sum_sq_r += out_r * out_r;
            frame_count += 1;
        }

        let inv_n = if frame_count > 0 {
            1.0 / (frame_count as f32)
        } else {
            0.0
        };

        BlockMeterStats {
            peak_l,
            peak_r,
            rms_l: (sum_sq_l * inv_n).sqrt(),
            rms_r: (sum_sq_r * inv_n).sqrt(),
            gate_open: self.gate.is_open(),
            gain_reduction_db: max_gr_db,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct MasterDspParams {
    pub gain_db: f32,
    pub muted: bool,
    pub mono: bool,
    pub eq_enabled: bool,
    pub eq_low_db: f32,
    pub eq_mid_db: f32,
    pub eq_high_db: f32,
}

/// Master bus output DSP chain: Mono -> 3-Band Biquad EQ -> Gain/Mute Ramp -> Soft Limiter (`tanh`).
pub struct MasterBusDsp {
    eq: ThreeBandEq,
    gain_ramp: GainRamp,
    ramp_len: usize,
}

impl MasterBusDsp {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            eq: ThreeBandEq::new(sample_rate),
            gain_ramp: GainRamp::new(1.0),
            ramp_len: ramp_frames(sample_rate, RAMP_DURATION_MS),
        }
    }

    /// Processes a summed Master Bus block in-place and applies `soft_limit` (`tanh`) to prevent clipping.
    pub fn process_block(
        &mut self,
        buffer: &mut [f32],
        params: &MasterDspParams,
    ) -> BlockMeterStats {
        self.eq.update(
            params.eq_enabled,
            params.eq_low_db,
            params.eq_mid_db,
            params.eq_high_db,
        );

        let target_gain = if params.muted {
            0.0
        } else {
            db_to_linear(params.gain_db)
        };
        self.gain_ramp.set_target(target_gain, self.ramp_len);

        let mut peak_l = 0.0_f32;
        let mut peak_r = 0.0_f32;
        let mut sum_sq_l = 0.0_f32;
        let mut sum_sq_r = 0.0_f32;
        let mut frame_count = 0usize;

        for frame in buffer.as_chunks_mut::<TARGET_CHANNELS>().0 {
            let mut l = frame[0];
            let mut r = frame[1];

            if params.mono {
                let m = (l + r) * 0.5;
                l = m;
                r = m;
            }

            let (l, r) = self.eq.process(l, r);
            let g = self.gain_ramp.next_value();

            let out_l = soft_limit(l * g);
            let out_r = soft_limit(r * g);

            frame[0] = out_l;
            frame[1] = out_r;

            peak_l = peak_l.max(out_l.abs());
            peak_r = peak_r.max(out_r.abs());
            sum_sq_l += out_l * out_l;
            sum_sq_r += out_r * out_r;
            frame_count += 1;
        }

        let inv_n = if frame_count > 0 {
            1.0 / (frame_count as f32)
        } else {
            0.0
        };

        BlockMeterStats {
            peak_l,
            peak_r,
            rms_l: (sum_sq_l * inv_n).sqrt(),
            rms_r: (sum_sq_r * inv_n).sqrt(),
            gate_open: true,
            gain_reduction_db: 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn db_to_linear_handles_unity_half_double_and_mute() {
        assert!((db_to_linear(0.0) - 1.0).abs() < 1e-6);
        assert!((db_to_linear(-6.0206) - 0.5).abs() < 1e-3);
        assert!((db_to_linear(6.0206) - 2.0).abs() < 1e-3);
        assert_eq!(db_to_linear(-60.0), 0.0);
        assert_eq!(db_to_linear(-120.0), 0.0);
        assert_eq!(db_to_linear(f32::NAN), 0.0);
    }

    #[test]
    fn linear_to_db_round_trips_nominal_values() {
        assert!((linear_to_db(1.0) - 0.0).abs() < 1e-5);
        assert!((linear_to_db(0.5) - (-6.0206)).abs() < 1e-3);
        assert_eq!(linear_to_db(0.0), MIN_DB_MUTE);
        assert_eq!(linear_to_db(-1.0), MIN_DB_MUTE);
    }

    #[test]
    fn gain_ramp_converges_smoothly_without_overshoot() {
        let mut ramp = GainRamp::new(1.0);
        ramp.set_target(0.0, 192);
        let mut prev = 1.0;
        for _ in 0..192 {
            let val = ramp.next_value();
            assert!(val <= prev);
            assert!(val >= 0.0);
            prev = val;
        }
        assert!(ramp.is_finished());
        assert_eq!(ramp.current(), 0.0);
    }

    #[test]
    fn soft_limit_is_transparent_below_knee_and_bounded_above() {
        assert_eq!(soft_limit(0.5), 0.5);
        assert_eq!(soft_limit(-0.85), -0.85);
        assert_eq!(soft_limit(f32::NAN), 0.0);

        let loud_pos = soft_limit(4.0);
        let loud_neg = soft_limit(-4.0);
        assert!(loud_pos > 0.88 && loud_pos <= 0.99);
        assert!((loud_pos + loud_neg).abs() < 1e-6);
    }

    #[test]
    fn noise_gate_closes_on_low_signal_and_opens_on_loud_signal() {
        let mut gate = NoiseGate::new(TARGET_SAMPLE_RATE);
        gate.update(true, -20.0, 2.0, 20.0);

        // Feed quiet noise below -20 dB (~0.1) for longer than hold + release
        let mut last = (1.0, 1.0);
        for _ in 0..12_000 {
            last = gate.process(0.005, 0.005);
        }
        assert!(!gate.is_open());
        assert!(last.0.abs() < 0.0005);

        // Feed loud signal above -20 dB
        for _ in 0..1_000 {
            last = gate.process(0.5, 0.5);
        }
        assert!(gate.is_open());
        assert!(last.0 > 0.45);
    }

    #[test]
    fn compressor_attenuates_signals_above_threshold() {
        let mut comp = Compressor::new(TARGET_SAMPLE_RATE);
        comp.update(true, -12.0, 4.0, 0.0);

        let mut last = (0.0, 0.0);
        for _ in 0..4_800 {
            last = comp.process(0.8, 0.8);
        }
        assert!(comp.gain_reduction_db() > 5.0);
        assert!(last.0 < 0.5);
    }

    #[test]
    fn three_band_eq_boosts_low_frequency_and_passes_flat_at_zero() {
        let mut eq_flat = ThreeBandEq::new(TARGET_SAMPLE_RATE);
        eq_flat.update(true, 0.0, 0.0, 0.0);
        let (l, r) = eq_flat.process(0.5, -0.25);
        assert_eq!((l, r), (0.5, -0.25));

        let mut eq_boost = ThreeBandEq::new(TARGET_SAMPLE_RATE);
        eq_boost.update(true, 6.0, 0.0, 0.0);
        let mut max_out = 0.0_f32;
        for i in 0..2_400 {
            let phase = 2.0 * PI * 60.0 * (i as f32) / (TARGET_SAMPLE_RATE as f32);
            let sample = 0.25 * phase.sin();
            let (out_l, _) = eq_boost.process(sample, sample);
            if i > 1_200 {
                max_out = max_out.max(out_l.abs());
            }
        }
        // +6 dB low shelf should roughly double the 60 Hz amplitude (~0.5)
        assert!(max_out > 0.42, "expected boosted 60Hz > 0.42, got {max_out}");
    }

    #[test]
    fn strip_dsp_mono_sums_left_and_right() {
        let mut chain = StripDspChain::new(TARGET_SAMPLE_RATE);
        let params = StripDspParams {
            gain_db: 0.0,
            muted: false,
            mono: true,
            gate_enabled: false,
            gate_threshold_db: -45.0,
            gate_attack_ms: 5.0,
            gate_release_ms: 80.0,
            comp_enabled: false,
            comp_threshold_db: -18.0,
            comp_ratio: 3.0,
            comp_makeup_db: 0.0,
            eq_enabled: false,
            eq_low_db: 0.0,
            eq_mid_db: 0.0,
            eq_high_db: 0.0,
        };
        let mut buf = [0.8_f32, 0.2, 0.4, 0.0];
        let _ = chain.process_block(&mut buf, &params, false);
        assert!((buf[0] - 0.5).abs() < 1e-5);
        assert!((buf[1] - 0.5).abs() < 1e-5);
        assert!((buf[2] - 0.2).abs() < 1e-5);
        assert!((buf[3] - 0.2).abs() < 1e-5);
    }
}
