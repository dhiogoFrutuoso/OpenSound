---
name: opensound-realtime-audio
description: Lock-free real-time Rust audio engine guidelines for OpenSound using cpal, ringbuf, atomics, and symphonia. Load before modifying src-tauri/src/audio/ or planning WASAPI/DJ DSP features.
---

# OpenSound Real-Time Audio Engine (Rust)

Integrates with `rust-best-practices` and `rust-async-patterns`.

## Real-Time Callback Invariants (Hard Rules)

Inside the `cpal` output callback (`render_block`):
1. **ZERO blocking locks**: Never call `Mutex::lock()` or `RwLock::read/write()`. Use `ringbuf` SPSC command queues + `AtomicU32` / `AtomicBool` / `AtomicU64`.
2. **ZERO heap allocations**: Never `Vec::push`, `String::from`, `Box::new`, `format!`, or `clone()` of heap data inside the audio thread. Pre-allocate fixed voice slots (`MAX_EFFECT_VOICES`) and swap pre-decoded `Arc<DecodedAudio>` via SPSC ring buffer.
3. **ZERO syscalls, logging, or I/O**: Never `println!`, file reads, or channel sends that might block or allocate.
4. **Canonical internal format**: Always decode and resample to **48,000 Hz, `f32`, interleaved stereo (2 ch)** off the audio thread before sending audio buffers to the callback.

## DSP & Click-Free Transitions

- **dB ↔ Linear conversion**:
  - `db_to_linear(db) = if db <= -60.0 { 0.0 } else { 10.0_f32.powf(db / 20.0) }`
  - Keep unit tests verifying `0 dB == 1.0`, `-6.02 dB ≈ 0.5`, `+6.02 dB ≈ 2.0`, `-60 dB == 0.0`.
- **Anti-click ramping (3–5 ms)**:
  - Master gain smoothed per sample via one-pole/linear ramp (~4 ms = 192 frames @ 48 kHz).
  - `Stop All`, voice cut, and preview pause/seek apply a short fade-out ramp (3–5 ms) before zeroing/releasing the voice so speakers never pop.
- **Output Soft Limiter**:
  - Apply soft-saturation safety limiter on the summed stereo bus (`x.tanh()` or smooth knee above `0.85` capped below `0.99`) to prevent harsh digital clipping when multiple effects stack polyphonically.
- **Peak Metering Telemetry**:
  - Audio thread writes peak L/R amplitudes into `AtomicU32` (`f32::to_bits()`) with atomic max/store; UI/telemetry thread reads and resets at ~30 Hz without touching any lock.

## Architecture Readiness (Phases 1 → 3)

- **Phase 1 (Voicepad)**: Fixed-slot polyphonic sampler (`MAX_EFFECT_VOICES = 32`) with RAM-cached `Arc<DecodedAudio>` for `/efeitos` + dedicated seekable preview transport for `/sons` and remote MyInstants previews.
- **Phase 2 (Mixer)**: Clean bus summing topology (`master_bus`) ready to accept additional lock-free ring-buffered input buses (WASAPI Process Loopback per application + mic capture).
- **Phase 3 (DJ Decks)**: Separate `DeckVoice` abstraction ready for variable-rate resampling, 3-band biquad EQ, crossfader curve, and hot-cue jumping via lock-free commands.
