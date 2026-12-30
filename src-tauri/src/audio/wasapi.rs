use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use ringbuf::traits::{Consumer, Observer, Producer};
use ringbuf::{HeapCons, HeapProd};

use crate::audio::dsp::{TARGET_CHANNELS, TARGET_SAMPLE_RATE};
use crate::audio::resampler::StreamingStereoResampler;
use crate::error::{AppError, AppResult};
use crate::models::{
    AudioAppSession, MixerDeviceInfo, MixerDevicesSnapshot, VirtualCableStatus,
};

pub const VB_CABLE_OFFICIAL_URL: &str = "https://vb-audio.com/Cable/";
pub const DEFAULT_DEVICE_SENTINEL: &str = "default";

/// Handle to a running WASAPI background worker thread (Capture, Process Loopback, or Render).
/// Dropping this handle signals the thread to stop cleanly without blocking the real-time mixer.
pub struct WasapiStreamHandle {
    stop: Arc<AtomicBool>,
    reconnect: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl WasapiStreamHandle {
    pub fn trigger_reconnect(&self) {
        self.reconnect.store(true, Ordering::Release);
    }

    pub fn stop(mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for WasapiStreamHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(handle) = self.join.take() {
            // Detach or join cleanly; signaling stop lets WaitForSingleObject wake within <=50ms.
            let _ = handle.join();
        }
    }
}

/// Identifies known virtual audio cable drivers on Windows (VB-Audio Virtual Cable, VoiceMeeter, VAC).
pub fn is_virtual_audio_device_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    const PATTERNS: [&str; 9] = [
        "cable input",
        "cable output",
        "vb-audio",
        "virtual cable",
        "hi-fi cable",
        "voicemeeter",
        "virtual audio",
        "line 1 (virtual",
        "vac ",
    ];
    PATTERNS.iter().any(|pat| lower.contains(pat))
}

pub fn build_virtual_cable_status(
    render_devices: &[MixerDeviceInfo],
    capture_devices: &[MixerDeviceInfo],
) -> VirtualCableStatus {
    let mut detected_devices: Vec<String> = render_devices
        .iter()
        .filter(|d| d.is_virtual)
        .map(|d| d.name.clone())
        .collect();

    for cap in capture_devices.iter().filter(|d| d.is_virtual) {
        if !detected_devices.contains(&cap.name) {
            detected_devices.push(cap.name.clone());
        }
    }

    VirtualCableStatus {
        detected: !detected_devices.is_empty(),
        detected_devices,
        recommended_url: VB_CABLE_OFFICIAL_URL.to_string(),
    }
}

#[cfg(target_os = "windows")]
mod win_impl {
    use super::*;

    use std::collections::HashMap;
    use std::ffi::c_void;
    use std::mem::{size_of, ManuallyDrop};
    use std::ptr;
    use std::sync::{Condvar, Mutex};
    use std::time::{Duration, Instant};

    use windows::core::{implement, Interface, GUID, HRESULT, PCWSTR, PROPVARIANT, PWSTR};
    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    use windows::Win32::Foundation::{CloseHandle, HANDLE, S_FALSE, S_OK, WAIT_OBJECT_0};
    use windows::Win32::Media::Audio::{
        eCapture, eConsole, eRender, ActivateAudioInterfaceAsync, AudioSessionStateActive,
        AudioSessionStateExpired, EDataFlow, IActivateAudioInterfaceAsyncOperation,
        IActivateAudioInterfaceCompletionHandler, IActivateAudioInterfaceCompletionHandler_Impl,
        IAudioCaptureClient, IAudioClient, IAudioRenderClient, IAudioSessionControl2,
        IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
        AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_E_CPUUSAGE_EXCEEDED, AUDCLNT_E_DEVICE_IN_USE,
        AUDCLNT_E_DEVICE_INVALIDATED, AUDCLNT_E_ENDPOINT_CREATE_FAILED, AUDCLNT_E_NOT_INITIALIZED,
        AUDCLNT_E_RESOURCES_INVALIDATED, AUDCLNT_E_SERVICE_NOT_RUNNING, AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK,
        AUDIOCLIENT_ACTIVATION_PARAMS, AUDIOCLIENT_ACTIVATION_PARAMS_0,
        AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK, AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS,
        DEVICE_STATE_ACTIVE, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
        VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, WAVEFORMATEX, WAVEFORMATEXTENSIBLE, WAVE_FORMAT_PCM,
    };
    use windows::Win32::Media::KernelStreaming::{
        KSDATAFORMAT_SUBTYPE_PCM, WAVE_FORMAT_EXTENSIBLE,
    };
    use windows::Win32::Media::Multimedia::{
        KSDATAFORMAT_SUBTYPE_IEEE_FLOAT, WAVE_FORMAT_IEEE_FLOAT,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        COINIT_MULTITHREADED, STGM_READ,
    };
    use windows::Win32::System::Threading::{
        CreateEventW, GetCurrentThread, GetExitCodeProcess, OpenProcess,
        QueryFullProcessImageNameW, SetThreadPriority, WaitForSingleObject, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION, THREAD_PRIORITY_TIME_CRITICAL,
    };
    use windows_core::imp as win_imp;

    /// Reference-time buffer duration for shared-mode WASAPI streams: 20 ms (200,000 * 100 ns).
    const WASAPI_BUFFER_DURATION_HNS: i64 = 200_000;
    const WAIT_TIMEOUT_MS: u32 = 50;
    const DRIFT_HIGH_WATER_SAMPLES: usize = 2048 * TARGET_CHANNELS;
    const DRIFT_TARGET_SAMPLES: usize = 512 * TARGET_CHANNELS;
    const RECONNECT_BACKOFF_MS: [u64; 3] = [250, 500, 1_000];
    const STILL_ACTIVE_EXIT_CODE: u32 = 259;

    /// Identifies transient/recoverable WASAPI errors (Audiosrv restart, endpoint invalidated,
    /// USB DAC/mic hot-swap, format change).
    fn is_recoverable_wasapi_error(hr: HRESULT) -> bool {
        const RPC_S_SERVER_UNAVAILABLE: HRESULT = HRESULT(0x8007_06BA_u32 as i32);
        const RPC_E_DISCONNECTED: HRESULT = HRESULT(0x8001_0108_u32 as i32);
        matches!(
            hr,
            AUDCLNT_E_DEVICE_INVALIDATED
                | AUDCLNT_E_SERVICE_NOT_RUNNING
                | AUDCLNT_E_ENDPOINT_CREATE_FAILED
                | AUDCLNT_E_RESOURCES_INVALIDATED
                | AUDCLNT_E_NOT_INITIALIZED
                | AUDCLNT_E_CPUUSAGE_EXCEEDED
                | AUDCLNT_E_DEVICE_IN_USE
                | RPC_S_SERVER_UNAVAILABLE
                | RPC_E_DISCONNECTED
        ) || hr.is_err()
    }

    /// Sleeps up to `duration_ms` while waking within <=25ms if `stop` is signaled.
    fn sleep_interruptible(stop: &AtomicBool, duration_ms: u64) {
        let mut remaining = duration_ms;
        while remaining > 0 && !stop.load(Ordering::Acquire) {
            let step = remaining.min(25);
            thread::sleep(Duration::from_millis(step));
            remaining = remaining.saturating_sub(step);
        }
    }

    fn is_process_alive(pid: u32) -> bool {
        let Ok(handle) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
        else {
            return false;
        };
        let mut code = 0u32;
        let ok = unsafe { GetExitCodeProcess(handle, &mut code) }.is_ok();
        unsafe {
            let _ = CloseHandle(handle);
        }
        ok && code == STILL_ACTIVE_EXIT_CODE
    }

    /// RAII COM multithreaded initializer per OS thread.
    struct ComGuard {
        initialized: bool,
    }

    impl ComGuard {
        fn new() -> AppResult<Self> {
            let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            if hr == S_OK || hr == S_FALSE {
                Ok(Self { initialized: true })
            } else {
                // RPC_E_CHANGED_MODE means COM is already initialized on this thread with another model
                const RPC_E_CHANGED_MODE: HRESULT = HRESULT(0x8001_0106_u32 as i32);
                if hr == RPC_E_CHANGED_MODE {
                    Ok(Self { initialized: false })
                } else {
                    Err(AppError::Audio(format!(
                        "Falha ao inicializar COM para WASAPI (HRESULT 0x{:08X}).",
                        hr.0 as u32
                    )))
                }
            }
        }
    }

    impl Drop for ComGuard {
        fn drop(&mut self) {
            if self.initialized {
                unsafe {
                    CoUninitialize();
                }
            }
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum SampleEncoding {
        Float32,
        Pcm16,
        Pcm24Packed,
        Pcm24In32,
        Pcm32,
    }

    #[derive(Debug, Clone, Copy)]
    struct ParsedWaveFormat {
        sample_rate: u32,
        channels: usize,
        encoding: SampleEncoding,
    }

    fn parse_wave_format(ptr: *const WAVEFORMATEX) -> AppResult<ParsedWaveFormat> {
        if ptr.is_null() {
            return Err(AppError::Audio(
                "Formato de áudio WASAPI nulo retornado pelo dispositivo.".to_string(),
            ));
        }
        let wfx = unsafe { ptr::read_unaligned(ptr) };
        let sample_rate = wfx.nSamplesPerSec.max(8_000);
        let channels = usize::from(wfx.nChannels.max(1));
        let bits = wfx.wBitsPerSample;
        let tag = u32::from(wfx.wFormatTag);

        let encoding = if tag == WAVE_FORMAT_IEEE_FLOAT {
            SampleEncoding::Float32
        } else if tag == WAVE_FORMAT_PCM {
            match bits {
                16 => SampleEncoding::Pcm16,
                24 => SampleEncoding::Pcm24Packed,
                32 => SampleEncoding::Pcm32,
                _ => {
                    return Err(AppError::Audio(format!(
                        "Formato PCM de {bits} bits não suportado pelo dispositivo WASAPI."
                    )));
                }
            }
        } else if tag == WAVE_FORMAT_EXTENSIBLE {
            let ext = unsafe { ptr::read_unaligned(ptr as *const WAVEFORMATEXTENSIBLE) };
            let subformat: GUID = ext.SubFormat;
            let valid_bits = unsafe { ext.Samples.wValidBitsPerSample };
            if subformat == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT {
                SampleEncoding::Float32
            } else if subformat == KSDATAFORMAT_SUBTYPE_PCM {
                match (bits, valid_bits) {
                    (16, _) => SampleEncoding::Pcm16,
                    (24, _) => SampleEncoding::Pcm24Packed,
                    (32, 24) => SampleEncoding::Pcm24In32,
                    (32, _) => SampleEncoding::Pcm32,
                    _ => {
                        return Err(AppError::Audio(format!(
                            "Subformato PCM extensível de {bits} bits não suportado."
                        )));
                    }
                }
            } else {
                return Err(AppError::Audio(
                    "Subformato de áudio WASAPI não suportado (nem Float32 nem PCM).".to_string(),
                ));
            }
        } else {
            return Err(AppError::Audio(format!(
                "Tag de formato WASAPI não suportada: 0x{tag:04X}"
            )));
        };

        Ok(ParsedWaveFormat {
            sample_rate,
            channels,
            encoding,
        })
    }

    fn pwstr_to_string_and_free(pwstr: PWSTR) -> String {
        if pwstr.is_null() {
            return String::new();
        }
        let s = unsafe { pwstr.to_string().unwrap_or_default() };
        unsafe {
            CoTaskMemFree(Some(pwstr.0 as *const c_void));
        }
        s
    }

    fn get_device_id(device: &IMMDevice) -> AppResult<String> {
        let pwstr = unsafe { device.GetId() }
            .map_err(|e| AppError::Audio(format!("Falha ao obter ID do dispositivo WASAPI: {e}")))?;
        Ok(pwstr_to_string_and_free(pwstr))
    }

    fn get_device_friendly_name(device: &IMMDevice) -> String {
        let Ok(store) = (unsafe { device.OpenPropertyStore(STGM_READ) }) else {
            return "Dispositivo de Áudio".to_string();
        };
        let Ok(prop) = (unsafe { store.GetValue(&PKEY_Device_FriendlyName) }) else {
            return "Dispositivo de Áudio".to_string();
        };
        let name = prop.to_string();
        if name.trim().is_empty() {
            "Dispositivo de Áudio".to_string()
        } else {
            name
        }
    }

    fn enumerate_endpoints(data_flow: EDataFlow) -> AppResult<Vec<MixerDeviceInfo>> {
        let _com = ComGuard::new()?;
        let enumerator: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.map_err(|e| {
                AppError::Audio(format!(
                    "Falha ao criar IMMDeviceEnumerator WASAPI: {e}"
                ))
            })?;

        let default_id = unsafe { enumerator.GetDefaultAudioEndpoint(data_flow, eConsole) }
            .ok()
            .and_then(|dev| get_device_id(&dev).ok());

        let collection = unsafe { enumerator.EnumAudioEndpoints(data_flow, DEVICE_STATE_ACTIVE) }
            .map_err(|e| {
                AppError::Audio(format!("Falha ao enumerar endpoints WASAPI: {e}"))
            })?;

        let count = unsafe { collection.GetCount() }.unwrap_or(0);
        let mut devices = Vec::with_capacity(count as usize);

        for i in 0..count {
            let Ok(device) = (unsafe { collection.Item(i) }) else {
                continue;
            };
            let Ok(id) = get_device_id(&device) else {
                continue;
            };
            let name = get_device_friendly_name(&device);
            let is_default = default_id.as_deref() == Some(id.as_str());
            let is_virtual = is_virtual_audio_device_name(&name);
            devices.push(MixerDeviceInfo {
                id,
                name,
                is_default,
                is_virtual,
            });
        }

        devices.sort_by(|a, b| b.is_default.cmp(&a.is_default).then(a.name.cmp(&b.name)));
        Ok(devices)
    }

    pub fn list_mixer_devices() -> AppResult<MixerDevicesSnapshot> {
        let capture_devices = enumerate_endpoints(eCapture)?;
        let render_devices = enumerate_endpoints(eRender)?;
        let virtual_cable = build_virtual_cable_status(&render_devices, &capture_devices);

        Ok(MixerDevicesSnapshot {
            capture_devices,
            render_devices,
            virtual_cable,
        })
    }

    fn resolve_process_exe_name(pid: u32) -> Option<String> {
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
        let mut buf = [0u16; 512];
        let mut size = buf.len() as u32;
        let ok = unsafe {
            QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut size,
            )
        };
        unsafe {
            let _ = CloseHandle(handle);
        }
        if ok.is_err() || size == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..size as usize]);
        let file_name = full
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or(&full)
            .trim()
            .to_string();
        if file_name.is_empty() {
            None
        } else {
            Some(file_name)
        }
    }

    /// Enumerates Windows processes with audio sessions via `IAudioSessionManager2`.
    pub fn list_audio_sessions() -> AppResult<Vec<AudioAppSession>> {
        let _com = ComGuard::new()?;
        let enumerator: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.map_err(|e| {
                AppError::Audio(format!("Falha ao criar IMMDeviceEnumerator: {e}"))
            })?;

        let self_pid = std::process::id();
        let mut sessions_by_pid: HashMap<u32, AudioAppSession> = HashMap::new();

        let collection = unsafe { enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }
            .map_err(|e| {
                AppError::Audio(format!("Falha ao listar saídas para sessões de áudio: {e}"))
            })?;
        let dev_count = unsafe { collection.GetCount() }.unwrap_or(0);

        for dev_idx in 0..dev_count {
            let Ok(device) = (unsafe { collection.Item(dev_idx) }) else {
                continue;
            };
            let Ok(manager) =
                (unsafe { device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) })
            else {
                continue;
            };
            let Ok(session_enum) = (unsafe { manager.GetSessionEnumerator() }) else {
                continue;
            };
            let count = unsafe { session_enum.GetCount() }.unwrap_or(0);

            for s_idx in 0..count {
                let Ok(ctrl) = (unsafe { session_enum.GetSession(s_idx) }) else {
                    continue;
                };
                let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                    continue;
                };
                let Ok(pid) = (unsafe { ctrl2.GetProcessId() }) else {
                    continue;
                };
                if pid == 0 || pid == self_pid {
                    continue;
                }

                let state = unsafe { ctrl2.GetState() }.ok();
                if state == Some(AudioSessionStateExpired) {
                    continue;
                }
                let is_active = state == Some(AudioSessionStateActive);

                let process_name = resolve_process_exe_name(pid)
                    .unwrap_or_else(|| format!("Processo {pid}"));

                let raw_display = unsafe { ctrl2.GetDisplayName() }
                    .ok()
                    .map(pwstr_to_string_and_free)
                    .unwrap_or_default();

                let friendly_base = process_name
                    .strip_suffix(".exe")
                    .or_else(|| process_name.strip_suffix(".EXE"))
                    .unwrap_or(&process_name)
                    .to_string();

                let display_name = if !raw_display.trim().is_empty()
                    && !raw_display.starts_with('@')
                    && !raw_display.contains("%SystemRoot%")
                {
                    raw_display.trim().to_string()
                } else {
                    friendly_base
                };

                sessions_by_pid
                    .entry(pid)
                    .and_modify(|existing| {
                        if is_active {
                            existing.is_active = true;
                        }
                    })
                    .or_insert(AudioAppSession {
                        pid,
                        process_name,
                        display_name,
                        is_active,
                    });
            }
        }

        let mut list: Vec<AudioAppSession> = sessions_by_pid.into_values().collect();
        list.sort_by(|a, b| {
            b.is_active
                .cmp(&a.is_active)
                .then(
                    a.process_name
                        .to_ascii_lowercase()
                        .cmp(&b.process_name.to_ascii_lowercase()),
                )
                .then(a.pid.cmp(&b.pid))
        });

        Ok(list)
    }

    fn resolve_device_by_id_or_name(
        enumerator: &IMMDeviceEnumerator,
        data_flow: EDataFlow,
        device_id: Option<&str>,
    ) -> AppResult<IMMDevice> {
        if let Some(id_or_name) = device_id {
            let trimmed = id_or_name.trim();
            if !trimmed.is_empty() && trimmed != DEFAULT_DEVICE_SENTINEL {
                let wide: Vec<u16> = trimmed.encode_utf16().chain(std::iter::once(0)).collect();
                if let Ok(dev) = unsafe { enumerator.GetDevice(PCWSTR(wide.as_ptr())) } {
                    return Ok(dev);
                }
                // Fallback: match by friendly name (supports Phase 1 config.output_device migration)
                if let Ok(col) =
                    unsafe { enumerator.EnumAudioEndpoints(data_flow, DEVICE_STATE_ACTIVE) }
                {
                    let count = unsafe { col.GetCount() }.unwrap_or(0);
                    for i in 0..count {
                        if let Ok(dev) = unsafe { col.Item(i) } {
                            if get_device_friendly_name(&dev).eq_ignore_ascii_case(trimmed) {
                                return Ok(dev);
                            }
                        }
                    }
                }
            }
        }

        unsafe { enumerator.GetDefaultAudioEndpoint(data_flow, eConsole) }.map_err(|e| {
            AppError::Audio(format!(
                "Nenhum dispositivo WASAPI padrão encontrado: {e}"
            ))
        })
    }

    /// Converts an arbitrary WASAPI capture buffer into interleaved stereo f32 inside `dst`
    /// without allocating.
    fn decode_capture_to_stereo_f32(
        raw_ptr: *const u8,
        frames: usize,
        fmt: ParsedWaveFormat,
        dst: &mut [f32],
    ) -> usize {
        let max_frames = frames.min(dst.len() / TARGET_CHANNELS);
        let ch = fmt.channels;

        unsafe {
            match fmt.encoding {
                SampleEncoding::Float32 => {
                    let src = std::slice::from_raw_parts(raw_ptr as *const f32, max_frames * ch);
                    for f in 0..max_frames {
                        let base = f * ch;
                        let l = src[base];
                        let r = if ch > 1 { src[base + 1] } else { l };
                        dst[f * 2] = if l.is_finite() { l } else { 0.0 };
                        dst[f * 2 + 1] = if r.is_finite() { r } else { 0.0 };
                    }
                }
                SampleEncoding::Pcm16 => {
                    const INV_I16: f32 = 1.0 / 32768.0;
                    let src = std::slice::from_raw_parts(raw_ptr as *const i16, max_frames * ch);
                    for f in 0..max_frames {
                        let base = f * ch;
                        let l = f32::from(src[base]) * INV_I16;
                        let r = if ch > 1 {
                            f32::from(src[base + 1]) * INV_I16
                        } else {
                            l
                        };
                        dst[f * 2] = l;
                        dst[f * 2 + 1] = r;
                    }
                }
                SampleEncoding::Pcm24Packed => {
                    const INV_I24: f32 = 1.0 / 8_388_608.0;
                    let src = std::slice::from_raw_parts(raw_ptr, max_frames * ch * 3);
                    let read_s24 = |byte_idx: usize| -> f32 {
                        let b0 = i32::from(src[byte_idx]);
                        let b1 = i32::from(src[byte_idx + 1]) << 8;
                        let b2 = i32::from(src[byte_idx + 2]) << 16;
                        let signed = ((b0 | b1 | b2) << 8) >> 8;
                        (signed as f32) * INV_I24
                    };
                    for f in 0..max_frames {
                        let base = f * ch * 3;
                        let l = read_s24(base);
                        let r = if ch > 1 { read_s24(base + 3) } else { l };
                        dst[f * 2] = l;
                        dst[f * 2 + 1] = r;
                    }
                }
                SampleEncoding::Pcm24In32 | SampleEncoding::Pcm32 => {
                    const INV_I32: f32 = 1.0 / 2_147_483_648.0;
                    let src = std::slice::from_raw_parts(raw_ptr as *const i32, max_frames * ch);
                    for f in 0..max_frames {
                        let base = f * ch;
                        let l = (src[base] as f32) * INV_I32;
                        let r = if ch > 1 {
                            (src[base + 1] as f32) * INV_I32
                        } else {
                            l
                        };
                        dst[f * 2] = l;
                        dst[f * 2 + 1] = r;
                    }
                }
            }
        }
        max_frames * TARGET_CHANNELS
    }

    /// Encodes interleaved stereo f32 frames into a WASAPI render buffer matching device format.
    fn encode_stereo_f32_to_render(
        src_stereo: &[f32],
        frames: usize,
        fmt: ParsedWaveFormat,
        dst_ptr: *mut u8,
    ) {
        let ch = fmt.channels;
        unsafe {
            match fmt.encoding {
                SampleEncoding::Float32 => {
                    let dst = std::slice::from_raw_parts_mut(dst_ptr as *mut f32, frames * ch);
                    dst.fill(0.0);
                    for f in 0..frames {
                        let l = src_stereo.get(f * 2).copied().unwrap_or(0.0).clamp(-1.0, 1.0);
                        let r = src_stereo
                            .get(f * 2 + 1)
                            .copied()
                            .unwrap_or(0.0)
                            .clamp(-1.0, 1.0);
                        let base = f * ch;
                        if ch == 1 {
                            dst[base] = (l + r) * 0.5;
                        } else {
                            dst[base] = l;
                            dst[base + 1] = r;
                        }
                    }
                }
                SampleEncoding::Pcm16 => {
                    let dst = std::slice::from_raw_parts_mut(dst_ptr as *mut i16, frames * ch);
                    dst.fill(0);
                    for f in 0..frames {
                        let l = src_stereo.get(f * 2).copied().unwrap_or(0.0).clamp(-1.0, 1.0);
                        let r = src_stereo
                            .get(f * 2 + 1)
                            .copied()
                            .unwrap_or(0.0)
                            .clamp(-1.0, 1.0);
                        let base = f * ch;
                        if ch == 1 {
                            dst[base] = (((l + r) * 0.5) * 32767.0) as i16;
                        } else {
                            dst[base] = (l * 32767.0) as i16;
                            dst[base + 1] = (r * 32767.0) as i16;
                        }
                    }
                }
                SampleEncoding::Pcm24Packed => {
                    let dst = std::slice::from_raw_parts_mut(dst_ptr, frames * ch * 3);
                    dst.fill(0);
                    let write_s24 = |buf: &mut [u8], byte_idx: usize, sample: f32| {
                        let v = (sample.clamp(-1.0, 1.0) * 8_388_607.0) as i32;
                        buf[byte_idx] = (v & 0xFF) as u8;
                        buf[byte_idx + 1] = ((v >> 8) & 0xFF) as u8;
                        buf[byte_idx + 2] = ((v >> 16) & 0xFF) as u8;
                    };
                    for f in 0..frames {
                        let l = src_stereo.get(f * 2).copied().unwrap_or(0.0);
                        let r = src_stereo.get(f * 2 + 1).copied().unwrap_or(0.0);
                        let base = f * ch * 3;
                        if ch == 1 {
                            write_s24(dst, base, (l + r) * 0.5);
                        } else {
                            write_s24(dst, base, l);
                            write_s24(dst, base + 3, r);
                        }
                    }
                }
                SampleEncoding::Pcm24In32 | SampleEncoding::Pcm32 => {
                    let dst = std::slice::from_raw_parts_mut(dst_ptr as *mut i32, frames * ch);
                    dst.fill(0);
                    for f in 0..frames {
                        let l = src_stereo.get(f * 2).copied().unwrap_or(0.0).clamp(-1.0, 1.0);
                        let r = src_stereo
                            .get(f * 2 + 1)
                            .copied()
                            .unwrap_or(0.0)
                            .clamp(-1.0, 1.0);
                        let base = f * ch;
                        if ch == 1 {
                            dst[base] = (((l + r) * 0.5) * 2_147_483_520.0) as i32;
                        } else {
                            dst[base] = (l * 2_147_483_520.0) as i32;
                            dst[base + 1] = (r * 2_147_483_520.0) as i32;
                        }
                    }
                }
            }
        }
    }

    struct CaptureStreamResources {
        audio_client: IAudioClient,
        capture_client: IAudioCaptureClient,
        event: HANDLE,
        parsed: ParsedWaveFormat,
        resampler: StreamingStereoResampler,
    }

    fn open_capture_stream(device_id: &str) -> AppResult<CaptureStreamResources> {
        let enumerator: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.map_err(|e| {
                AppError::Audio(format!("Falha ao iniciar IMMDeviceEnumerator: {e}"))
            })?;
        let device = resolve_device_by_id_or_name(&enumerator, eCapture, Some(device_id))?;
        let audio_client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None) }.map_err(|e| {
            AppError::Audio(format!("Falha ao ativar IAudioClient de captura: {e}"))
        })?;

        let mix_format_ptr = unsafe { audio_client.GetMixFormat() }.map_err(|e| {
            AppError::Audio(format!("Falha ao ler MixFormat da entrada: {e}"))
        })?;

        let parsed = parse_wave_format(mix_format_ptr);
        let init_res = unsafe {
            audio_client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                WASAPI_BUFFER_DURATION_HNS,
                0,
                mix_format_ptr,
                None,
            )
        };
        unsafe {
            CoTaskMemFree(Some(mix_format_ptr as *const c_void));
        }
        let parsed = parsed?;
        init_res.map_err(|e| AppError::Audio(format!("Falha ao inicializar WASAPI Capture: {e}")))?;

        let event = unsafe { CreateEventW(None, false, false, None) }.map_err(|e| {
            AppError::Audio(format!("Falha ao criar evento WASAPI Capture: {e}"))
        })?;
        if let Err(e) = unsafe { audio_client.SetEventHandle(event) } {
            unsafe {
                let _ = CloseHandle(event);
            }
            return Err(AppError::Audio(format!(
                "Falha ao configurar evento WASAPI Capture: {e}"
            )));
        }

        let capture_client: IAudioCaptureClient =
            unsafe { audio_client.GetService() }.map_err(|e| {
                unsafe {
                    let _ = CloseHandle(event);
                }
                AppError::Audio(format!("Falha ao obter IAudioCaptureClient: {e}"))
            })?;

        let resampler = StreamingStereoResampler::new(parsed.sample_rate, TARGET_SAMPLE_RATE)?;

        unsafe { audio_client.Start() }.map_err(|e| {
            unsafe {
                let _ = CloseHandle(event);
            }
            AppError::Audio(format!("Falha ao iniciar captura WASAPI: {e}"))
        })?;

        Ok(CaptureStreamResources {
            audio_client,
            capture_client,
            event,
            parsed,
            resampler,
        })
    }

    /// Briefly opens `device_id` in shared-mode WASAPI Capture for up to `max_duration`
    /// to verify that `audiodg.exe` accepts the endpoint and (when `check_ready` is provided)
    /// that `OpenSoundAPO.dll` is processing live frames.
    pub fn probe_microphone_capture<F>(
        device_id: &str,
        max_duration: Duration,
        check_ready: F,
    ) -> AppResult<u64>
    where
        F: Fn() -> bool,
    {
        let _com = ComGuard::new()?;

        // Audiosrv may still be bringing endpoints online right after restart: retry opening up to ~2.5s
        let open_deadline = Instant::now() + Duration::from_millis(2_500);
        let resources = loop {
            match open_capture_stream(device_id) {
                Ok(res) => break res,
                Err(err) => {
                    if Instant::now() >= open_deadline {
                        return Err(err);
                    }
                    thread::sleep(Duration::from_millis(200));
                }
            }
        };

        let CaptureStreamResources {
            audio_client,
            capture_client,
            event,
            ..
        } = resources;

        let deadline = Instant::now() + max_duration;
        let mut total_frames: u64 = 0;
        let mut capture_err: Option<AppError> = None;

        while Instant::now() < deadline {
            if check_ready() {
                break;
            }
            let _ = unsafe { WaitForSingleObject(event, 40) };
            loop {
                let packet_len = match unsafe { capture_client.GetNextPacketSize() } {
                    Ok(n) => n,
                    Err(e) => {
                        capture_err = Some(AppError::Audio(format!(
                            "Falha durante leitura de captura WASAPI no auto-teste: {e}"
                        )));
                        break;
                    }
                };
                if packet_len == 0 {
                    break;
                }
                let mut data_ptr: *mut u8 = ptr::null_mut();
                let mut num_frames: u32 = 0;
                let mut flags: u32 = 0;
                if let Err(e) = unsafe {
                    capture_client.GetBuffer(
                        &mut data_ptr,
                        &mut num_frames,
                        &mut flags,
                        None,
                        None,
                    )
                } {
                    capture_err = Some(AppError::Audio(format!(
                        "GetBuffer falhou no auto-teste WASAPI: {e}"
                    )));
                    break;
                }
                total_frames = total_frames.saturating_add(u64::from(num_frames));
                let _ = unsafe { capture_client.ReleaseBuffer(num_frames) };
            }
            if capture_err.is_some() || check_ready() {
                break;
            }
        }

        unsafe {
            let _ = audio_client.Stop();
            let _ = CloseHandle(event);
        }

        if let Some(err) = capture_err {
            return Err(err);
        }
        Ok(total_frames)
    }

    /// Spawns a dedicated low-latency WASAPI Hardware Capture thread (`eCapture`)
    /// pushing resampled 48 kHz f32 stereo audio into `prod`, with automatic recovery
    /// on `AUDCLNT_E_DEVICE_INVALIDATED`, `AUDCLNT_E_SERVICE_NOT_RUNNING`, and
    /// `AUDCLNT_E_ENDPOINT_CREATE_FAILED`.
    pub fn spawn_wasapi_capture(
        device_id: String,
        mut prod: HeapProd<f32>,
    ) -> AppResult<WasapiStreamHandle> {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = Arc::clone(&stop);
        let reconnect = Arc::new(AtomicBool::new(false));
        let reconnect_thread = Arc::clone(&reconnect);
        let (init_tx, init_rx) = std::sync::mpsc::channel::<AppResult<()>>();

        let join = thread::Builder::new()
            .name("opensound-wasapi-capture".to_string())
            .spawn(move || {
                let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) };
                let _com = match ComGuard::new() {
                    Ok(c) => c,
                    Err(err) => {
                        let _ = init_tx.send(Err(err));
                        return;
                    }
                };

                // Pre-allocated conversion buffer (never grows inside capture loop)
                let mut stereo_scratch = vec![0.0_f32; 16_384 * TARGET_CHANNELS];
                let mut first_attempt = true;
                let mut backoff_idx = 0usize;

                while !stop_thread.load(Ordering::Acquire) {
                    reconnect_thread.store(false, Ordering::Release);
                    let resources = match open_capture_stream(&device_id) {
                        Ok(res) => {
                            if first_attempt {
                                let _ = init_tx.send(Ok(()));
                                first_attempt = false;
                            }
                            backoff_idx = 0;
                            res
                        }
                        Err(err) => {
                            if first_attempt {
                                let _ = init_tx.send(Err(err));
                                return;
                            }
                            let delay =
                                RECONNECT_BACKOFF_MS[backoff_idx.min(RECONNECT_BACKOFF_MS.len() - 1)];
                            backoff_idx = (backoff_idx + 1).min(RECONNECT_BACKOFF_MS.len() - 1);
                            sleep_interruptible(&stop_thread, delay);
                            continue;
                        }
                    };

                    let CaptureStreamResources {
                        audio_client,
                        capture_client,
                        event,
                        parsed,
                        mut resampler,
                    } = resources;

                    let mut need_reconnect = false;
                    while !stop_thread.load(Ordering::Acquire) {
                        if reconnect_thread.swap(false, Ordering::AcqRel) {
                            need_reconnect = true;
                            break;
                        }

                        let _ = unsafe { WaitForSingleObject(event, WAIT_TIMEOUT_MS) };
                        if stop_thread.load(Ordering::Acquire) {
                            break;
                        }
                        if reconnect_thread.swap(false, Ordering::AcqRel) {
                            need_reconnect = true;
                            break;
                        }

                        loop {
                            let packet_len = match unsafe { capture_client.GetNextPacketSize() } {
                                Ok(n) => n,
                                Err(e) => {
                                    if is_recoverable_wasapi_error(e.code()) {
                                        need_reconnect = true;
                                    } else {
                                        stop_thread.store(true, Ordering::Release);
                                    }
                                    break;
                                }
                            };
                            if packet_len == 0 {
                                break;
                            }

                            let mut data_ptr: *mut u8 = ptr::null_mut();
                            let mut num_frames: u32 = 0;
                            let mut flags: u32 = 0;

                            if let Err(e) = unsafe {
                                capture_client.GetBuffer(
                                    &mut data_ptr,
                                    &mut num_frames,
                                    &mut flags,
                                    None,
                                    None,
                                )
                            } {
                                if is_recoverable_wasapi_error(e.code()) {
                                    need_reconnect = true;
                                }
                                break;
                            }

                            let frames = num_frames as usize;
                            let sample_count =
                                if (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0
                                    || data_ptr.is_null()
                                {
                                    let n = (frames * TARGET_CHANNELS).min(stereo_scratch.len());
                                    stereo_scratch[..n].fill(0.0);
                                    n
                                } else {
                                    decode_capture_to_stereo_f32(
                                        data_ptr,
                                        frames,
                                        parsed,
                                        &mut stereo_scratch,
                                    )
                                };

                            if let Err(e) = unsafe { capture_client.ReleaseBuffer(num_frames) } {
                                if is_recoverable_wasapi_error(e.code()) {
                                    need_reconnect = true;
                                    break;
                                }
                            }

                            if sample_count > 0 {
                                resampler.process_interleaved(
                                    &stereo_scratch[..sample_count],
                                    |chunk| {
                                        let _ = prod.push_slice(chunk);
                                    },
                                );
                            }
                        }

                        if need_reconnect {
                            break;
                        }
                    }

                    unsafe {
                        let _ = audio_client.Stop();
                        let _ = CloseHandle(event);
                    }

                    if need_reconnect && !stop_thread.load(Ordering::Acquire) {
                        let delay =
                            RECONNECT_BACKOFF_MS[backoff_idx.min(RECONNECT_BACKOFF_MS.len() - 1)];
                        backoff_idx = (backoff_idx + 1).min(RECONNECT_BACKOFF_MS.len() - 1);
                        sleep_interruptible(&stop_thread, delay);
                    }
                }
            })
            .map_err(|e| {
                AppError::Audio(format!("Falha ao criar thread de captura WASAPI: {e}"))
            })?;

        match init_rx.recv_timeout(Duration::from_secs(3)) {
            Ok(Ok(())) => Ok(WasapiStreamHandle {
                stop,
                reconnect,
                join: Some(join),
            }),
            Ok(Err(err)) => {
                stop.store(true, Ordering::Release);
                let _ = join.join();
                Err(err)
            }
            Err(_) => {
                stop.store(true, Ordering::Release);
                let _ = join.join();
                Err(AppError::Audio(
                    "Tempo esgotado ao inicializar dispositivo de entrada WASAPI.".to_string(),
                ))
            }
        }
    }

    /// Wrapper allowing MTA-activated `IAudioClient` handoff from the COM completion callback
    /// back to the dedicated `COINIT_MULTITHREADED` loopback worker thread.
    struct SendAudioClient(IAudioClient);
    unsafe impl Send for SendAudioClient {}

    /// COM completion handler for `ActivateAudioInterfaceAsync` (WASAPI Process Loopback).
    #[implement(IActivateAudioInterfaceCompletionHandler)]
    struct LoopbackCompletionHandler {
        state: Arc<(Mutex<Option<AppResult<SendAudioClient>>>, Condvar)>,
    }

    impl IActivateAudioInterfaceCompletionHandler_Impl for LoopbackCompletionHandler_Impl {
        fn ActivateCompleted(
            &self,
            activateoperation: Option<&IActivateAudioInterfaceAsyncOperation>,
        ) -> windows::core::Result<()> {
            let outcome = (|| -> AppResult<SendAudioClient> {
                let op = activateoperation.ok_or_else(|| {
                    AppError::Audio(
                        "Operação de ativação Process Loopback retornou nula.".to_string(),
                    )
                })?;

                let mut hr = HRESULT(0);
                let mut iface = None;
                unsafe { op.GetActivateResult(&mut hr, &mut iface) }.map_err(|e| {
                    AppError::Audio(format!(
                        "Falha ao obter resultado do WASAPI Process Loopback: {e}"
                    ))
                })?;
                if hr.is_err() {
                    return Err(AppError::Audio(format!(
                        "Windows rejeitou WASAPI Process Loopback (HRESULT 0x{:08X}). Verifique se está no Windows 10 2004+ / Windows 11.",
                        hr.0 as u32
                    )));
                }
                let unknown = iface.ok_or_else(|| {
                    AppError::Audio(
                        "Interface IAudioClient ausente após ativação de Process Loopback."
                            .to_string(),
                    )
                })?;
                let client = unknown.cast::<IAudioClient>().map_err(|e| {
                    AppError::Audio(format!(
                        "Falha ao converter interface Process Loopback para IAudioClient: {e}"
                    ))
                })?;
                Ok(SendAudioClient(client))
            })();

            let (lock, cvar) = &*self.state;
            if let Ok(mut guard) = lock.lock() {
                *guard = Some(outcome);
                cvar.notify_all();
            }
            Ok(())
        }
    }

    /// Activates an isolated per-process WASAPI Process Loopback `IAudioClient` via
    /// `ActivateAudioInterfaceAsync` + `VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK`.
    fn activate_process_loopback_client(pid: u32) -> AppResult<IAudioClient> {
        let mut activation_params = AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                    TargetProcessId: pid,
                    ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
                },
            },
        };

        // Wrap in ManuallyDrop so Drop never invokes PropVariantClear on our stack struct pointer.
        let raw_pv = win_imp::PROPVARIANT {
            Anonymous: win_imp::PROPVARIANT_0 {
                Anonymous: win_imp::PROPVARIANT_0_0 {
                    vt: 65, // VT_BLOB
                    wReserved1: 0,
                    wReserved2: 0,
                    wReserved3: 0,
                    Anonymous: win_imp::PROPVARIANT_0_0_0 {
                        blob: win_imp::BLOB {
                            cbSize: size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
                            pBlobData: (&mut activation_params as *mut AUDIOCLIENT_ACTIVATION_PARAMS)
                                as *mut u8,
                        },
                    },
                },
            },
        };
        let propvariant = ManuallyDrop::new(unsafe { PROPVARIANT::from_raw(raw_pv) });

        let state: Arc<(Mutex<Option<AppResult<SendAudioClient>>>, Condvar)> =
            Arc::new((Mutex::new(None), Condvar::new()));
        let handler: IActivateAudioInterfaceCompletionHandler = LoopbackCompletionHandler {
            state: Arc::clone(&state),
        }
        .into();

        let _async_op = unsafe {
            ActivateAudioInterfaceAsync(
                VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
                &IAudioClient::IID,
                Some(&*propvariant as *const PROPVARIANT),
                &handler,
            )
        }
        .map_err(|e| {
            AppError::Audio(format!(
                "Falha ao invocar ActivateAudioInterfaceAsync para PID {pid}: {e}"
            ))
        })?;

        let (lock, cvar) = &*state;
        let guard = lock
            .lock()
            .map_err(|_| AppError::LockPoisoned("wasapi_loopback_activation"))?;
        let (mut guard, wait_res) = cvar
            .wait_timeout_while(guard, Duration::from_secs(3), |slot| slot.is_none())
            .map_err(|_| AppError::LockPoisoned("wasapi_loopback_activation"))?;

        if wait_res.timed_out() {
            return Err(AppError::Audio(format!(
                "Tempo esgotado ao ativar captura isolada do processo PID {pid}."
            )));
        }

        let wrapped = guard.take().ok_or_else(|| {
            AppError::Audio("Resultado de ativação Process Loopback ausente.".to_string())
        })??;
        Ok(wrapped.0)
    }

    fn open_process_loopback_stream(
        pid: u32,
    ) -> AppResult<(IAudioClient, IAudioCaptureClient, HANDLE)> {
        let audio_client = activate_process_loopback_client(pid)?;

        // Request canonical 48,000 Hz, 32-bit IEEE Float, stereo directly from Windows
        let wave_format = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_IEEE_FLOAT as u16,
            nChannels: TARGET_CHANNELS as u16,
            nSamplesPerSec: TARGET_SAMPLE_RATE,
            nAvgBytesPerSec: TARGET_SAMPLE_RATE * (TARGET_CHANNELS as u32) * 4,
            nBlockAlign: (TARGET_CHANNELS as u16) * 4,
            wBitsPerSample: 32,
            cbSize: 0,
        };

        unsafe {
            audio_client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                WASAPI_BUFFER_DURATION_HNS,
                0,
                &wave_format,
                None,
            )
        }
        .map_err(|e| {
            AppError::Audio(format!(
                "Falha ao inicializar WASAPI Process Loopback (PID {pid}): {e}"
            ))
        })?;

        let event = unsafe { CreateEventW(None, false, false, None) }.map_err(|e| {
            AppError::Audio(format!("Falha ao criar evento Process Loopback: {e}"))
        })?;
        if let Err(e) = unsafe { audio_client.SetEventHandle(event) } {
            unsafe {
                let _ = CloseHandle(event);
            }
            return Err(AppError::Audio(format!(
                "Falha ao associar evento Process Loopback: {e}"
            )));
        }

        let capture_client: IAudioCaptureClient =
            unsafe { audio_client.GetService() }.map_err(|e| {
                unsafe {
                    let _ = CloseHandle(event);
                }
                AppError::Audio(format!(
                    "Falha ao obter IAudioCaptureClient do Process Loopback: {e}"
                ))
            })?;

        unsafe { audio_client.Start() }.map_err(|e| {
            unsafe {
                let _ = CloseHandle(event);
            }
            AppError::Audio(format!(
                "Falha ao iniciar captura Process Loopback (PID {pid}): {e}"
            ))
        })?;

        Ok((audio_client, capture_client, event))
    }

    /// Spawns a dedicated WASAPI Process Loopback thread capturing isolated audio of `pid`
    /// directly in canonical 48,000 Hz / 32-bit float / stereo without virtual cables,
    /// with automatic recovery after Audiosrv restarts while `pid` remains alive.
    pub fn spawn_wasapi_process_loopback(
        pid: u32,
        mut prod: HeapProd<f32>,
    ) -> AppResult<WasapiStreamHandle> {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = Arc::clone(&stop);
        let reconnect = Arc::new(AtomicBool::new(false));
        let reconnect_thread = Arc::clone(&reconnect);
        let (init_tx, init_rx) = std::sync::mpsc::channel::<AppResult<()>>();

        let join = thread::Builder::new()
            .name(format!("opensound-loopback-{pid}"))
            .spawn(move || {
                let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) };
                let _com = match ComGuard::new() {
                    Ok(c) => c,
                    Err(err) => {
                        let _ = init_tx.send(Err(err));
                        return;
                    }
                };

                let silent_scratch = [0.0_f32; 2048 * TARGET_CHANNELS];
                let mut first_attempt = true;
                let mut backoff_idx = 0usize;

                while !stop_thread.load(Ordering::Acquire) {
                    reconnect_thread.store(false, Ordering::Release);
                    let (audio_client, capture_client, event) =
                        match open_process_loopback_stream(pid) {
                            Ok(res) => {
                                if first_attempt {
                                    let _ = init_tx.send(Ok(()));
                                    first_attempt = false;
                                }
                                backoff_idx = 0;
                                res
                            }
                            Err(err) => {
                                if first_attempt {
                                    let _ = init_tx.send(Err(err));
                                    return;
                                }
                                if !is_process_alive(pid) {
                                    break;
                                }
                                let delay = RECONNECT_BACKOFF_MS
                                    [backoff_idx.min(RECONNECT_BACKOFF_MS.len() - 1)];
                                backoff_idx = (backoff_idx + 1).min(RECONNECT_BACKOFF_MS.len() - 1);
                                sleep_interruptible(&stop_thread, delay);
                                continue;
                            }
                        };

                    let mut need_reconnect = false;
                    while !stop_thread.load(Ordering::Acquire) {
                        if reconnect_thread.swap(false, Ordering::AcqRel) {
                            need_reconnect = true;
                            break;
                        }
                        let wait = unsafe { WaitForSingleObject(event, WAIT_TIMEOUT_MS) };
                        if stop_thread.load(Ordering::Acquire) {
                            break;
                        }
                        if reconnect_thread.swap(false, Ordering::AcqRel) {
                            need_reconnect = true;
                            break;
                        }
                        if wait != WAIT_OBJECT_0 {
                            continue;
                        }

                        loop {
                            let packet_len = match unsafe { capture_client.GetNextPacketSize() } {
                                Ok(n) => n,
                                Err(e) => {
                                    if is_recoverable_wasapi_error(e.code()) {
                                        need_reconnect = true;
                                    } else {
                                        stop_thread.store(true, Ordering::Release);
                                    }
                                    break;
                                }
                            };
                            if packet_len == 0 {
                                break;
                            }

                            let mut data_ptr: *mut u8 = ptr::null_mut();
                            let mut num_frames: u32 = 0;
                            let mut flags: u32 = 0;

                            if let Err(e) = unsafe {
                                capture_client.GetBuffer(
                                    &mut data_ptr,
                                    &mut num_frames,
                                    &mut flags,
                                    None,
                                    None,
                                )
                            } {
                                if is_recoverable_wasapi_error(e.code()) {
                                    need_reconnect = true;
                                }
                                break;
                            }

                            let sample_count = (num_frames as usize) * TARGET_CHANNELS;
                            if (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0
                                || data_ptr.is_null()
                            {
                                let mut rem = sample_count;
                                while rem > 0 {
                                    let n = rem.min(silent_scratch.len());
                                    let _ = prod.push_slice(&silent_scratch[..n]);
                                    rem -= n;
                                }
                            } else {
                                let slice = unsafe {
                                    std::slice::from_raw_parts(
                                        data_ptr as *const f32,
                                        sample_count,
                                    )
                                };
                                let _ = prod.push_slice(slice);
                            }

                            if let Err(e) = unsafe { capture_client.ReleaseBuffer(num_frames) } {
                                if is_recoverable_wasapi_error(e.code()) {
                                    need_reconnect = true;
                                    break;
                                }
                            }
                        }

                        if need_reconnect {
                            break;
                        }
                    }

                    unsafe {
                        let _ = audio_client.Stop();
                        let _ = CloseHandle(event);
                    }

                    if need_reconnect && !stop_thread.load(Ordering::Acquire) {
                        if !is_process_alive(pid) {
                            break;
                        }
                        let delay =
                            RECONNECT_BACKOFF_MS[backoff_idx.min(RECONNECT_BACKOFF_MS.len() - 1)];
                        backoff_idx = (backoff_idx + 1).min(RECONNECT_BACKOFF_MS.len() - 1);
                        sleep_interruptible(&stop_thread, delay);
                    }
                }
            })
            .map_err(|e| {
                AppError::Audio(format!("Falha ao criar thread Process Loopback: {e}"))
            })?;

        match init_rx.recv_timeout(Duration::from_secs(4)) {
            Ok(Ok(())) => Ok(WasapiStreamHandle {
                stop,
                reconnect,
                join: Some(join),
            }),
            Ok(Err(err)) => {
                stop.store(true, Ordering::Release);
                let _ = join.join();
                Err(err)
            }
            Err(_) => {
                stop.store(true, Ordering::Release);
                let _ = join.join();
                Err(AppError::Audio(format!(
                    "Tempo esgotado ao iniciar captura isolada do aplicativo (PID {pid})."
                )))
            }
        }
    }

    struct RenderStreamResources {
        audio_client: IAudioClient,
        render_client: IAudioRenderClient,
        event: HANDLE,
        buffer_frames: u32,
        parsed: ParsedWaveFormat,
        resampler: StreamingStereoResampler,
        resolved_id: String,
        resolved_name: String,
    }

    fn open_render_stream(device_id: Option<&str>) -> AppResult<RenderStreamResources> {
        let enumerator: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.map_err(|e| {
                AppError::Audio(format!("Falha ao criar IMMDeviceEnumerator: {e}"))
            })?;
        let device = resolve_device_by_id_or_name(&enumerator, eRender, device_id)?;
        let resolved_id = get_device_id(&device)?;
        let resolved_name = get_device_friendly_name(&device);

        let audio_client: IAudioClient =
            unsafe { device.Activate(CLSCTX_ALL, None) }.map_err(|e| {
                AppError::Audio(format!("Falha ao ativar saída '{resolved_name}': {e}"))
            })?;

        let mix_format_ptr = unsafe { audio_client.GetMixFormat() }.map_err(|e| {
            AppError::Audio(format!(
                "Falha ao ler MixFormat de '{resolved_name}': {e}"
            ))
        })?;
        let parsed = parse_wave_format(mix_format_ptr);
        let init_res = unsafe {
            audio_client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                WASAPI_BUFFER_DURATION_HNS,
                0,
                mix_format_ptr,
                None,
            )
        };
        unsafe {
            CoTaskMemFree(Some(mix_format_ptr as *const c_void));
        }
        let parsed = parsed?;
        init_res.map_err(|e| {
            AppError::Audio(format!(
                "Falha ao inicializar WASAPI Render em '{resolved_name}': {e}"
            ))
        })?;

        let buffer_frames = unsafe { audio_client.GetBufferSize() }.map_err(|e| {
            AppError::Audio(format!(
                "Falha ao consultar tamanho do buffer de '{resolved_name}': {e}"
            ))
        })?;

        let event = unsafe { CreateEventW(None, false, false, None) }.map_err(|e| {
            AppError::Audio(format!("Falha ao criar evento WASAPI Render: {e}"))
        })?;
        if let Err(e) = unsafe { audio_client.SetEventHandle(event) } {
            unsafe {
                let _ = CloseHandle(event);
            }
            return Err(AppError::Audio(format!(
                "Falha ao associar evento WASAPI Render: {e}"
            )));
        }

        let render_client: IAudioRenderClient =
            unsafe { audio_client.GetService() }.map_err(|e| {
                unsafe {
                    let _ = CloseHandle(event);
                }
                AppError::Audio(format!(
                    "Falha ao obter IAudioRenderClient de '{resolved_name}': {e}"
                ))
            })?;

        let resampler = StreamingStereoResampler::new(TARGET_SAMPLE_RATE, parsed.sample_rate)?;

        // Pre-fill initial buffer with silence so Start() begins cleanly without pop
        if let Ok(buf_ptr) = unsafe { render_client.GetBuffer(buffer_frames) } {
            let zeros = vec![0.0_f32; (buffer_frames as usize) * TARGET_CHANNELS];
            encode_stereo_f32_to_render(&zeros, buffer_frames as usize, parsed, buf_ptr);
            let _ = unsafe { render_client.ReleaseBuffer(buffer_frames, 0) };
        }

        unsafe { audio_client.Start() }.map_err(|e| {
            unsafe {
                let _ = CloseHandle(event);
            }
            AppError::Audio(format!(
                "Falha ao iniciar saída WASAPI '{resolved_name}': {e}"
            ))
        })?;

        Ok(RenderStreamResources {
            audio_client,
            render_client,
            event,
            buffer_frames,
            parsed,
            resampler,
            resolved_id,
            resolved_name,
        })
    }

    /// Spawns a dedicated WASAPI Render thread for a Master Bus (`A1..B2` / `DJ-CUE`),
    /// consuming 48 kHz stereo f32 from `cons`, resampling via `rubato` when hardware runs
    /// at another rate, and auto-reconnecting cleanly on `AUDCLNT_E_DEVICE_INVALIDATED`,
    /// `AUDCLNT_E_SERVICE_NOT_RUNNING`, and `AUDCLNT_E_ENDPOINT_CREATE_FAILED`.
    pub fn spawn_wasapi_render(
        bus_label: &'static str,
        device_id: Option<String>,
        mut cons: HeapCons<f32>,
    ) -> AppResult<(WasapiStreamHandle, String, String)> {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = Arc::clone(&stop);
        let reconnect = Arc::new(AtomicBool::new(false));
        let reconnect_thread = Arc::clone(&reconnect);
        let (init_tx, init_rx) = std::sync::mpsc::channel::<AppResult<(String, String)>>();

        let join = thread::Builder::new()
            .name(format!("opensound-render-{bus_label}"))
            .spawn(move || {
                let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) };
                let _com = match ComGuard::new() {
                    Ok(c) => c,
                    Err(err) => {
                        let _ = init_tx.send(Err(err));
                        return;
                    }
                };

                // Pre-allocated scratch buffers (ZERO heap allocations inside render loop)
                let mut pull_48k = [0.0_f32; 512 * TARGET_CHANNELS];
                let mut resampled_fifo = vec![0.0_f32; 16_384 * TARGET_CHANNELS];
                let mut render_stereo = vec![0.0_f32; 8_192 * TARGET_CHANNELS];
                let mut first_attempt = true;
                let mut backoff_idx = 0usize;

                while !stop_thread.load(Ordering::Acquire) {
                    reconnect_thread.store(false, Ordering::Release);
                    let resources = match open_render_stream(device_id.as_deref()) {
                        Ok(res) => {
                            if first_attempt {
                                let _ =
                                    init_tx.send(Ok((res.resolved_id.clone(), res.resolved_name.clone())));
                                first_attempt = false;
                            }
                            backoff_idx = 0;
                            res
                        }
                        Err(err) => {
                            if first_attempt {
                                let _ = init_tx.send(Err(err));
                                return;
                            }
                            let delay = RECONNECT_BACKOFF_MS
                                [backoff_idx.min(RECONNECT_BACKOFF_MS.len() - 1)];
                            backoff_idx = (backoff_idx + 1).min(RECONNECT_BACKOFF_MS.len() - 1);
                            sleep_interruptible(&stop_thread, delay);
                            continue;
                        }
                    };

                    let RenderStreamResources {
                        audio_client,
                        render_client,
                        event,
                        buffer_frames,
                        parsed,
                        mut resampler,
                        ..
                    } = resources;

                    let needed_cap = (buffer_frames as usize + 512) * TARGET_CHANNELS;
                    if render_stereo.len() < needed_cap {
                        render_stereo.resize(needed_cap, 0.0);
                    }
                    let mut fifo_len = 0usize;

                    // Drain stale backlog accumulated while Audiosrv was restarting
                    let occ_on_open = cons.occupied_len();
                    if occ_on_open > DRIFT_TARGET_SAMPLES {
                        let skip = (occ_on_open - DRIFT_TARGET_SAMPLES) & !1;
                        let _ = cons.skip(skip);
                    }

                    let mut need_reconnect = false;
                    while !stop_thread.load(Ordering::Acquire) {
                        if reconnect_thread.swap(false, Ordering::AcqRel) {
                            need_reconnect = true;
                            break;
                        }
                        let _ = unsafe { WaitForSingleObject(event, WAIT_TIMEOUT_MS) };
                        if stop_thread.load(Ordering::Acquire) {
                            break;
                        }
                        if reconnect_thread.swap(false, Ordering::AcqRel) {
                            need_reconnect = true;
                            break;
                        }

                        let padding = match unsafe { audio_client.GetCurrentPadding() } {
                            Ok(p) => p,
                            Err(e) => {
                                if is_recoverable_wasapi_error(e.code()) {
                                    need_reconnect = true;
                                } else {
                                    stop_thread.store(true, Ordering::Release);
                                }
                                break;
                            }
                        };
                        let frames_avail = buffer_frames.saturating_sub(padding) as usize;
                        if frames_avail == 0 {
                            continue;
                        }

                        // Keep latency bounded if crystal clocks between mixer and DAC drift slightly
                        let occ = cons.occupied_len();
                        if occ > DRIFT_HIGH_WATER_SAMPLES {
                            let skip = (occ - DRIFT_TARGET_SAMPLES) & !1;
                            let _ = cons.skip(skip);
                        }

                        let needed_samples =
                            (frames_avail * TARGET_CHANNELS).min(render_stereo.len());

                        if resampler.is_passthrough() {
                            let popped = cons.pop_slice(&mut render_stereo[..needed_samples]);
                            if popped < needed_samples {
                                render_stereo[popped..needed_samples].fill(0.0);
                            }
                        } else {
                            while fifo_len < needed_samples {
                                let popped = cons.pop_slice(&mut pull_48k);
                                if popped == 0 {
                                    break;
                                }
                                let aligned = popped & !1;
                                resampler.process_interleaved(&pull_48k[..aligned], |chunk| {
                                    let space = resampled_fifo.len().saturating_sub(fifo_len);
                                    let take = chunk.len().min(space);
                                    resampled_fifo[fifo_len..fifo_len + take]
                                        .copy_from_slice(&chunk[..take]);
                                    fifo_len += take;
                                });
                            }

                            let avail = fifo_len.min(needed_samples);
                            render_stereo[..avail].copy_from_slice(&resampled_fifo[..avail]);
                            if avail < needed_samples {
                                render_stereo[avail..needed_samples].fill(0.0);
                            }
                            if avail > 0 {
                                let rem = fifo_len - avail;
                                if rem > 0 {
                                    resampled_fifo.copy_within(avail..fifo_len, 0);
                                }
                                fifo_len = rem;
                            }
                        }

                        match unsafe { render_client.GetBuffer(frames_avail as u32) } {
                            Ok(buf_ptr) => {
                                encode_stereo_f32_to_render(
                                    &render_stereo[..needed_samples],
                                    frames_avail,
                                    parsed,
                                    buf_ptr,
                                );
                                if let Err(e) =
                                    unsafe { render_client.ReleaseBuffer(frames_avail as u32, 0) }
                                {
                                    if is_recoverable_wasapi_error(e.code()) {
                                        need_reconnect = true;
                                        break;
                                    }
                                }
                            }
                            Err(e) => {
                                if is_recoverable_wasapi_error(e.code()) {
                                    need_reconnect = true;
                                    break;
                                }
                            }
                        }
                    }

                    unsafe {
                        let _ = audio_client.Stop();
                        let _ = CloseHandle(event);
                    }

                    if need_reconnect && !stop_thread.load(Ordering::Acquire) {
                        let delay =
                            RECONNECT_BACKOFF_MS[backoff_idx.min(RECONNECT_BACKOFF_MS.len() - 1)];
                        backoff_idx = (backoff_idx + 1).min(RECONNECT_BACKOFF_MS.len() - 1);
                        sleep_interruptible(&stop_thread, delay);
                    }
                }
            })
            .map_err(|e| {
                AppError::Audio(format!("Falha ao criar thread de saída WASAPI ({bus_label}): {e}"))
            })?;

        match init_rx.recv_timeout(Duration::from_secs(3)) {
            Ok(Ok((resolved_id, resolved_name))) => Ok((
                WasapiStreamHandle {
                    stop,
                    reconnect,
                    join: Some(join),
                },
                resolved_id,
                resolved_name,
            )),
            Ok(Err(err)) => {
                stop.store(true, Ordering::Release);
                let _ = join.join();
                Err(err)
            }
            Err(_) => {
                stop.store(true, Ordering::Release);
                let _ = join.join();
                Err(AppError::Audio(format!(
                    "Tempo esgotado ao inicializar saída WASAPI ({bus_label})."
                )))
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod win_impl {
    use super::*;
    use std::time::Duration;

    pub fn list_mixer_devices() -> AppResult<MixerDevicesSnapshot> {
        Ok(MixerDevicesSnapshot {
            capture_devices: Vec::new(),
            render_devices: Vec::new(),
            virtual_cable: VirtualCableStatus {
                detected: false,
                detected_devices: Vec::new(),
                recommended_url: VB_CABLE_OFFICIAL_URL.to_string(),
            },
        })
    }

    pub fn list_audio_sessions() -> AppResult<Vec<AudioAppSession>> {
        Ok(Vec::new())
    }

    pub fn probe_microphone_capture<F>(
        _device_id: &str,
        _max_duration: Duration,
        _check_ready: F,
    ) -> AppResult<u64>
    where
        F: Fn() -> bool,
    {
        Err(AppError::Audio(
            "Captura WASAPI disponível apenas no Windows.".to_string(),
        ))
    }

    pub fn spawn_wasapi_capture(
        _device_id: String,
        _prod: HeapProd<f32>,
    ) -> AppResult<WasapiStreamHandle> {
        Err(AppError::Audio(
            "Captura WASAPI disponível apenas no Windows.".to_string(),
        ))
    }

    pub fn spawn_wasapi_process_loopback(
        _pid: u32,
        _prod: HeapProd<f32>,
    ) -> AppResult<WasapiStreamHandle> {
        Err(AppError::Audio(
            "WASAPI Process Loopback disponível apenas no Windows 10/11.".to_string(),
        ))
    }

    pub fn spawn_wasapi_render(
        _bus_label: &'static str,
        _device_id: Option<String>,
        _cons: HeapCons<f32>,
    ) -> AppResult<(WasapiStreamHandle, String, String)> {
        Err(AppError::Audio(
            "Saída WASAPI disponível apenas no Windows.".to_string(),
        ))
    }
}

pub use win_impl::{
    list_audio_sessions, list_mixer_devices, probe_microphone_capture, spawn_wasapi_capture,
    spawn_wasapi_process_loopback, spawn_wasapi_render,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_common_virtual_audio_cable_names() {
        assert!(is_virtual_audio_device_name("CABLE Input (VB-Audio Virtual Cable)"));
        assert!(is_virtual_audio_device_name("CABLE Output (VB-Audio Virtual Cable)"));
        assert!(is_virtual_audio_device_name("VoiceMeeter Input (VB-Audio VoiceMeeter VAIO)"));
        assert!(is_virtual_audio_device_name("Line 1 (Virtual Audio Cable)"));
        assert!(!is_virtual_audio_device_name("Speakers (Realtek High Definition Audio)"));
        assert!(!is_virtual_audio_device_name("Headset Earphone (HyperX Cloud II)"));
    }

    #[test]
    fn virtual_cable_status_reports_detected_when_vb_cable_present() {
        let render = vec![
            MixerDeviceInfo {
                id: "1".into(),
                name: "Speakers (Realtek)".into(),
                is_default: true,
                is_virtual: false,
            },
            MixerDeviceInfo {
                id: "2".into(),
                name: "CABLE Input (VB-Audio Virtual Cable)".into(),
                is_default: false,
                is_virtual: true,
            },
        ];
        let status = build_virtual_cable_status(&render, &[]);
        assert!(status.detected);
        assert_eq!(status.detected_devices.len(), 1);
        assert_eq!(status.recommended_url, VB_CABLE_OFFICIAL_URL);
    }
}
