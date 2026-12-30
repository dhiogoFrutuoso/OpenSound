use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::audio::dsp::{TARGET_CHANNELS, TARGET_SAMPLE_RATE};
use crate::error::{AppError, AppResult};
use crate::models::ApoInjectionMode;

/// Must match `src-apo/shared_mem.hpp` byte-for-byte.
pub const SHARED_MEM_MAGIC: u32 = 0x4F53_4150; // "OSAP"
pub const SHARED_MEM_VERSION: u32 = 1;
pub const RING_CAPACITY_FRAMES: usize = 16_384;
pub const RING_FRAME_MASK: u64 = (RING_CAPACITY_FRAMES as u64) - 1;
pub const RING_CAPACITY_SAMPLES: usize = RING_CAPACITY_FRAMES * TARGET_CHANNELS;
pub const APO_ACTIVE_WINDOW_MS: u64 = 1_500;

/// Exact `#[repr(C, align(64))]` mirror of `opensound::apo::OpenSoundApoSharedMem`.
#[repr(C, align(64))]
pub struct OpenSoundApoSharedMem {
    pub magic: u32,
    pub version: u32,
    pub heartbeat_ms: AtomicU64,
    pub mode: AtomicU32,
    pub sample_rate: AtomicU32,
    pub channels: AtomicU32,
    pub ring_capacity_frames: u32,
    pub write_pos: AtomicU64,
    pub read_pos: AtomicU64,
    pub apo_active_ms: AtomicU64,
    pub apo_mic_sample_rate: AtomicU32,
    pub apo_mic_channels: AtomicU32,
    pub reserved: [u64; 2],
    pub ring_samples: [f32; RING_CAPACITY_SAMPLES],
}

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

    use std::ffi::c_void;
    use std::ptr;

    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{CloseHandle, LocalFree, HANDLE, HLOCAL};
    use windows::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
    use windows::Win32::System::Memory::{
        CreateFileMappingW, MapViewOfFile, UnmapViewOfFile, FILE_MAP_ALL_ACCESS,
        MEMORY_MAPPED_VIEW_ADDRESS, PAGE_READWRITE,
    };
    use windows::Win32::System::SystemInformation::GetTickCount64;

    /// DACL granting SYSTEM, Administrators, LOCAL SERVICE (`audiodg.exe`), and Authenticated Users access.
    const SDDL_AUDIO_IPC: &str = "D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;LS)(A;;GA;;;AU)";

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
        scope_global: bool,
    }

    // Safety: the underlying Windows shared-memory view lives for the entire lifetime of
    // `SharedMemMapping` and all cross-thread/cross-process accesses use atomics or SPSC ordering.
    unsafe impl Send for SharedMemMapping {}
    unsafe impl Sync for SharedMemMapping {}

    impl SharedMemMapping {
        pub fn create() -> AppResult<Self> {
            let size = std::mem::size_of::<OpenSoundApoSharedMem>();
            let size_high = ((size as u64) >> 32) as u32;
            let size_low = (size as u64 & 0xFFFF_FFFF) as u32;

            let mut sd = PSECURITY_DESCRIPTOR::default();
            let sddl_w = to_wide(SDDL_AUDIO_IPC);
            let sd_ok = unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    PCWSTR(sddl_w.as_ptr()),
                    SDDL_REVISION_1,
                    &mut sd,
                    None,
                )
                .is_ok()
            };

            let sa = SECURITY_ATTRIBUTES {
                nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: if sd_ok { sd.0 } else { ptr::null_mut() },
                bInheritHandle: false.into(),
            };
            let sa_ptr = if sd_ok { Some(&sa as *const _) } else { None };

            // Try Global\ first (visible to audiodg.exe running in Session 0 / LOCAL SERVICE),
            // falling back cleanly to Local\ if SeCreateGlobalPrivilege is unavailable.
            let global_name = to_wide("Global\\OpenSoundApoSharedMem");
            let mut scope_global = true;
            let handle_res = unsafe {
                CreateFileMappingW(
                    HANDLE(-1isize as *mut c_void),
                    sa_ptr,
                    PAGE_READWRITE,
                    size_high,
                    size_low,
                    PCWSTR(global_name.as_ptr()),
                )
            };

            let handle = match handle_res {
                Ok(h) if !h.is_invalid() => h,
                _ => {
                    scope_global = false;
                    let local_name = to_wide("Local\\OpenSoundApoSharedMem");
                    unsafe {
                        CreateFileMappingW(
                            HANDLE(-1isize as *mut c_void),
                            sa_ptr,
                            PAGE_READWRITE,
                            size_high,
                            size_low,
                            PCWSTR(local_name.as_ptr()),
                        )
                    }
                    .map_err(|e| {
                        AppError::Audio(format!(
                            "Falha ao criar memória compartilhada do APO: {e}"
                        ))
                    })?
                }
            };

            if sd_ok && !sd.0.is_null() {
                unsafe {
                    let _ = LocalFree(HLOCAL(sd.0));
                }
            }

            let view = unsafe { MapViewOfFile(handle, FILE_MAP_ALL_ACCESS, 0, 0, size) };
            if view.Value.is_null() {
                unsafe {
                    let _ = CloseHandle(handle);
                }
                return Err(AppError::Audio(
                    "Falha ao mapear visão de memória compartilhada do APO.".to_string(),
                ));
            }

            let ptr = view.Value as *mut OpenSoundApoSharedMem;
            unsafe {
                // Zero-initialize cleanly and publish header metadata
                ptr::write_bytes(ptr, 0, 1);
                (*ptr).magic = SHARED_MEM_MAGIC;
                (*ptr).version = SHARED_MEM_VERSION;
                (*ptr).heartbeat_ms.store(monotonic_ms(), Ordering::Release);
                (*ptr).mode.store(0, Ordering::Release);
                (*ptr)
                    .sample_rate
                    .store(TARGET_SAMPLE_RATE, Ordering::Release);
                (*ptr)
                    .channels
                    .store(TARGET_CHANNELS as u32, Ordering::Release);
                (*ptr).ring_capacity_frames = RING_CAPACITY_FRAMES as u32;
                (*ptr).write_pos.store(0, Ordering::Release);
                (*ptr).read_pos.store(0, Ordering::Release);
                (*ptr).apo_active_ms.store(0, Ordering::Release);
                (*ptr).apo_mic_sample_rate.store(0, Ordering::Release);
                (*ptr).apo_mic_channels.store(0, Ordering::Release);
            }

            Ok(Self {
                handle,
                view,
                ptr,
                scope_global,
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

        pub fn is_global(&self) -> bool {
            self.scope_global
        }
    }

    impl Drop for SharedMemMapping {
        fn drop(&mut self) {
            unsafe {
                if !self.ptr.is_null() {
                    // Signal immediate pass-through so the user's mic never stalls on exit
                    (*self.ptr).mode.store(0, Ordering::Release);
                    (*self.ptr).heartbeat_ms.store(0, Ordering::Release);
                }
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
    }

    impl SharedMemMapping {
        pub fn create() -> AppResult<Self> {
            let mut boxed = Box::new(OpenSoundApoSharedMem {
                magic: SHARED_MEM_MAGIC,
                version: SHARED_MEM_VERSION,
                heartbeat_ms: AtomicU64::new(monotonic_ms()),
                mode: AtomicU32::new(0),
                sample_rate: AtomicU32::new(TARGET_SAMPLE_RATE),
                channels: AtomicU32::new(TARGET_CHANNELS as u32),
                ring_capacity_frames: RING_CAPACITY_FRAMES as u32,
                write_pos: AtomicU64::new(0),
                read_pos: AtomicU64::new(0),
                apo_active_ms: AtomicU64::new(0),
                apo_mic_sample_rate: AtomicU32::new(0),
                apo_mic_channels: AtomicU32::new(0),
                reserved: [0; 2],
                ring_samples: [0.0; RING_CAPACITY_SAMPLES],
            });
            boxed.heartbeat_ms.store(monotonic_ms(), Ordering::Release);
            Ok(Self { boxed })
        }

        #[inline]
        pub fn shm(&self) -> &OpenSoundApoSharedMem {
            &self.boxed
        }

        #[inline]
        pub fn as_mut_ptr(&self) -> *mut OpenSoundApoSharedMem {
            self.boxed.as_ref() as *const OpenSoundApoSharedMem as *mut OpenSoundApoSharedMem
        }

        pub fn is_global(&self) -> bool {
            false
        }
    }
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
    /// Pushes an interleaved 48 kHz f32 stereo block into the APO shared-memory SPSC ring buffer.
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
        let rpos = shm.read_pos.load(Ordering::Acquire);

        // If consumer is behind or not actively reading, overwrite oldest headroom without blocking
        if wpos.saturating_sub(rpos) + (frames as u64) >= (RING_CAPACITY_FRAMES as u64) {
            let new_rpos = (wpos + frames as u64).saturating_sub((RING_CAPACITY_FRAMES / 2) as u64);
            shm.read_pos.store(new_rpos, Ordering::Release);
        }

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

#[derive(Debug, Clone, Copy, Default)]
pub struct ApoBridgeTelemetry {
    pub shared_mem_global: bool,
    pub apo_flowing: bool,
    pub mic_sample_rate: u32,
    pub mic_channels: u32,
}

impl ApoSharedBridge {
    pub fn start() -> AppResult<Self> {
        let mapping = Arc::new(win_shm::SharedMemMapping::create()?);
        let stop_flag = Arc::new(AtomicBool::new(false));

        let hb_mapping = Arc::clone(&mapping);
        let hb_stop = Arc::clone(&stop_flag);
        let heartbeat_thread = thread::Builder::new()
            .name("opensound-apo-heartbeat".to_string())
            .spawn(move || {
                while !hb_stop.load(Ordering::Acquire) {
                    hb_mapping
                        .shm()
                        .heartbeat_ms
                        .store(win_shm::monotonic_ms(), Ordering::Release);
                    thread::sleep(Duration::from_millis(100));
                }
                hb_mapping.shm().mode.store(0, Ordering::Release);
                hb_mapping.shm().heartbeat_ms.store(0, Ordering::Release);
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
        if raw == 0 {
            // Reset ring pointers cleanly when returning to pass-through
            let wpos = shm.write_pos.load(Ordering::Relaxed);
            shm.read_pos.store(wpos, Ordering::Release);
        }
        shm.mode.store(raw, Ordering::Release);
    }

    pub fn telemetry(&self) -> ApoBridgeTelemetry {
        let shm = self.mapping.shm();
        let now = win_shm::monotonic_ms();
        let active_ms = shm.apo_active_ms.load(Ordering::Relaxed);
        let apo_flowing = active_ms > 0 && now.saturating_sub(active_ms) <= APO_ACTIVE_WINDOW_MS;
        ApoBridgeTelemetry {
            shared_mem_global: self.mapping.is_global(),
            apo_flowing,
            mic_sample_rate: shm.apo_mic_sample_rate.load(Ordering::Relaxed),
            mic_channels: shm.apo_mic_channels.load(Ordering::Relaxed),
        }
    }
}

impl Drop for ApoSharedBridge {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        self.mapping.shm().mode.store(0, Ordering::Release);
        self.mapping.shm().heartbeat_ms.store(0, Ordering::Release);
        if let Some(handle) = self.heartbeat_thread.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::offset_of;

    #[test]
    fn shared_memory_header_matches_cpp_abi_layout() {
        assert_eq!(offset_of!(OpenSoundApoSharedMem, magic), 0);
        assert_eq!(offset_of!(OpenSoundApoSharedMem, version), 4);
        assert_eq!(offset_of!(OpenSoundApoSharedMem, heartbeat_ms), 8);
        assert_eq!(offset_of!(OpenSoundApoSharedMem, mode), 16);
        assert_eq!(offset_of!(OpenSoundApoSharedMem, sample_rate), 20);
        assert_eq!(offset_of!(OpenSoundApoSharedMem, channels), 24);
        assert_eq!(offset_of!(OpenSoundApoSharedMem, ring_capacity_frames), 28);
        assert_eq!(offset_of!(OpenSoundApoSharedMem, write_pos), 32);
        assert_eq!(offset_of!(OpenSoundApoSharedMem, read_pos), 40);
        assert_eq!(offset_of!(OpenSoundApoSharedMem, apo_active_ms), 48);
        assert_eq!(offset_of!(OpenSoundApoSharedMem, apo_mic_sample_rate), 56);
        assert_eq!(offset_of!(OpenSoundApoSharedMem, apo_mic_channels), 60);
        assert_eq!(offset_of!(OpenSoundApoSharedMem, ring_samples), 80);
    }
}
