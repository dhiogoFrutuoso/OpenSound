pub mod audio;
pub mod commands;
pub mod downloader;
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
    tauri::Builder::default()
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
            let config = storage::load_or_init_config()
                .expect("Falha ao inicializar configuração do OpenSound");
            let library_dir = PathBuf::from(&config.library_dir);

            // 2. Reconcile %APPDATA%\OpenSound\library.json against disk
            let library = storage::reconcile_library(&library_dir).unwrap_or_default();

            // 3. Boot low-latency 48kHz stereo f32 polyphonic audio engine
            let audio = AudioEngine::new(
                config.master_volume,
                config.output_device.clone(),
                handle.clone(),
            );

            // 4. Register saved Windows global shortcuts
            let hotkeys = HotkeyManager::new();
            hotkeys.sync_from_library(&handle, &library.items);

            // 5. Start live filesystem watcher on /efeitos and /sons
            let watcher = LibraryWatcher::start(library_dir.clone(), handle.clone());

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
            thread::Builder::new()
                .name("opensound-sfx-preloader".to_string())
                .spawn(move || {
                    let state = preload_handle.state::<AppState>();
                    for (id, path) in sfx_to_preload {
                        let _ = state.audio.preload_effect(&id, &path);
                    }
                })
                .ok();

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
            commands::play_effect,
            commands::play_preview,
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
        ])
        .run(tauri::generate_context!())
        .expect("Erro ao executar OpenSound");
}
