use serde::{Deserialize, Serialize};

/// Audio category corresponding directly to `/efeitos` and `/sons` subfolders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AudioCategory {
    Efeitos,
    Sons,
}

impl AudioCategory {
    pub fn folder_name(self) -> &'static str {
        match self {
            AudioCategory::Efeitos => "efeitos",
            AudioCategory::Sons => "sons",
        }
    }
}

/// Persisted user configuration stored at `%APPDATA%\OpenSound\config.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    pub library_dir: String,
    pub master_volume: f32,
    pub output_device: Option<String>,
}

/// Hot cue metadata prepared for Phase 3 (DJ Deck integration).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotCue {
    pub index: u8,
    pub position_ms: u64,
    pub label: String,
    pub color: String,
}

/// Metadata for a single audio item in `library.json`.
/// `relative_path` is strictly relative to `config.library_dir` (e.g. `efeitos/boom.mp3`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SoundItem {
    pub id: String,
    pub name: String,
    pub category: AudioCategory,
    pub relative_path: String,
    pub hotkey: Option<String>,
    pub gain_db: f32,
    pub color: String,
    pub duration_ms: Option<u64>,
    pub bpm: Option<f32>,
    pub hot_cues: Vec<HotCue>,
    pub created_at: u64,
}

/// Top-level schema of `%APPDATA%\OpenSound\library.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryData {
    pub version: u32,
    pub items: Vec<SoundItem>,
}

impl Default for LibraryData {
    fn default() -> Self {
        Self {
            version: 1,
            items: Vec::new(),
        }
    }
}

/// Output device descriptor returned by CPAL.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioDeviceInfo {
    pub name: String,
    pub is_default: bool,
}

/// Real-time preview player state emitted to the frontend.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PreviewState {
    pub item_id: Option<String>,
    pub remote_url: Option<String>,
    pub is_playing: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
}

/// Real-time playback state for active SFX pads and Sons/Remote preview.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct VoiceStateEvent {
    pub active_ids: Vec<String>,
    pub preview: PreviewState,
}

/// Lock-free stereo peak levels emitted to the `<CanvasVuMeter />` at ~30 Hz when active.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeterPayload {
    pub peak_l: f32,
    pub peak_r: f32,
}

/// Verification status for `yt-dlp.exe` and `ffmpeg.exe`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BinaryStatus {
    pub yt_dlp_installed: bool,
    pub yt_dlp_path: Option<String>,
    pub ffmpeg_installed: bool,
    pub ffmpeg_path: Option<String>,
    pub bin_dir: String,
}

/// Progress update streamed via Tauri `Channel` while installing `yt-dlp` / `ffmpeg`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BinaryProgressEvent {
    pub tool: String,
    pub stage: String,
    pub percent: f32,
    pub message: String,
}

/// Search item parsed from `yt-dlp ytsearch10`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YouTubeSearchResult {
    pub id: String,
    pub title: String,
    pub channel: String,
    pub duration_seconds: Option<f64>,
    pub duration_text: String,
    pub thumbnail: Option<String>,
    pub url: String,
}

/// Request payload for downloading and optionally trimming a YouTube track.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YouTubeDownloadRequest {
    pub url: String,
    pub file_name: String,
    pub category: AudioCategory,
    pub start_time: Option<String>,
    pub end_time: Option<String>,
}

/// Progress update streamed via Tauri `Channel` during YouTube or MyInstants downloads.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgressEvent {
    pub source: String,
    pub percent: f32,
    pub status: String,
    pub done: bool,
    pub error: Option<String>,
}

/// Scraped button item from MyInstants search.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MyInstantsResult {
    pub title: String,
    pub color: String,
    pub mp3_url: String,
}

/// Partial update payload for editing a `SoundItem`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSoundPayload {
    pub id: String,
    pub name: Option<String>,
    pub gain_db: Option<f32>,
    pub color: Option<String>,
    pub bpm: Option<f32>,
}

/// Response returned after changing library folder.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeLibraryDirResult {
    pub config: AppConfig,
    pub moved_files: usize,
    pub items: Vec<SoundItem>,
}
