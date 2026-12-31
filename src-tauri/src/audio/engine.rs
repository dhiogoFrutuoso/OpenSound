use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread;
use std::time::Duration;

use atomic_float::AtomicF32;
use ringbuf::traits::{Consumer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter};

use crate::audio::apo_bridge::{ApoBridgeTelemetry, ApoSharedBridge};
use crate::audio::dj::{DjController, DjRtCommand};
use crate::audio::dsp::{
    db_to_linear, linear_to_db, ramp_frames, soft_limit, GainRamp, MIN_DB_MUTE, RAMP_DURATION_MS,
    TARGET_CHANNELS, TARGET_SAMPLE_RATE,
};
use crate::audio::midi::MidiManager;
use crate::audio::mixer::MixerEngine;
use crate::audio::wasapi;
use crate::audio::{decode_file, DecodedAudio};
use crate::error::{AppError, AppResult};
use crate::models::{
    ApoConfig, ApoInjectionMode, AudioAppSession, AudioDeviceInfo, DjConfig, MasterBusConfig,
    MeterPayload, MixerBusId, MixerConfig, MixerDevicesSnapshot, MixerMeterFrame, PreviewState,
    StripConfig, VoiceStateEvent,
};

/// Pre-allocated fixed polyphonic slots on the audio callback thread (zero heap growth).
const MAX_EFFECT_VOICES: usize = 32;
const RING_CAPACITY: usize = 256;
const SFX_MASTER_MIN_DB: f32 = -60.0;
const SFX_MASTER_MAX_DB: f32 = 6.0;
const SFX_MASTER_RAMP_MS: f32 = 3.0;

/// Lock-free commands sent from control threads into the real-time Voicepad generator.
enum AudioCommand {
    TriggerEffect {
        token: u64,
        audio: Arc<DecodedAudio>,
        gain: f32,
    },
    PlayPreview {
        token: u64,
        audio: Arc<DecodedAudio>,
        gain: f32,
    },
    PausePreview,
    ResumePreview,
    SeekPreview {
        target_frame: f64,
    },
    SetPreviewGain {
        token: u64,
        gain: f32,
    },
    StopPreview,
    StopAll,
}

/// Tiny `Copy` lifecycle notifications emitted by the audio callback without allocation.
#[derive(Debug, Clone, Copy)]
enum VoiceLifecycleEvent {
    EffectFinished { token: u64 },
    PreviewFinished { token: u64 },
    AllStopped,
}

/// Shared lock-free atomics between the real-time Voicepad generator and control/telemetry threads.
struct SharedAtomics {
    master_volume_bits: AtomicU32,
    sfx_master_gain: AtomicF32,
    peak_l_bits: AtomicU32,
    peak_r_bits: AtomicU32,
    preview_playing: AtomicBool,
    preview_pos_ms: AtomicU64,
    preview_token: AtomicU64,
}

impl SharedAtomics {
    fn new(initial_master_volume: f32, initial_sfx_gain_db: f32) -> Self {
        let clamped_sfx_db = if initial_sfx_gain_db.is_finite() {
            initial_sfx_gain_db.clamp(SFX_MASTER_MIN_DB, SFX_MASTER_MAX_DB)
        } else {
            0.0
        };
        Self {
            master_volume_bits: AtomicU32::new(initial_master_volume.clamp(0.0, 1.5).to_bits()),
            sfx_master_gain: AtomicF32::new(db_to_linear(clamped_sfx_db)),
            peak_l_bits: AtomicU32::new(0.0_f32.to_bits()),
            peak_r_bits: AtomicU32::new(0.0_f32.to_bits()),
            preview_playing: AtomicBool::new(false),
            preview_pos_ms: AtomicU64::new(0),
            preview_token: AtomicU64::new(0),
        }
    }

    #[inline]
    fn master_volume(&self) -> f32 {
        f32::from_bits(self.master_volume_bits.load(Ordering::Relaxed))
    }

    #[inline]
    fn sfx_master_gain(&self) -> f32 {
        self.sfx_master_gain.load(Ordering::Relaxed)
    }

    #[inline]
    fn set_sfx_master_gain_db(&self, gain_db: f32) -> f32 {
        let clamped = if gain_db.is_finite() {
            gain_db.clamp(SFX_MASTER_MIN_DB, SFX_MASTER_MAX_DB)
        } else {
            0.0
        };
        self.sfx_master_gain
            .store(db_to_linear(clamped), Ordering::Relaxed);
        clamped
    }

    /// Lock-free peak accumulation from the real-time audio thread.
    #[inline]
    fn update_peaks(&self, peak_l: f32, peak_r: f32) {
        atomic_max_f32(&self.peak_l_bits, peak_l);
        atomic_max_f32(&self.peak_r_bits, peak_r);
    }

    /// Atomically reads and resets the stereo peak meters on the telemetry thread.
    fn take_peaks(&self) -> (f32, f32) {
        let l = f32::from_bits(
            self.peak_l_bits
                .swap(0.0_f32.to_bits(), Ordering::Relaxed),
        );
        let r = f32::from_bits(
            self.peak_r_bits
                .swap(0.0_f32.to_bits(), Ordering::Relaxed),
        );
        (l, r)
    }
}

#[inline]
fn atomic_max_f32(slot: &AtomicU32, value: f32) {
    let mut current_bits = slot.load(Ordering::Relaxed);
    loop {
        let current = f32::from_bits(current_bits);
        if value <= current {
            break;
        }
        match slot.compare_exchange_weak(
            current_bits,
            value.to_bits(),
            Ordering::Relaxed,
            Ordering::Relaxed,
        ) {
            Ok(_) => break,
            Err(actual) => current_bits = actual,
        }
    }
}

/// Real-time effect slot owned strictly by the real-time audio thread (no `String`, no locks).
struct EffectSlot {
    token: u64,
    audio: Arc<DecodedAudio>,
    frame_pos: f64,
    gain_ramp: GainRamp,
    stopping: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PreviewTransition {
    None,
    Pausing,
    Stopping,
    Seeking(u64), // target frame bit-cast as f64::to_bits()
}

/// Real-time seekable preview slot owned strictly by the real-time audio thread.
struct PreviewSlot {
    token: u64,
    audio: Arc<DecodedAudio>,
    frame_pos: f64,
    target_gain: f32,
    gain_ramp: GainRamp,
    is_playing: bool,
    transition: PreviewTransition,
}

/// Strictly lock-free, zero-allocation Phase 1 Voicepad generator running at canonical 48 kHz
/// stereo f32 directly inside the Phase 2 unified `MixerEngine` internal strip.
pub struct VoicepadRealtimeSource {
    cmd_cons: HeapCons<AudioCommand>,
    reclaim_prod: HeapProd<Arc<DecodedAudio>>,
    lifecycle_prod: HeapProd<VoiceLifecycleEvent>,
    atomics: Arc<SharedAtomics>,
    effect_slots: [Option<EffectSlot>; MAX_EFFECT_VOICES],
    preview_slot: Option<PreviewSlot>,
    master_ramp: GainRamp,
    sfx_master_ramp: GainRamp,
    ramp_len: usize,
    sfx_ramp_len: usize,
    next_evict_cursor: usize,
}

impl VoicepadRealtimeSource {
    fn new(
        cmd_cons: HeapCons<AudioCommand>,
        reclaim_prod: HeapProd<Arc<DecodedAudio>>,
        lifecycle_prod: HeapProd<VoiceLifecycleEvent>,
        atomics: Arc<SharedAtomics>,
    ) -> Self {
        let initial_master = atomics.master_volume();
        let initial_sfx = atomics.sfx_master_gain();
        Self {
            cmd_cons,
            reclaim_prod,
            lifecycle_prod,
            atomics,
            effect_slots: [const { None }; MAX_EFFECT_VOICES],
            preview_slot: None,
            master_ramp: GainRamp::new(initial_master),
            sfx_master_ramp: GainRamp::new(initial_sfx),
            ramp_len: ramp_frames(TARGET_SAMPLE_RATE, RAMP_DURATION_MS),
            sfx_ramp_len: ramp_frames(TARGET_SAMPLE_RATE, SFX_MASTER_RAMP_MS),
            next_evict_cursor: 0,
        }
    }

    #[inline]
    fn reclaim_audio(&mut self, audio: Arc<DecodedAudio>) {
        // Hand `Arc<DecodedAudio>` back to the background reclaim thread so `Drop` never frees
        // memory on the real-time audio thread.
        let _ = self.reclaim_prod.try_push(audio);
    }

    #[inline]
    fn notify_lifecycle(&mut self, event: VoiceLifecycleEvent) {
        let _ = self.lifecycle_prod.try_push(event);
    }

    fn drain_commands(&mut self) {
        while let Some(cmd) = self.cmd_cons.try_pop() {
            match cmd {
                AudioCommand::TriggerEffect { token, audio, gain } => {
                    self.spawn_effect_slot(token, audio, gain);
                }
                AudioCommand::PlayPreview { token, audio, gain } => {
                    if let Some(old) = self.preview_slot.take() {
                        let old_token = old.token;
                        self.reclaim_audio(old.audio);
                        self.notify_lifecycle(VoiceLifecycleEvent::PreviewFinished {
                            token: old_token,
                        });
                    }
                    let mut ramp = GainRamp::new(0.0);
                    ramp.set_target(gain, self.ramp_len / 2);
                    self.preview_slot = Some(PreviewSlot {
                        token,
                        audio,
                        frame_pos: 0.0,
                        target_gain: gain,
                        gain_ramp: ramp,
                        is_playing: true,
                        transition: PreviewTransition::None,
                    });
                    self.atomics.preview_token.store(token, Ordering::Relaxed);
                    self.atomics.preview_pos_ms.store(0, Ordering::Relaxed);
                    self.atomics.preview_playing.store(true, Ordering::Relaxed);
                }
                AudioCommand::PausePreview => {
                    if let Some(preview) = self.preview_slot.as_mut() {
                        if preview.is_playing {
                            preview.gain_ramp.set_target(0.0, self.ramp_len);
                            preview.transition = PreviewTransition::Pausing;
                        }
                    }
                }
                AudioCommand::ResumePreview => {
                    if let Some(preview) = self.preview_slot.as_mut() {
                        preview.is_playing = true;
                        preview.transition = PreviewTransition::None;
                        preview
                            .gain_ramp
                            .set_target(preview.target_gain, self.ramp_len);
                        self.atomics.preview_playing.store(true, Ordering::Relaxed);
                    }
                }
                AudioCommand::SeekPreview { target_frame } => {
                    if let Some(preview) = self.preview_slot.as_mut() {
                        let max_frame = preview.audio.frame_count().saturating_sub(1) as f64;
                        let clamped = target_frame.clamp(0.0, max_frame);
                        if preview.is_playing {
                            preview.gain_ramp.set_target(0.0, self.ramp_len / 2);
                            preview.transition = PreviewTransition::Seeking(clamped.to_bits());
                        } else {
                            preview.frame_pos = clamped;
                            let ms =
                                ((clamped / f64::from(TARGET_SAMPLE_RATE)) * 1000.0).round() as u64;
                            self.atomics.preview_pos_ms.store(ms, Ordering::Relaxed);
                        }
                    }
                }
                AudioCommand::SetPreviewGain { token, gain } => {
                    if let Some(preview) = self.preview_slot.as_mut() {
                        if preview.token == token {
                            preview.target_gain = gain;
                            if preview.transition == PreviewTransition::None {
                                preview.gain_ramp.set_target(gain, self.ramp_len);
                            }
                        }
                    }
                }
                AudioCommand::StopPreview => {
                    if let Some(preview) = self.preview_slot.as_mut() {
                        preview.gain_ramp.set_target(0.0, self.ramp_len);
                        preview.transition = PreviewTransition::Stopping;
                    }
                }
                AudioCommand::StopAll => {
                    for slot in self.effect_slots.iter_mut().flatten() {
                        slot.stopping = true;
                        slot.gain_ramp.set_target(0.0, self.ramp_len);
                    }
                    if let Some(preview) = self.preview_slot.as_mut() {
                        preview.gain_ramp.set_target(0.0, self.ramp_len);
                        preview.transition = PreviewTransition::Stopping;
                    }
                    self.notify_lifecycle(VoiceLifecycleEvent::AllStopped);
                }
            }
        }
    }

    fn spawn_effect_slot(&mut self, token: u64, audio: Arc<DecodedAudio>, gain: f32) {
        let target_idx = self
            .effect_slots
            .iter()
            .position(|slot| slot.is_none())
            .unwrap_or_else(|| {
                let idx = self.next_evict_cursor % MAX_EFFECT_VOICES;
                self.next_evict_cursor = self.next_evict_cursor.wrapping_add(1);
                idx
            });

        if let Some(evicted) = self.effect_slots[target_idx].take() {
            let evicted_token = evicted.token;
            self.reclaim_audio(evicted.audio);
            self.notify_lifecycle(VoiceLifecycleEvent::EffectFinished {
                token: evicted_token,
            });
        }

        self.effect_slots[target_idx] = Some(EffectSlot {
            token,
            audio,
            frame_pos: 0.0,
            gain_ramp: GainRamp::new(gain),
            stopping: false,
        });
    }

    #[inline]
    fn render_stereo_frame(&mut self) -> (f32, f32) {
        let mut sfx_l = 0.0_f32;
        let mut sfx_r = 0.0_f32;

        // 1. Polyphonic SFX bus (Voicepad pads + DJ Mini-Dock pads)
        for slot_opt in self.effect_slots.iter_mut() {
            let mut finished = false;
            if let Some(slot) = slot_opt.as_mut() {
                let total_frames = slot.audio.frame_count();
                if total_frames == 0 || slot.frame_pos >= total_frames as f64 {
                    finished = true;
                } else {
                    let g = slot.gain_ramp.next_value();
                    let (l, r) =
                        sample_stereo_interpolated(&slot.audio.samples, total_frames, slot.frame_pos);
                    sfx_l += l * g;
                    sfx_r += r * g;
                    slot.frame_pos += 1.0;

                    if slot.stopping && slot.gain_ramp.is_finished() {
                        finished = true;
                    }
                }
            }
            if finished {
                if let Some(done) = slot_opt.take() {
                    let done_token = done.token;
                    let _ = self.reclaim_prod.try_push(done.audio);
                    let _ = self
                        .lifecycle_prod
                        .try_push(VoiceLifecycleEvent::EffectFinished { token: done_token });
                }
            }
        }

        // Apply dedicated lock-free SFX master gain (3 ms anti-click ramp, -60 dB = silence)
        let sfx_master = self.sfx_master_ramp.next_value();
        let mut mix_l = sfx_l * sfx_master;
        let mut mix_r = sfx_r * sfx_master;

        // 2. Preview bus (Sons/Beats & MyInstants remote preview)
        let mut release_preview = false;
        if let Some(preview) = self.preview_slot.as_mut() {
            if preview.is_playing || preview.transition != PreviewTransition::None {
                let total_frames = preview.audio.frame_count();
                if total_frames == 0 || preview.frame_pos >= total_frames as f64 {
                    preview.is_playing = false;
                    preview.frame_pos = 0.0;
                    preview.transition = PreviewTransition::None;
                    self.atomics.preview_playing.store(false, Ordering::Relaxed);
                    self.atomics.preview_pos_ms.store(0, Ordering::Relaxed);
                    release_preview = true;
                } else {
                    let g = preview.gain_ramp.next_value();
                    let (l, r) = sample_stereo_interpolated(
                        &preview.audio.samples,
                        total_frames,
                        preview.frame_pos,
                    );
                    mix_l += l * g;
                    mix_r += r * g;
                    preview.frame_pos += 1.0;

                    if preview.gain_ramp.is_finished() {
                        match preview.transition {
                            PreviewTransition::None => {}
                            PreviewTransition::Pausing => {
                                preview.is_playing = false;
                                preview.transition = PreviewTransition::None;
                                self.atomics.preview_playing.store(false, Ordering::Relaxed);
                            }
                            PreviewTransition::Stopping => {
                                preview.is_playing = false;
                                preview.transition = PreviewTransition::None;
                                self.atomics.preview_playing.store(false, Ordering::Relaxed);
                                self.atomics.preview_pos_ms.store(0, Ordering::Relaxed);
                                release_preview = true;
                            }
                            PreviewTransition::Seeking(target_bits) => {
                                preview.frame_pos = f64::from_bits(target_bits);
                                preview.transition = PreviewTransition::None;
                                preview
                                    .gain_ramp
                                    .set_target(preview.target_gain, self.ramp_len / 2);
                            }
                        }
                    }
                }
            }
        }

        if release_preview {
            if let Some(done) = self.preview_slot.take() {
                let done_token = done.token;
                self.reclaim_audio(done.audio);
                self.notify_lifecycle(VoiceLifecycleEvent::PreviewFinished { token: done_token });
            }
        }

        let master = self.master_ramp.next_value();
        (soft_limit(mix_l * master), soft_limit(mix_r * master))
    }

    /// Renders an interleaved 48 kHz f32 stereo block directly into the Mixer's Internal Strip.
    pub fn render_block_48k(&mut self, output: &mut [f32]) {
        self.drain_commands();
        let target_master = self.atomics.master_volume();
        self.master_ramp.set_target(target_master, self.ramp_len);
        let target_sfx = self.atomics.sfx_master_gain();
        self.sfx_master_ramp
            .set_target(target_sfx, self.sfx_ramp_len);

        let mut peak_l = 0.0_f32;
        let mut peak_r = 0.0_f32;

        for frame in output.as_chunks_mut::<TARGET_CHANNELS>().0 {
            let (l, r) = self.render_stereo_frame();
            frame[0] = l;
            frame[1] = r;
            peak_l = peak_l.max(l.abs());
            peak_r = peak_r.max(r.abs());
        }

        if peak_l > 0.0 || peak_r > 0.0 {
            self.atomics.update_peaks(peak_l, peak_r);
        }
        if let Some(preview) = &self.preview_slot {
            let pos_ms = ((preview.frame_pos / f64::from(TARGET_SAMPLE_RATE)) * 1000.0)
                .round()
                .max(0.0) as u64;
            self.atomics
                .preview_pos_ms
                .store(pos_ms.min(preview.audio.duration_ms), Ordering::Relaxed);
        }
    }
}

#[inline]
fn sample_stereo_interpolated(samples: &[f32], total_frames: usize, pos: f64) -> (f32, f32) {
    let i0 = (pos.floor() as usize).min(total_frames - 1);
    let i1 = (i0 + 1).min(total_frames - 1);
    let frac = (pos - i0 as f64) as f32;

    let base0 = i0 * TARGET_CHANNELS;
    let base1 = i1 * TARGET_CHANNELS;

    let l = samples[base0] + (samples[base1] - samples[base0]) * frac;
    let r = samples[base0 + 1] + (samples[base1 + 1] - samples[base0 + 1]) * frac;
    (l, r)
}

/// Control-thread metadata for active voices (never accessed by the real-time audio thread).
#[derive(Default)]
struct VoiceRegistry {
    active_effects: HashMap<u64, String>,
    preview_meta: Option<PreviewMeta>,
}

#[derive(Clone)]
struct PreviewMeta {
    token: u64,
    item_id: Option<String>,
    remote_url: Option<String>,
    duration_ms: u64,
}

impl VoiceRegistry {
    fn snapshot(&self, atomics: &SharedAtomics) -> VoiceStateEvent {
        let mut active_ids: Vec<String> = self
            .active_effects
            .values()
            .cloned()
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        active_ids.sort();

        let preview = match &self.preview_meta {
            Some(meta) if atomics.preview_token.load(Ordering::Relaxed) == meta.token => {
                PreviewState {
                    item_id: meta.item_id.clone(),
                    remote_url: meta.remote_url.clone(),
                    is_playing: atomics.preview_playing.load(Ordering::Relaxed),
                    position_ms: atomics
                        .preview_pos_ms
                        .load(Ordering::Relaxed)
                        .min(meta.duration_ms),
                    duration_ms: meta.duration_ms,
                }
            }
            Some(meta) => PreviewState {
                item_id: meta.item_id.clone(),
                remote_url: meta.remote_url.clone(),
                is_playing: false,
                position_ms: 0,
                duration_ms: meta.duration_ms,
            },
            None => PreviewState::default(),
        };

        VoiceStateEvent {
            active_ids,
            preview,
        }
    }
}

/// Unified lock-free audio engine uniting Phase 1 Voicepad, Phase 2 Multi-App Mixer,
/// Phase 3 Dual-Deck Battle DJ + MIDI, and Windows APO Direct Microphone Injection.
pub struct AudioEngine {
    atomics: Arc<SharedAtomics>,
    cmd_prod: Mutex<HeapProd<AudioCommand>>,
    registry: Arc<Mutex<VoiceRegistry>>,
    ram_cache: Arc<RwLock<HashMap<String, Arc<DecodedAudio>>>>,
    mixer: MixerEngine,
    dj: Arc<DjController>,
    apo_bridge: Mutex<Option<ApoSharedBridge>>,
    midi: MidiManager,
    next_token: AtomicU64,
}

impl AudioEngine {
    pub fn new(
        _initial_volume: f32,
        initial_sfx_gain_db: f32,
        initial_device: Option<String>,
        initial_mixer: &MixerConfig,
        initial_apo: &ApoConfig,
        initial_dj: &DjConfig,
        app: AppHandle,
    ) -> AppResult<Self> {
        // Voicepad internal generator runs at unity (1.0); dedicated `sfx_master_gain` scales
        // Voicepad & Mini-Dock effects independently of DJ Decks A and B.
        let atomics = Arc::new(SharedAtomics::new(1.0, initial_sfx_gain_db));
        let registry = Arc::new(Mutex::new(VoiceRegistry::default()));
        let ram_cache = Arc::new(RwLock::new(HashMap::new()));

        let (c_prod, c_cons) = HeapRb::<AudioCommand>::new(RING_CAPACITY).split();
        let (r_prod, mut r_cons) = HeapRb::<Arc<DecodedAudio>>::new(RING_CAPACITY).split();
        let (l_prod, mut l_cons) = HeapRb::<VoiceLifecycleEvent>::new(RING_CAPACITY).split();

        let voicepad_source =
            VoicepadRealtimeSource::new(c_cons, r_prod, l_prod, Arc::clone(&atomics));

        // Phase 3 Block A: Dual-Deck Battle DJ lock-free engine
        let (dj, dj_source, dj_reclaim_cons) = DjController::create(initial_dj);

        // Phase 3 Block B: Native Windows APO Shared Memory bridge (best-effort)
        let apo_bridge = ApoSharedBridge::start().ok();
        if let Some(ref bridge) = apo_bridge {
            let mode = if initial_apo.enabled {
                initial_apo.mode
            } else {
                ApoInjectionMode::PassThrough
            };
            bridge.set_mode(mode);
        }
        let apo_sink = apo_bridge.as_ref().map(ApoSharedBridge::realtime_sink);

        // Boot unified 48 kHz Mixer Engine driving Voicepad + DJ + WASAPI + APO Direct Mic
        let mixer = MixerEngine::start(
            initial_mixer,
            initial_apo,
            initial_dj,
            initial_device.as_deref(),
            voicepad_source,
            dj_source,
            Arc::clone(&dj),
            dj_reclaim_cons,
            apo_sink,
        )?;
        let a1_meter_tap = mixer.a1_meter_tap();

        // Phase 3 USB MIDI controller manager
        let midi = MidiManager::new(
            Arc::clone(&dj),
            initial_dj.midi_mappings.clone(),
            app.clone(),
        );
        if let Some(ref saved_midi) = initial_dj.midi_device_name {
            let _ = midi.connect_by_name(Some(saved_midi.as_str()));
        }

        // Background reclamation & push-telemetry thread for Voicepad & Footer Master A1 (~30 Hz active, 0 Hz idle)
        let atomics_for_tel = Arc::clone(&atomics);
        let registry_for_tel = Arc::clone(&registry);

        thread::Builder::new()
            .name("opensound-audio-telemetry".to_string())
            .spawn(move || {
                let mut last_state = VoiceStateEvent::default();
                let mut last_meter_nonzero = false;

                loop {
                    thread::sleep(Duration::from_millis(33));

                    // Reclaim dropped `Arc<DecodedAudio>` buffers safely off the audio thread
                    while let Some(buf) = r_cons.try_pop() {
                        drop(buf);
                    }

                    if let Ok(mut reg) = registry_for_tel.lock() {
                        while let Some(ev) = l_cons.try_pop() {
                            match ev {
                                VoiceLifecycleEvent::EffectFinished { token } => {
                                    reg.active_effects.remove(&token);
                                }
                                VoiceLifecycleEvent::PreviewFinished { token } => {
                                    if reg
                                        .preview_meta
                                        .as_ref()
                                        .is_some_and(|m| m.token == token)
                                    {
                                        reg.preview_meta = None;
                                    }
                                }
                                VoiceLifecycleEvent::AllStopped => {
                                    reg.active_effects.clear();
                                    reg.preview_meta = None;
                                }
                            }
                        }

                        let current = reg.snapshot(&atomics_for_tel);
                        if current != last_state {
                            let _ = app.emit("audio:voice-state", &current);
                            last_state = current;
                        }
                    }

                    // Drain internal peaks and publish Master A1 peaks to GlobalFooter VU meter
                    let _ = atomics_for_tel.take_peaks();
                    let (peak_l, peak_r) = a1_meter_tap.take_peaks();
                    let is_nonzero = peak_l > 0.0005 || peak_r > 0.0005;
                    if is_nonzero || last_meter_nonzero {
                        let _ = app.emit("audio:meter", MeterPayload { peak_l, peak_r });
                        last_meter_nonzero = is_nonzero;
                    }
                }
            })
            .map_err(|e| {
                AppError::Audio(format!("Falha ao iniciar thread de telemetria de áudio: {e}"))
            })?;

        Ok(Self {
            atomics,
            cmd_prod: Mutex::new(c_prod),
            registry,
            ram_cache,
            mixer,
            dj,
            apo_bridge: Mutex::new(apo_bridge),
            midi,
            next_token: AtomicU64::new(1),
        })
    }

    fn push_command(&self, cmd: AudioCommand) -> AppResult<()> {
        let mut prod = self
            .cmd_prod
            .lock()
            .map_err(|_| AppError::LockPoisoned("audio_cmd"))?;
        prod.try_push(cmd).map_err(|_| {
            AppError::Audio("Fila de comandos de áudio cheia; tente novamente.".to_string())
        })
    }

    fn alloc_token(&self) -> u64 {
        self.next_token.fetch_add(1, Ordering::Relaxed)
    }

    // -------------------------------------------------------------------------
    // Phase 1 Compatible Device & Master Controls (Synced with Master Bus A1)
    // -------------------------------------------------------------------------

    /// Lists all available Windows audio output devices (backed by WASAPI Render endpoints).
    pub fn list_output_devices(&self) -> AppResult<Vec<AudioDeviceInfo>> {
        let snapshot = wasapi::list_mixer_devices()?;
        Ok(snapshot
            .render_devices
            .into_iter()
            .map(|d| AudioDeviceInfo {
                name: d.name,
                is_default: d.is_default,
            })
            .collect())
    }

    /// Switches the primary monitor output device (Master Bus A1) on the fly.
    pub fn set_output_device(&self, device_name: Option<String>) -> AppResult<String> {
        let target = device_name
            .filter(|s| !s.trim().is_empty())
            .or_else(|| Some(wasapi::DEFAULT_DEVICE_SENTINEL.to_string()));
        let attached = self.mixer.set_master_device(MixerBusId::A1, target)?;
        match attached {
            Some((_, resolved_name)) => Ok(resolved_name),
            None => Err(AppError::Audio(
                "Nenhum dispositivo de saída de áudio encontrado.".to_string(),
            )),
        }
    }

    pub fn current_device_name(&self) -> Option<String> {
        self.mixer.active_master_device_name(MixerBusId::A1)
    }

    /// Syncs `MASTER OUT` (`0.0..=1.5`) directly to Master Bus A1 (`gain_db` and `muted`).
    pub fn set_master_volume(&self, volume: f32) -> (f32, bool) {
        let clamped = volume.clamp(0.0, 1.5);
        let muted = clamped <= 0.001;
        let gain_db = if muted {
            MIN_DB_MUTE
        } else {
            linear_to_db(clamped).clamp(MIN_DB_MUTE, 12.0)
        };
        self.mixer.set_a1_master_gain_and_mute(gain_db, muted);
        (gain_db, muted)
    }

    /// Lock-free dedicated Voicepad & Mini-Dock SFX master gain (`-60 dB` = silence to `+6 dB`).
    /// Does not affect DJ Decks A and B.
    pub fn set_sfx_master_gain_db(&self, gain_db: f32) -> f32 {
        self.atomics.set_sfx_master_gain_db(gain_db)
    }

    pub fn suspend_all_wasapi_streams(&self) {
        self.mixer.suspend_all_wasapi_streams();
    }

    pub fn trigger_reconnect_all_streams(&self) {
        self.mixer.trigger_reconnect_all_streams();
    }

    pub fn reinitialize_all_audio_streams(
        &self,
        mixer_cfg: &MixerConfig,
        apo_cfg: &ApoConfig,
        dj_cfg: &DjConfig,
        fallback_a1_device: Option<&str>,
    ) {
        self.mixer
            .reinitialize_all_audio_streams(mixer_cfg, apo_cfg, dj_cfg, fallback_a1_device);
    }

    // -------------------------------------------------------------------------
    // Phase 2 Mixer Delegations
    // -------------------------------------------------------------------------

    pub fn list_mixer_devices(&self) -> AppResult<MixerDevicesSnapshot> {
        wasapi::list_mixer_devices()
    }

    pub fn list_audio_sessions(&self) -> AppResult<Vec<AudioAppSession>> {
        wasapi::list_audio_sessions()
    }

    pub fn apply_strip_config(&self, strip: &StripConfig) {
        self.mixer.apply_strip_config(strip);
    }

    pub fn apply_master_config(&self, master: &MasterBusConfig) {
        self.mixer.apply_master_config(master);
    }

    pub fn sync_mixer_strips(&self, cfg: &MixerConfig) {
        self.mixer.sync_strip_slots_from_config(cfg);
    }

    pub fn deactivate_strip(&self, strip_id: &str) {
        self.mixer.deactivate_strip(strip_id);
    }

    pub fn set_strip_hardware_device(
        &self,
        strip_id: &str,
        device_id: Option<String>,
    ) -> AppResult<()> {
        self.mixer.set_strip_hardware_device(strip_id, device_id)
    }

    pub fn set_strip_app_process(&self, strip_id: &str, pid: Option<u32>) -> AppResult<()> {
        self.mixer.set_strip_app_process(strip_id, pid)
    }

    pub fn set_master_bus_device(
        &self,
        bus_id: MixerBusId,
        device_id: Option<String>,
    ) -> AppResult<Option<(String, String)>> {
        self.mixer.set_master_device(bus_id, device_id)
    }

    pub fn subscribe_mixer_meters(&self, channel: Channel<MixerMeterFrame>) -> AppResult<()> {
        self.mixer.subscribe_meters(channel)
    }

    pub fn unsubscribe_mixer_meters(&self) {
        self.mixer.unsubscribe_meters();
    }

    // -------------------------------------------------------------------------
    // Phase 1 Voicepad Cache, SFX & Preview Controls (100% Preserved)
    // -------------------------------------------------------------------------

    pub fn preload_effect(&self, item_id: &str, path: &Path) -> AppResult<u64> {
        let decoded = Arc::new(decode_file(path)?);
        let duration_ms = decoded.duration_ms;
        if let Ok(mut cache) = self.ram_cache.write() {
            cache.insert(item_id.to_string(), decoded);
        }
        Ok(duration_ms)
    }

    pub fn get_cached_effect(&self, item_id: &str) -> Option<Arc<DecodedAudio>> {
        self.ram_cache
            .read()
            .ok()
            .and_then(|c| c.get(item_id).cloned())
    }

    pub fn insert_cached_effect(&self, item_id: &str, audio: Arc<DecodedAudio>) {
        if let Ok(mut cache) = self.ram_cache.write() {
            cache.insert(item_id.to_string(), audio);
        }
    }

    pub fn evict_effect(&self, item_id: &str) {
        if let Ok(mut cache) = self.ram_cache.write() {
            cache.remove(item_id);
        }
    }

    pub fn retain_effects(&self, valid_ids: &HashSet<String>) {
        if let Ok(mut cache) = self.ram_cache.write() {
            cache.retain(|k, _| valid_ids.contains(k));
        }
    }

    pub fn is_effect_cached(&self, item_id: &str) -> bool {
        self.ram_cache
            .read()
            .map(|c| c.contains_key(item_id))
            .unwrap_or(false)
    }

    pub fn trigger_decoded_effect(
        &self,
        item_id: &str,
        audio: Arc<DecodedAudio>,
        gain_db: f32,
    ) -> AppResult<()> {
        let token = self.alloc_token();
        let gain = db_to_linear(gain_db);

        if let Ok(mut reg) = self.registry.lock() {
            reg.active_effects.insert(token, item_id.to_string());
        }

        if let Err(err) = self.push_command(AudioCommand::TriggerEffect { token, audio, gain }) {
            if let Ok(mut reg) = self.registry.lock() {
                reg.active_effects.remove(&token);
            }
            return Err(err);
        }
        Ok(())
    }

    pub fn trigger_effect(
        &self,
        item_id: &str,
        fallback_path: &Path,
        gain_db: f32,
    ) -> AppResult<()> {
        let audio = match self.get_cached_effect(item_id) {
            Some(cached) => cached,
            None => {
                let decoded = Arc::new(decode_file(fallback_path)?);
                self.insert_cached_effect(item_id, Arc::clone(&decoded));
                decoded
            }
        };
        self.trigger_decoded_effect(item_id, audio, gain_db)
    }

    pub fn resume_if_current_preview(&self, item_id: &str, gain_db: f32) -> Option<PreviewState> {
        let token = {
            let reg = self.registry.lock().ok()?;
            let meta = reg.preview_meta.as_ref()?;
            if meta.item_id.as_deref() != Some(item_id) {
                return None;
            }
            meta.token
        };

        let _ = self.push_command(AudioCommand::SetPreviewGain {
            token,
            gain: db_to_linear(gain_db),
        });
        let _ = self.push_command(AudioCommand::ResumePreview);
        self.atomics.preview_playing.store(true, Ordering::Relaxed);
        Some(self.get_voice_state().preview)
    }

    pub fn play_decoded_local_preview(
        &self,
        item_id: &str,
        audio: Arc<DecodedAudio>,
        gain_db: f32,
    ) -> AppResult<PreviewState> {
        let token = self.alloc_token();
        let duration_ms = audio.duration_ms;
        let gain = db_to_linear(gain_db);

        self.push_command(AudioCommand::PlayPreview { token, audio, gain })?;
        self.atomics.preview_token.store(token, Ordering::Relaxed);
        self.atomics.preview_pos_ms.store(0, Ordering::Relaxed);
        self.atomics.preview_playing.store(true, Ordering::Relaxed);

        if let Ok(mut reg) = self.registry.lock() {
            reg.preview_meta = Some(PreviewMeta {
                token,
                item_id: Some(item_id.to_string()),
                remote_url: None,
                duration_ms,
            });
        }

        Ok(self.get_voice_state().preview)
    }

    pub fn play_decoded_remote_preview(
        &self,
        remote_url: String,
        audio: Arc<DecodedAudio>,
    ) -> AppResult<PreviewState> {
        let token = self.alloc_token();
        let duration_ms = audio.duration_ms;

        self.push_command(AudioCommand::PlayPreview {
            token,
            audio,
            gain: 1.0,
        })?;
        self.atomics.preview_token.store(token, Ordering::Relaxed);
        self.atomics.preview_pos_ms.store(0, Ordering::Relaxed);
        self.atomics.preview_playing.store(true, Ordering::Relaxed);

        if let Ok(mut reg) = self.registry.lock() {
            reg.preview_meta = Some(PreviewMeta {
                token,
                item_id: None,
                remote_url: Some(remote_url),
                duration_ms,
            });
        }

        Ok(self.get_voice_state().preview)
    }

    pub fn pause_preview(&self) {
        let _ = self.push_command(AudioCommand::PausePreview);
    }

    pub fn resume_preview(&self) {
        let _ = self.push_command(AudioCommand::ResumePreview);
    }

    pub fn seek_preview(&self, position_ms: u64) {
        let target_frame = (position_ms as f64 / 1000.0) * f64::from(TARGET_SAMPLE_RATE);
        let _ = self.push_command(AudioCommand::SeekPreview { target_frame });
    }

    pub fn update_preview_gain(&self, item_id: &str, gain_db: f32) {
        let token = self.registry.lock().ok().and_then(|reg| {
            let meta = reg.preview_meta.as_ref()?;
            if meta.item_id.as_deref() == Some(item_id) {
                Some(meta.token)
            } else {
                None
            }
        });

        if let Some(token) = token {
            let _ = self.push_command(AudioCommand::SetPreviewGain {
                token,
                gain: db_to_linear(gain_db),
            });
        }
    }

    pub fn stop_preview(&self) {
        let _ = self.push_command(AudioCommand::StopPreview);
    }

    pub fn stop_all(&self) {
        let _ = self.push_command(AudioCommand::StopAll);
        let _ = self.dj.send(DjRtCommand::StopAll);
    }

    pub fn get_voice_state(&self) -> VoiceStateEvent {
        self.registry
            .lock()
            .map(|reg| reg.snapshot(&self.atomics))
            .unwrap_or_default()
    }

    // -------------------------------------------------------------------------
    // Phase 3: DJ Dual-Deck, Isolated CUE, MIDI & Windows APO Accessors
    // -------------------------------------------------------------------------

    pub fn dj(&self) -> &Arc<DjController> {
        &self.dj
    }

    pub fn midi(&self) -> &MidiManager {
        &self.midi
    }

    pub fn set_dj_cue_device(
        &self,
        device_id: Option<String>,
    ) -> AppResult<Option<(String, String)>> {
        self.mixer.set_cue_output_device(device_id)
    }

    pub fn set_apo_mode(&self, mode: ApoInjectionMode) {
        if let Ok(guard) = self.apo_bridge.lock() {
            if let Some(ref bridge) = *guard {
                bridge.set_mode(mode);
            }
        }
    }

    pub fn ensure_apo_bridge_ready(&self, mode: ApoInjectionMode) -> AppResult<()> {
        let mut guard = self
            .apo_bridge
            .lock()
            .map_err(|_| AppError::LockPoisoned("apo_bridge"))?;
        if guard.is_none() {
            let bridge = ApoSharedBridge::start()?;
            bridge.set_mode(mode);
            let sink = bridge.realtime_sink();
            self.mixer.set_apo_sink(Some(sink));
            *guard = Some(bridge);
        } else if let Some(ref bridge) = *guard {
            bridge.set_mode(mode);
        }
        Ok(())
    }

    pub fn apo_telemetry(&self) -> ApoBridgeTelemetry {
        self.apo_bridge
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(ApoSharedBridge::telemetry))
            .unwrap_or_default()
    }

    pub fn sync_apo_routing(&self, mixer_cfg: &MixerConfig, apo_cfg: &ApoConfig) {
        self.mixer.sync_apo_routing(mixer_cfg, apo_cfg);
        if let Ok(guard) = self.apo_bridge.lock() {
            if let Some(ref bridge) = *guard {
                bridge.set_mode(if apo_cfg.enabled {
                    apo_cfg.mode
                } else {
                    ApoInjectionMode::PassThrough
                });
            }
        }
    }
}

#[cfg(test)]
pub(crate) struct VoicepadTestController {
    cmd_prod: HeapProd<AudioCommand>,
    atomics: Arc<SharedAtomics>,
    _reclaim_cons: HeapCons<Arc<DecodedAudio>>,
    _lifecycle_cons: HeapCons<VoiceLifecycleEvent>,
}

#[cfg(test)]
impl VoicepadTestController {
    pub(crate) fn trigger_constant_sfx(&mut self, value: f32, frames: usize) {
        let audio = Arc::new(DecodedAudio {
            samples: vec![value; frames * TARGET_CHANNELS],
            sample_rate: TARGET_SAMPLE_RATE,
            channels: TARGET_CHANNELS,
            duration_ms: ((frames as u64) * 1000) / u64::from(TARGET_SAMPLE_RATE),
        });
        let _ = self.cmd_prod.try_push(AudioCommand::TriggerEffect {
            token: 1,
            audio,
            gain: 1.0,
        });
    }

    pub(crate) fn set_sfx_gain_db(&self, db: f32) -> f32 {
        self.atomics.set_sfx_master_gain_db(db)
    }
}

#[cfg(test)]
pub(crate) struct VoicepadTestHarness {
    pub source: VoicepadRealtimeSource,
    pub ctrl: VoicepadTestController,
}

#[cfg(test)]
impl VoicepadTestHarness {
    pub(crate) fn new(initial_sfx_db: f32) -> Self {
        let atomics = Arc::new(SharedAtomics::new(1.0, initial_sfx_db));
        let (cmd_prod, cmd_cons) = HeapRb::<AudioCommand>::new(64).split();
        let (r_prod, r_cons) = HeapRb::<Arc<DecodedAudio>>::new(64).split();
        let (l_prod, l_cons) = HeapRb::<VoiceLifecycleEvent>::new(64).split();
        let source = VoicepadRealtimeSource::new(cmd_cons, r_prod, l_prod, Arc::clone(&atomics));
        Self {
            source,
            ctrl: VoicepadTestController {
                cmd_prod,
                atomics,
                _reclaim_cons: r_cons,
                _lifecycle_cons: l_cons,
            },
        }
    }

    pub(crate) fn trigger_constant_sfx(&mut self, value: f32, frames: usize) {
        self.ctrl.trigger_constant_sfx(value, frames);
    }

    pub(crate) fn set_sfx_gain_db(&self, db: f32) -> f32 {
        self.ctrl.set_sfx_gain_db(db)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sfx_master_gain_ramps_smoothly_mutes_at_minus_60db_and_boosts_at_plus_6db() {
        let mut h = VoicepadTestHarness::new(0.0);
        h.trigger_constant_sfx(0.4, 8_192);

        let mut block = [0.0_f32; 512]; // 256 stereo frames
        h.source.render_block_48k(&mut block);
        assert!(
            (block[510] - 0.4).abs() < 1e-4,
            "Expected unity 0.4 at 0.0 dB, got {}",
            block[510]
        );

        // Mute at -60 dB -> must ramp smoothly over 3 ms (144 frames) and reach exact 0.0
        h.set_sfx_gain_db(-60.0);
        h.source.render_block_48k(&mut block);
        assert!(
            block[0] > 0.35 && block[140] < 0.25 && block[140] > 0.05,
            "Expected smooth 3 ms anti-click ramp, got start={} mid={}",
            block[0],
            block[140]
        );
        assert!(
            block[510].abs() < 1e-6 && block[511].abs() < 1e-6,
            "Expected total silence at -60 dB after 3 ms ramp, got {}",
            block[510]
        );

        // Boost to +6 dB (~1.995x -> ~0.798)
        h.set_sfx_gain_db(6.0);
        h.source.render_block_48k(&mut block);
        assert!(
            block[510] > 0.78 && block[510] < 0.82,
            "Expected ~0.798 at +6 dB, got {}",
            block[510]
        );
    }
}
