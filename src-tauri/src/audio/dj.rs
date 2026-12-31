use std::f32::consts::TAU;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use atomic_float::AtomicF32;
use ringbuf::traits::{Consumer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use tauri::ipc::Channel;

use crate::audio::decoder::DecodedAudio;
use crate::audio::dj_dsp::{
    compute_smart_sync_pitch_percent, crossfader_gains, sample_hermite_stereo, DjBipolarFilter,
    DjFxRack, DjThreeBandIsolator, ScratchAntiAliasFilter, WsolaKeyLock,
};
use crate::audio::dsp::{
    db_to_linear, ramp_frames, soft_limit, GainRamp, TARGET_CHANNELS, TARGET_SAMPLE_RATE,
};
use crate::error::{AppError, AppResult};
use crate::models::{
    CrossfaderCurve, DeckId, DjConfig, DjDeckTelemetry, DjFxTarget, DjFxType, DjTelemetryFrame,
};

const DJ_CMD_CAPACITY: usize = 512;
const XFADE_FRAMES: usize = 144; // 3.0 ms anti-click micro-crossfade @ 48 kHz
const ROUTING_RAMP_MS: f32 = 3.0; // 3.0 ms anti-click ramp for FONE / CALL / PFL switching
const BEAT_CUT_RAMP_MS: f32 = 2.0; // 2.0 ms crisp anti-click transform cut
const PLATTER_RAD_PER_SEC_NOMINAL: f32 = TAU * (33.3333 / 60.0); // Authentic 33 1/3 RPM vinyl (1 rev = 1.8 s)

// Turntable Spring-Damper Scratch Physics (48 kHz, critically damped zeta ≈ 0.72)
const SCRATCH_TRACKING_SAMPLES: f64 = 600.0; // 12.5 ms tracking horizon @ 48 kHz
const SCRATCH_MAX_VELOCITY: f64 = 8.0; // Clamp desired scratch velocity in [-8.0, +8.0]
const SCRATCH_VEL_SMOOTH_TAU_SECS: f64 = 0.006; // 6.0 ms 1-pole velocity smoothing
const SCRATCH_DEADZONE_VEL: f64 = 0.03; // Stop-on-hand silence deadzone threshold
const SCRATCH_DEADZONE_RAMP_MS: f32 = 4.0; // 4.0 ms fade to/from silence on stationary platter
const SLIPMAT_RELEASE_TAU_SECS: f64 = 0.015; // ~40 ms natural slipmat spin-up / spin-down

/// Lock-free commands dispatched from Tauri/MIDI/Keyboard into the real-time DJ audio engine.
pub enum DjRtCommand {
    LoadTrack {
        deck: DeckId,
        audio: Arc<DecodedAudio>,
        base_bpm: f32,
    },
    UnloadTrack {
        deck: DeckId,
    },
    SetPlaying {
        deck: DeckId,
        playing: bool,
    },
    SeekMs {
        deck: DeckId,
        position_ms: u64,
    },
    JumpHotCueMs {
        deck: DeckId,
        position_ms: u64,
    },
    SetBaseBpm {
        deck: DeckId,
        bpm: f32,
    },
    ScaleBaseBpm {
        deck: DeckId,
        factor: f32,
    },
    PlatterTouch {
        deck: DeckId,
        active: bool,
    },
    PlatterDelta {
        deck: DeckId,
        delta_samples: f64,
    },
    JogTouch {
        deck: DeckId,
        active: bool,
    },
    JogVelocity {
        deck: DeckId,
        velocity: f32,
    },
    JogNudge {
        deck: DeckId,
        delta: f32,
    },
    TriggerBackspin {
        deck: DeckId,
    },
    SetVinylBrake {
        deck: DeckId,
        active: bool,
        duration_ms: f32,
    },
    SetReverse {
        deck: DeckId,
        active: bool,
    },
    SetBeatCut {
        deck: DeckId,
        active: bool,
    },
    SetBeatRoll {
        deck: DeckId,
        active: bool,
        beats: f32,
    },
    SetAutoLoop {
        deck: DeckId,
        beats: f32,
    },
    ScaleLoop {
        deck: DeckId,
        factor: f32,
    },
    ClearLoop {
        deck: DeckId,
    },
    SyncDeck {
        deck: DeckId,
    },
    TriggerEchoOut {
        deck: DeckId,
    },
    StopAll,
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

/// Lock-free atomic parameters & telemetry for a single DJ deck.
pub struct DeckAtomicState {
    // Control parameters (UI/MIDI -> RT)
    pub gain_db: AtomicF32,
    pub pitch_percent: AtomicF32, // -50.0 ..= +50.0
    pub eq_low_db: AtomicF32,
    pub eq_mid_db: AtomicF32,
    pub eq_high_db: AtomicF32,
    pub kill_low: AtomicBool,
    pub kill_mid: AtomicBool,
    pub kill_high: AtomicBool,
    pub filter: AtomicF32, // -1.0 ..= +1.0
    pub slip_enabled: AtomicBool,
    pub key_lock: AtomicBool,
    pub cue_enabled: AtomicBool,
    pub phone_enabled: AtomicBool,
    pub call_enabled: AtomicBool,

    // Live telemetry (RT -> 60 FPS Channel)
    pub loaded: AtomicBool,
    pub playing: AtomicBool,
    pub platter_touched: AtomicBool,
    pub position_ms: AtomicU64,
    pub slip_position_ms: AtomicU64,
    pub duration_ms: AtomicU64,
    pub base_bpm: AtomicF32,
    pub effective_bpm: AtomicF32,
    pub speed: AtomicF32,
    pub platter_angle_rad: AtomicF32,
    pub slip_active: AtomicBool,
    pub loop_active: AtomicBool,
    pub loop_start_ms: AtomicU64,
    pub loop_end_ms: AtomicU64,
    pub loop_beats: AtomicF32,
    pub roll_active: AtomicBool,
    pub beat_cut_active: AtomicBool,
    pub reverse_active: AtomicBool,
    pub echo_out_active: AtomicBool,
    pub peak_l: AtomicF32,
    pub peak_r: AtomicF32,
}

impl DeckAtomicState {
    fn new() -> Self {
        Self {
            gain_db: AtomicF32::new(0.0),
            pitch_percent: AtomicF32::new(0.0),
            eq_low_db: AtomicF32::new(0.0),
            eq_mid_db: AtomicF32::new(0.0),
            eq_high_db: AtomicF32::new(0.0),
            kill_low: AtomicBool::new(false),
            kill_mid: AtomicBool::new(false),
            kill_high: AtomicBool::new(false),
            filter: AtomicF32::new(0.0),
            slip_enabled: AtomicBool::new(false),
            key_lock: AtomicBool::new(false),
            cue_enabled: AtomicBool::new(false),
            phone_enabled: AtomicBool::new(true),
            call_enabled: AtomicBool::new(true),
            loaded: AtomicBool::new(false),
            playing: AtomicBool::new(false),
            platter_touched: AtomicBool::new(false),
            position_ms: AtomicU64::new(0),
            slip_position_ms: AtomicU64::new(0),
            duration_ms: AtomicU64::new(0),
            base_bpm: AtomicF32::new(120.0),
            effective_bpm: AtomicF32::new(120.0),
            speed: AtomicF32::new(0.0),
            platter_angle_rad: AtomicF32::new(0.0),
            slip_active: AtomicBool::new(false),
            loop_active: AtomicBool::new(false),
            loop_start_ms: AtomicU64::new(0),
            loop_end_ms: AtomicU64::new(0),
            loop_beats: AtomicF32::new(4.0),
            roll_active: AtomicBool::new(false),
            beat_cut_active: AtomicBool::new(false),
            reverse_active: AtomicBool::new(false),
            echo_out_active: AtomicBool::new(false),
            peak_l: AtomicF32::new(0.0),
            peak_r: AtomicF32::new(0.0),
        }
    }

    fn take_telemetry(&self) -> DjDeckTelemetry {
        let phone_enabled = self.phone_enabled.load(Ordering::Relaxed);
        let call_enabled = self.call_enabled.load(Ordering::Relaxed);
        DjDeckTelemetry {
            loaded: self.loaded.load(Ordering::Relaxed),
            playing: self.playing.load(Ordering::Relaxed),
            position_ms: self.position_ms.load(Ordering::Relaxed),
            slip_position_ms: self.slip_position_ms.load(Ordering::Relaxed),
            duration_ms: self.duration_ms.load(Ordering::Relaxed),
            effective_bpm: self.effective_bpm.load(Ordering::Relaxed),
            base_bpm: self.base_bpm.load(Ordering::Relaxed),
            pitch_percent: self.pitch_percent.load(Ordering::Relaxed),
            speed: self.speed.load(Ordering::Relaxed),
            platter_angle_rad: self.platter_angle_rad.load(Ordering::Relaxed),
            slip_enabled: self.slip_enabled.load(Ordering::Relaxed),
            slip_active: self.slip_active.load(Ordering::Relaxed),
            key_lock: self.key_lock.load(Ordering::Relaxed),
            cue_enabled: phone_enabled && !call_enabled,
            phone_enabled,
            call_enabled,
            platter_touched: self.platter_touched.load(Ordering::Relaxed),
            loop_active: self.loop_active.load(Ordering::Relaxed),
            loop_start_ms: self.loop_start_ms.load(Ordering::Relaxed),
            loop_end_ms: self.loop_end_ms.load(Ordering::Relaxed),
            loop_beats: self.loop_beats.load(Ordering::Relaxed),
            roll_active: self.roll_active.load(Ordering::Relaxed),
            beat_cut_active: self.beat_cut_active.load(Ordering::Relaxed),
            reverse_active: self.reverse_active.load(Ordering::Relaxed),
            echo_out_active: self.echo_out_active.load(Ordering::Relaxed),
            peak_l: self.peak_l.swap(0.0, Ordering::Relaxed),
            peak_r: self.peak_r.swap(0.0, Ordering::Relaxed),
        }
    }
}

pub struct SharedDjAtomics {
    pub decks: [DeckAtomicState; 2],
    pub crossfader: AtomicF32,       // -1.0 ..= +1.0
    pub crossfader_curve: AtomicU8,  // 0 = Smooth, 1 = ScratchCut
    pub cue_mix: AtomicF32,          // 0.0 = 100% CUE, 1.0 = 100% Master
    pub cue_volume: AtomicF32,       // 0.0 ..= 1.5
    pub fx_type: AtomicU8,           // 0 = Echo, 1 = Reverb, 2 = Flanger, 3 = Gater
    pub fx_target: AtomicU8,         // 0 = DeckA, 1 = DeckB, 2 = Master
    pub fx_enabled: AtomicBool,
    pub fx_dry_wet: AtomicF32,       // 0.0 ..= 1.0
    pub fx_beat_div: AtomicF32,      // 0.25, 0.5, 0.75, 1.0
    pub master_peak_l: AtomicF32,
    pub master_peak_r: AtomicF32,
    pub cue_peak_l: AtomicF32,
    pub cue_peak_r: AtomicF32,
}

impl SharedDjAtomics {
    fn new(cfg: &DjConfig) -> Self {
        Self {
            decks: [DeckAtomicState::new(), DeckAtomicState::new()],
            crossfader: AtomicF32::new(0.0),
            crossfader_curve: AtomicU8::new(match cfg.crossfader_curve {
                CrossfaderCurve::Smooth => 0,
                CrossfaderCurve::ScratchCut => 1,
            }),
            cue_mix: AtomicF32::new(cfg.cue_mix.clamp(0.0, 1.0)),
            cue_volume: AtomicF32::new(cfg.cue_volume.clamp(0.0, 1.5)),
            fx_type: AtomicU8::new(0),
            fx_target: AtomicU8::new(2),
            fx_enabled: AtomicBool::new(false),
            fx_dry_wet: AtomicF32::new(0.35),
            fx_beat_div: AtomicF32::new(0.5),
            master_peak_l: AtomicF32::new(0.0),
            master_peak_r: AtomicF32::new(0.0),
            cue_peak_l: AtomicF32::new(0.0),
            cue_peak_r: AtomicF32::new(0.0),
        }
    }

    pub fn take_frame(&self) -> DjTelemetryFrame {
        DjTelemetryFrame {
            deck_a: self.decks[0].take_telemetry(),
            deck_b: self.decks[1].take_telemetry(),
            crossfader: self.crossfader.load(Ordering::Relaxed),
            master_peak_l: self.master_peak_l.swap(0.0, Ordering::Relaxed),
            master_peak_r: self.master_peak_r.swap(0.0, Ordering::Relaxed),
            cue_peak_l: self.cue_peak_l.swap(0.0, Ordering::Relaxed),
            cue_peak_r: self.cue_peak_r.swap(0.0, Ordering::Relaxed),
        }
    }
}

/// Real-time single DJ deck state owned strictly by the audio thread (zero locks/allocs).
struct RealtimeDeck {
    audio: Option<Arc<DecodedAudio>>,
    base_bpm: f32,
    playing: bool,
    playhead: f64,
    slip_playhead: f64,
    platter_angle: f32,

    // Authentic turntable spring-damper vinyl physics
    platter_touched: bool,
    scratch_target_pos: f64,
    current_velocity: f64,
    scratch_releasing: bool,
    vel_smooth_coeff: f64,
    slipmat_release_coeff: f64,
    scratch_deadzone_ramp: GainRamp,
    deadzone_ramp_len: usize,
    scratch_aa: ScratchAntiAliasFilter,

    nudge_offset: f32,
    backspin_active: bool,
    backspin_velocity: f32,
    brake_active: bool,
    brake_speed: f32,
    brake_decel_per_frame: f32,
    reverse_active: bool,

    // Looping & Beat Roll
    loop_active: bool,
    loop_start: f64,
    loop_end: f64,
    loop_beats: f32,
    roll_active: bool,
    roll_start: f64,
    roll_end: f64,
    roll_beats: f32,

    // Beat Cut & Echo Out
    beat_cut_active: bool,
    echo_out_active: bool,
    echo_out_ramp: GainRamp,

    // 3 ms micro-crossfade state for click-free jumps (Hot Cue / Slip / Loop Wrap)
    xfade_from_pos: f64,
    xfade_remaining: usize,

    // Smooth gain ramps & per-deck DSP (pre-fader output so PFL ignores fader & crossfader)
    transport_ramp: GainRamp,
    cut_ramp: GainRamp,
    eq: DjThreeBandIsolator,
    filter: DjBipolarFilter,
    wsola: WsolaKeyLock,
    ramp_len: usize,
    cut_ramp_len: usize,
}

impl RealtimeDeck {
    fn new() -> Self {
        let sr = f64::from(TARGET_SAMPLE_RATE);
        let vel_smooth_coeff = 1.0 - (-1.0 / (SCRATCH_VEL_SMOOTH_TAU_SECS * sr)).exp();
        let slipmat_release_coeff = 1.0 - (-1.0 / (SLIPMAT_RELEASE_TAU_SECS * sr)).exp();
        Self {
            audio: None,
            base_bpm: 120.0,
            playing: false,
            playhead: 0.0,
            slip_playhead: 0.0,
            platter_angle: 0.0,
            platter_touched: false,
            scratch_target_pos: 0.0,
            current_velocity: 0.0,
            scratch_releasing: false,
            vel_smooth_coeff,
            slipmat_release_coeff,
            scratch_deadzone_ramp: GainRamp::new(1.0),
            deadzone_ramp_len: ramp_frames(TARGET_SAMPLE_RATE, SCRATCH_DEADZONE_RAMP_MS),
            scratch_aa: ScratchAntiAliasFilter::new(TARGET_SAMPLE_RATE),
            nudge_offset: 0.0,
            backspin_active: false,
            backspin_velocity: 0.0,
            brake_active: false,
            brake_speed: 1.0,
            brake_decel_per_frame: 0.0,
            reverse_active: false,
            loop_active: false,
            loop_start: 0.0,
            loop_end: 0.0,
            loop_beats: 4.0,
            roll_active: false,
            roll_start: 0.0,
            roll_end: 0.0,
            roll_beats: 0.125,
            beat_cut_active: false,
            echo_out_active: false,
            echo_out_ramp: GainRamp::new(1.0),
            xfade_from_pos: 0.0,
            xfade_remaining: 0,
            transport_ramp: GainRamp::new(0.0),
            cut_ramp: GainRamp::new(1.0),
            eq: DjThreeBandIsolator::new(TARGET_SAMPLE_RATE),
            filter: DjBipolarFilter::new(TARGET_SAMPLE_RATE),
            wsola: WsolaKeyLock::new(),
            ramp_len: ramp_frames(TARGET_SAMPLE_RATE, 3.0),
            cut_ramp_len: ramp_frames(TARGET_SAMPLE_RATE, BEAT_CUT_RAMP_MS),
        }
    }

    #[inline]
    fn frames_per_beat(&self) -> f64 {
        let bpm = self.base_bpm.clamp(35.0, 300.0) as f64;
        (f64::from(TARGET_SAMPLE_RATE) * 60.0) / bpm
    }

    /// Updates `base_bpm` without altering current pitch/playback velocity, immediately
    /// recalculating active Auto-Loop and Beat Roll boundaries to match the new beat grid.
    fn set_base_bpm(&mut self, bpm: f32) {
        if !bpm.is_finite() || bpm <= 0.0 {
            return;
        }
        self.base_bpm = (bpm.clamp(35.0, 300.0) * 10.0).round() / 10.0;
        let fpb = self.frames_per_beat();

        if self.loop_active {
            let len = (fpb * f64::from(self.loop_beats.clamp(0.125, 32.0))).max(256.0);
            self.loop_end = self.loop_start + len;
            if self.playhead >= self.loop_end {
                let offset = (self.playhead - self.loop_start).rem_euclid(len);
                self.jump_with_xfade(self.loop_start + offset);
            }
        }

        if self.roll_active {
            let len = (fpb * f64::from(self.roll_beats.clamp(0.03125, 4.0))).max(256.0);
            self.roll_end = self.roll_start + len;
            if self.playhead >= self.roll_end {
                let offset = (self.playhead - self.roll_start).rem_euclid(len);
                self.jump_with_xfade(self.roll_start + offset);
            }
        }
    }

    #[inline]
    fn is_slip_diverged(&self) -> bool {
        self.platter_touched
            || self.roll_active
            || self.loop_active
            || self.reverse_active
            || self.backspin_active
            || self.brake_active
    }

    #[inline]
    fn handle_platter_touch(&mut self, active: bool, slip_enabled: bool) {
        if active {
            self.platter_touched = true;
            self.scratch_releasing = false;
            self.scratch_target_pos = self.playhead;
            self.backspin_active = false;
            self.backspin_velocity = 0.0;
            self.brake_active = false;
            self.wsola.reset();
        } else if self.platter_touched {
            self.platter_touched = false;
            self.scratch_releasing = true;
            self.wsola.reset();
            self.snap_back_to_slip_if_enabled(slip_enabled);
        }
    }

    #[inline]
    fn handle_platter_delta(&mut self, delta_samples: f64) {
        if !delta_samples.is_finite() {
            return;
        }
        let Some(ref audio) = self.audio else {
            return;
        };
        let max_f = audio.frame_count().saturating_sub(1) as f64;
        if !self.platter_touched {
            self.scratch_target_pos = self.playhead;
        }
        self.scratch_target_pos = (self.scratch_target_pos + delta_samples).clamp(0.0, max_f);
    }

    #[inline]
    fn jump_with_xfade(&mut self, target_frame: f64) {
        let Some(ref audio) = self.audio else {
            return;
        };
        let max_f = audio.frame_count().saturating_sub(1) as f64;
        let clamped = target_frame.clamp(0.0, max_f);
        self.xfade_from_pos = self.playhead;
        self.xfade_remaining = XFADE_FRAMES;
        self.playhead = clamped;
        self.scratch_target_pos = clamped;
        self.wsola.reset();
    }

    fn snap_back_to_slip_if_enabled(&mut self, slip_enabled: bool) {
        if slip_enabled && self.playing && !self.is_slip_diverged() {
            let target = self.slip_playhead;
            if (target - self.playhead).abs() > 32.0 {
                self.jump_with_xfade(target);
            }
        }
    }

    /// Renders pre-fader stereo audio for this deck (post-EQ, post-Filter, with turntable physics).
    /// Channel fader gain & crossfader are applied downstream so PFL ("Só Fone") can cleanly monitor
    /// this deck even when the channel fader or crossfader is completely closed.
    fn render_block(
        &mut self,
        out_block: &mut [f32],
        atomics: &DeckAtomicState,
    ) -> (f32, f32) {
        let Some(audio) = self.audio.clone() else {
            out_block.fill(0.0);
            atomics.loaded.store(false, Ordering::Relaxed);
            atomics.playing.store(false, Ordering::Relaxed);
            atomics.platter_touched.store(false, Ordering::Relaxed);
            atomics.speed.store(0.0, Ordering::Relaxed);
            return (0.0, 0.0);
        };

        let total_frames = audio.frame_count();
        if total_frames == 0 {
            out_block.fill(0.0);
            return (0.0, 0.0);
        }

        let pitch_pct = atomics.pitch_percent.load(Ordering::Relaxed).clamp(-50.0, 50.0);
        let pitch_ratio = (1.0 + pitch_pct / 100.0).clamp(0.5, 1.5);
        let slip_enabled = atomics.slip_enabled.load(Ordering::Relaxed);
        let key_lock = atomics.key_lock.load(Ordering::Relaxed);
        let filter_val = atomics.filter.load(Ordering::Relaxed);

        self.eq.update(
            atomics.eq_low_db.load(Ordering::Relaxed),
            atomics.eq_mid_db.load(Ordering::Relaxed),
            atomics.eq_high_db.load(Ordering::Relaxed),
            atomics.kill_low.load(Ordering::Relaxed),
            atomics.kill_mid.load(Ordering::Relaxed),
            atomics.kill_high.load(Ordering::Relaxed),
        );

        self.cut_ramp.set_target(
            if self.beat_cut_active { 0.0 } else { 1.0 },
            self.cut_ramp_len,
        );
        self.echo_out_ramp.set_target(
            if self.echo_out_active { 0.0 } else { 1.0 },
            self.ramp_len * 3,
        );

        let active_motion =
            self.playing || self.platter_touched || self.scratch_releasing || self.backspin_active;
        self.transport_ramp
            .set_target(if active_motion { 1.0 } else { 0.0 }, self.ramp_len);

        let mut peak_l = 0.0_f32;
        let mut peak_r = 0.0_f32;
        let mut last_speed = 0.0_f32;

        for frame in out_block.as_chunks_mut::<TARGET_CHANNELS>().0 {
            // Nominal target playback speed when platter is free
            let target_play_vel = if self.playing {
                self.nudge_offset *= 0.9992;
                let base_dir = if self.reverse_active { -1.0_f64 } else { 1.0_f64 };
                base_dir * f64::from((pitch_ratio + self.nudge_offset).clamp(0.4, 1.6))
            } else {
                0.0_f64
            };

            let is_vinyl_override = self.platter_touched
                || self.scratch_releasing
                || self.backspin_active
                || self.brake_active;

            // Compute instantaneous turntable velocity (continuous & click-free)
            let speed: f64 = if self.platter_touched {
                // Spring-damper controller tracking `scratch_target_pos` (NEVER teleports playhead)
                let error = self.scratch_target_pos - self.playhead;
                let desired_vel = (error / SCRATCH_TRACKING_SAMPLES)
                    .clamp(-SCRATCH_MAX_VELOCITY, SCRATCH_MAX_VELOCITY);
                self.current_velocity +=
                    (desired_vel - self.current_velocity) * self.vel_smooth_coeff;
                self.current_velocity
            } else if self.scratch_releasing {
                // Slipmat spin-up back to target_play_vel (~40 ms) or smooth spin-down to 0.0
                self.current_velocity +=
                    (target_play_vel - self.current_velocity) * self.slipmat_release_coeff;
                if (self.current_velocity - target_play_vel).abs() < 0.005 {
                    self.current_velocity = target_play_vel;
                    self.scratch_releasing = false;
                }
                self.current_velocity
            } else if self.backspin_active {
                let v = f64::from(self.backspin_velocity);
                self.backspin_velocity *= 0.99993; // Natural heavy-platter friction curve (~0.7s)
                if self.backspin_velocity.abs() < 0.25 {
                    self.backspin_active = false;
                    self.backspin_velocity = 0.0;
                    if slip_enabled && self.playing {
                        let target = self.slip_playhead;
                        self.jump_with_xfade(target);
                    }
                }
                self.current_velocity = v;
                v
            } else if self.brake_active {
                if self.brake_speed > 0.0 {
                    self.brake_speed = (self.brake_speed - self.brake_decel_per_frame).max(0.0);
                }
                let v = f64::from(self.brake_speed * pitch_ratio);
                self.current_velocity = v;
                v
            } else {
                self.current_velocity = target_play_vel;
                target_play_vel
            };

            last_speed = speed as f32;

            // Advance parallel Slip Mode ghost playhead whenever playing
            if self.playing {
                if slip_enabled && self.is_slip_diverged() {
                    self.slip_playhead += f64::from(pitch_ratio);
                    if self.slip_playhead >= total_frames as f64 {
                        self.slip_playhead = (total_frames - 1) as f64;
                    }
                } else {
                    self.slip_playhead = self.playhead;
                }
            } else {
                self.slip_playhead = self.playhead;
            }

            // Stop-on-Hand 4 ms deadzone fade: silences stationary platter cleanly (zero DC hum)
            let hand_stopped = (self.platter_touched && speed.abs() < SCRATCH_DEADZONE_VEL)
                || (!self.playing && self.scratch_releasing && speed.abs() < SCRATCH_DEADZONE_VEL);
            self.scratch_deadzone_ramp.set_target(
                if hand_stopped { 0.0 } else { 1.0 },
                self.deadzone_ramp_len,
            );
            let dz_gain = self.scratch_deadzone_ramp.next_value();

            let t_gain = self.transport_ramp.next_value();
            let c_gain = self.cut_ramp.next_value();
            let eo_gain = self.echo_out_ramp.next_value();

            if (t_gain <= 1e-6 || dz_gain <= 1e-6) && speed.abs() <= 1e-5 {
                frame[0] = 0.0;
                frame[1] = 0.0;
                continue;
            }

            // Mandatory WSOLA Key Lock bypass during scratch, release, backspin, brake, or reverse.
            // Authentic "wiki-wiki" scratch requires pure variable-pitch 4-point Cubic Hermite
            // interpolation + dynamic anti-aliasing LPF at high speeds (|v| > 1.4).
            let use_wsola = key_lock
                && !is_vinyl_override
                && !self.reverse_active
                && speed > 0.45
                && (speed - 1.0).abs() > 0.002;

            let (mut s_l, mut s_r) = if use_wsola {
                self.wsola
                    .next_frame(&audio.samples, total_frames, self.playhead)
            } else {
                let (hl, hr) = sample_hermite_stereo(&audio.samples, total_frames, self.playhead);
                self.scratch_aa.process(hl, hr, speed.abs() as f32)
            };

            // 3 ms click-free micro-crossfade on Hot Cue / Slip / Loop jumps
            if self.xfade_remaining > 0 {
                let alpha = 1.0 - (self.xfade_remaining as f32) / (XFADE_FRAMES as f32);
                let (old_l, old_r) =
                    sample_hermite_stereo(&audio.samples, total_frames, self.xfade_from_pos);
                s_l = old_l * (1.0 - alpha) + s_l * alpha;
                s_r = old_r * (1.0 - alpha) + s_r * alpha;
                self.xfade_from_pos =
                    (self.xfade_from_pos + 1.0).clamp(0.0, (total_frames - 1) as f64);
                self.xfade_remaining -= 1;
            }

            // Advance playhead & platter angle in exact 1:1 sync with real velocity
            self.playhead += speed;
            self.platter_angle = (self.platter_angle
                + (speed as f32) * (PLATTER_RAD_PER_SEC_NOMINAL / (TARGET_SAMPLE_RATE as f32)))
                .rem_euclid(TAU);

            if self.roll_active && self.roll_end > self.roll_start + 64.0 {
                if self.playhead >= self.roll_end {
                    let over = self.playhead - self.roll_end;
                    self.jump_with_xfade(self.roll_start + over);
                } else if self.playhead < self.roll_start {
                    self.jump_with_xfade(self.roll_start);
                }
            } else if self.loop_active
                && self.loop_end > self.loop_start + 64.0
                && speed > 0.0
                && !self.platter_touched
                && self.playhead >= self.loop_end
            {
                let over = self.playhead - self.loop_end;
                self.jump_with_xfade(self.loop_start + over);
            }

            // Track end/start boundaries
            if self.playhead < 0.0 {
                self.playhead = 0.0;
                if self.platter_touched {
                    self.current_velocity = 0.0;
                }
                if self.backspin_active {
                    self.backspin_active = false;
                    self.backspin_velocity = 0.0;
                }
            } else if self.playhead >= (total_frames - 1) as f64 {
                self.playhead = (total_frames - 1) as f64;
                if self.platter_touched {
                    self.current_velocity = 0.0;
                } else {
                    self.playing = false;
                    self.scratch_releasing = false;
                    self.loop_active = false;
                    self.roll_active = false;
                }
            }

            // Per-deck pre-fader DSP chain: 3-Band Isolator EQ -> Bipolar Filter -> transport/cut/deadzone
            let (eq_l, eq_r) = self.eq.process(s_l, s_r);
            let (flt_l, flt_r) = self.filter.process(eq_l, eq_r, filter_val);
            let final_gain = t_gain * c_gain * eo_gain * dz_gain;
            let out_l = flt_l * final_gain;
            let out_r = flt_r * final_gain;

            frame[0] = out_l;
            frame[1] = out_r;
            peak_l = peak_l.max(out_l.abs());
            peak_r = peak_r.max(out_r.abs());
        }

        // Publish lock-free telemetry atomics
        let frames_to_ms = |f: f64| -> u64 {
            ((f / f64::from(TARGET_SAMPLE_RATE)) * 1000.0)
                .round()
                .max(0.0) as u64
        };
        atomics.loaded.store(true, Ordering::Relaxed);
        atomics.playing.store(self.playing, Ordering::Relaxed);
        atomics
            .platter_touched
            .store(self.platter_touched, Ordering::Relaxed);
        atomics
            .position_ms
            .store(frames_to_ms(self.playhead).min(audio.duration_ms), Ordering::Relaxed);
        atomics.slip_position_ms.store(
            frames_to_ms(self.slip_playhead).min(audio.duration_ms),
            Ordering::Relaxed,
        );
        atomics.duration_ms.store(audio.duration_ms, Ordering::Relaxed);
        atomics.base_bpm.store(self.base_bpm, Ordering::Relaxed);
        atomics
            .effective_bpm
            .store(self.base_bpm * pitch_ratio, Ordering::Relaxed);
        atomics.speed.store(last_speed, Ordering::Relaxed);
        atomics
            .platter_angle_rad
            .store(self.platter_angle, Ordering::Relaxed);
        atomics
            .slip_active
            .store(slip_enabled && self.playing && self.is_slip_diverged(), Ordering::Relaxed);
        atomics.loop_active.store(self.loop_active, Ordering::Relaxed);
        atomics
            .loop_start_ms
            .store(frames_to_ms(self.loop_start), Ordering::Relaxed);
        atomics
            .loop_end_ms
            .store(frames_to_ms(self.loop_end), Ordering::Relaxed);
        atomics.loop_beats.store(self.loop_beats, Ordering::Relaxed);
        atomics.roll_active.store(self.roll_active, Ordering::Relaxed);
        atomics
            .beat_cut_active
            .store(self.beat_cut_active, Ordering::Relaxed);
        atomics
            .reverse_active
            .store(self.reverse_active, Ordering::Relaxed);
        atomics
            .echo_out_active
            .store(self.echo_out_active, Ordering::Relaxed);
        atomic_max_f32(&atomics.peak_l, peak_l);
        atomic_max_f32(&atomics.peak_r, peak_r);

        (peak_l, peak_r)
    }
}

/// Strictly lock-free, zero-allocation real-time Dual-Deck DJ engine running at 48 kHz stereo
/// directly inside `MixerRealtimeKernel`. Produces TWO mathematically isolated stereo buses:
/// - `dj_call_bus`: On-air broadcast bus (`CALL = ON` decks only -> routed to `B1`/`B2`, NEVER `A1`).
/// - `dj_phone_bus`: DJ monitor bus (`FONE = ON` decks only -> routed strictly to `A1` / Cue headphones, NEVER `B1`/`B2`).
pub struct DjRealtimeSource {
    cmd_cons: HeapCons<DjRtCommand>,
    reclaim_prod: HeapProd<Arc<DecodedAudio>>,
    atomics: Arc<SharedDjAtomics>,
    decks: [RealtimeDeck; 2],
    fx_rack: DjFxRack,
    phone_fx_rack: DjFxRack,
    echo_out_deck: Option<usize>,
    chan_gain_ramps: [GainRamp; 2],
    call_gate_ramps: [GainRamp; 2],
    phone_gate_ramps: [GainRamp; 2],
    phone_pfl_ramps: [GainRamp; 2],
    phone_vol_ramp: GainRamp,
    xfader_ramp_a: GainRamp,
    xfader_ramp_b: GainRamp,
    ramp_len: usize,
    routing_ramp_len: usize,
    deck_a_buf: [f32; 512], // 256 stereo frames pre-allocated
    deck_b_buf: [f32; 512],
    phone_onair_buf: [f32; 512],
    phone_pfl_buf: [f32; 512],
}

impl DjRealtimeSource {
    fn new(
        cmd_cons: HeapCons<DjRtCommand>,
        reclaim_prod: HeapProd<Arc<DecodedAudio>>,
        atomics: Arc<SharedDjAtomics>,
    ) -> Self {
        let init_call_a = if atomics.decks[0].call_enabled.load(Ordering::Relaxed) {
            1.0
        } else {
            0.0
        };
        let init_call_b = if atomics.decks[1].call_enabled.load(Ordering::Relaxed) {
            1.0
        } else {
            0.0
        };
        let init_phone_a = if atomics.decks[0].phone_enabled.load(Ordering::Relaxed) {
            1.0
        } else {
            0.0
        };
        let init_phone_b = if atomics.decks[1].phone_enabled.load(Ordering::Relaxed) {
            1.0
        } else {
            0.0
        };
        let init_cue_vol = atomics.cue_volume.load(Ordering::Relaxed).clamp(0.0, 1.5);
        Self {
            cmd_cons,
            reclaim_prod,
            atomics,
            decks: [RealtimeDeck::new(), RealtimeDeck::new()],
            fx_rack: DjFxRack::new(TARGET_SAMPLE_RATE),
            phone_fx_rack: DjFxRack::new(TARGET_SAMPLE_RATE),
            echo_out_deck: None,
            chan_gain_ramps: [GainRamp::new(1.0), GainRamp::new(1.0)],
            call_gate_ramps: [GainRamp::new(init_call_a), GainRamp::new(init_call_b)],
            phone_gate_ramps: [GainRamp::new(init_phone_a), GainRamp::new(init_phone_b)],
            phone_pfl_ramps: [GainRamp::new(0.0), GainRamp::new(0.0)],
            phone_vol_ramp: GainRamp::new(init_cue_vol),
            xfader_ramp_a: GainRamp::new(0.707),
            xfader_ramp_b: GainRamp::new(0.707),
            ramp_len: ramp_frames(TARGET_SAMPLE_RATE, 2.5),
            routing_ramp_len: ramp_frames(TARGET_SAMPLE_RATE, ROUTING_RAMP_MS),
            deck_a_buf: [0.0; 512],
            deck_b_buf: [0.0; 512],
            phone_onair_buf: [0.0; 512],
            phone_pfl_buf: [0.0; 512],
        }
    }

    #[inline]
    fn reclaim_audio(&mut self, audio: Arc<DecodedAudio>) {
        let _ = self.reclaim_prod.try_push(audio);
    }

    fn drain_commands(&mut self) {
        while let Some(cmd) = self.cmd_cons.try_pop() {
            match cmd {
                DjRtCommand::LoadTrack {
                    deck,
                    audio,
                    base_bpm,
                } => {
                    let idx = deck.index();
                    let d = &mut self.decks[idx];
                    if let Some(old) = d.audio.take() {
                        let _ = self.reclaim_prod.try_push(old);
                    }
                    d.audio = Some(audio);
                    d.base_bpm = (base_bpm.clamp(35.0, 300.0) * 10.0).round() / 10.0;
                    d.playing = false;
                    d.playhead = 0.0;
                    d.scratch_target_pos = 0.0;
                    d.current_velocity = 0.0;
                    d.platter_touched = false;
                    d.scratch_releasing = false;
                    d.scratch_deadzone_ramp = GainRamp::new(1.0);
                    d.scratch_aa.reset();
                    d.slip_playhead = 0.0;
                    d.platter_angle = 0.0;
                    d.loop_active = false;
                    d.roll_active = false;
                    d.reverse_active = false;
                    d.backspin_active = false;
                    d.brake_active = false;
                    d.beat_cut_active = false;
                    d.echo_out_active = false;
                    d.echo_out_ramp = GainRamp::new(1.0);
                    d.wsola.reset();
                    self.atomics.decks[idx]
                        .pitch_percent
                        .store(0.0, Ordering::Relaxed);
                    self.atomics.decks[idx]
                        .base_bpm
                        .store(d.base_bpm, Ordering::Relaxed);
                    self.atomics.decks[idx]
                        .effective_bpm
                        .store(d.base_bpm, Ordering::Relaxed);
                }
                DjRtCommand::UnloadTrack { deck } => {
                    let idx = deck.index();
                    if let Some(old) = self.decks[idx].audio.take() {
                        self.reclaim_audio(old);
                    }
                    self.decks[idx].playing = false;
                    self.decks[idx].playhead = 0.0;
                    self.decks[idx].scratch_target_pos = 0.0;
                    self.decks[idx].current_velocity = 0.0;
                    self.decks[idx].platter_touched = false;
                    self.decks[idx].scratch_releasing = false;
                    self.decks[idx].scratch_aa.reset();
                }
                DjRtCommand::SetPlaying { deck, playing } => {
                    let idx = deck.index();
                    let d = &mut self.decks[idx];
                    if d.audio.is_some() {
                        if playing {
                            d.brake_active = false;
                            d.brake_speed = 1.0;
                            d.backspin_active = false;
                            d.echo_out_active = false;
                            if d.playhead
                                >= d.audio
                                    .as_ref()
                                    .map(|a| a.frame_count().saturating_sub(16) as f64)
                                    .unwrap_or(0.0)
                            {
                                d.playhead = 0.0;
                                d.slip_playhead = 0.0;
                            }
                        }
                        d.playing = playing;
                    }
                }
                DjRtCommand::SeekMs { deck, position_ms } => {
                    let idx = deck.index();
                    let target = (position_ms as f64 / 1000.0) * f64::from(TARGET_SAMPLE_RATE);
                    self.decks[idx].jump_with_xfade(target);
                    self.decks[idx].slip_playhead = self.decks[idx].playhead;
                }
                DjRtCommand::JumpHotCueMs { deck, position_ms } => {
                    let idx = deck.index();
                    let d = &mut self.decks[idx];
                    if d.audio.is_some() {
                        let target = (position_ms as f64 / 1000.0) * f64::from(TARGET_SAMPLE_RATE);
                        d.jump_with_xfade(target);
                        d.slip_playhead = d.playhead;
                        d.brake_active = false;
                        d.brake_speed = 1.0;
                        d.backspin_active = false;
                        d.echo_out_active = false;
                        d.playing = true;
                    }
                }
                DjRtCommand::SetBaseBpm { deck, bpm } => {
                    let idx = deck.index();
                    self.decks[idx].set_base_bpm(bpm);
                    let updated_bpm = self.decks[idx].base_bpm;
                    let pitch_pct = self.atomics.decks[idx]
                        .pitch_percent
                        .load(Ordering::Relaxed)
                        .clamp(-50.0, 50.0);
                    let pitch_ratio = (1.0 + pitch_pct / 100.0).clamp(0.5, 1.5);
                    self.atomics.decks[idx]
                        .base_bpm
                        .store(updated_bpm, Ordering::Relaxed);
                    self.atomics.decks[idx]
                        .effective_bpm
                        .store(updated_bpm * pitch_ratio, Ordering::Relaxed);
                }
                DjRtCommand::ScaleBaseBpm { deck, factor } => {
                    let idx = deck.index();
                    if factor.is_finite() && factor > 0.0 {
                        let next_bpm = self.decks[idx].base_bpm * factor;
                        self.decks[idx].set_base_bpm(next_bpm);
                        let updated_bpm = self.decks[idx].base_bpm;
                        let pitch_pct = self.atomics.decks[idx]
                            .pitch_percent
                            .load(Ordering::Relaxed)
                            .clamp(-50.0, 50.0);
                        let pitch_ratio = (1.0 + pitch_pct / 100.0).clamp(0.5, 1.5);
                        self.atomics.decks[idx]
                            .base_bpm
                            .store(updated_bpm, Ordering::Relaxed);
                        self.atomics.decks[idx]
                            .effective_bpm
                            .store(updated_bpm * pitch_ratio, Ordering::Relaxed);
                    }
                }
                DjRtCommand::PlatterTouch { deck, active }
                | DjRtCommand::JogTouch { deck, active } => {
                    let idx = deck.index();
                    let slip = self.atomics.decks[idx].slip_enabled.load(Ordering::Relaxed);
                    self.decks[idx].handle_platter_touch(active, slip);
                }
                DjRtCommand::PlatterDelta {
                    deck,
                    delta_samples,
                } => {
                    self.decks[deck.index()].handle_platter_delta(delta_samples);
                }
                DjRtCommand::JogVelocity { deck, velocity } => {
                    // Legacy velocity compatibility: convert velocity into a smooth 16 ms target delta
                    let idx = deck.index();
                    let delta = f64::from(velocity.clamp(-8.0, 8.0)) * 768.0;
                    self.decks[idx].handle_platter_delta(delta);
                }
                DjRtCommand::JogNudge { deck, delta } => {
                    let idx = deck.index();
                    self.decks[idx].nudge_offset =
                        (self.decks[idx].nudge_offset + delta).clamp(-0.25, 0.25);
                }
                DjRtCommand::TriggerBackspin { deck } => {
                    let idx = deck.index();
                    let d = &mut self.decks[idx];
                    if d.audio.is_some() {
                        d.backspin_active = true;
                        d.backspin_velocity = -6.5;
                        d.brake_active = false;
                        d.platter_touched = false;
                        d.scratch_releasing = false;
                        d.wsola.reset();
                    }
                }
                DjRtCommand::SetVinylBrake {
                    deck,
                    active,
                    duration_ms,
                } => {
                    let idx = deck.index();
                    let slip = self.atomics.decks[idx].slip_enabled.load(Ordering::Relaxed);
                    let d = &mut self.decks[idx];
                    if active {
                        d.brake_active = true;
                        d.brake_speed = 1.0;
                        let frames = (duration_ms.clamp(80.0, 3_000.0) / 1000.0)
                            * (TARGET_SAMPLE_RATE as f32);
                        d.brake_decel_per_frame = 1.0 / frames.max(64.0);
                        d.wsola.reset();
                    } else {
                        d.brake_active = false;
                        d.brake_speed = 1.0;
                        d.snap_back_to_slip_if_enabled(slip);
                    }
                }
                DjRtCommand::SetReverse { deck, active } => {
                    let idx = deck.index();
                    let slip = self.atomics.decks[idx].slip_enabled.load(Ordering::Relaxed);
                    let d = &mut self.decks[idx];
                    let was_active = d.reverse_active;
                    d.reverse_active = active;
                    if was_active != active {
                        // 3 ms click-free direction flip
                        d.xfade_from_pos = d.playhead;
                        d.xfade_remaining = XFADE_FRAMES;
                        if !active {
                            d.snap_back_to_slip_if_enabled(slip);
                        }
                    }
                }
                DjRtCommand::SetBeatCut { deck, active } => {
                    self.decks[deck.index()].beat_cut_active = active;
                }
                DjRtCommand::SetBeatRoll {
                    deck,
                    active,
                    beats,
                } => {
                    let idx = deck.index();
                    let slip = self.atomics.decks[idx].slip_enabled.load(Ordering::Relaxed);
                    let d = &mut self.decks[idx];
                    if active {
                        let clamped_beats = beats.clamp(0.03125, 4.0);
                        let len = (d.frames_per_beat() * f64::from(clamped_beats)).max(256.0);
                        d.roll_beats = clamped_beats;
                        d.roll_start = d.playhead;
                        d.roll_end = d.playhead + len;
                        d.roll_active = true;
                    } else if d.roll_active {
                        d.roll_active = false;
                        d.snap_back_to_slip_if_enabled(slip);
                    }
                }
                DjRtCommand::SetAutoLoop { deck, beats } => {
                    let idx = deck.index();
                    let slip = self.atomics.decks[idx].slip_enabled.load(Ordering::Relaxed);
                    let d = &mut self.decks[idx];
                    let clamped_beats = beats.clamp(0.25, 32.0);
                    if d.loop_active && (d.loop_beats - clamped_beats).abs() < 0.01 {
                        d.loop_active = false;
                        d.snap_back_to_slip_if_enabled(slip);
                    } else {
                        let len = (d.frames_per_beat() * f64::from(clamped_beats)).max(512.0);
                        d.loop_start = d.playhead;
                        d.loop_end = d.playhead + len;
                        d.loop_beats = clamped_beats;
                        d.loop_active = true;
                    }
                }
                DjRtCommand::ScaleLoop { deck, factor } => {
                    let idx = deck.index();
                    let d = &mut self.decks[idx];
                    if d.loop_active {
                        let next_beats = (d.loop_beats * factor).clamp(0.125, 32.0);
                        let len = (d.frames_per_beat() * f64::from(next_beats)).max(256.0);
                        d.loop_beats = next_beats;
                        d.loop_end = d.loop_start + len;
                        if d.playhead > d.loop_end {
                            d.jump_with_xfade(d.loop_start);
                        }
                    }
                }
                DjRtCommand::ClearLoop { deck } => {
                    let idx = deck.index();
                    let slip = self.atomics.decks[idx].slip_enabled.load(Ordering::Relaxed);
                    self.decks[idx].loop_active = false;
                    self.decks[idx].snap_back_to_slip_if_enabled(slip);
                }
                DjRtCommand::SyncDeck { deck } => {
                    let idx = deck.index();
                    let opp_idx = deck.opposite().index();
                    let opp_bpm = self.decks[opp_idx].base_bpm;
                    let opp_pitch = self.atomics.decks[opp_idx]
                        .pitch_percent
                        .load(Ordering::Relaxed);
                    let target_eff_bpm = opp_bpm * (1.0 + opp_pitch / 100.0);
                    let my_base = self.decks[idx].base_bpm.max(35.0);
                    let required_pitch_pct =
                        compute_smart_sync_pitch_percent(my_base, target_eff_bpm);
                    self.atomics.decks[idx]
                        .pitch_percent
                        .store(required_pitch_pct, Ordering::Relaxed);
                    let pitch_ratio = (1.0 + required_pitch_pct / 100.0).clamp(0.5, 1.5);
                    self.atomics.decks[idx]
                        .effective_bpm
                        .store(my_base * pitch_ratio, Ordering::Relaxed);
                }
                DjRtCommand::TriggerEchoOut { deck } => {
                    let idx = deck.index();
                    let d = &mut self.decks[idx];
                    if d.echo_out_active {
                        d.echo_out_active = false;
                        self.echo_out_deck = None;
                    } else {
                        d.echo_out_active = true;
                        self.echo_out_deck = Some(idx);
                        // Force FX rack to Echo on the deck's tail
                        self.atomics.fx_type.store(0, Ordering::Relaxed);
                    }
                }
                DjRtCommand::StopAll => {
                    for d in &mut self.decks {
                        d.playing = false;
                        d.platter_touched = false;
                        d.scratch_releasing = false;
                        d.current_velocity = 0.0;
                        d.scratch_aa.reset();
                        d.loop_active = false;
                        d.roll_active = false;
                        d.reverse_active = false;
                        d.backspin_active = false;
                        d.brake_active = false;
                        d.beat_cut_active = false;
                        d.echo_out_active = false;
                    }
                    self.echo_out_deck = None;
                    self.fx_rack.clear_tails();
                    self.phone_fx_rack.clear_tails();
                }
            }
        }
    }

    /// Renders one 48 kHz stereo block into TWO mathematically isolated stereo buses:
    /// - `dj_call_bus`: On-air broadcast output (`CALL = ON` decks only -> B1/B2, NEVER A1).
    /// - `dj_phone_bus`: DJ monitor output (`FONE = ON` decks only -> A1 / Cue headphones, NEVER B1/B2).
    ///
    /// Smart PFL rule:
    /// - `FONE = ON, CALL = OFF`: routed to `dj_phone_bus` in **PFL** (Pre-Fader / Pre-Crossfader),
    ///   with **zero samples** entering `dj_call_bus`.
    /// - `FONE = ON, CALL = ON`: routed to both buses respecting channel fader & Crossfader.
    /// - `FONE = OFF, CALL = ON`: routed strictly to `dj_call_bus`, with **zero samples** in `dj_phone_bus`.
    pub fn render_block_48k(&mut self, dj_call_bus: &mut [f32], dj_phone_bus: &mut [f32]) {
        self.drain_commands();

        let len = dj_call_bus
            .len()
            .min(dj_phone_bus.len())
            .min(self.deck_a_buf.len());
        let buf_a = &mut self.deck_a_buf[..len];
        let buf_b = &mut self.deck_b_buf[..len];

        // 1. Render Deck A and Deck B independently (pre-fader & pre-crossfader)
        self.decks[0].render_block(buf_a, &self.atomics.decks[0]);
        self.decks[1].render_block(buf_b, &self.atomics.decks[1]);

        let fx_type = match self.atomics.fx_type.load(Ordering::Relaxed) {
            1 => DjFxType::Reverb,
            2 => DjFxType::Flanger,
            3 => DjFxType::Gater,
            _ => DjFxType::Echo,
        };
        let fx_target = match self.atomics.fx_target.load(Ordering::Relaxed) {
            0 => DjFxTarget::DeckA,
            1 => DjFxTarget::DeckB,
            _ => DjFxTarget::Master,
        };
        let fx_enabled = self.atomics.fx_enabled.load(Ordering::Relaxed);
        let fx_wet = self.atomics.fx_dry_wet.load(Ordering::Relaxed);
        let fx_div = self.atomics.fx_beat_div.load(Ordering::Relaxed);

        let bpm_a = self.atomics.decks[0].effective_bpm.load(Ordering::Relaxed);
        let bpm_b = self.atomics.decks[1].effective_bpm.load(Ordering::Relaxed);
        let master_bpm = if self.decks[0].playing {
            bpm_a
        } else if self.decks[1].playing {
            bpm_b
        } else {
            bpm_a
        };

        // Prime echo tail continuously when Echo Out is active on an on-air deck
        let call_a = self.atomics.decks[0].call_enabled.load(Ordering::Relaxed);
        let call_b = self.atomics.decks[1].call_enabled.load(Ordering::Relaxed);
        let phone_a = self.atomics.decks[0].phone_enabled.load(Ordering::Relaxed);
        let phone_b = self.atomics.decks[1].phone_enabled.load(Ordering::Relaxed);

        if self.echo_out_deck == Some(0) && !self.decks[0].echo_out_ramp.is_finished() {
            if call_a {
                self.fx_rack.prime_echo_from_block(buf_a, bpm_a, fx_div);
            }
            if phone_a && call_a {
                self.phone_fx_rack
                    .prime_echo_from_block(buf_a, bpm_a, fx_div);
            }
        } else if self.echo_out_deck == Some(1) && !self.decks[1].echo_out_ramp.is_finished() {
            if call_b {
                self.fx_rack.prime_echo_from_block(buf_b, bpm_b, fx_div);
            }
            if phone_b && call_b {
                self.phone_fx_rack
                    .prime_echo_from_block(buf_b, bpm_b, fx_div);
            }
        }

        // Apply Deck-targeted FX directly to each deck's isolated buffer
        if fx_target == DjFxTarget::DeckA {
            self.fx_rack.process_block(
                buf_a,
                fx_type,
                fx_enabled,
                fx_wet,
                bpm_a,
                fx_div,
                self.echo_out_deck == Some(0),
            );
        } else if fx_target == DjFxTarget::DeckB {
            self.fx_rack.process_block(
                buf_b,
                fx_type,
                fx_enabled,
                fx_wet,
                bpm_b,
                fx_div,
                self.echo_out_deck == Some(1),
            );
        }

        // 2. Configure 3 ms click-free smoothing ramps for faders, crossfader, FONE & CALL gates
        let chan_gain_a =
            db_to_linear(self.atomics.decks[0].gain_db.load(Ordering::Relaxed).clamp(-60.0, 12.0));
        let chan_gain_b =
            db_to_linear(self.atomics.decks[1].gain_db.load(Ordering::Relaxed).clamp(-60.0, 12.0));
        self.chan_gain_ramps[0].set_target(chan_gain_a, self.routing_ramp_len);
        self.chan_gain_ramps[1].set_target(chan_gain_b, self.routing_ramp_len);

        let xfade_pos = self.atomics.crossfader.load(Ordering::Relaxed);
        let xfade_curve = if self.atomics.crossfader_curve.load(Ordering::Relaxed) == 1 {
            CrossfaderCurve::ScratchCut
        } else {
            CrossfaderCurve::Smooth
        };
        let (target_ga, target_gb) = crossfader_gains(xfade_pos, xfade_curve);
        self.xfader_ramp_a.set_target(target_ga, self.ramp_len);
        self.xfader_ramp_b.set_target(target_gb, self.ramp_len);

        self.call_gate_ramps[0]
            .set_target(if call_a { 1.0 } else { 0.0 }, self.routing_ramp_len);
        self.call_gate_ramps[1]
            .set_target(if call_b { 1.0 } else { 0.0 }, self.routing_ramp_len);
        self.phone_gate_ramps[0]
            .set_target(if phone_a { 1.0 } else { 0.0 }, self.routing_ramp_len);
        self.phone_gate_ramps[1]
            .set_target(if phone_b { 1.0 } else { 0.0 }, self.routing_ramp_len);

        let pfl_a = phone_a && !call_a;
        let pfl_b = phone_b && !call_b;
        self.phone_pfl_ramps[0]
            .set_target(if pfl_a { 1.0 } else { 0.0 }, self.routing_ramp_len);
        self.phone_pfl_ramps[1]
            .set_target(if pfl_b { 1.0 } else { 0.0 }, self.routing_ramp_len);

        let cue_vol = self.atomics.cue_volume.load(Ordering::Relaxed).clamp(0.0, 1.5);
        self.phone_vol_ramp
            .set_target(cue_vol, self.routing_ramp_len);

        // 3. Build strictly isolated `dj_call_bus`, `phone_onair_buf`, and `phone_pfl_buf`
        for i in (0..len).step_by(TARGET_CHANNELS) {
            let ch_a = self.chan_gain_ramps[0].next_value();
            let ch_b = self.chan_gain_ramps[1].next_value();
            let xf_a = self.xfader_ramp_a.next_value();
            let xf_b = self.xfader_ramp_b.next_value();
            let post_a = ch_a * xf_a;
            let post_b = ch_b * xf_b;

            let cg_a = self.call_gate_ramps[0].next_value();
            let cg_b = self.call_gate_ramps[1].next_value();
            let pg_a = self.phone_gate_ramps[0].next_value();
            let pg_b = self.phone_gate_ramps[1].next_value();
            let pfl_w_a = self.phone_pfl_ramps[0].next_value();
            let pfl_w_b = self.phone_pfl_ramps[1].next_value();

            let al = buf_a[i];
            let ar = buf_a[i + 1];
            let bl = buf_b[i];
            let br = buf_b[i + 1];

            // Bus 1: `dj_call_bus` (strictly `CALL = ON` decks, post-fader & post-crossfader)
            let call_g_a = post_a * cg_a;
            let call_g_b = post_b * cg_b;
            dj_call_bus[i] = al * call_g_a + bl * call_g_b;
            dj_call_bus[i + 1] = ar * call_g_a + br * call_g_b;

            // Bus 2a: Phone On-Air component (`FONE = ON && CALL = ON`, respects fader & crossfader)
            let onair_g_a = post_a * pg_a * (1.0 - pfl_w_a);
            let onair_g_b = post_b * pg_b * (1.0 - pfl_w_b);
            self.phone_onair_buf[i] = al * onair_g_a + bl * onair_g_b;
            self.phone_onair_buf[i + 1] = ar * onair_g_a + br * onair_g_b;

            // Bus 2b: Phone PFL component (`FONE = ON && CALL = OFF`, Pre-Fader & Pre-Crossfader)
            let pfl_g_a = pg_a * pfl_w_a;
            let pfl_g_b = pg_b * pfl_w_b;
            self.phone_pfl_buf[i] = al * pfl_g_a + bl * pfl_g_b;
            self.phone_pfl_buf[i + 1] = ar * pfl_g_a + br * pfl_g_b;
        }

        // 4. Master-targeted FX processed independently per bus so zero FX tail leaks across buses
        if fx_target == DjFxTarget::Master || self.echo_out_deck.is_some() {
            let echo_tail_only = self.echo_out_deck.is_some() && !fx_enabled;
            if fx_target == DjFxTarget::Master || echo_tail_only {
                let effective_type = if echo_tail_only {
                    DjFxType::Echo
                } else {
                    fx_type
                };
                self.fx_rack.process_block(
                    &mut dj_call_bus[..len],
                    effective_type,
                    fx_enabled,
                    fx_wet,
                    master_bpm,
                    fx_div,
                    echo_tail_only,
                );
                self.phone_fx_rack.process_block(
                    &mut self.phone_onair_buf[..len],
                    effective_type,
                    fx_enabled,
                    fx_wet,
                    master_bpm,
                    fx_div,
                    echo_tail_only,
                );
            }
        }

        // 5. Soft-limit `dj_call_bus` & sum `dj_phone_bus` (balancing PFL vs On-Air only when both active)
        let cue_mix = self.atomics.cue_mix.load(Ordering::Relaxed).clamp(0.0, 1.0);
        let has_pfl = pfl_a || pfl_b;
        let has_onair_phone = (phone_a && call_a) || (phone_b && call_b);
        let (pfl_mix_w, onair_mix_w) = if has_pfl && has_onair_phone {
            (1.0 - cue_mix * 0.7, 0.3 + cue_mix * 0.7)
        } else {
            (1.0, 1.0)
        };

        let mut m_peak_l = 0.0_f32;
        let mut m_peak_r = 0.0_f32;
        let mut c_peak_l = 0.0_f32;
        let mut c_peak_r = 0.0_f32;

        for i in (0..len).step_by(TARGET_CHANNELS) {
            let ml = soft_limit(dj_call_bus[i]);
            let mr = soft_limit(dj_call_bus[i + 1]);
            dj_call_bus[i] = ml;
            dj_call_bus[i + 1] = mr;
            m_peak_l = m_peak_l.max(ml.abs());
            m_peak_r = m_peak_r.max(mr.abs());

            let p_vol = self.phone_vol_ramp.next_value();
            let raw_pl = self.phone_pfl_buf[i] * pfl_mix_w + self.phone_onair_buf[i] * onair_mix_w;
            let raw_pr =
                self.phone_pfl_buf[i + 1] * pfl_mix_w + self.phone_onair_buf[i + 1] * onair_mix_w;
            let pl = soft_limit(raw_pl * p_vol);
            let pr = soft_limit(raw_pr * p_vol);

            dj_phone_bus[i] = pl;
            dj_phone_bus[i + 1] = pr;
            c_peak_l = c_peak_l.max(pl.abs());
            c_peak_r = c_peak_r.max(pr.abs());
        }

        if len < dj_call_bus.len() {
            dj_call_bus[len..].fill(0.0);
        }
        if len < dj_phone_bus.len() {
            dj_phone_bus[len..].fill(0.0);
        }

        atomic_max_f32(&self.atomics.master_peak_l, m_peak_l);
        atomic_max_f32(&self.atomics.master_peak_r, m_peak_r);
        atomic_max_f32(&self.atomics.cue_peak_l, c_peak_l);
        atomic_max_f32(&self.atomics.cue_peak_r, c_peak_r);
    }
}

/// Thread-safe control surface for the DJ engine (shared across Tauri commands and MIDI thread).
pub struct DjController {
    pub atomics: Arc<SharedDjAtomics>,
    cmd_prod: Mutex<HeapProd<DjRtCommand>>,
    telemetry_channel: Arc<Mutex<Option<Channel<DjTelemetryFrame>>>>,
}

impl DjController {
    pub fn create(
        initial_cfg: &DjConfig,
    ) -> (Arc<Self>, DjRealtimeSource, HeapCons<Arc<DecodedAudio>>) {
        let atomics = Arc::new(SharedDjAtomics::new(initial_cfg));
        let (cmd_prod, cmd_cons) = HeapRb::<DjRtCommand>::new(DJ_CMD_CAPACITY).split();
        let (reclaim_prod, reclaim_cons) =
            HeapRb::<Arc<DecodedAudio>>::new(64).split();

        let rt_source = DjRealtimeSource::new(cmd_cons, reclaim_prod, Arc::clone(&atomics));
        let controller = Arc::new(Self {
            atomics,
            cmd_prod: Mutex::new(cmd_prod),
            telemetry_channel: Arc::new(Mutex::new(None)),
        });

        (controller, rt_source, reclaim_cons)
    }

    pub fn send(&self, cmd: DjRtCommand) -> AppResult<()> {
        let mut prod = self
            .cmd_prod
            .lock()
            .map_err(|_| AppError::LockPoisoned("dj_cmd"))?;
        prod.try_push(cmd).map_err(|_| {
            AppError::Audio("Fila de comandos do Painel DJ temporariamente cheia.".to_string())
        })
    }

    pub fn telemetry_channel(&self) -> Arc<Mutex<Option<Channel<DjTelemetryFrame>>>> {
        Arc::clone(&self.telemetry_channel)
    }

    pub fn subscribe_telemetry(&self, channel: Channel<DjTelemetryFrame>) -> AppResult<()> {
        let mut guard = self
            .telemetry_channel
            .lock()
            .map_err(|_| AppError::LockPoisoned("dj_telemetry_channel"))?;
        *guard = Some(channel);
        Ok(())
    }

    pub fn unsubscribe_telemetry(&self) {
        if let Ok(mut guard) = self.telemetry_channel.lock() {
            *guard = None;
        }
    }

    pub fn set_crossfader(&self, value: f32) {
        self.atomics
            .crossfader
            .store(value.clamp(-1.0, 1.0), Ordering::Relaxed);
    }

    pub fn set_crossfader_curve(&self, curve: CrossfaderCurve) {
        self.atomics.crossfader_curve.store(
            match curve {
                CrossfaderCurve::Smooth => 0,
                CrossfaderCurve::ScratchCut => 1,
            },
            Ordering::Relaxed,
        );
    }

    pub fn set_cue_mix(&self, mix: f32, volume: f32) {
        self.atomics
            .cue_mix
            .store(mix.clamp(0.0, 1.0), Ordering::Relaxed);
        self.atomics
            .cue_volume
            .store(volume.clamp(0.0, 1.5), Ordering::Relaxed);
    }

    pub fn set_fx_params(
        &self,
        fx_type: DjFxType,
        target: DjFxTarget,
        enabled: bool,
        dry_wet: f32,
        beat_division: f32,
    ) {
        self.atomics.fx_type.store(
            match fx_type {
                DjFxType::Echo => 0,
                DjFxType::Reverb => 1,
                DjFxType::Flanger => 2,
                DjFxType::Gater => 3,
            },
            Ordering::Relaxed,
        );
        self.atomics.fx_target.store(
            match target {
                DjFxTarget::DeckA => 0,
                DjFxTarget::DeckB => 1,
                DjFxTarget::Master => 2,
            },
            Ordering::Relaxed,
        );
        self.atomics.fx_enabled.store(enabled, Ordering::Relaxed);
        self.atomics
            .fx_dry_wet
            .store(dry_wet.clamp(0.0, 1.0), Ordering::Relaxed);
        self.atomics
            .fx_beat_div
            .store(beat_division.clamp(0.125, 4.0), Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_sine_track(freq_hz: f32, amp: f32, frames: usize) -> Arc<DecodedAudio> {
        let mut samples = vec![0.0_f32; frames * TARGET_CHANNELS];
        for f in 0..frames {
            let s = (TAU * freq_hz * (f as f32) / (TARGET_SAMPLE_RATE as f32)).sin() * amp;
            samples[f * 2] = s;
            samples[f * 2 + 1] = s;
        }
        Arc::new(DecodedAudio {
            samples,
            sample_rate: TARGET_SAMPLE_RATE,
            channels: TARGET_CHANNELS,
            duration_ms: ((frames as u64) * 1000) / u64::from(TARGET_SAMPLE_RATE),
        })
    }

    fn make_constant_track(val: f32, frames: usize) -> Arc<DecodedAudio> {
        Arc::new(DecodedAudio {
            samples: vec![val; frames * TARGET_CHANNELS],
            sample_rate: TARGET_SAMPLE_RATE,
            channels: TARGET_CHANNELS,
            duration_ms: ((frames as u64) * 1000) / u64::from(TARGET_SAMPLE_RATE),
        })
    }

    #[test]
    fn dual_bus_strict_isolation_deck_a_call_only_and_deck_b_phone_pfl() {
        let cfg = DjConfig {
            cue_volume: 1.0,
            ..Default::default()
        };

        // Main scenario: BOTH Deck A and Deck B playing simultaneously
        let (ctrl, mut src, _reclaim) = DjController::create(&cfg);
        let track_a = make_sine_track(440.0, 0.5, 48_000);
        let track_b = make_sine_track(1_320.0, 0.5, 48_000);

        ctrl.send(DjRtCommand::LoadTrack {
            deck: DeckId::A,
            audio: Arc::clone(&track_a),
            base_bpm: 120.0,
        })
        .unwrap();
        ctrl.send(DjRtCommand::LoadTrack {
            deck: DeckId::B,
            audio: Arc::clone(&track_b),
            base_bpm: 120.0,
        })
        .unwrap();

        // Mandatory scenario:
        // Deck A -> CALL = ON, FONE = OFF (people on call hear A, DJ hears nothing of A)
        // Deck B -> CALL = OFF, FONE = ON (DJ hears B in PFL even with crossfader 100% on A & fader B down!)
        ctrl.atomics.decks[0].call_enabled.store(true, Ordering::Relaxed);
        ctrl.atomics.decks[0].phone_enabled.store(false, Ordering::Relaxed);
        ctrl.atomics.decks[1].call_enabled.store(false, Ordering::Relaxed);
        ctrl.atomics.decks[1].phone_enabled.store(true, Ordering::Relaxed);
        ctrl.atomics.decks[1].gain_db.store(-60.0, Ordering::Relaxed);
        ctrl.set_crossfader(-1.0); // 100% Deck A on crossfader!

        ctrl.send(DjRtCommand::SetPlaying {
            deck: DeckId::A,
            playing: true,
        })
        .unwrap();
        ctrl.send(DjRtCommand::SetPlaying {
            deck: DeckId::B,
            playing: true,
        })
        .unwrap();

        // Reference instance with ONLY Deck A loaded (to verify exact zero bleed from B into dj_call_bus)
        let (ctrl_a_only, mut src_a_only, _rec_a) = DjController::create(&cfg);
        ctrl_a_only
            .send(DjRtCommand::LoadTrack {
                deck: DeckId::A,
                audio: Arc::clone(&track_a),
                base_bpm: 120.0,
            })
            .unwrap();
        ctrl_a_only.atomics.decks[0]
            .call_enabled
            .store(true, Ordering::Relaxed);
        ctrl_a_only.atomics.decks[0]
            .phone_enabled
            .store(false, Ordering::Relaxed);
        ctrl_a_only.set_crossfader(-1.0);
        ctrl_a_only
            .send(DjRtCommand::SetPlaying {
                deck: DeckId::A,
                playing: true,
            })
            .unwrap();

        // Reference instance with ONLY Deck B loaded (to verify exact zero bleed from A into dj_phone_bus)
        let (ctrl_b_only, mut src_b_only, _rec_b) = DjController::create(&cfg);
        ctrl_b_only
            .send(DjRtCommand::LoadTrack {
                deck: DeckId::B,
                audio: Arc::clone(&track_b),
                base_bpm: 120.0,
            })
            .unwrap();
        ctrl_b_only.atomics.decks[1]
            .call_enabled
            .store(false, Ordering::Relaxed);
        ctrl_b_only.atomics.decks[1]
            .phone_enabled
            .store(true, Ordering::Relaxed);
        ctrl_b_only.atomics.decks[1]
            .gain_db
            .store(-60.0, Ordering::Relaxed);
        ctrl_b_only.set_crossfader(-1.0);
        ctrl_b_only
            .send(DjRtCommand::SetPlaying {
                deck: DeckId::B,
                playing: true,
            })
            .unwrap();

        let mut call_buf = [0.0_f32; 512];
        let mut phone_buf = [0.0_f32; 512];
        let mut ref_a_call = [0.0_f32; 512];
        let mut ref_a_phone = [0.0_f32; 512];
        let mut ref_b_call = [0.0_f32; 512];
        let mut ref_b_phone = [0.0_f32; 512];

        // Settle 3 ms ramps (4 blocks = ~21 ms)
        for _ in 0..4 {
            src.render_block_48k(&mut call_buf, &mut phone_buf);
            src_a_only.render_block_48k(&mut ref_a_call, &mut ref_a_phone);
            src_b_only.render_block_48k(&mut ref_b_call, &mut ref_b_phone);
        }

        // Measure steady-state block
        src.render_block_48k(&mut call_buf, &mut phone_buf);
        src_a_only.render_block_48k(&mut ref_a_call, &mut ref_a_phone);
        src_b_only.render_block_48k(&mut ref_b_call, &mut ref_b_phone);

        let call_peak = call_buf.iter().fold(0.0_f32, |acc, &x| acc.max(x.abs()));
        let phone_peak = phone_buf.iter().fold(0.0_f32, |acc, &x| acc.max(x.abs()));
        assert!(call_peak > 0.45, "Deck A must be audible on dj_call_bus, peak={call_peak}");
        assert!(
            phone_peak > 0.45,
            "Deck B must be audible in PFL on dj_phone_bus despite crossfader=-1 & fader=-60dB, peak={phone_peak}"
        );

        // Mathematical zero-bleed check:
        // 1. `dj_call_bus` matches Deck-A-only identically (ZERO samples from Deck B!)
        let max_call_leak = call_buf
            .iter()
            .zip(ref_a_call.iter())
            .fold(0.0_f32, |acc, (&a, &b)| acc.max((a - b).abs()));
        assert!(
            max_call_leak < 1e-6,
            "Leak detected from Deck B into dj_call_bus: max_diff={max_call_leak}"
        );

        // 2. `dj_phone_bus` matches Deck-B-only identically (ZERO samples from Deck A!)
        let max_phone_leak = phone_buf
            .iter()
            .zip(ref_b_phone.iter())
            .fold(0.0_f32, |acc, (&a, &b)| acc.max((a - b).abs()));
        assert!(
            max_phone_leak < 1e-6,
            "Leak detected from Deck A into dj_phone_bus: max_diff={max_phone_leak}"
        );

        // 3. Deck-B-only produces exact zero on dj_call_bus; Deck-A-only produces exact zero on dj_phone_bus
        assert!(ref_b_call.iter().all(|&x| x == 0.0));
        assert!(ref_a_phone.iter().all(|&x| x == 0.0));
    }

    #[test]
    fn scratch_physics_smooth_velocity_reverse_deadzone_and_slipmat_release() {
        let cfg = DjConfig {
            cue_volume: 1.0,
            ..Default::default()
        };
        let (ctrl, mut src, _reclaim) = DjController::create(&cfg);
        let track = make_sine_track(330.0, 0.5, 48_000 * 4);

        ctrl.send(DjRtCommand::LoadTrack {
            deck: DeckId::A,
            audio: track,
            base_bpm: 120.0,
        })
        .unwrap();
        let mut call_buf = [0.0_f32; 512];
        let mut phone_buf = [0.0_f32; 512];
        // Drain LoadTrack first so pitch_percent reset happens before we arm +8% pitch + Key Lock
        src.render_block_48k(&mut call_buf, &mut phone_buf);

        // Enable Key Lock (+8% pitch) to verify mandatory WSOLA bypass during scratch
        ctrl.atomics.decks[0].key_lock.store(true, Ordering::Relaxed);
        ctrl.atomics.decks[0]
            .pitch_percent
            .store(8.0, Ordering::Relaxed);
        ctrl.send(DjRtCommand::SeekMs {
            deck: DeckId::A,
            position_ms: 1_000,
        })
        .unwrap();
        ctrl.send(DjRtCommand::SetPlaying {
            deck: DeckId::A,
            playing: true,
        })
        .unwrap();

        for _ in 0..4 {
            src.render_block_48k(&mut call_buf, &mut phone_buf);
        }

        // 1. Touch platter and apply a step forward delta (+2400 samples) -> must NOT teleport playhead
        let start_playhead = src.decks[0].playhead;
        ctrl.send(DjRtCommand::PlatterTouch {
            deck: DeckId::A,
            active: true,
        })
        .unwrap();
        ctrl.send(DjRtCommand::PlatterDelta {
            deck: DeckId::A,
            delta_samples: 2_400.0,
        })
        .unwrap();

        let prev_vel = src.decks[0].current_velocity;
        src.render_block_48k(&mut call_buf, &mut phone_buf);
        let after_one_block_pos = src.decks[0].playhead;
        let after_one_block_vel = src.decks[0].current_velocity;

        assert!(
            after_one_block_pos > start_playhead && after_one_block_pos < start_playhead + 2_000.0,
            "Playhead must track smoothly without teleporting: start={start_playhead}, after={after_one_block_pos}"
        );
        assert!(
            after_one_block_vel > prev_vel && after_one_block_vel <= SCRATCH_MAX_VELOCITY,
            "Velocity should ramp smoothly forward: prev={prev_vel}, next={after_one_block_vel}"
        );

        // 2. Pull backward (reverse direction) -> negative velocity and decreasing playhead
        ctrl.send(DjRtCommand::PlatterDelta {
            deck: DeckId::A,
            delta_samples: -6_000.0,
        })
        .unwrap();
        let pos_before_rev = src.decks[0].playhead;
        for _ in 0..4 {
            src.render_block_48k(&mut call_buf, &mut phone_buf);
        }
        assert!(
            src.decks[0].current_velocity < -0.5,
            "Expected negative reverse scratch velocity, got {}",
            src.decks[0].current_velocity
        );
        assert!(
            src.decks[0].playhead < pos_before_rev,
            "Playhead should move backward during reverse scratch"
        );

        // 3. Stop hand on vinyl -> velocity settles below 0.03 and deadzone fades audio to exact 0.0
        for _ in 0..30 {
            src.render_block_48k(&mut call_buf, &mut phone_buf);
        }
        assert!(
            src.decks[0].current_velocity.abs() < SCRATCH_DEADZONE_VEL,
            "Stationary platter velocity should settle in deadzone, got {}",
            src.decks[0].current_velocity
        );
        let stopped_peak = call_buf.iter().fold(0.0_f32, |acc, &x| acc.max(x.abs()));
        assert!(
            stopped_peak < 1e-5,
            "Stationary touched platter must fade to silence (zero DC hum), peak={stopped_peak}"
        );

        // 4. Release platter while playing -> smooth slipmat spin-up back to nominal pitch_ratio (1.08)
        ctrl.send(DjRtCommand::PlatterTouch {
            deck: DeckId::A,
            active: false,
        })
        .unwrap();
        src.render_block_48k(&mut call_buf, &mut phone_buf);
        let vel_after_5ms = src.decks[0].current_velocity;
        assert!(
            vel_after_5ms > 0.15 && vel_after_5ms < 0.75,
            "Slipmat release should accelerate smoothly, not snap instantly: vel_5ms={vel_after_5ms}"
        );

        // After ~45 ms (8 more blocks) should be close to target 1.08
        for _ in 0..8 {
            src.render_block_48k(&mut call_buf, &mut phone_buf);
        }
        assert!(
            src.decks[0].current_velocity > 0.95,
            "Expected smooth recovery near nominal speed after ~45 ms, got {}",
            src.decks[0].current_velocity
        );

        // After ~150 ms should settle cleanly to 1.08
        for _ in 0..25 {
            src.render_block_48k(&mut call_buf, &mut phone_buf);
        }
        assert!(
            (src.decks[0].current_velocity - 1.08).abs() < 0.01,
            "Expected settled speed 1.08, got {}",
            src.decks[0].current_velocity
        );
    }

    #[test]
    fn scratch_works_when_deck_is_paused_and_decays_to_silence_on_release() {
        let cfg = DjConfig {
            cue_volume: 1.0,
            ..Default::default()
        };
        let (ctrl, mut src, _reclaim) = DjController::create(&cfg);
        let track = make_constant_track(0.5, 48_000 * 2);

        ctrl.send(DjRtCommand::LoadTrack {
            deck: DeckId::A,
            audio: track,
            base_bpm: 120.0,
        })
        .unwrap();
        ctrl.send(DjRtCommand::SeekMs {
            deck: DeckId::A,
            position_ms: 500,
        })
        .unwrap();
        // Deck stays PAUSED (`playing = false`)
        ctrl.send(DjRtCommand::PlatterTouch {
            deck: DeckId::A,
            active: true,
        })
        .unwrap();
        ctrl.send(DjRtCommand::PlatterDelta {
            deck: DeckId::A,
            delta_samples: 3_000.0,
        })
        .unwrap();

        let mut call_buf = [0.0_f32; 512];
        let mut phone_buf = [0.0_f32; 512];
        src.render_block_48k(&mut call_buf, &mut phone_buf);
        src.render_block_48k(&mut call_buf, &mut phone_buf);

        let peak_while_scratching = call_buf.iter().fold(0.0_f32, |acc, &x| acc.max(x.abs()));
        assert!(
            peak_while_scratching > 0.25,
            "Scratching a paused deck must produce audible audio, peak={peak_while_scratching}"
        );

        // Release while paused -> velocity decays smoothly to 0.0 and output fades to silence
        ctrl.send(DjRtCommand::PlatterTouch {
            deck: DeckId::A,
            active: false,
        })
        .unwrap();
        for _ in 0..30 {
            src.render_block_48k(&mut call_buf, &mut phone_buf);
        }
        assert!(src.decks[0].current_velocity.abs() < 1e-4);
        assert!(call_buf.iter().all(|&x| x.abs() < 1e-5));
    }

    #[test]
    fn scale_base_bpm_halve_and_double_keeps_pitch_intact_and_recalculates_loops() {
        let cfg = DjConfig::default();
        let (ctrl, mut src, _reclaim) = DjController::create(&cfg);
        let track = make_sine_track(220.0, 0.5, 48_000 * 10);

        ctrl.send(DjRtCommand::LoadTrack {
            deck: DeckId::A,
            audio: track,
            base_bpm: 120.0,
        })
        .unwrap();

        let mut call_buf = [0.0_f32; 512];
        let mut phone_buf = [0.0_f32; 512];
        src.render_block_48k(&mut call_buf, &mut phone_buf);

        // Set +6.0% pitch and start playback with an active 4-beat Auto-Loop
        ctrl.atomics.decks[0]
            .pitch_percent
            .store(6.0, Ordering::Relaxed);
        ctrl.send(DjRtCommand::SetPlaying {
            deck: DeckId::A,
            playing: true,
        })
        .unwrap();
        ctrl.send(DjRtCommand::SetAutoLoop {
            deck: DeckId::A,
            beats: 4.0,
        })
        .unwrap();
        src.render_block_48k(&mut call_buf, &mut phone_buf);

        let initial_loop_len = src.decks[0].loop_end - src.decks[0].loop_start;
        // 4 beats at 120 BPM @ 48 kHz = 4 * 24_000 = 96_000 frames
        assert!(
            (initial_loop_len - 96_000.0).abs() < 1.0,
            "Expected 96_000 frames loop at 120 BPM, got {initial_loop_len}"
        );

        // Trigger ÷2 -> BPM becomes 60.0, pitch stays +6.0%, loop doubles to 192_000 frames
        ctrl.send(DjRtCommand::ScaleBaseBpm {
            deck: DeckId::A,
            factor: 0.5,
        })
        .unwrap();
        src.render_block_48k(&mut call_buf, &mut phone_buf);

        assert!((src.decks[0].base_bpm - 60.0).abs() < 0.05);
        assert!(
            (ctrl.atomics.decks[0].pitch_percent.load(Ordering::Relaxed) - 6.0).abs() < 1e-4,
            "÷2 must NOT change current pitch_percent"
        );
        assert!(
            (src.decks[0].current_velocity - 1.06).abs() < 0.01,
            "÷2 must NOT alter current playback speed"
        );
        let halved_bpm_loop_len = src.decks[0].loop_end - src.decks[0].loop_start;
        assert!(
            (halved_bpm_loop_len - 192_000.0).abs() < 1.0,
            "4-beat loop at 60 BPM should be 192_000 frames, got {halved_bpm_loop_len}"
        );

        // Trigger ×2 -> BPM returns to 120.0, pitch stays +6.0%, loop returns to 96_000 frames
        ctrl.send(DjRtCommand::ScaleBaseBpm {
            deck: DeckId::A,
            factor: 2.0,
        })
        .unwrap();
        src.render_block_48k(&mut call_buf, &mut phone_buf);

        assert!((src.decks[0].base_bpm - 120.0).abs() < 0.05);
        assert!(
            (ctrl.atomics.decks[0].pitch_percent.load(Ordering::Relaxed) - 6.0).abs() < 1e-4,
            "×2 must NOT change current pitch_percent"
        );
        let doubled_bpm_loop_len = src.decks[0].loop_end - src.decks[0].loop_start;
        assert!(
            (doubled_bpm_loop_len - 96_000.0).abs() < 1.0,
            "4-beat loop back at 120 BPM should be 96_000 frames, got {doubled_bpm_loop_len}"
        );
    }

    #[test]
    fn smart_sync_deck_aligns_across_octaves_without_half_or_double_stretch() {
        let cfg = DjConfig::default();
        let (ctrl, mut src, _reclaim) = DjController::create(&cfg);
        let track_a = make_sine_track(330.0, 0.4, 48_000 * 2);
        let track_b = make_sine_track(440.0, 0.4, 48_000 * 2);

        // Case 1: Deck A detected at double-time (210.0) vs Master Deck B (103.4)
        ctrl.send(DjRtCommand::LoadTrack {
            deck: DeckId::A,
            audio: Arc::clone(&track_a),
            base_bpm: 210.0,
        })
        .unwrap();
        ctrl.send(DjRtCommand::LoadTrack {
            deck: DeckId::B,
            audio: Arc::clone(&track_b),
            base_bpm: 103.4,
        })
        .unwrap();
        ctrl.send(DjRtCommand::SyncDeck { deck: DeckId::A })
            .unwrap();

        let mut call_buf = [0.0_f32; 512];
        let mut phone_buf = [0.0_f32; 512];
        src.render_block_48k(&mut call_buf, &mut phone_buf);

        let pitch_a = ctrl.atomics.decks[0].pitch_percent.load(Ordering::Relaxed);
        assert!(
            pitch_a.abs() < 5.0 && (pitch_a - (-1.5238)).abs() < 0.15,
            "SYNC must match nearest octave (~-1.52%), not stretch to -50%: got {pitch_a}"
        );

        // Case 2: Deck A at half-time (58.6) vs Master Deck B (120.0)
        ctrl.send(DjRtCommand::SetBaseBpm {
            deck: DeckId::A,
            bpm: 58.6,
        })
        .unwrap();
        ctrl.send(DjRtCommand::SetBaseBpm {
            deck: DeckId::B,
            bpm: 120.0,
        })
        .unwrap();
        ctrl.send(DjRtCommand::SyncDeck { deck: DeckId::A })
            .unwrap();
        src.render_block_48k(&mut call_buf, &mut phone_buf);

        let pitch_a_half = ctrl.atomics.decks[0].pitch_percent.load(Ordering::Relaxed);
        assert!(
            pitch_a_half.abs() < 5.0 && (pitch_a_half - 2.389).abs() < 0.15,
            "SYNC must match nearest octave (~+2.39%), not stretch to +50%: got {pitch_a_half}"
        );
    }
}
