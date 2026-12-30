use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, State};

use crate::audio::decode_file;
use crate::downloader;
use crate::error::{AppError, AppResult};
use crate::models::{
    AppConfig, AudioCategory, AudioDeviceInfo, BinaryProgressEvent, BinaryStatus,
    ChangeLibraryDirResult, DownloadProgressEvent, MyInstantsResult, PreviewState, SoundItem,
    UpdateSoundPayload, VoiceStateEvent, YouTubeDownloadRequest, YouTubeSearchResult,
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
    state: State<'_, AppState>,
    device_name: Option<String>,
) -> AppResult<String> {
    let resolved = state.audio.set_output_device(device_name)?;
    let mut cfg = state
        .config
        .write()
        .map_err(|_| AppError::LockPoisoned("config"))?;
    cfg.output_device = Some(resolved.clone());
    storage::save_config(&cfg)?;
    Ok(resolved)
}

#[tauri::command]
pub fn set_master_volume(state: State<'_, AppState>, volume: f32) -> AppResult<f32> {
    let clamped = volume.clamp(0.0, 1.5);
    state.audio.set_master_volume(clamped);
    let mut cfg = state
        .config
        .write()
        .map_err(|_| AppError::LockPoisoned("config"))?;
    cfg.master_volume = clamped;
    storage::save_config(&cfg)?;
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
