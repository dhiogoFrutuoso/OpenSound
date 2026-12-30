use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::audio::dsp::{TARGET_CHANNELS, TARGET_SAMPLE_RATE};
use crate::error::{AppError, AppResult};
use crate::models::ApoInjectionMode;

/// Must match `src-apo/shared_mem.hpp` byte-for-byte.
pub const SHARED_MEM_MAGIC: u32 = 0x4F53_4150; // "OSAP"
pub const SHARED_MEM_VERSION: u32 = 2;
pub const RING_CAPACITY_FRAMES: usize = 16_384;
pub const RING_FRAME_MASK: u64 = (RING_CAPACITY_FRAMES as u64) - 1;
pub const RING_CAPACITY_SAMPLES: usize = RING_CAPACITY_FRAMES * TARGET_CHANNELS;
pub const APO_ACTIVE_WINDOW_MS: u64 = 1_500;

/// Returns `%ProgramData%\OpenSound` (`C:\ProgramData\OpenSound`).
pub fn program_data_opensound_dir() -> PathBuf {
    let base = std::env::var("ProgramData")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("C:\\ProgramData"));
    base.join("OpenSound")
}

/// Returns `C:\ProgramData\OpenSound\apo_bridge.shm`.
pub fn apo_shm_file_path() -> PathBuf {
    program_data_opensound_dir().join("apo_bridge.shm")
}

/// Exact `#[repr(C, align(64))]` mirror of `opensound::apo::OpenSoundApoSharedMem`.
#[repr(C, align(64))]
pub struct OpenSoundApoSharedMem {
    pub magic: u32,
    pub version: u32,
    pub app_heartbeat_ms: AtomicU64,
    pub mode: AtomicU32,
    pub sample_rate: AtomicU32,
    pub channels: AtomicU32,
    pub ring_capacity_frames: u32,
    pub write_pos: AtomicU64,
    pub read_pos: AtomicU64,
    pub apo_heartbeat_ms: AtomicU64,
    pub apo_frames_processed: AtomicU64,
    pub apo_mic_sample_rate: AtomicU32,
    pub apo_mic_channels: AtomicU32,
    pub reserved: [u64; 7],
    pub ring_samples: [f32; RING_CAPACITY_SAMPLES],
}

pub const SHARED_MEM_BYTE_SIZE: usize = std::mem::size_of::<OpenSoundApoSharedMem>();

#[inline]
pub fn mode_to_raw(mode: ApoInjectionMode) -> u32 {
    match mode {
        ApoInjectionMode::PassThrough => 0,
        ApoInjectionMode::MixAdditive => 1,
        ApoInjectionMode::ReplaceWithBus => 2,
    }
}

#[cfg(target_os = "windows")]
mod win_shm {
    use super::*;

    use std::fs;
    use std::ptr;

    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, GetFileSizeEx, SetEndOfFile, SetFilePointerEx, FILE_ATTRIBUTE_NORMAL,
        FILE_BEGIN, FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_SHARE_DELETE, FILE_SHARE_READ,
        FILE_SHARE_WRITE, OPEN_ALWAYS,
    };
    use windows::Win32::System::Memory::{
        CreateFileMappingW, MapViewOfFile, UnmapViewOfFile, FILE_MAP_ALL_ACCESS,
        MEMORY_MAPPED_VIEW_ADDRESS, PAGE_READWRITE,
    };
    use windows::Win32::System::SystemInformation::GetTickCount64;

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn monotonic_ms() -> u64 {
        unsafe { GetTickCount64() }
    }

    pub struct SharedMemMapping {
        handle: HANDLE,
        view: MEMORY_MAPPED_VIEW_ADDRESS,
        ptr: *mut OpenSoundApoSharedMem,
        file_path: PathBuf,
    }

    // Safety: the underlying Windows file-backed shared-memory view lives for the entire lifetime
    // of `SharedMemMapping` and all cross-thread/cross-process accesses use atomics or SPMC ordering.
    unsafe impl Send for SharedMemMapping {}
    unsafe impl Sync for SharedMemMapping {}

    impl SharedMemMapping {
        /// Opens or pre-allocates `C:\ProgramData\OpenSound\apo_bridge.shm` and creates an
        /// anonymous `CreateFileMappingW` over it so Session 0 (`audiodg.exe`) and Session 1
        /// (`OpenSound.exe`) share the exact same physical memory pages without `SeCreateGlobalPrivilege`.
        pub fn open_or_create(reset_header_if_invalid: bool) -> AppResult<Self> {
            let file_path = apo_shm_file_path();
            if let Some(parent) = file_path.parent() {
                let _ = fs::create_dir_all(parent);
            }

            let path_w = to_wide(&file_path.to_string_lossy());
            let file_handle = unsafe {
                CreateFileW(
                    PCWSTR(path_w.as_ptr()),
                    (FILE_GENERIC_READ | FILE_GENERIC_WRITE).0,
                    FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                    None,
                    OPEN_ALWAYS,
                    FILE_ATTRIBUTE_NORMAL,
                    HANDLE::default(),
                )
            }
            .map_err(|e| {
                AppError::Audio(format!(
                    "Falha ao abrir memória compartilhada '{}': {e}",
                    file_path.display()
                ))
            })?;

            if file_handle == INVALID_HANDLE_VALUE || file_handle.is_invalid() {
                return Err(AppError::Audio(format!(
                    "Handle inválido ao abrir '{}'.",
                    file_path.display()
                )));
            }

            let target_size = SHARED_MEM_BYTE_SIZE as i64;
            let mut cur_size = 0i64;
            let size_ok = unsafe { GetFileSizeEx(file_handle, &mut cur_size) }.is_ok();
            if !size_ok || cur_size < target_size {
                let mut new_pos = 0i64;
                let seek_res = unsafe {
                    SetFilePointerEx(file_handle, target_size, Some(&mut new_pos), FILE_BEGIN)
                };
                let eof_res = if seek_res.is_ok() {
                    unsafe { SetEndOfFile(file_handle) }
                } else {
                    seek_res
                };
                if let Err(e) = eof_res {
                    unsafe {
                        let _ = CloseHandle(file_handle);
                    }
                    return Err(AppError::Audio(format!(
                        "Falha ao pré-alocar '{}' ({} bytes): {e}",
                        file_path.display(),
                        SHARED_MEM_BYTE_SIZE
                    )));
                }
            }

            let size_high = ((SHARED_MEM_BYTE_SIZE as u64) >> 32) as u32;
            let size_low = (SHARED_MEM_BYTE_SIZE as u64 & 0xFFFF_FFFF) as u32;

            let mapping_res = unsafe {
                CreateFileMappingW(
                    file_handle,
                    None,
                    PAGE_READWRITE,
                    size_high,
                    size_low,
                    PCWSTR::null(),
                )
            };
            unsafe {
                let _ = CloseHandle(file_handle);
            }

            let handle = mapping_res.map_err(|e| {
                AppError::Audio(format!(
                    "Falha ao criar CreateFileMappingW sobre '{}': {e}",
                    file_path.display()
                ))
            })?;

            let view =
                unsafe { MapViewOfFile(handle, FILE_MAP_ALL_ACCESS, 0, 0, SHARED_MEM_BYTE_SIZE) };
            if view.Value.is_null() {
                unsafe {
                    let _ = CloseHandle(handle);
                }
                return Err(AppError::Audio(format!(
                    "Falha ao mapear visão de memória sobre '{}'.",
                    file_path.display()
                )));
            }

            let ptr = view.Value as *mut OpenSoundApoSharedMem;
            if reset_header_if_invalid {
                unsafe {
                    let already_valid = (*ptr).magic == SHARED_MEM_MAGIC
                        && (*ptr).version == SHARED_MEM_VERSION
                        && (*ptr).ring_capacity_frames == RING_CAPACITY_FRAMES as u32;
                    if already_valid {
                        // Preserve live APO counters (apo_heartbeat_ms, apo_frames_processed, format)
                        (*ptr)
                            .sample_rate
                            .store(TARGET_SAMPLE_RATE, Ordering::Release);
                        (*ptr)
                            .channels
                            .store(TARGET_CHANNELS as u32, Ordering::Release);
                        (*ptr).mode.store(0, Ordering::Release);
                        (*ptr)
                            .app_heartbeat_ms
                            .store(monotonic_ms(), Ordering::Release);
                    } else {
                        ptr::write_bytes(ptr, 0, 1);
                        (*ptr)
                            .sample_rate
                            .store(TARGET_SAMPLE_RATE, Ordering::Release);
                        (*ptr)
                            .channels
                            .store(TARGET_CHANNELS as u32, Ordering::Release);
                        (*ptr).ring_capacity_frames = RING_CAPACITY_FRAMES as u32;
                        (*ptr).mode.store(0, Ordering::Release);
                        (*ptr).write_pos.store(0, Ordering::Release);
                        (*ptr).read_pos.store(0, Ordering::Release);
                        (*ptr).apo_heartbeat_ms.store(0, Ordering::Release);
                        (*ptr).apo_frames_processed.store(0, Ordering::Release);
                        (*ptr).apo_mic_sample_rate.store(0, Ordering::Release);
                        (*ptr).apo_mic_channels.store(0, Ordering::Release);
                        (*ptr)
                            .app_heartbeat_ms
                            .store(monotonic_ms(), Ordering::Release);
                        std::sync::atomic::fence(Ordering::Release);
                        (*ptr).version = SHARED_MEM_VERSION;
                        (*ptr).magic = SHARED_MEM_MAGIC;
                    }
                }
            }

            Ok(Self {
                handle,
                view,
                ptr,
                file_path,
            })
        }

        #[inline]
        pub fn shm(&self) -> &OpenSoundApoSharedMem {
            unsafe { &*self.ptr }
        }

        #[inline]
        pub fn as_mut_ptr(&self) -> *mut OpenSoundApoSharedMem {
            self.ptr
        }

        pub fn file_path(&self) -> &PathBuf {
            &self.file_path
        }

        pub fn clear_app_heartbeat_on_exit(&self) {
            let shm = self.shm();
            shm.mode.store(0, Ordering::Release);
            shm.app_heartbeat_ms.store(0, Ordering::Release);
        }
    }

    impl Drop for SharedMemMapping {
        fn drop(&mut self) {
            unsafe {
                if !self.view.Value.is_null() {
                    let _ = UnmapViewOfFile(self.view);
                }
                if !self.handle.is_invalid() {
                    let _ = CloseHandle(self.handle);
                }
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod win_shm {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    pub fn monotonic_ms() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }

    pub struct SharedMemMapping {
        boxed: Box<OpenSoundApoSharedMem>,
        file_path: PathBuf,
    }

    impl SharedMemMapping {
        pub fn open_or_create(_reset_header_if_invalid: bool) -> AppResult<Self> {
            let boxed = Box::new(OpenSoundApoSharedMem {
                magic: SHARED_MEM_MAGIC,
                version: SHARED_MEM_VERSION,
                app_heartbeat_ms: AtomicU64::new(monotonic_ms()),
                mode: AtomicU32::new(0),
                sample_rate: AtomicU32::new(TARGET_SAMPLE_RATE),
                channels: AtomicU32::new(TARGET_CHANNELS as u32),
                ring_capacity_frames: RING_CAPACITY_FRAMES as u32,
                write_pos: AtomicU64::new(0),
                read_pos: AtomicU64::new(0),
                apo_heartbeat_ms: AtomicU64::new(0),
                apo_frames_processed: AtomicU64::new(0),
                apo_mic_sample_rate: AtomicU32::new(0),
                apo_mic_channels: AtomicU32::new(0),
                reserved: [0; 7],
                ring_samples: [0.0; RING_CAPACITY_SAMPLES],
            });
            Ok(Self {
                boxed,
                file_path: apo_shm_file_path(),
            })
        }

        #[inline]
        pub fn shm(&self) -> &OpenSoundApoSharedMem {
            &self.boxed
        }

        #[inline]
        pub fn as_mut_ptr(&self) -> *mut OpenSoundApoSharedMem {
            self.boxed.as_ref() as *const OpenSoundApoSharedMem as *mut OpenSoundApoSharedMem
        }

        pub fn file_path(&self) -> &PathBuf {
            &self.file_path
        }

        pub fn clear_app_heartbeat_on_exit(&self) {
            self.boxed.mode.store(0, Ordering::Release);
            self.boxed.app_heartbeat_ms.store(0, Ordering::Release);
        }
    }
}

/// Read-only / lightweight handle to inspect live APO counters (used by elevated self-test).
pub fn read_shm_live_counters() -> AppResult<(u64, u64, u32, u32)> {
    let mapping = win_shm::SharedMemMapping::open_or_create(false)?;
    let shm = mapping.shm();
    if shm.magic != SHARED_MEM_MAGIC || shm.version != SHARED_MEM_VERSION {
        return Ok((0, 0, 0, 0));
    }
    Ok((
        shm.apo_heartbeat_ms.load(Ordering::Acquire),
        shm.apo_frames_processed.load(Ordering::Acquire),
        shm.apo_mic_sample_rate.load(Ordering::Relaxed),
        shm.apo_mic_channels.load(Ordering::Relaxed),
    ))
}

/// Ensures `C:\ProgramData\OpenSound\apo_bridge.shm` is created and initialized with a valid v2 header.
pub fn ensure_shm_file_initialized() -> AppResult<PathBuf> {
    let mapping = win_shm::SharedMemMapping::open_or_create(true)?;
    Ok(mapping.file_path().clone())
}

/// Lock-free producer & heartbeat bridge feeding Bus `B1` audio directly into `OpenSoundAPO.dll`.
pub struct ApoSharedBridge {
    mapping: Arc<win_shm::SharedMemMapping>,
    stop_flag: Arc<AtomicBool>,
    heartbeat_thread: Option<JoinHandle<()>>,
}

/// Lightweight real-time handle cloned into `MixerRealtimeKernel` (zero locks, zero heap allocs).
#[derive(Clone)]
pub struct ApoRealtimeSink {
    mapping: Arc<win_shm::SharedMemMapping>,
}

impl ApoRealtimeSink {
    /// Pushes an interleaved 48 kHz f32 stereo block into the APO file-backed SPMC ring buffer.
    /// Strictly lock-free and wait-free; called directly from the real-time mixer DSP thread.
    #[inline]
    pub fn push_stereo_block(&self, interleaved_48k: &[f32]) {
        let shm = self.mapping.shm();
        if shm.mode.load(Ordering::Relaxed) == 0 {
            return;
        }
        let frames = interleaved_48k.len() / TARGET_CHANNELS;
        if frames == 0 {
            return;
        }

        let mut wpos = shm.write_pos.load(Ordering::Relaxed);
        let samples_ptr = unsafe { (*self.mapping.as_mut_ptr()).ring_samples.as_mut_ptr() };

        for f in 0..frames {
            let slot = ((wpos & RING_FRAME_MASK) as usize) * TARGET_CHANNELS;
            let src = f * TARGET_CHANNELS;
            unsafe {
                *samples_ptr.add(slot) = interleaved_48k[src];
                *samples_ptr.add(slot + 1) = interleaved_48k[src + 1];
            }
            wpos = wpos.wrapping_add(1);
        }

        shm.write_pos.store(wpos, Ordering::Release);
    }
}

#[derive(Debug, Clone, Default)]
pub struct ApoBridgeTelemetry {
    pub shared_mem_ready: bool,
    pub shared_mem_path: String,
    pub apo_flowing: bool,
    pub app_heartbeat_ms: u64,
    pub apo_heartbeat_ms: u64,
    pub frames_processed: u64,
    pub mic_sample_rate: u32,
    pub mic_channels: u32,
}

impl ApoSharedBridge {
    pub fn start() -> AppResult<Self> {
        let mapping = Arc::new(win_shm::SharedMemMapping::open_or_create(true)?);
        let stop_flag = Arc::new(AtomicBool::new(false));

        let hb_mapping = Arc::clone(&mapping);
        let hb_stop = Arc::clone(&stop_flag);
        let heartbeat_thread = thread::Builder::new()
            .name("opensound-apo-heartbeat".to_string())
            .spawn(move || {
                while !hb_stop.load(Ordering::Acquire) {
                    hb_mapping
                        .shm()
                        .app_heartbeat_ms
                        .store(win_shm::monotonic_ms(), Ordering::Release);
                    thread::sleep(Duration::from_millis(100));
                }
                hb_mapping.clear_app_heartbeat_on_exit();
            })
            .map_err(|e| {
                AppError::Audio(format!("Falha ao iniciar heartbeat do APO: {e}"))
            })?;

        Ok(Self {
            mapping,
            stop_flag,
            heartbeat_thread: Some(heartbeat_thread),
        })
    }

    pub fn realtime_sink(&self) -> ApoRealtimeSink {
        ApoRealtimeSink {
            mapping: Arc::clone(&self.mapping),
        }
    }

    pub fn set_mode(&self, mode: ApoInjectionMode) {
        let shm = self.mapping.shm();
        let raw = mode_to_raw(mode);
        shm.mode.store(raw, Ordering::Release);
    }

    pub fn telemetry(&self) -> ApoBridgeTelemetry {
        let shm = self.mapping.shm();
        let now = win_shm::monotonic_ms();
        let apo_hb = shm.apo_heartbeat_ms.load(Ordering::Acquire);
        let frames = shm.apo_frames_processed.load(Ordering::Acquire);
        let apo_flowing = apo_hb > 0 && now.saturating_sub(apo_hb) <= APO_ACTIVE_WINDOW_MS;
        ApoBridgeTelemetry {
            shared_mem_ready: shm.magic == SHARED_MEM_MAGIC && shm.version == SHARED_MEM_VERSION,
            shared_mem_path: self.mapping.file_path().to_string_lossy().to_string(),
            apo_flowing,
            app_heartbeat_ms: shm.app_heartbeat_ms.load(Ordering::Relaxed),
            apo_heartbeat_ms: apo_hb,
            frames_processed: frames,
            mic_sample_rate: shm.apo_mic_sample_rate.load(Ordering::Relaxed),
            mic_channels: shm.apo_mic_channels.load(Ordering::Relaxed),
        }
    }
}

impl Drop for ApoSharedBridge {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        self.mapping.clear_app_heartbeat_on_exit();
        if let Some(handle) = self.heartbeat_thread.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[test]
    fn shared_memory_header_matches_cpp_abi_layout() {
        assert_eq!(offset_of!(OpenSoundApoSharedMem, magic), 0);
        assert_eq!(offset_of!(OpenSoundApoSharedMem, version), 4);
        assert_eq!(offset_of!(OpenSoundApoSharedMem, app_heartbeat_ms), 8);
        assert_eq!(offset_of!(OpenSoundApoSharedMem, mode), 16);
        assert_eq!(offset_of!(OpenSoundApoSharedMem, sample_rate), 20);
        assert_eq!(offset_of!(OpenSoundApoSharedMem, channels), 24);
        assert_eq!(offset_of!(OpenSoundApoSharedMem, ring_capacity_frames), 28);
        assert_eq!(offset_of!(OpenSoundApoSharedMem, write_pos), 32);
        assert_eq!(offset_of!(OpenSoundApoSharedMem, read_pos), 40);
        assert_eq!(offset_of!(OpenSoundApoSharedMem, apo_heartbeat_ms), 48);
        assert_eq!(offset_of!(OpenSoundApoSharedMem, apo_frames_processed), 56);
        assert_eq!(offset_of!(OpenSoundApoSharedMem, apo_mic_sample_rate), 64);
        assert_eq!(offset_of!(OpenSoundApoSharedMem, apo_mic_channels), 68);
        assert_eq!(offset_of!(OpenSoundApoSharedMem, ring_samples), 128);
        assert_eq!(size_of::<OpenSoundApoSharedMem>(), 131_200);
    }
}
