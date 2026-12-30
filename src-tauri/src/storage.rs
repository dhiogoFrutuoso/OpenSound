use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use uuid::Uuid;

use crate::audio::probe_duration_ms;
use crate::models::{AppConfig, AudioCategory, LibraryData, SoundItem};

pub const SUPPORTED_AUDIO_EXTENSIONS: [&str; 4] = ["mp3", "wav", "ogg", "flac"];

const PAD_COLOR_PALETTE: [&str; 10] = [
    "#6366f1", // Indigo
    "#8b5cf6", // Violet
    "#ec4899", // Pink
    "#f43f5e", // Rose
    "#f97316", // Orange
    "#eab308", // Amber
    "#10b981", // Emerald
    "#14b8a6", // Teal
    "#06b6d4", // Cyan
    "#3b82f6", // Blue
];

/// Returns `%APPDATA%\OpenSound` (creates directory if missing).
pub fn app_data_dir() -> Result<PathBuf, String> {
    let base = dirs::config_dir()
        .ok_or_else(|| "Não foi possível localizar o diretório %APPDATA%".to_string())?;
    let dir = base.join("OpenSound");
    fs::create_dir_all(&dir)
        .map_err(|e| format!("Falha ao criar pasta de dados '{}': {}", dir.display(), e))?;
    Ok(dir)
}

/// Returns `%APPDATA%\OpenSound\bin` for auto-installed `yt-dlp.exe` and `ffmpeg.exe`.
pub fn bin_dir() -> Result<PathBuf, String> {
    let dir = app_data_dir()?.join("bin");
    fs::create_dir_all(&dir)
        .map_err(|e| format!("Falha ao criar pasta bin '{}': {}", dir.display(), e))?;
    Ok(dir)
}

/// Fallback library directory: `Documentos\OpenSound\Biblioteca`.
pub fn default_library_dir() -> Result<PathBuf, String> {
    let docs = dirs::document_dir()
        .or_else(dirs::home_dir)
        .ok_or_else(|| "Não foi possível localizar a pasta Documentos".to_string())?;
    Ok(docs.join("OpenSound").join("Biblioteca"))
}

pub fn config_file_path() -> Result<PathBuf, String> {
    Ok(app_data_dir()?.join("config.json"))
}

pub fn library_file_path() -> Result<PathBuf, String> {
    Ok(app_data_dir()?.join("library.json"))
}

/// Ensures `<library_dir>/efeitos` and `<library_dir>/sons` exist on disk.
pub fn ensure_library_subfolders(library_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(library_dir.join(AudioCategory::Efeitos.folder_name()))
        .map_err(|e| format!("Falha ao criar pasta /efeitos: {}", e))?;
    fs::create_dir_all(library_dir.join(AudioCategory::Sons.folder_name()))
        .map_err(|e| format!("Falha ao criar pasta /sons: {}", e))?;
    Ok(())
}

/// Loads `%APPDATA%\OpenSound\config.json` or creates it with safe defaults.
pub fn load_or_init_config() -> Result<AppConfig, String> {
    let path = config_file_path()?;
    if path.exists() {
        let raw = fs::read_to_string(&path)
            .map_err(|e| format!("Falha ao ler config.json: {}", e))?;
        if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(&raw) {
            if cfg.library_dir.trim().is_empty() {
                cfg.library_dir = default_library_dir()?.to_string_lossy().to_string();
            }
            cfg.master_volume = cfg.master_volume.clamp(0.0, 1.5);
            ensure_library_subfolders(Path::new(&cfg.library_dir))?;
            return Ok(cfg);
        }
    }

    let default_dir = default_library_dir()?;
    ensure_library_subfolders(&default_dir)?;
    let cfg = AppConfig {
        library_dir: default_dir.to_string_lossy().to_string(),
        master_volume: 1.0,
        output_device: None,
    };
    save_config(&cfg)?;
    Ok(cfg)
}

pub fn save_config(config: &AppConfig) -> Result<(), String> {
    let path = config_file_path()?;
    let json = serde_json::to_string_pretty(config)
        .map_err(|e| format!("Falha ao serializar config.json: {}", e))?;
    fs::write(&path, json).map_err(|e| format!("Falha ao gravar config.json: {}", e))
}

pub fn load_library() -> Result<LibraryData, String> {
    let path = library_file_path()?;
    if !path.exists() {
        return Ok(LibraryData::default());
    }
    let raw = fs::read_to_string(&path)
        .map_err(|e| format!("Falha ao ler library.json: {}", e))?;
    let data = serde_json::from_str::<LibraryData>(&raw).unwrap_or_default();
    Ok(data)
}

pub fn save_library(data: &LibraryData) -> Result<(), String> {
    let path = library_file_path()?;
    let json = serde_json::to_string_pretty(data)
        .map_err(|e| format!("Falha ao serializar library.json: {}", e))?;
    fs::write(&path, json).map_err(|e| format!("Falha ao gravar library.json: {}", e))
}

/// Checks whether a path has a supported audio extension (`.mp3`, `.wav`, `.ogg`, `.flac`).
pub fn is_supported_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| {
            let lower = ext.to_ascii_lowercase();
            SUPPORTED_AUDIO_EXTENSIONS.contains(&lower.as_str())
        })
        .unwrap_or(false)
}

/// Normalizes a relative path key using forward slashes (e.g. `efeitos/boom.mp3`).
pub fn build_relative_path(category: AudioCategory, file_name: &str) -> String {
    format!("{}/{}", category.folder_name(), file_name)
}

/// Resolves an absolute path from `library_dir` and a relative `SoundItem.relative_path`.
pub fn resolve_item_path(library_dir: &Path, relative_path: &str) -> PathBuf {
    let mut full = library_dir.to_path_buf();
    for segment in relative_path.split('/') {
        if !segment.is_empty() && segment != ".." && segment != "." {
            full.push(segment);
        }
    }
    full
}

/// Reconciles disk contents in `/efeitos` and `/sons` against `library.json`.
/// Preserves existing metadata, auto-registers newly discovered files, and prunes removed ones.
pub fn reconcile_library(library_dir: &Path) -> Result<LibraryData, String> {
    ensure_library_subfolders(library_dir)?;
    let existing = load_library()?;

    // Case-insensitive lookup on Windows so metadata survives casing tweaks
    let mut existing_map: HashMap<String, SoundItem> = existing
        .items
        .into_iter()
        .map(|item| (item.relative_path.to_ascii_lowercase(), item))
        .collect();

    let mut discovered_items: Vec<SoundItem> = Vec::new();
    let mut seen_keys: HashSet<String> = HashSet::new();
    let now_ts = unix_timestamp_secs();

    for category in [AudioCategory::Efeitos, AudioCategory::Sons] {
        let folder = library_dir.join(category.folder_name());
        let Ok(entries) = fs::read_dir(&folder) else {
            continue;
        };

        let mut files: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|entry| entry.path()))
            .filter(|p| p.is_file() && is_supported_audio_file(p))
            .collect();
        files.sort();

        for file_path in files {
            let Some(file_name) = file_path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let rel_path = build_relative_path(category, file_name);
            let key = rel_path.to_ascii_lowercase();
            if !seen_keys.insert(key.clone()) {
                continue;
            }

            if let Some(mut item) = existing_map.remove(&key) {
                item.relative_path = rel_path;
                item.category = category;
                if item.duration_ms.is_none() {
                    item.duration_ms = probe_duration_ms(&file_path);
                }
                discovered_items.push(item);
            } else {
                let display_name = file_path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(file_name)
                    .replace(['_', '-'], " ")
                    .trim()
                    .to_string();

                let color_index = discovered_items.len() % PAD_COLOR_PALETTE.len();
                let duration_ms = probe_duration_ms(&file_path);

                discovered_items.push(SoundItem {
                    id: Uuid::new_v4().to_string(),
                    name: if display_name.is_empty() {
                        file_name.to_string()
                    } else {
                        display_name
                    },
                    category,
                    relative_path: rel_path,
                    hotkey: None,
                    gain_db: 0.0,
                    color: PAD_COLOR_PALETTE[color_index].to_string(),
                    duration_ms,
                    bpm: None,
                    hot_cues: Vec::new(),
                    created_at: now_ts,
                });
            }
        }
    }

    // Sort deterministically by creation order then name
    discovered_items.sort_by(|a, b| {
        a.created_at
            .cmp(&b.created_at)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    let updated = LibraryData {
        version: 1,
        items: discovered_items,
    };
    save_library(&updated)?;
    Ok(updated)
}

/// Moves all audio files from `old_dir/{efeitos,sons}` into `new_dir/{efeitos,sons}`.
/// Handles cross-volume moves transparently using copy + remove fallback.
pub fn move_library_files(old_dir: &Path, new_dir: &Path) -> Result<usize, String> {
    if old_dir == new_dir {
        return Ok(0);
    }
    ensure_library_subfolders(new_dir)?;

    let mut moved_count = 0usize;

    for category in [AudioCategory::Efeitos, AudioCategory::Sons] {
        let src_folder = old_dir.join(category.folder_name());
        let dst_folder = new_dir.join(category.folder_name());
        let Ok(entries) = fs::read_dir(&src_folder) else {
            continue;
        };

        for entry in entries.flatten() {
            let src_path = entry.path();
            if !src_path.is_file() || !is_supported_audio_file(&src_path) {
                continue;
            }
            let Some(file_name) = src_path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let dst_path = resolve_unique_file_path(&dst_folder, file_name);

            if fs::rename(&src_path, &dst_path).is_err() {
                fs::copy(&src_path, &dst_path).map_err(|e| {
                    format!(
                        "Falha ao copiar '{}' para '{}': {}",
                        src_path.display(),
                        dst_path.display(),
                        e
                    )
                })?;
                fs::remove_file(&src_path).map_err(|e| {
                    format!(
                        "Arquivo copiado, mas falha ao remover origem '{}': {}",
                        src_path.display(),
                        e
                    )
                })?;
            }
            moved_count += 1;
        }
    }

    Ok(moved_count)
}

/// Sanitizes an arbitrary title into a clean Windows-safe filename stem (no extension).
pub fn sanitize_filename_stem(raw: &str) -> String {
    let invalid = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if invalid.contains(&c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').to_string();
    let limited: String = trimmed.chars().take(80).collect();
    if limited.is_empty() {
        format!("audio_{}", unix_timestamp_secs())
    } else {
        limited
    }
}

/// Returns a non-colliding file path inside `dir`, appending ` (2)`, ` (3)`, etc. if needed.
pub fn resolve_unique_file_path(dir: &Path, file_name: &str) -> PathBuf {
    let candidate = dir.join(file_name);
    if !candidate.exists() {
        return candidate;
    }

    let path = Path::new(file_name);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("audio");
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("mp3");

    for index in 2..=9999 {
        let next = dir.join(format!("{} ({}).{}", stem, index, ext));
        if !next.exists() {
            return next;
        }
    }

    dir.join(format!("{}_{}.{}", stem, Uuid::new_v4(), ext))
}

fn unix_timestamp_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
