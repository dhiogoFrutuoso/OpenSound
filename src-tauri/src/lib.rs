pub mod audio;
pub mod commands;
pub mod downloader;
pub mod error;
pub mod hotkeys;
pub mod models;
pub mod storage;
pub mod watcher;

use std::path::PathBuf;
use std::sync::RwLock;
use std::thread;

use tauri::Manager;
use tauri_plugin_global_shortcut::ShortcutState;

use crate::audio::AudioEngine;
use crate::hotkeys::HotkeyManager;
use crate::models::{AppConfig, AudioCategory, LibraryData};
use crate::watcher::LibraryWatcher;

/// Global managed Tauri state shared across commands, file watcher, and global shortcuts.
pub struct AppState {
    pub config: RwLock<AppConfig>,
    pub library: RwLock<LibraryData>,
    pub audio: AudioEngine,
    pub hotkeys: HotkeyManager,
    pub watcher: LibraryWatcher,
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let build_result = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, shortcut, event| {
                    if event.state == ShortcutState::Pressed {
                        hotkeys::handle_shortcut_pressed(app, shortcut);
                    }
                })
                .build(),
        )
        .setup(|app| {
            let handle = app.handle().clone();

            // 1. Load or initialize %APPDATA%\OpenSound\config.json & ensure /efeitos + /sons
            let config = storage::load_or_init_config()?;
            let library_dir = PathBuf::from(&config.library_dir);

            // 2. Reconcile %APPDATA%\OpenSound\library.json against disk
            let library = storage::reconcile_library(&library_dir).unwrap_or_default();

            // 3. Boot lock-free 48kHz stereo f32 unified audio, mixer, DJ & APO engine
            let audio = AudioEngine::new(
                config.master_volume,
                config.sfx_master_gain_db,
                config.output_device.clone(),
                &config.mixer,
                &config.apo,
                &config.dj,
                handle.clone(),
            )?;

            // 4. Register saved Windows global shortcuts
            let hotkeys = HotkeyManager::new();
            hotkeys.sync_from_library(&handle, &library.items);

            // 5. Start live filesystem watcher on /efeitos and /sons
            let watcher = LibraryWatcher::start(library_dir.clone(), handle.clone())?;

            // Capture SFX list for immediate background RAM preloading
            let sfx_to_preload: Vec<(String, PathBuf)> = library
                .items
                .iter()
                .filter(|item| item.category == AudioCategory::Efeitos)
                .map(|item| {
                    (
                        item.id.clone(),
                        storage::resolve_item_path(&library_dir, &item.relative_path),
                    )
                })
                .collect();

            app.manage(AppState {
                config: RwLock::new(config),
                library: RwLock::new(library),
                audio,
                hotkeys,
                watcher,
            });

            // 6. Preload all /efeitos into RAM asynchronously so startup UI is instantaneous
            let preload_handle = handle.clone();
            let _ = thread::Builder::new()
                .name("opensound-sfx-preloader".to_string())
                .spawn(move || {
                    let state = preload_handle.state::<AppState>();
                    for (id, path) in sfx_to_preload {
                        let _ = state.audio.preload_effect(&id, &path);
                    }
                });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_config,
            commands::get_library,
            commands::refresh_library,
            commands::change_library_dir,
            commands::open_library_in_explorer,
            commands::list_output_devices,
            commands::get_active_output_device,
            commands::set_output_device,
            commands::set_master_volume,
            commands::set_sfx_master_gain,
            commands::play_effect,
            commands::play_preview,
            commands::set_item_live_gain,
            commands::pause_preview,
            commands::resume_preview,
            commands::seek_preview,
            commands::stop_preview,
            commands::stop_all,
            commands::get_voice_state,
            commands::update_sound_item,
            commands::set_sound_hotkey,
            commands::delete_sound_item,
            commands::check_binaries,
            commands::install_binaries,
            commands::search_youtube,
            commands::download_youtube_audio,
            commands::search_myinstants,
            commands::preview_remote_audio,
            commands::download_myinstants_sound,
            commands::import_local_files,
            commands::get_mixer_state,
            commands::list_mixer_devices,
            commands::list_audio_sessions,
            commands::set_strip_hardware_device,
            commands::set_strip_app_process,
            commands::update_strip_params,
            commands::add_app_strip,
            commands::remove_app_strip,
            commands::set_master_bus_device,
            commands::update_master_params,
            commands::subscribe_mixer_meters,
            commands::unsubscribe_mixer_meters,
            commands::open_vb_cable_page,
            // Phase 3 Block B: Native Windows APO Direct Mic Injection
            commands::get_apo_status,
            commands::install_apo_microphone,
            commands::uninstall_apo_microphone,
            commands::set_apo_mode,
            commands::open_apo_debug_log,
            commands::reinitialize_audio_streams,
            // Phase 3 Block A: Live Battle DJ Dual-Deck, FX, CUE & MIDI
            commands::get_dj_config,
            commands::update_dj_config,
            commands::dj_load_track,
            commands::dj_unload_track,
            commands::dj_set_playing,
            commands::dj_seek,
            commands::dj_set_hot_cue,
            commands::dj_clear_hot_cue,
            commands::dj_jump_hot_cue,
            commands::dj_set_bpm,
            commands::dj_scale_bpm,
            commands::dj_set_deck_params,
            commands::dj_platter_touch,
            commands::dj_platter_delta,
            commands::dj_jog_touch,
            commands::dj_jog_velocity,
            commands::dj_jog_nudge,
            commands::dj_trigger_backspin,
            commands::dj_set_vinyl_brake,
            commands::dj_set_reverse,
            commands::dj_set_beat_cut,
            commands::dj_set_beat_roll,
            commands::dj_set_auto_loop,
            commands::dj_scale_loop,
            commands::dj_clear_loop,
            commands::dj_sync_deck,
            commands::dj_set_crossfader,
            commands::dj_set_cue_output,
            commands::dj_set_cue_mix,
            commands::dj_set_fx,
            commands::dj_trigger_echo_out,
            commands::subscribe_dj_telemetry,
            commands::unsubscribe_dj_telemetry,
            commands::list_midi_devices,
            commands::connect_midi_device,
            commands::set_midi_learn,
            commands::save_midi_mappings,
        ])
        .run(tauri::generate_context!());

    if let Err(err) = build_result {
        eprintln!("[OpenSound] Erro fatal ao executar aplicação Tauri: {err}");
    }
}
