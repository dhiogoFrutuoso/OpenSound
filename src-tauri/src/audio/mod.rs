pub mod apo_bridge;
pub mod apo_installer;
pub mod decoder;
pub mod dj;
pub mod dj_dsp;
pub mod dsp;
pub mod engine;
pub mod midi;
pub mod mixer;
pub mod resampler;
pub mod wasapi;

pub use apo_installer::APO_DIRECT_DEVICE_SENTINEL;
pub use decoder::{decode_bytes, decode_file, probe_duration_ms, DecodedAudio};
pub use dsp::{
    db_to_linear, linear_to_db, ramp_frames, soft_limit, BiquadFilter, Compressor, GainRamp,
    MasterBusDsp, NoiseGate, StripDspChain, ThreeBandEq, MIN_DB_MUTE, RAMP_DURATION_MS,
    TARGET_CHANNELS, TARGET_SAMPLE_RATE,
};
pub use engine::AudioEngine;
pub use wasapi::VB_CABLE_OFFICIAL_URL;
