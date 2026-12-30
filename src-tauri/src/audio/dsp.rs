/// Internal canonical audio format across the OpenSound DSP pipeline:
/// 48,000 Hz, 32-bit floating-point, interleaved stereo (L, R).
pub const TARGET_SAMPLE_RATE: u32 = 48_000;
pub const TARGET_CHANNELS: usize = 2;

/// Decibel floor treated as digital silence (`-∞`).
pub const MIN_DB_MUTE: f32 = -60.0;

/// Default anti-click smoothing duration (~4 ms at 48 kHz = 192 frames).
pub const RAMP_DURATION_MS: f32 = 4.0;

/// Converts decibels (dB) to linear amplitude gain.
/// Values at or below `-60 dB` (or non-finite inputs) map cleanly to `0.0`.
#[inline]
pub fn db_to_linear(db: f32) -> f32 {
    if !db.is_finite() || db <= MIN_DB_MUTE {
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

/// Sample-accurate linear gain ramp used to prevent clicks/zipper noise
/// when changing master volume, pad gain, seeking, pausing, or triggering `Stop All`.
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

/// Transparent soft-clipping safety limiter for the summed master stereo bus.
/// Passes signals cleanly below `0.88` and smoothly saturates peaks below `0.99`
/// so polyphonic stacking never causes harsh digital clipping.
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
}
