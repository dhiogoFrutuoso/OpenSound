use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};

use notify::{Config, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use tauri::{AppHandle, Emitter, Manager};

use crate::models::{AudioCategory, SoundItem};
use crate::storage;
use crate::AppState;

enum WatcherControl {
    SwitchDir(PathBuf),
}

/// Live filesystem watcher monitoring `<library_dir>/efeitos` and `<library_dir>/sons`
/// for real-time manual additions, renames, and deletions of `.mp3`, `.wav`, `.ogg`, and `.flac`.
pub struct LibraryWatcher {
    control_tx: Mutex<mpsc::Sender<WatcherControl>>,
}

impl LibraryWatcher {
    pub fn start(initial_dir: PathBuf, app: AppHandle) -> Self {
        let (control_tx, control_rx) = mpsc::channel::<WatcherControl>();

        thread::Builder::new()
            .name("opensound-library-watcher".to_string())
            .spawn(move || {
                run_watcher_loop(initial_dir, control_rx, app);
            })
            .expect("Falha ao iniciar thread do monitor de biblioteca");

        Self {
            control_tx: Mutex::new(control_tx),
        }
    }

    /// Re-targets the watcher to a newly selected library directory.
    pub fn switch_directory(&self, new_dir: PathBuf) {
        if let Ok(tx) = self.control_tx.lock() {
            let _ = tx.send(WatcherControl::SwitchDir(new_dir));
        }
    }
}

fn run_watcher_loop(
    mut current_dir: PathBuf,
    control_rx: mpsc::Receiver<WatcherControl>,
    app: AppHandle,
) {
    let (fs_tx, fs_rx) = mpsc::channel::<notify::Result<Event>>();
    let mut watcher = create_watcher_for_dir(&current_dir, fs_tx.clone());

    let mut dirty_since: Option<Instant> = None;
    let debounce_window = Duration::from_millis(350);

    loop {
        // Check if the user switched library directories
        if let Ok(WatcherControl::SwitchDir(next_dir)) = control_rx.try_recv() {
            current_dir = next_dir;
            drop(watcher);
            watcher = create_watcher_for_dir(&current_dir, fs_tx.clone());
            dirty_since = None;
        }

        // Wait briefly for filesystem events
        match fs_rx.recv_timeout(Duration::from_millis(120)) {
            Ok(Ok(event)) => {
                if is_relevant_event(&event) {
                    dirty_since = Some(Instant::now());
                }
            }
            Ok(Err(err)) => {
                eprintln!("[OpenSound Watcher] Erro de monitoramento: {}", err);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }

        // Debounce rapid bursts (e.g. yt-dlp/ffmpeg writing or renaming temp files)
        if let Some(last_change) = dirty_since {
            if last_change.elapsed() >= debounce_window {
                dirty_since = None;
                sync_library_and_notify(&app, &current_dir);
            }
        }
    }
}

fn create_watcher_for_dir(
    library_dir: &Path,
    tx: mpsc::Sender<notify::Result<Event>>,
) -> Option<RecommendedWatcher> {
    let _ = storage::ensure_library_subfolders(library_dir);

    let mut watcher = RecommendedWatcher::new(tx, Config::default()).ok()?;
    let efeitos_dir = library_dir.join(AudioCategory::Efeitos.folder_name());
    let sons_dir = library_dir.join(AudioCategory::Sons.folder_name());

    let _ = watcher.watch(&efeitos_dir, RecursiveMode::NonRecursive);
    let _ = watcher.watch(&sons_dir, RecursiveMode::NonRecursive);
    Some(watcher)
}

fn is_relevant_event(event: &Event) -> bool {
    let interesting_kind = matches!(
        event.kind,
        EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
    );
    if !interesting_kind {
        return false;
    }

    // Trigger reconcile if any touched path is a supported audio file (or unknown on rename/remove)
    event.paths.is_empty()
        || event
            .paths
            .iter()
            .any(|p| storage::is_supported_audio_file(p) || p.extension().is_none())
}

/// Reconciles disk state with `library.json`, updates RAM cache for `/efeitos`,
/// re-syncs global shortcuts, and emits `library:updated` to the frontend.
pub fn sync_library_and_notify(app: &AppHandle, library_dir: &Path) -> Vec<SoundItem> {
    let Ok(updated) = storage::reconcile_library(library_dir) else {
        return Vec::new();
    };

    let state = app.state::<AppState>();

    // Update shared library state
    if let Ok(mut guard) = state.library.write() {
        *guard = updated.clone();
    }

    // Retain only valid SFX IDs in RAM cache and preload newly added SFX in background
    let valid_sfx_ids: HashSet<String> = updated
        .items
        .iter()
        .filter(|i| i.category == AudioCategory::Efeitos)
        .map(|i| i.id.clone())
        .collect();
    state.audio.retain_effects(&valid_sfx_ids);

    let missing_sfx: Vec<(String, PathBuf)> = updated
        .items
        .iter()
        .filter(|i| {
            i.category == AudioCategory::Efeitos && !state.audio.is_effect_cached(&i.id)
        })
        .map(|i| {
            (
                i.id.clone(),
                storage::resolve_item_path(library_dir, &i.relative_path),
            )
        })
        .collect();

    if !missing_sfx.is_empty() {
        let app_clone = app.clone();
        thread::spawn(move || {
            let state = app_clone.state::<AppState>();
            for (id, path) in missing_sfx {
                let _ = state.audio.preload_effect(&id, &path);
            }
        });
    }

    // Keep global shortcuts synchronized if a file with a shortcut was manually removed
    state.hotkeys.sync_from_library(app, &updated.items);

    let _ = app.emit("library:updated", &updated.items);
    updated.items
}
