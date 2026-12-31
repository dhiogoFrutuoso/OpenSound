use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, State};

use crate::audio::apo_installer::{self, APO_DIRECT_DEVICE_SENTINEL};
use crate::audio::dj::DjRtCommand;
use crate::audio::dj_dsp::analyze_track_peaks_and_bpm;
use crate::audio::{db_to_linear, decode_file, TARGET_SAMPLE_RATE, VB_CABLE_OFFICIAL_URL};
use crate::downloader;
use crate::error::{AppError, AppResult};
use crate::models::{
    ApoInjectionMode, ApoStatusSnapshot, AppConfig, AudioAppSession, AudioCategory,
    AudioDeviceInfo, BinaryProgressEvent, BinaryStatus, ChangeLibraryDirResult, CrossfaderCurve,
    DeckId, DjConfig, DjDeckLoadedPayload, DjFxTarget, DjFxType, DjTelemetryFrame,
    DownloadProgressEvent, HotCue, MidiDeviceInfo, MidiMapping, MixerBusId, MixerConfig,
    MixerDevicesSnapshot, MixerMeterFrame, MyInstantsResult, PreviewState, SoundItem, StripConfig,
    StripKind, UpdateMasterParamsPayload, UpdateSoundPayload, UpdateStripParamsPayload,
    VoiceStateEvent, YouTubeDownloadRequest, YouTubeSearchResult, DEFAULT_APP_STRIPS,
    MAX_APP_STRIPS,
};
use crate::storage;
use crate::watcher;
use crate::AppState;

// -----------------------------------------------------------------------------
// Configuration & Library Directory Management
// -----------------------------------------------------------------------------

#[tauri::command]
pub fn get_config(state: State<'_, AppState>) -> AppResult<AppConfig> {
    state
        .config
        .read()
        .map(|c| c.clone())
        .map_err(|_| AppError::LockPoisoned("config"))
}

#[tauri::command]
pub fn get_library(state: State<'_, AppState>) -> AppResult<Vec<SoundItem>> {
    state
        .library
        .read()
        .map(|l| l.items.clone())
        .map_err(|_| AppError::LockPoisoned("library"))
}

#[tauri::command]
pub fn refresh_library(
    app: AppHandle,
    state: State<'_, AppState>,
) -> AppResult<Vec<SoundItem>> {
    let lib_dir = PathBuf::from(
        &state
            .config
            .read()
            .map_err(|_| AppError::LockPoisoned("config"))?
            .library_dir,
    );
    Ok(watcher::sync_library_and_notify(&app, &lib_dir))
}

#[tauri::command]
pub fn change_library_dir(
    app: AppHandle,
    state: State<'_, AppState>,
    new_dir: String,
    move_existing: bool,
) -> AppResult<ChangeLibraryDirResult> {
    let trimmed = new_dir.trim();
    if trimmed.is_empty() {
        return Err(AppError::Validation(
            "O caminho da pasta de biblioteca não pode ser vazio.".to_string(),
        ));
    }

    let new_path = PathBuf::from(trimmed);
    let old_path = {
        let cfg = state
            .config
            .read()
            .map_err(|_| AppError::LockPoisoned("config"))?;
        PathBuf::from(&cfg.library_dir)
    };

    storage::ensure_library_subfolders(&new_path)?;

    let moved_files = if move_existing && old_path != new_path {
        state.audio.stop_all();
        storage::move_library_files(&old_path, &new_path)?
    } else {
        0
    };

    let updated_config = {
        let mut cfg = state
            .config
            .write()
            .map_err(|_| AppError::LockPoisoned("config"))?;
        cfg.library_dir = new_path.to_string_lossy().to_string();
        storage::save_config(&cfg)?;
        cfg.clone()
    };

    state.watcher.switch_directory(new_path.clone());
    let items = watcher::sync_library_and_notify(&app, &new_path);

    Ok(ChangeLibraryDirResult {
        config: updated_config,
        moved_files,
        items,
    })
}

#[tauri::command]
pub fn open_library_in_explorer(state: State<'_, AppState>) -> AppResult<()> {
    let lib_dir = state
        .config
        .read()
        .map_err(|_| AppError::LockPoisoned("config"))?
        .library_dir
        .clone();

    storage::ensure_library_subfolders(Path::new(&lib_dir))?;

    #[cfg(target_os = "windows")]
    {
        Command::new("explorer")
            .arg(&lib_dir)
            .spawn()
            .map_err(|e| AppError::io("Não foi possível abrir o Explorador de Arquivos", e))?;
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = lib_dir;
    }

    Ok(())
}

// -----------------------------------------------------------------------------
// Audio Engine Controls (Master, Output Devices, Polyphonic SFX, Preview)
// -----------------------------------------------------------------------------

#[tauri::command]
pub fn list_output_devices(state: State<'_, AppState>) -> AppResult<Vec<AudioDeviceInfo>> {
    state.audio.list_output_devices()
}

#[tauri::command]
pub fn get_active_output_device(state: State<'_, AppState>) -> Option<String> {
    state.audio.current_device_name()
}

#[tauri::command]
pub fn set_output_device(
    app: AppHandle,
    state: State<'_, AppState>,
    device_name: Option<String>,
) -> AppResult<String> {
    let attached = state
        .audio
        .set_master_bus_device(MixerBusId::A1, device_name.clone())?;
    let (resolved_id, resolved_name) = match attached {
        Some(pair) => pair,
        None => {
            let name = state.audio.set_output_device(device_name)?;
            (name.clone(), name)
        }
    };
    let mut cfg = state
        .config
        .write()
        .map_err(|_| AppError::LockPoisoned("config"))?;
    cfg.output_device = Some(resolved_name.clone());
    if let Some(a1) = cfg
        .mixer
        .masters
        .iter_mut()
        .find(|m| m.id == MixerBusId::A1)
    {
        a1.device_id = Some(resolved_id);
        a1.device_name = Some(resolved_name.clone());
    }
    storage::save_config(&cfg)?;
    let _ = app.emit("mixer:updated", &cfg.mixer);
    Ok(resolved_name)
}

#[tauri::command]
pub fn set_master_volume(
    app: AppHandle,
    state: State<'_, AppState>,
    volume: f32,
) -> AppResult<f32> {
    let clamped = volume.clamp(0.0, 1.5);
    let (gain_db, muted) = state.audio.set_master_volume(clamped);
    let mut cfg = state
        .config
        .write()
        .map_err(|_| AppError::LockPoisoned("config"))?;
    cfg.master_volume = clamped;
    if let Some(a1) = cfg
        .mixer
        .masters
        .iter_mut()
        .find(|m| m.id == MixerBusId::A1)
    {
        a1.muted = muted;
        if !muted {
            a1.gain_db = gain_db;
        }
    }
    storage::save_config(&cfg)?;
    let _ = app.emit("mixer:updated", &cfg.mixer);
    Ok(clamped)
}

/// Lock-free dedicated Voicepad & Mini-Dock SFX master gain (`-60 dB` = silence to `+6 dB`).
/// Persists to `%APPDATA%\OpenSound\config.json` when `persist == true`.
#[tauri::command]
pub fn set_sfx_master_gain(
    state: State<'_, AppState>,
    gain_db: f32,
    persist: bool,
) -> AppResult<f32> {
    let clamped = state.audio.set_sfx_master_gain_db(gain_db);
    let mut cfg = state
        .config
        .write()
        .map_err(|_| AppError::LockPoisoned("config"))?;
    cfg.sfx_master_gain_db = clamped;
    if persist {
        storage::save_config(&cfg)?;
    }
    Ok(clamped)
}

#[tauri::command]
pub async fn play_effect(state: State<'_, AppState>, id: String) -> AppResult<()> {
    let (lib_dir, item) = {
        let lib_dir = PathBuf::from(
            &state
                .config
                .read()
                .map_err(|_| AppError::LockPoisoned("config"))?
                .library_dir,
        );
        let item = state
            .library
            .read()
            .map_err(|_| AppError::LockPoisoned("library"))?
            .items
            .iter()
            .find(|i| i.id == id)
            .cloned()
            .ok_or_else(|| AppError::NotFound("Som não encontrado na biblioteca.".to_string()))?;
        (lib_dir, item)
    };

    // Fast path: RAM cache hit -> push straight to lock-free audio ringbuf
    if let Some(cached) = state.audio.get_cached_effect(&item.id) {
        return state
            .audio
            .trigger_decoded_effect(&item.id, cached, item.gain_db);
    }

    // Cache miss: decode on blocking worker pool so IPC never stalls
    let path = storage::resolve_item_path(&lib_dir, &item.relative_path);
    let decoded = tokio::task::spawn_blocking(move || decode_file(&path))
        .await
        .map_err(|e| AppError::Audio(format!("Falha na decodificação assíncrona: {e}")))??;
    let arc_audio = Arc::new(decoded);
    state
        .audio
        .insert_cached_effect(&item.id, Arc::clone(&arc_audio));
    state
        .audio
        .trigger_decoded_effect(&item.id, arc_audio, item.gain_db)
}

#[tauri::command]
pub async fn play_preview(state: State<'_, AppState>, id: String) -> AppResult<PreviewState> {
    let (lib_dir, item) = {
        let lib_dir = PathBuf::from(
            &state
                .config
                .read()
                .map_err(|_| AppError::LockPoisoned("config"))?
                .library_dir,
        );
        let item = state
            .library
            .read()
            .map_err(|_| AppError::LockPoisoned("library"))?
            .items
            .iter()
            .find(|i| i.id == id)
            .cloned()
            .ok_or_else(|| AppError::NotFound("Faixa não encontrada na biblioteca.".to_string()))?;
        (lib_dir, item)
    };

    if let Some(resumed) = state
        .audio
        .resume_if_current_preview(&item.id, item.gain_db)
    {
        return Ok(resumed);
    }

    let path = storage::resolve_item_path(&lib_dir, &item.relative_path);
    let decoded = tokio::task::spawn_blocking(move || decode_file(&path))
        .await
        .map_err(|e| AppError::Audio(format!("Falha ao decodificar faixa para preview: {e}")))??;
    state
        .audio
        .play_decoded_local_preview(&item.id, Arc::new(decoded), item.gain_db)
}

/// Real-time audio-only gain update while dragging faders/knobs (does not touch disk until commit).
#[tauri::command]
pub fn set_item_live_gain(state: State<'_, AppState>, id: String, gain_db: f32) {
    state
        .audio
        .update_preview_gain(&id, gain_db.clamp(-24.0, 12.0));
}

#[tauri::command]
pub fn pause_preview(state: State<'_, AppState>) {
    state.audio.pause_preview();
}

#[tauri::command]
pub fn resume_preview(state: State<'_, AppState>) {
    state.audio.resume_preview();
}

#[tauri::command]
pub fn seek_preview(state: State<'_, AppState>, position_ms: u64) {
    state.audio.seek_preview(position_ms);
}

#[tauri::command]
pub fn stop_preview(state: State<'_, AppState>) {
    state.audio.stop_preview();
}

#[tauri::command]
pub fn stop_all(state: State<'_, AppState>) {
    state.audio.stop_all();
}

#[tauri::command]
pub fn get_voice_state(state: State<'_, AppState>) -> VoiceStateEvent {
    state.audio.get_voice_state()
}

// -----------------------------------------------------------------------------
// Sound Item Metadata, Hotkeys & Deletion
// -----------------------------------------------------------------------------

#[tauri::command]
pub fn update_sound_item(
    app: AppHandle,
    state: State<'_, AppState>,
    payload: UpdateSoundPayload,
) -> AppResult<SoundItem> {
    let mut lib = state
        .library
        .write()
        .map_err(|_| AppError::LockPoisoned("library"))?;
    let item = lib
        .items
        .iter_mut()
        .find(|i| i.id == payload.id)
        .ok_or_else(|| AppError::NotFound("Item não encontrado na biblioteca.".to_string()))?;

    if let Some(name) = payload.name {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            item.name = trimmed.to_string();
        }
    }
    if let Some(gain_db) = payload.gain_db {
        item.gain_db = gain_db.clamp(-24.0, 12.0);
        state.audio.update_preview_gain(&item.id, item.gain_db);
    }
    if let Some(color) = payload.color {
        if color.starts_with('#') && (color.len() == 7 || color.len() == 4) {
            item.color = color;
        }
    }
    if let Some(bpm) = payload.bpm {
        if bpm.is_finite() && bpm > 0.0 {
            item.bpm = Some(bpm);
        }
    }

    let cloned = item.clone();
    storage::save_library(&lib)?;
    let _ = app.emit("library:updated", &lib.items);
    Ok(cloned)
}

#[tauri::command]
pub fn set_sound_hotkey(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    hotkey: Option<String>,
) -> AppResult<SoundItem> {
    let previous_hotkey = {
        let lib = state
            .library
            .read()
            .map_err(|_| AppError::LockPoisoned("library"))?;
        lib.items
            .iter()
            .find(|i| i.id == id)
            .ok_or_else(|| AppError::NotFound("Item não encontrado na biblioteca.".to_string()))?
            .hotkey
            .clone()
    };

    let normalized = state
        .hotkeys
        .set_item_hotkey(&app, &id, hotkey.as_deref())?;

    let persist_result = (|| -> AppResult<SoundItem> {
        let mut lib = state
            .library
            .write()
            .map_err(|_| AppError::LockPoisoned("library"))?;
        let item = lib
            .items
            .iter_mut()
            .find(|i| i.id == id)
            .ok_or_else(|| AppError::NotFound("Item não encontrado na biblioteca.".to_string()))?;

        item.hotkey = normalized;
        let cloned = item.clone();
        storage::save_library(&lib)?;
        let _ = app.emit("library:updated", &lib.items);
        Ok(cloned)
    })();

    if persist_result.is_err() {
        // Roll back OS shortcut registration if persisting library.json failed
        let _ = state
            .hotkeys
            .set_item_hotkey(&app, &id, previous_hotkey.as_deref());
    }

    persist_result
}

#[tauri::command]
pub fn delete_sound_item(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> AppResult<Vec<SoundItem>> {
    let lib_dir = PathBuf::from(
        &state
            .config
            .read()
            .map_err(|_| AppError::LockPoisoned("config"))?
            .library_dir,
    );

    let removed_rel_path = {
        let lib = state
            .library
            .read()
            .map_err(|_| AppError::LockPoisoned("library"))?;
        lib.items
            .iter()
            .find(|i| i.id == id)
            .map(|i| i.relative_path.clone())
            .ok_or_else(|| AppError::NotFound("Item não encontrado.".to_string()))?
    };

    let _ = state.hotkeys.set_item_hotkey(&app, &id, None);
    state.audio.evict_effect(&id);
    if state.audio.get_voice_state().preview.item_id.as_deref() == Some(id.as_str()) {
        state.audio.stop_preview();
    }

    let full_path = storage::resolve_item_path(&lib_dir, &removed_rel_path);
    if full_path.exists() {
        fs::remove_file(&full_path).map_err(|e| {
            AppError::io(
                format!("Falha ao excluir arquivo '{}'", full_path.display()),
                e,
            )
        })?;
    }

    Ok(watcher::sync_library_and_notify(&app, &lib_dir))
}

// -----------------------------------------------------------------------------
// Binaries, YouTube, MyInstants & Local Importer (Channel-Streamed IPC)
// -----------------------------------------------------------------------------

#[tauri::command]
pub fn check_binaries() -> AppResult<BinaryStatus> {
    downloader::check_binaries()
}

#[tauri::command]
pub async fn install_binaries(
    on_progress: Channel<BinaryProgressEvent>,
) -> AppResult<BinaryStatus> {
    downloader::install_missing_binaries(&on_progress).await
}

#[tauri::command]
pub async fn search_youtube(query: String) -> AppResult<Vec<YouTubeSearchResult>> {
    downloader::search_youtube(&query).await
}

#[tauri::command]
pub async fn download_youtube_audio(
    app: AppHandle,
    state: State<'_, AppState>,
    request: YouTubeDownloadRequest,
    on_progress: Channel<DownloadProgressEvent>,
) -> AppResult<Vec<SoundItem>> {
    let lib_dir = PathBuf::from(
        &state
            .config
            .read()
            .map_err(|_| AppError::LockPoisoned("config"))?
            .library_dir,
    );
    downloader::download_youtube_audio(&lib_dir, request, &on_progress).await?;
    Ok(watcher::sync_library_and_notify(&app, &lib_dir))
}

#[tauri::command]
pub async fn search_myinstants(query: String) -> AppResult<Vec<MyInstantsResult>> {
    downloader::search_myinstants(&query).await
}

#[tauri::command]
pub async fn preview_remote_audio(
    state: State<'_, AppState>,
    url: String,
) -> AppResult<PreviewState> {
    let current = state.audio.get_voice_state().preview;
    if current.remote_url.as_deref() == Some(url.as_str()) && current.is_playing {
        state.audio.stop_preview();
        return Ok(PreviewState::default());
    }

    let bytes = downloader::fetch_remote_audio_bytes(&url).await?;
    let ext = Path::new(&url)
        .extension()
        .and_then(|e| e.to_str())
        .map(ToString::to_string);

    let url_clone = url.clone();
    let decoded = tokio::task::spawn_blocking(move || {
        crate::audio::decode_bytes(bytes, ext.as_deref().or(Some("mp3")))
    })
    .await
    .map_err(|e| AppError::Audio(format!("Falha ao decodificar preview remoto: {e}")))??;

    // Re-encode path through play_decoded_remote? Let's keep audio engine clean:
    // Use play_remote_preview on pre-decoded or bytes — wait, we already decoded off-thread!
    // Let's call a clean helper on AudioEngine.
    state
        .audio
        .play_decoded_remote_preview(url_clone, Arc::new(decoded))
}

#[tauri::command]
pub async fn download_myinstants_sound(
    app: AppHandle,
    state: State<'_, AppState>,
    title: String,
    mp3_url: String,
    category: AudioCategory,
    on_progress: Channel<DownloadProgressEvent>,
) -> AppResult<Vec<SoundItem>> {
    let lib_dir = PathBuf::from(
        &state
            .config
            .read()
            .map_err(|_| AppError::LockPoisoned("config"))?
            .library_dir,
    );
    downloader::download_myinstants_sound(&lib_dir, &title, &mp3_url, category, &on_progress)
        .await?;
    Ok(watcher::sync_library_and_notify(&app, &lib_dir))
}

#[tauri::command]
pub fn import_local_files(
    app: AppHandle,
    state: State<'_, AppState>,
    paths: Vec<String>,
    category: AudioCategory,
) -> AppResult<Vec<SoundItem>> {
    let lib_dir = PathBuf::from(
        &state
            .config
            .read()
            .map_err(|_| AppError::LockPoisoned("config"))?
            .library_dir,
    );
    downloader::import_local_audio_files(&lib_dir, paths, category)?;
    Ok(watcher::sync_library_and_notify(&app, &lib_dir))
}

// -----------------------------------------------------------------------------
// Phase 2: Real-Time Windows Mixer, WASAPI Devices/Sessions, DSP & Routing
// -----------------------------------------------------------------------------

#[tauri::command]
pub fn get_mixer_state(state: State<'_, AppState>) -> AppResult<MixerConfig> {
    state
        .config
        .read()
        .map(|c| c.mixer.clone())
        .map_err(|_| AppError::LockPoisoned("config"))
}

#[tauri::command]
pub fn list_mixer_devices(state: State<'_, AppState>) -> AppResult<MixerDevicesSnapshot> {
    state.audio.list_mixer_devices()
}

#[tauri::command]
pub fn list_audio_sessions(state: State<'_, AppState>) -> AppResult<Vec<AudioAppSession>> {
    state.audio.list_audio_sessions()
}

#[tauri::command]
pub fn set_strip_hardware_device(
    state: State<'_, AppState>,
    strip_id: String,
    device_id: Option<String>,
    device_name: Option<String>,
) -> AppResult<MixerConfig> {
    let clean_id = device_id.filter(|s| !s.trim().is_empty());
    let clean_name = device_name.filter(|s| !s.trim().is_empty());

    state
        .audio
        .set_strip_hardware_device(&strip_id, clean_id.clone())?;

    let mut cfg = state
        .config
        .write()
        .map_err(|_| AppError::LockPoisoned("config"))?;
    let strip = cfg
        .mixer
        .strips
        .iter_mut()
        .find(|s| s.id == strip_id && s.kind == StripKind::Hardware)
        .ok_or_else(|| AppError::NotFound("Strip físico não encontrado.".to_string()))?;

    strip.device_id = clean_id;
    strip.device_name = clean_name;
    state.audio.sync_apo_routing(&cfg.mixer, &cfg.apo);
    storage::save_config(&cfg)?;
    Ok(cfg.mixer.clone())
}

#[tauri::command]
pub fn set_strip_app_process(
    state: State<'_, AppState>,
    strip_id: String,
    pid: Option<u32>,
    app_name: Option<String>,
) -> AppResult<MixerConfig> {
    state.audio.set_strip_app_process(&strip_id, pid)?;

    let mut cfg = state
        .config
        .write()
        .map_err(|_| AppError::LockPoisoned("config"))?;
    let strip = cfg
        .mixer
        .strips
        .iter_mut()
        .find(|s| s.id == strip_id && s.kind == StripKind::App)
        .ok_or_else(|| AppError::NotFound("Strip de aplicativo não encontrado.".to_string()))?;

    strip.app_pid = pid;
    strip.app_name = if pid.is_some() {
        app_name.filter(|s| !s.trim().is_empty())
    } else {
        None
    };
    storage::save_config(&cfg)?;
    Ok(cfg.mixer.clone())
}

#[tauri::command]
pub fn update_strip_params(
    state: State<'_, AppState>,
    payload: UpdateStripParamsPayload,
    persist: bool,
) -> AppResult<MixerConfig> {
    let mut cfg = state
        .config
        .write()
        .map_err(|_| AppError::LockPoisoned("config"))?;
    let strip = cfg
        .mixer
        .strips
        .iter_mut()
        .find(|s| s.id == payload.id)
        .ok_or_else(|| AppError::NotFound("Strip não encontrado no Mixador.".to_string()))?;

    if let Some(label) = payload.label {
        let trimmed = label.trim();
        if !trimmed.is_empty() {
            strip.label = trimmed.chars().take(32).collect();
        }
    }
    if let Some(gain_db) = payload.gain_db {
        if gain_db.is_finite() {
            strip.gain_db = gain_db.clamp(-60.0, 12.0);
        }
    }
    if let Some(muted) = payload.muted {
        strip.muted = muted;
    }
    if let Some(solo) = payload.solo {
        strip.solo = solo;
    }
    if let Some(mono) = payload.mono {
        strip.mono = mono;
    }
    if let Some(gate) = payload.gate {
        strip.gate = gate.clamped();
    }
    if let Some(comp) = payload.compressor {
        strip.compressor = comp.clamped();
    }
    if let Some(eq) = payload.eq {
        strip.eq = eq.clamped();
    }
    if let Some(routing) = payload.routing {
        strip.routing = routing;
    }

    state.audio.apply_strip_config(strip);
    if persist {
        storage::save_config(&cfg)?;
    }
    Ok(cfg.mixer.clone())
}

#[tauri::command]
pub fn add_app_strip(state: State<'_, AppState>) -> AppResult<MixerConfig> {
    let mut cfg = state
        .config
        .write()
        .map_err(|_| AppError::LockPoisoned("config"))?;

    let existing_apps: Vec<usize> = cfg
        .mixer
        .strips
        .iter()
        .filter(|s| s.kind == StripKind::App)
        .filter_map(|s| s.id.strip_prefix("app-")?.parse::<usize>().ok())
        .collect();

    if existing_apps.len() >= MAX_APP_STRIPS {
        return Err(AppError::Validation(format!(
            "Limite máximo de {MAX_APP_STRIPS} strips de aplicativos atingido."
        )));
    }

    let next_idx = (1..=MAX_APP_STRIPS)
        .find(|n| !existing_apps.contains(n))
        .ok_or_else(|| {
            AppError::Validation("Nenhum slot de strip de aplicativo disponível.".to_string())
        })?;

    let new_strip = StripConfig::new_app(next_idx);
    // Insert right before the Internal Voicepad & DJ strip so layout stays organized
    let insert_pos = cfg
        .mixer
        .strips
        .iter()
        .position(|s| s.kind == StripKind::Internal)
        .unwrap_or(cfg.mixer.strips.len());
    cfg.mixer.strips.insert(insert_pos, new_strip);

    state.audio.sync_mixer_strips(&cfg.mixer);
    storage::save_config(&cfg)?;
    Ok(cfg.mixer.clone())
}

#[tauri::command]
pub fn remove_app_strip(state: State<'_, AppState>, strip_id: String) -> AppResult<MixerConfig> {
    let mut cfg = state
        .config
        .write()
        .map_err(|_| AppError::LockPoisoned("config"))?;

    let app_count = cfg
        .mixer
        .strips
        .iter()
        .filter(|s| s.kind == StripKind::App)
        .count();

    if app_count <= DEFAULT_APP_STRIPS {
        return Err(AppError::Validation(format!(
            "Mantenha pelo menos {DEFAULT_APP_STRIPS} strips de aplicativos no console."
        )));
    }

    let idx = cfg
        .mixer
        .strips
        .iter()
        .position(|s| s.id == strip_id && s.kind == StripKind::App)
        .ok_or_else(|| AppError::NotFound("Strip de aplicativo não encontrado.".to_string()))?;

    cfg.mixer.strips.remove(idx);
    state.audio.deactivate_strip(&strip_id);
    state.audio.sync_mixer_strips(&cfg.mixer);
    storage::save_config(&cfg)?;
    Ok(cfg.mixer.clone())
}

#[tauri::command]
pub fn set_master_bus_device(
    state: State<'_, AppState>,
    bus_id: MixerBusId,
    device_id: Option<String>,
) -> AppResult<MixerConfig> {
    let clean_id = device_id.filter(|s| !s.trim().is_empty());
    let attached = state.audio.set_master_bus_device(bus_id, clean_id)?;

    let mut cfg = state
        .config
        .write()
        .map_err(|_| AppError::LockPoisoned("config"))?;

    let master = cfg
        .mixer
        .masters
        .iter_mut()
        .find(|m| m.id == bus_id)
        .ok_or_else(|| AppError::NotFound("Barramento Master não encontrado.".to_string()))?;

    match attached {
        Some((resolved_id, resolved_name)) => {
            master.device_id = Some(resolved_id.clone());
            master.device_name = Some(resolved_name.clone());
            if bus_id == MixerBusId::A1 {
                cfg.output_device = Some(resolved_name);
            }
            if bus_id == MixerBusId::B1 {
                cfg.apo.enabled = resolved_id == APO_DIRECT_DEVICE_SENTINEL;
            }
        }
        None => {
            master.device_id = None;
            master.device_name = None;
            if bus_id == MixerBusId::B1 {
                cfg.apo.enabled = false;
            }
        }
    }

    state.audio.sync_apo_routing(&cfg.mixer, &cfg.apo);
    storage::save_config(&cfg)?;
    Ok(cfg.mixer.clone())
}

#[tauri::command]
pub fn update_master_params(
    state: State<'_, AppState>,
    payload: UpdateMasterParamsPayload,
    persist: bool,
) -> AppResult<MixerConfig> {
    let mut cfg = state
        .config
        .write()
        .map_err(|_| AppError::LockPoisoned("config"))?;
    let master = cfg
        .mixer
        .masters
        .iter_mut()
        .find(|m| m.id == payload.id)
        .ok_or_else(|| AppError::NotFound("Barramento Master não encontrado.".to_string()))?;

    if let Some(gain_db) = payload.gain_db {
        if gain_db.is_finite() {
            master.gain_db = gain_db.clamp(-60.0, 12.0);
        }
    }
    if let Some(muted) = payload.muted {
        master.muted = muted;
    }
    if let Some(mono) = payload.mono {
        master.mono = mono;
    }
    if let Some(eq) = payload.eq {
        master.eq = eq.clamped();
    }

    state.audio.apply_master_config(master);
    if payload.id == MixerBusId::A1 {
        let synced_vol = if master.muted {
            0.0
        } else {
            db_to_linear(master.gain_db).clamp(0.0, 1.5)
        };
        cfg.master_volume = synced_vol;
    }
    if persist {
        storage::save_config(&cfg)?;
    }
    Ok(cfg.mixer.clone())
}

#[tauri::command]
pub fn subscribe_mixer_meters(
    state: State<'_, AppState>,
    on_meter: Channel<MixerMeterFrame>,
) -> AppResult<()> {
    state.audio.subscribe_mixer_meters(on_meter)
}

#[tauri::command]
pub fn unsubscribe_mixer_meters(state: State<'_, AppState>) {
    state.audio.unsubscribe_mixer_meters();
}

#[tauri::command]
pub fn open_vb_cable_page() -> AppResult<()> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Command::new("cmd")
            .args(["/C", "start", "", VB_CABLE_OFFICIAL_URL])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| {
                AppError::io("Não foi possível abrir a página oficial do VB-CABLE", e)
            })?;
    }
    Ok(())
}

// -----------------------------------------------------------------------------
// Phase 3 (Block B): Native Windows APO Direct Microphone Injection Commands
// -----------------------------------------------------------------------------

#[tauri::command]
pub fn get_apo_status(state: State<'_, AppState>) -> AppResult<ApoStatusSnapshot> {
    let apo_cfg = state
        .config
        .read()
        .map_err(|_| AppError::LockPoisoned("config"))?
        .apo
        .clone();
    let telemetry = state.audio.apo_telemetry();
    apo_installer::inspect_apo_status(&apo_cfg, telemetry)
}

#[tauri::command]
pub async fn install_apo_microphone(
    app: AppHandle,
    state: State<'_, AppState>,
    endpoint_id: String,
    friendly_name: String,
    mode: ApoInjectionMode,
) -> AppResult<ApoStatusSnapshot> {
    let ep_id = endpoint_id.trim().to_string();
    let ep_name = friendly_name.trim().to_string();
    if ep_id.is_empty() {
        return Err(AppError::Validation(
            "Selecione um microfone físico antes de ativar a Injeção Direta APO.".to_string(),
        ));
    }

    // 1. Cleanly release active WASAPI streams BEFORE Audiosrv restarts
    state.audio.suspend_all_wasapi_streams();

    let ep_id_bg = ep_id.clone();
    let ep_name_bg = ep_name.clone();
    let install_res = tokio::task::spawn_blocking(move || {
        apo_installer::install_apo_on_microphone(&ep_id_bg, &ep_name_bg)
    })
    .await
    .map_err(|e| AppError::Audio(format!("Falha ao executar instalador elevado APO: {e}")))?;

    if let Err(err) = install_res {
        // Reinitialize all WASAPI streams even on rollback/error so A1 headphones & mic recover immediately
        let (mixer_snap, apo_snap, dj_snap, fallback_a1) = {
            let cfg = state
                .config
                .read()
                .map_err(|_| AppError::LockPoisoned("config"))?;
            (
                cfg.mixer.clone(),
                cfg.apo.clone(),
                cfg.dj.clone(),
                cfg.output_device.clone(),
            )
        };
        state.audio.reinitialize_all_audio_streams(
            &mixer_snap,
            &apo_snap,
            &dj_snap,
            fallback_a1.as_deref(),
        );
        let _ = app.emit("audio:streams-reinitialized", ());
        return Err(err);
    }

    // 2. Ensure non-elevated Session 1 process is mapped onto C:\ProgramData\OpenSound\apo_bridge.shm
    let _ = state.audio.ensure_apo_bridge_ready(mode);

    // 3. Persist Bus B1 -> Direct Mic Injection (`apo-direct`) + APO config
    let (mixer_snap, apo_cfg, dj_snap, fallback_a1) = {
        let mut cfg = state
            .config
            .write()
            .map_err(|_| AppError::LockPoisoned("config"))?;
        cfg.apo.enabled = true;
        cfg.apo.mode = mode;
        cfg.apo.target_endpoint_id = Some(ep_id.clone());
        cfg.apo.target_endpoint_name = Some(ep_name.clone());

        if let Some(b1) = cfg
            .mixer
            .masters
            .iter_mut()
            .find(|m| m.id == MixerBusId::B1)
        {
            b1.device_id = Some(APO_DIRECT_DEVICE_SENTINEL.to_string());
            b1.device_name = Some(format!("APO Direto · {ep_name}"));
        }

        storage::save_config(&cfg)?;
        (
            cfg.mixer.clone(),
            cfg.apo.clone(),
            cfg.dj.clone(),
            cfg.output_device.clone(),
        )
    };

    // 4. Automatically reinitialize ALL WASAPI streams (A1 headphones, Microfone 1, Apps, CUE)
    state.audio.reinitialize_all_audio_streams(
        &mixer_snap,
        &apo_cfg,
        &dj_snap,
        fallback_a1.as_deref(),
    );
    state.audio.sync_apo_routing(&mixer_snap, &apo_cfg);
    let _ = app.emit("mixer:updated", &mixer_snap);
    let _ = app.emit("audio:streams-reinitialized", ());

    let telemetry = state.audio.apo_telemetry();
    apo_installer::inspect_apo_status(&apo_cfg, telemetry)
}

#[tauri::command]
pub async fn uninstall_apo_microphone(
    app: AppHandle,
    state: State<'_, AppState>,
    endpoint_id: String,
) -> AppResult<ApoStatusSnapshot> {
    let ep_id = endpoint_id.trim().to_string();
    if ep_id.is_empty() {
        return Err(AppError::Validation(
            "ID do microfone inválido para restauração APO.".to_string(),
        ));
    }

    // Immediately switch shared memory to PassThrough and release WASAPI handles before restarting Audiosrv
    state.audio.set_apo_mode(ApoInjectionMode::PassThrough);
    state.audio.suspend_all_wasapi_streams();

    let ep_id_bg = ep_id.clone();
    let uninstall_res = tokio::task::spawn_blocking(move || {
        apo_installer::uninstall_apo_from_microphone(&ep_id_bg)
    })
    .await
    .map_err(|e| AppError::Audio(format!("Falha ao restaurar microfone original: {e}")))?;

    if let Err(err) = uninstall_res {
        let (mixer_snap, apo_snap, dj_snap, fallback_a1) = {
            let cfg = state
                .config
                .read()
                .map_err(|_| AppError::LockPoisoned("config"))?;
            (
                cfg.mixer.clone(),
                cfg.apo.clone(),
                cfg.dj.clone(),
                cfg.output_device.clone(),
            )
        };
        state.audio.reinitialize_all_audio_streams(
            &mixer_snap,
            &apo_snap,
            &dj_snap,
            fallback_a1.as_deref(),
        );
        let _ = app.emit("audio:streams-reinitialized", ());
        return Err(err);
    }

    let (mixer_snap, apo_cfg, dj_snap, fallback_a1) = {
        let mut cfg = state
            .config
            .write()
            .map_err(|_| AppError::LockPoisoned("config"))?;
        cfg.apo.enabled = false;
        if cfg
            .apo
            .target_endpoint_id
            .as_deref()
            .is_some_and(|id| id.eq_ignore_ascii_case(&ep_id))
        {
            cfg.apo.target_endpoint_id = None;
            cfg.apo.target_endpoint_name = None;
        }
        if let Some(b1) = cfg
            .mixer
            .masters
            .iter_mut()
            .find(|m| m.id == MixerBusId::B1)
        {
            if b1.device_id.as_deref() == Some(APO_DIRECT_DEVICE_SENTINEL) {
                b1.device_id = None;
                b1.device_name = None;
            }
        }
        storage::save_config(&cfg)?;
        (
            cfg.mixer.clone(),
            cfg.apo.clone(),
            cfg.dj.clone(),
            cfg.output_device.clone(),
        )
    };

    state.audio.reinitialize_all_audio_streams(
        &mixer_snap,
        &apo_cfg,
        &dj_snap,
        fallback_a1.as_deref(),
    );
    state.audio.sync_apo_routing(&mixer_snap, &apo_cfg);
    let _ = app.emit("mixer:updated", &mixer_snap);
    let _ = app.emit("audio:streams-reinitialized", ());

    let telemetry = state.audio.apo_telemetry();
    apo_installer::inspect_apo_status(&apo_cfg, telemetry)
}

#[tauri::command]
pub fn open_apo_debug_log() -> AppResult<()> {
    let log_path = apo_installer::apo_debug_log_path();
    if !log_path.exists() {
        apo_installer::append_debug_log("Log de diagnóstico APO inicializado pelo usuário.");
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        Command::new("notepad.exe")
            .arg(&log_path)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| {
                AppError::io(
                    format!("Não foi possível abrir o log '{}'", log_path.display()),
                    e,
                )
            })?;
    }
    Ok(())
}

#[tauri::command]
pub fn reinitialize_audio_streams(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    let (mixer_snap, apo_snap, dj_snap, fallback_a1) = {
        let cfg = state
            .config
            .read()
            .map_err(|_| AppError::LockPoisoned("config"))?;
        (
            cfg.mixer.clone(),
            cfg.apo.clone(),
            cfg.dj.clone(),
            cfg.output_device.clone(),
        )
    };
    state.audio.reinitialize_all_audio_streams(
        &mixer_snap,
        &apo_snap,
        &dj_snap,
        fallback_a1.as_deref(),
    );
    let _ = app.emit("audio:streams-reinitialized", ());
    Ok(())
}

#[tauri::command]
pub fn set_apo_mode(
    state: State<'_, AppState>,
    mode: ApoInjectionMode,
    enabled: bool,
) -> AppResult<ApoStatusSnapshot> {
    let apo_cfg = {
        let mut cfg = state
            .config
            .write()
            .map_err(|_| AppError::LockPoisoned("config"))?;
        cfg.apo.mode = mode;
        cfg.apo.enabled = enabled;
        state.audio.sync_apo_routing(&cfg.mixer, &cfg.apo);
        storage::save_config(&cfg)?;
        cfg.apo.clone()
    };
    let telemetry = state.audio.apo_telemetry();
    apo_installer::inspect_apo_status(&apo_cfg, telemetry)
}

// -----------------------------------------------------------------------------
// Phase 3 (Block A): Live Battle DJ Dual-Deck, FX Rack, CUE & MIDI Commands
// -----------------------------------------------------------------------------

#[tauri::command]
pub fn get_dj_config(state: State<'_, AppState>) -> AppResult<DjConfig> {
    state
        .config
        .read()
        .map(|c| c.dj.clone())
        .map_err(|_| AppError::LockPoisoned("config"))
}

#[tauri::command]
pub fn update_dj_config(state: State<'_, AppState>, config: DjConfig) -> AppResult<DjConfig> {
    let normalized = config.normalized();
    state
        .audio
        .dj()
        .set_crossfader_curve(normalized.crossfader_curve);
    state
        .audio
        .dj()
        .set_cue_mix(normalized.cue_mix, normalized.cue_volume);
    state
        .audio
        .midi()
        .update_mappings(normalized.midi_mappings.clone());

    let mut cfg = state
        .config
        .write()
        .map_err(|_| AppError::LockPoisoned("config"))?;
    cfg.dj = normalized.clone();
    storage::save_config(&cfg)?;
    Ok(normalized)
}

#[tauri::command]
pub async fn dj_load_track(
    app: AppHandle,
    state: State<'_, AppState>,
    deck: DeckId,
    item_id: String,
) -> AppResult<DjDeckLoadedPayload> {
    let (lib_dir, item) = {
        let lib_dir = PathBuf::from(
            &state
                .config
                .read()
                .map_err(|_| AppError::LockPoisoned("config"))?
                .library_dir,
        );
        let item = state
            .library
            .read()
            .map_err(|_| AppError::LockPoisoned("library"))?
            .items
            .iter()
            .find(|i| i.id == item_id)
            .cloned()
            .ok_or_else(|| AppError::NotFound("Faixa não encontrada na biblioteca.".to_string()))?;
        (lib_dir, item)
    };

    let path = storage::resolve_item_path(&lib_dir, &item.relative_path);
    let saved_bpm = item.bpm;
    let (decoded, peaks, detected_bpm) = tokio::task::spawn_blocking(move || {
        let audio = decode_file(&path)?;
        let (peaks, auto_bpm) = analyze_track_peaks_and_bpm(&audio.samples, TARGET_SAMPLE_RATE);
        let final_bpm = saved_bpm.filter(|&b| b.is_finite() && b > 40.0).unwrap_or(auto_bpm);
        Ok::<_, AppError>((Arc::new(audio), peaks, final_bpm))
    })
    .await
    .map_err(|e| AppError::Audio(format!("Falha ao decodificar beat para o Deck: {e}")))??;

    let duration_ms = decoded.duration_ms;

    // Persist auto-detected BPM into library.json (keyed by relative path) if not yet set
    if item.bpm.is_none() {
        if let Ok(mut lib) = state.library.write() {
            if let Some(entry) = lib.items.iter_mut().find(|i| i.id == item.id) {
                entry.bpm = Some(detected_bpm);
                if entry.duration_ms.is_none() {
                    entry.duration_ms = Some(duration_ms);
                }
            }
            let _ = storage::save_library(&lib);
            let _ = app.emit("library:updated", &lib.items);
        }
    }

    state.audio.dj().send(DjRtCommand::LoadTrack {
        deck,
        audio: decoded,
        base_bpm: detected_bpm,
    })?;
    {
        use std::sync::atomic::Ordering;
        let d = &state.audio.dj().atomics.decks[deck.index()];
        d.base_bpm.store(detected_bpm, Ordering::Relaxed);
        d.effective_bpm.store(detected_bpm, Ordering::Relaxed);
    }

    Ok(DjDeckLoadedPayload {
        deck,
        item_id: item.id,
        name: item.name,
        relative_path: item.relative_path,
        duration_ms,
        bpm: detected_bpm,
        hot_cues: item.hot_cues,
        peaks,
    })
}

#[tauri::command]
pub fn dj_unload_track(state: State<'_, AppState>, deck: DeckId) -> AppResult<()> {
    state.audio.dj().send(DjRtCommand::UnloadTrack { deck })
}

#[tauri::command]
pub fn dj_set_playing(state: State<'_, AppState>, deck: DeckId, playing: bool) -> AppResult<()> {
    state
        .audio
        .dj()
        .send(DjRtCommand::SetPlaying { deck, playing })
}

#[tauri::command]
pub fn dj_seek(state: State<'_, AppState>, deck: DeckId, position_ms: u64) -> AppResult<()> {
    state
        .audio
        .dj()
        .send(DjRtCommand::SeekMs { deck, position_ms })
}

#[tauri::command]
pub fn dj_jump_hot_cue(
    state: State<'_, AppState>,
    deck: DeckId,
    position_ms: u64,
) -> AppResult<()> {
    state
        .audio
        .dj()
        .send(DjRtCommand::JumpHotCueMs { deck, position_ms })
}

#[tauri::command]
pub fn dj_set_hot_cue(
    app: AppHandle,
    state: State<'_, AppState>,
    item_id: String,
    index: u8,
    position_ms: u64,
    label: String,
    color: String,
) -> AppResult<Vec<HotCue>> {
    if index >= 8 {
        return Err(AppError::Validation(
            "Índice de Hot Cue deve estar entre 0 e 7.".to_string(),
        ));
    }
    let mut lib = state
        .library
        .write()
        .map_err(|_| AppError::LockPoisoned("library"))?;
    let item = lib
        .items
        .iter_mut()
        .find(|i| i.id == item_id)
        .ok_or_else(|| AppError::NotFound("Faixa não encontrada para salvar Hot Cue.".to_string()))?;

    item.hot_cues.retain(|c| c.index != index);
    item.hot_cues.push(HotCue {
        index,
        position_ms,
        label,
        color,
    });
    item.hot_cues.sort_by_key(|c| c.index);
    let updated_cues = item.hot_cues.clone();
    storage::save_library(&lib)?;
    let _ = app.emit("library:updated", &lib.items);
    Ok(updated_cues)
}

#[tauri::command]
pub fn dj_clear_hot_cue(
    app: AppHandle,
    state: State<'_, AppState>,
    item_id: String,
    index: u8,
) -> AppResult<Vec<HotCue>> {
    let mut lib = state
        .library
        .write()
        .map_err(|_| AppError::LockPoisoned("library"))?;
    let item = lib
        .items
        .iter_mut()
        .find(|i| i.id == item_id)
        .ok_or_else(|| AppError::NotFound("Faixa não encontrada para remover Hot Cue.".to_string()))?;

    item.hot_cues.retain(|c| c.index != index);
    let updated_cues = item.hot_cues.clone();
    storage::save_library(&lib)?;
    let _ = app.emit("library:updated", &lib.items);
    Ok(updated_cues)
}

#[tauri::command]
pub fn dj_set_bpm(
    app: AppHandle,
    state: State<'_, AppState>,
    deck: DeckId,
    item_id: Option<String>,
    bpm: f32,
) -> AppResult<f32> {
    let clamped = (bpm.clamp(35.0, 300.0) * 10.0).round() / 10.0;
    state
        .audio
        .dj()
        .send(DjRtCommand::SetBaseBpm { deck, bpm: clamped })?;

    if let Some(id) = item_id {
        if let Ok(mut lib) = state.library.write() {
            if let Some(item) = lib.items.iter_mut().find(|i| i.id == id) {
                item.bpm = Some(clamped);
                let _ = storage::save_library(&lib);
                let _ = app.emit("library:updated", &lib.items);
            }
        }
    }
    Ok(clamped)
}

#[tauri::command]
pub fn dj_scale_bpm(
    app: AppHandle,
    state: State<'_, AppState>,
    deck: DeckId,
    item_id: Option<String>,
    relative_path: Option<String>,
    factor: f32,
) -> AppResult<f32> {
    if !factor.is_finite() || factor <= 0.0 {
        return Err(AppError::Validation(
            "Fator de escala de BPM inválido.".to_string(),
        ));
    }
    let current_bpm = {
        use std::sync::atomic::Ordering;
        let live = state.audio.dj().atomics.decks[deck.index()]
            .base_bpm
            .load(Ordering::Relaxed);
        if live.is_finite() && live > 10.0 {
            live
        } else {
            120.0
        }
    };
    let next_bpm = ((current_bpm * factor).clamp(35.0, 300.0) * 10.0).round() / 10.0;
    state.audio.dj().send(DjRtCommand::SetBaseBpm {
        deck,
        bpm: next_bpm,
    })?;
    {
        use std::sync::atomic::Ordering;
        let d = &state.audio.dj().atomics.decks[deck.index()];
        let pitch_pct = d.pitch_percent.load(Ordering::Relaxed).clamp(-50.0, 50.0);
        let pitch_ratio = (1.0 + pitch_pct / 100.0).clamp(0.5, 1.5);
        d.base_bpm.store(next_bpm, Ordering::Relaxed);
        d.effective_bpm
            .store(next_bpm * pitch_ratio, Ordering::Relaxed);
    }

    if let Ok(mut lib) = state.library.write() {
        let normalized_rel = relative_path
            .as_deref()
            .map(|p| p.replace('\\', "/").to_ascii_lowercase());
        let matched_idx = normalized_rel
            .as_deref()
            .and_then(|rel| {
                lib.items
                    .iter()
                    .position(|i| i.relative_path.replace('\\', "/").to_ascii_lowercase() == rel)
            })
            .or_else(|| {
                item_id
                    .as_deref()
                    .and_then(|id| lib.items.iter().position(|i| i.id == id))
            });

        if let Some(idx) = matched_idx {
            lib.items[idx].bpm = Some(next_bpm);
            let _ = storage::save_library(&lib);
            let _ = app.emit("library:updated", &lib.items);
        }
    }

    Ok(next_bpm)
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DjDeckParamsPayload {
    pub deck: DeckId,
    pub gain_db: Option<f32>,
    pub pitch_percent: Option<f32>,
    pub eq_low_db: Option<f32>,
    pub eq_mid_db: Option<f32>,
    pub eq_high_db: Option<f32>,
    pub kill_low: Option<bool>,
    pub kill_mid: Option<bool>,
    pub kill_high: Option<bool>,
    pub filter: Option<f32>,
    pub slip_enabled: Option<bool>,
    pub key_lock: Option<bool>,
    pub cue_enabled: Option<bool>,
    pub phone_enabled: Option<bool>,
    pub call_enabled: Option<bool>,
}

#[tauri::command]
pub fn dj_set_deck_params(state: State<'_, AppState>, payload: DjDeckParamsPayload) {
    use std::sync::atomic::Ordering;
    let d = &state.audio.dj().atomics.decks[payload.deck.index()];
    if let Some(v) = payload.gain_db {
        if v.is_finite() {
            d.gain_db.store(v.clamp(-60.0, 12.0), Ordering::Relaxed);
        }
    }
    if let Some(v) = payload.pitch_percent {
        if v.is_finite() {
            d.pitch_percent.store(v.clamp(-50.0, 50.0), Ordering::Relaxed);
        }
    }
    if let Some(v) = payload.eq_low_db {
        if v.is_finite() {
            d.eq_low_db.store(v.clamp(-24.0, 12.0), Ordering::Relaxed);
        }
    }
    if let Some(v) = payload.eq_mid_db {
        if v.is_finite() {
            d.eq_mid_db.store(v.clamp(-24.0, 12.0), Ordering::Relaxed);
        }
    }
    if let Some(v) = payload.eq_high_db {
        if v.is_finite() {
            d.eq_high_db.store(v.clamp(-24.0, 12.0), Ordering::Relaxed);
        }
    }
    if let Some(v) = payload.kill_low {
        d.kill_low.store(v, Ordering::Relaxed);
    }
    if let Some(v) = payload.kill_mid {
        d.kill_mid.store(v, Ordering::Relaxed);
    }
    if let Some(v) = payload.kill_high {
        d.kill_high.store(v, Ordering::Relaxed);
    }
    if let Some(v) = payload.filter {
        if v.is_finite() {
            d.filter.store(v.clamp(-1.0, 1.0), Ordering::Relaxed);
        }
    }
    if let Some(v) = payload.slip_enabled {
        d.slip_enabled.store(v, Ordering::Relaxed);
    }
    if let Some(v) = payload.key_lock {
        d.key_lock.store(v, Ordering::Relaxed);
    }
    if let Some(v) = payload.cue_enabled {
        d.cue_enabled.store(v, Ordering::Relaxed);
    }
    if let Some(v) = payload.phone_enabled {
        d.phone_enabled.store(v, Ordering::Relaxed);
    }
    if let Some(v) = payload.call_enabled {
        d.call_enabled.store(v, Ordering::Relaxed);
    }
}

#[tauri::command]
pub fn dj_platter_touch(state: State<'_, AppState>, deck: DeckId, active: bool) -> AppResult<()> {
    state
        .audio
        .dj()
        .send(DjRtCommand::PlatterTouch { deck, active })
}

#[tauri::command]
pub fn dj_platter_delta(
    state: State<'_, AppState>,
    deck: DeckId,
    delta_samples: f64,
) -> AppResult<()> {
    state.audio.dj().send(DjRtCommand::PlatterDelta {
        deck,
        delta_samples,
    })
}

#[tauri::command]
pub fn dj_jog_touch(state: State<'_, AppState>, deck: DeckId, active: bool) -> AppResult<()> {
    state
        .audio
        .dj()
        .send(DjRtCommand::PlatterTouch { deck, active })
}

#[tauri::command]
pub fn dj_jog_velocity(state: State<'_, AppState>, deck: DeckId, velocity: f32) -> AppResult<()> {
    state
        .audio
        .dj()
        .send(DjRtCommand::JogVelocity { deck, velocity })
}

#[tauri::command]
pub fn dj_jog_nudge(state: State<'_, AppState>, deck: DeckId, delta: f32) -> AppResult<()> {
    state.audio.dj().send(DjRtCommand::JogNudge { deck, delta })
}

#[tauri::command]
pub fn dj_trigger_backspin(state: State<'_, AppState>, deck: DeckId) -> AppResult<()> {
    state.audio.dj().send(DjRtCommand::TriggerBackspin { deck })
}

#[tauri::command]
pub fn dj_set_vinyl_brake(
    state: State<'_, AppState>,
    deck: DeckId,
    active: bool,
    duration_ms: f32,
) -> AppResult<()> {
    state.audio.dj().send(DjRtCommand::SetVinylBrake {
        deck,
        active,
        duration_ms,
    })
}

#[tauri::command]
pub fn dj_set_reverse(state: State<'_, AppState>, deck: DeckId, active: bool) -> AppResult<()> {
    state
        .audio
        .dj()
        .send(DjRtCommand::SetReverse { deck, active })
}

#[tauri::command]
pub fn dj_set_beat_cut(state: State<'_, AppState>, deck: DeckId, active: bool) -> AppResult<()> {
    state
        .audio
        .dj()
        .send(DjRtCommand::SetBeatCut { deck, active })
}

#[tauri::command]
pub fn dj_set_beat_roll(
    state: State<'_, AppState>,
    deck: DeckId,
    active: bool,
    beats: f32,
) -> AppResult<()> {
    state
        .audio
        .dj()
        .send(DjRtCommand::SetBeatRoll { deck, active, beats })
}

#[tauri::command]
pub fn dj_set_auto_loop(state: State<'_, AppState>, deck: DeckId, beats: f32) -> AppResult<()> {
    state
        .audio
        .dj()
        .send(DjRtCommand::SetAutoLoop { deck, beats })
}

#[tauri::command]
pub fn dj_scale_loop(state: State<'_, AppState>, deck: DeckId, factor: f32) -> AppResult<()> {
    state
        .audio
        .dj()
        .send(DjRtCommand::ScaleLoop { deck, factor })
}

#[tauri::command]
pub fn dj_clear_loop(state: State<'_, AppState>, deck: DeckId) -> AppResult<()> {
    state.audio.dj().send(DjRtCommand::ClearLoop { deck })
}

#[tauri::command]
pub fn dj_sync_deck(state: State<'_, AppState>, deck: DeckId) -> AppResult<()> {
    state.audio.dj().send(DjRtCommand::SyncDeck { deck })
}

#[tauri::command]
pub fn dj_set_crossfader(
    state: State<'_, AppState>,
    value: f32,
    curve: Option<CrossfaderCurve>,
) {
    state.audio.dj().set_crossfader(value);
    if let Some(c) = curve {
        state.audio.dj().set_crossfader_curve(c);
    }
}

#[tauri::command]
pub fn dj_set_cue_output(
    state: State<'_, AppState>,
    device_id: Option<String>,
) -> AppResult<DjConfig> {
    let attached = state.audio.set_dj_cue_device(device_id)?;
    let mut cfg = state
        .config
        .write()
        .map_err(|_| AppError::LockPoisoned("config"))?;
    match attached {
        Some((id, name)) => {
            cfg.dj.cue_device_id = Some(id);
            cfg.dj.cue_device_name = Some(name);
        }
        None => {
            cfg.dj.cue_device_id = None;
            cfg.dj.cue_device_name = None;
        }
    }
    storage::save_config(&cfg)?;
    Ok(cfg.dj.clone())
}

#[tauri::command]
pub fn dj_set_cue_mix(
    state: State<'_, AppState>,
    cue_mix: f32,
    cue_volume: f32,
    persist: bool,
) -> AppResult<()> {
    state.audio.dj().set_cue_mix(cue_mix, cue_volume);
    if persist {
        let mut cfg = state
            .config
            .write()
            .map_err(|_| AppError::LockPoisoned("config"))?;
        cfg.dj.cue_mix = cue_mix.clamp(0.0, 1.0);
        cfg.dj.cue_volume = cue_volume.clamp(0.0, 1.5);
        storage::save_config(&cfg)?;
    }
    Ok(())
}

#[tauri::command]
pub fn dj_set_fx(
    state: State<'_, AppState>,
    fx_type: DjFxType,
    target: DjFxTarget,
    enabled: bool,
    dry_wet: f32,
    beat_division: f32,
) {
    state
        .audio
        .dj()
        .set_fx_params(fx_type, target, enabled, dry_wet, beat_division);
}

#[tauri::command]
pub fn dj_trigger_echo_out(state: State<'_, AppState>, deck: DeckId) -> AppResult<()> {
    state.audio.dj().send(DjRtCommand::TriggerEchoOut { deck })
}

#[tauri::command]
pub fn subscribe_dj_telemetry(
    state: State<'_, AppState>,
    on_frame: Channel<DjTelemetryFrame>,
) -> AppResult<()> {
    state.audio.dj().subscribe_telemetry(on_frame)
}

#[tauri::command]
pub fn unsubscribe_dj_telemetry(state: State<'_, AppState>) {
    state.audio.dj().unsubscribe_telemetry();
}

#[tauri::command]
pub fn list_midi_devices(state: State<'_, AppState>) -> AppResult<Vec<MidiDeviceInfo>> {
    state.audio.midi().list_devices()
}

#[tauri::command]
pub fn connect_midi_device(
    state: State<'_, AppState>,
    device_name: Option<String>,
) -> AppResult<Option<String>> {
    let resolved = state
        .audio
        .midi()
        .connect_by_name(device_name.as_deref())?;
    let mut cfg = state
        .config
        .write()
        .map_err(|_| AppError::LockPoisoned("config"))?;
    cfg.dj.midi_device_name = resolved.clone();
    storage::save_config(&cfg)?;
    Ok(resolved)
}

#[tauri::command]
pub fn set_midi_learn(state: State<'_, AppState>, enabled: bool) {
    state.audio.midi().set_learn_mode(enabled);
}

#[tauri::command]
pub fn save_midi_mappings(
    state: State<'_, AppState>,
    mappings: Vec<MidiMapping>,
) -> AppResult<Vec<MidiMapping>> {
    state.audio.midi().update_mappings(mappings.clone());
    let mut cfg = state
        .config
        .write()
        .map_err(|_| AppError::LockPoisoned("config"))?;
    cfg.dj.midi_mappings = mappings.clone();
    storage::save_config(&cfg)?;
    Ok(mappings)
}
