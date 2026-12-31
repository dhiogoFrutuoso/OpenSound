use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use uuid::Uuid;

use crate::audio::probe_duration_ms;
use crate::error::{AppError, AppResult};
use crate::models::{
    ApoConfig, AppConfig, AudioCategory, DjConfig, LibraryData, MixerConfig, SoundItem,
};

pub const SUPPORTED_AUDIO_EXTENSIONS: [&str; 4] = ["mp3", "wav", "ogg", "flac"];

/// Calibrated studio hardware pad colors (no generic AI neon indigo/purple palette).
pub const STUDIO_PAD_PALETTE: [&str; 10] = [
    "#F59E0B", // Signal Amber
    "#38BDF8", // Technical Blue
    "#22C55E", // Signal Green
    "#EF4444", // Matte Crimson
    "#FB923C", // Warm Copper
    "#14B8A6", // Broadcast Teal
    "#EAB308", // Studio Gold
    "#60A5FA", // Console Sky
    "#F43F5E", // Cue Rose
    "#84CC16", // Meter Lime
];

const WINDOWS_RESERVED_NAMES: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Returns `%APPDATA%\OpenSound` (creates directory if missing).
pub fn app_data_dir() -> AppResult<PathBuf> {
    let base = dirs::config_dir().ok_or_else(|| {
        AppError::Config("Não foi possível localizar o diretório %APPDATA%.".to_string())
    })?;
    let dir = base.join("OpenSound");
    fs::create_dir_all(&dir).map_err(|e| {
        AppError::io(
            format!("Falha ao criar pasta de dados '{}'", dir.display()),
            e,
        )
    })?;
    Ok(dir)
}

/// Returns `%APPDATA%\OpenSound\bin` for auto-installed `yt-dlp.exe` and `ffmpeg.exe`.
pub fn bin_dir() -> AppResult<PathBuf> {
    let dir = app_data_dir()?.join("bin");
    fs::create_dir_all(&dir).map_err(|e| {
        AppError::io(
            format!("Falha ao criar pasta bin '{}'", dir.display()),
            e,
        )
    })?;
    Ok(dir)
}

/// Fallback library directory: `Documentos\OpenSound\Biblioteca`.
pub fn default_library_dir() -> AppResult<PathBuf> {
    let docs = dirs::document_dir().or_else(dirs::home_dir).ok_or_else(|| {
        AppError::Config("Não foi possível localizar a pasta Documentos.".to_string())
    })?;
    Ok(docs.join("OpenSound").join("Biblioteca"))
}

pub fn config_file_path() -> AppResult<PathBuf> {
    Ok(app_data_dir()?.join("config.json"))
}

pub fn library_file_path() -> AppResult<PathBuf> {
    Ok(app_data_dir()?.join("library.json"))
}

/// Ensures `<library_dir>/efeitos` and `<library_dir>/sons` exist on disk.
pub fn ensure_library_subfolders(library_dir: &Path) -> AppResult<()> {
    fs::create_dir_all(library_dir.join(AudioCategory::Efeitos.folder_name()))
        .map_err(|e| AppError::io("Falha ao criar pasta /efeitos", e))?;
    fs::create_dir_all(library_dir.join(AudioCategory::Sons.folder_name()))
        .map_err(|e| AppError::io("Falha ao criar pasta /sons", e))?;
    Ok(())
}

/// Normalizes an `AppConfig` loaded from disk (clamping volume and falling back on empty paths).
pub fn normalize_config(mut cfg: AppConfig, fallback_dir: &Path) -> AppConfig {
    if cfg.library_dir.trim().is_empty() {
        cfg.library_dir = fallback_dir.to_string_lossy().to_string();
    }
    if !cfg.master_volume.is_finite() {
        cfg.master_volume = 1.0;
    } else {
        cfg.master_volume = cfg.master_volume.clamp(0.0, 1.5);
    }
    if !cfg.sfx_master_gain_db.is_finite() {
        cfg.sfx_master_gain_db = 0.0;
    } else {
        cfg.sfx_master_gain_db = cfg.sfx_master_gain_db.clamp(-60.0, 6.0);
    }
    if let Some(dev) = &cfg.output_device {
        if dev.trim().is_empty() {
            cfg.output_device = None;
        }
    }
    cfg.mixer = cfg.mixer.normalized();
    cfg.dj = cfg.dj.normalized();
    cfg
}

/// Loads `%APPDATA%\OpenSound\config.json` or creates it with safe defaults.
pub fn load_or_init_config() -> AppResult<AppConfig> {
    let path = config_file_path()?;
    let fallback_dir = default_library_dir()?;

    if path.exists() {
        let raw = fs::read_to_string(&path)
            .map_err(|e| AppError::io("Falha ao ler config.json", e))?;
        if let Ok(parsed) = serde_json::from_str::<AppConfig>(&raw) {
            let cfg = normalize_config(parsed, &fallback_dir);
            ensure_library_subfolders(Path::new(&cfg.library_dir))?;
            return Ok(cfg);
        }
    }

    ensure_library_subfolders(&fallback_dir)?;
    let cfg = AppConfig {
        library_dir: fallback_dir.to_string_lossy().to_string(),
        master_volume: 1.0,
        sfx_master_gain_db: 0.0,
        output_device: None,
        mixer: MixerConfig::default(),
        apo: ApoConfig::default(),
        dj: DjConfig::default(),
    };
    save_config(&cfg)?;
    Ok(cfg)
}

pub fn save_config(config: &AppConfig) -> AppResult<()> {
    let path = config_file_path()?;
    let json = serde_json::to_string_pretty(config)
        .map_err(|e| AppError::Config(format!("Falha ao serializar config.json: {e}")))?;
    write_atomic(&path, json.as_bytes(), "Falha ao gravar config.json")
}

pub fn load_library() -> AppResult<LibraryData> {
    let path = library_file_path()?;
    if !path.exists() {
        return Ok(LibraryData::default());
    }
    let raw = fs::read_to_string(&path)
        .map_err(|e| AppError::io("Falha ao ler library.json", e))?;
    let data = serde_json::from_str::<LibraryData>(&raw).unwrap_or_default();
    Ok(data)
}

pub fn save_library(data: &LibraryData) -> AppResult<()> {
    let path = library_file_path()?;
    let json = serde_json::to_string_pretty(data)
        .map_err(|e| AppError::Library(format!("Falha ao serializar library.json: {e}")))?;
    write_atomic(&path, json.as_bytes(), "Falha ao gravar library.json")
}

/// Atomically writes bytes to a `.tmp` sibling and replaces the target file to avoid corruption.
fn write_atomic(target: &Path, bytes: &[u8], err_context: &str) -> AppResult<()> {
    let tmp_path = target.with_extension("json.tmp");
    {
        let mut file =
            File::create(&tmp_path).map_err(|e| AppError::io(err_context, e))?;
        file.write_all(bytes)
            .map_err(|e| AppError::io(err_context, e))?;
        file.sync_all()
            .map_err(|e| AppError::io(err_context, e))?;
    }

    if fs::rename(&tmp_path, target).is_err() {
        // Windows rename fails if destination already exists; fall back to remove + rename
        if target.exists() {
            let _ = fs::remove_file(target);
        }
        fs::rename(&tmp_path, target).map_err(|e| {
            let _ = fs::remove_file(&tmp_path);
            AppError::io(err_context, e)
        })?;
    }

    Ok(())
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

/// Checks whether a path is a temporary download/write artifact that the watcher should ignore.
pub fn is_temp_artifact(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "part" | "tmp" | "ytdl" | "crdownload"
            )
        })
}

/// Normalizes a relative path key using forward slashes (e.g. `efeitos/boom.mp3`).
pub fn build_relative_path(category: AudioCategory, file_name: &str) -> String {
    let clean_name = file_name
        .replace('\\', "/")
        .rsplit('/')
        .next()
        .unwrap_or(file_name)
        .trim()
        .to_string();
    format!("{}/{}", category.folder_name(), clean_name)
}

/// Resolves a safe absolute path from `library_dir` and a relative `SoundItem.relative_path`.
/// Neutralizes any `..`, `.`, or backslash traversal segments.
pub fn resolve_item_path(library_dir: &Path, relative_path: &str) -> PathBuf {
    let mut full = library_dir.to_path_buf();
    for segment in relative_path.replace('\\', "/").split('/') {
        let trimmed = segment.trim();
        if !trimmed.is_empty() && trimmed != ".." && trimmed != "." {
            full.push(trimmed);
        }
    }
    full
}

/// Reconciles disk contents in `/efeitos` and `/sons` against `library.json`.
/// Preserves existing metadata, auto-registers newly discovered files, and prunes removed ones.
pub fn reconcile_library(library_dir: &Path) -> AppResult<LibraryData> {
    ensure_library_subfolders(library_dir)?;
    let existing = load_library()?;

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

                let color_index = discovered_items.len() % STUDIO_PAD_PALETTE.len();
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
                    color: STUDIO_PAD_PALETTE[color_index].to_string(),
                    duration_ms,
                    bpm: None,
                    hot_cues: Vec::new(),
                    created_at: now_ts,
                });
            }
        }
    }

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
pub fn move_library_files(old_dir: &Path, new_dir: &Path) -> AppResult<usize> {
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
                    AppError::io(
                        format!(
                            "Falha ao copiar '{}' para '{}'",
                            src_path.display(),
                            dst_path.display()
                        ),
                        e,
                    )
                })?;
                fs::remove_file(&src_path).map_err(|e| {
                    AppError::io(
                        format!(
                            "Arquivo copiado, mas falha ao remover origem '{}'",
                            src_path.display()
                        ),
                        e,
                    )
                })?;
            }
            moved_count += 1;
        }
    }

    Ok(moved_count)
}

/// Sanitizes an arbitrary title into a clean Windows-safe filename stem (no extension).
/// Protects against invalid path characters, trailing dots/spaces, and Windows reserved device names.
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
    let trimmed = cleaned.trim().trim_matches('.').trim().to_string();
    let limited: String = trimmed
        .chars()
        .take(80)
        .collect::<String>()
        .trim()
        .trim_matches('.')
        .trim()
        .to_string();

    if limited.is_empty() {
        return format!("audio_{}", unix_timestamp_secs());
    }

    let upper = limited.to_ascii_uppercase();
    let base_stem = upper.split('.').next().unwrap_or(&upper);
    if WINDOWS_RESERVED_NAMES.contains(&base_stem) {
        format!("{limited}_audio")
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
        let next = dir.join(format!("{stem} ({index}).{ext}"));
        if !next.exists() {
            return next;
        }
    }

    dir.join(format!("{stem}_{}.{ext}", Uuid::new_v4()))
}

fn unix_timestamp_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_and_resolve_relative_path_stays_portable_and_blocks_traversal() {
        let rel = build_relative_path(AudioCategory::Efeitos, "vine_boom.mp3");
        assert_eq!(rel, "efeitos/vine_boom.mp3");

        let root = Path::new("C:/AudioLib");
        let resolved = resolve_item_path(root, &rel);
        assert_eq!(resolved, root.join("efeitos").join("vine_boom.mp3"));

        let escaped = resolve_item_path(root, "../../Windows/System32\\evil.mp3");
        assert_eq!(
            escaped,
            root.join("Windows").join("System32").join("evil.mp3")
        );
    }

    #[test]
    fn sanitize_filename_stem_cleans_windows_hazards_and_reserved_names() {
        assert_eq!(sanitize_filename_stem("Air:Horn*<v2>?"), "Air_Horn__v2__");
        assert_eq!(sanitize_filename_stem("CON"), "CON_audio");
        assert_eq!(sanitize_filename_stem("nul"), "nul_audio");
        assert_eq!(sanitize_filename_stem("...track..."), "track");
        assert!(sanitize_filename_stem("   ").starts_with("audio_"));
    }

    #[test]
    fn normalize_config_clamps_volume_and_recovers_empty_library_dir() {
        let fallback = Path::new("C:/Users/Test/Documents/OpenSound/Biblioteca");
        let raw = AppConfig {
            library_dir: "   ".to_string(),
            master_volume: 4.5,
            sfx_master_gain_db: 18.0,
            output_device: Some("  ".to_string()),
            mixer: MixerConfig::default(),
            apo: ApoConfig::default(),
            dj: DjConfig::default(),
        };

        let normalized = normalize_config(raw, fallback);
        assert_eq!(
            normalized.library_dir,
            fallback.to_string_lossy().to_string()
        );
        assert_eq!(normalized.master_volume, 1.5);
        assert_eq!(normalized.sfx_master_gain_db, 6.0);
        assert_eq!(normalized.output_device, None);
    }

    #[test]
    fn is_supported_audio_and_temp_artifact_detection() {
        assert!(is_supported_audio_file(Path::new("beat.MP3")));
        assert!(is_supported_audio_file(Path::new("kick.wav")));
        assert!(!is_supported_audio_file(Path::new("track.mp3.part")));
        assert!(is_temp_artifact(Path::new("track.mp3.part")));
        assert!(is_temp_artifact(Path::new("config.json.tmp")));
    }

    #[test]
    fn dj_config_defaults_keyboard_mode_enabled_to_true_and_preserves_explicit_false() {
        assert!(DjConfig::default().keyboard_mode_enabled);

        let legacy: DjConfig = serde_json::from_str("{}").unwrap();
        assert!(legacy.keyboard_mode_enabled);

        let explicit_off: DjConfig =
            serde_json::from_str(r#"{"keyboardModeEnabled": false}"#).unwrap();
        assert!(!explicit_off.keyboard_mode_enabled);
    }
}
