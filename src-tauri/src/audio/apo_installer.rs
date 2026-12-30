use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::audio::apo_bridge::{self, ApoBridgeTelemetry};
use crate::audio::wasapi;
use crate::error::{AppError, AppResult};
use crate::models::{
    ApoConfig, ApoDiagnosticsInfo, ApoEndpointStatus, ApoMicInfo, ApoStatusSnapshot,
};
use crate::storage;

/// Custom COM CLSID matching `src-apo/apo_interfaces.hpp`.
pub const OPENSOUND_APO_CLSID: &str = "{7C4A2E81-5F3B-4D92-A8E1-6B9C3D0F4E2A}";
pub const APO_DIRECT_DEVICE_SENTINEL: &str = "apo-direct";

const FX_PKEY_ASSOCIATION: &str = "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},0";
const FX_PKEY_LFX: &str = "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},1";
const FX_PKEY_SFX: &str = "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},5";
const FX_PKEY_MFX: &str = "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},6";
const FX_PKEY_COMPOSITE_SFX: &str = "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},13";
const FX_PKEY_COMPOSITE_MFX: &str = "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},14";
const FX_PKEY_DISABLE_SYSFX: &str = "{1da5d803-d492-4edd-8c23-e0c0ffee7f0e},5";
const FX_PKEY_PROCESSING_MODE_SFX: &str = "{d3993a3f-99c2-4402-b5ec-a92a0367664b},5";
const FX_PKEY_PROCESSING_MODE_MFX: &str = "{d3993a3f-99c2-4402-b5ec-a92a0367664b},6";

const AUDIO_SIGNALPROCESSINGMODE_DEFAULT: &str = "{C18E2F7E-933D-4965-B7D1-1EEF228D2AF3}";
const AUDIO_SIGNALPROCESSINGMODE_RAW: &str = "{9E90EA20-B493-4FD1-A1A8-7E1361A956CF}";
const AUDIO_SIGNALPROCESSINGMODE_COMMUNICATIONS: &str = "{98951333-B9CD-48B1-A0A3-FF40682D73F7}";
const AUDIO_SIGNALPROCESSINGMODE_SPEECH: &str = "{FC1CFC9B-B9D6-4CFA-B5E0-4BB2166878B2}";
const GUID_NULL_STR: &str = "{00000000-0000-0000-0000-000000000000}";

const REQUIRED_PROCESSING_MODES: [&str; 4] = [
    AUDIO_SIGNALPROCESSINGMODE_DEFAULT,
    AUDIO_SIGNALPROCESSINGMODE_RAW,
    AUDIO_SIGNALPROCESSINGMODE_COMMUNICATIONS,
    AUDIO_SIGNALPROCESSINGMODE_SPEECH,
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegValueBackup {
    pub name: String,
    pub value_type: u32,
    pub data_hex: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApoEndpointBackup {
    pub endpoint_id: String,
    pub endpoint_guid: String,
    pub friendly_name: String,
    pub backed_up_at: u64,
    pub values: Vec<RegValueBackup>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApoBackupFile {
    pub version: u32,
    pub endpoints: HashMap<String, ApoEndpointBackup>,
}

/// Fixed ProgramData install path: `C:\ProgramData\OpenSound\bin\OpenSoundAPO.dll`.
pub fn installed_apo_dll_path() -> PathBuf {
    apo_bridge::program_data_opensound_dir()
        .join("bin")
        .join("OpenSoundAPO.dll")
}

/// Fixed backup path: `C:\ProgramData\OpenSound\apo_backup.json`.
pub fn apo_backup_path() -> PathBuf {
    apo_bridge::program_data_opensound_dir().join("apo_backup.json")
}

/// Fixed debug log path: `C:\ProgramData\OpenSound\apo_debug.log`.
pub fn apo_debug_log_path() -> PathBuf {
    apo_bridge::program_data_opensound_dir().join("apo_debug.log")
}

/// Legacy v0.3.0 backup path in `%APPDATA%\OpenSound\apo_backup.json` (read-only fallback for migration).
fn legacy_appdata_backup_path() -> Option<PathBuf> {
    storage::app_data_dir()
        .ok()
        .map(|d| d.join("apo_backup.json"))
}

pub fn append_debug_log(msg: &str) {
    let path = apo_debug_log_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "[ts={ts}] [OpenSoundInstaller] {msg}");
    }
}

pub fn read_last_debug_log_line() -> Option<String> {
    let path = apo_debug_log_path();
    let raw = fs::read_to_string(path).ok()?;
    raw.lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(ToString::to_string)
}

pub fn load_backup(path: &Path) -> ApoBackupFile {
    if path.exists() {
        if let Some(parsed) = fs::read_to_string(path)
            .ok()
            .and_then(|raw| serde_json::from_str::<ApoBackupFile>(&raw).ok())
        {
            return parsed;
        }
    }
    // Seamless migration if an earlier version wrote apo_backup.json under %APPDATA%\OpenSound
    if let Some(legacy) = legacy_appdata_backup_path() {
        if legacy != path && legacy.exists() {
            if let Some(parsed) = fs::read_to_string(&legacy)
                .ok()
                .and_then(|raw| serde_json::from_str::<ApoBackupFile>(&raw).ok())
            {
                return parsed;
            }
        }
    }
    ApoBackupFile {
        version: 1,
        endpoints: HashMap::new(),
    }
}

pub fn save_backup(path: &Path, backup: &ApoBackupFile) -> AppResult<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| AppError::io("Falha ao criar pasta para apo_backup.json", e))?;
    }
    let json = serde_json::to_string_pretty(backup)
        .map_err(|e| AppError::Config(format!("Falha ao serializar apo_backup.json: {e}")))?;
    fs::write(path, json.as_bytes())
        .map_err(|e| AppError::io("Falha ao gravar apo_backup.json", e))
}

/// Inspects PE header of a DLL on disk (architecture + Authenticode security directory presence).
pub fn inspect_dll_pe_status(path: &Path) -> String {
    let Ok(bytes) = fs::read(path) else {
        return "DLL não instalada".to_string();
    };
    if bytes.len() < 0x40 || &bytes[0..2] != b"MZ" {
        return "Binário inválido (cabeçalho MZ ausente)".to_string();
    }
    let pe_off = u32::from_le_bytes([bytes[0x3C], bytes[0x3D], bytes[0x3E], bytes[0x3F]]) as usize;
    if pe_off + 24 > bytes.len() || &bytes[pe_off..pe_off + 4] != b"PE\0\0" {
        return "Binário inválido (cabeçalho PE ausente)".to_string();
    }
    let machine = u16::from_le_bytes([bytes[pe_off + 4], bytes[pe_off + 5]]);
    let arch = match machine {
        0x8664 => "x64 Estático",
        0x014C => "x86 (Incompatível com audiodg 64-bit!)",
        0xAA64 => "ARM64",
        _ => "Arquitetura desconhecida",
    };

    // Check Optional Header DataDirectory[4] (IMAGE_DIRECTORY_ENTRY_SECURITY) for Authenticode cert
    let opt_off = pe_off + 24;
    let signed = if opt_off + 2 <= bytes.len() {
        let magic = u16::from_le_bytes([bytes[opt_off], bytes[opt_off + 1]]);
        // PE32+ (0x20B): DataDirectory starts at opt_off + 112; entry #4 is + 32 -> opt_off + 144
        if magic == 0x20B && opt_off + 152 <= bytes.len() {
            let cert_rva = u32::from_le_bytes([
                bytes[opt_off + 144],
                bytes[opt_off + 145],
                bytes[opt_off + 146],
                bytes[opt_off + 147],
            ]);
            let cert_size = u32::from_le_bytes([
                bytes[opt_off + 148],
                bytes[opt_off + 149],
                bytes[opt_off + 150],
                bytes[opt_off + 151],
            ]);
            cert_rva > 0 && cert_size > 0
        } else {
            false
        }
    } else {
        false
    };

    let sig_label = if signed {
        "Assinado"
    } else {
        "Sem assinatura (User-Mode)"
    };
    format!("{arch} · {sig_label}")
}

/// Extracts `{GUID}` from a Windows MMDevice Endpoint ID such as
/// `{0.0.1.00000000}.{xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx}`.
pub fn extract_endpoint_guid(endpoint_id: &str) -> Option<String> {
    let trimmed = endpoint_id.trim();
    if let Some(dot_idx) = trimmed.rfind("}.{") {
        let guid = &trimmed[dot_idx + 2..];
        if guid.starts_with('{') && guid.ends_with('}') && guid.len() >= 38 {
            return Some(guid.to_string());
        }
    }
    if trimmed.starts_with('{') && trimmed.ends_with('}') && trimmed.len() == 38 {
        return Some(trimmed.to_string());
    }
    None
}

/// Resolves the bundled `OpenSoundAPO.dll` path (installed resources, executable dir, or dev tree).
pub fn resolve_bundled_apo_dll() -> AppResult<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("resources").join("OpenSoundAPO.dll"));
            candidates.push(dir.join("OpenSoundAPO.dll"));
            // Dev mode: target/debug/opensound.exe -> ../../resources/OpenSoundAPO.dll
            if let Some(target_dir) = dir.parent().and_then(Path::parent) {
                candidates.push(target_dir.join("resources").join("OpenSoundAPO.dll"));
            }
        }
    }
    candidates.push(PathBuf::from("src-tauri").join("resources").join("OpenSoundAPO.dll"));
    candidates.push(PathBuf::from("resources").join("OpenSoundAPO.dll"));

    for path in candidates {
        if path.is_file() {
            return Ok(path);
        }
    }

    Err(AppError::NotFound(
        "Arquivo OpenSoundAPO.dll não encontrado na instalação do OpenSound.".to_string(),
    ))
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02X}");
    }
    out
}

fn hex_decode(hex: &str) -> Vec<u8> {
    let bytes = hex.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let mut i = 0;
    while i + 1 < bytes.len() {
        if let Ok(chunk) = std::str::from_utf8(&bytes[i..i + 2]) {
            if let Ok(val) = u8::from_str_radix(chunk, 16) {
                out.push(val);
            }
        }
        i += 2;
    }
    out
}

#[cfg(target_os = "windows")]
mod win_apo {
    use super::*;

    use std::ptr;
    use std::thread;
    use std::time::Duration;

    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::{
        CloseHandle, LocalFree, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS, HANDLE,
        HLOCAL, LUID, WAIT_OBJECT_0,
    };
    use windows::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SetNamedSecurityInfoW,
        SDDL_REVISION_1, SE_FILE_OBJECT, SE_REGISTRY_KEY,
    };
    use windows::Win32::Security::{
        AdjustTokenPrivileges, AllocateAndInitializeSid, FreeSid, GetSecurityDescriptorDacl,
        LookupPrivilegeValueW, ACL, DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION,
        PSECURITY_DESCRIPTOR, PSID, SECURITY_NT_AUTHORITY, SE_PRIVILEGE_ENABLED,
        SID_IDENTIFIER_AUTHORITY, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
    };
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegEnumValueW,
        RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE, REG_DWORD,
        REG_MULTI_SZ, REG_OPTION_NON_VOLATILE, REG_SZ, REG_VALUE_TYPE,
    };
    use windows::Win32::System::Services::{
        CloseServiceHandle, ControlService, OpenSCManagerW, OpenServiceW, QueryServiceStatus,
        StartServiceW, SC_MANAGER_CONNECT, SERVICE_CONTROL_STOP, SERVICE_QUERY_STATUS,
        SERVICE_RUNNING, SERVICE_START, SERVICE_STATUS, SERVICE_STOP, SERVICE_STOPPED,
    };
    use windows::Win32::System::Threading::{
        GetCurrentProcess, GetExitCodeProcess, OpenProcessToken, WaitForSingleObject,
    };
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};

    /// SDDL granting Full to SYSTEM & Admins, Read+Execute to LOCAL SERVICE, Users, and ALL APPLICATION PACKAGES (S-1-15-2-1).
    const SDDL_DIR_RX: &str =
        "D:(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FRFX;;;LS)(A;OICI;FRFX;;;BU)(A;OICI;FRFX;;;S-1-15-2-1)";
    const SDDL_FILE_RX: &str =
        "D:(A;;FA;;;SY)(A;;FA;;;BA)(A;;FRFX;;;LS)(A;;FRFX;;;BU)(A;;FRFX;;;S-1-15-2-1)";
    /// SDDL granting Full to SYSTEM & Admins, Modify (Read+Write = 0x001301BF) to LOCAL SERVICE, Users, and ALL APPLICATION PACKAGES.
    const SDDL_FILE_RW_ALL: &str =
        "D:(A;;FA;;;SY)(A;;FA;;;BA)(A;;0x001301BF;;;LS)(A;;0x001301BF;;;BU)(A;;0x001301BF;;;S-1-15-2-1)";
    const SDDL_REG_FX: &str =
        "D:(A;CI;KA;;;SY)(A;CI;KA;;;BA)(A;CI;KR;;;LS)(A;CI;KR;;;BU)(A;CI;KR;;;S-1-15-2-1)";

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn decode_utf16_bytes(bytes: &[u8]) -> String {
        let mut units = Vec::with_capacity(bytes.len() / 2);
        let mut i = 0;
        while i + 1 < bytes.len() {
            units.push(u16::from_le_bytes([bytes[i], bytes[i + 1]]));
            i += 2;
        }
        while units.last() == Some(&0) {
            units.pop();
        }
        String::from_utf16_lossy(&units)
    }

    fn decode_multi_sz_bytes(bytes: &[u8]) -> Vec<String> {
        let mut units = Vec::with_capacity(bytes.len() / 2);
        let mut i = 0;
        while i + 1 < bytes.len() {
            units.push(u16::from_le_bytes([bytes[i], bytes[i + 1]]));
            i += 2;
        }
        let mut list = Vec::new();
        for slice in units.split(|&u| u == 0) {
            if !slice.is_empty() {
                list.push(String::from_utf16_lossy(slice));
            }
        }
        list
    }

    fn encode_multi_sz(items: &[String]) -> Vec<u8> {
        let mut units: Vec<u16> = Vec::new();
        for s in items {
            units.extend(s.encode_utf16());
            units.push(0);
        }
        units.push(0);
        let mut bytes = Vec::with_capacity(units.len() * 2);
        for u in units {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        bytes
    }

    fn encode_sz(s: &str) -> Vec<u8> {
        let mut bytes = Vec::with_capacity((s.len() + 1) * 2);
        for u in s.encode_utf16().chain(std::iter::once(0)) {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        bytes
    }

    fn fx_properties_subkey(guid: &str) -> String {
        format!(
            "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\MMDevices\\Audio\\Capture\\{guid}\\FxProperties"
        )
    }

    /// Reads all FxProperties values for a capture endpoint (works non-elevated with KEY_READ).
    pub fn read_fx_properties(guid: &str) -> Option<Vec<RegValueBackup>> {
        let subkey = to_wide(&fx_properties_subkey(guid));
        let mut hkey = HKEY::default();
        let rc = unsafe {
            RegOpenKeyExW(
                HKEY_LOCAL_MACHINE,
                PCWSTR(subkey.as_ptr()),
                0,
                KEY_READ,
                &mut hkey,
            )
        };
        if rc != ERROR_SUCCESS {
            return None;
        }

        let mut values = Vec::new();
        let mut index = 0u32;
        loop {
            let mut name_buf = [0u16; 256];
            let mut name_len = name_buf.len() as u32;
            let mut val_type = 0u32;
            let mut data_len = 0u32;

            let probe = unsafe {
                RegEnumValueW(
                    hkey,
                    index,
                    PWSTR(name_buf.as_mut_ptr()),
                    &mut name_len,
                    None,
                    Some(&mut val_type),
                    None,
                    Some(&mut data_len),
                )
            };
            if probe == ERROR_NO_MORE_ITEMS {
                break;
            }
            if probe != ERROR_SUCCESS && probe != ERROR_MORE_DATA {
                index += 1;
                continue;
            }

            let mut data = vec![0u8; data_len as usize];
            let mut name_len2 = name_buf.len() as u32;
            let mut data_len2 = data_len;
            let rc2 = unsafe {
                RegEnumValueW(
                    hkey,
                    index,
                    PWSTR(name_buf.as_mut_ptr()),
                    &mut name_len2,
                    None,
                    Some(&mut val_type),
                    Some(data.as_mut_ptr()),
                    Some(&mut data_len2),
                )
            };
            if rc2 == ERROR_SUCCESS {
                data.truncate(data_len2 as usize);
                let name = String::from_utf16_lossy(&name_buf[..name_len2 as usize]);
                values.push(RegValueBackup {
                    name,
                    value_type: val_type,
                    data_hex: hex_encode(&data),
                });
            }
            index += 1;
        }

        unsafe {
            let _ = RegCloseKey(hkey);
        }
        Some(values)
    }

    /// Inspects registry status for a single physical capture microphone (non-elevated).
    pub fn inspect_endpoint_status(
        endpoint_id: &str,
        backup: &ApoBackupFile,
        apo_cfg: &ApoConfig,
        telemetry: &ApoBridgeTelemetry,
    ) -> ApoEndpointStatus {
        let Some(guid) = extract_endpoint_guid(endpoint_id) else {
            return ApoEndpointStatus::NotInstalled;
        };
        let has_backup = backup.endpoints.contains_key(&guid);

        let Some(values) = read_fx_properties(&guid) else {
            return if has_backup {
                ApoEndpointStatus::NeedsReapply
            } else {
                ApoEndpointStatus::NotInstalled
            };
        };

        let mut disable_sysfx = false;
        let mut has_opensound_clsid = false;
        let target_upper = OPENSOUND_APO_CLSID.to_ascii_uppercase();

        for val in &values {
            let name_lower = val.name.to_ascii_lowercase();
            let raw = hex_decode(&val.data_hex);
            if name_lower == FX_PKEY_DISABLE_SYSFX && raw.len() >= 4 {
                let d = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
                if d != 0 {
                    disable_sysfx = true;
                }
            }
            if matches!(
                name_lower.as_str(),
                FX_PKEY_COMPOSITE_SFX
                    | FX_PKEY_COMPOSITE_MFX
                    | FX_PKEY_SFX
                    | FX_PKEY_MFX
                    | FX_PKEY_LFX
            ) {
                if val.value_type == REG_MULTI_SZ.0 {
                    if decode_multi_sz_bytes(&raw)
                        .iter()
                        .any(|s| s.to_ascii_uppercase() == target_upper)
                    {
                        has_opensound_clsid = true;
                    }
                } else if val.value_type == REG_SZ.0
                    && decode_utf16_bytes(&raw).to_ascii_uppercase() == target_upper
                {
                    has_opensound_clsid = true;
                }
            }
        }

        if has_opensound_clsid {
            if disable_sysfx {
                return ApoEndpointStatus::EnhancementsDisabled;
            }
            let is_selected = apo_cfg.enabled
                && apo_cfg
                    .target_endpoint_id
                    .as_deref()
                    .is_some_and(|id| id.eq_ignore_ascii_case(endpoint_id));
            if is_selected && telemetry.apo_flowing {
                ApoEndpointStatus::Active
            } else {
                ApoEndpointStatus::WaitingAudio
            }
        } else if has_backup {
            ApoEndpointStatus::NeedsReapply
        } else {
            ApoEndpointStatus::NotInstalled
        }
    }

    /// Launches the current OpenSound binary elevated via UAC (`ShellExecuteExW` + `"runas"`)
    /// and waits for the elevated helper to finish.
    pub fn run_elevated_action(args: &[String]) -> AppResult<()> {
        let exe = std::env::current_exe().map_err(|e| {
            AppError::io("Falha ao localizar executável do OpenSound para elevação UAC", e)
        })?;
        let status_file = std::env::temp_dir().join(format!(
            "opensound_apo_status_{}.txt",
            std::process::id()
        ));
        let _ = fs::remove_file(&status_file);

        let mut all_args = Vec::with_capacity(args.len() + 2);
        all_args.extend(args.iter().cloned());
        all_args.push("--apo-status-file".to_string());
        all_args.push(status_file.to_string_lossy().to_string());

        let param_str = all_args
            .iter()
            .map(|a| format!("\"{}\"", a.replace('"', "\\\"")))
            .collect::<Vec<_>>()
            .join(" ");

        let verb_w = to_wide("runas");
        let exe_w = to_wide(&exe.to_string_lossy());
        let params_w = to_wide(&param_str);

        let mut sei = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS,
            lpVerb: PCWSTR(verb_w.as_ptr()),
            lpFile: PCWSTR(exe_w.as_ptr()),
            lpParameters: PCWSTR(params_w.as_ptr()),
            nShow: 0, // SW_HIDE
            ..Default::default()
        };

        unsafe {
            ShellExecuteExW(&mut sei).map_err(|_| {
                AppError::Audio(
                    "Permissão de Administrador (UAC) cancelada pelo usuário.".to_string(),
                )
            })?;
        }

        if sei.hProcess.is_invalid() {
            return Err(AppError::Audio(
                "Não foi possível aguardar o processo elevado do instalador APO.".to_string(),
            ));
        }

        let wait_rc = unsafe { WaitForSingleObject(sei.hProcess, 60_000) };
        let mut exit_code = 1u32;
        unsafe {
            let _ = GetExitCodeProcess(sei.hProcess, &mut exit_code);
            let _ = CloseHandle(sei.hProcess);
        }

        let status_msg = fs::read_to_string(&status_file).ok();
        let _ = fs::remove_file(&status_file);

        if wait_rc != WAIT_OBJECT_0 {
            return Err(AppError::Audio(
                "Tempo esgotado aguardando a configuração do driver APO do Windows.".to_string(),
            ));
        }

        if exit_code == 0 {
            Ok(())
        } else {
            let detail = status_msg
                .filter(|s| !s.trim().is_empty())
                .map(|s| {
                    s.trim()
                        .strip_prefix("Erro no motor de áudio: ")
                        .unwrap_or(s.trim())
                        .to_string()
                })
                .unwrap_or_else(|| format!("Código de erro do instalador APO: {exit_code}"));
            Err(AppError::Audio(detail))
        }
    }

    fn enable_privilege(name: &str) {
        let mut token = HANDLE::default();
        if unsafe {
            OpenProcessToken(
                GetCurrentProcess(),
                TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
                &mut token,
            )
        }
        .is_err()
        {
            return;
        }
        let name_w = to_wide(name);
        let mut luid = LUID::default();
        if unsafe { LookupPrivilegeValueW(None, PCWSTR(name_w.as_ptr()), &mut luid) }.is_ok() {
            let mut tp = TOKEN_PRIVILEGES {
                PrivilegeCount: 1,
                ..Default::default()
            };
            tp.Privileges[0].Luid = luid;
            tp.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
            unsafe {
                let _ = AdjustTokenPrivileges(token, false, Some(&tp), 0, None, None);
            }
        }
        unsafe {
            let _ = CloseHandle(token);
        }
    }

    fn apply_file_sddl(path: &Path, sddl: &str) {
        let mut path_w = to_wide(&path.to_string_lossy());
        let sddl_w = to_wide(sddl);
        let mut sd = PSECURITY_DESCRIPTOR::default();
        if unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR(sddl_w.as_ptr()),
                SDDL_REVISION_1,
                &mut sd,
                None,
            )
        }
        .is_ok()
        {
            let mut dacl_present = windows::Win32::Foundation::BOOL(0);
            let mut dacl_defaulted = windows::Win32::Foundation::BOOL(0);
            let mut dacl: *mut ACL = ptr::null_mut();
            if unsafe {
                GetSecurityDescriptorDacl(sd, &mut dacl_present, &mut dacl, &mut dacl_defaulted)
            }
            .is_ok()
                && dacl_present.as_bool()
            {
                unsafe {
                    let _ = SetNamedSecurityInfoW(
                        PCWSTR(path_w.as_ptr()),
                        SE_FILE_OBJECT,
                        DACL_SECURITY_INFORMATION,
                        PSID::default(),
                        PSID::default(),
                        Some(dacl),
                        None,
                    );
                }
            }
            if !sd.0.is_null() {
                unsafe {
                    let _ = LocalFree(HLOCAL(sd.0));
                }
            }
        }
        let _ = &mut path_w;
    }

    /// Takes ownership & grants Administrators + SYSTEM full control and LOCAL SERVICE / Users /
    /// ALL APPLICATION PACKAGES (S-1-15-2-1) read permission on `FxProperties`.
    fn take_registry_key_ownership(machine_subkey: &str) {
        enable_privilege("SeTakeOwnershipPrivilege");
        enable_privilege("SeRestorePrivilege");
        enable_privilege("SeSecurityPrivilege");

        let obj_name = format!("MACHINE\\{machine_subkey}");
        let mut obj_w = to_wide(&obj_name);

        let mut admin_sid = PSID::default();
        let nt_auth = SECURITY_NT_AUTHORITY;
        if unsafe {
            AllocateAndInitializeSid(
                &nt_auth as *const SID_IDENTIFIER_AUTHORITY,
                2,
                32,  // SECURITY_BUILTIN_DOMAIN_RID
                544, // DOMAIN_ALIAS_RID_ADMINS
                0,
                0,
                0,
                0,
                0,
                0,
                &mut admin_sid,
            )
        }
        .is_ok()
        {
            unsafe {
                let _ = SetNamedSecurityInfoW(
                    PCWSTR(obj_w.as_ptr()),
                    SE_REGISTRY_KEY,
                    OWNER_SECURITY_INFORMATION,
                    admin_sid,
                    PSID::default(),
                    None,
                    None,
                );
                FreeSid(admin_sid);
            }
        }

        let sddl_w = to_wide(SDDL_REG_FX);
        let mut sd = PSECURITY_DESCRIPTOR::default();
        if unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR(sddl_w.as_ptr()),
                SDDL_REVISION_1,
                &mut sd,
                None,
            )
        }
        .is_ok()
        {
            let mut dacl_present = windows::Win32::Foundation::BOOL(0);
            let mut dacl_defaulted = windows::Win32::Foundation::BOOL(0);
            let mut dacl: *mut ACL = ptr::null_mut();
            if unsafe {
                GetSecurityDescriptorDacl(sd, &mut dacl_present, &mut dacl, &mut dacl_defaulted)
            }
            .is_ok()
                && dacl_present.as_bool()
            {
                unsafe {
                    let _ = SetNamedSecurityInfoW(
                        PCWSTR(obj_w.as_ptr()),
                        SE_REGISTRY_KEY,
                        DACL_SECURITY_INFORMATION,
                        PSID::default(),
                        PSID::default(),
                        Some(dacl),
                        None,
                    );
                }
            }
            if !sd.0.is_null() {
                unsafe {
                    let _ = LocalFree(HLOCAL(sd.0));
                }
            }
        }
        let _ = &mut obj_w;
    }

    fn write_hklm_value(
        subkey: &str,
        value_name: Option<&str>,
        val_type: REG_VALUE_TYPE,
        data: &[u8],
    ) -> AppResult<()> {
        let subkey_w = to_wide(subkey);
        let mut hkey = HKEY::default();
        let rc = unsafe {
            RegCreateKeyExW(
                HKEY_LOCAL_MACHINE,
                PCWSTR(subkey_w.as_ptr()),
                0,
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                None,
                &mut hkey,
                None,
            )
        };
        if rc != ERROR_SUCCESS {
            return Err(AppError::Audio(format!(
                "Falha ao abrir chave de registro '{subkey}' (Win32 {}).",
                rc.0
            )));
        }
        let name_w = value_name.map(to_wide);
        let name_ptr = match &name_w {
            Some(w) => PCWSTR(w.as_ptr()),
            None => PCWSTR::null(),
        };
        let rc2 = unsafe { RegSetValueExW(hkey, name_ptr, 0, val_type, Some(data)) };
        unsafe {
            let _ = RegCloseKey(hkey);
        }
        if rc2 != ERROR_SUCCESS {
            return Err(AppError::Audio(format!(
                "Falha ao gravar valor no registro '{subkey}' (Win32 {}).",
                rc2.0
            )));
        }
        Ok(())
    }

    fn delete_hklm_value(subkey: &str, value_name: &str) {
        let subkey_w = to_wide(subkey);
        let mut hkey = HKEY::default();
        if unsafe {
            RegOpenKeyExW(
                HKEY_LOCAL_MACHINE,
                PCWSTR(subkey_w.as_ptr()),
                0,
                KEY_WRITE,
                &mut hkey,
            )
        } == ERROR_SUCCESS
        {
            let name_w = to_wide(value_name);
            unsafe {
                let _ = RegDeleteValueW(hkey, PCWSTR(name_w.as_ptr()));
                let _ = RegCloseKey(hkey);
            }
        }
    }

    fn register_apo_com_clsid(installed_dll: &Path) -> AppResult<()> {
        let dll_str = installed_dll.to_string_lossy().to_string();
        let clsid_key = format!("SOFTWARE\\Classes\\CLSID\\{OPENSOUND_APO_CLSID}");
        let inproc_key = format!("{clsid_key}\\InprocServer32");
        let apo_key = format!(
            "SOFTWARE\\Classes\\AudioEngine\\AudioProcessingObjects\\{OPENSOUND_APO_CLSID}"
        );

        write_hklm_value(
            &clsid_key,
            None,
            REG_SZ,
            &encode_sz("OpenSound Direct Mic Injection APO"),
        )?;
        write_hklm_value(&inproc_key, None, REG_SZ, &encode_sz(&dll_str))?;
        write_hklm_value(&inproc_key, Some("ThreadingModel"), REG_SZ, &encode_sz("Both"))?;

        write_hklm_value(
            &apo_key,
            Some("FriendlyName"),
            REG_SZ,
            &encode_sz("OpenSound Direct Mic Injection APO"),
        )?;
        write_hklm_value(
            &apo_key,
            Some("Copyright"),
            REG_SZ,
            &encode_sz("OpenSound Contributors (MIT License)"),
        )?;
        write_hklm_value(&apo_key, Some("MajorVersion"), REG_DWORD, &1u32.to_le_bytes())?;
        write_hklm_value(&apo_key, Some("MinorVersion"), REG_DWORD, &0u32.to_le_bytes())?;
        // APO_FLAG_DEFAULT (0xE) | APO_FLAG_INPLACE (0x1) = 0xF
        write_hklm_value(&apo_key, Some("Flags"), REG_DWORD, &0x0Fu32.to_le_bytes())?;
        write_hklm_value(&apo_key, Some("MinInputConnections"), REG_DWORD, &1u32.to_le_bytes())?;
        write_hklm_value(&apo_key, Some("MaxInputConnections"), REG_DWORD, &1u32.to_le_bytes())?;
        write_hklm_value(&apo_key, Some("MinOutputConnections"), REG_DWORD, &1u32.to_le_bytes())?;
        write_hklm_value(&apo_key, Some("MaxOutputConnections"), REG_DWORD, &1u32.to_le_bytes())?;
        write_hklm_value(&apo_key, Some("MaxInstances"), REG_DWORD, &u32::MAX.to_le_bytes())?;
        write_hklm_value(&apo_key, Some("NumAPOInterfaces"), REG_DWORD, &5u32.to_le_bytes())?;
        write_hklm_value(
            &apo_key,
            Some("APOInterface0"),
            REG_SZ,
            &encode_sz("{FD7F2B29-24D0-4B5C-B177-592C39F9CA10}"),
        )?;
        write_hklm_value(
            &apo_key,
            Some("APOInterface1"),
            REG_SZ,
            &encode_sz("{9E1D6A6D-DDBC-4E95-A4C7-AD64BA37846C}"),
        )?;
        write_hklm_value(
            &apo_key,
            Some("APOInterface2"),
            REG_SZ,
            &encode_sz("{0E5ED805-ABA6-49C3-8F9A-2B8C889C4FA8}"),
        )?;
        write_hklm_value(
            &apo_key,
            Some("APOInterface3"),
            REG_SZ,
            &encode_sz("{5FA00F27-ADD6-499A-8A9D-6B98521FA75B}"),
        )?;
        write_hklm_value(
            &apo_key,
            Some("APOInterface4"),
            REG_SZ,
            &encode_sz("{BAFE99D2-7436-44CE-9E0E-4D89AFBFFF56}"),
        )?;

        Ok(())
    }

    fn unregister_apo_com_clsid() {
        let clsid_key = to_wide(&format!("SOFTWARE\\Classes\\CLSID\\{OPENSOUND_APO_CLSID}"));
        let apo_key = to_wide(&format!(
            "SOFTWARE\\Classes\\AudioEngine\\AudioProcessingObjects\\{OPENSOUND_APO_CLSID}"
        ));
        unsafe {
            let _ = RegDeleteTreeW(HKEY_LOCAL_MACHINE, PCWSTR(clsid_key.as_ptr()));
            let _ = RegDeleteTreeW(HKEY_LOCAL_MACHINE, PCWSTR(apo_key.as_ptr()));
        }
    }

    fn restart_windows_audio_service() -> AppResult<()> {
        let scm = unsafe { OpenSCManagerW(None, None, SC_MANAGER_CONNECT) }.map_err(|e| {
            AppError::Audio(format!(
                "Falha ao abrir Gerenciador de Serviços do Windows: {e}"
            ))
        })?;

        let svc_w = to_wide("Audiosrv");
        let svc = unsafe {
            OpenServiceW(
                scm,
                PCWSTR(svc_w.as_ptr()),
                SERVICE_STOP | SERVICE_START | SERVICE_QUERY_STATUS,
            )
        }
        .map_err(|e| {
            unsafe {
                let _ = CloseServiceHandle(scm);
            }
            AppError::Audio(format!("Falha ao abrir serviço 'Audiosrv': {e}"))
        })?;

        let mut status = SERVICE_STATUS::default();
        let _ = unsafe { ControlService(svc, SERVICE_CONTROL_STOP, &mut status) };

        for _ in 0..50 {
            if unsafe { QueryServiceStatus(svc, &mut status) }.is_ok()
                && status.dwCurrentState == SERVICE_STOPPED
            {
                break;
            }
            thread::sleep(Duration::from_millis(120));
        }

        // Brief settle so old audiodg.exe releases OpenSoundAPO.dll cleanly
        thread::sleep(Duration::from_millis(250));

        let _ = unsafe { StartServiceW(svc, None) };
        let mut started = false;
        for _ in 0..50 {
            if unsafe { QueryServiceStatus(svc, &mut status) }.is_ok()
                && status.dwCurrentState == SERVICE_RUNNING
            {
                started = true;
                break;
            }
            thread::sleep(Duration::from_millis(120));
        }

        unsafe {
            let _ = CloseServiceHandle(svc);
            let _ = CloseServiceHandle(scm);
        }

        if !started {
            return Err(AppError::Audio(
                "O serviço Audiosrv do Windows não voltou ao estado RUNNING após o reinício."
                    .to_string(),
            ));
        }

        // Allow AudioEndpointBuilder / WASAPI endpoints to finish re-enumerating
        thread::sleep(Duration::from_millis(600));
        Ok(())
    }

    fn merge_processing_modes(existing: &[RegValueBackup], pkey: &str) -> Vec<String> {
        let mut modes: Vec<String> = Vec::new();
        for val in existing {
            if val.name.eq_ignore_ascii_case(pkey) && val.value_type == REG_MULTI_SZ.0 {
                modes = decode_multi_sz_bytes(&hex_decode(&val.data_hex));
            }
        }
        for req in REQUIRED_PROCESSING_MODES {
            if !modes.iter().any(|m| m.eq_ignore_ascii_case(req)) {
                modes.push(req.to_string());
            }
        }
        modes
    }

    fn restore_fx_values_from_snapshot(guid: &str, saved_values: &[RegValueBackup]) -> AppResult<()> {
        let fx_subkey = fx_properties_subkey(guid);
        take_registry_key_ownership(&fx_subkey);
        let current_values = read_fx_properties(guid).unwrap_or_default();

        let subkey_w = to_wide(&fx_subkey);
        let mut hkey = HKEY::default();
        let rc = unsafe {
            RegOpenKeyExW(
                HKEY_LOCAL_MACHINE,
                PCWSTR(subkey_w.as_ptr()),
                0,
                KEY_WRITE,
                &mut hkey,
            )
        };
        if rc != ERROR_SUCCESS {
            return Err(AppError::Audio(format!(
                "Falha ao abrir FxProperties para restauração (Win32 {}).",
                rc.0
            )));
        }

        for cur in &current_values {
            let name_w = to_wide(&cur.name);
            unsafe {
                let _ = RegDeleteValueW(hkey, PCWSTR(name_w.as_ptr()));
            }
        }
        for orig in saved_values {
            let name_w = to_wide(&orig.name);
            let data = hex_decode(&orig.data_hex);
            unsafe {
                let _ = RegSetValueExW(
                    hkey,
                    PCWSTR(name_w.as_ptr()),
                    0,
                    REG_VALUE_TYPE(orig.value_type),
                    Some(&data),
                );
            }
        }

        unsafe {
            let _ = RegCloseKey(hkey);
        }
        Ok(())
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum FxAttachMode {
        CompositeSfx,
        CompositeMfx,
    }

    fn apply_fx_registration(
        fx_subkey: &str,
        base_values: &[RegValueBackup],
        attach_mode: FxAttachMode,
    ) -> AppResult<()> {
        // Ensure PKEY_FX_Association (,0) exists
        let has_assoc = base_values
            .iter()
            .any(|v| v.name.eq_ignore_ascii_case(FX_PKEY_ASSOCIATION));
        if !has_assoc {
            write_hklm_value(
                fx_subkey,
                Some(FX_PKEY_ASSOCIATION),
                REG_SZ,
                &encode_sz(GUID_NULL_STR),
            )?;
        }

        match attach_mode {
            FxAttachMode::CompositeSfx => {
                let mut list: Vec<String> = Vec::new();
                for val in base_values {
                    if val.name.eq_ignore_ascii_case(FX_PKEY_COMPOSITE_SFX)
                        && val.value_type == REG_MULTI_SZ.0
                    {
                        list = decode_multi_sz_bytes(&hex_decode(&val.data_hex));
                    }
                }
                if list.is_empty() {
                    for val in base_values {
                        if val.name.eq_ignore_ascii_case(FX_PKEY_SFX) && val.value_type == REG_SZ.0
                        {
                            let sfx = decode_utf16_bytes(&hex_decode(&val.data_hex));
                            if !sfx.trim().is_empty() {
                                list.push(sfx);
                            }
                        }
                    }
                }
                if !list
                    .iter()
                    .any(|s| s.eq_ignore_ascii_case(OPENSOUND_APO_CLSID))
                {
                    list.push(OPENSOUND_APO_CLSID.to_string());
                }
                // Remove conflicting single-string PKEY_FX_StreamEffectClsid (,5) when using CompositeFX (,13)
                delete_hklm_value(fx_subkey, FX_PKEY_SFX);
                write_hklm_value(
                    fx_subkey,
                    Some(FX_PKEY_COMPOSITE_SFX),
                    REG_MULTI_SZ,
                    &encode_multi_sz(&list),
                )?;

                let modes = merge_processing_modes(base_values, FX_PKEY_PROCESSING_MODE_SFX);
                write_hklm_value(
                    fx_subkey,
                    Some(FX_PKEY_PROCESSING_MODE_SFX),
                    REG_MULTI_SZ,
                    &encode_multi_sz(&modes),
                )?;
            }
            FxAttachMode::CompositeMfx => {
                let mut list: Vec<String> = Vec::new();
                for val in base_values {
                    if val.name.eq_ignore_ascii_case(FX_PKEY_COMPOSITE_MFX)
                        && val.value_type == REG_MULTI_SZ.0
                    {
                        list = decode_multi_sz_bytes(&hex_decode(&val.data_hex));
                    }
                }
                if list.is_empty() {
                    for val in base_values {
                        if val.name.eq_ignore_ascii_case(FX_PKEY_MFX) && val.value_type == REG_SZ.0
                        {
                            let mfx = decode_utf16_bytes(&hex_decode(&val.data_hex));
                            if !mfx.trim().is_empty() {
                                list.push(mfx);
                            }
                        }
                    }
                }
                if !list
                    .iter()
                    .any(|s| s.eq_ignore_ascii_case(OPENSOUND_APO_CLSID))
                {
                    list.push(OPENSOUND_APO_CLSID.to_string());
                }
                // Remove conflicting single-string PKEY_FX_ModeEffectClsid (,6) when using CompositeFX (,14)
                delete_hklm_value(fx_subkey, FX_PKEY_MFX);
                write_hklm_value(
                    fx_subkey,
                    Some(FX_PKEY_COMPOSITE_MFX),
                    REG_MULTI_SZ,
                    &encode_multi_sz(&list),
                )?;

                let modes = merge_processing_modes(base_values, FX_PKEY_PROCESSING_MODE_MFX);
                write_hklm_value(
                    fx_subkey,
                    Some(FX_PKEY_PROCESSING_MODE_MFX),
                    REG_MULTI_SZ,
                    &encode_multi_sz(&modes),
                )?;
            }
        }

        // Ensure Audio Enhancements are enabled (Disable_SysFx = 0)
        write_hklm_value(
            fx_subkey,
            Some(FX_PKEY_DISABLE_SYSFX),
            REG_DWORD,
            &0u32.to_le_bytes(),
        )?;

        Ok(())
    }

    /// Runs a 2-second WASAPI capture self-test against `endpoint_id` to prove that:
    /// (a) the microphone opens and captures frames normally (never left muted), and
    /// (b) `audiodg.exe` loaded `OpenSoundAPO.dll` and incremented `apo_heartbeat_ms` and
    /// `apo_frames_processed` in `C:\ProgramData\OpenSound\apo_bridge.shm`.
    fn verify_apo_live_capture(endpoint_id: &str, mode_label: &str) -> AppResult<(u64, u32, u32)> {
        let (hb_before, frames_before, _, _) =
            apo_bridge::read_shm_live_counters().unwrap_or((0, 0, 0, 0));

        let captured_frames =
            wasapi::probe_microphone_capture(endpoint_id, Duration::from_secs(2), || {
                apo_bridge::read_shm_live_counters().is_ok_and(|(hb, frames, _, _)| {
                    hb > hb_before && frames > frames_before
                })
            })?;

        let (hb_after, frames_after, rate, ch) =
            apo_bridge::read_shm_live_counters().unwrap_or((0, 0, 0, 0));

        let delta_frames = frames_after.saturating_sub(frames_before);
        append_debug_log(&format!(
            "Self-test ({mode_label}): captured={captured_frames} frames, apo_delta_frames={delta_frames}, hb_before={hb_before}, hb_after={hb_after}, format={rate}Hz/{ch}ch"
        ));

        if hb_after > hb_before && delta_frames > 0 {
            Ok((delta_frames, rate, ch))
        } else {
            Err(AppError::Audio(format!(
                "O Windows Audio Engine (audiodg.exe) abriu o microfone ({captured_frames} frames capturados), mas não carregou OpenSoundAPO.dll no modo {mode_label} (frames APO: {delta_frames})."
            )))
        }
    }

    pub fn elevated_install(
        endpoint_id: &str,
        friendly_name: &str,
        source_dll: &Path,
        backup_path: &Path,
    ) -> AppResult<()> {
        let guid = extract_endpoint_guid(endpoint_id).ok_or_else(|| {
            AppError::Validation("ID de endpoint de microfone inválido.".to_string())
        })?;

        append_debug_log(&format!(
            "=== Iniciando instalação APO em '{friendly_name}' ({guid}) ==="
        ));

        // 1. Prepare C:\ProgramData\OpenSound\bin\OpenSoundAPO.dll + apo_bridge.shm + explicit ACLs
        let root_dir = apo_bridge::program_data_opensound_dir();
        let bin_dir = root_dir.join("bin");
        fs::create_dir_all(&bin_dir)
            .map_err(|e| AppError::io("Falha ao criar pasta ProgramData\\OpenSound\\bin", e))?;
        apply_file_sddl(&root_dir, SDDL_DIR_RX);
        apply_file_sddl(&bin_dir, SDDL_DIR_RX);

        // Pre-create & grant RW/Modify to LOCAL SERVICE, Users, ALL APPLICATION PACKAGES on debug log & shm
        let log_path = apo_debug_log_path();
        if !log_path.exists() {
            let _ = fs::write(&log_path, b"");
        }
        apply_file_sddl(&log_path, SDDL_FILE_RW_ALL);

        let shm_path = apo_bridge::ensure_shm_file_initialized()?;
        apply_file_sddl(&shm_path, SDDL_FILE_RW_ALL);
        append_debug_log(&format!(
            "Shared memory preparada em '{}' ({} bytes) com ACL LOCAL SERVICE + Users + ALL APPLICATION PACKAGES.",
            shm_path.display(),
            apo_bridge::SHARED_MEM_BYTE_SIZE
        ));

        let installed_dll = installed_apo_dll_path();
        // If audiodg.exe is currently holding an older DLL locked, stop Audiosrv briefly before overwriting
        if fs::copy(source_dll, &installed_dll).is_err() {
            append_debug_log("DLL em uso pelo audiodg.exe; reiniciando Audiosrv para atualizar OpenSoundAPO.dll...");
            let _ = restart_windows_audio_service();
            fs::copy(source_dll, &installed_dll).map_err(|e| {
                AppError::io(
                    format!(
                        "Falha ao copiar OpenSoundAPO.dll para '{}'",
                        installed_dll.display()
                    ),
                    e,
                )
            })?;
        }
        apply_file_sddl(&installed_dll, SDDL_FILE_RX);
        append_debug_log(&format!(
            "DLL instalada em '{}' ({})",
            installed_dll.display(),
            inspect_dll_pe_status(&installed_dll)
        ));

        // 2. Register COM CLSID + AudioEngine APO metadata pointing strictly to C:\ProgramData\OpenSound\bin\OpenSoundAPO.dll
        register_apo_com_clsid(&installed_dll)?;

        // 3. Take ownership of endpoint FxProperties & save original backup to C:\ProgramData\OpenSound\apo_backup.json
        let fx_subkey = fx_properties_subkey(&guid);
        take_registry_key_ownership(&fx_subkey);

        let existing_values = read_fx_properties(&guid).unwrap_or_default();
        let mut backup = load_backup(backup_path);
        let original_values = if let Some(saved) = backup.endpoints.get(&guid) {
            saved.values.clone()
        } else {
            let now_secs = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            backup.endpoints.insert(
                guid.clone(),
                ApoEndpointBackup {
                    endpoint_id: endpoint_id.to_string(),
                    endpoint_guid: guid.clone(),
                    friendly_name: friendly_name.to_string(),
                    backed_up_at: now_secs,
                    values: existing_values.clone(),
                },
            );
            save_backup(backup_path, &backup)?;
            apply_file_sddl(backup_path, SDDL_FILE_RW_ALL);
            existing_values.clone()
        };

        // Detect original driver architecture (Realtek Capture commonly uses MFX ,14 / ,6 alongside EFX ,15)
        let driver_uses_mfx = original_values.iter().any(|v| {
            v.name.eq_ignore_ascii_case(FX_PKEY_COMPOSITE_MFX)
                || v.name.eq_ignore_ascii_case(FX_PKEY_MFX)
        });
        let driver_uses_sfx = original_values.iter().any(|v| {
            v.name.eq_ignore_ascii_case(FX_PKEY_COMPOSITE_SFX)
                || v.name.eq_ignore_ascii_case(FX_PKEY_SFX)
        });
        append_debug_log(&format!(
            "Driver detectado em FxProperties: uses_sfx={driver_uses_sfx}, uses_mfx={driver_uses_mfx}"
        ));

        // 4. Attempt 1: Register as CompositeFX SFX (,13) with DEFAULT+RAW+COMMUNICATIONS+SPEECH
        let _ = restore_fx_values_from_snapshot(&guid, &original_values);
        apply_fx_registration(&fx_subkey, &original_values, FxAttachMode::CompositeSfx)?;
        restart_windows_audio_service()?;

        match verify_apo_live_capture(endpoint_id, "CompositeFX-SFX") {
            Ok((delta, rate, ch)) => {
                append_debug_log(&format!(
                    "SUCESSO CompositeFX-SFX: +{delta} frames processados ({rate} Hz, {ch} ch)."
                ));
                Ok(())
            }
            Err(sfx_err) => {
                append_debug_log(&format!("Falha no auto-teste CompositeFX-SFX: {sfx_err}"));

                // Attempt 2 (Realtek Capture MFX fallback): if driver uses MFX (,14 / ,6), chain into CompositeFX MFX
                if driver_uses_mfx {
                    append_debug_log("Tentando fallback compatível com Realtek: CompositeFX-MFX (,14)...");
                    let _ = restore_fx_values_from_snapshot(&guid, &original_values);
                    if let Err(reg_err) = apply_fx_registration(
                        &fx_subkey,
                        &original_values,
                        FxAttachMode::CompositeMfx,
                    ) {
                        append_debug_log(&format!("Falha ao gravar CompositeFX-MFX: {reg_err}"));
                    } else if let Err(svc_err) = restart_windows_audio_service() {
                        append_debug_log(&format!("Falha ao reiniciar Audiosrv (MFX): {svc_err}"));
                    } else {
                        match verify_apo_live_capture(endpoint_id, "CompositeFX-MFX") {
                            Ok((delta, rate, ch)) => {
                                append_debug_log(&format!(
                                    "SUCESSO CompositeFX-MFX: +{delta} frames processados ({rate} Hz, {ch} ch)."
                                ));
                                return Ok(());
                            }
                            Err(mfx_err) => {
                                append_debug_log(&format!(
                                    "Falha no auto-teste CompositeFX-MFX: {mfx_err}"
                                ));
                            }
                        }
                    }
                }

                // ANTI-MUTED-MIC AUTOMATIC ROLLBACK:
                // Restore original FxProperties from backup so the user's mic is NEVER left silent!
                append_debug_log("Executando rollback automático do registro para proteger o microfone...");
                let _ = restore_fx_values_from_snapshot(&guid, &original_values);
                let _ = restart_windows_audio_service();
                append_debug_log("Rollback concluído e Audiosrv reiniciado com sucesso.");

                Err(AppError::Audio(format!(
                    "Auto-teste APO falhou e o microfone original foi restaurado automaticamente para evitar ficar mudo. Motivo: {sfx_err} (consulte C:\\ProgramData\\OpenSound\\apo_debug.log)."
                )))
            }
        }
    }

    pub fn elevated_uninstall(endpoint_id: &str, backup_path: &Path) -> AppResult<()> {
        let guid = extract_endpoint_guid(endpoint_id).ok_or_else(|| {
            AppError::Validation("ID de endpoint de microfone inválido.".to_string())
        })?;
        append_debug_log(&format!("=== Desinstalando APO do endpoint {guid} ==="));

        let fx_subkey = fx_properties_subkey(&guid);
        take_registry_key_ownership(&fx_subkey);

        let mut backup = load_backup(backup_path);
        let current_values = read_fx_properties(&guid).unwrap_or_default();

        if let Some(saved) = backup.endpoints.remove(&guid) {
            restore_fx_values_from_snapshot(&guid, &saved.values)?;
        } else {
            // Even without backup, strip OpenSound CLSID cleanly from Composite SFX/MFX & single SFX/MFX
            let subkey_w = to_wide(&fx_subkey);
            let mut hkey = HKEY::default();
            let rc = unsafe {
                RegOpenKeyExW(
                    HKEY_LOCAL_MACHINE,
                    PCWSTR(subkey_w.as_ptr()),
                    0,
                    KEY_WRITE,
                    &mut hkey,
                )
            };
            if rc != ERROR_SUCCESS {
                return Err(AppError::Audio(format!(
                    "Falha ao abrir FxProperties para restauração (Win32 {}).",
                    rc.0
                )));
            }
            for cur in &current_values {
                if (cur.name.eq_ignore_ascii_case(FX_PKEY_COMPOSITE_SFX)
                    || cur.name.eq_ignore_ascii_case(FX_PKEY_COMPOSITE_MFX))
                    && cur.value_type == REG_MULTI_SZ.0
                {
                    let filtered: Vec<String> = decode_multi_sz_bytes(&hex_decode(&cur.data_hex))
                        .into_iter()
                        .filter(|s| !s.eq_ignore_ascii_case(OPENSOUND_APO_CLSID))
                        .collect();
                    let name_w = to_wide(&cur.name);
                    if filtered.is_empty() {
                        unsafe {
                            let _ = RegDeleteValueW(hkey, PCWSTR(name_w.as_ptr()));
                        }
                    } else {
                        let data = encode_multi_sz(&filtered);
                        unsafe {
                            let _ = RegSetValueExW(
                                hkey,
                                PCWSTR(name_w.as_ptr()),
                                0,
                                REG_MULTI_SZ,
                                Some(&data),
                            );
                        }
                    }
                } else if (cur.name.eq_ignore_ascii_case(FX_PKEY_SFX)
                    || cur.name.eq_ignore_ascii_case(FX_PKEY_MFX)
                    || cur.name.eq_ignore_ascii_case(FX_PKEY_LFX))
                    && cur.value_type == REG_SZ.0
                {
                    let val_str = decode_utf16_bytes(&hex_decode(&cur.data_hex));
                    if val_str.eq_ignore_ascii_case(OPENSOUND_APO_CLSID) {
                        let name_w = to_wide(&cur.name);
                        unsafe {
                            let _ = RegDeleteValueW(hkey, PCWSTR(name_w.as_ptr()));
                        }
                    }
                }
            }
            unsafe {
                let _ = RegCloseKey(hkey);
            }
        }

        save_backup(backup_path, &backup)?;
        apply_file_sddl(backup_path, SDDL_FILE_RW_ALL);

        if backup.endpoints.is_empty() {
            unregister_apo_com_clsid();
        }

        restart_windows_audio_service()?;
        append_debug_log(&format!("APO removido e microfone {guid} restaurado com sucesso."));
        Ok(())
    }
}

/// Lists all physical microphones on Windows with their live APO registration status & diagnostics.
pub fn inspect_apo_status(
    apo_cfg: &ApoConfig,
    telemetry: ApoBridgeTelemetry,
) -> AppResult<ApoStatusSnapshot> {
    let devices = wasapi::list_mixer_devices()?;
    let backup = load_backup(&apo_backup_path());

    let mut microphones = Vec::new();
    for dev in devices.capture_devices {
        if dev.is_virtual {
            continue;
        }
        #[cfg(target_os = "windows")]
        let status = win_apo::inspect_endpoint_status(&dev.id, &backup, apo_cfg, &telemetry);
        #[cfg(not(target_os = "windows"))]
        let status = {
            let _ = (&backup, apo_cfg, &telemetry);
            ApoEndpointStatus::NotInstalled
        };

        microphones.push(ApoMicInfo {
            endpoint_id: dev.id,
            name: dev.name,
            is_default: dev.is_default,
            status,
        });
    }

    let dll_available = resolve_bundled_apo_dll().is_ok();
    let installed_dll = installed_apo_dll_path();
    let dll_installed = installed_dll.is_file();
    let dll_build_status = if dll_installed {
        inspect_dll_pe_status(&installed_dll)
    } else if let Ok(bundled) = resolve_bundled_apo_dll() {
        format!("Pronta no pacote ({})", inspect_dll_pe_status(&bundled))
    } else {
        "DLL ausente".to_string()
    };

    let any_installed = microphones.iter().any(|m| {
        matches!(
            m.status,
            ApoEndpointStatus::Active
                | ApoEndpointStatus::WaitingAudio
                | ApoEndpointStatus::EnhancementsDisabled
        )
    });

    let diagnostics = ApoDiagnosticsInfo {
        installed_dll_path: installed_dll.to_string_lossy().to_string(),
        dll_installed,
        dll_build_status,
        shared_mem_path: if telemetry.shared_mem_path.is_empty() {
            apo_bridge::apo_shm_file_path().to_string_lossy().to_string()
        } else {
            telemetry.shared_mem_path.clone()
        },
        shared_mem_ready: telemetry.shared_mem_ready,
        frames_processed: telemetry.frames_processed,
        apo_heartbeat_ms: telemetry.apo_heartbeat_ms,
        app_heartbeat_ms: telemetry.app_heartbeat_ms,
        debug_log_path: apo_debug_log_path().to_string_lossy().to_string(),
        last_log_line: read_last_debug_log_line(),
    };

    Ok(ApoStatusSnapshot {
        dll_available,
        shared_mem_global: telemetry.shared_mem_ready,
        apo_flowing: telemetry.apo_flowing,
        mic_sample_rate: telemetry.mic_sample_rate,
        mic_channels: telemetry.mic_channels,
        any_installed,
        config: apo_cfg.clone(),
        microphones,
        diagnostics,
    })
}

/// Triggers the UAC-elevated APO installation + 2s self-test + automatic rollback flow.
pub fn install_apo_on_microphone(endpoint_id: &str, friendly_name: &str) -> AppResult<()> {
    let dll_path = resolve_bundled_apo_dll()?;
    let backup_path = apo_backup_path();

    #[cfg(target_os = "windows")]
    {
        win_apo::run_elevated_action(&[
            "--apo-install".to_string(),
            endpoint_id.to_string(),
            friendly_name.to_string(),
            dll_path.to_string_lossy().to_string(),
            backup_path.to_string_lossy().to_string(),
        ])
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (endpoint_id, friendly_name, dll_path, backup_path);
        Err(AppError::Audio(
            "Injeção Direta APO está disponível apenas no Windows.".to_string(),
        ))
    }
}

/// Triggers the UAC-elevated APO removal & exact registry restoration flow.
pub fn uninstall_apo_from_microphone(endpoint_id: &str) -> AppResult<()> {
    let backup_path = apo_backup_path();

    #[cfg(target_os = "windows")]
    {
        win_apo::run_elevated_action(&[
            "--apo-uninstall".to_string(),
            endpoint_id.to_string(),
            backup_path.to_string_lossy().to_string(),
        ])
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (endpoint_id, backup_path);
        Err(AppError::Audio(
            "Injeção Direta APO está disponível apenas no Windows.".to_string(),
        ))
    }
}

/// Handles elevated CLI flags (`--apo-install` / `--apo-uninstall`) before Tauri initializes.
/// Returns `Some(exit_code)` if an elevated APO CLI operation was executed.
pub fn maybe_run_elevated_cli() -> Option<i32> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        return None;
    }

    let status_file = args
        .iter()
        .position(|a| a == "--apo-status-file")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from);

    let write_status = |msg: &str| {
        if let Some(ref p) = status_file {
            let _ = fs::write(p, msg.as_bytes());
        }
    };

    #[cfg(target_os = "windows")]
    match args[0].as_str() {
        "--apo-install" => {
            if args.len() < 5 {
                write_status("Argumentos insuficientes para --apo-install.");
                return Some(2);
            }
            let res = win_apo::elevated_install(
                &args[1],
                &args[2],
                Path::new(&args[3]),
                Path::new(&args[4]),
            );
            match res {
                Ok(()) => Some(0),
                Err(err) => {
                    append_debug_log(&format!("ERRO FINAL --apo-install: {err}"));
                    write_status(&err.to_string());
                    Some(1)
                }
            }
        }
        "--apo-uninstall" => {
            if args.len() < 3 {
                write_status("Argumentos insuficientes para --apo-uninstall.");
                return Some(2);
            }
            let res = win_apo::elevated_uninstall(&args[1], Path::new(&args[2]));
            match res {
                Ok(()) => Some(0),
                Err(err) => {
                    append_debug_log(&format!("ERRO FINAL --apo-uninstall: {err}"));
                    write_status(&err.to_string());
                    Some(1)
                }
            }
        }
        _ => None,
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = write_status;
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_endpoint_guid_parses_windows_mmdevice_id() {
        let id = "{0.0.1.00000000}.{12345678-9abc-def0-1234-56789abcdef0}";
        assert_eq!(
            extract_endpoint_guid(id),
            Some("{12345678-9abc-def0-1234-56789abcdef0}".to_string())
        );
        assert_eq!(
            extract_endpoint_guid("{12345678-9abc-def0-1234-56789abcdef0}"),
            Some("{12345678-9abc-def0-1234-56789abcdef0}".to_string())
        );
        assert_eq!(extract_endpoint_guid("invalid"), None);
    }

    #[test]
    fn hex_roundtrip_preserves_registry_bytes() {
        let sample = vec![0x00, 0x0A, 0xFF, 0x42, 0x7E];
        let encoded = hex_encode(&sample);
        assert_eq!(encoded, "000AFF427E");
        assert_eq!(hex_decode(&encoded), sample);
    }
}
