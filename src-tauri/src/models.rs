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
    #[serde(default)]
    pub mixer: MixerConfig,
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

// -----------------------------------------------------------------------------
// Phase 2: Real-Time Windows Mixer, DSP Chain, Routing Matrix & Virtual Cable
// -----------------------------------------------------------------------------

pub const MAX_HARDWARE_STRIPS: usize = 3;
pub const MAX_APP_STRIPS: usize = 6;
pub const DEFAULT_APP_STRIPS: usize = 2;
pub const MASTER_BUS_COUNT: usize = 5;
pub const INTERNAL_STRIP_ID: &str = "internal-voicepad";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum MixerBusId {
    A1,
    A2,
    A3,
    B1,
    B2,
}

impl MixerBusId {
    pub const ALL: [MixerBusId; MASTER_BUS_COUNT] = [
        MixerBusId::A1,
        MixerBusId::A2,
        MixerBusId::A3,
        MixerBusId::B1,
        MixerBusId::B2,
    ];

    pub fn index(self) -> usize {
        match self {
            MixerBusId::A1 => 0,
            MixerBusId::A2 => 1,
            MixerBusId::A3 => 2,
            MixerBusId::B1 => 3,
            MixerBusId::B2 => 4,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            MixerBusId::A1 => "A1",
            MixerBusId::A2 => "A2",
            MixerBusId::A3 => "A3",
            MixerBusId::B1 => "B1",
            MixerBusId::B2 => "B2",
        }
    }

    pub fn is_virtual(self) -> bool {
        matches!(self, MixerBusId::B1 | MixerBusId::B2)
    }

    pub fn default_label(self) -> &'static str {
        match self {
            MixerBusId::A1 => "Monitor",
            MixerBusId::A2 => "Caixas",
            MixerBusId::A3 => "Auxiliar",
            MixerBusId::B1 => "Mic Virtual",
            MixerBusId::B2 => "Stream / OBS",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StripKind {
    Hardware,
    App,
    Internal,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EqSettings {
    pub enabled: bool,
    pub low_db: f32,
    pub mid_db: f32,
    pub high_db: f32,
}

impl Default for EqSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            low_db: 0.0,
            mid_db: 0.0,
            high_db: 0.0,
        }
    }
}

impl EqSettings {
    pub fn clamped(&self) -> Self {
        let clamp_db = |v: f32| {
            if v.is_finite() {
                v.clamp(-12.0, 12.0)
            } else {
                0.0
            }
        };
        Self {
            enabled: self.enabled,
            low_db: clamp_db(self.low_db),
            mid_db: clamp_db(self.mid_db),
            high_db: clamp_db(self.high_db),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NoiseGateSettings {
    pub enabled: bool,
    pub threshold_db: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
}

impl Default for NoiseGateSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            threshold_db: -45.0,
            attack_ms: 5.0,
            release_ms: 80.0,
        }
    }
}

impl NoiseGateSettings {
    pub fn clamped(&self) -> Self {
        Self {
            enabled: self.enabled,
            threshold_db: if self.threshold_db.is_finite() {
                self.threshold_db.clamp(-80.0, 0.0)
            } else {
                -45.0
            },
            attack_ms: if self.attack_ms.is_finite() {
                self.attack_ms.clamp(1.0, 100.0)
            } else {
                5.0
            },
            release_ms: if self.release_ms.is_finite() {
                self.release_ms.clamp(10.0, 500.0)
            } else {
                80.0
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompressorSettings {
    pub enabled: bool,
    pub threshold_db: f32,
    pub ratio: f32,
    pub makeup_db: f32,
}

impl Default for CompressorSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            threshold_db: -18.0,
            ratio: 3.0,
            makeup_db: 0.0,
        }
    }
}

impl CompressorSettings {
    pub fn clamped(&self) -> Self {
        Self {
            enabled: self.enabled,
            threshold_db: if self.threshold_db.is_finite() {
                self.threshold_db.clamp(-48.0, 0.0)
            } else {
                -18.0
            },
            ratio: if self.ratio.is_finite() {
                self.ratio.clamp(1.0, 12.0)
            } else {
                3.0
            },
            makeup_db: if self.makeup_db.is_finite() {
                self.makeup_db.clamp(0.0, 18.0)
            } else {
                0.0
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutingMatrix {
    pub a1: bool,
    pub a2: bool,
    pub a3: bool,
    pub b1: bool,
    pub b2: bool,
}

impl Default for RoutingMatrix {
    fn default() -> Self {
        Self {
            a1: true,
            a2: false,
            a3: false,
            b1: false,
            b2: false,
        }
    }
}

impl RoutingMatrix {
    pub fn to_bitmask(self) -> u8 {
        let mut mask = 0u8;
        if self.a1 {
            mask |= 1 << 0;
        }
        if self.a2 {
            mask |= 1 << 1;
        }
        if self.a3 {
            mask |= 1 << 2;
        }
        if self.b1 {
            mask |= 1 << 3;
        }
        if self.b2 {
            mask |= 1 << 4;
        }
        mask
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StripConfig {
    pub id: String,
    pub label: String,
    pub kind: StripKind,
    pub device_id: Option<String>,
    pub device_name: Option<String>,
    pub app_pid: Option<u32>,
    pub app_name: Option<String>,
    pub gain_db: f32,
    pub muted: bool,
    pub solo: bool,
    pub mono: bool,
    #[serde(default)]
    pub gate: NoiseGateSettings,
    #[serde(default)]
    pub compressor: CompressorSettings,
    #[serde(default)]
    pub eq: EqSettings,
    #[serde(default)]
    pub routing: RoutingMatrix,
}

impl StripConfig {
    pub fn new_hardware(index: usize) -> Self {
        let label = match index {
            1 => "Microfone 1".to_string(),
            2 => "Entrada 2".to_string(),
            _ => format!("Entrada {index}"),
        };
        let routing = if index == 1 {
            RoutingMatrix {
                a1: false,
                a2: false,
                a3: false,
                b1: true,
                b2: false,
            }
        } else {
            RoutingMatrix::default()
        };
        Self {
            id: format!("hw-{index}"),
            label,
            kind: StripKind::Hardware,
            device_id: None,
            device_name: None,
            app_pid: None,
            app_name: None,
            gain_db: 0.0,
            muted: false,
            solo: false,
            mono: index == 1,
            gate: NoiseGateSettings::default(),
            compressor: CompressorSettings::default(),
            eq: EqSettings::default(),
            routing,
        }
    }

    pub fn new_app(index: usize) -> Self {
        Self {
            id: format!("app-{index}"),
            label: format!("App {index}"),
            kind: StripKind::App,
            device_id: None,
            device_name: None,
            app_pid: None,
            app_name: None,
            gain_db: 0.0,
            muted: false,
            solo: false,
            mono: false,
            gate: NoiseGateSettings::default(),
            compressor: CompressorSettings::default(),
            eq: EqSettings::default(),
            routing: RoutingMatrix {
                a1: true,
                a2: false,
                a3: false,
                b1: false,
                b2: false,
            },
        }
    }

    pub fn new_internal() -> Self {
        Self {
            id: INTERNAL_STRIP_ID.to_string(),
            label: "Voicepad & DJ".to_string(),
            kind: StripKind::Internal,
            device_id: None,
            device_name: None,
            app_pid: None,
            app_name: None,
            gain_db: 0.0,
            muted: false,
            solo: false,
            mono: false,
            gate: NoiseGateSettings::default(),
            compressor: CompressorSettings::default(),
            eq: EqSettings::default(),
            routing: RoutingMatrix {
                a1: true,
                a2: false,
                a3: false,
                b1: true,
                b2: false,
            },
        }
    }

    pub fn normalized(mut self) -> Self {
        self.gain_db = if self.gain_db.is_finite() {
            self.gain_db.clamp(-60.0, 12.0)
        } else {
            0.0
        };
        self.gate = self.gate.clamped();
        self.compressor = self.compressor.clamped();
        self.eq = self.eq.clamped();
        self
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MasterBusConfig {
    pub id: MixerBusId,
    pub label: String,
    pub is_virtual: bool,
    pub device_id: Option<String>,
    pub device_name: Option<String>,
    pub gain_db: f32,
    pub muted: bool,
    pub mono: bool,
    #[serde(default)]
    pub eq: EqSettings,
}

impl MasterBusConfig {
    pub fn new(id: MixerBusId) -> Self {
        Self {
            id,
            label: id.default_label().to_string(),
            is_virtual: id.is_virtual(),
            device_id: None,
            device_name: None,
            gain_db: 0.0,
            muted: false,
            mono: false,
            eq: EqSettings::default(),
        }
    }

    pub fn normalized(mut self) -> Self {
        self.is_virtual = self.id.is_virtual();
        if self.label.trim().is_empty() {
            self.label = self.id.default_label().to_string();
        }
        self.gain_db = if self.gain_db.is_finite() {
            self.gain_db.clamp(-60.0, 12.0)
        } else {
            0.0
        };
        self.eq = self.eq.clamped();
        self
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MixerConfig {
    pub strips: Vec<StripConfig>,
    pub masters: Vec<MasterBusConfig>,
}

impl Default for MixerConfig {
    fn default() -> Self {
        let mut strips = Vec::with_capacity(MAX_HARDWARE_STRIPS + DEFAULT_APP_STRIPS + 1);
        for i in 1..=MAX_HARDWARE_STRIPS {
            strips.push(StripConfig::new_hardware(i));
        }
        for i in 1..=DEFAULT_APP_STRIPS {
            strips.push(StripConfig::new_app(i));
        }
        strips.push(StripConfig::new_internal());

        let masters = MixerBusId::ALL
            .into_iter()
            .map(MasterBusConfig::new)
            .collect();

        Self { strips, masters }
    }
}

impl MixerConfig {
    /// Ensures required hardware strips (1..3), at least 2 app strips (up to MAX_APP_STRIPS),
    /// the internal Voicepad & DJ strip, and all 5 master buses (A1..B2) exist and are clamped.
    pub fn normalized(self) -> Self {
        let mut hw_map = std::collections::HashMap::new();
        let mut app_strips = Vec::new();
        let mut internal_strip = None;

        for strip in self.strips {
            let s = strip.normalized();
            match s.kind {
                StripKind::Hardware => {
                    hw_map.insert(s.id.clone(), s);
                }
                StripKind::App => {
                    if app_strips.len() < MAX_APP_STRIPS {
                        app_strips.push(s);
                    }
                }
                StripKind::Internal => {
                    internal_strip = Some(s);
                }
            }
        }

        let mut strips = Vec::with_capacity(MAX_HARDWARE_STRIPS + MAX_APP_STRIPS + 1);
        for i in 1..=MAX_HARDWARE_STRIPS {
            let id = format!("hw-{i}");
            let s = hw_map
                .remove(&id)
                .unwrap_or_else(|| StripConfig::new_hardware(i));
            strips.push(s);
        }

        while app_strips.len() < DEFAULT_APP_STRIPS {
            let next_idx = app_strips.len() + 1;
            app_strips.push(StripConfig::new_app(next_idx));
        }
        strips.extend(app_strips);
        strips.push(internal_strip.unwrap_or_else(StripConfig::new_internal));

        let mut master_map = std::collections::HashMap::new();
        for m in self.masters {
            let norm = m.normalized();
            master_map.insert(norm.id, norm);
        }
        let masters = MixerBusId::ALL
            .into_iter()
            .map(|bus_id| {
                master_map
                    .remove(&bus_id)
                    .unwrap_or_else(|| MasterBusConfig::new(bus_id))
            })
            .collect();

        Self { strips, masters }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MixerDeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub is_virtual: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioAppSession {
    pub pid: u32,
    pub process_name: String,
    pub display_name: String,
    pub is_active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VirtualCableStatus {
    pub detected: bool,
    pub detected_devices: Vec<String>,
    pub recommended_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MixerDevicesSnapshot {
    pub capture_devices: Vec<MixerDeviceInfo>,
    pub render_devices: Vec<MixerDeviceInfo>,
    pub virtual_cable: VirtualCableStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelMeterLevel {
    pub id: String,
    pub peak_l: f32,
    pub peak_r: f32,
    pub rms_l: f32,
    pub rms_r: f32,
    pub gate_open: bool,
    pub gain_reduction_db: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MixerMeterFrame {
    pub strips: Vec<ChannelMeterLevel>,
    pub masters: Vec<ChannelMeterLevel>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStripParamsPayload {
    pub id: String,
    pub label: Option<String>,
    pub gain_db: Option<f32>,
    pub muted: Option<bool>,
    pub solo: Option<bool>,
    pub mono: Option<bool>,
    pub gate: Option<NoiseGateSettings>,
    pub compressor: Option<CompressorSettings>,
    pub eq: Option<EqSettings>,
    pub routing: Option<RoutingMatrix>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateMasterParamsPayload {
    pub id: MixerBusId,
    pub gain_db: Option<f32>,
    pub muted: Option<bool>,
    pub mono: Option<bool>,
    pub eq: Option<EqSettings>,
}
