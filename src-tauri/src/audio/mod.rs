pub mod decoder;
pub mod engine;

pub use decoder::{decode_bytes, decode_file, probe_duration_ms, DecodedAudio};
pub use engine::AudioEngine;

/// Internal mixing format standardized across the entire Phase 1 audio engine:
/// 48,000 Hz, 32-bit floating point, stereo interleaved (L, R).
pub const TARGET_SAMPLE_RATE: u32 = 48_000;
pub const TARGET_CHANNELS: usize = 2;

/// Converts decibels (dB) to linear amplitude gain.
#[inline]
pub fn db_to_linear(db: f32) -> f32 {
    10.0_f32.powf(db / 20.0)
}
