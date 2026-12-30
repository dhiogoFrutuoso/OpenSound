use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, RwLock};
use std::thread;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, SampleFormat, SampleRate, Stream, StreamConfig};
use tauri::{AppHandle, Emitter};

use crate::audio::{
    db_to_linear, decode_bytes, decode_file, DecodedAudio, TARGET_CHANNELS, TARGET_SAMPLE_RATE,
};
use crate::models::{AudioDeviceInfo, PreviewState, VoiceStateEvent};

/// Maximum simultaneous overlapping voices to keep CPU latency rock-solid.
const MAX_POLYPHONIC_VOICES: usize = 64;

struct ActiveVoice {
    item_id: String,
    audio: Arc<DecodedAudio>,
    /// Fractional stereo frame index in the 48kHz source buffer.
    frame_pos: f64,
    gain: f32,
}

struct PreviewVoice {
    item_id: Option<String>,
    remote_url: Option<String>,
    audio: Arc<DecodedAudio>,
    frame_pos: f64,
    gain: f32,
    is_playing: bool,
}

struct MixerState {
    master_volume: f32,
    effect_voices: Vec<ActiveVoice>,
    preview_voice: Option<PreviewVoice>,
}

impl MixerState {
    fn new(master_volume: f32) -> Self {
        Self {
            master_volume: master_volume.clamp(0.0, 1.5),
            effect_voices: Vec::with_capacity(16),
            preview_voice: None,
        }
    }

    /// Mixes one stereo frame (L, R) from all active voices and advances each voice
    /// by `frame_step` (`48000 / device_sample_rate`).
    #[inline]
    fn next_stereo_frame(&mut self, frame_step: f64) -> (f32, f32) {
        let mut mix_l = 0.0_f32;
        let mut mix_r = 0.0_f32;

        // 1. Mix polyphonic SFX voices
        let mut idx = 0;
        while idx < self.effect_voices.len() {
            let voice = &mut self.effect_voices[idx];
            let total_frames = voice.audio.frame_count();
            let pos = voice.frame_pos;
            if total_frames == 0 || pos >= total_frames as f64 {
                self.effect_voices.swap_remove(idx);
                continue;
            }

            let (l, r) = sample_stereo_interpolated(&voice.audio.samples, total_frames, pos);
            mix_l += l * voice.gain;
            mix_r += r * voice.gain;

            voice.frame_pos += frame_step;
            idx += 1;
        }

        // 2. Mix preview voice (Sons/Beats local preview or MyInstants remote preview)
        if let Some(preview) = self.preview_voice.as_mut() {
            if preview.is_playing {
                let total_frames = preview.audio.frame_count();
                let pos = preview.frame_pos;
                if total_frames == 0 || pos >= total_frames as f64 {
                    preview.is_playing = false;
                    preview.frame_pos = 0.0;
                    // Clear remote preview automatically when finished
                    if preview.item_id.is_none() {
                        self.preview_voice = None;
                    }
                } else {
                    let (l, r) =
                        sample_stereo_interpolated(&preview.audio.samples, total_frames, pos);
                    mix_l += l * preview.gain;
                    mix_r += r * preview.gain;
                    preview.frame_pos += frame_step;
                }
            }
        }

        // 3. Apply master gain + soft-clipping limiter to prevent harsh distortion
        let master = self.master_volume;
        (soft_limit(mix_l * master), soft_limit(mix_r * master))
    }

    fn snapshot(&self) -> VoiceStateEvent {
        let mut seen = HashSet::new();
        let mut active_ids = Vec::new();
        for v in &self.effect_voices {
            if seen.insert(v.item_id.clone()) {
                active_ids.push(v.item_id.clone());
            }
        }
        active_ids.sort();

        let preview = match &self.preview_voice {
            Some(p) => {
                let pos_ms = ((p.frame_pos / TARGET_SAMPLE_RATE as f64) * 1000.0)
                    .round()
                    .max(0.0) as u64;
                PreviewState {
                    item_id: p.item_id.clone(),
                    remote_url: p.remote_url.clone(),
                    is_playing: p.is_playing,
                    position_ms: pos_ms.min(p.audio.duration_ms),
                    duration_ms: p.audio.duration_ms,
                }
            }
            None => PreviewState::default(),
        };

        VoiceStateEvent {
            active_ids,
            preview,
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
fn soft_limit(x: f32) -> f32 {
    let abs = x.abs();
    if abs <= 0.95 {
        x
    } else {
        x.signum() * (0.95 + 0.05 * ((abs - 0.95) / 0.05).tanh())
    }
}

enum StreamControl {
    SwitchDevice {
        device_name: Option<String>,
        reply: Sender<Result<String, String>>,
    },
}

/// Phase 1 polyphonic low-latency audio engine backed by CPAL + Symphonia.
pub struct AudioEngine {
    mixer: Arc<Mutex<MixerState>>,
    /// RAM cache for `/efeitos` pads enabling zero-latency polyphonic triggering.
    ram_cache: Arc<RwLock<HashMap<String, Arc<DecodedAudio>>>>,
    stream_tx: Mutex<Sender<StreamControl>>,
    active_device_name: Arc<RwLock<Option<String>>>,
}

impl AudioEngine {
    pub fn new(initial_volume: f32, initial_device: Option<String>, app: AppHandle) -> Self {
        let mixer = Arc::new(Mutex::new(MixerState::new(initial_volume)));
        let ram_cache = Arc::new(RwLock::new(HashMap::new()));
        let active_device_name = Arc::new(RwLock::new(initial_device.clone()));

        let (stream_tx, stream_rx) = mpsc::channel::<StreamControl>();

        // Dedicated OS thread that owns the CPAL Stream (keeps `!Send` streams safe).
        let mixer_for_stream = Arc::clone(&mixer);
        let active_device_for_thread = Arc::clone(&active_device_name);
        thread::Builder::new()
            .name("opensound-audio-host".to_string())
            .spawn(move || {
                let mut current_stream: Option<Stream> = None;

                if let Ok((stream, resolved_name)) =
                    build_output_stream(initial_device.as_deref(), Arc::clone(&mixer_for_stream))
                {
                    if let Ok(mut guard) = active_device_for_thread.write() {
                        *guard = Some(resolved_name);
                    }
                    current_stream = Some(stream);
                }

                while let Ok(cmd) = stream_rx.recv() {
                    match cmd {
                        StreamControl::SwitchDevice { device_name, reply } => {
                            // Drop previous stream before opening the new device
                            current_stream = None;
                            match build_output_stream(
                                device_name.as_deref(),
                                Arc::clone(&mixer_for_stream),
                            ) {
                                Ok((stream, resolved_name)) => {
                                    current_stream = Some(stream);
                                    if let Ok(mut guard) = active_device_for_thread.write() {
                                        *guard = Some(resolved_name.clone());
                                    }
                                    let _ = reply.send(Ok(resolved_name));
                                }
                                Err(err) => {
                                    // Attempt fallback to default output device if preferred failed
                                    if device_name.is_some() {
                                        if let Ok((fallback_stream, fallback_name)) =
                                            build_output_stream(None, Arc::clone(&mixer_for_stream))
                                        {
                                            current_stream = Some(fallback_stream);
                                            if let Ok(mut guard) = active_device_for_thread.write()
                                            {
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
            .expect("Falha ao iniciar thread do motor de áudio");

        // Lightweight playback telemetry emitter (emits only when state changes)
        let mixer_for_events = Arc::clone(&mixer);
        thread::Builder::new()
            .name("opensound-audio-telemetry".to_string())
            .spawn(move || {
                let mut last_state = VoiceStateEvent::default();
                loop {
                    thread::sleep(Duration::from_millis(60));
                    let current = match mixer_for_events.lock() {
                        Ok(guard) => guard.snapshot(),
                        Err(_) => continue,
                    };
                    if current != last_state {
                        let _ = app.emit("audio:voice-state", &current);
                        last_state = current;
                    }
                }
            })
            .expect("Falha ao iniciar thread de telemetria de áudio");

        Self {
            mixer,
            ram_cache,
            stream_tx: Mutex::new(stream_tx),
            active_device_name,
        }
    }

    /// Lists all available Windows audio output devices via CPAL.
    pub fn list_output_devices(&self) -> Result<Vec<AudioDeviceInfo>, String> {
        let host = cpal::default_host();
        let default_name = host
            .default_output_device()
            .and_then(|d| d.name().ok())
            .unwrap_or_default();

        let devices = host
            .output_devices()
            .map_err(|e| format!("Falha ao enumerar dispositivos de saída: {}", e))?;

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

        // Keep default device at the top for clarity
        list.sort_by(|a, b| b.is_default.cmp(&a.is_default).then(a.name.cmp(&b.name)));
        Ok(list)
    }

    /// Switches the active audio output device on the fly.
    pub fn set_output_device(&self, device_name: Option<String>) -> Result<String, String> {
        let (reply_tx, reply_rx) = mpsc::channel();
        {
            let tx = self
                .stream_tx
                .lock()
                .map_err(|_| "Canal do motor de áudio indisponível".to_string())?;
            tx.send(StreamControl::SwitchDevice {
                device_name,
                reply: reply_tx,
            })
            .map_err(|_| "Falha ao enviar comando ao motor de áudio".to_string())?;
        }

        reply_rx
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "Tempo esgotado ao trocar dispositivo de áudio".to_string())?
    }

    pub fn current_device_name(&self) -> Option<String> {
        self.active_device_name.read().ok().and_then(|g| g.clone())
    }

    /// Sets master gain (linear scalar, typically `0.0`..=`1.5`).
    pub fn set_master_volume(&self, volume: f32) {
        if let Ok(mut state) = self.mixer.lock() {
            state.master_volume = volume.clamp(0.0, 1.5);
        }
    }

    /// Preloads an `/efeitos` item into RAM for zero-latency triggering.
    pub fn preload_effect(&self, item_id: &str, path: &Path) -> Result<u64, String> {
        let decoded = Arc::new(decode_file(path)?);
        let duration_ms = decoded.duration_ms;
        if let Ok(mut cache) = self.ram_cache.write() {
            cache.insert(item_id.to_string(), decoded);
        }
        Ok(duration_ms)
    }

    /// Removes an item from the RAM cache (e.g., when deleted or moved).
    pub fn evict_effect(&self, item_id: &str) {
        if let Ok(mut cache) = self.ram_cache.write() {
            cache.remove(item_id);
        }
    }

    /// Keeps only the provided set of IDs in the RAM cache.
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

    /// Fires a sound effect polyphonically. Uses RAM cache if present, otherwise decodes and caches it.
    pub fn trigger_effect(
        &self,
        item_id: &str,
        fallback_path: &Path,
        gain_db: f32,
    ) -> Result<(), String> {
        let cached = self
            .ram_cache
            .read()
            .ok()
            .and_then(|c| c.get(item_id).cloned());

        let audio = match cached {
            Some(a) => a,
            None => {
                let decoded = Arc::new(decode_file(fallback_path)?);
                if let Ok(mut cache) = self.ram_cache.write() {
                    cache.insert(item_id.to_string(), Arc::clone(&decoded));
                }
                decoded
            }
        };

        let gain = db_to_linear(gain_db);
        if let Ok(mut state) = self.mixer.lock() {
            if state.effect_voices.len() >= MAX_POLYPHONIC_VOICES {
                state.effect_voices.remove(0);
            }
            state.effect_voices.push(ActiveVoice {
                item_id: item_id.to_string(),
                audio,
                frame_pos: 0.0,
                gain,
            });
        }
        Ok(())
    }

    /// On-demand playback for `/sons` preview with toggle pause/resume when clicking the same item.
    pub fn play_local_preview(
        &self,
        item_id: &str,
        path: &Path,
        gain_db: f32,
    ) -> Result<PreviewState, String> {
        // If already loaded as current preview, just resume from current position
        {
            if let Ok(mut state) = self.mixer.lock() {
                if let Some(preview) = state.preview_voice.as_mut() {
                    if preview.item_id.as_deref() == Some(item_id) {
                        preview.gain = db_to_linear(gain_db);
                        preview.is_playing = true;
                        return Ok(state.snapshot().preview);
                    }
                }
            }
        }

        let decoded = Arc::new(decode_file(path)?);
        let gain = db_to_linear(gain_db);

        let mut state = self
            .mixer
            .lock()
            .map_err(|_| "Motor de áudio temporariamente indisponível".to_string())?;
        state.preview_voice = Some(PreviewVoice {
            item_id: Some(item_id.to_string()),
            remote_url: None,
            audio: decoded,
            frame_pos: 0.0,
            gain,
            is_playing: true,
        });
        Ok(state.snapshot().preview)
    }

    /// Decodes remote MP3/audio bytes in RAM and starts preview playback immediately without saving.
    pub fn play_remote_preview(
        &self,
        remote_url: String,
        bytes: Vec<u8>,
        extension_hint: Option<&str>,
    ) -> Result<PreviewState, String> {
        let decoded = Arc::new(decode_bytes(bytes, extension_hint)?);
        let mut state = self
            .mixer
            .lock()
            .map_err(|_| "Motor de áudio temporariamente indisponível".to_string())?;
        state.preview_voice = Some(PreviewVoice {
            item_id: None,
            remote_url: Some(remote_url),
            audio: decoded,
            frame_pos: 0.0,
            gain: 1.0,
            is_playing: true,
        });
        Ok(state.snapshot().preview)
    }

    pub fn pause_preview(&self) {
        if let Ok(mut state) = self.mixer.lock() {
            if let Some(preview) = state.preview_voice.as_mut() {
                preview.is_playing = false;
            }
        }
    }

    pub fn resume_preview(&self) {
        if let Ok(mut state) = self.mixer.lock() {
            if let Some(preview) = state.preview_voice.as_mut() {
                preview.is_playing = true;
            }
        }
    }

    pub fn seek_preview(&self, position_ms: u64) {
        if let Ok(mut state) = self.mixer.lock() {
            if let Some(preview) = state.preview_voice.as_mut() {
                let target_frame = (position_ms as f64 / 1000.0) * TARGET_SAMPLE_RATE as f64;
                let max_frame = preview.audio.frame_count().saturating_sub(1) as f64;
                preview.frame_pos = target_frame.clamp(0.0, max_frame);
            }
        }
    }

    pub fn update_preview_gain(&self, item_id: &str, gain_db: f32) {
        if let Ok(mut state) = self.mixer.lock() {
            if let Some(preview) = state.preview_voice.as_mut() {
                if preview.item_id.as_deref() == Some(item_id) {
                    preview.gain = db_to_linear(gain_db);
                }
            }
        }
    }

    pub fn stop_preview(&self) {
        if let Ok(mut state) = self.mixer.lock() {
            state.preview_voice = None;
        }
    }

    /// Instantly silences all active polyphonic voices and any playing preview.
    pub fn stop_all(&self) {
        if let Ok(mut state) = self.mixer.lock() {
            state.effect_voices.clear();
            state.preview_voice = None;
        }
    }

    pub fn get_voice_state(&self) -> VoiceStateEvent {
        self.mixer
            .lock()
            .map(|s| s.snapshot())
            .unwrap_or_default()
    }
}

/// Resolves the requested CPAL output device (or system default) and builds a live
/// output stream targeting 48,000 Hz stereo f32 while adapting cleanly to hardware capabilities.
fn build_output_stream(
    preferred_device: Option<&str>,
    mixer: Arc<Mutex<MixerState>>,
) -> Result<(Stream, String), String> {
    let host = cpal::default_host();

    let device: Device = if let Some(name) = preferred_device {
        host.output_devices()
            .ok()
            .and_then(|mut devs| devs.find(|d| d.name().ok().as_deref() == Some(name)))
            .or_else(|| host.default_output_device())
            .ok_or_else(|| "Nenhum dispositivo de saída de áudio encontrado".to_string())?
    } else {
        host.default_output_device()
            .ok_or_else(|| "Nenhum dispositivo de saída de áudio padrão encontrado".to_string())?
    };

    let resolved_name = device
        .name()
        .unwrap_or_else(|_| "Dispositivo Padrão".to_string());

    // Prefer 48,000 Hz, 2ch, f32 if supported by the device; otherwise use default output config.
    let (stream_config, sample_format) = select_best_output_config(&device)?;
    let out_channels = stream_config.channels as usize;
    let frame_step = TARGET_SAMPLE_RATE as f64 / stream_config.sample_rate.0 as f64;

    let err_fn = |err| {
        eprintln!("[OpenSound Audio] Erro no stream CPAL: {}", err);
    };

    let stream = match sample_format {
        SampleFormat::F32 => device.build_output_stream(
            &stream_config,
            move |data: &mut [f32], _| {
                fill_buffer_f32(data, out_channels, frame_step, &mixer);
            },
            err_fn,
            None,
        ),
        SampleFormat::I16 => device.build_output_stream(
            &stream_config,
            move |data: &mut [i16], _| {
                fill_buffer_i16(data, out_channels, frame_step, &mixer);
            },
            err_fn,
            None,
        ),
        SampleFormat::U16 => device.build_output_stream(
            &stream_config,
            move |data: &mut [u16], _| {
                fill_buffer_u16(data, out_channels, frame_step, &mixer);
            },
            err_fn,
            None,
        ),
        other => {
            return Err(format!(
                "Formato de saída CPAL não suportado pelo dispositivo '{}': {:?}",
                resolved_name, other
            ));
        }
    }
    .map_err(|e| format!("Falha ao abrir stream de áudio '{}': {}", resolved_name, e))?;

    stream
        .play()
        .map_err(|e| format!("Falha ao iniciar reprodução em '{}': {}", resolved_name, e))?;

    Ok((stream, resolved_name))
}

fn select_best_output_config(device: &Device) -> Result<(StreamConfig, SampleFormat), String> {
    if let Ok(mut ranges) = device.supported_output_configs() {
        if let Some(exact) = ranges.find(|r| {
            r.channels() == TARGET_CHANNELS as u16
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
        .map_err(|e| format!("Falha ao ler configuração padrão do dispositivo: {}", e))?;
    Ok((default_cfg.config(), default_cfg.sample_format()))
}

fn fill_buffer_f32(
    data: &mut [f32],
    out_channels: usize,
    frame_step: f64,
    mixer: &Arc<Mutex<MixerState>>,
) {
    let Ok(mut state) = mixer.try_lock() else {
        data.fill(0.0);
        return;
    };

    for frame in data.chunks_mut(out_channels.max(1)) {
        let (l, r) = state.next_stereo_frame(frame_step);
        write_frame_f32(frame, l, r);
    }
}

fn fill_buffer_i16(
    data: &mut [i16],
    out_channels: usize,
    frame_step: f64,
    mixer: &Arc<Mutex<MixerState>>,
) {
    let Ok(mut state) = mixer.try_lock() else {
        data.fill(0);
        return;
    };

    for frame in data.chunks_mut(out_channels.max(1)) {
        let (l, r) = state.next_stereo_frame(frame_step);
        let li = (l.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
        let ri = (r.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
        match frame.len() {
            1 => frame[0] = ((li as i32 + ri as i32) / 2) as i16,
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
}

fn fill_buffer_u16(
    data: &mut [u16],
    out_channels: usize,
    frame_step: f64,
    mixer: &Arc<Mutex<MixerState>>,
) {
    let Ok(mut state) = mixer.try_lock() else {
        data.fill(u16::MAX / 2);
        return;
    };

    for frame in data.chunks_mut(out_channels.max(1)) {
        let (l, r) = state.next_stereo_frame(frame_step);
        let lu = (((l.clamp(-1.0, 1.0) + 1.0) * 0.5) * u16::MAX as f32) as u16;
        let ru = (((r.clamp(-1.0, 1.0) + 1.0) * 0.5) * u16::MAX as f32) as u16;
        match frame.len() {
            1 => frame[0] = ((lu as u32 + ru as u32) / 2) as u16,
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
