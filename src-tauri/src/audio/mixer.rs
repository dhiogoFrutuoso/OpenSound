use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread;
use std::time::{Duration, Instant};

use atomic_float::AtomicF32;
use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use tauri::ipc::Channel;

use crate::audio::apo_bridge::ApoRealtimeSink;
use crate::audio::apo_installer::APO_DIRECT_DEVICE_SENTINEL;
use crate::audio::decoder::DecodedAudio;
use crate::audio::dj::{DjController, DjRealtimeSource};
use crate::audio::dsp::{
    db_to_linear, ramp_frames, BlockMeterStats, GainRamp, MasterBusDsp, MasterDspParams,
    StripDspChain, StripDspParams, TARGET_CHANNELS, TARGET_SAMPLE_RATE,
};
use crate::audio::engine::VoicepadRealtimeSource;
use crate::audio::wasapi::{self, WasapiStreamHandle, DEFAULT_DEVICE_SENTINEL};
use crate::error::{AppError, AppResult};
use crate::models::{
    ApoConfig, ApoInjectionMode, ChannelMeterLevel, DjConfig, MasterBusConfig, MixerBusId,
    MixerConfig, MixerMeterFrame, StripConfig, StripKind, INTERNAL_STRIP_ID, MASTER_BUS_COUNT,
    MAX_APP_STRIPS, MAX_HARDWARE_STRIPS,
};

/// Real-time mixer block size: 256 stereo frames at 48,000 Hz (~5.33 ms latency per hop).
pub const MIXER_BLOCK_FRAMES: usize = 256;
pub const MIXER_BLOCK_SAMPLES: usize = MIXER_BLOCK_FRAMES * TARGET_CHANNELS;

/// Fixed pre-allocated strip capacity: 3 Hardware + 6 App (2 default, expandable) + 1 Internal.
pub const MAX_TOTAL_STRIPS: usize = MAX_HARDWARE_STRIPS + MAX_APP_STRIPS + 1;
pub const INTERNAL_STRIP_SLOT: usize = MAX_HARDWARE_STRIPS + MAX_APP_STRIPS;

/// Lock-free audio ring buffer capacity between capture/mixer/render threads (~170 ms max headroom).
const AUDIO_RING_SAMPLES: usize = 8_192 * TARGET_CHANNELS;
const MIXER_CMD_CAPACITY: usize = 128;

/// Drift guard thresholds on capture input ring buffers inside the mixer thread.
const INPUT_DRIFT_HIGH_SAMPLES: usize = 2_048 * TARGET_CHANNELS;
const INPUT_DRIFT_TARGET_SAMPLES: usize = 512 * TARGET_CHANNELS;

/// Lock-free control commands sent into the real-time mixer thread (zero locks in audio loop).
enum MixerRtCommand {
    AttachStripInput {
        slot: usize,
        cons: HeapCons<f32>,
    },
    DetachStripInput {
        slot: usize,
    },
    AttachMasterOutput {
        bus_idx: usize,
        prod: HeapProd<f32>,
    },
    DetachMasterOutput {
        bus_idx: usize,
    },
    AttachCueOutput {
        prod: HeapProd<f32>,
    },
    DetachCueOutput,
    AttachApoSink {
        sink: Option<ApoRealtimeSink>,
    },
}

/// Old ring buffer endpoints returned from the real-time thread for safe off-thread deallocation.
#[allow(dead_code)]
enum ReclaimEndpoint {
    Cons(HeapCons<f32>),
    Prod(HeapProd<f32>),
    ApoSink(ApoRealtimeSink),
}

#[inline]
fn atomic_max_f32(slot: &AtomicF32, value: f32) {
    let mut current = slot.load(Ordering::Relaxed);
    while value > current {
        match slot.compare_exchange_weak(current, value, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => break,
            Err(actual) => current = actual,
        }
    }
}

/// Lock-free parameter and telemetry block for a single mixer input strip.
pub struct StripAtomicState {
    pub active: AtomicBool,
    pub gain_db: AtomicF32,
    pub muted: AtomicBool,
    pub solo: AtomicBool,
    pub mono: AtomicBool,
    pub routing_mask: AtomicU8,
    pub gate_enabled: AtomicBool,
    pub gate_threshold_db: AtomicF32,
    pub gate_attack_ms: AtomicF32,
    pub gate_release_ms: AtomicF32,
    pub comp_enabled: AtomicBool,
    pub comp_threshold_db: AtomicF32,
    pub comp_ratio: AtomicF32,
    pub comp_makeup_db: AtomicF32,
    pub eq_enabled: AtomicBool,
    pub eq_low_db: AtomicF32,
    pub eq_mid_db: AtomicF32,
    pub eq_high_db: AtomicF32,
    // Lock-free telemetry slots
    peak_l: AtomicF32,
    peak_r: AtomicF32,
    rms_l: AtomicF32,
    rms_r: AtomicF32,
    gate_open: AtomicBool,
    gain_reduction_db: AtomicF32,
}

impl StripAtomicState {
    fn new() -> Self {
        Self {
            active: AtomicBool::new(false),
            gain_db: AtomicF32::new(0.0),
            muted: AtomicBool::new(false),
            solo: AtomicBool::new(false),
            mono: AtomicBool::new(false),
            routing_mask: AtomicU8::new(1), // A1 enabled by default
            gate_enabled: AtomicBool::new(false),
            gate_threshold_db: AtomicF32::new(-45.0),
            gate_attack_ms: AtomicF32::new(5.0),
            gate_release_ms: AtomicF32::new(80.0),
            comp_enabled: AtomicBool::new(false),
            comp_threshold_db: AtomicF32::new(-18.0),
            comp_ratio: AtomicF32::new(3.0),
            comp_makeup_db: AtomicF32::new(0.0),
            eq_enabled: AtomicBool::new(true),
            eq_low_db: AtomicF32::new(0.0),
            eq_mid_db: AtomicF32::new(0.0),
            eq_high_db: AtomicF32::new(0.0),
            peak_l: AtomicF32::new(0.0),
            peak_r: AtomicF32::new(0.0),
            rms_l: AtomicF32::new(0.0),
            rms_r: AtomicF32::new(0.0),
            gate_open: AtomicBool::new(true),
            gain_reduction_db: AtomicF32::new(0.0),
        }
    }

    pub fn apply_config(&self, cfg: &StripConfig) {
        self.active.store(true, Ordering::Relaxed);
        self.gain_db
            .store(cfg.gain_db.clamp(-60.0, 12.0), Ordering::Relaxed);
        self.muted.store(cfg.muted, Ordering::Relaxed);
        self.solo.store(cfg.solo, Ordering::Relaxed);
        self.mono.store(cfg.mono, Ordering::Relaxed);
        self.routing_mask
            .store(cfg.routing.to_bitmask(), Ordering::Relaxed);
        self.gate_enabled.store(cfg.gate.enabled, Ordering::Relaxed);
        self.gate_threshold_db
            .store(cfg.gate.threshold_db, Ordering::Relaxed);
        self.gate_attack_ms
            .store(cfg.gate.attack_ms, Ordering::Relaxed);
        self.gate_release_ms
            .store(cfg.gate.release_ms, Ordering::Relaxed);
        self.comp_enabled
            .store(cfg.compressor.enabled, Ordering::Relaxed);
        self.comp_threshold_db
            .store(cfg.compressor.threshold_db, Ordering::Relaxed);
        self.comp_ratio
            .store(cfg.compressor.ratio, Ordering::Relaxed);
        self.comp_makeup_db
            .store(cfg.compressor.makeup_db, Ordering::Relaxed);
        self.eq_enabled.store(cfg.eq.enabled, Ordering::Relaxed);
        self.eq_low_db.store(cfg.eq.low_db, Ordering::Relaxed);
        self.eq_mid_db.store(cfg.eq.mid_db, Ordering::Relaxed);
        self.eq_high_db.store(cfg.eq.high_db, Ordering::Relaxed);
    }

    #[inline]
    fn snapshot_params(&self) -> StripDspParams {
        StripDspParams {
            gain_db: self.gain_db.load(Ordering::Relaxed),
            muted: self.muted.load(Ordering::Relaxed),
            mono: self.mono.load(Ordering::Relaxed),
            gate_enabled: self.gate_enabled.load(Ordering::Relaxed),
            gate_threshold_db: self.gate_threshold_db.load(Ordering::Relaxed),
            gate_attack_ms: self.gate_attack_ms.load(Ordering::Relaxed),
            gate_release_ms: self.gate_release_ms.load(Ordering::Relaxed),
            comp_enabled: self.comp_enabled.load(Ordering::Relaxed),
            comp_threshold_db: self.comp_threshold_db.load(Ordering::Relaxed),
            comp_ratio: self.comp_ratio.load(Ordering::Relaxed),
            comp_makeup_db: self.comp_makeup_db.load(Ordering::Relaxed),
            eq_enabled: self.eq_enabled.load(Ordering::Relaxed),
            eq_low_db: self.eq_low_db.load(Ordering::Relaxed),
            eq_mid_db: self.eq_mid_db.load(Ordering::Relaxed),
            eq_high_db: self.eq_high_db.load(Ordering::Relaxed),
        }
    }

    #[inline]
    fn publish_meter(&self, stats: BlockMeterStats) {
        atomic_max_f32(&self.peak_l, stats.peak_l);
        atomic_max_f32(&self.peak_r, stats.peak_r);
        self.rms_l.store(stats.rms_l, Ordering::Relaxed);
        self.rms_r.store(stats.rms_r, Ordering::Relaxed);
        self.gate_open.store(stats.gate_open, Ordering::Relaxed);
        self.gain_reduction_db
            .store(stats.gain_reduction_db, Ordering::Relaxed);
    }

    fn take_meter(&self, id: String) -> ChannelMeterLevel {
        ChannelMeterLevel {
            id,
            peak_l: self.peak_l.swap(0.0, Ordering::Relaxed),
            peak_r: self.peak_r.swap(0.0, Ordering::Relaxed),
            rms_l: self.rms_l.swap(0.0, Ordering::Relaxed),
            rms_r: self.rms_r.swap(0.0, Ordering::Relaxed),
            gate_open: self.gate_open.load(Ordering::Relaxed),
            gain_reduction_db: self.gain_reduction_db.load(Ordering::Relaxed),
        }
    }
}

/// Lock-free parameter and telemetry block for a single Master Bus (`A1..B2`).
pub struct MasterAtomicState {
    pub gain_db: AtomicF32,
    pub muted: AtomicBool,
    pub mono: AtomicBool,
    pub eq_enabled: AtomicBool,
    pub eq_low_db: AtomicF32,
    pub eq_mid_db: AtomicF32,
    pub eq_high_db: AtomicF32,
    peak_l: AtomicF32,
    peak_r: AtomicF32,
    rms_l: AtomicF32,
    rms_r: AtomicF32,
}

impl MasterAtomicState {
    fn new() -> Self {
        Self {
            gain_db: AtomicF32::new(0.0),
            muted: AtomicBool::new(false),
            mono: AtomicBool::new(false),
            eq_enabled: AtomicBool::new(true),
            eq_low_db: AtomicF32::new(0.0),
            eq_mid_db: AtomicF32::new(0.0),
            eq_high_db: AtomicF32::new(0.0),
            peak_l: AtomicF32::new(0.0),
            peak_r: AtomicF32::new(0.0),
            rms_l: AtomicF32::new(0.0),
            rms_r: AtomicF32::new(0.0),
        }
    }

    pub fn apply_config(&self, cfg: &MasterBusConfig) {
        self.gain_db
            .store(cfg.gain_db.clamp(-60.0, 12.0), Ordering::Relaxed);
        self.muted.store(cfg.muted, Ordering::Relaxed);
        self.mono.store(cfg.mono, Ordering::Relaxed);
        self.eq_enabled.store(cfg.eq.enabled, Ordering::Relaxed);
        self.eq_low_db.store(cfg.eq.low_db, Ordering::Relaxed);
        self.eq_mid_db.store(cfg.eq.mid_db, Ordering::Relaxed);
        self.eq_high_db.store(cfg.eq.high_db, Ordering::Relaxed);
    }

    #[inline]
    fn snapshot_params(&self) -> MasterDspParams {
        MasterDspParams {
            gain_db: self.gain_db.load(Ordering::Relaxed),
            muted: self.muted.load(Ordering::Relaxed),
            mono: self.mono.load(Ordering::Relaxed),
            eq_enabled: self.eq_enabled.load(Ordering::Relaxed),
            eq_low_db: self.eq_low_db.load(Ordering::Relaxed),
            eq_mid_db: self.eq_mid_db.load(Ordering::Relaxed),
            eq_high_db: self.eq_high_db.load(Ordering::Relaxed),
        }
    }

    #[inline]
    fn publish_meter(&self, stats: BlockMeterStats) {
        atomic_max_f32(&self.peak_l, stats.peak_l);
        atomic_max_f32(&self.peak_r, stats.peak_r);
        self.rms_l.store(stats.rms_l, Ordering::Relaxed);
        self.rms_r.store(stats.rms_r, Ordering::Relaxed);
    }

    fn take_meter(&self, id: String) -> ChannelMeterLevel {
        ChannelMeterLevel {
            id,
            peak_l: self.peak_l.swap(0.0, Ordering::Relaxed),
            peak_r: self.peak_r.swap(0.0, Ordering::Relaxed),
            rms_l: self.rms_l.swap(0.0, Ordering::Relaxed),
            rms_r: self.rms_r.swap(0.0, Ordering::Relaxed),
            gate_open: true,
            gain_reduction_db: 0.0,
        }
    }
}

struct SharedMixerAtomics {
    strips: [StripAtomicState; MAX_TOTAL_STRIPS],
    masters: [MasterAtomicState; MASTER_BUS_COUNT],
    a1_footer_peak_l: AtomicF32,
    a1_footer_peak_r: AtomicF32,
    apo_direct_b1: AtomicBool,
    apo_excluded_hw_slot: AtomicU8, // 255 = none; 0..MAX_HARDWARE_STRIPS = auto-excluded from B1 in MixAdditive
    cue_mix_into_a1: AtomicBool,    // true when CUE routes to main headphones A1 (isolated from B1/B2)
}

impl SharedMixerAtomics {
    fn new() -> Self {
        Self {
            strips: std::array::from_fn(|_| StripAtomicState::new()),
            masters: std::array::from_fn(|_| MasterAtomicState::new()),
            a1_footer_peak_l: AtomicF32::new(0.0),
            a1_footer_peak_r: AtomicF32::new(0.0),
            apo_direct_b1: AtomicBool::new(false),
            apo_excluded_hw_slot: AtomicU8::new(u8::MAX),
            cue_mix_into_a1: AtomicBool::new(true),
        }
    }

    pub fn take_a1_footer_peaks(&self) -> (f32, f32) {
        (
            self.a1_footer_peak_l.swap(0.0, Ordering::Relaxed),
            self.a1_footer_peak_r.swap(0.0, Ordering::Relaxed),
        )
    }
}

/// Real-time 48 kHz Mixer DSP Kernel (owns all pre-allocated buffers & DSP states; ZERO locks/allocs).
struct MixerRealtimeKernel {
    cmd_cons: HeapCons<MixerRtCommand>,
    reclaim_prod: HeapProd<ReclaimEndpoint>,
    atomics: Arc<SharedMixerAtomics>,
    voicepad: VoicepadRealtimeSource,
    dj: DjRealtimeSource,
    apo_sink: Option<ApoRealtimeSink>,
    strip_inputs: [Option<HeapCons<f32>>; MAX_TOTAL_STRIPS],
    strip_dsps: [StripDspChain; MAX_TOTAL_STRIPS],
    master_dsps: [MasterBusDsp; MASTER_BUS_COUNT],
    master_outputs: [Option<HeapProd<f32>>; MASTER_BUS_COUNT],
    cue_output: Option<HeapProd<f32>>,
    // Pre-allocated audio scratch buffers (never reallocated)
    strip_scratch: [f32; MIXER_BLOCK_SAMPLES],
    dj_call_scratch: [f32; MIXER_BLOCK_SAMPLES],
    dj_phone_scratch: [f32; MIXER_BLOCK_SAMPLES],
    dj_call_gain_ramp: GainRamp,
    dj_call_ramp_len: usize,
    master_accum: [[f32; MIXER_BLOCK_SAMPLES]; MASTER_BUS_COUNT],
}

impl MixerRealtimeKernel {
    fn new(
        cmd_cons: HeapCons<MixerRtCommand>,
        reclaim_prod: HeapProd<ReclaimEndpoint>,
        atomics: Arc<SharedMixerAtomics>,
        voicepad: VoicepadRealtimeSource,
        dj: DjRealtimeSource,
        apo_sink: Option<ApoRealtimeSink>,
    ) -> Self {
        Self {
            cmd_cons,
            reclaim_prod,
            atomics,
            voicepad,
            dj,
            apo_sink,
            strip_inputs: [const { None }; MAX_TOTAL_STRIPS],
            strip_dsps: std::array::from_fn(|_| StripDspChain::new(TARGET_SAMPLE_RATE)),
            master_dsps: std::array::from_fn(|_| MasterBusDsp::new(TARGET_SAMPLE_RATE)),
            master_outputs: [const { None }; MASTER_BUS_COUNT],
            cue_output: None,
            strip_scratch: [0.0; MIXER_BLOCK_SAMPLES],
            dj_call_scratch: [0.0; MIXER_BLOCK_SAMPLES],
            dj_phone_scratch: [0.0; MIXER_BLOCK_SAMPLES],
            dj_call_gain_ramp: GainRamp::new(1.0),
            dj_call_ramp_len: ramp_frames(TARGET_SAMPLE_RATE, 3.0),
            master_accum: [[0.0; MIXER_BLOCK_SAMPLES]; MASTER_BUS_COUNT],
        }
    }

    #[inline]
    fn drain_commands(&mut self) {
        while let Some(cmd) = self.cmd_cons.try_pop() {
            match cmd {
                MixerRtCommand::AttachStripInput { slot, cons } => {
                    if slot < MAX_TOTAL_STRIPS {
                        if let Some(old) = self.strip_inputs[slot].replace(cons) {
                            let _ = self.reclaim_prod.try_push(ReclaimEndpoint::Cons(old));
                        }
                    } else {
                        let _ = self.reclaim_prod.try_push(ReclaimEndpoint::Cons(cons));
                    }
                }
                MixerRtCommand::DetachStripInput { slot } => {
                    if slot < MAX_TOTAL_STRIPS {
                        if let Some(old) = self.strip_inputs[slot].take() {
                            let _ = self.reclaim_prod.try_push(ReclaimEndpoint::Cons(old));
                        }
                    }
                }
                MixerRtCommand::AttachMasterOutput { bus_idx, prod } => {
                    if bus_idx < MASTER_BUS_COUNT {
                        if let Some(old) = self.master_outputs[bus_idx].replace(prod) {
                            let _ = self.reclaim_prod.try_push(ReclaimEndpoint::Prod(old));
                        }
                    } else {
                        let _ = self.reclaim_prod.try_push(ReclaimEndpoint::Prod(prod));
                    }
                }
                MixerRtCommand::DetachMasterOutput { bus_idx } => {
                    if bus_idx < MASTER_BUS_COUNT {
                        if let Some(old) = self.master_outputs[bus_idx].take() {
                            let _ = self.reclaim_prod.try_push(ReclaimEndpoint::Prod(old));
                        }
                    }
                }
                MixerRtCommand::AttachCueOutput { prod } => {
                    if let Some(old) = self.cue_output.replace(prod) {
                        let _ = self.reclaim_prod.try_push(ReclaimEndpoint::Prod(old));
                    }
                }
                MixerRtCommand::DetachCueOutput => {
                    if let Some(old) = self.cue_output.take() {
                        let _ = self.reclaim_prod.try_push(ReclaimEndpoint::Prod(old));
                    }
                }
                MixerRtCommand::AttachApoSink { sink } => {
                    if let Some(old) = std::mem::replace(&mut self.apo_sink, sink) {
                        let _ = self.reclaim_prod.try_push(ReclaimEndpoint::ApoSink(old));
                    }
                }
            }
        }
    }

    /// Processes a single 256-frame (5.33 ms) block across all strips, routing matrix, and 5 master buses.
    fn process_block(&mut self) {
        self.drain_commands();

        // 1. Clear all 5 Master Bus accumulators
        for bus_buf in self.master_accum.iter_mut() {
            bus_buf.fill(0.0);
        }

        // 2. Determine whether any active strip has Solo engaged
        let mut any_solo = false;
        for strip_atom in &self.atomics.strips {
            if strip_atom.active.load(Ordering::Relaxed)
                && strip_atom.solo.load(Ordering::Relaxed)
            {
                any_solo = true;
                break;
            }
        }

        self.dj_call_scratch.fill(0.0);
        self.dj_phone_scratch.fill(0.0);

        // 3. Process every active input strip (HW 1-3, App 1-N, Internal Voicepad & DJ)
        for slot in 0..MAX_TOTAL_STRIPS {
            let strip_atom = &self.atomics.strips[slot];
            if !strip_atom.active.load(Ordering::Relaxed) {
                continue;
            }

            let is_internal = slot == INTERNAL_STRIP_SLOT;
            if is_internal {
                // Render Phase 1 Voicepad and Phase 3 Dual-Bus DJ independently so `dj_call_bus`
                // and `dj_phone_bus` are NEVER merged or duplicated on A1/B1/B2.
                self.voicepad.render_block_48k(&mut self.strip_scratch);
                self.dj
                    .render_block_48k(&mut self.dj_call_scratch, &mut self.dj_phone_scratch);
            } else if let Some(cons) = self.strip_inputs[slot].as_mut() {
                // Clock-drift protection on capture ring buffers
                let occ = cons.occupied_len();
                if occ > INPUT_DRIFT_HIGH_SAMPLES {
                    let skip = (occ - INPUT_DRIFT_TARGET_SAMPLES) & !1;
                    let _ = cons.skip(skip);
                }

                let popped = cons.pop_slice(&mut self.strip_scratch);
                if popped < MIXER_BLOCK_SAMPLES {
                    self.strip_scratch[popped..MIXER_BLOCK_SAMPLES].fill(0.0);
                }
            } else {
                // Unassigned hardware/app strip -> silence (still publish zeroed meter cleanly)
                self.strip_scratch.fill(0.0);
            }

            let params = strip_atom.snapshot_params();
            let is_solo = strip_atom.solo.load(Ordering::Relaxed);
            let silenced_by_solo = any_solo && !is_solo;

            let mut stats = self.strip_dsps[slot].process_block(
                &mut self.strip_scratch,
                &params,
                silenced_by_solo,
            );

            // Apply internal strip gain/mute/solo smoothly to `dj_call_bus` while keeping it
            // strictly separated from `A1` headphones.
            let mut dj_call_peak_l = 0.0_f32;
            let mut dj_call_peak_r = 0.0_f32;
            if is_internal {
                let target_call_gain = if params.muted || silenced_by_solo {
                    0.0
                } else {
                    db_to_linear(params.gain_db.clamp(-60.0, 12.0))
                };
                self.dj_call_gain_ramp
                    .set_target(target_call_gain, self.dj_call_ramp_len);
                for frame in self.dj_call_scratch.as_chunks_mut::<TARGET_CHANNELS>().0 {
                    let g = self.dj_call_gain_ramp.next_value();
                    frame[0] *= g;
                    frame[1] *= g;
                    dj_call_peak_l = dj_call_peak_l.max(frame[0].abs());
                    dj_call_peak_r = dj_call_peak_r.max(frame[1].abs());
                }
                stats.peak_l = stats.peak_l.max(dj_call_peak_l);
                stats.peak_r = stats.peak_r.max(dj_call_peak_r);
            }
            strip_atom.publish_meter(stats);

            // Route processed strip stereo block simultaneously into enabled Master Buses (A1..B2)
            let mut mask = strip_atom.routing_mask.load(Ordering::Relaxed);
            // Echo-prevention safeguard: in APO MixAdditive mode, automatically exclude the target mic
            // hardware strip from Bus B1 so the user's raw mic signal is never doubled!
            if self.atomics.apo_direct_b1.load(Ordering::Relaxed)
                && usize::from(self.atomics.apo_excluded_hw_slot.load(Ordering::Relaxed)) == slot
            {
                mask &= !(1 << MixerBusId::B1.index());
            }

            if mask != 0 {
                // Voicepad / Hardware / App strip audio
                let has_strip_audio = self
                    .strip_scratch
                    .iter()
                    .any(|&s| s.abs() > 1e-7);
                if has_strip_audio {
                    for bus_idx in 0..MASTER_BUS_COUNT {
                        if (mask & (1 << bus_idx)) != 0 {
                            let dst = &mut self.master_accum[bus_idx];
                            for i in 0..MIXER_BLOCK_SAMPLES {
                                dst[i] += self.strip_scratch[i];
                            }
                        }
                    }
                }

                // DJ Call Bus (`dj_call_bus`): route exclusively to broadcast/non-A1 buses
                // (`B1`, `B2`, and optionally `A2`/`A3`), NEVER into `A1` monitor headphones!
                if is_internal && (dj_call_peak_l > 1e-7 || dj_call_peak_r > 1e-7) {
                    let call_mask = mask & !(1 << MixerBusId::A1.index());
                    for bus_idx in 0..MASTER_BUS_COUNT {
                        if (call_mask & (1 << bus_idx)) != 0 {
                            let dst = &mut self.master_accum[bus_idx];
                            for i in 0..MIXER_BLOCK_SAMPLES {
                                dst[i] += self.dj_call_scratch[i];
                            }
                        }
                    }
                }
            }
        }

        // 4. Isolated DJ Monitor Phone Bus (`dj_phone_bus`):
        //    - If dedicated headphone device is attached, send strictly to `cue_output`.
        //    - Otherwise mix exclusively into A1 (main headphones) — NEVER into B1, B2, A2, or A3!
        if let Some(cue_prod) = self.cue_output.as_mut() {
            let _ = cue_prod.push_slice(&self.dj_phone_scratch);
        } else if self.atomics.cue_mix_into_a1.load(Ordering::Relaxed) {
            let a1_buf = &mut self.master_accum[MixerBusId::A1.index()];
            for i in 0..MIXER_BLOCK_SAMPLES {
                a1_buf[i] += self.dj_phone_scratch[i];
            }
        }

        // 5. Process all 5 Master Buses (Mono -> 3-Band EQ -> Gain/Mute -> Soft Limiter tanh)
        //    and push to their lock-free WASAPI Render ring buffers (or APO Direct Mic shared mem for B1).
        let apo_b1 = self.atomics.apo_direct_b1.load(Ordering::Relaxed);
        for bus_idx in 0..MASTER_BUS_COUNT {
            let master_atom = &self.atomics.masters[bus_idx];
            let params = master_atom.snapshot_params();
            let buf = &mut self.master_accum[bus_idx];
            let stats = self.master_dsps[bus_idx].process_block(buf, &params);
            master_atom.publish_meter(stats);
            if bus_idx == MixerBusId::A1.index() {
                atomic_max_f32(&self.atomics.a1_footer_peak_l, stats.peak_l);
                atomic_max_f32(&self.atomics.a1_footer_peak_r, stats.peak_r);
            }

            if bus_idx == MixerBusId::B1.index() && apo_b1 {
                if let Some(ref sink) = self.apo_sink {
                    sink.push_stereo_block(buf);
                }
            } else if let Some(prod) = self.master_outputs[bus_idx].as_mut() {
                let _ = prod.push_slice(buf);
            }
        }
    }
}

/// Lock-free read-only peak tap for `GlobalFooter`'s `<CanvasVuMeter />` synced to Master Bus A1.
#[derive(Clone)]
pub struct A1MeterTap {
    atomics: Arc<SharedMixerAtomics>,
}

impl A1MeterTap {
    pub fn take_peaks(&self) -> (f32, f32) {
        self.atomics.take_a1_footer_peaks()
    }
}

/// Manages slot mapping, active WASAPI capture/loopback/render threads, and 45 FPS VU meter channel.
pub struct MixerEngine {
    atomics: Arc<SharedMixerAtomics>,
    cmd_prod: Mutex<HeapProd<MixerRtCommand>>,
    slot_map: RwLock<HashMap<String, usize>>,
    strip_order: RwLock<Vec<String>>,
    capture_handles: Mutex<HashMap<usize, WasapiStreamHandle>>,
    render_handles: Mutex<[Option<WasapiStreamHandle>; MASTER_BUS_COUNT]>,
    cue_render_handle: Mutex<Option<WasapiStreamHandle>>,
    active_master_devices: RwLock<[Option<(String, String)>; MASTER_BUS_COUNT]>,
    meter_channel: Arc<Mutex<Option<Channel<MixerMeterFrame>>>>,
    stop_flag: Arc<AtomicBool>,
}

impl MixerEngine {
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        initial_mixer: &MixerConfig,
        initial_apo: &ApoConfig,
        initial_dj: &DjConfig,
        fallback_a1_device: Option<&str>,
        voicepad_source: VoicepadRealtimeSource,
        dj_source: DjRealtimeSource,
        dj_controller: Arc<DjController>,
        mut dj_reclaim_cons: HeapCons<Arc<DecodedAudio>>,
        apo_sink: Option<ApoRealtimeSink>,
    ) -> AppResult<Self> {
        let atomics = Arc::new(SharedMixerAtomics::new());
        let (cmd_prod, cmd_cons) = HeapRb::<MixerRtCommand>::new(MIXER_CMD_CAPACITY).split();
        let (reclaim_prod, mut reclaim_cons) =
            HeapRb::<ReclaimEndpoint>::new(MIXER_CMD_CAPACITY).split();

        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_for_dsp = Arc::clone(&stop_flag);
        let atomics_for_dsp = Arc::clone(&atomics);

        // 1. Spawn real-time 48 kHz Mixer DSP thread (5.33 ms drift-free clock)
        thread::Builder::new()
            .name("opensound-mixer-dsp".to_string())
            .spawn(move || {
                #[cfg(target_os = "windows")]
                unsafe {
                    use windows::Win32::Media::timeBeginPeriod;
                    use windows::Win32::System::Threading::{
                        GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
                    };
                    let _ = timeBeginPeriod(1);
                    let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
                }

                let mut kernel = MixerRealtimeKernel::new(
                    cmd_cons,
                    reclaim_prod,
                    atomics_for_dsp,
                    voicepad_source,
                    dj_source,
                    apo_sink,
                );

                let start_instant = Instant::now();
                let mut total_frames: u64 = 0;

                while !stop_for_dsp.load(Ordering::Acquire) {
                    kernel.process_block();
                    total_frames = total_frames.wrapping_add(MIXER_BLOCK_FRAMES as u64);

                    let target_ns = (total_frames * 1_000_000_000) / u64::from(TARGET_SAMPLE_RATE);
                    let deadline = start_instant + Duration::from_nanos(target_ns);
                    let now = Instant::now();

                    if deadline > now {
                        let rem = deadline - now;
                        if rem > Duration::from_micros(1_800) {
                            thread::sleep(rem - Duration::from_micros(1_200));
                        }
                        while Instant::now() < deadline {
                            std::hint::spin_loop();
                        }
                    } else if now.duration_since(deadline) > Duration::from_millis(40) {
                        // System suspended/stalled; re-sync phase gently by skipping missed backlog
                        let elapsed_ns = now.duration_since(start_instant).as_nanos() as u64;
                        total_frames = (elapsed_ns * u64::from(TARGET_SAMPLE_RATE)) / 1_000_000_000;
                    }
                }

                #[cfg(target_os = "windows")]
                unsafe {
                    use windows::Win32::Media::timeEndPeriod;
                    let _ = timeEndPeriod(1);
                }
            })
            .map_err(|e| {
                AppError::Audio(format!("Falha ao iniciar thread DSP do Mixador: {e}"))
            })?;

        let meter_channel: Arc<Mutex<Option<Channel<MixerMeterFrame>>>> =
            Arc::new(Mutex::new(None));
        let strip_order_shared: Arc<RwLock<Vec<String>>> = Arc::new(RwLock::new(Vec::new()));
        let slot_map_shared: Arc<RwLock<HashMap<String, usize>>> =
            Arc::new(RwLock::new(HashMap::new()));

        let engine = Self {
            atomics: Arc::clone(&atomics),
            cmd_prod: Mutex::new(cmd_prod),
            slot_map: RwLock::new(HashMap::new()),
            strip_order: RwLock::new(Vec::new()),
            capture_handles: Mutex::new(HashMap::new()),
            render_handles: Mutex::new([const { None }; MASTER_BUS_COUNT]),
            cue_render_handle: Mutex::new(None),
            active_master_devices: RwLock::new([const { None }; MASTER_BUS_COUNT]),
            meter_channel: Arc::clone(&meter_channel),
            stop_flag: Arc::clone(&stop_flag),
        };

        // Initialize slots & atomics from persisted MixerConfig
        engine.sync_strip_slots_from_config(initial_mixer);
        for master in &initial_mixer.masters {
            engine.atomics.masters[master.id.index()].apply_config(master);
        }

        // Sync shared snapshots for telemetry thread
        if let (Ok(order), Ok(map)) = (engine.strip_order.read(), engine.slot_map.read()) {
            if let Ok(mut o) = strip_order_shared.write() {
                *o = order.clone();
            }
            if let Ok(mut m) = slot_map_shared.write() {
                *m = map.clone();
            }
        }

        // Start saved WASAPI Master Render outputs (A1 defaults to Windows default output if None)
        for master in &initial_mixer.masters {
            let target_dev = if master.id == MixerBusId::A1 {
                master
                    .device_id
                    .clone()
                    .or_else(|| fallback_a1_device.map(ToString::to_string))
                    .or_else(|| Some(DEFAULT_DEVICE_SENTINEL.to_string()))
            } else {
                master.device_id.clone()
            };

            if let Some(dev_id) = target_dev {
                // Best-effort startup attach (if a previously saved USB DAC is unplugged, fall back cleanly)
                if engine.set_master_device(master.id, Some(dev_id)).is_err()
                    && master.id == MixerBusId::A1
                {
                    let _ = engine
                        .set_master_device(MixerBusId::A1, Some(DEFAULT_DEVICE_SENTINEL.to_string()));
                }
            }
        }

        // Start saved WASAPI Hardware Capture inputs (best-effort; disconnected mics fail gracefully)
        for strip in &initial_mixer.strips {
            if strip.kind == StripKind::Hardware {
                if let Some(dev_id) = &strip.device_id {
                    let _ = engine.set_strip_hardware_device(&strip.id, Some(dev_id.clone()));
                }
            }
        }

        // Sync APO Direct Mic Injection echo-exclusion & B1 sink state
        engine.sync_apo_routing(initial_mixer, initial_apo);

        // Attach saved DJ isolated headphone CUE output device if configured
        if let Some(ref cue_dev) = initial_dj.cue_device_id {
            let _ = engine.set_cue_output_device(Some(cue_dev.clone()));
        }

        // 2. Spawn 45 FPS VU meter telemetry & ring-buffer reclamation thread
        let stop_for_tel = Arc::clone(&stop_flag);
        let atomics_for_tel = Arc::clone(&atomics);
        let meter_chan_for_tel = Arc::clone(&meter_channel);

        thread::Builder::new()
            .name("opensound-mixer-meters".to_string())
            .spawn(move || {
                while !stop_for_tel.load(Ordering::Acquire) {
                    thread::sleep(Duration::from_millis(22)); // ~45 FPS

                    // Safely drop replaced ring buffer endpoints off the audio thread
                    while let Some(ep) = reclaim_cons.try_pop() {
                        drop(ep);
                    }

                    // Push VU meter frame to React via Tauri Channel if subscribed
                    let mut clear_channel = false;
                    if let Ok(guard) = meter_chan_for_tel.lock() {
                        if let Some(channel) = guard.as_ref() {
                            let frame = build_meter_frame(&atomics_for_tel);
                            if channel.send(frame).is_err() {
                                clear_channel = true;
                            }
                        }
                    }
                    if clear_channel {
                        if let Ok(mut guard) = meter_chan_for_tel.lock() {
                            *guard = None;
                        }
                    }
                }
            })
            .map_err(|e| {
                AppError::Audio(format!("Falha ao iniciar thread de medidores VU: {e}"))
            })?;

        // 3. Spawn 60 FPS DJ Telemetry Channel & decoded-track reclamation thread
        let stop_for_dj = Arc::clone(&stop_flag);
        let dj_tel_chan = dj_controller.telemetry_channel();
        thread::Builder::new()
            .name("opensound-dj-telemetry".to_string())
            .spawn(move || {
                while !stop_for_dj.load(Ordering::Acquire) {
                    thread::sleep(Duration::from_millis(16)); // ~60 FPS

                    while let Some(buf) = dj_reclaim_cons.try_pop() {
                        drop(buf);
                    }

                    let mut clear_chan = false;
                    if let Ok(guard) = dj_tel_chan.lock() {
                        if let Some(channel) = guard.as_ref() {
                            let frame = dj_controller.atomics.take_frame();
                            if channel.send(frame).is_err() {
                                clear_chan = true;
                            }
                        }
                    }
                    if clear_chan {
                        if let Ok(mut guard) = dj_tel_chan.lock() {
                            *guard = None;
                        }
                    }
                }
            })
            .map_err(|e| {
                AppError::Audio(format!("Falha ao iniciar thread de telemetria DJ: {e}"))
            })?;

        Ok(engine)
    }

    fn send_rt_cmd(&self, cmd: MixerRtCommand) -> AppResult<()> {
        let mut prod = self
            .cmd_prod
            .lock()
            .map_err(|_| AppError::LockPoisoned("mixer_cmd"))?;
        prod.try_push(cmd).map_err(|_| {
            AppError::Audio("Fila de comandos do Mixador temporariamente cheia.".to_string())
        })
    }

    /// Maps strip IDs deterministically to fixed real-time slots (`hw-1..3`, `app-1..6`, `internal-voicepad`).
    pub fn slot_index_for_strip_id(id: &str) -> Option<usize> {
        if id == INTERNAL_STRIP_ID {
            return Some(INTERNAL_STRIP_SLOT);
        }
        if let Some(num) = id.strip_prefix("hw-").and_then(|s| s.parse::<usize>().ok()) {
            if (1..=MAX_HARDWARE_STRIPS).contains(&num) {
                return Some(num - 1);
            }
        }
        if let Some(num) = id
            .strip_prefix("app-")
            .and_then(|s| s.parse::<usize>().ok())
        {
            if (1..=MAX_APP_STRIPS).contains(&num) {
                return Some(MAX_HARDWARE_STRIPS + (num - 1));
            }
        }
        None
    }

    pub fn strip_id_for_slot(slot: usize) -> Option<String> {
        if slot == INTERNAL_STRIP_SLOT {
            Some(INTERNAL_STRIP_ID.to_string())
        } else if slot < MAX_HARDWARE_STRIPS {
            Some(format!("hw-{}", slot + 1))
        } else if slot < MAX_HARDWARE_STRIPS + MAX_APP_STRIPS {
            Some(format!("app-{}", slot - MAX_HARDWARE_STRIPS + 1))
        } else {
            None
        }
    }

    pub fn sync_strip_slots_from_config(&self, cfg: &MixerConfig) {
        // Deactivate unused app slots first
        for strip_atom in self
            .atomics
            .strips
            .iter()
            .skip(MAX_HARDWARE_STRIPS)
            .take(MAX_APP_STRIPS)
        {
            strip_atom.active.store(false, Ordering::Relaxed);
        }

        let mut map = HashMap::new();
        let mut order = Vec::with_capacity(cfg.strips.len());

        for strip in &cfg.strips {
            if let Some(slot) = Self::slot_index_for_strip_id(&strip.id) {
                self.atomics.strips[slot].apply_config(strip);
                map.insert(strip.id.clone(), slot);
                order.push(strip.id.clone());
            }
        }

        if let Ok(mut g) = self.slot_map.write() {
            *g = map;
        }
        if let Ok(mut g) = self.strip_order.write() {
            *g = order;
        }
    }

    pub fn apply_strip_config(&self, strip: &StripConfig) {
        if let Some(slot) = Self::slot_index_for_strip_id(&strip.id) {
            self.atomics.strips[slot].apply_config(strip);
        }
    }

    pub fn apply_master_config(&self, master: &MasterBusConfig) {
        self.atomics.masters[master.id.index()].apply_config(master);
    }

    pub fn deactivate_strip(&self, strip_id: &str) {
        if let Some(slot) = Self::slot_index_for_strip_id(strip_id) {
            self.atomics.strips[slot].active.store(false, Ordering::Relaxed);
            self.atomics.strips[slot].solo.store(false, Ordering::Relaxed);
            let _ = self.send_rt_cmd(MixerRtCommand::DetachStripInput { slot });
            if let Ok(mut handles) = self.capture_handles.lock() {
                handles.remove(&slot);
            }
        }
    }

    /// Assigns (or clears) a WASAPI Hardware Capture input device on a physical strip (`hw-1..3`).
    pub fn set_strip_hardware_device(
        &self,
        strip_id: &str,
        device_id: Option<String>,
    ) -> AppResult<()> {
        let slot = Self::slot_index_for_strip_id(strip_id).ok_or_else(|| {
            AppError::Validation(format!("Strip físico inválido: '{strip_id}'."))
        })?;
        if slot >= MAX_HARDWARE_STRIPS {
            return Err(AppError::Validation(
                "Apenas strips físicos suportam dispositivos de captura WASAPI.".to_string(),
            ));
        }

        // Stop previous capture handle cleanly
        let _ = self.send_rt_cmd(MixerRtCommand::DetachStripInput { slot });
        if let Ok(mut handles) = self.capture_handles.lock() {
            handles.remove(&slot);
        }

        let Some(dev_id) = device_id.filter(|s| !s.trim().is_empty()) else {
            return Ok(());
        };

        let (prod, cons) = HeapRb::<f32>::new(AUDIO_RING_SAMPLES).split();
        let handle = wasapi::spawn_wasapi_capture(dev_id, prod)?;
        self.send_rt_cmd(MixerRtCommand::AttachStripInput { slot, cons })?;

        if let Ok(mut handles) = self.capture_handles.lock() {
            handles.insert(slot, handle);
        }
        Ok(())
    }

    /// Assigns (or clears) a WASAPI Process Loopback capture stream on an App strip (`app-1..6`).
    pub fn set_strip_app_process(&self, strip_id: &str, pid: Option<u32>) -> AppResult<()> {
        let slot = Self::slot_index_for_strip_id(strip_id).ok_or_else(|| {
            AppError::Validation(format!("Strip de aplicativo inválido: '{strip_id}'."))
        })?;
        if !(MAX_HARDWARE_STRIPS..INTERNAL_STRIP_SLOT).contains(&slot) {
            return Err(AppError::Validation(
                "Apenas strips de aplicativo suportam WASAPI Process Loopback.".to_string(),
            ));
        }

        // Stop previous loopback handle cleanly
        let _ = self.send_rt_cmd(MixerRtCommand::DetachStripInput { slot });
        if let Ok(mut handles) = self.capture_handles.lock() {
            handles.remove(&slot);
        }

        let Some(target_pid) = pid else {
            return Ok(());
        };

        if target_pid == 0 || target_pid == std::process::id() {
            return Err(AppError::Validation(
                "Não é possível capturar o processo do próprio OpenSound ou PID 0.".to_string(),
            ));
        }

        let (prod, cons) = HeapRb::<f32>::new(AUDIO_RING_SAMPLES).split();
        let handle = wasapi::spawn_wasapi_process_loopback(target_pid, prod)?;
        self.send_rt_cmd(MixerRtCommand::AttachStripInput { slot, cons })?;

        if let Ok(mut handles) = self.capture_handles.lock() {
            handles.insert(slot, handle);
        }
        Ok(())
    }

    /// Assigns (or clears) a WASAPI Render output device on a Master Bus (`A1..B2`).
    /// Returns `Ok(Some((resolved_id, resolved_name)))` when attached, or `Ok(None)` when detached.
    pub fn set_master_device(
        &self,
        bus_id: MixerBusId,
        device_id: Option<String>,
    ) -> AppResult<Option<(String, String)>> {
        let bus_idx = bus_id.index();

        // Detach old output cleanly
        let _ = self.send_rt_cmd(MixerRtCommand::DetachMasterOutput { bus_idx });
        if bus_id == MixerBusId::B1 {
            self.atomics.apo_direct_b1.store(false, Ordering::Release);
        }
        if let Ok(mut handles) = self.render_handles.lock() {
            handles[bus_idx] = None;
        }
        if let Ok(mut active) = self.active_master_devices.write() {
            active[bus_idx] = None;
        }

        let Some(target_dev) = device_id.filter(|s| !s.trim().is_empty()) else {
            return Ok(None);
        };

        // Phase 3 Block B: Direct Mic Injection (Windows APO) on Bus B1
        if bus_id == MixerBusId::B1 && target_dev == APO_DIRECT_DEVICE_SENTINEL {
            self.atomics.apo_direct_b1.store(true, Ordering::Release);
            let label = "Injeção Direta no Microfone (APO)".to_string();
            if let Ok(mut active) = self.active_master_devices.write() {
                active[bus_idx] = Some((APO_DIRECT_DEVICE_SENTINEL.to_string(), label.clone()));
            }
            return Ok(Some((APO_DIRECT_DEVICE_SENTINEL.to_string(), label)));
        }

        let (prod, cons) = HeapRb::<f32>::new(AUDIO_RING_SAMPLES).split();
        let (handle, resolved_id, resolved_name) =
            wasapi::spawn_wasapi_render(bus_id.as_str(), Some(target_dev), cons)?;

        self.send_rt_cmd(MixerRtCommand::AttachMasterOutput { bus_idx, prod })?;
        if let Ok(mut handles) = self.render_handles.lock() {
            handles[bus_idx] = Some(handle);
        }
        if let Ok(mut active) = self.active_master_devices.write() {
            active[bus_idx] = Some((resolved_id.clone(), resolved_name.clone()));
        }

        Ok(Some((resolved_id, resolved_name)))
    }

    pub fn active_master_device_name(&self, bus_id: MixerBusId) -> Option<String> {
        self.active_master_devices
            .read()
            .ok()
            .and_then(|g| g[bus_id.index()].as_ref().map(|(_, name)| name.clone()))
    }

    pub fn take_a1_footer_peaks(&self) -> (f32, f32) {
        self.atomics.take_a1_footer_peaks()
    }

    pub fn a1_meter_tap(&self) -> A1MeterTap {
        A1MeterTap {
            atomics: Arc::clone(&self.atomics),
        }
    }

    pub fn set_a1_master_gain_and_mute(&self, gain_db: f32, muted: bool) {
        let a1 = &self.atomics.masters[MixerBusId::A1.index()];
        a1.gain_db
            .store(gain_db.clamp(-60.0, 12.0), Ordering::Relaxed);
        a1.muted.store(muted, Ordering::Relaxed);
    }

    pub fn set_apo_sink(&self, sink: Option<ApoRealtimeSink>) {
        let _ = self.send_rt_cmd(MixerRtCommand::AttachApoSink { sink });
    }

    /// Cleanly detaches and stops all live WASAPI capture, loopback, render, and CUE streams
    /// before `Audiosrv` restarts so Windows never blocks service shutdown on open client handles.
    pub fn suspend_all_wasapi_streams(&self) {
        for slot in 0..INTERNAL_STRIP_SLOT {
            let _ = self.send_rt_cmd(MixerRtCommand::DetachStripInput { slot });
        }
        for bus_idx in 0..MASTER_BUS_COUNT {
            let _ = self.send_rt_cmd(MixerRtCommand::DetachMasterOutput { bus_idx });
        }
        let _ = self.send_rt_cmd(MixerRtCommand::DetachCueOutput);

        if let Ok(mut caps) = self.capture_handles.lock() {
            caps.clear();
        }
        if let Ok(mut renders) = self.render_handles.lock() {
            for slot in renders.iter_mut() {
                *slot = None;
            }
        }
        if let Ok(mut cue) = self.cue_render_handle.lock() {
            *cue = None;
        }
    }

    /// Signals every running WASAPI thread to drop and recreate its `IAudioClient` immediately.
    pub fn trigger_reconnect_all_streams(&self) {
        if let Ok(caps) = self.capture_handles.lock() {
            for handle in caps.values() {
                handle.trigger_reconnect();
            }
        }
        if let Ok(renders) = self.render_handles.lock() {
            for handle in renders.iter().flatten() {
                handle.trigger_reconnect();
            }
        }
        if let Ok(cue) = self.cue_render_handle.lock() {
            if let Some(handle) = cue.as_ref() {
                handle.trigger_reconnect();
            }
        }
    }

    /// Reopens all configured WASAPI Render (`A1..B2`, `CUE`), Hardware Capture (`hw-1..3`),
    /// and Process Loopback (`app-1..6`) streams after `Audiosrv` restarts, retrying briefly
    /// while Windows Audio Service brings endpoints back online.
    pub fn reinitialize_all_audio_streams(
        &self,
        mixer_cfg: &MixerConfig,
        apo_cfg: &ApoConfig,
        dj_cfg: &DjConfig,
        fallback_a1_device: Option<&str>,
    ) {
        self.suspend_all_wasapi_streams();

        // Wait briefly until WASAPI enumerator responds after Audiosrv restart (up to ~2.5s)
        for attempt in 0..10 {
            if let Ok(snap) = wasapi::list_mixer_devices() {
                if !snap.render_devices.is_empty() {
                    break;
                }
            }
            if attempt < 9 {
                thread::sleep(Duration::from_millis(250));
            }
        }

        // 1. Re-attach Master Buses (A1..B2)
        for master in &mixer_cfg.masters {
            self.atomics.masters[master.id.index()].apply_config(master);
            let target_dev = if master.id == MixerBusId::A1 {
                master
                    .device_id
                    .clone()
                    .or_else(|| fallback_a1_device.map(ToString::to_string))
                    .or_else(|| Some(DEFAULT_DEVICE_SENTINEL.to_string()))
            } else {
                master.device_id.clone()
            };

            if let Some(dev_id) = target_dev {
                let mut attached = false;
                for retry in 0..4 {
                    if self.set_master_device(master.id, Some(dev_id.clone())).is_ok() {
                        attached = true;
                        break;
                    }
                    if retry < 3 {
                        thread::sleep(Duration::from_millis(250));
                    }
                }
                if !attached && master.id == MixerBusId::A1 {
                    let _ = self
                        .set_master_device(MixerBusId::A1, Some(DEFAULT_DEVICE_SENTINEL.to_string()));
                }
            }
        }

        // 2. Re-attach Hardware Capture inputs (e.g. Microfone 1) & App Loopbacks
        for strip in &mixer_cfg.strips {
            if strip.kind == StripKind::Hardware {
                if let Some(ref dev_id) = strip.device_id {
                    for retry in 0..4 {
                        if self
                            .set_strip_hardware_device(&strip.id, Some(dev_id.clone()))
                            .is_ok()
                        {
                            break;
                        }
                        if retry < 3 {
                            thread::sleep(Duration::from_millis(250));
                        }
                    }
                }
            } else if strip.kind == StripKind::App {
                if let Some(pid) = strip.app_pid {
                    let _ = self.set_strip_app_process(&strip.id, Some(pid));
                }
            }
        }

        // 3. Re-sync APO Direct Mic Injection routing & echo exclusion
        self.sync_apo_routing(mixer_cfg, apo_cfg);

        // 4. Re-attach isolated DJ headphone CUE device if configured
        if let Some(ref cue_dev) = dj_cfg.cue_device_id {
            let _ = self.set_cue_output_device(Some(cue_dev.clone()));
        }
    }

    /// Registers a Tauri `Channel` to receive ~45 FPS real-time VU meter snapshots.
    pub fn subscribe_meters(&self, channel: Channel<MixerMeterFrame>) -> AppResult<()> {
        let mut guard = self
            .meter_channel
            .lock()
            .map_err(|_| AppError::LockPoisoned("mixer_meter_channel"))?;
        *guard = Some(channel);
        Ok(())
    }

    pub fn unsubscribe_meters(&self) {
        if let Ok(mut guard) = self.meter_channel.lock() {
            *guard = None;
        }
    }

    /// Synchronizes APO Direct Mic Injection flags and automatic echo-exclusion slot for Bus B1.
    pub fn sync_apo_routing(&self, mixer_cfg: &MixerConfig, apo_cfg: &ApoConfig) {
        let b1_is_apo = mixer_cfg
            .masters
            .iter()
            .find(|m| m.id == MixerBusId::B1)
            .and_then(|m| m.device_id.as_deref())
            == Some(APO_DIRECT_DEVICE_SENTINEL);
        let active_apo = apo_cfg.enabled || b1_is_apo;
        self.atomics
            .apo_direct_b1
            .store(active_apo, Ordering::Release);

        // In MixAdditive mode, automatically exclude the hardware strip capturing the same mic
        // from B1 so the raw mic voice is never injected back on top of itself (zero echo!).
        let mut excluded_slot = u8::MAX;
        if active_apo && apo_cfg.mode == ApoInjectionMode::MixAdditive {
            if let Some(ref target_id) = apo_cfg.target_endpoint_id {
                for strip in &mixer_cfg.strips {
                    if strip.kind == StripKind::Hardware {
                        if let Some(ref strip_dev) = strip.device_id {
                            if strip_dev.eq_ignore_ascii_case(target_id)
                                || strip_dev == DEFAULT_DEVICE_SENTINEL
                            {
                                if let Some(slot) = Self::slot_index_for_strip_id(&strip.id) {
                                    excluded_slot = slot as u8;
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }
        self.atomics
            .apo_excluded_hw_slot
            .store(excluded_slot, Ordering::Release);
    }

    /// Configures the isolated DJ PFL headphone output (`None` or `"a1"` routes safely into A1 only,
    /// NEVER leaking to B1/B2; any specific WASAPI render device ID opens a dedicated headphone stream).
    pub fn set_cue_output_device(
        &self,
        device_id: Option<String>,
    ) -> AppResult<Option<(String, String)>> {
        let _ = self.send_rt_cmd(MixerRtCommand::DetachCueOutput);
        if let Ok(mut guard) = self.cue_render_handle.lock() {
            *guard = None;
        }

        let clean = device_id.filter(|s| !s.trim().is_empty() && s != "a1");
        let Some(target_dev) = clean else {
            self.atomics.cue_mix_into_a1.store(true, Ordering::Release);
            return Ok(None);
        };

        let (prod, cons) = HeapRb::<f32>::new(AUDIO_RING_SAMPLES).split();
        let (handle, resolved_id, resolved_name) =
            wasapi::spawn_wasapi_render("DJ-CUE", Some(target_dev), cons)?;

        self.atomics.cue_mix_into_a1.store(false, Ordering::Release);
        self.send_rt_cmd(MixerRtCommand::AttachCueOutput { prod })?;
        if let Ok(mut guard) = self.cue_render_handle.lock() {
            *guard = Some(handle);
        }
        Ok(Some((resolved_id, resolved_name)))
    }
}

impl Drop for MixerEngine {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        if let Ok(mut caps) = self.capture_handles.lock() {
            caps.clear();
        }
        if let Ok(mut renders) = self.render_handles.lock() {
            for slot in renders.iter_mut() {
                *slot = None;
            }
        }
        if let Ok(mut cue) = self.cue_render_handle.lock() {
            *cue = None;
        }
    }
}

fn build_meter_frame(atomics: &SharedMixerAtomics) -> MixerMeterFrame {
    let mut strips = Vec::with_capacity(MAX_TOTAL_STRIPS);
    for (slot, strip_atom) in atomics.strips.iter().enumerate() {
        if strip_atom.active.load(Ordering::Relaxed) {
            if let Some(id) = MixerEngine::strip_id_for_slot(slot) {
                strips.push(strip_atom.take_meter(id));
            }
        }
    }

    let mut masters = Vec::with_capacity(MASTER_BUS_COUNT);
    for bus_id in MixerBusId::ALL {
        masters.push(
            atomics.masters[bus_id.index()].take_meter(bus_id.as_str().to_string()),
        );
    }

    MixerMeterFrame { strips, masters }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::dj::DjRtCommand;
    use crate::audio::engine::VoicepadTestHarness;
    use crate::models::DeckId;

    #[test]
    fn mixer_kernel_routes_dj_call_phone_without_bleed_and_scales_sfx_independently() {
        let dj_cfg = DjConfig {
            cue_volume: 1.0,
            ..Default::default()
        };
        let (dj_ctrl, dj_src, _dj_rec) = DjController::create(&dj_cfg);
        let vp_harness = VoicepadTestHarness::new(0.0);
        let vp_source = vp_harness.source;
        let mut vp_ctrl = vp_harness.ctrl;

        let atomics = Arc::new(SharedMixerAtomics::new());
        let mixer_cfg = MixerConfig::default();
        // Default Internal Strip has BOTH `a1: true` AND `b1: true`!
        for strip in &mixer_cfg.strips {
            if let Some(slot) = MixerEngine::slot_index_for_strip_id(&strip.id) {
                atomics.strips[slot].apply_config(strip);
            }
        }
        for master in &mixer_cfg.masters {
            atomics.masters[master.id.index()].apply_config(master);
        }

        let (_cmd_prod, cmd_cons) = HeapRb::<MixerRtCommand>::new(16).split();
        let (rec_prod, _rec_cons) = HeapRb::<ReclaimEndpoint>::new(16).split();

        // Trigger constant +0.25 SFX on Voicepad
        vp_ctrl.trigger_constant_sfx(0.25, 48_000);

        // Load Deck A (+0.30, CALL=ON, FONE=OFF) and Deck B (-0.40, CALL=OFF, FONE=ON)
        let track_a = Arc::new(DecodedAudio {
            samples: vec![0.30; 48_000 * TARGET_CHANNELS],
            sample_rate: TARGET_SAMPLE_RATE,
            channels: TARGET_CHANNELS,
            duration_ms: 1000,
        });
        let track_b = Arc::new(DecodedAudio {
            samples: vec![-0.40; 48_000 * TARGET_CHANNELS],
            sample_rate: TARGET_SAMPLE_RATE,
            channels: TARGET_CHANNELS,
            duration_ms: 1000,
        });
        dj_ctrl
            .send(DjRtCommand::LoadTrack {
                deck: DeckId::A,
                audio: track_a,
                base_bpm: 120.0,
            })
            .unwrap();
        dj_ctrl
            .send(DjRtCommand::LoadTrack {
                deck: DeckId::B,
                audio: track_b,
                base_bpm: 120.0,
            })
            .unwrap();
        dj_ctrl.atomics.decks[0]
            .call_enabled
            .store(true, Ordering::Relaxed);
        dj_ctrl.atomics.decks[0]
            .phone_enabled
            .store(false, Ordering::Relaxed);
        dj_ctrl.atomics.decks[1]
            .call_enabled
            .store(false, Ordering::Relaxed);
        dj_ctrl.atomics.decks[1]
            .phone_enabled
            .store(true, Ordering::Relaxed);
        dj_ctrl.set_crossfader(-1.0); // Full Deck A on crossfader
        dj_ctrl
            .send(DjRtCommand::SetPlaying {
                deck: DeckId::A,
                playing: true,
            })
            .unwrap();
        dj_ctrl
            .send(DjRtCommand::SetPlaying {
                deck: DeckId::B,
                playing: true,
            })
            .unwrap();

        let mut kernel = MixerRealtimeKernel::new(
            cmd_cons,
            rec_prod,
            Arc::clone(&atomics),
            vp_source,
            dj_src,
            None,
        );

        // Settle ramps with SFX at 0.0 dB
        for _ in 0..5 {
            kernel.process_block();
        }
        let a1_with_sfx = kernel.master_accum[MixerBusId::A1.index()][510];
        let b1_with_sfx = kernel.master_accum[MixerBusId::B1.index()][510];

        // B1 should be Deck A (+0.30) + Voicepad SFX (+0.25) = +0.55 (NO Deck B!)
        assert!(
            (b1_with_sfx - 0.55).abs() < 0.03,
            "Expected B1 = Deck A (+0.30) + SFX (+0.25) ≈ +0.55, got {b1_with_sfx}"
        );
        // A1 should be Deck B (-0.40) + Voicepad SFX (+0.25) = -0.15 (NO Deck A!)
        assert!(
            (a1_with_sfx - (-0.15)).abs() < 0.03,
            "Expected A1 = Deck B (-0.40) + SFX (+0.25) ≈ -0.15, got {a1_with_sfx}"
        );

        // Now mute ONLY Voicepad SFX (-60 dB): Decks A and B must remain completely unaffected!
        vp_ctrl.set_sfx_gain_db(-60.0);
        for _ in 0..4 {
            kernel.process_block();
        }
        let a1_sfx_muted = kernel.master_accum[MixerBusId::A1.index()][510];
        let b1_sfx_muted = kernel.master_accum[MixerBusId::B1.index()][510];

        assert!(
            (b1_sfx_muted - 0.30).abs() < 0.02,
            "Expected B1 = Deck A (+0.30) only when SFX muted, got {b1_sfx_muted}"
        );
        assert!(
            (a1_sfx_muted - (-0.40)).abs() < 0.02,
            "Expected A1 = Deck B (-0.40) only when SFX muted, got {a1_sfx_muted}"
        );
    }
}
