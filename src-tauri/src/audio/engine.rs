use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, RwLock};
use std::thread;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, SampleFormat, SampleRate, Stream, StreamConfig};
use ringbuf::traits::{Consumer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use tauri::{AppHandle, Emitter};

use crate::audio::dsp::{
    db_to_linear, ramp_frames, soft_limit, GainRamp, RAMP_DURATION_MS, TARGET_CHANNELS,
    TARGET_SAMPLE_RATE,
};
use crate::audio::{decode_file, DecodedAudio};
use crate::error::{AppError, AppResult};
use crate::models::{AudioDeviceInfo, MeterPayload, PreviewState, VoiceStateEvent};

/// Pre-allocated fixed polyphonic slots on the audio callback thread (zero heap growth).
const MAX_EFFECT_VOICES: usize = 32;
const RING_CAPACITY: usize = 256;

/// Lock-free commands sent from control threads into the real-time audio callback.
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

/// Shared lock-free atomics between the real-time callback and control/telemetry threads.
struct SharedAtomics {
    master_volume_bits: AtomicU32,
    peak_l_bits: AtomicU32,
    peak_r_bits: AtomicU32,
    preview_playing: AtomicBool,
    preview_pos_ms: AtomicU64,
    preview_token: AtomicU64,
}

impl SharedAtomics {
    fn new(initial_master_volume: f32) -> Self {
        Self {
            master_volume_bits: AtomicU32::new(initial_master_volume.clamp(0.0, 1.5).to_bits()),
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
    fn set_master_volume(&self, volume: f32) {
        self.master_volume_bits
            .store(volume.clamp(0.0, 1.5).to_bits(), Ordering::Relaxed);
    }

    /// Lock-free peak accumulation from the audio callback thread.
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

/// Real-time effect slot owned strictly by the `cpal` audio thread (no `String`, no locks).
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

/// Real-time seekable preview slot owned strictly by the `cpal` audio thread.
struct PreviewSlot {
    token: u64,
    audio: Arc<DecodedAudio>,
    frame_pos: f64,
    target_gain: f32,
    gain_ramp: GainRamp,
    is_playing: bool,
    transition: PreviewTransition,
}

/// Strictly lock-free, zero-allocation real-time audio processor running inside the `cpal` callback.
/// Architecture is structured around a canonical master bus so Phase 2 (WASAPI Loopback inputs)
/// and Phase 3 (DJ Decks) can sum directly into `render_stereo_frame`.
struct RealtimeProcessor {
    cmd_cons: HeapCons<AudioCommand>,
    reclaim_prod: HeapProd<Arc<DecodedAudio>>,
    lifecycle_prod: HeapProd<VoiceLifecycleEvent>,
    atomics: Arc<SharedAtomics>,
    effect_slots: [Option<EffectSlot>; MAX_EFFECT_VOICES],
    preview_slot: Option<PreviewSlot>,
    master_ramp: GainRamp,
    frame_step: f64,
    ramp_len: usize,
    next_evict_cursor: usize,
}

impl RealtimeProcessor {
    fn new(
        cmd_cons: HeapCons<AudioCommand>,
        reclaim_prod: HeapProd<Arc<DecodedAudio>>,
        lifecycle_prod: HeapProd<VoiceLifecycleEvent>,
        atomics: Arc<SharedAtomics>,
        device_sample_rate: u32,
    ) -> Self {
        let initial_master = atomics.master_volume();
        let rate = device_sample_rate.max(8_000);
        Self {
            cmd_cons,
            reclaim_prod,
            lifecycle_prod,
            atomics,
            effect_slots: [const { None }; MAX_EFFECT_VOICES],
            preview_slot: None,
            master_ramp: GainRamp::new(initial_master),
            frame_step: f64::from(TARGET_SAMPLE_RATE) / f64::from(rate),
            ramp_len: ramp_frames(rate, RAMP_DURATION_MS),
            next_evict_cursor: 0,
        }
    }

    #[inline]
    fn reclaim_audio(&mut self, audio: Arc<DecodedAudio>) {
        // Hand `Arc<DecodedAudio>` back to the background reclaim thread so `Drop` never frees
        // memory on the real-time audio callback.
        let _ = self.reclaim_prod.try_push(audio);
    }

    #[inline]
    fn notify_lifecycle(&mut self, event: VoiceLifecycleEvent) {
        let _ = self.lifecycle_prod.try_push(event);
    }

    /// Drains all pending lock-free commands at the start of each hardware audio block.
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
                            // Short anti-click fade-out before jumping playhead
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
        // 1. Prefer an empty slot
        let target_idx = self
            .effect_slots
            .iter()
            .position(|slot| slot.is_none())
            .unwrap_or_else(|| {
                // 2. Otherwise steal in round-robin order and reclaim off-thread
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

    /// Processes a single stereo frame across all active buses with anti-click smoothing and soft limiting.
    #[inline]
    fn render_stereo_frame(&mut self) -> (f32, f32) {
        let mut mix_l = 0.0_f32;
        let mut mix_r = 0.0_f32;

        // 1. Polyphonic SFX bus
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
                    mix_l += l * g;
                    mix_r += r * g;
                    slot.frame_pos += self.frame_step;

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
                    preview.frame_pos += self.frame_step;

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

        // 3. Master bus smoothing + transparent soft limiter
        let master = self.master_ramp.next_value();
        (soft_limit(mix_l * master), soft_limit(mix_r * master))
    }

    fn render_block_f32(&mut self, data: &mut [f32], out_channels: usize) {
        self.drain_commands();
        let target_master = self.atomics.master_volume();
        self.master_ramp.set_target(target_master, self.ramp_len);

        let mut peak_l = 0.0_f32;
        let mut peak_r = 0.0_f32;
        let stride = out_channels.max(1);

        for frame in data.chunks_mut(stride) {
            let (l, r) = self.render_stereo_frame();
            peak_l = peak_l.max(l.abs());
            peak_r = peak_r.max(r.abs());
            write_frame_f32(frame, l, r);
        }

        self.publish_block_telemetry(peak_l, peak_r);
    }

    fn render_block_i16(&mut self, data: &mut [i16], out_channels: usize) {
        self.drain_commands();
        let target_master = self.atomics.master_volume();
        self.master_ramp.set_target(target_master, self.ramp_len);

        let mut peak_l = 0.0_f32;
        let mut peak_r = 0.0_f32;
        let stride = out_channels.max(1);

        for frame in data.chunks_mut(stride) {
            let (l, r) = self.render_stereo_frame();
            peak_l = peak_l.max(l.abs());
            peak_r = peak_r.max(r.abs());
            let li = (l.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
            let ri = (r.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
            match frame.len() {
                1 => frame[0] = ((i32::from(li) + i32::from(ri)) / 2) as i16,
                2 => {
                    frame[0] = li;
                    frame[1] = ri;
                }
                _ => {
                    frame.fill(0);
                    frame[0] = li;
                    frame[1] = ri;
                }
            }
        }

        self.publish_block_telemetry(peak_l, peak_r);
    }

    fn render_block_u16(&mut self, data: &mut [u16], out_channels: usize) {
        self.drain_commands();
        let target_master = self.atomics.master_volume();
        self.master_ramp.set_target(target_master, self.ramp_len);

        let mut peak_l = 0.0_f32;
        let mut peak_r = 0.0_f32;
        let stride = out_channels.max(1);

        for frame in data.chunks_mut(stride) {
            let (l, r) = self.render_stereo_frame();
            peak_l = peak_l.max(l.abs());
            peak_r = peak_r.max(r.abs());
            let lu = (((l.clamp(-1.0, 1.0) + 1.0) * 0.5) * f32::from(u16::MAX)) as u16;
            let ru = (((r.clamp(-1.0, 1.0) + 1.0) * 0.5) * f32::from(u16::MAX)) as u16;
            match frame.len() {
                1 => frame[0] = ((u32::from(lu) + u32::from(ru)) / 2) as u16,
                2 => {
                    frame[0] = lu;
                    frame[1] = ru;
                }
                _ => {
                    frame.fill(u16::MAX / 2);
                    frame[0] = lu;
                    frame[1] = ru;
                }
            }
        }

        self.publish_block_telemetry(peak_l, peak_r);
    }

    #[inline]
    fn publish_block_telemetry(&self, peak_l: f32, peak_r: f32) {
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

#[inline]
fn write_frame_f32(frame: &mut [f32], l: f32, r: f32) {
    match frame.len() {
        1 => frame[0] = (l + r) * 0.5,
        2 => {
            frame[0] = l;
            frame[1] = r;
        }
        _ => {
            frame.fill(0.0);
            frame[0] = l;
            frame[1] = r;
        }
    }
}

/// Control-thread metadata for active voices (never accessed by the real-time audio callback).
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

struct TelemetryConsumers {
    reclaim_cons: Option<HeapCons<Arc<DecodedAudio>>>,
    lifecycle_cons: Option<HeapCons<VoiceLifecycleEvent>>,
}

enum StreamControl {
    SwitchDevice {
        device_name: Option<String>,
        reply: Sender<AppResult<String>>,
    },
}

/// Lock-free polyphonic low-latency audio engine backed by CPAL + ringbuf + Symphonia.
pub struct AudioEngine {
    atomics: Arc<SharedAtomics>,
    cmd_prod: Arc<Mutex<Option<HeapProd<AudioCommand>>>>,
    registry: Arc<Mutex<VoiceRegistry>>,
    ram_cache: Arc<RwLock<HashMap<String, Arc<DecodedAudio>>>>,
    stream_tx: Mutex<Sender<StreamControl>>,
    active_device_name: Arc<RwLock<Option<String>>>,
    next_token: AtomicU64,
}

impl AudioEngine {
    pub fn new(
        initial_volume: f32,
        initial_device: Option<String>,
        app: AppHandle,
    ) -> AppResult<Self> {
        let atomics = Arc::new(SharedAtomics::new(initial_volume));
        let cmd_prod: Arc<Mutex<Option<HeapProd<AudioCommand>>>> = Arc::new(Mutex::new(None));
        let telemetry_consumers = Arc::new(Mutex::new(TelemetryConsumers {
            reclaim_cons: None,
            lifecycle_cons: None,
        }));
        let registry = Arc::new(Mutex::new(VoiceRegistry::default()));
        let ram_cache = Arc::new(RwLock::new(HashMap::new()));
        let active_device_name = Arc::new(RwLock::new(initial_device.clone()));

        let (stream_tx, stream_rx) = mpsc::channel::<StreamControl>();

        // 1. Dedicated OS thread that owns the `!Send` CPAL output stream.
        let atomics_for_host = Arc::clone(&atomics);
        let cmd_prod_for_host = Arc::clone(&cmd_prod);
        let consumers_for_host = Arc::clone(&telemetry_consumers);
        let registry_for_host = Arc::clone(&registry);
        let active_device_for_host = Arc::clone(&active_device_name);

        thread::Builder::new()
            .name("opensound-audio-host".to_string())
            .spawn(move || {
                let mut current_stream: Option<Stream> = None;

                let attach_stream = |device_name: Option<&str>| -> AppResult<(Stream, String)> {
                    let (c_prod, c_cons) = HeapRb::<AudioCommand>::new(RING_CAPACITY).split();
                    let (r_prod, r_cons) =
                        HeapRb::<Arc<DecodedAudio>>::new(RING_CAPACITY).split();
                    let (l_prod, l_cons) =
                        HeapRb::<VoiceLifecycleEvent>::new(RING_CAPACITY).split();

                    let (stream, resolved) = build_output_stream(
                        device_name,
                        c_cons,
                        r_prod,
                        l_prod,
                        Arc::clone(&atomics_for_host),
                    )?;

                    if let Ok(mut guard) = cmd_prod_for_host.lock() {
                        *guard = Some(c_prod);
                    }
                    if let Ok(mut guard) = consumers_for_host.lock() {
                        guard.reclaim_cons = Some(r_cons);
                        guard.lifecycle_cons = Some(l_cons);
                    }
                    if let Ok(mut guard) = registry_for_host.lock() {
                        guard.active_effects.clear();
                        guard.preview_meta = None;
                    }
                    atomics_for_host
                        .preview_playing
                        .store(false, Ordering::Relaxed);
                    atomics_for_host.preview_pos_ms.store(0, Ordering::Relaxed);
                    Ok((stream, resolved))
                };

                if let Ok((stream, resolved_name)) = attach_stream(initial_device.as_deref()) {
                    if let Ok(mut guard) = active_device_for_host.write() {
                        *guard = Some(resolved_name);
                    }
                    current_stream = Some(stream);
                }

                while let Ok(cmd) = stream_rx.recv() {
                    match cmd {
                        StreamControl::SwitchDevice { device_name, reply } => {
                            // Drop old stream cleanly before opening next hardware stream
                            current_stream = None;
                            match attach_stream(device_name.as_deref()) {
                                Ok((stream, resolved_name)) => {
                                    current_stream = Some(stream);
                                    if let Ok(mut guard) = active_device_for_host.write() {
                                        *guard = Some(resolved_name.clone());
                                    }
                                    let _ = reply.send(Ok(resolved_name));
                                }
                                Err(err) => {
                                    if device_name.is_some() {
                                        if let Ok((fallback_stream, fallback_name)) =
                                            attach_stream(None)
                                        {
                                            current_stream = Some(fallback_stream);
                                            if let Ok(mut guard) = active_device_for_host.write() {
                                                *guard = Some(fallback_name);
                                            }
                                        }
                                    }
                                    let _ = reply.send(Err(err));
                                }
                            }
                        }
                    }
                }
                drop(current_stream);
            })
            .map_err(|e| {
                AppError::Audio(format!("Falha ao iniciar thread do motor de áudio: {e}"))
            })?;

        // 2. Background reclamation & push-telemetry thread (~30 Hz active, 0 Hz idle).
        let atomics_for_tel = Arc::clone(&atomics);
        let consumers_for_tel = Arc::clone(&telemetry_consumers);
        let registry_for_tel = Arc::clone(&registry);

        thread::Builder::new()
            .name("opensound-audio-telemetry".to_string())
            .spawn(move || {
                let mut last_state = VoiceStateEvent::default();
                let mut last_meter_nonzero = false;

                loop {
                    thread::sleep(Duration::from_millis(33));

                    // Reclaim dropped `Arc<DecodedAudio>` buffers safely off the audio thread
                    if let Ok(mut guard) = consumers_for_tel.lock() {
                        if let Some(reclaim_cons) = guard.reclaim_cons.as_mut() {
                            while let Some(buf) = reclaim_cons.try_pop() {
                                drop(buf);
                            }
                        }
                        if let Some(lifecycle_cons) = guard.lifecycle_cons.as_mut() {
                            if let Ok(mut reg) = registry_for_tel.lock() {
                                while let Some(ev) = lifecycle_cons.try_pop() {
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
                            }
                        }
                    }

                    // Emit voice/preview state only when changed
                    if let Ok(reg) = registry_for_tel.lock() {
                        let current = reg.snapshot(&atomics_for_tel);
                        if current != last_state {
                            let _ = app.emit("audio:voice-state", &current);
                            last_state = current;
                        }
                    }

                    // Emit stereo peak meter only while active (plus one zero frame to settle)
                    let (peak_l, peak_r) = atomics_for_tel.take_peaks();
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
            cmd_prod,
            registry,
            ram_cache,
            stream_tx: Mutex::new(stream_tx),
            active_device_name,
            next_token: AtomicU64::new(1),
        })
    }

    fn push_command(&self, cmd: AudioCommand) -> AppResult<()> {
        let mut guard = self
            .cmd_prod
            .lock()
            .map_err(|_| AppError::LockPoisoned("audio_cmd"))?;
        let prod = guard.as_mut().ok_or_else(|| {
            AppError::Audio("Nenhum dispositivo de saída de áudio está ativo no momento.".to_string())
        })?;
        prod.try_push(cmd).map_err(|_| {
            AppError::Audio("Fila de comandos de áudio cheia; tente novamente.".to_string())
        })
    }

    fn alloc_token(&self) -> u64 {
        self.next_token.fetch_add(1, Ordering::Relaxed)
    }

    /// Lists all available Windows audio output devices via CPAL.
    pub fn list_output_devices(&self) -> AppResult<Vec<AudioDeviceInfo>> {
        let host = cpal::default_host();
        let default_name = host
            .default_output_device()
            .and_then(|d| d.name().ok())
            .unwrap_or_default();

        let devices = host
            .output_devices()
            .map_err(|e| AppError::Audio(format!("Falha ao enumerar dispositivos de saída: {e}")))?;

        let mut list = Vec::new();
        let mut seen = HashSet::new();

        for device in devices {
            if let Ok(name) = device.name() {
                if seen.insert(name.clone()) {
                    let is_default = name == default_name;
                    list.push(AudioDeviceInfo { name, is_default });
                }
            }
        }

        list.sort_by(|a, b| b.is_default.cmp(&a.is_default).then(a.name.cmp(&b.name)));
        Ok(list)
    }

    /// Switches the active audio output device on the fly.
    pub fn set_output_device(&self, device_name: Option<String>) -> AppResult<String> {
        let (reply_tx, reply_rx) = mpsc::channel();
        {
            let tx = self
                .stream_tx
                .lock()
                .map_err(|_| AppError::LockPoisoned("audio_stream_tx"))?;
            tx.send(StreamControl::SwitchDevice {
                device_name,
                reply: reply_tx,
            })
            .map_err(|_| {
                AppError::Audio("Canal do host de áudio foi encerrado inesperadamente.".to_string())
            })?;
        }

        reply_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| AppError::Audio("Tempo esgotado ao trocar dispositivo de áudio.".to_string()))?
    }

    pub fn current_device_name(&self) -> Option<String> {
        self.active_device_name.read().ok().and_then(|g| g.clone())
    }

    /// Sets master gain atomically (linear scalar `0.0..=1.5`, smoothed in the DSP callback).
    pub fn set_master_volume(&self, volume: f32) {
        self.atomics.set_master_volume(volume);
    }

    /// Preloads an `/efeitos` item into RAM for zero-latency triggering.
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

    /// Fires a pre-decoded `Arc<DecodedAudio>` directly into the lock-free audio queue.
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

    /// Fires an effect synchronously (used by global OS hotkeys where RAM cache is expected to hit).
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

    /// Resumes preview if the same `item_id` is already loaded. Returns `Some(PreviewState)` if handled.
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

    /// Starts preview playback from a pre-decoded local track.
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

    /// Plays a pre-decoded remote audio preview (e.g. MyInstants) without touching disk.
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

    /// Click-free `Stop All`: initiates a 4 ms fade-out across all active voices and preview.
    pub fn stop_all(&self) {
        let _ = self.push_command(AudioCommand::StopAll);
    }

    pub fn get_voice_state(&self) -> VoiceStateEvent {
        self.registry
            .lock()
            .map(|reg| reg.snapshot(&self.atomics))
            .unwrap_or_default()
    }
}

/// Resolves the requested CPAL output device (or system default) and builds a lock-free
/// output stream targeting 48,000 Hz stereo f32 while adapting cleanly to hardware capabilities.
fn build_output_stream(
    preferred_device: Option<&str>,
    cmd_cons: HeapCons<AudioCommand>,
    reclaim_prod: HeapProd<Arc<DecodedAudio>>,
    lifecycle_prod: HeapProd<VoiceLifecycleEvent>,
    atomics: Arc<SharedAtomics>,
) -> AppResult<(Stream, String)> {
    let host = cpal::default_host();

    let device: Device = if let Some(name) = preferred_device {
        host.output_devices()
            .ok()
            .and_then(|mut devs| devs.find(|d| d.name().ok().as_deref() == Some(name)))
            .or_else(|| host.default_output_device())
            .ok_or_else(|| {
                AppError::Audio("Nenhum dispositivo de saída de áudio encontrado.".to_string())
            })?
    } else {
        host.default_output_device().ok_or_else(|| {
            AppError::Audio("Nenhum dispositivo de saída padrão encontrado.".to_string())
        })?
    };

    let resolved_name = device
        .name()
        .unwrap_or_else(|_| "Dispositivo Padrão".to_string());

    let (stream_config, sample_format) = select_best_output_config(&device)?;
    let out_channels = usize::from(stream_config.channels);
    let mut processor = RealtimeProcessor::new(
        cmd_cons,
        reclaim_prod,
        lifecycle_prod,
        atomics,
        stream_config.sample_rate.0,
    );

    let err_fn = |err| {
        eprintln!("[OpenSound Audio] Erro no stream CPAL: {err}");
    };

    let stream = match sample_format {
        SampleFormat::F32 => device.build_output_stream(
            &stream_config,
            move |data: &mut [f32], _| {
                processor.render_block_f32(data, out_channels);
            },
            err_fn,
            None,
        ),
        SampleFormat::I16 => device.build_output_stream(
            &stream_config,
            move |data: &mut [i16], _| {
                processor.render_block_i16(data, out_channels);
            },
            err_fn,
            None,
        ),
        SampleFormat::U16 => device.build_output_stream(
            &stream_config,
            move |data: &mut [u16], _| {
                processor.render_block_u16(data, out_channels);
            },
            err_fn,
            None,
        ),
        other => {
            return Err(AppError::Audio(format!(
                "Formato de saída não suportado por '{resolved_name}': {other:?}"
            )));
        }
    }
    .map_err(|e| AppError::Audio(format!("Falha ao abrir stream em '{resolved_name}': {e}")))?;

    stream
        .play()
        .map_err(|e| AppError::Audio(format!("Falha ao iniciar reprodução em '{resolved_name}': {e}")))?;

    Ok((stream, resolved_name))
}

fn select_best_output_config(device: &Device) -> AppResult<(StreamConfig, SampleFormat)> {
    if let Ok(mut ranges) = device.supported_output_configs() {
        if let Some(exact) = ranges.find(|r| {
            usize::from(r.channels()) == TARGET_CHANNELS
                && r.sample_format() == SampleFormat::F32
                && r.min_sample_rate().0 <= TARGET_SAMPLE_RATE
                && r.max_sample_rate().0 >= TARGET_SAMPLE_RATE
        }) {
            let cfg = exact.with_sample_rate(SampleRate(TARGET_SAMPLE_RATE));
            return Ok((cfg.config(), SampleFormat::F32));
        }
    }

    let default_cfg = device
        .default_output_config()
        .map_err(|e| AppError::Audio(format!("Falha ao ler configuração do dispositivo: {e}")))?;
    Ok((default_cfg.config(), default_cfg.sample_format()))
}
