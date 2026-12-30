use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use tauri::{AppHandle, Emitter, State};

use crate::downloader;
use crate::models::{
    AppConfig, AudioCategory, AudioDeviceInfo, BinaryStatus, ChangeLibraryDirResult,
    MyInstantsResult, PreviewState, SoundItem, UpdateSoundPayload, VoiceStateEvent,
    YouTubeDownloadRequest, YouTubeSearchResult,
};
use crate::storage;
use crate::watcher;
use crate::AppState;

// -----------------------------------------------------------------------------
// Configuration & Library Directory Management
// -----------------------------------------------------------------------------

#[tauri::command]
pub fn get_config(state: State<'_, AppState>) -> Result<AppConfig, String> {
    state
        .config
        .read()
        .map(|c| c.clone())
        .map_err(|_| "Falha ao ler configuração".to_string())
}

#[tauri::command]
pub fn get_library(state: State<'_, AppState>) -> Result<Vec<SoundItem>, String> {
    state
        .library
        .read()
        .map(|l| l.items.clone())
        .map_err(|_| "Falha ao ler biblioteca".to_string())
}

#[tauri::command]
pub fn refresh_library(app: AppHandle, state: State<'_, AppState>) -> Result<Vec<SoundItem>, String> {
    let lib_dir = PathBuf::from(&state.config.read().map_err(|_| "Lock error")?.library_dir);
    Ok(watcher::sync_library_and_notify(&app, &lib_dir))
}

#[tauri::command]
pub fn change_library_dir(
    app: AppHandle,
    state: State<'_, AppState>,
    new_dir: String,
    move_existing: bool,
) -> Result<ChangeLibraryDirResult, String> {
    let trimmed = new_dir.trim();
    if trimmed.is_empty() {
        return Err("Caminho da pasta de biblioteca não pode ser vazio.".to_string());
    }

    let new_path = PathBuf::from(trimmed);
    let old_path = {
        let cfg = state.config.read().map_err(|_| "Lock error")?;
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
        let mut cfg = state.config.write().map_err(|_| "Lock error")?;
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
pub fn open_library_in_explorer(state: State<'_, AppState>) -> Result<(), String> {
    let lib_dir = state
        .config
        .read()
        .map_err(|_| "Lock error")?
        .library_dir
        .clone();

    storage::ensure_library_subfolders(Path::new(&lib_dir))?;

    #[cfg(target_os = "windows")]
    {
        Command::new("explorer")
            .arg(&lib_dir)
            .spawn()
            .map_err(|e| format!("Não foi possível abrir o Explorador de Arquivos: {}", e))?;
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
pub fn list_output_devices(state: State<'_, AppState>) -> Result<Vec<AudioDeviceInfo>, String> {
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
) -> Result<String, String> {
    let resolved = state.audio.set_output_device(device_name.clone())?;
    let mut cfg = state.config.write().map_err(|_| "Lock error")?;
    cfg.output_device = Some(resolved.clone());
    storage::save_config(&cfg)?;
    Ok(resolved)
}

#[tauri::command]
pub fn set_master_volume(state: State<'_, AppState>, volume: f32) -> Result<f32, String> {
    let clamped = volume.clamp(0.0, 1.5);
    state.audio.set_master_volume(clamped);
    let mut cfg = state.config.write().map_err(|_| "Lock error")?;
    cfg.master_volume = clamped;
    storage::save_config(&cfg)?;
    Ok(clamped)
}

#[tauri::command]
pub fn play_effect(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let lib_dir = PathBuf::from(&state.config.read().map_err(|_| "Lock error")?.library_dir);
    let item = state
        .library
        .read()
        .map_err(|_| "Lock error")?
        .items
        .iter()
        .find(|i| i.id == id)
        .cloned()
        .ok_or_else(|| "Som não encontrado na biblioteca.".to_string())?;

    let path = storage::resolve_item_path(&lib_dir, &item.relative_path);
    state.audio.trigger_effect(&item.id, &path, item.gain_db)
}

#[tauri::command]
pub fn play_preview(state: State<'_, AppState>, id: String) -> Result<PreviewState, String> {
    let lib_dir = PathBuf::from(&state.config.read().map_err(|_| "Lock error")?.library_dir);
    let item = state
        .library
        .read()
        .map_err(|_| "Lock error")?
        .items
        .iter()
        .find(|i| i.id == id)
        .cloned()
        .ok_or_else(|| "Faixa não encontrada na biblioteca.".to_string())?;

    let path = storage::resolve_item_path(&lib_dir, &item.relative_path);
    state.audio.play_local_preview(&item.id, &path, item.gain_db)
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
) -> Result<SoundItem, String> {
    let updated_item = {
        let mut lib = state.library.write().map_err(|_| "Lock error")?;
        let item = lib
            .items
            .iter_mut()
            .find(|i| i.id == payload.id)
            .ok_or_else(|| "Item não encontrado na biblioteca.".to_string())?;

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
            item.bpm = Some(bpm);
        }

        let cloned = item.clone();
        storage::save_library(&lib)?;
        let _ = app.emit("library:updated", &lib.items);
        cloned
    };

    Ok(updated_item)
}

#[tauri::command]
pub fn set_sound_hotkey(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
    hotkey: Option<String>,
) -> Result<SoundItem, String> {
    let normalized = state
        .hotkeys
        .set_item_hotkey(&app, &id, hotkey.as_deref())?;

    let mut lib = state.library.write().map_err(|_| "Lock error")?;
    let item = lib
        .items
        .iter_mut()
        .find(|i| i.id == id)
        .ok_or_else(|| "Item não encontrado na biblioteca.".to_string())?;

    item.hotkey = normalized;
    let cloned = item.clone();
    storage::save_library(&lib)?;
    let _ = app.emit("library:updated", &lib.items);
    Ok(cloned)
}

#[tauri::command]
pub fn delete_sound_item(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<SoundItem>, String> {
    let lib_dir = PathBuf::from(&state.config.read().map_err(|_| "Lock error")?.library_dir);

    let removed_rel_path = {
        let lib = state.library.read().map_err(|_| "Lock error")?;
        lib.items
            .iter()
            .find(|i| i.id == id)
            .map(|i| i.relative_path.clone())
            .ok_or_else(|| "Item não encontrado.".to_string())?
    };

    // Unregister hotkey, evict from RAM cache, stop preview if active
    let _ = state.hotkeys.set_item_hotkey(&app, &id, None);
    state.audio.evict_effect(&id);
    if state.audio.get_voice_state().preview.item_id.as_deref() == Some(id.as_str()) {
        state.audio.stop_preview();
    }

    let full_path = storage::resolve_item_path(&lib_dir, &removed_rel_path);
    if full_path.exists() {
        fs::remove_file(&full_path)
            .map_err(|e| format!("Falha ao excluir arquivo '{}': {}", full_path.display(), e))?;
    }

    Ok(watcher::sync_library_and_notify(&app, &lib_dir))
}

// -----------------------------------------------------------------------------
// Binaries, YouTube, MyInstants & Local Importer
// -----------------------------------------------------------------------------

#[tauri::command]
pub fn check_binaries() -> Result<BinaryStatus, String> {
    downloader::check_binaries()
}

#[tauri::command]
pub async fn install_binaries(app: AppHandle) -> Result<BinaryStatus, String> {
    downloader::install_missing_binaries(&app).await
}

#[tauri::command]
pub async fn search_youtube(query: String) -> Result<Vec<YouTubeSearchResult>, String> {
    downloader::search_youtube(&query).await
}

#[tauri::command]
pub async fn download_youtube_audio(
    app: AppHandle,
    state: State<'_, AppState>,
    request: YouTubeDownloadRequest,
) -> Result<Vec<SoundItem>, String> {
    let lib_dir = PathBuf::from(&state.config.read().map_err(|_| "Lock error")?.library_dir);
    downloader::download_youtube_audio(&app, &lib_dir, request).await?;
    Ok(watcher::sync_library_and_notify(&app, &lib_dir))
}

#[tauri::command]
pub async fn search_myinstants(query: String) -> Result<Vec<MyInstantsResult>, String> {
    downloader::search_myinstants(&query).await
}

#[tauri::command]
pub async fn preview_remote_audio(
    state: State<'_, AppState>,
    url: String,
) -> Result<PreviewState, String> {
    // Toggle stop if clicking preview on the currently playing remote URL
    let current = state.audio.get_voice_state().preview;
    if current.remote_url.as_deref() == Some(url.as_str()) && current.is_playing {
        state.audio.stop_preview();
        return Ok(PreviewState::default());
    }

    let bytes = downloader::fetch_remote_audio_bytes(&url).await?;
    let ext = Path::new(&url)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_string());
    state
        .audio
        .play_remote_preview(url, bytes, ext.as_deref().or(Some("mp3")))
}

#[tauri::command]
pub async fn download_myinstants_sound(
    app: AppHandle,
    state: State<'_, AppState>,
    title: String,
    mp3_url: String,
    category: AudioCategory,
) -> Result<Vec<SoundItem>, String> {
    let lib_dir = PathBuf::from(&state.config.read().map_err(|_| "Lock error")?.library_dir);
    downloader::download_myinstants_sound(&app, &lib_dir, &title, &mp3_url, category).await?;
    Ok(watcher::sync_library_and_notify(&app, &lib_dir))
}

#[tauri::command]
pub fn import_local_files(
    app: AppHandle,
    state: State<'_, AppState>,
    paths: Vec<String>,
    category: AudioCategory,
) -> Result<Vec<SoundItem>, String> {
    let lib_dir = PathBuf::from(&state.config.read().map_err(|_| "Lock error")?.library_dir);
    downloader::import_local_audio_files(&lib_dir, paths, category)?;
    Ok(watcher::sync_library_and_notify(&app, &lib_dir))
}
