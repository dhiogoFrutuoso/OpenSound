pub mod decoder;
pub mod dsp;
pub mod engine;
pub mod mixer;
pub mod resampler;
pub mod wasapi;

pub use decoder::{decode_bytes, decode_file, probe_duration_ms, DecodedAudio};
pub use dsp::{
    db_to_linear, linear_to_db, ramp_frames, soft_limit, BiquadFilter, Compressor, GainRamp,
    MasterBusDsp, NoiseGate, StripDspChain, ThreeBandEq, MIN_DB_MUTE, RAMP_DURATION_MS,
    TARGET_CHANNELS, TARGET_SAMPLE_RATE,
};
pub use engine::AudioEngine;
pub use wasapi::VB_CABLE_OFFICIAL_URL;
