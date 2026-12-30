use std::f32::consts::TAU;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use atomic_float::AtomicF32;
use ringbuf::traits::{Consumer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use tauri::ipc::Channel;

use crate::audio::decoder::DecodedAudio;
use crate::audio::dj_dsp::{
    crossfader_gains, sample_hermite_stereo, DjBipolarFilter, DjFxRack, DjThreeBandIsolator,
    WsolaKeyLock,
};
use crate::audio::dsp::{db_to_linear, ramp_frames, soft_limit, GainRamp, TARGET_CHANNELS, TARGET_SAMPLE_RATE};
use crate::error::{AppError, AppResult};
use crate::models::{
    CrossfaderCurve, DeckId, DjConfig, DjDeckTelemetry, DjFxTarget, DjFxType, DjTelemetryFrame,
};

const DJ_CMD_CAPACITY: usize = 256;
const XFADE_FRAMES: usize = 144; // 3.0 ms anti-click micro-crossfade @ 48 kHz
const BEAT_CUT_RAMP_MS: f32 = 2.0; // 2.0 ms crisp anti-click transform cut
const PLATTER_RAD_PER_SEC_NOMINAL: f32 = TAU * (33.3333 / 60.0); // Authentic 33 1/3 RPM vinyl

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

    // Live telemetry (RT -> 60 FPS Channel)
    pub loaded: AtomicBool,
    pub playing: AtomicBool,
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
            loaded: AtomicBool::new(false),
            playing: AtomicBool::new(false),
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
            cue_enabled: self.cue_enabled.load(Ordering::Relaxed),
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

    // Vinyl physics
    jog_touched: bool,
    jog_velocity: f32,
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

    // Beat Cut & Echo Out
    beat_cut_active: bool,
    echo_out_active: bool,
    echo_out_ramp: GainRamp,

    // 3 ms micro-crossfade state for click-free jumps (Hot Cue / Slip / Loop Wrap)
    xfade_from_pos: f64,
    xfade_remaining: usize,

    // Smooth gain ramps & per-deck DSP
    transport_ramp: GainRamp,
    cut_ramp: GainRamp,
    channel_gain_ramp: GainRamp,
    eq: DjThreeBandIsolator,
    filter: DjBipolarFilter,
    wsola: WsolaKeyLock,
    ramp_len: usize,
    cut_ramp_len: usize,
}

impl RealtimeDeck {
    fn new() -> Self {
        Self {
            audio: None,
            base_bpm: 120.0,
            playing: false,
            playhead: 0.0,
            slip_playhead: 0.0,
            platter_angle: 0.0,
            jog_touched: false,
            jog_velocity: 0.0,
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
            beat_cut_active: false,
            echo_out_active: false,
            echo_out_ramp: GainRamp::new(1.0),
            xfade_from_pos: 0.0,
            xfade_remaining: 0,
            transport_ramp: GainRamp::new(0.0),
            cut_ramp: GainRamp::new(1.0),
            channel_gain_ramp: GainRamp::new(1.0),
            eq: DjThreeBandIsolator::new(TARGET_SAMPLE_RATE),
            filter: DjBipolarFilter::new(TARGET_SAMPLE_RATE),
            wsola: WsolaKeyLock::new(),
            ramp_len: ramp_frames(TARGET_SAMPLE_RATE, 3.0),
            cut_ramp_len: ramp_frames(TARGET_SAMPLE_RATE, BEAT_CUT_RAMP_MS),
        }
    }

    #[inline]
    fn frames_per_beat(&self) -> f64 {
        let bpm = self.base_bpm.clamp(55.0, 210.0) as f64;
        (f64::from(TARGET_SAMPLE_RATE) * 60.0) / bpm
    }

    #[inline]
    fn is_slip_diverged(&self) -> bool {
        self.jog_touched
            || self.roll_active
            || self.loop_active
            || self.reverse_active
            || self.backspin_active
            || self.brake_active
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

    fn render_block(
        &mut self,
        out_block: &mut [f32],
        atomics: &DeckAtomicState,
    ) -> (f32, f32) {
        let Some(audio) = self.audio.clone() else {
            out_block.fill(0.0);
            atomics.loaded.store(false, Ordering::Relaxed);
            atomics.playing.store(false, Ordering::Relaxed);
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

        let chan_gain = db_to_linear(atomics.gain_db.load(Ordering::Relaxed).clamp(-60.0, 12.0));
        self.channel_gain_ramp.set_target(chan_gain, self.ramp_len);
        self.cut_ramp.set_target(
            if self.beat_cut_active { 0.0 } else { 1.0 },
            self.cut_ramp_len,
        );
        self.echo_out_ramp.set_target(
            if self.echo_out_active { 0.0 } else { 1.0 },
            self.ramp_len * 3,
        );

        let active_motion = self.playing || self.jog_touched || self.backspin_active;
        self.transport_ramp
            .set_target(if active_motion { 1.0 } else { 0.0 }, self.ramp_len);

        let mut peak_l = 0.0_f32;
        let mut peak_r = 0.0_f32;
        let mut last_speed = 0.0_f32;

        for frame in out_block.as_chunks_mut::<TARGET_CHANNELS>().0 {
            // Compute instantaneous playback speed (turntable physics)
            let speed: f32 = if self.jog_touched {
                // Direct scratch control with gentle decay toward 0 when finger stops moving
                let v = self.jog_velocity;
                self.jog_velocity *= 0.992;
                v
            } else if self.backspin_active {
                let v = self.backspin_velocity;
                self.backspin_velocity *= 0.99993; // Natural heavy-platter friction curve (~0.7s)
                if self.backspin_velocity.abs() < 0.25 {
                    self.backspin_active = false;
                    self.backspin_velocity = 0.0;
                    if slip_enabled && self.playing {
                        let target = self.slip_playhead;
                        self.jump_with_xfade(target);
                    }
                }
                v
            } else if self.brake_active {
                if self.brake_speed > 0.0 {
                    self.brake_speed = (self.brake_speed - self.brake_decel_per_frame).max(0.0);
                }
                self.brake_speed * pitch_ratio
            } else if self.playing {
                // Decay temporary jog nudge smoothly
                self.nudge_offset *= 0.9992;
                let base_dir = if self.reverse_active { -1.0 } else { 1.0 };
                base_dir * (pitch_ratio + self.nudge_offset).clamp(0.4, 1.6)
            } else {
                0.0
            };

            last_speed = speed;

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

            let t_gain = self.transport_ramp.next_value();
            let c_gain = self.cut_ramp.next_value();
            let ch_gain = self.channel_gain_ramp.next_value();
            let eo_gain = self.echo_out_ramp.next_value();

            if t_gain <= 1e-6 && speed.abs() <= 1e-5 {
                frame[0] = 0.0;
                frame[1] = 0.0;
                continue;
            }

            // Sample playback: Pure Rust WSOLA Key Lock when forward-playing with pitch shift,
            // otherwise 4-point Cubic Hermite interpolation for crisp scratch/reverse/normal playback.
            let use_wsola = key_lock
                && !self.jog_touched
                && !self.backspin_active
                && !self.brake_active
                && !self.reverse_active
                && speed > 0.45
                && (speed - 1.0).abs() > 0.002;

            let (mut s_l, mut s_r) = if use_wsola {
                self.wsola
                    .next_frame(&audio.samples, total_frames, self.playhead)
            } else {
                sample_hermite_stereo(&audio.samples, total_frames, self.playhead)
            };

            // 3 ms click-free micro-crossfade on Hot Cue / Slip / Loop jumps
            if self.xfade_remaining > 0 {
                let alpha =
                    1.0 - (self.xfade_remaining as f32) / (XFADE_FRAMES as f32);
                let (old_l, old_r) =
                    sample_hermite_stereo(&audio.samples, total_frames, self.xfade_from_pos);
                s_l = old_l * (1.0 - alpha) + s_l * alpha;
                s_r = old_r * (1.0 - alpha) + s_r * alpha;
                self.xfade_from_pos =
                    (self.xfade_from_pos + 1.0).clamp(0.0, (total_frames - 1) as f64);
                self.xfade_remaining -= 1;
            }

            // Advance playhead & handle Beat Roll / Auto-Loop boundaries
            self.playhead += f64::from(speed);
            self.platter_angle = (self.platter_angle
                + speed * (PLATTER_RAD_PER_SEC_NOMINAL / (TARGET_SAMPLE_RATE as f32)))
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
                && self.playhead >= self.loop_end
            {
                let over = self.playhead - self.loop_end;
                self.jump_with_xfade(self.loop_start + over);
            }

            // Track end/start boundaries
            if self.playhead < 0.0 {
                self.playhead = 0.0;
                if self.backspin_active {
                    self.backspin_active = false;
                    self.backspin_velocity = 0.0;
                }
            } else if self.playhead >= (total_frames - 1) as f64 {
                self.playhead = (total_frames - 1) as f64;
                if !self.jog_touched {
                    self.playing = false;
                    self.loop_active = false;
                    self.roll_active = false;
                }
            }

            // Per-deck DSP chain: 3-Band Isolator EQ -> Bipolar Filter -> Channel/Cut/EchoOut gain
            let (eq_l, eq_r) = self.eq.process(s_l, s_r);
            let (flt_l, flt_r) = self.filter.process(eq_l, eq_r, filter_val);
            let final_gain = t_gain * c_gain * ch_gain * eo_gain;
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
/// directly inside `MixerRealtimeKernel`. Produces isolated `master_out` (for Internal Strip)
/// AND `cue_out` (for dedicated PFL headphones — NEVER leaking to B1/B2).
pub struct DjRealtimeSource {
    cmd_cons: HeapCons<DjRtCommand>,
    reclaim_prod: HeapProd<Arc<DecodedAudio>>,
    atomics: Arc<SharedDjAtomics>,
    decks: [RealtimeDeck; 2],
    fx_rack: DjFxRack,
    echo_out_deck: Option<usize>,
    xfader_ramp_a: GainRamp,
    xfader_ramp_b: GainRamp,
    ramp_len: usize,
    deck_a_buf: [f32; 512], // 256 stereo frames pre-allocated
    deck_b_buf: [f32; 512],
}

impl DjRealtimeSource {
    fn new(
        cmd_cons: HeapCons<DjRtCommand>,
        reclaim_prod: HeapProd<Arc<DecodedAudio>>,
        atomics: Arc<SharedDjAtomics>,
    ) -> Self {
        Self {
            cmd_cons,
            reclaim_prod,
            atomics,
            decks: [RealtimeDeck::new(), RealtimeDeck::new()],
            fx_rack: DjFxRack::new(TARGET_SAMPLE_RATE),
            echo_out_deck: None,
            xfader_ramp_a: GainRamp::new(0.707),
            xfader_ramp_b: GainRamp::new(0.707),
            ramp_len: ramp_frames(TARGET_SAMPLE_RATE, 2.5),
            deck_a_buf: [0.0; 512],
            deck_b_buf: [0.0; 512],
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
                    d.base_bpm = base_bpm.clamp(55.0, 210.0);
                    d.playing = false;
                    d.playhead = 0.0;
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
                }
                DjRtCommand::UnloadTrack { deck } => {
                    let idx = deck.index();
                    if let Some(old) = self.decks[idx].audio.take() {
                        self.reclaim_audio(old);
                    }
                    self.decks[idx].playing = false;
                    self.decks[idx].playhead = 0.0;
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
                    self.decks[idx].base_bpm = bpm.clamp(55.0, 210.0);
                }
                DjRtCommand::JogTouch { deck, active } => {
                    let idx = deck.index();
                    let slip = self.atomics.decks[idx].slip_enabled.load(Ordering::Relaxed);
                    let d = &mut self.decks[idx];
                    d.jog_touched = active;
                    if active {
                        d.jog_velocity = 0.0;
                        d.backspin_active = false;
                        d.brake_active = false;
                    } else {
                        d.jog_velocity = 0.0;
                        d.snap_back_to_slip_if_enabled(slip);
                    }
                }
                DjRtCommand::JogVelocity { deck, velocity } => {
                    let idx = deck.index();
                    self.decks[idx].jog_velocity = velocity.clamp(-12.0, 12.0);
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
                        let len = (d.frames_per_beat() * f64::from(beats.clamp(0.03125, 4.0)))
                            .max(256.0);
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
                    let my_base = self.decks[idx].base_bpm.max(40.0);
                    let required_ratio = (target_eff_bpm / my_base).clamp(0.5, 1.5);
                    let required_pitch_pct = ((required_ratio - 1.0) * 100.0).clamp(-50.0, 50.0);
                    self.atomics.decks[idx]
                        .pitch_percent
                        .store(required_pitch_pct, Ordering::Relaxed);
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
                }
            }
        }
    }

    /// Renders one 48 kHz stereo block into BOTH:
    /// - `master_out` -> summed into the Phase 2 Mixer Internal Strip (`Voicepad & DJ`)
    /// - `cue_out` -> routed EXCLUSIVELY to the configured headphone PFL bus (NEVER B1/B2)
    pub fn render_block_48k(&mut self, master_out: &mut [f32], cue_out: &mut [f32]) {
        self.drain_commands();

        let len = master_out.len().min(self.deck_a_buf.len());
        let buf_a = &mut self.deck_a_buf[..len];
        let buf_b = &mut self.deck_b_buf[..len];

        // 1. Render Deck A and Deck B independently (pre-crossfader -> clean PFL CUE!)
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

        // Prime echo tail continuously when Echo is armed on Deck A/B or Echo Out is active
        if self.echo_out_deck == Some(0) && !self.decks[0].echo_out_ramp.is_finished() {
            self.fx_rack.prime_echo_from_block(buf_a, bpm_a, fx_div);
        } else if self.echo_out_deck == Some(1) && !self.decks[1].echo_out_ramp.is_finished() {
            self.fx_rack.prime_echo_from_block(buf_b, bpm_b, fx_div);
        }

        // Apply Deck-targeted FX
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

        // 2. Crossfader summing -> DJ Master Bus
        let xfade_pos = self.atomics.crossfader.load(Ordering::Relaxed);
        let xfade_curve = if self.atomics.crossfader_curve.load(Ordering::Relaxed) == 1 {
            CrossfaderCurve::ScratchCut
        } else {
            CrossfaderCurve::Smooth
        };
        let (target_ga, target_gb) = crossfader_gains(xfade_pos, xfade_curve);
        self.xfader_ramp_a.set_target(target_ga, self.ramp_len);
        self.xfader_ramp_b.set_target(target_gb, self.ramp_len);

        for i in (0..len).step_by(TARGET_CHANNELS) {
            let ga = self.xfader_ramp_a.next_value();
            let gb = self.xfader_ramp_b.next_value();
            master_out[i] = buf_a[i] * ga + buf_b[i] * gb;
            master_out[i + 1] = buf_a[i + 1] * ga + buf_b[i + 1] * gb;
        }

        // Apply Master-targeted FX (or Echo Out tail if target is Master)
        if fx_target == DjFxTarget::Master || self.echo_out_deck.is_some() {
            let echo_tail_only = self.echo_out_deck.is_some() && !fx_enabled;
            if fx_target == DjFxTarget::Master || echo_tail_only {
                self.fx_rack.process_block(
                    &mut master_out[..len],
                    if echo_tail_only { DjFxType::Echo } else { fx_type },
                    fx_enabled,
                    fx_wet,
                    master_bpm,
                    fx_div,
                    echo_tail_only,
                );
            }
        }

        // 3. Soft-limit DJ Master & build isolated PFL CUE mix
        let cue_a = self.atomics.decks[0].cue_enabled.load(Ordering::Relaxed);
        let cue_b = self.atomics.decks[1].cue_enabled.load(Ordering::Relaxed);
        let cue_mix = self.atomics.cue_mix.load(Ordering::Relaxed).clamp(0.0, 1.0);
        let cue_vol = self.atomics.cue_volume.load(Ordering::Relaxed).clamp(0.0, 1.5);

        let mut m_peak_l = 0.0_f32;
        let mut m_peak_r = 0.0_f32;
        let mut c_peak_l = 0.0_f32;
        let mut c_peak_r = 0.0_f32;

        for i in (0..len).step_by(TARGET_CHANNELS) {
            let ml = soft_limit(master_out[i]);
            let mr = soft_limit(master_out[i + 1]);
            master_out[i] = ml;
            master_out[i + 1] = mr;
            m_peak_l = m_peak_l.max(ml.abs());
            m_peak_r = m_peak_r.max(mr.abs());

            let mut pfl_l = 0.0_f32;
            let mut pfl_r = 0.0_f32;
            if cue_a {
                pfl_l += buf_a[i];
                pfl_r += buf_a[i + 1];
            }
            if cue_b {
                pfl_l += buf_b[i];
                pfl_r += buf_b[i + 1];
            }

            // Cue / Master headphone mix (only outputs when at least one CUE is armed or mix > 0)
            let cl = if cue_a || cue_b {
                soft_limit((pfl_l * (1.0 - cue_mix) + ml * cue_mix) * cue_vol)
            } else {
                0.0
            };
            let cr = if cue_a || cue_b {
                soft_limit((pfl_r * (1.0 - cue_mix) + mr * cue_mix) * cue_vol)
            } else {
                0.0
            };
            cue_out[i] = cl;
            cue_out[i + 1] = cr;
            c_peak_l = c_peak_l.max(cl.abs());
            c_peak_r = c_peak_r.max(cr.abs());
        }

        if len < master_out.len() {
            master_out[len..].fill(0.0);
            cue_out[len..].fill(0.0);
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
